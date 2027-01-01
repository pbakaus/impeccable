//! `impeccable status` and the lines `impeccable login` ends with: the account
//! service's one setup read (`/cli/v1/setup`), drawn as the service gives it.
//! The next step and each place's step are the service's: nothing here
//! computes one, orders the places, or rewrites a label.
use crate::{
    config::Account,
    http::ApiError,
    session::{Session, SessionError},
};
use impeccable_common::Io;
use serde_json::Value;
/// What signing in brings, under signed-out `status` while sign-in is offered.


const PATH: &str = "/cli/v1/setup";
/// The project this folder is, sent in a header so no log carries it.
pub const PROJECT_HEADER: &str = "Impeccable-Project";
/// Set when this process already told the person to run `impeccable loop connect` (the CLI's own Loop sentence
/// after login), so login's closing setup lines don't name the same command again.
static NAMED_LOOP_CONNECT: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Record that the CLI just named `impeccable loop connect` itself.
pub fn note_named_loop_connect() {
    NAMED_LOOP_CONNECT.store(true, std::sync::atomic::Ordering::Relaxed);
}

/// The read, for the folder at `cwd`. The project key goes along when the
/// folder has one, so that project comes back marked `current`.
fn read(session: &mut Session, cwd: &str, env: &std::collections::HashMap<String, String>) -> Result<Value, SessionError> {
    let key = crate::repo::critique_repo(cwd, env).map(|(key, _)| key);
    let url = format!("{}{PATH}", session.account().issuer);
    session.call(|client, token| {
        let headers: Vec<(&str, &str)> = key.as_deref().map(|k| (PROJECT_HEADER, k)).into_iter().collect();
        client.get_json_with(&url, Some(token), &headers)
    })
}

/// An answer this client can draw: version 1 with its places listed.
fn usable(v: &Value) -> bool {
    v["version"] == 1 && v["places"].is_array()
}

/// A server string as one terminal line: control, bidi, and zero-width format
/// characters never reach the terminal.
fn clean(s: &str) -> String {
    s.chars()
        .filter(|&c| {
            !c.is_control()
                && !matches!(
                    c,
                    '\u{061C}'
                        | '\u{200B}'..='\u{200F}'
                        | '\u{202A}'..='\u{202E}'
                        | '\u{2060}'..='\u{206F}'
                        | '\u{FEFF}'
                )
        })
        .collect::<String>()
        .trim()
        .to_string()
}

fn place_name(kind: &str) -> String {
    match kind {
        "agent" => "Impeccable CLI".into(),
        "agent-tools" => "MCP tools".into(),
        "loop" => "Loop".into(),
        "extension" => "Chrome extension".into(),
        "github" => "GitHub pull requests".into(),
        other => clean(other),
    }
}

fn with_note(name: &str, note: &str) -> String {
    match name.strip_suffix(')') {
        Some(prefix) => format!("{prefix}, {note})"),
        None => format!("{name} ({note})"),
    }
}

/// Active paid or trial plan line for plain `impeccable status` and `impeccable whoami`,
/// so the two name one plan. Free and unknown/missing tiers return `None`.
pub(crate) fn plan_line(v: &Value) -> Option<String> {
    let plan = v.get("plan")?.as_object()?;
    let tier = plan.get("tier")?.as_str()?;
    let label = match tier {
        "pro" => "Pro",
        "team" => "Team",
        "enterprise" => "Enterprise",
        _ => return None,
    };
    let trial_end = plan
        .get("trialEndsAt")
        .and_then(Value::as_str)
        .map(clean)
        .filter(|s| !s.is_empty())
        .map(|s| format_date_prefix(&s));
    Some(match trial_end {
        Some(end) => format!("Plan: {label} trial (ends {end}).\n"),
        None => format!("Plan: {label}.\n"),
    })
}

fn format_date_prefix(s: &str) -> String {
    let b = s.as_bytes();
    let is_iso = b.len() >= 10
        && b[0..4].iter().all(u8::is_ascii_digit)
        && b[4] == b'-'
        && b[5..7].iter().all(u8::is_ascii_digit)
        && b[7] == b'-'
        && b[8..10].iter().all(u8::is_ascii_digit)
        && (b.len() == 10 || matches!(b[10], b'T' | b' '));
    if is_iso {
        s[..10].to_string()
    } else {
        s.to_string()
    }
}

/// Sanitized account display label for the signed-in person from `/cli/v1/setup`
/// (`person.name` and/or `person.login`), or `None` when absent.
pub fn person_label(v: &Value) -> Option<String> {
    let person = v.get("person")?.as_object()?;
    let name = person
        .get("name")
        .and_then(Value::as_str)
        .map(clean)
        .filter(|s| !s.is_empty());
    let login = person
        .get("login")
        .and_then(Value::as_str)
        .map(clean)
        .filter(|s| !s.is_empty());
    match (name, login) {
        (Some(n), Some(l)) if !n.eq_ignore_ascii_case(&l) => {
            if l.contains('@') {
                Some(format!("{n} ({l})"))
            } else {
                Some(format!("{n} (@{l})"))
            }
        }
        (_, Some(l)) => Some(if l.contains('@') { l } else { format!("@{l}") }),
        (Some(n), None) => Some(n),
        (None, None) => None,
    }
}

