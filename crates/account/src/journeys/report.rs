//! A journey that has ended, as the terminal and `--json` report it.
//!
//! By default the result leads: how it ended, the task, the persona's answer,
//! the things to fix worst first with each one's fix, why it stopped, the
//! replay and the journey's id. `--steps` adds every step with what the
//! persona said, then their recap, liked and friction lines. `--json` is
//! everything the service sent, as one object.
//!
//! What a newer service adds (`task`, `findings`, `debrief`, `outcome.stop`)
//! is read when it is there and never needed: without `findings` the things
//! to fix are the outcome's issues, as before.
use super::{
    duration, ended, journey_of, on_device, one_line, plain, plural, Ctx, Say, Status, Step,
    MAX_ANSWER,
};
use impeccable_common::Io;
use serde_json::{json, Map, Value};

/// One line of the persona's words while watching or with `--steps`.
pub(super) fn step(say: &Say, io: &mut Io, step: &Step) {
    let n = say.dim(&format!("{:>2}", step.n));
    say.out(io, &format!("  {n}  {}", plain(&step.did)));
    if say.steps {
        let said = one_line(step.said.as_deref().unwrap_or(""), MAX_ANSWER);
        if !said.is_empty() {
            say.out(io, &format!("      “{said}”"));
        }
    }
    if let Some(issue) = &step.issue {
        let issue = say.yellow(&format!("⚠ {}", plain(issue)));
        say.out(io, &format!("      {issue}"));
    }
}

/// Why a journey stopped partway for the page's, the tab's or the person's
/// reason, in the words the journey's page uses. `None` leaves the code to
/// the lines for Impeccable's own failures.
pub(super) fn stopped_line(code: &str) -> Option<&'static str> {
    Some(match code {
        "left-site" => "The page tried to leave the site, so the journey stopped there. Run it again.",
        "tab-closed" => "The journey's tab was closed. Run it again and leave the tab open.",
        "browser-gone" => "The journey's tab was closed, or debugging was cancelled in Chrome. Run it again and leave the tab open.",
        "hub-closed" => "The connection to your Chrome dropped partway through. Run the journey again.",
        "held-too-long" => "The journey was paused or in your hands for more than ten minutes, so it ended. Run it again.",
        "unanswered" => "Nobody answered the persona's Yes or No in Chrome's side panel, so the journey ended. Run it again.",
        "walk-paused" => "The journey paused in Chrome before it could read the page, so it ended. Run it again.",
        _ => return None,
    })
}

/// The object `--json` prints for a journey that has ended: the outcome's
/// fields, then everything else the service sent under its own name (an
/// outcome field keeps the outcome's value), with the steps (a count in the
/// outcome) as `transcript`. `page` only when it is one this CLI may show.
pub(super) fn json(status: &Status, outcome: &Map<String, Value>, page: Option<&str>) -> Value {
    let mut json = outcome.clone();
    for (k, v) in status.raw.as_object().into_iter().flatten() {
        if !["outcome", "steps", "id", "state", "error", "device", "page"].contains(&k.as_str()) {
            json.entry(k.clone()).or_insert_with(|| v.clone());
        }
    }
    let mut json = Value::Object(json);
    json["transcript"] = status.raw.get("steps").cloned().unwrap_or_else(|| json!([]));
    if let Some(page) = page {
        json["page"] = page.into();
    }
    json
}

struct Finding {
    severity: String,
    title: String,
    fix: String,
    step: Option<u64>,
}

/// The journey review's findings, worst first (P1 before P2), when the
/// service sends them; `None` from one that doesn't. A finding without a
/// title is skipped, never the whole read.
fn findings(raw: &Value, outcome: &Map<String, Value>) -> Option<Vec<Finding>> {
    let list = raw.get("findings").or_else(|| outcome.get("findings"))?.as_array()?;
    let text = |f: &Value, k: &str, max: usize| one_line(f[k].as_str().unwrap_or(""), max);
    let mut found: Vec<Finding> = list
        .iter()
        .map(|f| Finding {
            severity: text(f, "severity", 8),
            title: text(f, "title", MAX_ANSWER),
            fix: text(f, "fix", MAX_ANSWER),
            step: f["step"].as_u64(),
        })
        .filter(|f| !f.title.is_empty())
        .collect();
    let rank = |s: &str| {
        s.strip_prefix(['P', 'p'])
            .and_then(|n| n.parse::<u8>().ok())
            .unwrap_or(u8::MAX)
    };
    found.sort_by_key(|f| rank(&f.severity));
    Some(found)
}

