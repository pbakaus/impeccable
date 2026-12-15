//! Ask-once hook approval across harnesses after `install`, `update`,
//! `skills install|update`, and `login`, plus the explicit `impeccable hooks trust`
//! subcommand.
//!
//! Never silently overrides a harness's user-consent trust step:
//! - At an interactive terminal, asks one plain question at the end of install
//!   whether to auto-enable/trust pending hooks, and explains manual steps if
//!   declined.
//! - In non-interactive or agent-driven runs (`-y` / piped stdin), leaves all
//!   harness trust stores untouched and prints one plain instruction for the
//!   agent to ask the person once.
//! - Passing `--trust-hooks` or running `impeccable hooks trust` applies trust
//!   explicitly (still honoring `IMPECCABLE_NO_CODEX_TRUST=1` for Codex).
use crate::codex_trust;
use impeccable_common::Io;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

const HERMES_ENABLE_TIMEOUT: Duration = Duration::from_secs(15);
const TRUST_QUESTION: &str = "Auto-enable Impeccable's hooks now?";

const HOOKS_TRUST_USAGE: &str = "Usage: impeccable hooks trust

Auto-enable and trust Impeccable's user-level design hooks across detected
harnesses (such as Codex and Hermes). Never trusts project-level or
third-party hooks.

Set IMPECCABLE_NO_CODEX_TRUST=1 to skip Codex hook trust.
";

#[derive(Debug, Default)]
struct Pending {
    codex: Option<PendingCodex>,
    hermes: Option<PendingHermes>,
}

#[derive(Debug)]
struct PendingCodex {
    hooks: Vec<codex_trust::Written>,
    cli: Option<(PathBuf, PathBuf)>,
}

#[derive(Debug)]
struct PendingHermes {
    cli: Option<PathBuf>,
}

impl Pending {
    fn is_empty(&self) -> bool {
        self.codex.is_none() && self.hermes.is_none()
    }

    fn can_auto_enable(&self) -> bool {
        self.codex.as_ref().is_some_and(|c| c.cli.is_some())
            || self.hermes.as_ref().is_some_and(|h| h.cli.is_some())
    }

    fn names(&self) -> String {
        let mut names = Vec::new();
        if self.codex.is_some() {
            names.push("Codex");
        }
        if self.hermes.is_some() {
            names.push("Hermes");
        }
        names.join(" and ")
    }
}

fn has_flag(args: &[String], flag: &str) -> bool {
    args.iter().any(|a| a == flag)
}

fn skipped_for_args(args: &[String]) -> bool {
    args.iter().any(|a| {
        matches!(
            a.as_str(),
            "-h" | "--help" | "--no-hooks" | "--project" | "--scope=project"
        )
    }) || args
        .windows(2)
        .any(|w| w[0] == "--scope" && w[1] == "project")
}

fn find_on_path(bin: &str, io: &Io) -> Option<PathBuf> {
    let path = io.env("PATH")?;
    for dir in std::env::split_paths(path) {
        let candidate = dir.join(bin);
        if candidate.is_file() {
            return Some(candidate);
        }
        #[cfg(windows)]
        {
            for ext in ["exe", "cmd", "bat"] {
                let with_ext = dir.join(format!("{bin}.{ext}"));
                if with_ext.is_file() {
                    return Some(with_ext);
                }
            }
        }
    }
    None
}

fn detect_pending(io: &Io) -> Pending {
    let mut pending = Pending::default();

    // Codex user-scope hooks (Unix only; never invoke `codex` when opted out).
    if cfg!(unix) && !codex_trust::opted_out(io) {
        if let Some(codex_root) = codex_trust::codex_home_dir(io) {
            let user = codex_trust::user_skill_hooks(io, &codex_root);
            if !user.is_empty() {
                let cli = crate::loop_connect::codex(io);
                let still_untrusted = match &cli {
                    Some((exe, home)) => codex_trust::has_untrusted(exe, home, &user).unwrap_or(true),
                    None => true,
                };
                if still_untrusted {
                    pending.codex = Some(PendingCodex { hooks: user, cli });
                }
            }
        }
    }

    // Hermes user-scope plugin.
    let sys = impeccable_skills::providers::Sys::new(
        io.env.clone(),
        io.cwd.to_string_lossy().into_owned(),
    );
    if impeccable_skills::hook_manifest::hermes_plugin_installed(&sys)
        && !impeccable_skills::hook_manifest::hermes_plugin_enabled(&sys)
    {
        pending.hermes = Some(PendingHermes {
            cli: find_on_path("hermes", io),
        });
    }

    pending
}

