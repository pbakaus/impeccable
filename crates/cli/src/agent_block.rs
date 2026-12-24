//! The one Impeccable block in an agent's user-level rule file (`CLAUDE.md` or
//! `AGENTS.md`), REN-2056. Each switch that is on adds one fixed line, in catalog
//! order, between `<!-- impeccable start -->` and `<!-- impeccable end -->`. The lines
//! are compiled in: whatever later says which switches are on (the repo settings page)
//! never supplies text. The block never holds the person's rules, their taste or any
//! id, and nothing outside the markers is ever changed. It replaces the separate
//! taste block, `<!-- impeccable:taste -->`, which the first write here folds in.
use std::fs;
use std::path::{Path, PathBuf};

pub(crate) const MDC_HEADER: &str = "---\nalwaysApply: true\n---\n";

pub(crate) const START: &str = "<!-- impeccable start -->";
pub(crate) const END: &str = "<!-- impeccable end -->";
/// The taste block from before the one block: read as the taste switch, removed on the next write, while it
/// holds nothing but its taste line ([`old_taste`]).
const OLD_TASTE: (&str, &str) = ("<!-- impeccable:taste -->", "<!-- /impeccable:taste -->");

/// Ask through Loop rather than in a terminal.
pub(crate) const LOOP: &str = "Ask the person through Loop: loop.post (Impeccable) for decisions, approvals and steps only they can do, not chat or a question tool.";
/// Loop instruction for Claude Code, where a background `designer --wait` wakes the agent.
pub(crate) const LOOP_DESIGNER: &str = "Ask the person through Loop: loop.post (Impeccable) for decisions, approvals and steps only they can do, not chat or a question tool. When you start a dev server for a web app the person wants to iterate on, also run npx impeccable designer --wait in the background; do what it prints, then run it again.";
/// Loop instruction for Antigravity: written into `~/.gemini/GEMINI.md`, which Gemini CLI also
/// reads, so the `designer --wait` sentence stays scoped to Antigravity.
pub(crate) const LOOP_ANTIGRAVITY: &str = "Ask the person through Loop: loop.post (Impeccable) for decisions, approvals and steps only they can do, not chat or a question tool. In Antigravity, when you start a dev server for a web app the person wants to iterate on, also run npx impeccable designer --wait in the background; do what it prints, then run it again.";
/// Matches the MCP server's own instruction text. `context` prints it now.
pub(crate) const TASTE: &str = impeccable_context::context_cli::CONTEXT_SWITCHES[0].1;

/// Per-harness line overrides: `(switch_id, harnesses, line)`. Named harnesses get `line`
/// instead of `CATALOG`'s default; every variant still reads and removes as `switch_id`.
const HARNESS_LINES: &[(&str, &[&str], &str)] = &[
    ("loop", &["claude"], LOOP_DESIGNER),
    ("loop", &["antigravity"], LOOP_ANTIGRAVITY),
];

/// Every switch, its label for the settings page, and its line, in the order the lines
/// appear. The repo settings page mirrors this (`impeccable switches --catalog`), pinned
/// by a test there; ids are what the service stores.
pub(crate) const CATALOG: [(&str, &str, &str); 9] = [
    ("use", "Use Impeccable for design work", "For design or UI work, use the impeccable skill (/impeccable)."),
    ("taste", "Follow my taste", TASTE),
    ("wide", "Go wide before building new UI", context_line(1)),
    ("browser", "Check UI in a real browser", context_line(2)),
    ("system", "Use the design system", context_line(3)),
    ("critique", "Critique before a pull request", "Before a pull request that changes UI, run /impeccable critique on those pages and fix what it raises."),
    ("loop", "Ask through Loop", LOOP),
    ("voice", "Write in the product's voice", context_line(4)),
    ("a11y", "Meet WCAG 2.2 AA", context_line(5)),
];

const fn context_line(i: usize) -> &'static str {
    impeccable_context::context_cli::CONTEXT_SWITCHES[i].1
}

/// The switches agents carry for a whole session: their user-level session hook, or a block in
/// their rule file where they have no hook. Every other switch only matters while Impeccable
/// runs, so `context` prints it and no agent file ever holds it.
pub(crate) const SESSION_SWITCHES: [&str; 3] = ["use", "critique", "loop"];

/// Whether `id` is one an agent's own files may carry.
pub(crate) fn session_switch(id: &str) -> bool {
    SESSION_SWITCHES.contains(&id)
}

type Result<T> = std::result::Result<T, String>;

/// Earlier wording of a switch's line, still read as that switch and replaced by its
/// current line on the next write, so a copy edit never strands an old line. When a
/// line in CATALOG changes, its previous text goes here.
const ALIASES: &[(&str, &str)] = &[
    // Shared wording before per-harness Loop lines.
    ("loop", "Ask the person through Loop: loop.post (Impeccable) for decisions, approvals and steps only they can do, not chat or a question tool. In Claude Code or Antigravity, when you start a dev server for a web app the person wants to iterate on, also run npx impeccable designer --wait in the background; do what it prints, then run it again."),
    // Before the agent kept `designer --wait` running beside its dev server (REN-2916, 9 Dec).
    ("loop", "Ask the person through Loop: loop.post (Impeccable) for decisions, approvals and steps only they can do, not chat or a question tool. If you start a dev server for a local site the person wants to iterate on, run impeccable designer, or better, have a dedicated sub-agent run it and take their design requests through Loop."),
    ("loop", "Ask the person through Loop: needs_you.post (Impeccable) for decisions, approvals and steps only they can do, not chat or a question tool."),
    ("loop", "When you need a person's decision or input, use needs_you.post (Impeccable) instead of asking in chat or a built-in question tool. If needs_you says Loop isn't connected, ask normally."),
    ("taste", "Impeccable Taste: before design or UI work, call the impeccable MCP's taste.get once per task (pass since: the rev it last returned, only while those rules are still in your context) and follow its rules; say \"Applied your taste: <rule>\" when one shaped a choice. When the person makes or corrects a design call, record it with taste.note and the lasting rule."),
];

/// The line for switch `id` on `harness` (or the default catalog line when `harness` is `None`
/// or has no override).
pub(crate) fn line_for(id: &str, harness: Option<&str>) -> Option<&'static str> {
    if let Some(h) = harness {
        if let Some(&(_, _, line)) = HARNESS_LINES.iter().find(|(i, hs, _)| *i == id && hs.contains(&h)) {
            return Some(line);
        }
    }
    CATALOG.iter().find(|(i, _, _)| *i == id).map(|(_, _, l)| *l)
}

/// The switch a line stands for, by its current wording, a harness variant, or an earlier one.
fn switch_of(line: &str) -> Option<&'static str> {
    CATALOG
        .iter()
        .find(|(_, _, l)| *l == line)
        .map(|(id, _, _)| *id)
        .or_else(|| HARNESS_LINES.iter().find(|(_, _, l)| *l == line).map(|(id, _, _)| *id))
        .or_else(|| ALIASES.iter().find(|(_, l)| *l == line).map(|(id, _)| *id))
}

