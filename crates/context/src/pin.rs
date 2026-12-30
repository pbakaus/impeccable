//! `impeccable pin <pin|unpin|list> [command]`

use crate::jsp;
use crate::util::{exists, is_home_dir, json_pretty, read_json, safe_read};
use impeccable_common::Io;
use serde_json::{json, Value};

/// Bundled copy of `skill/scripts/command-metadata.json` (build-time copy;
/// keep in sync with the public repo).
pub const COMMAND_METADATA_JSON: &str = include_str!("command-metadata.json");

const HARNESS_DIRS: [&str; 19] = [
    ".claude", ".cursor", ".devin", ".dsh", ".gemini", ".codex", ".agents", ".agent", ".github", ".hermes", ".trae", ".trae-cn",
    ".pi", ".omp", ".opencode", ".kiro", ".rovodev", ".vibe", ".qoder",
];
const CODEX_HARNESSES: [&str; 2] = [".codex", ".agents"];
pub const VALID_COMMANDS: [&str; 24] = [
    "craft", "init", "extract", "document", "shape", "critique", "audit", "polish", "bolder", "quieter", "distill",
    "harden", "onboard", "live", "animate", "colorize", "typeset", "layout", "delight", "overdrive", "clarify",
    "adapt", "optimize", "generate",
];
const PIN_MARKER: &str = "<!-- impeccable-pinned-skill -->";
const OPENCODE_PIN_MARKER: &str = "<!-- impeccable-pinned-command -->";

/// A `.git` or `package.json` in `home` is not a project (#1696).
fn find_project_root(start: &str, home: &str) -> String {
    let mut dir = jsp::resolve(start, &[]);
    while dir != "/" && !is_home_dir(&dir, home) {
        if exists(&jsp::join(&[&dir, "package.json"]))
            || exists(&jsp::join(&[&dir, ".git"]))
            || exists(&jsp::join(&[&dir, "skills-lock.json"]))
        {
            return dir;
        }
        let parent = jsp::resolve(&dir, &[".."]);
        if parent == dir {
            break;
        }
        dir = parent;
    }
    jsp::resolve(start, &[])
}

fn find_harness_dirs(project_root: &str) -> Vec<String> {
    let mut dirs = Vec::new();
    for h in HARNESS_DIRS {
        let skills = jsp::join(&[project_root, h, "skills"]);
        if exists(&jsp::join(&[&skills, "impeccable"])) || exists(&jsp::join(&[&skills, "i-impeccable"])) {
            dirs.push(skills);
        }
    }
    dirs
}

fn command_prefix_for(skills_dir: &str) -> &'static str {
    let parent = jsp::dirname(skills_dir);
    let harness = jsp::basename(&parent);
    if CODEX_HARNESSES.contains(&harness.as_str()) {
        "$"
    } else if harness == ".pi" || (harness == "agent" && jsp::basename(&jsp::dirname(&parent)) == ".pi") {
        "/skill:"
    } else {
        "/"
    }
}

fn generate_pinned_skill(command: &str, metadata: &serde_json::Value, prefix: &str, is_codex: bool) -> String {
    let entry = metadata.get(command);
    let desc = entry
        .and_then(|e| e.get("description"))
        .and_then(|d| d.as_str())
        .filter(|s| !s.is_empty())
        .map(|s| s.to_string())
        .unwrap_or_else(|| format!("Shortcut for {}impeccable {}.", prefix, command));
    let hint = entry
        .and_then(|e| e.get("argumentHint"))
        .and_then(|d| d.as_str())
        .filter(|s| !s.is_empty())
        .unwrap_or("[target]");
    let provider_fm = if is_codex {
        format!("metadata:\n  argument-hint: \"{}\"", hint)
    } else {
        format!("argument-hint: \"{}\"\nuser-invocable: true", hint)
    };
    format!(
        "---\nname: {command}\ndescription: \"{desc}\"\n{provider_fm}\n---\n\n{marker}\n\nThis is a pinned shortcut for `{prefix}impeccable {command}`.\n\nInvoke {prefix}impeccable {command}, passing along any arguments provided here, and follow its instructions.\n",
        command = command,
        desc = desc,
        provider_fm = provider_fm,
        marker = PIN_MARKER,
        prefix = prefix
    )
}

