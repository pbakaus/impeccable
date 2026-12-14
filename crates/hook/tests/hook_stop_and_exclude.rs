use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};

use impeccable_common::jsp;
use impeccable_detect::MissingHtmlEngine;
use impeccable_hook::hook;
use impeccable_hook::hook_lib::{
    bump_edit_count, edited_files, ensure_file, ensure_hook_git_excludes, read_cache, Runtime,
};
use serde_json::{json, Value};

static HTML: MissingHtmlEngine = MissingHtmlEngine;

static SEQ: AtomicUsize = AtomicUsize::new(0);

struct Tmp(PathBuf);

impl Tmp {
    fn new() -> Self {
        let n = SEQ.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!(
            "impeccable-hook-se-{}-{n}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        Self(std::fs::canonicalize(&dir).unwrap_or(dir))
    }

    fn path(&self) -> String {
        self.0.to_string_lossy().into_owned()
    }

    fn write(&self, rel: &str, body: &str) -> String {
        let p = self.0.join(rel);
        if let Some(parent) = p.parent() {
            std::fs::create_dir_all(parent).unwrap();
        }
        std::fs::write(&p, body).unwrap();
        p.to_string_lossy().into_owned()
    }

    fn read(&self, rel: &str) -> String {
        std::fs::read_to_string(self.0.join(rel)).unwrap()
    }

    fn exists(&self, rel: &str) -> bool {
        self.0.join(rel).exists()
    }
}

impl Drop for Tmp {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn rt(cwd: &str, home: &PathBuf) -> Runtime<'static> {
    let mut env = HashMap::new();
    let h = home.to_string_lossy().into_owned();
    env.insert("HOME".into(), h.clone());
    env.insert("USERPROFILE".into(), h);
    env.insert(
        "IMPECCABLE_HOOK_CLAIM_DIR".into(),
        home.join("claims").to_string_lossy().into_owned(),
    );
    env.insert(
        "IMPECCABLE_HOOK_SESSION_DIR".into(),
        home.join("sessions").to_string_lossy().into_owned(),
    );
    Runtime::new(
        cwd.to_string(),
        env,
        "impeccable".into(),
        "impeccable hook",
        &HTML,
    )
}

#[test]
fn git_exclude_ignores_non_repo_dot_git_dir_and_keeps_walking_upward() {
    let t = Tmp::new();
    let home = t.0.join("home");
    std::fs::create_dir_all(&home).unwrap();

    // 1. Standalone folder with a .git directory containing only a keep file (no HEAD/objects).
    let fake_root = jsp::join(&[&t.path(), "standalone"]);
    t.write("standalone/.git/.gitignore", "");
    let sketch = t.write(
        "standalone/sub/sketch.css",
        ".title { background: linear-gradient(90deg, #f472b6, #a78bfa); -webkit-background-clip: text; color: transparent; }\n",
    );
    let sub = jsp::join(&[&fake_root, "sub"]);
    let r = rt(&sub, &home);
    assert_eq!(ensure_hook_git_excludes(&r, &sub).mode, "none");
    assert!(!t.exists("standalone/.git/info/exclude"));

    let ev = json!({
        "hook_event_name": "PostToolUse",
        "session_id": "issue-1899",
        "cwd": sub,
        "tool_name": "Edit",
        "tool_input": { "file_path": sketch },
    })
    .to_string();
    let res = hook::run_hook(&r, &ev);
    assert!(res.stdout.contains("[gradient-text]"), "{}", res.stdout);
    assert!(
        !t.exists("standalone/.git/info/exclude"),
        "hook must not create info/exclude inside a non-repo .git dir"
    );

    // 2. Invalid nested .git dir inside a real parent checkout: keep walking upward.
    t.write("real/.git/HEAD", "ref: refs/heads/main\n");
    std::fs::create_dir_all(t.0.join("real/.git/objects")).unwrap();
    t.write("real/nested/.git/.gitignore", "");
    let nested = jsp::join(&[&t.path(), "real", "nested"]);
    let r_nested = rt(&nested, &home);
    let nested_res = ensure_hook_git_excludes(&r_nested, &nested);
    assert_eq!(nested_res.mode, "git-info-exclude");
    assert!(nested_res.changed);
    assert!(
        !t.exists("real/nested/.git/info/exclude"),
        "must not write into invalid nested .git dir"
    );
    let parent_ex = t.read("real/.git/info/exclude");
    assert!(
        parent_ex.contains("nested/.impeccable/hook.cache.json"),
        "expected parent repo exclude with nested prefix, got:\n{parent_ex}"
    );
}

#[test]
fn git_exclude_validates_gitdir_pointer_files_and_worktrees() {
    let t = Tmp::new();
    let home = t.0.join("home");
    std::fs::create_dir_all(&home).unwrap();

    // 1. Broken gitdir pointer (missing target or target lacking HEAD/objects) is rejected.
    t.write("broken/.git", "gitdir: ../missing-gitdir\n");
    let broken = jsp::join(&[&t.path(), "broken"]);
    assert_eq!(ensure_hook_git_excludes(&rt(&broken, &home), &broken).mode, "none");

    std::fs::create_dir_all(t.0.join("empty-target")).unwrap();
    t.write("empty-ptr/.git", "gitdir: ../empty-target\n");
    let empty_ptr = jsp::join(&[&t.path(), "empty-ptr"]);
    assert_eq!(ensure_hook_git_excludes(&rt(&empty_ptr, &home), &empty_ptr).mode, "none");
    assert!(!t.exists("empty-target/info/exclude"));

    // 2. Valid separate-git-dir / submodule pointer file succeeds.
    t.write("sep-git/HEAD", "ref: refs/heads/main\n");
    std::fs::create_dir_all(t.0.join("sep-git/objects")).unwrap();
    t.write("submod/.git", "gitdir: ../sep-git\n");
    let submod = jsp::join(&[&t.path(), "submod"]);
    let res = ensure_hook_git_excludes(&rt(&submod, &home), &submod);
    assert_eq!(res.mode, "git-info-exclude");
    assert!(t.read("sep-git/info/exclude").contains(".impeccable/hook.cache.json"));

    // 3. Valid linked worktree pointer file writes to common dir's info/exclude.
    t.write("main/.git/HEAD", "ref: refs/heads/main\n");
    std::fs::create_dir_all(t.0.join("main/.git/objects")).unwrap();
    t.write("main/.git/worktrees/wt1/HEAD", "ref: refs/heads/feat\n");
    t.write("main/.git/worktrees/wt1/commondir", "../..\n");
    t.write("wt1/.git", "gitdir: ../main/.git/worktrees/wt1\n");
    let wt1 = jsp::join(&[&t.path(), "wt1"]);
    let wt_res = ensure_hook_git_excludes(&rt(&wt1, &home), &wt1);
    assert_eq!(wt_res.mode, "git-info-exclude");
    assert!(!t.exists("main/.git/worktrees/wt1/info/exclude"));
    assert!(t.read("main/.git/info/exclude").contains(".impeccable/hook.cache.json"));
}

#[test]
fn edited_files_and_stop_hook_skip_zero_edit_count_entries() {
    let t = Tmp::new();
    let home = t.0.join("home");
    std::fs::create_dir_all(&home).unwrap();
    let cwd = t.path();
    let unedited = t.write(
        "src/styles/graph.css",
        ".card { border-left: 4px solid #6366f1; border-radius: 8px; }\n",
    );
    let edited = t.write(
        "src/styles/edited.css",
        ".panel { border-left: 4px solid #6366f1; border-radius: 8px; }\n",
    );

    // Unit check: edited_files excludes editCount: 0 entries even without coScanned.
    let mut cache = read_cache(&cwd);
    ensure_file(&mut cache, "sess-1782", &unedited).insert(
        "findings".into(),
        Value::Array(vec![Value::from("side-tab:1#1")]),
    );
    assert!(
        edited_files(&cache, "sess-1782").is_empty(),
        "editCount == 0 entry must not count as edited"
    );

    // End-to-end Stop check: session cache with only editCount: 0 stays completely silent.
    t.write(
        ".impeccable/hook.cache.json",
        &serde_json::to_string_pretty(&Value::Object(cache.clone())).unwrap(),
    );
    let r = rt(&cwd, &home);
    let stop_ev = json!({
        "hook_event_name": "Stop",
        "session_id": "sess-1782",
        "cwd": cwd,
    })
    .to_string();
    let res = hook::run_stop_hook(&r, &stop_ev);
    assert!(res.stdout.is_empty(), "Stop must stay silent on zero-edit session: {}", res.stdout);
    assert_eq!(
        res.audit.get("skipped").and_then(Value::as_str),
        Some("no-touched-files"),
        "{:?}",
        res.audit
    );

    // Once another file is genuinely edited (editCount >= 1), Stop scans only that file
    // and never reports the unedited editCount == 0 file.
    bump_edit_count(&mut cache, "sess-1782-mixed", &edited);
    ensure_file(&mut cache, "sess-1782-mixed", &unedited).insert(
        "findings".into(),
        Value::Array(vec![Value::from("side-tab:1#1")]),
    );
    t.write(
        ".impeccable/hook.cache.json",
        &serde_json::to_string_pretty(&Value::Object(cache.clone())).unwrap(),
    );
    let stop_mixed = json!({
        "hook_event_name": "Stop",
        "session_id": "sess-1782-mixed",
        "cwd": cwd,
    })
    .to_string();
    let mixed_res = hook::run_stop_hook(&r, &stop_mixed);
    assert!(
        mixed_res.stdout.contains("edited.css") && mixed_res.stdout.contains("[side-tab]"),
        "Stop should still report the actually edited file: {}",
        mixed_res.stdout
    );
    assert!(
        !mixed_res.stdout.contains("graph.css"),
        "Stop must not report unedited editCount == 0 file: {}",
        mixed_res.stdout
    );
}
