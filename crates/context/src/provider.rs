//! Provider identity and skill-directory resolution for the binary.
//!
//! The JS scripts learn their provider at build time (`lib/provider.mjs`,
//! rewritten per harness) and find `../reference/` and `../SKILL.md` relative
//! to their own file. One binary serves every harness, so both are resolved
//! at run time:
//!
//! - **Skill dir**: `IMPECCABLE_SKILL_DIR` when set; otherwise walk up from the
//!   executable's path (the binary ships at `<skill>/scripts/bin/<target>/` or
//!   is launched via `<skill>/scripts/impeccable`) until a directory holding
//!   `reference/ios.md` is found. `None` when neither works (source checkouts
//!   running `target/debug/impeccable` need the env var).
//! - **Provider id**: `IMPECCABLE_PROVIDER_ID` when set; otherwise derived from
//!   the skill dir's harness folder (`<root>/.codex/skills/impeccable` ->
//!   `codex`); otherwise `source`, exactly what the JS reads in a source
//!   checkout. The command prefix is `$` for `codex`, `/skill:` for
//!   `pi` and `omp`, `/` for everything else.
//! - **Self command**: the text a directive prints where the JS printed
//!   `node <scripts>/<script>.mjs`. `IMPECCABLE_SELF` when set (the launcher
//!   exports it), else the executable path. Printed as `<self> <verb>`.

use crate::jsp;
use crate::util::Env;

pub const SOURCE_PROVIDER: &str = "source";

pub struct Provider {
    pub id: String,
    pub command_prefix: String,
    /// `<prefix>impeccable`
    pub command: String,
    pub skill_dir: Option<String>,
    /// How to spell this binary in printed commands
    /// (`impeccable_common::launcher::spell_self` of `self_raw`).
    pub self_cmd: String,
    /// The unquoted self path, for callers that quote it themselves.
    pub self_raw: String,
}

fn exe_path() -> Option<String> {
    let exe = std::env::current_exe().ok()?;
    Some(exe.to_string_lossy().into_owned())
}

fn find_skill_dir_from(start: &str) -> Option<String> {
    let mut dir = start.to_string();
    loop {
        if crate::util::exists(&jsp::join(&[&dir, "reference", "ios.md"])) {
            return Some(dir);
        }
        let parent = jsp::dirname(&dir);
        if parent == dir {
            return None;
        }
        dir = parent;
    }
}

pub(crate) fn provider_from_skill_dir(skill_dir: &str) -> Option<&'static str> {
    // Muse keeps custom skills at <home>/workspace/custom-skills/impeccable:
    // the folder is named `custom-skills`, not `skills`, and its parent is the
    // Muse workspace folder.
    let parent = jsp::dirname(skill_dir);
    if jsp::basename(&parent) == "custom-skills" && jsp::basename(&jsp::dirname(&parent)) == "workspace" {
        return Some("muse");
    }
    // <root>/<harness>/skills/impeccable
    let skills = jsp::dirname(skill_dir);
    if jsp::basename(&skills) != "skills" {
        return None;
    }
    let harness_dir = jsp::dirname(&skills);
    let harness = jsp::basename(&harness_dir);
    let above = jsp::basename(&jsp::dirname(&harness_dir));
    if harness == "config" && above == ".gemini" {
        return Some("antigravity");
    }
    Some(match harness.as_str() {
        ".claude" => "claude-code",
        ".cursor" => "cursor",
        ".devin" => "devin",
        ".dsh" => "dsh",
        ".gemini" => "gemini",
        ".codex" => "codex",
        ".agents" => "agents",
        ".github" => "github",
        ".kiro" => "kiro",
        ".opencode" => "opencode",
        ".pi" => "pi",
        ".omp" => "omp",
        // Their global skills: ~/.pi/agent/skills and ~/.omp/agent/skills.
        "agent" if above == ".pi" => "pi",
        "agent" if above == ".omp" => "omp",
        ".qoder" => "qoder",
        ".trae" => "trae",
        ".trae-cn" => "trae-cn",
        ".rovodev" => "rovo-dev",
        ".vibe" => "vibe",
        ".grok" => "grok",
        ".agent" => "antigravity",
        ".hermes" => "hermes",
        _ => return None,
    })
}

/// What a person types before a skill's name in this provider's chat.
pub(crate) fn command_prefix(id: &str) -> &'static str {
    match id {
        "codex" => "$",
        "pi" | "omp" => "/skill:",
        _ => "/",
    }
}