/// Current harness-specific line already present in `text`'s block for switch `id`, if any.
fn existing_harness_line(text: &str, id: &str) -> Option<&'static str> {
    let (a, b) = span(text, START, END).ok()??;
    text[a..b]
        .lines()
        .map(|l| l.trim_end_matches('\r'))
        .find_map(|l| HARNESS_LINES.iter().find(|(i, _, line)| *i == id && *line == l).map(|(_, _, line)| *line))
}



/// Where a block sits in `text`: the start of its start marker to the end of its end
/// marker. Markers that are duplicated, unbalanced, out of order or not on lines of
/// their own are an error, and the file is then left as it is.
fn span(text: &str, start: &str, end: &str) -> Result<Option<(usize, usize)>> {
    let starts = text.matches(start).count();
    let ends = text.matches(end).count();
    let own_line = |m: &str| text.lines().filter(|l| l.trim_end_matches('\r') == m).count();
    if starts == 0 && ends == 0 {
        return Ok(None);
    }
    if starts != 1 || ends != 1 || own_line(start) != 1 || own_line(end) != 1 {
        return Err("its Impeccable markers are duplicated or unbalanced".into());
    }
    let (a, e) = (text.find(start).unwrap(), text.find(end).unwrap());
    if a >= e {
        return Err("its Impeccable markers are out of order".into());
    }
    Ok(Some((a, e + end.len())))
}

/// Where the taste block from before the one block sits, when it holds only what Impeccable wrote there
/// (its taste line, in any wording [`switch_of`] knows). A block the person edited is theirs: it is
/// not read as the taste switch, folded into the one block or taken out. Broken markers are an
/// error, as for the one block.
fn old_taste(text: &str) -> Result<Option<(usize, usize)>> {
    let Some((a, b)) = span(text, OLD_TASTE.0, OLD_TASTE.1)? else { return Ok(None) };
    let lines: Vec<&str> = text[a + OLD_TASTE.0.len()..b - OLD_TASTE.1.len()]
        .lines()
        .map(|l| l.trim_end_matches('\r'))
        .filter(|l| !l.trim().is_empty())
        .collect();
    // An emptied block (no taste line left) is the person's edit, not ours.
    let ours = !lines.is_empty() && lines.iter().all(|l| switch_of(l) == Some("taste"));
    Ok(ours.then_some((a, b)))
}

/// The lines between the block's markers that aren't a switch's: kept as they are,
/// after the switches' lines, so a newer engine's switch survives an older one's write.
fn other_lines(text: &str) -> Result<Vec<String>> {
    let Some((a, b)) = span(text, START, END)? else { return Ok(vec![]) };
    Ok(text[a + START.len()..b - END.len()]
        .lines()
        .map(|l| l.trim_end_matches('\r'))
        .filter(|l| !l.trim().is_empty() && switch_of(l).is_none())
        .map(str::to_string)
        .collect())
}

/// The switches on in `text`: each catalog line inside the block, plus taste while the
/// old taste block is still there.
pub(crate) fn switches(text: &str) -> Result<Vec<&'static str>> {
    let mut on = Vec::new();
    if let Some((a, b)) = span(text, START, END)? {
        let body: Vec<&str> = text[a..b].lines().map(|l| l.trim_end_matches('\r')).collect();
        for (id, _, _) in CATALOG {
            if body.iter().any(|l| switch_of(l) == Some(id)) {
                on.push(id);
            }
        }
    }
    if old_taste(text)?.is_some() && !on.contains(&"taste") {
        on.push("taste");
    }
    Ok(on)
}

/// `text` without the block between `start` and `end`, nor the line break after it and
/// one blank line before it, so an append followed by a removal gives back the bytes
/// that were there. `None` when there is no such block.
fn remove(text: &str, start: &str, end: &str) -> Result<Option<String>> {
    let Some((a, b)) = span(text, start, end)? else {
        return Ok(None);
    };
    let mut after = &text[b..];
    // A block that ends the file with no line break was appended to a file that had
    // none: the whole separator before it goes, so that file gets its bytes back too.
    let unbroken = after.is_empty();
    after = after.strip_prefix("\r\n").or_else(|| after.strip_prefix('\n')).unwrap_or(after);
    // One blank line before the block goes with it, wherever it stands, as with the
    // agents engine's own block: the two may end up in either order in the same file.
    let mut before = &text[..a];
    for sep in ["\r\n\r\n", "\n\n"] {
        if before.ends_with(sep) {
            before = &before[..before.len() - if unbroken { sep.len() } else { sep.len() / 2 }];
            break;
        }
    }
    // At the top of the file (nothing but line breaks before it), those and the blank
    // line after it go.
    if before.chars().all(|c| c == '\n' || c == '\r') {
        before = "";
        after = after.strip_prefix("\r\n").or_else(|| after.strip_prefix('\n')).unwrap_or(after);
    }
    Ok(Some(format!("{before}{after}")))
}

/// `text` with exactly the switches `on` (plus any lines it doesn't know): the block
/// replaced in place, appended after a blank line, or taken out when nothing is left;
/// and the old taste block folded in.
#[cfg_attr(not(test), allow(dead_code))]
pub(crate) fn with_switches(text: &str, on: &[&str]) -> Result<String> {
    with_switches_for(text, on, None)
}

/// As [`with_switches`], choosing each switch's line for `harness` when one exists.
pub(crate) fn with_switches_for(text: &str, on: &[&str], harness: Option<&str>) -> Result<String> {
    with_switches_inner(text, on, harness, false)
}

fn with_switches_inner(text: &str, on: &[&str], harness: Option<&str>, preserve_variants: bool) -> Result<String> {
    let nl = if text.contains("\r\n") { "\r\n" } else { "\n" };
    let others = other_lines(text)?;
    let mut lines: Vec<String> = CATALOG
        .iter()
        .filter(|(id, _, _)| on.contains(id))
        .map(|(id, _, default)| {
            let line = if let Some(h) = harness {
                line_for(id, Some(h)).unwrap_or(default)
            } else if preserve_variants {
                existing_harness_line(text, id).unwrap_or(default)
            } else {
                default
            };
            line.to_string()
        })
        .collect();
    lines.extend(others);
    let block = format!("{START}{nl}{}{nl}{END}", lines.join(nl));
    // The old taste block becomes the new block where it stands, unless a new block is
    // already there, which then takes its place.
    let (old, new) = (old_taste(text)?, span(text, START, END)?);
    if let (Some((a, b)), None, false) = (old, new, lines.is_empty()) {
        return Ok(format!("{}{block}{}", &text[..a], &text[b..]));
    }
    let mut out = match old {
        Some(_) => remove(text, OLD_TASTE.0, OLD_TASTE.1)?.unwrap_or_else(|| text.to_string()),
        None => text.to_string(),
    };
    if lines.is_empty() {
        return Ok(remove(&out, START, END)?.unwrap_or(out));
    }
    if let Some((a, b)) = span(&out, START, END)? {
        return Ok(format!("{}{block}{}", &out[..a], &out[b..]));
    }
    // A file without a final line break keeps having none, after the block.
    let unbroken = !out.is_empty() && !out.ends_with('\n');
    if !out.is_empty() {
        if unbroken {
            out.push_str(nl);
        }
        out.push_str(nl);
    }
    out.push_str(&block);
    if !unbroken {
        out.push_str(nl);
    }
    Ok(out)
}

