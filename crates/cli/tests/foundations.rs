//! `foundations` left the CLI: Foundations lives in the app for
//! GitHub-connected repositories. Running `impeccable foundations` answers as
//! an unknown command and `--help` does not list it.
use std::process::{Command, Stdio};

#[test]
fn foundations_is_an_unknown_command() {
    let dir = std::env::temp_dir().join(format!(
        "impeccable-foundations-removed-{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    for args in [
        &["foundations"][..],
        &["foundations", "--json"],
        &["foundations", "--help"],
        &["foundations", "."],
    ] {
        let out = Command::new(env!("CARGO_BIN_EXE_impeccable"))
            .args(args)
            .current_dir(&dir)
            .env_clear()
            .envs(
                ["PATH", "SystemRoot", "TEMP", "TMP"]
                    .iter()
                    .filter_map(|k| std::env::var(k).ok().map(|v| (*k, v))),
            )
            .env("HOME", &dir)
            .env("IMPECCABLE_HOME", &dir)
            .env("IMPECCABLE_NO_UPDATE_CHECK", "1")
            .stdin(Stdio::null())
            .output()
            .unwrap();
        assert_eq!(out.status.code(), Some(1), "{args:?}");
        assert!(out.stdout.is_empty(), "{args:?}: {}", String::from_utf8_lossy(&out.stdout));
        let stderr = String::from_utf8_lossy(&out.stderr);
        assert!(stderr.contains("Unknown command: \"foundations\""), "{args:?}: {stderr}");
    }
    let _ = std::fs::remove_dir_all(&dir);
}