/// Account row label for `login`'s summary and `status`: the person's own name
/// or handle when `/cli/v1/setup` returned it (with the host for non-production
/// services), falling back to `account.display_name()`.
pub fn account_label(account: &Account, setup: Option<&Value>) -> String {
    let Some(who) = setup.and_then(person_label) else {
        return account.display_name();
    };
    if account.issuer == crate::config::DEFAULT_ACCOUNT_URL {
        who
    } else {
        format!("{who} · {}", account.display_name())
    }
}

/// The first line of `status` and `whoami`: the person by name when the setup answer
/// names them, else the service.
pub(crate) fn signed_in_line(account: &Account, setup: Option<&Value>) -> String {
    if setup.and_then(person_label).is_some() {
        format!("Signed in as {}.\n", account_label(account, setup))
    } else {
        format!("Signed in to {}.\n", account.display_name())
    }
}

/// Rewrite an Impeccable CLI command (`impeccable …`, `npx impeccable …`, or
/// `npx -y impeccable …`) using the active CLI prefix (`npx impeccable …` or
/// `$IMPECCABLE_SELF …`) so every printed command runs with the invoked CLI.
fn runnable_command(cmd: String, env: Option<&std::collections::HashMap<String, String>>) -> String {
    let rest = cmd
        .strip_prefix("npx -y impeccable ")
        .or_else(|| cmd.strip_prefix("npx impeccable "))
        .or_else(|| cmd.strip_prefix("impeccable "));
    if let Some(rest) = rest {
        let prefix = env
            .map(crate::next_step::cli_prefix)
            .unwrap_or_else(|| "npx impeccable".to_string());
        format!("{prefix} {rest}")
    } else {
        cmd
    }
}

/// One step as the service wrote it: its label, then what to run or open.
fn step_line(step: &Value, env: Option<&std::collections::HashMap<String, String>>) -> Option<String> {
    let label = step["label"].as_str().map(clean).filter(|l| !l.is_empty())?;
    let command = step["command"]
        .as_str()
        .map(clean)
        .filter(|a| !a.is_empty())
        .map(|c| runnable_command(c, env));
    let url = step["url"].as_str().filter(|u| u.starts_with("https://")).map(clean).filter(|a| !a.is_empty());
    // A command reads inline; a link goes on a line of its own, where a wrap can't split it inside the sentence.
    Some(match (command, url) {
        (Some(c), _) => format!("{label}: {c}"),
        (None, Some(u)) => format!("{label}:\n{u}"),
        (None, None) => label.to_string(),
    })
}

/// The agent place's `fix` line, when a machine reported something wrong.
fn agent_fix(v: &Value) -> Option<String> {
    let p = v["places"].as_array()?.iter().find(|p| p["kind"] == "agent")?;
    let line = p["fix"]["line"].as_str().map(clean)?;
    Some(line.trim_end_matches('.').to_string()).filter(|l| !l.is_empty())
}

/// At most four lines: what is connected, what isn't yet, what a machine reported wrong, and the one next
/// step. A place the service marks `unavailable`, or with a state this
/// version doesn't know, is left out rather than guessed at.
pub fn lines(v: &Value) -> String {
    lines_for(v, None)
}

pub(crate) fn lines_for(v: &Value, env: Option<&std::collections::HashMap<String, String>>) -> String {
    let mut on = vec![];
    let mut off = vec![];
    for p in v["places"].as_array().into_iter().flatten() {
        let name = place_name(p["kind"].as_str().unwrap_or(""));
        if name.is_empty() {
            continue;
        }
        match p["state"].as_str() {
            Some("on") => on.push(name),
            Some("added") => on.push(with_note(&name, "ready on next agent session")),
            Some("quiet") => on.push(with_note(&name, "quiet")),
            Some("off") => off.push(name),
            // Pro isn't on sale yet: what a plan doesn't include isn't listed (Paul, 17 Nov).
            _ => {}
        }
    }
    let mut out = String::new();
    if !on.is_empty() {
        out.push_str(&format!("Connected: {}.\n", on.join(", ")));
    }
    if !off.is_empty() {
        out.push_str(&format!("Not connected yet: {}.\n", off.join(", ")));
    }
    // What a machine reports wrong; the service's next step carries its command.
    if let Some(line) = agent_fix(v) {
        out.push_str(&format!("{line}.\n"));
    }
    if let Some(next) = v
        .get("next")
        .filter(|n| n.is_object() && n["id"] != "upgrade")
        .and_then(|s| step_line(s, env))
    {
        out.push_str(&format!("Next: {next}\n"));
    }
    out
}

