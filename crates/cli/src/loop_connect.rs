//! `impeccable loop connect` and `loop disconnect`: connect a person's coding agents to
//! Needs you and Loop.
//!
//! For each agent found (Claude Code, Codex, Cursor, Copilot, opencode), connect:
//! 1. gives it the local `impeccable mcp` server (REN-2507), through its CLI or the engine
//!    journal, replacing an earlier entry of connect's own, then checks the exact global entry;
//! 2. adds Loop's hooks through the agents engine (journaled, undone exactly), and takes out
//!    older hand-added forms of the same hooks;
//! 3. writes the record Loop's helper reads.
//!
//! Disconnect stops Loop waking, then removes journaled resources. Claude and Codex
//! MCP servers stay; journal-owned entries created here are undone with the wake resources.
//! The local server works under the CLI's own sign-in, so no agent signs in on its own.
use impeccable_agents::{installed_specs, installed_specs_in, recover_spec, run_spec, Hook, McpApproval, Spec};
use crate::agent_block;
use crate::codex_trust;
use impeccable_common::Io;
use serde_json::{json, Value};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

/// The account services an agent's server may use, as `normalize_origin` spells them. The
/// entry pins one in the agent's own configuration, where it outlives the variable, so any
/// other account URL is refused, never followed and never replaced by production.
const ACCOUNTS: [&str; 2] = [impeccable_account::config::DEFAULT_ACCOUNT_URL, "https://api.impeccable-staging.style"];
/// The web MCP servers earlier connects wrote: an entry naming one is connect's own and is
/// replaced by the local server. Staging's retired host stays here, read only, so an entry
/// written before staging moved to its own domain is still replaced rather than refused.
const WEB_MCP: [&str; 3] = ["https://api.impeccable.style/mcp", "https://api.impeccable-staging.style/mcp", "https://api.staging.impeccable.style/mcp"];
/// Loop's preferences, where its Settings keep the person's server pick, and the bundle key
/// naming the server a Loop was built for (Loop's own reading of both).
const LOOP_PREFERENCES: &str = "Library/Preferences/style.impeccable.loop.plist";
const LOOP_PICK: &str = "impeccable.server";
const LOOP_BUNDLE_SERVER: &str = "ImpeccableServer";
/// The variable the local server reads its account service from.
const ACCOUNT_VAR: &str = "IMPECCABLE_ACCOUNT_URL";

/// What every agent's entry runs this command: the local server's command and account
/// service. Set by every `init_target` (not once per process), so a later call never reuses
/// an earlier one's. Per thread, as each command runs its connect on one.
#[derive(Clone)]
struct Target {
    account: &'static str,
    command: String,
    /// Windows only: the engine's own folder, pinned in every entry. There is no launcher to
    /// carry it, so an agent started without `IMPECCABLE_HOME` would miss a custom one's sign-in.
    home: Option<String>,
}
thread_local! {
    static TARGET: std::cell::RefCell<Option<Target>> = const { std::cell::RefCell::new(None) };
}

fn target() -> Target {
    TARGET.with_borrow(Clone::clone).expect("init_target runs before any entry is read")
}

/// The account service connect points agents at: `IMPECCABLE_ACCOUNT_URL` when set (Loop sets
/// it when it runs connect), else the installed Loop's, else production. A set variable naming
/// neither service is refused.
/// Whether connect would write this run's account into an agent: production or staging.
pub(crate) fn known_account(io: &Io) -> bool {
    account_for(io).is_ok()
}

fn account_for(io: &Io) -> Result<&'static str> {
    if let Some(raw) = io.env(ACCOUNT_VAR).map(str::trim).filter(|s| !s.is_empty()) {
        let origin = impeccable_account::config::normalize_origin(raw);
        return ACCOUNTS.iter().copied().find(|a| origin.as_deref() == Some(*a)).ok_or_else(|| {
            "IMPECCABLE_ACCOUNT_URL isn't the Impeccable account or its staging service, so no MCP server was added. Unset it to connect to Impeccable.".into()
        });
    }
    Ok(io.home().and_then(|home| loop_account(io, &home)).unwrap_or(ACCOUNTS[0]))
}

/// The account service the installed Loop uses, by Loop's own rule: the person's Settings pick
/// applies to a Loop built for staging or production; otherwise the server it was built for. A
/// Loop built for anything else (a local rehearsal), or none, names none.
fn loop_account(io: &Io, home: &Path) -> Option<&'static str> {
    let app = crate::loop_install::installed_app(io)?;
    let built = plist_string(&app.join("Contents/Info.plist"), LOOP_BUNDLE_SERVER)?;
    let built = impeccable_account::config::normalize_origin(&built)?;
    let built = ACCOUNTS.iter().copied().find(|a| *a == built)?;
    Some(match plist_string(&home.join(LOOP_PREFERENCES), LOOP_PICK).as_deref() {
        Some("staging") => ACCOUNTS[1],
        Some("production") => ACCOUNTS[0],
        _ => built,
    })
}

/// One string value of a property list, read through plutil as JSON (Loop's preference keys
/// hold dots, which plutil's own key paths can't name).
fn plist_string(path: &Path, key: &str) -> Option<String> {
    let out = Command::new("/usr/bin/plutil")
        .args(["-convert", "json", "-o", "-"])
        .arg(path)
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .ok()
        .filter(|o| o.status.success())?;
    serde_json::from_slice::<Value>(&out.stdout).ok()?.get(key)?.as_str().map(str::to_owned)
}

/// Sets this command's target. On a refused account the target still answers (judged against
/// production, as status and disconnect read), and the refusal is returned.
fn init_target(io: &Io) -> Result<()> {
    let account = account_for(io);
    let command = mcp_command(io)?;
    let home = (!cfg!(unix))
        .then(|| impeccable_account::config::impeccable_home(&io.env).map(|h| h.display().to_string()))
        .flatten();
    TARGET.set(Some(Target { account: *account.as_ref().unwrap_or(&ACCOUNTS[0]), command, home }));
    account.map(|_| ())
}

/// The command every agent's entry runs. On macOS and Linux, the launcher in the engine's own
/// folder (`<IMPECCABLE_HOME>/bin/mcp`), which outlives updates and the bare PATH an agent app
/// starts with. On Windows, the engine itself, from the version cache when it's there.
fn mcp_command(io: &Io) -> Result<String> {
    let home = impeccable_account::config::impeccable_home(&io.env).ok_or("HOME is not set to an absolute path.")?;
    if cfg!(unix) {
        return Ok(home.join("bin").join("mcp").display().to_string());
    }
    let cached = home.join("bin").join(env!("CARGO_PKG_VERSION")).join("impeccable.exe");
    if cached.is_file() {
        return Ok(cached.display().to_string());
    }
    std::env::current_exe().map(|p| p.display().to_string()).map_err(|e| e.to_string())
}

/// Writes the launcher (macOS and Linux): the newest verified engine under the version cache,
/// unless the engine that ran connect is at least as new, in which case that one. So it never
/// runs an engine older than the one that connected. The connecting engine is first copied into
/// the engine's own folder (`bin/mcp-engine`), so agents keep working when wherever it ran from
/// goes away (an npx cache cleared, a cargo build rebuilt).
pub(crate) fn write_launcher(io: &Io) -> Result<()> {
    if !cfg!(unix) {
        return Ok(());
    }
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let bytes = fs::read(&exe).map_err(|e| e.to_string())?;
    write_launcher_with_bytes(io, &bytes, env!("CARGO_PKG_VERSION"), false)
}

/// Write `<IMPECCABLE_HOME>/bin/mcp-engine` and `bin/mcp` from in-memory bytes.
/// Uses `create_new` + `O_NOFOLLOW` atomic writes. When `monotonic` is true,
/// refuses to overwrite an existing `mcp-engine` or `mcp` launcher unless it
/// strictly identifies as older than `version` (preserving existing copies when
/// a probe fails or times out, and returning an error when refresh could not
/// complete safely).
pub(crate) fn write_launcher_with_bytes(
    io: &Io,
    bytes: &[u8],
    version: &str,
    monotonic: bool,
) -> Result<()> {
    if !cfg!(unix) {
        return Ok(());
    }
    let home = impeccable_account::config::impeccable_home(&io.env)
        .ok_or("HOME is not set to an absolute path.")?;
    let dir = home.join("bin");
    if crate::engine_cleanup::has_symlink_ancestor(&home, &dir) {
        return Err("refusing to write launcher through symlink".into());
    }
    fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let current_ver = crate::engine_cleanup::parse_plain_semver(version);
    let kept = dir.join("mcp-engine");
    if monotonic && fs::symlink_metadata(&kept).is_ok() {
        let same_bytes = fs::read(&kept).is_ok_and(|b| b == bytes);
        if !same_bytes {
            let Some(cur) = current_ver.as_ref() else {
                return Err("invalid current version".into());
            };
            match crate::engine_cleanup::probe_engine_version(&kept) {
                Some(existing) if existing >= *cur => {}
                Some(_) => {
                    keep_engine_bytes(&dir, bytes)?;
                }
                None => {
                    return Err("could not probe existing mcp-engine version; preserving it".into());
                }
            }
        }
    } else if !monotonic {
        keep_engine_bytes(&dir, bytes)?;
    }
    let path = dir.join("mcp");
    let script = launcher_script(&home, &kept, version);
    if monotonic && fs::symlink_metadata(&path).is_ok() {
        if fs::read_to_string(&path).is_ok_and(|s| s == script) {
            return Ok(());
        }
        let Some(cur) = current_ver.as_ref() else {
            return Err("invalid current version".into());
        };
        match read_launcher_connected_version(&path) {
            Some(existing) if existing >= *cur => return Ok(()),
            Some(_) => {}
            None => {
                return Err("could not read existing mcp launcher version; preserving it".into());
            }
        }
    } else if fs::read_to_string(&path).is_ok_and(|s| s == script) {
        return Ok(());
    }
    crate::engine_cleanup::write_atomic(&path, script.as_bytes(), 0o755)
}

fn read_launcher_connected_version(path: &Path) -> Option<semver::Version> {
    let text = fs::read_to_string(path).ok()?;
    for line in text.lines() {
        if let Some(rest) = line.strip_prefix("connected_version='") {
            if let Some(ver) = rest.strip_suffix('\'') {
                return crate::engine_cleanup::parse_plain_semver(ver);
            }
        }
    }
    None
}

/// Copy in-memory engine bytes to `<dir>/mcp-engine` atomically (`create_new` + `O_NOFOLLOW`)
/// unless already identical.
fn keep_engine_bytes(dir: &Path, bytes: &[u8]) -> Result<PathBuf> {
    let kept = dir.join("mcp-engine");
    if fs::symlink_metadata(&kept).is_ok_and(|m| m.file_type().is_symlink()) {
        return Err("refusing to overwrite symlinked mcp-engine".into());
    }
    if fs::read(&kept).is_ok_and(|b| b == bytes) {
        return Ok(kept);
    }
    crate::engine_cleanup::write_atomic(&kept, bytes, 0o755)?;
    Ok(kept)
}

fn launcher_script(home: &Path, exe: &Path, version: &str) -> String {
    let q = |p: &Path| p.display().to_string().replace('\'', r"'\''");
    let (home, exe) = (q(home), q(exe));
    format!(
        r#"#!/bin/sh
# Impeccable: the local MCP server for your coding agents. Written by impeccable loop connect.
# Runs the newest verified engine in this home's version cache, or the engine that connected
# when that one is at least as new. An IMPECCABLE_HOME the caller sets is kept; the engine
# still comes from this home.
home='{home}'
connected='{exe}'
connected_version='{version}'
best=''
best_version=''
for v in $(ls -1 "$home/bin" 2>/dev/null | grep -E '^[0-9]+\.[0-9]+\.[0-9]+$' | sort -t. -k1,1n -k2,2n -k3,3n); do
  f="$home/bin/$v/impeccable"
  s="$f.verified"
  [ -f "$f" ] && [ -x "$f" ] && [ -f "$s" ] || continue
  [ "$f" -nt "$s" ] && continue
  want=$(awk '{{print $2; exit}}' "$s")
  size=$(wc -c < "$f" | tr -d ' ')
  [ -n "$want" ] && [ "$size" = "$want" ] && best="$f" && best_version="$v"
done
if [ -x "$connected" ]; then
  newest=$(printf '%s
%s
' "$best_version" "$connected_version" | grep . | sort -t. -k1,1n -k2,2n -k3,3n | tail -1)
  [ "$newest" = "$connected_version" ] && best="$connected"
fi
if [ -z "$best" ]; then
  echo "Impeccable: no engine to run. Run npx impeccable loop connect again." >&2
  exit 1
fi
IMPECCABLE_HOME="${{IMPECCABLE_HOME:-$home}}"
export IMPECCABLE_HOME
exec "$best" "$@"
"#
    )
}
const MCP_NAME: &str = "impeccable";
/// The agents-engine owner id for everything this writes.
const OWNER: &str = "impeccable-loop";

/// Plain semver of the running CLI release (e.g. `"4.13.7"`), matching `impeccable --version`:
/// prefers `IMPECCABLE_CLI_VERSION` exported by the npm shim (`cli/bin/cli.js`), then the
/// installed skill's `SKILL.md` frontmatter version, else `None` on a bare engine binary
/// invoked outside both (never the engine crate version `0.1.x`).
pub(crate) fn cli_version(io: &Io) -> Option<String> {
    if let Some(v) = io.env("IMPECCABLE_CLI_VERSION").map(str::trim).filter(|v| !v.is_empty()) {
        return Some(v.to_string());
    }
    let cwd = io.cwd.to_string_lossy().into_owned();
    impeccable_context::context_cli::installed_skill_version(&io.env, &cwd)
}
const APP: &str = "Applications/Impeccable Loop.app";
const HELPER: &str = "Contents/MacOS/loop-hook";
/// Where Loop's helper keeps its state (the old name stays until Loop migrates it).
const SUPPORT_PARENT: &str = "Library/Application Support";
const SUPPORT: [&str; 2] = ["Impeccable Reviews", "Loop"];
/// This command's own note, per connected agent and config folder, of where its MCP
/// server lives, so disconnect can print the exact command to remove it.
const TARGETS: &str = "connect.json";
/// How long one connect or disconnect waits for another to finish.
const LOCK_WAIT: Duration = Duration::from_secs(10);
/// How long an agent's `mcp add` or `mcp remove` may take.
const ADD_WAIT: Duration = Duration::from_secs(60);

type Result<T> = std::result::Result<T, String>;

/// The first Loop whose helper holds a Codex turn open for an answer (REN-2057).
const STOP_HOLD: semver::Version = semver::Version::new(0, 1, 4);

// Loop 0.2.0 is the first release with the Cursor, Copilot and opencode wake helpers (REN-2057).
const CLI_WAKE: semver::Version = semver::Version::new(0, 2, 0);

// The first Loop whose helper waits for Antigravity in the background and answers its `permit` hook (REN-3139):
// 0.2.6, the first release containing pristine #10621 (loop-mac). No presence hook yet: Loop's helper maps
// Antigravity's events to SessionStart, PreToolUse, PostToolUse and Stop only.
// The Loop Cursor's lifecycle walk passes on (loop-mac, REN-2916): its helper answers a held `stop` with Cursor's
// `followup_message`. Older Loops get "Update Loop to use it with Cursor".
const CURSOR_WAKE: semver::Version = semver::Version::new(0, 2, 6);

const ANTIGRAVITY_WAKE: semver::Version = semver::Version::new(0, 2, 6);

/// The first Loop whose helper handles `antigravity nudge` on `PreInvocation` to deliver queued wakes mid-turn.
const ANTIGRAVITY_NUDGE: semver::Version = semver::Version::new(0, 2, 9);

/// A Loop bundle's version as three numbers. Station builds are `26.MMDD.HHMM`, whose `HHMM`
/// can start with a zero (`26.1126.0905`), which semver refuses: read leniently, so those
/// builds keep every gate their version earns.
pub(crate) fn loop_version(text: &str) -> Option<semver::Version> {
    let mut parts = text.trim().split('.').map(|p| p.parse::<u64>().ok());
    let (major, minor, patch) = (parts.next()??, parts.next()??, parts.next()??);
    parts.next().is_none().then(|| semver::Version::new(major, minor, patch))
}

/// Where an Antigravity installed as an app only keeps the program Loop wakes ended
/// conversations through, when `agy` isn't on PATH (relative to `/` and to the home folder).
const ANTIGRAVITY_APP_SERVER: &str = "Applications/Antigravity.app/Contents/Resources/bin/language_server";
/// Where Grok Build (formerly Cursor) installed as an app only lives (relative to `/` and to the
/// home folder), when `cursor-agent` isn't on PATH.
const CURSOR_APP_BUNDLES: &[&str] = &["Applications/Cursor.app", "Applications/Grok Build.app"];

/// The first Loop whose helper reads the person's prompts for Pair (REN-2485): it stamps when the person last
/// prompted a session, and tells a session the person is pairing with that it may ask in chat. An older helper
/// exits 0 on the unknown verb, so a wrong gate costs a no-op hook, never a failed prompt. 0.2.2 shipped before the
/// verb did (REN-2611).
const PRESENCE: semver::Version = semver::Version::new(0, 2, 3);

/// All harness-specific policy lives here; orchestration below uses these descriptions.
struct AgentDescription {
    harness: &'static str,
    label: &'static str,
    binary: &'static str,
    bin_env: &'static str,
    root: &'static str,
    root_env: Option<&'static str>,
    root_env_suffix: Option<&'static str>,
    mcp_file: &'static str,
    mcp_in_home: bool,
    mcp_manual_file: Option<&'static str>,
    mcp_format: McpFormat,
    registration: Registration,
    rule: &'static str,
    rule_override: Option<&'static str>,
    rule_existing_only: bool,
    post_add: &'static [&'static str],
    follow_up: Option<&'static str>,
    record: RecordLayout,
    approve_tools: bool,
    wake_gate: Option<semver::Version>,
    hooks: &'static [HookDescription],
    plugin: Option<&'static str>,
}

#[derive(Clone, Copy)]
enum McpFormat { Json { section: &'static str, jsonc: bool }, Toml }
#[derive(Clone, Copy)]
enum Registration {
    // CLI-added servers stay on disconnect, with a manual removal command.
    Cli { remove: &'static [&'static str] },
    // The engine both writes and undoes these server entries.
    Journal,
}
#[derive(Clone, Copy, PartialEq)]
enum RecordLayout { Accounts, ConfigDir, Global }

struct HookDescription {
    event: &'static str,
    matcher: Option<&'static str>,
    kind: &'static str,
    timeout: u64,
    background: bool,
    since: Option<semver::Version>,
}

const fn hook(event: &'static str, matcher: Option<&'static str>, kind: &'static str, timeout: u64, background: bool, since: Option<semver::Version>) -> HookDescription {
    HookDescription { event, matcher, kind, timeout, background, since }
}

const AGENTS: &[AgentDescription] = &[
    AgentDescription {
        harness: "claude", label: "Claude Code", binary: "claude", bin_env: "IMPECCABLE_CLAUDE_BIN",
        root: ".claude", root_env: Some("CLAUDE_CONFIG_DIR"), root_env_suffix: None, mcp_file: ".claude.json", mcp_in_home: true, mcp_manual_file: None,
        mcp_format: McpFormat::Json { section: "mcpServers", jsonc: false },
        registration: Registration::Cli { remove: &["mcp", "remove", "--scope", "user", "{name}"] },
        rule: "CLAUDE.md", rule_override: None, rule_existing_only: false, post_add: &[], follow_up: None,
        record: RecordLayout::Accounts, approve_tools: false, wake_gate: None,
        plugin: None, hooks: &[
            hook("SessionStart", None, "lifecycle", 86400, true, None),
            hook("Stop", None, "lifecycle", 86400, true, None),
            hook("StopFailure", None, "lifecycle", 86400, true, None),
            hook("PostToolUse", None, "register", 10, false, None),
            hook("PreToolUse", Some("AskUserQuestion"), "adoption", 2, false, None),
            hook("SessionStart", None, "context", 5, false, Some(semver::Version::new(0, 1, 1))),
            hook("UserPromptSubmit", None, "presence", 5, false, Some(PRESENCE)),
        ],
    },
    AgentDescription {
        harness: "codex", label: "Codex", binary: "codex", bin_env: "IMPECCABLE_CODEX_BIN",
        root: ".codex", root_env: Some("CODEX_HOME"), root_env_suffix: None, mcp_file: "config.toml", mcp_in_home: false, mcp_manual_file: None,
        mcp_format: McpFormat::Toml,
        registration: Registration::Cli { remove: &["mcp", "remove", "{name}"] },
        rule: "AGENTS.md", rule_override: Some("AGENTS.override.md"), rule_existing_only: false, post_add: &[], follow_up: None,
        record: RecordLayout::ConfigDir, approve_tools: true, wake_gate: None,
        plugin: None, hooks: &[
            hook("SessionStart", None, "lifecycle", 10, false, None),
            hook("PostToolUse", None, "register", 10, false, None),
            hook("SessionStart", None, "context", 5, false, Some(semver::Version::new(0, 1, 1))),
            hook("Stop", None, "lifecycle", 3600, false, Some(STOP_HOLD)),
            hook("UserPromptSubmit", None, "presence", 5, false, Some(PRESENCE)),
        ],
    },
    AgentDescription {
        harness: "cursor", label: "Grok Build", binary: "cursor-agent", bin_env: "IMPECCABLE_CURSOR_BIN",
        root: ".cursor", root_env: None, root_env_suffix: None, mcp_file: "mcp.json", mcp_in_home: false, mcp_manual_file: None,
        mcp_format: McpFormat::Json { section: "mcpServers", jsonc: true }, registration: Registration::Journal,
        rule: "rules/impeccable.mdc", rule_override: None, rule_existing_only: false, post_add: &["mcp", "enable", "impeccable"], follow_up: None,
        record: RecordLayout::Global, approve_tools: true, wake_gate: Some(CURSOR_WAKE),
        plugin: None, hooks: &[
            hook("sessionStart", None, "lifecycle", 10, false, Some(CURSOR_WAKE)),
            hook("afterMCPExecution", None, "register", 10, false, Some(CURSOR_WAKE)),
            hook("stop", None, "lifecycle", 3600, false, Some(CURSOR_WAKE)),
            // Gated on the wake too: on a Loop that can't wake Cursor, Loop writes nothing there (full or nothing).
            hook("beforeSubmitPrompt", None, "presence", 5, false, Some(CURSOR_WAKE)),
        ],
    },
    AgentDescription {
        harness: "copilot", label: "GitHub Copilot CLI", binary: "copilot", bin_env: "IMPECCABLE_COPILOT_BIN",
        root: ".copilot", root_env: Some("COPILOT_HOME"), root_env_suffix: None, mcp_file: "mcp-config.json", mcp_in_home: false, mcp_manual_file: None,
        mcp_format: McpFormat::Json { section: "mcpServers", jsonc: false }, registration: Registration::Journal,
        rule: "copilot-instructions.md", rule_override: None, rule_existing_only: false, post_add: &[],
        follow_up: Some("In each repo, answer \"Yes, and don't ask again\" for Impeccable's tools once; then Copilot wakes by itself."),
        record: RecordLayout::Global, approve_tools: false, wake_gate: Some(CLI_WAKE),
        plugin: None, hooks: &[
            hook("sessionStart", None, "lifecycle", 10, false, Some(CLI_WAKE)),
            hook("postToolUse", None, "register", 10, false, Some(CLI_WAKE)),
            hook("agentStop", None, "lifecycle", 3600, false, Some(CLI_WAKE)),
        ],
    },
    AgentDescription {
        harness: "opencode", label: "opencode", binary: "opencode", bin_env: "IMPECCABLE_OPENCODE_BIN",
        root: ".config/opencode", root_env: Some("XDG_CONFIG_HOME"), root_env_suffix: Some("opencode"),
        mcp_file: "opencode.json", mcp_in_home: false, mcp_manual_file: Some("opencode.jsonc"),
        mcp_format: McpFormat::Json { section: "mcp", jsonc: true },
        registration: Registration::Journal,
        rule: "AGENTS.md", rule_override: None, rule_existing_only: false, post_add: &[], follow_up: None,
        record: RecordLayout::Global, approve_tools: false, wake_gate: Some(CLI_WAKE),
        hooks: &[], plugin: Some(include_str!("../assets/opencode-loop-plugin.ts")),
    },
    AgentDescription {
        harness: "antigravity", label: "Antigravity", binary: "agy", bin_env: "IMPECCABLE_ANTIGRAVITY_BIN",
        root: ".gemini", root_env: None, root_env_suffix: None,
        mcp_file: "config/mcp_config.json", mcp_in_home: false, mcp_manual_file: None,
        mcp_format: McpFormat::Json { section: "mcpServers", jsonc: true },
        registration: Registration::Journal,
        rule: "GEMINI.md", rule_override: None, rule_existing_only: false, post_add: &[], follow_up: None,
        record: RecordLayout::Global, approve_tools: true, wake_gate: Some(ANTIGRAVITY_WAKE),
        plugin: None, hooks: &[
            hook("SessionStart", None, "lifecycle", 10, false, Some(ANTIGRAVITY_WAKE)),
            hook("SessionStart", None, "context", 5, false, Some(ANTIGRAVITY_WAKE)),
            // Checks for queued Loop wakes before each model turn so busy sessions don't wait for Stop.
            hook("PreInvocation", None, "nudge", 5, false, Some(ANTIGRAVITY_NUDGE)),
            // Loop's helper answers agy's own permission prompt for its shell tool, so an answer can wake the
            // session from the background instead of a Stop that holds the TUI (REN-3139).
            hook("PreToolUse", Some("run_command"), "permit", 10, false, Some(ANTIGRAVITY_WAKE)),
            hook("PostToolUse", Some("call_mcp_tool|mcp_.*"), "register", 10, false, Some(ANTIGRAVITY_WAKE)),
            // Never holds now: the wait runs in the background (REN-3139).
            hook("Stop", None, "lifecycle", 30, false, Some(ANTIGRAVITY_WAKE)),
        ],
    },
];

/// What Loop connects in one harness, for `impeccable harnesses --catalog` (REN-3043): read off `AGENTS`, so the
/// catalog can't drift from what `loop connect` does.
pub(crate) struct LoopHarness {
    pub harness: &'static str,
    pub label: &'static str,
    pub rule_file: &'static str,
    /// `cli` when the harness's own `mcp add` registers the server, `config` when the engine writes its config.
    pub mcp: &'static str,
    /// `hooks` or `plugin`, or None when nothing wakes a waiting session.
    pub wakes_via: Option<&'static str>,
    /// The first Loop whose helper wakes this harness, when that is not every Loop.
    pub wakes_since: Option<String>,
    pub question_hook: bool,
    pub context: bool,
    pub presence: bool,
    pub approves_tools: bool,
    /// Whether Loop is offered there at all (`NOT_OFFERED`): connect writes nothing for a harness it isn't.
    pub offered: bool,
}

pub(crate) fn loop_harnesses() -> Vec<LoopHarness> {
    AGENTS
        .iter()
        .map(|d| {
            let has = |kind: &str| d.hooks.iter().any(|h| h.kind == kind);
            LoopHarness {
                harness: d.harness,
                label: d.label,
                rule_file: d.rule,
                mcp: match d.registration {
                    Registration::Cli { .. } => "cli",
                    Registration::Journal => "config",
                },
                wakes_via: if has("lifecycle") {
                    Some("hooks")
                } else if d.plugin.is_some() {
                    Some("plugin")
                } else {
                    None
                },
                // The hook that waits for the answer is the Stop one (`Stop`, `stop`, `agentStop`); a session
                // wakes only from the Loop that gets it, and from the agent's own wake gate.
                wakes_since: wakes_since(d).map(|v| v.to_string()),
                question_hook: has("adoption"),
                context: has("context"),
                presence: has("presence"),
                approves_tools: d.approve_tools,
                offered: offered(d.harness),
            }
        })
        .collect()
}

/// The harnesses Loop works in end to end with non-blocking wake (post, wait and wake). Loop is offered
/// nowhere else: connect writes none of its hooks, line or record there and says why, refresh takes out what an
/// earlier connect wrote (`drop_unoffered`), status names it unsupported, login's offer leaves it out, and the
/// MCP proxy hides Loop's tools from it unless `IMPECCABLE_LOOP_WAKE=1` is set. Their descriptions stay, for when
/// one passes its lifecycle walk:
/// - GitHub Copilot CLI: no non-blocking lifecycle walk has passed.
///
/// Antigravity wakes non-blocking through a background wait and its own `permit` hook.
/// Grok Build (Cursor) wakes via its `stop` hook and background shell completion.
/// opencode wakes non-blocking via `plugin/impeccable-loop.ts` (`client.session.promptAsync` on `session.idle`).
const FULL_LIFECYCLE: &[&str] = &["claude", "codex", "antigravity", "cursor", "opencode"];

/// Whether Loop is offered for `harness` (see `FULL_LIFECYCLE`).
pub(crate) fn offered(harness: &str) -> bool {
    FULL_LIFECYCLE.contains(&harness) || kept_for_tests(harness)
}

/// Tests of the connection kept for later (hooks, records, disconnect) and of the cleanup of an earlier connect name
/// the harnesses to treat as offered in `IMPECCABLE_TEST_LOOP_AS_BEFORE`, honoured only beside the test guard
/// `IMPECCABLE_TEST_REAL_HOME`, which no real run sets.
fn kept_for_tests(harness: &str) -> bool {
    std::env::var_os("IMPECCABLE_TEST_REAL_HOME").is_some()
        && std::env::var("IMPECCABLE_TEST_LOOP_AS_BEFORE").is_ok_and(|v| v.split(',').any(|h| h.trim() == harness))
}

/// Takes Loop back out of every harness it isn't offered for (`FULL_LIFECYCLE`), as an earlier connect left it: the
/// Loop line in its rule files, Loop's hooks and wake plugin, and Loop's record for that folder. Its `impeccable` MCP
/// server stays (Impeccable's other tools; the proxy hides Loop's from it), and so does everything else in the file.
/// Quiet and best effort: `switches-refresh` runs it before anything else, signed in or not, under connect's lock, so
/// existing installs come clean on the next refresh. Returns one line per harness it changed.
pub(crate) fn drop_unoffered(io: &Io) -> Vec<String> {
    let Some(home) = io.home() else { return Vec::new() };
    let support = support_path(io, &home);
    let Ok(found) = installed_specs(OWNER) else { return Vec::new() };
    let mut said = Vec::new();
    for spec in found.committed.iter().filter(|s| !offered(&s.harness)) {
        let Some(d) = description(&spec.harness) else { continue };
        let mut changed = false;
        for file in d.rule_files(&spec.root) {
            // Only the Loop line goes: the rest of the block keeps its bytes.
            changed |= agent_block::drop_switches(&file, &["loop"]).unwrap_or(false);
        }
        if !spec.hooks.is_empty() || spec.wake_plugin.is_some() {
            let rest = Spec { hooks: vec![], wake_plugin: None, ..spec.clone() };
            let verb = if rest.mcp_entries.is_empty() && rest.mcp_servers.is_empty() && rest.mcp_approvals.is_empty() && rest.instruction.is_none() { "undo" } else { "apply" };
            changed |= run_spec(verb, if verb == "undo" { spec } else { &rest }).is_ok();
        }
        if read_record(&support, &spec.harness).is_some_and(|r| r["enabled"] == true) {
            changed |= forget_account(&support, &spec.harness, &spec.root).is_ok();
        }
        if changed {
            said.push(format!("{}: {}", d.label, not_offered(&spec.harness)));
        }
    }
    said
}

/// The first Loop that wakes `d`'s sessions: its own gate, and the gate of the Stop hook that holds for the answer.
fn wakes_since(d: &AgentDescription) -> Option<semver::Version> {
    d.hooks
        .iter()
        .filter(|h| h.kind == "lifecycle" && h.event.to_ascii_lowercase().ends_with("stop"))
        .filter_map(|h| h.since.clone())
        .chain(d.wake_gate.clone())
        .max()
}

/// The step for an installed Loop too old to wake `d`'s sessions, if it is (an unknown version is never nagged).
fn update_step(
    d: &AgentDescription,
    loop_version: Option<&semver::Version>,
    env: &std::collections::HashMap<String, String>,
) -> Option<String> {
    let need = wakes_since(d)?;
    let cmd = impeccable_account::cli_command(env, "loop update");
    loop_version.filter(|v| **v < need).map(|_| format!("Update Loop to use it with {}: {cmd}", d.label))
}

/// The refusal for a harness Loop isn't offered for.
fn not_offered(harness: &str) -> String {
    format!("Loop doesn't support {} yet.", label(harness))
}

/// The agents Loop is offered for, by harness id, as the `--agent` usage names them.
fn offered_harnesses() -> String {
    AGENTS.iter().filter(|d| offered(d.harness)).map(|d| d.harness).collect::<Vec<_>>().join(", ")
}

fn description(harness: &str) -> Option<&'static AgentDescription> {
    AGENTS.iter().find(|a| a.harness == harness)
}

