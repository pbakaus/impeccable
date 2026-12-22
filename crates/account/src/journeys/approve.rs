//! What a journey waits for the person to say, answered from the terminal
//! (`journeys answer`): a Yes or No Chrome stands on before a risky step, a
//! sign-in the person does themselves in the journey's tab, or a plan with
//! steps that can't be undone. Also whether Chrome is there at all. Asking
//! for a journey on an address is the yes for that address: no site is ever
//! asked about here.
//!
//! The service sends `needs` while a journey waits on the person, `chrome`
//! for a Chrome journey, and `allowed` while Chrome starts it by itself once
//! free; all are optional, so an older service simply never asks. Answers go
//! to `POST /cli/v1/journeys/<id>/answer`. A Yes or No names the question it
//! answers by the `q` the service sent with it, when it sent one.
use super::{one_line, plain, Ctx, Door, Say, Stop, JOURNEYS};
use crate::http::ApiError;
use crate::session::SessionError;
use impeccable_common::Io;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::io::BufRead;
use std::sync::{mpsc, Mutex, OnceLock};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

/// What a journey waits for, from the answer's `needs`. `ends`: when it
/// ends if nobody answers, in seconds since 1970 ([`ends_of`]); `None` from
/// a service that sends no deadline.
pub(super) enum Need {
    /// The exact Yes or No question Chrome stands on, at `step`, and what the
    /// step does (`ask`: delete, pay, send or go). `q`: the service's name
    /// for this question, sent back with the answer (none from an older one).
    Answer { question: String, step: Option<u64>, ask: String, q: Option<String>, ends: Option<i64> },
    /// Paused at a sign-in on `host`, which the person does themselves in the
    /// journey's tab. `remote`: a continue from here goes on; else this
    /// extension version needs Continue pressed in Chrome.
    SignIn { host: String, remote: bool, ends: Option<i64> },
    /// A plan with steps that can't be undone, held for its yes, and its `q`.
    Plan { steps: Vec<PlanStep>, q: Option<String>, ends: Option<i64> },
    /// One this version doesn't know (an older service's site question
    /// among them): it waits on the person in Chrome.
    Elsewhere,
}

/// A step of a journey's plan: a few plain words, whether it can't be undone,
/// and what such a step does.
pub(super) struct PlanStep {
    pub text: String,
    pub risky: bool,
    pub kind: Option<String>,
}

/// A plan's steps as the service sends them (`[{text, risky, kind?}]`);
/// `None` for none, or one this version can't read.
pub(super) fn plan_steps(v: &Value) -> Option<Vec<PlanStep>> {
    let steps = v
        .as_array()?
        .iter()
        .map(|s| {
            Some(PlanStep {
                text: one_line(s["text"].as_str()?, 120),
                risky: s["risky"] == true,
                kind: s["kind"].as_str().filter(|k| matches!(*k, "delete" | "pay" | "send")).map(str::to_string),
            })
        })
        .collect::<Option<Vec<_>>>()?;
    (!steps.is_empty()).then_some(steps)
}

/// The need the answer carries, with a key that tells one need from the
/// next; `None` when there is none.
pub(super) fn need_of(v: &Value) -> Option<(Need, String)> {
    let n = v.get("needs").filter(|n| n.is_object())?;
    let key = format!("{}|{}|{}|{}|{}", n["kind"], n["since"], n["step"], n["question"], n["q"]);
    let q = n["q"].as_str().filter(|q| !q.is_empty()).map(str::to_string);
    let ends = ends_of(n);
    let need = match n["kind"].as_str() {
        Some("answer") => match n["question"].as_str() {
            Some(text) => Need::Answer {
                question: one_line(text, 200),
                step: n["step"].as_u64(),
                ask: n["ask"].as_str().unwrap_or("").to_string(),
                q,
                ends,
            },
            None => Need::Elsewhere,
        },
        Some("sign-in") => match n["origin"].as_str().and_then(|o| url::Url::parse(o).ok()) {
            Some(origin) => Need::SignIn {
                host: plain(origin.host_str().unwrap_or("")),
                remote: n["remote"] == true,
                ends,
            },
            None => Need::Elsewhere,
        },
        Some("plan") => match plan_steps(&n["plan"]) {
            Some(steps) => Need::Plan { steps, q, ends },
            None => Need::Elsewhere,
        },
        _ => Need::Elsewhere,
    };
    Some((need, key))
}

/// When a need ends if nobody answers, in seconds since 1970: the earlier of
/// the service's `until` and `journeyUntil` (the journey's whole time spent
/// waiting on the person running out).
fn ends_of(n: &Value) -> Option<i64> {
    ["until", "journeyUntil"].iter().filter_map(|k| n[*k].as_str().and_then(unix)).min()
}