/// What the plan adds, as the service lists it (`news`): each name with the words that use it. Empty on Free, or
/// from a service that doesn't send the list.
fn news_rows(v: &Value) -> Vec<(String, String)> {
    v["news"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|n| {
            let name = n["name"].as_str().map(clean).filter(|s| !s.is_empty())?;
            let say = n["say"].as_str().map(clean).filter(|s| !s.is_empty())?;
            Some((name.to_string(), format!("\"{say}\"")))
        })
        .collect()
}

/// "New in your Impeccable" as plain lines, for an agent, a pipe or `impeccable pro`; None when there is nothing new.
pub fn news_text(v: &Value) -> Option<String> {
    let rows = news_rows(v);
    if rows.is_empty() {
        return None;
    }
    let width = rows.iter().map(|(n, _)| n.chars().count()).max().unwrap_or(0);
    let mut out = String::from("New in your Impeccable. Say any of these to your agent:\n");
    for (name, say) in &rows {
        out.push_str(&format!("  {name}{}  {say}\n", " ".repeat(width - name.chars().count())));
    }
    Some(out)
}

/// How long `impeccable pro` waits for the news before printing its help without it.
pub const NEWS_DEADLINE: std::time::Duration = std::time::Duration::from_secs(2);

/// [`news_text`] for `impeccable pro`, whose help must never wait on it: read with a sign-in that never prompts (no
/// macOS Keychain dialog an agent's run would wait on) and within [`NEWS_DEADLINE`]. None when signed out, when the
/// sign-in can only be read with a prompt, or when the read is slow or fails.
pub fn news_quietly(io: &Io, account: &Account) -> Option<String> {
    news_quietly_by(io, account, std::time::Instant::now() + NEWS_DEADLINE)
}

fn news_quietly_by(io: &Io, account: &Account, by: std::time::Instant) -> Option<String> {
    let mut session = Session::load_quietly(account).ok()?;
    let left = by.saturating_duration_since(std::time::Instant::now());
    if left.is_zero() {
        return None;
    }
    session.client = crate::http::Client::with_deadline(account, left);
    let cwd = io.cwd.to_string_lossy().into_owned();
    let key = crate::repo::critique_repo(&cwd, &io.env).map(|(key, _)| key);
    let headers: Vec<(&str, &str)> = key.as_deref().map(|k| (PROJECT_HEADER, k)).into_iter().collect();
    let v = session.get_by_with(PATH, by, &headers).ok().filter(usable)?;
    news_text(&v)
}

/// Login's last block: what the plan adds, at a terminal as a summary under "You're signed in", else as
/// plain lines on stderr beside login's other words, where the agent that ran login reads them.
pub fn print_news(io: &mut Io, v: &Value) {
    let rows = news_rows(v);
    if rows.is_empty() {
        return;
    }
    if let Some(steps) = impeccable_common::steps::Steps::new(io) {
        let rows: Vec<(&str, String)> = rows.iter().map(|(n, s)| (n.as_str(), s.clone())).collect();
        steps.summary(io, "New in your Impeccable", &rows);
        steps.details(io, &["Say any of these to your agent.".to_string()]);
        return;
    }
    if let Some(text) = news_text(v) {
        io.err(&format!("\n{text}"));
    }
}

/// The `current` project's line, when the service knows this folder.
fn project_line(v: &Value) -> Option<String> {
    let p = v["projects"].as_array()?.iter().find(|p| p["current"] == true)?;
    let name = p["name"].as_str().map(clean).filter(|n| !n.is_empty())?;
    Some(match p["repository"]["url"].as_str().filter(|u| u.starts_with("https://")).map(clean) {
        Some(url) => format!("This project: {name} ({url}).\n"),
        None => format!("This project: {name}.\n"),
    })
}

/// The places the service picks `next` from; nothing else is ever promoted to it.
const NEXT_PLACES: [&str; 4] = ["agent", "agent-tools", "extension", "github"];

/// `login`'s closing lines, after its follow-ups, for the account this environment names: on stderr with the
/// rest of login's words, so stdout keeps only what a script reads, and quiet when the read fails. When login just gave
/// an agent Impeccable's tools, the service can't see them until the agent's next start, so `agent-tools` is shown as
/// ready on next session rather than "Not connected yet", and the next step advances to what actually remains.
/// Returns the fetched setup payload so the caller can show the signed-in person's account name without a second read.
pub fn after_login_here(io: &mut Io, tools_added: bool) -> Option<Value> {
    let account = Account::from_env(&io.env).ok()?;
    let v = read_for(io, &account)?;
    let adjusted = closing(
        v.clone(),
        tools_added,
        NAMED_LOOP_CONNECT.load(std::sync::atomic::Ordering::Relaxed),
    );
    print(io, &adjusted);
    Some(v)
}