// OpenCode 1.18.10 does not honor `user-invocable: true` on SKILL.md
// frontmatter (see docs/HARNESSES.md), so a pinned skill there shows up in
// `opencode debug skill` but never in the slash menu. The fix is a sibling
// `commands/impeccable-<cmd>.md` on the OpenCode command schema. The body
// loads the skill, runs the context verb, then reads the sub-command's
// reference file, so `/impeccable-<cmd>` runs the same workflow
// `/impeccable <cmd>` routes to.
//
// JS: pin.mjs#generatePinnedOpencodeCommand. The JS body says
// `node <skill-base-dir>/scripts/context.mjs`; the engine names its own
// command, as everywhere else the launcher replaced a script path.
fn generate_pinned_opencode_command(command: &str, metadata: &serde_json::Value) -> String {
    let desc = metadata
        .get(command)
        .and_then(|e| e.get("description"))
        .and_then(|d| d.as_str())
        .filter(|s| !s.is_empty())
        .map(|s| s.to_string())
        .unwrap_or_else(|| {
            format!("Impeccable sub-command shortcut; runs the {command} workflow via /impeccable.")
        });
    format!(
        "---\ndescription: \"{desc}\"\nagent: build\nsubtask: true\n---\n\n{marker}\n\nLoad the `impeccable` skill via the skill tool (name: \"impeccable\"), then run `<skill-base-dir>/scripts/impeccable context`, then load `<skill-base-dir>/reference/{command}.md` and follow it. `<skill-base-dir>` is the skill's base directory as reported by the skill tool response; substitute the actual absolute path before running or reading anything.\n\n$ARGUMENTS\n",
        desc = desc,
        marker = OPENCODE_PIN_MARKER,
        command = command
    )
}

/// JS: pin.mjs#opencodeUserConfigDir. Mirrors the CLI's precedence
/// (`OPENCODE_CONFIG_DIR` -> `XDG_CONFIG_HOME/opencode` -> `~/.config/opencode`).
fn opencode_user_config_dir(io: &Io) -> String {
    if let Some(v) = io.env.get("OPENCODE_CONFIG_DIR").filter(|v| !v.is_empty()) {
        return v.clone();
    }
    if let Some(v) = io.env.get("XDG_CONFIG_HOME").filter(|v| !v.is_empty()) {
        return jsp::join(&[v, "opencode"]);
    }
    jsp::join(&[&crate::util::homedir(&io.env), ".config", "opencode"])
}

/// JS: pin.mjs#findOpencodeCommandsDirs. The project-local dir when the
/// project has the skill, plus the user config dir when Impeccable is
/// installed globally. With `for_cleanup`, both are included even when the
/// skill is gone, so unpin can still reach a pin a removed install left
/// behind; removal stays safe because it is marker-guarded.
fn find_opencode_commands_dirs(project_root: &str, io: &Io, for_cleanup: bool) -> Vec<String> {
    let mut dirs: Vec<String> = Vec::new();
    let mut push = |dir: String| {
        let key = jsp::resolve(&dir, &[]);
        if !dirs.iter().any(|d| jsp::resolve(d, &[]) == key) {
            dirs.push(dir);
        }
    };
    if for_cleanup || exists(&jsp::join(&[project_root, ".opencode", "skills", "impeccable"])) {
        push(jsp::join(&[project_root, ".opencode", "commands"]));
    }
    let user_config = opencode_user_config_dir(io);
    if for_cleanup || exists(&jsp::join(&[&user_config, "skills", "impeccable"])) {
        push(jsp::join(&[&user_config, "commands"]));
    }
    dirs
}

/// JS: pin.mjs#writePinnedOpencodeCommand
fn write_pinned_opencode_command(
    commands_dir: &str,
    command: &str,
    metadata: &serde_json::Value,
    io: &mut Io,
) -> bool {
    let command_file = jsp::join(&[commands_dir, &format!("impeccable-{command}.md")]);
    if exists(&command_file) {
        let existing = safe_read(&command_file).unwrap_or_default();
        if !existing.contains(OPENCODE_PIN_MARKER) {
            io.out(&format!(
                "  SKIP: {} (non-pinned command already exists)\n",
                command_file
            ));
            return false;
        }
    } else {
        let _ = std::fs::create_dir_all(commands_dir);
    }
    let _ = std::fs::write(&command_file, generate_pinned_opencode_command(command, metadata));
    io.out(&format!("  + {}\n", command_file));
    true
}

