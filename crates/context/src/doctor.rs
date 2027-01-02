//! JS: doctor.mjs -> `impeccable doctor`

use crate::artifact_schema::{read_product_schema_version, stamp_product_schema, PRODUCT_SCHEMA_VERSION};
use crate::context::*;
use crate::jsp;
use crate::staleness::*;
use crate::staleness_deep::*;
use crate::target_args::{parse_target_options, TargetOptions};
use crate::util::{exists, json_pretty, opt_string, Env};
use impeccable_common::Io;
use serde_json::{Map, Value};

struct Flags {
    json: bool,
    fix: bool,
    help: bool,
}

fn parse_args(argv: &[String]) -> Result<(Flags, TargetOptions), String> {
    let mut flags = Flags { json: false, fix: false, help: false };
    let mut passthrough: Vec<String> = Vec::new();
    for a in argv {
        match a.as_str() {
            "--json" => flags.json = true,
            "--fix" => flags.fix = true,
            "--help" | "-h" => flags.help = true,
            _ => passthrough.push(a.clone()),
        }
    }
    let t = parse_target_options(&passthrough, true)?;
    Ok((flags, t))
}

fn usage() -> String {
    [
        "Usage: impeccable doctor [--json] [--fix] [--target <path>]",
        "",
        "Report drift between this project's Impeccable artifacts and what the",
        "installed version reads: PRODUCT.md, DESIGN.md and its sidecar,",
        ".impeccable/config.json, surface briefs, and the design hook.",
        "",
        "  --json           Emit findings as JSON.",
        "  --fix            Apply the mechanical migrations (severity \"auto\") only.",
        "  --target <path>  Select a workspace in a monorepo.",
    ]
    .join("\n")
}

struct Report {
    ctx: Ctx,
    project_root: String,
    abs_product_path: Option<String>,
    sidecar_candidates: Vec<String>,
    findings: Vec<Finding>,
    workspaces: Vec<WorkspaceRow>,
    rule_registry_available: bool,
}

fn read_project_root_patterns(repo_root: &str) -> Vec<String> {
    if repo_root.is_empty() {
        return vec![];
    }
    read_impeccable_project_roots(repo_root)
}

fn collect(cwd: &str, target: &TargetOptions, env: &Env, provider: &crate::provider::Provider) -> Report {
    let provider_id = provider.id.as_str();
    let ctx = load_context(cwd, target, env);
    let project_root = if ctx.project_root.is_empty() { cwd.to_string() } else { ctx.project_root.clone() };
    let abs_product_path = ctx.product_path.as_deref().map(|p| jsp::resolve(cwd, &[p]));
    let abs_design_path = ctx.design_path.as_deref().map(|p| jsp::resolve(cwd, &[p]));
    let sidecar_candidates = design_sidecar_candidates_for(&project_root, Some(&ctx.context_dir));
    let known = load_known_rule_ids();
    let selection = resolve_workspace_selection(cwd, target, env);
    let workspace_candidates: Vec<TargetCandidate> = selection.map(|s| s.target_candidates).unwrap_or_default();
    let (ws_findings, workspaces) = check_workspaces(&ctx.repo_root, &workspace_candidates);

    // JS: doctor builds on collectBootFindingGroups, interleaving only its
    // deep checks while preserving the established finding order (upstream
    // 80997663).
    let boot = collect_boot_finding_groups(
        &ctx,
        cwd,
        &BootExtras {
            abs_design_path: abs_design_path.clone(),
            sidecar_candidates: sidecar_candidates.clone(),
            project_root_patterns: Some(read_project_root_patterns(&ctx.repo_root)),
            target_candidates: workspace_candidates,
        },
    );
    let mut findings: Vec<Finding> = Vec::new();
    findings.extend(boot.product);
    findings.extend(boot.native_platform);
    findings.extend(boot.design_sidecar);
    findings.extend(boot.design_drift);
    // Reads the token files DESIGN.md names, so doctor runs it and the boot does not.
    findings.extend(check_design_colour_drift(ctx.design.as_deref(), abs_design_path.as_deref(), &project_root, Some(&ctx.repo_root)));
    findings.extend(crate::design_compact::check_sprawl(ctx.design.as_deref(), ctx.design_path.as_deref(), cwd));
    findings.extend(check_design_coverage(ctx.design.as_deref(), ctx.design_path.as_deref()));
    findings.extend(boot.config);
    findings.extend(boot.build_path);
    findings.extend(check_detector_ignores(&project_root, known.as_deref()));
    findings.extend(boot.surface_briefs);
    findings.extend(crate::context_cli::check_hook_not_installed(&ctx, cwd, env, provider));
    let user_manifest = crate::context_cli::user_hook_manifest(provider_id, cwd, env);
    findings.extend(check_hook_installation(&project_root, Some(&ctx.repo_root), provider_id, user_manifest.as_deref()));
    findings.extend(check_legacy_live_state(&project_root));
    findings.extend(check_spent_build_artifacts(&project_root));
    findings.extend(boot.project_roots);
    findings.extend(ws_findings);

    Report {
        ctx,
        project_root,
        abs_product_path,
        sidecar_candidates,
        findings,
        workspaces,
        rule_registry_available: known.is_some(),
    }
}