/// Adjust the setup answer for what this machine just configured locally:
/// - When `tools_added` is true (login just registered MCP servers, or `status` sees them
///   configured locally), mark an `"off"` `agent-tools` place as `"added"` (ready on next
///   agent session) instead of contradicting the user with `"Not connected yet: MCP tools"`,
///   and advance `next` past `agent-tools` to the next real step.
/// - Drop a `loop connect` next step when the CLI's own Loop sentence just named it (`named`).
fn closing(mut v: Value, tools_added: bool, named: bool) -> Value {
    if tools_added {
        if let Some(places) = v.get_mut("places").and_then(Value::as_array_mut) {
            for p in places.iter_mut() {
                if p["kind"] == "agent-tools" && p["state"] == "off" {
                    p["state"] = Value::String("added".into());
                    p["step"] = Value::Null;
                }
            }
        }
    }
    let is_suppressed = |step: &Value| {
        let loop_connect = step["command"]
            .as_str()
            .is_some_and(|c| c.contains("loop connect"));
        (tools_added && step["place"] == "agent-tools") || (named && loop_connect)
    };
    if v["next"].is_object() && is_suppressed(&v["next"]) {
        // Promote the next remaining eligible step from `places` so the person
        // still gets one clear next step instead of a dead end. Only from the places
        // the service itself picks a next step from: Loop is never the next step.
        let replacement = v["places"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|p| p["state"] == "off")
            .filter(|p| NEXT_PLACES.contains(&p["kind"].as_str().unwrap_or("")))
            .filter_map(|p| p.get("step").filter(|s| s.is_object()))
            .find(|s| s["id"] != "upgrade" && !is_suppressed(s))
            .cloned()
            .unwrap_or(Value::Null);
        v["next"] = replacement;
    }
    v
}

/// The setup answer through a session already loaded (`whoami`'s), when it is one this client can draw.
pub(crate) fn read_in(session: &mut Session, io: &Io) -> Option<Value> {
    read(session, &io.cwd.to_string_lossy(), &io.env).ok().filter(usable)
}

/// The service's setup answer for this folder, when it gave one this client can draw.
pub fn read_for(io: &Io, account: &Account) -> Option<Value> {
    let mut session = Session::load(account).ok()?;
    let cwd = io.cwd.to_string_lossy().into_owned();
    read(&mut session, &cwd, &io.env).ok().filter(usable)
}

/// The answer's lines on stderr, as `login` ends.
pub fn print(io: &mut Io, v: &Value) {
    let text = lines_for(v, Some(&io.env));
    if let Some(steps) = impeccable_common::steps::Steps::new(io) {
        // One step, its places as lines under it, and the next step's link on a line of its own.
        steps.done(io, "Your setup", &[]);
        let mut lines = text.lines().peekable();
        while let Some(line) = lines.next() {
            match lines.next_if(|n| n.starts_with("https://")) {
                Some(url) => steps.link(io, line, url),
                None => steps.details(io, &[line.to_string()]),
            }
        }
        return;
    }
    // Set apart from the sign-in lines above it.
    io.err(&format!("\n{text}"));
}

/// Whether the answer's plan includes Loop: Pro, Team and Enterprise do, Free doesn't.
pub fn plan_includes_loop(v: &Value) -> bool {
    matches!(v["plan"]["tier"].as_str(), Some(tier) if tier != "free")
}

const USAGE: &str = "Usage: impeccable status [--json]\n\nShows what Impeccable is connected to for your account (your agent, its tools,\nLoop, the Chrome extension and GitHub pull requests), this project when your\naccount knows it, and the one next step.\n\n  --json   Print the account service's answer as it came, or one object saying\n           why there is none.\n\nExits 4 when you aren't signed in.\n";

/// `impeccable status [--json]`.
pub fn run(args: &[String], io: &mut Io) -> i32 {
    run_with(args, io, false, &|_, _| String::new())
}

