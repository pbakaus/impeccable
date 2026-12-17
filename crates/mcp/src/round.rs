//! A design round sent to Loop in one call (REN-3035, REN-3105): `loop.post` with `round`, the path of the round's
//! payload file (the one `serve-question` takes). This process reads the looks from it, posts them as one card and
//! uploads each look's picture itself, so no picture bytes or upload addresses pass through the model.
//!
//! [`interaction`] is the one place that knows the card's shape: the service's `looks` kind, which carries what a pick
//! carries, one variant per look, lettered in the order drawn.
use crate::confined::{clean_relative, clean_relative_dir, ConfinedDir, FileId, OpenError};
use serde_json::{json, Map, Value};
use std::path::Path;

/// The `loop.post` argument that names the round's payload file.
pub const FIELD: &str = "round";
/// The service's cap on one card picture.
pub const MAX_PICTURE: u64 = 1_500_000;
/// A payload is a few cards of text: one far past that is not a payload.
const MAX_PAYLOAD: u64 = 512 * 1024;
/// A first-viewport HTML sketch is under 200 lines: cap one sketch at 512 KB.
const MAX_SKETCH: u64 = 512 * 1024;
/// Stay safely under Studio's 2 MB per-version files budget across all variants.
const MAX_ARTIFACT_HTML_BYTES: usize = 1_800_000;
/// Upper bound on distinct local relative assets collected across one entire round.
const MAX_ROUND_ASSETS: usize = 32;
/// Upper bound on aggregate local relative asset bytes held in memory across one entire round.
const MAX_ROUND_ASSET_BYTES: u64 = 50 * 1024 * 1024;
/// What the card's variants are lettered with, and so the most looks one card holds.
const LETTERS: [&str; 4] = ["A", "B", "C", "D"];

/// A local relative asset referenced by a round's HTML sketches, validated and confined to the payload's folder.
#[derive(Debug)]
pub struct SketchAsset {
    pub sha256: String,
    pub content_type: &'static str,
    pub bytes: Vec<u8>,
}

/// One look's local HTML sketch, with any local relative assets already read and rewritten to `@assets/<sha256>`.
#[derive(Debug)]
pub struct Sketch {
    pub html: String,
    /// SHA-256 keys of local relative assets referenced by this sketch (bytes live once on `Round::sketch_assets`).
    pub asset_keys: Vec<String>,
}

/// One look as the card shows it.
#[derive(Debug)]
pub struct Look {
    /// The card's own id in the payload (`canon` for the usual), which the agent builds from.
    pub id: String,
    pub name: String,
    pub sentence: String,
    pub picture: Shot,
    pub sketch: Option<Sketch>,
    /// Whether the card declared an `html` sketch path in the payload.
    pub has_html: bool,
    /// Whether the card declared a generated `comp` path without an `html` sketch.
    pub from_comp: bool,
}

/// A look's picture: read already, or still being shot when the card posts (REN-3105: the card arrives first and
/// each look lands as its shot does).
#[derive(Debug)]
pub enum Shot {
    Ready(Picture),
    /// Where the shot will land, inside the payload's folder, and the name the payload gave it.
    /// `since` is when the payload was written: only a shot written after it is this round's.
    Later { file: std::path::PathBuf, named: String, root: std::path::PathBuf, since: std::time::SystemTime },
}

#[derive(Debug)]
pub struct Picture {
    pub bytes: Vec<u8>,
    /// `png` or `webp`: the service's name for it.
    pub format: &'static str,
    pub content_type: &'static str,
}

/// Canonical identity of a round's payload folder captured on the initial read, so deferred re-reads refuse a
/// directory that was replaced or redirected via symlink while late shots were in flight.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FolderPin {
    pub canonical: std::path::PathBuf,
    #[cfg(unix)]
    dev: u64,
    #[cfg(unix)]
    ino: u64,
}

impl FolderPin {
    pub fn capture(canonical: std::path::PathBuf) -> Option<Self> {
        #[cfg(unix)]
        {
            use std::os::unix::fs::MetadataExt;
            let meta = std::fs::metadata(&canonical).ok()?;
            if !meta.is_dir() {
                return None;
            }
            Some(Self { canonical, dev: meta.dev(), ino: meta.ino() })
        }
        #[cfg(not(unix))]
        {
            // Non-Unix platforms lack stable (dev, ino) directory identity for deferred re-read pinning: fail closed.
            let _ = canonical;
            None
        }
    }

    pub fn matches(&self, canonical: &Path) -> bool {
        #[cfg(unix)]
        {
            use std::os::unix::fs::MetadataExt;
            if canonical != self.canonical {
                return false;
            }
            let Ok(meta) = std::fs::metadata(canonical) else {
                return false;
            };
            meta.is_dir() && (meta.dev(), meta.ino()) == (self.dev, self.ino)
        }
        #[cfg(not(unix))]
        {
            let _ = canonical;
            false
        }
    }
}

#[derive(Debug)]
pub struct Round {
    pub title: Option<String>,
    pub looks: Vec<Look>,
    /// Deduplicated local relative assets referenced across this round's HTML sketches, within round budgets.
    pub sketch_assets: Vec<SketchAsset>,
    /// Canonical identity of the payload's folder captured during `read_with_sketches`.
    pub folder_pin: Option<FolderPin>,
    /// Content hash over payload, ready pictures, sketches, and local assets so a rewritten design never reuses a stale artifact.
    pub content_fingerprint: String,
}

impl Round {
    /// Whether any look is still to be shot.
    pub fn drawing(&self) -> bool {
        self.looks.iter().any(|l| matches!(l.picture, Shot::Later { .. }))
    }
    /// The project-relative paths of looks still to be shot.
    pub fn later_names(&self) -> Vec<String> {
        self.looks.iter().filter_map(|l| match &l.picture {
            Shot::Later { named, .. } => Some(named.clone()),
            Shot::Ready(_) => None,
        }).collect()
    }
    /// Whether every drawn look carries a complete local HTML sketch within the Studio HTML size budget.
    pub fn has_all_sketches(&self) -> bool {
        if self.looks.is_empty() || !self.looks.iter().all(|l| l.sketch.is_some()) {
            return false;
        }
        let total: usize = self.looks.iter().enumerate().map(|(at, l)| {
            let entry_len = if at == 0 { "index.html".len() } else { "x.html".len() };
            entry_len + l.sketch.as_ref().map_or(0, |s| s.html.len())
        }).sum();
        total <= MAX_ARTIFACT_HTML_BYTES
    }
    /// Whether any look's HTML sketch references local relative assets that require `artifact.asset`.
    pub fn has_sketch_assets(&self) -> bool {
        !self.sketch_assets.is_empty()
    }
    /// The ordered card ids drawn in this round.
    pub fn look_ids(&self) -> Vec<String> {
        self.looks.iter().map(|l| l.id.clone()).collect()
    }
    /// Whether every drawn look is a ready generated comp (with no HTML sketches declared).
    pub fn is_comp_round(&self) -> bool {
        !self.looks.is_empty()
            && self.looks.iter().all(|l| !l.has_html && l.from_comp && matches!(l.picture, Shot::Ready(_)))
    }
    /// Whether this round has all files and capabilities needed to publish a Studio artifact (all HTML sketches,
    /// all generated comps, or a mix of HTML sketches and ready generated comps).
    pub fn can_publish_studio(&self, artifact_asset: bool) -> bool {
        if self.looks.is_empty() {
            return false;
        }
        let mut needs_asset_tool = self.has_sketch_assets();
        let mut total_html_bytes = 0usize;
        for (at, look) in self.looks.iter().enumerate() {
            let entry_len = if at == 0 { "index.html".len() } else { "x.html".len() };
            if look.has_html {
                let Some(sketch) = &look.sketch else { return false };
                total_html_bytes = total_html_bytes.saturating_add(entry_len + sketch.html.len());
            } else if look.from_comp && matches!(look.picture, Shot::Ready(_)) {
                needs_asset_tool = true;
                total_html_bytes = total_html_bytes.saturating_add(
                    entry_len + comp_variant_html(&look.name, &look.sentence, &"0".repeat(64)).len(),
                );
            } else {
                return false;
            }
        }
        total_html_bytes <= MAX_ARTIFACT_HTML_BYTES && (!needs_asset_tool || artifact_asset)
    }
    /// Build `artifact.create` arguments for a ready HTML-sketch, generated-comp, or mixed round: one variant per
    /// direction (`index.html`, `b.html`, `c.html`, `d.html`), pick votes, and all uploaded asset keys.
    pub fn artifact_request(
        &self,
        previews: &[Option<String>],
        workspace: Option<&Value>,
        from: Option<&Value>,
    ) -> Option<Value> {
        if self.looks.is_empty() {
            return None;
        }
        let mut files = Vec::with_capacity(self.looks.len());
        let mut assets: Vec<String> = Vec::new();
        let mut variants = Vec::with_capacity(self.looks.len());
        let mut vote_items = Vec::with_capacity(self.looks.len());
        let mut total_html_bytes = 0usize;
        let mut push_asset = |key: &str| {
            if !assets.iter().any(|k| k == key) {
                assets.push(key.to_string());
            }
        };
        for (at, look) in self.looks.iter().enumerate() {
            let entry = if at == 0 {
                "index.html".to_string()
            } else {
                format!("{}.html", LETTERS[at].to_ascii_lowercase())
            };
            let html = if look.has_html {
                let sketch = look.sketch.as_ref()?;
                for key in &sketch.asset_keys {
                    push_asset(key);
                }
                sketch.html.clone()
            } else if look.from_comp && matches!(look.picture, Shot::Ready(_)) {
                let Some(Some(preview)) = previews.get(at) else {
                    return None;
                };
                push_asset(preview);
                comp_variant_html(&look.name, &look.sentence, preview)
            } else {
                return None;
            };
            total_html_bytes = total_html_bytes.saturating_add(entry.len() + html.len());
            if total_html_bytes > MAX_ARTIFACT_HTML_BYTES {
                return None;
            }
            files.push(json!({ "path": entry, "text": html }));
            let mut variant = json!({
                "id": LETTERS[at],
                "name": look.name,
                "note": look.sentence,
                "entry": entry,
            });
            if let Some(Some(preview)) = previews.get(at) {
                push_asset(preview);
                variant["preview"] = json!(preview);
            }
            variants.push(variant);
            vote_items.push(json!({ "id": LETTERS[at], "label": look.name }));
        }
        let mut args = Map::new();
        args.insert("title".into(), json!(self.title.as_deref().unwrap_or("Design directions")));
        args.insert("files".into(), Value::Array(files));
        if !assets.is_empty() {
            args.insert("assets".into(), json!(assets));
        }
        args.insert("variants".into(), Value::Array(variants));
        args.insert("votes".into(), json!({ "kind": "pick", "items": vote_items }));
        if let Some(w) = workspace {
            args.insert("workspace".into(), w.clone());
        }
        if let Some(f) = from {
            args.insert("from".into(), f.clone());
        }
        Some(Value::Object(args))
    }
    /// Where this round goes when Loop can't take it. `--ready` (the files on disk are this round's) only once every
    /// look is shot: with looks still to come, a file there now is an earlier round's.
    pub fn page(&self, path: &str) -> String {
        page_for(path, !self.drawing())
    }
}

/// What the `round` property tells the agent when the server doesn't accept late pictures yet (shoot first, then post).
/// It is the whole instruction for sending a round to Loop: only a session whose service lists `loop.post` reads it,
/// so no one free or signed out is told of it.
const WHEN: &str = "A design round's payload file (the serve-question payload), relative to the working folder. \
Send a direction or layout round here, in place of the decision page, when every drawn card has an HTML sketch or a generated comp. \
First shoot each sketch with the impeccable command you run for this skill (its launcher when impeccable isn't on your PATH): shot <sketch> --viewport <the card's htmlFrame, 1440x900 when it declares none> --out <the payload's folder>/<card id>, and set that card's picture to the png it writes (for generated comps, set each card's comp to its png or webp in the payload's folder). \
Then post once with round and wait_seconds: the looks arrive as one card (with an interactive Studio preview when available) and the pictures upload here, so leave out interaction and attachments. \
The answer's looks gives each letter's card id. Words with a pick are that card's steer. An answer of kind more, or words alone, asks for three more, steered by any words: re-roll and post again with the same question_key. \
When Loop is closed or can't take the round, follow the reply's next step (the Studio URL when available, or the decision page); fix any other refusal and post again.";

/// What the `round` property tells the agent when `loop.post` advertises `_meta.latePictures: true`: post
/// first so the card arrives at once, then shoot each sketch or generate each comp and let each picture land as its file finishes.
const WHEN_LATE: &str = "A design round's payload file (the serve-question payload), relative to the working folder. \
Send a direction or layout round here, in place of the decision page, when every drawn card has an HTML sketch or a generated comp. \
Post as soon as the payload names each card's label, thesis and picture (or comp), before any sketch is shot or comp is generated: for HTML sketches set each card's picture to <card id>/<W>x<H>.png in the payload's folder (W x H is the card's htmlFrame, 1440x900 when it declares none); for comps set each card's comp to its png or webp path in the payload's folder. \
Post once with round: the card arrives at once with a drawing slot per look, so leave out interaction and attachments. \
Then write and shoot each sketch with the impeccable command you run for this skill (its launcher when impeccable isn't on your PATH): shot <sketch> --viewport <W>x<H> --out <the payload's folder>/<card id> (or generate each comp to its declared path). Each picture lands on the card the moment its file does, in any order, and the interactive Studio preview publishes once every look lands. Once every look is ready, wait with loop.answer. \
The answer's looks gives each letter's card id. Words with a pick are that card's steer. An answer of kind more, or words alone, asks for three more, steered by any words: re-roll and post again with the same question_key. \
When Loop is closed or can't take the round, follow the reply's next step (the Studio URL when available, or the decision page); fix any other refusal and post again.";

/// What the agent reads after a post whose looks are still being shot or generated, naming every watched path.
pub fn drawing(paths: &[String]) -> String {
    let n = paths.len();
    let noun = if n == 1 { "look" } else { "looks" };
    format!(
        "The card is up with {n} {noun} still drawing (watching {}). Write and shoot each sketch (shot <sketch> --viewport <W>x<H> --out <the payload's folder>/<card id>) or generate each comp to its declared path now: each lands on the card as its file does. Once every look is ready, wait with loop.answer for this card's id.",
        paths.join(", ")
    )
}

/// What the card says under its title when the agent gives no notes: the way to ask for other looks.
const NOTES: &str = "None of these? Say what you'd like instead and you'll get three more.";

/// The `round` property `loop.post` gains in the agent's list. `late` comes from `_meta.latePictures: true` on the
/// service's `loop.post` entry.
pub fn property(late: bool) -> Value {
    json!({ "type": "string", "description": if late { WHEN_LATE } else { WHEN } })
}

/// Read the round the agent named: its payload, and every look's picture (plus optional local HTML sketches when
/// `sketches` is true). Everything is read before anything is sent, so a refusal leaves no half-posted card. Err is
/// the line the agent reads. When `late` is true, a picture file older than the payload counts as a previous round's
/// shot and is watched for a fresh write; when `late` is false (the shoot-first flow), an existing file on disk is
/// read as ready even if the payload was written after the shot.
pub fn read(cwd: &Path, path: &str, late: bool) -> Result<Round, String> {
    read_with_sketches(cwd, path, late, true)
}

/// Like [`read`], skipping optional HTML sketch reads entirely when `sketches` is false (e.g. when the session does
/// not advertise `artifact.create`).
pub fn read_with_sketches(cwd: &Path, path: &str, late: bool, sketches: bool) -> Result<Round, String> {
    read_with_sketches_pinned(cwd, path, late, sketches, None)
}

/// Like [`read_with_sketches`], optionally verifying that the payload's canonical folder still matches `expected_folder`
/// (path plus device/inode on Unix) before and after reading so a deferred re-read cannot follow a swapped directory.
pub fn read_with_sketches_pinned(
    cwd: &Path,
    path: &str,
    late: bool,
    sketches: bool,
    expected_folder: Option<&FolderPin>,
) -> Result<Round, String> {
    if path.starts_with('/') || path.starts_with('\\') || clean_relative(Path::new(path)).is_none() {
        return Err(format!("{path} is outside your working folder. A round's payload sits in the project."));
    }
    let cwd_dir = ConfinedDir::open_root(cwd).map_err(|_| format!("There's no file at {path}."))?;
    read_pinned_in(&cwd_dir, path, late, sketches, expected_folder).map(|(round, _)| round)
}