/// JS: pin.mjs#removePinnedOpencodeCommand
fn remove_pinned_opencode_command(commands_dir: &str, command: &str, io: &mut Io) -> bool {
    let command_file = jsp::join(&[commands_dir, &format!("impeccable-{command}.md")]);
    if !exists(&command_file) {
        return false;
    }
    let content = safe_read(&command_file).unwrap_or_default();
    if !content.contains(OPENCODE_PIN_MARKER) {
        io.out(&format!("  SKIP: {} (not a pinned command)\n", command_file));
        return false;
    }
    let _ = std::fs::remove_file(&command_file);
    io.out(&format!("  - {}\n", command_file));
    true
}

/// JS `skillsDir.includes(`${sep}.opencode${sep}`)`.
fn is_opencode_skills_dir(skills_dir: &str) -> bool {
    skills_dir.contains(&format!("{sep}.opencode{sep}", sep = jsp::SEP))
}

fn usage() -> String {
    format!(
        "Usage: impeccable pin <pin|unpin|list> [command]\n       impeccable pin --help\n\nAvailable commands: {}\n",
        VALID_COMMANDS.join(", ")
    )
}

fn unknown_command(command: &str, io: &mut Io) -> i32 {
    io.err(&format!("Unknown command: {}\n", command));
    io.err(&format!("Available commands: {}\n", VALID_COMMANDS.join(", ")));
    1
}

/// Project-relative posix path when `abs` sits under `project_root`; otherwise the path as stored.
fn display_path(abs: &str, project_root: &str) -> String {
    let rel = jsp::relative("/", project_root, abs);
    if !rel.is_empty() && !rel.starts_with("..") && !jsp::is_absolute(&rel) {
        jsp::to_posix(&rel)
    } else {
        jsp::to_posix(abs)
    }
}

struct PinLoc {
    command: String,
    harness: String,
    path: String,
    kind: &'static str,
}

fn collect_pins(project_root: &str, io: &Io, only: Option<&str>) -> Vec<PinLoc> {
    let mut out = Vec::new();
    let wanted = |cmd: &str| only.map(|c| c == cmd).unwrap_or(true);
    for skills_dir in find_harness_dirs(project_root) {
        if is_opencode_skills_dir(&skills_dir) {
            continue;
        }
        let harness = jsp::basename(&jsp::dirname(&skills_dir));
        for command in VALID_COMMANDS {
            if !wanted(command) {
                continue;
            }
            let skill_dir = jsp::join(&[&skills_dir, command]);
            let md = jsp::join(&[&skill_dir, "SKILL.md"]);
            if !exists(&md) {
                continue;
            }
            let content = safe_read(&md).unwrap_or_default();
            if !content.contains(PIN_MARKER) {
                continue;
            }
            out.push(PinLoc {
                command: command.to_string(),
                harness: harness.clone(),
                path: display_path(&skill_dir, project_root),
                kind: "skill",
            });
        }
    }
    for commands_dir in find_opencode_commands_dirs(project_root, io, true) {
        let harness = jsp::basename(&jsp::dirname(&commands_dir));
        for command in VALID_COMMANDS {
            if !wanted(command) {
                continue;
            }
            let command_file = jsp::join(&[&commands_dir, &format!("impeccable-{command}.md")]);
            if !exists(&command_file) {
                continue;
            }
            let content = safe_read(&command_file).unwrap_or_default();
            if !content.contains(OPENCODE_PIN_MARKER) {
                continue;
            }
            out.push(PinLoc {
                command: command.to_string(),
                harness: harness.clone(),
                path: display_path(&command_file, project_root),
                kind: "opencode-command",
            });
        }
    }
    out
}

