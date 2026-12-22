//! JS: skill/scripts/hook.mjs (`impeccable hook`) and hook-lib.mjs
//! `runHook` / `runStopHook`: the PostToolUse per-edit pass and the Stop deep
//! pass. Always exits 0; stdout is one JSON document or nothing.

use impeccable_core::findings::Finding;
use impeccable_core::js;
use impeccable_detect::file_system::uses_html_engine;
use serde_json::{Map, Value};
use std::collections::{HashMap, HashSet};

use crate::edit_scope;
use crate::hook_lib::*;
use crate::stop_baseline;
use crate::util::{
    exists, iso_now, jsp, node_read_error, now_ms, str_field, truthy_value, utf16_len,
};

/// JS `runHook` / `runStopHook` result: `{ exitCode: 0, stdout, audit }`.
pub struct RunResult {
    pub stdout: String,
    pub audit: Map<String, Value>,
}

fn ms_since(started: f64) -> Value {
    Value::from((now_ms() - started).max(0.0) as u64)
}

fn with(audit: &Map<String, Value>, extra: Vec<(&str, Value)>) -> Map<String, Value> {
    let mut out = audit.clone();
    for (k, v) in extra {
        out.insert(k.to_string(), v);
    }
    out
}

fn result(audit: &Map<String, Value>, extra: Vec<(&str, Value)>) -> RunResult {
    RunResult {
        stdout: String::new(),
        audit: with(audit, extra),
    }
}

/// Parse stdin the way `runHook` does: `Err` for malformed JSON, `Ok(None)`
/// for a parsed non-object.
fn parse_event(stdin: &str) -> Result<Option<Map<String, Value>>, ()> {
    match serde_json::from_str::<Value>(stdin) {
        Ok(Value::Object(o)) => Ok(Some(o)),
        Ok(_) => Ok(None),
        Err(_) => Err(()),
    }
}

/// `event.session_id || 'unknown'` as the cache key; `None` when absent.
fn session_id_of(event: &Map<String, Value>) -> Option<Value> {
    event
        .get("session_id")
        .filter(|v| truthy_value(Some(v)))
        .cloned()
}

/// Cursor's cap on a hook's `additional_context` (characters, after trim).
const CURSOR_ADDITIONAL_CONTEXT_MAX_CHARS: f64 = 10_000.0;

fn session_key(v: &Option<Value>) -> String {
    match v {
        Some(v) => crate::util::js_string(v),
        None => "unknown".to_string(),
    }
}

/// Records the root whose cache this edit just wrote, so a Stop from a
/// session cwd above it finds it (#1101). Only for a named session, and only
/// for harnesses that run a Stop pass: Cursor and GitHub Copilot install none.
fn record_session_root(rt: &Runtime, harness: &str, session_value: &Option<Value>, project_cwd: &str) {
    if session_value.is_none() || matches!(harness, "cursor" | "github") {
        return;
    }
    crate::hook_sessions::record_root(rt, &session_key(session_value), project_cwd);
}

