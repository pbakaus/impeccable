//! Embeddable CLI router and native browser adapters.
//! Downstream binaries call [`run`] with their build's [`InstalledPack`].
pub mod asset_capture;

pub mod capture_snapshot;

pub mod component_capture;

pub mod entry_capture;

pub mod capture_service;

pub mod reviewed_entry;

mod first_viewport;
mod measure;
mod critique_frames;
mod shot;
mod shot_views;
mod critique_sheet;
mod critique_snapshot;
mod font_render;
mod router;
pub use router::{is_scan, run, InstalledPack};
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

mod loop_connect;
mod loop_signin;
mod claude_session;
mod codex_trust;
mod codex_session;
mod hook_trust;
mod loop_install;
mod loop_listen;
mod designer;
mod designer_hook;
mod agent_block;
mod agent_consent;
mod login_questions;
mod harness_catalog;
mod agent_lines;
mod switch_sync;

mod setup_report;
mod engine_cleanup;
mod install_sign_in;
mod walkthrough;
mod film_admit;
mod try_target;

/// Applies a leading hidden `--local` or `--staging` (strips it, sets the rehearsal target's environment in
/// `env` and in this process). Call before anything reads the environment; [`run`] applies it too.
#[doc(hidden)]
pub fn take_target_flag(args: &mut Vec<String>, env: &mut std::collections::HashMap<String, String>) -> Result<bool, String> {
    try_target::take_flag(args, env, true)
}

/// Schedule the setup worker after an open binary's Pro scan dispatch.
#[doc(hidden)]
pub fn schedule_setup_report(io: &impeccable_common::Io) {
    setup_report::schedule(io);
}