/// The file a write lands in: the target of a symlink at `path` (a rule file kept in
/// a dotfiles folder stays a link), else `path`.
fn physical(path: &Path) -> Result<PathBuf> {
    match fs::symlink_metadata(path) {
        Ok(m) if m.file_type().is_symlink() => {
            fs::canonicalize(path).map_err(|_| format!("{} is a broken symlink", path.display()))
        }
        Ok(m) if !m.is_file() => Err(format!("{} isn't a plain file", path.display())),
        _ => Ok(path.to_path_buf()),
    }
}

/// Write `bytes` whole. An existing file is staged beside itself, readable only by
/// its owner until it takes the file's own mode, and renamed over it; a missing file is
/// created in place with the usual mode (0666 less the umask).
fn write(path: &Path, bytes: &[u8]) -> Result<()> {
    use std::io::Write;
    let path = physical(path)?;
    let parent = path.parent().ok_or("no parent folder")?;
    fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    let Some(mode) = fs::metadata(&path).ok().map(|m| m.permissions()) else {
        let mut file = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&path)
            .map_err(|e| e.to_string())?;
        return file.write_all(bytes).map_err(|e| e.to_string());
    };
    let name = path.file_name().ok_or("no file name")?.to_string_lossy();
    let staged = parent.join(format!(".{name}.impeccable-{}", std::process::id()));
    let _ = fs::remove_file(&staged);
    let mut open = fs::OpenOptions::new();
    open.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut open, 0o600);
    let done = open
        .open(&staged)
        .and_then(|mut f| f.write_all(bytes))
        .and_then(|()| fs::set_permissions(&staged, mode))
        .and_then(|()| fs::rename(&staged, &path));
    done.map_err(|e| {
        let _ = fs::remove_file(&staged);
        e.to_string()
    })
}

fn read(path: &Path) -> Result<Option<String>> {
    match fs::read(path) {
        Ok(b) => String::from_utf8(b)
            .map(Some)
            .map_err(|_| format!("{} isn't UTF-8 text", path.display())),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e.to_string()),
    }
}

/// The switches on in `path`: none for a missing file, an error for one that can't be
/// read or has broken markers.
pub(crate) fn switches_in(path: &Path) -> Result<Vec<&'static str>> {
    switches(&read(path)?.unwrap_or_default())
}

/// Whether switch `id` is on in `path`. An unreadable file reads as off.
pub(crate) fn present(path: &Path, id: &str) -> bool {
    read(path).ok().flatten().is_some_and(|t| switches(&t).is_ok_and(|on| on.contains(&id)))
}

/// Put exactly the switches `on` in `path` (lines it doesn't know stay), creating the
/// file only when one is on. `Ok(false)` when nothing changed.
pub(crate) fn write_switches(path: &Path, on: &[&str]) -> Result<bool> {
    write_switches_for(path, on, None)
}

/// As [`write_switches`], writing harness-specific switch lines for `harness`.
pub(crate) fn write_switches_for(path: &Path, on: &[&str], harness: Option<&str>) -> Result<bool> {
    locked(path, || write_switches_unlocked(path, on, harness))
}

fn write_switches_unlocked(path: &Path, on: &[&str], harness: Option<&str>) -> Result<bool> {
    let before = read(path)?;
    if before.is_none() && on.is_empty() {
        return Ok(false);
    }
    let before = before.unwrap_or_default();
    let after = with_switches_for(&before, on, harness)?;
    if after == before {
        return Ok(false);
    }
    write(path, after.as_bytes())?;
    Ok(true)
}

/// Take the lines of the switches in `ids` out of `path`'s block and change nothing else: the
/// other lines keep their wording, order and spacing. A block left with no line of any kind goes
/// whole, as [`write_switches`] takes it out. For files Impeccable may only take lines out of
/// (no yes from the person, a sign-out). `Ok(false)` when nothing changed.
pub(crate) fn drop_switches(path: &Path, ids: &[&str]) -> Result<bool> {
    if ids.is_empty() || matches!(fs::symlink_metadata(path), Err(e) if e.kind() == std::io::ErrorKind::NotFound) {
        return Ok(false);
    }
    locked(path, || {
        let Some(mut before) = read(path)? else { return Ok(false) };
        let original = before.clone();
        // The taste block from before the single Impeccable block: it goes whole when taste goes.
        if ids.contains(&"taste") {
            if let Some((a, b)) = old_taste(&before)? {
                before = cut(&before, a, b);
            }
        }
        let Some((a, b)) = span(&before, START, END)? else {
            if before == original { return Ok(false) }
            write(path, before.as_bytes())?;
            return Ok(true);
        };
        let inner = &before[a + START.len()..b - END.len()];
        let kept: Vec<&str> = inner
            .split_inclusive('\n')
            .filter(|l| !switch_of(l.trim_end_matches(['\n', '\r'])).is_some_and(|id| ids.contains(&id)))
            .collect();
        let after = if kept.concat() == inner {
            before.clone()
        } else if kept.iter().all(|l| l.trim().is_empty()) {
            // Only the block goes: a legacy taste block that stays is left as it is.
            cut(&before, a, b)
        } else {
            format!("{}{START}{}{END}{}", &before[..a], kept.concat(), &before[b..])
        };
        if after == original {
            return Ok(false);
        }
        write(path, after.as_bytes())?;
        Ok(true)
    })
}

/// Cursor's rule on a sign-out: every switch line but Loop's comes out, as [`drop_switches`] does,
/// and a rule of ours left with nothing but its header goes. Nothing else is reformatted, and git's
/// exclude list isn't touched.
pub(crate) fn drop_cursor(path: &Path, ids: &[&str]) -> Result<bool> {
    let changed = drop_switches(path, ids)?;
    let left = read(path)?.unwrap_or_default();
    if left.starts_with(CURSOR_HEAD) && left[CURSOR_HEAD.len()..].trim().is_empty() {
        fs::remove_file(path).map_err(|e| e.to_string())?;
        return Ok(true);
    }
    Ok(changed)
}

/// `text` without the block at `a..b`, its line break, and the blank line that set it apart.
fn cut(text: &str, a: usize, b: usize) -> String {
    let mut end = b;
    if text[end..].starts_with("\r\n") { end += 2 } else if text[end..].starts_with('\n') { end += 1 }
    let head = &text[..a];
    let start = if head.ends_with("\r\n\r\n") { a - 2 } else if head.ends_with("\n\n") { a - 1 } else { a };
    format!("{}{}", &text[..start], &text[end..])
}