impl AgentDescription {
    fn hooks_required(&self, version: Option<&semver::Version>) -> bool {
        self.wake_gate.as_ref().is_none_or(|gate| version.is_some_and(|v| v >= gate))
    }

    fn rule_file(&self, root: &Path) -> PathBuf {
        self.rule_override.map(|name| root.join(name)).filter(|p| p.exists())
            .unwrap_or_else(|| root.join(self.rule))
    }

    fn writes_rule(&self, root: &Path) -> bool {
        !self.rule_existing_only || self.rule_file(root).is_file()
    }

    fn rule_files(&self, root: &Path) -> Vec<PathBuf> {
        self.rule_override.into_iter().chain(std::iter::once(self.rule)).map(|name| root.join(name)).collect()
    }

    /// The local server's entry, in the shape this agent's own CLI writes it (Codex's TOML
    /// table as the same keys). The account service is always pinned, production included, so
    /// a variable in the agent's own environment never moves it.
    fn mcp_entry(&self) -> Value {
        let Target { account, command, home } = target();
        let mut env = json!({ ACCOUNT_VAR: account });
        if let Some(home) = home { env["IMPECCABLE_HOME"] = json!(home); }
        match self.harness {
            "claude" => json!({"type": "stdio", "command": command, "args": ["mcp"], "env": env}),
            "copilot" => json!({"type": "local", "command": command, "args": ["mcp"], "env": env, "tools": ["*"]}),
            "opencode" => json!({"type": "local", "command": [command, "mcp"], "environment": env, "enabled": true}),
            "antigravity" => json!({"command": command, "args": ["mcp"], "env": env, "disabled": false}),
            _ => json!({"command": command, "args": ["mcp"], "env": env}),
        }
    }

    /// The agent CLI's arguments that add `entry` (the local server, or an earlier entry being
    /// put back) as its global `impeccable` server.
    fn add_arguments(&self, entry: &Value) -> Vec<String> {
        if self.harness == "claude" {
            return ["mcp", "add-json", "--scope", "user", MCP_NAME].into_iter().map(String::from).chain([entry.to_string()]).collect();
        }
        let mut args: Vec<String> = ["mcp", "add", MCP_NAME].into_iter().map(String::from).collect();
        if let Some(url) = entry["url"].as_str() {
            args.extend(["--url".into(), url.into()]);
            return args;
        }
        for (k, v) in entry["env"].as_object().into_iter().flatten() {
            args.extend(["--env".into(), format!("{k}={}", v.as_str().unwrap_or_default())]);
        }
        args.push("--".into());
        args.extend(entry["command"].as_str().map(String::from));
        args.extend(entry["args"].as_array().into_iter().flatten().filter_map(Value::as_str).map(String::from));
        args
    }

    fn arguments(&self, args: &[&str]) -> Vec<String> {
        args.iter().map(|arg| if *arg == "{name}" { MCP_NAME.into() } else { (*arg).into() }).collect()
    }
}

pub(crate) fn label(harness: &str) -> &'static str {
    description(harness).map_or("Agent", |a| a.label)
}

