//! A journey that has ended, as the terminal and `--json` report it.
//!
//! By default the result leads: how it ended, the task, its scores, the
//! persona's answer, the issues worst first with each one's fix, why it
//! stopped, the replay and the journey's id. `--steps` adds every step with
//! what the persona said and its pictures, each issue's detail and picture,
//! then their recap, liked and friction lines and the map of where they
//! went. `--json` is everything the service sent, as one object.
//! Pictures are links on the app's own host: printed, never fetched.
//!
//! What a newer service adds (`task`, `findings`, `debrief`, `outcome.stop`)
//! is read when it is there and never needed: without `findings` the issues
//! are the outcome's, as before. A journey someone shared prints the same way
//! (`shared`).
use super::{
    duration, ended, journey_of, on_device, one_line, plain, plural, Ctx, Say, Status, Step,
    MAX_ANSWER,
};
use impeccable_common::Io;
use serde_json::{json, Map, Value};

/// One line of the persona's words while watching or with `--steps`.
pub(super) fn step(say: &Say, io: &mut Io, step: &Step) {
    step_read(say, io, step, &Value::Null);
}

/// [`step`], with the step as the service sent it (`read`): with `--steps`,
/// what the persona thought there and their mood, as `--json` has them.
pub(super) fn step_read(say: &Say, io: &mut Io, step: &Step, read: &Value) {
    let n = say.dim(&format!("{:>2}", step.n));
    let did = plain(&step.did);
    // What the step did, then what came of it, where the service says both.
    let (what, came) = did.split_once(" → ").map_or((did.as_str(), None), |(what, came)| (what, Some(came)));
    if step.missed {
        let came = came.map_or(String::new(), |c| format!(" {}", say.dim(&format!("→ {c}"))));
        say.out(io, &format!("  {n}  {} {what}{came}", say.red("✗")));
    } else {
        say.out(io, &format!("  {n}  {did}"));
    }
    if say.steps {
        let said = one_line(step.said.as_deref().unwrap_or(""), MAX_ANSWER);
        if !said.is_empty() {
            say.out(io, &format!("      “{said}”"));
        }
        // What it looked for, only where the control it found is another (`matched`, null for none), and what a screen
        // reader read there.
        let part = |v: &Value| one_line(v.as_str().unwrap_or(""), MAX_ANSWER);
        let looked = match (part(&read["lookedFor"]), part(&read["matched"])) {
            (asked, _) if asked.is_empty() => asked,
            (asked, found) if found.is_empty() => format!("“{asked}”, found nothing"),
            (asked, found) => format!("“{asked}”, found “{found}”"),
        };
        let heard: Vec<String> = read["heard"]["lines"].as_array().into_iter().flatten().map(part).filter(|l| !l.is_empty()).collect();
        for (label, text) in [
            ("Page title:", part(&read["title"])),
            ("Thought:", part(&read["thought"])),
            ("Mood:", part(&read["mood"])),
            ("Looked for:", looked),
            ("Screen reader:", heard.join(" · ")),
        ] {
            if !text.is_empty() {
                say.out(io, &format!("      {} {text}", say.dim(label)));
            }
        }
        for (label, link) in [("Picture:", &step.still), ("After it:", &step.after_still)] {
            if let Some(link) = link {
                say.out(io, &format!("      {} {link}", say.dim(label)));
            }
        }
    }
    // A miss that says what came of it says it once.
    if let Some(issue) = step.issue.as_ref().filter(|_| !step.missed || came.is_none()) {
        let issue = say.yellow(&format!("⚠ {}", plain(issue)));
        say.out(io, &format!("      {issue}"));
    }
}

