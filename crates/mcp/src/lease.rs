//! One session's claim on its Loop inbox as a pure state machine (REN-2503). It does no I/O and reads no clock: the
//! driver feeds it the wall-clock time and what happened, and carries out the actions it returns. Wall-clock time,
//! not `Instant`, because a Mac's monotonic clock stops while it sleeps and a lease does not.
//!
//! The claims door's contract: a claim never beats a live lease unless it comes from the
//! same instance and installation, which keeps the claim at its generation. So:
//! - A claim holds until `sent + lease`, counted from when the request left. Past that deadline it's gone whatever the
//!   server could be reached to say, and the next tick claims again: a laptop that slept gets its inbox back.
//! - A renewal the server refuses (409, or lapsed) is never retried: one claim follows, which restores the same
//!   claim if no one else took it. Only a 409 on that claim means another instance holds the inbox.
//! - Renewals that fail in passing back off, but never past the point where the lease would run out.
//! - A 404 means this server has no claims door: nothing more until the next session start reads the switch again.
//! - Only the holder removes what it wrote: the proof names its claim, and the rebind file goes only once the server
//!   confirmed the release.

/// Milliseconds since the Unix epoch.
pub type Ms = u64;

/// How long a conflict waits: one lease, after which a gone holder has lapsed.
pub const LEASE_FALLBACK: Ms = 60_000;
/// The longest wait between attempts the service keeps failing.
pub const RETRY_CEILING: Ms = 60_000;
/// The soonest a failed renewal is tried again.
const RETRY_FLOOR: Ms = 1_000;

/// The claim the server granted.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Grant {
    pub claim: String,
    pub generation: String,
    pub user: Option<String>,
    pub lease: Ms,
}

/// A request to the claims door. Every claim carries this process's instance and installation (the driver adds
/// them), which is what lets a claim restore its own lapsed lease.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Req {
    Claim { name: String },
    Renew { claim: String, generation: String },
    Release { claim: String, generation: String },
}

