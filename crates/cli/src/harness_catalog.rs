//! `impeccable harnesses --catalog` (REN-3043): one JSON document that joins the four places the engine declares
//! harnesses, under one id per harness, so Pristine's admin page and Loop read what the code says instead of keeping
//! their own lists. Hidden from `--help`, like `switches --catalog`.
//!
//! The four declarations:
//! - `skill`: the providers the skill installs into (`impeccable_skills::providers::skill_harnesses`).
//! - `designHook`: the design-hook manifest each provider gets (`hook_manifest::provider_hook_artifacts`),
//!   Hermes's plugin (`impeccable_context::hermes`) and Pi's extension (`impeccable_context::pi`).
//! - `ruleFile` and `loop`: what `loop connect` writes (`loop_connect::AGENTS`).
//! - `seenRunning`: the harnesses presence recognises by process (`impeccable_mcp::presence`).
//!
//! The tables name one harness differently (`claude`, `claude-code`, `.claude`), so `SAME_HARNESS` maps the
//! differing names onto one id. It is the only hand-kept part, and the tests fail when a table gains a name that
//! maps to no harness or to two. A capability a harness lacks is `null` or `false`, never left out.

use serde_json::{json, Value};

use crate::loop_connect::{loop_harnesses, LoopHarness};
use impeccable_skills::hook_manifest::provider_hook_artifacts;
use impeccable_skills::providers::{skill_harnesses, DEFAULT_TARGETS};

pub const SCHEMA: u32 = 1;

/// Names one table uses for a harness another table names differently: (name, catalog id).
const SAME_HARNESS: &[(&str, &str)] = &[
    // The skill's provider `.github` is GitHub Copilot; Loop and presence call it `copilot`.
    ("github", "copilot"),
    // Presence's names.
    ("claude-code", "claude"),
    ("gemini-cli", "gemini"),
];

/// The skill's providers whose design hook is a plugin rather than a hook manifest: Hermes's plugin and Pi's
/// extension.
const HERMES_PROVIDER: &str = ".hermes";
const PI_PROVIDER: &str = ".pi";

fn id_of(name: &str) -> &str {
    SAME_HARNESS.iter().find(|(n, _)| *n == name).map(|(_, id)| *id).unwrap_or(name)
}

struct Entry {
    id: String,
    label: Option<&'static str>,
    names: Vec<String>,
    skill: Option<(&'static str, &'static str)>,
    loop_row: Option<LoopHarness>,
    seen: bool,
}

fn entry<'a>(entries: &'a mut Vec<Entry>, name: &str) -> &'a mut Entry {
    let id = id_of(name).to_string();
    let at = match entries.iter().position(|e| e.id == id) {
        Some(at) => at,
        None => {
            entries.push(Entry { id: id.clone(), label: None, names: Vec::new(), skill: None, loop_row: None, seen: false });
            entries.len() - 1
        }
    };
    let e = &mut entries[at];
    if name != e.id && !e.names.iter().any(|n| n == name) {
        e.names.push(name.to_string());
    }
    e
}

fn entries() -> Vec<Entry> {
    let mut out: Vec<Entry> = Vec::new();
    for (dir, label, input) in skill_harnesses() {
        let e = entry(&mut out, input);
        e.label.get_or_insert(label);
        e.skill = Some((dir, label));
    }
    for row in loop_harnesses() {
        let e = entry(&mut out, row.harness);
        e.label.get_or_insert(row.label);
        e.loop_row = Some(row);
    }
    for (_, harness) in impeccable_mcp::presence::harnesses_seen() {
        entry(&mut out, harness).seen = true;
    }
    out
}