/// JS: runHook({ stdinJson, env, cwd })
pub fn run_hook(rt: &Runtime, stdin: &str) -> RunResult {
    let mut audit: Map<String, Value> = Map::new();
    audit.insert("ts".into(), Value::String(iso_now()));
    audit.insert("event".into(), Value::String("PostToolUse".into()));

    if depth_is_set(rt.env("IMPECCABLE_HOOK_DEPTH")) || depth_is_set(rt.env("CLAUDE_HOOK_DEPTH")) {
        return result(
            &audit,
            vec![
                ("reentrant", Value::Bool(true)),
                ("durationMs", Value::from(0)),
            ],
        );
    }
    if truthy(rt.env("IMPECCABLE_HOOK_DISABLED")) {
        return result(
            &audit,
            vec![
                ("skipped", Value::from("env-disabled")),
                ("durationMs", Value::from(0)),
            ],
        );
    }
    let started = now_ms();

    let event = match parse_event(stdin) {
        Err(()) => {
            return result(
                &audit,
                vec![
                    ("skipped", Value::from("stdin-malformed")),
                    ("durationMs", ms_since(started)),
                ],
            )
        }
        Ok(None) => {
            return result(
                &audit,
                vec![
                    ("skipped", Value::from("stdin-empty")),
                    ("durationMs", ms_since(started)),
                ],
            )
        }
        Ok(Some(e)) => e,
    };

    let harness = resolve_harness(rt, Some(&event));
    let raw_event = event.clone();
    let event = normalize_hook_event(rt, &event, &rt.proc_cwd, harness);
    audit.insert("harness".into(), Value::from(harness));

    let session_cwd = str_field(&event, "cwd").unwrap_or(&rt.proc_cwd).to_string();
    let primary_files = normalize_scan_targets(
        rt,
        &resolve_target_files(rt, &event, &session_cwd),
        &session_cwd,
    );
    let project_cwd =
        resolve_cache_cwd(rt, primary_files.first().map(String::as_str), &session_cwd);
    audit.insert("cwd".into(), Value::String(project_cwd.clone()));
    let session_value = session_id_of(&event);
    audit.insert(
        "session".into(),
        session_value.clone().unwrap_or(Value::Null),
    );
    if let Some(tool) = event.get("tool_name").filter(|v| truthy_value(Some(v))) {
        audit.insert("tool".into(), tool.clone());
    }

    if primary_files.is_empty() {
        return result(
            &audit,
            vec![
                ("skipped", Value::from("no-file-path")),
                ("durationMs", ms_since(started)),
            ],
        );
    }

    let mut config = read_config(&project_cwd);
    if harness == "cursor" {
        // Cursor rejects a postToolUse `additional_context` longer than
        // 10,000 characters and drops it, so a raised `limits.maxChars`
        // must not push the findings past that.
        config.limits.max_chars = config.limits.max_chars.min(CURSOR_ADDITIONAL_CONTEXT_MAX_CHARS);
    }
    if !config.enabled {
        let any_nested_enabled = primary_files.iter().any(|f| {
            let root =
                impeccable_detect::config::find_config_root(f, &project_cwd, &rt.homedir());
            root != project_cwd && read_config(&root).enabled
        });
        if !any_nested_enabled {
            return result(
                &audit,
                vec![
                    ("skipped", Value::from("config-disabled")),
                    ("durationMs", ms_since(started)),
                ],
            );
        }
    }

    // Fast exit for non-UI files (docs, migrations, configs, backend code, or
    // plain scripts outside Impeccable projects) BEFORE expanding targets,
    // resolving platform, creating a hook claim file, or touching any cache (#2003).
    let mut eligible_primaries: Vec<String> = Vec::with_capacity(primary_files.len());
    let mut pre_skip = "no-scannable-file";
    for file_path in &primary_files {
        if has_path_traversal(file_path) || is_sensitive_path(file_path) {
            audit.insert("file".into(), Value::String(file_path.clone()));
            pre_skip = "sensitive";
            continue;
        }
        if is_generated_path(file_path) {
            audit.insert("file".into(), Value::String(file_path.clone()));
            pre_skip = "generated";
            continue;
        }
        let file_root =
            impeccable_detect::config::find_config_root(file_path, &project_cwd, &rt.homedir());
        let file_cfg = if file_root != project_cwd {
            Some(read_config(&file_root))
        } else {
            None
        };
        let active_cfg = file_cfg.as_ref().unwrap_or(&config);
        let ext = js::to_lower_case(&jsp::extname(file_path));
        let configured = match_configured_extension(file_path, &active_cfg.extensions);
        let ext_label = configured
            .map(|c| c.ext.clone())
            .unwrap_or_else(|| ext.clone());
        if !ALLOWED_EXTS.contains(&ext.as_str()) && configured.is_none() {
            audit.insert("file".into(), Value::String(file_path.clone()));
            audit.insert("ext".into(), Value::String(ext_label));
            pre_skip = "extension";
            continue;
        }
        if plain_script_out_of_scope(&ext, configured.is_some(), &file_root, &rt.env) {
            audit.insert("file".into(), Value::String(file_path.clone()));
            audit.insert("ext".into(), Value::String(ext_label));
            pre_skip = "plain-script";
            continue;
        }
        if is_ignored_file(&rt.proc_cwd, file_path, &file_root, &active_cfg.ignore_files) {
            audit.insert("file".into(), Value::String(file_path.clone()));
            audit.insert("ext".into(), Value::String(ext_label));
            pre_skip = "config-ignore-file";
            continue;
        }
        if !exists(file_path) {
            audit.insert("file".into(), Value::String(file_path.clone()));
            audit.insert("ext".into(), Value::String(ext_label));
            pre_skip = "file-missing";
            continue;
        }
        if !is_scan_target_inside_project(rt, file_path, &project_cwd) {
            audit.insert("file".into(), Value::String(file_path.clone()));
            audit.insert("ext".into(), Value::String(ext_label));
            pre_skip = "outside-project";
            continue;
        }
        eligible_primaries.push(file_path.clone());
    }
    if eligible_primaries.is_empty() {
        return result(
            &audit,
            vec![
                ("skipped", Value::from(pre_skip)),
                ("durationMs", ms_since(started)),
            ],
        );
    }

    // Native source in a native project is left alone; its web code is
    // scanned with the stylesheets it pulls in, as a web project's is (#1644).
    let project = resolve_project_platform(rt, &project_cwd);
    let target_files = if project.is_native() {
        let kept: Vec<String> = eligible_primaries.iter().filter(|file| !project.skips(file)).cloned().collect();
        if kept.is_empty() { Vec::new() } else { expand_scan_targets(rt, &kept, &project_cwd) }
    } else {
        expand_scan_targets(rt, &eligible_primaries, &project_cwd)
    };
    if target_files.is_empty() {
        return result(
            &audit,
            vec![
                ("skipped", Value::from("native-platform")),
                ("platform", Value::String(project.platform.unwrap_or_default())),
                ("durationMs", ms_since(started)),
            ],
        );
    }

    // Several Impeccable hooks can fire for one edit (home and project
    // manifests, a plugin and a project hook): only the first scans.
    if crate::hook_claim::claim_event(rt, &raw_event, &project_cwd, &eligible_primaries) == crate::hook_claim::Claim::Duplicate {
        return result(
            &audit,
            vec![
                ("skipped", Value::from("duplicate-event")),
                ("durationMs", ms_since(started)),
            ],
        );
    }

    let mut cache = read_cache(&project_cwd);
    let session_id = session_key(&session_value);
    let mut session_state = if session_value.is_some() {
        crate::hook_sessions::load_session_state(rt, &session_id, &[&project_cwd])
    } else {
        crate::hook_sessions::SessionState::default()
    };
    let mut session_delta = crate::hook_sessions::SessionState::default();
    let mut already_reported: Vec<String> = session_state.reported_for(&project_cwd).to_vec();
    for k in reported_findings(&cache, &session_id) {
        if !already_reported.contains(&k) {
            already_reported.push(k);
        }
    }
    let mut scans = HashMap::new();
    let mut file_configs: HashMap<String, HookConfig> = HashMap::new();

    let mut clean_winner: Option<String> = None;
    let mut already_reported_hit = false;
    let mut fresh_groups: Vec<Group> = Vec::new();
    let mut suppression_winner: Option<String> = None;
    let mut skipped_bytes: u64 = 0;
    let quiet_mode = truthy(rt.env("IMPECCABLE_HOOK_QUIET")) || config.quiet;
    let mut detector_threw_any = false;
    let mut last_skip = "no-scannable-file";
    let mut live_preview_edit: Option<String> = None;
    let mut suppressed_hit = false;
    let mut cache_dirty = false;
    let mut deferred_total: usize = 0;
    let mut has_nonempty_baseline = false;
    let mut has_unbaselined_deferred = false;
    let mut unchanged_co_scanned: HashSet<String> = HashSet::new();
    let mut newly_imported_sheets: HashSet<String> = HashSet::new();
    // If a single multi-file event (e.g. apply_patch) modifies both an HTML
    // page and a stylesheet, scanning pre-edit HTML against the post-edit
    // stylesheet on disk could misclassify newly introduced cross-file findings
    // (such as low-contrast) as pre-existing. Fail open for HTML in that case.
    let event_edits_stylesheet = primary_files.iter().any(|p| {
        matches!(
            js::to_lower_case(&jsp::extname(p)).as_str(),
            ".css" | ".scss" | ".sass" | ".less"
        )
    });

    for file_path in &target_files {
        let is_primary = primary_files.contains(file_path);
        if !is_primary
            && unchanged_co_scanned.contains(file_path)
            && !newly_imported_sheets.contains(file_path)
        {
            continue;
        }
        audit.insert("file".into(), Value::String(file_path.clone()));

        if has_path_traversal(file_path) || is_sensitive_path(file_path) {
            last_skip = "sensitive";
            continue;
        }
        if is_generated_path(file_path) {
            last_skip = "generated";
            continue;
        }
        let file_cfg_root =
            impeccable_detect::config::find_config_root(file_path, &project_cwd, &rt.homedir());
        let file_config = if file_cfg_root == project_cwd {
            config.clone()
        } else {
            file_configs
                .entry(file_cfg_root.clone())
                .or_insert_with(|| {
                    let mut c = read_config(&file_cfg_root);
                    if harness == "cursor" {
                        c.limits.max_chars =
                            c.limits.max_chars.min(CURSOR_ADDITIONAL_CONTEXT_MAX_CHARS);
                    }
                    c
                })
                .clone()
        };
        if !file_config.enabled {
            last_skip = "config-disabled";
            continue;
        }
        let tiered = per_edit_tiering_active(&file_config, harness);
        let ext = js::to_lower_case(&jsp::extname(file_path));
        let configured = match_configured_extension(file_path, &file_config.extensions);
        audit.insert(
            "ext".into(),
            Value::String(
                configured
                    .map(|c| c.ext.clone())
                    .unwrap_or_else(|| ext.clone()),
            ),
        );
        if !ALLOWED_EXTS.contains(&ext.as_str()) && configured.is_none() {
            last_skip = "extension";
            continue;
        }
        if plain_script_out_of_scope(&ext, configured.is_some(), &file_cfg_root, &rt.env) {
            last_skip = "plain-script";
            continue;
        }
        if is_ignored_file(&rt.proc_cwd, file_path, &file_cfg_root, &file_config.ignore_files) {
            last_skip = "config-ignore-file";
            continue;
        }
        if !exists(file_path) {
            last_skip = "file-missing";
            continue;
        }
        if !is_scan_target_inside_project(rt, file_path, &project_cwd) {
            last_skip = "outside-project";
            continue;
        }
        let max_file_bytes = file_config.limits.max_file_bytes;
        if max_file_bytes > 0.0 {
            let size = std::fs::metadata(file_path).map(|m| m.len()).unwrap_or(0);
            if size as f64 > max_file_bytes {
                skipped_bytes = size;
                last_skip = "too-large";
                continue;
            }
        }

        let content = match std::fs::read(file_path) {
            Ok(bytes) => String::from_utf8_lossy(&bytes).into_owned(),
            Err(e) => {
                // JS: fs.readFileSync throws out of runHook's try; the catch
                // records the error and emits nothing.
                return RunResult {
                    stdout: String::new(),
                    audit: with(
                        &audit,
                        vec![("error", Value::String(node_read_error(file_path, &e)))],
                    ),
                };
            }
        };
        if crate::hook_lib::has_live_preview_markers(&content) {
            // A live variant session owns this file. When it is the edited
            // (primary) file, the whole event stands down, co-scanned
            // stylesheets included: a clean ack or a finding about the
            // companion file is the same mid-session noise the stand-down
            // exists to prevent.
            if primary_files.contains(file_path) && live_preview_edit.is_none() {
                live_preview_edit = Some(file_path.clone());
            }
            last_skip = "live-preview";
            continue;
        }
        let use_html_engine = uses_html_engine(file_path, &file_config.extensions);
        let scan = scans.entry(file_path.clone()).or_insert_with(|| {
            design_system_options_for_file_content(
                rt,
                &file_config,
                &file_cfg_root,
                file_path,
                Some(&content),
            )
        });
        let is_first_entry =
            is_primary && !stop_baseline::has_file_entry(&cache, &session_id, file_path);
        let scope = if is_primary && !(use_html_engine && event_edits_stylesheet) {
            let s = edit_scope::extract(rt, &event, harness, file_path, &content);
            if let Some(orig) = s.original.as_deref().filter(|o| !o.is_empty()) {
                let old_imports: HashSet<String> =
                    parse_static_style_imports(rt, orig, file_path, &project_cwd)
                        .into_iter()
                        .collect();
                let new_imports =
                    parse_static_style_imports(rt, &content, file_path, &project_cwd);
                for sheet in &new_imports {
                    if old_imports.contains(sheet) {
                        unchanged_co_scanned.insert(sheet.clone());
                    } else {
                        newly_imported_sheets.insert(sheet.clone());
                    }
                }
                for sheet in co_located_stylesheets(file_path) {
                    if !newly_imported_sheets.contains(&sheet) {
                        unchanged_co_scanned.insert(sheet);
                    }
                }
            }
            s
        } else {
            edit_scope::EditScope::default()
        };
        if is_primary {
            if session_state.record_edited_file(&project_cwd, file_path) {
                session_delta.record_edited_file(&project_cwd, file_path);
            }
            let edit_count = bump_edit_count(&mut cache, &session_id, file_path);
            cache_dirty = true;
            audit.insert("editCount".into(), Value::from(edit_count as u64));
            if edit_count > EDIT_COUNT_THRESHOLD as f64 {
                stop_baseline::invalidate(&mut cache, &session_id, file_path);
                let just_crossed = edit_count == (EDIT_COUNT_THRESHOLD + 1) as f64;
                if just_crossed && suppression_winner.is_none() {
                    suppression_winner = Some(file_path.clone());
                }
                last_skip = "suppressed";
                suppressed_hit = true;
                continue;
            }
        } else {
            mark_co_scanned(&mut cache, &session_id, file_path);
            cache_dirty = true;
        }

        let mut detector_threw = false;
        let findings: Vec<Finding> = if use_html_engine {
            match detector_detect_html_source(rt, &content, file_path, scan) {
                Ok(f) => f,
                Err(_) => {
                    detector_threw = true;
                    vec![]
                }
            }
        } else {
            detector_detect_text(&content, file_path, scan)
        };
        if is_primary && !detector_threw {
            if is_first_entry {
                stop_baseline::capture_from_scope(
                    rt,
                    &mut cache,
                    &session_id,
                    file_path,
                    use_html_engine,
                    scan,
                    &scope,
                    &findings,
                );
            }
            stop_baseline::reconcile(&mut cache, &session_id, file_path, &findings);
            if stop_baseline::has_nonempty_baseline(&cache, &session_id, file_path) {
                has_nonempty_baseline = true;
            }
        }
        let raw_count = findings.len();
        let filtered = filter_findings(findings, &file_config);
        let has_baseline_now =
            is_primary && !detector_threw && stop_baseline::has_baseline(&cache, &session_id, file_path);
        if tiered && is_primary && !detector_threw && !has_baseline_now {
            let (_, raw_deferred) = split_findings_by_tier(filtered.clone());
            if !raw_deferred.is_empty() {
                has_unbaselined_deferred = true;
            }
        }
        let scoped = if is_primary && !detector_threw {
            if has_baseline_now {
                stop_baseline::classify_with_ranges(
                    &cache,
                    &session_id,
                    file_path,
                    filtered,
                    &scope.changed_lines,
                )
                .findings
            } else if let Some(orig) = scope.original.as_deref() {
                if orig.is_empty() || filtered.is_empty() {
                    filtered
                } else if let Some(before) =
                    stop_baseline::scan_text_or_html(rt, orig, file_path, use_html_engine, scan)
                {
                    let mut prev_counts = stop_baseline::counts_map(&before);
                    stop_baseline::classify_counts(&mut prev_counts, filtered, &scope.changed_lines)
                        .findings
                } else {
                    filtered
                }
            } else if !scope.changed_lines.is_empty() {
                filtered
                    .into_iter()
                    .filter(|f| scope.line_overlaps(f.line))
                    .collect()
            } else {
                filtered
            }
        } else {
            filtered
        };
        let (immediate, deferred) = if tiered {
            split_findings_by_tier(scoped)
        } else {
            (scoped, vec![])
        };
        if !deferred.is_empty() {
            touch_file(&mut cache, &session_id, file_path);
            if !is_primary {
                mark_co_scanned(&mut cache, &session_id, file_path);
            }
            cache_dirty = true;
            deferred_total += deferred.len();
        }
        let immediate_keys = finding_cache_keys(&immediate);
        let fresh_pairs = filter_unreported_findings(rt, &project_cwd, file_path, &immediate, &already_reported);
        let fresh: Vec<Finding> = fresh_pairs.iter().map(|(f, _)| f.clone()).collect();
        audit.insert("findings".into(), Value::from(raw_count));
        audit.insert("freshFindings".into(), Value::from(fresh.len()));
        if deferred_total > 0 {
            audit.insert("deferred".into(), Value::from(deferred_total));
        }
        if detector_threw {
            detector_threw_any = true;
            continue;
        }
        // Antigravity ignores PostToolUse stdout, so Stop is the
        // user-visible pass. Remembering here would dedupe those findings out
        // of Stop. Touch the file so Stop has it, and leave reported empty.
        if harness == "antigravity" {
            touch_file(&mut cache, &session_id, file_path);
            if !is_primary {
                mark_co_scanned(&mut cache, &session_id, file_path);
            }
        } else {
            let known = known_findings(ensure_file(&mut cache, &session_id, file_path));
            let mut keys = immediate_keys;
            keys.extend(finding_cache_keys(&deferred).into_iter().filter(|k| known.contains(k)));
            remember_findings(&mut cache, &session_id, file_path, &keys);
        }
        cache_dirty = true;

        if !fresh.is_empty() {
            fresh_groups.push(Group {
                file_path: file_path.clone(),
                findings: fresh,
            });
            continue;
        }
        if !immediate.is_empty() {
            already_reported_hit = true;
        } else if clean_winner.is_none() {
            clean_winner = Some(file_path.clone());
        }
    }
    if let Some(file) = live_preview_edit {
        audit.insert("file".into(), Value::String(file));
        return result(
            &audit,
            vec![
                ("emitted", Value::Bool(false)),
                ("skipped", Value::from("live-preview")),
                ("durationMs", ms_since(started)),
            ],
        );
    }

    if !fresh_groups.is_empty() && harness != "antigravity" {
        let scan = &scans[&fresh_groups[0].file_path];
        let short = claim_footer_mode_short(rt, &mut cache, &mut session_state, &session_id);
        let reserve = design_note_reserve(rt, scan, &mut cache, &session_state, &session_id);
        let rendered = render_grouped_template_with_shown(
            rt,
            &fresh_groups,
            &config,
            &RenderOpts {
                cwd: Some(project_cwd.clone()),
                short_footer: short,
                reserve_chars: reserve,
            },
        );
        let note_before = session_state.design_note_shown;
        let footer_before = session_state.footer_shown;
        let text = append_design_system_note_once(
            rt,
            &rendered.text,
            scan,
            &mut cache,
            &mut session_state,
            &session_id,
            &config,
        );
        commit_footer_shown(rt, &mut cache, &mut session_state, &session_id, &text);
        if !note_before && session_state.design_note_shown {
            session_delta.design_note_shown = true;
        }
        if !footer_before && session_state.footer_shown {
            session_delta.footer_shown = true;
        }
        let mut shown_keys: Vec<String> = Vec::new();
        for &(gi, fi) in &rendered.shown {
            let k = reported_finding_key(
                rt,
                &project_cwd,
                &fresh_groups[gi].file_path,
                &fresh_groups[gi].findings[fi],
            );
            if !shown_keys.contains(&k) {
                shown_keys.push(k);
            }
        }
        if !shown_keys.is_empty() {
            record_reported_findings(&mut cache, &session_id, &shown_keys);
            for k in &shown_keys {
                session_delta.record_reported(&project_cwd, k);
            }
        }
        if persist_cache(rt, &project_cwd, &cache) {
            record_session_root(rt, harness, &session_value, &project_cwd);
        }
        if session_value.is_some() && !session_delta.is_empty() {
            crate::hook_sessions::save_session_state(rt, &session_id, &session_delta);
        }
        let all: usize = fresh_groups.iter().map(|g| g.findings.len()).sum();
        return RunResult {
            stdout: payload(&text, "PostToolUse", harness),
            audit: with(
                &audit,
                vec![
                    ("file", Value::String(fresh_groups[0].file_path.clone())),
                    ("emitted", Value::Bool(true)),
                    ("freshFiles", Value::from(fresh_groups.len())),
                    ("freshFindings", Value::from(all)),
                    ("chars", Value::from(utf16_len(&text))),
                    ("durationMs", ms_since(started)),
                ],
            ),
        };
    }

    let wants_persist = deferred_total > 0
        || has_nonempty_baseline
        || has_unbaselined_deferred
        || (harness == "antigravity" && !fresh_groups.is_empty())
        || (cache_dirty
            && (exists(&jsp::join(&[&project_cwd, ".impeccable"])) || exists(&get_cache_path(&project_cwd))));
    if wants_persist && persist_cache(rt, &project_cwd, &cache) {
        record_session_root(rt, harness, &session_value, &project_cwd);
    }
    if session_value.is_some() && !session_delta.is_empty() {
        crate::hook_sessions::save_session_state(rt, &session_id, &session_delta);
        record_session_root(rt, harness, &session_value, &project_cwd);
    }

    if harness == "antigravity" {
        return RunResult {
            stdout: "{}".to_string(),
            audit: with(
                &audit,
                vec![
                    ("emitted", Value::Bool(false)),
                    ("durationMs", ms_since(started)),
                ],
            ),
        };
    }

    if detector_threw_any && !already_reported_hit && clean_winner.is_none() {
        return result(
            &audit,
            vec![
                ("emitted", Value::Bool(false)),
                ("error", Value::from("detector-threw")),
                ("durationMs", ms_since(started)),
            ],
        );
    }
    if quiet_mode {
        return result(
            &audit,
            vec![
                ("emitted", Value::Bool(false)),
                ("quiet", Value::Bool(true)),
                ("durationMs", ms_since(started)),
            ],
        );
    }
    if let Some(sw) = &suppression_winner {
        let text = suppression_notice(rt, &relativize(rt, sw, &project_cwd));
        return RunResult {
            stdout: payload(&text, "PostToolUse", harness),
            audit: with(
                &audit,
                vec![
                    ("file", Value::String(sw.clone())),
                    ("suppressed", Value::Bool(true)),
                    ("emitted", Value::Bool(true)),
                    ("durationMs", ms_since(started)),
                ],
            ),
        };
    }
    if already_reported_hit {
        return result(
            &audit,
            vec![
                ("emitted", Value::Bool(false)),
                ("skipped", Value::from("already-reported")),
                ("durationMs", ms_since(started)),
            ],
        );
    }
    if let Some(c) = &clean_winner {
        return result(
            &audit,
            vec![
                ("file", Value::String(c.clone())),
                ("emitted", Value::Bool(false)),
                ("kind", Value::from("clean")),
                ("durationMs", ms_since(started)),
            ],
        );
    }
    if suppressed_hit {
        return result(
            &audit,
            vec![
                ("suppressed", Value::Bool(true)),
                ("emitted", Value::Bool(false)),
                ("durationMs", ms_since(started)),
            ],
        );
    }
    let mut extra = vec![("skipped", Value::from(last_skip))];
    if last_skip == "too-large" {
        extra.push(("bytes", Value::from(skipped_bytes)));
    }
    extra.push(("durationMs", ms_since(started)));
    result(&audit, extra)
}

