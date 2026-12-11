use super::mcp::{find_peer_mcp_record, find_peer_mcp_record_from_journal};
use super::resources::block_body;
use super::*;

pub(super) fn targets(s: &Spec) -> Vec<PathBuf> {
    let mut out = Vec::new();
    if !s.hooks.is_empty() {
        match s.harness.as_str() {
            "claude" => out.push(s.root.join("settings.json")),
            "codex" => out.extend([s.root.join("hooks.json"), s.root.join("config.toml")]),
            "cursor" | "copilot" | "antigravity" => out.push(render::hooks_file(s)),
            _ => unreachable!(),
        }
    }
    if s.wake_plugin.is_some() { out.push(render::hooks_file(s)); }
    if !s.mcp_approvals.is_empty() {
        let path = s.root.join(match s.harness.as_str() {
            "cursor" => "cli-config.json",
            "antigravity" => "antigravity-cli/settings.json",
            _ => "config.toml",
        });
        if !out.contains(&path) {
            out.push(path);
        }
    }
    if !s.mcp_entries.is_empty() {
        out.push(s.root.join(match s.harness.as_str() { "copilot" => "mcp-config.json", "opencode" => "opencode.json", "antigravity" => "config/mcp_config.json", _ => "mcp.json" }));
    }
    if s.instruction.is_some() {
        out.push(render::rule_file(s));
    }
    out
}
/// Planning a dedicated hooks file must not create its missing parent directory.
pub(super) fn physical_target(s: &Spec, path: &Path) -> Result<PathBuf, (&'static str, String, i32)> {
    if let Some(parent) = path.parent().filter(|p| render::own_dirs(s).iter().any(|d| d == p)) {
        if matches!(fs::symlink_metadata(parent), Err(e) if e.kind() == io::ErrorKind::NotFound) {
            return Ok(canonical_target(parent)?.join(path.file_name().unwrap()));
        }
    }
    canonical_target(path)
}