/// Like [`read_with_sketches_pinned`], using an already-pinned session working-directory handle and returning the pinned
/// payload-folder handle so background watchers stay anchored to the exact same directory inode.
pub(crate) fn read_pinned_in(
    cwd_dir: &ConfinedDir,
    path: &str,
    late: bool,
    sketches: bool,
    expected_folder: Option<&FolderPin>,
) -> Result<(Round, std::sync::Arc<ConfinedDir>), String> {
    // A round belongs to the project the agent works in: a payload elsewhere (`~/round.json`) would make every
    // picture beside it uploadable. Every open below runs through the pinned directory handle with no symlink traversal.
    let outside_cwd = || format!("{path} is outside your working folder. A round's payload sits in the project.");
    if path.starts_with('/') || path.starts_with('\\') {
        return Err(outside_cwd());
    }
    let Some(clean_payload) = clean_relative(Path::new(path)) else {
        return Err(outside_cwd());
    };
    let payload_dir = clean_payload.parent().and_then(clean_relative_dir).unwrap_or_default();
    let Some(payload_name) = clean_payload.file_name() else {
        return Err(outside_cwd());
    };
    let folder_dir = match cwd_dir.open_dir(&payload_dir) {
        Ok(d) => d,
        Err(OpenError::Symlink) if expected_folder.is_some() => {
            return Err(format!("{path}'s folder changed while the round was in flight."));
        }
        Err(OpenError::Symlink) => return Err(outside_cwd()),
        Err(OpenError::NotFound | OpenError::NotDirectory) => return Err(format!("There's no file at {path}.")),
        Err(OpenError::NotRegularFile) => return Err(format!("{path} isn't a plain file (a symlink or folder can't be sent).")),
        Err(OpenError::Io(e)) => return Err(format!("Couldn't read {path}: {e}.")),
    };
    let folder = folder_dir.root_path().to_path_buf();
    let verify_pin = || -> Result<(), String> {
        if let Some(pin) = expected_folder {
            if !pin.matches(&folder) {
                return Err(format!("{path}'s folder changed while the round was in flight."));
            }
        }
        Ok(())
    };
    verify_pin()?;
    let folder_pin = FolderPin::capture(folder.clone());
    let opened_payload = match folder_dir.open_file(Path::new(payload_name)) {
        Ok(f) => f,
        Err(OpenError::NotFound | OpenError::NotDirectory) => return Err(format!("There's no file at {path}.")),
        Err(OpenError::Symlink) => return Err(format!("{path} is outside your working folder (a symlink can't be sent).")),
        Err(OpenError::NotRegularFile) => return Err(format!("{path} isn't a plain file (a symlink or folder can't be sent).")),
        Err(OpenError::Io(e)) => return Err(format!("Couldn't read {path}: {e}.")),
    };
    let since = opened_payload.modified().unwrap_or(std::time::UNIX_EPOCH);
    let bytes = opened_payload.read_bytes(path, MAX_PAYLOAD, "a payload is at most 512 KB")?;
    verify_pin()?;
    let payload: Value = serde_json::from_slice(&bytes).map_err(|_| format!("{path} isn't JSON."))?;
    let mut cards: Vec<(String, &Value)> = Vec::new();
    for option in payload["options"].as_array().map(Vec::as_slice).unwrap_or_default() {
        // A declined card is never drawn.
        if option["verdict"].as_str() == Some("declined") {
            continue;
        }
        let id = option["id"].as_str().map(str::trim).filter(|i| !i.is_empty()).ok_or_else(|| format!("{path}: every option needs an id."))?;
        cards.push((id.to_string(), option));
    }
    if payload["canonCard"].is_object() {
        cards.push(("canon".to_string(), &payload["canonCard"]));
    }
    if cards.len() < 2 || cards.len() > LETTERS.len() {
        return Err(format!("{path} has {} looks to show; a round is 2 to {}.", cards.len(), LETTERS.len()));
    }
    let mut looks = Vec::new();
    let mut asset_budget = RoundAssetBudget::default();
    for (id, card) in cards {
        let name = cut(card["label"].as_str().unwrap_or(""), 80);
        if name.is_empty() {
            return Err(format!("{path}: look {id} needs a label."));
        }
        let sentence = cut(card["thesis"].as_str().or_else(|| card["body"].as_str()).unwrap_or(""), 300);
        let picture_field = card["picture"].as_str().map(str::trim).filter(|p| !p.is_empty());
        let comp_field = card["comp"].as_str().map(str::trim).filter(|p| !p.is_empty());
        let Some(named) = picture_field.or(comp_field) else {
            return Err(format!("{path}: look {id} needs a picture (or comp), a png or webp in the payload's folder."));
        };
        let picture = picture(cwd_dir, &folder_dir, &payload_dir, named, path, since, late)?;
        verify_pin()?;
        let html_field = card["html"].as_str().map(str::trim).filter(|p| !p.is_empty());
        let has_html = html_field.is_some();
        let from_comp = !has_html && comp_field.is_some();
        let sketch = if sketches {
            match html_field {
                Some(html_path) => {
                    let s = read_sketch(cwd_dir, &folder_dir, &payload_dir, html_path, since, late, &mut asset_budget)?;
                    verify_pin()?;
                    s
                }
                None => None,
            }
        } else {
            None
        };
        looks.push(Look {
            id,
            sentence: if sentence.is_empty() { name.clone() } else { sentence },
            name,
            picture,
            sketch,
            has_html,
            from_comp,
        });
    }
    let title = payload["title"].as_str().map(|t| cut(t, 120)).filter(|t| !t.is_empty());
    // Retain completed sketches and their assets when every look is Studio-eligible (HTML sketch or ready comp);
    // discard all sketches on budget overflow or any incomplete HTML look so unused bytes are never uploaded.
    let mut sketch_assets = asset_budget.assets;
    let all_studio_eligible = !looks.is_empty()
        && looks.iter().all(|l| {
            if l.has_html {
                l.sketch.is_some()
            } else {
                l.from_comp && matches!(l.picture, Shot::Ready(_))
            }
        });
    if asset_budget.overflowed || !all_studio_eligible {
        for look in &mut looks {
            look.sketch = None;
        }
        sketch_assets.clear();
    }
    // Re-verify the pinned folder after reading all pictures, sketches, and local assets.
    verify_pin()?;
    let content_fingerprint = fingerprint_round(&bytes, &looks, &sketch_assets);
    Ok((Round { title, looks, sketch_assets, folder_pin, content_fingerprint }, std::sync::Arc::new(folder_dir)))
}

/// Deterministic SHA-256 fingerprint over payload, drawn looks' picture/sketch bytes, and sketch asset digests.
fn fingerprint_round(payload_bytes: &[u8], looks: &[Look], sketch_assets: &[SketchAsset]) -> String {
    use sha2::{Digest, Sha256};
    let mut h = Sha256::new();
    let feed = |h: &mut Sha256, tag: &[u8], data: &[u8]| {
        h.update(tag);
        h.update((data.len() as u64).to_le_bytes());
        h.update(data);
    };
    feed(&mut h, b"payload", payload_bytes);
    for look in looks {
        feed(&mut h, b"id", look.id.as_bytes());
        match &look.picture {
            Shot::Ready(p) => {
                feed(&mut h, b"pic", &p.bytes);
                feed(&mut h, b"ct", p.content_type.as_bytes());
            }
            Shot::Later { named, .. } => feed(&mut h, b"later", named.as_bytes()),
        }
        if let Some(s) = &look.sketch {
            feed(&mut h, b"html", s.html.as_bytes());
        } else {
            feed(&mut h, b"nohtml", &[]);
        }
    }
    for asset in sketch_assets {
        feed(&mut h, b"asset", asset.sha256.as_bytes());
    }
    h.finalize().iter().map(|b| format!("{b:02x}")).collect()
}

/// Resolve a payload-referenced path to a clean relative path beneath the payload's folder, refusing paths
/// that escape or point to an existing entry in the working folder outside the payload's folder.
fn resolve_in_folder(
    cwd_dir: &ConfinedDir,
    folder_dir: &ConfinedDir,
    payload_dir: &Path,
    named: &str,
    outside: &dyn Fn() -> String,
) -> Result<std::path::PathBuf, String> {
    if has_url_scheme(named) || named.starts_with('/') || named.starts_with('\\') {
        return Err(outside());
    }
    let Some(clean_named) = clean_relative(Path::new(named)) else {
        return Err(outside());
    };
    if !payload_dir.as_os_str().is_empty() {
        if let Ok(stripped) = clean_named.strip_prefix(payload_dir) {
            if !stripped.as_os_str().is_empty() {
                // Prefer the working-folder-relative path (`round/a.png` -> `a.png` in `round/`),
                // falling back to the nested folder-relative file (`round/round/a.png`) when only it exists.
                if folder_dir.entry_exists(stripped) || !folder_dir.entry_exists(&clean_named) {
                    return Ok(stripped.to_path_buf());
                }
                return Ok(clean_named);
            }
        }
        if cwd_dir.entry_exists(&clean_named) {
            return Err(outside());
        }
    }
    Ok(clean_named)
}

/// One look's picture: a plain png or webp that sits inside the payload's folder, within the service's cap.
fn picture(
    cwd_dir: &ConfinedDir,
    folder_dir: &ConfinedDir,
    payload_dir: &Path,
    named: &str,
    path: &str,
    since: std::time::SystemTime,
    late: bool,
) -> Result<Shot, String> {
    let ext = Path::new(named).extension().and_then(|e| e.to_str()).map(str::to_ascii_lowercase).unwrap_or_default();
    let (format, content_type) = match ext.as_str() {
        "png" => ("png", "image/png"),
        "webp" => ("webp", "image/webp"),
        _ => return Err(format!("{named} isn't a png or webp.")),
    };
    let outside = || format!("{named} is outside the payload's folder. A round's pictures sit beside its payload.");
    let display = |rel: &Path| -> String {
        let joined = match Path::new(path).parent().filter(|p| !p.as_os_str().is_empty()) {
            Some(parent) => parent.join(rel),
            None => rel.to_path_buf(),
        };
        joined.to_string_lossy().replace('\\', "/")
    };
    let rel = resolve_in_folder(cwd_dir, folder_dir, payload_dir, named, &outside)?;
    let opened = match folder_dir.open_file(&rel) {
        Ok(f) => f,
        Err(OpenError::NotFound | OpenError::NotDirectory) => {
            return Ok(Shot::Later {
                file: folder_dir.root_path().join(&rel),
                named: display(&rel),
                root: folder_dir.root_path().to_path_buf(),
                since,
            });
        }
        Err(OpenError::Symlink) => {
            return Err(format!("{named} isn't a plain file inside the payload's folder (a symlink outside the payload's folder can't be sent)."));
        }
        Err(OpenError::NotRegularFile) => {
            return Err(format!("{named} isn't a plain file (a symlink or folder can't be sent)."));
        }
        Err(OpenError::Io(e)) => return Err(format!("Couldn't read {named}: {e}.")),
    };
    // In post-first mode, a file older than the payload is an earlier round's (the same card id, `canon` above
    // all, shoots to the same path): this round's shot is still to come.
    if late && opened.modified().is_some_and(|at| at < since) {
        return Ok(Shot::Later {
            file: folder_dir.root_path().join(&rel),
            named: display(&rel),
            root: folder_dir.root_path().to_path_buf(),
            since,
        });
    }
    let bytes = opened.read_bytes(named, MAX_SOURCE, "a round's picture is at most 20 MB")?;
    if bytes.len() as u64 <= MAX_PICTURE && !over_box(&bytes) {
        return Ok(Shot::Ready(Picture { bytes, format, content_type }));
    }
    // A generated picture is two or three megabytes, and a Retina shot of a 1440-wide page is 2880 x 1800,
    // past the card's 2560 x 1600: either is sent smaller, whole, never cut.
    let bytes = fitted(&bytes).ok_or_else(|| format!("{named} can't be made small enough for a card (2560 x 1600, 1.5 MB), so {}.", page(path)))?;
    Ok(Shot::Ready(Picture { bytes, format: "webp", content_type: "image/webp" }))
}

/// Deduplication key for local assets beneath the pinned round folder: real OS file identity when available,
/// falling back to the clean relative path beneath the payload folder.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
enum SeenAssetKey {
    Id(FileId),
    Rel(std::path::PathBuf),
}

/// Round-wide deduplication and byte/count budget for local assets referenced by HTML sketches.
/// Deduplicates by file identity BEFORE reading bytes so repeated references never re-read or re-hash a file.
/// Holds up to `MAX_ROUND_ASSETS` open handles while the round is read so the OS cannot reuse a cached file ID.
#[derive(Default)]
struct RoundAssetBudget {
    seen: std::collections::HashMap<SeenAssetKey, String>,
    pinned_handles: Vec<std::fs::File>,
    assets: Vec<SketchAsset>,
    total_bytes: u64,
    overflowed: bool,
}

/// One look's optional local HTML sketch: opened through the pinned payload-folder handle with no symlink
/// traversal. Fails closed on any path traversal, symlink, escape, or non-HTML path; returns `Ok(None)`
/// (skipping Studio publication without refusing the Loop card) when a valid in-folder sketch has not been
/// written yet, predates the payload in late mode, exceeds Studio's size/UTF-8 limits, or references an unresolved,
/// unsupported, or over-budget local asset (whole-or-nothing Studio publishing).
fn read_sketch(
    cwd_dir: &ConfinedDir,
    folder_dir: &ConfinedDir,
    payload_dir: &Path,
    named: &str,
    since: std::time::SystemTime,
    late: bool,
    budget: &mut RoundAssetBudget,
) -> Result<Option<Sketch>, String> {
    let outside = || format!("{named} is outside the payload's folder. A round's sketches sit beside its payload.");
    if has_url_scheme(named) || named.starts_with('/') || named.starts_with('\\') {
        return Err(outside());
    }
    let Some(clean_named) = clean_relative(Path::new(named)) else {
        return Err(outside());
    };
    let ext = clean_named.extension().and_then(|e| e.to_str()).map(str::to_ascii_lowercase).unwrap_or_default();
    if !matches!(ext.as_str(), "html" | "htm") {
        return Err(format!("{named} isn't an HTML file."));
    }
    let rel = resolve_in_folder(cwd_dir, folder_dir, payload_dir, named, &outside)?;
    let opened = match folder_dir.open_file(&rel) {
        Ok(f) => f,
        Err(OpenError::NotFound | OpenError::NotDirectory) => return Ok(None),
        Err(OpenError::Symlink) => {
            return Err(format!("{named} isn't a plain file inside the payload's folder (a symlink outside the payload's folder can't be sent)."));
        }
        Err(OpenError::NotRegularFile) => {
            return Err(format!("{named} isn't a plain file (a symlink or folder can't be sent)."));
        }
        Err(OpenError::Io(e)) => return Err(format!("Couldn't read {named}: {e}.")),
    };
    // In post-first mode, an HTML sketch older than the payload belongs to an earlier round: skip Studio publish
    // rather than publishing stale markup (security checks above still ran first).
    if late && opened.modified().is_some_and(|at| at < since) {
        return Ok(None);
    }
    // Studio-only size limits skip optional Studio publication instead of blocking the Loop card.
    if opened.len() == 0 || opened.len() > MAX_SKETCH {
        return Ok(None);
    }
    let bytes = match opened.read_bytes(named, MAX_SKETCH, "a sketch is at most 512 KB") {
        Ok(b) => b,
        Err(msg) if msg.contains("a sketch is at most 512 KB") => return Ok(None),
        Err(e) => return Err(e),
    };
    let Ok(html) = String::from_utf8(bytes) else {
        return Ok(None);
    };
    let sketch_parent = rel.parent().and_then(clean_relative_dir).unwrap_or_default();
    let sketch_dir = folder_dir.open_dir(&sketch_parent).map_err(|_| outside())?;
    scan_and_rewrite_html(&html, &sketch_dir, &sketch_parent, budget)
}

fn has_url_scheme(s: &str) -> bool {
    let bytes = s.as_bytes();
    let Some(colon) = bytes.iter().position(|&b| b == b':') else { return false };
    colon > 0
        && bytes[0].is_ascii_alphabetic()
        && bytes[1..colon].iter().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'+' | b'-' | b'.'))
}

fn is_external_or_virtual_ref(raw: &str) -> bool {
    let t = raw.trim();
    if t.is_empty() || t.starts_with('#') || t.starts_with('?') || t.starts_with("//") || t.starts_with("@assets/") {
        return true;
    }
    let lower = t.to_ascii_lowercase();
    ["http://", "https://", "data:", "blob:", "mailto:", "tel:", "javascript:"]
        .iter()
        .any(|p| lower.starts_with(p))
}

/// Find local resource references (`<link href>`, `<img/source src/srcset>`, `<video src/poster>`,
/// `<audio/script/iframe/embed/track src>`, `<object data>`, SVG `<image/use href/xlink:href>`, and CSS
/// `url(...)` / `@import` inside `<style>` blocks and inline `style` attributes), validate every local path stays
/// strictly inside `folder` (failing closed on escapes), deduplicate by canonical path before reading under
/// round-wide count/byte budgets, and rewrite each resolved asset to `@assets/<sha256>`. Returns `Ok(None)` when any
/// in-folder local asset is missing, unsupported by Studio, or exceeds Studio budgets (whole-or-nothing, without
/// blocking the Loop card).
fn scan_and_rewrite_html(
    html: &str,
    sketch_dir: &ConfinedDir,
    sketch_parent: &Path,
    budget: &mut RoundAssetBudget,
) -> Result<Option<Sketch>, String> {
    let mut spans = collect_html_and_css_refs(html);
    spans.sort_by_key(|(start, end, _)| (*start, *end));
    let mut asset_keys: Vec<String> = Vec::new();
    let mut replacements: Vec<(usize, usize, String)> = Vec::new();
    let mut unresolved = false;
    let mut last_end = 0usize;
    for (start, end, raw) in spans {
        if start < last_end {
            continue;
        }
        last_end = end;
        let trimmed = raw.trim();
        if is_external_or_virtual_ref(trimmed) {
            continue;
        }
        let (before_hash, fragment) = match trimmed.find('#') {
            Some(i) => (&trimmed[..i], &trimmed[i..]),
            None => (trimmed, ""),
        };
        let raw_path = before_hash.split('?').next().unwrap_or("");
        if raw_path.is_empty() {
            continue;
        }
        let outside = || format!("{raw_path} is outside the payload's folder. A sketch's local assets sit inside the payload's folder.");
        if has_url_scheme(raw_path) || raw_path.starts_with('/') || raw_path.starts_with('\\') {
            return Err(outside());
        }
        let Some(clean) = clean_relative(Path::new(raw_path)) else {
            return Err(outside());
        };
        let opened = match sketch_dir.open_file(&clean) {
            Ok(f) => f,
            Err(OpenError::NotFound | OpenError::NotDirectory) => {
                // Keep scanning remaining refs so any later traversal/escape still fails closed,
                // then skip Studio publish instead of publishing a partial preview.
                unresolved = true;
                continue;
            }
            Err(OpenError::Symlink) => {
                return Err(format!("{raw_path} isn't a plain file inside the payload's folder (a symlink outside the payload's folder can't be sent)."));
            }
            Err(OpenError::NotRegularFile) => {
                return Err(format!("{raw_path} isn't a plain file (a symlink or folder can't be sent)."));
            }
            Err(OpenError::Io(e)) => return Err(format!("Couldn't read {raw_path}: {e}.")),
        };
        // Studio-only content-type and size/count limits skip optional Studio publication rather than blocking Loop,
        // while continuing to scan remaining refs so any later traversal/symlink still fails closed.
        let len = opened.len();
        if crate::asset::content_type_for(&clean).is_none() || len == 0 || len > crate::asset::MAX_BYTES {
            unresolved = true;
            continue;
        }
        // Deduplicate by file identity BEFORE reading/hashing the file.
        let seen_key = opened
            .file_id()
            .map(SeenAssetKey::Id)
            .unwrap_or_else(|| SeenAssetKey::Rel(sketch_parent.join(&clean)));
        let sha256 = if let Some(cached) = budget.seen.get(&seen_key) {
            cached.clone()
        } else {
            if budget.overflowed
                || budget.assets.len() >= MAX_ROUND_ASSETS
                || budget.seen.len() >= MAX_ROUND_ASSETS
                || budget.pinned_handles.len() >= MAX_ROUND_ASSETS
                || budget.total_bytes.saturating_add(len) > MAX_ROUND_ASSET_BYTES
            {
                budget.overflowed = true;
                unresolved = true;
                continue;
            }
            let pinned_handle = opened.pin_handle();
            let local = crate::asset::read_opened(opened, &clean, raw_path)?;
            let sha = local.sha256.clone();
            if !budget.assets.iter().any(|a| a.sha256 == sha) {
                let next_total = budget.total_bytes.saturating_add(local.bytes.len() as u64);
                if next_total > MAX_ROUND_ASSET_BYTES {
                    budget.overflowed = true;
                    unresolved = true;
                    continue;
                }
                budget.total_bytes = next_total;
                budget.assets.push(SketchAsset {
                    sha256: sha.clone(),
                    content_type: local.content_type,
                    bytes: local.bytes,
                });
            }
            if let Some(h) = pinned_handle {
                budget.pinned_handles.push(h);
            }
            budget.seen.insert(seen_key, sha.clone());
            sha
        };
        if !asset_keys.iter().any(|k| k == &sha256) {
            asset_keys.push(sha256.clone());
        }
        replacements.push((start, end, format!("@assets/{sha256}{fragment}")));
    }
    if unresolved || budget.overflowed {
        return Ok(None);
    }
    if replacements.is_empty() {
        return Ok(Some(Sketch { html: html.to_string(), asset_keys }));
    }
    let mut out = String::with_capacity(html.len() + replacements.len() * 64);
    let mut cursor = 0usize;
    for (start, end, rep) in replacements {
        out.push_str(&html[cursor..start]);
        out.push_str(&rep);
        cursor = end;
    }
    out.push_str(&html[cursor..]);
    Ok(Some(Sketch { html: out, asset_keys }))
}

