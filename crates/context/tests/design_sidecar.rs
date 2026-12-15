use impeccable_common::Io;
use impeccable_context::context::load_context;
use impeccable_context::design_sidecar::{fingerprint, run as run_design_sidecar, stamp};
use impeccable_context::staleness::{
    check_design_sidecar, collect_boot_finding_groups, BootExtras, Finding,
};
use impeccable_context::target_args::TargetOptions;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

static NEXT_ID: AtomicU64 = AtomicU64::new(0);

const ORIGINAL: &[u8] = b"# Design\n\nUse blue buttons.\n";
const CHANGED: &[u8] = b"# Design\n\nUse red buttons.\n";

struct Fixture {
    root: PathBuf,
}

impl Fixture {
    fn new(fp: Option<Value>) -> Self {
        let root = std::env::temp_dir().join(format!(
            "impeccable-846-sidecar-{}-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos(),
            NEXT_ID.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir_all(root.join(".impeccable")).unwrap();
        fs::write(root.join("DESIGN.md"), ORIGINAL).unwrap();
        let mut sidecar = json!({"schemaVersion": 2, "extensions": {"shadows": []}});
        if let Some(value) = fp {
            sidecar["designMdFingerprint"] = value;
        }
        fs::write(
            root.join(".impeccable/design.json"),
            serde_json::to_vec(&sidecar).unwrap(),
        )
        .unwrap();
        Self::set_mtime(&root.join(".impeccable/design.json"), 200);
        Self { root }
    }

    fn set_mtime(path: &Path, seconds: u64) {
        // Windows requires a writable handle to update modification times.
        fs::File::options()
            .write(true)
            .open(path)
            .unwrap()
            .set_times(fs::FileTimes::new().set_modified(UNIX_EPOCH + Duration::from_secs(seconds)))
            .unwrap();
    }

    fn write_source(&self, bytes: &[u8], seconds: u64) {
        fs::write(self.root.join("DESIGN.md"), bytes).unwrap();
        Self::set_mtime(&self.root.join("DESIGN.md"), seconds);
    }

    fn findings(&self) -> Vec<Finding> {
        let source = self.root.join("DESIGN.md");
        let sidecar = self.root.join(".impeccable/design.json");
        let before = fs::read(&sidecar).unwrap();
        let source_bytes = fs::read(&source).ok();
        let findings = check_design_sidecar(
            Some(source.to_str().unwrap()),
            source_bytes.as_deref(),
            &[sidecar.to_str().unwrap().into()],
            self.root.to_str().unwrap(),
        );
        assert_eq!(
            before,
            fs::read(&sidecar).unwrap(),
            "read-only check must never stamp or modify a sidecar"
        );
        findings
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

fn has(findings: &[Finding], id: &str) -> bool {
    findings.iter().any(|f| f.id == id)
}

fn run_cmd(cwd: &Path, args: &[&str]) -> (i32, String, String) {
    let owned: Vec<String> = args.iter().map(|s| s.to_string()).collect();
    let (mut io, cap) = Io::captured("", cwd.to_path_buf(), HashMap::new());
    let code = run_design_sidecar(&owned, &mut io);
    let stdout = String::from_utf8(cap.stdout.borrow().clone()).unwrap();
    let stderr = String::from_utf8(cap.stderr.borrow().clone()).unwrap();
    (code, stdout, stderr)
}

#[test]
fn fingerprint_fixes_checkout_false_positive_and_old_mtime_false_negative() {
    let fixture = Fixture::new(Some(fingerprint(ORIGINAL)));

    // Unchanged bytes with newer mtime (git checkout / fresh worktree): NOT stale!
    fixture.write_source(ORIGINAL, 300);
    assert!(!has(&fixture.findings(), "design-sidecar-stale"));

    // CRLF checkout of identical content: NOT stale!
    let crlf: Vec<u8> = b"# Design\r\n\r\nUse blue buttons.\r\n".to_vec();
    fixture.write_source(&crlf, 400);
    assert!(!has(&fixture.findings(), "design-sidecar-stale"));

    // Real content edit with an OLDER mtime: MUST report stale!
    fixture.write_source(CHANGED, 100);
    let stale = fixture.findings();
    assert!(has(&stale, "design-sidecar-stale"));
    assert!(
        stale[0].summary.contains("differs from the fingerprint"),
        "{}",
        stale[0].summary
    );

    // Restoring original bytes clears stale even with a newer mtime!
    fixture.write_source(ORIGINAL, 500);
    assert!(!has(&fixture.findings(), "design-sidecar-stale"));
}

#[test]
fn legacy_and_unsupported_stamps_agree_on_mtime_fallback_in_boot_and_doctor() {
    for bad_stamp in [
        None,
        Some(json!("not-an-object")),
        Some(json!({"algorithm": "sha512", "normalization": "lf-v1", "digest": "a".repeat(64)})),
        Some(json!({"algorithm": "sha256", "normalization": "lf-v2", "digest": "a".repeat(64)})),
        Some(json!({"algorithm": "sha256", "normalization": "lf-v1", "digest": "short"})),
    ] {
        let fixture = Fixture::new(bad_stamp);
        fixture.write_source(ORIGINAL, 100);
        assert!(
            fixture.findings().is_empty(),
            "older legacy source must report no findings (no unverified noise)"
        );

        fixture.write_source(ORIGINAL, 300);
        let findings = fixture.findings();
        assert!(has(&findings, "design-sidecar-stale"));
        assert!(!has(&findings, "design-sidecar-unverified"));

        // Doctor JSON must agree with boot on the exact same workspace.
        let (mut io, cap) = Io::captured("", fixture.root.clone(), HashMap::new());
        let code = impeccable_context::run_doctor(&["--json".into()], &mut io);
        assert_eq!(code, 0);
        let out: Value = serde_json::from_slice(&cap.stdout.borrow()).unwrap();
        let ids: Vec<&str> = out["findings"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|f| f["id"].as_str())
            .collect();
        assert!(ids.contains(&"design-sidecar-stale"), "{ids:?}");
        assert!(!ids.contains(&"design-sidecar-unverified"), "{ids:?}");
    }
}

#[test]
fn boot_reuses_loaded_design_bytes_without_rereading() {
    let fixture = Fixture::new(Some(fingerprint(ORIGINAL)));
    fixture.write_source(ORIGINAL, 300);
    let root = fixture.root.to_str().unwrap();
    let ctx = load_context(root, &TargetOptions::default(), &HashMap::new());
    // Delete DESIGN.md after load_context; boot findings must reuse ctx.design_bytes.
    fs::remove_file(fixture.root.join("DESIGN.md")).unwrap();
    let extras = BootExtras {
        abs_design_path: Some(fixture.root.join("DESIGN.md").to_string_lossy().into_owned()),
        sidecar_candidates: vec![fixture
            .root
            .join(".impeccable/design.json")
            .to_string_lossy()
            .into_owned()],
        project_root_patterns: None,
        target_candidates: vec![],
    };
    let groups = collect_boot_finding_groups(&ctx, root, &extras);
    assert!(groups.design_sidecar.is_empty(), "{:?}", groups.design_sidecar);
}

#[test]
fn stamp_command_stamps_valid_sidecar_and_refuses_invalid_inputs() {
    let fixture = Fixture::new(None);
    let sidecar_path = fixture.root.join(".impeccable/design.json");

    // --help exits 0 without modifying sidecar
    let before = fs::read(&sidecar_path).unwrap();
    let (code, stdout, _) = run_cmd(&fixture.root, &["--help"]);
    assert_eq!(code, 0);
    assert!(stdout.contains("design-sidecar stamp"));
    assert_eq!(fs::read(&sidecar_path).unwrap(), before);

    // Valid stamp writes designMdFingerprint while preserving existing keys & DESIGN.md
    let (code, stdout, stderr) = run_cmd(&fixture.root, &["stamp"]);
    assert_eq!(code, 0, "{stderr}");
    assert!(stdout.contains("Stamped DESIGN.md content fingerprint"));
    let stamped: Value = serde_json::from_slice(&fs::read(&sidecar_path).unwrap()).unwrap();
    assert_eq!(stamped["designMdFingerprint"], fingerprint(ORIGINAL));
    assert_eq!(stamped["extensions"]["shadows"], json!([]));
    assert_eq!(fs::read(fixture.root.join("DESIGN.md")).unwrap(), ORIGINAL);

    // Stamping again is idempotent (no unnecessary rewrite)
    let after_first = fs::read(&sidecar_path).unwrap();
    assert!(stamp(&fixture.root.join("DESIGN.md"), &sidecar_path).is_ok());
    assert_eq!(fs::read(&sidecar_path).unwrap(), after_first);

    // Refuses non-object JSON and schemaVersion != 2
    fs::write(&sidecar_path, "[]").unwrap();
    assert_eq!(run_cmd(&fixture.root, &["stamp"]).0, 1);
    fs::write(&sidecar_path, r#"{"schemaVersion":1}"#).unwrap();
    assert_eq!(run_cmd(&fixture.root, &["stamp"]).0, 1);
    fs::write(&sidecar_path, "{broken").unwrap();
    assert_eq!(run_cmd(&fixture.root, &["stamp"]).0, 1);
}

#[test]
fn stamp_command_resolves_unique_workspace_and_refuses_missing_or_ambiguous_targets() {
    let fixture = Fixture::new(None);
    fs::create_dir_all(fixture.root.join(".git")).unwrap();
    fs::write(
        fixture.root.join("package.json"),
        r#"{"workspaces":["apps/*","packages/*"]}"#,
    )
    .unwrap();
    let app = fixture.root.join("apps/web");
    fs::create_dir_all(app.join(".impeccable")).unwrap();
    fs::write(app.join("package.json"), "{}").unwrap();
    fs::write(app.join("DESIGN.md"), b"# Web design\n").unwrap();
    fs::write(app.join(".impeccable/design.json"), r#"{"schemaVersion":2}"#).unwrap();

    let root_sidecar = fixture.root.join(".impeccable/design.json");
    let root_before = fs::read(&root_sidecar).unwrap();

    // Missing explicit target must fail without touching root.
    assert_eq!(run_cmd(&fixture.root, &["stamp", "--target", "missing"]).0, 1);
    assert_eq!(fs::read(&root_sidecar).unwrap(), root_before);

    // Unique short workspace name stamps only apps/web.
    let (code, _, stderr) = run_cmd(&fixture.root, &["stamp", "--target", "web"]);
    assert_eq!(code, 0, "{stderr}");
    assert_eq!(fs::read(&root_sidecar).unwrap(), root_before);
    let app_json: Value =
        serde_json::from_slice(&fs::read(app.join(".impeccable/design.json")).unwrap()).unwrap();
    assert_eq!(app_json["designMdFingerprint"], fingerprint(b"# Web design\n"));

    // Adding packages/web makes --target web ambiguous: must fail without touching root.
    let pkg = fixture.root.join("packages/web");
    fs::create_dir_all(&pkg).unwrap();
    fs::write(pkg.join("package.json"), "{}").unwrap();
    assert_eq!(run_cmd(&fixture.root, &["stamp", "--target", "web"]).0, 1);
    assert_eq!(fs::read(&root_sidecar).unwrap(), root_before);
}