/// "About 4 minutes", or "Less than a minute", for `s` seconds.
fn time_left(s: i64) -> String {
    if s < 60 {
        return "Less than a minute".into();
    }
    match (s + 30) / 60 {
        1 => "About 1 minute".into(),
        m => format!("About {m} minutes"),
    }
}

/// "About 4 minutes left to answer." from when the need ends, at `now` (both
/// in seconds since 1970). `None` when the service sent no deadline.
pub(super) fn left_line(need: &Need, now: i64) -> Option<String> {
    let (ends, to) = match need {
        Need::Answer { ends, .. } | Need::Plan { ends, .. } => (ends.as_ref()?, "answer"),
        Need::SignIn { ends, .. } => (ends.as_ref()?, "sign in"),
        Need::Elsewhere => return None,
    };
    Some(format!("{} left to {to}.", time_left(ends - now)))
}

/// "About 29 minutes left to answer." above the prompt for a plan held for
/// its yes, from the service's `plan.until`, at `now` (seconds since 1970).
/// `None` from a service that sends none, which asks as before.
pub(super) fn plan_left_line(plan: &Value, now: i64) -> Option<String> {
    let ends = plan["until"].as_str().and_then(unix)?;
    Some(format!("{} left to answer.", time_left(ends - now)))
}

/// The time left until an ISO time from the service, lower case: "about 30
/// minutes". `None` for one this version can't read.
pub(super) fn left_until(iso: &str) -> Option<String> {
    Some(time_left(unix(iso)? - now()).to_lowercase())
}

/// "About 4 minutes left for Chrome to begin it." while a journey waits for
/// Chrome, from the service's `chromeUntil`, at `now` (seconds since 1970).
/// `None` from a service that sends none, or once it is past.
pub(super) fn begin_line(v: &Value, now: i64) -> Option<String> {
    let ends = v["chromeUntil"].as_str().and_then(unix).filter(|ends| *ends > now)?;
    Some(format!("{} left for Chrome to begin it.", time_left(ends - now)))
}

/// Seconds since 1970, now.
pub(super) fn now() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64)
}

/// Whether a need holds the journey until the person answers it from here.
/// One that waits in Chrome doesn't: Chrome may still go on.
pub(super) fn holds(need: &Need) -> bool {
    !matches!(need, Need::Elsewhere)
}

/// A Yes or No the service gave no `q`: it can be answered only in Chrome's
/// side panel, so it is never asked here and no answer to it is sent.
fn in_chrome() -> String {
    super::lines::said("answer", "answer-in-chrome")
}

/// Whether the person's extension, at its last check-in, said it can't act
/// on answers given outside Chrome (`chrome.grants: false`): every release
/// before grants. Absent is not false: an older service never says.
pub(super) fn chrome_only(v: &Value) -> bool {
    v["chrome"]["grants"] == false
}

/// "Ana", or "The persona" when the service named no one.
fn who(name: Option<&str>) -> &str {
    name.unwrap_or("The persona")
}

/// What a step that can't be undone does, said the same in the plan and when
/// asked: "can't be undone: it pays". `None` for a kind that undoes nothing
/// (going to another site), so nothing is said.
fn undone(kind: Option<&str>) -> Option<String> {
    let what = match kind {
        Some("delete") => ": it deletes something",
        Some("pay") => ": it pays",
        Some("send") => ": it sends something",
        Some(_) => return None,
        None => "",
    };
    Some(format!("can't be undone{what}"))
}

/// The plan, one short line a step, the ones that can't be undone marked.
pub(super) fn plan_lines(steps: &[PlanStep], say: &Say) -> Vec<String> {
    steps
        .iter()
        .enumerate()
        .map(|(i, s)| {
            let n = say.dim(&format!("{:>2}", i + 1));
            let mark = match undone(s.kind.as_deref()).filter(|_| s.risky) {
                Some(undone) => format!("  {}", say.yellow(&format!("({undone})"))),
                None => String::new(),
            };
            format!("  {n}  {}{mark}", s.text)
        })
        .collect()
}

/// The question a Yes or No puts: who, the question as the service sent it
/// (already worded as what the persona would do), and what the step does.
fn question_line(name: Option<&str>, question: &str, step: Option<u64>, ask: &str) -> String {
    let at = step.map_or(String::new(), |n| format!(" (step {n})"));
    let does = undone(Some(ask)).map_or(String::new(), |u| format!(" {}.", u.replacen("can't", "Can't", 1)));
    format!("{} wants to: {}{at}.{does}", who(name), question.trim_end_matches('.'))
}

/// The line for a sign-in, without its end: the person signs in themselves, never here.
fn sign_in_line(name: Option<&str>, host: &str) -> String {
    format!("{} is at the sign-in on {host}. Sign in yourself in that Chrome tab", who(name))
}

