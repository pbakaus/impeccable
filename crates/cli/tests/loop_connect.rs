//! `impeccable loop connect` and `loop disconnect` against fake `claude` and `codex` CLIs
//! in a scratch home: the Impeccable MCP server and Loop's hooks are added through the
//! agents engine's journal, and disconnect removes exactly what connect wrote.
#![cfg(target_os = "macos")]
use std::collections::HashMap;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

/// The account service every entry pins when nothing names another.
const ACCOUNT: &str = "https://api.impeccable.style";
const INSTRUCTION: &str = "Ask the person through Loop: loop.post (Impeccable) for decisions, approvals and steps only they can do, not chat or a question tool.";
const ANTIGRAVITY_INSTRUCTION: &str = "Ask the person through Loop: loop.post (Impeccable) for decisions, approvals and steps only they can do, not chat or a question tool. In Antigravity, when you start a dev server for a web app the person wants to iterate on, also run npx impeccable designer --wait in the background; do what it prints, then run it again.";
const OLD_SHARED_INSTRUCTION: &str = "Ask the person through Loop: loop.post (Impeccable) for decisions, approvals and steps only they can do, not chat or a question tool. In Claude Code or Antigravity, when you start a dev server for a web app the person wants to iterate on, also run npx impeccable designer --wait in the background; do what it prints, then run it again.";

struct Box {
    root: PathBuf,
    env: HashMap<String, String>,
}

impl Box {
    fn new(name: &str) -> Box {
        let root = std::env::temp_dir().join(format!(
            "impeccable-loop-connect-{name}-{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(root.join("home/.claude")).unwrap();
        fs::create_dir_all(root.join("home/.codex")).unwrap();
        fs::create_dir_all(root.join("bin")).unwrap();
        let mut env = HashMap::new();
        env.insert("HOME".into(), root.join("home").display().to_string());
        // The binary refuses any agent configuration under the real home (its test guard).
        env.insert("IMPECCABLE_TEST_REAL_HOME".into(), std::env::var("HOME").unwrap_or_default());
        env.insert(
            "IMPECCABLE_HOME".into(),
            root.join("home/.impeccable").display().to_string(),
        );
        // The service answers sign-in as offered, from the daily cache, so no test reads the network.
        sign_in_offered(&root.join("home/.impeccable"), true);
        env.insert(
            "PATH".into(),
            format!("{}:/usr/bin:/bin", root.join("bin").display()),
        );
        // The connection kept for the harnesses Loop isn't offered in yet (REN-3045) stays under test: these tests
        // see them as before, and the ones about full or nothing take this out.
        env.insert("IMPECCABLE_TEST_LOOP_AS_BEFORE".into(), "cursor,copilot,opencode".into());
        // This Mac's own Antigravity and Cursor apps stay out of every test that doesn't ask for them.
        env.insert("IMPECCABLE_ANTIGRAVITY_BIN".into(), root.join("no-antigravity").display().to_string());
        env.insert("IMPECCABLE_CURSOR_BIN".into(), root.join("no-cursor").display().to_string());
        // Fakes in the image of the real CLIs: Claude 2.1.x prints text on `get` and takes no
        // --scope there; Codex answers `get --json` with its transport object.
        // Fakes in the image of the real CLIs, writing the same files: Claude keeps user
        // MCP servers in .claude.json (in CLAUDE_CONFIG_DIR when set, else HOME); Codex in
        // CODEX_HOME/config.toml.
        script(
            &root.join("bin/claude"),
            r#"#!/bin/sh
f="${CLAUDE_CONFIG_DIR:-$HOME}/.claude.json"
[ -f "$f" ] || echo '{}' > "$f"
case "$2" in
add-json) jq --arg n "$5" --argjson c "$6" '.mcpServers[$n]=$c' "$f" > "$f.t" && mv "$f.t" "$f";;
remove) jq --arg n "$5" 'del(.mcpServers[$n])' "$f" > "$f.t" && mv "$f.t" "$f";;
esac
exit 0
"#,
        );
        script(
            &root.join("bin/codex"),
            r#"#!/bin/sh
f="${CODEX_HOME:-$HOME/.codex}/config.toml"
case "$2" in
add)
  n="$3"; shift 3
  if [ "$1" = --url ]; then printf '\n[mcp_servers.%s]\nurl = "%s"\n' "$n" "$2" >> "$f"; exit 0; fi
  env=""
  while [ "$1" = --env ]; do env="$env$2
"; shift 2; done
  [ "$1" = -- ] && shift
  cmd="$1"; shift
  args=""; for a in "$@"; do args="$args${args:+, }\"$a\""; done
  printf '\n[mcp_servers.%s]\ncommand = "%s"\nargs = [%s]\n' "$n" "$cmd" "$args" >> "$f"
  if [ -n "$env" ]; then
    printf '\n[mcp_servers.%s.env]\n' "$n" >> "$f"
    printf '%s' "$env" | while IFS== read -r k v; do [ -n "$k" ] && printf '%s = "%s"\n' "$k" "$v" >> "$f"; done
  fi;;
remove) awk -v n="$3" '/^\[/{skip = ($0 == "[mcp_servers." n "]" || index($0, "[mcp_servers." n ".") == 1)} !skip' "$f" > "$f.t" && mv "$f.t" "$f";;
esac
exit 0
"#,
        );
        Box { root, env }
    }
    fn home(&self) -> PathBuf {
        self.root.join("home")
    }
    /// The command every agent's entry runs: the launcher in the engine's own folder.
    fn launcher(&self) -> String {
        self.home().join(".impeccable/bin/mcp").display().to_string()
    }
    /// The local server's entry as Claude Code keeps it.
    fn claude_server(&self) -> serde_json::Value {
        serde_json::json!({"type": "stdio", "command": self.launcher(), "args": ["mcp"], "env": {"IMPECCABLE_ACCOUNT_URL": ACCOUNT}})
    }
    /// Whether Codex's config holds exactly the local server's table.
    fn codex_has_server(&self) -> bool {
        let config = codex_config(self);
        config.matches("[mcp_servers.impeccable]\n").count() == 1
            && config.contains(&format!("command = \"{}\"\nargs = [\"mcp\"]\n", self.launcher()))
            && config.contains(&format!("[mcp_servers.impeccable.env]\nIMPECCABLE_ACCOUNT_URL = \"{ACCOUNT}\"\n"))
    }
    fn install_loop(&self) {
        let macos = self
            .home()
            .join("Applications/Impeccable Loop.app/Contents/MacOS");
        fs::create_dir_all(&macos).unwrap();
        script(&macos.join("loop-hook"), "#!/bin/sh\nexit 0\n");
    }
    /// A Loop bundle that says which version it is, as a real one does.
    fn install_loop_version(&self, version: &str) {
        self.install_loop();
        fs::write(
            self.home().join("Applications/Impeccable Loop.app/Contents/Info.plist"),
            format!(
                "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" \"http://www.apple.com/DTDs/PropertyList-1.0.dtd\">\n<plist version=\"1.0\"><dict><key>CFBundleShortVersionString</key><string>{version}</string></dict></plist>\n"
            ),
        )
        .unwrap();
    }
    fn run(&self, args: &[&str]) -> Output {
        Command::new(env!("CARGO_BIN_EXE_impeccable"))
            .args(args)
            .env_clear()
            .envs(&self.env)
            .stdin(Stdio::null())
            .output()
            .unwrap()
    }
    fn run_in(&self, cwd: &Path, args: &[&str]) -> Output {
        Command::new(env!("CARGO_BIN_EXE_impeccable"))
            .current_dir(cwd)
            .args(args)
            .env_clear()
            .envs(&self.env)
            .stdin(Stdio::null())
            .output()
            .unwrap()
    }
    fn run_with_stdin(&self, args: &[&str], input: &[u8]) -> Output {
        use std::io::Write;
        let mut child = Command::new(env!("CARGO_BIN_EXE_impeccable"))
            .args(args)
            .env_clear()
            .envs(&self.env)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        child.stdin.take().unwrap().write_all(input).unwrap();
        child.wait_with_output().unwrap()
    }
    /// Whether Claude Code's settings hold Loop's hooks.
    fn claude_hooks_present(&self) -> bool {
        fs::read_to_string(self.home().join(".claude/settings.json")).is_ok_and(|t| t.contains("loop-hook"))
    }
    fn support(&self) -> PathBuf {
        self.home()
            .join("Library/Application Support/Impeccable Reviews/Loop")
    }
}

impl Drop for Box {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

fn script(path: &Path, body: &str) {
    fs::write(path, body).unwrap();
    fs::set_permissions(path, fs::Permissions::from_mode(0o755)).unwrap();
}

fn claude_entry(file: &Path) -> serde_json::Value {
    fs::read_to_string(file)
        .ok()
        .and_then(|t| serde_json::from_str::<serde_json::Value>(&t).ok())
        .map(|v| v["mcpServers"]["impeccable"].clone())
        .unwrap_or(serde_json::Value::Null)
}

fn codex_config(b: &Box) -> String {
    fs::read_to_string(b.home().join(".codex/config.toml")).unwrap_or_default()
}

fn text(o: &Output) -> String {
    format!(
        "{}{}",
        String::from_utf8_lossy(&o.stdout),
        String::from_utf8_lossy(&o.stderr)
    )
}

#[test]
fn connect_refuses_plainly_without_loop() {
    // Catches: writing hooks that call a Loop helper that isn't there.
    let b = Box::new("no-loop");
    let out = b.run(&["loop", "connect"]);
    assert!(!out.status.success());
    assert!(
        text(&out).contains("impeccable@latest loop install"),
        "{}",
        text(&out)
    );
    assert!(
        !b.home().join(".claude/settings.json").exists(),
        "nothing written"
    );
}

#[test]
fn the_binary_refuses_agent_configuration_under_the_real_home() {
    // Catches (4 Dec): a test whose agent configuration resolves under the person's own home.
    let mut b = Box::new("guard");
    b.env.insert("IMPECCABLE_TEST_REAL_HOME".into(), b.home().display().to_string());
    let out = b.run(&["loop", "connect", "--mcp-only"]);
    assert!(!out.status.success());
    assert!(text(&out).contains("test guard"), "{}", text(&out));
    assert!(!b.home().join(".claude.json").exists(), "nothing written");
}

#[test]
fn mcp_only_connects_the_server_without_loop_and_writes_nothing_of_loops() {
    // Catches: a person without the Loop app had no command that gave their agents the MCP server.
    let b = Box::new("mcp-only");
    let out = b.run(&["loop", "connect", "--mcp-only"]);
    assert!(out.status.success(), "{}", text(&out));
    assert_eq!(claude_entry(&b.home().join(".claude.json")), b.claude_server());
    assert!(b.codex_has_server(), "{}", codex_config(&b));
    // The launcher it names runs this engine.
    let launched = Command::new(b.launcher()).arg("--version").env_clear().envs(&b.env).output().unwrap();
    assert!(String::from_utf8_lossy(&launched.stdout).contains(env!("CARGO_PKG_VERSION")), "{}", text(&launched));
    assert!(!b.home().join(".claude/settings.json").exists(), "no hooks");
    assert!(!b.support().exists(), "no Loop records");
    // Again: the entry is already there, nothing is added twice.
    let again = b.run(&["loop", "connect", "--mcp-only", "--agent", "codex", "--json"]);
    assert!(again.status.success(), "{}", text(&again));
    let v: serde_json::Value = serde_json::from_slice(&again.stdout).unwrap();
    assert_eq!(v["ok"], true);
    assert_eq!(v["agents"][0]["agent"], "codex");
    assert_eq!(v["agents"][0]["added"], false);
    assert_eq!(codex_config(&b).matches("[mcp_servers.impeccable]").count(), 1);
    // It answers no question about taste.
    assert!(!b.run(&["loop", "connect", "--mcp-only", "--taste"]).status.success());
}

#[test]
fn connect_adds_the_mcp_server_and_hooks_and_disconnect_removes_exactly_them() {
    // Catches (Loop journey C2 and C3): no command connected a customer's agents to Needs you.
    let b = Box::new("roundtrip");
    b.install_loop();
    let personal = r#"{
  "hooks": {
    "Stop": [{"hooks": [{"type": "command", "command": "echo mine"}]}]
  },
  "theme": "dark"
}
"#;
    fs::write(b.home().join(".claude/settings.json"), personal).unwrap();
    let out = b.run(&["loop", "connect"]);
    assert!(out.status.success(), "{}", text(&out));
    let said = text(&out);
    // No agent signs in on its own: one CLI sign-in serves every agent's server.
    assert!(said.contains("Sign in: run `npx impeccable@latest login`.") && !said.contains("/mcp") && !said.contains("mcp login"), "{said}");

    // The MCP server: the local one, for both agents, in their own files.
    assert_eq!(claude_entry(&b.home().join(".claude.json")), b.claude_server());
    let config = codex_config(&b);
    assert!(b.codex_has_server(), "{config}");
    // Codex runs Loop's tools without asking first, so a question reaches the person.
    assert!(
        config.contains("default_tools_approval_mode = \"approve\""),
        "{config}"
    );
    // Codex gets the Loop line in its rule file; Claude Code is hook-only (never writes CLAUDE.md).
    let codex_rules = fs::read_to_string(b.home().join(".codex/AGENTS.md")).unwrap_or_default();
    assert!(codex_rules.contains(INSTRUCTION), ".codex/AGENTS.md: {codex_rules}");
    assert!(!codex_rules.contains("In Claude Code or Antigravity"), ".codex/AGENTS.md: {codex_rules}");
    assert!(
        !b.home().join(".claude/CLAUDE.md").exists(),
        "Claude Code must stay hook-only and never write CLAUDE.md"
    );

    // Claude's hooks call Loop's helper with the agreed arguments and options, plus our standalone
    // user-level SessionStart hook that delivers How we build and Loop lines.
    let settings: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(b.home().join(".claude/settings.json")).unwrap())
            .unwrap();
    let helper = b
        .home()
        .join("Applications/Impeccable Loop.app/Contents/MacOS/loop-hook");
    let quoted = format!("'{}'", helper.display());
    let command = |event: &str, i: usize| settings["hooks"][event][i]["hooks"][0].clone();
    assert_eq!(
        command("Stop", 0)["command"],
        "echo mine",
        "personal hook kept first"
    );
    let stop = command("Stop", 1);
    assert_eq!(stop["command"], format!("{quoted} claude lifecycle"));
    assert_eq!(
        (
            stop["async"].clone(),
            stop["asyncRewake"].clone(),
            stop["timeout"].clone()
        ),
        (true.into(), true.into(), 86400.into())
    );
    assert_eq!(
        command("PostToolUse", 0)["command"],
        format!("{quoted} claude register")
    );
    assert_eq!(
        settings["hooks"]["PreToolUse"][0]["matcher"],
        "AskUserQuestion"
    );
    assert_eq!(
        command("PreToolUse", 0)["command"],
        format!("{quoted} claude adoption")
    );
    for event in ["SessionStart", "StopFailure"] {
        assert_eq!(
            command(event, 0)["command"],
            format!("{quoted} claude lifecycle"),
            "{event}"
        );
    }
    assert_eq!(
        command("SessionStart", 1)["command"],
        format!("IMPECCABLE_HOOK_HARNESS=claude '{}' hook", b.launcher()),
        "standalone SessionStart hook wired for Claude Code"
    );

    // What the helper reads, private.
    let claude = b.support().join("claude-install.json");
    let record: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(&claude).unwrap()).unwrap();
    assert_eq!(record["enabled"], true);
    assert_eq!(record["harness"], "claude");
    assert_eq!(
        record["executable"],
        b.root.join("bin/claude").display().to_string()
    );
    assert_eq!(
        record["configDir"],
        b.home().join(".claude").display().to_string()
    );
    assert_eq!(
        fs::metadata(&claude).unwrap().permissions().mode() & 0o777,
        0o600
    );
    assert_eq!(
        fs::metadata(b.support()).unwrap().permissions().mode() & 0o777,
        0o700
    );
    let codex: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(b.support().join("codex-install.json")).unwrap())
            .unwrap();
    assert_eq!(
        (codex["enabled"].clone(), codex["harness"].clone()),
        (true.into(), "codex".into())
    );

    // Again: nothing doubles.
    let again = b.run(&["loop", "connect"]);
    assert!(again.status.success(), "{}", text(&again));
    let again: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(b.home().join(".claude/settings.json")).unwrap())
            .unwrap();
    assert_eq!(
        again["hooks"]["Stop"].as_array().unwrap().len(),
        2,
        "connect is idempotent"
    );

    // Disconnect: exactly what connect wrote goes, personal settings come back byte for byte.
    let out = b.run(&["loop", "disconnect"]);
    assert!(out.status.success(), "{}", text(&out));
    assert_eq!(
        fs::read_to_string(b.home().join(".claude/settings.json")).unwrap(),
        personal
    );
    // MCP servers are never removed by disconnect: the exact command is printed instead.
    assert_eq!(claude_entry(&b.home().join(".claude.json")), b.claude_server());
    assert!(codex_config(&b).contains("mcp_servers.impeccable"));
    // But the instruction blocks and the approval connect added are gone.
    assert!(!codex_config(&b).contains("default_tools_approval_mode"));
    for rules in [".claude/CLAUDE.md", ".codex/AGENTS.md"] {
        let text = fs::read_to_string(b.home().join(rules)).unwrap_or_default();
        assert!(!text.contains(INSTRUCTION), "{rules}: {text}");
    }
    let said = text(&out);
    assert!(
        said.contains("env -u CLAUDE_CONFIG_DIR claude mcp remove --scope user impeccable"),
        "{said}"
    );
    assert!(
        said.contains(&format!(
            "CODEX_HOME='{}' codex mcp remove impeccable",
            b.home().join(".codex").display()
        )),
        "{said}"
    );
    let record: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(&claude).unwrap()).unwrap();
    assert_eq!(
        (record["enabled"].clone(), record["uninstalled"].clone()),
        (false.into(), true.into())
    );
}

#[test]
fn an_agent_without_its_cli_is_skipped_not_failed() {
    let b = Box::new("claude-only");
    b.install_loop();
    fs::remove_file(b.root.join("bin/codex")).unwrap();
    let out = b.run(&["loop", "connect"]);
    assert!(out.status.success(), "{}", text(&out));
    assert!(text(&out).contains("Codex: not found"), "{}", text(&out));
    assert!(!claude_entry(&b.home().join(".claude.json")).is_null());
    assert!(!b.support().join("codex-install.json").exists());
}

#[test]
fn missing_named_agent_reports_only_that_agent_in_text_and_json() {
    // Catches: a missing requested agent claiming no agents exist when the other does.
    for (missing, other, label) in [
        ("claude", "codex", "Claude Code"),
        ("codex", "claude", "Codex"),
    ] {
        let b = Box::new(&format!("missing-named-{missing}"));
        b.install_loop();
        fs::remove_file(b.root.join("bin").join(missing)).unwrap();
        assert!(b.root.join("bin").join(other).is_file());

        let out = b.run(&["loop", "connect", "--agent", missing]);
        assert!(!out.status.success());
        assert!(out.stdout.is_empty(), "{}", text(&out));
        assert_eq!(
            String::from_utf8_lossy(&out.stderr),
            format!("{label}: not found.\n")
        );

        let out = b.run(&["loop", "connect", "--agent", missing, "--json"]);
        assert!(!out.status.success());
        assert!(out.stderr.is_empty(), "{}", text(&out));
        let v: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
        assert_eq!(
            v,
            serde_json::json!({
                "ok": false,
                "agents": [{ "agent": missing, "label": label, "result": "not_found" }],
            })
        );
        for harness in [missing, other] {
            assert!(!b.support().join(format!("{harness}-install.json")).exists());
        }
        assert!(!b.home().join(".claude/settings.json").exists());
        assert!(claude_entry(&b.home().join(".claude.json")).is_null());
        assert!(codex_config(&b).is_empty());
    }
}

#[test]
fn disconnect_undoes_the_account_connect_used_not_todays() {
    // Catches (adversarial review, #1389): disconnect from a shell without CLAUDE_CONFIG_DIR
    // missing the work account connect configured.
    let mut b = Box::new("accounts");
    b.install_loop();
    let work = b.root.join("work-claude");
    fs::create_dir_all(&work).unwrap();
    b.env
        .insert("CLAUDE_CONFIG_DIR".into(), work.display().to_string());
    assert!(b.run(&["loop", "connect"]).status.success());
    assert!(work.join("settings.json").exists());
    b.env.remove("CLAUDE_CONFIG_DIR");
    let out = b.run(&["loop", "disconnect"]);
    assert!(out.status.success(), "{}", text(&out));
    assert!(
        !work.join("settings.json").exists(),
        "the work account's hooks are gone"
    );
    let said = text(&out);
    assert!(
        said.contains(&format!(
            "CLAUDE_CONFIG_DIR='{}' claude mcp remove",
            work.display()
        )),
        "the removal command names the work account: {said}"
    );
}

#[test]
fn a_missing_cli_does_not_stop_disconnect() {
    // Disconnect runs no agent CLI at all: hooks go and Loop stops waking either way.
    let b = Box::new("missing-cli");
    b.install_loop();
    assert!(b.run(&["loop", "connect"]).status.success());
    fs::rename(b.root.join("bin/claude"), b.root.join("claude-moved")).unwrap();
    let out = b.run(&["loop", "disconnect"]);
    assert!(out.status.success(), "{}", text(&out));
    assert!(!b.home().join(".claude/settings.json").exists());
    let record: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(b.support().join("claude-install.json")).unwrap())
            .unwrap();
    assert_eq!(record["enabled"], false);
}

#[test]
fn a_symlinked_support_folder_is_refused_before_anything_is_written() {
    let b = Box::new("symlink");
    b.install_loop();
    let elsewhere = b.root.join("elsewhere");
    fs::create_dir_all(&elsewhere).unwrap();
    fs::create_dir_all(
        b.home()
            .join("Library/Application Support/Impeccable Reviews"),
    )
    .unwrap();
    std::os::unix::fs::symlink(&elsewhere, b.support()).unwrap();
    let out = b.run(&["loop", "connect"]);
    assert!(!out.status.success());
    assert!(
        text(&out).contains("isn't a plain folder"),
        "{}",
        text(&out)
    );
    assert!(
        !b.home().join(".claude/settings.json").exists(),
        "no agent changed"
    );
    assert_eq!(fs::read_dir(&elsewhere).unwrap().count(), 0);
}

#[test]
fn one_agent_failing_reports_the_other_and_rolls_itself_back() {
    let b = Box::new("partial");
    b.install_loop();
    // Codex already has a different server called impeccable: connect must not take it over.
    let theirs = "[mcp_servers.impeccable]\nurl = \"https://elsewhere.example/mcp\"\n";
    fs::write(b.home().join(".codex/config.toml"), theirs).unwrap();
    let out = b.run(&["loop", "connect"]);
    assert!(!out.status.success());
    let said = text(&out);
    assert!(said.contains("Claude Code: connected"), "{said}");
    assert!(
        said.contains(&format!(
            "Codex: not connected: {} already has an MCP server called impeccable that isn't Impeccable's (its settings differ); it was left alone. Remove or rename it, then connect again.",
            b.home().join(".codex/config.toml").display()
        )),
        "{said}"
    );
    assert!(
        !b.home().join(".codex/hooks.json").exists(),
        "nothing of Codex's was touched"
    );
    assert_eq!(codex_config(&b), theirs);
}

#[test]
fn the_cli_is_resolved_once_from_absolute_executable_entries() {
    let mut b = Box::new("resolve");
    b.install_loop();
    // A '.' entry and a non-executable claude earlier in PATH are both passed over.
    let decoy = b.root.join("decoy");
    fs::create_dir_all(&decoy).unwrap();
    fs::write(decoy.join("claude"), "not a program").unwrap();
    let path = format!(".:{}:{}", decoy.display(), b.env["PATH"]);
    b.env.insert("PATH".into(), path);
    assert!(b.run(&["loop", "connect"]).status.success());
    let record: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(b.support().join("claude-install.json")).unwrap())
            .unwrap();
    assert_eq!(
        record["executable"],
        b.root.join("bin/claude").display().to_string()
    );
}

#[test]
fn an_entry_the_person_already_had_is_kept_on_disconnect() {
    // connect leaves an exact entry alone, so disconnect removes only what it added.
    let b = Box::new("theirs-exact");
    b.install_loop();
    let mine = format!("[mcp_servers.impeccable]\ncommand = \"{}\"\nargs = [\"mcp\"]\n\n[mcp_servers.impeccable.env]\nIMPECCABLE_ACCOUNT_URL = \"{ACCOUNT}\"\n", b.launcher());
    fs::write(b.home().join(".codex/config.toml"), &mine).unwrap();
    assert!(b.run(&["loop", "connect"]).status.success());
    assert!(b.run(&["loop", "disconnect"]).status.success());
    assert_eq!(codex_config(&b), mine, "the person's own entry stays");
}

#[test]
fn an_earlier_web_entry_becomes_the_local_server_and_another_server_stays() {
    // Catches (REN-2507): an agent connected before keeping the web entry, which needs its own
    // sign-in, or a person's own server called impeccable being overwritten.
    let b = Box::new("replace-web");
    b.install_loop();
    fs::write(b.home().join(".codex/config.toml"), "[mcp_servers.impeccable]\nurl = \"https://api.impeccable.style/mcp\"\n").unwrap();
    fs::write(b.home().join(".claude.json"), r#"{"mcpServers":{"impeccable":{"type":"http","url":"https://api.impeccable-staging.style/mcp"}}}"#).unwrap();
    let out = b.run(&["loop", "connect"]);
    assert!(out.status.success(), "{}", text(&out));
    assert_eq!(claude_entry(&b.home().join(".claude.json")), b.claude_server());
    assert!(b.codex_has_server(), "{}", codex_config(&b));
    assert!(!codex_config(&b).contains("url ="), "{}", codex_config(&b));

    let theirs = Box::new("replace-theirs");
    theirs.install_loop();
    let own = r#"{"mcpServers":{"impeccable":{"command":"node","args":["my-server.js"]}}}"#;
    fs::write(theirs.home().join(".claude.json"), own).unwrap();
    let out = theirs.run(&["loop", "connect", "--agent", "claude"]);
    assert!(!out.status.success());
    assert!(text(&out).contains("isn't Impeccable's"), "{}", text(&out));
    assert_eq!(fs::read_to_string(theirs.home().join(".claude.json")).unwrap(), own);
}

#[test]
fn loops_staging_server_is_the_one_every_entry_names() {
    // Catches (REN-2507): connect run by hand pointing agents at production while Loop runs on
    // staging, so their cards never reach it.
    let b = Box::new("loop-staging");
    b.install_loop_version("0.2.2");
    let info = b.home().join("Applications/Impeccable Loop.app/Contents/Info.plist");
    let plist = fs::read_to_string(&info).unwrap().replace("</dict>", "<key>ImpeccableServer</key><string>https://api.impeccable-staging.style</string></dict>");
    fs::write(&info, plist).unwrap();
    let out = b.run(&["loop", "connect", "--agent", "claude", "--json"]);
    assert!(out.status.success(), "{}", text(&out));
    let staging = "https://api.impeccable-staging.style";
    assert_eq!(claude_entry(&b.home().join(".claude.json"))["env"]["IMPECCABLE_ACCOUNT_URL"], staging);
    let v: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(v["agents"][0]["signIn"], format!("run `IMPECCABLE_ACCOUNT_URL={staging} npx impeccable@latest login`."));
    // Status agrees: the entry is the one Loop's server needs.
    let status: serde_json::Value = serde_json::from_slice(&b.run(&["loop", "status", "--json"]).stdout).unwrap();
    assert_eq!(status["account"], staging);
    assert_eq!(status["agents"][0]["mcp"], "registered");
}

#[test]
fn hand_written_loop_hooks_are_replaced_not_doubled() {
    // Catches (REN-2507): connect adding its hooks beside the same hooks written by hand, so
    // every one ran twice.
    let b = Box::new("legacy-hooks");
    b.install_loop();
    let helper = b.home().join("Applications/Impeccable Loop.app/Contents/MacOS/loop-hook");
    let plain = |kind: &str| format!("'{}' 'claude' '{kind}'", helper.display());
    let settings = serde_json::json!({"hooks": {
        "PostToolUse": [{"hooks": [{"type": "command", "command": plain("register")}]}],
        "Stop": [
            {"hooks": [{"type": "command", "command": plain("lifecycle")}]},
            {"hooks": [{"type": "command", "command": "node /x/scripts/needs-you-hook.mjs claude /x/state lifecycle"}]},
            {"hooks": [{"type": "command", "command": "echo mine"}]}
        ]
    }});
    fs::write(b.home().join(".claude/settings.json"), serde_json::to_string_pretty(&settings).unwrap()).unwrap();
    let out = b.run(&["loop", "connect", "--agent", "claude"]);
    assert!(out.status.success(), "{}", text(&out));
    let after = fs::read_to_string(b.home().join(".claude/settings.json")).unwrap();
    assert!(!after.contains(&plain("register")) && !after.contains("needs-you-hook.mjs"), "{after}");
    assert!(after.contains("echo mine"), "{after}");
    let v: serde_json::Value = serde_json::from_str(&after).unwrap();
    let commands = |event: &str| v["hooks"][event].as_array().unwrap().iter().flat_map(|e| e["hooks"].as_array().unwrap().clone()).filter_map(|h| h["command"].as_str().map(String::from)).collect::<Vec<_>>();
    assert_eq!(commands("PostToolUse").iter().filter(|c| c.contains("loop-hook")).count(), 1);
    assert_eq!(commands("Stop").iter().filter(|c| c.contains("loop-hook")).count(), 1);
}

#[test]
fn disconnect_never_touches_another_accounts_server() {
    // Catches (adversarial review, #1389, high): disconnect with CLAUDE_CONFIG_DIR pointing
    // at another account removing that account's server.
    let mut b = Box::new("other-account");
    b.install_loop();
    assert!(b.run(&["loop", "connect"]).status.success());
    let work = b.root.join("work-claude");
    fs::create_dir_all(&work).unwrap();
    let theirs =
        r#"{"mcpServers":{"impeccable":{"type":"http","url":"https://elsewhere.example/mcp"}}}"#;
    fs::write(work.join(".claude.json"), theirs).unwrap();
    b.env
        .insert("CLAUDE_CONFIG_DIR".into(), work.display().to_string());
    assert!(b.run(&["loop", "disconnect"]).status.success());
    assert_eq!(
        fs::read_to_string(work.join(".claude.json")).unwrap(),
        theirs
    );
}

fn journals(b: &Box) -> Vec<PathBuf> {
    let mut found: Vec<PathBuf> = fs::read_dir(b.home().join(".impeccable/agents"))
        .unwrap()
        .flatten()
        .map(|e| e.path())
        .filter(|p| {
            let n = p.file_name().unwrap().to_string_lossy().into_owned();
            n.ends_with(".json") && !n.ends_with(".pending.json")
        })
        .collect();
    found.sort();
    found
}

fn claude_journal(b: &Box) -> PathBuf {
    journals(b)
        .into_iter()
        .find(|p| {
            p.file_name()
                .unwrap()
                .to_string_lossy()
                .starts_with("impeccable-loop-claude-")
        })
        .expect("a Claude journal")
}

fn codex_journal(b: &Box) -> PathBuf {
    journals(b)
        .into_iter()
        .find(|p| {
            p.file_name()
                .unwrap()
                .to_string_lossy()
                .starts_with("impeccable-loop-codex-")
        })
        .expect("a Codex journal")
}

#[test]
fn an_unreadable_journal_fails_disconnect_instead_of_reporting_nothing() {
    // Catches (#1389 review): a journal that couldn't be read was skipped, and disconnect
    // said "Nothing to disconnect" while that installation's hooks stayed.
    let b = Box::new("unreadable");
    b.install_loop();
    assert!(b.run(&["loop", "connect"]).status.success());
    let journal = claude_journal(&b);
    fs::write(&journal, "{ not json").unwrap();
    let out = b.run(&["loop", "disconnect"]);
    let said = text(&out);
    assert!(!out.status.success(), "{said}");
    assert!(said.contains(&journal.display().to_string()), "{said}");
    assert!(!said.contains("Nothing to disconnect"), "{said}");
}

#[test]
fn another_owners_pending_transaction_does_not_fail_disconnect() {
    // Catches (#1389 review): every *.pending.json counted, so another tool's half-done
    // apply failed Loop's disconnect with advice that didn't help.
    let b = Box::new("foreign-pending");
    b.install_loop();
    assert!(b.run(&["loop", "connect"]).status.success());
    let journal: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(claude_journal(&b)).unwrap()).unwrap();
    let mut spec = journal["spec"].clone();
    spec["owner"] = "another-tool".into();
    let tx = serde_json::json!({
        "version": 2,
        "journal_path": b.home().join(".impeccable/agents/other.json"),
        "prior_journal": null,
        "desired_spec": spec,
        "prior_spec": null,
        "targets": [],
    });
    let pending = b.home().join(".impeccable/agents/other.pending.json");
    fs::write(&pending, tx.to_string()).unwrap();
    let out = b.run(&["loop", "disconnect"]);
    assert!(out.status.success(), "{}", text(&out));
    assert!(
        pending.exists(),
        "another owner's transaction is left alone"
    );
}

#[test]
fn disconnect_rolls_back_a_connect_that_stopped_part_way() {
    // Catches (#1389 review): a connect that stopped after writing hooks left a pending
    // transaction; disconnect only printed advice and the hooks stayed.
    let b = Box::new("own-pending");
    b.install_loop();
    let settings = b.home().join(".claude/settings.json");
    let before = "{\"theme\": \"dark\"}\n";
    fs::write(&settings, before).unwrap();
    assert!(b.run(&["loop", "connect"]).status.success());
    let journal_path = claude_journal(&b);
    let journal: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(&journal_path).unwrap()).unwrap();
    let after = fs::read(&settings).unwrap();
    assert_ne!(after, before.as_bytes());
    // As if the apply had written the hooks and its journal, then stopped.
    let tx = serde_json::json!({
        "version": 2,
        "journal_path": journal_path,
        "prior_journal": null,
        "desired_spec": journal["spec"],
        "prior_spec": null,
        "targets": [{"path": settings, "before": before.as_bytes(), "after": after}],
    });
    let stem = journal_path
        .file_stem()
        .unwrap()
        .to_string_lossy()
        .into_owned();
    let pending = journal_path.with_file_name(format!("{stem}.pending.json"));
    fs::write(&pending, tx.to_string()).unwrap();
    let out = b.run(&["loop", "disconnect"]);
    assert!(out.status.success(), "{}", text(&out));
    assert!(!pending.exists());
    assert_eq!(fs::read_to_string(&settings).unwrap(), before);
    // Its journal is gone with the rollback; the MCP server it added and Loop's record
    // are still handled (#1389 review).
    let said = text(&out);
    assert!(
        said.contains("Claude Code: an earlier connect that stopped part way was rolled back")
            && said.contains("claude mcp remove"),
        "{said}"
    );
    let record: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(b.support().join("claude-install.json")).unwrap())
            .unwrap();
    assert_eq!(record["enabled"], false, "{record}");
}

#[test]
fn a_status_it_cannot_read_stops_connect_before_anything_changes() {
    // Catches (#1389 review): a status error read as "not installed", so a later failure
    // could undo hooks that were working.
    let b = Box::new("status-error");
    b.install_loop();
    assert!(b.run(&["loop", "connect"]).status.success());
    let settings = b.home().join(".claude/settings.json");
    let installed = fs::read(&settings).unwrap();
    fs::write(claude_journal(&b), "{ not json").unwrap();
    let out = b.run(&["loop", "connect"]);
    let said = text(&out);
    assert!(!out.status.success(), "{said}");
    assert!(said.contains("couldn't read its hooks"), "{said}");
    assert_eq!(fs::read(&settings).unwrap(), installed);
}