pub(super) fn plan(
    s: &Spec,
    j: Option<&Journal>,
    home: &Path,
) -> Result<Value, (&'static str, String, i32)> {
    let mut resources = Vec::new();
    for path in targets(s) {
        let before = fs::read(&path).ok();
        let _physical = physical_target(s, &path)?;
        let after = render(s, &path, before.as_deref())?;
        let change = match (&before, after.as_slice()) {
            (None, []) => "unchanged",
            (None, _) => "create",
            (Some(b), a) if b == a => "unchanged",
            (Some(_), _) => "update",
        };
        let will_reformat = change == "update"
            && path
                .extension()
                .is_some_and(|extension| extension == "json")
            && before.as_deref().is_some_and(|bytes| {
                render::parse_unique_json(bytes)
                    .ok()
                    .and_then(|value| serde_json::to_vec_pretty(&value).ok())
                    .is_none_or(|mut canonical| {
                        canonical.push(b'\n');
                        canonical != bytes
                    })
            });
        resources.push(json!({"path":path,"change":change,"willReformat":will_reformat}));
    }
    let mut mcp_servers = Vec::new();
    for server in &s.mcp_servers {
        let own = j.and_then(|journal| {
            journal
                .resources
                .iter()
                .find(|resource| resource.resource_id == mcp_resource_id(s, &server.name))
        });
        let peer = find_peer_mcp_record_from_journal(j, s, &server.name)
            .or_else(|| find_peer_mcp_record(home, s, &server.name));
        let observed = mcp_get(s, &server.name)?;
        let desired = mcp_config(server);
        let change = if own.is_some_and(|resource| resource.last_written_value == desired)
            || peer
                .as_ref()
                .is_some_and(|resource| resource.last_written_value == desired)
        {
            if observed.as_ref() == Some(&desired) {
                "unchanged"
            } else {
                "conflict"
            }
        } else if observed.is_some() {
            "conflict"
        } else {
            "create"
        };
        mcp_servers.push(json!({"name":server.name,"change":change}));
    }
    Ok(
        json!({"installation":s.root,"resources":resources,"mcpServers":mcp_servers,"previouslyApplied":j.is_some()}),
    )
}
pub(super) fn status(s: &Spec, j: Option<&Journal>) -> Result<Value, (&'static str, String, i32)> {
    let mut resources = Vec::new();
    if let Some(j) = j {
        for r in &j.resources {
            let matches = resource_matches(s, j, r)?;
            let state = if matches {
                format!("{:?}", r.state).to_lowercase()
            } else {
                "conflict".into()
            };
            resources.push(json!({"resourceId":r.resource_id,"kind":r.kind,"path":r.path,"state":state,"claims":r.claims}));
        }
    }
    Ok(
        json!({"installation":s.root,"installed":j.is_some(),"effective":!(s.harness=="codex"&&s.root.join("AGENTS.override.md").exists()),"manualActions":if s.harness=="codex"&&!s.hooks.is_empty(){vec!["Approve hooks via /hooks","Trust this folder"]}else{vec![]},"resources":resources}),
    )
}
pub(super) fn resource_matches(
    s: &Spec,
    journal: &Journal,
    resource: &ResourceRecord,
) -> Result<bool, (&'static str, String, i32)> {
    if resource.kind == "mcp-server" {
        let name = resource
            .last_written_value
            .get("name")
            .and_then(Value::as_str)
            .unwrap_or_default();
        return Ok(mcp_get(s, name)?.as_ref() == Some(&resource.last_written_value));
    }
    let Some(bytes) = fs::read(&resource.path).ok() else {
        return Ok(false);
    };
    match resource.kind.as_str() {
        "hook" => {
            let Ok(document) =
                render::parse_unique_json_for(&bytes, render::jsonc_allowed(&s.harness))
            else {
                return Ok(false);
            };
            let Some(root) = document.as_object() else {
                return Ok(false);
            };
            let Some(hooks) = root.get(journal.spec.hooks_key()).and_then(Value::as_object) else {
                return Ok(false);
            };
            // A named hook the person switched off (Antigravity's `enabled: false`) isn't there.
            if hooks.get("enabled") == Some(&Value::Bool(false)) {
                return Ok(false);
            }
            for hook in &journal.spec.hooks {
                let entry = hook.entry(&s.harness);
                if entry == resource.last_written_value
                    && hooks
                        .get(&hook.event)
                        .and_then(Value::as_array)
                        .is_some_and(|entries| entries.contains(&entry))
                {
                    return Ok(true);
                }
            }
            Ok(false)
        }
        "instruction-block" => {
            let Some(expected) = resource.last_written_value.as_str() else {
                return Ok(false);
            };
            let text = String::from_utf8_lossy(&bytes);
            let start = format!("<!-- impeccable:{} start -->", journal.spec.owner);
            let end = format!("<!-- impeccable:{} end -->", journal.spec.owner);
            let Some(body) = block_body(&text, &start, &end) else {
                return Ok(false);
            };
            Ok(body == expected)
        }
        "json-entries" => {
            // Select the format from the logical target so a symlink to a file with another name
            // (e.g. antigravity-cli/settings.json -> custom.json) still runs its entries/approvals check.
            let Some(logical) = targets(&journal.spec)
                .into_iter()
                .filter(|p| render::json_entries_file(&journal.spec, p))
                .find(|p| canonical_target(p).is_ok_and(|physical| physical == resource.path))
            else {
                return Ok(false);
            };
            Ok(render::render(s, &logical, Some(&bytes))? == bytes)
        }
        "mcp-approval" => {
            let text = String::from_utf8_lossy(&bytes);
            let path = resource.path.display().to_string();
            // This resource's own server, found by its id: another server with the same mode
            // must not stand in for it.
            Ok(journal.spec.mcp_approvals.iter().any(|a| {
                crate::resources::resource_id(&journal.spec, "mcp-approval", &path, &a.server)
                    == resource.resource_id
                    && resource.last_written_value.as_str() == Some(a.mode.as_str())
                    && render::approval_value(&text, &a.server).as_deref() == Some(a.mode.as_str())
            }))
        }
        "setting" => Ok(String::from_utf8_lossy(&bytes)
            .lines()
            .scan(false, |in_features, line| {
                let trimmed = line.trim();
                if trimmed.starts_with('[') && trimmed.ends_with(']') {
                    *in_features = trimmed == "[features]";
                }
                Some(*in_features && trimmed == "hooks = true")
            })
            .any(|is_enabled| is_enabled)),
        _ => Ok(journal
            .snapshots
            .iter()
            .find(|snapshot| snapshot.path == resource.path)
            .is_some_and(|snapshot| hex(&Sha256::digest(&bytes)) == snapshot.written_hash)),
    }
}
