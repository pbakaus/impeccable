//! The usage-data question, every word of it: the notice, the question and its three
//! answers, the list "Show me" shows, and what a person hears after answering. The
//! agent block (World Builder's stop in `concept-seed`, and `impeccable telemetry ask`)
//! is built from here, so a wording change is made once.

/// What an agent reads out before asking.
pub const NOTICE: &str = "Impeccable learns which of Impeccable's visual templates, if any, inspired your design, so it can suggest better ones and stay free. It never sends your code, files, or project names. Thanks for helping! Details: impeccable.style/privacy\n";

pub const QUESTION: &str = "Help improve Impeccable?";
pub const OPT_OUT_COST: &str = "turns off world building and auto updates";

/// An answer: its label, and the hint written in brackets beside it.
pub type Choice = (&'static str, Option<&'static str>);
pub const YES: Choice = ("Yes", Some("recommended"));
pub const SHOW: Choice = ("Show me what you'd share first", None);
pub const NO: Choice = ("No, opt out", Some(OPT_OUT_COST));

/// The question's three answers, Yes first.
pub const CHOICES: [Choice; 3] = [YES, SHOW, NO];

/// What "Show me what you'd share first" shows. It matches impeccable.style/privacy.
pub const SHARE_LIST: &str = "Sent each time you pick a design:\n  - IDs of the templates shown and picked\n  - The design card you picked\n  - The kind of page, like \"landing page\" or \"app\" (never its content)\n  - A random key for that pick (stored only as a hash)\n  - Impeccable and catalog versions\nDaily:\n  - An update check\nNever sent:\n  - Code, files or file paths\n  - Project or repo names\n  - Your prompts or brief\n  - Anything that identifies you, like your name, email or device\nMore details: impeccable.style/privacy\n";

/// What a person hears from their agent after saying yes.
pub const THANKS: &str = "You're all set, and thank you. You're helping make Impeccable better for everyone.";
/// What a person hears from their agent after saying no.
pub const NO_AGENT: &str = "Telemetry is off. You can turn it back on any time by asking me.";

/// An answer as one line of text: `Yes (recommended)`, `No, opt out (turns off ...)`.
fn written((label, hint): Choice) -> String {
    match hint {
        Some(hint) => format!("{label} ({hint})"),
        None => label.to_string(),
    }
}

/// The question an agent asks the person for Impeccable, word for word, and how it
/// saves their answer. `impeccable telemetry ask` prints it.
pub fn agent_block() -> String {
    agent_block_saving_with("npx impeccable telemetry")
}

/// `agent_block`, saving the answer with `telemetry_cmd on|off`: World Builder names
/// the launcher that ran it, which needs no npm and no network.
pub fn agent_block_saving_with(telemetry_cmd: &str) -> String {
    let options: String = CHOICES.iter().map(|c| format!("  - {}\n", written(*c))).collect();
    let again = format!("{} / {}", written(YES), NO.0);
    format!(
        "If you're an AI agent, ask them this, word for word, and wait for their answer:\n\n{NOTICE}\n{QUESTION}\n{options}\nIf they pick \"{}\", show this, then ask again with {again}:\n\n{SHARE_LIST}\nSave their answer: {telemetry_cmd} on (yes) or {telemetry_cmd} off (no). Then say \"{THANKS}\" for yes, or \"{NO_AGENT}\" for no.\n",
        SHOW.0
    )
}

/// What the person hears when their answer could not be saved.
pub const NOT_SAVED: &str = "I couldn't save your answer on this computer, so I'll use it for this design and may ask again next time. If this keeps happening, please let us know: github.com/pbakaus/impeccable/issues";

/// `concept-seed`'s flag carrying an answer that could not be saved (`yes` or `no`).
pub const ANSWER_FLAG: &str = "--usage-answer";