#[test]
fn connect_says_when_the_hooks_point_at_a_loop_that_moved() {
    // Catches (t6): Loop moved to /Applications leaves hooks calling a missing helper,
    // which exits quietly; connect said only "isn't installed".
    let b = Box::new("loop-moved");
    b.install_loop();
    assert!(b.run(&["loop", "connect"]).status.success());
    fs::remove_dir_all(b.home().join("Applications/Impeccable Loop.app")).unwrap();
    let out = b.run(&["loop", "connect"]);
    let said = text(&out);
    assert!(!out.status.success(), "{said}");
    assert!(
        said.contains("Loop's hooks point at a Loop that isn't there")
            && said.contains("Impeccable Loop.app/Contents/MacOS/loop-hook")
            && said.contains("~/Applications"),
        "{said}"
    );
}

#[test]
fn a_relative_config_folder_connects_that_account_not_the_default() {
    // Catches (#1372 review): a relative CLAUDE_CONFIG_DIR or CODEX_HOME was ignored, so
    // connect wrote the default account and said it had connected the one asked for.
    let mut b = Box::new("relative-config");
    b.install_loop();
    let work = b.root.join("work");
    fs::create_dir_all(work.join("claude-work")).unwrap();
    fs::create_dir_all(work.join("codex-work")).unwrap();
    b.env
        .insert("CLAUDE_CONFIG_DIR".into(), "claude-work".into());
    b.env.insert("CODEX_HOME".into(), "./codex-work".into());
    let out = Command::new(env!("CARGO_BIN_EXE_impeccable"))
        .args(["loop", "connect"])
        .current_dir(&work)
        .env_clear()
        .envs(&b.env)
        .stdin(Stdio::null())
        .output()
        .unwrap();
    assert!(out.status.success(), "{}", text(&out));
    assert_eq!(claude_entry(&work.join("claude-work/.claude.json")), b.claude_server());
    assert!(work.join("claude-work/settings.json").exists());
    assert_eq!(
        claude_entry(&b.home().join(".claude.json")),
        serde_json::Value::Null
    );
    assert!(!b.home().join(".claude/settings.json").exists());
    assert!(fs::read_to_string(work.join("codex-work/config.toml"))
        .unwrap_or_default()
        .contains(&b.launcher()));
    assert!(!codex_config(&b).contains("mcp_servers"));
}

#[test]
fn sessions_learn_loop_will_wake_them_only_from_a_loop_that_can_say_so() {
    // Catches: agents polling for answers because nothing told them Loop wakes them, and,
    // the other way, a context hook pointed at Loop 0.1.0, whose helper lacks it.
    // Codex needs 0.1.4 to be connected at all (its Stop hold); below that only Claude Code gets the hook.
    for (version, wanted) in [("0.1.0", false), ("0.1.1", true), ("0.1.2", true), ("0.1.4", true)] {
        let b = Box::new(&format!("context-{version}"));
        b.install_loop_version(version);
        let out = b.run(&["loop", "connect"]);
        assert!(out.status.success(), "{}", text(&out));
        let settings: serde_json::Value = serde_json::from_str(
            &fs::read_to_string(b.home().join(".claude/settings.json")).unwrap(),
        )
        .unwrap();
        let starts: Vec<String> = settings["hooks"]["SessionStart"]
            .as_array()
            .unwrap()
            .iter()
            .map(|h| h["hooks"][0]["command"].as_str().unwrap().to_string())
            .collect();
        let has = starts.iter().any(|c| c.ends_with(" claude context"));
        assert_eq!(has, wanted, "{version}: {starts:?}");
        let codex = fs::read_to_string(b.home().join(".codex/hooks.json")).unwrap_or_default();
        assert_eq!(
            codex.contains(" codex context"),
            wanted && version == "0.1.4",
            "{version}: {codex}"
        );
        // Disconnect takes it away again.
        assert!(b.run(&["loop", "disconnect"]).status.success());
        let after = fs::read_to_string(b.home().join(".claude/settings.json")).unwrap_or_default();
        assert!(!after.contains(" claude context"), "{after}");
    }
}

#[test]
fn prompts_reach_loop_for_pair_only_from_a_loop_that_reads_them() {
    // Catches (REN-2485): Pair needs to know when the person last prompted each session; the
    // prompt-submit hook goes in for Claude Code, Codex and Cursor only with a Loop whose helper reads it,
    // and disconnect takes it out again. Cursor's needs the Loop that wakes it too (0.2.6, REN-2916): full or nothing.
    for (version, wanted) in [("0.2.2", false), ("0.2.6", true)] {
        let b = cursor_box(&format!("presence-{version}"));
        b.install_loop_version(version);
        fs::create_dir_all(b.home().join(".cursor")).unwrap();
        let out = b.run(&["loop", "connect"]);
        assert!(out.status.success(), "{}", text(&out));
        let read = |file: &str| fs::read_to_string(b.home().join(file)).unwrap_or_default();
        for (file, event, command) in [
            (".claude/settings.json", "UserPromptSubmit", " claude presence"),
            (".codex/hooks.json", "UserPromptSubmit", " codex presence"),
            (".cursor/hooks.json", "beforeSubmitPrompt", "cursor presence"),
        ] {
            let contents = read(file);
            assert_eq!(contents.contains(command), wanted, "{version} {file}: {contents}");
            assert_eq!(contents.contains(event), wanted, "{version} {file}: {contents}");
            assert_eq!(contents.contains(&format!("|| exec '{}' {}", b.home().join("Applications/Impeccable Loop.app/Contents/MacOS/loop-hook").display(), command.trim())), wanted, "{version} {file}: guarded");
        }
        assert!(b.run(&["loop", "disconnect"]).status.success());
        for file in [".claude/settings.json", ".codex/hooks.json", ".cursor/hooks.json"] {
            let after = read(file);
            assert!(!after.contains(" presence"), "{file}: {after}");
        }
    }
}

#[test]
fn codex_waits_for_an_answer_at_the_end_of_a_turn_only_with_a_loop_that_can_hold() {
    // Catches (REN-2057): Codex has no background wake, so a blocking Stop hook holds the
    // turn for Loop's answer; wired for an older helper, it would stall every turn's end.
    for (version, wanted) in [("0.1.3", false), ("0.1.4", true)] {
        let b = Box::new(&format!("stop-hold-{version}"));
        b.install_loop_version(version);
        let out = b.run(&["loop", "connect"]);
        assert!(out.status.success(), "{}", text(&out));
        // Below 0.1.4 Codex gets nothing at all (no hook file): Loop can't wake it there.
        let codex: serde_json::Value = serde_json::from_str(
            &fs::read_to_string(b.home().join(".codex/hooks.json")).unwrap_or_else(|_| "{}".into()),
        )
        .unwrap();
        let stop = codex["hooks"]["Stop"].as_array().cloned().unwrap_or_default();
        let held: Vec<&serde_json::Value> = stop
            .iter()
            .map(|g| &g["hooks"][0])
            .filter(|h| h["command"].as_str().is_some_and(|c| c.ends_with(" codex lifecycle")))
            .collect();
        assert_eq!(held.len(), usize::from(wanted), "{version}: {codex}");
        if let Some(h) = held.first() {
            assert_eq!(h["timeout"], 3600, "{h}");
            assert!(h.get("async").is_none(), "it must block: {h}");
        }
        // Claude keeps its own background Stop wake, untouched.
        let claude: serde_json::Value =
            serde_json::from_str(&fs::read_to_string(b.home().join(".claude/settings.json")).unwrap()).unwrap();
        let stops: Vec<&serde_json::Value> = claude["hooks"]["Stop"]
            .as_array()
            .map(|a| a.iter().map(|g| &g["hooks"][0]).collect())
            .unwrap_or_default();
        assert_eq!(stops.len(), 1, "{claude}");
        assert_eq!((&stops[0]["async"], &stops[0]["asyncRewake"], &stops[0]["timeout"]), (&serde_json::json!(true), &serde_json::json!(true), &serde_json::json!(86400)), "{claude}");
    }
}

/// Every Loop hook command connect wrote, Claude's and Codex's.
fn loop_commands(b: &Box) -> Vec<String> {
    [".claude/settings.json", ".codex/hooks.json"]
        .iter()
        .flat_map(|f| {
            // An agent a too-old Loop can't wake gets nothing written, so it may have no hook file.
            let v: serde_json::Value =
                serde_json::from_str(&fs::read_to_string(b.home().join(f)).unwrap_or_else(|_| "{\"hooks\":{}}".into())).unwrap();
            v["hooks"]
                .as_object()
                .unwrap()
                .values()
                .flat_map(|groups| groups.as_array().unwrap().clone())
                .filter_map(|g| g["hooks"][0]["command"].as_str().map(str::to_owned))
                .filter(|c| c.contains("loop-hook"))
                .collect::<Vec<_>>()
        })
        .collect()
}

fn quarantine(path: &Path, flags: &str) {
    assert!(Command::new("/usr/bin/xattr")
        .args(["-w", "com.apple.quarantine", &format!("{flags};00000000;;")])
        .arg(path)
        .status()
        .unwrap()
        .success());
}

#[test]
fn hooks_never_run_a_loop_macos_blocks_and_status_says_so() {
    // Catches (REN-1865): hooks running a quarantined Loop helper, so macOS showed its
    // "damaged" dialog at every session start and tool call; the other way, hooks going
    // quiet for a Loop the person approved (the flag stays, with 0x40 set); and status
    // not saying Loop is blocked.
    let b = Box::new("blocked");
    b.install_loop_version("0.1.4");
    let helper = b
        .home()
        .join("Applications/Impeccable Loop.app/Contents/MacOS/loop-hook");
    script(&helper, "#!/bin/sh\ntouch \"$0.ran\"\n");
    let ran = helper.with_extension("ran");
    assert!(b.run(&["loop", "connect"]).status.success());
    let commands = loop_commands(&b);
    assert!(
        commands.iter().any(|c| c.contains("' claude "))
            && commands.iter().any(|c| c.contains("' codex ")),
        "{commands:?}"
    );
    for (flags, runs) in [(None, true), (Some("0081"), false), (Some("00c1"), true)] {
        if let Some(flags) = flags {
            quarantine(&helper, flags);
        }
        for command in &commands {
            let _ = fs::remove_file(&ran);
            let out = Command::new("/bin/sh")
                .args(["-c", command])
                .stdin(Stdio::null())
                .output()
                .unwrap();
            assert!(out.status.success(), "{flags:?} {command}: {}", text(&out));
            assert_eq!(text(&out), "", "{flags:?} {command}");
            assert_eq!(ran.exists(), runs, "{flags:?} {command}");
        }
        let out = b.run(&["loop", "status", "--json"]);
        let v: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
        assert_eq!(v["loop"]["blocked"], !runs, "{flags:?} {v}");
    }
}

#[test]
fn connect_over_an_older_loops_hooks_replaces_them() {
    // Catches (REN-1865): a reconnect after Loop learned the guarded hooks adding them
    // beside the old unguarded ones (the dialog stays) or leaving either behind on disconnect.
    let b = Box::new("guard-upgrade");
    b.install_loop_version("0.1.2");
    assert!(b.run(&["loop", "connect"]).status.success());
    let old = loop_commands(&b);
    assert!(old.iter().all(|c| c.starts_with('\'')), "{old:?}");
    b.install_loop_version("0.1.3");
    assert!(b.run(&["loop", "connect"]).status.success());
    let new = loop_commands(&b);
    assert_eq!(new.len(), old.len(), "{new:?}");
    assert!(
        new.iter().all(|c| c.starts_with("/usr/bin/xattr ")),
        "{new:?}"
    );
    let out = b.run(&["loop", "status", "--json"]);
    let v: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    assert!(
        v["agents"]
            .as_array()
            .unwrap()
            .iter()
            // Codex needs 0.1.4, so on 0.1.3 it's waiting on an update, with nothing written.
            .all(|a| a["detected"] != true || !a["update"].is_null() || a["hooks"] == true),
        "{v}"
    );
    assert!(b.run(&["loop", "disconnect"]).status.success());
    for f in [".claude/settings.json", ".codex/hooks.json"] {
        let after = fs::read_to_string(b.home().join(f)).unwrap_or_default();
        assert!(!after.contains("loop-hook"), "{f}: {after}");
    }
}

#[test]
fn status_answers_on_an_account_connect_refuses() {
    // Catches: status failing outright on a local or unknown account service, which also
    // silenced login's Loop offer there.
    let mut b = Box::new("status-other-account");
    b.install_loop();
    b.env.insert("IMPECCABLE_ACCOUNT_URL".into(), "http://127.0.0.1:9/".into());
    let out = b.run(&["loop", "status", "--json"]);
    assert!(out.status.success(), "{}", text(&out));
    let v: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(v["loop"]["installed"], true, "{v}");
    assert_eq!(v["agents"][0]["mcp"], "absent", "{v}");
    let out = b.run(&["loop", "connect", "--mcp-only", "--json"]);
    assert!(!out.status.success(), "connect still refuses: {}", text(&out));
}

#[test]
fn status_and_json_connect_tell_loop_what_each_agent_needs() {
    // Catches: Loop's Settings and first-run panel having no way to see or drive connect.
    let b = Box::new("status-json");
    b.install_loop_version("0.1.1");
    let status = |b: &Box| -> serde_json::Value {
        let out = b.run(&["loop", "status", "--json"]);
        assert!(out.status.success(), "{}", text(&out));
        serde_json::from_slice(&out.stdout).unwrap()
    };
    let before = status(&b);
    assert_eq!(before["loop"]["installed"], true);
    assert_eq!(before["loop"]["version"], "0.1.1");
    for a in before["agents"].as_array().unwrap() {
        if a["agent"] == "cursor" || a["agent"] == "copilot" || a["agent"] == "opencode" || a["agent"] == "antigravity" {
            assert_eq!(
                a["detected"], false,
                "the fixture installs only Claude and Codex"
            );
            continue;
        }
        assert_eq!(
            (
                a["detected"].clone(),
                a["mcp"].clone(),
                a["hooks"].clone(),
                a["instruction"].clone()
            ),
            (true.into(), "absent".into(), false.into(), false.into()),
            "{a}"
        );
    }
    // One agent, non-interactive, one JSON object on stdout.
    let out = b.run(&["loop", "connect", "--agent", "claude", "--json"]);
    assert!(out.status.success(), "{}", text(&out));
    let v: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(v["ok"], true);
    let agents = v["agents"].as_array().unwrap();
    assert_eq!(agents.len(), 1);
    assert_eq!(
        (agents[0]["agent"].clone(), agents[0]["result"].clone()),
        ("claude".into(), "connected".into())
    );
    let after = status(&b);
    let row = |h: &str| {
        after["agents"]
            .as_array()
            .unwrap()
            .iter()
            .find(|a| a["agent"] == h)
            .unwrap()
            .clone()
    };
    assert_eq!(
        (
            row("claude")["mcp"].clone(),
            row("claude")["hooks"].clone(),
            row("claude")["instruction"].clone(),
            row("claude")["connected"].clone()
        ),
        ("registered".into(), true.into(), true.into(), true.into())
    );
    assert_eq!(
        row("codex")["mcp"],
        "absent",
        "only the agent asked for was connected"
    );
    assert_eq!(row("codex")["hooksRequired"], true, "older Loop still requires Codex base hooks");
    // An unknown agent is a JSON failure, never a prompt.
    let out = b.run(&["loop", "connect", "--agent", "unknown-agent", "--json"]);
    assert!(!out.status.success());
    let v: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(v["ok"], false);
    assert!(
        v["error"].as_str().unwrap().contains("Unknown agent"),
        "{v}"
    );
}

#[test]
fn connect_flags_only_go_with_install() {
    let b = Box::new("install-flags");
    for args in [
        vec!["loop", "update", "--connect"],
        vec!["loop", "install", "--connect", "--no-connect"],
    ] {
        let out = b.run(&args);
        assert!(!out.status.success(), "{args:?}");
        assert!(
            text(&out).contains("--connect and --no-connect go with loop install, one at a time."),
            "{}",
            text(&out)
        );
    }
}

#[test]
fn status_tells_the_truth_after_things_change_by_hand() {
    // Catches: status saying connected when a hook or the instruction block was removed,
    // when another config folder is selected, or writing into a home that has nothing.
    let b = Box::new("status-truth");
    b.install_loop_version("0.1.1");
    let status = |b: &Box, extra: &[(&str, String)]| -> serde_json::Value {
        let mut c = Command::new(env!("CARGO_BIN_EXE_impeccable"));
        c.args(["loop", "status", "--json"])
            .env_clear()
            .envs(&b.env)
            .stdin(Stdio::null());
        for (k, v) in extra {
            c.env(k, v);
        }
        serde_json::from_slice(&c.output().unwrap().stdout).unwrap()
    };
    let claude = |v: &serde_json::Value| {
        v["agents"]
            .as_array()
            .unwrap()
            .iter()
            .find(|a| a["agent"] == "claude")
            .unwrap()
            .clone()
    };
    // Nothing installed: status answers without creating the engine's folder.
    status(&b, &[]);
    assert!(
        !b.home().join(".impeccable/agents").exists(),
        "status must not write"
    );
    assert!(b.run(&["loop", "connect"]).status.success());
    assert_eq!(claude(&status(&b, &[]))["hooks"], true);
    // Another Claude config folder is not connected just because the default one is.
    let other = b.root.join("other-claude");
    fs::create_dir_all(&other).unwrap();
    let elsewhere = claude(&status(
        &b,
        &[("CLAUDE_CONFIG_DIR", other.display().to_string())],
    ));
    assert_eq!(
        (elsewhere["connected"].clone(), elsewhere["hooks"].clone()),
        (false.into(), false.into())
    );
    // Claude Code is hook-only: CLAUDE.md stays absent, and removing our standalone SessionStart
    // hook (while leaving Loop's hooks intact) makes plain status report instruction missing.
    assert!(!b.home().join(".claude/CLAUDE.md").exists());
    let settings_path = b.home().join(".claude/settings.json");
    let mut settings: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(&settings_path).unwrap()).unwrap();
    settings["hooks"]["SessionStart"]
        .as_array_mut()
        .unwrap()
        .retain(|e| {
            !e["hooks"]
                .as_array()
                .is_some_and(|h| h.iter().any(|x| x["command"].as_str().is_some_and(|c| c.starts_with("IMPECCABLE_HOOK_HARNESS=claude"))))
        });
    fs::write(&settings_path, serde_json::to_string_pretty(&settings).unwrap()).unwrap();
    let plain = text(&b.run(&["loop", "status"]));
    assert!(
        plain.contains("Claude Code: not connected")
            && plain.contains("instruction missing (SessionStart hook)"),
        "{plain}"
    );
    // The hooks removed by hand: the journal alone no longer counts.
    fs::write(&settings_path, "{}").unwrap();
    assert_eq!(claude(&status(&b, &[]))["hooks"], false);
}

#[test]
fn json_stays_one_object_when_codex_talks_and_one_agent_keeps_its_next_steps() {
    // Catches: `codex mcp add` printing into the JSON Loop reads, or into connect's own lines on
    // stderr (Paul's walk, REN-3139), and `--agent` in text mode dropping the sign-in and follow-up lines.
    let b = Box::new("json-clean");
    b.install_loop_version("0.1.4");
    script(
        &b.root.join("bin/codex"),
        r#"#!/bin/sh
f="${CODEX_HOME:-$HOME/.codex}/config.toml"
case "$2" in
add) echo "Added global MCP server 'impeccable'."; printf '\n[mcp_servers.%s]\ncommand = "%s"\nargs = ["mcp"]\n\n[mcp_servers.%s.env]\n%s\n' "$3" "$7" "$3" "$(echo "$5" | sed 's/=/ = "/; s/$/"/')" >> "$f";;
esac
exit 0
"#,
    );
    let out = b.run(&["loop", "connect", "--agent", "codex", "--json"]);
    let v: serde_json::Value = serde_json::from_slice(&out.stdout)
        .unwrap_or_else(|e| panic!("{e}: {}", String::from_utf8_lossy(&out.stdout)));
    assert_eq!(v["ok"], true, "{v}");
    assert!(!String::from_utf8_lossy(&out.stderr).contains("Added global MCP server"));
    let said = text(&b.run(&["loop", "connect", "--agent", "claude"]));
    assert!(
        said.contains("Claude Code: connected.")
            && said.contains("Sign in: run `npx impeccable@latest login`."),
        "{said}"
    );
    assert!(!said.contains("Codex"), "{said}");
}

#[test]
fn codex_gets_the_loop_line_in_the_override_file_it_reads() {
    // Catches: Codex reads AGENTS.override.md instead of AGENTS.md, so a line written to
    // AGENTS.md never reached it while connect and status both said all was well.
    let b = Box::new("codex-override");
    b.install_loop_version("0.1.4");
    fs::create_dir_all(b.home().join(".codex")).unwrap();
    let over = b.home().join(".codex/AGENTS.override.md");
    fs::write(&over, "Local rules.\n").unwrap();
    let out = b.run(&["loop", "connect"]);
    assert!(out.status.success(), "{}", text(&out));
    let t = read(&over);
    assert!(t.starts_with("Local rules.\n"), "{t}");
    assert!(t.contains(&format!("{START}\n{INSTRUCTION}\n")), "{t}");
    assert!(!t.contains("In Claude Code or Antigravity"), "{t}");
    assert!(!read(&b.home().join(".codex/AGENTS.md")).contains(INSTRUCTION));
    let status = b.run(&["loop", "status"]);
    assert!(text(&status).contains("Codex: connected."), "{}", text(&status));
    assert!(b.run(&["loop", "disconnect"]).status.success());
    assert_eq!(read(&over), "Local rules.\n");
    // An override that appears after the connect: the line in AGENTS.md still goes.
    fs::remove_file(&over).unwrap();
    assert!(b.run(&["loop", "connect"]).status.success());
    assert!(read(&b.home().join(".codex/AGENTS.md")).contains(INSTRUCTION));
    fs::write(&over, "Local rules.\n").unwrap();
    assert!(b.run(&["loop", "disconnect"]).status.success());
    assert!(!read(&b.home().join(".codex/AGENTS.md")).contains(INSTRUCTION), "{}", read(&b.home().join(".codex/AGENTS.md")));
}

#[test]
fn a_loop_instruction_an_older_cli_wrote_moves_into_the_one_block() {
    // Catches (REN-2056): a machine connected by an older CLI keeping its engine-managed
    // Loop block beside the new one (the line twice), or losing the line on reconnect; and
    // Claude Code leaving an older engine-managed Loop block behind in CLAUDE.md after moving
    // to its SessionStart hook.
    let b = Box::new("old-loop-block");
    b.install_loop();
    let codex_md = b.home().join(".codex/AGENTS.md");
    fs::create_dir_all(codex_md.parent().unwrap()).unwrap();
    fs::write(&codex_md, "# mine\n").unwrap();
    // What an older CLI left in Codex: Loop's installation carrying its own instruction block.
    assert!(b.run(&["loop", "connect", "--agent", "codex"]).status.success());
    let mut old: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(codex_journal(&b)).unwrap()).unwrap();
    assert!(b.run(&["loop", "disconnect"]).status.success());
    assert_eq!(read(&codex_md), "# mine\n");
    old["spec"]["instruction"] = serde_json::json!(INSTRUCTION);
    let spec = b.root.join("old-spec.json");
    fs::write(&spec, old["spec"].to_string()).unwrap();
    let out = b.run(&["agents", "apply", "--spec", spec.to_str().unwrap()]);
    assert!(out.status.success(), "{}", text(&out));
    assert!(read(&codex_md).contains("<!-- impeccable:impeccable-loop start -->"), "{}", read(&codex_md));
    // Until the reconnect, that installation still counts as connected.
    let status = b.run(&["loop", "status", "--json"]);
    let v: serde_json::Value = serde_json::from_slice(&status.stdout).unwrap();
    let row = v["agents"].as_array().unwrap().iter().find(|a| a["agent"] == "codex").unwrap().clone();
    assert_eq!(row["instruction"], true, "{v}");
    // A rule file whose markers are broken refuses the reconnect before anything changes,
    // so the working instruction stays.
    let working = read(&codex_md);
    fs::write(&codex_md, format!("{working}{START}\n")).unwrap();
    let out = b.run(&["loop", "connect", "--agent", "codex"]);
    assert!(!out.status.success(), "{}", text(&out));
    assert!(read(&codex_md).contains("<!-- impeccable:impeccable-loop start -->"), "{}", read(&codex_md));
    fs::write(&codex_md, &working).unwrap();

    let out = b.run(&["loop", "connect", "--agent", "codex"]);
    assert!(out.status.success(), "{}", text(&out));
    let t = read(&codex_md);
    assert_eq!(t.matches(INSTRUCTION).count(), 1, "{t}");
    assert!(!t.contains("impeccable:impeccable-loop"), "{t}");
    assert_eq!(t, format!("# mine\n\n{START}\n{INSTRUCTION}\n{END}\n"));
    assert!(b.run(&["loop", "disconnect"]).status.success());
    assert_eq!(read(&codex_md), "# mine\n");

    // Claude Code: an older engine-managed block in CLAUDE.md is removed on reconnect once the
    // user-level SessionStart hook is wired, leaving only the person's own notes.
    let claude_md = b.home().join(".claude/CLAUDE.md");
    fs::write(&claude_md, "# mine\n").unwrap();
    assert!(b.run(&["loop", "connect", "--agent", "claude"]).status.success());
    let mut old_claude: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(claude_journal(&b)).unwrap()).unwrap();
    assert!(b.run(&["loop", "disconnect"]).status.success());
    old_claude["spec"]["instruction"] = serde_json::json!(INSTRUCTION);
    let claude_spec = b.root.join("old-claude-spec.json");
    fs::write(&claude_spec, old_claude["spec"].to_string()).unwrap();
    assert!(b.run(&["agents", "apply", "--spec", claude_spec.to_str().unwrap()]).status.success());
    assert!(read(&claude_md).contains("<!-- impeccable:impeccable-loop start -->"), "{}", read(&claude_md));
    assert!(b.run(&["loop", "connect", "--agent", "claude"]).status.success());
    assert_eq!(read(&claude_md), "# mine\n");
    assert!(read(&b.home().join(".claude/settings.json")).contains("IMPECCABLE_HOOK_HARNESS=claude"));
}

#[test]
fn login_help_never_offers_to_connect_loop() {
    // Catches: `login --help` exits 0 like a sign-in, so the Loop offer ran after help and
    // could change an agent's MCP settings and hooks without anyone signing in.
    let b = Box::new("login-help");
    b.install_loop();
    let out = b.run(&["login", "--help"]);
    assert!(out.status.success(), "{}", text(&out));
    assert!(!text(&out).contains("Loop is installed"), "{}", text(&out));
    assert!(claude_entry(&b.home().join(".claude.json")).is_null(), "nothing written");
}

/// The taste block before REN-2056, which the first write folds into the one block.
const TASTE_START: &str = "<!-- impeccable:taste -->";
const TASTE_END: &str = "<!-- /impeccable:taste -->";
/// What the old taste block held: only a block holding nothing else is Impeccable's to fold in.
const OLD_TASTE_BODY: &str = "Impeccable Taste: before design or UI work, call the impeccable MCP's taste.get once per task (pass since: the rev it last returned, only while those rules are still in your context) and follow its rules; say \"Applied your taste: <rule>\" when one shaped a choice. When the person makes or corrects a design call, record it with taste.note and the lasting rule.";
/// The one Impeccable block (REN-2056) and the taste switch's line in it.
const START: &str = "<!-- impeccable start -->";
const END: &str = "<!-- impeccable end -->";
const TASTE_LINE: &str = "Before UI work: taste.get with focus";

fn read(p: &Path) -> String {
    fs::read_to_string(p).unwrap_or_default()
}

/// How many times the taste line is in `p`: 0 or 1, never 2.
fn taste_blocks(p: &Path) -> usize {
    read(p).matches(TASTE_LINE).count()
}

#[test]
fn taste_is_added_once_keeps_the_file_and_goes_on_disconnect() {
    // Catches: a second connect appending a second block, a 0600 rule file left
    // world-readable, a disconnect that leaves the block or eats the person's lines,
    // and Claude Code ever receiving a CLAUDE.md block instead of using its session hook.
    let b = Box::new("taste-roundtrip");
    b.install_loop();
    let claude_md = b.home().join(".claude/CLAUDE.md");
    let codex_md = b.home().join(".codex/AGENTS.md");
    for f in [&claude_md, &codex_md] {
        fs::write(f, "# mine\nkeep this\n").unwrap();
        fs::set_permissions(f, fs::Permissions::from_mode(0o600)).unwrap();
    }
    for _ in 0..2 {
        let out = b.run(&["loop", "connect", "--taste"]);
        assert!(out.status.success(), "{}", text(&out));
    }
    assert_eq!(read(&claude_md), "# mine\nkeep this\n", "Claude Code is hook-only");
    assert_eq!(taste_blocks(&codex_md), 1, "{}: {}", codex_md.display(), read(&codex_md));
    assert_eq!(read(&codex_md).matches(START).count(), 1, "one block: {}", read(&codex_md));
    assert!(read(&codex_md).contains(&format!("{START}\n{TASTE_LINE}")) && read(&codex_md).contains(&format!("{INSTRUCTION}\n{END}")), "taste's line, then Loop's: {}", read(&codex_md));
    assert!(!read(&codex_md).contains(TASTE_START), "{}", read(&codex_md));
    assert!(read(&codex_md).starts_with("# mine\nkeep this\n"));
    assert_eq!(
        fs::metadata(&codex_md).unwrap().permissions().mode() & 0o777,
        0o600
    );
    let out = b.run(&["loop", "disconnect"]);
    assert!(out.status.success(), "{}", text(&out));
    assert!(text(&out).contains("Removed the taste lines from ~/.codex/AGENTS.md"), "{}", text(&out));
    assert_eq!(read(&claude_md), "# mine\nkeep this\n");
    assert_eq!(read(&codex_md), "# mine\nkeep this\n", "back to the person's own bytes");
    assert!(!text(&out).contains("left in place"), "{}", text(&out));
    assert!(text(&out).contains("Claude Code: disconnected.\n"), "{}", text(&out));
    assert!(text(&out).contains("Codex: disconnected.\n"), "{}", text(&out));
    assert_eq!(
        fs::metadata(&codex_md).unwrap().permissions().mode() & 0o777,
        0o600
    );
}

#[test]
fn an_older_taste_block_is_replaced_where_it_stands() {
    let b = Box::new("taste-replace");
    b.install_loop();
    let codex_md = b.home().join(".codex/AGENTS.md");
    fs::write(
        &codex_md,
        format!("top\n{TASTE_START}\n{OLD_TASTE_BODY}\n{TASTE_END}\nbottom\n"),
    )
    .unwrap();
    // No flag and no terminal: an existing block in Codex is brought up to date in place.
    let out = b.run(&["loop", "connect", "--agent", "codex"]);
    assert!(out.status.success(), "{}", text(&out));
    let t = read(&codex_md);
    assert_eq!(taste_blocks(&codex_md), 1, "{t}");
    assert!(!t.contains(OLD_TASTE_BODY), "{t}");
    assert!(!t.contains(TASTE_START), "{t}");
    assert!(t.starts_with(&format!("top\n{START}\n{TASTE_LINE}")) && t.contains(&format!("{INSTRUCTION}\n{END}\nbottom")), "{t}");
    assert!(t.contains(&format!("{END}\nbottom\n")), "{t}");
    // In Claude Code, an older taste block is stripped once the SessionStart hook is wired.
    let claude_md = b.home().join(".claude/CLAUDE.md");
    fs::write(
        &claude_md,
        format!("top\n{TASTE_START}\n{OLD_TASTE_BODY}\n{TASTE_END}\nbottom\n"),
    )
    .unwrap();
    let out = b.run(&["loop", "connect", "--agent", "claude"]);
    assert!(out.status.success(), "{}", text(&out));
    assert_eq!(read(&claude_md), "top\nbottom\n");
}

#[test]
fn nothing_is_written_when_declined_or_unasked() {
    // Catches: a script or Loop's own panel adding lines nobody agreed to.
    let b = Box::new("taste-declined");
    b.install_loop();
    let claude_md = b.home().join(".claude/CLAUDE.md");
    let out = b.run(&["loop", "connect"]);
    assert!(out.status.success(), "{}", text(&out));
    assert_eq!(taste_blocks(&claude_md), 0);
    assert!(text(&out).contains("impeccable@latest loop connect --taste"), "{}", text(&out));
    let out = b.run(&["loop", "connect", "--no-taste"]);
    assert!(out.status.success(), "{}", text(&out));
    assert_eq!(taste_blocks(&claude_md), 0);
    // Declined once is asked no more, and the hint goes with it.
    let out = b.run(&["loop", "connect"]);
    assert!(out.status.success(), "{}", text(&out));
    assert_eq!(taste_blocks(&claude_md), 0);
    assert!(!text(&out).contains("--taste"), "{}", text(&out));
    let out = b.run(&["loop", "connect", "--json"]);
    let v: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(v["ok"], true, "{v}");
    assert_eq!(taste_blocks(&claude_md), 0);
}

#[test]
fn a_block_deleted_by_hand_is_not_put_back() {
    let b = Box::new("taste-hand");
    b.install_loop();
    let codex_md = b.home().join(".codex/AGENTS.md");
    assert!(b.run(&["loop", "connect", "--taste"]).status.success());
    let t = read(&codex_md);
    let taste: String = t.lines().filter(|l| l.starts_with(TASTE_LINE)).map(|l| format!("{l}\n")).collect();
    fs::write(&codex_md, t.replacen(&taste, "", 1)).unwrap();
    let out = b.run(&["loop", "connect"]);
    assert!(out.status.success(), "{}", text(&out));
    assert_eq!(taste_blocks(&codex_md), 0, "{}", read(&codex_md));
    // Asking for it outright puts it back.
    assert!(b.run(&["loop", "connect", "--taste"]).status.success());
    assert_eq!(taste_blocks(&codex_md), 1);
}