/// The lines that say what the journey waits for and the commands that
/// answer it, for when nobody is at this terminal to ask. An extension that
/// takes answers only in Chrome ([`chrome_only`]) is answered there.
pub(super) fn waiting_lines(need: &Need, id: &str, name: Option<&str>, chrome_only: bool, say: &Say, io: &Io) -> Vec<String> {
    let cmd = |rest: &str| crate::next_step::command(&io.env, &format!("journeys answer {id} {rest}"));
    let mut lines = match need {
        Need::Answer { question, step, ask, .. } if chrome_only => vec![
            format!("Waiting for you: {}", question_line(name, question, *step, ask)),
            super::old_extension(),
        ],
        Need::Answer { question, step, ask, q: None, .. } => vec![
            format!("Waiting for you: {}", question_line(name, question, *step, ask)),
            in_chrome(),
        ],
        Need::Answer { question, step, ask, .. } => vec![
            format!("Waiting for you: {}", question_line(name, question, *step, ask)),
            format!("Answer with `{}` or `{}`.", cmd("yes"), cmd("no")),
        ],
        Need::SignIn { host, remote: true, .. } => vec![
            format!("Waiting for you: {}.", sign_in_line(name, host)),
            format!("Then go on with `{}`.", cmd("continue")),
        ],
        // An extension that can't go on from here: one too old for this journey.
        Need::SignIn { host, remote: false, .. } => vec![
            format!("Waiting for you: {}.", sign_in_line(name, host)),
            super::old_extension(),
        ],
        Need::Plan { steps, .. } => {
            let mut lines = vec![format!("Waiting for you: {} will do this, and some of it can't be undone:", who(name))];
            lines.extend(plan_lines(steps, say));
            lines.push(format!("Start it with `{}`, or call it off with `{}`.", cmd("yes"), cmd("no")));
            lines
        }
        Need::Elsewhere => vec!["It's waiting on you in Chrome, on the journey's page.".into()],
    };
    lines.extend(left_line(need, now()));
    lines
}

/// The answer a reply at the prompt gives, `None` for no answer (left for
/// later). A question or a plan takes yes or no; a sign-in goes on with
/// Enter, whatever was typed (never kept or sent).
fn reply(need: &Need, typed: &str) -> Option<Value> {
    if matches!(need, Need::SignIn { .. }) {
        return Some(json!({ "answer": "continue" }));
    }
    yes_or_no(typed).map(|yes| with_q(json!({ "answer": if yes { "yes" } else { "no" } }), need))
}

/// The service's `q` for the Yes or No a need stands on, if it sent one.
fn q_of(need: &Need) -> Option<&str> {
    match need {
        Need::Answer { q, .. } | Need::Plan { q, .. } => q.as_deref(),
        _ => None,
    }
}

/// A yes or no, naming the question it answers by its `q` when there is one.
fn with_q(mut body: Value, need: &Need) -> Value {
    if let Some(q) = q_of(need).filter(|_| matches!(body["answer"].as_str(), Some("yes" | "no"))) {
        body["q"] = q.into();
    }
    body
}

/// `Some(true)` for y or yes, `Some(false)` for n or no, else `None`.
pub(super) fn yes_or_no(typed: &str) -> Option<bool> {
    match typed.trim().to_ascii_lowercase().as_str() {
        "y" | "yes" => Some(true),
        "n" | "no" => Some(false),
        _ => None,
    }
}

/// What the person types at this terminal, read on a thread of its own so
/// the journey is still followed while a question is open.
fn lines() -> &'static Mutex<mpsc::Receiver<String>> {
    static LINES: OnceLock<Mutex<mpsc::Receiver<String>>> = OnceLock::new();
    LINES.get_or_init(|| {
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            for line in std::io::stdin().lock().lines().map_while(Result::ok) {
                if tx.send(line).is_err() {
                    break;
                }
            }
        });
        Mutex::new(rx)
    })
}

/// A line typed since the last look, if any.
pub(super) fn typed() -> Option<String> {
    lines().lock().ok()?.try_recv().ok()
}

/// The next line typed, waited for; `None` once input is closed (Ctrl-D) or
/// on Ctrl-C, which never read as a yes.
pub(super) fn next_line(ctrl_c: fn() -> bool) -> Option<String> {
    let rx = lines().lock().ok()?;
    loop {
        if ctrl_c() {
            return None;
        }
        match rx.recv_timeout(Duration::from_millis(100)) {
            Ok(line) => return Some(line),
            Err(mpsc::RecvTimeoutError::Timeout) => continue,
            Err(mpsc::RecvTimeoutError::Disconnected) => return None,
        }
    }
}

/// Drops whatever was typed for a question that is no longer open, a reply
/// typed in part included, so it can't answer the next one.
pub(super) fn forget() {
    #[cfg(unix)]
    // SAFETY: tcflush on stdin only discards unread terminal input.
    unsafe {
        libc::tcflush(libc::STDIN_FILENO, libc::TCIFLUSH);
    }
    while typed().is_some() {}
}