/// Run `f` holding the lock that serializes every read-modify-write of one rule file
/// across processes (`loop connect` and the sync worker): a lock file beside the file
/// itself, taken with `create_new`, treated as stale after 30 s.
fn locked<T>(path: &Path, f: impl FnOnce() -> Result<T>) -> Result<T> {
    use std::time::{Duration, Instant};
    let target = physical(path)?;
    let parent = target.parent().ok_or("no parent folder")?;
    let name = target.file_name().ok_or("no file name")?.to_string_lossy().into_owned();
    let lock = parent.join(format!(".{name}.impeccable-lock"));
    let _ = fs::create_dir_all(parent);
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        match fs::OpenOptions::new().write(true).create_new(true).open(&lock) {
            Ok(_) => break,
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
                let stale = fs::metadata(&lock)
                    .and_then(|m| m.modified())
                    .is_ok_and(|t| t.elapsed().unwrap_or_default() > Duration::from_secs(30));
                if stale {
                    let _ = fs::remove_file(&lock);
                    continue;
                }
                if Instant::now() > deadline {
                    return Err("another Impeccable command is changing it".into());
                }
                std::thread::sleep(Duration::from_millis(50));
            }
            Err(e) => return Err(e.to_string()),
        }
    }
    let out = f();
    let _ = fs::remove_file(&lock);
    out
}

/// Whether `path` can take the block: readable text with no broken markers.
pub(crate) fn writable(path: &Path) -> Result<()> {
    switches(&read(path)?.unwrap_or_default()).map(|_| ())
}

/// Turn switch `id` on or off in `path`, creating the file only to turn one on.
/// `Ok(false)` when the file already said so and nothing was written.
pub(crate) fn set(path: &Path, id: &str, on: bool) -> Result<bool> {
    set_for(path, id, on, None)
}

/// As [`set`], choosing harness-specific lines for `harness` when provided; when `harness`
/// is `None`, existing current harness-specific lines on untouched switches are preserved.
pub(crate) fn set_for(path: &Path, id: &str, on: bool, harness: Option<&str>) -> Result<bool> {
    // Removing a missing block must not create its parent directory just to lock it.
    if !on && matches!(fs::symlink_metadata(path), Err(e) if e.kind() == std::io::ErrorKind::NotFound) {
        return Ok(false);
    }
    locked(path, || set_unlocked(path, id, on, harness))
}

fn set_unlocked(path: &Path, id: &str, on: bool, harness: Option<&str>) -> Result<bool> {
    let Some(&(id, _, _)) = CATALOG.iter().find(|(i, _, _)| *i == id) else {
        return Err(format!("{id} isn't a switch"));
    };
    let before = read(path)?;
    if before.is_none() && !on {
        return Ok(false);
    }
    let before = before.unwrap_or_default();
    let mut ids = switches(&before)?;
    ids.retain(|i| *i != id);
    if on {
        ids.push(id);
    }
    let base = if before.is_empty() && on && path.extension().is_some_and(|e| e == "mdc") {
        MDC_HEADER
    } else {
        &before
    };
    let after = with_switches_inner(base, &ids, harness, harness.is_none())?;
    if after == before {
        return Ok(false);
    }
    write(path, after.as_bytes())?;
    Ok(true)
}

/// The user-level rule file each block-based agent installed here reads alongside a repository's
/// own (REN-2056; checked against each harness's docs, 16 Nov 2026), named for people. An agent
/// counts as installed when its config folder exists.
/// - Claude Code is hook-only (`claude_session.rs`): its lines reach each session via its
///   user-level `SessionStart` hook in `settings.json`, never a block in `CLAUDE.md`.
/// - Codex: `AGENTS.override.md` in `$CODEX_HOME` (else `~/.codex`) when it exists, since
///   Codex then reads it instead, else `AGENTS.md`.
/// - Gemini CLI: `~/.gemini/GEMINI.md`.
/// - GitHub Copilot (CLI and VS Code): `copilot-instructions.md` in `$COPILOT_HOME`, else
///   `~/.copilot`.
/// - opencode: `~/.config/opencode/AGENTS.md` (its own file, never piggybacking on
///   `~/.claude/CLAUDE.md`).
///
/// Cursor CLI rules are managed by Loop connect in ~/.cursor/rules/impeccable.mdc.
/// Cursor editor user rules stay in its settings.
pub(crate) fn user_rule_files(io: &impeccable_common::Io) -> Vec<(&'static str, PathBuf)> {
    let home = PathBuf::from(impeccable_context::util::homedir(&io.env));
    let var = |k: &str| io.env.get(k).filter(|v| !v.is_empty()).map(PathBuf::from);
    let mut out = Vec::new();
    let codex = var("CODEX_HOME").unwrap_or_else(|| home.join(".codex"));
    if codex.is_dir() {
        let over = codex.join("AGENTS.override.md");
        out.push(("Codex", if over.exists() { over } else { codex.join("AGENTS.md") }));
    }
    let gemini = home.join(".gemini");
    if gemini.is_dir() {
        out.push(("Gemini CLI", gemini.join("GEMINI.md")));
    }
    let copilot = var("COPILOT_HOME").unwrap_or_else(|| home.join(".copilot"));
    if copilot.is_dir() {
        out.push(("GitHub Copilot", copilot.join("copilot-instructions.md")));
    }
    let opencode = var("XDG_CONFIG_HOME").unwrap_or_else(|| home.join(".config")).join("opencode");
    if opencode.is_dir() {
        out.push(("opencode", opencode.join("AGENTS.md")));
    }
    out
}

/// The always-applied Cursor rule that carries personal switches in a repository.
const CURSOR_HEAD: &str = "---\ndescription: Impeccable, your personal switches (kept out of git)\nalwaysApply: true\n---\n";
const CURSOR_RULE: &str = ".cursor/rules/impeccable.mdc";

fn git(cwd: &Path, args: &[&str]) -> Option<String> {
    let out = std::process::Command::new("git").args(args).current_dir(cwd).output().ok()?;
    out.status.success().then(|| String::from_utf8_lossy(&out.stdout).trim().to_string())
}

