//! `impeccable` binary: verb router.
//!
//! Every skill script and CLI subcommand is a verb here. Verb crates expose
//! `run(args: &[String], io: &mut Io) -> i32` (exit code) and never call
//! `std::process::exit` themselves, so this file is the single place exit codes
//! and stream flushing are decided (contract: docs/CLI-CONTRACT.md in the
//! public repo). Verb names are the JS script basenames; a few carry aliases
//! (`signals` for context-signals, `hooks` for hook-admin).

use std::io::Write;

use impeccable_common::Io;

fn main() {
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    // A hidden rehearsal target goes first, before anything reads the environment.
    if args.first().is_some_and(|a| a == "--local" || a == "--staging") {
        // Values that aren't UTF-8 are left out, as Io::stdio leaves them out.
        let mut env: std::collections::HashMap<String, String> =
            std::env::vars_os().filter_map(|(k, v)| Some((k.into_string().ok()?, v.into_string().ok()?))).collect();
        if let Err(e) = impeccable::take_target_flag(&mut args, &mut env) {
            eprintln!("impeccable: {e}");
            std::process::exit(2);
        }
    }
    let mut io = Io::stdio();
    // Only the open binary dispatches; a Pro build calls `run` directly.
    if impeccable::is_scan(&args, &io) {
        if let Some(code) = impeccable_account::pro::dispatch(&args, &mut io) {
            if !matches!(
                args.first().map(String::as_str),
                Some("hook" | "hook-before-edit")
            ) {
                impeccable::schedule_setup_report(&io);
            }
            let _ = io.stdout.flush();
            let _ = io.stderr.flush();
            std::process::exit(code);
        }
    }
    let code = impeccable::run(&args, &mut io, impeccable::InstalledPack::NONE);
    let _ = io.stdout.flush();
    let _ = io.stderr.flush();
    std::process::exit(code);
}