/// Whether a need is asked at this terminal: one that waits in Chrome, a
/// sign-in only Chrome can go on from, or a question an extension takes only
/// in Chrome is said instead ([`waiting_lines`]).
pub(super) fn asked_here(need: &Need, chrome_only: bool) -> bool {
    match need {
        Need::Answer { q, .. } => !chrome_only && q.is_some(),
        Need::SignIn { remote, .. } => *remote,
        Need::Plan { .. } => true,
        Need::Elsewhere => false,
    }
}

/// Puts the question to the person at this terminal; their reply is read
/// with [`typed`] while the journey is still followed. Anything typed
/// before the question is dropped.
pub(super) fn open(need: &Need, name: Option<&str>, say: &Say, io: &mut Io) {
    forget();
    let question = match need {
        Need::Answer { question, step, ask, .. } => format!("{} Allow? [y/n]: ", question_line(name, question, *step, ask)),
        Need::SignIn { host, .. } => format!("{}, then press Enter here. ", sign_in_line(name, host)),
        Need::Plan { steps, .. } => {
            say.out(io, &format!("{} will do this, and some of it can't be undone:", who(name)));
            for line in plan_lines(steps, say) {
                say.out(io, &line);
            }
            "Start it? [y/n]: ".into()
        }
        Need::Elsewhere => return,
    };
    if let Some(line) = left_line(need, now()) {
        say.out(io, &line);
    }
    io.out(&question);
    let _ = std::io::Write::flush(&mut io.stdout);
}

/// Sends what the person typed, within `left` of the watch. Nothing (or
/// anything else) leaves it for later: Chrome can still be answered. An
/// answer the service won't take is said and the journey followed on; only a
/// sign-in it won't take ends it.
#[allow(clippy::too_many_arguments)]
pub(super) fn settle(
    need: &Need,
    typed: &str,
    left: Duration,
    id: &str,
    door: &mut Door,
    ctx: &Ctx,
    say: &Say,
    io: &mut Io,
) -> Result<(), Stop> {
    let Some(body) = reply(need, typed) else {
        let cmd = |rest: &str| crate::next_step::command(&io.env, &format!("journeys answer {id} {rest}"));
        say.out(io, &format!("Left for now. Answer later with `{}` or `{}`.", cmd("yes"), cmd("no")));
        return Ok(());
    };
    match send(door, id, &body, left) {
        Ok(answer) => say.out(io, &taken(&answer, &body)),
        // Ended meanwhile: the result that follows says why.
        Err(Stop::Said("nothing-needed", _)) if ended_meanwhile(door, id).is_some() => say.out(io, &too_late_line()),
        Err(Stop::Said("nothing-needed", _)) => say.out(io, "Already answered."),
        // Chrome moved on to another question: the one open now is asked at the next read.
        Err(Stop::Said("question-changed", _)) => say.out(io, "That question changed before the answer got there."),
        Err(Stop::Said("not-started", _)) => say.out(io, "That didn't go through. Answer again when it asks."),
        Err(stop @ Stop::SignIn(_)) => return Err(stop),
        Err(stop) => say.out(io, &stop.line(ctx)),
    }
    Ok(())
}

/// `journeys answer`: reads what the journey stands on first, says which
/// question the answer is for and names it by its `q`, then sends the answer
/// and says it was taken. A read that fails sends it as before. If the
/// question changed meanwhile, the one open now is said, with the commands
/// that answer it, exit 3. One that came after the journey ended says so,
/// and how it ended, exit 2.
pub(super) fn command(id: &str, body: Value, door: &mut Door, say: &Say, io: &mut Io) -> Result<i32, Stop> {
    door.within(SEND);
    let read = door.session.get(&format!("{JOURNEYS}/{id}")).ok();
    let body = match read.as_ref().and_then(need_of) {
        // A Yes or No with no `q` is answered in Chrome only: nothing is sent.
        Some((Need::Answer { q: None, .. }, _)) if matches!(body["answer"].as_str(), Some("yes" | "no")) => {
            return Err(Stop::Said("answer-in-chrome", in_chrome()));
        }
        Some((need, _)) => {
            let name = read.as_ref().and_then(super::persona_of).map(|(n, _)| n);
            if let Some(line) = answering_line(&need, name.as_deref()) {
                say.info(io, &line);
            }
            with_q(body, &need)
        }
        None => body,
    };
    let answer = match send(door, id, &body, SEND) {
        Err(Stop::Said("question-changed", line)) => return changed(id, line, door, say, io),
        Err(Stop::Said("nothing-needed", line)) => {
            return Err(match ended_meanwhile(door, id) {
                Some(now) => Stop::Said("ended", too_late(&now, id, &door.env)),
                None => Stop::Said("nothing-needed", line),
            })
        }
        sent => sent?,
    };
    if say.json {
        say.out(io, &answer.to_string());
    }
    say.info(io, &taken(&answer, &body));
    Ok(0)
}