fn design_hook(dir: &str, shared: bool) -> Value {
    if dir == HERMES_PROVIDER {
        return json!({ "file": null, "plugin": impeccable_context::hermes::PLUGIN_NAME });
    }
    if dir == PI_PROVIDER {
        return json!({ "file": null, "plugin": impeccable_context::pi::EXTENSION_NAME });
    }
    // A harness that reads another's provider dir (Replit on `.agents`) gets that provider's hook files, which
    // belong to the other harness (`.agents` writes Codex's `.codex/hooks.json`), so it has no design hook of its own.
    if shared {
        return Value::Null;
    }
    match provider_hook_artifacts(dir).first() {
        Some(spec) => json!({ "file": format!("{}/{}", spec.dest_provider, spec.dest_rel.unwrap_or(spec.rel)), "plugin": null }),
        None => Value::Null,
    }
}

/// The catalog document.
pub fn catalog() -> Value {
    let all = entries();
    let dir_count = |dir: &str| all.iter().filter(|e| e.skill.is_some_and(|(d, _)| d == dir)).count();
    let harnesses: Vec<Value> = all
        .iter()
        .map(|e| {
            let mut aliases = e.names.clone();
            let mut shared = false;
            if let Some((dir, label)) = e.skill {
                // A dir several harnesses read belongs to its own provider row; the others only share it.
                shared = dir_count(dir) > 1 && impeccable_skills::providers::provider_display_name(dir) != label;
                // A provider dir names a harness only when one harness has it.
                if dir_count(dir) == 1 && dir != e.id {
                    aliases.push(dir.to_string());
                }
            }
            aliases.sort();
            let skill = e.skill.map(|(dir, _)| json!({ "dir": dir, "default": DEFAULT_TARGETS.contains(&dir) }));
            let design = e.skill.map(|(dir, _)| design_hook(dir, shared)).unwrap_or(Value::Null);
            let loop_value = e.loop_row.as_ref().map(|l| {
                json!({
                    "mcp": l.mcp,
                    "wakes": l.wakes_via.map(|via| json!({ "via": via, "since": l.wakes_since })),
                    "questionHook": l.question_hook,
                    "context": l.context,
                    "presence": l.presence,
                    "approvesTools": l.approves_tools,
                    "offered": l.offered,
                })
            });
            json!({
                "id": e.id,
                "label": e.label.unwrap_or(e.id.as_str()),
                "aliases": aliases,
                "skill": skill,
                "designHook": design,
                "ruleFile": e.loop_row.as_ref().map(|l| l.rule_file),
                "loop": loop_value,
                "seenRunning": e.seen,
            })
        })
        .collect();
    json!({ "schema": SCHEMA, "engine": env!("CARGO_PKG_VERSION"), "harnesses": harnesses })
}