/// Find the byte index of ASCII `needle` in `bytes[start..]` (case-insensitive), without slicing UTF-8 strings.
fn find_ascii_case_insensitive(bytes: &[u8], start: usize, needle: &[u8]) -> Option<usize> {
    if needle.is_empty() || start + needle.len() > bytes.len() {
        return None;
    }
    (start..=bytes.len() - needle.len()).find(|&k| bytes[k..k + needle.len()].eq_ignore_ascii_case(needle))
}

fn is_css_ident_byte(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_' || b == b'-'
}

/// Skip ASCII whitespace and CSS `/* ... */` comments starting at `j` within `end`.
fn skip_css_ws_and_comments(bytes: &[u8], mut j: usize, end: usize) -> usize {
    while j < end {
        if bytes[j].is_ascii_whitespace() {
            j += 1;
        } else if j + 1 < end && bytes[j] == b'/' && bytes[j + 1] == b'*' {
            j = find_ascii_case_insensitive(&bytes[..end], j + 2, b"*/").map(|p| p + 2).unwrap_or(end);
        } else {
            break;
        }
    }
    j
}

/// Extract URL spans from an HTML `srcset` attribute value (comma-separated `<url> [descriptor]`).
fn push_srcset_refs<'a>(html: &'a str, val_start: usize, val_end: usize, out: &mut Vec<(usize, usize, &'a str)>) {
    let bytes = html.as_bytes();
    let mut i = val_start;
    while i < val_end {
        while i < val_end && (bytes[i].is_ascii_whitespace() || bytes[i] == b',') {
            i += 1;
        }
        if i >= val_end {
            break;
        }
        let url_start = i;
        // A data: URI may contain a comma; skip past the whitespace/end of that entry cleanly.
        let is_data = url_start + 5 <= val_end && bytes[url_start..url_start + 5].eq_ignore_ascii_case(b"data:");
        while i < val_end && !bytes[i].is_ascii_whitespace() && (is_data || bytes[i] != b',') {
            i += 1;
        }
        let url_end = i;
        if url_end > url_start {
            out.push((url_start, url_end, &html[url_start..url_end]));
        }
        while i < val_end && bytes[i] != b',' {
            i += 1;
        }
    }
}

/// Extract CSS `url(...)` and `@import "..."` / `@import '...'` spans strictly inside `html[start..end]`, skipping
/// CSS `/* ... */` comments and unrelated string literals (such as `content: "url(...)"`). Uses byte comparisons
/// exclusively so multi-byte UTF-8 text can never panic on non-char-boundary slices.
fn scan_css_refs<'a>(html: &'a str, start: usize, end: usize, out: &mut Vec<(usize, usize, &'a str)>) {
    let bytes = html.as_bytes();
    let mut i = start;
    while i < end {
        if i + 1 < end && bytes[i] == b'/' && bytes[i + 1] == b'*' {
            i = find_ascii_case_insensitive(&bytes[..end], i + 2, b"*/").map(|p| p + 2).unwrap_or(end);
            continue;
        }
        if bytes[i] == b'"' || bytes[i] == b'\'' {
            let q = bytes[i];
            i += 1;
            while i < end && bytes[i] != q && bytes[i] != b'\n' && bytes[i] != b'\r' {
                if bytes[i] == b'\\' && i + 1 < end {
                    i += 2;
                } else {
                    i += 1;
                }
            }
            if i < end && bytes[i] == q {
                i += 1;
            }
            continue;
        }
        if bytes[i] == b'@'
            && i + 7 <= end
            && bytes[i..i + 7].eq_ignore_ascii_case(b"@import")
            && (i == start || !is_css_ident_byte(bytes[i - 1]))
            && (i + 7 == end || !is_css_ident_byte(bytes[i + 7]))
        {
            let mut j = skip_css_ws_and_comments(bytes, i + 7, end);
            if j < end && (bytes[j] == b'"' || bytes[j] == b'\'') {
                let q = bytes[j];
                j += 1;
                let val_start = j;
                while j < end && bytes[j] != q && bytes[j] != b'\n' && bytes[j] != b'\r' {
                    j += 1;
                }
                if j < end && bytes[j] == q {
                    out.push((val_start, j, &html[val_start..j]));
                    i = j + 1;
                    continue;
                }
            }
            i += 7;
            continue;
        }
        if i + 4 <= end
            && bytes[i..i + 4].eq_ignore_ascii_case(b"url(")
            && (i == start || !is_css_ident_byte(bytes[i - 1]))
        {
            let mut j = skip_css_ws_and_comments(bytes, i + 4, end);
            if j >= end {
                break;
            }
            if bytes[j] == b'"' || bytes[j] == b'\'' {
                let q = bytes[j];
                j += 1;
                let val_start = j;
                while j < end && bytes[j] != q && bytes[j] != b'\n' && bytes[j] != b'\r' {
                    j += 1;
                }
                if j < end && bytes[j] == q {
                    out.push((val_start, j, &html[val_start..j]));
                    i = j + 1;
                    continue;
                }
            } else {
                let val_start = j;
                while j < end && bytes[j] != b')' && !bytes[j].is_ascii_whitespace() && bytes[j] != b'\n' && bytes[j] != b'\r' {
                    j += 1;
                }
                let val_end = j;
                j = skip_css_ws_and_comments(bytes, j, end);
                if j < end && bytes[j] == b')' && val_end > val_start {
                    out.push((val_start, val_end, &html[val_start..val_end]));
                    i = j + 1;
                    continue;
                }
            }
            i += 4;
            continue;
        }
        i += 1;
    }
}

/// Extract resource value spans `(start, end, slice)` for resource-loading HTML/SVG tags (never `<a href>` navigation
/// links) plus CSS `url(...)` / `@import` strictly inside `<style>` blocks and inline `style` attributes. HTML
/// comments (`<!-- ... -->`), `<script>` bodies, and plain page text are ignored.
fn collect_html_and_css_refs(html: &str) -> Vec<(usize, usize, &str)> {
    let bytes = html.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] != b'<' {
            i += 1;
            continue;
        }
        if bytes[i..].starts_with(b"<!--") {
            i = find_ascii_case_insensitive(bytes, i + 4, b"-->").map(|p| p + 3).unwrap_or(bytes.len());
            continue;
        }
        let tag_start = i + 1;
        if tag_start >= bytes.len() || !bytes[tag_start].is_ascii_alphabetic() {
            i += 1;
            continue;
        }
        let mut j = tag_start;
        while j < bytes.len() && (bytes[j].is_ascii_alphanumeric() || bytes[j] == b'-') {
            j += 1;
        }
        let tag = html[tag_start..j].to_ascii_lowercase();
        let wanted_attrs: &[&str] = match tag.as_str() {
            "link" => &["href"],
            "img" | "source" => &["src", "srcset"],
            "video" => &["src", "poster"],
            "object" => &["data"],
            "image" | "use" => &["href", "xlink:href"],
            "audio" | "script" | "iframe" | "embed" | "track" => &["src"],
            _ => &[],
        };
        // Parse attributes up to closing `>`, respecting quoted values.
        while j < bytes.len() && bytes[j] != b'>' {
            while j < bytes.len() && (bytes[j].is_ascii_whitespace() || bytes[j] == b'/') {
                j += 1;
            }
            if j >= bytes.len() || bytes[j] == b'>' {
                break;
            }
            let attr_start = j;
            while j < bytes.len() && !bytes[j].is_ascii_whitespace() && bytes[j] != b'=' && bytes[j] != b'>' {
                j += 1;
            }
            let attr = html[attr_start..j].to_ascii_lowercase();
            while j < bytes.len() && bytes[j].is_ascii_whitespace() {
                j += 1;
            }
            if j < bytes.len() && bytes[j] == b'=' {
                j += 1;
                while j < bytes.len() && bytes[j].is_ascii_whitespace() {
                    j += 1;
                }
                let (val_start, val_end) = if j < bytes.len() && (bytes[j] == b'"' || bytes[j] == b'\'') {
                    let q = bytes[j];
                    j += 1;
                    let start = j;
                    while j < bytes.len() && bytes[j] != q {
                        j += 1;
                    }
                    let end = j;
                    if j < bytes.len() {
                        j += 1;
                    }
                    (start, end)
                } else {
                    let start = j;
                    while j < bytes.len() && !bytes[j].is_ascii_whitespace() && bytes[j] != b'>' {
                        j += 1;
                    }
                    (start, j)
                };
                if attr == "style" {
                    scan_css_refs(html, val_start, val_end, &mut out);
                } else if wanted_attrs.contains(&attr.as_str()) {
                    if attr == "srcset" {
                        push_srcset_refs(html, val_start, val_end, &mut out);
                    } else {
                        out.push((val_start, val_end, &html[val_start..val_end]));
                    }
                }
            }
        }
        i = if j < bytes.len() { j + 1 } else { bytes.len() };
        // Scan `<style>` body as CSS, and skip raw `<script>` body so JS strings aren't misread as tags or CSS.
        if tag == "style" {
            let end = find_ascii_case_insensitive(bytes, i, b"</style").unwrap_or(bytes.len());
            scan_css_refs(html, i, end, &mut out);
            i = end;
        } else if tag == "script" {
            i = find_ascii_case_insensitive(bytes, i, b"</script").unwrap_or(bytes.len());
        }
    }
    out
}

fn escape_html(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            _ => out.push(ch),
        }
    }
    out
}

/// Minimal responsive Studio variant page for one generated comp image (`@assets/<sha256>`).
/// Follows viewport width and `prefers-color-scheme` with no extra variant/vote chrome (Studio supplies those).
fn comp_variant_html(name: &str, sentence: &str, asset_key: &str) -> String {
    let title = escape_html(name);
    let caption = if sentence.is_empty() || sentence == name {
        format!("<strong>{title}</strong>")
    } else {
        format!("<strong>{title}</strong> — {}", escape_html(sentence))
    };
    format!(
        "<!doctype html>\n<html lang=\"en\">\n<head>\n<meta charset=\"utf-8\">\n<meta name=\"viewport\" content=\"width=device-width,initial-scale=1\">\n<title>{title}</title>\n<style>\n:root{{color-scheme:light dark;--bg:#f5f4f0;--fg:#171717;--muted:#525252;--border:rgba(0,0,0,.08)}}\n@media(prefers-color-scheme:dark){{:root{{--bg:#141413;--fg:#f5f5f4;--muted:#a8a29e;--border:rgba(255,255,255,.1)}}}}\n*{{box-sizing:border-box}}\nbody{{margin:0;min-height:100vh;background:var(--bg);color:var(--fg);font:16px/1.5 system-ui,-apple-system,sans-serif;display:flex;flex-direction:column;align-items:center;padding:clamp(16px,3vw,32px);gap:16px}}\nfigure{{margin:0;width:min(100%,1440px);display:flex;flex-direction:column;gap:12px}}\nimg{{display:block;width:100%;height:auto;border-radius:10px;border:1px solid var(--border);background:var(--bg)}}\nfigcaption{{font-size:16px;color:var(--muted)}}\nfigcaption strong{{color:var(--fg);font-weight:600}}\n</style>\n</head>\n<body>\n<figure>\n<img src=\"@assets/{asset_key}\" alt=\"{title}\">\n<figcaption>{caption}</figcaption>\n</figure>\n</body>\n</html>\n"
    )
}

/// Extract a bounded, plain-text refusal reason from an `artifact.can` tool reply (`{ "can": false, "why": "..." }`).
pub fn artifact_can_why(reply: &Value) -> Option<String> {
    let result = reply.get("result")?;
    if result.get("isError") == Some(&Value::Bool(true)) {
        return None;
    }
    let text = result.pointer("/content/0/text").and_then(Value::as_str)?;
    let parsed: Value = serde_json::from_str(text).ok()?;
    if parsed.get("can") != Some(&Value::Bool(false)) {
        return None;
    }
    let raw = parsed.get("why").and_then(Value::as_str)?;
    let clean = cut(
        &raw.chars()
            .filter_map(|c| if c.is_whitespace() { Some(' ') } else if c.is_control() { None } else { Some(c) })
            .collect::<String>(),
        200,
    );
    (!clean.is_empty()).then_some(clean)
}

/// Extract `(id, url)` from an `artifact.create` tool reply, parsing `url` and requiring it to match one of the
/// configured Studio origins over HTTPS (or an explicitly configured loopback origin) with no userinfo/credentials.
pub fn artifact_result(reply: &Value, allowed_origins: &[String]) -> Option<(String, String)> {
    let result = reply.get("result")?;
    if result.get("isError") == Some(&Value::Bool(true)) {
        return None;
    }
    let text = result.pointer("/content/0/text").and_then(Value::as_str)?;
    let parsed_json: Value = serde_json::from_str(text).ok()?;
    let id = parsed_json.get("id").and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty())?.to_string();
    let url = parsed_json.get("url").and_then(Value::as_str).map(str::trim).filter(|u| safe_studio_url(u, allowed_origins))?.to_string();
    Some((id, url))
}

fn is_loopback_origin(parsed: &url::Url) -> bool {
    parsed.scheme() == "http" && matches!(parsed.host_str(), Some("127.0.0.1" | "localhost"))
}

fn safe_studio_url(raw: &str, allowed_origins: &[String]) -> bool {
    if raw.len() > 2048
        || !raw.bytes().all(|b| b.is_ascii_graphic() && !matches!(b, b'[' | b']' | b'(' | b')' | b'<' | b'>' | b'"' | b'\'' | b'`' | b'\\'))
    {
        return false;
    }
    let Ok(parsed) = url::Url::parse(raw) else { return false };
    if !parsed.username().is_empty() || parsed.password().is_some() {
        return false;
    }
    if !(parsed.scheme() == "https" || is_loopback_origin(&parsed)) {
        return false;
    }
    if !parsed.path().starts_with('/') {
        return false;
    }
    let origin = parsed.origin().ascii_serialization();
    allowed_origins.iter().any(|allowed| {
        url::Url::parse(allowed)
            .ok()
            .filter(|a| a.username().is_empty() && a.password().is_none() && (a.scheme() == "https" || is_loopback_origin(a)))
            .is_some_and(|a| a.origin().ascii_serialization() == origin)
    })
}

/// Append the Studio interactive preview link to `loop.post`'s `notes`.
pub fn with_studio_link(args: &mut Map<String, Value>, url: &str) {
    let link = format!("[Open interactive preview in Studio]({url})");
    let next = match args.get("notes").and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty()) {
        Some(existing) => format!("{existing}\n\n{link}"),
        None => link,
    };
    args.insert("notes".into(), json!(next));
}

/// Read a late shot strictly beneath an already-pinned payload-folder handle: still a plain file inside the
/// payload's folder, read whole and sent as a webp within the card's box and cap.
#[cfg(test)]
fn landed_in(
    dir: &ConfinedDir,
    rel: &Path,
    named: &str,
    since: std::time::SystemTime,
) -> Result<Picture, String> {
    let opened = match dir.open_file(rel) {
        Ok(f) => f,
        Err(OpenError::NotFound | OpenError::NotDirectory) => return Err(format!("There's no file at {named}.")),
        Err(OpenError::Symlink) => {
            return Err(format!("{named} isn't a plain file inside the payload's folder (a symlink outside the payload's folder can't be sent)."));
        }
        Err(OpenError::NotRegularFile) => {
            return Err(format!("{named} isn't a plain file (a symlink or folder can't be sent)."));
        }
        Err(OpenError::Io(e)) => return Err(format!("Couldn't read {named}: {e}.")),
    };
    landed_opened(opened, named, since)
}

/// Read and fit an already-opened confined handle for a late shot.
pub(crate) fn landed_opened(
    opened: crate::confined::OpenedFile,
    named: &str,
    since: std::time::SystemTime,
) -> Result<Picture, String> {
    if !opened.modified().is_some_and(|at| at >= since) {
        return Err(format!("{named} isn't this round's shot yet."));
    }
    let bytes = opened.read_bytes(named, MAX_SOURCE, "a round's picture is at most 20 MB")?;
    let bytes = fitted(&bytes).ok_or_else(|| format!("{named} isn't a whole picture yet."))?;
    Ok(Picture { bytes, format: "webp", content_type: "image/webp" })
}

/// The largest picture read to be made smaller. A card's own cap is [`MAX_PICTURE`].
const MAX_SOURCE: u64 = 20_000_000;
/// The boxes a picture is fitted into, largest first: the card's own 2560 x 1600 (the service refuses anything wider
/// or taller), then smaller ones of the same shape for a picture still over 1.5 MB.
const BOXES: [(u32, u32); 7] = [(2560, 1600), (2048, 1280), (1600, 1000), (1280, 800), (1024, 640), (800, 500), (640, 400)];

/// Whether a picture is wider or taller than the card takes, read from its header alone. One whose header can't be
/// read is left to the service to judge.
fn over_box(bytes: &[u8]) -> bool {
    let size = image::ImageReader::new(std::io::Cursor::new(bytes)).with_guessed_format().ok().and_then(|r| r.into_dimensions().ok());
    size.is_some_and(|(w, h)| w > BOXES[0].0 || h > BOXES[0].1)
}