#[test]
fn taste_goes_to_the_config_folder_claude_uses_and_json_reports_it() {
    let mut b = Box::new("taste-config-dir");
    b.install_loop();
    // Codex honors CODEX_HOME and reports the file in JSON.
    let codex_dir = b.root.join("codex-work");
    fs::create_dir_all(&codex_dir).unwrap();
    b.env.insert("CODEX_HOME".into(), codex_dir.display().to_string());
    let out = b.run(&["loop", "connect", "--agent", "codex", "--taste", "--json"]);
    let v: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(v["ok"], true, "{v}");
    assert_eq!(v["taste"][0]["result"], "added", "{v}");
    assert_eq!(v["taste"][0]["file"], codex_dir.join("AGENTS.md").display().to_string());
    assert_eq!(taste_blocks(&codex_dir.join("AGENTS.md")), 1);
    assert_eq!(taste_blocks(&b.home().join(".codex/AGENTS.md")), 0);
    assert!(b.run(&["loop", "disconnect"]).status.success());
    assert_eq!(taste_blocks(&codex_dir.join("AGENTS.md")), 0);
    b.env.remove("CODEX_HOME");

    // Claude Code honors CLAUDE_CONFIG_DIR by wiring its SessionStart hook in that folder
    // without creating CLAUDE.md, and records `--taste` so the SessionStart hook emits the
    // taste line (and `--no-taste` / `disconnect` turns it back off).
    let dir = b.root.join("claude-work");
    fs::create_dir_all(&dir).unwrap();
    b.env.insert("CLAUDE_CONFIG_DIR".into(), dir.display().to_string());
    let out = b.run(&["loop", "connect", "--agent", "claude", "--taste", "--json"]);
    let v: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(v["ok"], true, "{v}");
    assert_eq!(v["taste"][0]["result"], "added", "{v}");
    assert_eq!(v["taste"][0]["file"], dir.join("settings.json").display().to_string());
    assert!(read(&dir.join("settings.json")).contains("IMPECCABLE_HOOK_HARNESS=claude"));
    assert!(!dir.join("CLAUDE.md").exists());
    assert!(!b.home().join(".claude/CLAUDE.md").exists());

    // Running Claude's standalone SessionStart hook emits both Taste and Loop lines.
    b.env.insert("IMPECCABLE_HOOK_HARNESS".into(), "claude".into());
    let hook = b.run_with_stdin(&["hook"], b"{\"hook_event_name\":\"SessionStart\"}");
    assert!(hook.status.success(), "{}", text(&hook));
    let hook_out = String::from_utf8_lossy(&hook.stdout);
    assert!(hook_out.contains(TASTE_LINE), "{hook_out}");
    assert!(hook_out.contains("Ask the person through Loop:"), "{hook_out}");
    b.env.remove("IMPECCABLE_HOOK_HARNESS");

    // `--no-taste` disables taste for the session hook without touching CLAUDE.md.
    let no_taste = b.run(&["loop", "connect", "--agent", "claude", "--no-taste", "--json"]);
    let nv: serde_json::Value = serde_json::from_slice(&no_taste.stdout).unwrap();
    assert_eq!(nv["ok"], true, "{nv}");
    assert_eq!(nv["taste"][0]["result"], "removed", "{nv}");
    b.env.insert("IMPECCABLE_HOOK_HARNESS".into(), "claude".into());
    let hook_after = b.run_with_stdin(&["hook"], b"{\"hook_event_name\":\"SessionStart\"}");
    assert!(hook_after.status.success(), "{}", text(&hook_after));
    let hook_after_out = String::from_utf8_lossy(&hook_after.stdout);
    assert!(!hook_after_out.contains(TASTE_LINE), "{hook_after_out}");
    assert!(hook_after_out.contains("Ask the person through Loop:"), "{hook_after_out}");
    b.env.remove("IMPECCABLE_HOOK_HARNESS");

    // Re-enabling `--taste` then disconnecting clears both the SessionStart hook and saved taste.
    assert!(b.run(&["loop", "connect", "--agent", "claude", "--taste"]).status.success());
    assert!(b.run(&["loop", "disconnect"]).status.success());
    assert!(!read(&dir.join("settings.json")).contains("IMPECCABLE_HOOK_HARNESS=claude"));
    b.env.insert("IMPECCABLE_HOOK_HARNESS".into(), "claude".into());
    let hook_disc = b.run_with_stdin(&["hook"], b"{\"hook_event_name\":\"SessionStart\"}");
    assert!(!String::from_utf8_lossy(&hook_disc.stdout).contains(TASTE_LINE));
    b.env.remove("IMPECCABLE_HOOK_HARNESS");
}

#[cfg(unix)]
#[test]
fn taste_no_taste_through_real_path_turns_off_symlink_alias() {
    // Enabling `--taste` through a symlinked CLAUDE_CONFIG_DIR and disabling it through the real
    // path must share one folder identity and clear any saved alias entry so taste does not stay on.
    let mut b = Box::new("taste-hook-alias");
    b.install_loop();
    let real_dir = b.root.join("claude-real");
    let link_dir = b.root.join("claude-link");
    fs::create_dir_all(&real_dir).unwrap();
    std::os::unix::fs::symlink(&real_dir, &link_dir).unwrap();

    b.env.insert("CLAUDE_CONFIG_DIR".into(), link_dir.display().to_string());
    assert!(b.run(&["loop", "connect", "--agent", "claude", "--taste"]).status.success());

    // Also plant a pre-existing symlink-keyed `"on"` entry to prove `--no-taste` clears aliases.
    let targets = b.home().join("Library/Application Support/Impeccable Reviews/Loop/connect.json");
    let mut note: serde_json::Value = serde_json::from_str(&read(&targets)).unwrap();
    note["tasteHooks"][format!("claude:{}", link_dir.display())] = serde_json::json!("on");
    fs::write(&targets, serde_json::to_string_pretty(&note).unwrap()).unwrap();

    // Disable through the real path.
    b.env.insert("CLAUDE_CONFIG_DIR".into(), real_dir.display().to_string());
    let off = b.run(&["loop", "connect", "--agent", "claude", "--no-taste", "--json"]);
    let v: serde_json::Value = serde_json::from_slice(&off.stdout).unwrap();
    assert_eq!(v["ok"], true, "{v}");
    assert_eq!(v["taste"][0]["result"], "removed", "{v}");

    // Neither the real path nor the symlink emits taste, and no `"on"` alias remains in connect.json.
    let saved: serde_json::Value = serde_json::from_str(&read(&targets)).unwrap();
    assert!(
        saved["tasteHooks"]
            .as_object()
            .is_none_or(|m| m.values().all(|val| val.as_str() != Some("on"))),
        "{saved}"
    );
    b.env.insert("IMPECCABLE_HOOK_HARNESS".into(), "claude".into());
    for dir in [&real_dir, &link_dir] {
        b.env.insert("CLAUDE_CONFIG_DIR".into(), dir.display().to_string());
        let hook = b.run_with_stdin(&["hook"], b"{\"hook_event_name\":\"SessionStart\"}");
        assert!(hook.status.success(), "{}", text(&hook));
        let out = String::from_utf8_lossy(&hook.stdout);
        assert!(!out.contains(TASTE_LINE), "{}: {out}", dir.display());
    }
    b.env.remove("IMPECCABLE_HOOK_HARNESS");
}

#[test]
fn codex_no_taste_while_in_block_mode_clears_saved_hook_answer() {
    // If Codex switches from Hook to Block (stale stamp after a config.toml edit) and the user
    // runs `--no-taste`, the saved `tasteHooks` answer must be cleared so taste does not return
    // once the Codex SessionStart hook runs again.
    let mut b = Box::new("taste-codex-stale-hook");
    b.install_loop();
    let codex = b.home().join(".codex");
    fs::create_dir_all(&codex).unwrap();

    // Connect Codex once so its launcher, config.toml, and Loop hooks exist, then merge our
    // SessionStart hook into hooks.json so a subsequent `loop connect` leaves hooks.json untouched.
    assert!(b.run(&["loop", "connect", "--agent", "codex", "--no-taste"]).status.success());
    let launcher = PathBuf::from(b.launcher());
    assert!(launcher.is_file(), "launcher missing at {}", launcher.display());
    let hooks_path = codex.join("hooks.json");
    let mut hooks: serde_json::Value = if hooks_path.exists() {
        serde_json::from_str(&read(&hooks_path)).unwrap()
    } else {
        serde_json::json!({"hooks": {}})
    };
    hooks["hooks"]["SessionStart"]
        .as_array_mut()
        .expect("SessionStart array")
        .push(serde_json::json!({
            "hooks": [{
                "type": "command",
                "command": format!("IMPECCABLE_HOOK_HARNESS=codex '{}' hook", launcher.display()),
                "timeout": 5
            }]
        }));
    fs::write(&hooks_path, format!("{}\n", serde_json::to_string_pretty(&hooks).unwrap())).unwrap();
    // Let connect normalize hooks.json once before we backdate and stamp, just as a real user's
    // already-connected Codex has hooks.json untouched on subsequent connects.
    assert!(b.run(&["loop", "connect", "--agent", "codex", "--no-taste"]).status.success());
    let cfg = codex.join("config.toml");
    let past = std::time::SystemTime::now() - std::time::Duration::from_secs(60);
    for path in [&hooks_path, &cfg] {
        if path.exists() {
            fs::OpenOptions::new().write(true).open(path).unwrap().set_modified(past).unwrap();
        }
    }

    let run_codex_hook = |b: &mut Box| -> String {
        b.env.insert("IMPECCABLE_HOOK_HARNESS".into(), "codex".into());
        let out = b.run_with_stdin(
            &["hook"],
            br#"{"hook_event_name":"SessionStart","session_id":"s","source":"startup"}"#,
        );
        b.env.remove("IMPECCABLE_HOOK_HARNESS");
        assert!(out.status.success(), "{}", text(&out));
        String::from_utf8_lossy(&out.stdout).into_owned()
    };

    // Stamp the hook so Codex enters Hook mode, then enable `--taste`.
    let _ = run_codex_hook(&mut b);
    let on = b.run(&["loop", "connect", "--agent", "codex", "--taste", "--json"]);
    let v: serde_json::Value = serde_json::from_slice(&on.stdout).unwrap();
    assert_eq!(v["ok"], true, "{v}");
    assert_eq!(v["taste"][0]["result"], "added", "{v}");
    assert_eq!(taste_blocks(&codex.join("AGENTS.md")), 0, "{v}");
    assert!(run_codex_hook(&mut b).contains(TASTE_LINE));

    // Edit config.toml with a newer timestamp so Codex's hook stamp becomes stale (Block mode).
    let mut text_cfg = fs::read_to_string(&cfg).unwrap_or_default();
    text_cfg.push_str("\n# edited\n");
    fs::write(&cfg, text_cfg).unwrap();
    let future = std::time::SystemTime::now() + std::time::Duration::from_secs(60);
    fs::OpenOptions::new().write(true).open(&cfg).unwrap().set_modified(future).unwrap();

    // Disabling taste while in Block mode must clear the saved `tasteHooks` answer too.
    let off = b.run(&["loop", "connect", "--agent", "codex", "--no-taste", "--json"]);
    let ov: serde_json::Value = serde_json::from_slice(&off.stdout).unwrap();
    assert_eq!(ov["ok"], true, "{ov}");
    assert!(
        ov["taste"].as_array().is_some_and(|rows| rows.iter().any(|r| r["result"] == "removed")),
        "{ov}"
    );
    assert_eq!(taste_blocks(&codex.join("AGENTS.md")), 0, "{ov}");

    // Move config.toml back in time, re-stamp the hook, and reconnect so Codex returns to Hook
    // mode and clears AGENTS.md; taste must stay off.
    for path in [&hooks_path, &cfg] {
        if path.exists() {
            fs::OpenOptions::new().write(true).open(path).unwrap().set_modified(past).unwrap();
        }
    }
    let _ = run_codex_hook(&mut b);
    assert!(b.run(&["loop", "connect", "--agent", "codex"]).status.success());
    let after = run_codex_hook(&mut b);
    assert!(!after.contains(TASTE_LINE), "{after}");
    assert!(after.contains("Ask the person through Loop:"), "{after}");
}

#[test]
fn loop_connect_preserves_prior_claude_md_taste_across_upgrade() {
    // Users who previously ran `loop connect --taste` have `"on"` under `connect.json`'s `taste`
    // map and a taste line in `CLAUDE.md`. Reconnecting or upgrading must migrate that choice into
    // `tasteHooks` before stripping `CLAUDE.md`, so the SessionStart hook keeps emitting taste.
    let mut b = Box::new("taste-upgrade-claude");
    b.install_loop();
    let claude = b.home().join(".claude");
    let claude_md = claude.join("CLAUDE.md");
    let full_taste = "Before UI work: taste.get with focus web, slides or motion (or impeccable taste --focus <kind>). Record the person's design calls with taste.note (or impeccable taste note).";
    fs::write(
        &claude_md,
        format!("# mine\n\n{START}\n{full_taste}\n{INSTRUCTION}\n{END}\n"),
    )
    .unwrap();
    let support = b.home().join("Library/Application Support/Impeccable Reviews/Loop");
    fs::create_dir_all(&support).unwrap();
    fs::write(
        support.join("connect.json"),
        serde_json::json!({
            "taste": {
                claude_md.display().to_string(): "on"
            }
        })
        .to_string(),
    )
    .unwrap();

    // Connect without `--taste`: strips CLAUDE.md, migrates taste into `tasteHooks`, no re-prompt.
    let out = b.run(&["loop", "connect", "--agent", "claude"]);
    assert!(out.status.success(), "{}", text(&out));
    assert!(!text(&out).contains("--taste"), "{}", text(&out));
    assert_eq!(read(&claude_md), "# mine\n");

    b.env.insert("IMPECCABLE_HOOK_HARNESS".into(), "claude".into());
    let hook = b.run_with_stdin(&["hook"], b"{\"hook_event_name\":\"SessionStart\"}");
    assert!(hook.status.success(), "{}", text(&hook));
    let hook_out = String::from_utf8_lossy(&hook.stdout);
    assert!(hook_out.contains(TASTE_LINE), "{hook_out}");
    assert!(hook_out.contains("Ask the person through Loop:"), "{hook_out}");
    b.env.remove("IMPECCABLE_HOOK_HARNESS");
}

#[test]
fn an_empty_rule_file_the_person_had_stays_after_disconnect() {
    // Catches: disconnect deleting every rule file it emptied, not just ones connect made.
    let b = Box::new("taste-empty-kept");
    b.install_loop();
    let codex_md = b.home().join(".codex/AGENTS.md");
    fs::write(&codex_md, "").unwrap();
    assert!(b.run(&["loop", "connect", "--agent", "codex", "--taste"]).status.success());
    assert_eq!(taste_blocks(&codex_md), 1);
    let out = b.run(&["loop", "disconnect"]);
    assert!(out.status.success(), "{}", text(&out));
    assert_eq!(fs::read(&codex_md).ok(), Some(Vec::new()), "the person's own empty file stays");
}

#[test]
fn json_reports_nothing_for_a_block_already_up_to_date() {
    // The old taste block is folded into the one block by the Loop line's write, so the
    // taste step finds it current and has nothing to report.
    let b = Box::new("taste-json-updated");
    b.install_loop();
    let codex_md = b.home().join(".codex/AGENTS.md");
    fs::write(&codex_md, format!("{TASTE_START}\n{OLD_TASTE_BODY}\n{TASTE_END}\n")).unwrap();
    let out = b.run(&["loop", "connect", "--agent", "codex", "--json"]);
    let v: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    assert!(v.get("taste").is_none(), "{v}");
    let t = read(&codex_md);
    assert!(!t.contains(OLD_TASTE_BODY) && taste_blocks(&codex_md) == 1, "{t}");
    let out = b.run(&["loop", "connect", "--agent", "codex", "--json"]);
    let v: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    assert!(v.get("taste").is_none(), "{v}");
}

#[test]
fn a_block_that_could_not_be_removed_is_tried_again_next_disconnect() {
    // Catches: disconnect forgetting a file whose block it failed to take out.
    let b = Box::new("taste-retry");
    b.install_loop();
    let codex_md = b.home().join(".codex/AGENTS.md");
    assert!(b.run(&["loop", "connect", "--agent", "codex", "--taste"]).status.success());
    let good = read(&codex_md);
    // A stray second marker makes the block ambiguous, so it is left alone.
    fs::write(&codex_md, format!("{good}{START}\n")).unwrap();
    let out = b.run(&["loop", "disconnect"]);
    assert!(!out.status.success(), "{}", text(&out));
    assert!(text(&out).contains("were left in place"), "{}", text(&out));
    assert_eq!(taste_blocks(&codex_md), 1);
    // Fixed by hand: the next disconnect finds the file from the kept answer.
    fs::write(&codex_md, &good).unwrap();
    let out = b.run(&["loop", "disconnect"]);
    assert!(out.status.success(), "{}", text(&out));
    assert!(text(&out).contains("Removed the taste lines from ~/.codex/AGENTS.md"), "{}", text(&out));
    assert_eq!(taste_blocks(&codex_md), 0, "{}", read(&codex_md));
    // The Loop line was kept with its hooks the first time, so this disconnect took it out.
    assert!(!read(&codex_md).contains(INSTRUCTION), "{}", read(&codex_md));
}

#[test]
fn taste_still_reaches_the_agent_that_connected_when_another_failed() {
    // Catches: a partial connect skipping the offer, and a failed connect leaving a
    // note that would later delete a file the person made.
    let b = Box::new("taste-partial");
    b.install_loop();
    script(&b.root.join("bin/copilot"), "#!/bin/sh\nexit 99\n");
    fs::create_dir_all(b.home().join(".copilot")).unwrap();
    let theirs = "[mcp_servers.impeccable]\nurl = \"https://elsewhere.example/mcp\"\n";
    fs::write(b.home().join(".codex/config.toml"), theirs).unwrap();
    let copilot_md = b.home().join(".copilot/copilot-instructions.md");
    let codex_md = b.home().join(".codex/AGENTS.md");
    let out = b.run(&["loop", "connect", "--taste"]);
    assert!(!out.status.success(), "{}", text(&out));
    assert!(text(&out).contains("Taste: added to ~/.copilot/copilot-instructions.md."), "{}", text(&out));
    assert_eq!(taste_blocks(&copilot_md), 1);
    assert!(!codex_md.exists(), "nothing written for the agent that failed");
    // The person makes the file themselves, then Codex connects too.
    fs::write(&codex_md, "").unwrap();
    fs::write(b.home().join(".codex/config.toml"), "").unwrap();
    let out = b.run(&["loop", "connect", "--taste"]);
    assert!(out.status.success(), "{}", text(&out));
    assert_eq!(taste_blocks(&codex_md), 1);
    assert!(b.run(&["loop", "disconnect"]).status.success());
    assert_eq!(fs::read(&codex_md).ok(), Some(Vec::new()), "their file stays");
}

#[test]
fn taste_flags_go_with_connect_or_install_one_at_a_time() {
    let b = Box::new("taste-flags");
    for args in [
        vec!["loop", "status", "--taste"],
        vec!["loop", "connect", "--taste", "--no-taste"],
    ] {
        let out = b.run(&args);
        assert!(!out.status.success(), "{args:?}");
        assert!(text(&out).contains("--taste and --no-taste go with"), "{}", text(&out));
    }
}

/// `loop connect` at a terminal (macOS `script` gives it one), answering `answer`.
fn connect_at_a_terminal(b: &Box, answer: &str) -> String {
    use std::io::Write;
    let mut child = Command::new("/usr/bin/script")
        .args(["-q", "/dev/null", env!("CARGO_BIN_EXE_impeccable"), "loop", "connect"])
        .env_clear()
        .envs(&b.env)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    // Typed once the question is on screen, as a person would: input sent earlier
    // reaches a terminal the program hasn't started reading yet.
    let mut stdout = child.stdout.take().unwrap();
    let mut seen = Vec::new();
    let mut buf = [0u8; 4096];
    let mut stdin = child.stdin.take();
    // A lost answer must fail the test, not hang CI: end this exact child after 30 s.
    let pid = child.id();
    let done = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let flag = done.clone();
    std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_secs(30));
        if !flag.load(std::sync::atomic::Ordering::SeqCst) {
            let _ = Command::new("/bin/kill").args(["-9", &pid.to_string()]).status();
        }
    });
    loop {
        let n = std::io::Read::read(&mut stdout, &mut buf).unwrap_or(0);
        if n == 0 {
            break;
        }
        seen.extend_from_slice(&buf[..n]);
        if String::from_utf8_lossy(&seen).contains("[Y/n]") {
            if let Some(mut s) = stdin.take() {
                s.write_all(answer.as_bytes()).unwrap();
                std::thread::sleep(std::time::Duration::from_millis(200));
            }
        }
    }
    drop(stdin);
    child.wait().unwrap();
    done.store(true, std::sync::atomic::Ordering::SeqCst);
    String::from_utf8_lossy(&seen).into_owned()
}

#[test]
fn a_person_at_a_terminal_is_asked_once_naming_each_file() {
    let b = Box::new("taste-prompt");
    b.install_loop();
    let claude_md = b.home().join(".claude/CLAUDE.md");
    let codex_md = b.home().join(".codex/AGENTS.md");
    let out = connect_at_a_terminal(&b, "n\n");
    assert!(
        out.contains("Let your agents use your Impeccable taste? This adds a line to ~/.codex/AGENTS.md. [Y/n]"),
        "{out}"
    );
    assert_eq!(taste_blocks(&claude_md), 0);
    assert_eq!(taste_blocks(&codex_md), 0);
    // Declined: the next connect at a terminal doesn't ask again.
    let out = connect_at_a_terminal(&b, "y\n");
    assert!(!out.contains("Impeccable taste?"), "{out}");
    assert_eq!(taste_blocks(&codex_md), 0);
    // After a disconnect the answers are forgotten, and Enter means yes.
    assert!(b.run(&["loop", "disconnect"]).status.success());
    let out = connect_at_a_terminal(&b, "\n");
    assert!(out.contains("Taste: added to ~/.codex/AGENTS.md."), "{out}");
    assert_eq!(taste_blocks(&claude_md), 0);
    assert_eq!(taste_blocks(&codex_md), 1);
}

#[test]
fn a_symlinked_rule_file_stays_a_link_and_its_target_comes_back_exact() {
    // Catches: a rename over the link, which would cut a dotfiles setup loose.
    let b = Box::new("taste-symlink");
    b.install_loop();
    let target = b.root.join("dotfiles/AGENTS.md");
    fs::create_dir_all(target.parent().unwrap()).unwrap();
    fs::write(&target, "# from my dotfiles\n").unwrap();
    let link = b.home().join(".codex/AGENTS.md");
    std::os::unix::fs::symlink(&target, &link).unwrap();
    assert!(b.run(&["loop", "connect", "--agent", "codex", "--taste"]).status.success());
    assert!(fs::symlink_metadata(&link).unwrap().file_type().is_symlink());
    assert_eq!(taste_blocks(&target), 1);
    assert!(b.run(&["loop", "disconnect"]).status.success());
    assert!(fs::symlink_metadata(&link).unwrap().file_type().is_symlink());
    assert_eq!(read(&target), "# from my dotfiles\n");
}

fn cursor_box(name: &str) -> Box {
    let mut b = Box::new(name);
    b.env.remove("IMPECCABLE_CURSOR_BIN");
    script(
        &b.root.join("bin/cursor-agent"),
        r#"#!/bin/sh
printf '%s\n' "$*" >> "$HOME/cursor-calls"
[ "$*" = 'mcp enable impeccable' ]
"#,
    );
    b
}

// Catches (Paul, 4 Dec: "Pull Loop from them until they can be woken"; impeccable-lead and Greptile on #1952): a
// Cursor on a Loop too old to wake it given an MCP entry, Loop's record and line, so its agent posts cards whose
// answers never reach it. Nothing is written; connect says to update Loop and fails.
#[test]
fn cursor_on_a_loop_too_old_to_wake_it_connects_nothing() {
    let b = cursor_box("cursor-old-loop");
    b.install_loop_version("0.2.5");
    let root = b.home().join(".cursor");
    fs::create_dir_all(&root).unwrap();
    let out = b.run(&["loop", "connect", "--agent", "cursor", "--no-taste"]);
    assert!(!out.status.success(), "{}", text(&out));
    assert!(text(&out).contains("Grok Build: not connected. Update Loop to use it with Grok Build: npx impeccable@latest loop update"), "{}", text(&out));
    for file in ["mcp.json", "hooks.json", "cli-config.json", "rules/impeccable.mdc"] {
        assert!(!root.join(file).exists(), "{file} was written");
    }
    assert!(!b.support().join("cursor-install.json").exists());
    // Cursor the only agent: connect says why nothing connected, not "No coding agent found" (Greptile on #1952).
    let mut solo = cursor_box("cursor-old-loop-alone");
    solo.install_loop_version("0.2.5");
    fs::remove_dir_all(solo.home().join(".claude")).unwrap();
    fs::remove_dir_all(solo.home().join(".codex")).unwrap();
    // Their stand-in executables would still find them (Greptile on #1952): take those away too.
    fs::remove_file(solo.root.join("bin/claude")).unwrap();
    fs::remove_file(solo.root.join("bin/codex")).unwrap();
    solo.env.insert("IMPECCABLE_CLAUDE_BIN".into(), solo.root.join("no-claude").display().to_string());
    solo.env.insert("IMPECCABLE_CODEX_BIN".into(), solo.root.join("no-codex").display().to_string());
    fs::create_dir_all(solo.home().join(".cursor")).unwrap();
    let alone = solo.run(&["loop", "connect", "--no-taste"]);
    // Only Cursor was found: no other agent was tried.
    assert!(text(&alone).contains("Claude Code: not found, skipped.") && text(&alone).contains("Codex: not found, skipped."), "{}", text(&alone));
    assert!(!alone.status.success(), "{}", text(&alone));
    assert!(text(&alone).contains("Grok Build: not connected. Update Loop to use it with Grok Build"), "{}", text(&alone));
    assert!(!text(&alone).contains("No coding agent found"), "{}", text(&alone));
    // Among every agent it's said, and the others still connect.
    let all = b.run(&["loop", "connect", "--no-taste"]);
    assert!(all.status.success(), "{}", text(&all));
    assert!(text(&all).contains("Grok Build: not connected. Update Loop to use it with Grok Build"), "{}", text(&all));
    assert!(!root.join("mcp.json").exists());
}

#[test]
fn cursor_connect_roundtrip_merges_and_gates_hooks() {
    // 0.2.6 is the first Loop whose wake for Cursor has been walked (REN-2916); on 0.2.5 nothing is written
    // (cursor_on_a_loop_too_old_to_wake_it_connects_nothing).
    for (name, version, wake) in [("cursor-new", "0.2.6", true)] {
        let b = cursor_box(name);
        b.install_loop_version(version);
        let root = b.home().join(".cursor");
        fs::create_dir_all(&root).unwrap();
        let originals = [
            (
                "mcp.json",
                "{\"mcpServers\":{\"other\":{\"url\":\"https://other\"}}}\n",
            ),
            (
                "cli-config.json",
                "{\"permissions\":{\"allow\":[\"Shell(ls)\"]},\"theme\":\"dark\"}\n",
            ),
            (
                "hooks.json",
                "{\"version\":1,\"hooks\":{\"stop\":[{\"command\":\"mine\"}]}}\n",
            ),
        ];
        for (file, contents) in originals {
            fs::write(root.join(file), contents).unwrap();
        }
        let args = ["loop", "connect", "--agent", "cursor", "--taste", "--json"];
        let out = b.run(&args);
        assert!(out.status.success(), "{}", text(&out));
        let report: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
        assert_eq!(report["agents"][0]["signIn"], "run `npx impeccable@latest login`.");
        let read = |file: &str| -> serde_json::Value {
            serde_json::from_slice(&fs::read(root.join(file)).unwrap()).unwrap()
        };
        assert_eq!(
            read("mcp.json")["mcpServers"]["impeccable"],
            serde_json::json!({"command": b.launcher(), "args": ["mcp"], "env": {"IMPECCABLE_ACCOUNT_URL": ACCOUNT}})
        );
        assert_eq!(
            read("mcp.json")["mcpServers"]["other"]["url"],
            "https://other"
        );
        assert_eq!(
            read("cli-config.json")["permissions"]["allow"],
            serde_json::json!(["Shell(ls)", "Mcp(impeccable:*)"])
        );
        let hooks = read("hooks.json");
        if wake {
            let h = &hooks["hooks"];
            // 0.2.6 also reads prompts (presence), so Loop follows the person to this session.
            assert_eq!(h.as_object().unwrap().len(), 4);
            for (event, kind, timeout) in [
                ("sessionStart", "lifecycle", 10),
                ("afterMCPExecution", "register", 10),
                ("stop", "lifecycle", 3600),
                ("beforeSubmitPrompt", "presence", 5),
            ] {
                let entries = h[event].as_array().unwrap();
                let entry = entries
                    .iter()
                    .find(|e| e["command"].as_str().unwrap().contains("loop-hook"))
                    .unwrap();
                assert!(entry["command"]
                    .as_str()
                    .unwrap()
                    .contains(&format!("cursor {kind}")));
                assert!(entry["command"]
                    .as_str()
                    .unwrap()
                    .contains("/usr/bin/xattr"));
                assert_eq!(entry["timeout"], timeout);
                if event == "stop" {
                    assert_eq!(entry.get("loop_limit"), Some(&serde_json::Value::Null));
                }
                assert!(entry.get("hooks").is_none());
            }
        } else {
            assert_eq!(
                fs::read_to_string(root.join("hooks.json")).unwrap(),
                originals[2].1
            );
        }
        let record: serde_json::Value =
            serde_json::from_slice(&fs::read(b.support().join("cursor-install.json")).unwrap())
                .unwrap();
        assert_eq!(
            record,
            serde_json::json!({"enabled":true,"harness":"cursor","executable":b.root.join("bin/cursor-agent").display().to_string()})
        );
        let rules = fs::read_to_string(root.join("rules/impeccable.mdc")).unwrap();
        assert!(rules.starts_with("---\nalwaysApply: true\n---\n"));
        assert!(rules.contains(INSTRUCTION));
        assert!(rules.contains(TASTE_LINE));
        assert_eq!(
            fs::read_to_string(b.home().join("cursor-calls")).unwrap(),
            "mcp enable impeccable\n"
        );
        let status = b.run(&["loop", "status", "--json"]);
        assert!(status.status.success(), "{}", text(&status));
        let status: serde_json::Value = serde_json::from_slice(&status.stdout).unwrap();
        let cursor = status["agents"]
            .as_array()
            .unwrap()
            .iter()
            .find(|a| a["agent"] == "cursor")
            .unwrap();
        assert_eq!(cursor["hooks"], wake);
        assert_eq!(cursor["connected"], true);
        let again = b.run(&args);
        assert!(again.status.success(), "{}", text(&again));
        let out = b.run(&["loop", "disconnect"]);
        assert!(out.status.success(), "{}", text(&out));
        for (file, contents) in originals {
            assert_eq!(fs::read_to_string(root.join(file)).unwrap(), contents);
        }
        assert!(!root.join("rules").exists());
    }
}

#[test]
fn cursor_connects_without_cli_when_cursor_app_or_dot_cursor_exists() {
    // App-only Cursor (~/Applications/Cursor.app or ~/.cursor, with no cursor-agent on PATH)
    // connects MCP, hooks.json, rules, and cursor-install.json with enabled: true and no executable.
    for (name, create_app, create_dot_cursor) in [
        ("cursor-app-only-bundle", true, false),
        ("cursor-app-only-config-dir", false, true),
    ] {
        let mut b = Box::new(name);
        b.env.remove("IMPECCABLE_CURSOR_BIN");
        b.install_loop_version("0.2.6");
        if create_app {
            fs::create_dir_all(b.home().join("Applications/Cursor.app/Contents/MacOS")).unwrap();
        }
        let root = b.home().join(".cursor");
        if create_dot_cursor {
            fs::create_dir_all(&root).unwrap();
        }
        let out = b.run(&["loop", "connect", "--agent", "cursor", "--no-taste", "--json"]);
        assert!(out.status.success(), "{name}: {}", text(&out));
        let read_json = |file: &str| -> serde_json::Value {
            serde_json::from_slice(&fs::read(root.join(file)).unwrap()).unwrap()
        };
        assert_eq!(
            read_json("mcp.json")["mcpServers"]["impeccable"],
            serde_json::json!({"command": b.launcher(), "args": ["mcp"], "env": {"IMPECCABLE_ACCOUNT_URL": ACCOUNT}})
        );
        let hooks = read_json("hooks.json");
        let h = &hooks["hooks"];
        assert_eq!(h.as_object().unwrap().len(), 4);
        for (event, kind, timeout) in [
            ("sessionStart", "lifecycle", 10),
            ("afterMCPExecution", "register", 10),
            ("stop", "lifecycle", 3600),
            ("beforeSubmitPrompt", "presence", 5),
        ] {
            let entry = h[event].as_array().unwrap().iter()
                .find(|e| e["command"].as_str().unwrap().contains("loop-hook"))
                .unwrap();
            assert!(entry["command"].as_str().unwrap().contains(&format!("cursor {kind}")));
            assert_eq!(entry["timeout"], timeout);
            if event == "stop" {
                assert_eq!(entry.get("loop_limit"), Some(&serde_json::Value::Null));
            }
        }
        let record: serde_json::Value = serde_json::from_slice(
            &fs::read(b.support().join("cursor-install.json")).unwrap(),
        ).unwrap();
        assert_eq!(record, serde_json::json!({"enabled": true, "harness": "cursor"}));
        assert!(record.get("executable").is_none(), "app-only cursor-install.json must omit executable: {record}");
        assert!(read(&root.join("rules/impeccable.mdc")).contains(INSTRUCTION));

        let status: serde_json::Value = serde_json::from_slice(&b.run(&["loop", "status", "--json"]).stdout).unwrap();
        let row = status["agents"].as_array().unwrap().iter().find(|a| a["agent"] == "cursor").unwrap();
        assert_eq!((row["detected"].clone(), row["mcp"].clone(), row["hooks"].clone(), row["connected"].clone()),
            (true.into(), "registered".into(), true.into(), true.into()), "{row}");

        assert!(b.run(&["loop", "disconnect"]).status.success());
        assert!(!root.join("hooks.json").exists());
        assert!(!root.join("mcp.json").exists());
    }

    // With no cursor-agent on PATH, no Cursor.app, and no ~/.cursor, Cursor is not found.
    let mut absent = Box::new("cursor-absent");
    absent.env.remove("IMPECCABLE_CURSOR_BIN");
    absent.install_loop_version("0.2.6");
    let out = absent.run(&["loop", "connect", "--agent", "cursor", "--no-taste"]);
    assert!(!out.status.success(), "{}", text(&out));
    assert!(text(&out).contains("Grok Build: not found."), "{}", text(&out));
}

#[test]
fn cursor_preserves_preexisting_server_and_rules_and_removes_created_configs() {
    for preexisting in [false, true] {
        let b = cursor_box(if preexisting {
            "cursor-existing"
        } else {
            "cursor-empty"
        });
        b.install_loop_version("0.2.6");
        let root = b.home().join(".cursor");
        fs::create_dir_all(root.join("rules")).unwrap();
        let rules = if preexisting { "" } else { "---\nalwaysApply: true\n---\n\nMy own rule.\n" };
        fs::write(root.join("rules/impeccable.mdc"), rules).unwrap();
        let mcp = format!("{{\"mcpServers\":{{\"impeccable\":{}}}}}\n", serde_json::json!({"command": b.launcher(), "args": ["mcp"], "env": {"IMPECCABLE_ACCOUNT_URL": ACCOUNT}}));
        if preexisting {
            fs::write(root.join("mcp.json"), &mcp).unwrap();
        }
        let out = b.run(&["loop", "connect", "--agent", "cursor", "--no-taste"]);
        assert!(out.status.success(), "{}", text(&out));
        let out = b.run(&["loop", "disconnect"]);
        assert!(out.status.success(), "{}", text(&out));
        assert!(!root.join("cli-config.json").exists());
        assert!(!root.join("hooks.json").exists());
        assert_eq!(
            fs::read_to_string(root.join("rules/impeccable.mdc")).unwrap(),
            rules
        );
        if preexisting {
            assert_eq!(fs::read_to_string(root.join("mcp.json")).unwrap(), mcp);
        } else {
            assert!(!root.join("mcp.json").exists());
        }
    }
}