fn rel(file_path: &str, root: &str) -> String {
    let v = jsp::relative("/", root, file_path);
    if !v.is_empty() && !v.starts_with("..") {
        jsp::to_posix(&v)
    } else {
        file_path.to_string()
    }
}

struct Fixes {
    applied: Vec<String>,
    skipped: Vec<(String, String)>,
}

fn apply_fixes(report: &Report) -> Fixes {
    let mut applied = Vec::new();
    let mut skipped: Vec<(String, String)> = Vec::new();
    for entry in &report.findings {
        if entry.severity != "auto" {
            skipped.push((entry.id.clone(), "needs a decision from the user".to_string()));
            continue;
        }
        if entry.id == "design-sidecar-legacy-path" {
            let canonical = report.sidecar_candidates.first();
            let present = report.sidecar_candidates.iter().find(|c| exists(c));
            let (Some(canonical), Some(present)) = (canonical, present) else { continue };
            if jsp::resolve(canonical, &[]) == jsp::resolve(present, &[]) {
                continue;
            }
            if exists(canonical) {
                skipped.push((entry.id.clone(), format!("{} already exists; not overwriting", rel(canonical, &report.project_root))));
                continue;
            }
            let dir = jsp::dirname(canonical);
            if let Err(e) = std::fs::create_dir_all(&dir) {
                skipped.push((entry.id.clone(), format!("could not create {}: {}", rel(&dir, &report.project_root), e)));
                continue;
            }
            if let Err(e) = std::fs::rename(present, canonical) {
                skipped.push((
                    entry.id.clone(),
                    format!("could not move {} to {}: {}", rel(present, &report.project_root), rel(canonical, &report.project_root), e),
                ));
                continue;
            }
            applied.push(format!("Moved {} to {}.", rel(present, &report.project_root), rel(canonical, &report.project_root)));
            continue;
        }
        if entry.id == "cursor-hook-pre-edit-gate" {
            let Some(path) = entry.path.as_deref() else { continue };
            let abs = if jsp::is_absolute(path) { path.to_string() } else { jsp::join(&[&report.project_root, path]) };
            let migrated = std::fs::read_to_string(&abs)
                .ok()
                .and_then(|t| serde_json::from_str::<serde_json::Value>(&t).ok())
                .and_then(|v| crate::hook_markers::migrate_cursor_gate_in_place(&v));
            match migrated {
                Some(next) => {
                    let body = format!("{}\n", json_pretty(&next));
                    if std::fs::write(&abs, body).is_ok() {
                        applied.push(format!("Moved the design hook in {} from preToolUse to postToolUse.", rel(&abs, &report.project_root)));
                    } else {
                        skipped.push((entry.id.clone(), format!("could not write {}", rel(&abs, &report.project_root))));
                    }
                }
                None => skipped.push((entry.id.clone(), "the gate entry is not in the launcher form; run `impeccable hooks on`".to_string())),
            }
            continue;
        }
        if entry.id == "legacy-live-state" {
            skipped.push((entry.id.clone(), "delete by hand once no live session is running".to_string()));
            continue;
        }
        skipped.push((entry.id.clone(), "no automatic migration implemented".to_string()));
    }
    if let (Some(pp), Some(product)) = (&report.abs_product_path, report.ctx.product.as_deref()) {
        if !product.is_empty()
            && read_product_schema_version(product).is_none()
            && !report.findings.iter().any(|f| f.id == "product-schema-legacy")
        {
            match std::fs::write(pp, stamp_product_schema(product, PRODUCT_SCHEMA_VERSION)) {
                Ok(_) => applied.push(format!("Stamped {} as product-schema {}.", rel(pp, &report.project_root), PRODUCT_SCHEMA_VERSION)),
                Err(e) => skipped.push(("product-schema-stamp".to_string(), format!("could not write {}: {}", rel(pp, &report.project_root), e))),
            }
        }
    }
    Fixes { applied, skipped }
}