/// `bytes` as a lossless webp within the card's caps: at its own size when that fits the card's box and 1.5 MB, else
/// scaled down whole, aspect kept, into the first box that does. None when it can't be read as a picture or nothing fits.
fn fitted(bytes: &[u8]) -> Option<Vec<u8>> {
    // The reader's own limits refuse a file that would decode to more memory than a picture needs.
    let picture = image::ImageReader::new(std::io::Cursor::new(bytes)).with_guessed_format().ok()?.decode().ok()?;
    let (w, h) = (picture.width(), picture.height());
    let encoded = |p: &image::DynamicImage| {
        let mut out = Vec::new();
        let encoder = image::codecs::webp::WebPEncoder::new_lossless(&mut out);
        let done = if p.color().has_alpha() {
            let pixels = p.to_rgba8();
            encoder.encode(&pixels, p.width(), p.height(), image::ExtendedColorType::Rgba8)
        } else {
            let pixels = p.to_rgb8();
            encoder.encode(&pixels, p.width(), p.height(), image::ExtendedColorType::Rgb8)
        };
        done.ok().map(|()| out).filter(|o| o.len() as u64 <= MAX_PICTURE)
    };
    let own = (w <= BOXES[0].0 && h <= BOXES[0].1).then(|| encoded(&picture)).flatten();
    own.or_else(|| {
        BOXES.iter().filter(|(bw, bh)| w > *bw || h > *bh).find_map(|(bw, bh)| encoded(&picture.resize(*bw, *bh, image::imageops::FilterType::Lanczos3)))
    })
}

/// `text` trimmed, on one line, at most `max` characters.
fn cut(text: &str, max: usize) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(max).collect::<String>().trim().to_string()
}

/// The attachment id a look's picture is posted under.
fn attachment(at: usize) -> String {
    format!("look-{}", LETTERS[at].to_ascii_lowercase())
}

/// The card's shape for these looks, as `loop.post` arguments: `interaction` and `attachments`. The service's
/// `looks` kind, one variant per look: Impeccable's own card, answered as a pick is.
pub fn interaction(round: &Round) -> Map<String, Value> {
    let variants: Vec<Value> = round.looks.iter().enumerate()
        .map(|(at, l)| json!({ "id": LETTERS[at], "name": l.name, "note": l.sentence, "image": { "id": attachment(at) } }))
        .collect();
    let attachments: Vec<Value> = round.looks.iter().enumerate()
        .map(|(at, l)| match &l.picture {
            Shot::Ready(p) => json!({ "id": attachment(at), "format": p.format, "bytes": p.bytes.len() }),
            // Declared at the cap (an upper bound the service accepts a smaller picture under) and sent as a webp.
            Shot::Later { .. } => json!({ "id": attachment(at), "format": "webp", "bytes": MAX_PICTURE }),
        })
        .collect();
    let mut args = Map::new();
    args.insert("interaction".into(), json!({ "kind": "looks", "variants": variants }));
    args.insert("attachments".into(), json!(attachments));
    args
}

/// The agent's own `loop.post` arguments with the round's card in place of `round`; Err when it also named a card.
pub fn arguments(mut args: Map<String, Value>, round: &Round) -> Result<Map<String, Value>, String> {
    if args.contains_key("interaction") || args.contains_key("attachments") || args.contains_key("screenshot") || args.contains_key("options") {
        return Err("With round, leave out interaction, attachments, screenshot and options: the round is the card.".into());
    }
    args.remove(FIELD);
    if let (false, Some(title)) = (args.contains_key("title"), &round.title) {
        args.insert("title".into(), json!(title));
    }
    args.remove("kind");
    args.entry("notes").or_insert_with(|| json!(NOTES));
    args.extend(interaction(round));
    Ok(args)
}

/// Where each picture goes, from the service's answer to the post: `(look index, address)` for every look, or Err
/// when the answer names fewer addresses than pictures.
pub fn addresses(sent: &Value, round: &Round) -> Result<Vec<(usize, String)>, String> {
    let listed = sent["attachmentUploads"].as_array().map(Vec::as_slice).unwrap_or_default();
    (0..round.looks.len())
        .map(|at| {
            listed.iter()
                .find(|u| u["id"].as_str() == Some(attachment(at).as_str()))
                .and_then(|u| u["url"].as_str())
                .map(|url| (at, url.to_string()))
                .ok_or_else(|| "Impeccable's answer named no place for a picture. Post again with the same question_key.".to_string())
        })
        .collect()
}

/// Where a round goes when Loop can't take it: the local decision page, with the same payload (`--ready` tells
/// `serve-question` the sketches/pictures already on disk belong to this round, not an earlier one).
pub fn page(path: &str) -> String {
    page_for(path, true)
}

/// The decision page without `--ready`, for a round whose looks haven't all landed.
pub fn page_unready(path: &str) -> String {
    page_for(path, false)
}

fn page_for(path: &str, ready: bool) -> String {
    format!("show this round on the decision page instead: {} serve-question --start{} --payload {}", own_command(), if ready { " --ready" } else { "" }, quoted(path))
}

/// Where a late look's upload stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WatchState {
    Drawing,
    Sent,
    Failed(&'static str),
}

struct WatchedLook {
    dir: std::sync::Arc<ConfinedDir>,
    rel: std::path::PathBuf,
    named: String,
    since: std::time::SystemTime,
    state: WatchState,
}

impl WatchedLook {
    fn has_fresh_file(&self) -> bool {
        self.dir
            .open_file(&self.rel)
            .ok()
            .filter(|opened| opened.len() > 0)
            .and_then(|opened| opened.modified())
            .is_some_and(|at| at >= self.since)
    }
}

/// Deferred Studio publication metadata captured when a post-first (`latePictures`) round starts watching its looks.
#[derive(Clone, Debug)]
pub struct LateStudioSpec {
    pub cwd: std::path::PathBuf,
    pub payload: String,
    pub folder_pin: FolderPin,
    pub expected_look_ids: Vec<String>,
    pub workspace: Option<Value>,
    pub from: Option<Value>,
    pub card_id: Option<String>,
    pub started_as: Option<u64>,
    pub artifact_asset: bool,
    pub has_loop_reply: bool,
}

#[derive(Clone, Debug)]
struct PublishedStudio {
    id: String,
    url: String,
    started_as: Option<u64>,
    workspace: Option<Value>,
    /// Attached to a `loop.answer` reply that hasn't reached the agent yet: no other answer may attach it meanwhile.
    claimed: bool,
}

/// A published Studio artifact one `loop.answer` reply carries: [`Claim::delivered`] once the reply reached the
/// agent, which consumes it. Any other end (the call timed out, the write failed, the session closed with the reply
/// unsent) drops the claim, which leaves the artifact for the next answer.
pub struct Claim {
    watching: std::sync::Arc<Watching>,
    token: Option<u64>,
}

impl Claim {
    pub fn delivered(mut self) {
        if let Some(token) = self.token.take() {
            self.watching.consume_studio_artifact(token);
        }
    }

    pub fn undelivered(self) {}
}

impl Drop for Claim {
    fn drop(&mut self) {
        if let Some(token) = self.token.take() {
            self.watching.release_studio_artifact(token);
        }
    }
}

/// Shared publish claim for eager rounds so a ready re-post never duplicates an in-flight or completed deferred publish.
#[derive(Debug, PartialEq, Eq)]
pub enum EagerStudio {
    /// An artifact already published (or just finished publishing) for this exact round, content, and identity.
    Reuse(u64, String, String),
    /// Caller owns an exclusive in-flight publish token; finish with [`Watching::finish_studio`].
    Publish(u64),
    /// Another publish for this round is still in flight past `settle`; omit the eager Studio link rather than duplicating.
    Skip,
}

enum StudioState {
    None,
    Pending(LateStudioSpec),
    Publishing,
    Done(Option<PublishedStudio>),
}

struct Tracked {
    token: u64,
    card_id: Option<String>,
    question_key: Option<String>,
    payload: String,
    folder_pin: Option<FolderPin>,
    expected_look_ids: Vec<String>,
    content_fingerprint: Option<String>,
    started_as: Option<u64>,
    workspace: Option<Value>,
    looks: Vec<WatchedLook>,
    reported_unscoped: bool,
    studio: StudioState,
}

/// Per-session registry of rounds with late pictures in flight (`card_id` and `question_key` -> per-look state).
/// Updated by `land_one` and consulted by `loop.answer` so a refused PUT, a missing shot, or a 20-minute timeout
/// reaches the agent instead of hanging silently, and late/eager Studio publication share state so a round publishes
/// at most once.
#[derive(Default)]
pub struct Watching {
    inner: std::sync::Mutex<WatchInner>,
    changed: std::sync::Condvar,
}

#[derive(Default)]
struct WatchInner {
    next: u64,
    rounds: Vec<Tracked>,
}

const MAX_COMPLETED_STUDIO: usize = 64;

impl Watching {
    /// Drop any tracked round matching `card_id` or `question_key` (e.g. withdrawal or a superseding watcher).
    pub fn clear(&self, card_id: Option<&str>, question_key: Option<&str>) {
        let mut inner = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        let before = inner.rounds.len();
        inner.rounds.retain(|r| {
            let same_card = card_id.is_some() && r.card_id.as_deref() == card_id;
            let same_key = question_key.is_some() && r.question_key.as_deref() == question_key;
            !(same_card || same_key)
        });
        if inner.rounds.len() != before {
            self.changed.notify_all();
        }
    }

    /// Bind an eager or reused Studio record (`keep_token`) to the posted `card_id` and remove any older tracked
    /// entries for the same `card_id` or `question_key` so subsequent `loop.answer` calls attach the newest artifact.
    pub fn bind_card(&self, keep_token: Option<u64>, card_id: Option<&str>, question_key: Option<&str>) {
        let mut inner = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        let before = inner.rounds.len();
        let mut changed = false;
        if let Some(tok) = keep_token {
            if let Some(entry) = inner.rounds.iter_mut().find(|r| r.token == tok) {
                if let Some(cid) = card_id {
                    entry.card_id = Some(cid.to_string());
                    changed = true;
                }
            }
        }
        inner.rounds.retain(|r| {
            if keep_token == Some(r.token) {
                return true;
            }
            let same_card = card_id.is_some() && r.card_id.as_deref() == card_id;
            let same_key = question_key.is_some() && r.question_key.as_deref() == question_key;
            !(same_card || same_key)
        });
        if changed || inner.rounds.len() != before {
            self.changed.notify_all();
        }
    }

    /// Drop all tracked rounds (e.g. when the MCP session ends), signalling any background watchers to exit.
    pub fn stop(&self) {
        let mut inner = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        if !inner.rounds.is_empty() {
            inner.rounds.clear();
            self.changed.notify_all();
        }
    }

    /// Record a posted round whose late looks are now being watched. Replaces any earlier entry for the same card id
    /// or question key and returns the token this watcher updates under.
    #[cfg(test)]
    pub(crate) fn register(
        &self,
        card_id: Option<String>,
        question_key: Option<String>,
        payload: String,
        dir: std::sync::Arc<ConfinedDir>,
        looks: Vec<(std::path::PathBuf, String, std::time::SystemTime)>,
    ) -> u64 {
        self.register_with_studio(card_id, question_key, payload, dir, looks, None)
    }

    /// Like [`register`], also attaching deferred Studio publication metadata to run once every look has landed.
    pub(crate) fn register_with_studio(
        &self,
        card_id: Option<String>,
        question_key: Option<String>,
        payload: String,
        dir: std::sync::Arc<ConfinedDir>,
        looks: Vec<(std::path::PathBuf, String, std::time::SystemTime)>,
        studio: Option<LateStudioSpec>,
    ) -> u64 {
        let mut inner = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        inner.rounds.retain(|r| {
            let same_card = card_id.is_some() && r.card_id == card_id;
            let same_key = question_key.is_some() && r.question_key == question_key;
            !(same_card || same_key)
        });
        inner.next += 1;
        let token = inner.next;
        let looks = looks
            .into_iter()
            .map(|(rel, named, since)| WatchedLook {
                dir: std::sync::Arc::clone(&dir),
                rel,
                named,
                since,
                state: WatchState::Drawing,
            })
            .collect();
        let (folder_pin, expected_look_ids, started_as, workspace, studio) = match studio {
            Some(spec) => (
                Some(spec.folder_pin.clone()),
                spec.expected_look_ids.clone(),
                spec.started_as,
                spec.workspace.clone(),
                StudioState::Pending(spec),
            ),
            None => (None, Vec::new(), None, None, StudioState::None),
        };
        inner.rounds.push(Tracked {
            token,
            card_id,
            question_key,
            payload,
            folder_pin,
            expected_look_ids,
            content_fingerprint: None,
            started_as,
            workspace,
            looks,
            reported_unscoped: false,
            studio,
        });
        self.changed.notify_all();
        token
    }

    /// Coordinate eager Studio publication with any in-flight or completed deferred/eager publication for the same
    /// `question_key`, payload folder, look ids, content fingerprint, identity, and workspace so a ready re-post reuses
    /// the existing artifact when unchanged, publishes fresh when content changed, and skips rather than duplicating
    /// if another publish is still in flight past `settle`.
    #[allow(clippy::too_many_arguments)]
    pub fn begin_or_reuse_eager(
        &self,
        question_key: Option<&str>,
        payload: &str,
        folder_pin: Option<&FolderPin>,
        look_ids: &[String],
        content_fingerprint: &str,
        started_as: Option<u64>,
        workspace: Option<&Value>,
        settle: std::time::Duration,
    ) -> EagerStudio {
        let mut inner = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        let same_slot = |r: &Tracked| -> bool {
            let Some(qk) = question_key else { return false };
            r.question_key.as_deref() == Some(qk)
                && r.payload == payload
                && r.folder_pin.as_ref() == folder_pin
                && r.expected_look_ids == look_ids
                && r.started_as == started_as
                && r.workspace.as_ref() == workspace
        };
        let deadline = std::time::Instant::now() + settle;
        loop {
            // Every record for the slot, newest first: content published or publishing in an older record (X, then
            // Y, then X again while both publish) is the same content, so it is reused or waited for, never
            // published twice.
            let slots: Vec<usize> = (0..inner.rounds.len()).rev().filter(|&i| same_slot(&inner.rounds[i])).collect();
            let done = slots.iter().copied().find(|&i| {
                matches!(inner.rounds[i].studio, StudioState::Done(Some(_)))
                    && inner.rounds[i].content_fingerprint.as_deref() == Some(content_fingerprint)
            });
            if let Some(pos) = done {
                if let StudioState::Done(Some(pub_art)) = &inner.rounds[pos].studio {
                    return EagerStudio::Reuse(inner.rounds[pos].token, pub_art.id.clone(), pub_art.url.clone());
                }
            }
            // A publish still running with this content in any record, or a deferred one (content not known until
            // it finishes) in the newest record. An older deferred publish is not waited on: newer content has
            // superseded it, and a stalled one must not hold every later repost back.
            let publishing = |i: usize| matches!(inner.rounds[i].studio, StudioState::Publishing);
            let in_flight = slots.iter().any(|&i| publishing(i) && inner.rounds[i].content_fingerprint.as_deref() == Some(content_fingerprint))
                || slots.first().is_some_and(|&i| publishing(i) && inner.rounds[i].content_fingerprint.is_none());
            if in_flight {
                let remaining = deadline.saturating_duration_since(std::time::Instant::now());
                if !remaining.is_zero() {
                    let (guard, _) = self.changed.wait_timeout(inner, remaining).unwrap_or_else(|e| e.into_inner());
                    inner = guard;
                    continue;
                }
                // Another publish is still running past settle: skip rather than creating a duplicate.
                return EagerStudio::Skip;
            }
            // Cancel pending deferred publishes so the eager path publishes once and late watchers don't duplicate.
            for &i in &slots {
                if matches!(inner.rounds[i].studio, StudioState::Pending(_)) {
                    inner.rounds[i].studio = StudioState::None;
                }
            }
            break;
        }
        inner.next += 1;
        let token = inner.next;
        inner.rounds.push(Tracked {
            token,
            card_id: None,
            question_key: question_key.map(str::to_string),
            payload: payload.to_string(),
            folder_pin: folder_pin.cloned(),
            expected_look_ids: look_ids.to_vec(),
            content_fingerprint: Some(content_fingerprint.to_string()),
            started_as,
            workspace: workspace.cloned(),
            looks: Vec::new(),
            reported_unscoped: false,
            studio: StudioState::Publishing,
        });
        self.changed.notify_all();
        EagerStudio::Publish(token)
    }

    /// Whether `token` is still the active entry (not superseded by a re-post).
    pub fn is_active(&self, token: u64) -> bool {
        let inner = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        inner.rounds.iter().any(|r| r.token == token)
    }

    /// Update one look's state, pruning the round once every look has landed (when no deferred Studio publish is owed).
    pub fn mark(&self, token: u64, at: usize, state: WatchState) {
        let _ = self.mark_inner(token, at, state);
    }

    /// Mark one look as `WatchState::Sent`. If this was the final look of the round and deferred Studio publication is
    /// pending, atomically claims it for this thread and returns `Some(spec)`.
    pub fn mark_sent(&self, token: u64, at: usize) -> Option<LateStudioSpec> {
        self.mark_inner(token, at, WatchState::Sent)
    }

    fn mark_inner(&self, token: u64, at: usize, state: WatchState) -> Option<LateStudioSpec> {
        let mut inner = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        let pos = inner.rounds.iter().position(|r| r.token == token)?;
        let look = inner.rounds[pos].looks.get_mut(at)?;
        look.state = state;
        let mut claimed = None;
        if inner.rounds[pos].looks.iter().all(|l| l.state == WatchState::Sent) {
            if matches!(inner.rounds[pos].studio, StudioState::Pending(_)) {
                if let StudioState::Pending(spec) = std::mem::replace(&mut inner.rounds[pos].studio, StudioState::Publishing) {
                    claimed = Some(spec);
                }
            } else if matches!(inner.rounds[pos].studio, StudioState::None) {
                inner.rounds.remove(pos);
            }
        }
        self.changed.notify_all();
        claimed
    }

    /// Record the outcome of Studio publication for `token`, retaining identity, workspace, and content fingerprint
    /// when published and pruning the entry when nothing was published.
    pub fn finish_studio(&self, token: u64, artifact: Option<(String, String)>, content_fingerprint: Option<String>) {
        let mut inner = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(pos) = inner.rounds.iter().position(|r| r.token == token) {
            match artifact {
                Some((id, url)) => {
                    let started_as = inner.rounds[pos].started_as;
                    let workspace = inner.rounds[pos].workspace.clone();
                    if let Some(fp) = content_fingerprint {
                        inner.rounds[pos].content_fingerprint = Some(fp);
                    }
                    inner.rounds[pos].studio =
                        StudioState::Done(Some(PublishedStudio { id, url, started_as, workspace, claimed: false }));
                    let completed = inner.rounds.iter().filter(|r| matches!(r.studio, StudioState::Done(_))).count();
                    if completed > MAX_COMPLETED_STUDIO {
                        if let Some(old) = inner.rounds.iter().position(|r| matches!(r.studio, StudioState::Done(_))) {
                            inner.rounds.remove(old);
                        }
                    }
                }
                None => {
                    inner.rounds.remove(pos);
                }
            }
            self.changed.notify_all();
        }
    }

