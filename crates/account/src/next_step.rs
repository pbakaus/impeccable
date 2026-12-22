//! Every sign-in failure ends with the command that fixes it (REN-2669),
//! spelled the way this run was started: the skill's launcher path when it
//! exported `IMPECCABLE_SELF`, else [`NPX`], which works with or without a
//! global install.

use std::collections::HashMap;

/// The npx spelling every hint falls back to. `@latest` so npx fetches the
/// current release instead of reusing an older copy it has cached or a
/// project has installed; the npm shim passes the same value.
pub const NPX: &str = "npx impeccable@latest";

/// How this CLI was started: the skill's launcher path or npm shim value when
/// `IMPECCABLE_SELF` is set, else [`NPX`].
pub fn cli_prefix(env: &HashMap<String, String>) -> String {
    env.get("IMPECCABLE_SELF")
        .map(|v| v.trim())
        .filter(|v| !v.is_empty())
        .map(|v| impeccable_common::launcher::printed_self(v, std::path::Path::new(v).is_file()))
        .unwrap_or_else(|| NPX.to_string())
}

/// `<self> <subcommand>`, spelled the way this run was started.
pub fn command(env: &HashMap<String, String>, subcommand: &str) -> String {
    format!("{} {subcommand}", cli_prefix(env))
}

/// `<self> login`, the command a sign-in failure names.
pub fn login_command(env: &HashMap<String, String>) -> String {
    command(env, "login")
}

/// ` Run \`<self> login\`.`: the closing words of a sign-in failure line.
pub fn run_login(env: &HashMap<String, String>) -> String {
    format!("Run `{}`.", login_command(env))
}

/// [`login_command`] for the credential store's own lines, where no `Io`
/// reaches: the launcher and the npm shim export `IMPECCABLE_SELF` to the
/// process, so it is spelled the same way.
pub fn login_command_here() -> String {
    login_command(&std::env::var("IMPECCABLE_SELF").map(|v| HashMap::from([("IMPECCABLE_SELF".to_string(), v)])).unwrap_or_default())
}

/// The exit code of a command that stops because it needs a sign-in, as the
/// journeys help lists it.
pub const SIGNED_OUT: i32 = 4;

/// [`SIGNED_OUT`] when what stopped the command is fixed by signing in, else 1.
pub(crate) fn exit_for(e: &crate::session::SessionError) -> i32 {
    use crate::{http::ApiError, session::SessionError};
    match e {
        SessionError::NotSignedIn | SessionError::Expired | SessionError::KeychainMigrationRefused(_) => SIGNED_OUT,
        SessionError::Api(ApiError::Status { status: 401, .. }) => SIGNED_OUT,
        SessionError::Api(ApiError::Status { status: 403, code, .. }) if code.as_deref() == Some("insufficient_scope") => SIGNED_OUT,
        _ => 1,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::session::SessionError;
    use impeccable_common::Io;

    const SELF: &str = "/p/.claude/skills/impeccable/scripts/impeccable";

    fn env(dir: &std::path::Path, own: Option<&str>) -> HashMap<String, String> {
        let mut env: HashMap<String, String> = [
            ("IMPECCABLE_HOME".to_string(), dir.to_string_lossy().into_owned()),
            ("IMPECCABLE_CREDENTIAL_STORE".to_string(), "file".to_string()),
        ]
        .into();
        if let Some(own) = own {
            env.insert("IMPECCABLE_SELF".into(), own.into());
        }
        env
    }

    #[test]
    fn the_command_is_spelled_as_this_run_was_started() {
        let dir = std::env::temp_dir();
        assert_eq!(login_command(&env(&dir, Some(SELF))), format!("{SELF} login"));
        assert_eq!(login_command(&env(&dir, None)), "npx impeccable@latest login");
        assert_eq!(login_command(&env(&dir, Some("  "))), "npx impeccable@latest login");
        assert_eq!(login_command(&env(&dir, Some("npx impeccable@latest"))), "npx impeccable@latest login");
    }

    // Catches (review, Greptile): a launcher under a folder with a space,
    // printed unquoted, so the pasted command runs the wrong path.
    #[cfg(unix)]
    #[test]
    fn a_launcher_path_with_a_space_is_quoted_for_the_shell() {
        let dir = std::env::temp_dir().join(format!("impeccable-next-step-space-{}", std::process::id()));
        let launcher = dir.join("My Project/impeccable");
        std::fs::create_dir_all(launcher.parent().unwrap()).unwrap();
        std::fs::write(&launcher, "").unwrap();
        let raw = launcher.to_string_lossy().into_owned();
        assert_eq!(login_command(&env(&dir, Some(&raw))), format!("'{raw}' login"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    // Catches a sign-in failure that leaves the person guessing what to run,
    // or names a spelling this run can't use.
    #[test]
    fn every_sign_in_failure_ends_with_the_command() {
        let dir = std::env::temp_dir().join(format!("impeccable-next-step-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let env = env(&dir, Some(SELF));
        let end = format!("`{SELF} login`.");

        let (mut io, cap) = Io::captured("", dir.clone(), env.clone());
        assert_eq!(crate::run_whoami(&[], &mut io), SIGNED_OUT, "signed out, whoami exits as the journeys help says");
        let whoami = String::from_utf8_lossy(&cap.stderr.borrow()).trim_end().to_string();

        let insufficient = SessionError::Api(crate::http::ApiError::Status {
            status: 403,
            code: Some("insufficient_scope".into()),
            field: None,
            why: None,
            apps: vec![],
        });
        let lines = [
            ("login", crate::sign_in_failed(&env, "the sign-in was cancelled")),
            ("whoami", whoami),
            ("world signed out", crate::world::failure("w", &SessionError::NotSignedIn, &env)),
            ("world expired", crate::world::failure("w", &SessionError::Expired, &env)),
            ("world scope", crate::world::failure("w", &insufficient, &env)),
            ("taste", crate::taste::login_needed(&env)),
            ("journeys signed out", crate::journeys::signed_out(&env)),
            ("journeys expired", crate::journeys::expired(&env)),
            ("journeys unreadable", crate::journeys::unreadable(&env)),
        ];
        for (what, line) in lines {
            assert!(line.trim_end().ends_with(&end), "{what}: {line:?}");
        }
        // The browser page names it too: that tab is where the person looks.
        let page = crate::oauth::fail_page(&login_command(&env));
        assert!(page.ends_with(&format!("<code>{SELF} login</code>")), "{page}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    // Catches a hint or a help naming a sign-in command other than the one
    // the refusals name, such as the journeys help's `impeccable login`.
    #[test]
    fn every_sign_in_hint_names_the_same_command() {
        let env = env(&std::env::temp_dir(), Some(SELF));
        let named = format!("{SELF} login");
        let help = crate::journeys::usage(&env);
        assert_eq!(help.matches(&format!("`{named}`")).count(), 2, "{help}");
        assert!(!help.contains("`impeccable login`"), "{help}");
        assert!(crate::stale_grant::notice(&env).contains(&format!("Run {named} ")));
        assert!(crate::critiques::relogin(&env).ends_with(&named));
        let process = login_command_here();
        assert!(crate::store::keychain_error("write", -128).contains(&format!("Run {process} again")));
    }
}