/// One agent on this Mac, as connect sees it.
struct Agent {
    description: &'static AgentDescription,
    harness: &'static str,
    /// The agent's CLI, validated (absolute, an executable regular file). `None` when the agent
    /// is installed as an app or config folder without a CLI (such as app-only Cursor).
    executable: Option<PathBuf>,
    /// The root selected by the agent description and its optional environment override.
    root: PathBuf,
    /// The file that holds the agent's global (user-scope) MCP servers.
    mcp_file: PathBuf,
    /// The variable that selects that file, set explicitly for every call (Claude's
    /// default account has none, and its CLI then runs with the variable removed).
    env: Option<(&'static str, PathBuf)>,
}

/// `loop connect`.
pub(crate) fn connect(io: &Io) -> Result<String> {
    connect_only(io, None)
}

/// `loop connect [--agent claude|codex|antigravity]`: the full text report, sign-in and follow-up
/// steps included, for every agent or just the one named.
pub(crate) fn connect_only(io: &Io, only: Option<&str>) -> Result<String> {
    match connect_agents(io, only) {
        Err(e) => Err(e),
        Ok((out, connected, failed, _)) => connect_report(out, only, connected, failed),
    }
}

/// [`connect_only`], plus the agents this run connected: when one agent fails, the
/// others are still connected and the result is an error naming the failure.
/// When agents connected, also handles Loop's single sign-in handoff: if not
/// signed in yet and Loop is running interactively, signs in with `loop=1` and
/// hands off at once; if already signed in, skips the handoff (existing grants
/// have no `loop=1` opt-in) and tells the person Loop will ask in the browser.
pub(crate) fn connect_text(io: &mut Io, only: Option<&str>) -> (Result<String>, Vec<String>) {
    match connect_agents(io, only) {
        Err(e) => (Err(e), Vec::new()),
        Ok((mut out, connected, failed, rows)) => {
            if connected > 0 {
                if let Ok(home) = home(io) {
                    let account_url = target().account;
                    if impeccable_account::sign_in_offered_for(&target_env(io), &io.cwd) {
                        if signed_in(io) {
                            out.push_str("Loop will ask you to sign in once in the browser.\n");
                        } else if (io.stdin_is_tty || io.env_truthy("IMPECCABLE_NO_BROWSER"))
                            && crate::loop_signin::socket_ready(&home, account_url)
                        {
                            let before = io.env.insert(ACCOUNT_VAR.into(), account_url.into());
                            let login = impeccable_account::login_for_loop(io);
                            match before {
                                Some(v) => { io.env.insert(ACCOUNT_VAR.into(), v); }
                                None => { io.env.remove(ACCOUNT_VAR); }
                            }
                            match login {
                                impeccable_account::LoginOutcome::SignedIn(_) => {
                                    // Drop stale per-agent "Sign in: run impeccable login." hints now that connect just signed in.
                                    out = out
                                        .lines()
                                        .filter(|l| !l.trim_start().starts_with("Sign in: "))
                                        .map(|l| format!("{l}\n"))
                                        .collect();
                                    if let Some(line) = crate::loop_signin::message(
                                        &crate::loop_signin::handoff(io, &home, account_url),
                                    ) {
                                        out.push_str(&line);
                                    }
                                }
                                impeccable_account::LoginOutcome::Already
                                | impeccable_account::LoginOutcome::Failed => {
                                    out.push_str("Loop will ask you to sign in once in the browser.\n");
                                }
                            }
                        }
                    }
                }
            }
            let agents = rows
                .iter()
                .filter(|r| r["result"] == "connected")
                .filter_map(|r| r["agent"].as_str().map(str::to_owned))
                .collect();
            (connect_report(out, only, connected, failed), agents)
        }
    }
}

fn connect_report(out: String, only: Option<&str>, connected: usize, failed: usize) -> Result<String> {
    if connected == 0 && failed == 0 {
        if let Some(harness) = only {
            return Err(format!("{}: not found.", label(harness)));
        }
        return Err(format!(
            "{out}No coding agent found to connect ({}).",
            AGENTS.iter().filter(|d| offered(d.harness)).map(|d| d.label).collect::<Vec<_>>().join(", ")
        ));
    }
    if failed > 0 {
        return Err(out.trim_end().to_string());
    }
    Ok(out)
}

/// `loop connect [--agent claude|codex|antigravity] --json`, for Loop's own Settings and first-run
/// panel: never asks anything, and always answers one JSON object on stdout. The bool
/// is whether every agent asked for connected.
pub(crate) fn connect_json(io: &Io, only: Option<&str>) -> (Value, bool) {
    match connect_agents(io, only) {
        Ok((_, connected, failed, agents)) => (
            json!({ "ok": failed == 0 && connected > 0, "agents": agents }),
            failed == 0 && connected > 0,
        ),
        Err(e) => (json!({ "ok": false, "error": e, "agents": [] }), false),
    }
}

/// Connects each agent (or just `only`), returning the text report, how many connected
/// and failed, and one JSON row per agent. Errors are the reasons nothing was tried.
fn connect_agents(io: &Io, only: Option<&str>) -> Result<(String, usize, usize, Vec<Value>)> {
    if let Some(h) = only {
        if description(h).is_none() {
            return Err(format!("Unknown agent: {h}. Use {}.", offered_harnesses()));
        }
        if !offered(h) {
            return Err(not_offered(h));
        }
    }
    init_target(io)?;
    let home = home(io)?;
    let helper = loop_helper(io, &home);
    if !helper.is_file() {
        return Err(missing_loop(&helper, &io.env));
    }
    let sign_in = sign_in(io);
    // Checked before any agent's configuration changes.
    let support = support_dir(io, &home)?;
    let _lock = lock(&support)?;
    // Taken second, as --mcp-only takes it alone, so the two never add at once.
    let _mcp_lock = mcp_lock(io)?;
    write_launcher(io)?;
    let mut out = String::new();
    let mut rows = Vec::new();
    let (mut connected, mut failed, mut need_update) = (0, 0, 0);
    let installed_loop = bundle_version(&helper).as_deref().and_then(loop_version);
    for d in AGENTS {
        let (harness, label) = (d.harness, d.label);
        if only.is_some_and(|h| h != harness) {
            continue;
        }
        if !offered(harness) {
            if agent(io, &home, harness).is_some() {
                out.push_str(&format!("{label}: {}\n", not_offered(harness)));
                rows.push(json!({ "agent": harness, "label": label, "result": "unsupported" }));
            }
            continue;
        }
        let Some(agent) = agent(io, &home, harness) else {
            out.push_str(&format!("{label}: not found, skipped.\n"));
            rows.push(json!({ "agent": harness, "label": label, "result": "not_found" }));
            continue;
        };
        // A Loop too old to wake this agent connects nothing there: its agent would post cards whose answers never
        // reach it (Paul, 4 Dec, "Pull Loop from them until they can be woken"; impeccable-lead on #1952).
        if let Some(step) = update_step(d, installed_loop.as_ref(), &io.env) {
            // Said, not a failure, as for an agent Loop isn't offered for; alone (`--agent`) it is the answer.
            if only.is_some() {
                return Err(format!("{label}: not connected. {step}"));
            }
            need_update += 1;
            out.push_str(&format!("{label}: not connected. {step}\n"));
            rows.push(json!({ "agent": harness, "label": label, "result": "update", "update": step }));
            continue;
        }
        let file = rule_file(harness, &agent.root);
        let noted = harness != "claude" && d.writes_rule(&agent.root) && note_missing_rule_file(&support, &file);
        let result = connect_one(io, &agent, &helper, &support);
        if noted && result.is_err() && fs::symlink_metadata(&file).is_err() {
            forget_missing_rule_file(&support, &file);
        }
        match result {
            Ok(manual) => {
                let mut upgraded = Vec::new();
                let mut upgrade_failures = Vec::new();
                let mut mcp_added_in = Vec::new();
                let mut mcp_failures = Vec::new();
                if harness == "claude" {
                    let committed = installed_specs(OWNER).map(|f| f.committed).unwrap_or_default();
                    for extra_root in other_claude_hook_folders(io, &home, &agent, &helper, &support) {
                        let extra_canon = fs::canonicalize(&extra_root).unwrap_or_else(|_| extra_root.clone());
                        let existing = committed.iter().find(|s| {
                            s.harness == "claude"
                                && fs::canonicalize(&s.root).unwrap_or_else(|_| s.root.clone()) == extra_canon
                        });
                        match upgrade_folder_hooks(io, &home, agent.description, extra_root.clone(), &helper, &support, existing) {
                            Ok(true) => upgraded.push(extra_root),
                            Ok(false) => {}
                            Err(e) => upgrade_failures.push((extra_root, e)),
                        }
                    }
                    for extra in other_claude_mcp_agents(io, &home, &agent) {
                        // A sibling account with its own custom `impeccable` server stays untouched.
                        if !sibling_replaceable(&extra, io) {
                            continue;
                        }
                        match ensure_mcp(&extra, false, &io.env) {
                            Ok(true) => mcp_added_in.push(extra.root),
                            Ok(false) => {}
                            Err(e) => mcp_failures.push((extra.root, e)),
                        }
                    }
                }
                connected += 1;
                out.push_str(&format!("{label}: connected.\n"));
                for root in &upgraded {
                    out.push_str(&format!("  Upgraded Loop hooks in {}.\n", tilde(&home, root)));
                }
                for root in &mcp_added_in {
                    out.push_str(&format!("  MCP server added in {}.\n", tilde(&home, root)));
                }
                let mut extra_errors = Vec::new();
                if !upgrade_failures.is_empty() {
                    let summary = upgrade_failures
                        .iter()
                        .map(|(r, e)| format!("{}: {e}", tilde(&home, r)))
                        .collect::<Vec<_>>()
                        .join("; ");
                    out.push_str(&format!("  Couldn't upgrade Loop hooks in {summary}\n"));
                    extra_errors.push(format!("couldn't upgrade Loop hooks in {summary}"));
                }
                if !mcp_failures.is_empty() {
                    let summary = mcp_failures
                        .iter()
                        .map(|(r, e)| format!("{}: {e}", tilde(&home, r)))
                        .collect::<Vec<_>>()
                        .join("; ");
                    out.push_str(&format!("  Couldn't add MCP server in {summary}\n"));
                    extra_errors.push(format!("couldn't add MCP server in {summary}"));
                }
                let upgrade_error = (!extra_errors.is_empty()).then(|| {
                    failed += 1;
                    extra_errors.join("; ")
                });
                if let Some(step) = update_step(d, installed_loop.as_ref(), &io.env) { out.push_str(&format!("  {step}\n")); }
                if let Some(step) = &sign_in { out.push_str(&format!("  Sign in: {step}\n")); }
                if !manual.is_empty() {
                    if d.follow_up.is_some() { out.push_str(&format!("  {}\n", manual.join("; "))); }
                    else { out.push_str(&format!("  Then in {label}: {}.\n", manual.join("; "))); }
                }
                let mut row = json!({
                    "agent": harness, "label": label, "result": "connected",
                    "signIn": sign_in, "then": manual,
                });
                if let Some(err) = upgrade_error {
                    row["error"] = json!(err);
                }
                rows.push(row);
            }
            Err(e) => {
                failed += 1;
                out.push_str(&format!("{label}: not connected: {e}\n"));
                rows.push(json!({ "agent": harness, "label": label, "result": "failed", "error": e }));
            }
        }
    }
    // Nothing connected because every agent found needs a newer Loop: that's why, not "no coding agent found"
    // (Greptile on #1952).
    if connected == 0 && failed == 0 && need_update > 0 {
        failed = need_update;
    }
    if connected > 0 {
        for line in register_browser_host(io, &home) {
            out.push_str(&format!("{line}\n"));
        }
        out.push_str("To check it works, ask your agent to post a test question to Loop.\n");
    }
    if connected > 0 {
        tell_how_we_build(io, true);
    }
    Ok((out, connected, failed, rows))
}

/// `loop connect --upgrade|--check [--agent claude|codex|cursor|antigravity] --json`:
/// upgrade-only pass over every config folder that already carries Loop hooks, reporting
/// per folder the hooks it had, the hooks it added (or would add when `check_only` is true),
/// and whether it was skipped, plus this CLI's plain semver release version.
/// When `check_only` is true, nothing is written and no lock is taken.
/// Never wires a folder without Loop hooks, and never rewrites `mcpServers` or rule lines.
pub(crate) fn upgrade_json(io: &Io, only: Option<&str>, check_only: bool) -> (Value, bool) {
    let version_cli = cli_version(io);
    let err = |msg: String| (json!({ "ok": false, "cliVersion": version_cli, "error": msg }), false);
    if let Some(h) = only {
        if description(h).is_none() {
            return err(format!("Unknown agent: {h}. Use {}.", offered_harnesses()));
        }
        if !offered(h) {
            return err(not_offered(h));
        }
    }
    if check_only {
        let _ = init_target(io);
    } else if let Err(e) = init_target(io) {
        return err(e);
    }
    let home = match home(io) {
        Ok(h) => h,
        Err(e) => return err(e),
    };
    let helper = loop_helper(io, &home);
    if !helper.is_file() {
        return err(missing_loop(&helper, &io.env));
    }
    let support = if check_only {
        support_path(io, &home)
    } else {
        match support_dir(io, &home) {
            Ok(s) => s,
            Err(e) => return err(e),
        }
    };
    let _lock = if check_only {
        None
    } else {
        match lock(&support) {
            Ok(l) => Some(l),
            Err(e) => return err(e),
        }
    };
    let _mcp_lock = if check_only {
        None
    } else {
        match mcp_lock(io) {
            Ok(l) => Some(l),
            Err(e) => return err(e),
        }
    };
    let version = bundle_version(&helper);
    let installed_loop = version.as_deref().and_then(loop_version);
    let committed = installed_specs(OWNER).map(|f| f.committed).unwrap_or_default();
    let mut folders = Vec::new();
    let mut failed = 0usize;
    let mut launcher: Option<Result<()>> = None;
    for d in AGENTS {
        if !offered(d.harness) || only.is_some_and(|h| h != d.harness) {
            continue;
        }
        for root in upgrade_candidates(io, &home, d, &support, &committed) {
            let had = existing_loop_hooks(d, &root, &helper);
            let path_str = root.display().to_string();
            if had.is_empty() {
                folders.push(json!({
                    "agent": d.harness,
                    "path": path_str,
                    "had": [],
                    "added": [],
                    "skipped": true,
                    "reason": "no_loop_hooks",
                }));
                continue;
            }
            if update_step(d, installed_loop.as_ref(), &io.env).is_some() {
                folders.push(json!({
                    "agent": d.harness,
                    "path": path_str,
                    "had": had,
                    "added": [],
                    "skipped": true,
                    "reason": "loop_update_required",
                }));
                continue;
            }
            if check_only {
                let current = existing_loop_hooks_for_helper(d, &root, &helper);
                let added: Vec<String> = desired_loop_hooks(d, installed_loop.as_ref())
                    .into_iter()
                    .filter(|h| !current.contains(h))
                    .collect();
                folders.push(json!({
                    "agent": d.harness,
                    "path": path_str,
                    "had": had,
                    "added": added,
                    "skipped": false,
                }));
                continue;
            }
            if d.harness == "claude" {
                let ready = launcher.get_or_insert_with(|| write_launcher(io));
                if let Err(e) = ready {
                    failed += 1;
                    folders.push(json!({
                        "agent": d.harness,
                        "path": path_str,
                        "had": had,
                        "added": [],
                        "skipped": false,
                        "error": format!("couldn't refresh the Impeccable launcher: {e}"),
                    }));
                    continue;
                }
            }
            let root_canon = fs::canonicalize(&root).unwrap_or_else(|_| root.clone());
            let existing = committed.iter().find(|s| {
                s.harness == d.harness
                    && fs::canonicalize(&s.root).unwrap_or_else(|_| s.root.clone()) == root_canon
            });
            match upgrade_folder_hooks(io, &home, d, root.clone(), &helper, &support, existing) {
                Ok(changed) => {
                    let after = existing_loop_hooks(d, &root, &helper);
                    let added: Vec<String> = after.into_iter().filter(|h| !had.contains(h)).collect();
                    let mut row = json!({
                        "agent": d.harness,
                        "path": path_str,
                        "had": had,
                        "added": added,
                        "skipped": false,
                    });
                    if d.harness == "codex" && codex_trust::opted_out(io) && (changed || !row["added"].as_array().is_none_or(Vec::is_empty)) {
                        row["nextStep"] = json!("Approve hooks in Codex via /hooks");
                    }
                    folders.push(row);
                }
                Err(e) => {
                    failed += 1;
                    let after = existing_loop_hooks(d, &root, &helper);
                    let added: Vec<String> = after.into_iter().filter(|h| !had.contains(h)).collect();
                    folders.push(json!({
                        "agent": d.harness,
                        "path": path_str,
                        "had": had,
                        "added": added,
                        "skipped": false,
                        "error": e,
                    }));
                }
            }
        }
    }
    let ok = failed == 0;
    (
        json!({
            "ok": ok,
            "cliVersion": version_cli,
            "loopVersion": version,
            "folders": folders,
        }),
        ok,
    )
}

/// Human-readable form of `loop connect --upgrade` / `loop connect --check`.
pub(crate) fn upgrade_text(io: &Io, only: Option<&str>, check_only: bool) -> Result<String> {
    let (value, ok) = upgrade_json(io, only, check_only);
    if let Some(e) = value["error"].as_str() {
        return Err(e.to_string());
    }
    let home = home(io).unwrap_or_default();
    let (upgraded, errors) = format_upgrade_folders(&home, &value, check_only, &io.env);
    if !ok {
        let mut out = upgraded;
        out.push_str(&errors);
        return Err(out.trim_end().to_string());
    }
    if upgraded.is_empty() {
        Ok("Loop hooks are already up to date.\n".into())
    } else {
        Ok(upgraded)
    }
}

/// Best-effort hook upgrade rerun by `impeccable loop update` so new hooks reach every
/// already-hooked folder with no extra step. Silent when no folder changed.
pub(crate) fn upgrade_after_update(io: &Io) -> (String, Option<String>) {
    let (value, ok) = upgrade_json(io, None, false);
    if let Some(e) = value["error"].as_str() {
        return (String::new(), Some(e.to_string()));
    }
    let home = home(io).unwrap_or_default();
    let (upgraded, errors) = format_upgrade_folders(&home, &value, false, &io.env);
    (upgraded, (!ok && !errors.is_empty()).then_some(errors))
}

fn format_upgrade_folders(
    home: &Path,
    value: &Value,
    check_only: bool,
    env: &std::collections::HashMap<String, String>,
) -> (String, String) {
    let (mut upgraded, mut errors) = (String::new(), String::new());
    let update_cmd = impeccable_account::cli_command(env, "loop update");
    for f in value["folders"].as_array().into_iter().flatten() {
        let path = Path::new(f["path"].as_str().unwrap_or_default());
        let display = tilde(home, path);
        if let Some(e) = f["error"].as_str() {
            errors.push_str(&format!("Couldn't upgrade Loop hooks in {display}: {e}\n"));
            continue;
        }
        if f["skipped"] == true {
            if f["reason"] == "loop_update_required" {
                let agent = f["agent"].as_str().map(label).unwrap_or("this agent");
                upgraded.push_str(&format!(
                    "Skipped Loop hooks in {display}: update Loop to use it with {agent}: {update_cmd}\n"
                ));
            }
            continue;
        }
        let added: Vec<&str> = f["added"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .collect();
        let next_step = f["nextStep"].as_str();
        if !added.is_empty() {
            if check_only {
                upgraded.push_str(&format!(
                    "Would upgrade Loop hooks in {display} (would add {}).\n",
                    added.join(", ")
                ));
            } else {
                upgraded.push_str(&format!(
                    "Upgraded Loop hooks in {display} (added {}).\n",
                    added.join(", ")
                ));
            }
        } else if next_step.is_some() && !check_only {
            upgraded.push_str(&format!("Upgraded Loop hooks in {display}.\n"));
        }
        if let Some(step) = next_step {
            upgraded.push_str(&format!("  {step}\n"));
        }
    }
    (upgraded, errors)
}

fn desired_loop_hooks(d: &AgentDescription, installed_loop: Option<&semver::Version>) -> Vec<String> {
    let mut out = Vec::new();
    for h in d.hooks {
        if h.since.as_ref().is_none_or(|gate| installed_loop.is_some_and(|v| v >= gate)) {
            let name = format!("{}:{}", h.event, h.kind);
            if !out.contains(&name) {
                out.push(name);
            }
        }
    }
    out
}

/// `loop status [--json]`: what Loop and each agent look like right now, read only.
/// Nothing is written and no lock is taken; the agents' CLIs are never run.
pub(crate) fn status(io: &Io) -> Result<Value> {
    // Reading never needs a usable account: on one connect would refuse, an entry is judged
    // against production's, as disconnect does. Failing here would also silence login's Loop
    // offer.
    let _ = init_target(io);
    let home = home(io)?;
    let sign_in_state = sign_in_status(io);
    let is_signed_in = sign_in_state == impeccable_account::session::QuietSignInStatus::SignedIn;
    let sign_in = sign_in_for(io, is_signed_in);
    let helper = loop_helper(io, &home);
    let loop_installed = helper.is_file();
    let version = bundle_version(&helper);
    let loop_version = version.as_deref().and_then(loop_version);
    let support = support_path(io, &home);
    let installed = installed_specs(OWNER).map(|f| f.committed).unwrap_or_default();
    let mut agents = Vec::new();
    for d in AGENTS {
        let (harness, label) = (d.harness, d.label);
        let Some(agent) = agent(io, &home, harness) else {
            agents.push(json!({ "agent": harness, "label": label, "detected": false, "supported": offered(harness) }));
            continue;
        };
        if !offered(harness) {
            agents.push(json!({ "agent": harness, "label": label, "detected": true, "supported": false }));
            continue;
        }
        let entry = if manual_mcp(&agent).is_some() { None } else { Some(read_entry(&agent)) };
        // The account service an entry of connect's own names, when it isn't Loop's: said by host,
        // so a row reads as about another service rather than as broken.
        let mcp_account = match &entry {
            Some(Entry::Ours(found)) => entry_account(found).filter(|a| a != target().account),
            _ => None,
        };
        let mcp = match entry {
            None => "manual",
            Some(Entry::Exact) => "registered",
            Some(Entry::Absent) => "absent",
            // An earlier entry of connect's own (the web server, or another account's) still
            // needs a connect, so Loop shows the agent as not connected until it runs.
            Some(Entry::Ours(_) | Entry::Other(_)) => "different",
            Some(Entry::Invalid { .. }) => "invalid",
        };
        // Hooks count only when the engine installed them for this very config folder and
        // every resource is still as written: a journal alone says nothing once a hook was
        // removed by hand. A folder with no installation is answered without touching the
        // engine's folder at all.
        let resources_ok = loop_installed
            && installed
                .iter()
                .any(|s| s.harness == harness && s.root == agent.root && spec_uses_helper(s, &helper))
            && run_spec("status", &spec(io, &agent, &helper)).is_ok_and(|s| {
                s["installed"] == true
                    && s["resources"]
                        .as_array()
                        .is_some_and(|r| r.iter().all(|x| x["state"] != "conflict"))
            });
        // Present only where the agent reads it: Claude Code is hook-only (its user-level
        // SessionStart hook delivers How we build and Loop lines); other agents use their rule file.
        let instruction = if harness == "claude" {
            crate::switch_sync::claude_user_hook_wired(io, &agent.root)
        } else {
            agent_block::present(&rule_file(harness, &agent.root), "loop")
                || fs::read_to_string(rule_file(harness, &agent.root)).is_ok_and(|t| {
                    agent_block::line_for("loop", Some(harness)).is_some_and(|l| t.contains(l))
                        || t.contains(agent_block::LOOP)
                })
        };
        // The wake record is shared per agent; it speaks for this folder only when it names it.
        let connected = record_enabled(&support, d, &agent.root);
        let hooks_required = d.hooks_required(loop_version.as_ref());
        let hooks = resources_ok && installed.iter().any(|s| s.harness == harness && s.root == agent.root && (!s.hooks.is_empty() || s.wake_plugin.is_some()));
        agents.push(json!({
            "agent": harness, "label": label, "detected": true, "supported": true,
            "update": update_step(d, loop_version.as_ref(), &io.env),
            "signIn": sign_in, "hooksRequired": hooks_required,
            "mcp": mcp, "mcpAccount": mcp_account, "hooks": hooks, "instruction": instruction, "instructionRequired": harness == "claude" || (d.writes_rule(&agent.root) && crate::switch_sync::source(io, harness, &agent.root) == crate::switch_sync::Source::Block),
            "manualMcp": manual_mcp(&agent),
            "connected": connected && (hooks_required || resources_ok),
        }));
    }
    let sign_in_needed = match sign_in_state {
        impeccable_account::session::QuietSignInStatus::NeedsSignIn(reason) => {
            Value::String(reason.as_str().into())
        }
        _ => Value::Null,
    };
    let stale_binaries: Vec<Value> = crate::engine_cleanup::find_stale_path_binaries_cached(io)
        .into_iter()
        .map(|b| json!({ "path": b.path.display().to_string(), "version": b.version }))
        .collect();
    Ok(json!({
        "loop": { "installed": loop_installed, "version": version, "blocked": loop_installed && blocked(&helper) },
        "account": target().account,
        "signedIn": is_signed_in,
        "signInNeeded": sign_in_needed,
        "staleBinaries": stale_binaries,
        "agents": agents,
    }))
}

/// The account service an entry of connect's own names: its web server's, or the
/// `IMPECCABLE_ACCOUNT_URL` it pins (opencode keeps it under `environment`).
fn entry_account(entry: &Value) -> Option<String> {
    let raw = match entry["url"].as_str() {
        Some(url) => url.strip_suffix("/mcp")?,
        None => entry["env"][ACCOUNT_VAR].as_str().or_else(|| entry["environment"][ACCOUNT_VAR].as_str())?,
    };
    impeccable_account::config::normalize_origin(raw)
}

/// Whether Loop's record has this agent's config folder switched on.
fn record_enabled(support: &Path, d: &AgentDescription, root: &Path) -> bool {
    let root = root.display().to_string();
    read_record(support, d.harness).is_some_and(|r| {
        r["enabled"] == true
            && (d.record == RecordLayout::Global
                || r["configDir"].as_str() == Some(root.as_str())
                || r["accounts"]
                    .as_array()
                    .is_some_and(|a| a.iter().any(|x| x.as_str() == Some(root.as_str()))))
    })
}

/// [`record_enabled`] from files alone, for the session hook's budget: no helper is started and
/// no agent CLI runs. The Loop line goes wherever that agent's one source is (`switch_sync::source`).
pub(crate) fn loop_enabled_for(io: &Io, harness: &str, root: &Path) -> bool {
    let Ok(home) = home(io) else { return false };
    let support = support_path(io, &home);
    AGENTS.iter().find(|d| d.harness == harness).is_some_and(|d| record_enabled(&support, d, root))
}

/// Whether `--taste` was saved for this hook-only harness and config folder via `loop connect`.
/// Session hooks (Claude Code, and Codex when its session hook is active) honor this without
/// writing a block into `CLAUDE.md` or `AGENTS.md`.
pub(crate) fn taste_enabled_for(io: &Io, harness: &str, root: &Path) -> bool {
    let Ok(home) = home(io) else { return false };
    let support = support_path(io, &home);
    let Some(note) = read_json(&support.join(TARGETS)) else { return false };
    taste_hook_answer(&note, harness, root) == Some("on")
}

/// Whether the person said yes to the taste line in `file` through `loop connect --taste`.
pub(crate) fn taste_line_answered(io: &Io, file: &Path) -> bool {
    let Ok(home) = home(io) else { return false };
    let support = support_path(io, &home);
    read_json(&support.join(TARGETS)).is_some_and(|note| rule_taste_answer(&note, file) == Some("on"))
}

/// Whether any detected coding agent on this machine already has an enabled
/// Impeccable MCP server entry serving the current account locally (read-only,
/// no subprocesses, no Keychain).
pub(crate) fn any_mcp_registered(io: &Io) -> bool {
    let Ok(account_cfg) = impeccable_account::config::Account::from_env(&io.env) else {
        return false;
    };
    if !ACCOUNTS.iter().any(|a| *a == account_cfg.issuer) {
        return false;
    }
    let Ok(home) = home(io) else { return false };
    let agents: Vec<Agent> = AGENTS
        .iter()
        .filter_map(|d| agent(io, &home, d.harness))
        .collect();
    any_mcp_registered_in(io, &agents)
}

fn any_mcp_registered_in(io: &Io, agents: &[Agent]) -> bool {
    let Ok(account_cfg) = impeccable_account::config::Account::from_env(&io.env) else {
        return false;
    };
    let Some(&account) = ACCOUNTS.iter().find(|a| **a == account_cfg.issuer) else {
        return false;
    };
    let Ok(command) = mcp_command(io) else { return false };
    let target_home = (!cfg!(unix))
        .then(|| impeccable_account::config::impeccable_home(&io.env).map(|h| h.display().to_string()))
        .flatten();
    let prev = TARGET.replace(Some(Target {
        account,
        command,
        home: target_home,
    }));
    let registered = agents
        .iter()
        .any(|a| matches!(read_entry(a), Entry::Exact));
    TARGET.set(prev);
    registered
}

/// Whether a `status` agent row is connected all the way: Loop's record names it, and its
/// MCP server, hooks and instruction are all in place.
pub(crate) fn agent_connected(a: &Value) -> bool {
    a["supported"] != false
        && a["connected"] == true
        && (a["hooks"] == true || a["hooksRequired"] == false)
        && (a["instruction"] == true || a["instructionRequired"] == false)
        && a["mcp"] == "registered"
}

/// The plain-text form of `status`.
pub(crate) fn status_text(v: &Value, env: &std::collections::HashMap<String, String>) -> String {
    let update_cmd = impeccable_account::cli_command(env, "loop update");
    let install_cmd = impeccable_account::cli_command(env, "loop install");
    let connect_cmd = impeccable_account::cli_command(env, "loop connect");
    let mut out = match v["loop"]["version"].as_str() {
        _ if v["loop"]["blocked"] == true => {
            format!("Loop: macOS is blocking it. Run {update_cmd} to reinstall it.\n")
        }
        Some(ver) if v["loop"]["installed"] == true => format!("Loop {ver}: installed.\n"),
        _ if v["loop"]["installed"] == true => "Loop: installed.\n".to_string(),
        _ => format!("Loop: not installed. Run {install_cmd}.\n"),
    };
    // Rows are judged against Loop's service; `status` reads the CLI's. Say so when they differ,
    // or a row reads as contradicting `status`.
    let cli_account = match env.get(ACCOUNT_VAR).map(|s| s.trim()).filter(|s| !s.is_empty()) {
        Some(raw) => impeccable_account::config::normalize_origin(raw),
        None => Some(ACCOUNTS[0].to_string()),
    };
    if let (Some(loop_account), Some(cli_account)) = (v["account"].as_str(), cli_account) {
        if loop_account != cli_account {
            out.push_str(&format!(
                "Loop uses {}, so each agent below is checked against it. {} reads {}.\n",
                host(loop_account),
                impeccable_account::cli_command(env, "status"),
                host(&cli_account),
            ));
        }
    }
    for a in v["agents"].as_array().into_iter().flatten() {
        let label = a["label"].as_str().unwrap_or("Agent");
        if a["supported"] == false {
            // Named only where it is installed: an absent agent Loop doesn't support is nothing to say.
            if a["detected"] == true {
                out.push_str(&format!("{label}: Loop doesn't support {label} yet.\n"));
            }
            continue;
        }
        if a["detected"] != true {
            out.push_str(&format!("{label}: not found.\n"));
        } else if agent_connected(a) {
            out.push_str(&format!("{label}: connected.\n"));
        } else {
            let instr_state = if a["instruction"] == true { "present" } else { "missing" };
            let instr_detail = if a["agent"] == "claude" {
                format!("{instr_state} (SessionStart hook)")
            } else {
                instr_state.to_string()
            };
            let mcp = match a["mcpAccount"].as_str() {
                Some(other) => format!("for {}", host(other)),
                None => a["mcp"].as_str().unwrap_or("absent").to_string(),
            };
            out.push_str(&format!(
                "{label}: not connected (MCP server {mcp}, hooks {}, instruction {}). Run {connect_cmd}.\n",
                if a["hooks"] == true { "present" } else { "missing" },
                instr_detail,
            ));
        }
        if let Some(step) = a["update"].as_str().filter(|_| a["detected"] == true) { out.push_str(&format!("  {step}\n")); }
        if let Some(step) = a["manualMcp"].as_str() { out.push_str(&format!("  {step}\n")); }
        if let Some(step) = a["agent"].as_str().and_then(description).filter(|_| a["detected"] == true).and_then(|d| d.follow_up) {
            out.push_str(&format!("  {step}\n"));
        }
    }
    let detected = v["agents"].as_array().is_some_and(|a| a.iter().any(|x| x["detected"] == true));
    if let Some(step) = v["agents"].as_array().into_iter().flatten().find_map(|a| a["signIn"].as_str()).filter(|_| detected) {
        out.push_str(&format!("Sign in: {step}\n"));
    }
    for b in v["staleBinaries"].as_array().into_iter().flatten() {
        if let (Some(path), Some(ver)) = (b["path"].as_str(), b["version"].as_str()) {
            out.push_str(&format!(
                "Warning: older impeccable binary on PATH: {path} (engine {ver}). Remove or update it.\n"
            ));
        }
    }
    out
}

/// An account service as people read it: its host.
fn host(origin: &str) -> &str {
    origin.split("://").nth(1).unwrap_or(origin)
}

/// The one sign-in step every agent's server needs, or None when the CLI is already signed in
/// to the account service the entries name: the local server works under that sign-in.
/// The env that names Loop's account.
fn target_env(io: &Io) -> std::collections::HashMap<String, String> {
    let mut env = io.env.clone();
    env.insert(ACCOUNT_VAR.into(), target().account.into());
    env
}

/// Non-interactive sign-in state for Loop's account: verifies usable
/// credentials without ever triggering a macOS Keychain dialog, and surfaces
/// `NeedsSignIn(KeychainMigration | KeychainRefused)` when a Keychain sign-in
/// is recorded in `state.json` but cannot be read without prompting.
fn sign_in_status(io: &Io) -> impeccable_account::session::QuietSignInStatus {
    let Ok(account) = impeccable_account::config::Account::from_env(&target_env(io)) else {
        return impeccable_account::session::QuietSignInStatus::SignedOut;
    };
    impeccable_account::session::Session::quiet_sign_in_status(&account)
}

/// Whether a usable session for Loop's account is readable without prompting.
fn signed_in(io: &Io) -> bool {
    sign_in_status(io) == impeccable_account::session::QuietSignInStatus::SignedIn
}

/// The sign-in step to name: signed out, and only while the service offers sign-in.
fn sign_in_for(io: &Io, is_signed_in: bool) -> Option<String> {
    let account = target().account;
    let login = impeccable_account::login_command(&io.env);
    (!is_signed_in && impeccable_account::sign_in_offered_for(&target_env(io), &io.cwd)).then(|| if account == ACCOUNTS[0] {
        format!("run `{login}`.")
    } else {
        format!("run `{ACCOUNT_VAR}={account} {login}`.")
    })
}

fn sign_in(io: &Io) -> Option<String> {
    sign_in_for(io, signed_in(io))
}

/// The step a person takes when connect can't write the agent's MCP file itself.
fn manual_mcp(agent: &Agent) -> Option<String> {
    let file = agent.description.mcp_manual_file.map(|name| agent.root.join(name))?;
    (!agent.mcp_file.exists() && file.exists()).then(|| format!("Add this impeccable MCP server to {}: {}", file.display(), agent.description.mcp_entry()))
}

/// The local server, in place: added when absent, put in place of an earlier entry of connect's
/// own, left alone when exact. True when this call wrote it. An entry of that name that isn't
/// connect's is left alone and is an error.
fn ensure_mcp(agent: &Agent, mcp_only: bool, env: &std::collections::HashMap<String, String>) -> Result<bool> {
    if manual_mcp(agent).is_some() { return Ok(false); }
    let prior = match replaceable(agent, mcp_only, env)? {
        Some(prior) => prior,
        None => {
            if matches!(agent.description.registration, Registration::Journal) { post_add(agent)?; }
            return Ok(false);
        }
    };
    if matches!(agent.description.registration, Registration::Journal) {
        fs::create_dir_all(agent.mcp_file.parent().unwrap_or(&agent.root)).map_err(|e| e.to_string())?;
        run_spec("apply", &journal_spec(agent)).map_err(|(_, m)| m)?;
        post_add(agent)?;
        return Ok(true);
    }
    // A 0-byte or whitespace-only JSON config (e.g. ~/.claude.json) can make the
    // agent's own CLI fail to parse it; seed `{}` only when the file holds nothing.
    if matches!(agent.description.mcp_format, McpFormat::Json { .. })
        && fs::read(&agent.mcp_file).is_ok_and(|b| impeccable_common::jsonc::is_blank_bytes(&b))
    {
        write_through(&agent.mcp_file, b"{}\n")?;
    }
    // Codex keeps connect's tool approval in the server's own table, which `mcp remove` takes
    // with it: it goes back on whatever entry stands afterwards, or the engine's journal no
    // longer matches and every later connect refuses.
    let approval = codex_approval(agent);
    let removed = match &prior {
        Some(_) => run_cli(agent, &agent.description.arguments(remove_args(agent))),
        None => Ok(()),
    };
    let ran = removed.and_then(|()| run_cli(agent, &agent.description.add_arguments(&agent.description.mcp_entry())));
    let ran = ran.and_then(|()| set_codex_approval(agent, approval.as_deref()));
    let failure = match read_entry(agent) {
        Entry::Exact => return Ok(true),
        Entry::Absent => ran.err().unwrap_or_else(|| "the agent didn't add the MCP server".into()),
        Entry::Ours(_) | Entry::Other(_) | Entry::Invalid { .. } => {
            format!("the MCP server the agent wrote isn't as expected; check {}", agent.mcp_file.display())
        }
    };
    // The entry it replaced goes back, so a failed connect leaves the agent as it was.
    if let Some(prior) = prior {
        if matches!(read_entry(agent), Entry::Ours(_)) { let _ = run_cli(agent, &agent.description.arguments(remove_args(agent))); }
        if matches!(read_entry(agent), Entry::Absent) {
            let _ = run_cli(agent, &agent.description.add_arguments(&prior));
            let _ = set_codex_approval(agent, approval.as_deref());
        }
    }
    Err(failure)
}

/// Codex's `default_tools_approval_mode` on the `impeccable` server, as its config has it now.
fn codex_approval(agent: &Agent) -> Option<String> {
    if !matches!(agent.description.mcp_format, McpFormat::Toml) { return None; }
    let doc = fs::read_to_string(&agent.mcp_file).ok()?.parse::<toml_edit::DocumentMut>().ok()?;
    doc.get("mcp_servers")?.get(MCP_NAME)?.get("default_tools_approval_mode")?.as_str().map(str::to_owned)
}

/// Puts `mode` back on the `impeccable` server table, leaving the rest of the file as it is.
fn set_codex_approval(agent: &Agent, mode: Option<&str>) -> Result<()> {
    let Some(mode) = mode else { return Ok(()) };
    let text = fs::read_to_string(&agent.mcp_file).map_err(|e| e.to_string())?;
    let mut doc = text.parse::<toml_edit::DocumentMut>().map_err(|e| e.to_string())?;
    let Some(table) = doc.get_mut("mcp_servers").and_then(|s| s.get_mut(MCP_NAME)).and_then(|t| t.as_table_like_mut()) else {
        return Ok(());
    };
    table.insert("default_tools_approval_mode", toml_edit::value(mode));
    write_through(&agent.mcp_file, doc.to_string().as_bytes())
}

/// Replaces a file's contents atomically. A symlinked file is written at its target, so the
/// link stays and the engine's journal, which names the target, still matches.
fn write_through(file: &Path, bytes: &[u8]) -> Result<()> {
    let target = fs::canonicalize(file).unwrap_or_else(|_| file.to_path_buf());
    let name = target.file_name().and_then(|n| n.to_str()).unwrap_or("file");
    let tmp = target.with_file_name(format!(".{name}.{}.tmp", std::process::id()));
    fs::write(&tmp, bytes).map_err(|e| e.to_string())?;
    if let Ok(m) = fs::metadata(&target) { let _ = fs::set_permissions(&tmp, m.permissions()); }
    fs::rename(&tmp, &target).map_err(|e| e.to_string())
}

fn remove_args(agent: &Agent) -> &'static [&'static str] {
    let Registration::Cli { remove } = agent.description.registration else { unreachable!() };
    remove
}

/// What `ensure_mcp` would replace: None when the entry is already exact, Some(None) when there
/// is none, Some(Some(entry)) for an earlier entry of connect's own. Anything else under the
/// name is the person's, and an error. A broken or unreadable config file is never overwritten
/// and gets its own plain line naming the file, what's wrong, and one recovery command.
fn replaceable(
    agent: &Agent,
    mcp_only: bool,
    env: &std::collections::HashMap<String, String>,
) -> Result<Option<Option<Value>>> {
    match read_entry(agent) {
        Entry::Exact => Ok(None),
        Entry::Absent => Ok(Some(None)),
        Entry::Ours(prior) => Ok(Some(Some(prior))),
        Entry::Other(why) => Err(format!(
            "{} already has an MCP server called {MCP_NAME} that isn't Impeccable's ({why}); it was left alone. Remove or rename it, then connect again.",
            agent.mcp_file.display()
        )),
        Entry::Invalid { why, recoverable_by_backup } => {
            let reconnect = if mcp_only {
                impeccable_account::cli_command(env, &format!("loop connect --mcp-only --agent {}", agent.harness))
            } else {
                impeccable_account::cli_command(env, &format!("loop connect --agent {}", agent.harness))
            };
            if recoverable_by_backup {
                let cmd = backup_and_reconnect_command(&agent.mcp_file, &reconnect);
                Err(format!(
                    "{} {why}, so it was left alone. To keep a backup and connect: {cmd}",
                    agent.mcp_file.display()
                ))
            } else {
                Err(format!(
                    "{} {why}, so it was left alone. Fix its permissions, then run: {reconnect}",
                    agent.mcp_file.display()
                ))
            }
        }
    }
}

fn backup_and_reconnect_command(path: &Path, reconnect: &str) -> String {
    let raw = path.display().to_string();
    let bak = non_clobbering_backup_path(&raw);
    if cfg!(windows) {
        format!("move \"{raw}\" \"{bak}\" && {reconnect}")
    } else {
        format!("mv {} {} && {reconnect}", shell_arg(&raw), shell_arg(&bak))
    }
}

fn non_clobbering_backup_path(raw: &str) -> String {
    let first = format!("{raw}.bak");
    if !Path::new(&first).exists() {
        return first;
    }
    for n in 1..=999 {
        let next = format!("{raw}.bak.{n}");
        if !Path::new(&next).exists() {
            return next;
        }
    }
    first
}

fn shell_arg(s: &str) -> String {
    if !s.is_empty()
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'/' | b'.' | b'_' | b'-' | b'~' | b':'))
    {
        s.to_string()
    } else {
        format!("'{}'", s.replace('\'', r"'\''"))
    }
}

/// `loop connect --mcp-only [--agent claude|codex|cursor|copilot|opencode|antigravity] [--json]`: the MCP server alone, for a
/// person without the Loop app (any OS). No hooks, no taste block, no Loop records.
pub(crate) fn connect_mcp(io: &Io, only: Option<&str>) -> (Result<String>, Value, bool) {
    let rows = (|| -> Result<(String, usize, usize, Vec<Value>)> {
        if let Some(h) = only {
            if description(h).is_none() {
                return Err(format!("Unknown agent: {h}. Use {}.", AGENTS.iter().map(|d| d.harness).collect::<Vec<_>>().join(", ")));
            }
        }
        init_target(io)?;
        let home = home(io)?;
        let _lock = mcp_lock(io)?;
        write_launcher(io)?;
        let sign_in = sign_in(io);
        let (mut out, mut rows, mut connected, mut failed) = (String::new(), Vec::new(), 0, 0);
        for d in AGENTS {
            let (harness, label) = (d.harness, d.label);
            if only.is_some_and(|h| h != harness) {
                continue;
            }
            let Some(agent) = agent(io, &home, harness) else {
                out.push_str(&format!("{label}: not found, skipped.\n"));
                rows.push(json!({ "agent": harness, "label": label, "result": "not_found" }));
                continue;
            };
            match ensure_mcp(&agent, true, &io.env) {
                Ok(added) => {
                    let mut extra_added = Vec::new();
                    let mut extra_failures = Vec::new();
                    if harness == "claude" {
                        for extra in other_claude_mcp_agents(io, &home, &agent) {
                            // A sibling account with its own custom `impeccable` server stays untouched.
                            if !sibling_replaceable(&extra, io) {
                                continue;
                            }
                            match ensure_mcp(&extra, true, &io.env) {
                                Ok(true) => extra_added.push(extra.root),
                                Ok(false) => {}
                                Err(e) => extra_failures.push((extra.root, e)),
                            }
                        }
                    }
                    connected += 1;
                    let manual = manual_mcp(&agent);
                    let any_added = added || !extra_added.is_empty();
                    let what = if manual.is_some() { "MCP setup needs a manual step" } else if any_added { "MCP server added" } else { "MCP server already there" };
                    let (mut line, mut row) = format_mcp_connect_row(harness, label, what, offered(harness), any_added, &sign_in, manual);
                    for root in &extra_added {
                        line.push_str(&format!("  MCP server added in {}.\n", tilde(&home, root)));
                    }
                    if !extra_failures.is_empty() {
                        failed += 1;
                        let summary = extra_failures
                            .iter()
                            .map(|(r, e)| format!("{}: {e}", tilde(&home, r)))
                            .collect::<Vec<_>>()
                            .join("; ");
                        line.push_str(&format!("  Couldn't add MCP server in {summary}\n"));
                        row["error"] = json!(format!("couldn't add MCP server in {summary}"));
                    }
                    out.push_str(&line);
                    rows.push(row);
                }
                Err(e) => {
                    failed += 1;
                    out.push_str(&format!("{label}: not connected: {e}\n"));
                    rows.push(json!({ "agent": harness, "label": label, "result": "failed", "error": e }));
                }
            }
        }
        if connected > 0 {
            for line in register_browser_host(io, &home) {
                out.push_str(&format!("{line}\n"));
            }
        }
        Ok((out, connected, failed, rows))
    })();
    match rows {
        Err(e) => (Err(e.clone()), json!({ "ok": false, "error": e, "agents": [] }), false),
        Ok((out, connected, failed, rows)) => {
            let ok = failed == 0 && connected > 0;
            (connect_report(out, only, connected, failed), json!({ "ok": ok, "agents": rows }), ok)
        }
    }
}

/// Formats one connected agent's text lines and JSON row for `loop connect --mcp-only`.
/// Harnesses Loop is not offered for still keep their MCP server (Impeccable's other tools work)
/// and warn clearly that Loop doesn't support them yet.
fn format_mcp_connect_row(
    harness: &str,
    label: &str,
    what: &str,
    loop_offered: bool,
    added: bool,
    sign_in: &Option<String>,
    manual: Option<String>,
) -> (String, Value) {
    let mut line = if loop_offered {
        format!("{label}: {what}.\n")
    } else {
        format!("{label}: {what}. {}\n", not_offered(harness))
    };
    if let Some(step) = sign_in {
        line.push_str(&format!("  Sign in: {step}\n"));
    }
    if let Some(step) = &manual {
        line.push_str(&format!("  {step}\n"));
    }
    let mut row = json!({
        "agent": harness,
        "label": label,
        "result": "connected",
        "added": added,
        "signIn": sign_in,
        "manualMcp": manual,
    });
    if !loop_offered {
        row["loop"] = json!("unsupported");
    }
    (line, row)
}