/// `run`, with `local` building (only when text output prints it, from the service's answer) what this machine adds, such as the
/// Impeccable block in each agent's rule file) printed after the project line and before
/// the service's own lines, so the next step stays last. The JSON form never carries it.
/// When `local_mcp_registered` is true, an `"off"` `agent-tools` place is displayed as
/// ready on next agent session rather than "Not connected yet".
pub fn run_with(
    args: &[String],
    io: &mut Io,
    local_mcp_registered: bool,
    local: &dyn Fn(&Io, &Value) -> String,
) -> i32 {
    if args.iter().any(|a| a == "--help" || a == "-h") {
        io.out(USAGE);
        return 0;
    }
    let json = args.iter().any(|a| a == "--json");
    // With --json stdout is always one JSON object: what went wrong, beside the line on stderr.
    let fail = |io: &mut Io, line: &str| {
        if json {
            io.out(&format!("{}\n", serde_json::json!({ "error": line })));
        }
        io.err(&format!("{line}\n"));
        1
    };
    if args.iter().any(|a| a != "--json") {
        if json {
            io.out(&format!("{}\n", serde_json::json!({ "error": "bad-usage" })));
        }
        io.err(USAGE);
        return 1;
    }
    let account = match Account::from_env(&io.env) {
        Ok(a) => a,
        Err(e) => return fail(io, &format!("{e}.")),
    };
    let cwd = io.cwd.to_string_lossy().into_owned();
    let env = io.env.clone();
    let load = if json {
        match Session::load_quietly_or_needed(&account) {
            Ok(Ok(session)) => Ok(session),
            Ok(Err(reason)) => {
                let v = serde_json::json!({
                    "signedIn": false,
                    "signInNeeded": reason.as_str(),
                });
                io.out(&format!("{v}\n"));
                return crate::next_step::SIGNED_OUT;
            }
            Err(e) => Err(e),
        }
    } else {
        Session::load(&account)
    };
    let result = load.and_then(|mut s| read(&mut s, &cwd, &env));
    let v = match result {
        Ok(v) if usable(&v) => v,
        Ok(_) => {
            let update = crate::next_step::command(&io.env, "update");
            return fail(io, &format!("Couldn't read your setup: the account service answered in a shape this version doesn't know. Run {update}."));
        }
        // 401: a sign-in the service still refuses after a refresh.
        Err(SessionError::NotSignedIn | SessionError::Expired | SessionError::Api(ApiError::Status { status: 401, .. })) => {
            if json {
                io.out("{\"signedIn\":false}\n");
            }
            // No pitch: Impeccable is whole without an account (REN-2886, REN-3177). The code still says so, as every
            // command that reads the account does (REN-4676).
            io.err("Not signed in. Detection and the skill work without an account.\n");
            return crate::next_step::SIGNED_OUT;
        }
        Err(SessionError::Api(ApiError::Status { status: 404, .. })) => {
            return fail(io, "Couldn't read your setup: this account service doesn't offer it yet.");
        }
        Err(SessionError::KeychainMigrationRefused(msg)) => {
            if json {
                let needed = crate::session::SignInNeeded::KeychainRefused.as_str();
                io.out(&format!("{}\n", serde_json::json!({ "signedIn": false, "signInNeeded": needed })));
            }
            io.err(&format!("{msg}\n"));
            return crate::next_step::SIGNED_OUT;
        }
        Err(e) if crate::codex::blocked(&io.env, &e) => return fail(io, crate::codex::BLOCKED),
        Err(e) => return fail(io, &format!("Couldn't read your setup: {e}.")),
    };
    if json {
        io.out(&format!("{v}\n"));
        return 0;
    }
    io.out(&signed_in_line(&account, Some(&v)));
    if let Some(line) = plan_line(&v) {
        io.out(&line);
    }
    if let Some(line) = project_line(&v) {
        io.out(&line);
    }
    // Built only here, where it prints: help, --json and errors never read the files.
    let local = local(io, &v);
    io.out(&local);
    let shown = if local_mcp_registered { closing(v, true, false) } else { v };
    io.out(&lines_for(&shown, Some(&io.env)));
    0
}

#[cfg(test)]
mod tests {
    // Catches (Paul's walk, REN-3177): login closing on "Next: Add to Claude Code: claude mcp add …" right after it
    // gave the agents Impeccable's tools itself, while any other next step stays.
    #[test]
    fn login_leaves_out_the_agent_tools_step_it_just_did() {
        let with = |place: &str| json!({ "next": { "id": "x", "place": place, "label": "L", "url": null, "command": "c" } });
        assert!(closing(with("agent-tools"), true, false)["next"].is_null());
        assert_eq!(closing(with("agent-tools"), false, false)["next"]["place"], "agent-tools");
        assert_eq!(closing(with("github"), true, false)["next"]["place"], "github");
        // Greptile on #1944: the CLI's own "impeccable loop connect" sentence already printed, so the closing lines
        // don't name it again; without that sentence they still do.
        // Loop is never promoted to the next step, so with only Loop left there is none.
        let only_loop = json!({
            "next": { "id": "x", "place": "agent-tools", "label": "L", "url": null, "command": "c" },
            "places": [
                { "kind": "agent-tools", "state": "off", "step": { "id": "x", "place": "agent-tools", "label": "L", "command": "c" } },
                { "kind": "extension", "state": "off", "step": null },
                { "kind": "loop", "state": "off", "step": { "id": "try-loop", "place": "loop", "label": "Try Loop", "command": "npx impeccable loop install" } },
                { "kind": "github", "state": "off", "step": { "id": "gh", "place": "github", "label": "Add to GitHub", "url": "https://github.com/apps/x" } },
            ],
        });
        assert_eq!(closing(only_loop.clone(), true, false)["next"]["id"], "gh");
        let mut no_github = only_loop;
        no_github["places"][3]["step"] = Value::Null;
        assert!(closing(no_github, true, false)["next"].is_null());
        let repair = json!({ "next": { "id": "repair-agent", "place": "agent", "label": "Repair", "url": null, "command": "npx impeccable loop connect" } });
        assert!(closing(repair.clone(), false, true)["next"].is_null());
        assert_eq!(closing(repair, false, false)["next"]["id"], "repair-agent");
    }

