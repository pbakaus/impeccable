//! Files outside the project: other tools' user settings and rule files.
//!
//! Impeccable puts its session lines there (the SessionStart hook in Claude Code's and Codex's
//! user settings, or a short block in a hookless agent's user rule file) only after the person
//! says yes: `"agentFiles": true` in `~/.impeccable/config.json`. `login` asks at a terminal;
//! `loop connect` is the yes for what it connects. Taking Impeccable's own lines out never
//! waits for an answer: logout does it, and so does the sync whenever a line no longer belongs.
use impeccable_common::Io;
use serde_json::Value;

/// The user-config key holding the answer.
const KEY: &str = "agentFiles";

/// The recorded answer: `Some(true)` yes, `Some(false)` no, `None` not asked yet.
pub(crate) fn answer(env: &impeccable_context::util::Env) -> Option<bool> {
    let path = impeccable_context::telemetry::user_config_path(env);
    let text = std::fs::read_to_string(path).ok()?;
    serde_json::from_str::<Value>(&text).ok()?.get(KEY)?.as_bool()
}

/// Whether Impeccable may add its lines to files outside the project.
pub(crate) fn allowed(env: &impeccable_context::util::Env) -> bool {
    answer(env) == Some(true)
}

fn save(io: &Io, yes: bool) -> Result<(), String> {
    impeccable_context::telemetry::update_user_config(&io.env, |m: &mut serde_json::Map<String, Value>| {
        m.insert(KEY.to_string(), Value::Bool(yes));
        true
    })
    .map(|_| ())
    .map_err(|e| e.to_string())
}

/// The files a yes lets Impeccable change, as the question names them.
fn files(io: &Io) -> Vec<String> {
    let home = std::path::PathBuf::from(impeccable_context::util::homedir(&io.env));
    let shown = |p: &std::path::Path| match p.strip_prefix(&home) {
        Ok(rest) => format!("~/{}", rest.to_string_lossy().replace('\\', "/")),
        Err(_) => p.to_string_lossy().replace('\\', "/"),
    };
    let mut out: Vec<String> = crate::claude_session::config_dirs(io)
        .into_iter()
        .filter(|r| r.is_dir())
        .map(|r| shown(&r.join("settings.json")))
        .collect();
    if let Some((_, root)) = crate::loop_connect::codex(io) {
        out.push(shown(&root.join("hooks.json")));
        out.push(shown(&root.join("config.toml")));
    }
    for (_, file) in crate::agent_block::user_rule_files(io) {
        let file = shown(&file);
        if !out.contains(&file) && !file.ends_with("/CLAUDE.md") {
            out.push(file);
        }
    }
    out
}

/// What a yes does, the same words at a terminal and in the question an agent asks.
pub(crate) fn what_yes_does(list: &str) -> String {
    format!("At the start of every session, your agents are told to use Impeccable for design work, to critique UI before a pull request, and to ask you through Loop. That adds a few lines to {list}, outside this project. Logging out takes them out again.")
}

/// What a no means, said before the person answers.
pub(crate) const WHAT_NO_MEANS: &str = "Your agents won't know to use Impeccable for design work or to critique UI before a pull request unless you ask each time, and their questions won't come to you through Loop. Nothing is written outside this project.";

/// The files a yes changes, joined for the question, when there are any.
pub(crate) fn files_listed(io: &Io) -> Option<String> {
    let files = files(io);
    (!files.is_empty()).then(|| files.join(", "))
}

/// After a sign-in: ask once, at a terminal, whether Impeccable may add its session lines to the
/// agents' user settings. Without a terminal (an agent ran `login`) nothing is asked or written
/// here: login's closing questions tell the agent to ask the person (`login_questions`). Returns
/// whether the answer is yes.
pub(crate) fn ask_after_sign_in(io: &mut Io) -> bool {
    if let Some(yes) = answer(&io.env) {
        return yes;
    }
    let Some(list) = files_listed(io) else { return false };
    if !impeccable_account::uploads::at_terminal(io) {
        return false;
    }
    io.err(&format!(
        "\nLet Impeccable add its session lines to your agents? We strongly recommend yes.\nYes: {}\nNo: {WHAT_NO_MEANS}\nAdd them? [Y/n] ",
        what_yes_does(&list)
    ));
    let mut line = String::new();
    let read = std::io::stdin().read_line(&mut line).unwrap_or(0);
    let yes = crate::loop_connect::yes_answer(read, &line);
    if let Err(e) = save(io, yes) {
        io.err(&format!("Couldn't record your answer: {e}\n"));
        return false;
    }
    yes
}

/// `login --agent-files yes|no`: the person's answer, given to their agent, recorded. A yes also
/// adds the session lines now, as the terminal question's yes does.
pub(crate) fn record(io: &mut Io, yes: bool) -> Result<(), String> {
    save(io, yes)?;
    if yes && impeccable_account::sign_in_recorded(io) && crate::loop_connect::known_account(io) && !crate::install_sign_in::own_home(&io.env) {
        crate::claude_session::install_all(io);
        crate::codex_session::install(io);
        // Agents without a session hook (Gemini CLI, Copilot, opencode) get their lines from the
        // switch sync, which now has the yes: start it rather than wait for the next boot.
        crate::setup_report::spawn_refresh(io, "switches-refresh");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    // Catches: a sign-in with no one at a terminal writing into the agents' user
    // settings, the question not naming the files, or a recorded answer being asked again.
    #[test]
    fn nobody_at_a_terminal_is_told_how_to_answer_and_nothing_is_written() {
        let home = std::env::temp_dir().join(format!("agent-consent-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&home);
        std::fs::create_dir_all(home.join(".claude")).unwrap();
        let env = std::collections::HashMap::from([
            ("HOME".to_string(), home.to_string_lossy().into_owned()),
            ("USERPROFILE".to_string(), home.to_string_lossy().into_owned()),
            ("IMPECCABLE_HOME".to_string(), home.join(".impeccable").to_string_lossy().into_owned()),
        ]);
        let (mut io, out) = impeccable_common::Io::captured("", home.clone(), env.clone());
        assert!(!super::ask_after_sign_in(&mut io));
        drop(io);
        let said = String::from_utf8(out.stderr.borrow().clone()).unwrap();
        assert!(said.is_empty(), "login's closing questions ask through the agent, not this: {said}");
        assert_eq!(super::answer(&env), None, "no answer is recorded for the person");
        assert!(!home.join(".claude/settings.json").exists());

        std::fs::create_dir_all(home.join(".impeccable")).unwrap();
        std::fs::write(home.join(".impeccable/config.json"), "{\"agentFiles\": true}").unwrap();
        let (mut io, out) = impeccable_common::Io::captured("", home.clone(), env.clone());
        assert!(super::ask_after_sign_in(&mut io));
        drop(io);
        assert!(out.stderr.borrow().is_empty(), "a recorded yes is never asked again");
        std::fs::write(home.join(".impeccable/config.json"), "{\"agentFiles\": false}").unwrap();
        let (mut io, _) = impeccable_common::Io::captured("", home.clone(), env);
        assert!(!super::ask_after_sign_in(&mut io));
        let _ = std::fs::remove_dir_all(&home);
    }
}