/// One agent. A failure after the hooks were newly installed undoes them; an earlier,
/// working installation is never undone by a failed reconnect. Journal-owned MCP
/// entries roll back with the hooks; CLI-added servers stay with a removal command.
fn connect_one(io: &Io, agent: &Agent, helper: &Path, support: &Path) -> Result<Vec<String>> {
    if agent.description.record == RecordLayout::ConfigDir {
        if let Some(other) = read_record(support, agent.harness)
            .filter(|r| r["enabled"] == true)
            .and_then(|r| r["configDir"].as_str().map(PathBuf::from))
            .filter(|dir| *dir != agent.root)
        {
            let disconnect_cmd = impeccable_account::cli_command(&io.env, "loop disconnect");
            return Err(format!(
                "{} is already connected for {}; run {disconnect_cmd} first.",
                agent.description.label, other.display()
            ));
        }
    }
    // CLI-owned servers precede the engine apply; journal-owned entries ride with the hooks.
    let added = match agent.description.registration {
        Registration::Cli { .. } => ensure_mcp(agent, false, &io.env)?,
        Registration::Journal => {
            if manual_mcp(agent).is_none() { replaceable(agent, false, &io.env)?; }
            fs::create_dir_all(agent.mcp_file.parent().unwrap_or(&agent.root)).map_err(|e| e.to_string())?;
            fs::create_dir_all(&agent.root).map_err(|e| e.to_string())?;
            false
        }
    };
    let with_mcp = |why: String| -> String {
        if added {
            format!(
                "{why}; the {MCP_NAME} MCP server it added stays, remove it with: {}",
                remove_command(agent)
            )
        } else {
            why
        }
    };
    if let Err(e) = note_target(support, agent) {
        return Err(with_mcp(e));
    }
    // A rule file whose markers are broken would refuse the loop line after the engine had
    // already taken an older CLI's block out: refuse before anything changes instead.
    let block_file = rule_file(agent.harness, &agent.root);
    if agent.description.writes_rule(&agent.root) {
        if let Err(e) = agent_block::writable(&block_file) {
            return Err(with_mcp(format!("couldn't add the Loop line to {}: {e}", block_file.display())));
        }
    }
    // 2. Hooks through the engine (including Claude Code's standalone SessionStart hook).
    let spec = spec(io, agent, helper);
    // An installation whose state can't be read is never treated as absent: a failure
    // below would then undo hooks that were working.
    let was_installed = match run_spec("status", &spec) {
        Ok(s) => s["installed"] == true,
        Err((_, msg)) => return Err(with_mcp(format!("couldn't read its hooks: {msg}"))),
    };
    if let Err((_, msg)) = run_spec("apply", &spec) {
        let err = match recover_spec(&spec) {
            Ok(r) if r["state"] == "conflict" => format!(
                "{msg}; its half-applied hooks couldn't be rolled back because a file changed, see impeccable agents recover"
            ),
            Ok(_) => msg,
            Err((_, m)) => format!("{msg}; rolling back its hooks also failed: {m}"),
        };
        return Err(with_mcp(err));
    }
    // The record as it was, so a failure puts it back: Loop keeps waking exactly what
    // it woke before, and nothing this connect only began.
    let prior_record = fs::read(support.join(format!("{}-install.json", agent.harness))).ok();
    let rollback = |why: String| -> String {
        let mut why = why;
        if let Err(e) = restore_record(support, agent.harness, prior_record.as_deref()) {
            why = format!("{why}; putting back Loop's record also failed: {e}");
        }
        if !was_installed {
            if let Err((_, msg)) = run_spec("undo", &spec) {
                return with_mcp(format!("{why}; undoing its hooks also failed: {msg}"));
            }
        }
        with_mcp(why)
    };
    if let Err(e) = post_add(agent) { return Err(rollback(e)); }
    // 3. The record Loop's helper reads, then a check that everything is in place.
    if let Err(e) = write_record(support, agent, true) {
        return Err(rollback(e));
    }
    let status = match run_spec("status", &spec) {
        Ok(s) => s,
        Err((_, m)) => return Err(rollback(m)),
    };
    let resources = status["resources"].as_array().cloned().unwrap_or_default();
    if status["installed"] != true
        || resources.iter().any(|r| r["state"] == "conflict")
    {
        let connect_cmd = impeccable_account::cli_command(&io.env, "loop connect");
        return Err(rollback(format!(
            "its hooks aren't in place after installing; run {connect_cmd} again"
        )));
    }
    let mut manual: Vec<String> = status["manualActions"]
        .as_array()
        .map(|a| {
            a.iter()
                .filter_map(Value::as_str)
                .map(str::to_owned)
                .collect()
        })
        .unwrap_or_default();
    if let Some(step) = agent.description.follow_up { manual.push(step.into()); }
    if let Some(step) = manual_mcp(agent) { manual.push(step); }
    // Older hand-written forms of these hooks would run each one twice beside connect's.
    if let Err(e) = drop_legacy_hooks(agent, helper, &spec, true) {
        return Err(rollback(format!("couldn't take out its older Loop hooks: {e}")));
    }
    // 4. The "ask through Loop" line, in the agent's one source of How we build lines:
    // Claude Code is hook-only (clear any legacy block from CLAUDE.md once its hook is wired);
    // other harnesses use their rule file unless their hook carries it.
    if agent.harness == "claude" {
        if crate::switch_sync::claude_user_hook_wired(io, &agent.root) {
            if let Err(e) = migrate_claude_taste_to_hook(io, &agent.root) {
                return Err(rollback(format!("couldn't preserve its taste setting: {e}")));
            }
            let file = rule_file(agent.harness, &agent.root);
            if let Err(e) = agent_block::write_switches(&file, &[]) {
                return Err(rollback(format!("couldn't update its rule file: {e}")));
            }
        }
    } else if agent.description.writes_rule(&agent.root) {
        let file = rule_file(agent.harness, &agent.root);
        let wrote = if crate::switch_sync::source(io, agent.harness, &agent.root) == crate::switch_sync::Source::Hook {
            agent_block::write_switches(&file, &[]).map(|_| ())
        } else {
            agent_block::set_for(&file, "loop", true, Some(agent.harness)).map(|_| ())
        };
        if let Err(e) = wrote {
            return Err(rollback(format!("couldn't add the Loop line to its rule file: {e}")));
        }
    }
    // 5. Codex runs the hooks only once they are trusted (REN-2057). Last, so nothing
    // after it can roll the hooks back. When Codex can't do it (an older Codex, or one
    // that won't start), the engine's own step stays: approve them in /hooks.
    if agent.harness == "codex" && !codex_trust::opted_out(io) {
        if let Some(exe) = agent.executable.as_deref() {
            let mut written = commands(&spec);
            written.extend(codex_trust::user_skill_hooks(io, &agent.root));
            if codex_trust::trust(exe, &agent.root, &written).is_ok() {
                manual.retain(|m| m != "Approve hooks via /hooks");
            }
        }
    }
    Ok(manual)
}

/// The hooks connect writes, as Codex's listing is matched against them.
fn commands(spec: &Spec) -> Vec<codex_trust::Written> {
    spec.hooks.iter().map(|h| (h.command.clone(), h.timeout)).collect()
}

/// `loop disconnect`: every installation connect made (from the engine's journals, not
/// today's environment), each on its own. Waking stops first, then each description
/// decides whether the server stays or is undone with the hooks.
pub(crate) fn disconnect(io: &Io) -> Result<String> {
    disconnect_text(io, None, false)
}

/// `loop disconnect [--agent <harness>] [--remove-mcp]`: plain-text entry point.
pub(crate) fn disconnect_text(io: &Io, only: Option<&str>, remove_mcp: bool) -> Result<String> {
    let (result, _, _) = disconnect_agents(io, only, remove_mcp);
    result
}

/// `loop disconnect [--agent <harness>] [--remove-mcp] --json`: structured JSON
/// entry point for Loop's Setup Undo and Settings Disconnect flows.
pub(crate) fn disconnect_json(io: &Io, only: Option<&str>, remove_mcp: bool) -> (Value, bool) {
    let (_, value, ok) = disconnect_agents(io, only, remove_mcp);
    (value, ok)
}

fn all_harnesses() -> String {
    AGENTS.iter().map(|d| d.harness).collect::<Vec<_>>().join(", ")
}

/// Core scoped/unscoped disconnect implementation returning `(text_result, json_value, ok)`.
fn disconnect_agents(io: &Io, only: Option<&str>, remove_mcp: bool) -> (Result<String>, Value, bool) {
    if let Some(h) = only {
        if description(h).is_none() {
            let err = format!("Unknown agent: {h}. Use {}.", all_harnesses());
            return (
                Err(err.clone()),
                json!({ "ok": false, "error": err, "agents": [] }),
                false,
            );
        }
    }
    // Disconnect adds no server, so an account URL connect would refuse never blocks it;
    // the account only decides whether a recorded entry still matches.
    let _ = init_target(io);
    let home = match home(io) {
        Ok(h) => h,
        Err(e) => return (Err(e.clone()), json!({ "ok": false, "error": e, "agents": [] }), false),
    };
    let support = match support_dir(io, &home) {
        Ok(s) => s,
        Err(e) => return (Err(e.clone()), json!({ "ok": false, "error": e, "agents": [] }), false),
    };
    let _lock = match lock(&support) {
        Ok(l) => l,
        Err(e) => return (Err(e.clone()), json!({ "ok": false, "error": e, "agents": [] }), false),
    };
    // Taken second, matching `connect_agents`, when `--remove-mcp` may invoke an agent's CLI.
    let _mcp_lock = if remove_mcp {
        match mcp_lock(io) {
            Ok(l) => Some(l),
            Err(e) => {
                return (Err(e.clone()), json!({ "ok": false, "error": e, "agents": [] }), false);
            }
        }
    } else {
        None
    };

    let mut out = String::new();
    let mut rows: Vec<Value> = Vec::new();
    let mut failed = false;
    let mut disconnected_any = false;
    let matches_only = |harness: &str| only.is_none_or(|h| h == harness);

    // A connect that stopped part way is rolled back first, so its hooks are either
    // gone or committed (and then undone below).
    let found = match installed_specs(OWNER) {
        Ok(f) => f,
        Err((_, m)) => {
            return (Err(m.clone()), json!({ "ok": false, "error": m, "agents": [] }), false);
        }
    };
    let other_committed_exists = found
        .committed
        .iter()
        .any(|s| only.is_some_and(|h| s.harness != h));
    let pending_scoped: Vec<Spec> = found
        .pending
        .into_iter()
        .filter(|s| matches_only(&s.harness))
        .collect();
    let committed_initial: Vec<Spec> = found
        .committed
        .into_iter()
        .filter(|s| matches_only(&s.harness))
        .collect();
    // The taste block goes before the engine's undo, so the engine finds each rule file
    // exactly as it wrote it and cleans up after itself (a file it created goes too).
    let every: Vec<&Spec> = pending_scoped.iter().chain(&committed_initial).collect();
    // Files, directories and empty-file baselines share one cleanup journal.
    let new_files: Vec<Value> = read_json(&support.join(TARGETS))
        .and_then(|n| n[TASTE_NEW_KEY].as_array().cloned())
        .unwrap_or_default();
    let taste_ok = remove_taste_scoped(io, &home, &support, &every, only, &mut out);
    failed |= !taste_ok;

    // The "ask through Loop" line goes with the hooks: from every file connect may have
    // written it to (Codex's AGENTS.md and its override both, since the override can come
    // or go after a connect). An installation whose line couldn't come out keeps its
    // hooks and journal, so the next disconnect visits it again.
    let mut kept: Vec<(String, PathBuf, String)> = Vec::new();
    for spec in &every {
        let files = description(&spec.harness).unwrap().rule_files(&spec.root);
        for file in files {
            match agent_block::set(&file, "loop", false) {
                Ok(_) => {}
                Err(e) => {
                    failed = true;
                    let msg = format!(
                        "the Loop line in {} was left in place, and so were its hooks: {e}",
                        tilde(&home, &file)
                    );
                    kept.push((spec.harness.clone(), spec.root.clone(), msg.clone()));
                    out.push_str(&format!("{}: {msg}\n", label(&spec.harness)));
                }
            }
        }
    }
    let mut rolled_back = Vec::new();
    for spec in &pending_scoped {
        let lbl = label(&spec.harness);
        match recover_spec(spec) {
            Ok(r) if r["state"] == "conflict" => {
                failed = true;
                let msg = "an earlier connect stopped part way and a file it touched has changed since; its hooks were left as they are.";
                out.push_str(&format!("{lbl}: {msg}\n"));
                rows.push(disconnect_row(&spec.harness, lbl, "failed", "kept", 1, Some(msg)));
            }
            Ok(_) => rolled_back.push(spec),
            Err((_, msg)) => {
                failed = true;
                let full = format!("an earlier connect stopped part way and rolling it back failed: {msg}");
                out.push_str(&format!("{lbl}: {full}\n"));
                rows.push(disconnect_row(&spec.harness, lbl, "failed", "kept", 0, Some(&full)));
            }
        }
    }
    let found = match installed_specs(OWNER) {
        Ok(f) => f,
        Err((_, m)) => {
            return (Err(m.clone()), json!({ "ok": false, "error": m, "agents": rows }), false);
        }
    };
    for path in &found.unreadable {
        failed = true;
        out.push_str(&format!(
            "Couldn't read {}; whatever it installed was left in place.\n",
            path.display()
        ));
    }
    let mut kept_reported: Vec<(String, PathBuf)> = Vec::new();
    for (h, r, err) in &kept {
        if !kept_reported.iter().any(|(kh, kr)| kh == h && kr == r) {
            kept_reported.push((h.clone(), r.clone()));
            rows.push(disconnect_row(h, label(h), "failed", "kept", 0, Some(err)));
        }
    }
    let specs: Vec<Spec> = found
        .committed
        .into_iter()
        .filter(|s| matches_only(&s.harness))
        .filter(|s| !kept.iter().any(|(h, r, _)| *h == s.harness && *r == s.root))
        .collect();
    let mut cleanup_roots: Vec<(String, PathBuf)> = Vec::new();

    // A rolled-back first connect has no journal left, but may have added the MCP
    // server and Loop's record: stop the waking and handle or report the server.
    for spec in rolled_back {
        if specs
            .iter()
            .any(|s| s.harness == spec.harness && s.root == spec.root)
        {
            continue;
        }
        cleanup_roots.push((spec.harness.clone(), spec.root.clone()));
        let lbl = label(&spec.harness);
        let mut row_err: Option<String> = None;
        match forget_account(&support, &spec.harness, &spec.root) {
            Ok(()) => {
                disconnected_any = true;
                out.push_str(&format!(
                    "{lbl}: an earlier connect that stopped part way was rolled back.\n"
                ));
            }
            Err(e) => {
                failed = true;
                let msg = format!("couldn't stop Loop waking it: {e}");
                out.push_str(&format!("{lbl}: {msg}\n"));
                row_err = Some(msg);
            }
        }
        let (mcp_state, mcp_err) = handle_mcp_after_disconnect(
            io,
            &home,
            &support,
            spec,
            remove_mcp,
            row_err.is_none(),
            &mut out,
        );
        if let Some(e) = mcp_err {
            failed = true;
            row_err = Some(match row_err {
                Some(prev) => format!("{prev}; {e}"),
                None => e,
            });
        }
        let result = if row_err.is_some() { "failed" } else { "disconnected" };
        rows.push(disconnect_row(&spec.harness, lbl, result, mcp_state, 0, row_err.as_deref()));
    }

    let mut wake_errors: Vec<Option<String>> = Vec::with_capacity(specs.len());
    for spec in &specs {
        match forget_account(&support, &spec.harness, &spec.root) {
            Ok(()) => wake_errors.push(None),
            Err(e) => {
                failed = true;
                let msg = format!("couldn't stop Loop waking it: {e}");
                out.push_str(&format!("{}: {msg}\n", label(&spec.harness)));
                wake_errors.push(Some(msg));
            }
        }
    }
    for (spec, wake_err) in specs.iter().zip(wake_errors) {
        cleanup_roots.push((spec.harness.clone(), spec.root.clone()));
        let lbl = label(&spec.harness);
        let mut row_err = wake_err;
        let mut conflicts = 0usize;
        // The trust connect gave the hooks goes while Codex can still list them. Best
        // effort: an entry left behind names a hook that is gone, so it trusts nothing.
        if spec.harness == "codex" && !codex_trust::opted_out(io) {
            if let Some(exe) = resolve(io, "codex") {
                let _ = codex_trust::untrust(&exe, &spec.root, &commands(spec));
            }
        }
        let undo_ok = match run_spec("undo", spec) {
            Ok(result) => {
                disconnected_any = true;
                // How we build keeps its own session hook after Loop goes, if the person said yes
                // to Impeccable's lines in their agents' settings.
                if spec.harness == "claude" && impeccable_account::sign_in_recorded(io) && crate::agent_consent::allowed(&io.env) {
                    crate::claude_session::install_for(io, &spec.root);
                }
                if spec.harness == "codex" && !codex_trust::opted_out(io) {
                    // Removing Loop's groups can shift Impeccable's user-scope skill hooks
                    // (appended after Loop by install/update) to lower indices, whose Codex
                    // trust keys include the group index. Re-trust any remaining user skill
                    // hooks at their new positions so Codex doesn't prompt for review again.
                    let remaining_skill_hooks = codex_trust::user_skill_hooks(io, &spec.root);
                    if !remaining_skill_hooks.is_empty() {
                        if let Some(exe) = resolve(io, "codex") {
                            let _ = codex_trust::trust(&exe, &spec.root, &remaining_skill_hooks);
                        }
                    }
                }
                conflicts = result["conflicts"].as_array().map_or(0, Vec::len);
                match conflicts {
                    0 => out.push_str(&format!("{lbl}: disconnected.\n")),
                    kept_n => out.push_str(&format!(
                        "{lbl}: disconnected; {kept_n} hooks you changed were left in place.\n"
                    )),
                }
                true
            }
            Err((_, msg)) => {
                failed = true;
                let full = format!("hooks not removed: {msg}");
                out.push_str(&format!("{lbl}: {full}\n"));
                row_err = Some(match row_err {
                    Some(prev) => format!("{prev}; {full}"),
                    None => full,
                });
                false
            }
        };
        let (mcp_state, mcp_err) = handle_mcp_after_disconnect(
            io,
            &home,
            &support,
            spec,
            remove_mcp,
            undo_ok,
            &mut out,
        );
        if let Some(e) = mcp_err {
            failed = true;
            row_err = Some(match row_err {
                Some(prev) => format!("{prev}; {e}"),
                None => e,
            });
        }
        let result = if row_err.is_some() { "failed" } else { "disconnected" };
        rows.push(disconnect_row(
            &spec.harness,
            lbl,
            result,
            mcp_state,
            conflicts,
            row_err.as_deref(),
        ));
    }

    // When `--agent <h>` was requested and no Loop journal matched it, still
    // handle `--remove-mcp` for CLI-registered servers (e.g. an `--mcp-only`
    // install) and emit one clean per-agent JSON row — unless unreadable
    // journals already failed the run (never claim `not_connected` when a
    // broken journal might belong to `<h>`).
    if let Some(h) = only {
        if rows.is_empty() && found.unreadable.is_empty() {
            let d = description(h).unwrap();
            let lbl = d.label;
            let target = agent(io, &home, d.harness);
            if remove_mcp && matches!(d.registration, Registration::Cli { .. }) {
                let (mcp_state, mcp_err) = remove_cli_mcp(target.as_ref(), &mut out);
                if let Some(e) = mcp_err {
                    failed = true;
                    rows.push(disconnect_row(d.harness, lbl, "failed", mcp_state, 0, Some(&e)));
                } else if mcp_state == "removed" {
                    disconnected_any = true;
                    out.push_str(&format!("{lbl}: removed the {MCP_NAME} MCP server.\n"));
                    rows.push(disconnect_row(d.harness, lbl, "disconnected", mcp_state, 0, None));
                } else {
                    out.push_str(&format!("{lbl}: not connected.\n"));
                    rows.push(disconnect_row(d.harness, lbl, "not_connected", mcp_state, 0, None));
                }
            } else {
                let mcp_state = match target.as_ref().map(read_entry) {
                    Some(Entry::Absent) | None => "absent",
                    Some(Entry::Exact | Entry::Ours(_) | Entry::Other(_) | Entry::Invalid { .. }) => "kept",
                };
                out.push_str(&format!("{lbl}: not connected.\n"));
                rows.push(disconnect_row(d.harness, lbl, "not_connected", mcp_state, 0, None));
            }
        }
    } else if remove_mcp {
        // Unscoped `loop disconnect --remove-mcp`: also remove CLI-registered
        // Impeccable MCP servers that have no Loop journal (e.g. after
        // `connect --mcp-only`, a prior plain disconnect, or a retry after MCP
        // removal failed once the journal was already undone).
        for d in AGENTS {
            if !matches!(d.registration, Registration::Cli { .. }) {
                continue;
            }
            if rows.iter().any(|r| r["agent"] == d.harness) {
                continue;
            }
            let Some(target) = agent(io, &home, d.harness) else {
                continue;
            };
            if !matches!(read_entry(&target), Entry::Exact | Entry::Ours(_)) {
                continue;
            }
            let (mcp_state, mcp_err) = remove_cli_mcp(Some(&target), &mut out);
            if let Some(e) = mcp_err {
                failed = true;
                rows.push(disconnect_row(d.harness, d.label, "failed", mcp_state, 0, Some(&e)));
            } else if mcp_state == "removed" {
                disconnected_any = true;
                out.push_str(&format!("{}: removed the {MCP_NAME} MCP server.\n", d.label));
                rows.push(disconnect_row(d.harness, d.label, "disconnected", mcp_state, 0, None));
            }
        }
    }

    if let Err(e) = cleanup_rule_paths_scoped(&support, new_files, only, &cleanup_roots) {
        failed = true;
        out.push_str(&format!("Couldn't clean up rule files: {e}\n"));
    }

    if out.is_empty() {
        out.push_str("Nothing to disconnect.\n");
        if let Some(hint) = legacy_isolated_journal_hint(io, &home) {
            out.push_str(&hint);
        }
    }
    if failed {
        let err = out.trim_end().to_string();
        return (
            Err(err.clone()),
            json!({ "ok": false, "error": err, "agents": rows }),
            false,
        );
    }
    if disconnected_any && !other_committed_exists {
        tell_how_we_build(io, false);
    }
    (Ok(out), json!({ "ok": true, "agents": rows }), true)
}

fn disconnect_row(
    harness: &str,
    label: &str,
    result: &str,
    mcp: &str,
    conflicts: usize,
    error: Option<&str>,
) -> Value {
    let mut row = json!({
        "agent": harness,
        "label": label,
        "result": result,
        "mcp": mcp,
        "conflicts": conflicts,
    });
    if let Some(e) = error {
        row["error"] = json!(e);
    }
    row
}

/// Inspect or remove a harness's MCP registration after its Loop journal is
/// undone. Journal-owned harnesses already undo MCP via the journal; CLI-owned
/// harnesses (`claude`, `codex`) run `mcp remove` only when `remove_mcp` is
/// true AND `read_entry` is `Entry::Exact` or `Entry::Ours(_)`, never removing
/// a user's unrelated custom server.
fn handle_mcp_after_disconnect(
    io: &Io,
    home: &Path,
    support: &Path,
    spec: &Spec,
    remove_mcp: bool,
    undo_ok: bool,
    out: &mut String,
) -> (&'static str, Option<String>) {
    let d = description(&spec.harness).unwrap();
    let target = recorded_target(support, &spec.harness, &spec.root)
        .map(|mut a| {
            a.executable = resolve(io, &spec.harness);
            a
        })
        .or_else(|| agent(io, home, d.harness));
    if matches!(d.registration, Registration::Journal) {
        if !undo_ok {
            return (if spec.mcp_entries.is_empty() { "kept" } else { "failed" }, None);
        }
        let state = match target.as_ref().map(read_entry) {
            Some(Entry::Absent) | None => {
                if spec.mcp_entries.is_empty() { "absent" } else { "removed" }
            }
            Some(Entry::Exact | Entry::Ours(_) | Entry::Other(_) | Entry::Invalid { .. }) => "kept",
        };
        return (state, None);
    }
    if remove_mcp {
        let (state, err) = remove_cli_mcp(target.as_ref(), out);
        if state == "removed" {
            out.push_str(&format!("  Removed its {MCP_NAME} MCP server.\n"));
        }
        return (state, err);
    }
    out.push_str(&mcp_stays(support, spec));
    let state = match target.as_ref().map(read_entry) {
        Some(Entry::Absent) | None => "absent",
        Some(Entry::Exact | Entry::Ours(_) | Entry::Other(_) | Entry::Invalid { .. }) => "kept",
    };
    (state, None)
}

/// Remove a CLI-registered Impeccable MCP server (`claude`, `codex`) ONLY when
/// `read_entry` confirms the entry belongs to Impeccable (`Exact` or `Ours`).
/// Unrelated user entries (`Other`) and unreadable configs (`Invalid`) are left
/// untouched and reported as `kept`.
fn remove_cli_mcp(agent: Option<&Agent>, out: &mut String) -> (&'static str, Option<String>) {
    let Some(agent) = agent else {
        return ("absent", None);
    };
    match read_entry(agent) {
        Entry::Absent => ("absent", None),
        Entry::Other(why) => {
            out.push_str(&format!(
                "  Left the {MCP_NAME} MCP server in {} untouched because it isn't Impeccable's ({why}).\n",
                agent.mcp_file.display()
            ));
            ("kept", None)
        }
        Entry::Invalid { why, .. } => {
            out.push_str(&format!(
                "  Left {} untouched ({why}).\n",
                agent.mcp_file.display()
            ));
            ("kept", None)
        }
        Entry::Exact | Entry::Ours(_) => {
            if agent.executable.is_none() {
                let err = format!(
                    "couldn't remove the {MCP_NAME} MCP server: {} isn't on PATH. To remove it: {}",
                    agent.description.binary,
                    remove_command(agent)
                );
                out.push_str(&format!("  {err}\n"));
                return ("failed", Some(err));
            }
            let ran = run_cli(agent, &agent.description.arguments(remove_args(agent)));
            match read_entry(agent) {
                Entry::Absent => ("removed", None),
                _ => {
                    let err = ran.err().unwrap_or_else(|| {
                        format!(
                            "couldn't remove the {MCP_NAME} MCP server from {}",
                            agent.mcp_file.display()
                        )
                    });
                    out.push_str(&format!("  {err}\n"));
                    ("failed", Some(err))
                }
            }
        }
    }
}

/// Read-only upgrade hint when an isolated `IMPECCABLE_HOME` finds no journals in its own
/// `<IMPECCABLE_HOME>/agents` folder: earlier CLI versions wrote journals for redirected
/// profiles into `~/.impeccable/agents`, so surface any redirected Loop journals there
/// without mutating `~/.impeccable/agents` or real default-home installations.
fn legacy_isolated_journal_hint(io: &Io, home: &Path) -> Option<String> {
    if !crate::install_sign_in::own_home(&io.env) {
        return None;
    }
    if io.env("IMPECCABLE_AGENTS_HOME").is_some_and(|v| !v.is_empty()) {
        return None;
    }
    let legacy_dir = home.join(".impeccable/agents");
    let found = installed_specs_in(&legacy_dir, OWNER).ok()?;
    let default_roots: Vec<PathBuf> = AGENTS
        .iter()
        .map(|d| {
            let p = home.join(d.root);
            fs::canonicalize(&p).unwrap_or(p)
        })
        .collect();
    let mut legacy_redirected: Vec<String> = found
        .committed
        .iter()
        .chain(&found.pending)
        .filter(|s| {
            let canon = fs::canonicalize(&s.root).unwrap_or_else(|_| s.root.clone());
            !default_roots.contains(&canon)
        })
        .map(|s| format!("{} ({})", label(&s.harness), s.root.display()))
        .collect();
    legacy_redirected.sort();
    legacy_redirected.dedup();
    if legacy_redirected.is_empty() {
        return None;
    }
    let undo_cmd = impeccable_account::cli_command(&io.env, "agents undo");
    let disconnect_cmd = impeccable_account::cli_command(&io.env, "loop disconnect");
    Some(format!(
        "Earlier connections for redirected profiles were recorded in {}: {}.\nTo remove them without affecting default-home connections, undo each profile with IMPECCABLE_AGENTS_HOME={} {undo_cmd}, or run IMPECCABLE_AGENTS_HOME={} {disconnect_cmd} to remove every journal stored there.\n",
        tilde(home, &legacy_dir),
        legacy_redirected.join(", "),
        legacy_dir.display(),
        legacy_dir.display(),
    ))
}