fn enable_hermes(exe: &Path, io: &Io) -> Result<(), String> {
    let mut cmd = Command::new(exe);
    cmd.args(["plugins", "enable", "impeccable-design-hook"])
        .envs(&io.env)
        .current_dir(&io.cwd)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    let mut child = cmd
        .spawn()
        .map_err(|e| format!("couldn't run hermes: {e}"))?;
    let deadline = Instant::now() + HERMES_ENABLE_TIMEOUT;
    loop {
        match child.try_wait() {
            Ok(Some(status)) if status.success() => return Ok(()),
            Ok(Some(status)) => {
                return Err(format!("hermes exited with status {}", status.code().unwrap_or(1)));
            }
            Ok(None) if Instant::now() < deadline => {
                std::thread::sleep(Duration::from_millis(25));
            }
            Ok(None) => {
                let _ = child.kill();
                let _ = child.wait();
                return Err("hermes timed out".into());
            }
            Err(e) => return Err(format!("couldn't wait for hermes: {e}")),
        }
    }
}

fn manual_lines(pending: &Pending) -> String {
    let mut lines = String::new();
    if pending.codex.is_some() {
        lines.push_str("  - Codex: open Codex and run `/hooks` to review and approve Impeccable's hooks.\n");
    }
    if pending.hermes.is_some() {
        lines.push_str("  - Hermes: run `hermes plugins enable impeccable-design-hook` (a running gateway reloads it; otherwise restart Hermes).\n");
    }
    lines
}

fn emit(io: &mut Io, to_stderr: bool, text: &str) {
    if to_stderr {
        io.err(text);
    } else {
        io.out(text);
    }
}

/// Apply trust/enablement for all auto-enableable pending harnesses. Returns
/// `true` if every attempted auto-enable succeeded.
fn apply_pending(pending: &Pending, io: &mut Io, to_stderr: bool) -> bool {
    let mut all_ok = true;
    if let Some(codex) = &pending.codex {
        match &codex.cli {
            Some((exe, home)) => match codex_trust::trust(exe, home, &codex.hooks) {
                Ok(()) => emit(io, to_stderr, "Codex: trusted Impeccable's user-level hooks.\n"),
                Err(e) => {
                    all_ok = false;
                    emit(
                        io,
                        to_stderr,
                        &format!(
                            "Codex: couldn't trust hooks automatically ({e}). Open Codex and run `/hooks` to review and approve them.\n"
                        ),
                    );
                }
            },
            None => {
                emit(
                    io,
                    to_stderr,
                    "Codex: codex CLI not found on PATH. Open Codex and run `/hooks` to review and approve Impeccable's hooks.\n",
                );
            }
        }
    }
    if let Some(hermes) = &pending.hermes {
        match &hermes.cli {
            Some(exe) => match enable_hermes(exe, io) {
                Ok(()) => emit(
                    io,
                    to_stderr,
                    "Hermes: enabled the impeccable-design-hook plugin (restart Hermes if no gateway is running).\n",
                ),
                Err(e) => {
                    all_ok = false;
                    emit(
                        io,
                        to_stderr,
                        &format!(
                            "Hermes: couldn't enable the plugin automatically ({e}). Run: hermes plugins enable impeccable-design-hook\n"
                        ),
                    );
                }
            },
            None => {
                emit(
                    io,
                    to_stderr,
                    "Hermes: hermes CLI not found on PATH. Run: hermes plugins enable impeccable-design-hook\n",
                );
            }
        }
    }
    all_ok
}

/// Plain `[y/N]` terminal prompt defaulting to No so accidental Enter never
/// silently overrides a harness trust step.
fn ask_yes_no_default_no(io: &mut Io, question: &str) -> Option<bool> {
    #[cfg(unix)]
    // SAFETY: tcflush on stdin only discards unread terminal input.
    unsafe {
        libc::tcflush(libc::STDIN_FILENO, libc::TCIFLUSH);
    }
    io.err(&format!("{question} [y/N] "));
    let _ = io.stderr.flush();
    let mut line = String::new();
    match std::io::stdin().read_line(&mut line) {
        Ok(n) if n > 0 => match line.trim().to_ascii_lowercase().as_str() {
            "y" | "yes" => Some(true),
            "" | "n" | "no" => Some(false),
            _ => Some(false),
        },
        _ => None,
    }
}

fn format_agent_notice(pending: &Pending) -> String {
    let names = pending.names();
    let manual = manual_lines(pending);
    if pending.can_auto_enable() {
        format!(
            "\nHooks require approval before they run in: {names}.\nAsk the user once whether they want Impeccable to auto-enable these hooks now:\n- If yes: run `npx impeccable hooks trust` (or rerun with `--trust-hooks`).\n- Otherwise, share how to approve them manually:\n{manual}"
        )
    } else {
        format!(
            "\nHooks require approval before they run in: {names}.\nTo approve them manually:\n{manual}"
        )
    }
}

fn format_declined_notice(pending: &Pending) -> String {
    let manual = manual_lines(pending);
    format!(
        "Left harness hook settings untouched. To approve Impeccable's hooks yourself:\n{manual}You can also review hooks in Claude Code (`/hooks`) or Cursor (Settings > Hooks), or run `npx impeccable hooks trust` later.\n"
    )
}