fn grouped<'a>(locs: &'a [PinLoc]) -> Vec<(&'a str, Vec<&'a PinLoc>)> {
    let mut groups = Vec::new();
    for command in VALID_COMMANDS {
        let members: Vec<&PinLoc> = locs.iter().filter(|l| l.command == command).collect();
        if !members.is_empty() {
            groups.push((command, members));
        }
    }
    groups
}

fn print_pins(locs: &[PinLoc], io: &mut Io) {
    if locs.is_empty() {
        io.out("No pinned shortcuts found.\n");
        return;
    }
    let groups = grouped(locs);
    io.out(&format!("Pinned shortcuts ({}):\n\n", groups.len()));
    for (i, (command, members)) in groups.iter().enumerate() {
        io.out(&format!("  {}\n", command));
        for loc in members {
            io.out(&format!("    {}\n", loc.path));
        }
        if i + 1 < groups.len() {
            io.out("\n");
        }
    }
}

fn pins_json(locs: &[PinLoc]) -> Value {
    let pins: Vec<Value> = grouped(locs)
        .into_iter()
        .map(|(command, members)| {
            json!({
                "command": command,
                "locations": members.iter().map(|l| json!({
                    "harness": l.harness,
                    "path": l.path,
                    "kind": l.kind,
                })).collect::<Vec<_>>(),
            })
        })
        .collect();
    json!({ "pins": pins })
}

fn run_list(args: &[String], io: &mut Io) -> i32 {
    if args.iter().any(|a| a == "--help" || a == "-h") {
        io.out(&usage());
        return 0;
    }
    let mut json = false;
    let mut command: Option<String> = None;
    for a in args {
        if a == "--json" {
            json = true;
            continue;
        }
        if command.is_none() && !a.is_empty() {
            command = Some(a.clone());
        }
    }
    if let Some(ref c) = command {
        if !VALID_COMMANDS.contains(&c.as_str()) {
            return unknown_command(c, io);
        }
    }
    let cwd = io.cwd.to_string_lossy().into_owned();
    let root = find_project_root(&cwd, &crate::util::homedir(&io.env));
    let pins = collect_pins(&root, io, command.as_deref());
    if json {
        io.out(&format!("{}\n", json_pretty(&pins_json(&pins))));
    } else {
        print_pins(&pins, io);
    }
    0
}

fn load_metadata(io: &Io) -> serde_json::Value {
    // Prefer a sibling command-metadata.json in the skill dir when present
    // (an installed skill may be newer than the embedded copy).
    let cwd = io.cwd.to_string_lossy().into_owned();
    let provider = crate::provider::detect(&io.env, &cwd);
    if let Some(dir) = &provider.skill_dir {
        let p = jsp::join(&[dir, "scripts", "command-metadata.json"]);
        if let Some(v) = read_json(&p) {
            return v;
        }
    }
    serde_json::from_str(COMMAND_METADATA_JSON).unwrap_or(serde_json::Value::Object(Default::default()))
}