/// The Loop step on the person's own How we build follows a connect or disconnect here, so the page,
/// which is the only writer of the switches, never takes the Loop line back (REN-2877). Best effort:
/// signed out or unreachable changes nothing; the refresh keeps the line while Loop is connected.
fn tell_how_we_build(io: &Io, on: bool) {
    if let Some(mut link) = impeccable_account::switches::Link::open(io) {
        let _ = link.set_one("loop", on);
    }
}

/// The line saying where `spec`'s MCP server stays and the exact command to remove it,
/// or nothing when connect recorded no target or the server is already gone.
fn mcp_stays(support: &Path, spec: &Spec) -> String {
    if matches!(description(&spec.harness).unwrap().registration, Registration::Journal) {
        return String::new();
    }
    match recorded_target(support, &spec.harness, &spec.root) {
        Some(agent) if matches!(read_entry(&agent), Entry::Exact | Entry::Ours(_) | Entry::Other(_)) => format!(
            "  Its {MCP_NAME} MCP server stays in {}. To remove it: {}\n",
            agent.mcp_file.display(),
            remove_command(&agent)
        ),
        _ => String::new(),
    }
}

/// Path to Loop's `loop-hook` helper inside whichever Applications folder holds Loop
/// (`~/Applications` or `/Applications`), falling back to `~/Applications` for error messages.
fn loop_helper(io: &Io, home: &Path) -> PathBuf {
    crate::loop_install::installed_app(io)
        .unwrap_or_else(|| home.join(APP))
        .join(HELPER)
}

/// Why connect can't go on without Loop's helper. When agents are already connected,
/// their hooks call that path and stop waking without an error, so say so.
fn missing_loop(helper: &Path, env: &std::collections::HashMap<String, String>) -> String {
    let install_cmd = impeccable_account::cli_command(env, "loop install");
    let connect_cmd = impeccable_account::cli_command(env, "loop connect");
    let connected = installed_specs(OWNER).is_ok_and(|found| !found.committed.is_empty());
    if connected {
        format!(
            "Loop's hooks point at a Loop that isn't there: {} is missing, so your agents' sessions won't wake. Put Impeccable Loop.app in /Applications or ~/Applications (or run {install_cmd}), then run {connect_cmd} again.",
            helper.display()
        )
    } else {
        format!(
            "Impeccable Loop isn't installed in /Applications or ~/Applications, or is too old to connect agents. Run {install_cmd} first."
        )
    }
}

fn home(io: &Io) -> Result<PathBuf> {
    // The engine's one reading of home: USERPROFILE first on Windows, HOME elsewhere.
    io.home()
        .filter(|h| h.is_absolute())
        .ok_or_else(|| "HOME is not set to an absolute path.".into())
}

/// The agent as connect configures it today, if its CLI is found.
/// A test must never reach a person's real agent configuration (4 Dec: an in-process unit
/// test's agent CLI inherited the real HOME and rewrote ~/.claude.json). The real home is the
/// test process's own HOME in a unit test, and `IMPECCABLE_TEST_REAL_HOME` for the binary
/// under an integration test; neither exists in a person's run, where this does nothing.
fn test_guard(io: &Io, paths: &[&Path]) {
    let real = if cfg!(test) { std::env::var("HOME").ok() } else { io.env(TEST_REAL_HOME).map(str::to_string) };
    let Some(real) = real.filter(|r| !r.is_empty()).map(PathBuf::from) else { return };
    // The agent's CLI inherits this process's HOME, whatever the Io says.
    let inherited = std::env::var_os("HOME").map(PathBuf::from);
    for p in paths.iter().map(|p| p.to_path_buf()).chain(inherited) {
        assert!(!p.starts_with(&real), "test guard: agent configuration at {} is under the real home {}", p.display(), real.display());
    }
}

const TEST_REAL_HOME: &str = "IMPECCABLE_TEST_REAL_HOME";

fn cursor_app_present(app_roots: &[PathBuf], cursor_root: &Path) -> bool {
    cursor_root.is_dir()
        || app_roots.iter().any(|base| CURSOR_APP_BUNDLES.iter().any(|bundle| base.join(bundle).is_dir()))
}

fn canonical_target(path: &Path) -> PathBuf {
    if let Ok(canon) = fs::canonicalize(path) {
        return canon;
    }
    let mut tail = Vec::new();
    let mut cursor = path;
    while let (Some(name), Some(parent)) = (cursor.file_name(), cursor.parent()) {
        tail.push(name.to_os_string());
        if let Ok(canon) = fs::canonicalize(parent) {
            let mut out = canon;
            for part in tail.into_iter().rev() {
                out.push(part);
            }
            return out;
        }
        cursor = parent;
    }
    path.to_path_buf()
}

fn agent(io: &Io, home: &Path, harness: &'static str) -> Option<Agent> {
    let d = description(harness)?;
    // A relative folder means what it means to the agent started from here: resolved
    // against this directory, never dropped (that would connect the default account).
    let var = |name: &str| {
        io.env(name)
            .filter(|v| !v.is_empty())
            .map(|v| {
                io.cwd
                    .join(v)
                    .components()
                    .filter(|c| !matches!(c, std::path::Component::CurDir))
                    .collect::<PathBuf>()
            })
    };
    let custom = d.root_env.and_then(var);
    let root = custom.as_ref().map(|p| d.root_env_suffix.map_or_else(|| p.clone(), |suffix| p.join(suffix)))
        .unwrap_or_else(|| home.join(d.root));
    let mcp_root = if d.mcp_in_home { custom.as_deref().unwrap_or(home) } else { &root };
    let mcp_file = mcp_root.join(d.mcp_file);
    // Isolated IMPECCABLE_HOME: never touch unredirected or default-HOME agent config dirs
    // (~/.cursor, ~/.gemini, ~/.claude, ~/.codex, etc.) or default MCP files (e.g. ~/.claude.json
    // when CLAUDE_CONFIG_DIR=$HOME). Only harnesses explicitly redirected away from HOME are seen.
    if crate::install_sign_in::own_home(&io.env) {
        let default_root = home.join(d.root);
        let default_mcp = if d.mcp_in_home {
            home.join(d.mcp_file)
        } else {
            default_root.join(d.mcp_file)
        };
        let same_as_default = custom.is_none()
            || root == default_root
            || canonical_target(&root) == canonical_target(&default_root)
            || mcp_file == default_mcp
            || canonical_target(&mcp_file) == canonical_target(&default_mcp);
        if same_as_default {
            return None;
        }
    }
    let executable = match resolve(io, harness) {
        Some(exe) => Some(exe),
        None if harness == "cursor" && io.env(d.bin_env).is_none_or(str::is_empty) => {
            let mut app_roots = vec![home.to_path_buf()];
            if !cfg!(test) && io.env(TEST_REAL_HOME).is_none() {
                app_roots.push(PathBuf::from("/"));
            }
            if !cursor_app_present(&app_roots, &root) {
                return None;
            }
            None
        }
        None => return None,
    };
    test_guard(io, &[&root, &mcp_file]);
    Some(Agent {
        description: d, harness: d.harness, executable,
        mcp_file,
        env: d.root_env.map(|name| (name, d.root_env_suffix.map_or_else(|| root.clone(), |_| root.parent().unwrap().to_path_buf()))).filter(|_| !d.mcp_in_home || custom.is_some()),
        root,
    })
}

/// Where a recorded installation's MCP server lives, from connect's note (exact, as
/// connect saw it), for the message disconnect prints. No CLI is run from this.
fn recorded_target(support: &Path, harness: &str, root: &Path) -> Option<Agent> {
    let note = read_json(&support.join(TARGETS))?;
    let entry = &note["targets"][format!("{harness}:{}", root.display())];
    let mcp_file = PathBuf::from(entry["file"].as_str()?);
    let d = description(harness)?;
    let env = entry["env"].as_array().and_then(|kv| {
        let observed = kv.first()?.as_str()?;
        let name = d.root_env.filter(|name| observed == *name)?;
        Some((name, PathBuf::from(kv.get(1)?.as_str()?)))
    });
    Some(Agent {
        description: d, harness: d.harness,
        executable: None,
        root: root.to_path_buf(),
        mcp_file,
        env,
    })
}

fn note_target(support: &Path, agent: &Agent) -> Result<()> {
    let mut note = read_json(&support.join(TARGETS)).unwrap_or_else(|| json!({}));
    if !note["targets"].is_object() {
        note["targets"] = json!({});
    }
    note["targets"][format!("{}:{}", agent.harness, agent.root.display())] = json!({
        "file": agent.mcp_file.display().to_string(),
        "env": agent.env.as_ref().map(|(k, v)| json!([k, v.display().to_string()])),
    });
    publish(support, TARGETS, &note)
}

/// The agent's CLI, resolved once: the engine's override variable, else the first
/// executable regular file named for it in an absolute PATH entry (relative entries such
/// as `.` are skipped).
fn resolve(io: &Io, harness: &str) -> Option<PathBuf> {
    let d = description(harness)?;
    let (over, binary) = (d.bin_env, d.binary);
    if let Some(path) = io.env(over).filter(|v| !v.is_empty()) {
        let p = PathBuf::from(path);
        return runnable(&p).then_some(p);
    }
    // Windows finds a CLI by its extension (npm installs `claude.cmd`), and separates
    // PATH entries with `;`, which split_paths knows.
    let names: &[&str] = if cfg!(windows) { &[".exe", ".cmd", ".bat"] } else { &[""] };
    let on_path = io.env("PATH").and_then(|path| {
        std::env::split_paths(path)
            .filter(|d| d.is_absolute())
            .flat_map(|d| names.iter().map(move |ext| d.join(format!("{binary}{ext}"))))
            .find(|p| runnable(p))
    });
    // Antigravity installed as an app alone has no `agy`: Loop wakes its live conversations
    // through the app's own server (ended ones then come back closed).
    on_path.or_else(|| {
        (harness == "antigravity").then(|| {
            let home = io.home().filter(|h| h.is_absolute());
            [home, Some(PathBuf::from("/"))].into_iter().flatten().map(|base| base.join(ANTIGRAVITY_APP_SERVER)).find(|p| runnable(p))
        })?
    })
}

fn runnable(p: &Path) -> bool {
    p.is_absolute()
        && fs::metadata(p).is_ok_and(|m| {
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                m.is_file() && m.permissions().mode() & 0o111 != 0
            }
            #[cfg(not(unix))]
            {
                m.is_file()
            }
        })
}

enum Entry {
    Absent,
    /// Exactly the entry connect writes, and nothing else.
    Exact,
    /// An earlier entry of connect's own (the web server, or the local one for another account
    /// or launcher), as read: connect replaces it.
    Ours(Value),
    /// Something else under that name in a readable config file.
    Other(String),
    /// The config file itself couldn't be read or parsed (never overwritten).
    Invalid {
        why: String,
        recoverable_by_backup: bool,
    },
}

/// The agent's global `impeccable` MCP entry, read from its own file (never through the
/// CLI, whose view merges in project settings and leaves fields out).
fn read_entry(agent: &Agent) -> Entry {
    let bytes = match fs::read(&agent.mcp_file) {
        Ok(b) => b,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Entry::Absent,
        Err(e) => {
            return Entry::Invalid {
                why: format!("couldn't be read ({e})"),
                recoverable_by_backup: false,
            };
        }
    };
    if impeccable_common::jsonc::is_blank_bytes(&bytes) {
        return Entry::Absent;
    }
    let Ok(raw) = std::str::from_utf8(&bytes) else {
        return Entry::Invalid {
            why: "isn't valid UTF-8".into(),
            recoverable_by_backup: true,
        };
    };
    let text = impeccable_common::jsonc::strip_bom(raw);
    let found = match agent.description.mcp_format {
        McpFormat::Json { section, jsonc } => {
            let v = if jsonc {
                let Ok((stripped, _)) = impeccable_common::jsonc::strip_jsonc(text) else {
                    return Entry::Invalid {
                        why: "isn't valid JSON".into(),
                        recoverable_by_backup: true,
                    };
                };
                if stripped.trim().is_empty() {
                    return Entry::Absent;
                }
                let Ok(v) = serde_json::from_str::<Value>(&stripped) else {
                    return Entry::Invalid {
                        why: "isn't valid JSON".into(),
                        recoverable_by_backup: true,
                    };
                };
                v
            } else {
                let Ok(v) = serde_json::from_str::<Value>(text) else {
                    return Entry::Invalid {
                        why: "isn't valid JSON".into(),
                        recoverable_by_backup: true,
                    };
                };
                v
            };
            if !v.is_object() {
                return Entry::Invalid {
                    why: "isn't a JSON object".into(),
                    recoverable_by_backup: true,
                };
            }
            if v.get(section).is_some_and(|s| !s.is_object()) {
                return Entry::Invalid {
                    why: format!("{section} isn't a JSON object"),
                    recoverable_by_backup: true,
                };
            }
            match v.get(section).and_then(|s| s.get(MCP_NAME)) {
                None => return Entry::Absent,
                Some(e) => e.clone(),
            }
        }
        McpFormat::Toml => {
            let Ok(doc) = text.parse::<toml_edit::DocumentMut>() else {
                return Entry::Invalid {
                    why: "isn't valid TOML".into(),
                    recoverable_by_backup: true,
                };
            };
            if doc.get("mcp_servers").is_some_and(|s| !s.is_table_like()) {
                return Entry::Invalid {
                    why: "mcp_servers isn't a TOML table".into(),
                    recoverable_by_backup: true,
                };
            }
            let Some(entry) = doc.get("mcp_servers").and_then(|s| s.get(MCP_NAME)) else {
                return Entry::Absent;
            };
            match toml_entry(entry) {
                Some(v) => v,
                None => return Entry::Other("its settings differ".into()),
            }
        }
    };
    if found == agent.description.mcp_entry() {
        Entry::Exact
    } else if ours(&found) {
        Entry::Ours(found)
    } else {
        Entry::Other("its settings differ".into())
    }
}

/// A Codex server table as the JSON keys connect compares: `url`, or `command`, `args` and `env`.
/// The approval mode is connect's own (through the engine's mcp_approvals), so it's left out.
/// None for any other key or type.
fn toml_entry(item: &toml_edit::Item) -> Option<Value> {
    let table = item.as_table_like()?;
    let mut out = serde_json::Map::new();
    for (key, value) in table.iter() {
        let v = match key {
            "default_tools_approval_mode" => continue,
            "url" | "command" => json!(value.as_str()?),
            "args" => json!(value.as_array()?.iter().map(|a| a.as_str()).collect::<Option<Vec<_>>>()?),
            "env" => {
                let env = value.as_table_like()?;
                Value::Object(env.iter().map(|(k, v)| Some((k.to_string(), json!(v.as_str()?)))).collect::<Option<_>>()?)
            }
            _ => return None,
        };
        out.insert(key.into(), v);
    }
    Some(Value::Object(out))
}

/// An entry connect wrote before: the web server, or a local server running `impeccable mcp`
/// (the launcher, the engine, or `npx impeccable mcp`).
fn ours(entry: &Value) -> bool {
    if let Some(url) = entry["url"].as_str() {
        return WEB_MCP.contains(&url);
    }
    let (command, args): (Option<&str>, Vec<&str>) = match &entry["command"] {
        Value::String(c) => (Some(c), entry["args"].as_array().into_iter().flatten().filter_map(Value::as_str).collect()),
        Value::Array(a) => (a.first().and_then(Value::as_str), a.iter().skip(1).filter_map(Value::as_str).collect()),
        _ => (None, vec![]),
    };
    let Some(command) = command else { return false };
    let name = Path::new(command).file_name().and_then(|n| n.to_str()).unwrap_or(command);
    args.last() == Some(&"mcp")
        && (name.starts_with("impeccable") || name == "mcp" || args.iter().any(|a| a.starts_with("impeccable")))
}

/// The agent's CLI with exactly the configuration selection connect saw, run outside
/// any project so project settings play no part.
fn cli(executable: &Path, agent: &Agent, args: &[&str]) -> Command {
    let mut cmd = Command::new(executable);
    cmd.args(args).stdin(Stdio::null());
    match &agent.env {
        Some((k, v)) => {
            // An agent installed but never run has no home yet, and Codex refuses a CODEX_HOME
            // that isn't there. A failure here shows as the agent's own refusal.
            let _ = std::fs::create_dir_all(v);
            cmd.env(k, v);
        }
        None => {
            if let Some(name) = agent.description.root_env { cmd.env_remove(name); }
        }
    }
    if agent.root.is_dir() {
        cmd.current_dir(&agent.root);
    }
    cmd
}

/// Run the description's approval command after the MCP entry is in place (when a CLI is present).
fn post_add(agent: &Agent) -> Result<()> {
    let args = agent.description.post_add;
    if args.is_empty() { return Ok(()); }
    let Some(exe) = agent.executable.as_deref() else { return Ok(()); };
    let out = cli(exe, agent, args).output().map_err(|e| e.to_string())?;
    if out.status.success() { Ok(()) } else { Err(format!("{} refused to enable impeccable.", agent.description.label)) }
}

/// One `mcp add` or `mcp remove` through the agent's CLI, bounded so it can't hang connect.
/// The agent's own messages ("Added global MCP server…", "File modified: …") are kept out of
/// connect's output, which says the outcome itself; a refusal ends with the agent's last line.
fn run_cli(agent: &Agent, args: &[String]) -> Result<()> {
    let Some(exe) = agent.executable.as_deref() else {
        return Err(format!("{} CLI is not installed.", agent.description.label));
    };
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0);
    let log_path = std::env::temp_dir().join(format!("impeccable-connect-{}-{nanos}.log", std::process::id()));
    let log = std::fs::File::create(&log_path).map_err(|e| e.to_string())?;
    let spawned = cli(exe, agent, &args)
        .stdout(log.try_clone().map_err(|e| e.to_string())?)
        .stderr(log)
        .spawn();
    let said = || {
        let text = std::fs::read_to_string(&log_path).unwrap_or_default();
        let _ = std::fs::remove_file(&log_path);
        text.lines().rev().map(str::trim).find(|l| !l.is_empty()).map(|l| format!(": {l}")).unwrap_or_default()
    };
    let mut child = match spawned {
        Ok(child) => child,
        Err(e) => {
            said();
            return Err(e.to_string());
        }
    };
    let deadline = Instant::now() + ADD_WAIT;
    loop {
        if let Some(status) = child.try_wait().map_err(|e| e.to_string())? {
            let last = said();
            return if status.success() {
                Ok(())
            } else {
                Err(format!("{} refused to change its MCP server{last}", agent.description.binary))
            };
        }
        if Instant::now() >= deadline {
            let _ = child.kill();
            let _ = child.wait();
            said();
            return Err(format!("{} took too long to change its MCP server", agent.description.binary));
        }
        std::thread::sleep(Duration::from_millis(100));
    }
}

/// The command a person runs to remove the server, with the exact configuration
/// selection connect used (Claude's default account: the variable unset).
fn remove_command(agent: &Agent) -> String {
    let remove = remove_args(agent);
    let env = match &agent.env {
        Some((k, v)) => format!("{k}={} ", quote(v)),
        None => agent.description.root_env.map_or(String::new(), |name| format!("env -u {name} ")),
    };
    format!("{env}{} {}", agent.description.binary, agent.description.arguments(remove).join(" "))
}

fn quote(path: &Path) -> String {
    format!("'{}'", path.display().to_string().replace('\'', r"'\''"))
}

/// The CFBundleShortVersionString of the Loop that owns `helper`
/// (…/Contents/MacOS/loop-hook). None when it can't be read.
fn bundle_version(helper: &Path) -> Option<String> {
    let plist = helper.parent()?.parent()?.join("Info.plist");
    Command::new("/usr/bin/plutil")
        .args(["-extract", "CFBundleShortVersionString", "raw", "-o", "-"])
        .arg(plist)
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .ok()
        .filter(|o| o.status.success())
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
}

/// The first Loop whose own reading of the hooks (its Settings and first-run panel)
/// accepts the guarded command below. An older Loop would read guarded hooks as missing,
/// so it keeps the plain command.
const GUARDED_SINCE: semver::Version = semver::Version::new(0, 1, 3);

/// A quarantine flags field (the xattr's first `;`-separated part, four hex digits) with
/// 0x40, the person's approval, clear: macOS would refuse to run the helper.
const UNAPPROVED: &str = "^[0-9a-fA-F]{2}[0-389abAB][0-9a-fA-F];";

/// Whether macOS will refuse to run `helper`: it carries a quarantine flag the person never
/// approved. Loop is signed but not notarized, so it runs only without one. Read with
/// getxattr, no process; the same test as the guarded hook command's.
pub(crate) fn blocked(helper: &Path) -> bool {
    quarantine(helper).is_some_and(|q| {
        let flags = q.split(';').next().unwrap_or_default();
        flags.len() == 4 && u16::from_str_radix(flags, 16).is_ok_and(|f| f & 0x40 == 0)
    })
}

#[cfg(target_os = "macos")]
fn quarantine(path: &Path) -> Option<String> {
    use std::os::unix::ffi::OsStrExt;
    let path = std::ffi::CString::new(path.as_os_str().as_bytes()).ok()?;
    let mut buf = [0u8; 256];
    // SAFETY: both strings are NUL-terminated and buf is as long as the size passed.
    let n = unsafe {
        libc::getxattr(
            path.as_ptr(),
            c"com.apple.quarantine".as_ptr(),
            buf.as_mut_ptr().cast(),
            buf.len(),
            0,
            0,
        )
    };
    (n >= 0).then(|| String::from_utf8_lossy(&buf[..n as usize]).into_owned())
}

#[cfg(not(target_os = "macos"))]
fn quarantine(_: &Path) -> Option<String> {
    None
}

/// An explicit MCP-only installation: no Loop helper, approvals, hooks or rule.
fn mcp_spec(agent: &Agent) -> Spec {
    Spec {
        version: 1, owner: OWNER.into(), harness: agent.harness.into(), root: agent.root.clone(),
        hooks: vec![], wake_plugin: None, mcp_servers: vec![], mcp_approvals: vec![], instruction: None,
        mcp_entries: journal_entries(agent),
    }
}

fn journal_entries(agent: &Agent) -> std::collections::BTreeMap<String, Value> {
    match agent.description.registration {
        Registration::Journal if manual_mcp(agent).is_none() => [(MCP_NAME.into(), agent.description.mcp_entry())].into(),
        _ => Default::default(),
    }
}

/// What `--mcp-only` applies for a journal-owned server: the installation connect already
/// made for this folder with its server brought up to date, so its hooks stay, or the server
/// alone.
fn journal_spec(agent: &Agent) -> Spec {
    let installed = installed_specs(OWNER).ok().and_then(|found| {
        found.committed.into_iter().find(|s| s.harness == agent.harness && s.root == agent.root)
    });
    match installed {
        Some(spec) => Spec { mcp_entries: journal_entries(agent), ..spec },
        None => mcp_spec(agent),
    }
}

fn hook_file(harness: &str, root: &Path) -> Option<PathBuf> {
    match harness {
        "claude" => Some(root.join("settings.json")),
        "codex" | "cursor" => Some(root.join("hooks.json")),
        "antigravity" => Some(root.join("config/hooks.json")),
        _ => None,
    }
}

fn hooks_key(harness: &str) -> &'static str {
    if harness == "antigravity" { OWNER } else { "hooks" }
}

/// Takes the hand-written forms of Loop's hooks out of the agent's hook file: the helper
/// run directly with quoted arguments (`'<helper>' 'claude' 'register'`), or the older
/// `needs-you-hook.mjs` script, for this agent and one of connect's kinds. When
/// `keep_written` is true (called after `apply`), commands in `spec.hooks` are kept; when
/// false (called before a fresh `apply`), matching `spec.hooks` commands are stripped too so
/// they are not absorbed into the journal baseline and left behind on disconnect. Returns
/// the rewritten bytes when the file changed. Nothing else is touched: another agent's
/// hooks, other kinds and every other command stay.
fn drop_legacy_hooks(agent: &Agent, helper: &Path, spec: &Spec, keep_written: bool) -> Result<Option<Vec<u8>>> {
    let Some(file) = hook_file(agent.harness, &agent.root) else {
        return Ok(None);
    };
    let Ok(bytes) = fs::read(&file) else { return Ok(None) };
    let Ok(mut doc) = serde_json::from_slice::<Value>(&bytes) else { return Ok(None) };
    let key = hooks_key(agent.harness);
    let kinds: Vec<&str> = agent.description.hooks.iter().map(|h| h.kind).collect();
    let written: Vec<&str> = if keep_written {
        spec.hooks.iter().map(|h| h.command.as_str()).collect()
    } else {
        Vec::new()
    };
    let legacy = |c: &str| !written.contains(&c) && legacy_hook(c, helper, agent.harness, &kinds);
    let mut removed = 0;
    for entries in doc.get_mut(key).and_then(Value::as_object_mut).into_iter().flat_map(|e| e.values_mut()).filter_map(Value::as_array_mut) {
        entries.retain_mut(|entry| {
            if let Some(c) = entry.get("command").and_then(Value::as_str) {
                let keep = !legacy(c);
                removed += usize::from(!keep);
                return keep;
            }
            let Some(commands) = entry.get_mut("hooks").and_then(Value::as_array_mut) else { return true };
            let before = commands.len();
            commands.retain(|h| !h.get("command").and_then(Value::as_str).is_some_and(legacy));
            removed += before - commands.len();
            before == 0 || !commands.is_empty()
        });
    }
    if let Some(map) = doc.get_mut(key).and_then(Value::as_object_mut) {
        map.retain(|_, v| !v.as_array().is_some_and(Vec::is_empty));
    }
    if removed == 0 {
        return Ok(None);
    }
    let mut out = serde_json::to_vec_pretty(&doc).map_err(|e| e.to_string())?;
    out.push(b'\n');
    write_through(&file, &out)?;
    Ok(Some(out))
}

/// Whether `command` is a hand-written form of one of connect's hooks for `harness`: the helper
/// with the agent and a kind as its only arguments (plain, or after a guard's `|| exec`), or
/// `<node> …/needs-you-hook.mjs <agent> <state folder> <kind>`.
fn legacy_hook(command: &str, helper: &Path, harness: &str, kinds: &[&str]) -> bool {
    let tail = command.rsplit_once("|| exec ").map_or(command, |(_, t)| t);
    let words = shell_words(tail);
    let helper = helper.to_string_lossy();
    match words.as_slice() {
        [h, a, k] => is_loop_helper(h, &helper) && a == harness && kinds.contains(&k.as_str()),
        [_, script, a, _, k] => script.ends_with("/needs-you-hook.mjs") && a == harness && kinds.contains(&k.as_str()),
        _ => false,
    }
}

fn is_loop_helper(path: &str, helper: &str) -> bool {
    path == helper || path.ends_with("/Impeccable Loop.app/Contents/MacOS/loop-hook")
}

fn command_uses_helper(command: &str, helper_s: &str) -> bool {
    let tail = command.rsplit_once("|| exec ").map_or(command, |(_, t)| t);
    match shell_words(tail).as_slice() {
        [cmd, ..] if cmd.ends_with("/Impeccable Loop.app/Contents/MacOS/loop-hook") => {
            cmd == helper_s
        }
        _ => true,
    }
}

/// Whether every Loop hook (and wake plugin) saved in `s` points at the currently selected `helper`
/// rather than a moved copy of `Impeccable Loop.app`.
fn spec_uses_helper(s: &Spec, helper: &Path) -> bool {
    let helper_s = helper.to_string_lossy();
    let hooks_ok = s.hooks.iter().all(|h| command_uses_helper(&h.command, helper_s.as_ref()));
    let plugin_ok = s.wake_plugin.as_deref().is_none_or(|p| {
        match p
            .lines()
            .find_map(|l| l.trim().strip_prefix("const COMMAND = ")?.strip_suffix(';'))
            .and_then(|lit| serde_json::from_str::<String>(lit).ok())
        {
            Some(cmd) => command_uses_helper(&cmd, helper_s.as_ref()),
            None => !p.contains("/Impeccable Loop.app/Contents/MacOS/loop-hook") || p.contains(helper_s.as_ref()),
        }
    });
    hooks_ok && plugin_ok
}

