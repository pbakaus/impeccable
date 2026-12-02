//! `impeccable detect --baseline <report.json>`.
//!
//! `<report.json>` is the stdout of an earlier `impeccable detect --json`.
//! A current finding matches a baseline finding when the antipattern id, the
//! path relative to cwd, and the snippet with whitespace collapsed are equal.
//! The line is not part of the key, so a finding that moved stays matched.
//! Counts are a multiset: a key that appears N times absorbs N current
//! findings, and one more copy is still reported.
//!
//! `--json` writes absolute paths, so a baseline saved in another checkout
//! (a laptop folder, read in a CI workspace) keeps that folder's prefix.
//! Those saved paths are rebased onto cwd before matching; see [`rebase`].

use std::collections::{HashMap, HashSet};
use std::io::Read;
use std::path::{Component, Path, PathBuf};

use impeccable_core::findings::Finding;

use crate::github_annotations::strip_root;

pub const BASELINE_VALUE_ERROR: &str =
    "Error: --baseline requires a path to a --json report, e.g. --baseline detect-baseline.json\n";

pub const BASELINE_LIST_RULES_CONFLICT: &str =
    "Error: --baseline compares a saved scan and cannot be used with --list-rules\n";

/// The multiset key: rule, cwd-relative path, whitespace-collapsed snippet.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct FindingKey {
    pub antipattern: String,
    pub path: String,
    pub snippet: String,
}

/// Findings from a saved `--json` scan, keyed for multiset matching.
#[derive(Debug, Clone)]
pub struct Baseline {
    counts: HashMap<FindingKey, usize>,
    cwd: String,
}

impl Baseline {
    fn from_findings(findings: Vec<Finding>, cwd: &str) -> Self {
        let mut counts = HashMap::new();
        for finding in &findings {
            *counts.entry(key(finding, cwd)).or_default() += 1;
        }
        Self {
            counts,
            cwd: cwd.to_string(),
        }
    }

    /// Drop findings the baseline still has a copy of. The rest stay in scan
    /// order. `matched_count` is how many were dropped.
    pub fn filter(&self, findings: Vec<Finding>) -> (Vec<Finding>, usize) {
        let keys: Vec<FindingKey> = findings.iter().map(|f| key(f, &self.cwd)).collect();
        let mut counts = rebase(&self.counts, &keys.iter().cloned().collect());
        let mut kept = Vec::with_capacity(findings.len());
        let mut matched = 0;
        for (finding, finding_key) in findings.into_iter().zip(keys) {
            if let Some(left) = counts.get_mut(&finding_key) {
                if *left > 0 {
                    *left -= 1;
                    matched += 1;
                    continue;
                }
            }
            kept.push(finding);
        }
        (kept, matched)
    }
}

/// A saved `--json` report. `std::fs::read` would keep allocating on a
/// multi-gigabyte file or a device that never ends (`/dev/zero` reports
/// size 0). The read stops one byte past this, and anything larger is refused.
const MAX_BASELINE_BYTES: u64 = 32 * 1024 * 1024;