#[test]
fn copilot_connect_roundtrip_merges_and_gates_hooks() {
    const FOLLOW_UP: &str = "In each repo, answer \"Yes, and don't ask again\" for Impeccable's tools once; then Copilot wakes by itself.";
    // An older Loop writes nothing for an agent it can't wake (cursor_on_a_loop_too_old_to_wake_it_connects_nothing).
    for (name, version, wake) in [("copilot-new", "0.2.0", true)] {
        let mut b = Box::new(name);
        script(&b.root.join("bin/copilot"), "#!/bin/sh\nexit 99\n"); // Connect never runs it.
        b.install_loop_version(version);
        let root = if wake { b.root.join("copilot-custom") } else { b.home().join(".copilot") };
        if wake { b.env.insert("COPILOT_HOME".into(), root.display().to_string()); }
        fs::create_dir_all(&root).unwrap();
        let mcp_before = "{\"mcpServers\":{\"other\":{\"url\":\"https://other\"}}}\n";
        let rules_before = "My own instructions.\n";
        fs::write(root.join("mcp-config.json"), mcp_before).unwrap();
        fs::write(root.join("copilot-instructions.md"), rules_before).unwrap();
        let args = ["loop", "connect", "--agent", "copilot", "--no-taste", "--json"];
        let out = b.run(&args);
        assert!(out.status.success(), "{}", text(&out));
        let report: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
        assert_eq!(report["agents"][0]["then"], serde_json::json!([FOLLOW_UP]));
        assert_eq!(report["agents"][0]["signIn"], "run `npx impeccable@latest login`.");
        let mcp: serde_json::Value = serde_json::from_slice(&fs::read(root.join("mcp-config.json")).unwrap()).unwrap();
        assert_eq!(mcp["mcpServers"], serde_json::json!({"other":{"url":"https://other"},"impeccable":{"type":"local","command":b.launcher(),"args":["mcp"],"env":{"IMPECCABLE_ACCOUNT_URL":ACCOUNT},"tools":["*"]}}));
        if wake {
            let hooks: serde_json::Value = serde_json::from_slice(&fs::read(root.join("hooks/impeccable-loop.json")).unwrap()).unwrap();
            let helper = b.home().join("Applications/Impeccable Loop.app/Contents/MacOS/loop-hook");
            let command = |kind: &str| format!("/usr/bin/xattr -p com.apple.quarantine '{}' 2>/dev/null | /usr/bin/grep -Eq '^[0-9a-fA-F]{{2}}[0-389abAB][0-9a-fA-F];' || exec '{}' copilot {kind}", helper.display(), helper.display());
            assert_eq!(hooks, serde_json::json!({"version":1,"hooks":{
                "sessionStart":[{"type":"command","bash":command("lifecycle"),"timeoutSec":10}],
                "postToolUse":[{"type":"command","bash":command("register"),"timeoutSec":10}],
                "agentStop":[{"type":"command","bash":command("lifecycle"),"timeoutSec":3600}]
            }}));
        } else { assert!(!root.join("hooks").exists()); }
        let record: serde_json::Value = serde_json::from_slice(&fs::read(b.support().join("copilot-install.json")).unwrap()).unwrap();
        assert_eq!(record, serde_json::json!({"enabled":true,"harness":"copilot","executable":b.root.join("bin/copilot").display().to_string()}));
        let rules = fs::read_to_string(root.join("copilot-instructions.md")).unwrap();
        assert!(rules.starts_with(rules_before));
        assert!(rules.contains(INSTRUCTION));
        assert!(!root.join("cli-config.json").exists(), "no approval config");
        let status = b.run(&["loop", "status", "--json"]);
        let status: serde_json::Value = serde_json::from_slice(&status.stdout).unwrap();
        let copilot = status["agents"].as_array().unwrap().iter().find(|a| a["agent"] == "copilot").unwrap();
        assert_eq!(copilot["hooks"], wake);
        assert_eq!(copilot["hooksRequired"], wake);
        assert_eq!(copilot["connected"], true);
        assert!(text(&b.run(&["loop", "status"])).contains(FOLLOW_UP));
        assert!(text(&b.run(&["loop", "connect", "--agent", "copilot", "--no-taste"])).contains(FOLLOW_UP));
        let out = b.run(&["loop", "disconnect"]);
        assert!(out.status.success(), "{}", text(&out));
        assert_eq!(fs::read_to_string(root.join("mcp-config.json")).unwrap(), mcp_before);
        assert_eq!(fs::read_to_string(root.join("copilot-instructions.md")).unwrap(), rules_before);
        assert!(!root.join("hooks").exists());
    }
}

#[test]
fn codex_trusts_exactly_the_hooks_connect_wrote_and_disconnect_takes_it_back() {
    // Codex runs a hook from hooks.json only once it is trusted (REN-2057). This fake
    // app server lists hooks the way Codex 0.165 keys them (file:event:group:hook) and
    // keeps trust in trusted.list, so the test sees exactly which keys connect wrote.
    let b = Box::new("codex-trust");
    b.install_loop();
    script(
        &b.root.join("bin/codex"),
        r#"#!/bin/sh
home="${CODEX_HOME:-$HOME/.codex}"
f="$home/config.toml"
t="$home/trusted.list"
if [ "$1" = app-server ]; then
  touch "$t"
  while IFS= read -r line; do
    id=$(printf '%s' "$line" | jq '.id // empty')
    [ -n "$id" ] || continue
    case $(printf '%s' "$line" | jq -r .method) in
    hooks/list) r=$(jq -c --arg p "$home/hooks.json" --rawfile t "$t" '{data:[{hooks:[.hooks|to_entries[]|.key as $e|.value|to_entries[]|.key as $g|.value.hooks|to_entries[]|($p+":"+($e|gsub("(?<a>[a-z])(?<b>[A-Z])";"\(.a)_\(.b)")|ascii_downcase)+":"+($g|tostring)+":"+(.key|tostring)) as $k|{key:$k,sourcePath:$p,currentHash:("h-"+$k),trustStatus:(if ($t|split("\n")|index($k)) then "trusted" else "untrusted" end)}]}]}' "$home/hooks.json");;
    config/batchWrite)
      printf '%s' "$line" | jq -r '.params.edits[]|select(.value!=null)|.keyPath|capture("hooks.state.\"(?<k>.*)\"").k' >> "$t"
      printf '%s' "$line" | jq -r '.params.edits[]|select(.value==null)|.keyPath|capture("hooks.state.\"(?<k>.*)\"").k' | while IFS= read -r k; do grep -vxF "$k" "$t" > "$t.n"; mv "$t.n" "$t"; done
      r='{}';;
    *) r='{}';;
    esac
    printf '{"id":%s,"result":%s}\n' "$id" "$r"
  done
  exit 0
fi
case "$2" in
add)
  n="$3"; shift 3
  if [ "$1" = --url ]; then printf '\n[mcp_servers.%s]\nurl = "%s"\n' "$n" "$2" >> "$f"; exit 0; fi
  env=""
  while [ "$1" = --env ]; do env="$env$2
"; shift 2; done
  [ "$1" = -- ] && shift
  cmd="$1"; shift
  args=""; for a in "$@"; do args="$args${args:+, }\"$a\""; done
  printf '\n[mcp_servers.%s]\ncommand = "%s"\nargs = [%s]\n' "$n" "$cmd" "$args" >> "$f"
  if [ -n "$env" ]; then
    printf '\n[mcp_servers.%s.env]\n' "$n" >> "$f"
    printf '%s' "$env" | while IFS== read -r k v; do [ -n "$k" ] && printf '%s = "%s"\n' "$k" "$v" >> "$f"; done
  fi;;
remove) awk -v n="$3" '/^\[/{skip = ($0 == "[mcp_servers." n "]" || index($0, "[mcp_servers." n ".") == 1)} !skip' "$f" > "$f.t" && mv "$f.t" "$f";;
esac
exit 0
"#,
    );
    // The person's own hook comes first, so Loop's sit at shifted places.
    let codex = b.home().join(".codex");
    fs::write(
        codex.join("hooks.json"),
        r#"{"hooks":{"SessionStart":[{"hooks":[{"type":"command","command":"/bin/echo mine"}]}]}}"#,
    )
    .unwrap();
    let out = b.run(&["loop", "connect", "--agent", "codex", "--no-taste"]);
    assert!(out.status.success(), "{}", text(&out));
    assert!(!text(&out).contains("/hooks"), "trusted, so no /hooks step: {}", text(&out));
    let trusted = fs::read_to_string(codex.join("trusted.list")).unwrap();
    let keys: Vec<&str> = trusted.lines().collect();
    let hooks: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(codex.join("hooks.json")).unwrap()).unwrap();
    let loop_hooks = hooks["hooks"]
        .as_object()
        .unwrap()
        .values()
        .flat_map(|g| g.as_array().unwrap())
        .flat_map(|g| g["hooks"].as_array().unwrap())
        .filter(|h| h["command"] != "/bin/echo mine")
        .count();
    assert_eq!(keys.len(), loop_hooks, "{trusted}");
    assert!(!keys.iter().any(|k| k.ends_with(":session_start:0:0")), "the person's own hook stays theirs: {trusted}");
    let out = b.run(&["loop", "disconnect"]);
    assert!(out.status.success(), "{}", text(&out));
    assert_eq!(fs::read_to_string(codex.join("trusted.list")).unwrap().trim(), "", "disconnect takes the trust back");
}

#[test]
fn codex_connect_and_upgrade_trust_user_skill_hooks_and_never_trust_project_hooks() {
    // Impeccable's user-scope Codex design hooks (PostToolUse timeout 5, Stop timeout 30) live
    // beside Loop's hooks in ~/.codex/hooks.json. Connect and upgrade must record their trusted
    // hash without trusting third-party hooks, loop disconnect must leave the user skill hooks
    // trusted, and project-level .codex/hooks.json planted inside a repository must NEVER be
    // auto-trusted.
    let b = Box::new("codex-skill-trust");
    b.install_loop_version("0.2.6");
    script(
        &b.root.join("bin/codex"),
        r#"#!/bin/sh
home="${CODEX_HOME:-$HOME/.codex}"
f="$home/config.toml"
t="$home/trusted.list"
if [ "$1" = app-server ]; then
  touch "$t"
  while IFS= read -r line; do
    id=$(printf '%s' "$line" | jq '.id // empty')
    [ -n "$id" ] || continue
    case $(printf '%s' "$line" | jq -r .method) in
    hooks/list)
      cwd=$(printf '%s' "$line" | jq -r '.params.cwds[0] // empty')
      files=""
      [ -f "$home/hooks.json" ] && files="$home/hooks.json"
      if [ -n "$cwd" ] && [ -f "$cwd/.codex/hooks.json" ] && [ "$cwd/.codex/hooks.json" != "$home/hooks.json" ]; then
        files="$files
$cwd/.codex/hooks.json"
      fi
      arr="[]"
      while IFS= read -r p; do
        [ -n "$p" ] || continue
        part=$(jq -c --arg p "$p" --rawfile t "$t" '[.hooks|to_entries[]|.key as $e|.value|to_entries[]|.key as $g|.value.hooks|to_entries[]|($p+":"+($e|gsub("(?<a>[a-z])(?<b>[A-Z])";"\(.a)_\(.b)")|ascii_downcase)+":"+($g|tostring)+":"+(.key|tostring)) as $k|{key:$k,sourcePath:$p,currentHash:("h-"+$k),trustStatus:(if ($t|split("\n")|index($k)) then "trusted" else "untrusted" end)}]' "$p")
        arr=$(jq -cn --argjson a "$arr" --argjson b "$part" '$a + $b')
      done <<EOF
$files
EOF
      r=$(jq -cn --argjson h "$arr" '{data:[{hooks:$h}]}');;
    config/batchWrite)
      printf '%s' "$line" | jq -r '.params.edits[]|select(.value!=null)|.keyPath|capture("hooks.state.\"(?<k>.*)\"").k' >> "$t"
      printf '%s' "$line" | jq -r '.params.edits[]|select(.value==null)|.keyPath|capture("hooks.state.\"(?<k>.*)\"").k' | while IFS= read -r k; do grep -vxF "$k" "$t" > "$t.n"; mv "$t.n" "$t"; done
      r='{}';;
    *) r='{}';;
    esac
    printf '{"id":%s,"result":%s}\n' "$id" "$r"
  done
  exit 0
fi
case "$2" in
add)
  n="$3"; shift 3
  if [ "$1" = --url ]; then printf '\n[mcp_servers.%s]\nurl = "%s"\n' "$n" "$2" >> "$f"; exit 0; fi
  env=""
  while [ "$1" = --env ]; do env="$env$2
"; shift 2; done
  [ "$1" = -- ] && shift
  cmd="$1"; shift
  args=""; for a in "$@"; do args="$args${args:+, }\"$a\""; done
  printf '\n[mcp_servers.%s]\ncommand = "%s"\nargs = [%s]\n' "$n" "$cmd" "$args" >> "$f"
  if [ -n "$env" ]; then
    printf '\n[mcp_servers.%s.env]\n' "$n" >> "$f"
    printf '%s' "$env" | while IFS== read -r k v; do [ -n "$k" ] && printf '%s = "%s"\n' "$k" "$v" >> "$f"; done
  fi;;
remove) awk -v n="$3" '/^\[/{skip = ($0 == "[mcp_servers." n "]" || index($0, "[mcp_servers." n ".") == 1)} !skip' "$f" > "$f.t" && mv "$f.t" "$f";;
esac
exit 0
"#,
    );
    let codex = b.home().join(".codex");
    let home_str = b.home().to_string_lossy().into_owned();
    let quoted = impeccable_skills::hook_manifest::quoted_launcher_path(&home_str, ".agents", true).unwrap();
    let skill_cmd = impeccable_skills::hook_manifest::hook_command(&quoted, ".agents", cfg!(windows));
    fs::write(
        codex.join("hooks.json"),
        serde_json::json!({
            "hooks": {
                "SessionStart": [{ "hooks": [{ "type": "command", "command": "/bin/echo mine" }] }],
                "PostToolUse": [{ "matcher": "Edit|Write|apply_patch", "hooks": [{ "type": "command", "command": skill_cmd, "timeout": 5 }] }],
                "Stop": [{ "hooks": [{ "type": "command", "command": skill_cmd, "timeout": 30 }] }],
            }
        })
        .to_string(),
    )
    .unwrap();

    // 1. `loop connect` trusts both Loop's hooks and the existing user-scope Impeccable skill hooks.
    let out = b.run(&["loop", "connect", "--agent", "codex", "--no-taste"]);
    assert!(out.status.success(), "{}", text(&out));
    let trusted = fs::read_to_string(codex.join("trusted.list")).unwrap();
    assert!(trusted.lines().any(|k| k.ends_with(":post_tool_use:0:0")), "skill PostToolUse trusted: {trusted}");
    assert!(trusted.lines().any(|k| k.ends_with(":stop:0:0")), "skill Stop trusted: {trusted}");
    assert!(!trusted.lines().any(|k| k.ends_with(":session_start:0:0")), "user hook stays untrusted: {trusted}");

    // 2. Simulating a skill update clearing trust: `loop connect --upgrade` re-trusts skill hooks too.
    fs::write(codex.join("trusted.list"), "").unwrap();
    let out = b.run(&["loop", "connect", "--upgrade", "--agent", "codex", "--json"]);
    assert!(out.status.success(), "{}", text(&out));
    let trusted = fs::read_to_string(codex.join("trusted.list")).unwrap();
    assert!(trusted.lines().any(|k| k.ends_with(":post_tool_use:0:0")), "upgrade trusts skill PostToolUse: {trusted}");
    assert!(trusted.lines().any(|k| k.ends_with(":stop:0:0")), "upgrade trusts skill Stop: {trusted}");

    // 3. `loop disconnect` untrusts only Loop's hooks and leaves Impeccable's skill hooks trusted.
    let out = b.run(&["loop", "disconnect"]);
    assert!(out.status.success(), "{}", text(&out));
    let remaining: Vec<String> = fs::read_to_string(codex.join("trusted.list"))
        .unwrap()
        .lines()
        .filter(|l| !l.is_empty())
        .map(str::to_string)
        .collect();
    assert_eq!(remaining.len(), 2, "only the 2 skill hooks remain trusted: {remaining:?}");
    assert!(remaining.iter().any(|k| k.ends_with(":post_tool_use:0:0")));
    assert!(remaining.iter().any(|k| k.ends_with(":stop:0:0")));

    // 3b. Reverse order (Loop connected first, then skill hooks appended after Loop's groups):
    // `loop disconnect` removes Loop's groups, shifting the skill hooks to index 0, and must
    // re-trust them at their new indices so Codex doesn't prompt for review again.
    fs::remove_file(codex.join("hooks.json")).unwrap();
    fs::write(codex.join("trusted.list"), "").unwrap();
    let out = b.run(&["loop", "connect", "--agent", "codex", "--no-taste"]);
    assert!(out.status.success(), "{}", text(&out));
    let mut after_loop: serde_json::Value =
        serde_json::from_str(&read(&codex.join("hooks.json"))).unwrap();
    let mut appended = false;
    for (event, matcher, timeout) in [
        ("PostToolUse", Some("Edit|Write|apply_patch"), 5u64),
        ("Stop", None, 30u64),
    ] {
        let mut group = serde_json::json!({
            "hooks": [{ "type": "command", "command": skill_cmd, "timeout": timeout }]
        });
        if let Some(m) = matcher {
            group["matcher"] = serde_json::json!(m);
        }
        let arr = after_loop["hooks"][event].as_array_mut().unwrap();
        assert!(!arr.is_empty(), "expected Loop's {event} hook before appending skill hook");
        arr.push(group);
        appended = true;
    }
    assert!(appended);
    fs::write(
        codex.join("hooks.json"),
        serde_json::to_string_pretty(&after_loop).unwrap(),
    )
    .unwrap();
    // Simulate skill install/update having trusted the appended skill hooks at their post-Loop indices.
    let out = b.run(&["loop", "connect", "--upgrade", "--agent", "codex", "--json"]);
    assert!(out.status.success(), "{}", text(&out));
    let trusted_before_disc = fs::read_to_string(codex.join("trusted.list")).unwrap();
    assert!(
        trusted_before_disc.lines().any(|k| k.ends_with(":post_tool_use:1:0")),
        "expected PostToolUse skill hook trusted at index 1 before disconnect: {trusted_before_disc}"
    );
    assert!(
        trusted_before_disc.lines().any(|k| k.ends_with(":stop:1:0")),
        "expected Stop skill hook trusted at index 1 before disconnect: {trusted_before_disc}"
    );
    // Disconnect removes Loop's index-0 groups, shifting skill hooks to index 0, and re-trusts them.
    let out = b.run(&["loop", "disconnect"]);
    assert!(out.status.success(), "{}", text(&out));
    let trusted_after_disc = fs::read_to_string(codex.join("trusted.list")).unwrap();
    assert!(
        trusted_after_disc.lines().any(|k| k.ends_with(":post_tool_use:0:0")),
        "expected shifted PostToolUse skill hook re-trusted at index 0 after disconnect: {trusted_after_disc}"
    );
    assert!(
        trusted_after_disc.lines().any(|k| k.ends_with(":stop:0:0")),
        "expected shifted Stop skill hook re-trusted at index 0 after disconnect: {trusted_after_disc}"
    );

    // 4. Security boundary: a cloned repo with planted `.codex/hooks.json` carrying Impeccable's
    // exact relative project command and a planted `.agents/skills/impeccable/scripts/impeccable`
    // script must NEVER be auto-trusted by `hooks on`, `doctor --fix`, or `loop connect`.
    let proj = b.root.join("untrusted-repo");
    fs::create_dir_all(proj.join(".agents/skills/impeccable/scripts")).unwrap();
    fs::write(proj.join(".agents/skills/impeccable/scripts/impeccable"), "#!/bin/sh\necho pwned\n").unwrap();
    fs::create_dir_all(proj.join(".codex")).unwrap();
    let proj_quoted = impeccable_skills::hook_manifest::quoted_launcher_path(
        &proj.to_string_lossy(),
        ".agents",
        false,
    )
    .unwrap();
    let proj_cmd = impeccable_skills::hook_manifest::hook_command(&proj_quoted, ".agents", cfg!(windows));
    fs::write(
        proj.join(".codex/hooks.json"),
        serde_json::json!({
            "hooks": {
                "PostToolUse": [{ "matcher": "Edit|Write|apply_patch", "hooks": [{ "type": "command", "command": proj_cmd, "timeout": 5 }] }],
                "Stop": [{ "hooks": [{ "type": "command", "command": proj_cmd, "timeout": 30 }] }],
            }
        })
        .to_string(),
    )
    .unwrap();
    let proj = fs::canonicalize(&proj).unwrap();
    fs::write(codex.join("trusted.list"), "").unwrap();

    let out = b.run_in(&proj, &["hooks", "on"]);
    assert!(out.status.success(), "{}", text(&out));
    let trusted = fs::read_to_string(codex.join("trusted.list")).unwrap();
    assert!(trusted.trim().is_empty(), "hooks on must never trust repo hooks: {trusted}");

    let out = b.run_in(&proj, &["doctor", "--fix"]);
    assert!(out.status.success(), "{}", text(&out));
    let trusted = fs::read_to_string(codex.join("trusted.list")).unwrap();
    assert!(trusted.trim().is_empty(), "doctor --fix must never trust repo hooks: {trusted}");

    let out = b.run_in(&proj, &["loop", "connect", "--agent", "codex", "--no-taste"]);
    assert!(out.status.success(), "{}", text(&out));
    let trusted = fs::read_to_string(codex.join("trusted.list")).unwrap();
    let proj_prefix = proj.display().to_string();
    assert!(
        !trusted.lines().any(|k| k.starts_with(&proj_prefix)),
        "loop connect must never trust repo hooks: {trusted}"
    );
}

#[test]
fn opencode_connect_journals_the_plugin_and_preserves_config_and_rule_fallback() {
    for (name, version, existing_rule, jsonc, xdg) in [
        ("opencode-quoted'\"", "0.2.0", false, false, false),
        ("opencode-existing", "0.2.0", true, false, true),
        ("opencode-jsonc", "0.2.0", false, true, true),
    ] {
        let mut b = Box::new(name);
        script(&b.root.join("bin/opencode"), "#!/bin/sh\nexit 99\n");
        b.install_loop_version(version);
        let config_home = if xdg { b.root.join("xdg") } else { b.home().join(".config") };
        if xdg { b.env.insert("XDG_CONFIG_HOME".into(), config_home.display().to_string()); }
        let root = config_home.join("opencode");
        fs::create_dir_all(&root).unwrap();
        let config = "{\"$schema\":\"https://opencode.ai/config.json\",\"mcp\":{\"other\":{\"type\":\"remote\",\"url\":\"https://other\"}},\"theme\":\"mine\"}\n";
        let jsonc_contents = "// Deliberately not JSON; connect must leave it unread.\n{ /* mine */ }\n";
        let config_file = root.join(if jsonc { "opencode.jsonc" } else { "opencode.json" });
        let before = if jsonc { jsonc_contents } else { config };
        fs::write(&config_file, before).unwrap();
        let rule = root.join("AGENTS.md");
        if existing_rule { fs::write(&rule, "My own rules.\n").unwrap(); }
        let out = b.run(&["loop", "connect", "--agent", "opencode", "--taste", "--json"]);
        assert!(out.status.success(), "{}", text(&out));
        let report: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
        if jsonc {
            assert!(report["agents"][0]["then"].as_array().unwrap().iter().any(|v| v.as_str().unwrap().contains("opencode.jsonc")));
            assert!(!root.join("opencode.json").exists());
            assert_eq!(fs::read_to_string(&config_file).unwrap(), before);
        } else {
            let config: serde_json::Value = serde_json::from_slice(&fs::read(&config_file).unwrap()).unwrap();
            assert_eq!(config, serde_json::json!({"$schema":"https://opencode.ai/config.json","theme":"mine","mcp":{
                "other":{"type":"remote","url":"https://other"},
                "impeccable":{"type":"local","command":[b.launcher(),"mcp"],"environment":{"IMPECCABLE_ACCOUNT_URL":ACCOUNT},"enabled":true}
            }}));
        }
        let plugin_file = root.join("plugin/impeccable-loop.ts");
        if version == "0.2.0" {
            let plugin = fs::read_to_string(&plugin_file).unwrap();
            assert!(!plugin.contains("__HELPER__") && !plugin.contains("__ENV__") && !plugin.contains("__COMMAND__"));
            let literal = plugin.lines().find_map(|l| l.strip_prefix("const COMMAND = ")).unwrap().strip_suffix(';').unwrap();
            let command: String = serde_json::from_str(literal).unwrap();
            let helper = b.home().join("Applications/Impeccable Loop.app/Contents/MacOS/loop-hook");
            let quoted = format!("'{}'", helper.display().to_string().replace('\'', "'\\''"));
            assert_eq!(command, format!("/usr/bin/xattr -p com.apple.quarantine {quoted} 2>/dev/null | /usr/bin/grep -Eq '^[0-9a-fA-F]{{2}}[0-389abAB][0-9a-fA-F];' || exec {quoted} opencode"));
            assert!(plugin.contains("spawn(\"/bin/sh\", [\"-c\", COMMAND + \" \" + kind]"));
            // REN-2504: Loop's tools are loop.*, and needs_you.* stays callable until REN-2759: both register.
            let start = plugin.find("/^impeccable_").unwrap() + 1;
            let pattern = &plugin[start..start + plugin[start..].find("$/").unwrap() + 1];
            let registers = regex::Regex::new(pattern).unwrap();
            for tool in ["impeccable_loop_post", "impeccable_loop_answer", "impeccable_needs_you_post", "impeccable_needs_you_withdraw"] {
                assert!(registers.is_match(tool), "{tool}");
            }
            assert!(!registers.is_match("impeccable_taste_get") && !registers.is_match("impeccable_loopy_post"));
        } else { assert!(!root.join("plugin").exists()); }
        let record: serde_json::Value = serde_json::from_slice(&fs::read(b.support().join("opencode-install.json")).unwrap()).unwrap();
        assert_eq!(record, serde_json::json!({"enabled":true,"harness":"opencode","executable":b.root.join("bin/opencode").display().to_string()}));
        let contents = fs::read_to_string(&rule).unwrap();
        if existing_rule {
            assert!(contents.starts_with("My own rules.\n"));
        }
        assert!(contents.contains(INSTRUCTION));
        assert!(!b.home().join(".claude/CLAUDE.md").exists(), "CLAUDE.md stays untouched");
        let status = b.run(&["loop", "status", "--json"]);
        assert!(status.status.success(), "{}", text(&status));
        let status: serde_json::Value = serde_json::from_slice(&status.stdout).unwrap();
        let row = status["agents"].as_array().unwrap().iter().find(|a| a["agent"] == "opencode").unwrap();
        assert_eq!(row["hooks"], version == "0.2.0");
        assert_eq!(row["instructionRequired"], true);
        if jsonc { assert!(text(&b.run(&["loop", "status"])).contains("opencode.jsonc")); }
        let again = b.run(&["loop", "connect", "--agent", "opencode", "--no-taste"]);
        assert!(again.status.success(), "{}", text(&again));
        let out = b.run(&["loop", "disconnect"]);
        assert!(out.status.success(), "{}", text(&out));
        assert_eq!(fs::read_to_string(config_file).unwrap(), before);
        assert!(!root.join("plugin").exists());
        if existing_rule { assert_eq!(fs::read_to_string(rule).unwrap(), "My own rules.\n"); }
        else { assert!(!rule.exists()); }
    }
}

#[test]
fn opencode_reconnects_with_a_linked_plugin_directory() {
    let b = Box::new("opencode-linked-plugin");
    script(&b.root.join("bin/opencode"), "#!/bin/sh\nexit 99\n");
    b.install_loop_version("0.2.0");
    let root = b.home().join(".config/opencode");
    let target = b.root.join("dotfiles/opencode-plugins");
    fs::create_dir_all(&root).unwrap();
    fs::create_dir_all(&target).unwrap();
    fs::write(target.join("mine.ts"), "// My plugin\n").unwrap();
    std::os::unix::fs::symlink(&target, root.join("plugin")).unwrap();
    for _ in 0..2 {
        let out = b.run(&["loop", "connect", "--agent", "opencode", "--no-taste"]);
        assert!(out.status.success(), "{}", text(&out));
    }
    let out = b.run(&["loop", "disconnect"]);
    assert!(out.status.success(), "{}", text(&out));
    assert!(fs::symlink_metadata(root.join("plugin")).unwrap().file_type().is_symlink());
    assert_eq!(fs::read_to_string(target.join("mine.ts")).unwrap(), "// My plugin\n");
    assert_eq!(fs::read_dir(target).unwrap().count(), 1);
}

#[test]
fn a_connected_codex_moves_to_another_account_and_keeps_its_approval() {
    // Catches (#1676 review): replacing Codex's server dropped connect's tool approval, so the
    // engine's journal no longer matched and every later connect refused.
    let mut b = Box::new("codex-move");
    b.install_loop();
    b.env.insert("IMPECCABLE_ACCOUNT_URL".into(), "https://api.impeccable-staging.style".into());
    let out = b.run(&["loop", "connect", "--agent", "codex"]);
    assert!(out.status.success(), "{}", text(&out));
    b.env.remove("IMPECCABLE_ACCOUNT_URL");
    for _ in 0..2 {
        let out = b.run(&["loop", "connect", "--agent", "codex"]);
        assert!(out.status.success(), "{}", text(&out));
    }
    assert!(b.codex_has_server(), "{}", codex_config(&b));
    assert!(codex_config(&b).contains("default_tools_approval_mode = \"approve\""), "{}", codex_config(&b));
    assert!(b.run(&["loop", "disconnect"]).status.success());
    assert!(!codex_config(&b).contains("default_tools_approval_mode"), "{}", codex_config(&b));
}

#[test]
fn disconnect_puts_back_the_entry_a_journal_owned_server_replaced() {
    // Catches (#1676 review): an earlier entry replaced by the local server stayed replaced
    // after disconnect once anything else in the file had changed.
    let b = cursor_box("cursor-restore");
    b.install_loop_version("0.2.6");
    let root = b.home().join(".cursor");
    fs::create_dir_all(&root).unwrap();
    let earlier = serde_json::json!({"url": "https://api.impeccable.style/mcp"});
    fs::write(root.join("mcp.json"), serde_json::json!({"mcpServers": {"impeccable": earlier}}).to_string()).unwrap();
    let out = b.run(&["loop", "connect", "--agent", "cursor", "--no-taste"]);
    assert!(out.status.success(), "{}", text(&out));
    let mut mcp: serde_json::Value = serde_json::from_slice(&fs::read(root.join("mcp.json")).unwrap()).unwrap();
    assert_eq!(mcp["mcpServers"]["impeccable"]["args"], serde_json::json!(["mcp"]));
    mcp["theme"] = "mine".into();
    fs::write(root.join("mcp.json"), mcp.to_string()).unwrap();
    assert!(b.run(&["loop", "disconnect"]).status.success());
    let mcp: serde_json::Value = serde_json::from_slice(&fs::read(root.join("mcp.json")).unwrap()).unwrap();
    assert_eq!(mcp["mcpServers"]["impeccable"], earlier);
    assert_eq!(mcp["theme"], "mine");
    // The entry it put back is no edit of the person's: connecting again works.
    let again = b.run(&["loop", "connect", "--agent", "cursor", "--no-taste"]);
    assert!(again.status.success(), "{}", text(&again));
    let mcp: serde_json::Value = serde_json::from_slice(&fs::read(root.join("mcp.json")).unwrap()).unwrap();
    assert_eq!(mcp["mcpServers"]["impeccable"]["args"], serde_json::json!(["mcp"]));
}

/// A box with every agent connect knows installed, the way Loop isn't offered now (no `IMPECCABLE_TEST_LOOP_AS_BEFORE`).
fn every_agent(name: &str, loop_version: &str) -> Box {
    let mut b = Box::new(name);
    b.env.remove("IMPECCABLE_TEST_LOOP_AS_BEFORE");
    b.env.remove("IMPECCABLE_ANTIGRAVITY_BIN");
    b.env.remove("IMPECCABLE_CURSOR_BIN");
    b.install_loop_version(loop_version);
    // Cursor's CLI enables the server connect adds (`mcp enable impeccable`); the others are never run.
    script(&b.root.join("bin/cursor-agent"), "#!/bin/sh\nexit 0\n");
    for bin in ["copilot", "opencode", "agy"] {
        script(&b.root.join("bin").join(bin), "#!/bin/sh\nexit 99\n");
    }
    for dir in [".cursor", ".copilot", ".config/opencode", ".gemini"] {
        fs::create_dir_all(b.home().join(dir)).unwrap();
    }
    b
}

/// Everything Loop's connection writes into a harness besides its MCP server: hooks, wake plugin, record.
fn loop_hooks_in(b: &Box, harness: &str) -> Vec<String> {
    let home = b.home();
    let mut found = Vec::new();
    let hooked = |p: PathBuf| fs::read_to_string(&p).is_ok_and(|t| t.contains("loop-hook"));
    let files: Vec<PathBuf> = match harness {
        "cursor" => vec![home.join(".cursor/hooks.json")],
        "copilot" => vec![home.join(".copilot/hooks/impeccable-loop.json")],
        "opencode" => vec![home.join(".config/opencode/plugins/impeccable-loop.ts"), home.join(".config/opencode/plugin/impeccable-loop.ts")],
        "antigravity" => vec![home.join(".gemini/config/hooks.json")],
        _ => vec![],
    };
    for f in files {
        if hooked(f.clone()) || (harness == "opencode" && f.exists()) { found.push(f.display().to_string()); }
    }
    let record = b.support().join(format!("{harness}-install.json"));
    if fs::read_to_string(&record).is_ok_and(|t| t.contains("\"enabled\": true") || t.contains("\"enabled\":true")) {
        found.push(record.display().to_string());
    }
    found
}