/// The outcome's issues, and why the journey stopped apart from them: the
/// service's `outcome.stop`, else (from a service that lists it first among
/// the issues of a journey that didn't get there) a first issue saying the
/// persona left or ran out of time. Said on its own line, never counted.
fn issues_and_stop(outcome: &Map<String, Value>) -> (Vec<Value>, Option<Value>) {
    let mut issues = outcome.get("issues").and_then(Value::as_array).cloned().unwrap_or_default();
    let row = |i: &Value| i["step"].is_u64() && i["what"].is_string();
    if let Some(stop) = outcome.get("stop").filter(|s| row(s)) {
        return (issues, Some(stop.clone()));
    }
    let why = |i: &Value| {
        i["what"]
            .as_str()
            .is_some_and(|w| w.starts_with("Left: ") || w.starts_with("Ran out of time"))
    };
    if outcome.get("finished") != Some(&Value::Bool(true)) && issues.first().is_some_and(why) {
        let stop = issues.remove(0);
        return (issues, Some(stop));
    }
    (issues, None)
}

/// How many things a result has to fix, as the line of several devices
/// counts them: the findings when the service sends them, else the issues.
pub(super) fn to_fix(result: &Value) -> Option<String> {
    let outcome = result.as_object()?;
    match findings(result, outcome) {
        Some(list) if list.is_empty() => Some("nothing to fix".into()),
        Some(list) => Some(things(list.len())),
        None => {
            result.get("issues")?.as_array()?;
            let (issues, _) = issues_and_stop(outcome);
            Some(if issues.is_empty() {
                "no issues".into()
            } else {
                plural(issues.len() as u64, "issue")
            })
        }
    }
}

fn things(n: usize) -> String {
    format!("{n} thing{} to fix", if n == 1 { "" } else { "s" })
}

/// Where an issue was: "step 3 on /signup".
fn at(i: &Value) -> String {
    match i["page"].as_str().filter(|p| !p.is_empty()) {
        Some(page) => format!("step {} on {}", i["step"], plain(page)),
        None => format!("step {}", i["step"]),
    }
}

/// The result's first line, in the web's words for how it ended, and whether
/// it got through with nothing to fix.
pub(super) fn headline(
    status: &Status,
    outcome: &Map<String, Value>,
    code: i32,
    device: Option<&str>,
) -> (String, bool) {
    let who = status.persona.as_ref().map(|(name, _)| name.as_str());
    let on = on_device(device);
    let steps = plural(outcome.get("steps").and_then(Value::as_u64).unwrap_or(0), "step");
    let took = match outcome.get("ms").and_then(Value::as_u64) {
        Some(ms) => format!("{steps} in {}", duration(ms)),
        None => steps.clone(),
    };
    // The first step the person said No to, as the journey's page names it.
    let said_no = status.steps.iter().find(|s| s.said_no).map(|s| s.n);
    // The service's own judgement when it sends one, as the web reads it; else the outcome's issues, as before.
    let clean = match status.raw["verdict"]["outcome"].as_str() {
        Some(how) => how == "through",
        None => issues_and_stop(outcome).0.is_empty(),
    };
    let line = match (code, status.state.as_str(), said_no) {
        // The web's words for how a journey ended (walk-outcome.ts), after the name of who took it.
        (0, _, _) if clean => ended(who, "Got through", &format!("{on}: {took}.")),
        (0, _, _) => ended(who, "With friction", &format!("{on}: {took}.")),
        (_, "done", Some(n)) => ended(who, "Got partway", &format!("{on}: you said No at step {n}. {took}.")),
        (_, "done", None) => ended(who, "Got partway", &format!("{on}: {took}.")),
        // Called off or failed is the run's ending, not the persona's: the web keeps those apart from its four words,
        // so these name who took it and say what happened to the run.
        (_, "cancelled", _) => format!("{}{on} was cancelled after {steps}.", journey_of(who)),
        _ => format!("{}{on} stopped partway: {took}.", journey_of(who)),
    };
    (line, code == 0 && clean)
}

/// How a journey ended, as the result reads it.
pub(super) struct Ending<'a> {
    /// The exit code: 0 when it reached its goal.
    pub code: i32,
    /// A failed journey's code.
    pub failure: Option<&'a str>,
    pub device: Option<&'a str>,
    /// Whether lines above (its steps) set the result apart with a blank line.
    pub gap: bool,
}

