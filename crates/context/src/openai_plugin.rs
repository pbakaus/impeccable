//! Capability-based host detection and one-time hook-offer state for the
//! ChatGPT / OpenAI marketplace plugin (`dist/openai-plugin.zip`).
//!
//! OpenAI's public directory no longer allows plugins to bundle lifecycle hooks
//! because hooks cannot run on web ChatGPT. When the skill runs from an OpenAI
//! plugin directory, `impeccable context` performs one cheap, capability-based
//! check to distinguish a local macOS/Windows Codex or ChatGPT desktop machine
//! from web ChatGPT or Codex cloud:
//!
//! - Unsure (including Linux containers and Codex cloud) resolves to `PluginHost::Web`.
//! - Never prints environment variable values.
//! - Never reads or opens credential files (such as `auth.json`) or `config.toml` contents.

use std::path::Path;

use crate::jsp;
use crate::util::{homedir, safe_read, Env};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PluginHost {
    LocalCodex { codex_home: String },
    Web,
}

/// Abstract filesystem/OS probe so every capability edge case can be tested
/// deterministically across macOS, Windows, and Linux CI runners.
pub trait HostProbe {
    fn is_windows(&self) -> bool;
    fn is_macos(&self) -> bool;
    fn path_exists(&self, path: &str) -> bool;
    fn is_dir(&self, path: &str) -> bool;
    fn is_file(&self, path: &str) -> bool;
    fn is_executable_file(&self, path: &str) -> bool;
}

struct RealHostProbe;

impl HostProbe for RealHostProbe {
    fn is_windows(&self) -> bool {
        cfg!(windows)
    }

    fn is_macos(&self) -> bool {
        cfg!(target_os = "macos")
    }

    fn path_exists(&self, path: &str) -> bool {
        Path::new(path).exists()
    }

    fn is_dir(&self, path: &str) -> bool {
        Path::new(path).is_dir()
    }

    fn is_file(&self, path: &str) -> bool {
        Path::new(path).is_file()
    }

    fn is_executable_file(&self, path: &str) -> bool {
        let Ok(meta) = std::fs::metadata(path) else {
            return false;
        };
        if !meta.is_file() {
            return false;
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            meta.permissions().mode() & 0o111 != 0
        }
        #[cfg(not(unix))]
        {
            true
        }
    }
}

/// Environment variables whose non-empty presence indicates a hosted container
/// or cloud/web sandbox rather than the user's own local desktop machine.
/// Checked for presence only; values are never printed or logged.
const SANDBOX_ENV_KEYS: &[&str] = &[
    "container",
    "KUBERNETES_SERVICE_HOST",
    "CODESPACES",
    "CHATGPT_SANDBOX",
    "OPENAI_SANDBOX",
];

fn non_empty_env<'a>(env: &'a Env, key: &str) -> Option<&'a str> {
    env.get(key).map(|v| v.trim()).filter(|v| !v.is_empty())
}

fn is_ephemeral_or_root_home(home: &str) -> bool {
    let trimmed = home.trim().trim_end_matches(['/', '\\']);
    if trimmed.is_empty() {
        return true;
    }
    let lower = trimmed.to_ascii_lowercase();
    matches!(
        lower.as_str(),
        "/" | "/root" | "/tmp" | "/var/tmp" | "/nonexistent"
    ) || lower.starts_with("/tmp/")
        || lower.starts_with("/var/tmp/")
}

/// Resolve Codex's home directory (`$CODEX_HOME`, else `<home>/.codex`).
pub fn codex_home_dir(cwd: &str, env: &Env) -> Option<String> {
    if let Some(custom) = non_empty_env(env, "CODEX_HOME") {
        return Some(jsp::resolve(cwd, &[custom]));
    }
    let home = homedir(env);
    if is_ephemeral_or_root_home(&home) {
        return None;
    }
    Some(jsp::join(&[&home, ".codex"]))
}

/// Path to Codex's user-level hooks manifest (`$CODEX_HOME/hooks.json`).
pub fn codex_hooks_manifest_path(cwd: &str, env: &Env) -> Option<String> {
    codex_home_dir(cwd, env).map(|h| jsp::join(&[&h, "hooks.json"]))
}