/// Read a `--json` findings array. The error is a full stderr line.
/// The path must be a regular file of at most [`MAX_BASELINE_BYTES`]; it
/// is refused before `open`, which a named pipe with no writer would
/// never return from.
pub fn load_baseline(path: &str, cwd: &str) -> Result<Baseline, String> {
    let resolved = crate::jsp::resolve(cwd, &[path]);
    // A named pipe (FIFO) with no writer never returns from `open`, so the
    // path is statted and refused before it is opened.
    if std::fs::metadata(&resolved).is_ok_and(|meta| !meta.is_file()) {
        return Err(not_regular_error(path));
    }
    // A path swapped for a named pipe after that stat would still block in
    // `open`, so Unix opens nonblocking; the is_file check on the handle
    // below refuses it before a byte is read. A regular file ignores
    // O_NONBLOCK, so reading one is unaffected.
    #[cfg(unix)]
    let opened = {
        use std::os::unix::fs::OpenOptionsExt;
        std::fs::OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_NONBLOCK)
            .open(&resolved)
    };
    #[cfg(not(unix))]
    let opened = std::fs::File::open(&resolved);
    let file = opened.map_err(|err| {
        // The stat above usually refuses a directory first, but the path can
        // be swapped for one before the open, and Windows reports that open
        // as EACCES without saying it is not a file, so report it the same
        // way on every platform.
        if std::fs::metadata(&resolved).is_ok_and(|meta| meta.is_dir()) {
            not_regular_error(path)
        } else {
            read_error(path, &err)
        }
    })?;
    let meta = file.metadata().map_err(|err| read_error(path, &err))?;
    // Size 0 is not "empty" for a device (`/dev/zero`), so a non-file is
    // refused before any byte is kept. `take` still stops the read if a
    // regular file grows past the cap after this stat.
    if !meta.is_file() {
        return Err(not_regular_error(path));
    }
    if meta.len() > MAX_BASELINE_BYTES {
        return Err(too_large_error(path));
    }
    let mut bytes = Vec::with_capacity(meta.len() as usize);
    file.take(MAX_BASELINE_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(|err| read_error(path, &err))?;
    if bytes.len() as u64 > MAX_BASELINE_BYTES {
        return Err(too_large_error(path));
    }
    let findings: Vec<Finding> =
        serde_json::from_slice(&bytes).map_err(|_| not_array_error(path))?;
    Ok(Baseline::from_findings(findings, cwd))
}

pub fn key(finding: &Finding, cwd: &str) -> FindingKey {
    FindingKey {
        antipattern: finding.antipattern.clone(),
        path: relative_path(&finding.file, cwd),
        snippet: collapse_whitespace(&finding.snippet),
    }
}

/// Saved paths that stay absolute after [`relative_path`] are outside cwd.
/// When the baseline came from another checkout, all of them sit under the
/// directory that scan ran in, so they can be read relative to it. That
/// directory is the one ancestor of those paths under which the most saved
/// keys, read relative to it, equal a current key, among those that do not
/// exist on this machine; every saved path under it is then rebased.
///
/// A directory that exists here may hold the saved files themselves (a scan
/// of `../shared` from this checkout), and `../shared/card.html` is not
/// `card.html`, so it is never taken: a baseline read where its own checkout
/// still exists is matched as saved. A saved key that already equals a
/// current key is left alone, and with no candidate nothing changes. A tie
/// goes to the longer directory, then the smaller string, so hash order
/// never decides.
fn rebase(
    counts: &HashMap<FindingKey, usize>,
    current: &HashSet<FindingKey>,
) -> HashMap<FindingKey, usize> {
    let foreign = |key: &FindingKey| is_absolute_path(&key.path) && !current.contains(key);
    let mut scores: HashMap<&str, usize> = HashMap::new();
    for key in counts.keys().filter(|key| foreign(key)) {
        for (slash, _) in key.path.match_indices('/') {
            let probe = FindingKey {
                antipattern: key.antipattern.clone(),
                path: key.path[slash + 1..].to_string(),
                snippet: key.snippet.clone(),
            };
            if !probe.path.is_empty() && current.contains(&probe) {
                *scores.entry(&key.path[..slash]).or_default() += 1;
            }
        }
    }
    let mut ranked: Vec<(&str, usize)> = scores.into_iter().collect();
    ranked.sort_by(|(a, an), (b, bn)| bn.cmp(an).then(b.len().cmp(&a.len())).then(a.cmp(b)));
    let Some(root) = ranked
        .into_iter()
        .map(|(root, _)| root)
        .find(|root| !exists_here(root))
        .map(|root| format!("{root}/"))
    else {
        return counts.clone();
    };
    let mut out: HashMap<FindingKey, usize> = HashMap::with_capacity(counts.len());
    for (key, n) in counts {
        let mut key = key.clone();
        if foreign(&key) {
            if let Some(rest) = key.path.strip_prefix(&root) {
                key.path = rest.to_string();
            }
        }
        *out.entry(key).or_default() += n;
    }
    out
}