fn render_text(report: &Report, fixes: Option<&Fixes>, cwd: &str, command: &str, self_cmd: &str) -> String {
    let mut lines: Vec<String> = Vec::new();
    let pr = rel(&report.project_root, cwd);
    lines.push(format!("Impeccable doctor: {}", if pr.is_empty() { "." } else { &pr }));
    if report.ctx.is_monorepo {
        let rr = rel(&report.ctx.repo_root, cwd);
        lines.push(format!("Monorepo, repo root {}.", if rr.is_empty() { "." } else { &rr }));
    }
    lines.push(String::new());
    if report.findings.is_empty() {
        lines.push("No drift found. Every artifact matches what this version reads.".to_string());
    } else {
        for (severity, label) in [("route", "needs a command"), ("mention", "worth saying"), ("auto", "automatic")] {
            let group: Vec<&Finding> = report.findings.iter().filter(|f| f.severity == severity).collect();
            if group.is_empty() {
                continue;
            }
            lines.push(format!("{} ({}):", label, group.len()));
            for f in group {
                lines.push(format!("  {}{}", f.id, f.path.as_ref().filter(|p| !p.is_empty()).map(|p| format!("  [{}]", p)).unwrap_or_default()));
                lines.push(format!("    {}", f.summary));
                lines.push(format!("    → {}", f.fix));
            }
            lines.push(String::new());
        }
    }
    if !report.workspaces.is_empty() {
        lines.push("Workspaces:".to_string());
        for w in &report.workspaces {
            lines.push(format!(
                "  {}  product: {}  design: {}{}",
                w.path,
                w.product_status,
                w.design_status,
                w.platform.as_ref().filter(|p| !p.is_empty()).map(|p| format!("  platform: {}", p)).unwrap_or_default()
            ));
        }
        lines.push(String::new());
    }
    if !report.rule_registry_available {
        lines.push("Note: the bundled detector could not be resolved, so ignored rule ids were not validated.".to_string());
        lines.push(String::new());
    }
    if let Some(f) = fixes {
        lines.push(if f.applied.is_empty() { "Applied nothing.".to_string() } else { "Applied:".to_string() });
        for a in &f.applied {
            lines.push(format!("  {}", a));
        }
        let held: Vec<&(String, String)> = f.skipped.iter().filter(|(_, r)| r != "needs a decision from the user").collect();
        if !held.is_empty() {
            lines.push("Left alone:".to_string());
            for (id, reason) in held {
                lines.push(format!("  {}: {}", id, reason));
            }
        }
    } else if report.findings.iter().any(|f| f.severity == "auto") {
        lines.push(format!(
            "Run `{} doctor --fix` to apply the automatic migrations, or `{} doctor` to work through all of them.",
            self_cmd, command
        ));
    }
    lines.join("\n")
}

/// The printed fix command spells the launcher when the launcher exported
/// IMPECCABLE_SELF, and the plain `impeccable` verb otherwise.
fn self_cmd(env: &Env) -> String {
    env.get("IMPECCABLE_SELF")
        .map(|v| v.trim().to_string())
        .filter(|v| !v.is_empty())
        .map(|v| impeccable_common::launcher::spell_self(&v))
        .unwrap_or_else(|| "impeccable".to_string())
}