/// An answer that came after the journey ended: the table's `answer` row.
fn too_late_line() -> String {
    super::lines::line("answer", "ended", "cli-no-status", &[]).unwrap_or_default()
}

/// The journey, read again after an answer it had no use for, when it has
/// ended: the service's refusal can't say whether it ended or moved on.
fn ended_meanwhile(door: &mut Door, id: &str) -> Option<Value> {
    door.within(SEND);
    let now = door.session.get(&format!("{JOURNEYS}/{id}")).ok()?;
    now["state"].as_str().is_some_and(|s| super::ENDED.contains(&s)).then_some(now)
}

/// `journeys answer` after the journey ended: that it ended, how, and
/// where its result says the rest.
fn too_late(now: &Value, id: &str, env: &HashMap<String, String>) -> String {
    let status = crate::next_step::command(env, &format!("journeys status {id}"));
    let how = match (now["state"].as_str(), now["error"].as_str()) {
        (Some("done"), _) => "finished",
        (Some("cancelled"), _) => "been stopped",
        // The table's row names the wait, from its facts.
        (_, Some("held-too-long")) => {
            return super::lines::line("answer", "ended", "cli-held-too-long", &[("status", &status)]).unwrap_or_default();
        }
        (_, Some("unanswered")) => "ended because a question went unanswered",
        _ => "ended",
    };
    super::lines::line("answer", "ended", "cli", &[("how", how), ("status", &status)]).unwrap_or_default()
}

/// The question an answer from `journeys answer` is for.
fn answering_line(need: &Need, name: Option<&str>) -> Option<String> {
    match need {
        Need::Answer { question, step, ask, .. } => Some(format!("Answering: {}", question_line(name, question, *step, ask))),
        Need::Plan { .. } => Some(match name {
            Some(name) => format!("Answering whether {name}'s plan starts."),
            None => "Answering whether the plan starts.".into(),
        }),
        _ => None,
    }
}

/// `journeys answer` to a question that changed: the one open now and the
/// commands that answer it, exit 3, as a journey waiting on the person.
fn changed(id: &str, line: String, door: &mut Door, say: &Say, io: &mut Io) -> Result<i32, Stop> {
    door.within(SEND);
    let now = door.session.get(&format!("{JOURNEYS}/{id}")).map_err(|e| super::stop_of(e, &door.env))?;
    let needs = now.get("needs").cloned().unwrap_or(Value::Null);
    if say.json {
        say.out(io, &json!({ "id": id, "state": now["state"], "error": "question-changed", "needs": needs }).to_string());
    }
    say.info(io, &line);
    if let Some((need, _)) = need_of(&now) {
        let name = super::persona_of(&now).map(|(n, _)| n);
        for line in waiting_lines(&need, id, name.as_deref(), chrome_only(&now), say, io) {
            say.info(io, &line);
        }
    }
    Ok(3)
}

/// What was taken, from the service's `answered` (else what was sent).
fn taken(answer: &Value, sent: &Value) -> String {
    let value = answer["answered"]["value"].as_str().or_else(|| sent["answer"].as_str()).unwrap_or("");
    match (answer["answered"]["kind"].as_str().unwrap_or(""), value) {
        (_, _) if answer["chrome"]["grants"] == false => format!("Noted, but your extension can't take answers from here. {}", super::old_extension()),
        // The question was answered before: what was kept, which may not be what was sent now.
        (_, "yes" | "no") if answer["answered"]["already"] == true => format!("Already answered: {value}."),
        ("plan", "yes") => "Said yes. It starts now.".into(),
        ("plan", _) => "Said no. Nothing ran.".into(),
        (_, "continue") => "Going on.".into(),
        (_, "yes") => "Said yes. The journey goes on.".into(),
        // Going to another site: the journey ends there rather than carry on without it.
        _ if answer["answered"]["ask"] == "go" => "Said no. The journey ends here.".into(),
        _ => "Said no. The journey goes on without it.".into(),
    }
}

/// Says yes to a plan held for it, which the person already said yes to;
/// one answered meanwhile (on their Loop) is taken as it stands.
pub(super) fn confirm_plan(door: &mut Door, id: &str, q: Option<&str>) -> Result<(), Stop> {
    let mut body = json!({ "answer": "yes" });
    if let Some(q) = q {
        body["q"] = q.into();
    }
    match send(door, id, &body, SEND) {
        Ok(_) | Err(Stop::Said("nothing-needed", _)) => Ok(()),
        Err(stop) => Err(stop),
    }
}

/// The most an answer, and the read after a bare 404, may take together.
const SEND: Duration = Duration::from_secs(10);