/// Resolve Impeccable's user home (`$IMPECCABLE_HOME`, else `<home>/.impeccable`).
pub fn impeccable_home_dir(env: &Env) -> Option<String> {
    if let Some(custom) = non_empty_env(env, "IMPECCABLE_HOME") {
        return Some(custom.to_string());
    }
    let home = homedir(env);
    if is_ephemeral_or_root_home(&home) {
        return None;
    }
    Some(jsp::join(&[&home, ".impeccable"]))
}

/// Where a "no" to the one-time Codex plugin hook install offer is stored.
pub fn codex_hooks_offer_state_path(env: &Env) -> Option<String> {
    impeccable_home_dir(env).map(|h| jsp::join(&[&h, "codex-plugin-hooks.json"]))
}

/// Root directory for the self-contained Codex plugin hook launcher staged by
/// `impeccable hooks install-codex`.
pub fn staged_codex_hooks_root(env: &Env) -> Option<String> {
    impeccable_home_dir(env).map(|h| jsp::join(&[&h, "codex-hooks"]))
}

/// Launcher path written into `$CODEX_HOME/hooks.json` by `hooks install-codex`.
/// Kept under `skills/impeccable/scripts/impeccable` so every existing hook
/// recognizer (`context`, `doctor`, `hooks status`, `hooks reset`) recognizes
/// it natively without creating a duplicate `$impeccable` skill folder.
pub fn staged_codex_hook_launcher_path(env: &Env) -> Option<String> {
    staged_codex_hooks_root(env).map(|r| {
        jsp::join(&[&r, "skills", "impeccable", "scripts", "impeccable"])
    })
}

pub fn offer_declined(env: &Env) -> bool {
    let Some(path) = codex_hooks_offer_state_path(env) else {
        return false;
    };
    let Some(raw) = safe_read(&path) else {
        return false;
    };
    let Ok(v) = serde_json::from_str::<serde_json::Value>(&raw) else {
        return false;
    };
    v.get("offer").and_then(|o| o.as_str()) == Some("declined")
}