fn loop_hook_kind(command: &str, helper: &str, harness: &str, exact_helper: bool) -> Option<String> {
    let tail = command.rsplit_once("|| exec ").map_or(command, |(_, t)| t);
    let words = shell_words(tail);
    match words.as_slice() {
        [h, a, k] if a == harness && (if exact_helper { h == helper } else { is_loop_helper(h, helper) }) => {
            Some(k.clone())
        }
        [_, script, a, _, k] if !exact_helper && a == harness && script.ends_with("/needs-you-hook.mjs") => {
            Some(k.clone())
        }
        _ => None,
    }
}

/// Loop hooks currently present in `root`'s hook file for `d`, named `"<Event>:<kind>"`
/// in `d.hooks` canonical order (followed by any extra/legacy event:kind sorted).
fn existing_loop_hooks(d: &AgentDescription, root: &Path, helper: &Path) -> Vec<String> {
    existing_loop_hooks_inner(d, root, helper, false)
}

/// Like `existing_loop_hooks`, but counts only hooks whose command invokes `helper` verbatim
/// (so hooks still pointing at a moved Loop bundle are flagged as needing upgrade by `--check`).
fn existing_loop_hooks_for_helper(d: &AgentDescription, root: &Path, helper: &Path) -> Vec<String> {
    existing_loop_hooks_inner(d, root, helper, true)
}

fn existing_loop_hooks_inner(d: &AgentDescription, root: &Path, helper: &Path, exact_helper: bool) -> Vec<String> {
    let Some(file) = hook_file(d.harness, root) else {
        return Vec::new();
    };
    let Ok(bytes) = fs::read(file) else {
        return Vec::new();
    };
    let Ok(doc) = serde_json::from_slice::<Value>(&bytes) else {
        return Vec::new();
    };
    let Some(hooks) = doc.get(hooks_key(d.harness)).and_then(Value::as_object) else {
        return Vec::new();
    };
    let helper_s = helper.to_string_lossy();
    let mut found = std::collections::BTreeSet::new();
    for (event, entries) in hooks {
        for entry in entries.as_array().into_iter().flatten() {
            if let Some(c) = entry.get("command").and_then(Value::as_str) {
                if let Some(kind) = loop_hook_kind(c, &helper_s, d.harness, exact_helper) {
                    found.insert(format!("{event}:{kind}"));
                }
            }
            for h in entry.get("hooks").and_then(Value::as_array).into_iter().flatten() {
                if let Some(c) = h.get("command").and_then(Value::as_str) {
                    if let Some(kind) = loop_hook_kind(c, &helper_s, d.harness, exact_helper) {
                        found.insert(format!("{event}:{kind}"));
                    }
                }
            }
        }
    }
    let mut ordered = Vec::with_capacity(found.len());
    for h in d.hooks {
        let name = format!("{}:{}", h.event, h.kind);
        if found.remove(&name) {
            ordered.push(name);
        }
    }
    ordered.extend(found);
    ordered
}

/// Whether `root/settings.json` already carries at least one Loop hook for Claude Code.
fn has_claude_loop_hooks(root: &Path, helper: &Path) -> bool {
    description("claude").is_some_and(|d| !existing_loop_hooks(d, root, helper).is_empty())
}

/// Candidate config folders for `d` on this machine (env override, default folder,
/// committed journals, Loop's install record, and for Claude sibling `~/.claude*` dirs).
fn upgrade_candidates(
    io: &Io,
    home: &Path,
    d: &AgentDescription,
    support: &Path,
    committed: &[Spec],
) -> Vec<PathBuf> {
    let isolated = crate::install_sign_in::own_home(&io.env);
    let mut candidates = Vec::new();
    if let Some(name) = d.root_env {
        if let Some(v) = io.env(name).filter(|v| !v.is_empty()) {
            let p: PathBuf = io
                .cwd
                .join(v)
                .components()
                .filter(|c| !matches!(c, std::path::Component::CurDir))
                .collect();
            let p = d.root_env_suffix.map_or(p.clone(), |suffix| p.join(suffix));
            candidates.push(p);
        }
    }
    if !isolated {
        candidates.push(home.join(d.root));
    }
    for s in committed {
        if s.harness == d.harness {
            candidates.push(s.root.clone());
        }
    }
    if let Some(rec) = read_record(support, d.harness) {
        if let Some(dir) = rec["configDir"].as_str() {
            candidates.push(PathBuf::from(dir));
        }
        for acc in rec["accounts"].as_array().into_iter().flatten() {
            if let Some(dir) = acc.as_str() {
                candidates.push(PathBuf::from(dir));
            }
        }
    }
    // Under an isolated IMPECCABLE_HOME, keep redirected env overrides and recorded scratch
    // profiles from isolated journals and support records, and skip the real HOME scan.
    if !isolated && d.harness == "claude" {
        if let Ok(entries) = fs::read_dir(home) {
            let mut siblings: Vec<PathBuf> = entries
                .flatten()
                .filter_map(|e| {
                    let path = e.path();
                    let name = e.file_name();
                    let name = name.to_str()?;
                    (name == ".claude" || (name.starts_with(".claude") && path.is_dir())).then_some(path)
                })
                .collect();
            siblings.sort();
            candidates.extend(siblings);
        }
    }
    let home_canon = fs::canonicalize(home).unwrap_or_else(|_| home.to_path_buf());
    let default_root = home.join(d.root);
    let default_canon = fs::canonicalize(&default_root).unwrap_or(default_root);
    let mut seen = Vec::new();
    let mut out = Vec::new();
    for root in candidates {
        if !root.is_absolute() || !root.is_dir() {
            continue;
        }
        let canon = fs::canonicalize(&root).unwrap_or_else(|_| root.clone());
        if isolated
            && (canon == default_canon
                || (d.mcp_in_home && canon == home_canon)
                || (d.harness == "claude"
                    && canon.parent() == Some(home_canon.as_path())
                    && canon
                        .file_name()
                        .and_then(|n| n.to_str())
                        .is_some_and(|n| n == ".claude" || n.starts_with(".claude"))))
        {
            continue;
        }
        if seen.contains(&canon) {
            continue;
        }
        test_guard(io, &[&root]);
        seen.push(canon);
        out.push(root);
    }
    out
}

/// Registers the Chrome native-messaging host alongside MCP setup (skipped under CI or an
/// isolated IMPECCABLE_HOME so tests and rehearsals never touch Chrome's real manifests).
fn register_browser_host(io: &Io, user_home: &Path) -> Vec<String> {
    if io.env("CI").is_some_and(|v| !v.is_empty()) || crate::install_sign_in::own_home(&io.env) {
        return Vec::new();
    }
    let Some(imp_home) = impeccable_account::config::impeccable_home(&io.env) else {
        return Vec::new();
    };
    let config_home = io.env("XDG_CONFIG_HOME").filter(|v| !v.is_empty()).map(PathBuf::from);
    impeccable_mcp::host_setup::register(user_home, &imp_home, config_home.as_deref())
}

/// Whether a sibling Claude Code account's `impeccable` entry may be wired or upgraded
/// automatically: absent, already exact (a no-op), or unmistakably written by Impeccable itself
/// (one of `WEB_MCP`, our launcher, an engine under `<IMPECCABLE_HOME>/bin`, or `npx`/`bunx`
/// running `impeccable mcp`). Custom wrappers whose binary merely starts with `impeccable`
/// (e.g. `/opt/impeccable-proxy`) are left untouched in sibling accounts.
fn sibling_replaceable(extra: &Agent, io: &Io) -> bool {
    match read_entry(extra) {
        Entry::Absent | Entry::Exact => true,
        Entry::Other(_) | Entry::Invalid { .. } => false,
        Entry::Ours(entry) => {
            if entry["url"].as_str().is_some_and(|u| WEB_MCP.contains(&u)) {
                return true;
            }
            let (command, args): (Option<&str>, Vec<&str>) = match &entry["command"] {
                Value::String(c) => (Some(c), entry["args"].as_array().into_iter().flatten().filter_map(Value::as_str).collect()),
                Value::Array(a) => (a.first().and_then(Value::as_str), a.iter().skip(1).filter_map(Value::as_str).collect()),
                _ => (None, vec![]),
            };
            let Some(command) = command else { return false };
            if args.last() != Some(&"mcp") {
                return false;
            }
            if command == target().command {
                return true;
            }
            let cmd_path = Path::new(command);
            if let Some(imp_bin) = impeccable_account::config::impeccable_home(&io.env).map(|h| h.join("bin")) {
                if cmd_path.starts_with(&imp_bin) {
                    return true;
                }
            }
            let exe_name = cmd_path.file_name().and_then(|n| n.to_str()).unwrap_or(command);
            matches!(exe_name, "npx" | "bunx")
                && args.iter().any(|a| *a == "impeccable" || a.starts_with("impeccable@"))
        }
    }
}

/// Other existing Claude Code account folders inside `$HOME` (`~/.claude` and sibling `~/.claude*`
/// directories that hold `settings.json` or `.claude.json`) so every Claude Code session gets the
/// local stdio `impeccable` MCP server with zero hand wiring. Skipped under `CI` or an isolated
/// `IMPECCABLE_HOME`, never follows symlinks outside `$HOME`, and deduplicates by canonical MCP
/// target file (so `CLAUDE_CONFIG_DIR=$HOME/.claude` still wires `$HOME/.claude.json`).
fn other_claude_mcp_agents(io: &Io, home: &Path, primary: &Agent) -> Vec<Agent> {
    if io.env("CI").is_some_and(|v| !v.is_empty()) || crate::install_sign_in::own_home(&io.env) {
        return Vec::new();
    }
    let home_canon = fs::canonicalize(home).unwrap_or_else(|_| home.to_path_buf());
    let mut candidates: Vec<(PathBuf, bool)> = vec![(home.join(primary.description.root), true)];
    if let Ok(entries) = fs::read_dir(home) {
        let mut siblings: Vec<PathBuf> = entries
            .flatten()
            .filter_map(|e| {
                let path = e.path();
                let name = e.file_name();
                let name = name.to_str()?;
                (name != primary.description.root && name.starts_with(".claude") && path.is_dir()).then_some(path)
            })
            .collect();
        siblings.sort();
        candidates.extend(siblings.into_iter().map(|p| (p, false)));
    }
    let mut seen_mcp = vec![canonical_target(&primary.mcp_file)];
    let mut out = Vec::new();
    for (root, is_default) in candidates {
        if !root.is_dir() {
            continue;
        }
        let canon = fs::canonicalize(&root).unwrap_or_else(|_| root.clone());
        // Never follow a symlink pointing outside the user's HOME directory.
        if !canon.starts_with(&home_canon) {
            continue;
        }
        let mcp_file = if is_default {
            home.join(primary.description.mcp_file)
        } else {
            root.join(primary.description.mcp_file)
        };
        let mcp_canon = canonical_target(&mcp_file);
        if !mcp_canon.starts_with(&home_canon) || seen_mcp.contains(&mcp_canon) {
            continue;
        }
        let has_account = mcp_file.is_file() || root.join("settings.json").is_file();
        if !has_account {
            continue;
        }
        test_guard(io, &[&root, &mcp_file]);
        seen_mcp.push(mcp_canon);
        out.push(Agent {
            description: primary.description,
            harness: primary.harness,
            executable: primary.executable.clone(),
            mcp_file,
            env: (!is_default).then(|| ("CLAUDE_CONFIG_DIR", root.clone())),
            root,
        });
    }
    out
}

/// Other Claude Code config folders on this machine that already carry Loop hooks
/// (from committed engine journals, Loop's install record, the default `~/.claude`,
/// or sibling `~/.claude*` directories in `home`). Untouched folders without Loop
/// hooks are skipped.
fn other_claude_hook_folders(
    io: &Io,
    home: &Path,
    primary: &Agent,
    helper: &Path,
    support: &Path,
) -> Vec<PathBuf> {
    let committed = installed_specs(OWNER).map(|f| f.committed).unwrap_or_default();
    let primary_canon = fs::canonicalize(&primary.root).unwrap_or_else(|_| primary.root.clone());
    upgrade_candidates(io, home, primary.description, support, &committed)
        .into_iter()
        .filter(|root| {
            let canon = fs::canonicalize(root).unwrap_or_else(|_| root.clone());
            canon != primary_canon && has_claude_loop_hooks(root, helper)
        })
        .collect()
}

/// Upgrade ONLY Loop's hooks in a config folder that already has Loop hooks, preserving
/// any existing journal's non-hook entries (`mcpServers`, approvals, rule lines) untouched
/// and never moving `configDir` off the primary account.
/// Returns `Ok(true)` when the hook file changed.
fn upgrade_folder_hooks(
    io: &Io,
    home: &Path,
    d: &'static AgentDescription,
    root: PathBuf,
    helper: &Path,
    support: &Path,
    existing_journal: Option<&Spec>,
) -> Result<bool> {
    let target_root = existing_journal.map_or(root, |s| s.root.clone());
    let default_root = home.join(d.root);
    let is_default = target_root == default_root;
    let target = Agent {
        description: d,
        harness: d.harness,
        executable: None,
        mcp_file: if d.mcp_in_home && is_default {
            home.join(d.mcp_file)
        } else {
            target_root.join(d.mcp_file)
        },
        env: (d.harness == "claude" && !is_default).then(|| ("CLAUDE_CONFIG_DIR", target_root.clone())),
        root: target_root,
    };
    let Some(settings) = hook_file(target.harness, &target.root) else {
        return Ok(false);
    };
    let before = fs::read(&settings).ok();
    let fresh = spec(io, &target, helper);
    let upgrade_spec = match existing_journal {
        Some(existing) => preserve_existing_non_hook_targets(existing, fresh.hooks),
        None => Spec {
            mcp_entries: Default::default(),
            mcp_servers: vec![],
            mcp_approvals: vec![],
            instruction: None,
            wake_plugin: None,
            ..fresh
        },
    };
    let was_installed = match run_spec("status", &upgrade_spec) {
        Ok(s) => s["installed"] == true,
        Err((_, msg)) => return Err(format!("couldn't read its hooks: {msg}")),
    };
    // Strip pre-existing Loop hooks (including commands matching `upgrade_spec.hooks`) before
    // creating a fresh journal so none are absorbed into the journal's baseline and left
    // behind on disconnect.
    let stripped = if !was_installed {
        match drop_legacy_hooks(&target, helper, &upgrade_spec, false) {
            Ok(written) => written,
            Err(e) => return Err(format!("couldn't take out its older Loop hooks: {e}")),
        }
    } else {
        None
    };
    if let Err((_, msg)) = run_spec("apply", &upgrade_spec) {
        let err = match recover_spec(&upgrade_spec) {
            Ok(r) if r["state"] == "conflict" => format!(
                "{msg}; its half-applied hooks couldn't be rolled back because a file changed, see impeccable agents recover"
            ),
            Ok(_) => {
                let mut err = msg;
                restore_if_unchanged(&settings, before.as_deref(), stripped.as_deref(), &mut err);
                err
            }
            Err((_, m)) => format!("{msg}; rolling back its hooks also failed: {m}"),
        };
        return Err(err);
    }
    let rollback_after_apply = |why: String| -> String {
        if was_installed {
            return why;
        }
        finish_secondary_rollback(
            why,
            run_spec("undo", &upgrade_spec),
            &settings,
            before.as_deref(),
            stripped.as_deref(),
        )
    };
    let status = match run_spec("status", &upgrade_spec) {
        Ok(s) => s,
        Err((_, m)) => return Err(rollback_after_apply(m)),
    };
    let resources = status["resources"].as_array().cloned().unwrap_or_default();
    if status["installed"] != true || resources.iter().any(|r| r["state"] == "conflict") {
        let connect_cmd = impeccable_account::cli_command(&io.env, "loop connect");
        return Err(rollback_after_apply(format!(
            "its hooks aren't in place after installing; run {connect_cmd} again"
        )));
    }
    if was_installed {
        if let Err(e) = drop_legacy_hooks(&target, helper, &upgrade_spec, true) {
            return Err(format!("couldn't take out its older Loop hooks: {e}"));
        }
    }
    if target.harness == "claude" {
        record_extra_account(support, target.harness, &target.root)?;
        if crate::switch_sync::claude_user_hook_wired(io, &target.root) {
            if migrate_claude_taste_to_hook(io, &target.root).is_ok() {
                let _ = agent_block::write_switches(&target.root.join("CLAUDE.md"), &[]);
            }
        }
    }
    let after = fs::read(&settings).ok();
    let changed = match (before.as_deref().and_then(|b| serde_json::from_slice::<Value>(b).ok()), after.as_deref().and_then(|b| serde_json::from_slice::<Value>(b).ok())) {
        (Some(a), Some(b)) => a != b,
        _ => before != after,
    };
    if target.harness == "codex" && !codex_trust::opted_out(io) {
        let Some(exe) = resolve(io, "codex") else {
            return Err("couldn't find codex to trust its hooks; approve them in Codex with /hooks".into());
        };
        let mut written = commands(&upgrade_spec);
        written.extend(codex_trust::user_skill_hooks(io, &target.root));
        if let Err(e) = codex_trust::trust(&exe, &target.root, &written) {
            return Err(format!("Codex didn't trust its hooks ({e}); approve them in Codex with /hooks"));
        }
    }
    Ok(changed)
}

/// Keep only the existing journal's non-hook entries whose target files still exist on disk,
/// so `--upgrade` never recreates a deleted MCP config, approval file, or rule file, while
/// leaving intact files untouched.
fn preserve_existing_non_hook_targets(existing: &Spec, hooks: Vec<impeccable_agents::Hook>) -> Spec {
    let mcp_path = match existing.harness.as_str() {
        "cursor" => Some(existing.root.join("mcp.json")),
        "copilot" => Some(existing.root.join("mcp-config.json")),
        "opencode" => Some(existing.root.join("opencode.json")),
        "antigravity" => Some(existing.root.join("config/mcp_config.json")),
        _ => None,
    };
    let approvals_path = match existing.harness.as_str() {
        "cursor" => Some(existing.root.join("cli-config.json")),
        "antigravity" => Some(existing.root.join("antigravity-cli/settings.json")),
        "codex" => Some(existing.root.join("config.toml")),
        _ => None,
    };
    let rule = rule_file(&existing.harness, &existing.root);
    Spec {
        hooks,
        mcp_servers: vec![],
        mcp_entries: if mcp_path.is_some_and(|p| p.exists()) {
            existing.mcp_entries.clone()
        } else {
            Default::default()
        },
        mcp_approvals: if approvals_path.is_some_and(|p| p.exists()) {
            existing.mcp_approvals.clone()
        } else {
            vec![]
        },
        instruction: existing.instruction.clone().filter(|_| rule.exists()),
        ..existing.clone()
    }
}

fn restore_if_unchanged(
    settings: &Path,
    before: Option<&[u8]>,
    expected: Option<&[u8]>,
    err: &mut String,
) {
    if let (Some(orig), Some(expected)) = (before, expected) {
        if fs::read(settings).ok().as_deref() == Some(expected) {
            if let Err(e) = write_through(settings, orig) {
                *err = format!("{err}; restoring its settings also failed: {e}");
            }
        }
    }
}

fn finish_secondary_rollback(
    why: String,
    undo: std::result::Result<Value, (String, String)>,
    settings: &Path,
    before: Option<&[u8]>,
    expected: Option<&[u8]>,
) -> String {
    let mut err = why;
    match undo {
        Ok(r) if r["conflicts"].as_array().is_some_and(|c| !c.is_empty()) => {
            err = format!(
                "{err}; its hooks couldn't be rolled back because a file changed, leaving your edits in place"
            );
        }
        Ok(_) => restore_if_unchanged(settings, before, expected, &mut err),
        Err((_, m)) => {
            err = format!("{err}; undoing its hooks also failed: {m}");
        }
    }
    err
}

/// Add another upgraded Claude config folder to `claude-install.json`'s `accounts`
/// without moving `configDir` away from the primary folder `connect` just wired.
fn record_extra_account(support: &Path, harness: &str, extra_root: &Path) -> Result<()> {
    let Some(mut record) = read_record(support, harness) else {
        return Ok(());
    };
    let extra = extra_root.display().to_string();
    let mut accounts: Vec<String> = record["accounts"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .into_iter()
        .filter_map(|a| a.as_str().map(str::to_owned))
        .collect();
    if !accounts.contains(&extra) {
        accounts.push(extra);
        record["accounts"] = json!(accounts);
        publish(support, &format!("{harness}-install.json"), &record)?;
    }
    Ok(())
}

/// A command line's words, as sh splits plain and single-quoted words (`'\''` included).
fn shell_words(line: &str) -> Vec<String> {
    let (mut words, mut word, mut quoted, mut started) = (Vec::new(), String::new(), false, false);
    let mut chars = line.chars();
    while let Some(c) = chars.next() {
        match c {
            '\'' => { quoted = !quoted; started = true; }
            '\\' if !quoted => { if let Some(n) = chars.next() { word.push(n); } started = true; }
            c if c.is_whitespace() && !quoted => {
                if started { words.push(std::mem::take(&mut word)); started = false; }
            }
            c => { word.push(c); started = true; }
        }
    }
    if started { words.push(word); }
    words
}

/// Loop's hooks and approvals, with journal-owned MCP entries in the same apply.
fn spec(io: &Io, agent: &Agent, helper: &Path) -> Spec {
    let mut spec = mcp_spec(agent);
    let version = bundle_version(helper).as_deref().and_then(loop_version);
    let guarded = version.as_ref().is_some_and(|v| *v >= GUARDED_SINCE);
    let helper_q = quote(helper);
    let harness = agent.harness;
    let command = if guarded {
        format!("/usr/bin/xattr -p com.apple.quarantine {helper_q} 2>/dev/null | /usr/bin/grep -Eq '{UNAPPROVED}' || exec {helper_q} {harness}")
    } else { format!("{helper_q} {harness}") };
    if agent.description.hooks_required(version.as_ref()) {
        spec.wake_plugin = agent.description.plugin.map(|template| template.replace("__COMMAND__", &serde_json::to_string(&command).unwrap()));
    }
    spec.hooks = agent.description.hooks.iter()
        .filter(|h| h.since.as_ref().is_none_or(|gate| version.as_ref().is_some_and(|v| v >= gate)))
        .map(|h| {
            let command = format!("{command} {}", h.kind);
            Hook {
                event: h.event.into(), matcher: h.matcher.map(Into::into), command,
                timeout: Some(h.timeout), run_async: h.background.then_some(true), async_rewake: h.background.then_some(true),
            }
        }).collect();
    if agent.harness == "claude" {
        if let Some(launcher) = launcher_path(io) {
            spec.hooks.push(Hook {
                event: "SessionStart".into(),
                matcher: None,
                command: crate::claude_session::command(&launcher),
                timeout: Some(crate::claude_session::TIMEOUT),
                run_async: None,
                async_rewake: None,
            });
        }
        spec.hooks.push(Hook {
            event: "PostToolUse".into(),
            matcher: Some("Bash".into()),
            command: format!("{} designer-hook", quote(Path::new(&target().command))),
            timeout: Some(5),
            run_async: None,
            async_rewake: None,
        });
    }
    if agent.description.approve_tools {
        spec.mcp_approvals.push(McpApproval { server: MCP_NAME.into(), mode: "approve".into() });
    }
    spec
}

/// Loop's support folder path without creating it: under `<IMPECCABLE_HOME>/loop-support` when
/// `IMPECCABLE_HOME` is isolated (`own_home`), so isolated runs never read or mutate
/// real Loop.app records or trip on real Codex config-dir conflicts.
fn support_path(io: &Io, home: &Path) -> PathBuf {
    if crate::install_sign_in::own_home(&io.env) {
        if let Some(own) = io.env("IMPECCABLE_HOME").filter(|v| !v.is_empty()) {
            return io.cwd.join(own).join("loop-support");
        }
    }
    SUPPORT.iter().fold(home.join(SUPPORT_PARENT), |d, part| d.join(part))
}

/// Loop's support folder, made safe before anything else is written: each folder is the
/// person's own and never a symlink, and the folders are 0700.
fn support_dir(io: &Io, home: &Path) -> Result<PathBuf> {
    let (parent, parts): (PathBuf, &[&str]) = if crate::install_sign_in::own_home(&io.env) {
        if let Some(own) = io.env("IMPECCABLE_HOME").filter(|v| !v.is_empty()) {
            (io.cwd.join(own), &["loop-support"])
        } else {
            (home.join(SUPPORT_PARENT), &SUPPORT)
        }
    } else {
        (home.join(SUPPORT_PARENT), &SUPPORT)
    };
    fs::create_dir_all(&parent).map_err(|e| e.to_string())?;
    let mut dir = parent;
    for part in parts {
        dir.push(part);
        match fs::symlink_metadata(&dir) {
            Ok(m) if m.file_type().is_symlink() || !m.is_dir() => {
                return Err(format!(
                    "{} isn't a plain folder; refusing to write there.",
                    dir.display()
                ));
            }
            Ok(_m) => {
                #[cfg(unix)]
                {
                    use std::os::unix::fs::{MetadataExt, PermissionsExt};
                    // SAFETY: getuid has no preconditions.
                    if _m.uid() != unsafe { libc::getuid() } {
                        return Err(format!(
                            "{} belongs to another user; refusing to write there.",
                            dir.display()
                        ));
                    }
                    if _m.mode() & 0o777 != 0o700 {
                        fs::set_permissions(&dir, fs::Permissions::from_mode(0o700))
                            .map_err(|e| e.to_string())?;
                    }
                }
            }
            Err(_) => {
                let mut builder = fs::DirBuilder::new();
                #[cfg(unix)]
                {
                    use std::os::unix::fs::DirBuilderExt;
                    builder.mode(0o700);
                }
                builder.create(&dir).map_err(|e| e.to_string())?;
            }
        }
    }
    Ok(dir)
}

/// For a rule-file refresh: connect's own lock while Loop's folder exists (none without Loop),
/// so the refresh's read of who is connected and its writes happen between connects.
pub(crate) fn connect_guard(io: &Io) -> Result<Option<fs::File>> {
    let Some(home) = io.home() else { return Ok(None) };
    let dir = support_path(io, &home);
    if !dir.is_dir() { return Ok(None); }
    lock(&dir).map(Some)
}

/// One connect or disconnect at a time, across the engine, the agents' MCP entries and
/// the helper's records.
fn lock(support: &Path) -> Result<fs::File> {
    lock_at(&support.join(".connect.lock"))
}

/// One change to the agents' MCP servers at a time, with or without Loop: kept under
/// the engine's own folder (IMPECCABLE_HOME, else ~/.impeccable) so `--mcp-only` makes
/// no Loop folder on a machine without Loop.
pub(crate) fn mcp_guard(io: &Io) -> Result<fs::File> {
    mcp_lock(io)
}

fn mcp_lock(io: &Io) -> Result<fs::File> {
    let dir = impeccable_account::config::impeccable_home(&io.env)
        .ok_or("HOME is not set to an absolute path.")?;
    fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    lock_at(&dir.join(".mcp-connect.lock"))
}

fn lock_at(path: &Path) -> Result<fs::File> {
    let path = path.to_path_buf();
    if fs::symlink_metadata(&path).is_ok_and(|m| !m.is_file()) {
        return Err(format!(
            "{} isn't a plain file; refusing to write there.",
            path.display()
        ));
    }
    let mut options = fs::OpenOptions::new();
    options.write(true).create(true).truncate(false);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600).custom_flags(libc::O_NOFOLLOW);
    }
    let file = options.open(&path).map_err(|e| e.to_string())?;
    #[cfg(unix)]
    {
        use std::os::fd::AsRawFd;
        let deadline = Instant::now() + LOCK_WAIT;
        // SAFETY: flock on a descriptor this function owns; released when the file drops.
        while unsafe { libc::flock(file.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) } != 0 {
            if Instant::now() >= deadline {
                return Err(
                    "Another impeccable loop connect or disconnect is still running.".into(),
                );
            }
            std::thread::sleep(Duration::from_millis(50));
        }
    }
    Ok(file)
}

/// Codex on this machine, as connect would configure it: its CLI and its config folder.
/// Through [`agent`], so the test guard covers every caller.
pub(crate) fn codex(io: &Io) -> Option<(PathBuf, PathBuf)> {
    let home = home(io).ok()?;
    agent(io, &home, "codex").and_then(|a| Some((a.executable?, a.root)))
}