    /// Claim the published Studio artifact `(token, id, url)` for a scoped `loop.answer` matching `card_id` or
    /// `question_key` under `current_login` and exact `workspace` equality, waiting up to `settle` if publication is
    /// currently in flight. The claim is atomic: until it is consumed ([`consume_studio_artifact`], once the reply
    /// carrying it reached the agent) or released ([`release_studio_artifact`]), no other answer gets it.
    /// Never matches an unscoped `(None, None)` call, mismatched workspace, or different identity.
    pub fn claim_studio_artifact(
        &self,
        card_id: Option<&str>,
        question_key: Option<&str>,
        workspace: Option<&Value>,
        current_login: Option<u64>,
        settle: std::time::Duration,
    ) -> Option<(u64, String, String)> {
        if card_id.is_none() && question_key.is_none() {
            return None;
        }
        let mut inner = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        let matches_target = |r: &Tracked| -> bool {
            let studio_relevant = matches!(r.studio, StudioState::Publishing | StudioState::Done(Some(_)));
            if !studio_relevant || r.started_as != current_login || r.workspace.as_ref() != workspace {
                return false;
            }
            match (card_id, question_key) {
                (Some(id), _) => r.card_id.as_deref() == Some(id),
                (None, Some(qk)) => r.question_key.as_deref() == Some(qk),
                (None, None) => false,
            }
        };
        let token = inner.rounds.iter().rev().find(|r| matches_target(r)).map(|r| r.token)?;
        let deadline = std::time::Instant::now() + settle;
        loop {
            let pos = inner.rounds.iter().position(|r| r.token == token)?;
            match &mut inner.rounds[pos].studio {
                StudioState::Done(Some(pub_art)) => {
                    if pub_art.claimed || pub_art.started_as != current_login || pub_art.workspace.as_ref() != workspace {
                        return None;
                    }
                    pub_art.claimed = true;
                    return Some((token, pub_art.id.clone(), pub_art.url.clone()));
                }
                StudioState::Done(None) | StudioState::None | StudioState::Pending(_) => return None,
                StudioState::Publishing => {
                    let remaining = deadline.saturating_duration_since(std::time::Instant::now());
                    if remaining.is_zero() {
                        return None;
                    }
                    let (guard, _) = self.changed.wait_timeout(inner, remaining).unwrap_or_else(|e| e.into_inner());
                    inner = guard;
                }
            }
        }
    }

    /// Remove a completed Studio artifact entry once its `(id, url)` has been attached to a successful `loop.answer`.
    pub fn consume_studio_artifact(&self, token: u64) {
        let mut inner = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(pos) = inner.rounds.iter().position(|r| r.token == token && matches!(r.studio, StudioState::Done(Some(_)))) {
            inner.rounds.remove(pos);
            self.changed.notify_all();
        }
    }

    /// [`claim_studio_artifact`] as a [`Claim`] that settles itself with the reply's delivery.
    pub fn claim(
        self: &std::sync::Arc<Self>,
        card_id: Option<&str>,
        question_key: Option<&str>,
        workspace: Option<&Value>,
        current_login: Option<u64>,
        settle: std::time::Duration,
    ) -> Option<(Claim, String, String)> {
        let (token, id, url) = self.claim_studio_artifact(card_id, question_key, workspace, current_login, settle)?;
        Some((Claim { watching: self.clone(), token: Some(token) }, id, url))
    }

    /// Give a claimed Studio artifact back when the reply carrying it never reached the agent, so the next
    /// `loop.answer` attaches it.
    pub fn release_studio_artifact(&self, token: u64) {
        let mut inner = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(r) = inner.rounds.iter_mut().find(|r| r.token == token) {
            if let StudioState::Done(Some(pub_art)) = &mut r.studio {
                pub_art.claimed = false;
                self.changed.notify_all();
            }
        }
    }

    /// A deferred publish in flight for a slot, its content not known until it finishes (what a late-picture round's
    /// final shot starts).
    #[cfg(test)]
    fn deferred_publishing_for_test(&self, question_key: &str, payload: &str, look_ids: &[String], started_as: Option<u64>) -> u64 {
        let mut inner = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        inner.next += 1;
        let token = inner.next;
        inner.rounds.push(Tracked {
            token,
            card_id: None,
            question_key: Some(question_key.into()),
            payload: payload.into(),
            folder_pin: None,
            expected_look_ids: look_ids.to_vec(),
            content_fingerprint: None,
            started_as,
            workspace: None,
            looks: Vec::new(),
            reported_unscoped: false,
            studio: StudioState::Publishing,
        });
        token
    }

    /// A newer finished-but-empty record for the slot with known content (a later post of other content).
    #[cfg(test)]
    fn mark_newer_for_test(&self, question_key: &str, payload: &str, look_ids: &[String], started_as: Option<u64>, fp: &str) {
        let token = self.deferred_publishing_for_test(question_key, payload, look_ids, started_as);
        let mut inner = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(r) = inner.rounds.iter_mut().find(|r| r.token == token) {
            r.content_fingerprint = Some(fp.into());
            r.studio = StudioState::None;
        }
    }

    /// Mark one look as timed out if it is still drawing when its watcher's budget expires.
    pub fn timeout_look(&self, token: u64, at: usize) {
        let mut inner = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(round) = inner.rounds.iter_mut().find(|r| r.token == token) {
            if let Some(look) = round.looks.get_mut(at) {
                if look.state == WatchState::Drawing {
                    look.state = WatchState::Failed("shot never arrived");
                    self.changed.notify_all();
                }
            }
        }
    }

    /// Check whether a `loop.answer` call matches a tracked round with unlanded looks. If every remaining `Drawing`
    /// look already has a fresh file on disk (the agent just finished shooting and `land_each` is mid-upload), waits
    /// up to `settle` for `land_each` to finish or fail before reporting. Returns `None` when every look is `Sent` or
    /// the call does not target a tracked round.
    pub fn outstanding(&self, card_id: Option<&str>, question_key: Option<&str>, settle: std::time::Duration) -> Option<String> {
        let mut inner = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        let unscoped = card_id.is_none() && question_key.is_none();
        let token = match (card_id, question_key) {
            (Some(id), _) => inner.rounds.iter().rev().find(|r| r.card_id.as_deref() == Some(id)).map(|r| r.token),
            (None, Some(qk)) => inner.rounds.iter().rev().find(|r| r.question_key.as_deref() == Some(qk)).map(|r| r.token),
            (None, None) => inner.rounds.iter().rev().find(|r| {
                r.looks.iter().any(|l| l.state == WatchState::Drawing)
                    || (!r.reported_unscoped && r.looks.iter().any(|l| l.state != WatchState::Sent))
            }).map(|r| r.token),
        }?;
        let deadline = std::time::Instant::now() + settle;
        loop {
            let Some(round) = inner.rounds.iter().find(|r| r.token == token) else { return None };
            if round.looks.iter().all(|l| l.state == WatchState::Sent) {
                return None;
            }
            if round.looks.iter().any(|l| matches!(l.state, WatchState::Failed(_))) {
                break;
            }
            let all_fresh = round
                .looks
                .iter()
                .filter(|l| l.state == WatchState::Drawing)
                .all(WatchedLook::has_fresh_file);
            let remaining = deadline.saturating_duration_since(std::time::Instant::now());
            if !all_fresh || remaining.is_zero() {
                break;
            }
            let (guard, _) = self.changed.wait_timeout(inner, remaining).unwrap_or_else(|e| e.into_inner());
            inner = guard;
        }
        let round = inner.rounds.iter_mut().find(|r| r.token == token)?;
        let unlanded: Vec<String> = round.looks.iter().filter_map(|l| match l.state {
            WatchState::Sent => None,
            WatchState::Drawing => Some(format!("{} (still drawing)", l.named)),
            WatchState::Failed(why) => Some(format!("{} ({why})", l.named)),
        }).collect();
        if unlanded.is_empty() {
            return None;
        }
        if unscoped && !round.looks.iter().any(|l| l.state == WatchState::Drawing) {
            round.reported_unscoped = true;
        }
        let re_post = match round.question_key.as_deref() {
            Some(qk) => format!("post again with the same question_key ({qk})"),
            None => "post again with the same question_key".to_string(),
        };
        // Keep `--ready` when every look is already finished on disk (either uploaded or a valid fresh shot whose
        // upload failed) so the decision page shows finished sketches instead of drawing placeholders. Omit `--ready`
        // whenever any look is still drawing, missing, stale, or unreadable.
        let all_on_disk = round.looks.iter().all(|l| match l.state {
            WatchState::Sent => true,
            WatchState::Failed("upload failed") => l.has_fresh_file(),
            WatchState::Drawing | WatchState::Failed(_) => false,
        });
        let fallback = if all_on_disk {
            page(&round.payload)
        } else {
            page_unready(&round.payload)
        };
        Some(format!(
            "Not every look reached this card ({}). Shoot any missing sketch to that path, or {re_post}, or {fallback}.",
            unlanded.join(", "),
        ))
    }
}

/// This engine as a command the agent can paste: the running binary itself, so a skill-only install with no
/// `impeccable` on its PATH gets one that works, at the same version.
fn own_command() -> String {
    std::env::current_exe().ok().map(|p| command_for(&p.to_string_lossy(), cfg!(windows))).unwrap_or_else(|| "impeccable".into())
}

/// The engine's path as a command. On Windows its backslashes become forward slashes, which every shell there runs,
/// so an ordinary path needs no quotes; one with a space is PowerShell's call form (`& '...'`), since a quoted path
/// alone is a string there, not a command.
fn command_for(path: &str, windows: bool) -> String {
    let path = if windows { path.replace('\\', "/") } else { path.to_string() };
    let word = quoted_for(&path, windows);
    if windows && word.starts_with('\'') { format!("& {word}") } else { word }
}

/// `s` as one shell word: left as it is when plain, else quoted (a path with a space stays one argument).
fn quoted(s: &str) -> String {
    quoted_for(s, cfg!(windows))
}

fn quoted_for(s: &str, windows: bool) -> String {
    if !s.is_empty() && s.chars().all(|c| c.is_ascii_alphanumeric() || "/._-+:@=".contains(c)) {
        s.to_string()
    } else if windows {
        // PowerShell's literal quotes: an apostrophe inside is doubled.
        format!("'{}'", s.replace('\'', "''"))
    } else {
        format!("'{}'", s.replace('\'', "'\\''"))
    }
}

/// Whether the service's answer to the post says the person's Loop is closed.
pub fn closed(sent: &Value) -> bool {
    sent.pointer("/loop/connected") == Some(&Value::Bool(false))
}

/// The service refused the post. A refusal no second post can fix (a full space, pictures a personal space can't keep
/// yet, a plan without Loop, a limit reached) gets its own line and then where the round goes instead, so the person
/// still has pictures to choose from and not a list of words. Any other refusal (no workspace named, a question_key
/// another session holds) is the agent's to fix and post again, and is passed on as it came.
pub fn refused(reply: Value, round: &Round, path: &str) -> Value {
    refused_with_artifact(reply, round, path, None)
}

/// Like [`refused`], preferring a live Studio artifact when one was already published for this round.
pub fn refused_with_artifact(mut reply: Value, round: &Round, path: &str, artifact: Option<(&str, &str)>) -> Value {
    let kind = reply.pointer("/result/structuredContent/kind").and_then(Value::as_str);
    let reason = reply.pointer("/result/structuredContent/reason").and_then(Value::as_str);
    if !(matches!(kind, Some("plan" | "limit")) || matches!(reason, Some("personal-space" | "storage-full" | "pictures-soon"))) {
        return reply;
    }
    if let Some(content) = reply.pointer_mut("/result/content").and_then(Value::as_array_mut) {
        let text = match artifact {
            Some((id, url)) => format!(
                "Loop can't take this round here, so share the live interactive Studio preview instead ({url}, artifact id {id}; read picks with artifact.votes, or in chat). Only if Studio isn't usable, {}.",
                round.page(path)
            ),
            None => format!("Loop can't take this round here: {}.", round.page(path)),
        };
        content.push(json!({ "type": "text", "text": text }));
    }
    reply
}

/// Studio context used when shaping the agent's next step on a closed Loop.
#[derive(Clone, Copy, Default)]
pub struct ClosedFallback<'a> {
    pub artifact: Option<(&'a str, &'a str)>,
    pub can_create_artifact: bool,
    pub artifact_can_why: Option<&'a str>,
}

/// What the agent reads once the card is up: the service's own answer without the upload addresses, and which letter
/// is which look, so a pick of `B` names a card id.
pub fn done(sent: Value, round: &Round, path: &str) -> Value {
    done_with_fallback(sent, round, path, ClosedFallback::default())
}

/// As [`done`], also carrying the published Studio artifact `{id, url}` when one was created for this round.
pub fn done_with_artifact(sent: Value, round: &Round, path: &str, artifact: Option<(&str, &str)>) -> Value {
    done_with_fallback(sent, round, path, ClosedFallback { artifact, ..ClosedFallback::default() })
}

/// As [`done_with_artifact`], preferring Studio over the local decision page when Loop is closed and surfacing any
/// plain-English `artifact.can` reason when Studio is unavailable.
pub fn done_with_fallback(mut sent: Value, round: &Round, path: &str, fb: ClosedFallback<'_>) -> Value {
    let shut = closed(&sent);
    if let Some(o) = sent.as_object_mut() {
        for key in ["attachmentUploads", "thumbnailUpload", "upload"] {
            o.remove(key);
        }
        // The service's own next step for a closed Loop is to ask in the reply. Prefer a live Studio artifact when
        // available (works in sandboxed harnesses where local servers fail), falling back to the decision page.
        if shut {
            let next = if let Some((id, url)) = fb.artifact {
                format!(
                    "Loop is closed, so this card won't reach them. Share the live interactive Studio preview instead ({url}, artifact id {id}): the person can inspect all looks and vote there (read picks with artifact.votes, or take their choice in chat). Withdraw this Loop card. Only if Studio isn't usable, {}.",
                    round.page(path)
                )
            } else if fb.can_create_artifact && round.drawing() {
                format!(
                    "Loop is closed, so this card won't reach them. Withdraw this card, finish writing each sketch (or generating each comp), then publish them as one multi-variant Studio artifact with artifact.create (pick votes) and share its URL so the person can inspect and vote (read picks with artifact.votes, or in chat). Only if Studio isn't usable, {}.",
                    round.page(path)
                )
            } else if let Some(why) = fb.artifact_can_why {
                format!(
                    "Loop is closed (Studio artifacts unavailable: {why}), so this card won't reach them: {}. Then withdraw this card.",
                    round.page(path)
                )
            } else {
                format!("Loop is closed, so this card won't reach them: {}. Then withdraw this card.", round.page(path))
            };
            o["loop"]["next"] = json!(next);
        }
        let looks: Map<String, Value> = round.looks.iter().enumerate().map(|(at, l)| (LETTERS[at].to_string(), json!(l.id))).collect();
        o.insert("looks".into(), Value::Object(looks));
        if let Some((id, url)) = fb.artifact {
            o.insert("artifact".into(), json!({ "id": id, "url": url }));
        }
    }
    json!({ "content": [{ "type": "text", "text": sent.to_string() }] })
}