pub fn record_offer_declined(env: &Env) -> Result<String, String> {
    let path = codex_hooks_offer_state_path(env)
        .ok_or_else(|| "Could not determine user home directory.".to_string())?;
    if let Some(parent) = Path::new(&path).parent() {
        std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    let body = serde_json::json!({ "offer": "declined" });
    std::fs::write(&path, format!("{}\n", serde_json::to_string_pretty(&body).unwrap()))
        .map_err(|e| e.to_string())?;
    Ok(path)
}

pub fn clear_offer_declined(env: &Env) {
    if let Some(path) = codex_hooks_offer_state_path(env) {
        let _ = std::fs::remove_file(path);
    }
}

fn has_npx_on_path(env: &Env, probe: &dyn HostProbe) -> bool {
    let path_var = non_empty_env(env, "PATH")
        .or_else(|| non_empty_env(env, "Path"));
    let Some(path_var) = path_var else {
        return false;
    };
    let sep = if probe.is_windows() { ';' } else { ':' };
    let names: &[&str] = if probe.is_windows() {
        &["npx.cmd", "npx.exe", "npx"]
    } else {
        &["npx"]
    };
    for dir in path_var.split(sep).map(str::trim).filter(|s| !s.is_empty()) {
        for name in names {
            let candidate = jsp::join(&[dir, name]);
            if probe.is_executable_file(&candidate) {
                return true;
            }
        }
    }
    false
}

/// Detect whether the OpenAI plugin is running on the person's own local
/// desktop machine (macOS or Windows) with Codex's own home, or on web ChatGPT
/// / Codex cloud / any uncertain environment. Unsure (including Linux) always
/// returns `PluginHost::Web`.
pub fn detect_plugin_host(cwd: &str, env: &Env) -> PluginHost {
    detect_plugin_host_with(cwd, env, &RealHostProbe)
}

pub fn detect_plugin_host_with(cwd: &str, env: &Env, probe: &dyn HostProbe) -> PluginHost {
    // 1. Hosted ChatGPT and Codex cloud sandboxes are Linux containers.
    //    Only macOS and Windows count as local desktop hosts; anything else => Web.
    if !probe.is_macos() && !probe.is_windows() {
        return PluginHost::Web;
    }

    // 2. Reject hosted containers and web sandboxes.
    if SANDBOX_ENV_KEYS.iter().any(|k| non_empty_env(env, k).is_some()) {
        return PluginHost::Web;
    }
    if !probe.is_windows() {
        if probe.path_exists("/.dockerenv")
            || probe.path_exists("/run/.containerenv")
            || probe.path_exists("/mnt/data")
            || probe.path_exists("/home/oai")
        {
            return PluginHost::Web;
        }
    }

    // 3. Require a real user home directory (unless CODEX_HOME is set).
    let home = homedir(env);
    if non_empty_env(env, "CODEX_HOME").is_none() && is_ephemeral_or_root_home(&home) {
        return PluginHost::Web;
    }

    // 4. Require `${CODEX_HOME:-$HOME/.codex}/config.toml` to exist (stat only;
    //    never read its contents or touch credential files like auth.json).
    let Some(codex_home) = codex_home_dir(cwd, env) else {
        return PluginHost::Web;
    };
    if !probe.is_file(&jsp::join(&[&codex_home, "config.toml"])) {
        return PluginHost::Web;
    }

    // 5. Require `npx` on PATH so the pinned CLI install command can run.
    if !has_npx_on_path(env, probe) {
        return PluginHost::Web;
    }

    PluginHost::LocalCodex { codex_home }
}

/// Extract an absolute launcher path ending in `skills/impeccable/scripts/impeccable`
/// (or `.cmd`/`.exe`) from a Codex hook command string, if present.
/// Handles quoted paths containing spaces (e.g. `"/Users/Paul Bakaus/.../impeccable"`).
fn extract_absolute_launcher_path(command: &str) -> Option<String> {
    let norm = command.replace('\\', "/");
    let marker = "skills/impeccable/scripts/impeccable";
    let idx = norm.find(marker)?;
    let end_base = idx + marker.len();
    let tail = &norm[end_base..];
    let end = if tail.starts_with(".cmd") || tail.starts_with(".exe") {
        end_base + 4
    } else {
        end_base
    };
    let after = &norm[end..];
    let before = &norm[..idx];
    // If immediately followed by a closing quote, scan back to the matching
    // opening quote so spaces inside the path are preserved.
    let start = if let Some(q) = after.chars().next().filter(|c| *c == '"' || *c == '\'') {
        before.rfind(q).map(|i| i + 1).unwrap_or(0)
    } else {
        before.rfind(['"', '\'', ' ']).map(|i| i + 1).unwrap_or(0)
    };
    let candidate = &norm[start..end];
    let is_abs = candidate.starts_with('/')
        || (candidate.len() >= 3 && candidate.as_bytes()[1] == b':' && candidate.as_bytes()[2] == b'/');
    if is_abs && !candidate.contains("${") {
        Some(candidate.to_string())
    } else {
        None
    }
}

/// True when `manifest_path` (e.g. `$CODEX_HOME/hooks.json`) contains a current
/// Impeccable design hook whose referenced launcher actually exists on disk (if
/// it names an absolute path). A dangling hook pointing at a deleted 4.3.1
/// plugin folder returns `false` so the user is offered a clean repair.
pub fn codex_hooks_manifest_has_live_hook(manifest_path: &str) -> bool {
    let Some(raw) = safe_read(manifest_path) else {
        return false;
    };
    let Some((parsed, _)) = crate::hook_markers::parse_manifest_jsonc(&raw) else {
        return false;
    };
    let Some(hooks) = crate::hook_markers::active_manifest_hook_subtree(&parsed) else {
        return false;
    };
    fn walk(v: &serde_json::Value) -> bool {
        match v {
            serde_json::Value::String(s) => {
                if !crate::hook_markers::is_launcher_design_hook_command(s) {
                    return false;
                }
                match extract_absolute_launcher_path(s) {
                    Some(path) => Path::new(&path).is_file(),
                    None => !s.contains("${PLUGIN_ROOT}"),
                }
            }
            serde_json::Value::Array(a) => a.iter().any(walk),
            serde_json::Value::Object(o) => o.values().any(walk),
            _ => false,
        }
    }
    walk(&hooks)
}

/// Check whether `skill_dir` sits inside an OpenAI / Codex plugin bundle
/// (sibling `.codex-plugin/plugin.json` or `plugin.json` above `skills/`, or
/// cached under `/.codex/plugins/`).
pub fn is_openai_plugin_skill_dir(skill_dir: &str) -> bool {
    let skills = jsp::dirname(skill_dir);
    if jsp::basename(&skills) != "skills" {
        return false;
    }
    let plugin_root = jsp::dirname(&skills);
    if Path::new(&jsp::join(&[&plugin_root, ".codex-plugin", "plugin.json"])).is_file() {
        return true;
    }
    let root_manifest = jsp::join(&[&plugin_root, "plugin.json"]);
    if Path::new(&root_manifest).is_file() {
        if let Some(raw) = safe_read(&root_manifest) {
            if let Ok(v) = serde_json::from_str::<serde_json::Value>(&raw) {
                if v.get("skills").is_some()
                    || v.get("extensions")
                        .and_then(|e| e.get("com.openai"))
                        .is_some()
                {
                    return true;
                }
            }
        }
    }
    let norm = skill_dir.replace('\\', "/");
    norm.contains("/.codex/plugins/")
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[derive(Default)]
    struct FakeProbe {
        windows: bool,
        macos: bool,
        dirs: HashSet<String>,
        files: HashSet<String>,
        executables: HashSet<String>,
    }

    impl FakeProbe {
        fn norm(path: &str) -> String {
            path.replace('\\', "/")
        }

        fn insert_dir(&mut self, path: &str) {
            self.dirs.insert(Self::norm(path));
        }

        fn insert_file(&mut self, path: &str) {
            self.files.insert(Self::norm(path));
        }

        fn insert_exec(&mut self, path: &str) {
            self.executables.insert(Self::norm(path));
        }

        fn local_macos() -> (Env, Self) {
            let mut env = Env::new();
            env.insert("HOME".into(), "/Users/alice".into());
            env.insert("USERPROFILE".into(), "/Users/alice".into());
            env.insert("PATH".into(), "/opt/homebrew/bin:/usr/bin".into());
            let mut p = Self {
                macos: true,
                ..Default::default()
            };
            p.insert_dir("/Users/alice/.codex");
            p.insert_file("/Users/alice/.codex/config.toml");
            p.insert_exec("/opt/homebrew/bin/npx");
            (env, p)
        }
    }

    impl HostProbe for FakeProbe {
        fn is_windows(&self) -> bool {
            self.windows
        }
        fn is_macos(&self) -> bool {
            self.macos
        }
        fn path_exists(&self, path: &str) -> bool {
            let n = Self::norm(path);
            self.dirs.contains(&n) || self.files.contains(&n) || self.executables.contains(&n)
        }
        fn is_dir(&self, path: &str) -> bool {
            self.dirs.contains(&Self::norm(path))
        }
        fn is_file(&self, path: &str) -> bool {
            let n = Self::norm(path);
            self.files.contains(&n) || self.executables.contains(&n)
        }
        fn is_executable_file(&self, path: &str) -> bool {
            self.executables.contains(&Self::norm(path))
        }
    }

    #[test]
    fn detects_local_codex_on_macos_and_windows_only() {
        let (env, probe) = FakeProbe::local_macos();
        assert_eq!(
            detect_plugin_host_with("/Users/alice/app", &env, &probe),
            PluginHost::LocalCodex {
                codex_home: jsp::join(&["/Users/alice", ".codex"]),
            }
        );

        // Windows desktop with config.toml + npx.cmd -> LocalCodex
        let mut win_env = Env::new();
        win_env.insert("HOME".into(), "C:/Users/alice".into());
        win_env.insert("USERPROFILE".into(), "C:/Users/alice".into());
        win_env.insert("PATH".into(), "C:/Program Files/nodejs;C:/Windows/System32".into());
        let mut win_probe = FakeProbe {
            windows: true,
            ..Default::default()
        };
        win_probe.insert_dir("C:/Users/alice/.codex");
        win_probe.insert_file("C:/Users/alice/.codex/config.toml");
        win_probe.insert_exec("C:/Program Files/nodejs/npx.cmd");
        assert_eq!(
            detect_plugin_host_with("C:/Users/alice/app", &win_env, &win_probe),
            PluginHost::LocalCodex {
                codex_home: jsp::join(&["C:/Users/alice", ".codex"]),
            }
        );

        // Linux (including Codex cloud containers with ~/.codex/config.toml) -> Web
        let (env, mut linux_probe) = FakeProbe::local_macos();
        linux_probe.macos = false;
        linux_probe.windows = false;
        assert_eq!(detect_plugin_host_with("/home/alice/app", &env, &linux_probe), PluginHost::Web);
    }

    #[test]
    fn web_sandbox_markers_always_resolve_to_web() {
        for marker in ["/.dockerenv", "/run/.containerenv", "/mnt/data", "/home/oai"] {
            let (env, mut probe) = FakeProbe::local_macos();
            probe.dirs.insert(marker.into());
            assert_eq!(detect_plugin_host_with("/app", &env, &probe), PluginHost::Web, "{marker}");
        }

        for key in SANDBOX_ENV_KEYS {
            let (mut env, probe) = FakeProbe::local_macos();
            env.insert((*key).into(), "1".into());
            assert_eq!(detect_plugin_host_with("/app", &env, &probe), PluginHost::Web, "{key}");
        }
    }

    #[test]
    fn missing_config_toml_missing_npx_or_ephemeral_home_resolves_to_web() {
        // Missing config.toml -> Web
        let (env, mut probe) = FakeProbe::local_macos();
        probe.files.remove("/Users/alice/.codex/config.toml");
        assert_eq!(detect_plugin_host_with("/app", &env, &probe), PluginHost::Web);

        // Missing npx on PATH -> Web
        let (env, mut probe) = FakeProbe::local_macos();
        probe.executables.clear();
        assert_eq!(detect_plugin_host_with("/app", &env, &probe), PluginHost::Web);

        // Root / ephemeral HOME -> Web
        let (mut env, mut probe) = FakeProbe::local_macos();
        env.insert("HOME".into(), "/root".into());
        env.insert("USERPROFILE".into(), "/root".into());
        probe.insert_file("/root/.codex/config.toml");
        assert_eq!(detect_plugin_host_with("/app", &env, &probe), PluginHost::Web);
    }

    #[test]
    fn custom_codex_home_is_honored() {
        let (mut env, mut probe) = FakeProbe::local_macos();
        env.insert("CODEX_HOME".into(), "/Users/alice/custom-codex".into());
        let resolved = jsp::resolve("/Users/alice/app", &["/Users/alice/custom-codex"]);
        probe.insert_file(&jsp::join(&[&resolved, "config.toml"]));
        assert_eq!(
            detect_plugin_host_with("/Users/alice/app", &env, &probe),
            PluginHost::LocalCodex {
                codex_home: resolved,
            }
        );
    }

    #[test]
    fn dangling_4_3_1_or_deleted_launcher_is_not_treated_as_live_wired() {
        let tmp = std::env::temp_dir().join(format!("imp-openai-dangling-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(&tmp).unwrap();
        let hooks_json = tmp.join("hooks.json");

        // 1. Dangling absolute path to a deleted 4.3.1 folder (including spaces!) -> NOT live!
        let missing = tmp.join("Paul Bakaus/4.3.1/skills/impeccable/scripts/impeccable");
        let stale_manifest = crate::hook_wiring::codex_manifest_for_launcher(&missing.to_string_lossy());
        std::fs::write(&hooks_json, serde_json::to_string_pretty(&stale_manifest).unwrap()).unwrap();
        assert!(!codex_hooks_manifest_has_live_hook(&hooks_json.to_string_lossy()));

        // 2. Once the launcher file exists (with spaces in path) -> live!
        std::fs::create_dir_all(missing.parent().unwrap()).unwrap();
        std::fs::write(&missing, "#!/bin/sh\n").unwrap();
        assert!(codex_hooks_manifest_has_live_hook(&hooks_json.to_string_lossy()));

        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn decline_state_persists_and_clears() {
        let tmp = std::env::temp_dir().join(format!("imp-openai-decline-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        let mut env = Env::new();
        env.insert("IMPECCABLE_HOME".into(), tmp.to_string_lossy().into_owned());
        assert!(!offer_declined(&env));
        record_offer_declined(&env).unwrap();
        assert!(offer_declined(&env));
        clear_offer_declined(&env);
        assert!(!offer_declined(&env));
        let _ = std::fs::remove_dir_all(&tmp);
    }
}