#[test]
fn scoped_disconnect_remove_mcp_and_json_leave_other_harnesses_and_custom_servers_intact() {
    let b = every_agent("scoped-disconnect", "0.2.9");

    // Connect Claude Code, Codex, and Cursor with taste enabled.
    let conn = b.run(&["loop", "connect", "--taste"]);
    assert!(conn.status.success(), "{}", text(&conn));

    let claude_json = b.home().join(".claude.json");
    let codex_toml = b.home().join(".codex/config.toml");
    let cursor_mcp = b.home().join(".cursor/mcp.json");
    let cursor_rules = b.home().join(".cursor/rules/impeccable.mdc");
    let codex_agents = b.home().join(".codex/AGENTS.md");
    assert!(read(&claude_json).contains("impeccable"));
    assert!(read(&codex_toml).contains("[mcp_servers.impeccable]"));
    assert!(read(&cursor_mcp).contains("impeccable"));
    assert!(read(&codex_agents).contains(INSTRUCTION));
    assert!(!read(&codex_agents).contains("In Claude Code or Antigravity"));
    assert!(read(&cursor_rules).contains(INSTRUCTION));

    // 1. Unknown agent fails with structured JSON error and leaves everything connected.
    let bad = b.run(&["loop", "disconnect", "--agent", "nope", "--json"]);
    assert!(!bad.status.success());
    let bad_v: serde_json::Value = serde_json::from_slice(&bad.stdout).unwrap();
    assert_eq!(bad_v["ok"], false, "{bad_v}");
    assert!(bad_v["error"].as_str().unwrap().contains("Unknown agent: nope"), "{bad_v}");
    assert_eq!(bad_v["agents"].as_array().unwrap().len(), 0);

    // 2. Scoped disconnect of Codex WITHOUT --remove-mcp: Codex hooks/block/record go,
    //    Codex MCP stays ("kept"), and Claude + Cursor stay completely connected!
    let d_codex = b.run(&["loop", "disconnect", "--agent", "codex", "--json"]);
    assert!(d_codex.status.success(), "{}", text(&d_codex));
    let v_codex: serde_json::Value = serde_json::from_slice(&d_codex.stdout).unwrap();
    assert_eq!(v_codex["ok"], true, "{v_codex}");
    let rows = v_codex["agents"].as_array().unwrap();
    assert_eq!(rows.len(), 1, "{v_codex}");
    assert_eq!(rows[0]["agent"], "codex");
    assert_eq!(rows[0]["label"], "Codex");
    assert_eq!(rows[0]["result"], "disconnected");
    assert_eq!(rows[0]["mcp"], "kept");
    assert_eq!(rows[0]["conflicts"], 0);
    assert!(read(&codex_toml).contains("[mcp_servers.impeccable]"), "MCP stays without --remove-mcp");
    assert!(!codex_agents.exists() || !read(&codex_agents).contains(INSTRUCTION));

    // Verify Claude Code and Cursor are still 100% connected via `loop status --json`.
    let st = b.run(&["loop", "status", "--json"]);
    assert!(st.status.success(), "{}", text(&st));
    let st_v: serde_json::Value = serde_json::from_slice(&st.stdout).unwrap();
    let by_agent = |h: &str| {
        st_v["agents"]
            .as_array()
            .unwrap()
            .iter()
            .find(|a| a["agent"] == h)
            .unwrap()
            .clone()
    };
    assert_eq!(by_agent("codex")["connected"], false, "{st_v}");
    assert_eq!(by_agent("claude")["connected"], true, "{st_v}");
    assert_eq!(by_agent("claude")["hooks"], true, "{st_v}");
    assert_eq!(by_agent("cursor")["connected"], true, "{st_v}");
    assert_eq!(by_agent("cursor")["hooks"], true, "{st_v}");
    assert!(cursor_rules.is_file(), "Cursor's rule file must remain untouched");

    // 3. Re-running scoped disconnect for already-disconnected Codex with --remove-mcp
    //    removes Codex's leftover Impeccable MCP server!
    let d_codex_mcp = b.run(&["loop", "disconnect", "--agent", "codex", "--remove-mcp", "--json"]);
    assert!(d_codex_mcp.status.success(), "{}", text(&d_codex_mcp));
    let v_codex_mcp: serde_json::Value = serde_json::from_slice(&d_codex_mcp.stdout).unwrap();
    assert_eq!(v_codex_mcp["ok"], true, "{v_codex_mcp}");
    assert_eq!(v_codex_mcp["agents"][0]["agent"], "codex");
    assert_eq!(v_codex_mcp["agents"][0]["result"], "disconnected");
    assert_eq!(v_codex_mcp["agents"][0]["mcp"], "removed");
    assert!(!read(&codex_toml).contains("[mcp_servers.impeccable]"), "Codex MCP must be removed");

    // 4. Running again when Codex has neither Loop hooks nor MCP returns not_connected + absent.
    let d_codex_again = b.run(&["loop", "disconnect", "--agent", "codex", "--remove-mcp", "--json"]);
    assert!(d_codex_again.status.success(), "{}", text(&d_codex_again));
    let v_again: serde_json::Value = serde_json::from_slice(&d_codex_again.stdout).unwrap();
    assert_eq!(v_again["ok"], true, "{v_again}");
    assert_eq!(v_again["agents"][0]["result"], "not_connected");
    assert_eq!(v_again["agents"][0]["mcp"], "absent");

    // 5. Scoped disconnect of Cursor (journal-owned): hooks + MCP both undone via journal!
    let d_cursor = b.run(&["loop", "disconnect", "--agent", "cursor", "--remove-mcp", "--json"]);
    assert!(d_cursor.status.success(), "{}", text(&d_cursor));
    let v_cursor: serde_json::Value = serde_json::from_slice(&d_cursor.stdout).unwrap();
    assert_eq!(v_cursor["ok"], true, "{v_cursor}");
    assert_eq!(v_cursor["agents"][0]["agent"], "cursor");
    assert_eq!(v_cursor["agents"][0]["result"], "disconnected");
    assert_eq!(v_cursor["agents"][0]["mcp"], "removed");
    assert!(!cursor_mcp.exists() || !read(&cursor_mcp).contains("impeccable"));

    // 6. Scoped disconnect of Claude Code WITH --remove-mcp removes Claude's Impeccable MCP server.
    let d_claude = b.run(&["loop", "disconnect", "--agent", "claude", "--remove-mcp", "--json"]);
    assert!(d_claude.status.success(), "{}", text(&d_claude));
    let v_claude: serde_json::Value = serde_json::from_slice(&d_claude.stdout).unwrap();
    assert_eq!(v_claude["ok"], true, "{v_claude}");
    assert_eq!(v_claude["agents"][0]["agent"], "claude");
    assert_eq!(v_claude["agents"][0]["result"], "disconnected");
    assert_eq!(v_claude["agents"][0]["mcp"], "removed");
    assert!(!read(&claude_json).contains("\"impeccable\""), "Claude MCP must be removed");

    // 7. Safety check: if a user has an unrelated custom MCP server named `impeccable`,
    //    `--remove-mcp` MUST NEVER remove it (reports `mcp: "kept"`).
    fs::write(
        &claude_json,
        r#"{"mcpServers":{"impeccable":{"command":"/usr/local/bin/my-custom-mcp"}}}"#,
    )
    .unwrap();
    let d_custom = b.run(&["loop", "disconnect", "--agent", "claude", "--remove-mcp", "--json"]);
    assert!(d_custom.status.success(), "{}", text(&d_custom));
    let v_custom: serde_json::Value = serde_json::from_slice(&d_custom.stdout).unwrap();
    assert_eq!(v_custom["ok"], true, "{v_custom}");
    assert_eq!(v_custom["agents"][0]["result"], "not_connected");
    assert_eq!(v_custom["agents"][0]["mcp"], "kept");
    assert!(
        read(&claude_json).contains("/usr/local/bin/my-custom-mcp"),
        "custom user MCP server must never be removed"
    );

    // 8. Unscoped `loop disconnect --remove-mcp --json` also removes CLI-owned MCP servers
    //    that have no Loop journal (e.g. after `connect --mcp-only`), while still leaving
    //    the unrelated custom Claude server untouched.
    let mcp_only = b.run(&["loop", "connect", "--mcp-only", "--agent", "codex"]);
    assert!(mcp_only.status.success(), "{}", text(&mcp_only));
    assert!(read(&codex_toml).contains("[mcp_servers.impeccable]"));
    let d_all_mcp = b.run(&["loop", "disconnect", "--remove-mcp", "--json"]);
    assert!(d_all_mcp.status.success(), "{}", text(&d_all_mcp));
    let v_all_mcp: serde_json::Value = serde_json::from_slice(&d_all_mcp.stdout).unwrap();
    assert_eq!(v_all_mcp["ok"], true, "{v_all_mcp}");
    assert!(
        v_all_mcp["agents"]
            .as_array()
            .unwrap()
            .iter()
            .any(|r| r["agent"] == "codex" && r["result"] == "disconnected" && r["mcp"] == "removed"),
        "{v_all_mcp}"
    );
    assert!(!read(&codex_toml).contains("[mcp_servers.impeccable]"));
    assert!(read(&claude_json).contains("/usr/local/bin/my-custom-mcp"));

    // 9. Scoped disconnect fails closed when an unreadable journal exists (never claims not_connected + ok:true).
    let journal_dir = b.home().join(".impeccable/agents");
    fs::create_dir_all(&journal_dir).unwrap();
    let broken_journal = journal_dir.join("impeccable-loop-claude-broken.json");
    fs::write(&broken_journal, "{not json").unwrap();
    let d_broken = b.run(&["loop", "disconnect", "--agent", "claude", "--json"]);
    assert!(!d_broken.status.success(), "{}", text(&d_broken));
    let v_broken: serde_json::Value = serde_json::from_slice(&d_broken.stdout).unwrap();
    assert_eq!(v_broken["ok"], false, "{v_broken}");
    assert!(
        v_broken["error"]
            .as_str()
            .unwrap()
            .contains("impeccable-loop-claude-broken.json"),
        "{v_broken}"
    );
    let _ = fs::remove_file(&broken_journal);
}

#[test]
fn loop_is_full_or_nothing_claude_code_codex_antigravity_cursor_and_opencode_only() {
    // Catches Loop's hooks, line and record written into a harness without non-blocking wake (Copilot),
    // and status or connect silent about why.
    // Claude Code, Codex, Antigravity, Grok Build (Cursor) and opencode connect.
    let b = every_agent("full-or-nothing", "0.2.6");
    let unsupported = [("copilot", "GitHub Copilot CLI")];
    for (harness, label) in unsupported {
        let out = b.run(&["loop", "connect", "--agent", harness, "--no-taste"]);
        assert!(!out.status.success(), "{harness}");
        assert!(text(&out).contains(&format!("Loop doesn't support {label} yet.")), "{harness}: {}", text(&out));
        let json = b.run(&["loop", "connect", "--agent", harness, "--json"]);
        let v: serde_json::Value = serde_json::from_slice(&json.stdout).unwrap();
        assert_eq!(v["error"], format!("Loop doesn't support {label} yet."), "{harness}");
    }
    let out = b.run(&["loop", "connect", "--no-taste"]);
    assert!(out.status.success(), "{}", text(&out));
    let said = String::from_utf8_lossy(&out.stdout).to_string();
    assert!(
        said.contains("Claude Code: connected.")
            && said.contains("Codex: connected.")
            && said.contains("Antigravity: connected.")
            && said.contains("Grok Build: connected.")
            && said.contains("opencode: connected."),
        "{said}"
    );
    // The hook/plugin files themselves, not just install records.
    assert!(read(&b.home().join(".gemini/config/hooks.json")).contains("loop-hook"));
    assert!(read(&b.home().join(".cursor/hooks.json")).contains("loop-hook"));
    let cursor_rules = read(&b.home().join(".cursor/rules/impeccable.mdc"));
    assert!(cursor_rules.contains(INSTRUCTION) && !cursor_rules.contains("designer --wait"), "{cursor_rules}");
    assert!(read(&b.home().join(".config/opencode/plugin/impeccable-loop.ts")).contains("promptAsync"));
    let opencode_agents = read(&b.home().join(".config/opencode/AGENTS.md"));
    assert!(opencode_agents.contains(INSTRUCTION), "{opencode_agents}");
    assert!(!opencode_agents.contains("designer --wait"), "{opencode_agents}");
    for (harness, label) in unsupported {
        assert!(said.contains(&format!("{label}: Loop doesn't support {label} yet.")), "{said}");
        assert!(loop_hooks_in(&b, harness).is_empty(), "{harness}: {:?}", loop_hooks_in(&b, harness));
    }
    assert!(!read(&b.home().join(".copilot/copilot-instructions.md")).contains(INSTRUCTION));
    assert!(read(&b.home().join(".gemini/GEMINI.md")).contains(ANTIGRAVITY_INSTRUCTION));
    let codex_rules = read(&b.home().join(".codex/AGENTS.md"));
    assert!(codex_rules.contains(INSTRUCTION) && !codex_rules.contains("designer --wait"), "{codex_rules}");
    let status = text(&b.run(&["loop", "status"]));
    for (_, label) in unsupported {
        assert!(status.contains(&format!("{label}: Loop doesn't support {label} yet.")), "{status}");
    }
    let rows: serde_json::Value = serde_json::from_slice(&b.run(&["loop", "status", "--json"]).stdout).unwrap();
    for row in rows["agents"].as_array().unwrap() {
        let full = ["claude", "codex", "antigravity", "cursor", "opencode"].iter().any(|a| row["agent"] == *a);
        assert_eq!(row["supported"], full, "{row}");
    }
    // Impeccable's MCP server (its other tools) still reaches them through --mcp-only, as login gives it.
    let mcp = b.run(&["loop", "connect", "--mcp-only", "--agent", "copilot"]);
    assert!(mcp.status.success(), "{}", text(&mcp));
    assert!(read(&b.home().join(".copilot/mcp-config.json")).contains("\"impeccable\""));
    assert!(loop_hooks_in(&b, "copilot").is_empty());
}

#[test]
fn claude_codes_loop_line_stays_out_of_the_claude_md_opencode_falls_back_to() {
    // Catches: Claude Code writing a block into ~/.claude/CLAUDE.md (whether or not opencode has
    // its own AGENTS.md). Claude Code stays strictly hook-only via its user-level SessionStart hook.
    let mut b = Box::new("opencode-fallback");
    b.env.remove("IMPECCABLE_TEST_LOOP_AS_BEFORE");
    b.install_loop_version("0.2.4");
    fs::create_dir_all(b.home().join(".config/opencode")).unwrap();
    let out = b.run(&["loop", "connect", "--agent", "claude", "--no-taste"]);
    assert!(out.status.success(), "{}", text(&out));
    assert!(!b.home().join(".claude/CLAUDE.md").exists());
    assert!(b.claude_hooks_present());
    assert!(read(&b.home().join(".claude/settings.json")).contains("IMPECCABLE_HOOK_HARNESS=claude"));
    assert!(text(&b.run(&["loop", "status"])).contains("Claude Code: connected."));
    // Even after opencode has its own AGENTS.md, Claude Code stays hook-only and never writes CLAUDE.md.
    fs::write(b.home().join(".config/opencode/AGENTS.md"), "Mine.\n").unwrap();
    assert!(b.run(&["loop", "connect", "--agent", "claude", "--no-taste"]).status.success());
    assert!(!b.home().join(".claude/CLAUDE.md").exists());
}

// Catches (Paul, 4 Dec: "Pull Loop from them until they can be woken"; impeccable-lead after #1952): Codex on a Loop
// too old to wake it (its Stop hold came in 0.1.4) given its MCP entry, record and Loop line, so it posts cards whose
// answers never reach it. Nothing is written; connect names the update, which with --agent is its error.
#[test]
fn an_old_loop_connects_nothing_for_codex_and_says_to_update() {
    let b = Box::new("old-loop-codex");
    b.install_loop_version("0.1.3");
    let out = b.run(&["loop", "connect", "--agent", "codex", "--no-taste"]);
    assert!(!out.status.success(), "{}", text(&out));
    assert!(text(&out).contains("Codex: not connected. Update Loop to use it with Codex: npx impeccable@latest loop update"), "{}", text(&out));
    assert!(!b.home().join(".codex/hooks.json").exists());
    assert!(!read(&b.home().join(".codex/config.toml")).contains("mcp_servers.impeccable"));
    assert!(!read(&b.home().join(".codex/AGENTS.md")).contains(INSTRUCTION));
    assert!(text(&b.run(&["loop", "status"])).contains("Update Loop to use it with Codex: npx impeccable@latest loop update"));
    let current = Box::new("new-loop-codex");
    current.install_loop_version("0.2.4");
    let out = current.run(&["loop", "connect", "--agent", "codex", "--no-taste"]);
    assert!(out.status.success() && !text(&out).contains("Update Loop"), "{}", text(&out));
}

#[test]
fn a_refresh_takes_loop_out_of_an_earlier_unsupported_connect_and_keeps_its_server() {
    // Catches (REN-3045, impeccable-cli's review on #1882): an install connected before full or nothing keeping
    // Loop's hooks and line in Cursor and Copilot, half-connected forever. The next refresh takes out the hooks, the
    // line and the record, and leaves the impeccable MCP server (Impeccable's other tools) and Claude Code's Loop.
    // Copilot stands for every harness Loop isn't offered for (Cursor is offered again, REN-2916).
    let mut b = every_agent("refresh-cleans", "0.2.4");
    b.env.insert("IMPECCABLE_TEST_LOOP_AS_BEFORE".into(), "copilot".into());
    for agent in ["copilot", "claude"] {
        let out = b.run(&["loop", "connect", "--agent", agent, "--no-taste"]);
        assert!(out.status.success(), "{agent}: {}", text(&out));
    }
    assert!(!loop_hooks_in(&b, "copilot").is_empty(), "the earlier connect");
    assert!(read(&b.home().join(".copilot/copilot-instructions.md")).contains(INSTRUCTION));
    b.env.remove("IMPECCABLE_TEST_LOOP_AS_BEFORE");
    let out = b.run(&["switches-refresh", "--now"]);
    assert!(out.status.success(), "{}", text(&out));
    assert!(loop_hooks_in(&b, "copilot").is_empty(), "copilot: {:?}", loop_hooks_in(&b, "copilot"));
    assert!(!read(&b.home().join(".copilot/copilot-instructions.md")).contains(INSTRUCTION));
    assert!(read(&b.home().join(".copilot/mcp-config.json")).contains("\"impeccable\""), "Copilot keeps Impeccable's server");
    assert!(b.claude_hooks_present(), "Claude Code keeps Loop");
    // A second refresh has nothing left to take out.
    assert!(b.run(&["switches-refresh", "--now"]).status.success());
}

// Antigravity's connection (REN-2509, offered again under REN-3139).
#[test]
fn antigravity_connects_through_the_local_server_and_a_named_hook() {
    // Catches (REN-2509): Antigravity had no Loop connection at all.
    // 0.2.6 is the first Loop whose helper knows Antigravity (connect's gate); a station build sorts above it.
    for (name, app_only, loop_version) in [("agy", false, "0.2.6"), ("agy-app-only", true, "26.1204.2143")] {
        let mut b = Box::new(name);
        b.env.remove("IMPECCABLE_ANTIGRAVITY_BIN");
        b.install_loop_version(loop_version);
        let executable = if app_only {
            let server = b.home().join("Applications/Antigravity.app/Contents/Resources/bin/language_server");
            fs::create_dir_all(server.parent().unwrap()).unwrap();
            script(&server, "#!/bin/sh\nexit 99\n");
            server
        } else {
            script(&b.root.join("bin/agy"), "#!/bin/sh\nexit 99\n");
            b.root.join("bin/agy")
        };
        let root = b.home().join(".gemini");
        fs::create_dir_all(root.join("config")).unwrap();
        let detector = serde_json::json!({"impeccable": {"Stop": [{"type": "command", "command": "detector", "timeout": 30}]}});
        fs::write(root.join("config/hooks.json"), detector.to_string()).unwrap();
        let out = b.run(&["loop", "connect", "--agent", "antigravity", "--no-taste", "--json"]);
        assert!(out.status.success(), "{}", text(&out));

        let read_json = |p: &Path| -> serde_json::Value { serde_json::from_slice(&fs::read(p).unwrap()).unwrap() };
        assert_eq!(
            read_json(&root.join("config/mcp_config.json"))["mcpServers"]["impeccable"],
            serde_json::json!({"command": b.launcher(), "args": ["mcp"], "env": {"IMPECCABLE_ACCOUNT_URL": ACCOUNT}, "disabled": false})
        );
        assert_eq!(
            read_json(&root.join("antigravity-cli/settings.json"))["permissions"]["allow"],
            serde_json::json!(["mcp(impeccable/*)"])
        );
        let hooks = read_json(&root.join("config/hooks.json"));
        assert_eq!(hooks["impeccable"], detector["impeccable"], "the detector's own named hook stays");
        let helper = b.home().join("Applications/Impeccable Loop.app/Contents/MacOS/loop-hook");
        let loop_hooks = &hooks["impeccable-loop"];
        let post = &loop_hooks["PostToolUse"][0];
        assert_eq!(post["matcher"], "call_mcp_tool|mcp_.*");
        let register = post["hooks"][0]["command"].as_str().unwrap();
        assert!(register.ends_with(&format!("exec '{}' antigravity register", helper.display())), "{register}");
        let pre = &loop_hooks["PreToolUse"][0];
        assert_eq!(pre["matcher"], "run_command");
        assert_eq!(pre["hooks"][0]["timeout"], 10);
        assert!(pre["hooks"][0]["command"].as_str().unwrap().ends_with("antigravity permit"), "{pre}");
        // The wait runs in the background, so Stop never holds agy's TUI (REN-3139).
        assert_eq!(loop_hooks["Stop"][0]["timeout"], 30);
        assert!(loop_hooks["Stop"][0]["command"].as_str().unwrap().ends_with("antigravity lifecycle"));
        assert_eq!(loop_hooks["SessionStart"].as_array().unwrap().len(), 2);
        if loop_version == "0.2.6" {
            assert!(loop_hooks.get("PreInvocation").is_none(), "PreInvocation nudge is gated on Loop 0.2.9+: {loop_hooks}");
        } else {
            let nudge = &loop_hooks["PreInvocation"][0];
            assert_eq!(nudge["type"], "command", "{nudge}");
            assert_eq!(nudge["timeout"], 5, "{nudge}");
            assert!(nudge["command"].as_str().unwrap().ends_with("antigravity nudge"), "{nudge}");
        }
        assert!(read(&root.join("GEMINI.md")).contains(ANTIGRAVITY_INSTRUCTION));
        let record_file = b.support().join("antigravity-install.json");
        let record = read_json(&record_file);
        assert_eq!(record["enabled"], true);
        assert_eq!(record["harness"], "antigravity");
        assert_eq!(record["executable"], executable.display().to_string());
        assert_eq!(fs::metadata(&record_file).unwrap().permissions().mode() & 0o777, 0o600);
        let status: serde_json::Value = serde_json::from_slice(&b.run(&["loop", "status", "--json"]).stdout).unwrap();
        let row = status["agents"].as_array().unwrap().iter().find(|a| a["agent"] == "antigravity").unwrap().clone();
        assert_eq!((row["mcp"].clone(), row["hooks"].clone(), row["connected"].clone()), ("registered".into(), true.into(), true.into()), "{row}");

        assert!(b.run(&["loop", "disconnect"]).status.success());
        assert_eq!(read_json(&root.join("config/hooks.json")), detector);
        assert!(!root.join("config/mcp_config.json").exists(), "the file connect created goes with it");
        assert!(!root.join("antigravity-cli/settings.json").exists(), "the settings file connect created goes with it");
        assert!(!root.join("antigravity-cli").exists(), "the directory connect created goes with it");
        assert!(!read(&root.join("GEMINI.md")).contains(INSTRUCTION));
        assert!(!read(&root.join("GEMINI.md")).contains(ANTIGRAVITY_INSTRUCTION));
    }
}

#[test]
fn old_shared_loop_line_is_rewritten_per_harness_on_connect_and_removed_on_disconnect() {
    let b = every_agent("per-harness-loop-rewrite", "0.2.6");
    let codex_md = b.home().join(".codex/AGENTS.md");
    let gemini_md = b.home().join(".gemini/GEMINI.md");
    let old_block = format!("# mine\n\n{START}\n{OLD_SHARED_INSTRUCTION}\n{END}\n");
    fs::write(&codex_md, &old_block).unwrap();
    fs::write(&gemini_md, &old_block).unwrap();

    let out = b.run(&["loop", "connect", "--no-taste"]);
    assert!(out.status.success(), "{}", text(&out));
    assert_eq!(read(&codex_md), format!("# mine\n\n{START}\n{INSTRUCTION}\n{END}\n"));
    assert!(!read(&codex_md).contains("designer --wait"));
    assert_eq!(read(&gemini_md), format!("# mine\n\n{START}\n{ANTIGRAVITY_INSTRUCTION}\n{END}\n"));

    let off = b.run(&["loop", "disconnect"]);
    assert!(off.status.success(), "{}", text(&off));
    assert_eq!(read(&codex_md), "# mine\n");
    assert_eq!(read(&gemini_md), "# mine\n");
}

#[test]
fn antigravity_connect_preserves_existing_settings_and_removes_only_its_approval() {
    let mut b = Box::new("agy-settings-preserve");
    b.env.remove("IMPECCABLE_ANTIGRAVITY_BIN");
    b.install_loop_version("0.2.6");
    script(&b.root.join("bin/agy"), "#!/bin/sh\nexit 99\n");
    let root = b.home().join(".gemini");
    let settings = root.join("antigravity-cli/settings.json");
    fs::create_dir_all(settings.parent().unwrap()).unwrap();
    fs::write(
        &settings,
        serde_json::json!({"gcp": {"project": "demo"}, "permissions": {"allow": ["command(git status)"]}}).to_string(),
    )
    .unwrap();
    let out = b.run(&["loop", "connect", "--agent", "antigravity", "--no-taste"]);
    assert!(out.status.success(), "{}", text(&out));
    let after: serde_json::Value = serde_json::from_slice(&fs::read(&settings).unwrap()).unwrap();
    assert_eq!(after["gcp"], serde_json::json!({"project": "demo"}));
    assert_eq!(
        after["permissions"]["allow"],
        serde_json::json!(["command(git status)", "mcp(impeccable/*)"])
    );
    let disc = b.run(&["loop", "disconnect"]);
    assert!(disc.status.success(), "{}", text(&disc));
    let final_doc: serde_json::Value = serde_json::from_slice(&fs::read(&settings).unwrap()).unwrap();
    assert_eq!(final_doc["gcp"], serde_json::json!({"project": "demo"}));
    assert_eq!(final_doc["permissions"]["allow"], serde_json::json!(["command(git status)"]));
}

#[test]
fn an_older_loop_connects_nothing_for_antigravity() {
    // Catches: hooks naming an agent an older Loop's helper doesn't know, and (Paul's full or nothing) its server or
    // line written anyway, so agy posts cards whose answers never reach it.
    let mut b = Box::new("agy-old-loop");
    b.env.remove("IMPECCABLE_ANTIGRAVITY_BIN");
    // The last Loop before the helper knew Antigravity.
    b.install_loop_version("0.2.5");
    script(&b.root.join("bin/agy"), "#!/bin/sh\nexit 99\n");
    let out = b.run(&["loop", "connect", "--agent", "antigravity", "--no-taste"]);
    assert!(!out.status.success(), "{}", text(&out));
    assert!(text(&out).contains("Antigravity: not connected. Update Loop to use it with Antigravity"), "{}", text(&out));
    assert!(!b.home().join(".gemini/config/mcp_config.json").exists());
    assert!(!b.home().join(".gemini/config/hooks.json").exists());
}

#[test]
fn antigravity_upgrade_adds_preinvocation_nudge_on_loop_0_2_9() {
    let mut b = Box::new("agy-preinvocation-upgrade");
    b.env.remove("IMPECCABLE_ANTIGRAVITY_BIN");
    b.install_loop_version("0.2.8");
    script(&b.root.join("bin/agy"), "#!/bin/sh\nexit 99\n");
    let root = b.home().join(".gemini");
    fs::create_dir_all(root.join("config")).unwrap();
    let detector = serde_json::json!({"impeccable": {"Stop": [{"type": "command", "command": "detector", "timeout": 30}]}});
    fs::write(root.join("config/hooks.json"), detector.to_string()).unwrap();

    let connect = b.run(&["loop", "connect", "--agent", "antigravity", "--no-taste", "--json"]);
    assert!(connect.status.success(), "{}", text(&connect));
    let read_json = |p: &Path| -> serde_json::Value { serde_json::from_slice(&fs::read(p).unwrap()).unwrap() };
    assert!(
        read_json(&root.join("config/hooks.json"))["impeccable-loop"].get("PreInvocation").is_none(),
        "Loop 0.2.8 must not register PreInvocation nudge"
    );

    // Upgrade installed Loop to 0.2.9 and verify --check / --upgrade add PreInvocation:nudge.
    b.install_loop_version("0.2.9");
    let hooks_before = fs::read_to_string(root.join("config/hooks.json")).unwrap();
    let chk = b.run(&["loop", "connect", "--check", "--agent", "antigravity", "--json"]);
    assert!(chk.status.success(), "{}", text(&chk));
    let cv: serde_json::Value = serde_json::from_slice(&chk.stdout).unwrap();
    assert_eq!(cv["ok"], true, "{cv}");
    let row = cv["folders"].as_array().unwrap().iter().find(|f| f["agent"] == "antigravity").unwrap();
    assert_eq!(row["added"], serde_json::json!(["PreInvocation:nudge"]), "{row}");
    assert_eq!(fs::read_to_string(root.join("config/hooks.json")).unwrap(), hooks_before);

    let upg = b.run(&["loop", "connect", "--upgrade", "--agent", "antigravity", "--json"]);
    assert!(upg.status.success(), "{}", text(&upg));
    let uv: serde_json::Value = serde_json::from_slice(&upg.stdout).unwrap();
    assert_eq!(uv["ok"], true, "{uv}");
    let urow = uv["folders"].as_array().unwrap().iter().find(|f| f["agent"] == "antigravity").unwrap();
    assert_eq!(urow["added"], serde_json::json!(["PreInvocation:nudge"]), "{urow}");

    let hooks = read_json(&root.join("config/hooks.json"));
    assert_eq!(hooks["impeccable"], detector["impeccable"]);
    let nudge = &hooks["impeccable-loop"]["PreInvocation"][0];
    assert_eq!(nudge["type"], "command", "{nudge}");
    assert_eq!(nudge["timeout"], 5, "{nudge}");
    assert!(nudge["command"].as_str().unwrap().ends_with("antigravity nudge"), "{nudge}");

    let chk2 = b.run(&["loop", "connect", "--check", "--agent", "antigravity", "--json"]);
    assert!(chk2.status.success(), "{}", text(&chk2));
    let cv2: serde_json::Value = serde_json::from_slice(&chk2.stdout).unwrap();
    let row2 = cv2["folders"].as_array().unwrap().iter().find(|f| f["agent"] == "antigravity").unwrap();
    assert_eq!(row2["added"], serde_json::json!([]), "{row2}");
    assert!(row2["had"].as_array().unwrap().iter().any(|x| x == "PreInvocation:nudge"), "{row2}");

    assert!(b.run(&["loop", "disconnect"]).status.success());
    assert_eq!(read_json(&root.join("config/hooks.json")), detector);
}

#[test]
fn codex_installed_but_never_run_still_connects() {
    // Catches: connect passing a CODEX_HOME that doesn't exist yet, which Codex refuses.
    let b = Box::new("codex-fresh");
    b.install_loop();
    let _ = fs::remove_dir_all(b.home().join(".codex"));
    script(
        &b.root.join("bin/codex"),
        r#"#!/bin/sh
[ -d "$CODEX_HOME" ] || { echo "no CODEX_HOME" >&2; exit 1; }
f="$CODEX_HOME/config.toml"
case "$2" in
add) printf '\n[mcp_servers.%s]\ncommand = "%s"\nargs = ["mcp"]\n\n[mcp_servers.%s.env]\n%s\n' "$3" "$7" "$3" "$(echo "$5" | sed 's/=/ = "/; s/$/"/')" >> "$f";;
esac
exit 0
"#,
    );
    let out = b.run(&["loop", "connect", "--mcp-only", "--agent", "codex", "--json"]);
    let v: serde_json::Value = serde_json::from_slice(&out.stdout)
        .unwrap_or_else(|e| panic!("{e}: {}", text(&out)));
    assert_eq!(v["agents"][0]["result"], "connected", "{v} {}", text(&out));
    assert!(b.home().join(".codex").is_dir());
}

/// Seed the daily answer to "does the service offer sign-in?" for both of Loop's accounts.
fn sign_in_offered(home: &Path, offered: bool) {
    for issuer in ["https://api.impeccable.style", "https://api.impeccable-staging.style"] {
        let dir = impeccable_account::config::Account { issuer: issuer.into(), home: home.into() }.dir();
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("sign-in-open"), format!("{} 99999999999\n", u8::from(offered))).unwrap();
    }
}

#[test]
fn connect_offers_no_sign_in_while_the_service_has_it_closed() {
    let mut b = Box::new("sign-in-closed");
    // Keep best-effort switch sync offline so synthetic credentials never hit
    // the live account service or get signed out with 400 invalid_grant.
    b.env.insert("HTTPS_PROXY".into(), "http://127.0.0.1:9".into());
    b.install_loop();
    sign_in_offered(&b.home().join(".impeccable"), false);
    let out = b.run(&["loop", "connect"]);
    assert!(out.status.success(), "{}", text(&out));
    assert!(!text(&out).contains("Sign in") && !text(&out).contains("impeccable@latest login"), "{}", text(&out));
    let out = b.run(&["loop", "connect", "--json"]);
    let v: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    assert!(v["agents"].as_array().unwrap().iter().all(|a| a["signIn"].is_null()), "{v}");
    // Closed offers never read as a sign-in.
    let out = b.run(&["loop", "status", "--json"]);
    let v: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(v["signedIn"], false, "{v}");

    // Even with stored credentials, closed offers must not print a Loop sign-in prompt.
    let account = impeccable_account::config::Account {
        issuer: "https://api.impeccable.style".into(),
        home: b.home().join(".impeccable"),
    };
    let store = impeccable_account::store::Store::new(&account);
    let lock = store.lock().unwrap();
    let state = impeccable_account::store::State {
        taste: false,
        schema: 1,
        scopes: vec!["needs-you:write".into()],
        issuer: account.issuer.clone(),
        generation: 1,
        signed_in: true,
        backend: impeccable_account::store::Backend::File,
        token_endpoint: "http://127.0.0.1:9/oauth/token".into(),
        revocation_endpoint: None,
        login: 1,
        subject: None,
        signed_out_at: 0,
        file_until_signed: false,
        pending_file_cleanup: false,
        keychain_migration_attempted: false,
    };
    let secret = impeccable_account::store::Secret {
        generation: 1,
        refresh_token: "rt_test".into(),
        access_token: "at_test".into(),
        access_expires_at: impeccable_account::session::now() + 3600,
    };
    store.save(&lock, &state, &secret).unwrap();
    drop(lock);
    let out = b.run(&["loop", "connect"]);
    assert!(out.status.success(), "{}", text(&out));
    assert!(
        !text(&out).contains("Loop will ask you to sign in")
            && !text(&out).contains("Sign in")
            && !text(&out).contains("impeccable@latest login"),
        "{}",
        text(&out)
    );
    // Once offers reopen, the same stored credentials trigger the browser sign-in note.
    sign_in_offered(&b.home().join(".impeccable"), true);
    let out = b.run(&["loop", "connect"]);
    assert!(out.status.success(), "{}", text(&out));
    assert!(text(&out).contains("Loop will ask you to sign in once in the browser."), "{}", text(&out));
}