/// `impeccable harnesses --catalog`.
pub(crate) fn run(args: &[String], io: &mut impeccable_common::Io) -> i32 {
    match args {
        [flag] if flag == "--catalog" => {
            io.out(&format!("{}\n", catalog()));
            0
        }
        _ => {
            io.err("Usage: impeccable harnesses --catalog\n");
            2
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn harnesses() -> Vec<Value> {
        catalog()["harnesses"].as_array().unwrap().clone()
    }

    /// The harnesses whose id or aliases hold `name`.
    fn holding(name: &str) -> Vec<String> {
        harnesses()
            .iter()
            .filter(|h| h["id"] == name || h["aliases"].as_array().unwrap().iter().any(|a| a == name))
            .map(|h| h["id"].as_str().unwrap().to_string())
            .collect()
    }

    #[test]
    fn ids_are_unique() {
        let ids: Vec<String> = harnesses().iter().map(|h| h["id"].as_str().unwrap().to_string()).collect();
        let mut sorted = ids.clone();
        sorted.sort();
        sorted.dedup();
        assert_eq!(sorted.len(), ids.len(), "duplicate ids in {ids:?}");
    }

    #[test]
    fn every_declared_harness_appears_exactly_once() {
        for (_, _, input) in skill_harnesses() {
            let found = holding(input);
            assert_eq!(found.len(), 1, "skill harness {input} is in {found:?}");
            let h = harnesses().into_iter().find(|h| h["id"] == found[0]).unwrap();
            assert!(h["skill"].is_object(), "{input} lost its skill row");
        }
        for row in loop_harnesses() {
            let found = holding(row.harness);
            assert_eq!(found.len(), 1, "Loop harness {} is in {found:?}", row.harness);
            let h = harnesses().into_iter().find(|h| h["id"] == found[0]).unwrap();
            assert!(h["loop"].is_object(), "{} lost its Loop row", row.harness);
            assert_eq!(h["ruleFile"], row.rule_file);
        }
        for (exe, harness) in impeccable_mcp::presence::harnesses_seen() {
            let found = holding(harness);
            assert_eq!(found.len(), 1, "presence harness {harness} ({exe}) is in {found:?}");
            let h = harnesses().into_iter().find(|h| h["id"] == found[0]).unwrap();
            assert_eq!(h["seenRunning"], true, "{harness}");
        }
        // Every hook manifest belongs to exactly one harness's designHook.
        for (dir, _, _) in skill_harnesses() {
            if let Some(spec) = provider_hook_artifacts(dir).first() {
                let file = format!("{}/{}", spec.dest_provider, spec.dest_rel.unwrap_or(spec.rel));
                let owners = harnesses().iter().filter(|h| h["designHook"]["file"] == file.as_str()).count();
                assert_eq!(owners, 1, "{file} has {owners} owners");
            }
        }
        // Each alias rewrite names a harness some table declares.
        for (name, id) in SAME_HARNESS {
            assert_eq!(holding(name), vec![id.to_string()], "{name}");
        }
    }

    #[test]
    fn a_missing_capability_is_null_or_false_never_omitted() {
        for h in harnesses() {
            let o = h.as_object().unwrap();
            for key in ["id", "label", "aliases", "skill", "designHook", "ruleFile", "loop", "seenRunning"] {
                assert!(o.contains_key(key), "{} has no {key}", h["id"]);
            }
            if let Some(l) = h["loop"].as_object() {
                for key in ["mcp", "wakes", "questionHook", "context", "presence", "approvesTools", "offered"] {
                    assert!(l.contains_key(key), "{} loop has no {key}", h["id"]);
                }
            }
        }
    }

    #[test]
    fn joins_the_tables_for_claude_and_codex() {
        let all = harnesses();
        let claude = all.iter().find(|h| h["id"] == "claude").unwrap();
        assert_eq!(claude["label"], "Claude Code");
        assert_eq!(claude["aliases"], json!([".claude", "claude-code"]));
        assert_eq!(claude["skill"], json!({ "dir": ".claude", "default": true }));
        assert_eq!(claude["ruleFile"], "CLAUDE.md");
        assert_eq!(claude["loop"]["wakes"], json!({ "via": "hooks", "since": null }));
        assert_eq!(claude["loop"]["questionHook"], true);
        assert_eq!(claude["seenRunning"], true);
        let codex = all.iter().find(|h| h["id"] == "codex").unwrap();
        assert_eq!(codex["loop"]["wakes"]["since"], "0.1.4", "Codex waits through its Stop hold, from Loop 0.1.4");
        assert_eq!(codex["designHook"]["file"], ".codex/hooks.json");
        let replit = all.iter().find(|h| h["id"] == "replit").unwrap();
        assert_eq!(replit["designHook"], Value::Null, "Replit reads Codex's dir, and the hook there is Codex's");
        for id in ["hermes", "pi"] {
            let plugin = all.iter().find(|h| h["id"] == id).unwrap();
            assert_eq!(plugin["designHook"], json!({ "file": null, "plugin": "impeccable-design-hook" }), "{id}");
        }
        assert_eq!(replit["loop"], Value::Null);
        let antigravity = all.iter().find(|h| h["id"] == "antigravity").unwrap();
        assert_eq!(antigravity["loop"]["offered"], true, "Loop is offered in Antigravity again (REN-3139)");
        assert_eq!(claude["loop"]["offered"], true);
        let copilot = all.iter().find(|h| h["id"] == "copilot").unwrap();
        assert!(copilot["aliases"].as_array().unwrap().iter().any(|a| a == "github"));
        assert_eq!(copilot["loop"]["wakes"]["since"], "0.2.0");
    }
}
