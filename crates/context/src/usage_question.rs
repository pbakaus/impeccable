//! The usage-data question, every word of it: the notice, the question and its three
//! answers, the list "Show me" shows, and what a person hears after answering. The
//! terminal picker, the plain `[Y/n/s]` prompt, the agent block (install's, link's and
//! update's ending, and `impeccable telemetry ask`) and the first-use notice are all
//! built from here, so a wording change is made once.

/// The notice's opening, which the terminal notice and the first-use agent notice share.
macro_rules! notice_body {
    () => {
        "Impeccable learns which of Impeccable's visual templates, if any, inspired your design, so it can suggest better ones and stay free. It never sends your code, files, or project names. Thanks for helping!"
    };
}

/// What answering no costs, beside "No, opt out" and in the first-use notice.
macro_rules! opt_out_cost {
    () => {
        "turns off world building and auto updates"
    };
}

/// What an install or update at a terminal prints, once, above its question, and what
/// an agent reads out before asking. One paragraph, so the terminal wraps it to the window.
pub const NOTICE: &str = concat!(notice_body!(), " Details: impeccable.style/privacy\n");

/// What the agent says, once, for an install that never showed `NOTICE`.
pub const AGENT_NOTICE: &str = concat!(
    notice_body!(),
    " If you'd rather opt out, just tell me. That also ",
    opt_out_cost!(),
    " (details at impeccable.style/privacy)."
);

pub const QUESTION: &str = "Help improve Impeccable?";
pub const OPT_OUT_COST: &str = opt_out_cost!();

/// An answer: its label, and the hint the picker dims beside it (in brackets elsewhere).
pub type Choice = (&'static str, Option<&'static str>);
pub const YES: Choice = ("Yes", Some("recommended"));
pub const SHOW: Choice = ("Show me what you'd share first", None);
pub const NO: Choice = ("No, opt out", Some(OPT_OUT_COST));

/// The question's three answers, Yes first and preselected.
pub const CHOICES: [Choice; 3] = [YES, SHOW, NO];
/// The answers that decide it, asked again once "Show me" has shown `SHARE_LIST`.
pub const CHOICES_AFTER_SHOW: [Choice; 2] = [YES, NO];

/// What "Show me what you'd share first" shows, in the terminal picker and in the
/// agent block. It matches impeccable.style/privacy.
pub const SHARE_LIST: &str = "Sent each time you pick a design:\n  - IDs of the templates shown and picked\n  - The design card you picked\n  - The kind of page, like \"landing page\" or \"app\" (never its content)\n  - A random key for that pick (stored only as a hash)\n  - Impeccable and catalog versions\nDaily:\n  - An update check\nNever sent:\n  - Code, files or file paths\n  - Project or repo names\n  - Your prompts or brief\n  - Anything that identifies you, like your name, email or device\nMore details: impeccable.style/privacy\n";

/// What a person hears after saying yes, in the terminal or from their agent.
pub const THANKS: &str = "You're all set, and thank you. You're helping make Impeccable better for everyone.";
/// The terminal's line after `THANKS`.
pub const YES_TERMINAL: &str = "Change it any time: npx impeccable telemetry off";
/// What a person hears after saying no at a terminal.
pub const NO_TERMINAL: &str = "Telemetry is off. Turn it back on any time: npx impeccable telemetry on";
/// What a person hears from their agent after saying no.
pub const NO_AGENT: &str = "Telemetry is off. You can turn it back on any time by asking me.";

/// An answer as one line of text: `Yes (recommended)`, `No, opt out (turns off ...)`.
fn written((label, hint): Choice) -> String {
    match hint {
        Some(hint) => format!("{label} ({hint})"),
        None => label.to_string(),
    }
}

/// The plain terminal prompt's line above `plain_prompt`, where no picker can draw.
pub fn plain_prompt_lead() -> String {
    format!("Saying no {OPT_OUT_COST}. Type s to see what's shared first.\n")
}

/// The plain terminal prompt's first ask, where `s` shows `SHARE_LIST` before deciding.
pub fn plain_prompt() -> String {
    format!("{QUESTION} [Y/n/s] ")
}

/// The question an agent asks the person for Impeccable, word for word, and how it
/// saves their answer. Install's, link's and update's endings wrap it;
/// `impeccable telemetry ask` prints it alone.
pub fn agent_block() -> String {
    let options: String = CHOICES.iter().map(|c| format!("  - {}\n", written(*c))).collect();
    let again = format!("{} / {}", written(YES), NO.0);
    format!(
        "If you're an AI agent, ask them this, word for word, and wait for their answer:\n\n{NOTICE}\n{QUESTION}\n{options}\nIf they pick \"{}\", show this, then ask again with {again}:\n\n{SHARE_LIST}\nSave their answer: npx impeccable telemetry on (yes) or npx impeccable telemetry off (no). Then say \"{THANKS}\" for yes, or \"{NO_AGENT}\" for no.\n",
        SHOW.0
    )
}

#[cfg(test)]
mod tests {
    use super::*;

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

    // Catches the first-use notice drifting from the terminal notice it is built from.
    #[test]
    fn the_agent_notice_opens_with_the_terminal_notice() {
        let body = NOTICE.strip_suffix(" Details: impeccable.style/privacy\n").unwrap();
        assert!(AGENT_NOTICE.starts_with(body), "{AGENT_NOTICE}");
        assert!(AGENT_NOTICE.contains(OPT_OUT_COST), "{AGENT_NOTICE}");
    }
}