/// `POST /cli/v1/journeys/<id>/answer`, each refusal with its own line, all
/// within `left` (at most [`SEND`]). A bare 404 is journeys being off, or a
/// service without this route: the journey's own read tells which.
fn send(door: &mut Door, id: &str, body: &Value, left: Duration) -> Result<Value, Stop> {
    let by = Instant::now() + left.min(SEND);
    door.within(by.saturating_duration_since(Instant::now()));
    let url = format!("{}{JOURNEYS}/{id}/answer", door.account.issuer);
    let sent = door.session.call(|client, token| client.post_json(&url, token, body.clone()));
    let code = match sent {
        Ok(v) => return Ok(v),
        Err(SessionError::Api(ApiError::Status { status: 400 | 404 | 409 | 412 | 422, code: Some(code), .. })) => code,
        // The answer couldn't be kept just now: nothing to do with personas, and worth one more go.
        Err(SessionError::Api(ApiError::Status { status: 503, code: Some(code), .. })) if code == "not-started" => {
            return Err(Stop::Said("not-started", super::lines::said("answer", "not-started")));
        }
        Err(SessionError::Api(ApiError::Status { status: 404, code: None, .. })) => {
            door.within(by.saturating_duration_since(Instant::now()));
            return match door.session.get(&format!("{JOURNEYS}/{id}")) {
                Ok(_) => Err(Stop::Said("not-built", super::lines::said("answer", "not-built"))),
                Err(e) => Err(super::stop_of(e, &door.env)),
            };
        }
        Err(e) => return Err(super::stop_of(e, &door.env)),
    };
    let status_cmd = crate::next_step::command(&door.env, &format!("journeys status {id}"));
    let said = |code: &str| super::lines::line("answer", code, "cli", &[("status", &status_cmd)]).unwrap_or_default();
    Err(match code.as_str() {
        "nothing-needed" => Stop::Said("nothing-needed", said("nothing-needed")),
        "no-outing" => Stop::Said("no-outing", super::no_outing()),
        "bad-request" => Stop::Said("bad-request", said("bad-request")),
        "question-changed" => Stop::Said("question-changed", said("question-changed")),
        "answer-in-chrome" => Stop::Said("answer-in-chrome", in_chrome()),
        _ => Stop::Unknown,
    })
}

/// One line on whether the person's Chrome is there, from `chrome` (or the
/// start answer's older `extension`); `None` when the service sent neither.
/// Not connected with no extension signed in is no extension set up; signed
/// in and seen before, the extension hasn't checked in lately, which may be
/// Chrome closed, the extension off or removed, or signed in with another
/// account.
pub(super) fn chrome_line(v: &Value) -> Option<String> {
    let (connected, seen, grants) = match v.get("chrome").filter(|c| c.is_object()) {
        Some(c) => (c["connected"].as_bool()?, c["seenAt"].as_str(), c["grants"].as_bool()),
        None => {
            let e = v.get("extension").filter(|e| e.is_object())?;
            (e["signedIn"] == true && e["online"] == true, e["seenAt"].as_str(), None)
        }
    };
    let missing = no_extension(v);
    let seen = seen.and_then(ago).map_or(String::new(), |ago| format!("last seen {ago}"));
    Some(match (connected, grants) {
        (true, Some(false)) => super::old_extension(),
        (true, _) if seen.is_empty() => "Chrome is connected.".into(),
        (true, _) => format!("Chrome is connected, {seen}."),
        (false, _) if missing => super::no_extension(),
        (false, _) => format!(
            "Your Impeccable extension hasn't checked in from Chrome lately{}, so the journey can't begin yet. Open Chrome, and check Impeccable is installed and on at chrome://extensions and signed in with this same account. Then it begins on its own. This waits five minutes.",
            if seen.is_empty() { String::new() } else { format!(" ({seen})") }
        ),
    })
}

/// Whether no Impeccable extension is signed in for this account: not
/// connected and either never seen (the service keeps when it was last seen)
/// or sent `install` (the service's word that none is signed in now, as
/// after a sign-out), or, from an older service, not signed in.
pub(super) fn no_extension(v: &Value) -> bool {
    match v.get("chrome").filter(|c| c.is_object()) {
        Some(c) => c["connected"] == false && (!c["seenAt"].is_string() || v["install"].is_string()),
        None => v.get("extension").is_some_and(|e| e.is_object() && e["signedIn"] != true),
    }
}

/// Why Chrome never took a journey that failed `no-browser`, from `why`: the
/// `cli` line of its `chrome` row.
pub(super) fn why_line(why: &str) -> Option<String> {
    super::lines::line("chrome", why, "cli", &[])
}