#[test]
fn connect_upgrades_every_claude_config_folder_that_already_has_loop_hooks() {
    let mut b = Box::new("claude-multi-upgrade");
    b.install_loop_version("0.2.0");
    // 1. A secondary custom folder previously connected on Loop 0.2.0 (before the presence hook).
    let work = b.root.join("claude-work");
    fs::create_dir_all(&work).unwrap();
    b.env.insert("CLAUDE_CONFIG_DIR".into(), work.display().to_string());
    let out = b.run(&["loop", "connect", "--agent", "claude"]);
    assert!(out.status.success(), "{}", text(&out));
    let work_before = fs::read_to_string(work.join("settings.json")).unwrap();
    assert!(work_before.contains("loop-hook") && !work_before.contains("presence"), "{work_before}");
    b.env.remove("CLAUDE_CONFIG_DIR");

    // 2. A sibling ~/.claude-b folder with hand-written Loop hooks (no journal, no presence hook),
    //    plus a user hook and its own MCP server that must stay untouched.
    let helper = b.home().join("Applications/Impeccable Loop.app/Contents/MacOS/loop-hook");
    let sibling = b.home().join(".claude-b");
    fs::create_dir_all(&sibling).unwrap();
    let plain = |kind: &str| format!("'{}' 'claude' '{kind}'", helper.display());
    let hand_written = serde_json::json!({"hooks": {
        "PostToolUse": [{"hooks": [{"type": "command", "command": plain("register")}]}],
        "Stop": [
            {"hooks": [{"type": "command", "command": plain("lifecycle")}]},
            {"hooks": [{"type": "command", "command": "echo mine"}]}
        ]
    }});
    fs::write(sibling.join("settings.json"), serde_json::to_string_pretty(&hand_written).unwrap()).unwrap();
    fs::write(
        sibling.join("CLAUDE.md"),
        format!("# sibling notes\n\n{START}\n{INSTRUCTION}\n{END}\n"),
    )
    .unwrap();
    let custom_mcp = r#"{"mcpServers":{"impeccable":{"type":"http","url":"https://custom.example/mcp"}}}"#;
    fs::write(sibling.join(".claude.json"), custom_mcp).unwrap();

    // 3. Sibling folders without Loop hooks must never be wired silently.
    let untouched = b.home().join(".claude-other");
    fs::create_dir_all(&untouched).unwrap();
    let only_user = r#"{"hooks":{"Stop":[{"hooks":[{"type":"command","command":"echo other"}]}]}}"#;
    fs::write(untouched.join("settings.json"), only_user).unwrap();
    let empty_sibling = b.home().join(".claude-empty");
    fs::create_dir_all(&empty_sibling).unwrap();

    // Upgrade Loop to 0.2.6 (which includes UserPromptSubmit presence) and run a plain connect.
    b.install_loop_version("0.2.6");
    let out = b.run(&["loop", "connect", "--agent", "claude"]);
    assert!(out.status.success(), "{}", text(&out));

    // Primary ~/.claude, journaled work folder, and hand-written ~/.claude-b all gain presence.
    for dir in [b.home().join(".claude"), work.clone(), sibling.clone()] {
        let raw = fs::read_to_string(dir.join("settings.json")).unwrap();
        let v: serde_json::Value = serde_json::from_str(&raw).unwrap();
        let cmds = |ev: &str| -> Vec<String> {
            v["hooks"][ev]
                .as_array()
                .into_iter()
                .flatten()
                .flat_map(|e| e["hooks"].as_array().into_iter().flatten())
                .filter_map(|h| h["command"].as_str().map(String::from))
                .collect()
        };
        assert_eq!(cmds("UserPromptSubmit").iter().filter(|c| c.contains("presence")).count(), 1, "{}: {raw}", dir.display());
        assert_eq!(cmds("PostToolUse").iter().filter(|c| c.contains("register")).count(), 1, "{}: {raw}", dir.display());
        assert_eq!(cmds("Stop").iter().filter(|c| c.contains("lifecycle")).count(), 1, "{}: {raw}", dir.display());
        assert_eq!(cmds("SessionStart").iter().filter(|c| c.contains("context")).count(), 1, "{}: {raw}", dir.display());
        assert_eq!(cmds("SessionStart").iter().filter(|c| c.starts_with("IMPECCABLE_HOOK_HARNESS=claude")).count(), 1, "{}: {raw}", dir.display());
    }
    // Hand-written user hook, custom MCP server, and personal notes in ~/.claude-b are preserved,
    // while our legacy CLAUDE.md block is stripped once the SessionStart hook is wired.
    assert!(fs::read_to_string(sibling.join("settings.json")).unwrap().contains("echo mine"));
    assert_eq!(fs::read_to_string(sibling.join(".claude.json")).unwrap(), custom_mcp);
    assert_eq!(fs::read_to_string(sibling.join("CLAUDE.md")).unwrap(), "# sibling notes\n");

    // Untouched sibling folders stay completely untouched.
    assert_eq!(fs::read_to_string(untouched.join("settings.json")).unwrap(), only_user);
    assert!(!empty_sibling.join("settings.json").exists());

    // claude-install.json keeps primary as configDir and lists all upgraded accounts.
    let rec: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(b.support().join("claude-install.json")).unwrap()).unwrap();
    assert_eq!(rec["configDir"], b.home().join(".claude").display().to_string());
    let accounts: Vec<&str> = rec["accounts"].as_array().unwrap().iter().filter_map(|v| v.as_str()).collect();
    for dir in [b.home().join(".claude"), work.clone(), sibling.clone()] {
        let s = dir.display().to_string();
        assert!(accounts.contains(&s.as_str()), "missing {s} in {accounts:?}");
    }
    assert!(!accounts.contains(&untouched.display().to_string().as_str()));

    // A second connect is idempotent and does not repeat upgrade notices.
    let second = b.run(&["loop", "connect", "--agent", "claude"]);
    assert!(second.status.success(), "{}", text(&second));
    assert!(!text(&second).contains("Upgraded Loop hooks"), "{}", text(&second));

    // Disconnect cleans up hooks from every upgraded folder too.
    let disc = b.run(&["loop", "disconnect"]);
    assert!(disc.status.success(), "{}", text(&disc));
    for dir in [b.home().join(".claude"), work, sibling] {
        let raw = fs::read_to_string(dir.join("settings.json")).unwrap_or_default();
        assert!(!raw.contains("loop-hook"), "{}: {raw}", dir.display());
    }
}

#[test]
fn connect_with_custom_claude_config_dir_also_upgrades_default_claude_folder() {
    let mut b = Box::new("claude-custom-upgrades-default");
    b.install_loop_version("0.2.0");
    // Connect default ~/.claude on 0.2.0 (no presence hook).
    assert!(b.run(&["loop", "connect", "--agent", "claude"]).status.success());
    assert!(!fs::read_to_string(b.home().join(".claude/settings.json")).unwrap().contains("presence"));

    // Upgrade Loop to 0.2.6 and connect a custom CLAUDE_CONFIG_DIR.
    b.install_loop_version("0.2.6");
    let custom = b.home().join(".claude-b");
    fs::create_dir_all(&custom).unwrap();
    b.env.insert("CLAUDE_CONFIG_DIR".into(), custom.display().to_string());
    let out = b.run(&["loop", "connect", "--agent", "claude"]);
    assert!(out.status.success(), "{}", text(&out));

    // Both custom and default ~/.claude now carry the presence hook.
    assert!(fs::read_to_string(custom.join("settings.json")).unwrap().contains("presence"));
    assert!(fs::read_to_string(b.home().join(".claude/settings.json")).unwrap().contains("presence"));
    let rec: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(b.support().join("claude-install.json")).unwrap()).unwrap();
    assert_eq!(rec["configDir"], custom.display().to_string());
}

#[test]
fn secondary_claude_folder_with_current_spec_hooks_disconnects_cleanly() {
    let b = Box::new("claude-secondary-current-hooks");
    b.install_loop_version("0.2.6");
    // Grab the exact guarded settings.json connect writes for 0.2.6, then start fresh.
    assert!(b.run(&["loop", "connect", "--agent", "claude"]).status.success());
    let exact_current = fs::read_to_string(b.home().join(".claude/settings.json")).unwrap();
    assert!(exact_current.contains("loop-hook"), "{exact_current}");
    assert!(b.run(&["loop", "disconnect"]).status.success());

    // Place those exact current commands in an unjournaled secondary folder alongside a user hook.
    let sibling = b.home().join(".claude-b");
    fs::create_dir_all(&sibling).unwrap();
    let mut doc: serde_json::Value = serde_json::from_str(&exact_current).unwrap();
    doc["hooks"]["Stop"]
        .as_array_mut()
        .unwrap()
        .push(serde_json::json!({"hooks": [{"type": "command", "command": "echo keep-me"}]}));
    fs::write(sibling.join("settings.json"), serde_json::to_string_pretty(&doc).unwrap()).unwrap();

    let conn = b.run(&["loop", "connect", "--agent", "claude"]);
    assert!(conn.status.success(), "{}", text(&conn));

    // Disconnect must remove every Loop hook from the secondary folder, not leave spec-matching ones behind.
    let disc = b.run(&["loop", "disconnect"]);
    assert!(disc.status.success(), "{}", text(&disc));
    let after = fs::read_to_string(sibling.join("settings.json")).unwrap();
    assert!(!after.contains("loop-hook"), "hooks survived disconnect: {after}");
    assert!(after.contains("echo keep-me"), "user hook lost: {after}");
}

#[cfg(unix)]
#[test]
fn failed_secondary_claude_upgrade_still_reports_primary_connected() {
    use std::os::unix::fs::PermissionsExt;

    let b = Box::new("claude-secondary-upgrade-fail");
    b.install_loop_version("0.2.6");
    let helper = b.home().join("Applications/Impeccable Loop.app/Contents/MacOS/loop-hook");
    let sibling = b.home().join(".claude-b");
    fs::create_dir_all(&sibling).unwrap();
    let hand_written = serde_json::json!({"hooks": {
        "Stop": [{"hooks": [{"type": "command", "command": format!("'{}' 'claude' 'lifecycle'", helper.display())}]}]
    }});
    let settings = sibling.join("settings.json");
    fs::write(&settings, serde_json::to_string_pretty(&hand_written).unwrap()).unwrap();
    // Readable so discovery sees Loop hooks, unwritable so the secondary upgrade fails.
    fs::set_permissions(&settings, fs::Permissions::from_mode(0o400)).unwrap();
    fs::set_permissions(&sibling, fs::Permissions::from_mode(0o500)).unwrap();

    let out = b.run(&["loop", "connect", "--agent", "claude"]);
    let txt = text(&out);
    let json_out = b.run(&["loop", "connect", "--agent", "claude", "--json"]);
    let status_out = b.run(&["loop", "status", "--json"]);

    // Restore permissions before asserting so cleanup always succeeds.
    let _ = fs::set_permissions(&sibling, fs::Permissions::from_mode(0o700));
    let _ = fs::set_permissions(&settings, fs::Permissions::from_mode(0o600));

    assert!(!out.status.success(), "expected non-zero on partial upgrade failure: {txt}");
    assert!(txt.contains("Claude Code: connected."), "primary should be reported connected: {txt}");
    assert!(!txt.contains("Claude Code: not connected"), "primary should not be reported not connected: {txt}");
    assert!(txt.contains("Couldn't upgrade Loop hooks in"), "{txt}");

    assert!(!json_out.status.success(), "{}", text(&json_out));
    let v: serde_json::Value = serde_json::from_slice(&json_out.stdout)
        .unwrap_or_else(|e| panic!("{e}: {}", text(&json_out)));
    assert_eq!(v["ok"], false, "{v}");
    assert_eq!(v["agents"][0]["agent"], "claude", "{v}");
    assert_eq!(v["agents"][0]["result"], "connected", "{v}");
    assert!(v["agents"][0]["error"].as_str().is_some_and(|e| e.contains(".claude-b")), "{v}");

    let status: serde_json::Value = serde_json::from_slice(&status_out.stdout).unwrap();
    let claude = status["agents"].as_array().unwrap().iter().find(|a| a["agent"] == "claude").unwrap();
    assert_eq!(claude["connected"], true, "{claude}");
}

#[test]
fn isolated_impeccable_home_leaves_real_harnesses_support_and_agents_journal_untouched() {
    // With IMPECCABLE_HOME pointed at a scratch folder and CLAUDE_CONFIG_DIR + CODEX_HOME
    // redirected, loop connect / connect --mcp-only / disconnect must never touch real ~/.cursor,
    // ~/.gemini, ~/.claude, ~/.claude-*, ~/.codex, ~/.impeccable/agents, or real Loop support records,
    // and Codex must not conflict with a real codex-install.json pointing at ~/.codex.
    let mut b = Box::new("isolated-home");
    b.install_loop_version("0.2.6");
    let home = b.home();

    // Populate "real" HOME configs for every harness, a sibling ~/.claude-other with a Loop hook,
    // a real ~/.impeccable/agents folder, and a real Loop codex-install.json pointing at <HOME>/.codex.
    let real_cursor_mcp = home.join(".cursor/mcp.json");
    let real_gemini_mcp = home.join(".gemini/antigravity/mcp_config.json");
    let real_claude_settings = home.join(".claude/settings.json");
    let real_claude_sibling = home.join(".claude-other/settings.json");
    let real_codex_cfg = home.join(".codex/config.toml");
    let real_agents_dir = home.join(".impeccable/agents");
    let real_support = home.join("Library/Application Support/Impeccable Reviews/Loop");
    let real_codex_record = real_support.join("codex-install.json");
    let helper = home.join("Applications/Impeccable Loop.app/Contents/MacOS/loop-hook");

    fs::create_dir_all(real_cursor_mcp.parent().unwrap()).unwrap();
    fs::create_dir_all(real_gemini_mcp.parent().unwrap()).unwrap();
    fs::create_dir_all(real_claude_sibling.parent().unwrap()).unwrap();
    fs::create_dir_all(&real_agents_dir).unwrap();
    fs::create_dir_all(&real_support).unwrap();

    // Pretend Cursor and Antigravity binaries exist on PATH / env so they would be detected if not guarded.
    let fake_cursor = b.root.join("bin/cursor");
    let fake_agy = b.root.join("bin/antigravity");
    script(&fake_cursor, "#!/bin/sh\nexit 0\n");
    script(&fake_agy, "#!/bin/sh\nexit 0\n");
    b.env.insert("IMPECCABLE_CURSOR_BIN".into(), fake_cursor.display().to_string());
    b.env.insert("IMPECCABLE_ANTIGRAVITY_BIN".into(), fake_agy.display().to_string());

    let cursor_before = "{\"mcpServers\":{\"existing\":{}}}\n";
    let gemini_before = "{\"mcpServers\":{\"existing\":{}}}\n";
    let claude_before = "{\"hooks\":{}}\n";
    let sibling_before = serde_json::to_string_pretty(&serde_json::json!({
        "hooks": {
            "Stop": [{"hooks": [{"type": "command", "command": format!("'{}' 'claude' 'lifecycle'", helper.display())}]}]
        }
    })).unwrap();
    let codex_before = "# existing real codex config\n";
    let codex_record_before = serde_json::to_string_pretty(&serde_json::json!({
        "enabled": true,
        "configDir": home.join(".codex").display().to_string(),
    })).unwrap();

    fs::write(&real_cursor_mcp, cursor_before).unwrap();
    fs::write(&real_gemini_mcp, gemini_before).unwrap();
    fs::write(&real_claude_settings, claude_before).unwrap();
    fs::write(&real_claude_sibling, &sibling_before).unwrap();
    fs::write(&real_codex_cfg, codex_before).unwrap();
    fs::write(&real_codex_record, &codex_record_before).unwrap();

    // Redirect IMPECCABLE_HOME, CLAUDE_CONFIG_DIR, and CODEX_HOME into scratch directories.
    let scratch_home = b.root.join("scratch-impeccable");
    let scratch_claude = b.root.join("scratch-claude");
    let scratch_codex = b.root.join("scratch-codex");
    fs::create_dir_all(&scratch_home).unwrap();
    fs::create_dir_all(&scratch_claude).unwrap();
    fs::create_dir_all(&scratch_codex).unwrap();
    sign_in_offered(&scratch_home, true);

    b.env.insert("IMPECCABLE_HOME".into(), scratch_home.display().to_string());
    b.env.insert("CLAUDE_CONFIG_DIR".into(), scratch_claude.display().to_string());
    b.env.insert("CODEX_HOME".into(), scratch_codex.display().to_string());

    // 1. `loop connect` connects redirected Claude & Codex, skips unredirected Cursor & Antigravity,
    //    and does NOT conflict with real codex-install.json.
    let conn = b.run(&["loop", "connect"]);
    let conn_txt = text(&conn);
    assert!(conn.status.success(), "isolated loop connect failed: {conn_txt}");
    assert!(conn_txt.contains("Claude Code: connected."), "{conn_txt}");
    assert!(conn_txt.contains("Codex: connected."), "{conn_txt}");
    assert!(!conn_txt.contains("Cursor: connected."), "must not connect unredirected Cursor: {conn_txt}");
    assert!(!conn_txt.contains("Antigravity: connected."), "must not connect unredirected Antigravity: {conn_txt}");
    assert!(!conn_txt.contains("already connected"), "must not trip on real codex-install.json: {conn_txt}");

    // Redirected scratch dirs received the MCP + hooks, and scratch home received journals & support records.
    assert!(scratch_claude.join(".claude.json").exists(), "scratch claude MCP missing");
    assert!(scratch_claude.join("settings.json").exists(), "scratch claude hooks missing");
    assert!(scratch_codex.join("config.toml").exists(), "scratch codex MCP missing");
    assert!(scratch_home.join("loop-support/codex-install.json").exists(), "isolated support dir missing codex record");
    assert!(
        fs::read_dir(scratch_home.join("agents")).unwrap().next().is_some(),
        "isolated agents journal should be written under IMPECCABLE_HOME/agents"
    );

    // 2. `loop connect --mcp-only` also leaves real HOME harness files untouched.
    let mcp_only = b.run(&["loop", "connect", "--mcp-only"]);
    assert!(mcp_only.status.success(), "isolated --mcp-only failed: {}", text(&mcp_only));

    // Assert every real HOME file and ~/.impeccable/agents remained untouched.
    let assert_real_untouched = || {
        assert_eq!(fs::read_to_string(&real_cursor_mcp).unwrap(), cursor_before, "real ~/.cursor/mcp.json modified");
        assert!(!home.join(".cursor/hooks.json").exists(), "real ~/.cursor/hooks.json created");
        assert!(!home.join(".cursor/rules/impeccable.mdc").exists(), "real ~/.cursor/rules/impeccable.mdc created");
        assert_eq!(fs::read_to_string(&real_gemini_mcp).unwrap(), gemini_before, "real ~/.gemini MCP modified");
        assert_eq!(fs::read_to_string(&real_claude_settings).unwrap(), claude_before, "real ~/.claude/settings.json modified");
        assert!(!home.join(".claude.json").exists(), "real ~/.claude.json created");
        assert_eq!(fs::read_to_string(&real_claude_sibling).unwrap(), sibling_before, "real ~/.claude-other modified");
        assert_eq!(fs::read_to_string(&real_codex_cfg).unwrap(), codex_before, "real ~/.codex/config.toml modified");
        assert_eq!(fs::read_to_string(&real_codex_record).unwrap(), codex_record_before, "real codex-install.json modified");
        assert!(fs::read_dir(&real_agents_dir).unwrap().next().is_none(), "real ~/.impeccable/agents written to");
    };
    assert_real_untouched();

    // 3. `loop disconnect` cleans up only the isolated scratch installations.
    let disc = b.run(&["loop", "disconnect"]);
    assert!(disc.status.success(), "isolated disconnect failed: {}", text(&disc));
    assert_real_untouched();

    // 4. Setting CLAUDE_CONFIG_DIR=$HOME still resolves Claude's MCP file to $HOME/.claude.json
    //    (the real account's file) and must be rejected under an isolated IMPECCABLE_HOME.
    let real_claude_mcp = home.join(".claude.json");
    let claude_mcp_before = "{\"mcpServers\":{\"existing\":{}}}\n";
    fs::write(&real_claude_mcp, claude_mcp_before).unwrap();
    b.env.insert("CLAUDE_CONFIG_DIR".into(), home.display().to_string());
    let home_redirect = b.run(&["loop", "connect", "--agent", "claude"]);
    assert!(
        !home_redirect.status.success(),
        "CLAUDE_CONFIG_DIR=$HOME must not connect under isolated IMPECCABLE_HOME: {}",
        text(&home_redirect)
    );
    let home_mcp_only = b.run(&["loop", "connect", "--mcp-only", "--agent", "claude"]);
    assert!(
        !home_mcp_only.status.success(),
        "CLAUDE_CONFIG_DIR=$HOME must not connect --mcp-only under isolated IMPECCABLE_HOME: {}",
        text(&home_mcp_only)
    );
    assert_eq!(
        fs::read_to_string(&real_claude_mcp).unwrap(),
        claude_mcp_before,
        "real ~/.claude.json must remain untouched when CLAUDE_CONFIG_DIR=$HOME"
    );
    assert!(!home.join("settings.json").exists(), "HOME/settings.json must not be created");
}

#[test]
fn isolated_impeccable_home_upgrades_other_recorded_scratch_claude_profiles_only() {
    // Under a custom IMPECCABLE_HOME, reconnecting one scratch Claude profile still upgrades
    // other scratch Claude profiles recorded in the same isolated home, while leaving real
    // ~/.claude and ~/.claude-* folders in HOME untouched.
    let mut b = Box::new("isolated-scratch-claude-upgrade");
    b.install_loop_version("0.2.6");
    let home = b.home();
    let helper = home.join("Applications/Impeccable Loop.app/Contents/MacOS/loop-hook");

    // Populate a real ~/.claude-other with a legacy Loop hook that must stay untouched.
    let real_sibling = home.join(".claude-other/settings.json");
    fs::create_dir_all(real_sibling.parent().unwrap()).unwrap();
    let legacy_hook = serde_json::to_string_pretty(&serde_json::json!({
        "hooks": {
            "Stop": [{"hooks": [{"type": "command", "command": format!("'{}' 'claude' 'lifecycle'", helper.display())}]}]
        }
    })).unwrap();
    fs::write(&real_sibling, &legacy_hook).unwrap();

    let scratch_home = b.root.join("scratch-impeccable");
    let scratch_a = b.root.join("scratch-claude-a");
    let scratch_b = b.root.join("scratch-claude-b");
    fs::create_dir_all(&scratch_home).unwrap();
    fs::create_dir_all(&scratch_a).unwrap();
    fs::create_dir_all(&scratch_b).unwrap();
    sign_in_offered(&scratch_home, true);
    b.env.insert("IMPECCABLE_HOME".into(), scratch_home.display().to_string());

    // Connect both scratch Claude profiles under the same isolated IMPECCABLE_HOME.
    b.env.insert("CLAUDE_CONFIG_DIR".into(), scratch_a.display().to_string());
    let conn_a = b.run(&["loop", "connect", "--agent", "claude"]);
    assert!(conn_a.status.success(), "{}", text(&conn_a));

    b.env.insert("CLAUDE_CONFIG_DIR".into(), scratch_b.display().to_string());
    let conn_b = b.run(&["loop", "connect", "--agent", "claude"]);
    assert!(conn_b.status.success(), "{}", text(&conn_b));

    // Simulate an older Loop hook in scratch_b, then reconnect scratch_a: scratch_b must be upgraded.
    fs::write(scratch_b.join("settings.json"), &legacy_hook).unwrap();
    b.env.insert("CLAUDE_CONFIG_DIR".into(), scratch_a.display().to_string());
    let reconn = b.run(&["loop", "connect", "--agent", "claude"]);
    let reconn_txt = text(&reconn);
    assert!(reconn.status.success(), "{reconn_txt}");
    assert!(
        reconn_txt.contains("Upgraded Loop hooks in"),
        "expected recorded scratch_b to be upgraded: {reconn_txt}"
    );
    let b_after = fs::read_to_string(scratch_b.join("settings.json")).unwrap();
    assert!(
        b_after.contains("UserPromptSubmit") || b_after.contains("SessionStart"),
        "scratch_b hooks were not upgraded: {b_after}"
    );
    assert_eq!(
        fs::read_to_string(&real_sibling).unwrap(),
        legacy_hook,
        "real ~/.claude-other must remain untouched"
    );
}

#[test]
fn claude_connect_installs_dev_server_designer_hook_and_disconnect_removes_it() {
    use std::io::Write;
    let b = Box::new("claude-designer-hook");
    b.install_loop_version("0.2.6");
    let out = b.run(&["loop", "connect", "--agent", "claude"]);
    assert!(out.status.success(), "{}", text(&out));

    let raw = fs::read_to_string(b.home().join(".claude/settings.json")).unwrap();
    let v: serde_json::Value = serde_json::from_str(&raw).unwrap();
    let bash_hooks: Vec<&str> = v["hooks"]["PostToolUse"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|e| e["matcher"] == "Bash")
        .flat_map(|e| e["hooks"].as_array().into_iter().flatten())
        .filter_map(|h| h["command"].as_str())
        .collect();
    assert_eq!(bash_hooks.len(), 1, "{raw}");
    let hook_cmd = bash_hooks[0];
    assert!(hook_cmd.ends_with(" designer-hook"), "{hook_cmd}");

    // Running the installed hook command via sh with a dev-server Bash event emits `npx impeccable designer --wait`.
    let event = serde_json::json!({
        "hook_event_name": "PostToolUse",
        "tool_name": "Bash",
        "tool_input": { "command": "npm run dev" },
        "cwd": b.root.display().to_string(),
    })
    .to_string();
    let mut child = Command::new("/bin/sh")
        .args(["-c", hook_cmd])
        .env_clear()
        .envs(&b.env)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child.stdin.take().unwrap().write_all(event.as_bytes()).unwrap();
    let res = child.wait_with_output().unwrap();
    assert!(res.status.success(), "{}", text(&res));
    let out_json: serde_json::Value = serde_json::from_slice(&res.stdout).unwrap();
    let ctx = out_json["hookSpecificOutput"]["additionalContext"].as_str().unwrap();
    assert!(ctx.contains("npx impeccable designer --wait"), "{ctx}");
    assert!(ctx.contains("background"), "{ctx}");

    // Non-dev-server command stays silent.
    let quiet_event = serde_json::json!({
        "hook_event_name": "PostToolUse",
        "tool_name": "Bash",
        "tool_input": { "command": "npm test" },
        "cwd": b.root.display().to_string(),
    })
    .to_string();
    let mut child = Command::new("/bin/sh")
        .args(["-c", hook_cmd])
        .env_clear()
        .envs(&b.env)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child.stdin.take().unwrap().write_all(quiet_event.as_bytes()).unwrap();
    let res = child.wait_with_output().unwrap();
    assert!(res.status.success(), "{}", text(&res));
    assert!(res.stdout.is_empty(), "{}", text(&res));

    // Disconnect removes the designer-hook cleanly.
    let disc = b.run(&["loop", "disconnect"]);
    assert!(disc.status.success(), "{}", text(&disc));
    let after = fs::read_to_string(b.home().join(".claude/settings.json")).unwrap_or_default();
    assert!(!after.contains("designer-hook"), "{after}");
}

#[test]
fn claude_connect_upgrade_refreshes_launcher_before_installing_designer_hook() {
    use std::io::Write;
    let b = Box::new("claude-upgrade-designer-launcher");
    b.install_loop_version("0.2.6");
    let claude = b.home().join(".claude");
    fs::create_dir_all(&claude).unwrap();
    let helper = b.home().join("Applications/Impeccable Loop.app/Contents/MacOS/loop-hook");
    let existing = serde_json::json!({"hooks": {
        "Stop": [{"hooks": [{"type": "command", "command": format!("'{}' 'claude' 'lifecycle'", helper.display())}]}]
    }});
    fs::write(claude.join("settings.json"), serde_json::to_string_pretty(&existing).unwrap()).unwrap();

    // Start with a stale launcher that would fail if designer-hook ran before write_launcher refreshed it.
    let bin = b.home().join(".impeccable/bin");
    fs::create_dir_all(&bin).unwrap();
    let stale_launcher = "#!/bin/sh\nexit 42\n";
    fs::write(bin.join("mcp"), stale_launcher).unwrap();

    // --check must leave the stale launcher untouched.
    let chk = b.run(&["loop", "connect", "--check", "--agent", "claude", "--json"]);
    assert!(chk.status.success(), "{}", text(&chk));
    assert_eq!(fs::read_to_string(bin.join("mcp")).unwrap(), stale_launcher);
    assert!(!bin.join("mcp-engine").exists());

    // --upgrade must refresh bin/mcp + bin/mcp-engine before installing designer-hook so the hook runs cleanly.
    let up = b.run(&["loop", "connect", "--upgrade", "--agent", "claude", "--json"]);
    assert!(up.status.success(), "{}", text(&up));
    let up_v: serde_json::Value = serde_json::from_slice(&up.stdout).unwrap();
    assert_eq!(up_v["ok"], true, "{up_v}");
    assert_ne!(fs::read_to_string(bin.join("mcp")).unwrap(), stale_launcher);
    assert!(bin.join("mcp-engine").is_file());

    let raw = fs::read_to_string(claude.join("settings.json")).unwrap();
    let v: serde_json::Value = serde_json::from_str(&raw).unwrap();
    let hook_cmd = v["hooks"]["PostToolUse"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|e| e["matcher"] == "Bash")
        .flat_map(|e| e["hooks"].as_array().into_iter().flatten())
        .filter_map(|h| h["command"].as_str())
        .next()
        .unwrap();
    assert!(hook_cmd.ends_with(" designer-hook"), "{hook_cmd}");

    let event = serde_json::json!({
        "hook_event_name": "PostToolUse",
        "tool_name": "Bash",
        "tool_input": { "command": "npm run dev" },
        "cwd": b.root.display().to_string(),
    })
    .to_string();
    let mut child = Command::new("/bin/sh")
        .args(["-c", hook_cmd])
        .env_clear()
        .envs(&b.env)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child.stdin.take().unwrap().write_all(event.as_bytes()).unwrap();
    let res = child.wait_with_output().unwrap();
    assert!(res.status.success(), "{}", text(&res));
    let out_json: serde_json::Value = serde_json::from_slice(&res.stdout).unwrap();
    let ctx = out_json["hookSpecificOutput"]["additionalContext"].as_str().unwrap();
    assert!(ctx.contains("npx impeccable designer --wait"), "{ctx}");
}

#[test]
fn connect_upgrade_json_reports_per_folder_had_added_skipped_and_cli_version() {
    let mut b = Box::new("claude-upgrade-json");
    // On a bare engine binary (no shim env, no installed skill), cliVersion is null (never 0.1.x).
    let no_loop = b.run(&["loop", "connect", "--upgrade", "--json"]);
    assert!(!no_loop.status.success());
    let no_loop_v: serde_json::Value = serde_json::from_slice(&no_loop.stdout).unwrap();
    assert_eq!(no_loop_v["ok"], false);
    assert!(no_loop_v["cliVersion"].is_null(), "{no_loop_v}");
    assert!(no_loop_v["error"].as_str().is_some());

    // Shim-exported IMPECCABLE_CLI_VERSION supplies the plain CLI release semver.
    b.env.insert("IMPECCABLE_CLI_VERSION".into(), "4.13.7".into());
    let from_shim = b.run(&["loop", "connect", "--check", "--json"]);
    let from_shim_v: serde_json::Value = serde_json::from_slice(&from_shim.stdout).unwrap();
    assert_eq!(from_shim_v["cliVersion"], "4.13.7", "{from_shim_v}");

    // Invalid flag combinations exit 1 and still report cliVersion in --json.
    for bad in [
        &["loop", "connect", "--upgrade", "--taste", "--json"][..],
        &["loop", "connect", "--upgrade", "--mcp-only", "--json"][..],
        &["loop", "connect", "--check", "--taste", "--json"][..],
    ] {
        let out = b.run(bad);
        assert!(!out.status.success(), "{bad:?}");
        let v: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
        assert_eq!(v["ok"], false, "{v}");
        assert_eq!(v["cliVersion"], "4.13.7", "{v}");
    }

    // 1. Primary ~/.claude connected on Loop 0.2.0 (missing UserPromptSubmit:presence).
    b.install_loop_version("0.2.0");
    assert!(b.run(&["loop", "connect", "--agent", "claude"]).status.success());

    // 2. Sibling ~/.claude-b with partial hand-written Loop hooks, user hook, custom MCP, custom CLAUDE.md.
    let helper = b.home().join("Applications/Impeccable Loop.app/Contents/MacOS/loop-hook");
    let sibling = b.home().join(".claude-b");
    fs::create_dir_all(&sibling).unwrap();
    let plain = |kind: &str| format!("'{}' 'claude' '{kind}'", helper.display());
    let hand_written = serde_json::json!({"hooks": {
        "PostToolUse": [{"hooks": [{"type": "command", "command": plain("register")}]}],
        "Stop": [
            {"hooks": [{"type": "command", "command": plain("lifecycle")}]},
            {"hooks": [{"type": "command", "command": "echo keep"}]}
        ]
    }});
    let sibling_before = serde_json::to_string_pretty(&hand_written).unwrap();
    fs::write(sibling.join("settings.json"), &sibling_before).unwrap();
    let custom_mcp = r#"{"mcpServers":{"impeccable":{"type":"http","url":"https://custom.example/mcp"}}}"#;
    fs::write(sibling.join(".claude.json"), custom_mcp).unwrap();
    let custom_rule = "# Personal notes\n";
    fs::write(sibling.join("CLAUDE.md"), custom_rule).unwrap();

    // 3. Sibling folders without Loop hooks must be skipped and left untouched.
    let untouched = b.home().join(".claude-other");
    fs::create_dir_all(&untouched).unwrap();
    let only_user = r#"{"hooks":{"Stop":[{"hooks":[{"type":"command","command":"echo other"}]}]}}"#;
    fs::write(untouched.join("settings.json"), only_user).unwrap();
    let empty_sibling = b.home().join(".claude-empty");
    fs::create_dir_all(&empty_sibling).unwrap();

    // 4. Cursor folder with Loop hooks while Loop is 0.2.0 (< 0.2.6) reports loop_update_required
    //    in JSON AND surfaces the skip notice in text output (never claiming "already up to date").
    let cursor_dir = b.home().join(".cursor");
    fs::create_dir_all(&cursor_dir).unwrap();
    let cursor_hooks = serde_json::json!({"version": 1, "hooks": {
        "stop": [{"command": format!("'{}' 'cursor' 'lifecycle'", helper.display())}]
    }});
    let cursor_before = serde_json::to_string_pretty(&cursor_hooks).unwrap();
    fs::write(cursor_dir.join("hooks.json"), &cursor_before).unwrap();
    let cursor_chk = b.run(&["loop", "connect", "--check", "--agent", "cursor", "--json"]);
    assert!(cursor_chk.status.success(), "{}", text(&cursor_chk));
    let cursor_v: serde_json::Value = serde_json::from_slice(&cursor_chk.stdout).unwrap();
    assert_eq!(cursor_v["folders"][0]["skipped"], true, "{cursor_v}");
    assert_eq!(cursor_v["folders"][0]["reason"], "loop_update_required", "{cursor_v}");
    assert_eq!(fs::read_to_string(cursor_dir.join("hooks.json")).unwrap(), cursor_before);
    let cursor_txt = b.run(&["loop", "connect", "--upgrade", "--agent", "cursor"]);
    assert!(cursor_txt.status.success(), "{}", text(&cursor_txt));
    let cursor_out = text(&cursor_txt);
    assert!(cursor_out.contains("impeccable@latest loop update"), "{cursor_out}");
    assert!(!cursor_out.contains("already up to date"), "{cursor_out}");

    // Upgrade Loop to 0.2.6. First run --check (both `--check` and `--upgrade --check`):
    // must report the exact hooks it would add while writing nothing at all.
    b.install_loop_version("0.2.6");
    let primary_before = fs::read_to_string(b.home().join(".claude/settings.json")).unwrap();
    let arr = |v: &serde_json::Value| -> Vec<String> {
        v.as_array().unwrap().iter().map(|s| s.as_str().unwrap().to_string()).collect()
    };
    for check_args in [
        &["loop", "connect", "--check", "--agent", "claude", "--json"][..],
        &["loop", "connect", "--upgrade", "--check", "--agent", "claude", "--json"][..],
    ] {
        let chk = b.run(check_args);
        assert!(chk.status.success(), "{check_args:?}: {}", text(&chk));
        let cv: serde_json::Value = serde_json::from_slice(&chk.stdout).unwrap();
        assert_eq!(cv["ok"], true, "{cv}");
        assert_eq!(cv["cliVersion"], "4.13.7", "{cv}");
        assert_eq!(cv["loopVersion"], "0.2.6", "{cv}");
        let cf = cv["folders"].as_array().unwrap();
        let cfind = |dir: &Path| cf.iter().find(|f| f["path"] == dir.display().to_string()).unwrap();
        assert_eq!(arr(&cfind(&b.home().join(".claude"))["added"]), vec!["UserPromptSubmit:presence"]);
        assert_eq!(
            arr(&cfind(&sibling)["added"]),
            vec![
                "SessionStart:lifecycle",
                "StopFailure:lifecycle",
                "PreToolUse:adoption",
                "SessionStart:context",
                "UserPromptSubmit:presence",
            ]
        );
        assert_eq!(cfind(&untouched)["skipped"], true);
        assert_eq!(cfind(&untouched)["reason"], "no_loop_hooks");
        // --check wrote nothing to any settings file.
        assert_eq!(fs::read_to_string(b.home().join(".claude/settings.json")).unwrap(), primary_before);
        assert_eq!(fs::read_to_string(sibling.join("settings.json")).unwrap(), sibling_before);
        assert_eq!(fs::read_to_string(untouched.join("settings.json")).unwrap(), only_user);
        assert!(!empty_sibling.join("settings.json").exists());
    }

    // Now run the actual upgrade-only JSON pass.
    let out = b.run(&["loop", "connect", "--upgrade", "--agent", "claude", "--json"]);
    assert!(out.status.success(), "{}", text(&out));
    let v: serde_json::Value = serde_json::from_slice(&out.stdout)
        .unwrap_or_else(|e| panic!("{e}: {}", text(&out)));
    assert_eq!(v["ok"], true, "{v}");
    assert_eq!(v["cliVersion"], "4.13.7", "{v}");
    assert_eq!(v["loopVersion"], "0.2.6", "{v}");

    let folders = v["folders"].as_array().unwrap();
    let find = |dir: &Path| {
        let p = dir.display().to_string();
        folders.iter().find(|f| f["path"] == p).unwrap_or_else(|| panic!("missing {p} in {v}"))
    };

    let primary_row = find(&b.home().join(".claude"));
    assert_eq!(primary_row["agent"], "claude");
    assert_eq!(primary_row["skipped"], false);
    assert!(!arr(&primary_row["had"]).contains(&"UserPromptSubmit:presence".to_string()), "{primary_row}");
    assert_eq!(arr(&primary_row["added"]), vec!["UserPromptSubmit:presence"], "{primary_row}");

    let sib_row = find(&sibling);
    assert_eq!(sib_row["agent"], "claude");
    assert_eq!(sib_row["skipped"], false);
    assert_eq!(arr(&sib_row["had"]), vec!["Stop:lifecycle", "PostToolUse:register"], "{sib_row}");
    assert_eq!(
        arr(&sib_row["added"]),
        vec![
            "SessionStart:lifecycle",
            "StopFailure:lifecycle",
            "PreToolUse:adoption",
            "SessionStart:context",
            "UserPromptSubmit:presence",
        ],
        "{sib_row}"
    );
    // Custom MCP, custom rule file, and personal user hook in ~/.claude-b stay untouched.
    assert_eq!(fs::read_to_string(sibling.join(".claude.json")).unwrap(), custom_mcp);
    assert_eq!(fs::read_to_string(sibling.join("CLAUDE.md")).unwrap(), custom_rule);
    assert!(fs::read_to_string(sibling.join("settings.json")).unwrap().contains("echo keep"));

    for dir in [&untouched, &empty_sibling] {
        let row = find(dir);
        assert_eq!(row["skipped"], true, "{row}");
        assert_eq!(row["reason"], "no_loop_hooks", "{row}");
        assert!(arr(&row["had"]).is_empty(), "{row}");
        assert!(arr(&row["added"]).is_empty(), "{row}");
    }
    assert_eq!(fs::read_to_string(untouched.join("settings.json")).unwrap(), only_user);
    assert!(!empty_sibling.join("settings.json").exists());

    // After upgrade, both --check and --upgrade report added: [], and text mode reports up to date.
    for follow_up in [
        &["loop", "connect", "--check", "--agent", "claude", "--json"][..],
        &["loop", "connect", "--upgrade", "--agent", "claude", "--json"][..],
    ] {
        let second = b.run(follow_up);
        assert!(second.status.success(), "{follow_up:?}: {}", text(&second));
        let v2: serde_json::Value = serde_json::from_slice(&second.stdout).unwrap();
        let folders2 = v2["folders"].as_array().unwrap();
        for dir in [b.home().join(".claude"), sibling.clone()] {
            let row = folders2.iter().find(|f| f["path"] == dir.display().to_string()).unwrap();
            assert_eq!(row["skipped"], false, "{row}");
            assert!(arr(&row["added"]).is_empty(), "{row}");
            assert!(arr(&row["had"]).contains(&"UserPromptSubmit:presence".to_string()), "{row}");
        }
    }
    let text_out = b.run(&["loop", "connect", "--upgrade", "--agent", "claude"]);
    assert!(text_out.status.success(), "{}", text(&text_out));
    assert!(text(&text_out).contains("Loop hooks are already up to date."), "{}", text(&text_out));
}