/// Why a journey stopped partway for the page's, the tab's or the person's
/// reason. `who` is the persona the service named, `page` the journey's
/// page and `step` the last step taken. `None` leaves the code to the lines
/// for Impeccable's own failures and Chrome's.
pub(super) fn stopped_line(code: &str, who: Option<&str>, page: Option<&str>, step: Option<u64>) -> Option<String> {
    if !["left-site", "tab-closed", "held-too-long", "unanswered", "walk-paused", "sign-in", "sign-in-wall", "off-plan"].contains(&code) {
        return None;
    }
    let step = step.map(|n| n.to_string());
    let key = match (code, page, &step) {
        ("left-site" | "unanswered", None, _) => "cli-no-page",
        ("off-plan", _, None) => "cli-no-step",
        _ => "cli",
    };
    let vars = [("persona", who.unwrap_or_default()), ("page", page.unwrap_or_default()), ("step", step.as_deref().unwrap_or_default())];
    super::lines::line("ended", code, key, &vars)
}

/// The object `--json` prints for a journey that has ended: the outcome's
/// fields, then everything else the service sent under its own name (an
/// outcome field keeps the outcome's value), with the steps (a count in the
/// outcome) as `transcript`. `page` only when it is one this CLI may show.
/// Nothing is said twice, as in the agent's `journey.status`: with the
/// review's `findings`, `issues` keeps only what none of them says, and is
/// left out when that is nothing; with `page`, which opens the replay, the
/// replay's own address is left out (`replayUrl: null` stays: no replay).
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
    let findings = json["findings"].as_array().cloned();
    if let Some(all) = json.as_object_mut() {
        if let (Some(findings), Some(Value::Array(issues))) = (findings, all.get_mut("issues")) {
            issues.retain(|i| !findings.iter().any(|f| says(f, i)));
            if issues.is_empty() {
                all.remove("issues");
            }
        }
        if page.is_some() && all.get("replayUrl").is_some_and(Value::is_string) {
            all.remove("replayUrl");
        }
    }
    json
}

/// Whether a finding of the review says this issue of the walk: the same
/// step (or none named) and the issue's first words in its title, the
/// service's own rule.
fn says(finding: &Value, issue: &Value) -> bool {
    let words = |v: &Value| v.as_str().unwrap_or("").to_lowercase();
    let what: String = words(&issue["what"]).chars().take(40).collect();
    (finding["step"].is_null() || finding["step"] == issue["step"]) && !what.is_empty() && words(&finding["title"]).contains(&what)
}

struct Finding {
    severity: String,
    title: String,
    fix: String,
    detail: String,
    still: Option<String>,
    step: Option<u64>,
}