/// Why Chrome never took a journey this command stopped waiting for, from
/// the last read's `chrome`, in [`why_line`]'s words. `None` when the
/// service didn't say: the general line says that.
pub(super) fn gave_up_line(v: &Value) -> Option<String> {
    let chrome = v.get("chrome").filter(|c| c.is_object())?;
    match (chrome["connected"] == true, chrome["grants"] == false) {
        (true, true) => Some(super::old_extension()),
        (true, false) => why_line("not-picked-up"),
        (false, _) if no_extension(v) => why_line("no-extension"),
        (false, _) => why_line("extension-offline"),
    }
}

/// Whether Chrome starts this journey by itself once it isn't walking
/// another one: the service says the journey carries the person's allow
/// (`allowed: true`), to a Chrome that is connected and acts on grants, and
/// it waits on nobody. Without `allowed` (an older service, or a journey
/// Chrome won't start by itself) it is `false`: the two can't be told apart.
pub(super) fn starts_by_itself(v: &Value) -> bool {
    v["allowed"] == true
        && v["chrome"]["connected"] == true
        && v["chrome"]["grants"] == true
        && v.get("needs").is_none()
}

/// "20s ago", "3m ago", "2h ago", "4d ago" from an ISO time in UTC.
fn ago(iso: &str) -> Option<String> {
    let now = SystemTime::now().duration_since(UNIX_EPOCH).ok()?.as_secs() as i64;
    let s = (now - unix(iso)?).max(0);
    Some(match s {
        0..=59 => format!("{s}s ago"),
        60..=3599 => format!("{}m ago", s / 60),
        3600..=86399 => format!("{}h ago", s / 3600),
        _ => format!("{}d ago", s / 86400),
    })
}

