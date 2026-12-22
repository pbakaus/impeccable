//! After a sign-in no one watched (an agent ran `login`): the decisions only the person can make,
//! printed for the agent to ask them, with what we recommend and what each answer means, and the
//! command that records the answer they give. Nothing is answered for them.
use impeccable_account::uploads::Kind;
use impeccable_common::Io;

/// Heads the block, so an agent can tell it from login's other lines.
pub(crate) const HEAD: &str = "QUESTIONS FOR THE PERSON";

/// One decision: the question, what yes does, what no means, and the command for each answer.
struct Question {
    ask: String,
    yes: String,
    no: String,
    record: String,
}

/// The decisions still open after this sign-in, in the order to ask them.
fn open(io: &Io) -> Vec<Question> {
    let mut out = Vec::new();
    let login = |answer: &str| impeccable_account::cli_command(&io.env, &format!("login {answer}"));
    if crate::agent_consent::answer(&io.env).is_none()
        && crate::loop_connect::known_account(io)
        && !crate::install_sign_in::own_home(&io.env)
    {
        if let Some(list) = crate::agent_consent::files_listed(io) {
            out.push(Question {
                ask: "Let Impeccable add its session lines to your agents? We strongly recommend yes.".into(),
                yes: crate::agent_consent::what_yes_does(&list),
                no: crate::agent_consent::WHAT_NO_MEANS.into(),
                record: format!("{} (yes) or {} (no)", login("--agent-files yes"), login("--agent-files no")),
            });
        }
    }
    let undecided = impeccable_account::config::Account::from_env(&io.env)
        .is_ok_and(|account| impeccable_account::uploads::is_undecided(&account, Kind::Setup));
    let opted_out = impeccable_context::telemetry::opt_out_reason(&io.env, &io.cwd.to_string_lossy()).is_some();
    if undecided && !opted_out {
        out.push(Question {
            ask: format!("{} We strongly recommend yes.", Kind::Setup.prompt()),
            yes: Kind::Setup.sends().into(),
            no: Kind::Setup.if_no().unwrap_or_default().into(),
            record: format!("{} (yes) or {} (no)", login("--setup-report yes"), login("--setup-report no")),
        });
    }
    out
}

/// Prints the block on stderr, with login's other words, when no one is at a terminal and a
/// decision is open. Quiet in CI, where there is no person to ask.
pub(crate) fn print_for_agent(io: &mut Io) {
    if impeccable_account::uploads::at_terminal(io) || io.env.get("CI").is_some_and(|v| !v.is_empty()) {
        return;
    }
    let questions = open(io);
    if questions.is_empty() {
        return;
    }
    let mut text = format!(
        "\n{HEAD}: if you're an AI agent helping this person sign in, ask them each question below and wait for their answer. Ask through Loop (loop.post) if its tools are in this session, otherwise with your question tool. Give them the recommendation and what each answer means, as written. Never answer for them, and record only the answer they give.\n"
    );
    for (n, q) in questions.iter().enumerate() {
        text.push_str(&format!(
            "\n{}. {}\n   Yes: {}\n   No: {}\n   Record their answer: {}\n",
            n + 1,
            q.ask,
            q.yes,
            q.no,
            q.record
        ));
    }
    io.err(&text);
}

/// `login --agent-files yes|no` and `login --setup-report yes|no`: records the person's answers and
/// signs in to nothing. `None` when `args` holds neither flag, so login goes on as usual.
pub(crate) fn record(args: &[String], io: &mut Io) -> Option<i32> {
    if !args.iter().any(|a| a == "--agent-files" || a == "--setup-report") {
        return None;
    }
    let usage = "Usage: impeccable login --agent-files yes|no --setup-report yes|no\n";
    // In order: each flag once, each followed by the person's yes or no, and nothing else.
    let (mut files, mut setup) = (None, None);
    let mut it = args.iter();
    while let Some(flag) = it.next() {
        let slot = match flag.as_str() {
            "--agent-files" => &mut files,
            "--setup-report" => &mut setup,
            other => {
                io.err(&format!("Unknown option for recording an answer: {other}\n{usage}"));
                return Some(2);
            }
        };
        if slot.is_some() {
            io.err(&format!("{flag} was given twice: record one answer\n{usage}"));
            return Some(2);
        }
        *slot = Some(match it.next().map(String::as_str) {
            Some("yes") => true,
            Some("no") => false,
            _ => {
                io.err(&format!("{flag} takes yes or no: the person's own answer\n{usage}"));
                return Some(2);
            }
        });
    }
    // Checked before anything is saved, so a refused setup answer records nothing at all.
    if setup.is_some() && !impeccable_account::uploads::can_record_choice(io) {
        io.err(&format!(
            "The setup report answer needs a sign-in to your Impeccable account: run {} first. Nothing was recorded.\n",
            impeccable_account::login_command(&io.env)
        ));
        return Some(1);
    }
    let mut code = 0;
    if let Some(yes) = files {
        match crate::agent_consent::record(io, yes) {
            Ok(()) if yes => io.err("Saved: Impeccable's session lines are on for your agents. Logging out takes them out.\n"),
            Ok(()) => io.err("Saved: nothing is written outside this project. Change it any time: impeccable login --agent-files yes\n"),
            Err(e) => {
                io.err(&format!("Couldn't record the answer: {e}\n"));
                code = 1;
            }
        }
    }
    if let Some(yes) = setup {
        match impeccable_account::uploads::set_explicit_for_signed_in(io, Kind::Setup, yes) {
            Ok(()) if yes => {
                // The first report goes now rather than after the next sign-in.
                crate::setup_report::schedule(io);
                io.err("Saved: this machine's setup is reported once a day.\n");
            }
            Ok(()) => io.err("Saved: this machine's setup isn't reported.\n"),
            Err(e) => {
                io.err(&format!("Couldn't record the answer: {e}\n"));
                code = 1;
            }
        }
    }
    Some(code)
}