pub fn detect(env: &Env, cwd: &str) -> Provider {
    let skill_dir = match env.get("IMPECCABLE_SKILL_DIR").filter(|v| !v.trim().is_empty()) {
        Some(v) => Some(jsp::resolve(cwd, &[v.trim()])),
        None => exe_path().and_then(|p| find_skill_dir_from(&jsp::dirname(&p))),
    };
    let id = match env.get("IMPECCABLE_PROVIDER_ID").filter(|v| !v.trim().is_empty()) {
        Some(v) => v.trim().to_string(),
        None => skill_dir
            .as_deref()
            .and_then(provider_from_skill_dir)
            .unwrap_or(SOURCE_PROVIDER)
            .to_string(),
    };
    let command_prefix = command_prefix(&id).to_string();
    let command = format!("{}impeccable", command_prefix);
    let self_raw = match env.get("IMPECCABLE_SELF").filter(|v| !v.trim().is_empty()) {
        Some(v) => v.trim().to_string(),
        None => exe_path().unwrap_or_else(|| "impeccable".to_string()),
    };
    let self_cmd = impeccable_common::launcher::spell_self(&self_raw);
    Provider { id, command_prefix, command, skill_dir, self_cmd, self_raw }
}

impl Provider {
    /// `<skill>/reference/<name>.md`
    pub fn reference_path(&self, name: &str) -> Option<String> {
        self.skill_dir.as_ref().map(|d| jsp::join(&[d, "reference", &format!("{}.md", name)]))
    }
    /// `<skill>/SKILL.md`
    pub fn skill_md_path(&self) -> Option<String> {
        self.skill_dir.as_ref().map(|d| jsp::join(&[d, "SKILL.md"]))
    }
    /// The command a directive should print for a sibling verb, in place of
    /// `node <scripts>/<verb>.mjs`.
    pub fn verb_cmd(&self, verb: &str) -> String {
        format!("{} {}", self.self_cmd, verb)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn muse_skill_dir_resolves_to_muse() {
        let base = if cfg!(windows) { r"C:\Users\u" } else { "/home/u" };
        let dir = jsp::join(&[base, "workspace", "custom-skills", "impeccable"]);
        assert_eq!(provider_from_skill_dir(&dir), Some("muse"));
        // A `custom-skills` folder outside a Muse workspace is not Muse.
        let other = jsp::join(&[base, "custom-skills", "impeccable"]);
        assert_eq!(provider_from_skill_dir(&other), None);
    }

    #[test]
    fn pi_and_omp_commands_use_the_skill_prefix() {
        // Both register a skill as `/skill:<name>` and have no `/<name>` (#1888).
        for (dir, id, command) in [
            (".pi/skills", "pi", "/skill:impeccable"),
            (".pi/agent/skills", "pi", "/skill:impeccable"),
            (".omp/skills", "omp", "/skill:impeccable"),
            (".omp/agent/skills", "omp", "/skill:impeccable"),
            (".other/agent/skills", "source", "/impeccable"),
            (".codex/skills", "codex", "$impeccable"),
            (".claude/skills", "claude-code", "/impeccable"),
        ] {
            let env: Env = [("IMPECCABLE_SKILL_DIR".to_string(), format!("{dir}/impeccable"))].into_iter().collect();
            let p = detect(&env, if cfg!(windows) { r"C:\project" } else { "/project" });
            assert_eq!((p.id.as_str(), p.command.as_str()), (id, command), "{dir}");
        }
    }

    fn with_self(value: &str) -> Provider {
        let env: Env = [("IMPECCABLE_SELF".to_string(), value.to_string())].into_iter().collect();
        detect(&env, "/project")
    }

    #[test]
    fn spaced_cmd_launcher_prints_with_the_call_operator() {
        // PowerShell rejects `"<path>" <verb>` and splits an unquoted spaced
        // path; `& "<path>" <verb>` runs (#744). The raw path stays available
        // for callers that quote it themselves.
        let p = with_self(r"C:\Users\A B\skill\scripts\impeccable.cmd");
        assert_eq!(p.verb_cmd("context"), r"& 'C:\Users\A B\skill\scripts\impeccable.cmd' context");
        assert_eq!(p.self_raw, r"C:\Users\A B\skill\scripts\impeccable.cmd");
    }

    #[test]
    fn other_spellings_are_unchanged() {
        for value in [r"C:\skill\scripts\impeccable.cmd", "/Users/a b/skill/scripts/impeccable", "npx impeccable"] {
            let p = with_self(value);
            assert_eq!(p.self_cmd, value);
            assert_eq!(p.self_raw, value);
        }
    }
}