    use super::*;
    use serde_json::json;

    fn example() -> Value {
        json!({ "version": 1, "at": "2026-11-14T09:00:00Z",
          "person": { "name": "Ada", "login": "ada" }, "signIn": { "github": true, "google": false },
          "plan": { "tier": "free", "trialEndsAt": null },
          "projects": [{ "id": "p_3f9c", "name": "pristine", "current": true, "repository": null, "lastSeenAt": "2026-11-14T08:59:40Z", "on": { "agent": true, "pullRequests": false } }],
          "places": [
            { "kind": "agent", "state": "on", "count": 1, "lastSeenAt": "2026-11-14T08:59:40Z", "step": null },
            { "kind": "agent-tools", "state": "off", "count": 0, "lastSeenAt": null, "step": { "id": "add-agent-tools", "place": "agent-tools", "label": "Add to Claude Code", "url": null, "command": "claude mcp add --transport http impeccable https://api.impeccable.style/mcp" } },
            { "kind": "loop", "state": "quiet", "count": 1, "lastSeenAt": null, "step": null },
            { "kind": "extension", "state": "needs-pro", "count": 0, "lastSeenAt": null, "step": { "id": "upgrade", "place": "extension", "label": "Get Pro", "url": "https://impeccable.style/pro", "command": null } },
            { "kind": "github", "state": "unavailable", "count": 0, "lastSeenAt": null, "step": null },
            { "kind": "telepathy", "state": "on", "count": 1, "lastSeenAt": null, "step": null },
            { "kind": "loop", "state": "sideways", "count": 1, "lastSeenAt": null, "step": null }
          ],
          "next": { "id": "add-github", "place": "github", "label": "Add to GitHub", "url": "https://github.com/apps/impeccable-critique/installations/new", "command": null } })
    }

    #[test]
    fn draws_the_places_and_the_services_next_step_as_given() {
        assert_eq!(
            lines(&example()),
            "Connected: Impeccable CLI, Loop (quiet), telepathy.\n\
             Not connected yet: MCP tools.\n\
             Next: Add to GitHub:\n\
             https://github.com/apps/impeccable-critique/installations/new\n"
        );
        // When login just added MCP tools locally, never contradict with "Not connected yet: MCP tools",
        // and advance Next past agent-tools to the real remaining step.
        let mut with_tools = example();
        with_tools["next"] = json!({ "id": "add-agent-tools", "place": "agent-tools", "label": "Add to Claude Code", "url": null, "command": "claude mcp add" });
        with_tools["places"][2]["state"] = json!("off");
        with_tools["places"][2]["step"] = json!({ "id": "get-loop", "place": "loop", "label": "Get it for Mac", "url": null, "command": "impeccable loop install" });
        let closed = closing(with_tools, true, false);
        let text = lines(&closed);
        assert!(text.contains("Connected: Impeccable CLI, MCP tools (ready on next agent session), telepathy.\n"), "{text}");
        assert!(text.contains("Not connected yet: Loop.\n"), "{text}");
        assert!(!text.contains("Not connected yet: MCP tools"), "{text}");
        // Loop is never promoted to the next step: the service never makes it one.
        assert!(!text.contains("loop install"), "{text}");

        // Both bare `impeccable …` and `npx impeccable …` service commands follow IMPECCABLE_SELF.
        let beta_env = std::collections::HashMap::from([(
            "IMPECCABLE_SELF".into(),
            "npx impeccable@4.13.11-beta.1".into(),
        )]);
        assert_eq!(
            runnable_command("impeccable loop connect".into(), Some(&beta_env)),
            "npx impeccable@4.13.11-beta.1 loop connect"
        );
        assert_eq!(
            runnable_command("npx impeccable loop connect".into(), Some(&beta_env)),
            "npx impeccable@4.13.11-beta.1 loop connect"
        );
        assert_eq!(
            runnable_command("npx -y impeccable loop connect".into(), Some(&beta_env)),
            "npx impeccable@4.13.11-beta.1 loop connect"
        );
    }