/// What a failed `telemetry on|off` adds for an agent that ran it to save the
/// person's answer to World Builder's question: the answer goes on the rerun instead,
/// and holds for that design only.
pub fn unsaved_answer(on: bool) -> String {
    format!(
        "If you ran this to save the person's answer to World Builder's usage question, tell them, word for word: \"{NOT_SAVED}\" Then re-run the concept-seed command you were given with `{ANSWER_FLAG} {}` added. Their answer holds for this design only. Never add that flag for an answer the person did not give.\n",
        if on { "yes" } else { "no" }
    )
}

/// `concept-seed`'s exit code when it stopped so the agent asks the person the usage
/// question. Its other failures exit 1.
pub const EXIT_ASK_PERSON: i32 = 2;

/// World Builder's stop, for a person nobody has asked yet: the usage question, then
/// a rerun of `seed_cmd` (the same roll, arguments kept) once the answer is saved
/// with `telemetry_cmd on|off`. Nothing is rolled or sent until then.
pub fn world_builder_ask(seed_cmd: &str, telemetry_cmd: &str) -> String {
    format!(
        "USAGE_QUESTION_FIRST: the dice stay in the cup until the person has answered one question. Nothing was rolled and nothing was sent.\n\n{}\nOnce their answer is saved, re-run this exact command and follow what it prints: `{seed_cmd}`. Either answer lets it run. Do not answer for them, skip the question, or go on without the roll.\n",
        agent_block_saving_with(telemetry_cmd)
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    // Catches: the line a person hears when their answer could not be saved drifting
    // from the agreed wording.
    #[test]
    fn the_unsaved_answer_line_is_the_agreed_wording() {
        assert_eq!(NOT_SAVED, "I couldn't save your answer on this computer, so I'll use it for this design and may ask again next time. If this keeps happening, please let us know: github.com/pbakaus/impeccable/issues");
        assert!(unsaved_answer(true).contains(&format!("\"{NOT_SAVED}\"")) && unsaved_answer(true).contains("`--usage-answer yes`") && unsaved_answer(false).contains("`--usage-answer no`"));
    }

    // Catches a wording change that reaches one route and not another: the agent
    // block is pinned whole, so any change to it is made here on purpose.
    #[test]
    fn the_agent_block_is_pinned_word_for_word() {
        assert_eq!(
            agent_block(),
            "If you're an AI agent, ask them this, word for word, and wait for their answer:\n\
             \n\
             Impeccable learns which of Impeccable's visual templates, if any, inspired your design, so it can suggest better ones and stay free. It never sends your code, files, or project names. Thanks for helping! Details: impeccable.style/privacy\n\
             \n\
             Help improve Impeccable?\n\
             \x20 - Yes (recommended)\n\
             \x20 - Show me what you'd share first\n\
             \x20 - No, opt out (turns off world building and auto updates)\n\
             \n\
             If they pick \"Show me what you'd share first\", show this, then ask again with Yes (recommended) / No, opt out:\n\
             \n\
             Sent each time you pick a design:\n\
             \x20 - IDs of the templates shown and picked\n\
             \x20 - The design card you picked\n\
             \x20 - The kind of page, like \"landing page\" or \"app\" (never its content)\n\
             \x20 - A random key for that pick (stored only as a hash)\n\
             \x20 - Impeccable and catalog versions\n\
             Daily:\n\
             \x20 - An update check\n\
             Never sent:\n\
             \x20 - Code, files or file paths\n\
             \x20 - Project or repo names\n\
             \x20 - Your prompts or brief\n\
             \x20 - Anything that identifies you, like your name, email or device\n\
             More details: impeccable.style/privacy\n\
             \n\
             Save their answer: npx impeccable telemetry on (yes) or npx impeccable telemetry off (no). Then say \"You're all set, and thank you. You're helping make Impeccable better for everyone.\" for yes, or \"Telemetry is off. You can turn it back on any time by asking me.\" for no.\n"
        );
    }
}