/// Whether the saved directory `root` exists on this machine. `""` is the
/// filesystem root. A drive path read off Windows names nothing here.
fn exists_here(root: &str) -> bool {
    if root.is_empty() {
        return true;
    }
    if root.as_bytes().get(1) == Some(&b':') && !cfg!(windows) {
        return false;
    }
    Path::new(root).exists()
}

/// `/...`, or a drive path (`C:/...`) saved on Windows and read anywhere.
/// A cwd-relative key never starts with either.
fn is_absolute_path(path: &str) -> bool {
    let bytes = path.as_bytes();
    path.starts_with('/')
        || (bytes.len() > 2
            && bytes[0].is_ascii_alphabetic()
            && bytes[1] == b':'
            && bytes[2] == b'/')
}

fn collapse_whitespace(snippet: &str) -> String {
    snippet.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Path relative to `cwd` with `/` separators. Absolute and relative forms of
/// the same path share a key. A URL is kept as given.
fn relative_path(file: &str, cwd: &str) -> String {
    if file.is_empty() || file.contains("://") {
        return file.replace('\\', "/");
    }
    let file = file.replace('\\', "/");
    let cwd_norm = lexical_normalize(Path::new(&cwd.replace('\\', "/")));
    let file_path = Path::new(&file);
    let abs = if file_path.is_absolute() {
        lexical_normalize(file_path)
    } else {
        lexical_normalize(&cwd_norm.join(file_path))
    };
    if let Some(rel) = strip_root(&abs, &cwd_norm) {
        return rel;
    }
    abs.to_string_lossy().replace('\\', "/")
}

fn lexical_normalize(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for comp in path.components() {
        match comp {
            Component::CurDir => {}
            Component::ParentDir => match out.components().next_back() {
                Some(Component::Normal(_)) => {
                    out.pop();
                }
                Some(Component::ParentDir) | None => out.push(".."),
                // A `..` does not climb out of the root.
                _ => {}
            },
            other => out.push(other.as_os_str()),
        }
    }
    out
}

fn read_error(path: &str, err: &std::io::Error) -> String {
    let detail = match err.kind() {
        std::io::ErrorKind::NotFound => {
            format!("ENOENT: no such file or directory, open '{path}'")
        }
        std::io::ErrorKind::PermissionDenied => {
            format!("EACCES: permission denied, open '{path}'")
        }
        _ => err.to_string(),
    };
    format!("Error: --baseline cannot read {path}: {detail}\n")
}

fn not_array_error(path: &str) -> String {
    format!("Error: --baseline {path} is not a JSON array of findings\n")
}

fn not_regular_error(path: &str) -> String {
    format!("Error: --baseline cannot read {path}: not a regular file\n")
}

fn too_large_error(path: &str) -> String {
    format!(
        "Error: --baseline cannot read {path}: file is larger than {MAX_BASELINE_BYTES} bytes\n"
    )
}

/// Text and `--quiet` append this after the summary when `n` is not zero.
pub fn matched_line(n: usize) -> String {
    if n == 1 {
        "1 finding matched the baseline and was not reported.".to_string()
    } else {
        format!("{n} findings matched the baseline and were not reported.")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use impeccable_core::findings::finding;

    fn temp(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "impeccable-baseline-unit-{tag}-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn absolute_and_relative_paths_share_a_key() {
        let cwd = "/repo/app";
        let abs = finding(
            "side-tab",
            "/repo/app/src/card.html",
            "border-left:  4px\n",
            1.0,
        );
        let rel = finding("side-tab", "src/card.html", "border-left: 4px", 40.0);
        let dot = finding(
            "side-tab",
            "./src/../src/card.html",
            "border-left: 4px",
            2.0,
        );
        let win = finding("side-tab", "src\\card.html", "border-left: 4px", 3.0);
        assert_eq!(key(&abs, cwd), key(&rel, cwd));
        assert_eq!(key(&rel, cwd), key(&dot, cwd));
        assert_eq!(key(&rel, cwd), key(&win, cwd));
        assert_eq!(key(&rel, cwd).path, "src/card.html");
        assert_eq!(key(&rel, cwd).snippet, "border-left: 4px");
    }

    #[test]
    fn urls_and_paths_outside_cwd_stay_distinct() {
        let url = finding("side-tab", "https://example.com/a", "snip", 1.0);
        assert_eq!(key(&url, "/repo").path, "https://example.com/a");
        let outside = finding("side-tab", "/other/card.html", "snip", 1.0);
        let local = finding("side-tab", "card.html", "snip", 1.0);
        assert_ne!(key(&outside, "/repo"), key(&local, "/repo"));
        assert_eq!(key(&outside, "/repo").path, "/other/card.html");
    }

    #[test]
    fn a_baseline_from_another_checkout_is_rebased_onto_cwd() {
        let cwd = "/github/workspace";
        let saved = |file: &str, snippet: &str| finding("side-tab", file, snippet, 1.0);
        for root in ["/home/alice/app", "C:\\Users\\alice\\app"] {
            let sep = if root.starts_with('/') { "/" } else { "\\" };
            let path = |rel: &str| format!("{root}{sep}{}", rel.replace('/', sep));
            let baseline = Baseline::from_findings(
                vec![
                    saved(&path("src/card.html"), "a"),
                    saved(&path("src/card.html"), "a"),
                    saved(&path("src/gone.html"), "b"),
                    saved(&path("index.html"), "c"),
                    // A real file outside the scan root that still matches as is.
                    saved("/github/shared/x.css", "d"),
                ],
                cwd,
            );
            let (kept, matched) = baseline.filter(vec![
                finding("side-tab", "/github/workspace/src/card.html", "a", 10.0),
                finding("side-tab", "src/card.html", "a", 11.0),
                finding("side-tab", "src/card.html", "a", 12.0),
                finding("side-tab", "index.html", "c", 13.0),
                // `card.html` at the root is not `src/card.html`.
                finding("side-tab", "card.html", "a", 14.0),
                finding("side-tab", "/github/shared/x.css", "d", 15.0),
            ]);
            assert_eq!(matched, 4, "{root}");
            assert_eq!(
                kept.iter().map(|f| f.line).collect::<Vec<_>>(),
                vec![12.0, 14.0],
                "{root}"
            );
        }
    }

    /// `../shared/card.html` from this checkout is a different file from
    /// `card.html`, even with the same rule and snippet. Its directory exists
    /// here, so it is never taken for the folder another checkout ran in.
    #[test]
    fn a_directory_that_exists_here_is_never_rebased() {
        let dir = temp("exists");
        let app = dir.join("app");
        let shared = dir.join("shared");
        std::fs::create_dir_all(&app).unwrap();
        std::fs::create_dir_all(&shared).unwrap();
        let cwd = app.to_string_lossy().into_owned();
        let saved = shared.join("card.html").to_string_lossy().into_owned();
        let baseline = Baseline::from_findings(vec![finding("side-tab", &saved, "a", 1.0)], &cwd);
        let (kept, matched) = baseline.filter(vec![finding(
            "side-tab",
            &app.join("card.html").to_string_lossy(),
            "a",
            2.0,
        )]);
        assert_eq!(matched, 0);
        assert_eq!(kept.len(), 1);
        // The same file from this checkout still matches as saved.
        let (kept, matched) = baseline.filter(vec![finding("side-tab", &saved, "a", 3.0)]);
        assert_eq!((kept.len(), matched), (0, 1));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn foreign_paths_that_match_nothing_are_left_alone() {
        let baseline = Baseline::from_findings(
            vec![finding("side-tab", "/home/alice/app/card.html", "a", 1.0)],
            "/repo",
        );
        assert_eq!(
            baseline.counts.keys().next().unwrap().path,
            "/home/alice/app/card.html"
        );
        let (kept, matched) = baseline.filter(vec![finding("side-tab", "card.html", "other", 1.0)]);
        assert_eq!(matched, 0);
        assert_eq!(kept.len(), 1);
    }

    #[test]
    fn multiset_absorbs_n_and_keeps_scan_order() {
        let cwd = "/repo";
        let baseline = Baseline::from_findings(
            vec![
                finding("side-tab", "a.html", "same", 1.0),
                finding("side-tab", "a.html", "same", 2.0),
            ],
            cwd,
        );
        let (kept, matched) = baseline.filter(vec![
            finding("side-tab", "a.html", "same", 10.0),
            finding("overused-font", "a.html", "Inter", 11.0),
            finding("side-tab", "a.html", "same", 12.0),
            finding("side-tab", "a.html", "same", 13.0),
            finding("side-tab", "b.html", "same", 14.0),
        ]);
        assert_eq!(matched, 2);
        assert_eq!(
            kept.iter().map(|f| f.line).collect::<Vec<_>>(),
            vec![11.0, 13.0, 14.0]
        );
    }

    #[test]
    fn load_reads_a_json_array_and_rejects_anything_else() {
        let dir = temp("load");
        let cwd = dir.to_string_lossy().into_owned();
        let report = dir.join("base.json");
        let saved = vec![finding("side-tab", "card.html", "a  b", 1.0)];
        std::fs::write(&report, serde_json::to_vec_pretty(&saved).unwrap()).unwrap();
        let baseline = load_baseline("base.json", &cwd).unwrap();
        let (kept, matched) = baseline.filter(vec![finding(
            "side-tab",
            &dir.join("card.html").to_string_lossy(),
            "a b",
            9.0,
        )]);
        assert_eq!(matched, 1);
        assert!(kept.is_empty());

        std::fs::write(&report, b"[]").unwrap();
        let empty = load_baseline("base.json", &cwd).unwrap();
        let (kept, matched) = empty.filter(vec![finding("side-tab", "card.html", "a", 1.0)]);
        assert_eq!(matched, 0);
        assert_eq!(kept.len(), 1);

        for body in [
            b"{}" as &[u8],
            b"[1]",
            b"nope",
            b"{\"findings\":[]}",
            br#"[{"antipattern":"side-tab"}]"#,
        ] {
            std::fs::write(&report, body).unwrap();
            let err = load_baseline("base.json", &cwd).unwrap_err();
            assert_eq!(
                err,
                "Error: --baseline base.json is not a JSON array of findings\n"
            );
        }
        let err = load_baseline("missing.json", &cwd).unwrap_err();
        assert_eq!(
            err,
            "Error: --baseline cannot read missing.json: ENOENT: no such file or directory, open 'missing.json'\n"
        );

        let big = dir.join("big.json");
        let file = std::fs::File::create(&big).unwrap();
        file.set_len(MAX_BASELINE_BYTES + 1).unwrap();
        drop(file);
        let err = load_baseline("big.json", &cwd).unwrap_err();
        assert_eq!(
            err,
            format!(
                "Error: --baseline cannot read big.json: file is larger than {MAX_BASELINE_BYTES} bytes\n"
            )
        );

        let err = load_baseline(&cwd, &cwd).unwrap_err();
        assert_eq!(
            err,
            format!("Error: --baseline cannot read {cwd}: not a regular file\n")
        );
        #[cfg(unix)]
        if std::path::Path::new("/dev/zero").exists() {
            let err = load_baseline("/dev/zero", &cwd).unwrap_err();
            assert_eq!(
                err,
                "Error: --baseline cannot read /dev/zero: not a regular file\n"
            );
        }
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
