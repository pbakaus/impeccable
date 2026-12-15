//! What a journey waits for the person to say, answered from the terminal:
//! a site Chrome may open (`journeys allow`) or a Yes or No Chrome stands on
//! before a risky step (`journeys answer`), and whether Chrome is there at
//! all. A terminal start has no plan to confirm: each risky step is asked.
//!
//! The service sends `needs` while a journey waits on the person, `chrome`
//! for a Chrome journey, and `allowed` while Chrome starts it by itself once
//! free; all are optional, so an older service simply never asks. Answers go
//! to `POST /cli/v1/journeys/<id>/answer`.
use super::{plain, Ctx, Door, Say, Stop, JOURNEYS};
use crate::http::ApiError;
use crate::session::SessionError;
use impeccable_common::Io;
use serde_json::{json, Value};
use std::io::BufRead;
use std::sync::{mpsc, Mutex, OnceLock};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

/// What a journey waits for, from the answer's `needs`.
pub(super) enum Need {
    /// Chrome may not open `origin` until the person says so.
    Site { origin: String },
    /// The exact Yes or No question Chrome stands on.
    Answer { question: String },
}

/// The need the answer carries, with a key that tells one need from the
/// next; `None` when there is none, or one this version can't read.
pub(super) fn need_of(v: &Value) -> Option<(Need, String)> {
    let n = v.get("needs")?;
    let key = format!("{}|{}|{}|{}", n["kind"], n["since"], n["step"], n["question"]);
    let need = match n["kind"].as_str()? {
"site" => Need::Site { origin: plain(n["origin"].as_str()?) },
        "answer" => Need::Answer { question: plain(n["question"].as_str()?) },
        _ => return None,
    };
    Some((need, key))
}

/// How long a site need may stand before a script stops waiting for it:
/// until then Chrome may start the journey by itself, on a site the person
/// always allows.
const SITE_GRACE: Duration = Duration::from_secs(45);

/// Whether a need holds the journey until the person answers. A Yes or No
/// always does; a site only once Chrome is asking (`asked`), or after
/// [`SITE_GRACE`] (by the need's `since`, else by `seen`, how long this
/// command has seen it).
pub(super) fn holds(v: &Value, seen: Duration) -> bool {
    let n = &v["needs"];
    if n["kind"] != "site" || n["asked"] == true {
        return true;
    }
    let now = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64);
    let age = n["since"].as_str().and_then(unix).map_or(0, |t| (now - t).max(0) as u64);
    Duration::from_secs(age).max(seen) >= SITE_GRACE
}

/// Whether the person's extension, at its last check-in, said it can't act
/// on answers given outside Chrome (`chrome.grants: false`): every release
/// before grants. Absent is not false: an older service never says.
pub(super) fn chrome_only(v: &Value) -> bool {
    v["chrome"]["grants"] == false
}

/// The lines that say what the journey waits for and the commands that
/// answer it, for when nobody is at this terminal to ask. An extension that
/// takes answers only in Chrome ([`chrome_only`]) is answered there.
pub(super) fn waiting_lines(need: &Need, id: &str, chrome_only: bool, io: &Io) -> Vec<String> {
    let cmd = |rest: &str| crate::next_step::command(&io.env, &format!("journeys {rest}"));
    match need {
        Need::Site { origin } if chrome_only => vec![
            format!("Waiting for you: Chrome needs your OK to open {origin}."),
            "This version of the extension takes it only in Chrome: press Start on the journey's page there.".into(),
        ],
        Need::Answer { question } if chrome_only => vec![
            format!("Waiting for you: Chrome asks “{question}”."),
            "This version of the extension takes the answer only in Chrome: answer it there.".into(),
        ],
        Need::Site { origin } => vec![
            format!("Waiting for you: Chrome needs your OK to open {origin}."),
            format!(
                "Allow it with `{}` (or `{}` for every journey there), or call it off with `{}`.",
                cmd(&format!("allow {id}")),
                cmd(&format!("allow {id} --always")),
                cmd(&format!("allow {id} --no")),
            ),
        ],
        Need::Answer { question } => vec![
            format!("Waiting for you: Chrome asks “{question}”."),
            format!("Answer with `{}` or `{}`.", cmd(&format!("answer {id} yes")), cmd(&format!("answer {id} no"))),
        ],
    }
}