/// JS: runStopHook({ stdinJson, env, cwd })
pub fn run_stop_hook(rt: &Runtime, stdin: &str) -> RunResult {
    let mut audit: Map<String, Value> = Map::new();
    audit.insert("ts".into(), Value::String(iso_now()));
    audit.insert("event".into(), Value::String("Stop".into()));

    if depth_is_set(rt.env("IMPECCABLE_HOOK_DEPTH")) || depth_is_set(rt.env("CLAUDE_HOOK_DEPTH")) {
        return result(
            &audit,
            vec![
                ("reentrant", Value::Bool(true)),
                ("durationMs", Value::from(0)),
            ],
        );
    }
    if truthy(rt.env("IMPECCABLE_HOOK_DISABLED")) {
        return result(
            &audit,
            vec![
                ("skipped", Value::from("env-disabled")),
                ("durationMs", Value::from(0)),
            ],
        );
    }
    let started = now_ms();
    let event = match parse_event(stdin) {
        Err(()) => {
            return result(
                &audit,
                vec![
                    ("skipped", Value::from("stdin-malformed")),
                    ("durationMs", ms_since(started)),
                ],
            )
        }
        Ok(None) => {
            return result(
                &audit,
                vec![
                    ("skipped", Value::from("stdin-empty")),
                    ("durationMs", ms_since(started)),
                ],
            )
        }
        Ok(Some(e)) => e,
    };
    let harness = resolve_harness(rt, Some(&event));
    audit.insert("harness".into(), Value::from(harness));
    // Neither VS Code route shows Stop output usably, and every rule already ran
    // per edit (`per_edit_tiering_active`), so a deep pass would only burn its budget
    // and mark the footer shown when nobody saw it (#1249).
    if harness == "vscode" {
        return result(&audit, vec![("skipped", Value::from("vscode-stop")), ("durationMs", ms_since(started))]);
    }
    let event = normalize_hook_event(rt, &event, &rt.proc_cwd, harness);
    // Stop-hook re-entry guard (#400): Claude Code and Codex send
    // `stop_hook_active`. Cursor and GitHub Copilot omit the field, so the
    // strict `=== true` is a no-op for them.
    let stop_hook_active = event.get("stop_hook_active") == Some(&Value::Bool(true));
    if harness == "antigravity" {
        // The binary spells the reason `NO_TOOL_CALL`; the published docs
        // show `model_stop` for the same natural end of a turn.
        if let Some(Value::String(reason)) = event.get("terminationReason") {
            if !reason.eq_ignore_ascii_case("NO_TOOL_CALL") && !reason.eq_ignore_ascii_case("model_stop") {
                return result(
                    &audit,
                    vec![
                        ("skipped", Value::from("stop-reason")),
                        ("reason", Value::String(reason.clone())),
                        ("durationMs", ms_since(started)),
                    ],
                );
            }
        }
    }
    let session_value = session_id_of(&event);
    let session_id = session_key(&session_value);
    let named_session = session_value.is_some();
    // The build-completion stage keeps the session cwd: `build-phase` writes
    // its state under its own cwd. Only the touched-file scan moves to the
    // root the per-edit pass keyed this session's cache to (#1088).
    let session_cwd = rt.resolve(&[str_field(&event, "cwd").unwrap_or(&rt.proc_cwd)]);
    audit.insert("cwd".into(), Value::String(session_cwd.clone()));
    audit.insert(
        "session".into(),
        session_value.unwrap_or_else(|| Value::from("unknown")),
    );

    let config = read_config(&session_cwd);
    // Native projects skip the build-completion reminder. Resolving the
    // platform reads PRODUCT.md, so it is paid only when a build state exists.
    let has_build_state = std::path::Path::new(&session_cwd).join(".impeccable/build/state.json").is_file();
    let native_build = has_build_state && resolve_project_platform(rt, &session_cwd).is_native();
    let session_has_cache = exists(&get_cache_path(&session_cwd));
    let mut cache = if has_build_state || session_has_cache {
        read_cache(&session_cwd)
    } else {
        Cache::default()
    };
    if config.enabled
        && !native_build
        && (has_build_state || (stop_hook_active && session_has_cache))
        && matches!(harness, "claude" | "codex" | "gemini" | "hermes" | "pi")
    {
        if let Some(message) = crate::build_completion::reminder(rt, &session_cwd, &session_id, stop_hook_active, &mut cache) {
            return RunResult {
                stdout: payload(&message, "Stop", harness),
                audit: with(&audit, vec![("kind", Value::from("build-completion")), ("emitted", Value::Bool(true)), ("durationMs", ms_since(started))]),
            };
        }
    }
    if stop_hook_active {
        return result(&audit, vec![("skipped", Value::from("stop-hook-active")), ("durationMs", ms_since(started))]);
    }
    if truthy(rt.env("IMPECCABLE_HOOK_COMPLETION_ONLY")) {
        return result(&audit, vec![("skipped", Value::from("no-build-continuation")), ("durationMs", ms_since(started))]);
    }
    // The roots to scan: the nearest one from the session cwd up whose cache
    // this session edited (#1088), then every root the per-edit pass recorded
    // for this session (#1101). Stop reports ONLY files THIS session edited —
    // never filesystem-discovered files from other sessions or git checkouts.
    let first_root = resolve_stop_cwd(rt, &session_cwd, &session_id);
    let mut roots = vec![first_root];
    if named_session {
        for root in crate::hook_sessions::recorded_roots(rt, &session_id) {
            if !roots.contains(&root) {
                roots.push(root);
            }
        }
    }
    let mut session_state = if named_session {
        crate::hook_sessions::load_session_state(rt, &session_id, &roots)
    } else {
        crate::hook_sessions::SessionState::default()
    };
    let mut session_delta = crate::hook_sessions::SessionState::default();

    // Each root is scanned under its own config and cache, as the per-edit
    // pass did. The session cwd's cache keeps the build marker.
    struct RootPass {
        cwd: String,
        config: HookConfig,
        cache: Cache,
        groups: Vec<Group>,
        scans: HashMap<String, HookScanOptions>,
        newly_reported: Vec<String>,
        dirty: bool,
    }
    let mut passes: Vec<RootPass> = Vec::new();
    let mut first_skip: Option<RunResult> = None;
    let mut scanned = 0usize;
    let mut pre_existing = 0usize;
    let mut new_findings = 0usize;
    for root in &roots {
        let mut root_audit = audit.clone();
        if *root != session_cwd {
            root_audit.insert("cwd".into(), Value::String(root.clone()));
        }
        let at_session_cwd = *root == session_cwd;
        let root_config = if at_session_cwd { config.clone() } else { read_config(root) };
        let mut root_cache = if at_session_cwd { cache.clone() } else { read_cache(root) };
        let mut already_reported: Vec<String> = session_state.reported_for(root).to_vec();
        for k in reported_findings(&root_cache, &session_id) {
            if !already_reported.contains(&k) {
                already_reported.push(k);
            }
        }
        let mut touched = edited_files(&root_cache, &session_id);
        for f in session_state.edited_files_for(root) {
            if !touched.contains(f) {
                touched.push(f.clone());
            }
        }
        if touched.is_empty() {
            let skip_reason = if !root_config.enabled {
                "config-disabled"
            } else {
                "no-touched-files"
            };
            first_skip.get_or_insert_with(|| result(
                &root_audit,
                vec![("skipped", Value::from(skip_reason)), ("durationMs", ms_since(started))],
            ));
            continue;
        }
        // A plugin hook next to a project hook fires this pass twice at once:
        // only the first copy scans, as PostToolUse does.
        let mut stop_file_configs: HashMap<String, HookConfig> = HashMap::new();
        let mut resolve_stop_file_cfg = |file_path: &str| -> (String, HookConfig) {
            let cfg_root =
                impeccable_detect::config::find_config_root(file_path, root, &rt.homedir());
            let cfg = if cfg_root == *root {
                root_config.clone()
            } else {
                stop_file_configs
                    .entry(cfg_root.clone())
                    .or_insert_with(|| read_config(&cfg_root))
                    .clone()
            };
            (cfg_root, cfg)
        };
        let file_enabled_for_stop = |cfg_root: &str, file_cfg: &HookConfig| -> bool {
            if !file_cfg.enabled {
                return false;
            }
            if config.enabled {
                return true;
            }
            let rel = jsp::to_posix(&rt.relative(&session_cwd, cfg_root));
            !rel.is_empty() && rel != "." && rel != ".." && !rel.starts_with("../") && !jsp::is_absolute(&rel)
        };
        if !touched.iter().any(|f| {
            let (cfg_root, file_cfg) = resolve_stop_file_cfg(f);
            file_enabled_for_stop(&cfg_root, &file_cfg)
        }) {
            first_skip.get_or_insert_with(|| result(
                &root_audit,
                vec![("skipped", Value::from("config-disabled")), ("durationMs", ms_since(started))],
            ));
            continue;
        }
        let touched_paths: Vec<String> = touched
            .iter()
            .filter(|f| {
                let (cfg_root, file_cfg) = resolve_stop_file_cfg(f);
                let ext = js::to_lower_case(&jsp::extname(f));
                file_enabled_for_stop(&cfg_root, &file_cfg)
                    && !has_path_traversal(f)
                    && !is_sensitive_path(f)
                    && !is_generated_path(f)
                    && (ALLOWED_EXTS.contains(&ext.as_str())
                        || match_configured_extension(f, &file_cfg.extensions).is_some())
                    && !is_ignored_file(&rt.proc_cwd, f, &cfg_root, &file_cfg.ignore_files)
                    && exists(f)
                    && is_scan_target_inside_project(rt, f, root)
            })
            .take(STOP_MAX_FILES)
            .cloned()
            .collect();
        let design_inputs = stop_design_inputs(rt, root);
        if crate::hook_claim::claim_stop(rt, &event, root, &touched_paths, &design_inputs) == crate::hook_claim::Claim::Duplicate {
            // A duplicate says more than an empty root's skip, so it wins.
            first_skip = Some(result(
                &root_audit,
                vec![("skipped", Value::from("duplicate-event")), ("durationMs", ms_since(started))],
            ));
            continue;
        }
        let mut scans = HashMap::new();
        let mut groups: Vec<Group> = Vec::new();
        let mut dirty = false;
        for file_path in &touched {
            if scanned >= STOP_MAX_FILES {
                break;
            }
            if has_path_traversal(file_path)
                || is_sensitive_path(file_path)
                || is_generated_path(file_path)
            {
                continue;
            }
            let (file_cfg_root, file_config) = resolve_stop_file_cfg(file_path);
            if !file_enabled_for_stop(&file_cfg_root, &file_config) {
                continue;
            }
            let ext = js::to_lower_case(&jsp::extname(file_path));
            let configured = match_configured_extension(file_path, &file_config.extensions);
            if !ALLOWED_EXTS.contains(&ext.as_str()) && configured.is_none() {
                continue;
            }
            if is_ignored_file(&rt.proc_cwd, file_path, &file_cfg_root, &file_config.ignore_files) {
                continue;
            }
            if !exists(file_path) || !is_scan_target_inside_project(rt, file_path, root) {
                continue;
            }
            scanned += 1;
            let content = match std::fs::read(file_path) {
                Ok(b) => String::from_utf8_lossy(&b).into_owned(),
                Err(_) => continue,
            };
            if crate::hook_lib::has_live_preview_markers(&content) {
                continue;
            }
            let use_html_engine = uses_html_engine(file_path, &file_config.extensions);
            let scan = scans.entry(file_path.clone()).or_insert_with(|| {
                design_system_options_for_file_content(
                    rt,
                    &file_config,
                    &file_cfg_root,
                    file_path,
                    Some(&content),
                )
            });
            let findings = if use_html_engine {
                match detector_detect_html_source(rt, &content, file_path, scan) {
                    Ok(f) => f,
                    Err(_) => continue,
                }
            } else {
                detector_detect_text(&content, file_path, scan)
            };
            stop_baseline::reconcile(&mut root_cache, &session_id, file_path, &findings);
            let filtered = filter_findings(findings, &file_config);
            let classified = stop_baseline::classify(&root_cache, &session_id, file_path, filtered.clone());
            pre_existing += classified.pre_existing;
            new_findings += classified.new;
            let keys = finding_cache_keys(&filtered);
            let fresh_pairs = filter_unreported_findings(rt, root, file_path, &classified.findings, &already_reported);
            let fresh: Vec<Finding> = fresh_pairs.iter().map(|(f, _)| f.clone()).collect();
            remember_findings(&mut root_cache, &session_id, file_path, &keys);
            dirty = true;
            if !fresh.is_empty() {
                groups.push(Group {
                    file_path: file_path.clone(),
                    findings: fresh,
                });
            }
        }
        passes.push(RootPass {
            cwd: root.clone(),
            config: root_config,
            cache: root_cache,
            groups,
            scans,
            newly_reported: Vec::new(),
            dirty,
        });
    }
    if passes.is_empty() {
        // Every root fell out at a gate: report the first, as a single root did.
        return first_skip.expect("at least one root");
    }
    if passes[0].cwd != session_cwd {
        audit.insert("cwd".into(), Value::String(passes[0].cwd.clone()));
    }
    if passes.len() > 1 {
        audit.insert("roots".into(), Value::from(passes.len()));
    }
    audit.insert("scannedFiles".into(), Value::from(scanned));
    audit.insert("preExistingFindings".into(), Value::from(pre_existing));
    audit.insert("newFindings".into(), Value::from(new_findings));
    let emitting: Vec<usize> = (0..passes.len()).filter(|&i| !passes[i].groups.is_empty()).collect();
    if emitting.is_empty() {
        for pass in passes.iter().filter(|p| {
            p.dirty
                && (exists(&jsp::join(&[&p.cwd, ".impeccable"])) || exists(&get_cache_path(&p.cwd)))
        }) {
            persist_cache(rt, &pass.cwd, &pass.cache);
        }
        return result(
            &audit,
            vec![
                ("emitted", Value::Bool(false)),
                ("skipped", Value::from("stop-clean")),
                ("durationMs", ms_since(started)),
            ],
        );
    }
    // The first root with findings leads: its config sets the render caps, and
    // its cache carries the footer mode and the design-system note. Findings
    // from several roots render as one grouped list, root by root, with paths
    // relative to the session cwd so each names its project.
    let lead = emitting[0];
    let mut fresh_groups: Vec<Group> = Vec::new();
    let mut group_roots: Vec<usize> = Vec::new();
    for &i in &emitting {
        for g in std::mem::take(&mut passes[i].groups) {
            fresh_groups.push(g);
            group_roots.push(i);
        }
    }
    let lead_cwd = passes[lead].cwd.clone();
    let display_cwd = if emitting.len() == 1 { lead_cwd.clone() } else { session_cwd.clone() };
    let config = passes[lead].config.clone();
    let scan = passes[lead].scans[&fresh_groups[0].file_path].clone();
    let short = claim_footer_mode_short(rt, &mut passes[lead].cache, &mut session_state, &session_id);
    let reserve = design_note_reserve(rt, &scan, &mut passes[lead].cache, &session_state, &session_id);
    let rendered = render_grouped_template_with_shown(
        rt,
        &fresh_groups,
        &config,
        &RenderOpts {
            cwd: Some(display_cwd.clone()),
            short_footer: short,
            reserve_chars: reserve,
        },
    );
    let note_before = session_state.design_note_shown;
    let text = append_design_system_note_once(
        rt,
        &rendered.text,
        &scan,
        &mut passes[lead].cache,
        &mut session_state,
        &session_id,
        &config,
    );
    if !note_before && session_state.design_note_shown {
        session_delta.design_note_shown = true;
    }
    // Findings shown over a comp build already recorded as shipped: a fix voids
    // that finish, so say so with the findings, not after the agent stops.
    let note = match passes.iter().position(|p| p.cwd == session_cwd) {
        Some(i) => {
            passes[i].dirty = true;
            crate::build_completion::finished_build_note(rt, &session_cwd, &session_id, &mut passes[i].cache)
        }
        None => {
            let note = crate::build_completion::finished_build_note(rt, &session_cwd, &session_id, &mut cache);
            if note.is_some() { persist_cache(rt, &session_cwd, &cache); }
            note
        }
    };
    let text = match note {
        Some(note) => format!("{text}\n\n{note}"),
        None => text,
    };
    for &(gi, fi) in &rendered.shown {
        let pass_idx = group_roots[gi];
        let root_cwd = passes[pass_idx].cwd.clone();
        let k = reported_finding_key(
            rt,
            &root_cwd,
            &fresh_groups[gi].file_path,
            &fresh_groups[gi].findings[fi],
        );
        if !passes[pass_idx].newly_reported.contains(&k) {
            passes[pass_idx].newly_reported.push(k.clone());
        }
        session_delta.record_reported(&root_cwd, &k);
    }
    for &i in &emitting {
        let reported_keys = passes[i].newly_reported.clone();
        let footer_before = session_state.footer_shown;
        commit_footer_shown(rt, &mut passes[i].cache, &mut session_state, &session_id, &text);
        if !footer_before && session_state.footer_shown {
            session_delta.footer_shown = true;
        }
        if !reported_keys.is_empty() {
            record_reported_findings(&mut passes[i].cache, &session_id, &reported_keys);
        }
        passes[i].dirty = true;
    }
    for pass in passes.iter().filter(|p| p.dirty) {
        persist_cache(rt, &pass.cwd, &pass.cache);
    }
    if named_session && !session_delta.is_empty() {
        crate::hook_sessions::save_session_state(rt, &session_id, &session_delta);
    }
    let all: usize = fresh_groups.iter().map(|g| g.findings.len()).sum();
    RunResult {
        stdout: payload(&text, "Stop", harness),
        audit: with(
            &audit,
            vec![
                ("emitted", Value::Bool(true)),
                ("freshFiles", Value::from(fresh_groups.len())),
                ("freshFindings", Value::from(all)),
                ("chars", Value::from(utf16_len(&text))),
                ("durationMs", ms_since(started)),
            ],
        ),
    }
}