    #[test]
    fn person_and_account_labels_show_signed_in_identity() {
        let prod = Account { issuer: crate::config::DEFAULT_ACCOUNT_URL.into(), home: std::env::temp_dir() };
        let staging = Account { issuer: "https://api.impeccable-staging.style".into(), home: std::env::temp_dir() };
        assert_eq!(account_label(&prod, Some(&example())), "@ada");
        assert_eq!(account_label(&staging, Some(&example())), "@ada · Impeccable (api.impeccable-staging.style)");
        assert_eq!(account_label(&prod, None), "Impeccable");
        let full = json!({ "person": { "name": "Jane Doe", "login": "janedoe" } });
        assert_eq!(account_label(&prod, Some(&full)), "Jane Doe (@janedoe)");
        let email_only = json!({ "person": { "name": "Jane Doe", "login": "jane@example.com" } });
        assert_eq!(person_label(&email_only).as_deref(), Some("Jane Doe (jane@example.com)"));
        let name_only = json!({ "person": { "name": "Jane Doe", "login": null } });
        assert_eq!(person_label(&name_only).as_deref(), Some("Jane Doe"));
        let bidi = json!({ "person": { "name": "Jane \u{202E}Doe\u{200B}", "login": "janedoe\u{2066}" } });
        assert_eq!(person_label(&bidi).as_deref(), Some("Jane Doe (@janedoe)"));
    }

    #[test]
    fn an_account_without_pro_is_never_pointed_at_it() {
        // Catches (Paul, 17 Nov): setup lines steering an account toward Pro before it's on sale.
        let mut v = example();
        v["next"] = json!({ "id": "upgrade", "place": "extension", "label": "Get Pro", "url": "https://impeccable.style/pro", "command": null });
        let text = lines(&v);
        assert!(!text.contains("Pro") && !text.contains("Next"), "{text}");
    }

    #[test]
    fn no_next_step_draws_none_and_a_command_wins_over_a_url() {
        let mut v = example();
        v["next"] = Value::Null;
        assert!(!lines(&v).contains("Next"));
        v["next"] = json!({ "id": "sign-in-agent", "place": "agent", "label": "Sign in", "url": "https://x.test/", "command": "npx impeccable login" });
        assert!(lines(&v).ends_with("Next: Sign in: npx impeccable login\n"));
        // A url that isn't https is never shown to open.
        v["next"] = json!({ "id": "get-loop", "place": "loop", "label": "Get it for Mac", "url": "javascript:alert(1)", "command": null });
        assert!(lines(&v).ends_with("Next: Get it for Mac\n"));
    }

    // Catches a machine's reported problem dropped from status, or drawn with its
    // terminal escapes.
    #[test]
    fn names_what_a_machine_reported_before_the_repair_step() {
        let mut v = example();
        v["places"][0]["fix"] = json!({ "line": "A change to Impeccable didn't finish on your Linux machine\u{1b}[2J", "command": "npx impeccable loop connect" });
        v["next"] = json!({ "id": "repair-agent", "place": "agent", "label": "Repair", "url": null, "command": "npx impeccable loop connect" });
        let text = lines(&v);
        assert!(
            text.ends_with("A change to Impeccable didn't finish on your Linux machine[2J.\nNext: Repair: npx impeccable loop connect\n"),
            "{text}"
        );
        assert!(!lines(&example()).contains("finish"));
    }

    #[test]
    fn names_the_current_project_only() {
        let mut v = example();
        assert_eq!(project_line(&v).as_deref(), Some("This project: pristine.\n"));
        v["projects"][0]["repository"] = json!({ "owner": "ada", "name": "pristine", "url": "https://github.com/ada/pristine" });
        assert_eq!(project_line(&v).as_deref(), Some("This project: pristine (https://github.com/ada/pristine).\n"));
        v["projects"][0]["current"] = false.into();
        assert_eq!(project_line(&v), None);
    }

    #[test]
    fn a_server_string_never_carries_a_terminal_escape() {
        let mut v = example();
        v["next"]["label"] = "Add\u{1b}[31m to\nGitHub".into();
        assert!(lines(&v).ends_with("Next: Add[31m toGitHub:\nhttps://github.com/apps/impeccable-critique/installations/new\n"));
    }

    #[test]
    fn refuses_an_unknown_version() {
        let mut v = example();
        assert!(usable(&v));
        v["version"] = 2.into();
        assert!(!usable(&v));
    }

    // Catches Loop offered to Free after install's sign-in, or withheld from a paid plan.
    #[test]
    fn loop_comes_with_every_plan_but_free() {
        for (tier, want) in [("free", false), ("pro", true), ("team", true)] {
            let mut v = example();
            v["plan"]["tier"] = tier.into();
            assert_eq!(plan_includes_loop(&v), want, "{tier}");
        }
        assert!(!plan_includes_loop(&json!({})));
    }