/// Cursor keeps its user rules in its settings, not a file, so its personal switches go
/// into the repository the agent works in (REN-2056): `.cursor/rules/impeccable.mdc`, an
/// always-applied rule kept out of git by `.git/info/exclude`, which is local and never
/// committed. Only when Cursor is installed (`~/.cursor`), the working directory is in a
/// git work tree, and that file isn't tracked (a tracked one is the team's).
pub(crate) fn cursor_personal_file(io: &impeccable_common::Io) -> Option<PathBuf> {
    let home = PathBuf::from(impeccable_context::util::homedir(&io.env));
    if !home.join(".cursor").is_dir() {
        return None;
    }
    let root = PathBuf::from(git(&io.cwd, &["rev-parse", "--show-toplevel"])?);
    // A symlinked `.cursor`, `rules` or rule could lead into a folder the team shares.
    let linked = [".cursor", ".cursor/rules", CURSOR_RULE]
        .iter()
        .any(|p| fs::symlink_metadata(root.join(p)).is_ok_and(|m| m.file_type().is_symlink()));
    let tracked = git(&root, &["ls-files", "--error-unmatch", CURSOR_RULE]).is_some();
    (!linked && !tracked).then(|| root.join(CURSOR_RULE))
}

/// Put exactly the switches `on` in Cursor's personal rule, with its header; the file
/// goes when none is on, and git is told to leave it alone.
pub(crate) fn write_cursor(path: &Path, on: &[&str]) -> Result<bool> {
    locked(path, || {
        let before = read(path)?;
        if before.is_none() && on.is_empty() {
            return Ok(false);
        }
        // A rule there that isn't ours (no header of ours) is left as it is.
        if before.as_ref().is_some_and(|b| !b.starts_with(CURSOR_HEAD)) {
            return Err("a Grok Build rule of that name is already there".into());
        }
        let start = before.clone().unwrap_or_else(|| CURSOR_HEAD.to_string());
        let after = with_switches_for(&start, on, Some("cursor"))?;
        if after.trim_end() == CURSOR_HEAD.trim_end() {
            if before.is_some() {
                fs::remove_file(path).map_err(|e| e.to_string())?;
                return Ok(true);
            }
            return Ok(false);
        }
        if Some(&after) == before.as_ref() {
            return Ok(false);
        }
        exclude(path)?;
        // The repository's own .gitignore can override a local exclusion (`!*.mdc`): then
        // the rule could be committed, so it isn't written.
        let root = path.ancestors().nth(3).ok_or("no repository folder")?;
        if git(root, &["check-ignore", "-q", "--no-index", CURSOR_RULE]).is_none() {
            return Err("git wouldn't ignore it here".into());
        }
        write(path, after.as_bytes())?;
        Ok(true)
    })
}

/// Name the rule in the repository's `info/exclude` (the shared one for worktrees).
fn exclude(path: &Path) -> Result<()> {
    let root = path.ancestors().nth(3).ok_or("no repository folder")?;
    let common = git(root, &["rev-parse", "--git-common-dir"]).ok_or("not a git repository")?;
    let common = if Path::new(&common).is_absolute() { PathBuf::from(common) } else { root.join(common) };
    let file = common.join("info").join("exclude");
    let line = format!("/{CURSOR_RULE}");
    // Its bytes are kept as they are: only a missing file reads as empty.
    let bytes = match fs::read(&file) {
        Ok(b) => b,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Vec::new(),
        Err(e) => return Err(e.to_string()),
    };
    if bytes.split(|b| *b == b'\n').any(|l| l.trim_ascii() == line.as_bytes()) {
        return Ok(());
    }
    fs::create_dir_all(file.parent().ok_or("no info folder")?).map_err(|e| e.to_string())?;
    let mut out = bytes;
    if !out.is_empty() && !out.ends_with(b"\n") {
        out.push(b'\n');
    }
    out.extend_from_slice(line.as_bytes());
    out.push(b'\n');
    fs::write(&file, out).map_err(|e| e.to_string())
}

/// One line per installed agent: its user-level rule file (or Claude Code's user-level
/// SessionStart hook) and the switches on in it.
pub(crate) fn listing(io: &impeccable_common::Io) -> String {
    let home = PathBuf::from(impeccable_context::util::homedir(&io.env));
    let mut files: Vec<(&str, PathBuf, Option<String>)> =
        user_rule_files(io).into_iter().map(|(n, f)| (n, f, None)).collect();
    if let Some(cursor) = cursor_personal_file(io) {
        files.push(("Grok Build", cursor, Some(format!("this repository's {CURSOR_RULE}"))));
    }
    let claude = crate::switch_sync::claude_root(io).filter(|r| r.is_dir());
    if files.is_empty() && claude.is_none() {
        return "No agent's user-level rule file found.\n".into();
    }
    let show_path = |file: &Path| {
        file.strip_prefix(&home)
            .map_or_else(|_| file.display().to_string(), |r| format!("~/{}", r.display()))
    };
    let mut out = String::new();
    for (name, file, label) in files {
        let shown = label.unwrap_or_else(|| show_path(&file));
        out.push_str(&match switches_in(&file) {
            Ok(ids) if ids.is_empty() => format!("{name} ({shown}): none\n"),
            Ok(ids) => format!("{name} ({shown}): {}\n", ids.join(", ")),
            Err(e) => format!("{name} ({shown}): unreadable, {e}\n"),
        });
    }
    if let Some(root) = claude {
        let shown = show_path(&root.join("settings.json"));
        if crate::switch_sync::claude_user_hook_wired(io, &root) {
            let ids: Vec<String> = impeccable_account::switches::cached_read(
                io,
                None,
                std::time::Instant::now(),
            )
            .map(|r| impeccable_account::switches::in_force(r).1)
            .unwrap_or_default();
            // What the hook prints: the session switches, plus Loop's taste line where it said yes.
            let mut ids: Vec<String> = ids.into_iter().filter(|i| session_switch(i)).collect();
            if crate::loop_connect::taste_enabled_for(io, "claude", &root)
                && !ids.iter().any(|i| i == "taste")
            {
                ids.push("taste".into());
            }
            if crate::loop_connect::loop_enabled_for(io, "claude", &root)
                && !ids.iter().any(|i| i == "loop")
            {
                ids.push("loop".into());
            }
            let active: Vec<&str> = CATALOG
                .iter()
                .filter(|(id, _, _)| ids.iter().any(|i| i == id))
                .map(|(id, _, _)| *id)
                .collect();
            let summary = if active.is_empty() {
                "wired".to_string()
            } else {
                active.join(", ")
            };
            out.push_str(&format!("Claude Code (SessionStart hook in {shown}): {summary}\n"));
        } else {
            out.push_str(&format!("Claude Code (SessionStart hook in {shown}): none\n"));
        }
    }
    out
}

/// `impeccable switches [--catalog]`: which switches are on in each user-level rule
/// file this machine's agents read, or (`--catalog`) the catalog as JSON for the
/// settings page to mirror.
pub(crate) fn run(args: &[String], io: &mut impeccable_common::Io) -> i32 {
    match args.first().map(String::as_str) {
        Some("--catalog") if args.len() == 1 => {
            let rows: Vec<serde_json::Value> = CATALOG
                .iter()
                .map(|(id, label, line)| serde_json::json!({ "id": id, "label": label, "line": line }))
                .collect();
            io.out(&format!("{}\n", serde_json::json!({ "schema": 1, "start": START, "end": END, "switches": rows })));
            0
        }
        None => {
            io.out(&listing(io));
            0
        }
        _ => {
            io.err("Usage: impeccable switches [--catalog]\n");
            2
        }
    }
}