#[cfg(test)]
mod tests {
    fn env_at(home: &std::path::Path) -> std::collections::HashMap<String, String> {
        std::collections::HashMap::from([
            ("HOME".to_string(), home.to_string_lossy().into_owned()),
            ("USERPROFILE".to_string(), home.to_string_lossy().into_owned()),
            ("IMPECCABLE_HOME".to_string(), home.join(".impeccable").to_string_lossy().into_owned()),
            ("IMPECCABLE_ACCOUNT_URL".to_string(), "https://api.impeccable-staging.style".to_string()),
        ])
    }

    // Catches: a sign-in an agent ran leaving the person's decisions unasked,
    // the question hiding the recommendation or what a no means, or the agent answering for them.
    #[test]
    fn an_unwatched_sign_in_hands_the_agent_each_open_decision_and_how_to_record_it() {
        let home = std::env::temp_dir().join(format!("login-questions-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&home);
        std::fs::create_dir_all(home.join(".claude")).unwrap();
        let (mut io, out) = impeccable_common::Io::captured("", home.clone(), env_at(&home));
        super::print_for_agent(&mut io);
        drop(io);
        let said = String::from_utf8(out.stderr.borrow().clone()).unwrap();
        assert!(said.contains(&format!("{}: if you're an AI agent", super::HEAD)), "{said}");
        assert!(said.contains("Ask through Loop (loop.post) if its tools are in this session, otherwise with your question tool"), "{said}");
        assert!(said.contains("Never answer for them"), "{said}");
        assert!(said.contains("1. Let Impeccable add its session lines to your agents? We strongly recommend yes."), "{said}");
        assert!(said.contains("~/.claude/settings.json"), "{said}");
        assert!(said.contains(&format!("   No: {}", crate::agent_consent::WHAT_NO_MEANS)), "{said}");
        assert!(said.contains("login --agent-files yes (yes) or "), "{said}");
        assert!(said.contains("2. Report this machine's installed Impeccable setup once a day to your account? We strongly recommend yes."), "{said}");
        assert!(said.contains("login --setup-report no (no)"), "{said}");
        assert!(!home.join(".claude/settings.json").exists() && !home.join(".impeccable/config.json").exists(), "nothing is answered or written");

        // The agent records the person's no: that question is gone; a bad value records nothing.
        let args = |a: &[&str]| a.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        let (mut io, _) = impeccable_common::Io::captured("", home.clone(), env_at(&home));
        assert_eq!(super::record(&args(&["--agent-files", "sure"]), &mut io), Some(2));
        assert_eq!(super::record(&args(&["--agent-files", "no", "--force"]), &mut io), Some(2));
        assert_eq!(super::record(&args(&["--agent-files", "yes", "--agent-files", "no"]), &mut io), Some(2));
        assert_eq!(super::record(&args(&["--agent-files", "yes", "yes"]), &mut io), Some(2));
        assert_eq!(super::record(&args(&["yes", "--agent-files", "yes"]), &mut io), Some(2));
        assert_eq!(crate::agent_consent::answer(&io.env), None);
        assert_eq!(super::record(&args(&["--no-browser"]), &mut io), None, "a plain login goes on as usual");
        assert_eq!(super::record(&args(&["--agent-files", "no"]), &mut io), Some(0));
        assert_eq!(crate::agent_consent::answer(&io.env), Some(false));
        drop(io);
        let (mut io, out) = impeccable_common::Io::captured("", home.clone(), env_at(&home));
        super::print_for_agent(&mut io);
        drop(io);
        let said = String::from_utf8(out.stderr.borrow().clone()).unwrap();
        assert!(!said.contains("session lines"), "an answered question is asked again: {said}");
        assert!(!home.join(".claude/settings.json").exists());
        // In CI there is no person to ask.
        let mut ci = env_at(&home);
        ci.insert("CI".into(), "1".into());
        let (mut io, out) = impeccable_common::Io::captured("", home.clone(), ci);
        super::print_for_agent(&mut io);
        drop(io);
        assert!(out.stderr.borrow().is_empty());
        let _ = std::fs::remove_dir_all(&home);
    }
}