/// The text report for the installs at `skill_dirs`, for a caller that does
/// not run from one of them. `impeccable update` runs from the npm shim, where
/// the provider detects as `source` and the hook checks are skipped, so each
/// skill folder names its own provider here, and a provider id exported in
/// the caller's shell is dropped: kept, it would make every pass check the
/// same harness. The findings are the same for every harness except the hook
/// ones, so the reports merge into one. Returns the report and the first
/// folder's `<prefix>impeccable` command.
pub fn report_for_skills(skill_dirs: &[String], cwd: &str, env: &Env) -> Option<(String, String)> {
    let mut merged: Option<(Report, String)> = None;
    for dir in skill_dirs {
        let mut env = env.clone();
        env.insert("IMPECCABLE_SKILL_DIR".to_string(), dir.clone());
        env.remove("IMPECCABLE_PROVIDER_ID");
        let provider = crate::provider::detect(&env, cwd);
        let report = collect(cwd, &TargetOptions::default(), &env, &provider);
        match &mut merged {
            None => merged = Some((report, provider.command)),
            Some((first, _)) => {
                for finding in report.findings {
                    if !first.findings.contains(&finding) {
                        first.findings.push(finding);
                    }
                }
            }
        }
    }
    let (report, command) = merged?;
    Some((render_text(&report, None, cwd, &command, &self_cmd(env)), command))
}

pub fn run(args: &[String], io: &mut Io) -> i32 {
    run_with_stale_binaries(args, io, &[], "")
}