pub fn run(args: &[String], io: &mut Io) -> i32 {
    if args.first().is_some_and(|a| a == "--help" || a == "-h") {
        io.out(&usage());
        return 0;
    }
    let action = args.first().cloned();
    if action.as_deref() == Some("list") {
        return run_list(&args[1..], io);
    }
    let command = args.get(1).cloned();
    let (Some(action), Some(command)) = (action.filter(|a| !a.is_empty()), command.filter(|c| !c.is_empty())) else {
        io.out(&usage());
        return 1;
    };
    if action != "pin" && action != "unpin" {
        io.err(&format!("Unknown action: {}. Use 'pin', 'unpin', or 'list'.\n", action));
        return 1;
    }
    if !VALID_COMMANDS.contains(&command.as_str()) {
        return unknown_command(&command, io);
    }
    let cwd = io.cwd.to_string_lossy().into_owned();
    let root = find_project_root(&cwd, &crate::util::homedir(&io.env));
    if action == "pin" {
        let metadata = load_metadata(io);
        let harness_dirs = find_harness_dirs(&root);
        let opencode_commands_dirs = find_opencode_commands_dirs(&root, io, false);
        if harness_dirs.is_empty() && opencode_commands_dirs.is_empty() {
            io.out("No harness directories with impeccable installed found.\n");
            return 0;
        }
        let mut created = 0;
        // OpenCode is handled separately below because its shortcut format is
        // a slash command, not a SKILL.md. Excluding it from the skill loop
        // prevents a duplicate `.opencode/skills/<cmd>/SKILL.md` that OpenCode
        // would never surface as `/<cmd>`.
        for skills_dir in &harness_dirs {
            if is_opencode_skills_dir(skills_dir) {
                continue;
            }
            let prefix = command_prefix_for(skills_dir);
            let content = generate_pinned_skill(&command, &metadata, prefix, prefix == "$");
            let skill_dir = jsp::join(&[skills_dir, &command]);
            if exists(&skill_dir) {
                let md = jsp::join(&[&skill_dir, "SKILL.md"]);
                if exists(&md) {
                    let existing = safe_read(&md).unwrap_or_default();
                    if !existing.contains(PIN_MARKER) {
                        io.out(&format!("  SKIP: {} (non-pinned skill already exists)\n", skill_dir));
                        continue;
                    }
                }
            }
            let _ = std::fs::create_dir_all(&skill_dir);
            let _ = std::fs::write(jsp::join(&[&skill_dir, "SKILL.md"]), content);
            io.out(&format!("  + {}\n", skill_dir));
            created += 1;
        }
        // OpenCode: a slash command bridge, not a skill shortcut. Covers both
        // project installs and user-scope (global config) installs.
        for commands_dir in &opencode_commands_dirs {
            if write_pinned_opencode_command(commands_dir, &command, &metadata, io) {
                created += 1;
            }
        }
        if created > 0 {
            io.out(&format!("\nPinned '{}' as a standalone shortcut in {} location(s).\n", command, created));
            io.out("Use the pinned command directly in each harness.\n");
        }
    } else {
        let harness_dirs = find_harness_dirs(&root);
        let mut removed = 0;
        // OpenCode has its own cleanup path below; skip the skill loop here so
        // a stray `.opencode/skills/<cmd>/SKILL.md` written by an older
        // Impeccable version is never silently dropped.
        for skills_dir in &harness_dirs {
            if is_opencode_skills_dir(skills_dir) {
                continue;
            }
            let skill_dir = jsp::join(&[skills_dir, &command]);
            if !exists(&skill_dir) {
                continue;
            }
            let md = jsp::join(&[&skill_dir, "SKILL.md"]);
            if !exists(&md) {
                continue;
            }
            let content = safe_read(&md).unwrap_or_default();
            if !content.contains(PIN_MARKER) {
                io.out(&format!("  SKIP: {} (not a pinned skill)\n", skill_dir));
                continue;
            }
            let _ = std::fs::remove_dir_all(&skill_dir);
            io.out(&format!("  - {}\n", skill_dir));
            removed += 1;
        }
        // OpenCode: remove the pinned command file if it is one of ours, in
        // every scope it could have been written to, even when the skill
        // itself is gone, since removal is marker-guarded.
        for commands_dir in find_opencode_commands_dirs(&root, io, true) {
            if remove_pinned_opencode_command(&commands_dir, &command, io) {
                removed += 1;
            }
        }
        if removed > 0 {
            io.out(&format!("\nUnpinned '{}' from {} location(s).\n", command, removed));
            io.out(&format!("Use Impeccable's '{}' workflow directly to access it.\n", command));
        } else {
            io.out(&format!("No pinned '{}' shortcut found.\n", command));
        }
    }
    0
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;
    use std::path::{Path, PathBuf};

    fn temp_project(tag: &str) -> PathBuf {
        let p = std::env::temp_dir().join(format!(
            "impeccable-pin-{tag}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let _ = std::fs::remove_dir_all(&p);
        std::fs::create_dir_all(&p).unwrap();
        std::fs::write(p.join("package.json"), "{}\n").unwrap();
        p
    }

    fn env_for(dir: &Path) -> HashMap<String, String> {
        let home = dir.join("home");
        std::fs::create_dir_all(&home).unwrap();
        HashMap::from([
            ("HOME".into(), home.to_string_lossy().into_owned()),
            ("USERPROFILE".into(), home.to_string_lossy().into_owned()),
        ])
    }

    fn run_in(dir: &Path, env: HashMap<String, String>, args: &[&str]) -> (i32, String, String) {
        let (mut io, cap) = Io::captured("", dir.to_path_buf(), env);
        let argv: Vec<String> = args.iter().map(|s| (*s).to_string()).collect();
        let code = run(&argv, &mut io);
        let stdout = String::from_utf8_lossy(&cap.stdout.borrow()).into_owned();
        let stderr = String::from_utf8_lossy(&cap.stderr.borrow()).into_owned();
        (code, stdout, stderr)
    }

    fn install_harness(dir: &Path, harness: &str) {
        let p = dir.join(harness).join("skills").join("impeccable");
        std::fs::create_dir_all(&p).unwrap();
        std::fs::write(p.join("SKILL.md"), "---\nname: impeccable\n---\n").unwrap();
    }

    fn snapshot_tree(dir: &Path) -> Vec<(String, String)> {
        let mut out = Vec::new();
        fn walk(base: &Path, dir: &Path, out: &mut Vec<(String, String)>) {
            let Ok(entries) = std::fs::read_dir(dir) else { return };
            for ent in entries.flatten() {
                let path = ent.path();
                let rel = path.strip_prefix(base).unwrap().to_string_lossy().replace('\\', "/");
                if path.is_dir() {
                    walk(base, &path, out);
                } else {
                    out.push((rel, std::fs::read_to_string(&path).unwrap_or_default()));
                }
            }
        }
        walk(dir, dir, &mut out);
        out.sort();
        out
    }

    #[test]
    fn a_git_repo_in_home_is_not_the_project_root() {
        let tmp = std::env::temp_dir().join(format!("impeccable-pin-root-{}", std::process::id()));
        let home = tmp.join("home");
        for d in [".git", "proj/sub", "repo/.git", "repo/src"] {
            std::fs::create_dir_all(home.join(d)).unwrap();
        }
        let h = home.to_string_lossy().to_string();
        let at = |p: std::path::PathBuf| find_project_root(&p.to_string_lossy(), &h);
        let want = |p: std::path::PathBuf| jsp::resolve(&p.to_string_lossy(), &[]);
        assert_eq!(at(home.join("proj/sub")), want(home.join("proj/sub")));
        assert_eq!(at(home.join("repo/src")), want(home.join("repo")));
        assert_eq!(at(home.clone()), want(home.clone()));
        std::fs::remove_dir_all(&tmp).ok();
    }

    #[test]
    fn pi_skills_dirs_use_skill_prefix() {
        assert_eq!(command_prefix_for("/project/.pi/skills"), "/skill:");
        assert_eq!(command_prefix_for("/home/u/.pi/agent/skills"), "/skill:");
        assert_eq!(command_prefix_for("/project/.codex/skills"), "$");
        assert_eq!(command_prefix_for("/project/.claude/skills"), "/");
    }

    #[test]
    fn list_empty_project_prints_none_and_exits_zero() {
        let dir = temp_project("list-empty");
        let (code, out, err) = run_in(&dir, env_for(&dir), &["list"]);
        assert_eq!(code, 0, "{err}");
        assert_eq!(out, "No pinned shortcuts found.\n");
        assert_eq!(err, "");
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn list_one_skill_pin() {
        let dir = temp_project("list-one");
        install_harness(&dir, ".claude");
        let env = env_for(&dir);
        let (code, _, err) = run_in(&dir, env.clone(), &["pin", "polish"]);
        assert_eq!(code, 0, "{err}");
        let (code, out, err) = run_in(&dir, env, &["list"]);
        assert_eq!(code, 0, "{err}");
        assert_eq!(
            out,
            "Pinned shortcuts (1):\n\n  polish\n    .claude/skills/polish\n"
        );
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn list_opencode_command_pin() {
        let dir = temp_project("list-opencode");
        install_harness(&dir, ".opencode");
        let env = env_for(&dir);
        let (code, _, err) = run_in(&dir, env.clone(), &["pin", "polish"]);
        assert_eq!(code, 0, "{err}");
        let (code, out, err) = run_in(&dir, env, &["list"]);
        assert_eq!(code, 0, "{err}");
        assert_eq!(
            out,
            "Pinned shortcuts (1):\n\n  polish\n    .opencode/commands/impeccable-polish.md\n"
        );
        let (code, json_out, err) = run_in(&dir, env_for(&dir), &["list", "--json"]);
        assert_eq!(code, 0, "{err}");
        let v: Value = serde_json::from_str(json_out.trim_end()).unwrap();
        assert_eq!(v["pins"][0]["command"], "polish");
        assert_eq!(v["pins"][0]["locations"][0]["kind"], "opencode-command");
        assert_eq!(
            v["pins"][0]["locations"][0]["path"],
            ".opencode/commands/impeccable-polish.md"
        );
        assert_eq!(v["pins"][0]["locations"][0]["harness"], ".opencode");
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn list_filters_to_one_command() {
        let dir = temp_project("list-filter");
        install_harness(&dir, ".claude");
        install_harness(&dir, ".cursor");
        let env = env_for(&dir);
        assert_eq!(run_in(&dir, env.clone(), &["pin", "polish"]).0, 0);
        assert_eq!(run_in(&dir, env.clone(), &["pin", "live"]).0, 0);
        let (code, out, err) = run_in(&dir, env.clone(), &["list", "polish"]);
        assert_eq!(code, 0, "{err}");
        assert!(out.starts_with("Pinned shortcuts (1):\n\n  polish\n"), "{out}");
        assert!(out.contains(".claude/skills/polish"));
        assert!(out.contains(".cursor/skills/polish"));
        assert!(!out.contains("  live\n"), "{out}");
        let (code, err_out, err) = run_in(&dir, env, &["list", "doctor"]);
        assert_eq!(code, 1);
        assert_eq!(err_out, "");
        assert!(err.starts_with("Unknown command: doctor\n"), "{err}");
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn list_json_shape() {
        let dir = temp_project("list-json");
        install_harness(&dir, ".claude");
        let env = env_for(&dir);
        assert_eq!(run_in(&dir, env.clone(), &["pin", "audit"]).0, 0);
        let (code, out, err) = run_in(&dir, env.clone(), &["list", "--json"]);
        assert_eq!(code, 0, "{err}");
        assert_eq!(
            out,
            "{\n  \"pins\": [\n    {\n      \"command\": \"audit\",\n      \"locations\": [\n        {\n          \"harness\": \".claude\",\n          \"path\": \".claude/skills/audit\",\n          \"kind\": \"skill\"\n        }\n      ]\n    }\n  ]\n}\n"
        );
        let before = snapshot_tree(&dir);
        let (code, _, _) = run_in(&dir, env, &["list"]);
        assert_eq!(code, 0);
        assert_eq!(snapshot_tree(&dir), before);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn help_prints_usage_and_exits_zero() {
        let dir = temp_project("help");
        install_harness(&dir, ".claude");
        let env = env_for(&dir);
        let before = snapshot_tree(&dir);
        for flag in ["--help", "-h"] {
            let (code, out, err) = run_in(&dir, env.clone(), &[flag]);
            assert_eq!(code, 0, "{flag}: {err}");
            assert!(out.starts_with("Usage: impeccable pin <pin|unpin|list> [command]\n       impeccable pin --help\n"), "{out}");
            assert!(out.contains("Available commands:"), "{out}");
            assert_eq!(err, "");
        }
        assert_eq!(snapshot_tree(&dir), before);
        let (code, out, err) = run_in(&dir, env, &["pin"]);
        assert_eq!(code, 1);
        assert_eq!(out, usage());
        assert_eq!(err, "");
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn list_skips_foreign_skill_md() {
        let dir = temp_project("list-foreign");
        install_harness(&dir, ".claude");
        let audit = dir.join(".claude/skills/audit");
        std::fs::create_dir_all(&audit).unwrap();
        std::fs::write(audit.join("SKILL.md"), "---\nname: audit\n---\nNot pinned.\n").unwrap();
        let (code, out, err) = run_in(&dir, env_for(&dir), &["list"]);
        assert_eq!(code, 0, "{err}");
        assert_eq!(out, "No pinned shortcuts found.\n");
        std::fs::remove_dir_all(&dir).ok();
    }
}