/// Attach `{ "id", "url" }` to a successful `loop.answer` reply's JSON body when a deferred Studio artifact published
/// for the round. Returns `true` only when the reply was a non-error result and the attachment succeeded.
pub fn attach_artifact_to_reply(reply: &mut Value, id: &str, url: &str) -> bool {
    if reply.get("result").is_none() || reply.pointer("/result/isError") == Some(&Value::Bool(true)) {
        return false;
    }
    let Some(content) = reply.pointer_mut("/result/content").and_then(Value::as_array_mut) else {
        return false;
    };
    if let Some(first) = content.first_mut() {
        if let Some(text) = first.get("text").and_then(Value::as_str) {
            if let Ok(mut parsed) = serde_json::from_str::<Value>(text) {
                if let Some(obj) = parsed.as_object_mut() {
                    obj.entry("artifact").or_insert_with(|| json!({ "id": id, "url": url }));
                    first["text"] = json!(parsed.to_string());
                    return true;
                }
            }
        }
    }
    content.push(json!({ "type": "text", "text": json!({ "artifact": { "id": id, "url": url } }).to_string() }));
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    fn folder(name: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("impeccable-round-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("round")).unwrap();
        dir
    }

    fn ready(shot: &Shot) -> &Picture {
        match shot {
            Shot::Ready(p) => p,
            Shot::Later { named, .. } => panic!("{named} isn't read yet"),
        }
    }

    #[test]
    fn a_look_not_shot_yet_posts_at_the_cap_and_is_fitted_when_it_lands() {
        // Catches (REN-3105, measured): the card waiting on every shot before posting, about 130 s after the local
        // page shows its first picture; and a late shot sent as it is, past the card's box.
        let dir = folder("later");
        std::fs::write(dir.join("round/a.png"), b"picture").unwrap();
        let look = |id: &str, picture: &str| json!({ "id": id, "label": id, "picture": picture });
        payload(&dir, json!({ "options": [look("a", "round/a.png"), look("b", "b/1440x900.png"), look("c", "round/c/1440x900.png")] }));
        let round = read(&dir, "round/payload.json", true).unwrap();
        let root = dir.join("round").canonicalize().unwrap();
        for (at, expected_rel, expected_named) in [(1, "b/1440x900.png", "round/b/1440x900.png"), (2, "c/1440x900.png", "round/c/1440x900.png")] {
            let Shot::Later { file, named: n, root: r, .. } = &round.looks[at].picture else { panic!("{expected_named} read too early") };
            assert_eq!((file.strip_prefix(&root).unwrap(), n.as_str(), r), (Path::new(expected_rel), expected_named, &root));
        }
        assert!(round.drawing());
        assert!(!round.page("round/payload.json").contains("--ready"));
        let note = drawing(&round.later_names());
        assert!(note.contains("round/b/1440x900.png") && note.contains("round/c/1440x900.png"), "{note}");
        let card = interaction(&round);
        assert_eq!(card["attachments"][0], json!({ "id": "look-a", "format": "png", "bytes": 7 }));
        assert_eq!(card["attachments"][1], json!({ "id": "look-b", "format": "webp", "bytes": MAX_PICTURE }));
        // Its shot lands later: a Retina capture, sent as a webp inside the box.
        let Shot::Later { file, named, root, since } = &round.looks[1].picture else { unreachable!() };
        let pinned = ConfinedDir::open_exact(root).unwrap();
        let rel = file.strip_prefix(root).unwrap();
        assert!(landed_in(&pinned, rel, named, *since).is_err(), "nothing there yet");
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        image::RgbImage::from_pixel(2880, 1800, image::Rgb([240, 236, 228])).save(file).unwrap();
        let sent = landed_in(&pinned, rel, named, *since).unwrap();
        let seen = image::load_from_memory(&sent.bytes).unwrap();
        assert_eq!((sent.format, seen.width(), seen.height()), ("webp", 2560, 1600));
        assert!(sent.bytes.len() as u64 <= MAX_PICTURE);
        // A later picture with a `./` prefix still resolves inside the payload's folder.
        payload(&dir, json!({ "options": [look("a", "round/a.png"), look("e", "./e/1440x900.png"), look("c", "./round/c/1440x900.png")] }));
        let dot_round = read(&dir, "round/payload.json", true).unwrap();
        assert_eq!(dot_round.later_names(), ["round/e/1440x900.png", "round/c/1440x900.png"]);
        // A later picture with a way up is refused before anything posts.
        payload(&dir, json!({ "options": [look("a", "round/a.png"), look("b", "../b.png")] }));
        assert!(read(&dir, "round/payload.json", true).unwrap_err().contains("outside the payload's folder"));
        #[cfg(unix)]
        {
            // A folder made later as a link out never lands.
            std::fs::create_dir_all(dir.join("elsewhere")).unwrap();
            image::RgbImage::from_pixel(10, 10, image::Rgb([0, 0, 0])).save(dir.join("elsewhere/1440x900.png")).unwrap();
            payload(&dir, json!({ "options": [look("a", "round/a.png"), look("d", "d/1440x900.png")] }));
            let round = read(&dir, "round/payload.json", true).unwrap();
            std::os::unix::fs::symlink(dir.join("elsewhere"), dir.join("round/d")).unwrap();
            let Shot::Later { file, named, root, since } = &round.looks[1].picture else { unreachable!() };
            let pinned = ConfinedDir::open_exact(root).unwrap();
            let rel = file.strip_prefix(root).unwrap();
            assert!(landed_in(&pinned, rel, named, *since).unwrap_err().contains("outside"));
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_picture_older_than_the_payload_is_stale_in_late_mode_and_ready_in_shoot_first_mode() {
        // Catches: a re-roll uploading the previous round's shot (e.g. canon/1440x900.png) in post-first mode,
        // and shoot-first mode falsely treating shots written before payload.json as stale.
        let dir = folder("stale");
        let old = dir.join("round/canon.png");
        image::RgbImage::from_pixel(40, 40, image::Rgb([10, 20, 30])).save(&old).unwrap();
        let earlier = std::time::SystemTime::now() - std::time::Duration::from_secs(60);
        std::fs::OpenOptions::new().write(true).open(&old).unwrap().set_modified(earlier).unwrap();
        // Payload written NOW (newer than canon.png).
        let look = |id: &str, picture: &str| json!({ "id": id, "label": id, "picture": picture });
        std::fs::write(dir.join("round/payload.json"), json!({ "options": [look("a", "round/canon.png"), look("b", "round/canon.png")] }).to_string()).unwrap();

        // Shoot-first mode (`late == false`): existing file is Ready even though older than payload.json.
        let shoot_first = read(&dir, "round/payload.json", false).unwrap();
        assert!(!shoot_first.drawing());

        // Post-first mode (`late == true`): older file is treated as Later and landed_in() refuses until overwritten.
        let post_first = read(&dir, "round/payload.json", true).unwrap();
        assert!(post_first.drawing());
        let Shot::Later { file, named, root, since } = &post_first.looks[0].picture else { panic!("expected stale shot to be Later") };
        let pinned = ConfinedDir::open_exact(root).unwrap();
        let rel = file.strip_prefix(root).unwrap();
        assert!(landed_in(&pinned, rel, named, *since).unwrap_err().contains("this round's shot yet"));
        image::RgbImage::from_pixel(80, 50, image::Rgb([200, 100, 50])).save(file).unwrap();
        let fresh = landed_in(&pinned, rel, named, *since).unwrap();
        let seen = image::load_from_memory(&fresh.bytes).unwrap();
        assert_eq!((seen.width(), seen.height()), (80, 50));

        // Security: an older file outside the payload folder or a symlink must still be refused, never treated as Later.
        let secret = dir.join("secret.png");
        std::fs::write(&secret, b"secret").unwrap();
        std::fs::OpenOptions::new().write(true).open(&secret).unwrap().set_modified(earlier).unwrap();
        std::fs::write(dir.join("round/payload.json"), json!({ "options": [look("a", "round/canon.png"), look("b", "secret.png")] }).to_string()).unwrap();
        assert!(read(&dir, "round/payload.json", true).unwrap_err().contains("outside the payload's folder"));
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(&secret, dir.join("round/stale-link.png")).unwrap();
            std::fs::write(dir.join("round/payload.json"), json!({ "options": [look("a", "round/canon.png"), look("b", "round/stale-link.png")] }).to_string()).unwrap();
            assert!(read(&dir, "round/payload.json", true).unwrap_err().contains("outside the payload's folder"));
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn property_gates_post_first_description_on_late_pictures() {
        let off = property(false)["description"].as_str().unwrap().to_string();
        let on = property(true)["description"].as_str().unwrap().to_string();
        assert!(off.contains("First shoot each sketch") && !off.contains("before any sketch is shot"), "{off}");
        assert!(on.contains("before any sketch is shot") && !on.contains("First shoot each sketch"), "{on}");
    }

    fn payload(dir: &Path, cards: Value) {
        let file = dir.join("round/payload.json");
        std::fs::write(&file, cards.to_string()).unwrap();
        // Backdate the payload so pre-existing pictures written before it count as this round's shots.
        let older = std::time::SystemTime::now() - std::time::Duration::from_secs(60);
        std::fs::OpenOptions::new().write(true).open(&file).unwrap().set_modified(older).unwrap();
    }

    #[test]
    fn reads_the_drawn_looks_in_order_with_the_usual_last() {
        let dir = folder("reads");
        for name in ["a.png", "b.webp", "c.png"] {
            std::fs::write(dir.join("round").join(name), b"picture").unwrap();
        }
        payload(&dir, json!({ "title": "Pick a look", "options": [
            { "id": "assigned", "label": "Tin label", "thesis": "Like the label on a tin.", "picture": "round/a.png" },
            { "id": "gone", "label": "Declined", "verdict": "declined" },
            { "id": "zine", "label": " Photocopied\n zine ", "body": "Loud.", "picture": "round/b.webp" } ],
            "canonCard": { "label": "The usual", "picture": "round/c.png" } }));
        let round = read(&dir, "round/payload.json", true).unwrap();
        let seen: Vec<(&str, &str, &str, &str)> = round.looks.iter().map(|l| (l.id.as_str(), l.name.as_str(), l.sentence.as_str(), ready(&l.picture).format)).collect();
        assert_eq!(seen, [("assigned", "Tin label", "Like the label on a tin.", "png"), ("zine", "Photocopied zine", "Loud.", "webp"), ("canon", "The usual", "The usual", "png")]);
        let card = interaction(&round);
        assert_eq!(card["interaction"]["variants"][1], json!({ "id": "B", "name": "Photocopied zine", "note": "Loud.", "image": { "id": "look-b" } }));
        assert_eq!(card["attachments"][2], json!({ "id": "look-c", "format": "png", "bytes": 7 }));
        let _ = std::fs::remove_dir_all(&dir);
    }

    // Catches a round used to read a file from anywhere on the machine: every picture sits in the payload's folder.
    #[test]
    fn a_picture_outside_the_payloads_folder_is_refused() {
        let dir = folder("outside");
        std::fs::write(dir.join("round/a.png"), b"picture").unwrap();
        std::fs::write(dir.join("secret.png"), b"not a look").unwrap();
        let with = |second: &str| {
            payload(&dir, json!({ "options": [{ "id": "a", "label": "A", "picture": "round/a.png" }, { "id": "b", "label": "B", "picture": second }] }));
            read(&dir, "round/payload.json", true).map(|_| ()).unwrap_err()
        };
        assert!(with("round/../secret.png").contains("outside the payload's folder"));
        assert!(with("secret.png").contains("outside the payload's folder"));
        assert!(with(dir.join("secret.png").to_str().unwrap()).contains("outside the payload's folder"));
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(dir.join("secret.png"), dir.join("round/link.png")).unwrap();
            assert!(with("round/link.png").contains("outside the payload's folder"));
            std::fs::create_dir_all(dir.join("elsewhere")).unwrap();
            std::fs::write(dir.join("elsewhere/c.png"), b"picture").unwrap();
            std::os::unix::fs::symlink(dir.join("elsewhere"), dir.join("round/linked")).unwrap();
            assert!(with("round/linked/c.png").contains("outside the payload's folder"));
            // A link that stays inside the folder is still not a plain file.
            std::os::unix::fs::symlink(dir.join("round/a.png"), dir.join("round/again.png")).unwrap();
            assert!(with("round/again.png").contains("symlink"));
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    // Catches a payload placed outside the project (security read on #1928): with `~/round.json` an agent could
    // send any picture under the home folder.
    #[test]
    fn a_payload_outside_the_working_folder_is_refused() {
        let dir = folder("payload-outside");
        std::fs::create_dir_all(dir.join("project")).unwrap();
        std::fs::write(dir.join("round/a.png"), b"picture").unwrap();
        payload(&dir, json!({ "options": [{ "id": "a", "label": "A", "picture": "round/a.png" }, { "id": "b", "label": "B", "picture": "round/a.png" }] }));
        let project = dir.join("project");
        for named in ["../round/payload.json".to_string(), dir.join("round/payload.json").to_str().unwrap().to_string()] {
            assert!(read(&project, &named, true).unwrap_err().contains("outside your working folder"), "{named}");
        }
        // A full path is refused even to a file inside, and so is a link in the project that leads out.
        assert!(read(&dir, dir.join("round/payload.json").to_str().unwrap(), true).unwrap_err().contains("outside your working folder"));
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(dir.join("round"), project.join("linked")).unwrap();
            assert!(read(&project, "linked/payload.json", true).unwrap_err().contains("outside your working folder"));
        }
        assert!(read(&dir, "round/payload.json", true).is_ok());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn refuses_what_a_card_cant_show() {
        let dir = folder("refuses");
        std::fs::write(dir.join("round/a.png"), b"picture").unwrap();
        std::fs::write(dir.join("round/a.html"), b"<p>").unwrap();
        std::fs::write(dir.join("round/big.png"), vec![0u8; MAX_PICTURE as usize + 1]).unwrap();
        let look = |picture: Value| json!({ "id": "a", "label": "A", "picture": picture });
        let said = |cards: Value| {
            payload(&dir, cards);
            read(&dir, "round/payload.json", true).map(|_| ()).unwrap_err()
        };
        assert!(said(json!({ "options": [look(json!("round/a.png"))] })).contains("2 to 4"));
        assert!(said(json!({ "options": [look(json!("round/a.png")), look(Value::Null)] })).contains("needs a picture"));
        assert!(said(json!({ "options": [look(json!("round/a.png")), look(json!("round/a.html"))] })).contains("isn't a png or webp"));
        assert!(said(json!({ "options": [look(json!("round/a.png")), look(json!("round/big.png"))] })).contains("1.5 MB"));
        assert!(read(&dir, "round/none.json", true).unwrap_err().contains("no file"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_picture_over_the_cap_is_sent_smaller_and_whole() {
        // Catches (REN-3203): a generated picture of two or three megabytes refusing the round, or sent cut or stretched.
        let dir = folder("fits");
        // Noise compresses to nothing, as a generated picture's grain does not: over the cap at its own size.
        let mut seed = 7u32;
        let noise = image::RgbImage::from_fn(1000, 625, |_, _| {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            image::Rgb([(seed >> 24) as u8, (seed >> 16) as u8, (seed >> 8) as u8])
        });
        noise.save(dir.join("round/big.png")).unwrap();
        assert!(std::fs::metadata(dir.join("round/big.png")).unwrap().len() > MAX_PICTURE);
        std::fs::write(dir.join("round/small.png"), b"picture").unwrap();
        let look = |picture: &str| json!({ "id": picture, "label": "n", "picture": picture });
        payload(&dir, json!({ "options": [look("round/big.png"), look("round/small.png")] }));
        let round = read(&dir, "round/payload.json", true).unwrap();
        let sent = ready(&round.looks[0].picture);
        assert!(sent.bytes.len() as u64 <= MAX_PICTURE && (sent.format, sent.content_type) == ("webp", "image/webp"));
        let seen = image::load_from_memory(&sent.bytes).unwrap();
        assert_eq!((seen.width() * 10 / seen.height(), seen.width() < 1000), (16, true), "{}x{}", seen.width(), seen.height());
        // One that already fits is sent as it is, byte for byte.
        assert_eq!((ready(&round.looks[1].picture).bytes.as_slice(), ready(&round.looks[1].picture).format), (b"picture".as_slice(), "png"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_decision_page_command_runs_as_pasted() {
        // Catches: a fallback that names `impeccable` (not on a skill-only install's PATH), or splits a payload path
        // with a space into two arguments.
        let said = page("design rounds/payload.json");
        assert!(said.contains(&own_command()) && said.ends_with("--payload 'design rounds/payload.json'"), "{said}");
        assert!(page("r/payload.json").ends_with("--payload r/payload.json"));
        // On Windows: forward slashes and no quotes for an ordinary path, PowerShell's call form for one with a space.
        assert_eq!(command_for(r"C:\Users\ada\.impeccable\bin\impeccable.exe", true), "C:/Users/ada/.impeccable/bin/impeccable.exe");
        assert_eq!(command_for(r"C:\Users\Ada Lovelace\impeccable.exe", true), "& 'C:/Users/Ada Lovelace/impeccable.exe'");
        assert_eq!(command_for("/Users/ada/my bin/impeccable", false), "'/Users/ada/my bin/impeccable'");
    }

    #[test]
    fn a_retina_shot_is_fitted_to_the_cards_box() {
        // Catches: a 2880 x 1800 capture (a 1440-wide page at 2x) under 1.5 MB sent as it is, which the card refuses
        // with a 400 for being wider than 2560 or taller than 1600.
        let dir = folder("retina");
        image::RgbImage::from_pixel(2880, 1800, image::Rgb([240, 236, 228])).save(dir.join("round/retina.png")).unwrap();
        assert!(std::fs::metadata(dir.join("round/retina.png")).unwrap().len() <= MAX_PICTURE);
        // A tall full-page shot is fitted by its height.
        image::RgbImage::from_pixel(1440, 4000, image::Rgb([20, 20, 20])).save(dir.join("round/tall.png")).unwrap();
        let look = |picture: &str| json!({ "id": picture, "label": "n", "picture": picture });
        payload(&dir, json!({ "options": [look("round/retina.png"), look("round/tall.png")] }));
        let round = read(&dir, "round/payload.json", true).unwrap();
        let size = |i: usize| {
            let sent = ready(&round.looks[i].picture);
            assert!(sent.bytes.len() as u64 <= MAX_PICTURE && sent.format == "webp");
            let seen = image::load_from_memory(&sent.bytes).unwrap();
            (seen.width(), seen.height())
        };
        assert_eq!(size(0), (2560, 1600));
        assert_eq!(size(1), (576, 1600));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_agents_own_card_fields_are_refused_and_the_rest_kept() {
        let round = Round { title: Some("Pick a look".into()), looks: vec![], sketch_assets: vec![], folder_pin: None, content_fingerprint: String::new() };
        let args = |v: Value| v.as_object().unwrap().clone();
        assert!(arguments(args(json!({ "round": "p.json", "interaction": {} })), &round).is_err());
        let kept = arguments(args(json!({ "round": "p.json", "from": "me", "question_key": "k", "wait_seconds": 20 })), &round).unwrap();
        assert_eq!((kept["title"].as_str(), kept["from"].as_str(), kept.contains_key("round")), (Some("Pick a look"), Some("me"), false));
        // Catches a card that gives no way to ask for other looks, and the agent's own notes overwritten.
        assert_eq!(kept["notes"], NOTES);
        let own = arguments(args(json!({ "round": "p.json", "notes": "Mine." })), &round).unwrap();
        assert_eq!(own["notes"], "Mine.");
    }

    #[test]
    fn the_answer_keeps_no_upload_address_and_names_each_letter() {
        let look = |id: &str| Look { id: id.into(), name: "n".into(), sentence: "s".into(), picture: Shot::Ready(Picture { bytes: vec![1], format: "png", content_type: "image/png" }), sketch: None, has_html: false, from_comp: false };
        let round = Round { title: None, looks: vec![look("assigned"), look("canon")], sketch_assets: vec![], folder_pin: None, content_fingerprint: String::new() };
        let sent = json!({ "id": "c1", "state": "open", "attachmentUploads": [{ "id": "look-a", "url": "https://x/a?token=t" }, { "id": "look-b", "url": "https://x/b?token=t" }] });
        assert_eq!(addresses(&sent, &round).unwrap(), [(0, "https://x/a?token=t".to_string()), (1, "https://x/b?token=t".to_string())]);
        assert!(addresses(&json!({ "attachmentUploads": [{ "id": "look-a", "url": "u" }] }), &round).is_err());
        let text = done(sent, &round, "r/payload.json")["content"][0]["text"].as_str().unwrap().to_string();
        assert!(!text.contains("token") && !text.contains("attachmentUploads"), "{text}");
        assert_eq!(serde_json::from_str::<Value>(&text).unwrap()["looks"], json!({ "A": "assigned", "B": "canon" }));
    }

    #[test]
    fn a_round_loop_cannot_show_is_sent_to_the_decision_page() {
        // Catches (walked): a closed Loop or a refused post leaving the person a list of words, or nothing, to choose from.
        let round = Round { title: None, looks: vec![], sketch_assets: vec![], folder_pin: None, content_fingerprint: String::new() };
        let shut = json!({ "id": "c1", "loop": { "connected": false, "next": "ask the question itself in your reply now" } });
        assert!(closed(&shut) && !closed(&json!({ "loop": { "connected": true } })) && !closed(&json!({})));
        let text = done(shut, &round, "r/payload.json")["content"][0]["text"].as_str().unwrap().to_string();
        assert!(text.contains("serve-question --start --ready --payload r/payload.json") && !text.contains("in your reply"), "{text}");
        let refusal = |text: &str, detail: Value| json!({ "result": { "isError": true, "content": [{ "type": "text", "text": text }], "structuredContent": detail } });
        let personal = "Pictures are not kept in a personal space yet. Post without them.";
        for detail in [
            json!({ "kind": "invalid", "reason": "personal-space" }),
            json!({ "kind": "forbidden", "reason": "storage-full" }),
            json!({ "kind": "unsupported", "reason": "pictures-soon" }),
            json!({ "kind": "plan" }),
            json!({ "kind": "limit" }),
        ] {
            let said = refused(refusal(personal, detail), &round, "r/payload.json");
            assert_eq!(said["result"]["content"][0]["text"], personal);
            assert!(said["result"]["content"][1]["text"].as_str().unwrap().contains("serve-question --start --ready --payload r/payload.json"));
        }
        // Catches (walked): a refusal the agent fixes by posting again (no workspace named, a question_key another
        // session holds) sending the round to the page instead.
        for detail in [json!({ "kind": "invalid" }), json!({ "kind": "invalid", "reason": "workspace" }), json!({ "kind": "forbidden" }), json!({ "kind": "conflict" }), Value::Null] {
            let fixable = refusal("Name the workspace this folder's repository belongs to.", detail);
            assert_eq!(refused(fixable.clone(), &round, "r/payload.json"), fixable);
        }
        // When looks are still drawing, refusal omits `--ready` so serve-question watches for fresh shots.
        let drawing_round = Round {
            title: None,
            looks: vec![Look {
                id: "a".into(),
                name: "A".into(),
                sentence: "s".into(),
                picture: Shot::Later {
                    file: std::path::PathBuf::from("r/a.png"),
                    named: "r/a.png".into(),
                    root: std::path::PathBuf::from("r"),
                    since: std::time::UNIX_EPOCH,
                },
                sketch: None,
                has_html: false,
                from_comp: false,
            }],
            sketch_assets: vec![],
            folder_pin: None,
            content_fingerprint: String::new(),
        };
        let drawing_refusal = refused(refusal(personal, json!({ "kind": "plan" })), &drawing_round, "r/payload.json");
        let line = drawing_refusal["result"]["content"][1]["text"].as_str().unwrap();
        assert!(line.contains("serve-question --start --payload r/payload.json") && !line.contains("--ready"), "{line}");
    }

    #[test]
    fn a_picture_may_be_named_from_the_payloads_own_folder() {
        // Catches (walked): an agent naming the shot beside its payload and being told there is no such file.
        let dir = folder("beside");
        std::fs::create_dir_all(dir.join("round/a")).unwrap();
        std::fs::create_dir_all(dir.join("round/round")).unwrap();
        for name in ["a/1440x900.png", "b.png", "round/nested.png"] {
            std::fs::write(dir.join("round").join(name), b"picture").unwrap();
        }
        let look = |picture: &str| json!({ "id": picture, "label": "n", "picture": picture });
        payload(&dir, json!({ "options": [look("a/1440x900.png"), look("round/b.png"), look("round/nested.png")] }));
        let round = read(&dir, "round/payload.json", true).unwrap();
        assert_eq!(round.looks.len(), 3);
        assert!(!round.drawing(), "nested folder-relative picture round/round/nested.png should load as Ready");
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn outstanding_keeps_ready_when_every_fresh_sketch_is_on_disk() {
        let dir = folder("outstanding-ready");
        let a = dir.join("round/a.png");
        let b = dir.join("round/b.png");
        let since = std::time::SystemTime::now() - std::time::Duration::from_secs(60);
        std::fs::write(&a, b"png-a").unwrap();
        std::fs::write(&b, b"png-b").unwrap();

        let watch = Watching::default();
        let round_dir = std::sync::Arc::new(ConfinedDir::open_root(&dir.join("round")).unwrap());
        let token = watch.register(
            Some("c1".into()),
            Some("qk1".into()),
            "round/payload.json".into(),
            round_dir,
            vec![
                (std::path::PathBuf::from("a.png"), "round/a.png".into(), since),
                (std::path::PathBuf::from("b.png"), "round/b.png".into(), since),
            ],
        );
        watch.mark(token, 0, WatchState::Sent);
        watch.mark(token, 1, WatchState::Failed("upload failed"));
        let msg = watch
            .outstanding(Some("c1"), None, std::time::Duration::ZERO)
            .expect("failed upload reported");
        assert!(
            msg.contains("serve-question --start --ready --payload round/payload.json"),
            "all fresh sketches on disk should keep --ready: {msg}"
        );

        // An unreadable shot on disk must omit `--ready` so serve-question waits for a valid shot.
        watch.mark(token, 1, WatchState::Failed("couldn't read picture"));
        let unreadable = watch
            .outstanding(Some("c1"), None, std::time::Duration::ZERO)
            .expect("unreadable sketch reported");
        assert!(
            unreadable.contains("serve-question --start --payload round/payload.json")
                && !unreadable.contains("--ready"),
            "unreadable sketch must omit --ready: {unreadable}"
        );

        // When a sketch on disk is older than `since` (from a previous round), omit `--ready`.
        watch.mark(token, 1, WatchState::Failed("upload failed"));
        let stale = since - std::time::Duration::from_secs(60);
        std::fs::OpenOptions::new().write(true).open(&b).unwrap().set_modified(stale).unwrap();
        let stale_msg = watch
            .outstanding(Some("c1"), None, std::time::Duration::ZERO)
            .expect("stale sketch reported");
        assert!(
            stale_msg.contains("serve-question --start --payload round/payload.json")
                && !stale_msg.contains("--ready"),
            "stale sketch must omit --ready: {stale_msg}"
        );

        // When a sketch is missing, omit `--ready`.
        std::fs::remove_file(&b).unwrap();
        let missing = watch
            .outstanding(Some("c1"), None, std::time::Duration::ZERO)
            .expect("missing sketch reported");
        assert!(
            missing.contains("serve-question --start --payload round/payload.json")
                && !missing.contains("--ready"),
            "missing sketch must omit --ready: {missing}"
        );

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn sketch_reader_rejects_non_html_extensions_and_symlinked_asset_dirs_and_unsafe_urls() {
        let dir = folder("sketch-sec");
        std::fs::write(dir.join("round/a.png"), b"p").unwrap();
        std::fs::write(dir.join("round/b.png"), b"p").unwrap();
        std::fs::write(dir.join("round/b.html"), "<!doctype html><body>B</body>").unwrap();
        std::fs::write(dir.join("round/secret.json"), b"{}").unwrap();

        // Non-HTML extension refused.
        payload(&dir, json!({ "options": [
            { "id": "a", "label": "A", "picture": "a.png", "html": "secret.json" },
            { "id": "b", "label": "B", "picture": "b.png", "html": "b.html" }
        ] }));
        assert!(read(&dir, "round/payload.json", false).unwrap_err().contains("isn't an HTML file"));

        // Symlinked parent directory escaping payload folder refused for local assets.
        #[cfg(unix)]
        {
            std::fs::create_dir_all(dir.join("outside")).unwrap();
            std::fs::write(dir.join("outside/pic.png"), b"secret").unwrap();
            std::os::unix::fs::symlink(dir.join("outside"), dir.join("round/ext")).unwrap();
            std::fs::write(dir.join("round/a.html"), "<!doctype html><body><img src=\"ext/pic.png\"></body>").unwrap();
            payload(&dir, json!({ "options": [
                { "id": "a", "label": "A", "picture": "a.png", "html": "a.html" },
                { "id": "b", "label": "B", "picture": "b.png", "html": "b.html" }
            ] }));
            assert!(read(&dir, "round/payload.json", false).unwrap_err().contains("outside the payload's folder"));
        }

        // Unsafe Studio URLs (non-HTTPS, foreign origin, userinfo, markdown injection) are rejected cleanly.
        let origins = vec!["https://app.impeccable.style".into(), "https://impeccable.style".into()];
        let reply = |url: &str| json!({ "result": { "content": [{ "type": "text", "text": json!({ "id": "a1", "url": url }).to_string() }] } });
        assert!(artifact_result(&reply("https://app.impeccable.style/app/-/artifacts/a1"), &origins).is_some());
        assert!(artifact_result(&reply("https://impeccable.style/app/-/artifacts/a1"), &origins).is_some());
        assert!(artifact_result(&reply("http://impeccable.style/app/-/artifacts/a1"), &origins).is_none());
        assert!(artifact_result(&reply("https://evil.example/app/-/artifacts/a1"), &origins).is_none());
        assert!(artifact_result(&reply("https://user@impeccable.style/app/-/artifacts/a1"), &origins).is_none());
        assert!(artifact_result(&reply("https://user:pass@app.impeccable.style/a1"), &origins).is_none());
        assert!(artifact_result(&reply("javascript:alert(1)"), &origins).is_none());
        assert!(artifact_result(&reply("https://impeccable.style/a)[x](https://evil.test)"), &origins).is_none());
        assert!(artifact_result(&reply("https://impeccable.style/a\nline2"), &origins).is_none());

        // Repeated references deduplicate before reading; round-wide count cap is enforced across looks.
        std::fs::create_dir_all(dir.join("round/assets")).unwrap();
        std::fs::write(dir.join("round/assets/logo.png"), b"logo-bytes").unwrap();
        let repeated = format!(
            "<!doctype html><body>{}</body>",
            "<img src=\"assets/logo.png\">".repeat(64)
        );
        std::fs::write(dir.join("round/a.html"), &repeated).unwrap();
        std::fs::write(dir.join("round/b.html"), "<!doctype html><body><img srcset=\"assets/logo.png 1x, assets/logo.png 2x\"></body>").unwrap();
        payload(&dir, json!({ "options": [
            { "id": "a", "label": "A", "picture": "a.png", "html": "a.html" },
            { "id": "b", "label": "B", "picture": "b.png", "html": "b.html" }
        ] }));
        let deduped = read(&dir, "round/payload.json", false).unwrap();
        assert!(deduped.has_all_sketches());
        assert_eq!(deduped.sketch_assets.len(), 1);
        assert!(deduped.looks[1].sketch.as_ref().unwrap().html.contains("@assets/"));

        // Unresolved local asset skips Studio publish (whole-or-nothing), while still refusing escapes later in the file.
        std::fs::write(dir.join("round/a.html"), "<!doctype html><style>@import \"assets/missing.css\";</style><body>A</body>").unwrap();
        let partial = read(&dir, "round/payload.json", false).unwrap();
        assert!(!partial.has_all_sketches());
        assert!(partial.sketch_assets.is_empty());

        std::fs::write(dir.join("round/a.html"), "<!doctype html><body><img src=\"assets/missing.png\"><object data=\"../outside.svg\"></object></body>").unwrap();
        assert!(read(&dir, "round/payload.json", false).unwrap_err().contains("outside the payload's folder"));

        // Over 32 distinct assets across the round skips Studio publish without refusing the Loop card,
        // while still failing closed if a later reference escapes the payload folder.
        let mut many_a = String::from("<!doctype html><body>");
        let mut many_b = String::from("<!doctype html><body>");
        for i in 0..33 {
            let name = format!("assets/f{i}.png");
            std::fs::write(dir.join("round").join(&name), format!("bytes-{i}")).unwrap();
            let tag = format!("<img src=\"{name}\">");
            if i < 17 { many_a.push_str(&tag); } else { many_b.push_str(&tag); }
        }
        many_a.push_str("</body>");
        let many_b_ok = format!("{many_b}</body>");
        std::fs::write(dir.join("round/a.html"), &many_a).unwrap();
        std::fs::write(dir.join("round/b.html"), &many_b_ok).unwrap();
        let over_cap = read(&dir, "round/payload.json", false).unwrap();
        assert!(!over_cap.has_all_sketches());
        assert!(over_cap.sketch_assets.is_empty());

        std::fs::write(dir.join("round/b.html"), format!("{many_b}<img src=\"../outside.png\"></body>")).unwrap();
        assert!(read(&dir, "round/payload.json", false).unwrap_err().contains("outside the payload's folder"));

        // UTF-8 multi-byte characters after `@` never panic; HTML/CSS comments, JS strings, and CSS content strings
        // are ignored; descriptor-less srcset candidates (`a.png,b.png`) are all extracted and rewritten.
        std::fs::write(dir.join("round/assets/second.png"), b"second-bytes").unwrap();
        std::fs::write(
            dir.join("round/a.html"),
            "<!doctype html><!-- url(../old.png) @import \"missing.css\" --><style>/* url(../comment.png) @aaaaaé */ .x{content:\"url(missing.png)\";background:url('assets/logo.png')}</style><script>const s = 'url(../js.png) @aaaaaé';</script><body><p>@aaaaaé url(missing.png)</p><img srcset=\"assets/logo.png,assets/second.png\"></body>",
        ).unwrap();
        std::fs::write(
            dir.join("round/b.html"),
            "<!doctype html><body><div style=\"background:url(assets/logo.png)\"></div><img srcset=\"assets/logo.png , assets/second.png\"></body>",
        ).unwrap();
        let utf8_and_comments = read(&dir, "round/payload.json", false).unwrap();
        assert!(utf8_and_comments.has_all_sketches());
        assert_eq!(utf8_and_comments.sketch_assets.len(), 2);
        let a_out = &utf8_and_comments.looks[0].sketch.as_ref().unwrap().html;
        assert!(!a_out.contains("assets/logo.png") && !a_out.contains("assets/second.png"), "{a_out}");
        assert!(a_out.contains("@aaaaaé") && a_out.contains("<!-- url(../old.png)"), "{a_out}");
        let b_out = &utf8_and_comments.looks[1].sketch.as_ref().unwrap().html;
        assert!(!b_out.contains("assets/logo.png") && !b_out.contains("assets/second.png"), "{b_out}");

        // Studio-only sketch limits (>512 KB sketch, unsupported local .ico favicon) skip Studio publish cleanly.
        std::fs::write(dir.join("round/assets/favicon.ico"), b"ico-bytes").unwrap();
        std::fs::write(dir.join("round/a.html"), "<!doctype html><head><link rel=\"icon\" href=\"assets/favicon.ico\"></head><body>A</body>").unwrap();
        let with_ico = read(&dir, "round/payload.json", false).unwrap();
        assert!(!with_ico.has_all_sketches());
        assert!(with_ico.sketch_assets.is_empty());

        std::fs::write(dir.join("round/a.html"), vec![b'a'; (MAX_SKETCH as usize) + 10]).unwrap();
        let oversized = read(&dir, "round/payload.json", false).unwrap();
        assert!(!oversized.has_all_sketches());
        assert!(oversized.sketch_assets.is_empty());
        // With sketches disabled (`artifact.create` unavailable), oversized sketches are never even read.
        let skipped = read_with_sketches(&dir, "round/payload.json", false, false).unwrap();
        assert!(!skipped.has_all_sketches());

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn comp_led_round_reads_comp_field_and_builds_escaped_studio_artifact() {
        let dir = folder("comp-round");
        std::fs::write(dir.join("round/a.png"), b"comp-a-bytes").unwrap();
        std::fs::write(dir.join("round/b.webp"), b"comp-b-bytes").unwrap();
        payload(&dir, json!({
            "title": "Pick a comp",
            "options": [
                { "id": "editorial", "label": "Editorial <1>", "thesis": "Ink & \"paper\" <script>", "comp": "round/a.png" },
                { "id": "poster", "label": "Poster", "comp": "b.webp" }
            ]
        }));
        let round = read(&dir, "round/payload.json", false).unwrap();
        assert!(!round.drawing());
        assert!(!round.has_all_sketches());
        assert!(round.is_comp_round());
        assert!(round.can_publish_studio(true));
        assert!(!round.can_publish_studio(false));

        let req = round
            .artifact_request(&[Some("a".repeat(64)), Some("b".repeat(64))], Some(&json!("acme")), Some(&json!("claude")))
            .expect("comp artifact request");
        assert_eq!(req["title"], "Pick a comp");
        assert_eq!(req["votes"], json!({ "kind": "pick", "items": [{ "id": "A", "label": "Editorial <1>" }, { "id": "B", "label": "Poster" }] }));
        let files = req["files"].as_array().unwrap();
        let a_html = files[0]["text"].as_str().unwrap();
        assert!(a_html.contains(&format!("@assets/{}", "a".repeat(64))), "{a_html}");
        assert!(a_html.contains("Editorial &lt;1&gt;") && a_html.contains("Ink &amp; &quot;paper&quot; &lt;script&gt;"), "{a_html}");
        assert!(!a_html.contains("<script>"), "{a_html}");
        assert!(a_html.contains("prefers-color-scheme:dark"), "{a_html}");
        // When sentence falls back to name, caption doesn't duplicate "Poster — Poster".
        let b_html = files[1]["text"].as_str().unwrap();
        assert!(b_html.contains("<strong>Poster</strong></figcaption>"), "{b_html}");
        assert_eq!(req["variants"][0]["preview"], "a".repeat(64));
        assert_eq!(req["variants"][1]["preview"], "b".repeat(64));

        // Whole-or-nothing: a missing comp preview upload returns None instead of a broken artifact.
        assert!(round.artifact_request(&[Some("a".repeat(64)), None], None, None).is_none());

        // Security: comp paths obey the exact same payload-folder confinement as picture.
        std::fs::write(dir.join("outside.png"), b"secret").unwrap();
        payload(&dir, json!({
            "options": [
                { "id": "a", "label": "A", "comp": "round/a.png" },
                { "id": "b", "label": "B", "comp": "../outside.png" }
            ]
        }));
        assert!(read(&dir, "round/payload.json", false).unwrap_err().contains("outside the payload's folder"));

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[cfg(unix)]
    #[test]
    fn swapped_folders_and_root_symlinks_are_refused_for_round_reads_and_late_shots() {
        use std::os::unix::ffi::OsStrExt;
        use std::os::unix::fs::symlink;

        let dir = folder("swapped-dir");
        std::fs::create_dir_all(dir.join("round/sub")).unwrap();
        std::fs::create_dir_all(dir.join("outside")).unwrap();
        std::fs::write(dir.join("round/a.png"), b"a").unwrap();
        std::fs::write(dir.join("round/b.png"), b"b").unwrap();
        std::fs::write(dir.join("round/b.html"), "<!doctype html><body>B</body>").unwrap();
        std::fs::write(dir.join("outside/secret.html"), "<!doctype html><body>OUTSIDE</body>").unwrap();
        image::RgbImage::from_pixel(16, 16, image::Rgb([1, 2, 3])).save(dir.join("outside/late.png")).unwrap();

        // Swapping a sketch's parent folder for a symlink is refused.
        std::fs::remove_dir_all(dir.join("round/sub")).unwrap();
        symlink(dir.join("outside"), dir.join("round/sub")).unwrap();
        payload(&dir, json!({ "options": [
            { "id": "a", "label": "A", "picture": "a.png", "html": "sub/secret.html" },
            { "id": "b", "label": "B", "picture": "b.png", "html": "b.html" }
        ] }));
        let err = read(&dir, "round/payload.json", false).unwrap_err();
        assert!(err.contains("symlink") && err.contains("outside the payload's folder"), "{err}");

        // Replacing the payload root folder itself with a symlink after pinning cannot redirect `landed_in`,
        // and swapping a descendant directory inside the pinned folder for a symlink is refused.
        let root_real = dir.join("round").canonicalize().unwrap();
        let pinned = ConfinedDir::open_exact(&root_real).unwrap();
        let since = std::time::UNIX_EPOCH;
        std::fs::rename(&root_real, dir.join("round-moved")).unwrap();
        symlink(dir.join("outside"), &root_real).unwrap();
        assert!(landed_in(&pinned, Path::new("late.png"), "round/late.png", since).unwrap_err().contains("no file"));
        assert!(landed_in(&pinned, Path::new("sub/late.png"), "round/sub/late.png", since).unwrap_err().contains("outside"));
        std::fs::remove_file(&root_real).unwrap();
        std::fs::rename(dir.join("round-moved"), &root_real).unwrap();

        // A FIFO named as a picture is refused without blocking.
        let fifo = dir.join("round/pipe.png");
        let c_fifo = std::ffi::CString::new(fifo.as_os_str().as_bytes()).unwrap();
        // SAFETY: `c_fifo` is a valid NUL-terminated path.
        assert_eq!(unsafe { libc::mkfifo(c_fifo.as_ptr(), 0o600) }, 0);
        payload(&dir, json!({ "options": [
            { "id": "a", "label": "A", "picture": "a.png" },
            { "id": "b", "label": "B", "picture": "pipe.png" }
        ] }));
        assert!(read(&dir, "round/payload.json", false).unwrap_err().contains("plain file"));

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn duplicate_content_assets_respect_retained_handle_bound() {
        let dir = folder("duplicate-handle-bound");
        std::fs::create_dir_all(dir.join("round/assets")).unwrap();
        std::fs::write(dir.join("round/a.png"), b"a").unwrap();
        std::fs::write(dir.join("round/b.png"), b"b").unwrap();
        std::fs::write(dir.join("round/b.html"), "<!doctype html><body>B</body>").unwrap();

        // MAX_ROUND_ASSETS + 1 distinct files with identical content: content deduplication keeps
        // `assets.len() == 1`, so retained file identities/handles must still hit the bound and
        // skip optional Studio publication rather than growing open handles without limit.
        let mut imgs = String::new();
        for i in 0..=MAX_ROUND_ASSETS {
            let name = format!("assets/copy-{i}.png");
            std::fs::write(dir.join("round").join(&name), b"same-bytes").unwrap();
            imgs.push_str(&format!("<img src=\"{name}\">"));
        }
        std::fs::write(dir.join("round/a.html"), format!("<!doctype html><body>{imgs}</body>")).unwrap();
        payload(&dir, json!({ "options": [
            { "id": "a", "label": "A", "picture": "a.png", "html": "a.html" },
            { "id": "b", "label": "B", "picture": "b.png", "html": "b.html" }
        ] }));
        let round = read(&dir, "round/payload.json", false).unwrap();
        assert!(!round.has_all_sketches(), "exceeding retained file-identity cap must skip Studio publication");
        assert!(round.sketch_assets.is_empty());

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn closed_loop_fallback_prefers_studio_over_decision_page_and_surfaces_artifact_can_why() {
        let round = Round { title: None, looks: vec![], sketch_assets: vec![], folder_pin: None, content_fingerprint: String::new() };
        let shut = json!({ "id": "c1", "loop": { "connected": false, "next": "ask in your reply" } });

        // 1. Live Studio artifact on a closed Loop directs the agent to Studio instead of serve-question first.
        let with_art = done_with_fallback(
            shut.clone(),
            &round,
            "r/payload.json",
            ClosedFallback {
                artifact: Some(("art-7", "https://app.impeccable.style/app/-/artifacts/art-7")),
                can_create_artifact: true,
                artifact_can_why: None,
            },
        );
        let parsed: Value = serde_json::from_str(with_art["content"][0]["text"].as_str().unwrap()).unwrap();
        let next = parsed["loop"]["next"].as_str().unwrap();
        assert!(
            next.contains("https://app.impeccable.style/app/-/artifacts/art-7")
                && next.contains("art-7")
                && next.contains("artifact.votes")
                && next.contains("Withdraw"),
            "{next}"
        );
        assert_eq!(parsed["artifact"], json!({ "id": "art-7", "url": "https://app.impeccable.style/app/-/artifacts/art-7" }));

        // 2. Post-first round with drawing looks on a closed Loop instructs artifact.create when available.
        let drawing_round = Round {
            title: None,
            looks: vec![Look {
                id: "a".into(),
                name: "A".into(),
                sentence: "s".into(),
                picture: Shot::Later {
                    file: std::path::PathBuf::from("r/a.png"),
                    named: "r/a.png".into(),
                    root: std::path::PathBuf::from("r"),
                    since: std::time::UNIX_EPOCH,
                },
                sketch: None,
                has_html: true,
                from_comp: false,
            }],
            sketch_assets: vec![],
            folder_pin: None,
            content_fingerprint: String::new(),
        };
        let drawing_closed = done_with_fallback(
            shut.clone(),
            &drawing_round,
            "r/payload.json",
            ClosedFallback { artifact: None, can_create_artifact: true, artifact_can_why: None },
        );
        let drawing_next = serde_json::from_str::<Value>(drawing_closed["content"][0]["text"].as_str().unwrap()).unwrap()["loop"]["next"]
            .as_str()
            .unwrap()
            .to_string();
        assert!(
            drawing_next.contains("artifact.create")
                && drawing_next.contains("serve-question --start --payload r/payload.json")
                && !drawing_next.contains("--ready"),
            "{drawing_next}"
        );

        // 3. When Studio is unavailable, artifact.can's plain-English reason is surfaced cleanly.
        let why_reply = json!({ "result": { "content": [{ "type": "text", "text": json!({ "can": false, "why": "  Run\nimpeccable\x07 login  " }).to_string() }] } });
        assert_eq!(artifact_can_why(&why_reply).as_deref(), Some("Run impeccable login"));
        let ok_reply = json!({ "result": { "content": [{ "type": "text", "text": json!({ "can": true, "workspace": "-" }).to_string() }] } });
        assert_eq!(artifact_can_why(&ok_reply), None);
        let err_reply = json!({ "result": { "isError": true, "content": [{ "type": "text", "text": "unknown" }] } });
        assert_eq!(artifact_can_why(&err_reply), None);

        let with_why = done_with_fallback(
            shut,
            &round,
            "r/payload.json",
            ClosedFallback { artifact: None, can_create_artifact: false, artifact_can_why: Some("Artifacts need Pro.") },
        );
        let why_next = serde_json::from_str::<Value>(with_why["content"][0]["text"].as_str().unwrap()).unwrap()["loop"]["next"]
            .as_str()
            .unwrap()
            .to_string();
        assert!(why_next.contains("Artifacts need Pro.") && why_next.contains("serve-question --start --ready"), "{why_next}");

        // 4. Loop refusal with an already-published Studio artifact points to Studio first.
        let refused_reply = json!({ "result": { "isError": true, "content": [{ "type": "text", "text": "personal" }], "structuredContent": { "kind": "invalid", "reason": "personal-space" } } });
        let out = refused_with_artifact(refused_reply, &round, "r/payload.json", Some(("art-7", "https://app.impeccable.style/app/-/artifacts/art-7")));
        let note = out["result"]["content"][1]["text"].as_str().unwrap();
        assert!(note.contains("https://app.impeccable.style/app/-/artifacts/art-7") && note.contains("artifact.votes"), "{note}");
    }

    #[test]
    fn deferred_re_read_refuses_swapped_folder_and_watching_scopes_and_deduplicates_studio_publish() {
        let dir = folder("pin-and-scope");
        std::fs::write(dir.join("round/a.png"), b"p").unwrap();
        std::fs::write(dir.join("round/b.png"), b"p").unwrap();
        std::fs::write(dir.join("round/a.html"), "<!doctype html><body>A</body>").unwrap();
        std::fs::write(dir.join("round/b.html"), "<!doctype html><body>B</body>").unwrap();
        payload(&dir, json!({ "options": [
            { "id": "a", "label": "A", "picture": "a.png", "html": "a.html" },
            { "id": "b", "label": "B", "picture": "b.png", "html": "b.html" }
        ] }));
        let initial = read(&dir, "round/payload.json", false).unwrap();
        let fp = initial.content_fingerprint.clone();
        assert!(!fp.is_empty());

        #[cfg(not(unix))]
        assert!(initial.folder_pin.is_none(), "non-Unix must fail closed on FolderPin::capture");

        #[cfg(unix)]
        {
            let pin = initial.folder_pin.clone().expect("folder pin captured on unix");
            assert!(read_with_sketches_pinned(&dir, "round/payload.json", false, true, Some(&pin)).is_ok());

            // Item C: swapping the round directory for another directory (or symlink) fails the pinned re-read.
            std::fs::rename(dir.join("round"), dir.join("round-old")).unwrap();
            std::fs::create_dir_all(dir.join("round-other")).unwrap();
            std::fs::copy(dir.join("round-old/payload.json"), dir.join("round-other/payload.json")).unwrap();
            std::fs::copy(dir.join("round-old/a.png"), dir.join("round-other/a.png")).unwrap();
            std::fs::copy(dir.join("round-old/b.png"), dir.join("round-other/b.png")).unwrap();
            std::fs::copy(dir.join("round-old/a.html"), dir.join("round-other/a.html")).unwrap();
            std::fs::copy(dir.join("round-old/b.html"), dir.join("round-other/b.html")).unwrap();
            std::os::unix::fs::symlink(dir.join("round-other"), dir.join("round")).unwrap();
            let err = read_with_sketches_pinned(&dir, "round/payload.json", false, true, Some(&pin)).unwrap_err();
            assert!(err.contains("folder changed"), "{err}");
            std::fs::remove_file(dir.join("round")).unwrap();
            std::fs::rename(dir.join("round-other"), dir.join("round")).unwrap();
            let err2 = read_with_sketches_pinned(&dir, "round/payload.json", false, true, Some(&pin)).unwrap_err();
            assert!(err2.contains("folder changed"), "{err2}");

            // Items B, D, E, F: strict workspace scoping, timeout Skip (no duplicate), content fingerprint invalidation,
            // and consume-only-after-attach.
            let watch = Watching::default();
            let round_dir = std::sync::Arc::new(ConfinedDir::open_root(&dir.join("round")).unwrap());
            let spec = LateStudioSpec {
                cwd: dir.clone(),
                payload: "round/payload.json".into(),
                folder_pin: pin.clone(),
                expected_look_ids: vec!["a".into(), "b".into()],
                workspace: Some(json!("acme")),
                from: Some(json!("claude")),
                card_id: Some("card-1".into()),
                started_as: Some(1),
                artifact_asset: true,
                has_loop_reply: true,
            };
            let token = watch.register_with_studio(
                Some("card-1".into()),
                Some("qk-1".into()),
                "round/payload.json".into(),
                round_dir,
                vec![(std::path::PathBuf::from("a.png"), "round/a.png".into(), std::time::UNIX_EPOCH)],
                Some(spec),
            );
            assert!(watch.mark_sent(token, 0).is_some());

            // Item D: while Publishing is in flight, an eager waiter that times out returns Skip (never a second Publish).
            let timed_out = watch.begin_or_reuse_eager(
                Some("qk-1"),
                "round/payload.json",
                Some(&pin),
                &["a".into(), "b".into()],
                &fp,
                Some(1),
                Some(&json!("acme")),
                std::time::Duration::ZERO,
            );
            assert_eq!(timed_out, EagerStudio::Skip);

            watch.finish_studio(
                token,
                Some(("art-9".into(), "https://app.impeccable.style/app/-/artifacts/art-9".into())),
                Some(fp.clone()),
            );

            // Eager re-post with identical content reuses art-9.
            let reused = watch.begin_or_reuse_eager(
                Some("qk-1"),
                "round/payload.json",
                Some(&pin),
                &["a".into(), "b".into()],
                &fp,
                Some(1),
                Some(&json!("acme")),
                std::time::Duration::ZERO,
            );
            assert_eq!(reused, EagerStudio::Reuse(token, "art-9".into(), "https://app.impeccable.style/app/-/artifacts/art-9".into()));

            // Item E: rewritten content (different fingerprint) does NOT reuse stale art-9.
            let rewritten = watch.begin_or_reuse_eager(
                Some("qk-1"),
                "round/payload.json",
                Some(&pin),
                &["a".into(), "b".into()],
                "different-fingerprint",
                Some(1),
                Some(&json!("acme")),
                std::time::Duration::ZERO,
            );
            let EagerStudio::Publish(t_new) = rewritten else { panic!("rewritten design must publish fresh") };
            watch.finish_studio(t_new, None, None);

            // Different identity does NOT reuse account 1's artifact.
            let other_acct = watch.begin_or_reuse_eager(
                Some("qk-1"),
                "round/payload.json",
                Some(&pin),
                &["a".into(), "b".into()],
                &fp,
                Some(2),
                Some(&json!("acme")),
                std::time::Duration::ZERO,
            );
            let EagerStudio::Publish(t2) = other_acct else { panic!("account 2 must not reuse account 1's artifact") };
            watch.finish_studio(t2, None, None);

            // Item B: unscoped answer, missing workspace (no wildcard!), wrong workspace, and wrong login all return None.
            assert!(watch.claim_studio_artifact(None, None, Some(&json!("acme")), Some(1), std::time::Duration::ZERO).is_none());
            assert!(watch.claim_studio_artifact(Some("card-1"), None, None, Some(1), std::time::Duration::ZERO).is_none());
            assert!(watch.claim_studio_artifact(Some("card-1"), None, Some(&json!("other")), Some(1), std::time::Duration::ZERO).is_none());
            assert!(watch.claim_studio_artifact(Some("card-1"), None, Some(&json!("acme")), Some(2), std::time::Duration::ZERO).is_none());

            // Item F: a claim is not consumed; an error reply releases it, and consume removes it only after delivery.
            let claim = |w: &Watching| w.claim_studio_artifact(Some("card-1"), None, Some(&json!("acme")), Some(1), std::time::Duration::ZERO);
            let (tok, aid, aurl) = claim(&watch).expect("matching scoped claim succeeds");
            assert_eq!((aid.as_str(), aurl.as_str()), ("art-9", "https://app.impeccable.style/app/-/artifacts/art-9"));
            // Catches: two concurrent answers both attaching the same artifact before either consumes it.
            assert!(claim(&watch).is_none(), "a claimed artifact is not handed to a second answer");
            let mut err_reply = json!({ "jsonrpc": "2.0", "id": 1, "result": { "isError": true, "content": [{ "type": "text", "text": "err" }] } });
            assert!(!attach_artifact_to_reply(&mut err_reply, &aid, &aurl));
            watch.release_studio_artifact(tok);
            // Still present after the error reply gave it back.
            let (tok, aid, aurl) = claim(&watch).expect("released artifact can be claimed again");
            let mut ok_reply = json!({ "jsonrpc": "2.0", "id": 2, "result": { "content": [{ "type": "text", "text": "{\"items\":[]}" }] } });
            assert!(attach_artifact_to_reply(&mut ok_reply, &aid, &aurl));
            watch.consume_studio_artifact(tok);
            assert!(claim(&watch).is_none());
        }

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn eager_publish_dedupes_across_every_record_for_the_slot() {
        // Catches: publishing content X, then Y, then X again while both are still publishing claimed a second X
        // publish, because only the newest record for the slot was checked.
        let watch = Watching::default();
        let ids = ["a".to_string()];
        let eager = |fp: &str| {
            watch.begin_or_reuse_eager(Some("qk"), "round/payload.json", None, &ids, fp, Some(1), None, std::time::Duration::ZERO)
        };
        let EagerStudio::Publish(x) = eager("fp-x") else { panic!("first X publishes") };
        let EagerStudio::Publish(y) = eager("fp-y") else { panic!("Y is new content and publishes") };
        assert_eq!(eager("fp-x"), EagerStudio::Skip, "X is still publishing in an older record");
        // X finished: a third X reuses it even though Y is the newer record.
        watch.finish_studio(x, Some(("art-x".into(), "https://app.impeccable.style/a/x".into())), Some("fp-x".into()));
        assert_eq!(eager("fp-x"), EagerStudio::Reuse(x, "art-x".into(), "https://app.impeccable.style/a/x".into()));
        // New content Z is still published fresh.
        let EagerStudio::Publish(z) = eager("fp-z") else { panic!("Z is new content") };
        watch.finish_studio(y, None, None);
        watch.finish_studio(z, None, None);

        // A deferred publish (content not known until it finishes) is waited on while it is the newest record...
        let late = Watching::default();
        let deferred = late.deferred_publishing_for_test("qk", "round/payload.json", &ids, Some(1));
        let eager_late = |fp: &str| {
            late.begin_or_reuse_eager(Some("qk"), "round/payload.json", None, &ids, fp, Some(1), None, std::time::Duration::ZERO)
        };
        assert_eq!(eager_late("fp-x"), EagerStudio::Skip, "the newest record's deferred publish may be this content");
        // ...but a stalled one that newer content superseded never holds a changed repost back (an older record with
        // unknown content is not a match).
        let late = Watching::default();
        let _stalled = late.deferred_publishing_for_test("qk", "round/payload.json", &ids, Some(1));
        late.mark_newer_for_test("qk", "round/payload.json", &ids, Some(1), "fp-x");
        let eager_late = |fp: &str| {
            late.begin_or_reuse_eager(Some("qk"), "round/payload.json", None, &ids, fp, Some(1), None, std::time::Duration::ZERO)
        };
        assert!(matches!(eager_late("fp-y"), EagerStudio::Publish(_)), "a stalled older deferred publish must not block");
    }

    #[test]
    fn a_claim_settles_with_the_replys_delivery() {
        // Catches: a worker finishing after its `loop.answer` timed out consuming the artifact, so no answer ever
        // carried it.
        let watch = std::sync::Arc::new(Watching::default());
        let EagerStudio::Publish(tok) =
            watch.begin_or_reuse_eager(Some("qk"), "p.json", None, &[], "fp", Some(1), None, std::time::Duration::ZERO)
        else {
            panic!("publishes")
        };
        watch.finish_studio(tok, Some(("art".into(), "https://app.impeccable.style/a".into())), Some("fp".into()));
        let take = || watch.claim(None, Some("qk"), None, Some(1), std::time::Duration::ZERO);
        let (lost, _, _) = take().expect("published");
        lost.undelivered();
        // A claim dropped unsettled (a reply left unsent when the session closed) gives it back too.
        drop(take().expect("given back"));
        let (sent, id, _) = take().expect("an undelivered reply gives the artifact back");
        assert_eq!(id, "art");
        sent.delivered();
        assert!(take().is_none(), "a delivered reply consumes it");
    }
}
