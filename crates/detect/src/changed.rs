//! `impeccable detect --changed`: the UI files git reports as changed, so an
//! agent with no design hook can run the detector over its own work without
//! listing the files from memory.
//!
//! Bare `--changed` is the working tree against HEAD (staged, unstaged, and
//! untracked files git does not ignore). `--changed=<ref>` is the working
//! tree against `git merge-base <ref> HEAD`, so a clean CI checkout still
//! sees what the branch committed, plus the same staged, unstaged, and
//! untracked files.
//!
//! Either set is what a directory scan of cwd would walk (scannable
//! extensions, `detector.extensions`, the walker's skipped directories),
//! minus generated paths. Paths come back relative to cwd, so the scan
//! reports them as if they had been typed.

use std::process::{Command, Stdio};

use crate::config::ExtensionEntry;
use crate::file_system::{
    has_scannable_extension_with, is_generated_path, HIDDEN_SOURCE_DIRS, SKIP_DIRS,
};
use crate::jsp;

/// Not inside a git work tree, or git could not run.
pub const NOT_A_REPO: &str = "Error: --changed reads the changed files from git, and this directory is not inside a git work tree. Pass the files or directories to scan instead.\n";

/// `--changed=` with nothing after the `=` (an unset `$BASE_REF`). Bare
/// `--changed` would scan only the work tree, which on a clean CI checkout
/// is nothing, so an empty ref is an error rather than that.
pub const EMPTY_REF: &str = "Error: --changed= needs a ref after the =, e.g. --changed=origin/main. Use --changed with no = to scan only uncommitted changes.\n";

/// The exit status for [`NOT_A_REPO`]: an operational failure, like a target that cannot be read. Exit 2 stays reserved for findings.
pub const NOT_A_REPO_EXIT: i32 = 1;

/// Why `--changed` could not list files. Both variants exit 1 and scan nothing.
#[derive(Debug)]
pub enum ChangedError {
    /// Not inside a git work tree, or git could not run.
    NotARepo,
    /// `base` does not resolve, or it shares no history with HEAD (a shallow clone).
    NoMergeBase { base: String },
}

impl ChangedError {
    pub fn message(&self) -> String {
        match self {
            ChangedError::NotARepo => NOT_A_REPO.to_string(),
            ChangedError::NoMergeBase { base } => no_merge_base_message(base),
        }
    }
}

/// Names the ref and points a CI checkout at a full history.
pub fn no_merge_base_message(base: &str) -> String {
    format!("Error: --changed={base} could not find a merge base with that ref. The ref may be unknown, or this checkout may be shallow. Fetch the base with full history (fetch-depth: 0, or git fetch origin <branch>) and try again.\n")
}

fn git(cwd: &str, args: &[&str]) -> Option<Vec<u8>> {
    let mut cmd = Command::new("git");
    cmd.arg("--no-optional-locks")
        .args(args)
        .current_dir(cwd)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    impeccable_common::proc::hide_window(&mut cmd);
    let out = cmd.output().ok()?;
    out.status.success().then_some(out.stdout)
}

/// `rev` peels to a commit. Used so `--changed <ref>` is not mistaken for a target.
pub fn resolves_to_commit(cwd: &str, rev: &str) -> bool {
    let spec = format!("{rev}^{{commit}}");
    git(
        cwd,
        &["rev-parse", "--verify", "--quiet", "--end-of-options", &spec],
    )
    .is_some()
}

/// cwd's path inside the work tree (`""` at the top, `"apps/web/"` below it).
/// `None` outside a work tree and inside `.git`.
fn work_tree_prefix(cwd: &str) -> Option<String> {
    let prefix = git(cwd, &["rev-parse", "--is-inside-work-tree", "--show-prefix"])?;
    let prefix = String::from_utf8_lossy(&prefix).into_owned();
    let mut lines = prefix.lines();
    if lines.next() != Some("true") {
        return None;
    }
    Some(lines.next().unwrap_or("").to_string())
}

/// NUL-separated paths from `git diff --name-only -z`. A trailing NUL yields
/// an empty field, which is dropped.
fn nul_paths(bytes: &[u8]) -> Vec<String> {
    String::from_utf8_lossy(bytes)
        .split('\0')
        .filter(|p| !p.is_empty())
        .map(|p| p.to_string())
        .collect()
}

/// Porcelain v1 `-z` paths, repo-root-relative. A rename or copy contributes
/// its new path (the following field is the source, and is skipped).
/// `untracked_only` keeps `??` entries, which `git diff` never lists.
fn porcelain_paths(status: &str, untracked_only: bool) -> Vec<String> {
    let mut fields = status.split('\0');
    let mut out = Vec::new();
    while let Some(entry) = fields.next() {
        if entry.len() < 4 {
            continue;
        }
        let (code, path) = entry.split_at(3);
        let code = code.as_bytes();
        if matches!(code[0], b'R' | b'C') || matches!(code[1], b'R' | b'C') {
            fields.next();
        }
        if untracked_only && (code[0] != b'?' || code[1] != b'?') {
            continue;
        }
        if !path.is_empty() {
            out.push(path.to_string());
        }
    }
    out
}

