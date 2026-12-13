//! `detect --changed` scans the UI files git reports as changed: tracked
//! files modified against HEAD and untracked files git does not ignore,
//! under cwd, as if each had been passed as a file argument.

use std::collections::{BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::process::Command;

use impeccable_common::Io;
use impeccable_detect::cli::run_detect;
use impeccable_detect::{Engines, MissingHtmlEngine};

/// A CSS line every scan flags (overused-font), so the files a scan read
/// show up in its findings.
const FLAGGED: &str = ".a { font-family: Inter, sans-serif; }\n";

fn tmp(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("impeccable-changed-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn write(dir: &Path, rel: &str, text: &str) {
    let p = dir.join(rel);
    std::fs::create_dir_all(p.parent().unwrap()).unwrap();
    std::fs::write(p, text).unwrap();
}

/// git isolated from the user's config: no signing, hooks, or fsmonitor.
fn git(dir: &Path, args: &[&str]) {
    let status = Command::new("git")
        .args(["-c", "commit.gpgsign=false", "-c", "core.hooksPath=/dev/null", "-c", "core.fsmonitor=false"])
        .args(["-c", "user.email=test@example.com", "-c", "user.name=Test", "-c", "init.defaultBranch=main"])
        .args(args)
        .current_dir(dir)
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .output()
        .unwrap();
    assert!(status.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&status.stderr));
}

fn run(cwd: &Path, flags: &[&str]) -> (i32, String, String) {
    let mut args: Vec<String> = flags.iter().map(|s| s.to_string()).collect();
    args.insert(0, "--no-design-system".into());
    let (mut io, cap) = Io::captured("", cwd.to_path_buf(), HashMap::new());
    let engines = Engines { html: &MissingHtmlEngine, url: None };
    let code = run_detect(&args, &mut io, &engines);
    let out = String::from_utf8(cap.stdout.borrow().clone()).unwrap();
    let err = String::from_utf8(cap.stderr.borrow().clone()).unwrap();
    (code, out, err)
}

/// The distinct files a `--json` scan reported, relative to `root`.
fn files(root: &Path, json: &str) -> BTreeSet<String> {
    let root = std::fs::canonicalize(root).unwrap();
    let v: serde_json::Value = serde_json::from_str(json).unwrap();
    v.as_array()
        .unwrap()
        .iter()
        .map(|f| {
            let file = PathBuf::from(f["file"].as_str().unwrap());
            let file = std::fs::canonicalize(&file).unwrap_or(file);
            file.strip_prefix(&root).unwrap().to_string_lossy().replace('\\', "/")
        })
        .collect()
}

/// A repo with one commit, then every kind of change on top of it.
fn repo(name: &str) -> PathBuf {
    let dir = tmp(name);
    write(&dir, "src/clean.css", FLAGGED);
    write(&dir, "src/modified.css", ".m { color: red; }\n");
    write(&dir, "src/staged.css", ".s { color: red; }\n");
    write(&dir, "src/deleted.css", FLAGGED);
    write(&dir, "src/old-name.css", FLAGGED);
    write(&dir, "app/web/page.css", ".p { color: red; }\n");
    write(&dir, ".gitignore", "ignored/\n");
    git(&dir, &["init", "-q"]);
    git(&dir, &["add", "."]);
    git(&dir, &["commit", "-qm", "init"]);
    write(&dir, "src/modified.css", FLAGGED);
    write(&dir, "src/staged.css", FLAGGED);
    git(&dir, &["add", "src/staged.css"]);
    std::fs::remove_file(dir.join("src/deleted.css")).unwrap();
    git(&dir, &["mv", "src/old-name.css", "src/new-name.css"]);
    write(&dir, "src/Untracked.jsx", &format!("export const U = () => <style>{{`{}`}}</style>;\n", FLAGGED.trim()));
    write(&dir, "src/notes.md", "font-family: Inter\n");
    write(&dir, "ignored/gitignored.css", FLAGGED);
    write(&dir, "src/bundle.min.css", FLAGGED);
    write(&dir, "node_modules/pkg/x.css", FLAGGED);
    write(&dir, "app/web/page.css", FLAGGED);
    dir
}

/// A CSS line that still flags, and is not byte-identical to [`FLAGGED`],
/// so git's rename detection pairs a pure `mv` with its new path.
const FLAGGED_RENAME: &str = ".old { font-family: Inter, sans-serif; }\n";

/// `main` has the base files. `feature` commits an add, a delete, a rename
/// and a modification, then `main` moves on without the branch. The work
/// tree is clean on `feature` when this returns. `src/base.css` differs from
/// `main`'s tip and matches the merge base, so a diff against the tip would
/// scan it and a diff against the merge base would not.
fn branch_repo(name: &str) -> PathBuf {
    let dir = tmp(name);
    write(&dir, "src/base.css", FLAGGED);
    write(&dir, "src/deleted.css", FLAGGED);
    write(&dir, "src/old-name.css", FLAGGED_RENAME);
    write(&dir, "src/dirty.css", FLAGGED);
    write(&dir, "src/staged.css", FLAGGED);
    write(&dir, "app/web/page.css", ".p { color: red; }\n");
    write(&dir, "README.md", "notes\n");
    write(&dir, ".gitignore", "ignored/\n");
    git(&dir, &["init", "-q"]);
    git(&dir, &["add", "."]);
    git(&dir, &["commit", "-qm", "init"]);
    git(&dir, &["checkout", "-q", "-b", "feature"]);
    write(&dir, "src/branch.css", FLAGGED);
    git(&dir, &["add", "src/branch.css"]);
    git(&dir, &["rm", "-q", "src/deleted.css"]);
    git(&dir, &["mv", "src/old-name.css", "src/new-name.css"]);
    write(&dir, "app/web/page.css", FLAGGED);
    git(&dir, &["add", "-A"]);
    git(&dir, &["commit", "-qm", "feature"]);
    git(&dir, &["checkout", "-q", "main"]);
    write(&dir, "src/base.css", ".base { color: blue; }\n");
    write(&dir, "src/main-only.css", FLAGGED);
    git(&dir, &["add", "."]);
    git(&dir, &["commit", "-qm", "main moves"]);
    git(&dir, &["checkout", "-q", "feature"]);
    dir
}

fn scanned(dir: &Path, flags: &[&str]) -> BTreeSet<String> {
    let (code, out, err) = run(dir, flags);
    assert_eq!(code, 2, "{err}{out}");
    files(dir, &out)
}

#[test]
fn scans_exactly_the_changed_ui_files() {
    let dir = repo("scan");
    let (code, out, err) = run(&dir, &["--json", "--changed"]);
    assert_eq!(code, 2, "{err}");
    let want: BTreeSet<String> = [
        "app/web/page.css",
        "src/Untracked.jsx",
        "src/modified.css",
        "src/new-name.css",
        "src/staged.css",
    ]
    .into_iter()
    .map(String::from)
    .collect();
    assert_eq!(files(&dir, &out), want);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn output_matches_the_same_files_passed_as_arguments() {
    let dir = repo("same");
    let (_, changed, _) = run(&dir, &["--json", "--changed"]);
    // In git's order: paths sorted by bytes.
    let (_, explicit, _) = run(
        &dir,
        &["--json", "app/web/page.css", "src/Untracked.jsx", "src/modified.css", "src/new-name.css", "src/staged.css"],
    );
    assert_eq!(changed, explicit);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_subdirectory_scans_only_its_own_changes() {
    let dir = repo("subdir");
    let (code, out, err) = run(&dir.join("app/web"), &["--json", "--changed"]);
    assert_eq!(code, 2, "{err}");
    assert_eq!(files(&dir, &out), BTreeSet::from(["app/web/page.css".to_string()]));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn honors_ignore_files_config() {
    let dir = repo("ignorefiles");
    write(&dir, ".impeccable/config.json", r#"{ "detector": { "ignoreFiles": ["app/**"] } }"#);
    let (_, out, _) = run(&dir, &["--json", "--changed"]);
    let got = files(&dir, &out);
    assert!(!got.contains("app/web/page.css"), "{got:?}");
    assert!(got.contains("src/modified.css"), "{got:?}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_clean_tree_is_a_clean_scan() {
    let dir = tmp("clean");
    write(&dir, "src/a.css", FLAGGED);
    git(&dir, &["init", "-q"]);
    git(&dir, &["add", "."]);
    git(&dir, &["commit", "-qm", "init"]);
    // A changed file that is not UI does not count.
    write(&dir, "README.md", "notes\n");
    assert_eq!(run(&dir, &["--json", "--changed"]), (0, "[]\n".into(), String::new()));
    assert_eq!(run(&dir, &["--changed"]), (0, String::new(), "No changed UI files to scan.\n".into()));
    assert_eq!(run(&dir, &["--quiet", "--changed"]), (0, String::new(), String::new()));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn outside_a_git_work_tree_exits_1() {
    let dir = tmp("norepo");
    write(&dir, "a.css", FLAGGED);
    // The temp dir must not sit inside some other checkout.
    let inside = Command::new("git")
        .args(["rev-parse", "--is-inside-work-tree"])
        .current_dir(&dir)
        .output()
        .unwrap();
    if inside.status.success() {
        eprintln!("skipping: the temp dir is inside a git work tree");
        return;
    }
    let (code, out, err) = run(&dir, &["--json", "--changed"]);
    assert_eq!(code, 1);
    assert_eq!(out, "");
    assert!(err.starts_with("Error: --changed reads the changed files from git"), "{err}");
    // A base ref outside a repo is the same error, not the unknown-ref one.
    let (code, out, err) = run(&dir, &["--json", "--changed=origin/main"]);
    assert_eq!(code, 1);
    assert_eq!(out, "");
    assert!(err.starts_with("Error: --changed reads the changed files from git"), "{err}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn takes_no_targets() {
    let dir = repo("targets");
    let (code, out, err) = run(&dir, &["--changed", "src"]);
    assert_eq!((code, out.as_str()), (1, ""));
    assert_eq!(err, "Error: --changed scans the files git reports as changed and takes no file, URL, or --cdp targets\n");
    let _ = std::fs::remove_dir_all(&dir);
}

/// Review (Greptile): `--changed` with a wiring mode was silently ignored.
#[test]
fn wiring_modes_reject_changed() {
    let dir = repo("wiring");
    std::fs::write(dir.join("page.html"), "<!DOCTYPE html><html><body><a href=\"/\">Home</a></body></html>\n").unwrap();
    for mode in ["--before", "--kept"] {
        let (code, out, err) = run(&dir, &[mode, "--changed", "page.html"]);
        assert_eq!((code, out.as_str()), (1, ""), "{mode}");
        assert_eq!(err, format!("Error: {mode} works on local HTML files and cannot be used with --changed\n"));
    }
    assert!(!dir.join(".impeccable/wiring").exists());
    let _ = std::fs::remove_dir_all(&dir);
}

/// The branch's committed UI files, and not a file that only `main` changed
/// after the fork (that would mean the diff was against the tip).
#[test]
fn branch_commit_vs_main_is_scanned() {
    let dir = branch_repo("branch");
    let want: BTreeSet<String> = ["app/web/page.css", "src/branch.css", "src/new-name.css"]
        .into_iter()
        .map(String::from)
        .collect();
    assert_eq!(scanned(&dir, &["--json", "--changed=main"]), want);
    let (_, since, _) = run(&dir, &["--json", "--changed=main"]);
    let (_, explicit, _) = run(&dir, &["--json", "app/web/page.css", "src/branch.css", "src/new-name.css"]);
    assert_eq!(since, explicit);
    let _ = std::fs::remove_dir_all(&dir);
}

/// A clean checkout has nothing for bare `--changed` and still has the
/// branch's files for `--changed=main`.
#[test]
fn clean_tree_with_base_still_finds_branch_files() {
    let dir = branch_repo("clean-base");
    assert_eq!(run(&dir, &["--changed"]), (0, String::new(), "No changed UI files to scan.\n".into()));
    assert_eq!(run(&dir, &["--json", "--changed"]), (0, "[]\n".into(), String::new()));
    let got = scanned(&dir, &["--json", "--changed=main"]);
    assert!(got.contains("src/branch.css"), "{got:?}");
    assert!(got.contains("app/web/page.css"), "{got:?}");
    assert!(!got.contains("src/base.css"), "{got:?}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn deleted_file_since_base_is_skipped() {
    let dir = branch_repo("deleted");
    let got = scanned(&dir, &["--json", "--changed=main"]);
    assert!(!got.contains("src/deleted.css"), "{got:?}");
    assert!(got.contains("src/branch.css"), "{got:?}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn rename_since_base_reports_the_new_path() {
    let dir = branch_repo("rename");
    let got = scanned(&dir, &["--json", "--changed=main"]);
    assert!(got.contains("src/new-name.css"), "{got:?}");
    assert!(!got.contains("src/old-name.css"), "{got:?}");
    let _ = std::fs::remove_dir_all(&dir);
}

/// Bare `--changed` stays on the work tree. A commit that is already on
/// HEAD is not "changed" until a base ref asks for it. Staged, unstaged and
/// untracked files are in both sets; generated, ignored and non-UI paths
/// are in neither.
#[test]
fn bare_changed_is_unchanged_on_a_branch() {
    let dir = branch_repo("bare");
    write(&dir, "src/dirty.css", &format!("{FLAGGED}.d {{ color: red; }}\n"));
    write(&dir, "src/staged.css", &format!("{FLAGGED}.s {{ color: red; }}\n"));
    git(&dir, &["add", "src/staged.css"]);
    write(&dir, "src/untracked.css", FLAGGED);
    write(&dir, "src/notes.md", "font-family: Inter\n");
    write(&dir, "ignored/skip.css", FLAGGED);
    write(&dir, "src/bundle.min.css", FLAGGED);
    let bare = scanned(&dir, &["--json", "--changed"]);
    let bare_again = scanned(&dir, &["--changed", "--json"]);
    assert_eq!(bare, bare_again);
    let want_bare: BTreeSet<String> = ["src/dirty.css", "src/staged.css", "src/untracked.css"]
        .into_iter()
        .map(String::from)
        .collect();
    assert_eq!(bare, want_bare);
    let since = scanned(&dir, &["--json", "--changed=main"]);
    assert!(since.is_superset(&want_bare), "{since:?}");
    for path in ["src/branch.css", "src/new-name.css", "app/web/page.css"] {
        assert!(since.contains(path), "{path} missing from {since:?}");
        assert!(!bare.contains(path), "{path} leaked into bare --changed: {bare:?}");
    }
    for path in ["src/deleted.css", "src/old-name.css", "src/base.css", "src/main-only.css", "src/bundle.min.css", "ignored/skip.css", "src/notes.md", "README.md"] {
        assert!(!since.contains(path), "{path} in {since:?}");
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn unknown_ref_exits_1() {
    let dir = tmp("badref");
    write(&dir, "src/a.css", FLAGGED);
    git(&dir, &["init", "-q"]);
    git(&dir, &["add", "."]);
    git(&dir, &["commit", "-qm", "init"]);
    let (code, out, err) = run(&dir, &["--json", "--changed=no-such-ref"]);
    assert_eq!((code, out.as_str()), (1, ""));
    assert!(err.contains("no-such-ref"), "{err}");
    assert!(err.contains("fetch-depth: 0"), "{err}");
    assert!(err.contains("git fetch origin <branch>"), "{err}");
    assert!(!err.contains("not inside a git work tree"), "{err}");
    // A following positional argument is a target regardless of ref resolution.
    let (code, out, err) = run(&dir, &["--changed", "no-such-ref"]);
    assert_eq!((code, out.as_str()), (1, ""));
    assert_eq!(err, "Error: --changed scans the files git reports as changed and takes no file, URL, or --cdp targets\n");
    // A real ref with no common ancestor (what a shallow clone looks like).
    git(&dir, &["checkout", "-q", "--orphan", "other"]);
    git(&dir, &["rm", "-qrf", "."]);
    write(&dir, "other.css", FLAGGED);
    git(&dir, &["add", "other.css"]);
    git(&dir, &["commit", "-qm", "unrelated"]);
    git(&dir, &["checkout", "-q", "main"]);
    let (code, out, err) = run(&dir, &["--json", "--changed=other"]);
    assert_eq!((code, out.as_str()), (1, ""), "{err}");
    assert!(err.contains("--changed=other"), "{err}");
    assert!(err.contains("fetch-depth: 0"), "{err}");
    let _ = std::fs::remove_dir_all(&dir);
}

/// Only `--changed=<ref>` takes a ref; a bare `--changed` leaves any
/// following positional argument as a target, even when it names a commit.
#[test]
fn only_equals_form_takes_a_ref() {
    let dir = branch_repo("notarget");
    let (code, _, err) = run(&dir, &["--json", "--changed=main"]);
    assert_eq!(code, 2, "{err}");
    assert!(!err.contains("takes no file"), "{err}");
    let target_err = "Error: --changed scans the files git reports as changed and takes no file, URL, or --cdp targets\n";
    for flags in [
        vec!["--json", "--changed", "main"],
        vec!["--changed", "src"],
        vec!["--changed=main", "src"],
    ] {
        let (code, out, err) = run(&dir, &flags);
        assert_eq!((code, out.as_str(), err.as_str()), (1, "", target_err), "{flags:?}");
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn subdirectory_since_base_scans_only_its_own_changes() {
    let dir = branch_repo("sub-base");
    let (code, out, err) = run(&dir.join("app/web"), &["--json", "--changed=main"]);
    assert_eq!(code, 2, "{err}");
    assert_eq!(files(&dir, &out), BTreeSet::from(["app/web/page.css".to_string()]));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn changed_ref_conflicts_like_bare_changed() {
    let dir = branch_repo("conflicts");
    let (code, out, err) = run(&dir, &["--list-rules", "--changed=main"]);
    assert_eq!((code, out.as_str()), (1, ""));
    assert!(err.contains("--list-rules"), "{err}");
    std::fs::write(dir.join("page.html"), "<!DOCTYPE html><html><body><a href=\"/\">Home</a></body></html>\n").unwrap();
    let (code, out, err) = run(&dir, &["--before", "--changed=main", "page.html"]);
    assert_eq!((code, out.as_str()), (1, ""));
    assert_eq!(err, "Error: --before works on local HTML files and cannot be used with --changed\n");
    assert!(!dir.join(".impeccable/wiring").exists());
    let _ = std::fs::remove_dir_all(&dir);
}

/// A branch that replaces a tracked symlink with a regular file is a type
/// change (`T`), not a modification. It is still a changed UI file.
#[cfg(unix)]
#[test]
fn symlink_replaced_by_a_file_since_base_is_scanned() {
    let dir = branch_repo("typechange");
    git(&dir, &["checkout", "-q", "main"]);
    std::os::unix::fs::symlink("base.css", dir.join("src/linked.css")).unwrap();
    git(&dir, &["add", "src/linked.css"]);
    git(&dir, &["commit", "-qm", "link"]);
    git(&dir, &["checkout", "-q", "feature"]);
    git(&dir, &["merge", "-q", "--no-edit", "main"]);
    std::fs::remove_file(dir.join("src/linked.css")).unwrap();
    write(&dir, "src/linked.css", FLAGGED);
    git(&dir, &["add", "src/linked.css"]);
    git(&dir, &["commit", "-qm", "unlink"]);
    let got = scanned(&dir, &["--json", "--changed=main"]);
    assert!(got.contains("src/linked.css"), "{got:?}");
    let _ = std::fs::remove_dir_all(&dir);
}

/// `--changed="$BASE_REF"` with the variable unset must not fall back to
/// bare `--changed`, which scans nothing on a clean checkout and passes.
#[test]
fn an_empty_ref_exits_1_and_scans_nothing() {
    let dir = branch_repo("emptyref");
    let want = "Error: --changed= needs a ref after the =, e.g. --changed=origin/main. Use --changed with no = to scan only uncommitted changes.\n";
    for flags in [
        vec!["--json", "--changed="],
        vec!["--changed="],
        vec!["--github", "--changed="],
    ] {
        let (code, out, err) = run(&dir, &flags);
        assert_eq!((code, out.as_str(), err.as_str()), (1, "", want), "{flags:?}");
    }
    // A bare `--changed` followed by an empty positional argument treats it as a target.
    let (code, out, err) = run(&dir, &["--json", "--changed", ""]);
    assert_eq!(
        (code, out.as_str(), err.as_str()),
        (1, "", "Error: --changed scans the files git reports as changed and takes no file, URL, or --cdp targets\n")
    );
    // Bare `--changed` keeps its meaning: a clean tree is a clean scan.
    assert_eq!(run(&dir, &["--json", "--changed"]), (0, "[]\n".into(), String::new()));
    let _ = std::fs::remove_dir_all(&dir);
}
