//! impeccable-skills: `impeccable help|install|link|update|check` and the
//! legacy `impeccable skills <verb>` namespace, ported from
//! `cli/bin/commands/skills.mjs` (plus the slice of `cli/lib/impeccable-config.mjs`
//! it imports).
//!
//! Deliberate departures from the original JS behavior:
//!
//! 1. After a skill directory is written (fresh install, refresh, update), if
//!    its `scripts/VERSION` exists and `scripts/bin/<os>-<arch>/impeccable`
//!    does not, the matching engine binary is downloaded from this repo's
//!    `engine-v<version>` GitHub Release (`IMPECCABLE_DOWNLOAD_BASE` overrides
//!    the base URL), verified against the skill dir's own
//!    `scripts/engine-checksums.txt`, so the installed skill is
//!    self-contained. See `engine_binary`.
//! 2. Hook manifests are rewritten to invoke the launcher
//!    (`"<skill>/scripts/impeccable" hook`, `impeccable.cmd` in the Codex
//!    `commandWindows` sibling) instead of `node "<skill>/scripts/hook.mjs"`.
//!    The command forms match what `impeccable hooks on`
//!    (`impeccable_hook::admin`) writes, and both paths recognize a manifest
//!    entry as ours through `impeccable_context::hook_markers`, so the two
//!    never drift on detection. See `hook_manifest`.
//! 3. Remote skill ZIPs require an Ed25519 signature from a compiled-in key
//!    before extraction. Failure is fatal even when an existing install is
//!    present. Explicit local bundle overrides remain unsigned development
//!    inputs. See `bundle_signature` and docs/BUNDLE-SIGNING.md.
//!
//! Everything else (messages, exit codes, endpoints, flags, prompts, file
//! layout) follows the JS byte for byte.

pub mod bundle;
mod bundle_signature;
pub mod commands;
pub mod engine_binary;
pub mod hook_manifest;
pub mod prompt;
pub mod providers;
pub mod util;

use impeccable_common::Io;

// How a verb leaves: moved to impeccable-common with the prompts, so the account crate draws with them too.
pub use impeccable_common::flow::{Flow, R};

/// JS: skills.mjs#run, wrapped in cli.js's `main().catch(...)`.
pub fn run(args: &[String], io: &mut Io) -> i32 {
    run_finished(args, io).0
}

/// `run`'s exit code, and whether the verb ran to its end. A link or update the
/// person declined at its prompt also exits 0, as does Ctrl-D at any of install's,
/// link's or update's questions, without having done anything.
pub fn run_finished(args: &[String], io: &mut Io) -> (i32, bool) {
    let code = match commands::run(args, io) {
        Ok(()) => return (0, true),
        Err(Flow::Exit(code)) => code,
        Err(Flow::Abort) => {
            io.out("\nAborted.\n");
            130
        }
        Err(Flow::Throw(msg)) => {
            io.err(&format!("{msg}\n"));
            1
        }
    };
    (code, false)
}