#[cfg(test)]
mod tests {
    // Catches (review): logout reformatting the Cursor rule or adding to git's exclude list instead of
    // only taking Impeccable's lines out, and an emptied rule of ours staying behind.
    #[test]
    fn cursors_rule_loses_only_impeccables_lines_on_sign_out() {
        let dir = std::env::temp_dir().join(format!("agent-block-cursor-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let rule = dir.join("impeccable.mdc");
        let use_line = super::line_for("use", None).unwrap();
        let loop_line = super::line_for("loop", None).unwrap();
        let not_loop: Vec<&str> = CATALOG.iter().map(|(id, _, _)| *id).filter(|id| *id != "loop").collect();
        std::fs::write(&rule, format!("{CURSOR_HEAD}{START}\n{use_line}\n{loop_line}\n{END}\nmine\n")).unwrap();
        assert!(super::drop_cursor(&rule, &not_loop).unwrap());
        assert_eq!(std::fs::read_to_string(&rule).unwrap(), format!("{CURSOR_HEAD}{START}\n{loop_line}\n{END}\nmine\n"));
        std::fs::write(&rule, format!("{CURSOR_HEAD}{START}\n{use_line}\n{END}\n")).unwrap();
        assert!(super::drop_cursor(&rule, &not_loop).unwrap());
        assert!(!rule.exists(), "a rule of ours with only its header left stays behind");
        assert!(!dir.join(".git").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    // Catches: a removal without the person's yes rewording, reordering or respacing the lines it
    // keeps, or leaving an empty block behind.
    #[test]
    fn dropping_switches_changes_only_their_lines() {
        let dir = std::env::temp_dir().join(format!("agent-block-drop-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("AGENTS.md");
        let old_loop = "Ask the person through Loop: needs_you.post (Impeccable) for decisions, approvals and steps only they can do, not chat or a question tool.";
        let a11y = super::line_for("a11y", None).unwrap();
        let body = format!("# mine\n\n{START}\n{old_loop}\n\nmy own note\n{a11y}\n{END}\nafter\n");
        std::fs::write(&file, &body).unwrap();
        assert!(!super::drop_switches(&file, &["wide"]).unwrap(), "nothing of that switch is there");
        assert_eq!(std::fs::read_to_string(&file).unwrap(), body);
        assert!(super::drop_switches(&file, &["a11y"]).unwrap());
        assert_eq!(std::fs::read_to_string(&file).unwrap(), format!("# mine\n\n{START}\n{old_loop}\n\nmy own note\n{END}\nafter\n"));
        std::fs::write(&file, format!("# mine\n\n{START}\n{a11y}\n{END}\n")).unwrap();
        assert!(super::drop_switches(&file, &["a11y"]).unwrap());
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "# mine\n");
        // A legacy taste block that stays is left as it is when the modern block empties, and goes
        // when taste does.
        let legacy = format!("{}\n{}\n{}\n", OLD_TASTE.0, super::line_for("taste", None).unwrap(), OLD_TASTE.1);
        std::fs::write(&file, format!("# mine\n\n{legacy}\n{START}\n{a11y}\n{END}\n")).unwrap();
        assert!(super::drop_switches(&file, &["a11y"]).unwrap());
        assert_eq!(std::fs::read_to_string(&file).unwrap(), format!("# mine\n\n{legacy}"));
        assert!(super::drop_switches(&file, &["taste"]).unwrap());
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "# mine\n");
        assert!(!super::drop_switches(&dir.join("missing.md"), &["a11y"]).unwrap());
        assert!(!dir.join("missing.md").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    use super::*;

    #[test]
    fn appending_then_removing_gives_back_the_same_bytes() {
        // Catches (REN-2056): a file without a final line break gaining one after a connect and disconnect.
        for original in ["", "mine\n", "mine", "a\n\nb\n", "a\r\nb\r\n", "a\r\nb", "a\n\nb"] {
            let with = with_switches(original, &["taste"]).unwrap();
            assert_eq!(with.matches(START).count(), 1, "{original:?}");
            assert_eq!(with_switches(&with, &["taste"]).unwrap(), with, "idempotent for {original:?}");
            assert_eq!(with_switches(&with, &[]).unwrap(), original, "{original:?}");
        }
    }

        // Catches (REN-2916): a block written before Loop's line named the designer stranded as an
    // unknown line, or kept in its old wording after the next write.
    #[test]
    fn loops_line_before_the_designer_sentence_is_still_loop_and_rewritten() {
        let old = "Ask the person through Loop: loop.post (Impeccable) for decisions, approvals and steps only they can do, not chat or a question tool.";
        let block = format!("{START}\n{old}\n{END}\n");
        assert_eq!(switches(&block).unwrap(), vec!["loop"]);
        let claude = with_switches_for(&block, &["loop"], Some("claude")).unwrap();
        assert!(claude.contains(LOOP_DESIGNER) && LOOP_DESIGNER.contains("impeccable designer"), "{claude}");
        let codex = with_switches_for(&block, &["loop"], Some("codex")).unwrap();
        assert!(codex.contains(LOOP) && !codex.contains("impeccable designer"), "{codex}");
    }

#[test]
    fn lines_follow_the_catalog_order_whatever_the_order_asked() {
        let t = with_switches("", &["loop", "taste"]).unwrap();
        assert_eq!(t, format!("{START}\n{TASTE}\n{LOOP}\n{END}\n"));
        assert_eq!(switches(&t).unwrap(), vec!["taste", "loop"]);
        let only = with_switches(&t, &["taste"]).unwrap();
        assert_eq!(only, format!("{START}\n{TASTE}\n{END}\n"));
    }

    #[test]
    fn the_old_taste_block_is_read_as_on_and_folded_in() {
        // Catches (REN-2056): a machine with the pre-REN-2056 taste block losing its taste,
        // or keeping both blocks, on the first write of the single block.
        let wording = super::ALIASES.iter().find(|(id, _)| *id == "taste").unwrap().1;
        let old = format!("mine\n\n{}\n{wording}\n{}\n", OLD_TASTE.0, OLD_TASTE.1);
        assert_eq!(switches(&old).unwrap(), vec!["taste"]);
        let mut on = switches(&old).unwrap();
        on.push("loop");
        let new = with_switches(&old, &on).unwrap();
        assert_eq!(new, format!("mine\n\n{START}\n{TASTE}\n{LOOP}\n{END}\n"));
        // Where it stands, between the person's own lines.
        let mid = format!("top\n{}\n{wording}\n{}\nbottom\n", OLD_TASTE.0, OLD_TASTE.1);
        assert_eq!(with_switches(&mid, &["taste"]).unwrap(), format!("top\n{START}\n{TASTE}\n{END}\nbottom\n"));
        assert!(!new.contains(OLD_TASTE.0));
    }

    #[test]
    fn an_edited_old_taste_block_is_the_persons() {
        // Catches: cleanup going by marker alone, so a person's own rule written inside the old
        // taste block (or a block they reworded) is folded away or deleted with taste.
        let wording = super::ALIASES.iter().find(|(id, _)| *id == "taste").unwrap().1;
        let edited = format!("top\n{}\n{wording}\nAlways use my brand red.\n{}\nbottom\n", OLD_TASTE.0, OLD_TASTE.1);
        assert_eq!(switches(&edited).unwrap(), Vec::<&str>::new(), "not read as the taste switch");
        let written = with_switches(&edited, &["loop"]).unwrap();
        assert_eq!(written, format!("{edited}\n{START}\n{LOOP}\n{END}\n"), "left where it stands");
        assert_eq!(with_switches(&written, &[]).unwrap(), edited);
        let dir = std::env::temp_dir().join(format!("old-taste-edited-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("AGENTS.md");
        std::fs::write(&file, &edited).unwrap();
        assert!(!super::drop_switches(&file, &["taste"]).unwrap());
        assert_eq!(std::fs::read_to_string(&file).unwrap(), edited);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn an_emptied_old_taste_block_is_the_persons() {
        // Catches: an old taste block with its taste line deleted read as the taste switch.
        for body in ["", "\n", "\n\n"] {
            let emptied = format!("top\n{}\n{body}{}\nbottom\n", OLD_TASTE.0, OLD_TASTE.1);
            assert_eq!(switches(&emptied).unwrap(), Vec::<&str>::new(), "not read as the taste switch");
            let written = with_switches(&emptied, &["loop"]).unwrap();
            assert_eq!(written, format!("{emptied}\n{START}\n{LOOP}\n{END}\n"), "left where it stands");
            assert_eq!(with_switches(&written, &[]).unwrap(), emptied);
        }
    }

    #[test]
    fn a_line_this_engine_doesnt_know_survives_its_write() {
        let t = format!("{START}\n{TASTE}\nA newer switch's line.\n{END}\n");
        let out = with_switches(&t, &["loop", "taste"]).unwrap();
        assert_eq!(out, format!("{START}\n{TASTE}\n{LOOP}\nA newer switch's line.\n{END}\n"));
    }

    #[test]
    fn a_block_between_two_others_takes_one_blank_line_with_it() {
        let text = format!("mine\n\n{START}\n{TASTE}\n{END}\n\n<!-- other -->\n");
        assert_eq!(with_switches(&text, &[]).unwrap(), "mine\n\n<!-- other -->\n");
    }

    #[test]
    fn broken_markers_are_left_alone() {
        for text in [
            format!("{START}\nx\n"),
            format!("{START}\n{END}\n{START}\n{END}\n"),
            format!("{END}\n{START}\n"),
            format!("say {START} inline\n{END}\n"),
            format!("{}\nx\n", OLD_TASTE.0),
        ] {
            assert!(with_switches(&text, &["loop"]).is_err(), "{text:?}");
        }
    }

    #[test]
    fn an_alias_reads_as_its_switch() {
        // Copy edits (review): an earlier wording must read as its switch, not as an
        // unknown line kept beside the new one. Every alias names a catalog id.
        for (id, line) in ALIASES {
            assert!(CATALOG.iter().any(|(i, _, _)| i == id), "{id}");
            assert_eq!(switch_of(line), Some(*id));
            let old = format!("{START}\n{line}\n{END}\n");
            assert_eq!(switches(&old).unwrap(), vec![*id]);
            assert_eq!(with_switches(&old, &switches(&old).unwrap()).unwrap(), with_switches("", &[*id]).unwrap());
        }
        assert_eq!(switch_of(TASTE), Some("taste"));
        assert_eq!(switch_of("A newer switch's line."), None);
    }

    // Catches (Greptile on #2008) a rule file written with the line before `designer --wait` keeping that stale
    // sentence: connect rewrites it to the harness's current line, and disconnect takes it out.
    #[test]
    fn the_line_before_designer_wait_is_rewritten_and_removed() {
        let old = format!("{START}\nAsk the person through Loop: loop.post (Impeccable) for decisions, approvals and steps only they can do, not chat or a question tool. If you start a dev server for a local site the person wants to iterate on, run impeccable designer, or better, have a dedicated sub-agent run it and take their design requests through Loop.\n{END}\n");
        assert_eq!(switches(&old).unwrap(), vec!["loop"]);
        let claude = with_switches_for(&old, &["loop"], Some("claude")).unwrap();
        assert!(claude.contains("designer --wait") && !claude.contains("dedicated sub-agent"), "{claude}");
        let codex = with_switches_for(&old, &["loop"], Some("codex")).unwrap();
        assert!(!codex.contains("designer --wait") && !codex.contains("dedicated sub-agent") && codex.contains(LOOP), "{codex}");
        assert_eq!(with_switches(&old, &[]).unwrap(), "");
    }

    #[test]
    fn per_harness_loop_lines_keep_designer_wait_in_claude_and_antigravity_only() {
        for (h, want) in [("claude", LOOP_DESIGNER), ("antigravity", LOOP_ANTIGRAVITY)] {
            let block = with_switches_for("", &["loop"], Some(h)).unwrap();
            assert_eq!(block, format!("{START}\n{want}\n{END}\n"), "{h}");
            assert_eq!(switches(&block).unwrap(), vec!["loop"], "{h}");
        }
        for h in ["codex", "cursor", "copilot", "opencode", "gemini"] {
            let block = with_switches_for("", &["loop"], Some(h)).unwrap();
            assert_eq!(block, format!("{START}\n{LOOP}\n{END}\n"), "{h}");
            assert!(!block.contains("designer --wait"), "{h}: {block}");
        }
        // Old shared line is rewritten per harness on connect/refresh and removed on disconnect.
        let shared = format!("{START}\nAsk the person through Loop: loop.post (Impeccable) for decisions, approvals and steps only they can do, not chat or a question tool. In Claude Code or Antigravity, when you start a dev server for a web app the person wants to iterate on, also run npx impeccable designer --wait in the background; do what it prints, then run it again.\n{END}\n");
        assert_eq!(switches(&shared).unwrap(), vec!["loop"]);
        assert_eq!(with_switches_for(&shared, &["loop"], Some("claude")).unwrap(), format!("{START}\n{LOOP_DESIGNER}\n{END}\n"));
        assert_eq!(with_switches_for(&shared, &["loop"], Some("antigravity")).unwrap(), format!("{START}\n{LOOP_ANTIGRAVITY}\n{END}\n"));
        assert_eq!(with_switches_for(&shared, &["loop"], Some("codex")).unwrap(), format!("{START}\n{LOOP}\n{END}\n"));
        assert_eq!(with_switches_for(&shared, &["loop"], Some("cursor")).unwrap(), format!("{START}\n{LOOP}\n{END}\n"));
        assert_eq!(with_switches_for(&shared, &[], Some("codex")).unwrap(), "");

        // Toggling another switch without specifying a harness preserves an existing harness-specific Loop line.
        let dir = std::env::temp_dir().join(format!("agent-block-preserve-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let file = dir.join("GEMINI.md");
        set_for(&file, "loop", true, Some("antigravity")).unwrap();
        set(&file, "taste", true).unwrap();
        let after = fs::read_to_string(&file).unwrap();
        assert!(after.contains(LOOP_ANTIGRAVITY) && after.contains(TASTE), "{after}");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn each_line_is_one_line_and_names_no_person() {
        for (id, _, line) in CATALOG {
            assert_eq!(line.lines().count(), 1, "{id}");
            assert!(!line.contains("every message"), "{id}");
        }
        for (id, _, line) in HARNESS_LINES {
            assert!(CATALOG.iter().any(|(i, _, _)| i == id), "{id}");
            assert_eq!(line.lines().count(), 1, "{id}");
            assert!(!line.contains("every message"), "{id}");
        }
    }

    #[test]
    fn skill_choices_never_reach_a_rule_file() {
        // Catches (REN-3182): `skiplayouts` / `skipdirections` from How we build written into
        // AGENTS.md or CLAUDE.md. They are for `context` alone, never catalog switches.
        let skips = ["skiplayouts", "skipdirections"];
        for id in skips {
            assert!(!CATALOG.iter().any(|(i, _, _)| *i == id), "{id}");
        }
        assert_eq!(with_switches("", &skips).unwrap(), "");
        assert_eq!(with_switches("# Notes\n", &skips).unwrap(), "# Notes\n");
        assert_eq!(with_switches("", &["skiplayouts", "a11y", "skipdirections"]).unwrap(), with_switches("", &["a11y"]).unwrap());
        let dir = std::env::temp_dir().join(format!("agent-block-skips-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let file = dir.join("AGENTS.md");
        for id in skips {
            assert!(set(&file, id, true).is_err(), "{id}");
        }
        assert!(!file.exists());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn every_switch_on_stays_under_the_token_budget() {
        // REN-2056: the whole block stays under about 400 tokens (~4 bytes each).
        let all: Vec<&str> = CATALOG.iter().map(|(id, _, _)| *id).collect();
        let block = with_switches("", &all).unwrap();
        assert!(block.len() <= 1600, "{} bytes", block.len());
    }

    #[test]
    fn agents_md_omits_claude_antigravity_prose_and_upgrades_existing_block() {
        let dir = std::env::temp_dir().join(format!("agent-block-codex-loop-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let agents_md = dir.join("AGENTS.md");
        let gemini_md = dir.join("GEMINI.md");

        // Fresh write into AGENTS.md uses plain LOOP without the Claude/Antigravity sentence.
        assert!(set_for(&agents_md, "loop", true, Some("codex")).unwrap());
        let text = fs::read_to_string(&agents_md).unwrap();
        assert!(text.contains(LOOP), "{text}");
        assert!(!text.contains("In Claude Code or Antigravity"), "{text}");
        assert!(!text.contains("designer --wait"), "{text}");
        assert!(!set_for(&agents_md, "loop", true, Some("codex")).unwrap(), "second write must be idempotent");
        assert!(present(&agents_md, "loop"));

        // An older AGENTS.md carrying the shared wording migrates cleanly to plain LOOP.
        let old_shared = ALIASES[0].1;
        fs::write(&agents_md, format!("{START}\n{old_shared}\n{END}\n")).unwrap();
        assert!(set_for(&agents_md, "loop", true, Some("codex")).unwrap());
        let migrated = fs::read_to_string(&agents_md).unwrap();
        assert_eq!(migrated, format!("{START}\n{LOOP}\n{END}\n"));

        // GEMINI.md for Antigravity gets the Antigravity-scoped designer --wait line.
        assert!(set_for(&gemini_md, "loop", true, Some("antigravity")).unwrap());
        assert!(fs::read_to_string(&gemini_md).unwrap().contains(LOOP_ANTIGRAVITY));

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn listing_reports_claude_code_session_start_hook() {
        let dir = std::env::temp_dir().join(format!("agent-block-listing-claude-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let claude = dir.join(".claude");
        let codex = dir.join(".codex");
        let env = std::collections::HashMap::from([
            ("HOME".to_string(), dir.display().to_string()),
            ("USERPROFILE".to_string(), dir.display().to_string()),
            ("IMPECCABLE_HOME".to_string(), dir.join(".impeccable").display().to_string()),
            ("IMPECCABLE_ACCOUNT_URL".to_string(), "https://api.impeccable.style".to_string()),
            ("CLAUDE_CONFIG_DIR".to_string(), claude.display().to_string()),
            ("CODEX_HOME".to_string(), codex.display().to_string()),
        ]);
        let (io, _) = impeccable_common::Io::captured("", dir.clone(), env);

        // When neither ~/.codex nor ~/.claude exists, Claude is NOT listed.
        assert_eq!(listing(&io), "No agent's user-level rule file found.\n");

        fs::create_dir_all(&claude).unwrap();
        fs::create_dir_all(&codex).unwrap();
        let before = listing(&io).replace('\\', "/");
        assert!(before.contains("Codex (~/.codex/AGENTS.md): none\n"), "{before}");
        assert!(
            before.contains("Claude Code (SessionStart hook in ~/.claude/settings.json): none\n"),
            "{before}"
        );

        let bin = dir.join(".impeccable/bin/mcp");
        fs::create_dir_all(bin.parent().unwrap()).unwrap();
        fs::write(&bin, "#!/bin/sh\n").unwrap();
        crate::claude_session::set(&claude, Some(&crate::claude_session::command(&bin))).unwrap();
        let wired = listing(&io).replace('\\', "/");
        assert!(
            wired.contains("Claude Code (SessionStart hook in ~/.claude/settings.json): wired\n"),
            "{wired}"
        );

        // Cached personal How we build switches appear on Claude's row in catalog order: the session
        // ones only, since `context` prints the others and the hook doesn't.
        let account = impeccable_account::config::Account::from_env(&io.env).unwrap();
        impeccable_account::store::private_dir(&account.dir()).unwrap();
        let cached = serde_json::json!({
            "issuer": account.issuer,
            "fetchedAt": impeccable_account::session::now(),
            "remote": { "rev": 1, "me": ["a11y", "critique", "browser", "use"], "team": [], "teamSet": false }
        });
        impeccable_account::store::write_private(
            &account.dir().join("agent-lines-personal.json"),
            cached.to_string().as_bytes(),
        )
        .unwrap();
        let with_switches = listing(&io).replace('\\', "/");
        assert!(
            with_switches.contains(
                "Claude Code (SessionStart hook in ~/.claude/settings.json): use, critique\n"
            ),
            "{with_switches}"
        );

        let _ = fs::remove_dir_all(&dir);
    }
}