/// JS: hook.mjs#isStopEvent(stdinJson)
fn is_stop_event(stdin: &str) -> bool {
    // JS: hook.mjs#stdinIsStop routes on the raw stdin via hook-lib's
    // isStopEvent, which matches `hook_event_name: "Stop"` / `"AfterAgent"`
    // and Antigravity's camelCase Stop envelopes.
    match serde_json::from_str::<Value>(stdin) {
        Ok(Value::Object(o)) => crate::hook_lib::is_stop_event(&o),
        _ => false,
    }
}

fn antigravity_stdin(rt: &Runtime, stdin: &str) -> bool {
    match serde_json::from_str::<Value>(stdin) {
        Ok(Value::Object(o)) => resolve_harness(rt, Some(&o)) == "antigravity",
        _ => rt.env("IMPECCABLE_HOOK_HARNESS") == Some("antigravity"),
    }
}

/// `impeccable hook` (hook.mjs main). Returns the exit code (always 0).
pub fn run(rt: &Runtime, stdin: &str, io: &mut impeccable_common::Io) -> i32 {
    run_with_session_lines(rt, stdin, io, &mut |_, _| {})
}

pub fn run_with_session_lines(rt: &Runtime, stdin: &str, io: &mut impeccable_common::Io,
    lines: &mut dyn FnMut(&mut impeccable_common::Io, &str)) -> i32 {
    if let Ok(Value::Object(event)) = serde_json::from_str::<Value>(stdin) {
        if event.get("hook_event_name").and_then(Value::as_str) == Some("BeforeTool")
            && resolve_harness(rt, Some(&event)) == "gemini" {
            // String checks first: this fires before every Gemini shell call.
            if let Some(output) = crate::build_completion::gemini_shell_identity(rt, &event) {
                if !truthy(rt.env("IMPECCABLE_HOOK_DISABLED")) && read_config(&rt.proc_cwd).enabled {
                    io.out(&format!("{output}\n"));
                }
            }
            return 0;
        }
        if event.get("hook_event_name").and_then(Value::as_str) == Some("SessionStart") {
            let cwd = rt.resolve(&[event.get("cwd").and_then(Value::as_str).unwrap_or(&rt.proc_cwd)]);
            let harness = resolve_harness(rt, Some(&event));
            // How we build's lines don't follow a project's design-hook setting: once they've left
            // the rule file for the hook, that would leave the project with neither.
            if !truthy(rt.env("IMPECCABLE_HOOK_DISABLED")) && matches!(harness, "claude" | "codex") {
                if harness == "claude" && read_config(&cwd).enabled {
                    if let Some(session) = event.get("session_id").and_then(Value::as_str) {
                        crate::build_completion::persist_session_identity(rt, session);
                    }
                }
                let original = io.cwd.clone();
                io.cwd = std::path::PathBuf::from(&cwd);
                lines(io, harness);
                io.cwd = original;
            }
            return 0;
        }
    }
    // JS: process.env.IMPECCABLE_HOOK_DEPTH = process.env.IMPECCABLE_HOOK_DEPTH || '1'
    // is exported for child processes; this binary spawns none, so the
    // pre-mutation snapshot in `rt.env` is the only value that matters.
    let result = if is_stop_event(stdin) {
        run_stop_hook(rt, stdin)
    } else {
        run_hook(rt, stdin)
    };
    let fast_non_ui_skip = matches!(
        result.audit.get("skipped").and_then(Value::as_str),
        Some("no-file-path" | "extension" | "plain-script" | "no-touched-files")
    );
    let audit_cwd = str_field(&result.audit, "cwd").unwrap_or(&rt.proc_cwd);
    if !fast_non_ui_skip
        || rt.env("IMPECCABLE_HOOK_LOG").is_some_and(|v| !v.is_empty())
        || exists(&jsp::join(&[audit_cwd, ".impeccable"]))
    {
        write_audit_log(rt, &result.audit, &rt.proc_cwd);
    }
    if !result.stdout.is_empty() {
        io.out(&result.stdout);
    } else if antigravity_stdin(rt, stdin) {
        // Antigravity reads hook stdout as JSON; an early skip (disabled, no
        // file, duplicate, a Stop with nothing to report) still answers with
        // the empty object.
        io.out("{}");
    }
    0
}