/// The answer a reply at the prompt gives, `None` for no answer (left for
/// later). A site takes once, always or no; a question yes or no.
fn reply(need: &Need, typed: &str) -> Option<Value> {
    let typed = typed.trim().to_ascii_lowercase();
    match (need, typed.as_str()) {
        (Need::Site { .. }, "y" | "yes" | "once") => Some(json!({ "allow": "once" })),
        (Need::Site { .. }, "a" | "always") => Some(json!({ "allow": "always" })),
        (Need::Site { .. }, "n" | "no") => Some(json!({ "allow": "no" })),
        (Need::Site { .. }, _) => None,
        (Need::Answer { .. }, "y" | "yes") => Some(json!({ "answer": "yes" })),
        (Need::Answer { .. }, "n" | "no") => Some(json!({ "answer": "no" })),
        (Need::Answer { .. }, _) => None,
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

/// Puts the question to the person at this terminal; their reply is read
/// with [`typed`] while the journey is still followed. Anything typed
/// before the question is dropped.
pub(super) fn open(need: &Need, io: &mut Io) {
    forget();
    let question = match need {
        Need::Site { origin } => format!("Let Chrome open {origin} for this journey? [y] once / [a] always / [n] no: "),
        Need::Answer { question } => format!("Chrome asks “{question}”. Yes? [y/n]: "),
    };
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
        let cmd = |rest: String| crate::next_step::command(&io.env, &format!("journeys {rest}"));
        let later = match need {
            Need::Site { .. } => format!("`{}`", cmd(format!("allow {id}"))),
            Need::Answer { .. } => format!("`{}` or `{}`", cmd(format!("answer {id} yes")), cmd(format!("answer {id} no"))),
        };
        say.out(io, &format!("Left for now. Answer later with {later}, or in Chrome."));
        return Ok(());
    };
    match send(door, id, &body, left) {
        Ok(answer) => say.out(io, &taken(&answer, &body)),
        Err(Stop::Said("nothing-needed", _)) => say.out(io, "Already answered."),
        Err(stop @ Stop::SignIn(_)) => return Err(stop),
        Err(stop) => say.out(io, &stop.line(ctx)),
    }
    Ok(())
}

/// `journeys allow` and `journeys answer`: sends the answer, says it was taken.
pub(super) fn command(id: &str, body: Value, door: &mut Door, say: &Say, io: &mut Io) -> Result<i32, Stop> {
    let answer = send(door, id, &body, SEND)?;
    if say.json {
        say.out(io, &answer.to_string());
    }
    say.info(io, &taken(&answer, &body));
    Ok(0)
}

/// What was taken, from the service's `answered` (else what was sent).
fn taken(answer: &Value, sent: &Value) -> String {
    let value = answer["answered"]["value"]
        .as_str()
        .or_else(|| sent["allow"].as_str())
        .or_else(|| sent["answer"].as_str())
        .unwrap_or("");
    let site = sent.get("allow").is_some();
    match (site, value) {
        (true, "no") => "Called off.".into(),
        (true, _) if answer["chrome"]["grants"] == false => {
            "Allowed. This version of the extension still needs you to press Start on the journey's page.".into()
        }
        (true, "always") => "Allowed from now on. Chrome starts it once it's free.".into(),
        (true, _) => "Allowed for this journey. Chrome starts it once it's free.".into(),
        (false, _) if answer["chrome"]["grants"] == false => {
            "Noted, but this version of the extension takes answers only in Chrome: answer it there.".into()
        }
        (false, "yes") => "Said yes. The journey goes on.".into(),
        (false, _) => "Said no. The journey goes on without it.".into(),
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
        Err(SessionError::Api(ApiError::Status { status: 400 | 404 | 409 | 422, code: Some(code), .. })) => code,
        // The answer couldn't be kept just now: nothing to do with personas, and worth one more go.
        Err(SessionError::Api(ApiError::Status { status: 503, code: Some(code), .. })) if code == "not-started" => {
            return Err(Stop::Said("not-started", "That didn't go through. Try again in a minute.".into()));
        }
        Err(SessionError::Api(ApiError::Status { status: 404, code: None, .. })) => {
            door.within(by.saturating_duration_since(Instant::now()));
            return match door.session.get(&format!("{JOURNEYS}/{id}")) {
                Ok(_) => Err(Stop::Said(
                    "not-built",
                    "Impeccable can't take answers from the terminal yet. Answer in Chrome, on the journey's page.".into(),
                )),
                Err(e) => Err(super::stop_of(e, &door.env)),
            };
        }
        Err(e) => return Err(super::stop_of(e, &door.env)),
    };
    let status_cmd = crate::next_step::command(&door.env, &format!("journeys status {id}"));
    Err(match code.as_str() {
        "nothing-needed" => Stop::Said(
            "nothing-needed",
            format!("That journey isn't waiting on you: it has started, ended, or was answered already. See where it stands with `{status_cmd}`."),
        ),
        "no-outing" => Stop::Said("no-outing", "Impeccable can't find one of your journeys with that id.".into()),
        "own-site" => Stop::Refusal("own-site".into()),
        "bad-request" => Stop::Said("bad-request", "Impeccable couldn't take that answer. Check the command and try again.".into()),
        _ => Stop::Unknown,
    })
}

/// One line on whether the person's Chrome is there, from `chrome` (or the
/// start answer's older `extension`); `None` when the service sent neither.
pub(super) fn chrome_line(v: &Value) -> Option<String> {
    let (connected, seen, grants) = match v.get("chrome").filter(|c| c.is_object()) {
        Some(c) => (c["connected"].as_bool()?, c["seenAt"].as_str(), c["grants"].as_bool()),
        None => {
            let e = v.get("extension").filter(|e| e.is_object())?;
            (e["signedIn"] == true && e["online"] == true, e["seenAt"].as_str(), None)
        }
    };
    let seen = seen.and_then(ago).map_or(String::new(), |ago| format!("last seen {ago}"));
    Some(match (connected, grants) {
        (true, Some(false)) => format!(
            "Chrome is connected{}, but this version of the extension needs you to press Start on the journey's page.",
            if seen.is_empty() { String::new() } else { format!(" ({seen})") }
        ),
        (true, _) if seen.is_empty() => "Chrome is connected.".into(),
        (true, _) => format!("Chrome is connected, {seen}."),
        (false, _) if seen.is_empty() => "Chrome isn't connected: open Chrome and sign in to the Impeccable extension.".into(),
        (false, _) => format!("Chrome isn't connected ({seen}): open Chrome and sign in to the Impeccable extension."),
    })
}

/// Why Chrome never took a journey that failed `no-browser`, from `why`.
pub(super) fn why_line(why: &str) -> Option<&'static str> {
    Some(match why {
        "no-extension" => "Chrome never took the journey: no Impeccable extension was signed in. Sign in to it in Chrome, then run the journey again.",
        "extension-offline" => "Chrome never took the journey: the Impeccable extension didn't check in. Open Chrome, then run the journey again.",
        "site-not-allowed" => "Chrome never took the journey: nobody allowed the site. Run it again with --allow-site, or allow it when asked.",
        "not-picked-up" => "Chrome had the journey but didn't start it. It may have been busy with another one, or the extension needs an update. Run it again.",
        _ => return None,
    })
}