/// The text of a journey that has ended. Its steps are already printed
/// (while it was watched, or with `--steps`); this is what follows them.
pub(super) fn print(
    status: &Status,
    outcome: &Map<String, Value>,
    end: Ending,
    ctx: &Ctx,
    say: &Say,
    io: &mut Io,
) {
    let Ending { code, failure, device, gap } = end;
    let raw = &status.raw;
    let who = status.persona.as_ref().map(|(name, _)| name.as_str());
    if say.steps {
        debrief(raw, say, io);
    }
    let (_, stop) = issues_and_stop(outcome);
    if gap {
        say.out(io, "");
    }
    let (line, through) = headline(status, outcome, code, device);
    let line = if through { say.green(&line) } else { line };
    say.out(io, &say.bold(&line));
    let task = one_line(raw["task"].as_str().unwrap_or(""), MAX_ANSWER);
    if !task.is_empty() {
        say.out(io, &format!("Task: {task}"));
    }
    if let Some(failure) = failure {
        // Chrome never taking it says why, when the service knows.
        let why = raw["why"].as_str().filter(|_| failure == "no-browser").and_then(super::approve::why_line);
        match stopped_line(failure).or(why) {
            Some(line) => say.out(io, line),
            None => say.out(io, &super::failure_line(failure, ctx)),
        }
    }
    // What the persona answered, when the goal asked a question.
    let answer = one_line(outcome.get("answer").and_then(Value::as_str).unwrap_or(""), MAX_ANSWER);
    if !answer.is_empty() {
        let whose = who.map_or("Answer".into(), |name| format!("{name}'s answer"));
        say.out(io, &format!("{whose}: {answer}"));
    }
    for d in outcome.get("doneWhen").and_then(Value::as_array).into_iter().flatten() {
        let mark = match d["met"].as_bool() {
            Some(true) => say.green("✓"),
            Some(false) => say.red("✗"),
            // Not judged (a journey cut short): neither met nor missed.
            None => say.dim("?"),
        };
        say.out(io, &format!("  {mark} {}", plain(d["text"].as_str().unwrap_or(""))));
    }
    things_to_fix(raw, outcome, say, io);
    if let Some(stop) = &stop {
        let what = plain(stop["what"].as_str().unwrap_or(""));
        let line = match (what.strip_prefix("Left: "), who) {
            (Some(why), Some(name)) => format!("{name} left at {}: {why}", at(stop)),
            (Some(why), None) => format!("They left at {}: {why}", at(stop)),
            (None, _) => format!("Stopped at {}: {what}", at(stop)),
        };
        say.out(io, &line);
    }
    if let Some(replay) = outcome.get("replayUrl").and_then(Value::as_str) {
        say.out(io, &format!("Watch it again: {}", plain(replay)));
    }
    if say.steps {
        say.out(io, &say.dim(&format!("Journey id: {}", status.id)));
    } else {
        let steps_cmd =
            crate::next_step::command(&io.env, &format!("journeys status {} --steps", status.id));
        let line = format!("Journey id: {}. Every step: `{steps_cmd}`", status.id);
        say.out(io, &say.dim(&line));
    }
}

/// The things to fix, worst first with each one's fix, when the service
/// sends the review's findings; else the outcome's issues. Why the journey
/// stopped is not among them.
pub(super) fn things_to_fix(raw: &Value, outcome: &Map<String, Value>, say: &Say, io: &mut Io) {
    let (issues, _) = issues_and_stop(outcome);
    match findings(raw, outcome) {
        Some(list) if list.is_empty() => say.out(io, "Nothing to fix."),
        Some(list) => {
            say.out(io, &say.bold(&say.yellow(&things(list.len()))));
            for f in &list {
                let severity = f.severity.to_ascii_uppercase();
                let lead = match severity.as_str() {
                    "" => String::new(),
                    "P0" | "P1" => format!("{}  ", say.red(&severity)),
                    "P2" => format!("{}  ", say.yellow(&severity)),
                    s => format!("{}  ", say.dim(s)),
                };
                let step = match f.step {
                    Some(n) => format!("{}  ", say.dim(&format!("step {n}"))),
                    None => String::new(),
                };
                say.out(io, &format!("  {lead}{step}{}", f.title));
                if !f.fix.is_empty() {
                    say.out(io, &format!("      Fix: {}", f.fix));
                }
            }
        }
        None => {
            if issues.is_empty() {
                say.out(io, "No issues.");
            } else {
                say.out(io, &say.bold(&say.yellow(&plural(issues.len() as u64, "issue"))));
            }
            for i in &issues {
                let what = plain(i["what"].as_str().unwrap_or(""));
                say.out(io, &format!("  {}  {what}", say.dim(&at(i))));
            }
        }
    }
    // The review lands a little after the end: until then the list may be short.
    if raw["reviewing"] == true {
        say.out(io, "The review is still running, so more may turn up. Read it again in a minute.");
    }
}

/// The persona's own recap, what they liked and what got in their way, when
/// the service sends them (`debrief: {recap, liked, friction}`).
fn debrief(raw: &Value, say: &Say, io: &mut Io) {
    let d = &raw["debrief"];
    let lines = |k: &str| -> Vec<String> {
        let list = match &d[k] {
            Value::String(s) => vec![s.clone()],
            Value::Array(a) => a.iter().filter_map(|l| l.as_str().map(str::to_string)).collect(),
            _ => vec![],
        };
        list.iter().map(|l| one_line(l, MAX_ANSWER)).filter(|l| !l.is_empty()).collect()
    };
    let (recap, liked, friction) = (lines("recap"), lines("liked"), lines("friction"));
    if recap.is_empty() && liked.is_empty() && friction.is_empty() {
        return;
    }
    say.out(io, "");
    if let Some(recap) = recap.first() {
        say.out(io, &format!("{} {recap}", say.bold("Recap:")));
    }
    for (label, list) in [("Liked:", liked), ("Friction:", friction)] {
        if list.is_empty() {
            continue;
        }
        say.out(io, &say.bold(label));
        for l in list {
            say.out(io, &format!("  · {l}"));
        }
    }
}