/// Seconds since 1970 for `YYYY-MM-DDTHH:MM:SS[.fff]Z`.
pub(super) fn unix(iso: &str) -> Option<i64> {
    let n = |r: std::ops::Range<usize>| iso.get(r)?.parse::<i64>().ok();
    if !iso.ends_with('Z') || iso.get(4..5)? != "-" || iso.get(10..11)? != "T" {
        return None;
    }
    let (y, m, d) = (n(0..4)?, n(5..7)?, n(8..10)?);
    let (y, m) = if m <= 2 { (y - 1, m + 9) } else { (y, m - 3) };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + (153 * m + 2) / 5 + d - 1;
    let days = era * 146097 + doe - 719468;
    Some(days * 86400 + n(11..13)? * 3600 + n(14..16)? * 60 + n(17..19)?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_no_says_the_journey_goes_on_only_when_it_does() {
        // Catches: a journey said to go on after a no to another site, which ends it, or said to end after any other no.
        let said = |ask: Value| taken(&json!({ "answered": ask }), &json!({ "answer": "no" }));
        let (go, step) = (said(json!({ "kind": "answer", "value": "no", "ask": "go" })), said(json!({ "kind": "answer", "value": "no" })));
        assert_eq!([go.contains("goes on"), step.contains("goes on")], [false, true]);
    }

    #[test]
    fn the_time_left_is_said_from_the_earliest_deadline_the_service_sent() {
        // Catches: the question's own five minutes said when the journey's waiting time runs out first, a limit
        // typed into the line instead of read from the deadline, and a line from a service that sends none.
        let need = |n: Value| need_of(&json!({ "needs": n })).unwrap().0;
        let at = |iso: &str| unix(iso).unwrap();
        let question = need(json!({ "kind": "answer", "question": "Pay", "q": "q1", "since": "2026-12-21T10:00:00.000Z",
            "until": "2026-12-21T10:05:00.000Z", "journeyUntil": "2026-12-21T10:03:00.000Z" }));
        let sign_in = need(json!({ "kind": "sign-in", "origin": "https://shop.example", "until": "2026-12-21T10:10:00.000Z" }));
        let plan = need(json!({ "kind": "plan", "plan": [{ "text": "Pay", "risky": true }], "until": "2026-12-21T10:05:00.000Z" }));
        let older = need(json!({ "kind": "answer", "question": "Pay", "q": "q1" }));
        assert_eq!(
            [
                left_line(&question, at("2026-12-21T10:00:20Z")),
                left_line(&sign_in, at("2026-12-21T10:09:30Z")),
                left_line(&plan, at("2026-12-21T10:04:00Z")),
                left_line(&older, at("2026-12-21T10:00:20Z")),
            ],
            [
                Some("About 3 minutes left to answer.".into()),
                Some("Less than a minute left to sign in.".into()),
                Some("About 1 minute left to answer.".into()),
                None,
            ]
        );
    }

    #[test]
    fn a_plan_asked_before_it_starts_says_its_time_left() {
        // Catches: the prompt for a plan held for its yes saying nothing of the time its id still works, a limit
        // typed in where the service sent `plan.until`, and a line from a service that sends none.
        let plan = json!({ "id": "plan-7", "until": "2026-12-21T10:30:00.000Z" });
        let at = |iso: &str| unix(iso).unwrap();
        assert_eq!(
            [
                plan_left_line(&plan, at("2026-12-21T10:01:10Z")),
                plan_left_line(&plan, at("2026-12-21T10:29:40Z")),
                plan_left_line(&json!({ "id": "plan-7" }), at("2026-12-21T10:01:10Z")),
            ],
            [Some("About 29 minutes left to answer.".into()), Some("Less than a minute left to answer.".into()), None]
        );
    }

    #[test]
    fn the_wait_for_chrome_says_its_time_left_until_it_is_past() {
        // Catches: a limit typed in where the service sent when Chrome's wait ends, and a line still said once it's past
        // or from a service that sends none.
        let waiting = json!({ "state": "waiting_for_browser", "chromeUntil": "2026-12-21T10:05:00.000Z" });
        let at = |iso: &str| unix(iso).unwrap();
        assert_eq!(
            [
                begin_line(&waiting, at("2026-12-21T10:01:10Z")),
                begin_line(&waiting, at("2026-12-21T10:04:40Z")),
                begin_line(&waiting, at("2026-12-21T10:05:00Z")),
                begin_line(&json!({ "state": "waiting_for_browser" }), at("2026-12-21T10:01:10Z")),
            ],
            [Some("About 4 minutes left for Chrome to begin it.".into()), Some("Less than a minute left for Chrome to begin it.".into()), None, None]
        );
    }

    #[test]
    fn a_yes_or_no_with_no_q_is_never_asked_at_the_terminal() {
        // Catches: the follow prompt opening for a question the service can take only from Chrome's side panel.
        let with = |q: Option<&str>| Need::Answer { question: "Send".into(), step: Some(2), ask: "send".into(), q: q.map(str::to_string), ends: None };
        assert_eq!([asked_here(&with(Some("q-send-0001")), false), asked_here(&with(None), false)], [true, false]);
    }

    #[test]
    fn a_reply_at_the_prompt_is_an_answer_only_when_it_says_one() {
        // Catches: Enter (or a typo) saying yes to a risky step or a plan, or what was typed at a sign-in being sent.
        let question = Need::Answer { question: "Submit \"Pay\"".into(), step: Some(4), ask: "pay".into(), q: None, ends: None };
        let plan = Need::Plan { steps: vec![], q: None, ends: None };
        let sign_in = Need::SignIn { host: "shop.example".into(), remote: true, ends: None };
        assert_eq!(reply(&question, "yes"), Some(json!({ "answer": "yes" })));
        assert_eq!(reply(&plan, "N\n"), Some(json!({ "answer": "no" })));
        for typed in ["", "\n", "sure", "always"] {
            assert_eq!(reply(&question, typed), None, "{typed:?}");
            assert_eq!(reply(&plan, typed), None, "{typed:?}");
        }
        assert_eq!(reply(&sign_in, "hunter2"), Some(json!({ "answer": "continue" })));
        // A yes or no names its question by the service's `q`, when it sent one.
        let named = Need::Answer { question: "Submit \"Pay\"".into(), step: Some(4), ask: "pay".into(), q: Some("q1".into()), ends: None };
        let plan_q = Need::Plan { steps: vec![], q: Some("q2".into()), ends: None };
        assert_eq!(reply(&named, "n"), Some(json!({ "answer": "no", "q": "q1" })));
        assert_eq!(reply(&plan_q, "y"), Some(json!({ "answer": "yes", "q": "q2" })));
    }

    #[test]
    fn a_risky_question_is_said_once_and_as_its_plan_step_says_it() {
        // Catches: the service's question wrapped in a second verb ("wants to press “Submit "Pay"”"), and the
        // question and the plan saying different things for the same step.
        let say = Say { json: false, color: false, steps: false, ask: true };
        for kind in ["delete", "pay", "send"] {
            let line = question_line(Some("Mira"), "Submit \"Pay\"", Some(4), kind);
            let plan = plan_lines(&[PlanStep { text: "Pay".into(), risky: true, kind: Some(kind.into()) }], &say).concat();
            let undone = undone(Some(kind)).unwrap();
            assert_eq!(line.matches("Submit \"Pay\"").count(), 1, "{line}");
            assert!(!line.contains('“') && !line.contains("press"), "{line}");
            assert!(line.to_lowercase().contains(&undone) && plan.contains(&undone), "{line} / {plan}");
        }
        // Going to another site undoes nothing, so nothing is said about it.
        assert!(!question_line(None, "Continue on https://shop.example", None, "go").contains("undone"));
    }

    #[test]
    fn a_time_from_the_service_reads_as_seconds_since_1970() {
        // Catches: "last seen" counting from the wrong day, which would call a live Chrome stale.
        assert_eq!(unix("1970-01-01T00:00:00Z"), Some(0));
        assert_eq!(unix("2026-12-14T11:31:32.000Z"), Some(1_797_247_892));
        assert_eq!(unix("2026-12-14 11:31"), None);
    }
}