/// Why Chrome never took a journey this command stopped waiting for, from
/// the last read's `chrome` and `needs`, in [`why_line`]'s words. `None`
/// when no Chrome was connected, or the service didn't say: the general
/// line says that.
pub(super) fn gave_up_line(v: &Value) -> Option<&'static str> {
    let chrome = v.get("chrome").filter(|c| c.is_object())?;
    if chrome["connected"] != true {
        return None;
    }
    if chrome["grants"] == false {
        return Some("Chrome never took the journey: this version of the extension needs Start pressed on the journey's page, and nobody pressed it. Run it again and press Start there.");
    }
    why_line(if v["needs"]["kind"] == "site" { "site-not-allowed" } else { "not-picked-up" })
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
fn unix(iso: &str) -> Option<i64> {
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
    fn a_reply_at_the_prompt_is_an_answer_only_when_it_says_one() {
        // Catches: Enter (or a typo) allowing a site or saying yes to a risky step.
        let site = Need::Site { origin: "https://shop.example".into() };
        let question = Need::Answer { question: "Submit \"Pay\"".into() };
        assert_eq!(reply(&site, "a\n"), Some(json!({ "allow": "always" })));
        assert_eq!(reply(&site, "N"), Some(json!({ "allow": "no" })));
        assert_eq!(reply(&question, "yes"), Some(json!({ "answer": "yes" })));
        for typed in ["", "\n", "sure", "always"] {
            assert_eq!(reply(&question, typed), None, "{typed:?}");
        }
        assert_eq!(reply(&site, ""), None);
    }

    #[test]
    fn a_time_from_the_service_reads_as_seconds_since_1970() {
        // Catches: "last seen" counting from the wrong day, which would call a live Chrome stale.
        assert_eq!(unix("1970-01-01T00:00:00Z"), Some(0));
        assert_eq!(unix("2026-12-14T11:31:32.000Z"), Some(1_797_247_892));
        assert_eq!(unix("2026-12-14 11:31"), None);
    }
}
