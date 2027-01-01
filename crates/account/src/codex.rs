//! Whether Codex's command sandbox is what stopped a command that needs the account, and the words that say so.
//! It stops them two ways: no network, and no writes to the sign-in's folder, which renewing a sign-in needs.
use crate::{config::Account, http::ApiError, session::SessionError};
use std::collections::HashMap;

macro_rules! line {
    () => {
        "Codex is blocking Impeccable from going online."
    };
}
/// For a line that already says what didn't happen, such as an upload that wasn't saved.
pub const BLOCKED_LINE: &str = line!();
pub const BLOCKED: &str = concat!(
    line!(),
    r#" To fix it, add this to ~/.codex/config.toml and restart Codex:
[sandbox_workspace_write]
network_access = true
writable_roots = ["~/.impeccable/account"]"#
);

fn set(env: &HashMap<String, String>, key: &str) -> bool {
    env.get(key).is_some_and(|v| !v.is_empty())
}

pub fn network_off(env: &HashMap<String, String>) -> bool {
    set(env, "CODEX_SANDBOX") && set(env, "CODEX_SANDBOX_NETWORK_DISABLED")
}

/// Asked of the system, since the store's errors are plain text: a lock another command holds still opens.
pub fn folder_denied(env: &HashMap<String, String>) -> bool {
    set(env, "CODEX_SANDBOX")
        && Account::from_env(env).is_ok_and(|account| {
            std::fs::OpenOptions::new()
                .write(true)
                .open(account.dir().join("lock"))
                .is_err_and(|e| e.kind() == std::io::ErrorKind::PermissionDenied)
        })
}

/// Either block, for a caller whose failure no longer says which it was.
pub fn blocks(env: &HashMap<String, String>) -> bool {
    network_off(env) || folder_denied(env)
}

pub fn blocked(env: &HashMap<String, String>, e: &SessionError) -> bool {
    match e {
        SessionError::Api(ApiError::Network(_)) => network_off(env),
        SessionError::Busy(_) | SessionError::Local(_) => folder_denied(env),
        _ => false,
    }
}