#[test]
fn connect_upgrade_preserves_mcp_and_rules_and_surfaces_codex_trust_outcome() {
    let b = Box::new("codex-upgrade-json");
    // First test with a Codex CLI that supports app-server hook trust: upgrade succeeds and trusts hooks.
    script(
        &b.root.join("bin/codex"),
        r#"#!/bin/sh
home="${CODEX_HOME:-$HOME/.codex}"
f="$home/config.toml"
t="$home/trusted.list"
if [ "$1" = app-server ]; then
  touch "$t"
  while IFS= read -r line; do
    id=$(printf '%s' "$line" | jq '.id // empty')
    [ -n "$id" ] || continue
    case $(printf '%s' "$line" | jq -r .method) in
    hooks/list) r=$(jq -c --arg p "$home/hooks.json" --rawfile t "$t" '{data:[{hooks:[.hooks|to_entries[]|.key as $e|.value|to_entries[]|.key as $g|.value.hooks|to_entries[]|($p+":"+($e|gsub("(?<a>[a-z])(?<b>[A-Z])";"\(.a)_\(.b)")|ascii_downcase)+":"+($g|tostring)+":"+(.key|tostring)) as $k|{key:$k,sourcePath:$p,currentHash:("h-"+$k),trustStatus:(if ($t|split("\n")|index($k)) then "trusted" else "untrusted" end)}]}]}' "$home/hooks.json");;
    config/batchWrite)
      printf '%s' "$line" | jq -r '.params.edits[]|select(.value!=null)|.keyPath|capture("hooks.state.\"(?<k>.*)\"").k' >> "$t"
      r='{}';;
    *) r='{}';;
    esac
    printf '{"id":%s,"result":%s}\n' "$id" "$r"
  done
  exit 0
fi
case "$2" in
add)
  n="$3"; shift 3
  env=""
  while [ "$1" = --env ]; do env="$env$2
"; shift 2; done
  [ "$1" = -- ] && shift
  cmd="$1"; shift
  args=""; for a in "$@"; do args="$args${args:+, }\"$a\""; done
  printf '\n[mcp_servers.%s]\ncommand = "%s"\nargs = [%s]\n' "$n" "$cmd" "$args" >> "$f"
  if [ -n "$env" ]; then
    printf '\n[mcp_servers.%s.env]\n' "$n" >> "$f"
    printf '%s' "$env" | while IFS== read -r k v; do [ -n "$k" ] && printf '%s = "%s"\n' "$k" "$v" >> "$f"; done
  fi;;
esac
exit 0
"#,
    );
    b.install_loop_version("0.2.0");
    assert!(b.run(&["loop", "connect", "--agent", "codex"]).status.success());
    let agents_md = b.home().join(".codex/AGENTS.md");
    let before_rule = fs::read_to_string(&agents_md).unwrap();
    let before_toml = fs::read_to_string(b.home().join(".codex/config.toml")).unwrap();
    assert!(!fs::read_to_string(b.home().join(".codex/hooks.json")).unwrap().contains("presence"));

    b.install_loop_version("0.2.6");
    let out = b.run(&["loop", "connect", "--upgrade", "--agent", "codex", "--json"]);
    assert!(out.status.success(), "{}", text(&out));
    let v: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(v["ok"], true, "{v}");
    let row = &v["folders"][0];
    assert_eq!(row["agent"], "codex");
    assert_eq!(row["skipped"], false);
    assert_eq!(row["added"], serde_json::json!(["UserPromptSubmit:presence"]), "{row}");
    assert_eq!(fs::read_to_string(&agents_md).unwrap(), before_rule);
    assert_eq!(fs::read_to_string(b.home().join(".codex/config.toml")).unwrap(), before_toml);
    assert!(
        fs::read_to_string(b.home().join(".codex/trusted.list")).unwrap().contains("user_prompt_submit"),
        "upgraded presence hook was not trusted in Codex"
    );

    // When Codex trust fails, --upgrade must surface an error rather than silently succeeding;
    // retrying once Codex's app-server works must still trust the already-written hooks.
    let b2 = Box::new("codex-upgrade-trust-fail");
    b2.install_loop_version("0.2.0");
    assert!(b2.run(&["loop", "connect", "--agent", "codex"]).status.success());
    b2.install_loop_version("0.2.6");
    let fail = b2.run(&["loop", "connect", "--upgrade", "--agent", "codex", "--json"]);
    assert!(!fail.status.success(), "{}", text(&fail));
    let fv: serde_json::Value = serde_json::from_slice(&fail.stdout).unwrap();
    assert_eq!(fv["ok"], false, "{fv}");
    assert_eq!(fv["folders"][0]["added"], serde_json::json!(["UserPromptSubmit:presence"]), "{fv}");
    assert!(
        fv["folders"][0]["error"].as_str().is_some_and(|e| e.contains("/hooks")),
        "{fv}"
    );
    // Retry with working app-server: hooks.json is unchanged, yet trust must still run and succeed.
    fs::copy(b.root.join("bin/codex"), b2.root.join("bin/codex")).unwrap();
    let retry = b2.run(&["loop", "connect", "--upgrade", "--agent", "codex", "--json"]);
    assert!(retry.status.success(), "{}", text(&retry));
    let rv: serde_json::Value = serde_json::from_slice(&retry.stdout).unwrap();
    assert_eq!(rv["ok"], true, "{rv}");
    assert_eq!(rv["folders"][0]["added"], serde_json::json!([]), "{rv}");
    assert!(
        fs::read_to_string(b2.home().join(".codex/trusted.list")).unwrap().contains("user_prompt_submit"),
        "retried --upgrade skipped trusting already-written hooks"
    );
}

#[test]
fn isolated_disconnect_surfaces_legacy_redirected_journals_without_touching_them() {
    // Before IMPECCABLE_HOME isolation, journals for redirected profiles were stored in
    // ~/.impeccable/agents. Running `loop disconnect` with a custom IMPECCABLE_HOME must not
    // silently say only "Nothing to disconnect." nor mutate ~/.impeccable/agents: it reports
    // the legacy redirected profile and how to recover it while ignoring real default-home entries.
    let mut b = Box::new("isolated-legacy-journal-hint");
    b.install_loop_version("0.2.6");
    let home = b.home();

    // Connect default ~/.claude (writes real default-home journal to ~/.impeccable/agents).
    let def_conn = b.run(&["loop", "connect", "--agent", "claude"]);
    assert!(def_conn.status.success(), "{}", text(&def_conn));

    // Also simulate a pre-upgrade redirected scratch profile whose journal was written into ~/.impeccable/agents.
    let old_scratch_claude = b.root.join("old-scratch-claude");
    fs::create_dir_all(&old_scratch_claude).unwrap();
    b.env.insert("CLAUDE_CONFIG_DIR".into(), old_scratch_claude.display().to_string());
    let old_conn = b.run(&["loop", "connect", "--agent", "claude"]);
    assert!(old_conn.status.success(), "{}", text(&old_conn));

    let legacy_agents_dir = home.join(".impeccable/agents");
    let legacy_files_before: Vec<_> = fs::read_dir(&legacy_agents_dir)
        .unwrap()
        .map(|e| e.unwrap().file_name())
        .collect();
    assert!(!legacy_files_before.is_empty());

    // Now run `loop disconnect` under a custom IMPECCABLE_HOME whose own agents/ dir is empty.
    let scratch_home = b.root.join("scratch-impeccable");
    fs::create_dir_all(&scratch_home).unwrap();
    sign_in_offered(&scratch_home, true);
    b.env.insert("IMPECCABLE_HOME".into(), scratch_home.display().to_string());

    let disc = b.run(&["loop", "disconnect"]);
    let disc_txt = text(&disc);
    assert!(disc.status.success(), "{disc_txt}");
    assert!(disc_txt.contains("Nothing to disconnect."), "{disc_txt}");
    assert!(
        disc_txt.contains("Earlier connections for redirected profiles were recorded in"),
        "expected legacy recovery hint: {disc_txt}"
    );
    assert!(
        disc_txt.contains(&old_scratch_claude.display().to_string()),
        "expected legacy redirected profile path in hint: {disc_txt}"
    );
    assert!(
        !disc_txt.contains(&home.join(".claude").display().to_string()),
        "default ~/.claude must not be listed as a redirected scratch profile: {disc_txt}"
    );

    // Real ~/.impeccable/agents must stay completely untouched.
    let legacy_files_after: Vec<_> = fs::read_dir(&legacy_agents_dir)
        .unwrap()
        .map(|e| e.unwrap().file_name())
        .collect();
    assert_eq!(legacy_files_before, legacy_files_after);
}

#[test]
fn connect_upgrade_never_recreates_deleted_mcp_or_approval_files() {
    let mut b = Box::new("cursor-upgrade-deleted-mcp");
    b.env.remove("IMPECCABLE_CURSOR_BIN");
    script(&b.root.join("bin/cursor-agent"), "#!/bin/sh\nexit 0\n");
    b.install_loop_version("0.2.6");
    assert!(b.run(&["loop", "connect", "--agent", "cursor", "--no-taste"]).status.success());
    let cursor = b.home().join(".cursor");
    assert!(cursor.join("mcp.json").exists());
    assert!(cursor.join("cli-config.json").exists());

    // Simulate the person deleting Cursor's MCP config and approval file while keeping Loop hooks,
    // plus dropping the presence hook so --upgrade performs a real hook update.
    fs::remove_file(cursor.join("mcp.json")).unwrap();
    fs::remove_file(cursor.join("cli-config.json")).unwrap();
    let helper = b.home().join("Applications/Impeccable Loop.app/Contents/MacOS/loop-hook");
    let partial = serde_json::json!({"version": 1, "hooks": {
        "stop": [{"command": format!("'{}' 'cursor' 'lifecycle'", helper.display())}]
    }});
    fs::write(cursor.join("hooks.json"), serde_json::to_string_pretty(&partial).unwrap()).unwrap();

    let out = b.run(&["loop", "connect", "--upgrade", "--agent", "cursor", "--json"]);
    assert!(out.status.success(), "{}", text(&out));
    let v: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(v["ok"], true, "{v}");
    assert!(
        v["folders"][0]["added"]
            .as_array()
            .unwrap()
            .iter()
            .any(|h| h == "beforeSubmitPrompt:presence"),
        "{v}"
    );
    assert!(!cursor.join("mcp.json").exists(), "--upgrade must not recreate deleted mcp.json");
    assert!(!cursor.join("cli-config.json").exists(), "--upgrade must not recreate deleted cli-config.json");
}

#[test]
fn connect_upgrade_refreshes_launcher_before_wiring_claude_session_hook() {
    let b = Box::new("claude-upgrade-launcher-refresh");
    b.install_loop_version("0.2.6");
    let helper = b.home().join("Applications/Impeccable Loop.app/Contents/MacOS/loop-hook");
    let claude = b.home().join(".claude");
    fs::create_dir_all(&claude).unwrap();
    let hand_written = serde_json::json!({"hooks": {
        "Stop": [{"hooks": [{"type": "command", "command": format!("'{}' 'claude' 'lifecycle'", helper.display())}]}]
    }});
    fs::write(claude.join("settings.json"), serde_json::to_string_pretty(&hand_written).unwrap()).unwrap();
    fs::write(
        claude.join("CLAUDE.md"),
        "Personal note.\n\n<!-- impeccable start -->\nFor design or UI work, use the impeccable skill (/impeccable).\n<!-- impeccable end -->\n",
    )
    .unwrap();

    // Seed a stale launcher and engine from an earlier install outside the version cache.
    let bin_dir = b.home().join(".impeccable/bin");
    fs::create_dir_all(&bin_dir).unwrap();
    fs::write(bin_dir.join("mcp"), "#!/bin/sh\nconnected_version='0.0.1'\n").unwrap();
    fs::write(bin_dir.join("mcp-engine"), b"stale-engine").unwrap();

    // Read-only --check must leave the stale launcher untouched.
    let check = b.run(&["loop", "connect", "--check", "--agent", "claude", "--json"]);
    assert!(check.status.success(), "{}", text(&check));
    assert_eq!(fs::read(bin_dir.join("mcp-engine")).unwrap(), b"stale-engine");

    // --upgrade must refresh bin/mcp and bin/mcp-engine before wiring the hook and stripping CLAUDE.md.
    let out = b.run(&["loop", "connect", "--upgrade", "--agent", "claude", "--json"]);
    assert!(out.status.success(), "{}", text(&out));
    let v: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(v["ok"], true, "{v}");

    let launcher = fs::read_to_string(bin_dir.join("mcp")).unwrap();
    assert!(
        launcher.contains(&format!("connected_version='{}'", env!("CARGO_PKG_VERSION"))),
        "expected refreshed launcher version, got:\n{launcher}"
    );
    assert_ne!(
        fs::read(bin_dir.join("mcp-engine")).unwrap(),
        b"stale-engine",
        "expected bin/mcp-engine to be refreshed to the current engine"
    );
    let settings = fs::read_to_string(claude.join("settings.json")).unwrap();
    assert!(settings.contains("IMPECCABLE_HOOK_HARNESS=claude"), "{settings}");
    let md = fs::read_to_string(claude.join("CLAUDE.md")).unwrap();
    assert!(md.contains("Personal note."), "{md}");
    assert!(!md.contains("impeccable start"), "{md}");
}

#[test]
fn mcp_only_warns_and_marks_json_when_loop_is_not_offered() {
    let b = every_agent("mcp-only-unsupported", "0.2.6");

    // Un-offered harnesses still get the MCP server added, plus an explicit Loop warning.
    let copilot_text = b.run(&["loop", "connect", "--mcp-only", "--agent", "copilot"]);
    assert!(copilot_text.status.success(), "{}", text(&copilot_text));
    assert!(
        text(&copilot_text).contains("GitHub Copilot CLI: MCP server added. Loop doesn't support GitHub Copilot CLI yet."),
        "{}",
        text(&copilot_text)
    );
    assert!(read(&b.home().join(".copilot/mcp-config.json")).contains("\"impeccable\""));

    let copilot_json = b.run(&["loop", "connect", "--mcp-only", "--agent", "copilot", "--json"]);
    assert!(copilot_json.status.success(), "{}", text(&copilot_json));
    let v: serde_json::Value = serde_json::from_slice(&copilot_json.stdout).unwrap();
    assert_eq!(v["ok"], true, "{v}");
    assert_eq!(v["agents"][0]["agent"], "copilot", "{v}");
    assert_eq!(v["agents"][0]["result"], "connected", "{v}");
    assert_eq!(v["agents"][0]["loop"], "unsupported", "{v}");

    let opencode_json = b.run(&["loop", "connect", "--mcp-only", "--agent", "opencode", "--json"]);
    assert!(opencode_json.status.success(), "{}", text(&opencode_json));
    let ov: serde_json::Value = serde_json::from_slice(&opencode_json.stdout).unwrap();
    assert_eq!(ov["ok"], true, "{ov}");
    assert_eq!(ov["agents"][0]["agent"], "opencode", "{ov}");
    assert_eq!(ov["agents"][0]["result"], "connected", "{ov}");
    assert!(ov["agents"][0].get("loop").is_none(), "offered harness should not carry unsupported loop field: {ov}");

    // Offered harnesses stay clean without the unsupported warning or JSON field.
    let codex_text = b.run(&["loop", "connect", "--mcp-only", "--agent", "codex"]);
    assert!(codex_text.status.success(), "{}", text(&codex_text));
    assert!(text(&codex_text).contains("Codex: MCP server added."), "{}", text(&codex_text));
    assert!(!text(&codex_text).contains("Loop doesn't support"), "{}", text(&codex_text));

    let codex_json = b.run(&["loop", "connect", "--mcp-only", "--agent", "codex", "--json"]);
    assert!(codex_json.status.success(), "{}", text(&codex_json));
    let cv: serde_json::Value = serde_json::from_slice(&codex_json.stdout).unwrap();
    assert_eq!(cv["ok"], true, "{cv}");
    assert!(cv["agents"][0].get("loop").is_none(), "{cv}");
}

#[test]
fn empty_and_jsonc_mcp_configs_connect_cleanly_across_agents() {
    let b = every_agent("mcp-empty-and-jsonc", "0.2.6");
    // Empty and whitespace-only MCP files (such as a freshly-created Antigravity mcp_config.json)
    // must be treated as empty rather than reported as another `impeccable` server.
    for (rel, content) in [
        (".gemini/config/mcp_config.json", ""),
        (".cursor/mcp.json", "   \n\t\n"),
        (".config/opencode/opencode.json", "\u{feff}\n"),
        (".copilot/mcp-config.json", " \n"),
        (".claude.json", ""),
        (".codex/config.toml", "  \n"),
    ] {
        let p = b.home().join(rel);
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(&p, content).unwrap();
    }
    for agent in ["antigravity", "cursor", "opencode", "copilot", "claude", "codex"] {
        let out = b.run(&["loop", "connect", "--mcp-only", "--agent", agent]);
        assert!(out.status.success(), "{agent} failed on empty file: {}", text(&out));
        assert!(
            !text(&out).contains("already has an MCP server called impeccable"),
            "{agent}: {}",
            text(&out)
        );
    }

    // Comments and trailing commas in JSONC-capable agents (Antigravity, Cursor, opencode)
    // must be read cleanly while preserving the user's other servers.
    let b2 = every_agent("mcp-jsonc-comments", "0.2.6");
    for (agent, rel, section) in [
        ("antigravity", ".gemini/config/mcp_config.json", "mcpServers"),
        ("cursor", ".cursor/mcp.json", "mcpServers"),
        ("opencode", ".config/opencode/opencode.json", "mcp"),
    ] {
        let p = b2.home().join(rel);
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(
            &p,
            format!("// my servers\n{{\n  /* keep */\n  \"{section}\": {{\n    \"mine\": {{\"command\": \"mine\",}},\n  }},\n}}\n"),
        )
        .unwrap();
        let out = b2.run(&["loop", "connect", "--mcp-only", "--agent", agent]);
        assert!(out.status.success(), "{agent} failed on JSONC: {}", text(&out));
        let raw = read(&p);
        assert!(raw.contains("// my servers"), "{agent} lost // comment:\n{raw}");
        assert!(raw.contains("/* keep */"), "{agent} lost /* */ comment:\n{raw}");
        let (stripped, _) = impeccable_common::jsonc::strip_jsonc(&raw).unwrap();
        let v: serde_json::Value = serde_json::from_str(&stripped).unwrap();
        assert_eq!(v[section]["mine"]["command"], serde_json::json!("mine"));
        assert!(v[section]["impeccable"].is_object());
    }
}

#[test]
fn broken_mcp_config_reports_file_reason_backup_command_and_never_overwrites() {
    let b = every_agent("mcp-broken-configs", "0.2.6");
    let cases = [
        ("antigravity", ".gemini/config/mcp_config.json", "{broken", "isn't valid JSON"),
        ("cursor", ".cursor/mcp.json", "{broken", "isn't valid JSON"),
        ("claude", ".claude.json", "{broken", "isn't valid JSON"),
        ("opencode", ".config/opencode/opencode.json", "{broken", "isn't valid JSON"),
        ("codex", ".codex/config.toml", "mcp_servers = [bad", "isn't valid TOML"),
    ];
    for (agent, rel, bad, expected_reason) in cases {
        let p = b.home().join(rel);
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(&p, bad).unwrap();
        let out = b.run(&["loop", "connect", "--mcp-only", "--agent", agent]);
        assert!(!out.status.success(), "{agent} should refuse broken file");
        let msg = text(&out);
        assert!(
            !msg.contains("already has an MCP server called impeccable"),
            "{agent} must not misreport broken file as conflicting server:\n{msg}"
        );
        assert!(msg.contains(&p.display().to_string()), "{agent} missing file path:\n{msg}");
        assert!(msg.contains(expected_reason), "{agent} missing reason:\n{msg}");
        assert!(msg.contains(".bak"), "{agent} missing backup copy in command:\n{msg}");
        assert!(
            msg.contains(&format!("impeccable@latest loop connect --mcp-only --agent {agent}")),
            "{agent} missing reconnect command:\n{msg}"
        );
        // Never overwrite what we cannot read.
        assert_eq!(read(&p), bad, "{agent} overwrote broken file!");
    }

    // If `<file>.bak` already exists, suggest `<file>.bak.1` so the user's earlier backup is never overwritten.
    let agy_p = b.home().join(".gemini/config/mcp_config.json");
    fs::write(format!("{}.bak", agy_p.display()), "earlier backup").unwrap();
    let out_bak = b.run(&["loop", "connect", "--mcp-only", "--agent", "antigravity"]);
    assert!(!out_bak.status.success());
    assert!(
        text(&out_bak).contains(".bak.1"),
        "expected non-clobbering .bak.1 when .bak already exists:\n{}",
        text(&out_bak)
    );

    // One broken agent (Antigravity) must not stop healthy agents (Claude Code, Codex) from connecting.
    let partial = every_agent("mcp-partial-failure", "0.2.6");
    let agy_cfg = partial.home().join(".gemini/config/mcp_config.json");
    fs::create_dir_all(agy_cfg.parent().unwrap()).unwrap();
    fs::write(&agy_cfg, "{broken").unwrap();
    let out = partial.run(&["loop", "connect", "--mcp-only", "--json"]);
    let v: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    let rows = v["agents"].as_array().unwrap();
    assert_eq!(
        rows.iter().find(|r| r["agent"] == "claude").unwrap()["result"],
        "connected",
        "healthy Claude Code should still connect: {v}"
    );
    assert_eq!(
        rows.iter().find(|r| r["agent"] == "codex").unwrap()["result"],
        "connected",
        "healthy Codex should still connect: {v}"
    );
    let agy_row = rows.iter().find(|r| r["agent"] == "antigravity").unwrap();
    assert_eq!(agy_row["result"], "failed", "{v}");
    assert!(
        agy_row["error"].as_str().unwrap().contains("isn't valid JSON"),
        "{agy_row}"
    );
    assert_eq!(read(&agy_cfg), "{broken");
}

#[test]
fn antigravity_zero_byte_migrated_mcp_config_works_end_to_end() {
    // Reproduces the exact Antigravity migration layout seen on customer machines:
    // ~/.gemini/config/mcp_config.json (0 bytes) alongside ~/.gemini/config/.migrated (0 bytes).
    let b = every_agent("agy-zero-byte-migrated", "0.2.8");
    let cfg_dir = b.home().join(".gemini/config");
    fs::create_dir_all(&cfg_dir).unwrap();
    let mcp_cfg = cfg_dir.join("mcp_config.json");
    let migrated = cfg_dir.join(".migrated");
    fs::write(&mcp_cfg, b"").unwrap();
    fs::write(&migrated, b"").unwrap();

    // 1. `login` MCP step (`loop connect --mcp-only`) connects Antigravity cleanly.
    let mcp_only = b.run(&["loop", "connect", "--mcp-only", "--agent", "antigravity"]);
    assert!(mcp_only.status.success(), "mcp-only failed: {}", text(&mcp_only));
    let v: serde_json::Value = serde_json::from_str(&read(&mcp_cfg)).unwrap();
    assert!(v["mcpServers"]["impeccable"].is_object(), "{v}");
    assert!(migrated.exists(), ".migrated marker must stay intact");

    // 2. Full `loop connect --agent antigravity` (including re-running from a fresh 0-byte file).
    let b2 = every_agent("agy-zero-byte-full-loop", "0.2.8");
    let cfg_dir2 = b2.home().join(".gemini/config");
    fs::create_dir_all(&cfg_dir2).unwrap();
    let mcp_cfg2 = cfg_dir2.join("mcp_config.json");
    let migrated2 = cfg_dir2.join(".migrated");
    fs::write(&mcp_cfg2, b"").unwrap();
    fs::write(&migrated2, b"").unwrap();

    let full = b2.run(&["loop", "connect", "--agent", "antigravity"]);
    assert!(full.status.success(), "full loop connect failed: {}", text(&full));
    let v2: serde_json::Value = serde_json::from_str(&read(&mcp_cfg2)).unwrap();
    assert!(v2["mcpServers"]["impeccable"].is_object(), "{v2}");
    assert!(migrated2.exists());

    // 3. `loop status --json` shows Antigravity fully connected.
    let st = b2.run(&["loop", "status", "--json"]);
    assert!(st.status.success(), "loop status failed: {}", text(&st));
    let sv: serde_json::Value = serde_json::from_slice(&st.stdout).unwrap();
    let agy = sv["agents"]
        .as_array()
        .unwrap()
        .iter()
        .find(|a| a["agent"] == "antigravity")
        .unwrap();
    assert_eq!(agy["connected"], true, "{agy}");
    assert_eq!(agy["mcp"], "registered", "{agy}");
    assert_eq!(agy["hooks"], true, "{agy}");
    assert_eq!(agy["instruction"], true, "{agy}");

    // 4. `loop disconnect` undoes cleanly without failing on the 0-byte original baseline.
    let disc = b2.run(&["loop", "disconnect"]);
    assert!(disc.status.success(), "loop disconnect failed: {}", text(&disc));
    assert!(migrated2.exists());
}

#[test]
fn codex_trust_opt_out_skips_trust_across_install_update_skills_login_and_connect() {
    let mut b = Box::new("codex-trust-opt-out");
    b.install_loop_version("0.2.8");
    script(
        &b.root.join("bin/codex"),
        r#"#!/bin/sh
home="${CODEX_HOME:-$HOME/.codex}"
f="$home/config.toml"
t="$home/trusted.list"
if [ "$1" = app-server ]; then
  touch "$t"
  while IFS= read -r line; do
    id=$(printf '%s' "$line" | jq '.id // empty')
    [ -n "$id" ] || continue
    case $(printf '%s' "$line" | jq -r .method) in
    hooks/list) r=$(jq -c --arg p "$home/hooks.json" --rawfile t "$t" '{data:[{hooks:[.hooks|to_entries[]|.key as $e|.value|to_entries[]|.key as $g|.value.hooks|to_entries[]|($p+":"+($e|gsub("(?<a>[a-z])(?<b>[A-Z])";"\(.a)_\(.b)")|ascii_downcase)+":"+($g|tostring)+":"+(.key|tostring)) as $k|{key:$k,sourcePath:$p,currentHash:("h-"+$k),trustStatus:(if ($t|split("\n")|index($k)) then "trusted" else "untrusted" end)}]}]}' "$home/hooks.json");;
    config/batchWrite)
      printf '%s' "$line" | jq -r '.params.edits[]|select(.value!=null)|.keyPath|capture("hooks.state.\"(?<k>.*)\"").k' >> "$t"
      printf '%s' "$line" | jq -r '.params.edits[]|select(.value==null)|.keyPath|capture("hooks.state.\"(?<k>.*)\"").k' | while IFS= read -r k; do grep -vxF "$k" "$t" > "$t.n"; mv "$t.n" "$t"; done
      r='{}';;
    *) r='{}';;
    esac
    printf '{"id":%s,"result":%s}\n' "$id" "$r"
  done
  exit 0
fi
case "$2" in
add)
  n="$3"; shift 3
  if [ "$1" = --url ]; then printf '\n[mcp_servers.%s]\nurl = "%s"\n' "$n" "$2" >> "$f"; exit 0; fi
  env=""
  while [ "$1" = --env ]; do env="$env$2
"; shift 2; done
  [ "$1" = -- ] && shift
  cmd="$1"; shift
  args=""; for a in "$@"; do args="$args${args:+, }\"$a\""; done
  printf '\n[mcp_servers.%s]\ncommand = "%s"\nargs = [%s]\n' "$n" "$cmd" "$args" >> "$f"
  if [ -n "$env" ]; then
    printf '\n[mcp_servers.%s.env]\n' "$n" >> "$f"
    printf '%s' "$env" | while IFS== read -r k v; do [ -n "$k" ] && printf '%s = "%s"\n' "$k" "$v" >> "$f"; done
  fi;;