/// Repo-root-relative paths narrowed to the UI files a directory scan of cwd
/// would walk, relative to cwd, sorted and deduplicated.
fn filter_ui_files(
    paths: Vec<String>,
    prefix: &str,
    cwd: &str,
    extensions: &[ExtensionEntry],
) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for path in paths {
        let Some(rel) = path.strip_prefix(prefix) else {
            continue;
        };
        if rel.is_empty() || !keep(rel, cwd, extensions) || out.iter().any(|p| p == rel) {
            continue;
        }
        out.push(rel.to_string());
    }
    out.sort();
    out
}

/// The changed UI files under `cwd`, relative to it, sorted by path.
/// `None` when `cwd` is not inside a git work tree.
pub fn changed_ui_files(cwd: &str, extensions: &[ExtensionEntry]) -> Option<Vec<String>> {
    let prefix = work_tree_prefix(cwd)?;
    // Porcelain paths are relative to the work tree root whatever cwd is; the
    // `.` pathspec keeps the listing to cwd's subtree.
    let status = git(
        cwd,
        &["status", "--porcelain=v1", "-z", "--untracked-files=all", "--", "."],
    )?;
    let status = String::from_utf8_lossy(&status).into_owned();
    Some(filter_ui_files(porcelain_paths(&status, false), &prefix, cwd, extensions))
}

/// UI files changed between `git merge-base <base> HEAD` and the working tree
/// (committed on the branch, staged, and unstaged), plus untracked files git
/// does not ignore. Deleted paths are excluded.
pub fn changed_ui_files_since(
    cwd: &str,
    base: &str,
    extensions: &[ExtensionEntry],
) -> Result<Vec<String>, ChangedError> {
    let prefix = work_tree_prefix(cwd).ok_or(ChangedError::NotARepo)?;
    // `--` so a ref that looks like a flag is still a ref. Failure here is an
    // unknown name or two histories with no common ancestor (a shallow clone
    // whose base commit was not fetched).
    let mb = git(cwd, &["merge-base", "--", base, "HEAD"]).ok_or_else(|| {
        ChangedError::NoMergeBase { base: base.to_string() }
    })?;
    let mb = String::from_utf8_lossy(&mb).trim().to_string();
    if mb.is_empty() {
        return Err(ChangedError::NoMergeBase { base: base.to_string() });
    }
    // `diff.relative=false` keeps names repo-root-relative, like porcelain,
    // even when the repo sets diff.relative. `--diff-filter=ACMRT` drops
    // deletions and keeps type changes (a symlink replaced by a regular
    // file); a rename's name-only entry is the new path.
    let diff = git(
        cwd,
        &[
            "-c",
            "diff.relative=false",
            "diff",
            "--name-only",
            "-z",
            "--diff-filter=ACMRT",
            &mb,
            "--",
            ".",
        ],
    )
    .ok_or(ChangedError::NotARepo)?;
    let status = git(
        cwd,
        &["status", "--porcelain=v1", "-z", "--untracked-files=all", "--", "."],
    )
    .ok_or(ChangedError::NotARepo)?;
    let status = String::from_utf8_lossy(&status).into_owned();
    let mut paths = nul_paths(&diff);
    paths.extend(porcelain_paths(&status, true));
    Ok(filter_ui_files(paths, &prefix, cwd, extensions))
}

/// Whether a directory scan of cwd would scan `rel`, it is not a generated
/// path, and it is a regular file on disk (which drops deletions, modified
/// submodules and nested repositories without decoding status letters).
fn keep(rel: &str, cwd: &str, extensions: &[ExtensionEntry]) -> bool {
    let parts: Vec<&str> = rel.split('/').collect();
    let Some((name, dirs)) = parts.split_last() else {
        return false;
    };
    let skipped_dir = dirs.iter().any(|d| {
        SKIP_DIRS.contains(d) || (d.starts_with('.') && !HIDDEN_SOURCE_DIRS.contains(d))
    });
    if skipped_dir || !has_scannable_extension_with(name, extensions) {
        return false;
    }
    // Leading slash so a directory name only matches inside cwd, never in
    // the path above it.
    if is_generated_path(&format!("/{rel}")) {
        return false;
    }
    std::fs::metadata(jsp::resolve(cwd, &[rel]))
        .map(|m| m.is_file())
        .unwrap_or(false)
}