/// Post-install / post-update hook approval step. Never trusts silently unless
/// `--trust-hooks` was passed explicitly or the person confirms interactively.
pub(crate) fn after_install(args: &[String], io: &mut Io, to_stderr: bool) {
    if skipped_for_args(args) || io.env_truthy("CI") {
        return;
    }
    let pending = detect_pending(io);
    if pending.is_empty() {
        return;
    }
    if has_flag(args, "--trust-hooks") {
        apply_pending(&pending, io, to_stderr);
        return;
    }

    let yes = has_flag(args, "-y") || has_flag(args, "--yes");
    let terminal = io.stdin_is_tty && std::io::IsTerminal::is_terminal(&std::io::stderr());
    if terminal && !yes {
        if !pending.can_auto_enable() {
            emit(io, to_stderr, &format_declined_notice(&pending));
            return;
        }
        io.err(&format!(
            "\nImpeccable installed hooks for {}, which require approval before they run.\n",
            pending.names()
        ));
        let approved = match impeccable_common::steps::Steps::new(io) {
            Some(mut steps) => {
                let options = [
                    ("Yes, enable hooks now", None),
                    ("No, I'll approve them myself", None),
                ];
                match steps.choose(io, TRUST_QUESTION, &options, 1) {
                    Ok(choice) => choice == 0,
                    Err(_) => false,
                }
            }
            None => ask_yes_no_default_no(io, TRUST_QUESTION).unwrap_or(false),
        };
        if approved {
            apply_pending(&pending, io, true);
        } else {
            io.err(&format_declined_notice(&pending));
        }
        return;
    }

    // Non-interactive or agent-driven install: never auto-trust silently.
    emit(io, to_stderr, &format_agent_notice(&pending));
}

/// Explicit opt-in command: `impeccable hooks trust`.
pub(crate) fn run_hooks_trust(args: &[String], io: &mut Io) -> i32 {
    if has_flag(args, "-h") || has_flag(args, "--help") {
        io.out(HOOKS_TRUST_USAGE);
        return 0;
    }
    if let Some(bad) = args.first() {
        io.err(&format!("Unknown option for hooks trust: {bad}\n"));
        return 1;
    }
    let codex_opted_out = cfg!(unix)
        && codex_trust::opted_out(io)
        && codex_trust::codex_home_dir(io)
            .is_some_and(|dir| !codex_trust::user_skill_hooks(io, &dir).is_empty());

    let pending = detect_pending(io);
    if codex_opted_out {
        io.out("Codex: skipped (IMPECCABLE_NO_CODEX_TRUST is set). Open Codex and run `/hooks` to approve hooks yourself.\n");
    }
    if pending.is_empty() {
        if !codex_opted_out {
            io.out("No pending Impeccable hooks need approval.\n");
        }
        return 0;
    }
    if apply_pending(&pending, io, false) {
        0
    } else {
        1
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn skipped_for_project_scope_no_hooks_and_help() {
        let to_vec = |s: &[&str]| s.iter().map(|x| x.to_string()).collect::<Vec<_>>();
        assert!(skipped_for_args(&to_vec(&["--no-hooks"])));
        assert!(skipped_for_args(&to_vec(&["--project"])));
        assert!(skipped_for_args(&to_vec(&["--scope=project"])));
        assert!(skipped_for_args(&to_vec(&["--scope", "project"])));
        assert!(skipped_for_args(&to_vec(&["--help"])));
        assert!(!skipped_for_args(&to_vec(&["-y", "--user", "--providers=codex"])));
        assert!(!skipped_for_args(&to_vec(&["--trust-hooks"])));
    }

    #[test]
    fn agent_notice_mentions_ask_once_opt_in_and_manual_steps() {
        let pending = Pending {
            codex: Some(PendingCodex {
                hooks: vec![("cmd".into(), Some(5))],
                cli: Some((PathBuf::from("/usr/bin/codex"), PathBuf::from("/tmp/.codex"))),
            }),
            hermes: Some(PendingHermes {
                cli: Some(PathBuf::from("/usr/bin/hermes")),
            }),
        };
        let notice = format_agent_notice(&pending);
        assert!(notice.contains("Codex and Hermes"), "{notice}");
        assert!(notice.contains("Ask the user once"), "{notice}");
        assert!(notice.contains("npx impeccable hooks trust"), "{notice}");
        assert!(notice.contains("--trust-hooks"), "{notice}");
        assert!(notice.contains("/hooks"), "{notice}");
        assert!(notice.contains("hermes plugins enable impeccable-design-hook"), "{notice}");

        let declined = format_declined_notice(&pending);
        assert!(declined.contains("Left harness hook settings untouched"), "{declined}");
        assert!(declined.contains("/hooks"), "{declined}");
        assert!(declined.contains("hermes plugins enable impeccable-design-hook"), "{declined}");
        assert!(declined.contains("npx impeccable hooks trust"), "{declined}");
    }
}