/// The stable launcher `write_launcher` keeps (`<impeccable home>/bin/mcp` on Unix), or the
/// installed engine binary on Windows (`<impeccable home>/bin/<version>/impeccable.exe` when
/// present, else the running binary).
pub(crate) fn launcher_path(io: &Io) -> Option<PathBuf> {
    let home = impeccable_account::config::impeccable_home(&io.env)?;
    if cfg!(unix) {
        return Some(home.join("bin").join("mcp"));
    }
    let cached = home.join("bin").join(env!("CARGO_PKG_VERSION")).join("impeccable.exe");
    if cached.is_file() {
        return Some(cached);
    }
    std::env::current_exe().ok()
}

fn read_json(path: &Path) -> Option<Value> {
    if !fs::symlink_metadata(path).ok()?.is_file() {
        return None;
    }
    serde_json::from_slice(&fs::read(path).ok()?).ok()
}

fn read_record(support: &Path, harness: &str) -> Option<Value> {
    read_json(&support.join(format!("{harness}-install.json")))
}

/// The record Loop's helper reads. Claude may be connected for several config folders:
/// `accounts` keeps all of them, `configDir` names the latest.
fn write_record(support: &Path, agent: &Agent, enabled: bool) -> Result<()> {
    let root = agent.root.display().to_string();
    let mut accounts: Vec<String> = read_record(support, agent.harness)
        .filter(|v| v["enabled"] == true)
        .and_then(|v| v["accounts"].as_array().cloned())
        .unwrap_or_default()
        .into_iter()
        .filter_map(|a| a.as_str().map(str::to_owned))
        .collect();
    if !accounts.contains(&root) {
        accounts.push(root.clone());
    }
    let mut record = json!({
        "enabled": enabled,
        "harness": agent.harness,
        "configDir": root,
    });
    if let Some(exe) = &agent.executable {
        record["executable"] = json!(exe.display().to_string());
    }
    if agent.description.record == RecordLayout::Global { record.as_object_mut().unwrap().remove("configDir"); }
    if agent.description.record == RecordLayout::Accounts {
        record["accounts"] = json!(accounts);
    }
    publish(support, &format!("{}-install.json", agent.harness), &record)
}

/// Disconnect: this config folder no longer wakes. When none is left, the record says
/// so (`enabled: false`, `uninstalled: true`).
fn forget_account(support: &Path, harness: &str, root: &Path) -> Result<()> {
    let Some(mut record) = read_record(support, harness) else {
        return Ok(());
    };
    let root = root.display().to_string();
    let left: Vec<Value> = record["accounts"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .into_iter()
        .filter(|a| a.as_str() != Some(root.as_str()))
        .collect();
    if description(harness).unwrap().record == RecordLayout::Accounts && !left.is_empty() {
        record["accounts"] = json!(left);
        if record["configDir"] == root {
            record["configDir"] = left[0].clone();
        }
    } else {
        record["enabled"] = json!(false);
        record["uninstalled"] = json!(true);
        if description(harness).unwrap().record == RecordLayout::Accounts {
            record["accounts"] = json!([]);
        }
    }
    publish(support, &format!("{harness}-install.json"), &record)
}

/// Write a file whole: staged beside it (0600, created fresh) and renamed over it, so a
/// reader never sees half a file and a symlink at the name is replaced, not followed.
/// Put `harness`'s record back as it was before a connect began: its earlier bytes, or
/// no record at all.
fn restore_record(support: &Path, harness: &str, prior: Option<&[u8]>) -> Result<()> {
    let name = format!("{harness}-install.json");
    match prior {
        Some(bytes) => publish_bytes(support, &name, bytes),
        None => match fs::remove_file(support.join(&name)) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e.to_string()),
            _ => Ok(()),
        },
    }
}

fn publish(support: &Path, name: &str, value: &Value) -> Result<()> {
    publish_bytes(support, name, format!("{value:#}\n").as_bytes())
}

fn publish_bytes(support: &Path, name: &str, bytes: &[u8]) -> Result<()> {
    let path = support.join(name);
    let staged = support.join(format!(".{name}.{}", std::process::id()));
    let _ = fs::remove_file(&staged);
    {
        use std::io::Write;
        let mut options = fs::OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        let mut file = options.open(&staged).map_err(|e| e.to_string())?;
        file.write_all(bytes).map_err(|e| e.to_string())?;
    }
    fs::rename(&staged, &path).map_err(|e| {
        let _ = fs::remove_file(&staged);
        e.to_string()
    })
}

/// What connect does about the taste block (`--taste`, `--no-taste`, or neither).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Taste {
    /// Neither flag: a person at a terminal is asked once; anything else skips it.
    Ask,
    /// Never ask (the JSON form): with no flag, nothing is added.
    Skip,
    Yes,
    No,
}

/// The person's answer for each rule file, in connect's note: `"on"` (added) or
/// `"off"` (declined). The rule file itself never carries it.
const TASTE_KEY: &str = "taste";
/// The person's `--taste` answer for each hook-only harness folder (`"<harness>:<root>"` ->
/// `"on"` or `"off"`), honored by the session hook without writing a rule file.
const TASTE_HOOKS_KEY: &str = "tasteHooks";
/// Paths connect created (files and directories), plus empty-file baselines as
/// `{path, before: ""}`. Cleanup removes created empty paths and restores baselines
/// through this one list; a pre-existing empty file stays.
const TASTE_NEW_KEY: &str = "tasteCreated";

fn canonical_hook_root(root: &Path) -> PathBuf {
    fs::canonicalize(root).unwrap_or_else(|_| root.to_path_buf())
}

fn taste_hook_key(harness: &str, root: &Path) -> String {
    format!("{harness}:{}", canonical_hook_root(root).display())
}

fn taste_hook_matches(key: &str, harness: &str, root: &Path, canon: &Path) -> bool {
    let Some(stored) = key.strip_prefix(harness).and_then(|rest| rest.strip_prefix(':')) else {
        return false;
    };
    let stored_path = Path::new(stored);
    stored_path == root || canonical_hook_root(stored_path) == canon
}

fn taste_hook_answer<'a>(note: &'a Value, harness: &str, root: &Path) -> Option<&'a str> {
    let answers = note[TASTE_HOOKS_KEY].as_object()?;
    let key = taste_hook_key(harness, root);
    if let Some(ans) = answers.get(&key).and_then(Value::as_str) {
        return Some(ans);
    }
    let canon = canonical_hook_root(root);
    answers.iter().find_map(|(k, v)| {
        taste_hook_matches(k, harness, root, &canon)
            .then(|| v.as_str())
            .flatten()
    })
}

fn has_taste_hook_on(note: &Value, harness: &str, root: &Path) -> bool {
    let Some(answers) = note[TASTE_HOOKS_KEY].as_object() else { return false };
    let canon = canonical_hook_root(root);
    answers.iter().any(|(k, v)| {
        v.as_str() == Some("on") && taste_hook_matches(k, harness, root, &canon)
    })
}

fn set_taste_hook(note: &mut Value, harness: &str, root: &Path, answer: &str) {
    if !note[TASTE_HOOKS_KEY].is_object() {
        note[TASTE_HOOKS_KEY] = json!({});
    }
    let canon = canonical_hook_root(root);
    let key = format!("{harness}:{}", canon.display());
    if let Some(map) = note[TASTE_HOOKS_KEY].as_object_mut() {
        map.retain(|k, _| !taste_hook_matches(k, harness, root, &canon));
        map.insert(key, json!(answer));
    }
}

fn rule_taste_answer<'a>(note: &'a Value, file: &Path) -> Option<&'a str> {
    let answers = note[TASTE_KEY].as_object()?;
    let exact = file.display().to_string();
    if let Some(ans) = answers.get(&exact).and_then(Value::as_str) {
        return Some(ans);
    }
    let canon = canonical_hook_root(file);
    answers.iter().find_map(|(k, v)| {
        (canonical_hook_root(Path::new(k)) == canon)
            .then(|| v.as_str())
            .flatten()
    })
}

/// Before stripping a legacy Impeccable block from Claude Code's `CLAUDE.md`: copy any prior
/// `loop connect` taste answer from `note["taste"]` into `tasteHooks` so upgrades never drop a
/// saved `--taste` preference (or re-prompt after a decline or hand deletion). Caller holds the
/// connect lock.
pub(crate) fn migrate_claude_taste_to_hook(io: &Io, root: &Path) -> Result<()> {
    let Ok(home) = home(io) else { return Ok(()) };
    let support = support_path(io, &home);
    let Some(mut note) = read_json(&support.join(TARGETS)) else { return Ok(()) };
    if taste_hook_answer(&note, "claude", root).is_some() {
        return Ok(());
    }
    let claude_md = root.join("CLAUDE.md");
    let Some(prior) = rule_taste_answer(&note, &claude_md) else { return Ok(()) };
    let migrated = if prior == "on" && agent_block::present(&claude_md, "taste") {
        "on"
    } else {
        "off"
    };
    set_taste_hook(&mut note, "claude", root, migrated);
    publish(&support, TARGETS, &note)
}

/// Before a connect writes to `file`: note it when it doesn't exist yet, returning
/// whether this call noted it. Called with the connect lock held. A failure only means
/// an emptied file stays later.
fn note_missing_rule_file(support: &Path, file: &Path) -> bool {
    let metadata = fs::symlink_metadata(file).ok();
    let missing = metadata.is_none();
    let empty_mdc = file.extension().is_some_and(|e| e == "mdc")
        && metadata.is_some_and(|m| m.is_file() && m.len() == 0);
    if !missing && !empty_mdc { return false; }
    let mut note = read_json(&support.join(TARGETS)).unwrap_or_else(|| json!({}));
    if !note[TASTE_NEW_KEY].is_array() { note[TASTE_NEW_KEY] = json!([]); }
    let paths = note[TASTE_NEW_KEY].as_array_mut().unwrap();
    let entry = if missing { json!(file) } else { json!({"path": file, "before": ""}) };
    if paths.contains(&entry) { return false; }
    paths.push(entry);
    if let Some(parent) = file.parent().filter(|p| !p.exists()) {
        let entry = json!(parent);
        if !paths.contains(&entry) { paths.push(entry); }
    }
    publish(support, TARGETS, &note).is_ok()
}

fn rule_path(entry: &Value) -> Option<PathBuf> {
    entry.as_str().or_else(|| entry["path"].as_str()).map(PathBuf::from)
}

/// A failed connect that never wrote the rule file leaves no file to clean up.
fn forget_missing_rule_file(support: &Path, file: &Path) {
    let mut note = read_json(&support.join(TARGETS)).unwrap_or_else(|| json!({}));
    if let Some(paths) = note[TASTE_NEW_KEY].as_array_mut() {
        paths.retain(|entry| rule_path(entry).as_deref() != Some(file));
        let _ = publish(support, TARGETS, &note);
    }
}

/// Restore empty baselines, then delete created empty files and directories, deepest first.
/// Edited files and nonempty directories stay recorded for a later disconnect.
/// When `only` is `Some(_)`, only paths under `scoped_roots` are cleaned up so
/// other connected harnesses keep their rule cleanup records untouched.
fn cleanup_rule_paths_scoped(
    support: &Path,
    mut paths: Vec<Value>,
    only: Option<&str>,
    scoped_roots: &[(String, PathBuf)],
) -> Result<()> {
    paths.sort_by_key(|entry| std::cmp::Reverse(rule_path(entry).map(|p| p.components().count())));
    let mut kept = Vec::new();
    for entry in paths {
        let Some(path) = rule_path(&entry) else { kept.push(entry); continue };
        if only.is_some()
            && !scoped_roots.iter().any(|(_, root)| path.starts_with(root))
        {
            kept.push(entry);
            continue;
        }
        let Ok(metadata) = fs::symlink_metadata(&path) else { continue };
        let removed = if metadata.is_dir() {
            fs::remove_dir(&path).is_ok()
        } else if metadata.is_file() {
            let empty = fs::read_to_string(&path).is_ok_and(|t| t.is_empty()
                || (path.extension().is_some_and(|e| e == "mdc") && t == agent_block::MDC_HEADER));
            empty && if let Some(before) = entry["before"].as_str() {
                fs::write(&path, before).is_ok()
            } else {
                fs::remove_file(&path).is_ok()
            }
        } else { false };
        if !removed { kept.push(entry); }
    }
    let mut note = read_json(&support.join(TARGETS)).unwrap_or_else(|| json!({}));
    if note[TASTE_NEW_KEY] != json!(kept) {
        note[TASTE_NEW_KEY] = json!(kept);
        publish(support, TARGETS, &note)?;
    }
    Ok(())
}

/// The agent's user-level rule file in this config folder, the one the Impeccable block
/// lives in: Codex's AGENTS.override.md when there is one, since Codex then reads it
/// instead of AGENTS.md.
fn rule_file(harness: &str, root: &Path) -> PathBuf {
    description(harness).unwrap().rule_file(root)
}

fn tilde(home: &Path, path: &Path) -> String {
    path.strip_prefix(home)
        .map_or_else(|_| path.display().to_string(), |rest| format!("~/{}", rest.display()))
}

/// Connected agents in `agents` (holding a committed installation for their config folder).
fn connected_taste_agents(io: &Io, home: &Path, agents: &[String]) -> Vec<(&'static str, &'static str, PathBuf)> {
    let installed = installed_specs(OWNER).map(|f| f.committed).unwrap_or_default();
    AGENTS
        .iter()
        .filter(|d| agents.iter().any(|a| a == d.harness))
        .filter_map(|d| agent(io, home, d.harness))
        .filter(|a| installed.iter().any(|s| s.harness == a.harness && s.root == a.root))
        .map(|a| (a.harness, a.description.label, a.root))
        .collect()
}

/// The rule files of `agents` that are connected: an agent counts when the engine
/// holds a committed installation for its config folder.
fn taste_targets(io: &Io, home: &Path, agents: &[String]) -> Vec<PathBuf> {
    let installed = installed_specs(OWNER).map(|f| f.committed).unwrap_or_default();
    AGENTS
        .iter()
        .filter(|d| agents.iter().any(|a| a == d.harness))
        .filter_map(|d| agent(io, home, d.harness))
        .filter(|a| installed.iter().any(|s| s.harness == a.harness && s.root == a.root))
        .filter(|a| a.description.writes_rule(&a.root))
        .filter(|a| crate::switch_sync::source(io, a.harness, &a.root) == crate::switch_sync::Source::Block)
        .map(|a| rule_file(a.harness, &a.root))
        .collect()
}

/// Connected hook-only harnesses (Claude Code, or Codex when its session hook is active)
/// whose `--taste` preference is recorded in connect's note and emitted by the session hook.
fn taste_hook_targets(io: &Io, home: &Path, agents: &[String]) -> Vec<(&'static str, &'static str, PathBuf)> {
    connected_taste_agents(io, home, agents)
        .into_iter()
        .filter(|(h, _, r)| crate::switch_sync::source(io, h, r) == crate::switch_sync::Source::Hook)
        .collect()
}

fn row(file: &Path, result: &str) -> Value {
    json!({ "file": file.display().to_string(), "result": result })
}

/// After a connect: keep the taste block where the person said yes, and ask once (or
/// follow the flag) for the rule files (and hook-only harnesses) never asked about. A block
/// the person deleted by hand is not put back unless they pass `--taste`; `--no-taste` takes
/// it out. Returns the report lines and one JSON row per target changed or asked about.
pub(crate) fn offer_taste(io: &mut Io, agents: &[String], choice: Taste) -> (String, Vec<Value>) {
    use std::io::IsTerminal;
    let (mut out, mut rows) = (String::new(), Vec::new());
    let Ok(home) = home(io) else { return (out, rows) };
    let Ok(support) = support_dir(io, &home) else { return (out, rows) };
    let targets = taste_targets(io, &home, agents);
    let hook_targets = taste_hook_targets(io, &home, agents);
    if targets.is_empty() && hook_targets.is_empty() {
        return (out, rows);
    }
    let lacks_taste_scope = impeccable_account::sign_in_lacks_taste_read(io);
    if lacks_taste_scope && choice == Taste::Ask {
        // Don't prompt or advertise Taste when the active sign-in lacks `taste:read`.
        return (out, rows);
    }
    let note = read_json(&support.join(TARGETS)).unwrap_or_else(|| json!({}));
    let answered = |f: &Path| note[TASTE_KEY][f.display().to_string()].is_string();
    let hook_answered = |h: &str, r: &Path| taste_hook_answer(&note, h, r).is_some();
    let hook_on = |h: &str, r: &Path| taste_hook_answer(&note, h, r) == Some("on");
    let (present, absent): (Vec<PathBuf>, Vec<PathBuf>) =
        targets.into_iter().partition(|f| agent_block::present(f, "taste"));
    let (present_hooks, absent_hooks): (Vec<_>, Vec<_>) = hook_targets
        .into_iter()
        .partition(|(h, _, r)| hook_on(h, r));
    // Asked about: targets with no answer yet, and with --taste every target not currently enabled.
    let ask: Vec<PathBuf> = absent
        .into_iter()
        .filter(|f| choice == Taste::Yes || !answered(f))
        .collect();
    let ask_hooks: Vec<_> = absent_hooks
        .into_iter()
        .filter(|(h, _, r)| choice == Taste::Yes || !hook_answered(h, r))
        .collect();
    let stale_hook_on = choice == Taste::No
        && connected_taste_agents(io, &home, agents)
            .iter()
            .any(|(h, _, r)| hook_on(h, r) || has_taste_hook_on(&note, h, r));
    let yes = match choice {
        _ if ask.is_empty() && ask_hooks.is_empty() => None,
        Taste::Yes => Some(true),
        Taste::No => Some(false),
        Taste::Ask if io.stdin_is_tty && std::io::stdout().is_terminal() => {
            if !ask.is_empty() {
                let files: Vec<String> = ask.iter().map(|f| tilde(&home, f)).collect();
                io.out(&format!(
                    "Let your agents use your Impeccable taste? This adds a line to {}. [Y/n] ",
                    files.join(" and ")
                ));
            } else {
                io.out("Let your agents use your Impeccable taste? [Y/n] ");
            }
            let _ = std::io::Write::flush(&mut io.stdout);
            let mut line = String::new();
            Some(
                std::io::stdin()
                    .read_line(&mut line)
                    .is_ok_and(|n| yes_answer(n, &line)),
            )
        }
        Taste::Ask | Taste::Skip => None,
    };
    // The answer was taken without the lock; the files and the note change under it.
    let _lock = match lock(&support) {
        Ok(l) => l,
        Err(e) => {
            if yes.is_some() || !present.is_empty() || !present_hooks.is_empty() || stale_hook_on {
                out.push_str(&format!("Taste: nothing changed: {e}\n"));
            }
            return (out, rows);
        }
    };
    // A disconnect or another connect may have run while the person was answering, so
    // the files are looked at again now: only agents still connected are touched, a
    // block taken out meanwhile is not put back, and the answer covers only the targets
    // it was asked about.
    let asked = ask;
    let asked_hooks: Vec<String> = ask_hooks.iter().map(|(h, _, r)| taste_hook_key(h, r)).collect();
    let mut note = read_json(&support.join(TARGETS)).unwrap_or_else(|| json!({}));
    let answered = |f: &Path| note[TASTE_KEY][f.display().to_string()].is_string();
    let hook_answered = |h: &str, r: &Path| taste_hook_answer(&note, h, r).is_some();
    let hook_on = |h: &str, r: &Path| taste_hook_answer(&note, h, r) == Some("on");
    let (present, absent): (Vec<PathBuf>, Vec<PathBuf>) = taste_targets(io, &home, agents)
        .into_iter()
        .partition(|f| agent_block::present(f, "taste"));
    let (present_hooks, absent_hooks): (Vec<_>, Vec<_>) = taste_hook_targets(io, &home, agents)
        .into_iter()
        .partition(|(h, _, r)| hook_on(h, r));
    let ask: Vec<PathBuf> = absent
        .into_iter()
        .filter(|f| asked.contains(f) && (choice == Taste::Yes || !answered(f)))
        .collect();
    let ask_hooks: Vec<_> = absent_hooks
        .into_iter()
        .filter(|(h, _, r)| {
            let k = taste_hook_key(h, r);
            asked_hooks.contains(&k) && (choice == Taste::Yes || !hook_answered(h, r))
        })
        .collect();
    if !note[TASTE_KEY].is_object() {
        note[TASTE_KEY] = json!({});
    }
    if !note[TASTE_HOOKS_KEY].is_object() {
        note[TASTE_HOOKS_KEY] = json!({});
    }
    let before = note[TASTE_KEY].clone();
    let before_hooks = note[TASTE_HOOKS_KEY].clone();
    let mut record = |file: &Path, answer: &str| {
        note[TASTE_KEY][file.display().to_string()] = json!(answer);
    };
    for file in &present {
        let shown = tilde(&home, file);
        if choice == Taste::No {
            match agent_block::set(file, "taste", false) {
                Ok(_) => {
                    record(file, "off");
                    out.push_str(&format!("Taste: removed from {shown}.\n"));
                    rows.push(row(file, "removed"));
                }
                Err(e) => {
                    out.push_str(&format!("Taste: left in {shown}: {e}\n"));
                    rows.push(json!({ "file": file.display().to_string(), "result": "failed", "error": e }));
                }
            }
            continue;
        }
        // Rewritten in place, so a block from an older wording is brought up to date.
        match agent_block::set(file, "taste", true) {
            Ok(changed) => {
                record(file, "on");
                if changed {
                    rows.push(row(file, "updated"));
                }
            }
            Err(e) => {
                out.push_str(&format!("Taste: couldn't update {shown}: {e}\n"));
                rows.push(json!({ "file": file.display().to_string(), "result": "failed", "error": e }));
            }
        }
    }
    for file in &ask {
        let shown = tilde(&home, file);
        match yes {
            Some(true) => match agent_block::set(file, "taste", true) {
                Ok(_) => {
                    record(file, "on");
                    out.push_str(&format!("Taste: added to {shown}.\n"));
                    rows.push(row(file, "added"));
                }
                Err(e) => {
                    out.push_str(&format!("Taste: not added to {shown}: {e}\n"));
                    rows.push(json!({ "file": file.display().to_string(), "result": "failed", "error": e }));
                }
            },
            Some(false) => {
                record(file, "off");
                rows.push(row(file, "declined"));
            }
            None => rows.push(row(file, "skipped")),
        }
    }
    for (harness, label, root) in &present_hooks {
        let target = hook_file(harness, root).unwrap_or_else(|| root.clone());
        if choice == Taste::No {
            set_taste_hook(&mut note, harness, root, "off");
            out.push_str(&format!("Taste: removed from {label} session hook.\n"));
            rows.push(row(&target, "removed"));
        }
    }
    for (harness, label, root) in &ask_hooks {
        let target = hook_file(harness, root).unwrap_or_else(|| root.clone());
        match yes {
            Some(true) => {
                set_taste_hook(&mut note, harness, root, "on");
                out.push_str(&format!("Taste: enabled for {label} session hook.\n"));
                rows.push(row(&target, "added"));
            }
            Some(false) => {
                set_taste_hook(&mut note, harness, root, "off");
                rows.push(row(&target, "declined"));
            }
            None => rows.push(row(&target, "skipped")),
        }
    }
    // Disabling taste clears any saved hook answer regardless of which source currently carries
    // the lines (for example, Codex temporarily in Block mode after a config.toml edit).
    if choice == Taste::No || yes == Some(false) {
        for (harness, label, root) in connected_taste_agents(io, &home, agents) {
            let k = taste_hook_key(harness, &root);
            let handled = present_hooks.iter().any(|(h, _, r)| taste_hook_key(h, r) == k)
                || ask_hooks.iter().any(|(h, _, r)| taste_hook_key(h, r) == k);
            if handled {
                continue;
            }
            let was_on = taste_hook_answer(&note, harness, &root) == Some("on");
            if was_on || has_taste_hook_on(&note, harness, &root) {
                set_taste_hook(&mut note, harness, &root, "off");
                if was_on && choice == Taste::No && !present.contains(&rule_file(harness, &root)) {
                    let target = hook_file(harness, &root).unwrap_or_else(|| root.clone());
                    out.push_str(&format!("Taste: removed from {label} session hook.\n"));
                    rows.push(row(&target, "removed"));
                }
            }
        }
    }
    if lacks_taste_scope && choice == Taste::Yes {
        out.push_str(
            "Taste: warning: your current sign-in does not include Taste yet, so session hooks will skip taste.get until Taste is enabled on your sign-in.\n",
        );
    }
    if yes.is_none() && (!ask.is_empty() || !ask_hooks.is_empty()) {
        out.push_str(&format!(
            "To let your agents use your Impeccable taste: {}\n",
            impeccable_account::cli_command(&io.env, "loop connect --taste")
        ));
    }
    if note[TASTE_KEY] != before || note[TASTE_HOOKS_KEY] != before_hooks {
        if let Err(e) = publish(&support, TARGETS, &note) {
            out.push_str(&format!("Taste: couldn't record your answer: {e}\n"));
            rows.push(json!({
                "file": support.join(TARGETS).display().to_string(),
                "result": "failed",
                "error": format!("couldn't record your answer: {e}"),
            }));
        }
    }
    (out, rows)
}

pub(crate) fn yes_answer(bytes_read: usize, line: &str) -> bool {
    bytes_read > 0 && matches!(line.trim().to_ascii_lowercase().as_str(), "" | "y" | "yes")
}

/// Disconnect: take the taste block out of every rule file connect put it in, and of
/// the rule files of the installations being removed, then forget the answers so a
/// later connect asks again. When `only` is `Some(harness)`, only that harness's
/// rule files and session-hook taste answers are cleared, leaving every other
/// connected harness untouched. Called with the connect lock held. Returns whether
/// all targeted taste blocks were removed.
fn remove_taste_scoped(
    io: &Io,
    home: &Path,
    support: &Path,
    specs: &[&Spec],
    only: Option<&str>,
    out: &mut String,
) -> bool {
    let mut note = read_json(&support.join(TARGETS)).unwrap_or_else(|| json!({}));
    let answers = note[TASTE_KEY].as_object().cloned().unwrap_or_default();
    let hook_answers = note[TASTE_HOOKS_KEY].as_object().cloned().unwrap_or_default();
    let mut files: Vec<PathBuf> = if let Some(h) = only {
        let mut scoped = Vec::new();
        for spec in specs {
            for f in description(&spec.harness).unwrap().rule_files(&spec.root) {
                if !scoped.contains(&f) {
                    scoped.push(f);
                }
            }
        }
        if let Some(d) = description(h) {
            if let Some(a) = agent(io, home, d.harness) {
                for f in a.description.rule_files(&a.root) {
                    if answers.contains_key(&f.display().to_string()) && !scoped.contains(&f) {
                        scoped.push(f);
                    }
                }
            }
        }
        scoped
    } else {
        let mut all: Vec<PathBuf> = answers.keys().map(PathBuf::from).collect();
        for spec in specs {
            let file = rule_file(&spec.harness, &spec.root);
            if !all.contains(&file) {
                all.push(file);
            }
        }
        all
    };
    let mut ok = true;
    let mut kept = if only.is_some() {
        answers.clone()
    } else {
        serde_json::Map::new()
    };
    for file in &mut files {
        let key = file.display().to_string();
        match agent_block::set(file, "taste", false) {
            Ok(taken) => {
                if taken {
                    out.push_str(&format!("  Removed the taste lines from {}.\n", tilde(home, file)));
                }
                kept.remove(&key);
            }
            Err(e) => {
                ok = false;
                out.push_str(&format!(
                    "  The taste lines in {} were left in place: {e}\n",
                    tilde(home, file)
                ));
                if let Some(answer) = answers.get(&key) {
                    kept.insert(key, answer.clone());
                }
            }
        }
    }
    let next_hooks = if let Some(h) = only {
        let prefix = format!("{h}:");
        hook_answers
            .iter()
            .filter(|(k, _)| !k.starts_with(&prefix))
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect()
    } else {
        serde_json::Map::new()
    };
    if kept != answers || next_hooks != hook_answers {
        note[TASTE_KEY] = Value::Object(kept);
        note[TASTE_HOOKS_KEY] = Value::Object(next_hooks);
        if let Err(e) = publish(support, TARGETS, &note) {
            ok = false;
            out.push_str(&format!("  Couldn't forget the taste answers: {e}\n"));
        }
    }
    ok
}