    #[test]
    fn plan_line_shows_active_paid_and_trial_tiers_and_omits_free() {
        assert_eq!(plan_line(&example()), None);
        assert_eq!(plan_line(&json!({})), None);

        let pro = json!({ "plan": { "tier": "pro", "trialEndsAt": null } });
        assert_eq!(plan_line(&pro).as_deref(), Some("Plan: Pro.\n"));

        let pro_trial = json!({ "plan": { "tier": "pro", "trialEndsAt": "2026-12-28T00:00:00.000Z" } });
        assert_eq!(plan_line(&pro_trial).as_deref(), Some("Plan: Pro trial (ends 2026-12-28).\n"));

        let team = json!({ "plan": { "tier": "team", "trialEndsAt": null } });
        assert_eq!(plan_line(&team).as_deref(), Some("Plan: Team.\n"));

        let team_trial = json!({ "plan": { "tier": "team", "trialEndsAt": "2027-01-10T12:30:00Z" } });
        assert_eq!(plan_line(&team_trial).as_deref(), Some("Plan: Team trial (ends 2027-01-10).\n"));

        let escaped = json!({ "plan": { "tier": "pro", "trialEndsAt": "2026-12-28\u{1b}[31m" } });
        assert_eq!(plan_line(&escaped).as_deref(), Some("Plan: Pro trial (ends 2026-12-28[31m).\n"));
    }
    fn with_news(news: Value) -> Value {
        let mut v = example();
        v["plan"]["tier"] = json!("pro");
        v["news"] = news;
        v
    }

    // Catches: the news block appearing on a read without a usable list, a malformed item breaking the rest, or a
    // service string reaching the terminal with control or bidi characters in it.
    #[test]
    fn news_lists_only_named_items_with_words_and_cleans_them() {
        assert!(news_rows(&example()).is_empty());
        assert_eq!(news_text(&example()), None);
        for bad in [json!(null), json!("Worlds"), json!({ "name": "Worlds", "say": "x" }), json!([])] {
            assert_eq!(news_text(&with_news(bad.clone())), None, "{bad}");
        }
        let v = with_news(json!([
            { "id": "worlds", "name": "Worlds", "say": "Give this app a look" },
            { "id": "no-say", "name": "Taste" },
            { "id": "no-name", "say": "Remember this" },
            { "id": "numbers", "name": 7, "say": "x" },
            { "id": "blank", "name": "\u{200B}", "say": "x" },
            "not an object",
            { "id": "foundations", "name": "Found\u{1b}[31mations", "say": "What is\u{202E} this app missing?\n" }
        ]));
        assert_eq!(
            news_rows(&v),
            vec![
                ("Worlds".to_string(), "\"Give this app a look\"".to_string()),
                ("Found[31mations".to_string(), "\"What is this app missing?\"".to_string()),
            ]
        );
        assert_eq!(
            news_text(&v).as_deref(),
            Some("New in your Impeccable. Say any of these to your agent:\n  Worlds           \"Give this app a look\"\n  Found[31mations  \"What is this app missing?\"\n")
        );
    }

    // Catches: the column drifting when a name has characters wider than one byte.
    #[test]
    fn news_names_line_up_by_character_not_byte() {
        let v = with_news(json!([
            { "id": "a", "name": "Café", "say": "one" },
            { "id": "b", "name": "Worlds", "say": "two" }
        ]));
        assert_eq!(
            news_text(&v).as_deref(),
            Some("New in your Impeccable. Say any of these to your agent:\n  Café    \"one\"\n  Worlds  \"two\"\n")
        );
    }

    // Catches: login's news going to stdout (which a script reads) or printing anything for a read without news.
    #[test]
    fn print_news_writes_plain_lines_to_stderr_away_from_a_terminal() {
        let (mut io, cap) = Io::captured("", std::env::temp_dir(), Default::default());
        print_news(&mut io, &example());
        assert!(cap.stderr.borrow().is_empty());
        let v = with_news(json!([{ "id": "worlds", "name": "Worlds", "say": "Give this app a look" }]));
        print_news(&mut io, &v);
        assert!(cap.stdout.borrow().is_empty());
        assert_eq!(
            String::from_utf8(cap.stderr.borrow().clone()).unwrap(),
            "\nNew in your Impeccable. Say any of these to your agent:\n  Worlds  \"Give this app a look\"\n"
        );
    }

    // Catches: `impeccable pro` touching the service, or creating account state, for a person who never signed in,
    // and reading on after its deadline.
    #[test]
    fn quiet_news_reads_nothing_when_signed_out_or_out_of_time() {
        let home = std::env::temp_dir().join(format!("pro-news-{}", crate::oauth::random_b64(12)));
        let env: std::collections::HashMap<String, String> =
            [("IMPECCABLE_HOME".to_string(), home.to_string_lossy().into_owned())].into();
        let (io, _) = Io::captured("", std::env::temp_dir(), env.clone());
        let account = Account::from_env(&env).unwrap();
        let started = std::time::Instant::now();
        assert_eq!(news_quietly(&io, &account), None);
        assert_eq!(news_quietly_by(&io, &account, std::time::Instant::now()), None);
        assert!(started.elapsed() < std::time::Duration::from_millis(500));
        assert!(!home.join("account").exists(), "a signed-out read left account state behind");
        let _ = std::fs::remove_dir_all(&home);
    }
}