/// What the door answered.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Answer {
    /// A claim was granted (or restored).
    Granted(Grant),
    /// A renewal or release went through, with the lease the server now gives, if it named one.
    Done { lease: Option<Ms> },
    /// The lease had already run out on the server.
    Lapsed,
    /// 409: no live lease of this instance's to renew, or (on a claim) another instance holds the inbox.
    Conflict,
    /// 404: there is no claims door on this server.
    Missing,
    /// Anything passing: a 5xx, a 429, no answer.
    Failed,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Event {
    /// A Needs-you call named the session (validated by the caller).
    Named(String),
    /// About once a second, and on every Needs-you call.
    Tick,
    /// The answer to the request sent as `seq`.
    Answer { seq: u64, answer: Answer },
    /// A receipt for `claim` was refused.
    Receipt { claim: String, answer: Answer },
    /// The session is ending.
    Stop,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Action {
    Send { seq: u64, req: Req },
    WriteProof(Grant),
    /// Remove Loop's wake proof only if it still names `claim`.
    RemoveProof { claim: String },
    WriteRebind { name: String },
    RemoveRebind,
    /// One line for the agent.
    Tell(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Phase {
    Idle,
    /// A claim is out; `had` is the claim it may restore, whose proof stays until another instance is found holding.
    Claiming { seq: u64, sent: Ms, had: Option<Grant> },
    Held { grant: Grant, deadline: Ms, next: Ms, renewing: Option<(u64, Ms)> },
    /// Another instance holds the inbox: try again once its lease could have lapsed.
    Waiting { until: Ms },
    /// No door on this server.
    Off,
    Stopping { seq: u64 },
    Stopped,
}

pub struct Lease {
    name: Option<String>,
    phase: Phase,
    /// The latest time seen, to notice the wall clock stepping back.
    last: Ms,
    seq: u64,
    backoff: Ms,
    retry_at: Ms,
    told: bool,
    rng: u64,
}

impl Lease {
    /// Made only when the service's metadata says claims are on. `name` is the inbox's name when one is already
    /// known (the harness's, or the rebind file's); `seed` spreads retries apart.
    pub fn new(name: Option<String>, seed: u64) -> Lease {
        Lease { name, phase: Phase::Idle, last: 0, seq: 0, backoff: 0, retry_at: 0, told: false, rng: seed | 1 }
    }

    /// The claim to name in `Impeccable-Instance` calls and receipts: held, and inside its lease at `now`.
    pub fn held(&self, now: Ms) -> Option<&Grant> {
        let back = self.last.saturating_sub(now);
        match &self.phase {
            Phase::Held { grant, deadline, .. } if now < deadline.saturating_sub(back) => Some(grant),
            _ => None,
        }
    }

    pub fn stopped(&self) -> bool {
        self.phase == Phase::Stopped
    }

    /// A claim is out and not answered yet.
    pub fn claiming(&self) -> bool {
        matches!(self.phase, Phase::Claiming { .. })
    }

    pub fn on(&mut self, now: Ms, event: Event) -> Vec<Action> {
        let mut out = Vec::new();
        self.clock(now);
        self.expire(now, &mut out);
        match event {
            Event::Named(n) => {
                self.name.get_or_insert(n);
            }
            Event::Tick => {}
            Event::Answer { seq, answer } => self.answer(now, seq, answer, &mut out),
            Event::Receipt { claim, answer } => {
                let mine = matches!(&self.phase, Phase::Held { grant, .. } if grant.claim == claim);
                if mine && matches!(answer, Answer::Lapsed | Answer::Conflict | Answer::Missing) {
                    self.refused(now, answer, &mut out);
                }
            }
            Event::Stop => {
                self.phase = match std::mem::replace(&mut self.phase, Phase::Stopped) {
                    Phase::Held { grant, .. } => {
                        self.seq += 1;
                        out.push(Action::RemoveProof { claim: grant.claim.clone() });
                        out.push(Action::Send { seq: self.seq, req: Req::Release { claim: grant.claim, generation: grant.generation } });
                        Phase::Stopping { seq: self.seq }
                    }
                    Phase::Claiming { had: Some(grant), .. } => {
                        out.push(Action::RemoveProof { claim: grant.claim });
                        Phase::Stopped
                    }
                    _ => Phase::Stopped,
                };
                return out;
            }
        }
        self.step(now, &mut out);
        out
    }

    /// A step back in the wall clock moves every time this machine holds back by as much, so it never lengthens a
    /// lease or a wait.
    fn clock(&mut self, now: Ms) {
        let back = self.last.saturating_sub(now);
        self.last = now;
        if back == 0 {
            return;
        }
        let s = |t: &mut Ms| *t = t.saturating_sub(back);
        s(&mut self.retry_at);
        match &mut self.phase {
            Phase::Claiming { sent, .. } => s(sent),
            Phase::Held { deadline, next, renewing, .. } => {
                s(deadline);
                s(next);
                if let Some((_, sent)) = renewing {
                    s(sent);
                }
            }
            Phase::Waiting { until } => s(until),
            _ => {}
        }
    }

    /// Past its deadline the claim may be gone: claim it again at once, which restores it if no one else took it.
    /// The proof stays until another instance is found holding, so Loop can still wake a laptop that slept.
    fn expire(&mut self, now: Ms, out: &mut Vec<Action>) {
        if let Phase::Held { grant, deadline, .. } = &self.phase {
            if now >= *deadline {
                let had = grant.clone();
                self.claim(now, Some(had), out);
            }
        }
    }

    /// What is due now: a claim, a renewal, the end of a wait.
    fn step(&mut self, now: Ms, out: &mut Vec<Action>) {
        if let Phase::Waiting { until } = self.phase {
            if now >= until {
                self.phase = Phase::Idle;
            }
        }
        match &mut self.phase {
            Phase::Idle if now >= self.retry_at => self.claim(now, None, out),
            Phase::Held { grant, next, renewing, .. } if renewing.is_none() && now >= *next => {
                self.seq += 1;
                *renewing = Some((self.seq, now));
                out.push(Action::Send {
                    seq: self.seq,
                    req: Req::Renew { claim: grant.claim.clone(), generation: grant.generation.clone() },
                });
            }
            _ => {}
        }
    }

    /// Sends a claim, when the inbox has a name.
    fn claim(&mut self, now: Ms, had: Option<Grant>, out: &mut Vec<Action>) {
        let Some(name) = self.name.clone() else {
            if let Some(g) = had {
                out.push(Action::RemoveProof { claim: g.claim });
            }
            self.phase = Phase::Idle;
            return;
        };
        self.seq += 1;
        self.phase = Phase::Claiming { seq: self.seq, sent: now, had };
        out.push(Action::Send { seq: self.seq, req: Req::Claim { name } });
    }

    fn answer(&mut self, now: Ms, seq: u64, answer: Answer, out: &mut Vec<Action>) {
        match std::mem::replace(&mut self.phase, Phase::Idle) {
            Phase::Claiming { seq: s, sent, had } if s == seq => match answer {
                Answer::Granted(grant) => {
                    self.backoff = 0;
                    let name = self.name.clone().unwrap_or_default();
                    out.push(Action::WriteRebind { name });
                    out.push(Action::WriteProof(grant.clone()));
                    self.phase = Phase::Held { deadline: sent + grant.lease, next: sent + grant.lease / 3, renewing: None, grant };
                }
                Answer::Conflict => {
                    if let Some(g) = &had {
                        out.push(Action::RemoveProof { claim: g.claim.clone() });
                    }
                    self.phase = Phase::Waiting { until: now + had.as_ref().map_or(LEASE_FALLBACK, |g| g.lease) };
                    if !std::mem::replace(&mut self.told, true) {
                        let name = self.name.clone().unwrap_or_default();
                        out.push(Action::Tell(format!("Another session holds {name} in this project.")));
                    }
                }
                Answer::Missing => self.door_missing(had.as_ref(), out),
                _ => {
                    // The service failed in passing: the old proof can't be vouched for any longer.
                    if let Some(g) = had {
                        out.push(Action::RemoveProof { claim: g.claim });
                    }
                    self.retry_at = now + self.back_off(LEASE_FALLBACK / 3);
                }
            },
            Phase::Held { grant, deadline, renewing: Some((s, sent)), .. } if s == seq => match answer {
                Answer::Done { lease } => {
                    self.backoff = 0;
                    let grant = Grant { lease: lease.unwrap_or(grant.lease), ..grant };
                    self.phase = Phase::Held { deadline: sent + grant.lease, next: sent + grant.lease / 3, renewing: None, grant };
                }
                Answer::Failed | Answer::Granted(_) => {
                    let wait = self.back_off(grant.lease / 3);
                    let latest = deadline.saturating_sub(grant.lease / 6);
                    let next = (now + wait).min(latest).max(now + RETRY_FLOOR);
                    self.phase = Phase::Held { grant, deadline, next, renewing: None };
                }
                other => {
                    self.phase = Phase::Held { grant, deadline, next: deadline, renewing: None };
                    self.refused(now, other, out);
                }
            },
            Phase::Stopping { seq: s } if s == seq => {
                if matches!(answer, Answer::Done { .. }) {
                    out.push(Action::RemoveRebind);
                }
                self.phase = Phase::Stopped;
            }
            other => self.phase = other,
        }
    }

    /// The server refused the held claim (a renewal or a receipt): never retried as such. A 404 ends claims; anything
    /// else gets one claim, which restores this instance's own claim unless another instance now holds it.
    fn refused(&mut self, now: Ms, why: Answer, out: &mut Vec<Action>) {
        let Phase::Held { grant, .. } = &self.phase else { return };
        let had = grant.clone();
        if why == Answer::Missing {
            self.door_missing(Some(&had), out);
        } else {
            self.claim(now, Some(had), out);
        }
    }

    /// No claims door: Loop mustn't wake on a proof, and nothing more is sent by this process. The rebind file stays
    /// for the next session start, which reads the switch again.
    fn door_missing(&mut self, had: Option<&Grant>, out: &mut Vec<Action>) {
        if let Some(g) = had {
            out.push(Action::RemoveProof { claim: g.claim.clone() });
        }
        self.phase = Phase::Off;
    }

    /// One interval, then twice as long each time up to the ceiling, plus up to a quarter more at random.
    fn back_off(&mut self, first: Ms) -> Ms {
        self.backoff = if self.backoff == 0 { first } else { (self.backoff * 2).min(RETRY_CEILING) };
        self.rng ^= self.rng << 13;
        self.rng ^= self.rng >> 7;
        self.rng ^= self.rng << 17;
        self.backoff + self.rng % (self.backoff / 4 + 1)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const LEASE: Ms = 60_000;
    const T0: Ms = 1_764_000_000_000;

    fn grant(generation: &str, lease: Ms) -> Grant {
        Grant { claim: "c1".into(), generation: generation.into(), user: Some("u1".into()), lease }
    }

    /// The session, its clock and everything it sent.
    struct Run {
        lease: Lease,
        now: Ms,
        sent: Vec<(u64, Req)>,
        done: Vec<Action>,
    }

    impl Run {
        fn named() -> Run {
            let mut r = Run { lease: Lease::new(Some("t1jp".into()), 7), now: T0, sent: vec![], done: vec![] };
            r.ev(Event::Tick);
            r
        }
        fn ev(&mut self, e: Event) {
            for a in self.lease.on(self.now, e) {
                match a {
                    Action::Send { seq, req } => self.sent.push((seq, req)),
                    other => self.done.push(other),
                }
            }
        }
        /// Answers the latest request.
        fn answer(&mut self, answer: Answer) {
            let seq = self.sent.last().expect("a request").0;
            self.ev(Event::Answer { seq, answer });
        }
        fn at(&mut self, ms: Ms) {
            self.now = ms;
            self.ev(Event::Tick);
        }
        fn ticks_for(&mut self, ms: Ms, mut each: impl FnMut(&mut Run)) {
            let end = self.now + ms;
            while self.now < end {
                self.now += 1_000;
                self.ev(Event::Tick);
                each(self);
            }
        }
        fn last(&self) -> &Req {
            &self.sent.last().expect("a request").1
        }
        fn count(&self, f: impl Fn(&Req) -> bool) -> usize {
            self.sent.iter().filter(|(_, r)| f(r)).count()
        }
        fn held(&self) -> bool {
            self.lease.held(self.now).is_some()
        }
        fn holding() -> Run {
            let mut r = Run::named();
            r.answer(Answer::Granted(grant("7", LEASE)));
            r
        }
    }

    fn renew(r: &Req) -> bool {
        matches!(r, Req::Renew { .. })
    }
    fn claim(r: &Req) -> bool {
        matches!(r, Req::Claim { .. })
    }

    #[test]
    fn claims_writes_proof_and_rebind_and_renews_on_a_third_of_the_lease() {
        let mut r = Run::holding();
        assert!(r.held());
        assert!(r.done.contains(&Action::WriteProof(grant("7", LEASE))));
        assert!(r.done.contains(&Action::WriteRebind { name: "t1jp".into() }));
        r.at(T0 + 19_000);
        assert_eq!(r.count(renew), 0);
        r.at(T0 + 20_000);
        assert_eq!(r.last(), &Req::Renew { claim: "c1".into(), generation: "7".into() });
    }

    #[test]
    fn a_session_with_no_name_sends_nothing_until_named() {
        let mut r = Run { lease: Lease::new(None, 7), now: T0, sent: vec![], done: vec![] };
        r.ticks_for(5_000, |_| {});
        assert!(r.sent.is_empty());
        r.ev(Event::Named("t1jp".into()));
        assert_eq!(r.last(), &Req::Claim { name: "t1jp".into() });
    }

    #[test]
    fn sleep_past_the_deadline_claims_again_on_the_first_tick_and_keeps_the_inbox() {
        // Catches (lead's review, findings 1 and 3): a lapse nothing reclaimed while idle, and Instant stopping in sleep.
        let mut r = Run::holding();
        r.at(T0 + 10 * 60_000);
        assert!(!r.held(), "a lease past its deadline is not held");
        assert_eq!(r.last(), &Req::Claim { name: "t1jp".into() });
        assert!(!r.done.iter().any(|a| matches!(a, Action::RemoveProof { .. })), "proof kept while the claim may be restored");
        r.answer(Answer::Granted(grant("7", LEASE)));
        assert!(r.held());
    }

    #[test]
    fn a_short_outage_retries_before_the_deadline_and_keeps_the_claim() {
        // Catches (finding 2): backoff that waited past the lease.
        let mut r = Run::holding();
        r.ticks_for(LEASE * 2, |r| {
            if matches!(r.sent.last(), Some((_, Req::Renew { .. }))) && r.now < T0 + 50_000 {
                r.answer(Answer::Failed);
            } else if matches!(r.sent.last(), Some((_, Req::Renew { .. }))) {
                r.answer(Answer::Done { lease: None });
            }
        });
        assert!(r.held(), "never lapsed");
        assert_eq!(r.count(claim), 1, "never had to claim again");
    }

    #[test]
    fn failed_renewals_always_try_again_before_the_lease_runs_out() {
        let mut r = Run::holding();
        let mut tries = vec![];
        r.ticks_for(LEASE - 1_000, |r| {
            if let Some((_, Req::Renew { .. })) = r.sent.last() {
                tries.push(r.now);
                r.answer(Answer::Failed);
                r.sent.push((0, Req::Claim { name: "marker".into() }));
            }
        });
        assert!(tries.len() >= 2, "{tries:?}");
        assert!(tries.iter().any(|t| *t >= T0 + LEASE - LEASE / 6 - 1_000 && *t < T0 + LEASE), "a try in the last sixth: {tries:?}");
    }

    #[test]
    fn a_long_outage_loses_the_claim_backs_off_and_claims_once_the_service_is_back() {
        let mut r = Run::holding();
        let mut answered = 0;
        r.ticks_for(5 * 60_000, |r| {
            if r.sent.len() > answered {
                answered = r.sent.len();
                r.answer(Answer::Failed);
                answered = r.sent.len();
            }
        });
        assert!(!r.held());
        assert!(r.done.contains(&Action::RemoveProof { claim: "c1".into() }), "the proof goes once it can't be vouched for");
        let claims = r.count(claim);
        assert!((3..=12).contains(&claims), "claims backed off, not every second: {claims}");
        r.ticks_for(61_000, |_| {});
        r.answer(Answer::Granted(grant("8", LEASE)));
        assert!(r.held());
    }

    #[test]
    fn a_refused_renewal_claims_once_and_a_200_restores_the_same_generation() {
        let mut r = Run::holding();
        r.at(T0 + 20_000);
        r.answer(Answer::Conflict);
        assert_eq!(r.last(), &Req::Claim { name: "t1jp".into() });
        assert_eq!(r.count(renew), 1, "the renewal itself is never retried");
        r.answer(Answer::Granted(grant("7", LEASE)));
        assert_eq!(r.lease.held(r.now).map(|g| g.generation.as_str()), Some("7"));
        assert!(!r.done.iter().any(|a| matches!(a, Action::RemoveProof { .. })));
    }

    #[test]
    fn a_409_on_that_claim_is_a_takeover_the_proof_goes_and_it_waits_a_lease() {
        let mut r = Run::holding();
        r.at(T0 + 20_000);
        r.answer(Answer::Conflict);
        r.answer(Answer::Conflict);
        assert!(r.done.contains(&Action::RemoveProof { claim: "c1".into() }));
        assert!(r.done.contains(&Action::Tell("Another session holds t1jp in this project.".into())));
        let claims = r.count(claim);
        r.ticks_for(LEASE - 2_000, |_| {});
        assert_eq!(r.count(claim), claims, "nothing before the other lease could lapse");
        r.ticks_for(3_000, |_| {});
        assert_eq!(r.count(claim), claims + 1);
    }

    #[test]
    fn two_live_sessions_settle_at_one_claim_per_lease_and_the_agent_is_told_once() {
        let mut r = Run::named();
        r.answer(Answer::Conflict);
        r.ticks_for(10 * LEASE, |r| {
            if matches!(r.sent.last(), Some((_, Req::Claim { .. }))) {
                r.answer(Answer::Conflict);
            }
        });
        let claims = r.count(claim);
        assert!((10..=12).contains(&claims), "{claims}");
        assert_eq!(r.done.iter().filter(|a| matches!(a, Action::Tell(_))).count(), 1);
    }

    #[test]
    fn a_receipt_refused_on_a_lapse_claims_again() {
        let mut r = Run::holding();
        r.ev(Event::Receipt { claim: "c1".into(), answer: Answer::Lapsed });
        assert_eq!(r.last(), &Req::Claim { name: "t1jp".into() });
        r.ev(Event::Receipt { claim: "other".into(), answer: Answer::Missing });
        assert!(!r.done.iter().any(|a| matches!(a, Action::RemoveProof { .. })), "a receipt for another claim changes nothing");
    }

    #[test]
    fn a_404_ends_claims_for_this_process_and_keeps_the_rebind_for_the_next_start() {
        let mut r = Run::holding();
        r.at(T0 + 20_000);
        r.answer(Answer::Missing);
        assert!(r.done.contains(&Action::RemoveProof { claim: "c1".into() }));
        assert!(!r.done.contains(&Action::RemoveRebind));
        let sent = r.sent.len();
        r.ev(Event::Named("t1jp".into()));
        r.ticks_for(10 * LEASE, |_| {});
        assert_eq!(r.sent.len(), sent);
    }

    #[test]
    fn a_lease_that_shortens_then_lengthens_renews_on_its_own_interval() {
        let mut r = Run::holding();
        r.at(T0 + 20_000);
        r.answer(Answer::Done { lease: Some(15_000) });
        r.at(T0 + 24_000);
        assert_eq!(r.count(renew), 1);
        r.at(T0 + 25_000);
        assert_eq!(r.count(renew), 2, "a third of 15 s after the renewal was sent");
        r.answer(Answer::Done { lease: Some(90_000) });
        r.at(T0 + 25_000 + 29_000);
        assert_eq!(r.count(renew), 2);
        r.at(T0 + 25_000 + 30_000);
        assert_eq!(r.count(renew), 3);
    }

    #[test]
    fn stop_releases_and_removes_the_rebind_only_once_the_server_confirms() {
        let mut r = Run::holding();
        r.ev(Event::Stop);
        assert_eq!(r.last(), &Req::Release { claim: "c1".into(), generation: "7".into() });
        assert!(r.done.contains(&Action::RemoveProof { claim: "c1".into() }));
        assert!(!r.done.contains(&Action::RemoveRebind));
        r.answer(Answer::Done { lease: None });
        assert!(r.done.contains(&Action::RemoveRebind));
        assert!(r.lease.stopped());
    }

    #[test]
    fn a_stop_the_server_refuses_leaves_the_new_holders_rebind_alone() {
        // Catches (finding 5): an instance that was taken over deleting the new holder's files on exit.
        let mut r = Run::holding();
        r.ev(Event::Stop);
        r.answer(Answer::Conflict);
        assert!(!r.done.contains(&Action::RemoveRebind));
        assert_eq!(r.done.iter().filter(|a| matches!(a, Action::RemoveProof { .. })).count(), 1, "only its own claim's proof");
    }

    #[test]
    fn a_session_that_never_held_touches_no_files_on_stop() {
        let mut r = Run::named();
        r.answer(Answer::Conflict);
        r.done.clear();
        r.ev(Event::Stop);
        assert!(r.done.is_empty(), "{:?}", r.done);
        assert!(r.lease.stopped());
    }

    #[test]
    fn a_restart_with_the_rebind_name_claims_at_start() {
        let r = Run::named();
        assert_eq!(r.sent, vec![(1, Req::Claim { name: "t1jp".into() })]);
    }

    #[test]
    fn the_clock_stepping_back_never_lengthens_the_lease() {
        let mut r = Run::holding();
        r.at(T0 + 10_000);
        r.at(T0 - 3_600_000);
        // 50 s of the lease were left; a step back an hour leaves 50 s, not an hour and 50 s.
        r.now += 49_000;
        assert!(r.held());
        r.now += 1_000;
        assert!(!r.held());
    }

    #[test]
    fn answers_to_older_requests_change_nothing() {
        let mut r = Run::holding();
        r.at(T0 + 20_000);
        r.ev(Event::Answer { seq: 1, answer: Answer::Conflict });
        assert_eq!(r.count(claim), 1);
        assert!(r.held());
    }
}