#[cfg(test)]
mod tests {
    use super::*;

    // Catches (4 Dec): an in-process test reaching an agent's CLI, which inherits this
    // process's real HOME and rewrites the person's own agent configuration.
    #[cfg(unix)]
    #[test]
    #[should_panic(expected = "test guard")]
    fn a_unit_test_never_reaches_an_agents_configuration() {
        use std::os::unix::fs::PermissionsExt;
        let root = std::env::temp_dir().join(format!("impeccable-guard-{}", std::process::id()));
        let bin = root.join("bin");
        std::fs::create_dir_all(&bin).unwrap();
        // An agent CLI that does nothing, should the guard ever miss.
        std::fs::write(bin.join("claude"), "#!/bin/sh\nexit 0\n").unwrap();
        std::fs::set_permissions(bin.join("claude"), std::fs::Permissions::from_mode(0o755)).unwrap();
        let env = [("HOME".to_string(), root.display().to_string()), ("PATH".to_string(), bin.display().to_string())].into();
        let (io, _) = Io::captured("", root.clone(), env);
        let _ = agent(&io, &root, "claude");
    }

    #[test]
    fn a_failed_connect_puts_the_record_back_as_it_was() {
        // Catches (#1389 review): a failed first connect left `enabled: true`, so Loop
        // kept waking an agent that wasn't connected.
        let dir = std::env::temp_dir().join(format!("loop-record-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let record = dir.join("claude-install.json");
        let earlier = b"{\"enabled\":true,\"accounts\":[\"/a\"]}\n";
        fs::write(&record, earlier).unwrap();
        publish(
            &dir,
            "claude-install.json",
            &json!({"enabled": true, "accounts": ["/a", "/b"]}),
        )
        .unwrap();
        restore_record(&dir, "claude", Some(earlier)).unwrap();
        assert_eq!(fs::read(&record).unwrap(), earlier);
        restore_record(&dir, "claude", None).unwrap();
        assert!(!record.exists(), "no earlier record: none is left behind");
        restore_record(&dir, "claude", None).unwrap();
        let _ = fs::remove_dir_all(&dir);
    }
}

#[cfg(test)]
mod account_tests {
    use super::*;

    fn io_for(home: &Path, account: Option<&str>) -> Io {
        let mut env = std::collections::HashMap::new();
        env.insert("HOME".to_string(), home.display().to_string());
        if let Some(a) = account {
            env.insert(ACCOUNT_VAR.to_string(), a.to_string());
        }
        Io::captured("", std::env::temp_dir(), env).0
    }

    fn plist(path: &Path, key: &str, value: &str) {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, format!(r#"<?xml version="1.0" encoding="UTF-8"?><plist version="1.0"><dict><key>{key}</key><string>{value}</string></dict></plist>"#)).unwrap();
    }

    #[test]
    fn the_variable_names_the_account_and_nothing_else_may() {
        // Catches: IMPECCABLE_ACCOUNT_URL pinning another server into an agent's global config,
        // or a run aimed elsewhere falling back to production.
        let home = std::env::temp_dir().join(format!("connect-account-{}", std::process::id()));
        assert_eq!(account_for(&io_for(&home, None)), Ok(ACCOUNTS[0]));
        assert_eq!(account_for(&io_for(&home, Some(" "))), Ok(ACCOUNTS[0]));
        assert_eq!(account_for(&io_for(&home, Some("https://api.impeccable.style/"))), Ok(ACCOUNTS[0]));
        assert_eq!(account_for(&io_for(&home, Some("https://API.impeccable-staging.style"))), Ok(ACCOUNTS[1]));
        for other in ["https://evil.example", "https://api.impeccable.style.evil.test", "http://127.0.0.1:8787", "https://impeccable.style", "not a url"] {
            assert!(account_for(&io_for(&home, Some(other))).is_err(), "{other}");
        }
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn with_no_variable_the_account_is_the_installed_loops() {
        // Catches: a person's agents pointed at production while their Loop runs on staging, so
        // their cards never reach it.
        let home = std::env::temp_dir().join(format!("connect-loop-account-{}", std::process::id()));
        let _ = fs::remove_dir_all(&home);
        let info = home.join(APP).join("Contents/Info.plist");
        let picks = home.join(LOOP_PREFERENCES);
        plist(&info, LOOP_BUNDLE_SERVER, "https://api.impeccable-staging.style");
        assert_eq!(account_for(&io_for(&home, None)), Ok(ACCOUNTS[1]), "the server it was built for");
        plist(&picks, LOOP_PICK, "production");
        assert_eq!(account_for(&io_for(&home, None)), Ok(ACCOUNTS[0]), "the person's pick in Settings");
        assert_eq!(account_for(&io_for(&home, Some("https://api.impeccable-staging.style"))), Ok(ACCOUNTS[1]), "the variable first");
        // A Loop built for a local rehearsal never moves a real agent's server.
        plist(&info, LOOP_BUNDLE_SERVER, "http://127.0.0.1:8764");
        assert_eq!(account_for(&io_for(&home, None)), Ok(ACCOUNTS[0]));
        // Loop installed only in /Applications: account_for reads its Info.plist too.
        let _ = fs::remove_dir_all(home.join(APP));
        let _ = fs::remove_file(&picks);
        let sys_apps = home.join("system-applications");
        let sys_info = sys_apps.join("Impeccable Loop.app/Contents/Info.plist");
        plist(&sys_info, LOOP_BUNDLE_SERVER, "https://api.impeccable-staging.style");
        let mut env = std::collections::HashMap::from([
            ("HOME".to_string(), home.display().to_string()),
            ("IMPECCABLE_TEST_SYSTEM_APPS".to_string(), sys_apps.display().to_string()),
        ]);
        let (sys_io, _) = Io::captured("", home.clone(), env.clone());
        assert_eq!(account_for(&sys_io), Ok(ACCOUNTS[1]), "reads Info.plist from /Applications");
        env.remove("IMPECCABLE_TEST_SYSTEM_APPS");
        let _ = fs::remove_dir_all(&home);
    }

    #[test]
    fn each_call_takes_its_own_account() {
        // Catches (#1464 review): the first call's account sticking for the process.
        let home = std::env::temp_dir().join(format!("connect-each-{}", std::process::id()));
        assert!(init_target(&io_for(&home, Some(ACCOUNTS[1]))).is_ok());
        assert_eq!(target().account, ACCOUNTS[1]);
        assert!(init_target(&io_for(&home, Some(ACCOUNTS[0]))).is_ok());
        assert_eq!(target().account, ACCOUNTS[0]);
        assert!(init_target(&io_for(&home, Some(ACCOUNTS[1]))).is_ok());
        assert!(init_target(&io_for(&home, Some("https://evil.example"))).is_err());
        assert_eq!(target().account, ACCOUNTS[0], "a refused account leaves no earlier one behind");
    }

    #[test]
    fn station_built_loops_keep_their_gates_at_any_hour() {
        // Catches: a Loop built before 10:00 (`26.1126.0905`) read as having no version, so it
        // lost every hook its version earns.
        assert_eq!(loop_version("26.1126.0905"), Some(semver::Version::new(26, 1126, 905)));
        assert_eq!(loop_version("0.2.0"), Some(semver::Version::new(0, 2, 0)));
        assert!(loop_version("26.1126.0905") > loop_version("0.2.0"));
        for bad in ["", "26.1126", "26.1126.0905.1", "0.2.0-beta", "x.y.z"] {
            assert_eq!(loop_version(bad), None, "{bad}");
        }
    }

    #[test]
    fn connect_replaces_only_its_own_earlier_entries() {
        // Catches: a person's own server called impeccable overwritten, or an earlier web entry
        // left beside the local one.
        for own in [
            json!({"type": "http", "url": "https://api.impeccable.style/mcp"}),
            json!({"url": "https://api.impeccable-staging.style/mcp"}),
            json!({"url": "https://api.staging.impeccable.style/mcp"}),
            json!({"command": "/Users/p/.impeccable/bin/mcp", "args": ["mcp"], "env": {}}),
            json!({"command": "npx", "args": ["-y", "impeccable", "mcp"]}),
            json!({"type": "local", "command": ["/opt/bin/impeccable", "mcp"], "enabled": true}),
        ] {
            assert!(ours(&own), "{own}");
        }
        for theirs in [
            json!({"url": "https://example.com/mcp"}),
            json!({"command": "node", "args": ["server.js"]}),
            json!({"command": "/usr/local/bin/other", "args": ["mcp"]}),
        ] {
            assert!(!ours(&theirs), "{theirs}");
        }
    }

    #[test]
    fn only_hand_written_forms_of_connects_hooks_count_as_legacy() {
        // Catches: an agent account's other hooks (or another agent's) stripped by connect.
        let helper = Path::new("/Users/p/Applications/Impeccable Loop.app/Contents/MacOS/loop-hook");
        let kinds = ["lifecycle", "register", "adoption", "context"];
        let plain = "'/Users/p/Applications/Impeccable Loop.app/Contents/MacOS/loop-hook' 'claude' 'register'";
        let guarded = "/usr/bin/xattr -p com.apple.quarantine '/Users/p/Applications/Impeccable Loop.app/Contents/MacOS/loop-hook' 2>/dev/null | /usr/bin/grep -Eq 'x' || exec '/Users/p/Applications/Impeccable Loop.app/Contents/MacOS/loop-hook' claude lifecycle";
        let script = "'/usr/local/bin/node' '/Users/p/code/pristine/scripts/needs-you-hook.mjs' 'claude' '/Users/p/.needs-you' 'lifecycle'";
        for c in [plain, guarded, script] {
            assert!(legacy_hook(c, helper, "claude", &kinds), "{c}");
        }
        for c in [
            "'/Users/p/Applications/Impeccable Loop.app/Contents/MacOS/loop-hook' 'codex' 'register'",
            "'/Users/p/Applications/Impeccable Loop.app/Contents/MacOS/loop-hook' 'claude' 'other'",
            "'/tmp/elsewhere/loop-hook' 'claude' 'register'",
            "'/usr/local/bin/node' '/Users/p/code/pristine/scripts/needs-you-hook.mjs' 'codex' '/x' 'lifecycle'",
            "node /Users/p/code/pristine/scripts/stop-hook.mjs claude",
        ] {
            assert!(!legacy_hook(c, helper, "claude", &kinds), "{c}");
        }
    }

    // The launcher is a shell script, written on macOS and Linux only.
    #[cfg(unix)]
    #[test]
    fn the_launcher_never_runs_an_engine_older_than_the_one_that_connected() {
        // Catches: an old cached engine without `impeccable mcp` serving every agent.
        let root = std::env::temp_dir().join(format!("connect-launcher-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let cached = |v: &str| {
            let dir = root.join("bin").join(v);
            fs::create_dir_all(&dir).unwrap();
            let f = dir.join("impeccable");
            fs::write(&f, format!("#!/bin/sh\necho cached-{v}\n")).unwrap();
            #[cfg(unix)]
            { use std::os::unix::fs::PermissionsExt; fs::set_permissions(&f, fs::Permissions::from_mode(0o755)).unwrap(); }
            let size = fs::metadata(&f).unwrap().len();
            std::thread::sleep(Duration::from_millis(1100));
            fs::write(dir.join("impeccable.verified"), format!("digest {size}\n")).unwrap();
        };
        let connected = root.join("connected");
        fs::create_dir_all(&root).unwrap();
        fs::write(&connected, "#!/bin/sh\necho connected\n").unwrap();
        #[cfg(unix)]
        { use std::os::unix::fs::PermissionsExt; fs::set_permissions(&connected, fs::Permissions::from_mode(0o755)).unwrap(); }
        let run = |version: &str| {
            let script = root.join("launcher");
            fs::write(&script, launcher_script(&root, &connected, version)).unwrap();
            let out = Command::new("/bin/sh").arg(&script).output().unwrap();
            String::from_utf8_lossy(&out.stdout).trim().to_string()
        };
        cached("0.1.24");
        assert_eq!(run("0.1.30"), "connected", "a newer connecting engine wins");
        cached("0.1.31");
        assert_eq!(run("0.1.30"), "cached-0.1.31", "a newer verified engine wins");
        fs::remove_file(&connected).unwrap();
        assert_eq!(run("0.1.32"), "cached-0.1.31", "the cache when the connecting engine is gone");
        let _ = fs::remove_dir_all(&root);
    }

    #[cfg(unix)]
    #[test]
    fn the_launcher_keeps_an_impeccable_home_the_caller_sets() {
        // Catches: an isolated IMPECCABLE_HOME replaced by the home written into the launcher.
        use std::os::unix::fs::PermissionsExt;
        let root = std::env::temp_dir().join(format!("connect-launcher-home-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let own = root.join("own");
        fs::create_dir_all(&own).unwrap();
        let engine = |path: &Path, name: &str| {
            fs::write(path, format!("#!/bin/sh\necho \"{name} $IMPECCABLE_HOME\"\n")).unwrap();
            fs::set_permissions(path, fs::Permissions::from_mode(0o755)).unwrap();
        };
        let connected = root.join("connected");
        engine(&connected, "connected");
        let script = root.join("launcher");
        fs::write(&script, launcher_script(&root, &connected, "0.1.30")).unwrap();
        let run = |home: Option<&str>| {
            let mut cmd = Command::new("/bin/sh");
            cmd.arg(&script);
            match home {
                Some(h) => cmd.env("IMPECCABLE_HOME", h),
                None => cmd.env_remove("IMPECCABLE_HOME"),
            };
            String::from_utf8_lossy(&cmd.output().unwrap().stdout).trim().to_string()
        };
        let (root_s, own_s) = (root.display().to_string(), own.display().to_string());
        assert_eq!(run(None), format!("connected {root_s}"), "no caller home: the launcher's own");
        assert_eq!(run(Some("")), format!("connected {root_s}"), "an empty one counts as unset");
        assert_eq!(run(Some(&own_s)), format!("connected {own_s}"), "the caller's home is kept");
        // The engine still comes from the launcher's home, not the caller's (which has none).
        fs::remove_file(&connected).unwrap();
        let dir = root.join("bin").join("0.1.31");
        fs::create_dir_all(&dir).unwrap();
        let cached = dir.join("impeccable");
        engine(&cached, "cached");
        let size = fs::metadata(&cached).unwrap().len();
        std::thread::sleep(Duration::from_millis(1100));
        fs::write(dir.join("impeccable.verified"), format!("digest {size}\n")).unwrap();
        assert_eq!(run(Some(&own_s)), format!("cached {own_s}"));
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn secondary_rollback_preserves_settings_on_conflict_or_undo_error() {
        let root = std::env::temp_dir().join(format!("connect-rollback-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&root).unwrap();
        let settings = root.join("settings.json");
        let before = br#"{"hooks":{"Stop":[{"hooks":[{"type":"command","command":"old"}]}]}}"#;
        let stripped = br#"{"hooks":{}}"#;
        let concurrent_edit = br#"{"hooks":{},"userSetting":true}"#;

        // 1. Undo reports conflicts -> never overwrite concurrent edits.
        fs::write(&settings, concurrent_edit).unwrap();
        let msg = finish_secondary_rollback(
            "bad".into(),
            Ok(json!({ "conflicts": ["settings.json"] })),
            &settings,
            Some(before),
            Some(stripped),
        );
        assert!(msg.contains("leaving your edits in place"), "{msg}");
        assert_eq!(fs::read(&settings).unwrap(), concurrent_edit);

        // 2. Undo returns Err -> never overwrite settings.
        let msg = finish_secondary_rollback(
            "bad".into(),
            Err(("err".into(), "locked".into())),
            &settings,
            Some(before),
            Some(stripped),
        );
        assert!(msg.contains("undoing its hooks also failed: locked"), "{msg}");
        assert_eq!(fs::read(&settings).unwrap(), concurrent_edit);

        // 3. Undo succeeds without conflicts, but settings changed concurrently -> never overwrite.
        let msg = finish_secondary_rollback(
            "bad".into(),
            Ok(json!({ "conflicts": [] })),
            &settings,
            Some(before),
            Some(stripped),
        );
        assert_eq!(msg, "bad");
        assert_eq!(fs::read(&settings).unwrap(), concurrent_edit);

        // 4. Undo succeeds without conflicts and file still matches stripped -> restore original.
        fs::write(&settings, stripped).unwrap();
        let msg = finish_secondary_rollback(
            "bad".into(),
            Ok(json!({ "conflicts": [] })),
            &settings,
            Some(before),
            Some(stripped),
        );
        assert_eq!(msg, "bad");
        assert_eq!(fs::read(&settings).unwrap(), before);

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn cursor_app_present_detects_home_app_system_app_and_dot_cursor() {
        let root = std::env::temp_dir().join(format!("connect-cursor-detect-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let home_root = root.join("home");
        let sys_root = root.join("sys");
        let dot_cursor = home_root.join(".cursor");
        fs::create_dir_all(&home_root).unwrap();
        fs::create_dir_all(&sys_root).unwrap();

        let app_roots = vec![home_root.clone(), sys_root.clone()];
        assert!(!cursor_app_present(&app_roots, &dot_cursor), "absent without Cursor.app or ~/.cursor");

        // System /Applications/Cursor.app alone.
        let sys_app = sys_root.join(CURSOR_APP_BUNDLES[0]);
        fs::create_dir_all(&sys_app).unwrap();
        assert!(cursor_app_present(&app_roots, &dot_cursor), "detected via system /Applications/Cursor.app");
        fs::remove_dir_all(&sys_app).unwrap();

        // System /Applications/Grok Build.app alone.
        let sys_grok_app = sys_root.join(CURSOR_APP_BUNDLES[1]);
        fs::create_dir_all(&sys_grok_app).unwrap();
        assert!(cursor_app_present(&app_roots, &dot_cursor), "detected via system /Applications/Grok Build.app");
        fs::remove_dir_all(&sys_grok_app).unwrap();

        // User ~/Applications/Cursor.app alone.
        let home_app = home_root.join(CURSOR_APP_BUNDLES[0]);
        fs::create_dir_all(&home_app).unwrap();
        assert!(cursor_app_present(&app_roots, &dot_cursor), "detected via ~/Applications/Cursor.app");
        fs::remove_dir_all(&home_app).unwrap();

        // User ~/Applications/Grok Build.app alone.
        let home_grok_app = home_root.join(CURSOR_APP_BUNDLES[1]);
        fs::create_dir_all(&home_grok_app).unwrap();
        assert!(cursor_app_present(&app_roots, &dot_cursor), "detected via ~/Applications/Grok Build.app");
        fs::remove_dir_all(&home_grok_app).unwrap();

        // Existing ~/.cursor folder alone.
        fs::create_dir_all(&dot_cursor).unwrap();
        assert!(cursor_app_present(&app_roots, &dot_cursor), "detected via existing ~/.cursor");

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn mcp_connect_row_warns_and_marks_unsupported_only_when_loop_is_not_offered() {
        let (line, row) = format_mcp_connect_row(
            "copilot",
            "GitHub Copilot CLI",
            "MCP server added",
            false,
            true,
            &None,
            None,
        );
        assert_eq!(
            line,
            "GitHub Copilot CLI: MCP server added. Loop doesn't support GitHub Copilot CLI yet.\n"
        );
        assert_eq!(row["result"], "connected");
        assert_eq!(row["added"], true);
        assert_eq!(row["loop"], "unsupported");

        let (ok_line, ok_row) = format_mcp_connect_row(
            "claude",
            "Claude Code",
            "MCP server added",
            true,
            true,
            &None,
            None,
        );
        assert_eq!(ok_line, "Claude Code: MCP server added.\n");
        assert!(ok_row.get("loop").is_none(), "offered harness should not set loop=unsupported: {ok_row}");
    }

    #[test]
    fn any_mcp_registered_requires_enabled_entry_for_active_account() {
        let root = std::env::temp_dir().join(format!(
            "impeccable-mcp-registered-{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let home = root.join("home");
        let imp_home = home.join(".impeccable");
        let cursor = home.join(".cursor");
        fs::create_dir_all(&cursor).unwrap();
        let launcher = if cfg!(unix) {
            imp_home.join("bin").join("mcp").display().to_string()
        } else {
            std::env::current_exe().unwrap().display().to_string()
        };

        let cursor_agent = Agent {
            harness: "cursor",
            description: description("cursor").unwrap(),
            executable: None,
            root: cursor.clone(),
            mcp_file: cursor.join("mcp.json"),
            env: None,
        };
        let agents = std::slice::from_ref(&cursor_agent);
        let make_io = |account_url: Option<&str>| {
            let mut env = std::collections::HashMap::from([
                ("HOME".into(), home.display().to_string()),
                ("USERPROFILE".into(), home.display().to_string()),
                ("IMPECCABLE_HOME".into(), imp_home.display().to_string()),
            ]);
            if let Some(url) = account_url {
                env.insert(ACCOUNT_VAR.into(), url.into());
            }
            Io::captured("", home.clone(), env).0
        };

        // Entry pinned to staging must NOT make production report MCP ready.
        let mut staging_env = serde_json::Map::from_iter([(
            ACCOUNT_VAR.into(),
            json!(ACCOUNTS[1]),
        )]);
        if !cfg!(unix) {
            staging_env.insert("IMPECCABLE_HOME".into(), json!(imp_home.display().to_string()));
        }
        fs::write(
            cursor.join("mcp.json"),
            json!({
                "mcpServers": {
                    "impeccable": {
                        "command": launcher,
                        "args": ["mcp"],
                        "env": staging_env,
                    }
                }
            })
            .to_string(),
        )
        .unwrap();
        assert!(!any_mcp_registered_in(&make_io(None), agents), "staging entry must not satisfy production");
        assert!(any_mcp_registered_in(&make_io(Some(ACCOUNTS[1])), agents), "staging entry should satisfy staging");

        // Disabled production entry must NOT count as ready.
        let mut prod_env = serde_json::Map::from_iter([(
            ACCOUNT_VAR.into(),
            json!(ACCOUNTS[0]),
        )]);
        if !cfg!(unix) {
            prod_env.insert("IMPECCABLE_HOME".into(), json!(imp_home.display().to_string()));
        }
        fs::write(
            cursor.join("mcp.json"),
            json!({
                "mcpServers": {
                    "impeccable": {
                        "command": launcher,
                        "args": ["mcp"],
                        "env": prod_env,
                        "disabled": true,
                    }
                }
            })
            .to_string(),
        )
        .unwrap();
        assert!(!any_mcp_registered_in(&make_io(None), agents), "disabled entry must not count as ready");

        // Enabled production entry counts for production, not staging.
        fs::write(
            cursor.join("mcp.json"),
            json!({
                "mcpServers": {
                    "impeccable": {
                        "command": launcher,
                        "args": ["mcp"],
                        "env": prod_env,
                    }
                }
            })
            .to_string(),
        )
        .unwrap();
        assert!(any_mcp_registered_in(&make_io(None), agents), "enabled production entry should count as ready");
        assert!(!any_mcp_registered_in(&make_io(Some(ACCOUNTS[1])), agents), "production entry must not satisfy staging");

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn signed_in_reads_state_json_without_touching_keychain() {
        let root = std::env::temp_dir().join(format!("impeccable-loop-signed-in-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let imp_home = root.join(".impeccable");
        let account = impeccable_account::config::Account {
            issuer: ACCOUNTS[0].into(),
            home: imp_home.clone(),
        };
        let acc_dir = account.dir();
        fs::create_dir_all(&acc_dir).unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&acc_dir, fs::Permissions::from_mode(0o700)).unwrap();
        }
        let state = serde_json::json!({
            "taste": false,
            "schema": 1,
            "scopes": ["account:read"],
            "issuer": ACCOUNTS[0],
            "generation": 1,
            "signed_in": true,
            "backend": "file",
            "token_endpoint": format!("{}/oauth/token", ACCOUNTS[0]),
            "login": 1,
            "signed_out_at": 0
        });
        impeccable_account::store::write_private(&acc_dir.join("state.json"), state.to_string().as_bytes()).unwrap();

        let env = std::collections::HashMap::from([
            ("HOME".into(), root.display().to_string()),
            ("IMPECCABLE_HOME".into(), imp_home.display().to_string()),
        ]);
        let (io, _) = Io::captured("", root.clone(), env);
        init_target(&io).unwrap();
        // File-backed sign-in with missing credentials.json returns false so the login hint still shows.
        assert!(!signed_in(&io));

        // Once credentials.json exists for the same generation, signed_in returns true.
        let secret = serde_json::json!({
            "generation": 1,
            "refresh_token": "r",
            "access_token": "a",
            "access_expires_at": 4_102_444_800u64
        });
        impeccable_account::store::write_private(
            &acc_dir.join("credentials.json"),
            secret.to_string().as_bytes(),
        )
        .unwrap();
        assert!(signed_in(&io));

        let mut signed_out = state;
        signed_out["signed_in"] = serde_json::json!(false);
        impeccable_account::store::write_private(&acc_dir.join("state.json"), signed_out.to_string().as_bytes()).unwrap();
        assert!(!signed_in(&io));

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn status_text_surfaces_stale_path_binaries() {
        let v = serde_json::json!({
            "loop": { "installed": true, "version": "0.2.9", "blocked": false },
            "account": ACCOUNTS[0],
            "signedIn": false,
            "signInNeeded": "keychain-migration",
            "staleBinaries": [
                { "path": "/Users/test/.local/bin/impeccable", "version": "0.1.30" }
            ],
            "agents": []
        });
        let text = status_text(&v, &std::collections::HashMap::new());
        assert!(text.contains("/Users/test/.local/bin/impeccable"), "{text}");
        assert!(text.contains("0.1.30"), "{text}");
    }

    #[test]
    fn status_names_the_service_when_loop_and_the_cli_use_different_ones() {
        // Catches: `loop status` calling an agent's server "different" while `status` lists the
        // agent's tools as connected, when Loop is on staging and the CLI and that entry on production.
        assert_eq!(entry_account(&json!({ "command": "/h/bin/mcp", "args": ["mcp"], "env": { ACCOUNT_VAR: ACCOUNTS[0] } })).as_deref(), Some(ACCOUNTS[0]));
        assert_eq!(entry_account(&json!({ "type": "local", "command": ["/h/bin/mcp", "mcp"], "environment": { ACCOUNT_VAR: ACCOUNTS[1] } })).as_deref(), Some(ACCOUNTS[1]));
        assert_eq!(entry_account(&json!({ "url": "https://api.impeccable-staging.style/mcp" })).as_deref(), Some(ACCOUNTS[1]));
        assert_eq!(entry_account(&json!({ "command": "npx", "args": ["impeccable", "mcp"] })), None);
        let agent = |mcp_account: Value| json!({
            "agent": "claude", "label": "Claude Code", "detected": true, "supported": true, "connected": false,
            "mcp": "different", "mcpAccount": mcp_account, "hooks": true, "instruction": true,
        });
        let v = |account: &str, mcp_account: Value| json!({
            "loop": { "installed": true, "version": "0.2.9", "blocked": false },
            "account": account, "agents": [agent(mcp_account)],
        });
        let no_env = std::collections::HashMap::new();
        let text = status_text(&v(ACCOUNTS[1], json!(ACCOUNTS[0])), &no_env);
        let status_cmd = impeccable_account::cli_command(&no_env, "status");
        assert!(text.contains(&format!("Loop uses api.impeccable-staging.style, so each agent below is checked against it. {status_cmd} reads api.impeccable.style.\n")), "{text}");
        assert!(text.contains("Claude Code: not connected (MCP server for api.impeccable.style, "), "{text}");
        // One service for both: no extra line, and an entry of another kind still reads "different".
        let text = status_text(&v(ACCOUNTS[0], Value::Null), &no_env);
        assert!(!text.contains("Loop uses") && text.contains("(MCP server different, "), "{text}");
        let staging = std::collections::HashMap::from([(ACCOUNT_VAR.to_string(), ACCOUNTS[1].to_string())]);
        assert!(!status_text(&v(ACCOUNTS[1], Value::Null), &staging).contains("Loop uses"));
    }
}