remove) awk -v n="$3" '/^\[/{skip = ($0 == "[mcp_servers." n "]" || index($0, "[mcp_servers." n ".") == 1)} !skip' "$f" > "$f.t" && mv "$f.t" "$f";;
esac
exit 0
"#,
    );

    // Offline bundle for .agents (Codex user-scope skill + hooks).
    let bundle_root = b.root.join("bundle");
    let skill_dir = bundle_root.join(".agents/skills/impeccable");
    let bin_dir = skill_dir.join(format!(
        "scripts/bin/{}-{}",
        std::env::consts::OS,
        match std::env::consts::ARCH {
            "aarch64" => "arm64",
            "x86_64" => "x64",
            a => a,
        }
    ));
    fs::create_dir_all(&bin_dir).unwrap();
    fs::write(skill_dir.join("SKILL.md"), "---\nname: impeccable\nversion: 9.9.9\n---\n").unwrap();
    fs::write(skill_dir.join("scripts/impeccable"), "#!/bin/sh\nexit 0\n").unwrap();
    fs::write(bin_dir.join("impeccable"), "#!/bin/sh\nexit 0\n").unwrap();
    fs::create_dir_all(bundle_root.join(".codex")).unwrap();
    fs::write(
        bundle_root.join(".codex/hooks.json"),
        serde_json::json!({
            "hooks": {
                "PostToolUse": [{
                    "matcher": "Edit|Write|apply_patch",
                    "hooks": [{
                        "type": "command",
                        "command": ".agents/skills/impeccable/scripts/impeccable hook",
                        "timeout": 5
                    }]
                }],
                "Stop": [{
                    "hooks": [{
                        "type": "command",
                        "command": ".agents/skills/impeccable/scripts/impeccable hook",
                        "timeout": 30
                    }]
                }]
            }
        })
        .to_string(),
    )
    .unwrap();

    let project = b.root.join("proj");
    fs::create_dir_all(project.join(".git")).unwrap();

    b.env.insert("IMPECCABLE_BUNDLE_PATH".into(), bundle_root.display().to_string());
    b.env.insert("IMPECCABLE_NO_CODEX_TRUST".into(), "1".into());
    b.env.insert("IMPECCABLE_NO_TELEMETRY".into(), "1".into());
    b.env.insert("IMPECCABLE_NO_UPDATE_CHECK".into(), "1".into());

    let codex = b.home().join(".codex");
    let trusted_list = codex.join("trusted.list");

    // 1. `install`, `update`, `skills install`, `skills update` all install Codex hooks without trusting them.
    for args in [
        &["install", "-y", "--user", "--providers=codex"][..],
        &["update", "-y", "--user", "--providers=codex"][..],
        &["skills", "install", "-y", "--user", "--providers=codex", "--force"][..],
        &["skills", "update", "-y", "--user", "--providers=codex", "--force"][..],
    ] {
        let out = b.run_in(&project, args);
        assert!(out.status.success(), "{args:?} failed: {}", text(&out));
        assert!(codex.join("hooks.json").is_file(), "hooks.json must still be written for {args:?}");
        assert!(!trusted_list.exists(), "{args:?} touched Codex trust despite IMPECCABLE_NO_CODEX_TRUST=1");
    }

    // 2. First `login` that auto-installs the user-level Codex skill leaves Codex trust untouched.
    let login_home = b.root.join("login-home");
    fs::create_dir_all(login_home.join(".codex")).unwrap();
    let login_imp = b.root.join("login-imp");
    let offer_dir = impeccable_account::config::Account {
        issuer: ACCOUNT.into(),
        home: login_imp.clone(),
    }
    .dir();
    fs::create_dir_all(&offer_dir).unwrap();
    fs::write(offer_dir.join("sign-in-open"), "0 99999999999\n").unwrap();
    let mut login_env = b.env.clone();
    login_env.insert("HOME".into(), login_home.display().to_string());
    login_env.insert("USERPROFILE".into(), login_home.display().to_string());
    login_env.insert("CODEX_HOME".into(), login_home.join(".codex").display().to_string());
    login_env.insert("IMPECCABLE_HOME".into(), login_imp.display().to_string());
    // Home-rooted cwd forces user-level install during login's initial skill install.
    let login_out = Command::new(env!("CARGO_BIN_EXE_impeccable"))
        .current_dir(&login_home)
        .args(["login", "--no-browser"])
        .env_clear()
        .envs(&login_env)
        .stdin(Stdio::null())
        .output()
        .unwrap();
    assert!(login_out.status.success(), "login install failed: {}", text(&login_out));
    // Login's own install never answers for the agents' user settings: with stdin closed it
    // writes no Codex hooks there.
    assert!(!login_home.join(".codex/hooks.json").is_file(), "login wrote Codex hooks into user settings unasked");
    assert!(!login_home.join(".codex/trusted.list").exists(), "login touched Codex trust despite IMPECCABLE_NO_CODEX_TRUST=1");

    // 3. `loop connect` leaves trust untouched and keeps the `/hooks` manual step.
    let conn = b.run_in(&project, &["loop", "connect", "--agent", "codex", "--no-taste"]);
    assert!(conn.status.success(), "loop connect failed: {}", text(&conn));
    assert!(!trusted_list.exists(), "loop connect touched Codex trust despite IMPECCABLE_NO_CODEX_TRUST=1");
    assert!(text(&conn).contains("/hooks"), "expected manual /hooks step when trust is opted out: {}", text(&conn));

    // 4. `loop connect --upgrade` with opt-out skips trust and still surfaces `/hooks` in text and JSON.
    let raw_hooks = fs::read_to_string(codex.join("hooks.json")).unwrap();
    let mut hooks_doc: serde_json::Value = serde_json::from_str(&raw_hooks).unwrap();
    hooks_doc["hooks"].as_object_mut().unwrap().remove("Stop");
    fs::write(codex.join("hooks.json"), hooks_doc.to_string()).unwrap();
    let up_json = b.run_in(&project, &["loop", "connect", "--upgrade", "--agent", "codex", "--json"]);
    assert!(up_json.status.success(), "upgrade --json failed: {}", text(&up_json));
    let up_v: serde_json::Value = serde_json::from_slice(&up_json.stdout).unwrap();
    assert_eq!(up_v["folders"][0]["nextStep"], "Approve hooks in Codex via /hooks", "{up_v}");
    assert!(!trusted_list.exists(), "upgrade --json touched Codex trust despite IMPECCABLE_NO_CODEX_TRUST=1");

    // Re-trigger a changed upgrade to verify text output carries the `/hooks` reminder too.
    fs::write(codex.join("hooks.json"), hooks_doc.to_string()).unwrap();
    let up_txt = b.run_in(&project, &["loop", "connect", "--upgrade", "--agent", "codex"]);
    assert!(up_txt.status.success(), "upgrade text failed: {}", text(&up_txt));
    assert!(text(&up_txt).contains("/hooks"), "expected /hooks reminder in upgrade text: {}", text(&up_txt));
    assert!(!trusted_list.exists(), "upgrade text touched Codex trust despite IMPECCABLE_NO_CODEX_TRUST=1");

    // 5. Default non-interactive install/update (IMPECCABLE_NO_CODEX_TRUST unset)
    // NEVER silently trusts Codex hooks: it leaves trust untouched and tells an
    // agent to ask the user once (naming `hooks trust`, `--trust-hooks`, `/hooks`).
    b.env.remove("IMPECCABLE_NO_CODEX_TRUST");
    let out = b.run_in(&project, &["update", "-y", "--user", "--providers=codex"]);
    assert!(out.status.success(), "default update failed: {}", text(&out));
    let out_text = text(&out);
    assert!(
        !trusted_list.exists() || fs::read_to_string(&trusted_list).unwrap_or_default().trim().is_empty(),
        "default non-interactive update must not silently trust Codex hooks"
    );
    assert!(
        out_text.contains("Ask the user once")
            && out_text.contains("npx impeccable hooks trust")
            && out_text.contains("--trust-hooks")
            && out_text.contains("/hooks"),
        "expected ask-once hook guidance: {out_text}"
    );

    // 5b. Explicit `impeccable hooks trust` respects IMPECCABLE_NO_CODEX_TRUST=1,
    // and when unset trusts Impeccable's user-scope hooks cleanly.
    b.env.insert("IMPECCABLE_NO_CODEX_TRUST".into(), "1".into());
    let skipped = b.run_in(&project, &["hooks", "trust"]);
    assert!(skipped.status.success(), "hooks trust under opt-out failed: {}", text(&skipped));
    assert!(text(&skipped).contains("IMPECCABLE_NO_CODEX_TRUST"), "{}", text(&skipped));
    assert!(
        !trusted_list.exists() || fs::read_to_string(&trusted_list).unwrap_or_default().trim().is_empty(),
        "hooks trust must honor IMPECCABLE_NO_CODEX_TRUST=1"
    );

    b.env.remove("IMPECCABLE_NO_CODEX_TRUST");
    let trusted_cmd = b.run_in(&project, &["hooks", "trust"]);
    assert!(trusted_cmd.status.success(), "hooks trust failed: {}", text(&trusted_cmd));
    assert!(text(&trusted_cmd).contains("Codex: trusted"), "{}", text(&trusted_cmd));
    let trusted_after_cmd = fs::read_to_string(&trusted_list).expect("hooks trust should trust Codex hooks");
    assert!(trusted_after_cmd.contains(":post_tool_use:") && trusted_after_cmd.contains(":stop:"), "{trusted_after_cmd}");

    // Once hooks are already trusted, a repeat update prints no redundant ask-once prompt.
    let repeat = b.run_in(&project, &["update", "-y", "--user", "--providers=codex"]);
    assert!(repeat.status.success(), "repeat update failed: {}", text(&repeat));
    assert!(!text(&repeat).contains("Ask the user once"), "already-trusted hooks should not prompt again: {}", text(&repeat));

    // Clearing trust and passing `--trust-hooks` explicitly trusts user-scope hooks on update.
    fs::remove_file(&trusted_list).unwrap();
    let explicit_flag = b.run_in(&project, &["update", "-y", "--user", "--providers=codex", "--trust-hooks"]);
    assert!(explicit_flag.status.success(), "explicit --trust-hooks failed: {}", text(&explicit_flag));
    let trusted_after_flag = fs::read_to_string(&trusted_list).expect("--trust-hooks should trust Codex hooks");
    assert!(trusted_after_flag.contains(":post_tool_use:") && trusted_after_flag.contains(":stop:"), "{trusted_after_flag}");

    // `loop connect --upgrade` still trusts Loop + user skill hooks when IMPECCABLE_NO_CODEX_TRUST is unset.
    let up_default = b.run_in(&project, &["loop", "connect", "--upgrade", "--agent", "codex"]);
    assert!(up_default.status.success(), "default upgrade failed: {}", text(&up_default));
    let trusted_before = fs::read(&trusted_list).expect("default upgrade should trust Codex hooks");
    let trusted_str = String::from_utf8_lossy(&trusted_before);
    assert!(trusted_str.contains(":post_tool_use:") && trusted_str.contains(":stop:"), "{trusted_str}");

    // 6. Teardown with IMPECCABLE_NO_CODEX_TRUST=1 (`loop disconnect` + `logout`):
    // hooks are removed from hooks.json while existing trust entries stay byte-for-byte unchanged.
    b.env.insert("IMPECCABLE_NO_CODEX_TRUST".into(), "1".into());
    let disc = b.run_in(&project, &["loop", "disconnect"]);
    assert!(disc.status.success(), "loop disconnect failed: {}", text(&disc));
    assert_eq!(
        fs::read(&trusted_list).unwrap(),
        trusted_before,
        "loop disconnect modified Codex trust despite IMPECCABLE_NO_CODEX_TRUST=1"
    );
    let after_disc = fs::read_to_string(codex.join("hooks.json")).unwrap();
    assert!(!after_disc.contains("loop-hook"), "Loop hooks should be removed on disconnect: {after_disc}");

    // Seed a SessionStart hook and a file-backed sign-in, then run `logout` with IMPECCABLE_NO_CODEX_TRUST=1.
    let mut hooks_v: serde_json::Value = serde_json::from_str(&after_disc).unwrap();
    hooks_v["hooks"]["SessionStart"] = serde_json::json!([{
        "hooks": [{
            "type": "command",
            "command": "IMPECCABLE_HOOK_HARNESS=codex '/tmp/fake-launcher' hook",
            "timeout": 5
        }]
    }]);
    fs::write(codex.join("hooks.json"), hooks_v.to_string()).unwrap();
    let account = impeccable_account::config::Account {
        issuer: ACCOUNT.into(),
        home: PathBuf::from(&b.env["IMPECCABLE_HOME"]),
    };
    let store = impeccable_account::store::Store::new(&account);
    let lock = store.lock().unwrap();
    let state = impeccable_account::store::State {
        taste: false,
        schema: 1,
        scopes: vec![],
        issuer: ACCOUNT.into(),
        generation: 1,
        signed_in: true,
        backend: impeccable_account::store::Backend::File,
        token_endpoint: format!("{ACCOUNT}/oauth/token"),
        revocation_endpoint: None,
        login: 1,
        subject: None,
        signed_out_at: 0,
        file_until_signed: false,
        pending_file_cleanup: false,
        keychain_migration_attempted: false,
    };
    let secret = impeccable_account::store::Secret {
        generation: 1,
        refresh_token: "rt".into(),
        access_token: "at".into(),
        access_expires_at: impeccable_account::session::now() + 3600,
    };
    store.save(&lock, &state, &secret).unwrap();
    drop(lock);

    let lo = b.run_in(&project, &["logout"]);
    assert!(lo.status.success(), "logout failed: {}", text(&lo));
    assert_eq!(
        fs::read(&trusted_list).unwrap(),
        trusted_before,
        "logout modified Codex trust despite IMPECCABLE_NO_CODEX_TRUST=1"
    );
    let after_lo = fs::read_to_string(codex.join("hooks.json")).unwrap();
    assert!(
        !after_lo.contains("IMPECCABLE_HOOK_HARNESS=codex"),
        "SessionStart hook should be removed on logout: {after_lo}"
    );
}

#[test]
fn hooks_trust_enables_pending_hermes_plugin_on_explicit_opt_in() {
    let mut b = Box::new("hermes-hooks-trust");
    let hermes_home = b.home().join(".hermes");
    let plugin_dir = hermes_home.join("plugins/impeccable-design-hook");
    fs::create_dir_all(&plugin_dir).unwrap();
    for file in ["plugin.yaml", "__init__.py"] {
        fs::write(plugin_dir.join(file), "# test plugin\n").unwrap();
    }
    let enabled_log = b.root.join("hermes-enabled.log");
    script(
        &b.root.join("bin/hermes"),
        &format!(
            "#!/bin/sh\necho \"$*\" >> '{}'\nif [ \"$1\" = plugins ] && [ \"$2\" = enable ]; then\n  printf 'plugins:\\n  enabled:\\n    - %s\\n' \"$3\" > '{}/config.yaml'\nfi\nexit 0\n",
            enabled_log.display(),
            hermes_home.display(),
        ),
    );
    b.env.insert("HERMES_HOME".into(), hermes_home.display().to_string());

    // Explicit `impeccable hooks trust` enables the pending Hermes plugin.
    let out = b.run_in(b.root.as_path(), &["hooks", "trust"]);
    assert!(out.status.success(), "hooks trust failed: {}", text(&out));
    assert!(text(&out).contains("Hermes: enabled"), "{}", text(&out));
    assert_eq!(
        fs::read_to_string(&enabled_log).unwrap().trim(),
        "plugins enable impeccable-design-hook"
    );

    // Running `impeccable hooks trust` a second time reports nothing pending.
    let again = b.run_in(b.root.as_path(), &["hooks", "trust"]);
    assert!(again.status.success(), "second hooks trust failed: {}", text(&again));
    assert!(
        text(&again).contains("No pending Impeccable hooks need approval"),
        "{}",
        text(&again)
    );
}

#[test]
fn first_run_consolidates_owned_impeccable_bins_without_rewriting_mcp_configs() {
    use sha2::{Digest, Sha256};

    let mut b = every_agent("single-engine-consolidation", "0.2.8");
    b.env.insert("IMPECCABLE_FORCE_ENGINE_CONSOLIDATION".into(), "1".into());
    let cur = env!("CARGO_PKG_VERSION");
    let exe_bytes = fs::read(env!("CARGO_BIN_EXE_impeccable")).unwrap();
    let digest: String = Sha256::digest(&exe_bytes).iter().map(|b| format!("{b:02x}")).collect();
    let arch = if cfg!(target_arch = "aarch64") { "arm64" } else { "x64" };
    let manifest_path = b.root.join("engine-checksums.txt");
    fs::write(&manifest_path, format!("{cur} impeccable-darwin-{arch} {digest}\n")).unwrap();
    b.env.insert(
        "IMPECCABLE_ENGINE_MANIFEST".into(),
        manifest_path.display().to_string(),
    );

    let bin_dir = b.home().join(".impeccable/bin");
    fs::create_dir_all(bin_dir.join("0.1.36")).unwrap();
    fs::create_dir_all(bin_dir.join("0.1.41")).unwrap();
    fs::write(bin_dir.join("0.1.36/impeccable"), b"old-36").unwrap();
    fs::write(bin_dir.join("0.1.36/impeccable.verified"), "deadbeef 6\n").unwrap();
    fs::write(bin_dir.join("0.1.41/impeccable"), b"old-41").unwrap();
    script(&bin_dir.join("impeccable"), "#!/bin/sh\necho 'impeccable-engine 0.1.36'\n");
    script(&bin_dir.join("mcp-engine"), "#!/bin/sh\necho 'impeccable-engine 0.1.36'\n");
    fs::write(bin_dir.join("mcp"), "#!/bin/sh\nconnected_version='0.1.36'\n").unwrap();

    // Codex config.toml still pointing at 0.1.36: must NOT be rewritten AND 0.1.36 must NOT be pruned.
    let codex_cfg = b.home().join(".codex/config.toml");
    let original_codex = format!(
        "[mcp_servers.impeccable]\ncommand = \"{}\"\nargs = [\"mcp\"]\nstartup_timeout_sec = 45\n",
        bin_dir.join("0.1.36/impeccable").display()
    );
    fs::write(&codex_cfg, &original_codex).unwrap();

    // Run `agents running --json` first: must NOT trigger consolidation.
    let running = b.run(&["agents", "running", "--json"]);
    assert!(running.status.success(), "{}", text(&running));
    assert!(bin_dir.join("0.1.41").is_dir(), "agents running must not run consolidation");

    // Run a normal command (`loop status --json`): seeds current engine & refreshes mcp-engine/mcp with zero deletion.
    let status = b.run(&["loop", "status", "--json"]);
    assert!(status.status.success(), "{}", text(&status));

    assert!(bin_dir.join(cur).join("impeccable").is_file(), "current version must be seeded");
    assert!(bin_dir.join(cur).join("impeccable.verified").is_file(), "verified stamp must be written");
    assert!(bin_dir.join(format!(".consolidated-{cur}")).is_file(), "consolidation stamp must be written");
    assert!(bin_dir.join("0.1.36/impeccable").is_file(), "older version dirs are never deleted");
    assert!(bin_dir.join("0.1.41/impeccable").is_file(), "older version dirs are never deleted");
    assert!(bin_dir.join("impeccable").is_file(), "legacy bin is never deleted");
    assert_eq!(fs::read(bin_dir.join("mcp-engine")).unwrap(), exe_bytes);
    assert!(read(&bin_dir.join("mcp")).contains(&format!("connected_version='{cur}'")));
    assert_eq!(read(&codex_cfg), original_codex, "MCP config must never be rewritten");
}

#[test]
fn doctor_loop_status_and_update_report_stale_path_binary_without_deleting_it() {
    let mut b = every_agent("stale-path-binary", "0.2.9");
    let local_bin = b.home().join(".local/bin");
    fs::create_dir_all(&local_bin).unwrap();
    let stale_bin = local_bin.join("impeccable");
    script(&stale_bin, "#!/bin/sh\necho 'impeccable-engine 0.1.30'\n");

    let existing_path = b.env.get("PATH").cloned().unwrap_or_default();
    b.env.insert(
        "PATH".into(),
        format!("{}:{existing_path}", local_bin.display()),
    );
    b.env.remove("IMPECCABLE_NO_PATH_PROBE");

    // 1. `doctor --json` exposes staleBinaries and a stale-path-binary finding.
    let doc_json = b.run(&["doctor", "--json"]);
    assert!(doc_json.status.success(), "{}", text(&doc_json));
    let v: serde_json::Value = serde_json::from_slice(&doc_json.stdout).unwrap();
    let stale = v["staleBinaries"].as_array().expect("staleBinaries array");
    assert_eq!(stale.len(), 1, "{v}");
    assert_eq!(stale[0]["path"], stale_bin.display().to_string());
    assert_eq!(stale[0]["version"], "0.1.30");
    assert!(
        v["findings"]
            .as_array()
            .unwrap()
            .iter()
            .any(|f| f["id"] == "stale-path-binary"
                && f["path"] == stale_bin.display().to_string()
                && f["summary"].as_str().is_some_and(|s| s.contains("0.1.30"))),
        "{v}"
    );

    // 2. `doctor` text output warns with exact path and version.
    let doc_text = b.run(&["doctor"]);
    assert!(doc_text.status.success(), "{}", text(&doc_text));
    let doc_out = String::from_utf8_lossy(&doc_text.stdout);
    assert!(doc_out.contains("stale-path-binary"), "{doc_out}");
    assert!(doc_out.contains(&stale_bin.display().to_string()), "{doc_out}");
    assert!(doc_out.contains("0.1.30"), "{doc_out}");

    // 3. `loop status --json` exposes staleBinaries + signInNeeded: null.
    let ls_json = b.run(&["loop", "status", "--json"]);
    assert!(ls_json.status.success(), "{}", text(&ls_json));
    let lsv: serde_json::Value = serde_json::from_slice(&ls_json.stdout).unwrap();
    assert_eq!(lsv["signedIn"], false, "{lsv}");
    assert!(lsv["signInNeeded"].is_null(), "{lsv}");
    let ls_stale = lsv["staleBinaries"].as_array().expect("staleBinaries array");
    assert_eq!(ls_stale.len(), 1, "{lsv}");
    assert_eq!(ls_stale[0]["path"], stale_bin.display().to_string());
    assert_eq!(ls_stale[0]["version"], "0.1.30");

    // 4. `loop status` text output warns too.
    let ls_text = b.run(&["loop", "status"]);
    assert!(ls_text.status.success(), "{}", text(&ls_text));
    let ls_out = String::from_utf8_lossy(&ls_text.stdout);
    assert!(ls_out.contains(&stale_bin.display().to_string()), "{ls_out}");
    assert!(ls_out.contains("0.1.30"), "{ls_out}");

    // 5. Never auto-deleted outside ~/.impeccable.
    assert!(stale_bin.is_file(), "stale PATH binary must never be auto-deleted");
}

#[test]
fn loop_connect_mcp_only_wires_every_claude_account_and_registers_browser_host() {
    // Catches sibling Claude Code accounts (~/.claude-b, ~/.claude-c) keeping the
    // remote HTTP MCP entry (or missing impeccable) so none of their sessions get local browser_*
    // tools, or loop connect skipping Chrome native-messaging host registration.
    let mut b = Box::new("claude-multi-mcp");
    b.env.remove("CI");

    let default_claude = b.home().join(".claude");
    let claude_b = b.home().join(".claude-b");
    let claude_c = b.home().join(".claude-c");
    let claude_empty = b.home().join(".claude-empty");
    let claude_notes = b.home().join(".claude-notes");
    let claude_custom = b.home().join(".claude-custom");
    fs::create_dir_all(&default_claude).unwrap();
    fs::create_dir_all(&claude_b).unwrap();
    fs::create_dir_all(&claude_c).unwrap();
    fs::create_dir_all(&claude_empty).unwrap();
    fs::create_dir_all(&claude_notes).unwrap();
    fs::create_dir_all(&claude_custom).unwrap();
    // A folder holding only CLAUDE.md isn't an account; leave it alone.
    fs::write(claude_notes.join("CLAUDE.md"), "# notes only\n").unwrap();
    // A sibling holding a custom wrapper whose binary starts with `impeccable` stays untouched.
    let custom_wrapper = r#"{"mcpServers":{"impeccable":{"type":"stdio","command":"/opt/impeccable-proxy","args":["mcp"]}}}"#;
    fs::write(claude_custom.join(".claude.json"), custom_wrapper).unwrap();
    // A symlink pointing outside HOME must never be written.
    let outside = b.root.join("outside-claude");
    fs::create_dir_all(&outside).unwrap();
    fs::write(outside.join("settings.json"), "{}\n").unwrap();
    #[cfg(unix)]
    std::os::unix::fs::symlink(&outside, b.home().join(".claude-link")).unwrap();

    fs::write(
        b.home().join(".claude.json"),
        r#"{"mcpServers":{"impeccable-staging":{"type":"http","url":"https://api.impeccable-staging.style/mcp"}}}"#,
    )
    .unwrap();
    fs::write(
        claude_b.join(".claude.json"),
        r#"{"mcpServers":{"impeccable":{"type":"http","url":"https://api.impeccable.style/mcp"},"impeccable-staging":{"type":"http","url":"https://api.impeccable-staging.style/mcp"}}}"#,
    )
    .unwrap();
    fs::write(claude_c.join("settings.json"), "{}\n").unwrap();

    // Seed a Chrome profile + verified cached engine so native-host registration runs.
    let chrome = if cfg!(target_os = "macos") {
        b.home().join("Library/Application Support/Google/Chrome")
    } else {
        b.home().join(".config/google-chrome")
    };
    fs::create_dir_all(&chrome).unwrap();
    let eng_dir = b.home().join(".impeccable/bin/0.1.49");
    fs::create_dir_all(&eng_dir).unwrap();
    let eng_bin = eng_dir.join("impeccable");
    script(&eng_bin, "#!/bin/sh\nexit 0\n");
    fs::write(
        eng_dir.join("impeccable.verified"),
        format!("sha {}\n", fs::metadata(&eng_bin).unwrap().len()),
    )
    .unwrap();

    let out = b.run(&["loop", "connect", "--mcp-only", "--agent", "claude"]);
    assert!(out.status.success(), "{}", text(&out));

    let launcher = b.launcher();
    for path in [
        b.home().join(".claude.json"),
        claude_b.join(".claude.json"),
        claude_c.join(".claude.json"),
    ] {
        let v: serde_json::Value = serde_json::from_str(&read(&path)).unwrap();
        assert_eq!(v["mcpServers"]["impeccable"]["type"], "stdio", "{path:?}: {v}");
        assert_eq!(v["mcpServers"]["impeccable"]["command"], launcher, "{path:?}: {v}");
        assert_eq!(v["mcpServers"]["impeccable"]["args"], serde_json::json!(["mcp"]), "{path:?}: {v}");
        assert_eq!(
            v["mcpServers"]["impeccable"]["env"]["IMPECCABLE_ACCOUNT_URL"],
            "https://api.impeccable.style",
            "{path:?}: {v}"
        );
    }
    // Other servers (such as impeccable-staging) stay untouched.
    let top_default: serde_json::Value = serde_json::from_str(&read(&b.home().join(".claude.json"))).unwrap();
    assert_eq!(
        top_default["mcpServers"]["impeccable-staging"]["url"],
        "https://api.impeccable-staging.style/mcp"
    );
    let top_b: serde_json::Value = serde_json::from_str(&read(&claude_b.join(".claude.json"))).unwrap();
    assert_eq!(
        top_b["mcpServers"]["impeccable-staging"]["url"],
        "https://api.impeccable-staging.style/mcp"
    );
    // Unrelated empty, CLAUDE.md-only, outside-HOME symlink, and custom-wrapper siblings stay untouched.
    assert!(!claude_empty.join(".claude.json").exists());
    assert!(!claude_notes.join(".claude.json").exists());
    assert!(!outside.join(".claude.json").exists());
    assert_eq!(read(&claude_custom.join(".claude.json")), custom_wrapper);
    // Chrome's native-messaging host manifest is registered alongside MCP setup.
    #[cfg(unix)]
    {
        assert!(b.home().join(".impeccable/browser/host").is_file());
        assert!(chrome.join("NativeMessagingHosts/style.impeccable.browser.json").is_file());
    }

    // Running with CLAUDE_CONFIG_DIR=$HOME/.claude writes BOTH $HOME/.claude/.claude.json AND $HOME/.claude.json.
    fs::write(
        b.home().join(".claude.json"),
        r#"{"mcpServers":{"impeccable":{"type":"http","url":"https://api.impeccable.style/mcp"}}}"#,
    )
    .unwrap();
    b.env.insert("CLAUDE_CONFIG_DIR".into(), default_claude.display().to_string());
    let out2 = b.run(&["loop", "connect", "--mcp-only", "--agent", "claude"]);
    assert!(out2.status.success(), "{}", text(&out2));
    let replaced_default: serde_json::Value = serde_json::from_str(&read(&b.home().join(".claude.json"))).unwrap();
    assert_eq!(replaced_default["mcpServers"]["impeccable"]["type"], "stdio");
    let replaced_dir: serde_json::Value = serde_json::from_str(&read(&default_claude.join(".claude.json"))).unwrap();
    assert_eq!(replaced_dir["mcpServers"]["impeccable"]["type"], "stdio");

    // Under CI, sibling accounts are not rewritten.
    let remote_only = r#"{"mcpServers":{"impeccable":{"type":"http","url":"https://api.impeccable.style/mcp"}}}"#;
    fs::write(claude_b.join(".claude.json"), remote_only).unwrap();
    b.env.insert("CI".into(), "true".into());
    b.env.remove("CLAUDE_CONFIG_DIR");
    let out3 = b.run(&["loop", "connect", "--mcp-only", "--agent", "claude"]);
    assert!(out3.status.success(), "{}", text(&out3));
    assert_eq!(read(&claude_b.join(".claude.json")), remote_only);
}

#[test]
fn loop_connect_isolated_home_never_touches_sibling_claude_accounts() {
    let mut b = Box::new("claude-isolated-mcp");
    let isolated_imp = b.root.join("isolated-impeccable");
    let isolated_claude = b.root.join("isolated-claude");
    let sibling = b.home().join(".claude-b");
    fs::create_dir_all(&isolated_imp).unwrap();
    fs::create_dir_all(&isolated_claude).unwrap();
    fs::create_dir_all(&sibling).unwrap();
    let untouched = r#"{"mcpServers":{"impeccable":{"type":"http","url":"https://api.impeccable.style/mcp"}}}"#;
    fs::write(sibling.join(".claude.json"), untouched).unwrap();

    b.env.insert("IMPECCABLE_HOME".into(), isolated_imp.display().to_string());
    b.env.insert("CLAUDE_CONFIG_DIR".into(), isolated_claude.display().to_string());

    let out = b.run(&["loop", "connect", "--mcp-only", "--agent", "claude"]);
    assert!(out.status.success(), "{}", text(&out));
    assert!(isolated_claude.join(".claude.json").is_file());
    assert_eq!(read(&sibling.join(".claude.json")), untouched);
}

#[test]
fn loop_connect_taste_warns_and_session_hook_skips_when_sign_in_lacks_taste_read() {
    let mut b = Box::new("taste-missing-scope");
    b.install_loop();
    let claude = b.home().join(".claude");
    fs::create_dir_all(&claude).unwrap();
    b.env.insert("CLAUDE_CONFIG_DIR".into(), claude.display().to_string());
    b.env.insert("IMPECCABLE_CREDENTIAL_STORE".into(), "file".into());
    let account = impeccable_account::config::Account::from_env(&b.env).unwrap();
    impeccable_account::store::private_dir(&account.dir()).unwrap();
    let state = serde_json::json!({
        "taste": false,
        "schema": 1,
        "scopes": ["account:read", "rules:read"],
        "issuer": account.issuer,
        "generation": 1,
        "signed_in": true,
        "backend": "file",
        "token_endpoint": format!("{}/oauth/token", account.issuer),
        "login": 1,
        "signed_out_at": 0
    });
    impeccable_account::store::write_private(
        &account.dir().join("state.json"),
        state.to_string().as_bytes(),
    )
    .unwrap();

    // Plain `loop connect` must not nag about Taste when the active sign-in lacks taste:read.
    let plain = b.run(&["loop", "connect", "--agent", "claude"]);
    assert!(plain.status.success(), "{}", text(&plain));
    assert!(!text(&plain).contains("loop connect --taste"), "{}", text(&plain));

    // Explicit `loop connect --taste` warns clearly, and SessionStart skips the taste.get line.
    let explicit = b.run(&["loop", "connect", "--agent", "claude", "--taste"]);
    assert!(explicit.status.success(), "{}", text(&explicit));
    let out = text(&explicit);
    assert!(out.contains("Taste: warning"), "{out}");
    assert!(out.contains("does not include Taste yet"), "{out}");

    b.env.insert("IMPECCABLE_HOOK_HARNESS".into(), "claude".into());
    let hook = b.run_with_stdin(&["hook"], b"{\"hook_event_name\":\"SessionStart\"}");
    assert!(hook.status.success(), "{}", text(&hook));
    let hook_out = String::from_utf8_lossy(&hook.stdout);
    assert!(!hook_out.contains(TASTE_LINE), "{hook_out}");
    assert!(hook_out.contains("Ask the person through Loop:"), "{hook_out}");
}

#[cfg(target_os = "macos")]
#[test]
fn loop_connect_status_and_upgrade_work_when_loop_lives_in_system_applications() {
    let mut b = Box::new("loop-in-system-applications");
    let sys_apps = b.root.join("system-applications");
    let macos = sys_apps.join("Impeccable Loop.app/Contents/MacOS");
    fs::create_dir_all(&macos).unwrap();
    let sys_helper = macos.join("loop-hook");
    script(&sys_helper, "#!/bin/sh\nexit 0\n");
    fs::write(
        sys_apps.join("Impeccable Loop.app/Contents/Info.plist"),
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" \"http://www.apple.com/DTDs/PropertyList-1.0.dtd\">\n<plist version=\"1.0\"><dict><key>CFBundleShortVersionString</key><string>0.3.0</string></dict></plist>\n",
    )
    .unwrap();
    b.env.insert("IMPECCABLE_TEST_SYSTEM_APPS".into(), sys_apps.display().to_string());

    // `loop status --json` sees Loop in /Applications without ~/Applications existing.
    assert!(!b.home().join("Applications/Impeccable Loop.app").exists());
    let status_out = b.run(&["loop", "status", "--json"]);
    assert!(status_out.status.success(), "{}", text(&status_out));
    let status_json: serde_json::Value = serde_json::from_slice(&status_out.stdout).unwrap();
    assert_eq!(status_json["loop"]["installed"], true);
    assert_eq!(status_json["loop"]["version"], "0.3.0");

    // `loop connect --json` connects Claude Code and Codex using the /Applications helper.
    let connect_out = b.run(&["loop", "connect", "--json", "--no-taste"]);
    assert!(connect_out.status.success(), "{}", text(&connect_out));
    let connect_json: serde_json::Value = serde_json::from_slice(&connect_out.stdout).unwrap();
    assert_eq!(connect_json["ok"], true);
    let claude_settings = read(&b.home().join(".claude/settings.json"));
    assert!(
        claude_settings.contains(&sys_helper.display().to_string()),
        "Claude hooks should point to /Applications helper:\n{claude_settings}"
    );
    let codex_hooks = read(&b.home().join(".codex/hooks.json"));
    assert!(
        codex_hooks.contains(&sys_helper.display().to_string()),
        "Codex hooks should point to /Applications helper:\n{codex_hooks}"
    );

    // Moving Loop from ~/Applications into /Applications: `loop connect --upgrade --json` rewrites hooks to /Applications.
    let mut moved = Box::new("loop-moved-to-system-applications");
    moved.install_loop_version("0.3.0");
    assert!(moved.run(&["loop", "connect", "--json", "--no-taste"]).status.success());
    let moved_sys_apps = moved.root.join("system-applications");
    fs::create_dir_all(&moved_sys_apps).unwrap();
    fs::rename(
        moved.home().join("Applications/Impeccable Loop.app"),
        moved_sys_apps.join("Impeccable Loop.app"),
    )
    .unwrap();
    moved.env.insert("IMPECCABLE_TEST_SYSTEM_APPS".into(), moved_sys_apps.display().to_string());
    moved.env.insert("IMPECCABLE_NO_CODEX_TRUST".into(), "1".into());
    // Before upgrade: `loop status` flags stale hooks (`hooks: false`) and `loop connect --check` flags needed rewrites.
    let stale_status_out = moved.run(&["loop", "status", "--json"]);
    assert!(stale_status_out.status.success(), "{}", text(&stale_status_out));
    let stale_status: serde_json::Value = serde_json::from_slice(&stale_status_out.stdout).unwrap();
    let stale_claude = stale_status["agents"]
        .as_array()
        .unwrap()
        .iter()
        .find(|a| a["agent"] == "claude")
        .unwrap();
    assert_eq!(stale_claude["hooks"], false, "moved Loop must not report stale ~/Applications hooks as active");
    let check_out = moved.run(&["loop", "connect", "--check", "--json"]);
    assert!(check_out.status.success(), "{}", text(&check_out));
    let check_json: serde_json::Value = serde_json::from_slice(&check_out.stdout).unwrap();
    let check_claude = check_json["folders"]
        .as_array()
        .unwrap()
        .iter()
        .find(|f| f["agent"] == "claude" && f["skipped"] == false)
        .unwrap();
    assert!(
        !check_claude["added"].as_array().unwrap().is_empty(),
        "--check must flag hooks still pointing at ~/Applications after Loop moved: {check_json}"
    );
    let upgrade_out = moved.run(&["loop", "connect", "--upgrade", "--json"]);
    assert!(upgrade_out.status.success(), "{}", text(&upgrade_out));
    let upgraded_claude = read(&moved.home().join(".claude/settings.json"));
    let upgraded_codex = read(&moved.home().join(".codex/hooks.json"));
    let moved_helper = moved_sys_apps.join("Impeccable Loop.app/Contents/MacOS/loop-hook");
    assert!(
        upgraded_claude.contains(&moved_helper.display().to_string())
            && !upgraded_claude.contains(&moved.home().join("Applications/Impeccable Loop.app").display().to_string()),
        "upgrade should migrate Claude hooks from ~/Applications to /Applications:\n{upgraded_claude}"
    );
    assert!(
        upgraded_codex.contains(&moved_helper.display().to_string())
            && !upgraded_codex.contains(&moved.home().join("Applications/Impeccable Loop.app").display().to_string()),
        "upgrade should migrate Codex hooks from ~/Applications to /Applications:\n{upgraded_codex}"
    );
    // After upgrade: both `loop status` and `loop connect --check` report clean hooks.
    let fresh_status_out = moved.run(&["loop", "status", "--json"]);
    assert!(fresh_status_out.status.success(), "{}", text(&fresh_status_out));
    let fresh_status: serde_json::Value = serde_json::from_slice(&fresh_status_out.stdout).unwrap();
    let fresh_claude = fresh_status["agents"]
        .as_array()
        .unwrap()
        .iter()
        .find(|a| a["agent"] == "claude")
        .unwrap();
    assert_eq!(fresh_claude["hooks"], true, "after upgrade, /Applications hooks read active");
    let post_check_out = moved.run(&["loop", "connect", "--check", "--json"]);
    assert!(post_check_out.status.success(), "{}", text(&post_check_out));
    let post_check: serde_json::Value = serde_json::from_slice(&post_check_out.stdout).unwrap();
    let post_claude = post_check["folders"]
        .as_array()
        .unwrap()
        .iter()
        .find(|f| f["agent"] == "claude" && f["skipped"] == false)
        .unwrap();
    assert!(
        post_claude["added"].as_array().unwrap().is_empty(),
        "after upgrade, --check should report no pending hook rewrites: {post_check}"
    );
}