/// [`run`], also reporting any older `impeccable` executables discovered on
/// `PATH` as `stale-path-binary` findings (and in `staleBinaries` when
/// `--json` is passed and the list is non-empty).
pub fn run_with_stale_binaries(
    args: &[String],
    io: &mut Io,
    stale_binaries: &[(String, String)],
    current_version: &str,
) -> i32 {
    let cwd = io.cwd.to_string_lossy().into_owned();
    let env = io.env.clone();
    let provider = crate::provider::detect(&env, &cwd);
    let self_cmd = self_cmd(&env);
    let (flags, target) = match parse_args(args) {
        Ok(v) => v,
        Err(msg) => {
            io.err(&format!("{}\n", msg));
            return 1;
        }
    };
    if flags.help {
        io.out(&format!("{}\n", usage()));
        return 0;
    }
    let mut report = collect(&cwd, &target, &env, &provider);
    for (path, version) in stale_binaries {
        let cur = if current_version.is_empty() {
            String::new()
        } else {
            format!(" (current is {current_version})")
        };
        report.findings.push(Finding {
            id: "stale-path-binary".to_string(),
            artifact: "cli".to_string(),
            severity: "mention",
            path: Some(path.clone()),
            summary: format!("Older impeccable engine ({version}) found on PATH at {path}{cur}."),
            fix: format!("Remove or update {path} so tools and scripts don't run the older engine."),
        });
    }
    let fixes = if flags.fix { Some(apply_fixes(&report)) } else { None };
    if flags.json {
        let mut m = Map::new();
        m.insert("projectRoot".into(), Value::String(report.project_root.clone()));
        m.insert("repoRoot".into(), Value::String(report.ctx.repo_root.clone()));
        m.insert("isMonorepo".into(), Value::Bool(report.ctx.is_monorepo));
        m.insert("productPath".into(), opt_string(&report.ctx.product_path));
        m.insert("designPath".into(), opt_string(&report.ctx.design_path));
        m.insert("platform".into(), opt_string(&report.ctx.platform));
        m.insert("ruleRegistryAvailable".into(), Value::Bool(report.rule_registry_available));
        m.insert("findings".into(), Value::Array(report.findings.iter().map(|f| f.to_value()).collect()));
        m.insert("workspaces".into(), Value::Array(report.workspaces.iter().map(|w| w.to_value()).collect()));
        if !stale_binaries.is_empty() {
            m.insert(
                "staleBinaries".into(),
                Value::Array(
                    stale_binaries
                        .iter()
                        .map(|(path, version)| {
                            let mut e = Map::new();
                            e.insert("path".into(), Value::String(path.clone()));
                            e.insert("version".into(), Value::String(version.clone()));
                            Value::Object(e)
                        })
                        .collect(),
                ),
            );
        }
        if let Some(f) = &fixes {
            let mut fm = Map::new();
            fm.insert("applied".into(), Value::Array(f.applied.iter().cloned().map(Value::String).collect()));
            fm.insert(
                "skipped".into(),
                Value::Array(
                    f.skipped
                        .iter()
                        .map(|(id, reason)| {
                            let mut e = Map::new();
                            e.insert("id".into(), Value::String(id.clone()));
                            e.insert("reason".into(), Value::String(reason.clone()));
                            Value::Object(e)
                        })
                        .collect(),
                ),
            );
            m.insert("fixes".into(), Value::Object(fm));
        }
        io.out(&format!("{}\n", json_pretty(&Value::Object(m))));
        return 0;
    }
    io.out(&format!("{}\n", render_text(&report, fixes.as_ref(), &cwd, &provider.command, &self_cmd)));
    0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compacted_design_with_large_frontmatter_does_not_need_compacting_again() {
        let root = std::env::temp_dir().join(format!("impeccable-doctor-compact-{}", std::process::id()));
        let dir = root.join("site");
        std::fs::create_dir_all(&dir).unwrap();
        let colors: String = (0..60).map(|n| format!("  tone-{n:02}: \"oklch(0.5 0.04 {n})\"\n")).collect();
        let design = format!("---\nname: Example\ncolors:\n{colors}---\n\n# Example\n\n## Layout\n\nConsult this layout section on demand.\n");
        std::fs::write(dir.join("DESIGN.md"), &design).unwrap();
        let cwd = root.to_string_lossy();
        let args = vec!["--target".into(), "site".into()];
        let target = crate::target_args::parse_target_options(&args, true).unwrap();
        let env = Env::new();
        let provider = crate::provider::detect(&env, &cwd);
        let before = collect(&cwd, &target, &env, &provider);
        assert!(before.findings.iter().any(|f| f.id == "design-md-sprawl"));
        let (mut io, cap) = Io::captured("", root.clone(), env.clone());
        let mut compact_args = args;
        compact_args.push("--write".into());
        assert_eq!(crate::design_compact::run(&compact_args, &mut io), 0, "{}", String::from_utf8_lossy(&cap.stderr.borrow()));
        let compacted = std::fs::read_to_string(dir.join("DESIGN.md")).unwrap();
        assert!(compacted.len() > crate::design_map::MAP_BUDGET);
        assert_eq!(std::fs::read_to_string(dir.join(crate::design_compact::ARCHIVE)).unwrap(), design);
        let lookup = crate::design_lookup::lookup(&compacted, "site/DESIGN.md", &dir, &["Layout".into()]);
        assert!(lookup.contains("Consult this layout section on demand."), "{lookup}");
        let after = collect(&cwd, &target, &env, &provider);
        assert!(!after.findings.iter().any(|f| f.id == "design-md-sprawl"));
        std::fs::remove_file(dir.join(crate::design_compact::ARCHIVE)).unwrap();
        let missing = collect(&cwd, &target, &env, &provider);
        assert!(!missing.findings.iter().any(|f| f.id == "design-md-sprawl"));
        let finding = missing.findings.iter().find(|f| f.id == "design-archive-missing").unwrap();
        assert!(finding.summary.contains(".impeccable/design-full.md"));
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn crlf_product_md_stamp_is_recognized_and_fix_preserves_crlf() {
        let root = std::env::temp_dir().join(format!("impeccable-doctor-crlf-{}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        let stamped_crlf = "# Title\r\n\r\n<!-- impeccable:product-schema 1 -->\r\n\r\nbody\r\n";
        std::fs::write(root.join("PRODUCT.md"), stamped_crlf).unwrap();
        let cwd = root.to_string_lossy();
        let target = crate::target_args::parse_target_options(&[], true).unwrap();
        let env = Env::new();
        let provider = crate::provider::detect(&env, &cwd);
        let report = collect(&cwd, &target, &env, &provider);
        assert!(
            !report.findings.iter().any(|f| f.id == "product-schema-legacy"),
            "CRLF PRODUCT.md with stamp must not report product-schema-legacy: {:?}",
            report.findings.iter().map(|f| &f.id).collect::<Vec<_>>()
        );

        // Unstamped CRLF PRODUCT.md with v4 sections is auto-stamped by doctor --fix without introducing bare LF.
        let unstamped_crlf = "# Title\r\n\r\n## Positioning\r\n\r\nClear.\r\n";
        std::fs::write(root.join("PRODUCT.md"), unstamped_crlf).unwrap();
        let (mut io, cap) = Io::captured("", root.clone(), env.clone());
        let args = vec!["--fix".into(), "--json".into()];
        assert_eq!(run(&args, &mut io), 0, "{}", String::from_utf8_lossy(&cap.stderr.borrow()));
        let fixed = std::fs::read_to_string(root.join("PRODUCT.md")).unwrap();
        assert!(fixed.contains("<!-- impeccable:product-schema 1 -->\r\n"), "{fixed:?}");
        assert!(!fixed.replace("\r\n", "").contains('\n'), "doctor --fix must preserve pure CRLF: {fixed:?}");

        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn failed_fix_filesystem_operations_are_skipped_not_applied() {
        let root = std::env::temp_dir().join(format!(
            "impeccable-doctor-fix-fail-{}-{}",
            std::process::id(),
            std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()
        ));
        std::fs::create_dir_all(&root).unwrap();
        // A file where the sidecar's directory belongs makes create_dir_all fail deterministically.
        std::fs::write(root.join(".impeccable"), "blocker\n").unwrap();
        std::fs::write(root.join("DESIGN.json"), "{}\n").unwrap();
        std::fs::write(root.join("PRODUCT.md"), "# Title\n\n## Positioning\n\nClear.\n").unwrap();
        let cwd = root.to_string_lossy().into_owned();
        let env = Env::new();
        let (mut io, cap) = Io::captured("", root.clone(), env.clone());
        let args = vec!["--fix".into(), "--json".into()];
        assert_eq!(run(&args, &mut io), 0, "{}", String::from_utf8_lossy(&cap.stderr.borrow()));
        let json: Value = serde_json::from_str(&String::from_utf8(cap.stdout.borrow().clone()).unwrap()).unwrap();
        let fixes = &json["fixes"];
        let applied = fixes["applied"].as_array().unwrap();
        let skipped = fixes["skipped"].as_array().unwrap();
        assert!(
            !applied.iter().any(|a| a.as_str().unwrap_or_default().starts_with("Moved DESIGN.json")),
            "failed move must not be reported as applied: {fixes:?}"
        );
        assert!(
            skipped.iter().any(|s| s["id"] == "design-sidecar-legacy-path" && s["reason"].as_str().unwrap_or_default().contains(".impeccable")),
            "failed move must be skipped with a path error: {fixes:?}"
        );
        assert!(root.join("DESIGN.json").is_file(), "DESIGN.json must stay in place");
        assert!(!root.join(".impeccable").is_dir(), ".impeccable must remain the blocking file");
        std::fs::remove_dir_all(root).unwrap();

        // A directory where PRODUCT.md belongs makes the stamp write fail deterministically.
        let root = std::env::temp_dir().join(format!(
            "impeccable-doctor-fix-product-{}-{}",
            std::process::id(),
            std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()
        ));
        std::fs::create_dir_all(&root).unwrap();
        std::fs::write(root.join("PRODUCT.md"), "# Title\n\n## Positioning\n\nClear.\n").unwrap();
        let target = crate::target_args::parse_target_options(&[], true).unwrap();
        let provider = crate::provider::detect(&env, &cwd);
        let report = collect(&root.to_string_lossy(), &target, &env, &provider);
        std::fs::remove_file(root.join("PRODUCT.md")).unwrap();
        std::fs::create_dir(root.join("PRODUCT.md")).unwrap();
        let fixes = apply_fixes(&report);
        assert!(!fixes.applied.iter().any(|a| a.starts_with("Stamped")), "failed stamp must not be applied: {:?}", fixes.applied);
        let skipped_product = fixes.skipped.iter().find(|(id, _)| id == "product-schema-stamp");
        assert!(
            skipped_product.is_some_and(|(_, reason)| reason.contains("could not write PRODUCT.md")),
            "failed stamp must be skipped with the path: {:?}",
            fixes.skipped
        );
        assert!(root.join("PRODUCT.md").is_dir(), "PRODUCT.md must remain the blocking directory");
        std::fs::remove_dir_all(root).unwrap();
    }
}