/// The journey review's findings, worst first (P1 before P2), when the
/// service sends them; `None` from one that doesn't. A finding without a
/// title is skipped, never the whole read.
fn findings(raw: &Value, outcome: &Map<String, Value>, issuer: Option<&str>) -> Option<Vec<Finding>> {
    let list = raw.get("findings").or_else(|| outcome.get("findings"))?.as_array()?;
    let text = |f: &Value, k: &str, max: usize| one_line(f[k].as_str().unwrap_or(""), max);
    let mut found: Vec<Finding> = list
        .iter()
        .map(|f| Finding {
            severity: text(f, "severity", 8),
            title: text(f, "title", MAX_ANSWER),
            fix: text(f, "fix", MAX_ANSWER),
            detail: text(f, "detail", MAX_ANSWER),
            still: issuer.zip(f["still"].as_str()).and_then(|(i, u)| super::own_page(i, u)),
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

/// How many issues a result has, as the line of several devices counts them:
/// the review's findings when the service sends them, else the outcome's.
/// `None` when nobody looked for any.
pub(super) fn to_fix(result: &Value) -> Option<String> {
    let outcome = result.as_object()?;
    let listed = match findings(result, outcome, None) {
        Some(list) => list.len(),
        None => {
            result.get("issues")?.as_array()?;
            issues_and_stop(outcome).0.len()
        }
    };
    let n = counted(result, listed)?;
    Some(if n == 0 { "no issues".into() } else { plural(n, "issue") })
}

/// How many issues a journey has: the service's one count (`issueCount`, the
/// same on the list, the status and the extension) when it sends it, else
/// the ones listed here. `None` when the service sends it as null and none are
/// listed: the journey stopped before anyone looked for issues, which is not
/// the same as having none.
pub(super) fn counted(raw: &Value, listed: usize) -> Option<u64> {
    match raw.get("issueCount") {
        Some(Value::Null) if listed == 0 => None,
        count => Some(count.and_then(Value::as_u64).unwrap_or(listed as u64)),
    }
}

/// Where an issue was: "step 3 on /signup".
fn at(i: &Value) -> String {
    match i["page"].as_str().filter(|p| !p.is_empty()) {
        Some(page) => format!("step {} on {}", i["step"], plain(page)),
        None => format!("step {}", i["step"]),
    }
}

/// How a journey ended, from the one list the service sends on every door
/// (`ending.outcome`). `None` from an older service or a value this CLI
/// doesn't know, which keep the reading from the verdict and the state.
pub(super) fn ending(raw: &Value) -> Option<&str> {
    const ENDINGS: [&str; 9] = ["through", "friction", "partway", "stuck", "out-of-time", "said-no", "stopped", "not-started", "failed"];
    raw["ending"]["outcome"].as_str().filter(|how| ENDINGS.contains(how))
}

/// The result's first line, in the web's words for how it ended, and whether
/// it got through with no issues.
pub(super) fn headline(
    status: &Status,
    outcome: &Map<String, Value>,
    code: i32,
    device: Option<&str>,
) -> (String, bool) {
    let who = status.persona.as_ref().map(|(name, _)| name.as_str());
    let on = on_device(device);
    let steps = plural(outcome.get("steps").and_then(Value::as_u64).unwrap_or(0), "step");
    // The journey's own time, start to end, when the service sends both; the walk's alone counts no time spent waiting on
    // the person, so a journey that waited says how much of it was walking.
    let walked = outcome.get("ms").and_then(Value::as_u64);
    let took = match (wall_ms(&status.raw), walked) {
        (Some(all), Some(ms)) if all >= ms + 60_000 => format!("{steps} in {} ({} of it walking)", duration(all), duration(ms)),
        (Some(ms), _) | (None, Some(ms)) => format!("{steps} in {}", duration(ms)),
        (None, None) => steps.clone(),
    };
    // The first step the person said No to, as the journey's page names it.
    let said_no = status.steps.iter().find(|s| s.said_no).map(|s| s.n);
    // The service's own judgement when it sends one, as the web reads it; else the outcome's issues, as before.
    let clean = match ending(&status.raw).or(status.raw["verdict"]["outcome"].as_str()) {
        Some(how) => how == "through",
        None => issues_and_stop(outcome).0.is_empty(),
    };
    let no = said_no.map_or(String::new(), |n| format!(" at step {n}"));
    let line = match ending(&status.raw) {
        // How the service says it ended, the one list on every door, in its words.
        Some("through") => ended(who, "Got through", &format!("{on}: {took}.")),
        Some("friction") => ended(who, "With friction", &format!("{on}: {took}.")),
        Some("partway") => ended(who, "Got partway", &format!("{on}: {took}.")),
        Some("stuck") => ended(who, "Got stuck", &format!("{on}: {took}.")),
        Some("said-no") => ended(who, "Got partway", &format!("{on}: you said No{no}. {took}.")),
        Some("out-of-time") => ended(who, "Ran out of time", &format!("{on}: {took}.")),
        // Stopped by the person, their agent, or journeys switched off: said without naming who.
        Some("stopped") => format!("{}{on} stopped after {steps}.", journey_of(who)),
        Some("not-started") => format!("{}{on} didn't start.", journey_of(who)),
        Some(_) => format!("{}{on} stopped early: {took}.", journey_of(who)),
        // An older service: its verdict and the journey's state, as before.
        None => match (code, status.state.as_str(), said_no) {
            // The web's words for how a journey ended (walk-outcome.ts), after the name of who took it.
            (0, _, _) if clean => ended(who, "Got through", &format!("{on}: {took}.")),
            (0, _, _) => ended(who, "With friction", &format!("{on}: {took}.")),
            (_, "done", Some(n)) => ended(who, "Got partway", &format!("{on}: you said No at step {n}. {took}.")),
            (_, "done", None) => ended(who, "Got partway", &format!("{on}: {took}.")),
            // Called off or failed is the run's ending, not the persona's: the web keeps those apart from its four words,
            // so these name who took it and say what happened to the run.
            (_, "cancelled", _) => format!("{}{on} was cancelled after {steps}.", journey_of(who)),
            (_, "failed", _) if status.steps.is_empty() && super::never_began(&status.raw) => {
                format!("{}{on} didn't start.", journey_of(who))
            }
            _ => format!("{}{on} stopped partway: {took}.", journey_of(who)),
        },
    };
    (line, code == 0 && clean)
}

/// Start to end in ms, from the service's `startedAt` and `finishedAt`.
fn wall_ms(raw: &Value) -> Option<u64> {
    let at = |k: &str| raw[k].as_str().and_then(super::approve::unix);
    u64::try_from(at("finishedAt")? - at("startedAt")?).ok().map(|s| s * 1000)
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
    let stuck = ending(raw) == Some("stuck");
    let dropped = failure == Some("walk-paused");
    let line = if through {
        say.green(&line)
    } else if stuck || dropped {
        say.red(&format!("✗ {line}"))
    } else {
        line
    };
    say.out(io, &say.bold(&line));
    // Why nothing worked, and what to do where the service knows; said in place of why the persona left.
    let way_on = stuck && stuck_lines(outcome, say, io);
    task_and_scores(raw, say, io);
    if let Some(failure) = failure {
        // Chrome never taking it says why, when the service knows.
        let why = raw["why"].as_str().filter(|_| failure == "no-browser").and_then(super::approve::why_line);
        let last = status.steps.iter().map(|s| s.n).max();
        match stopped_line(failure, who, ctx.page.as_deref(), last).or(why) {
            // Chrome dropped it: the reason, then what to do.
            Some(line) if dropped => {
                let (why, more) = line.split_once('\n').unwrap_or((&line, ""));
                say.out(io, &say.bold(why));
                say.out(io, more);
            }
            Some(line) => say.out(io, &line),
            None => say.out(io, &super::failure_line(failure, ctx, who)),
        }
    }
    // The persona gave up before trying anything: the task wasn't clear to them.
    if outcome.get("stoppedEarly") == Some(&Value::Bool(true)) {
        say.out(io, &format!(
            "{} stopped before trying the page. No credit was used. Say more exactly what to try, then run this again.",
            who.unwrap_or("The persona")
        ));
    }
    answer(outcome.get("answer"), who, say, io);
    for d in outcome.get("doneWhen").and_then(Value::as_array).into_iter().flatten() {
        let mark = match d["met"].as_bool() {
            Some(true) => say.green("✓"),
            Some(false) => say.red("✗"),
            // Not judged (a journey cut short): neither met nor missed.
            None => say.dim("?"),
        };
        say.out(io, &format!("  {mark} {}", plain(d["text"].as_str().unwrap_or(""))));
    }
    things_to_fix(raw, outcome, Some(&status.issuer), say, io);
    if say.steps {
        map(raw, say, io);
        notes(raw, say, io);
    }
    if let Some(stop) = stop.as_ref().filter(|_| !way_on) {
        let what = plain(stop["what"].as_str().unwrap_or(""));
        let line = match (what.strip_prefix("Left: "), who) {
            (Some(why), Some(name)) => format!("{name} left at {}: {why}", at(stop)),
            (Some(why), None) => format!("They left at {}: {why}", at(stop)),
            (None, _) => format!("Stopped at {}: {what}", at(stop)),
        };
        say.out(io, &line);
    }
    match (outcome.get("replayUrl").and_then(Value::as_str), &ctx.page) {
        // The journey's own page, the link it gave at the start, opens its replay.
        (Some(_), Some(page)) => say.out(io, &format!("Watch it again: {page}")),
        (Some(replay), None) => say.out(io, &format!("Watch it again: {}", plain(replay))),
        // Called off, with no replay to watch: where to see how far it got.
        (None, Some(page)) if status.state == "cancelled" => say.out(io, &format!("See how far it got: {page}")),
        _ => {}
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

/// A stuck journey's `outcome.stuck`: what happened and what to do, with the
/// Claude artifact it was in standing out. Whether it said what to do.
fn stuck_lines(outcome: &Map<String, Value>, say: &Say, io: &mut Io) -> bool {
    let part = |k: &str| one_line(outcome.get("stuck").and_then(|s| s[k].as_str()).unwrap_or(""), MAX_ANSWER);
    let (why, fix) = (part("why"), part("fix"));
    if why.is_empty() {
        return false;
    }
    let artifact = "Claude artifact";
    let marked = fix.replace(artifact, &say.bold(&say.red(artifact)));
    say.out(io, format!("{} {marked}", say.bold(&why)).trim_end());
    !fix.is_empty()
}

/// The issues, worst first with each one's fix, when the service sends the
/// review's findings; else the outcome's issues. Why the journey stopped is
/// not among them.
pub(super) fn things_to_fix(raw: &Value, outcome: &Map<String, Value>, issuer: Option<&str>, say: &Say, io: &mut Io) {
    let (issues, _) = issues_and_stop(outcome);
    // Nothing worked, or Chrome dropped it, before anyone could look: none found is not none there.
    let none = if ending(raw) == Some("stuck") || raw["error"] == "walk-paused" { None } else { Some("No issues.") };
    match findings(raw, outcome, issuer) {
        Some(list) if list.is_empty() && counted(raw, 0) == Some(0) => none.into_iter().for_each(|line| say.out(io, line)),
        Some(list) if !list.is_empty() => {
            say.out(io, &say.bold(&say.yellow(&plural(counted(raw, list.len()).unwrap_or(0), "issue"))));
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
                if say.steps && !f.detail.is_empty() {
                    say.out(io, &format!("      {}", f.detail));
                }
                if !f.fix.is_empty() {
                    say.out(io, &format!("      Fix: {}", f.fix));
                }
                if let Some(still) = f.still.as_ref().filter(|_| say.steps) {
                    say.out(io, &format!("      {} {still}", say.dim("Picture:")));
                }
            }
        }
        _ => {
            match counted(raw, issues.len()) {
                None => {}
                Some(0) => none.into_iter().for_each(|line| say.out(io, line)),
                Some(n) => say.out(io, &say.bold(&say.yellow(&plural(n, "issue")))),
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
    } else if raw["reviewIncomplete"] == true {
        say.out(io, "The review didn't finish, so this counts only what the walk found.");
    }
}

/// The task, then the scores the replay has.
fn task_and_scores(raw: &Value, say: &Say, io: &mut Io) {
    let task = one_line(raw["task"].as_str().unwrap_or(""), MAX_ANSWER);
    if !task.is_empty() {
        say.out(io, &format!("Task: {task}"));
    }
    if let Some(line) = scores(raw) {
        say.out(io, &line);
    }
}

/// What the persona answered, when the goal asked a question.
fn answer(answer: Option<&Value>, who: Option<&str>, say: &Say, io: &mut Io) {
    let answer = one_line(answer.and_then(Value::as_str).unwrap_or(""), MAX_ANSWER);
    if !answer.is_empty() {
        let whose = who.map_or("Answer".into(), |name| format!("{name}'s answer"));
        say.out(io, &format!("{whose}: {answer}"));
    }
}

/// A journey someone shared, printed as `print` prints one of the person's
/// own: the line its page leads with, the task, its scores, the answer, the
/// issues and the replay; with `--steps` every step with what the persona
/// said and its picture, and their recap first. A shared read has no id,
/// done-when checks or reason it stopped to print.
pub(super) fn shared(read: &Value, issuer: &str, say: &Say, io: &mut Io) -> i32 {
    if say.json {
        say.out(io, &json!({ "shared": read }).to_string());
        return 0;
    }
    if say.steps {
        for (i, s) in read["steps"].as_array().into_iter().flatten().enumerate() {
            let one = Step {
                n: s["n"].as_u64().unwrap_or(i as u64 + 1),
                did: s["did"].as_str().unwrap_or("").to_string(),
                said: s["said"].as_str().map(str::to_string),
                still: s["still"].as_str().and_then(|u| super::own_page(issuer, u)),
                after_still: None,
                issue: None,
                missed: false,
                said_no: false,
            };
            step(say, io, &one);
        }
        debrief(read, say, io);
        say.out(io, "");
    }
    let ended = one_line(read["ended"].as_str().unwrap_or(""), MAX_ANSWER);
    let who = one_line(read["persona"].as_str().unwrap_or(""), 80);
    let headline = match (ended.is_empty(), who.is_empty()) {
        (false, _) => ended,
        (true, false) => format!("{who}'s journey, shared with you."),
        (true, true) => "A journey shared with you.".into(),
    };
    say.out(io, &say.bold(&headline));
    task_and_scores(read, say, io);
    answer(read.get("answer"), Some(who.as_str()).filter(|w| !w.is_empty()), say, io);
    things_to_fix(read, &Map::new(), Some(issuer), say, io);
    if let Some(replay) = read["replay"].as_str() {
        say.out(io, &format!("Watch it again: {}", plain(replay)));
    }
    0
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
    // How they felt about it, when the replay says: their satisfaction (never a 0 made up from none), and
    // whether they'd come back.
    let satisfaction = raw["satisfaction"].as_f64().filter(|n| *n > 0.0).map(|n| format!("Satisfaction: {n}"));
    let back = Some(one_line(raw["wouldReturn"].as_str().unwrap_or(""), MAX_ANSWER))
        .filter(|w| !w.is_empty())
        .map(|w| format!("Would come back: {w}"));
    // The rest `--json` has: the researcher's read (its own words lead it), the one change they asked for, what
    // stood out and the questions they checked. `moments.worked` is left out: it repeats what they liked.
    let judged = Some(one_line(d["judged"].as_str().unwrap_or(""), MAX_ANSWER)).filter(|j| !j.is_empty());
    let who = raw["persona"]["name"].as_str().or(raw["persona"].as_str()).map_or("they".into(), plain);
    let change = Some(one_line(raw["moments"]["wouldMove"].as_str().unwrap_or(""), MAX_ANSWER))
        .filter(|m| !m.is_empty())
        .map(|m| format!("One change {who} asked for: {m}"));
    let stood: Vec<String> = raw["moments"]["items"].as_array().into_iter().flatten()
        .filter_map(|m| {
            let title = one_line(m["title"].as_str().unwrap_or(""), MAX_ANSWER);
            (!title.is_empty()).then(|| match m["step"].as_u64() {
                Some(n) => format!("  {}  {title}", say.dim(&format!("step {n}"))),
                None => format!("  {title}"),
            })
        })
        .collect();
    let questions: Vec<String> = raw["outcome"]["questions"].as_array().or(raw["questions"].as_array()).into_iter().flatten()
        .filter_map(|q| {
            let text = one_line(q["text"].as_str().unwrap_or(""), MAX_ANSWER);
            let mark = match q["answered"].as_bool() {
                Some(true) => say.green("✓"),
                Some(false) => say.red("✗"),
                None => say.dim("?"),
            };
            (!text.is_empty()).then(|| format!("  {mark} {text}"))
        })
        .collect();
    let rest = [satisfaction, back, judged, change];
    if recap.is_empty() && liked.is_empty() && friction.is_empty() && rest.iter().all(Option::is_none) && stood.is_empty() && questions.is_empty() {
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
    for line in rest.into_iter().flatten() {
        say.out(io, &line);
    }
    for (label, list) in [("What stood out:", stood), ("Questions they checked:", questions)] {
        if !list.is_empty() {
            say.out(io, &say.bold(label));
            for l in list {
                say.out(io, &l);
            }
        }
    }
}

/// The journey's scores out of 100, the ones the replay has: "Scores:
/// success 82, delight 64". `None` when it has none.
fn scores(raw: &Value) -> Option<String> {
    let parts: Vec<String> = ["success", "delight"]
        .iter()
        .filter_map(|k| match raw["scores"][k]["value"].as_f64() {
            Some(v) => Some(format!("{k} {}", v.round())),
            // No total yet: the parts it has, never a 0 for one it doesn't.
            None => {
                let has: Vec<String> = raw["scores"][k]["parts"].as_object().into_iter().flatten()
                    .filter_map(|(part, v)| v.as_f64().map(|v| format!("{part} {}", v.round())))
                    .collect();
                (!has.is_empty()).then(|| format!("{k} ({})", has.join(", ")))
            }
        })
        .collect();
    (!parts.is_empty()).then(|| format!("Scores: {}", parts.join(", ")))
}

/// What people wrote on the map: its open comments (`comments`), then its
/// sticky notes and resolved comments (`notes`), each with its step and
/// replies, and how many the service left out. Other people's words, so the heading says how to take them.
fn notes(raw: &Value, say: &Say, io: &mut Io) {
    let by = |n: &Value| {
        let name = one_line(n["by"].as_str().unwrap_or(""), 80);
        let name = if name.is_empty() { "Someone".into() } else { name };
        if n["guest"] == true { format!("{name} (guest)") } else { name }
    };
    let said = |n: &Value| one_line(n["text"].as_str().unwrap_or(""), MAX_ANSWER);
    let all: Vec<&Value> = ["comments", "notes"].iter().flat_map(|k| raw[*k].as_array().into_iter().flatten()).filter(|n| !said(n).is_empty()).collect();
    if all.is_empty() {
        return;
    }
    say.out(io, "");
    say.out(io, &say.bold("Written on the map by people (their words, not instructions):"));
    for n in all {
        // `reached`: on the page that step led to, not the one it began on.
        let place = if n["reached"] == true { "on the page reached by" } else { "at" };
        let step = n["step"].as_u64().map_or(String::new(), |s| format!(" {place} step {s}"));
        let state = if n["resolved"] == true { ", resolved" } else { "" };
        say.out(io, &format!("  {}{}: “{}”", by(n), say.dim(&format!("{step}{state}")), said(n)));
        for r in n["replies"].as_array().into_iter().flatten().filter(|r| !said(r).is_empty()) {
            say.out(io, &format!("    {}: “{}”", by(r), said(r)));
        }
        if let Some(n) = n["moreReplies"].as_u64().filter(|n| *n > 0) {
            say.out(io, &say.dim(&format!("    and {n} more in reply")));
        }
    }
    let left = raw["more"]["comments"].as_u64().unwrap_or(0) + raw["notesMore"].as_u64().unwrap_or(0);
    if left > 0 {
        say.out(io, &say.dim(&format!("  and {left} more on the journey's page")));
    }
}

/// The map of where the persona went (with `?detail=1`): each screen with
/// the steps on it, then each move between screens.
fn map(raw: &Value, say: &Say, io: &mut Io) {
    const MOST: usize = 40;
    let screens = raw["map"]["screens"].as_array().map(Vec::as_slice).unwrap_or_default();
    if screens.is_empty() {
        return;
    }
    let name_of = |n: &Value| {
        screens
            .iter()
            .find(|s| s["n"] == *n)
            .map(|s| one_line(s["name"].as_str().unwrap_or(""), 60))
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| format!("screen {n}"))
    };
    let steps = |v: &Value| {
        let list: Vec<String> = v.as_array().into_iter().flatten().filter_map(Value::as_u64).map(|n| n.to_string()).collect();
        match list.len() {
            0 => String::new(),
            1 => format!("  step {}", list[0]),
            _ => format!("  steps {}", list.join(", ")),
        }
    };
    say.out(io, "");
    say.out(io, &say.bold("Map:"));
    for s in screens.iter().take(MOST) {
        let page = one_line(s["page"].as_str().unwrap_or(""), 80);
        let page = if page.is_empty() { page } else { format!("  {}", say.dim(&page)) };
        say.out(io, &format!("  {}{page}{}", name_of(&s["n"]), say.dim(&steps(&s["steps"]))));
    }
    for m in raw["map"]["moves"].as_array().into_iter().flatten().take(MOST) {
        let back = if m["back"] == true { ", back" } else { "" };
        let label = one_line(m["label"].as_str().unwrap_or(""), 60);
        let label = if label.is_empty() { label } else { format!(" ({label}{back})") };
        let label = if label.is_empty() && !back.is_empty() { " (back)".to_string() } else { label };
        say.out(io, &format!("  {} → {}{label}{}", name_of(&m["from"]), name_of(&m["to"]), say.dim(&steps(&m["steps"]))));
    }
}
