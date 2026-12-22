//! Project-scoped capture transport. Approval still belongs to the shared gate.
//! Host adapters must independently audit retained evidence before accepting a run.
use crate::reviewed_entry::ReviewedEntryRenderer;
use base64::Engine;
use impeccable_comp_verbs::entry_capture::{
    ApprovedReference, CapturedEntry, EntryEvidence, EntryRenderer, EntryRequest, EntryStage,
    FrameEvidence,
};
use serde_json::{Value, json};
use std::{
    collections::HashMap,
    io::{BufRead, BufReader, Read, Write},
    net::{TcpListener, TcpStream},
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

fn request(stream: &TcpStream, key: &str) -> Result<(String, Value), String> {
    let mut reader = BufReader::new(stream.try_clone().map_err(|e| e.to_string())?);
    let mut first = String::new();
    reader
        .by_ref()
        .take(1025)
        .read_line(&mut first)
        .map_err(|e| e.to_string())?;
    if first.len() > 1024 {
        return Err("request line too long".into());
    }
    let parts: Vec<_> = first.split_whitespace().collect();
    if parts.len() != 3 || parts[0] != "POST" {
        return Err("POST required".into());
    }
    let route = parts[1].to_string();
    let mut total = first.len();
    let mut length = None;
    let mut authenticated = false;
    let mut key_seen = false;
    loop {
        let mut line = String::new();
        reader
            .by_ref()
            .take(8193)
            .read_line(&mut line)
            .map_err(|e| e.to_string())?;
        total += line.len();
        if total > 8192 || line.is_empty() {
            return Err("invalid headers".into());
        }
        if line == "\r\n" || line == "\n" {
            break;
        }
        let (name, value) = line.split_once(':').ok_or("invalid header")?;
        match name.to_ascii_lowercase().as_str() {
            "content-length" => {
                if length.is_some() {
                    return Err("duplicate length".into());
                }
                length = Some(
                    value
                        .trim()
                        .parse::<usize>()
                        .map_err(|_| "invalid length")?,
                );
            }
            "x-capture-key" => {
                if key_seen {
                    return Err("duplicate capability".into());
                }
                key_seen = true;
                authenticated = same_key(value.trim().as_bytes(), key.as_bytes());
            }
            "origin" | "transfer-encoding" => {
                return Err("unsupported request origin/encoding".into());
            }
            _ => {}
        }
    }
    if !authenticated {
        return Err("invalid capability".into());
    }
    let length = length.ok_or("missing length")?;
    if length > 16384 {
        return Err("request too large".into());
    }
    let mut body = vec![0; length];
    reader.read_exact(&mut body).map_err(|e| e.to_string())?;
    let body: Value = serde_json::from_slice(&body).map_err(|e| e.to_string())?;
    if !body.is_object() || body.get("root").is_some() || body.get("url").is_some() {
        return Err("registered root only; no caller URLs".into());
    }
    Ok((route, body))
}
/// Constant-time over equal lengths; a length mismatch reveals only the length.
fn same_key(a: &[u8], b: &[u8]) -> bool {
    a.len() == b.len() && a.iter().zip(b).fold(0u8, |d, (x, y)| d | (x ^ y)) == 0
}
/// Hosts poll for the ready file, so it must appear complete or not at all.
fn write_ready(path: &std::path::Path, bytes: &[u8]) -> std::io::Result<()> {
    let mut temp = path.as_os_str().to_owned();
    temp.push(format!(".{}.tmp", std::process::id()));
    std::fs::write(&temp, bytes)
        .and_then(|_| std::fs::rename(&temp, path))
        .inspect_err(|_| {
            let _ = std::fs::remove_file(&temp);
        })
}
pub fn serve(args: &[String]) -> Result<(), Box<dyn std::error::Error>> {
    if args.len() != 2 {
        return Err("expected registered-root ready-file".into());
    }
    let root = std::fs::canonicalize(&args[0])?;
    let key = std::env::var("IMPECCABLE_CAPTURE_CAPABILITY")?;
    if key.len() < 32 {
        return Err("capability too short".into());
    }
    let renderer=ReviewedEntryRenderer{session:std::env::var_os("IMPECCABLE_CAPTURE_REVIEW_SESSION").map(PathBuf::from)};
    // Read host policy once. Requests cannot assert or manufacture approval.
    let component_review_pending = std::env::var("IMPECCABLE_COMPONENT_REVIEW_PENDING").as_deref() == Ok("1");
    let review_tool = std::env::var("IMPECCABLE_COMPONENT_REVIEW_TOOL").unwrap_or_else(|_| "component_review".into());
    let listener = TcpListener::bind("127.0.0.1:0")?;
    listener.set_nonblocking(true)?;
    write_ready(
        args[1].as_ref(),
        &serde_json::to_vec(&json!({"port":listener.local_addr()?.port(),"root":root}))?,
    )?;
    let started = Instant::now();
    let mut serial = 0u64;
    let mut accept_failures = 0u32;
    let mut captures: HashMap<String, (Instant, Box<dyn CapturedEntry>)> = HashMap::new();
    let mut latest: HashMap<String, String> = HashMap::new();
    let mut active = std::collections::HashSet::new();
    let session = &impeccable_comp_verbs::asset_capture::capture_sha256(key.as_bytes())[..16];
    while started.elapsed() < Duration::from_secs(10800) {
        active.retain(|id| {
            captures
                .get(id)
                .is_some_and(|(at, _)| at.elapsed() < Duration::from_secs(180))
        });
        captures.retain(|id, _| active.contains(id) || latest.values().any(|v| v == id));
        let (mut stream, _) = match listener.accept() {
            Ok(v) => v,
            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                std::thread::sleep(Duration::from_millis(10));
                continue;
            }
            // EMFILE, ECONNABORTED and friends are per-connection or transient.
            // Only a listener that keeps failing for about a minute ends the service.
            Err(e) => {
                accept_failures += 1;
                if accept_failures > 600 {
                    return Err(e.into());
                }
                eprintln!("capture service: accept failed: {e}");
                std::thread::sleep(Duration::from_millis(100));
                continue;
            }
        };
        accept_failures = 0;
        stream.set_nonblocking(false)?;
        stream.set_read_timeout(Some(Duration::from_secs(5)))?;
        stream.set_write_timeout(Some(Duration::from_secs(10)))?;
        let answer = (|| -> Result<Value, String> {
            let (route, body) = request(&stream, &key)?;
            let text = |k: &str| body[k].as_str().ok_or_else(|| format!("missing {k}"));
            match route.as_str() {
                "/capture" => {
                    require_component_review(component_review_pending
                        && capture_owes_review(&root, text("spec")?), &review_tool)?;
                    if active.len() >= 2 {
                        return Err("active capture limit".into());
                    }
                    let stage = match text("stage")? {
                        "hero" => EntryStage::Hero,
                        "responsive" => EntryStage::Responsive,
                        _ => return Err("invalid stage".into()),
                    };
                    let captured = renderer.capture_entry(&EntryRequest {
                        root: PathBuf::from(&root),
                        artifact: text("entry")?.into(),
                        spec: text("spec")?.into(),
                        reference: text("reference")?.into(),
                        stage,
                    })?;
                    serial += 1;
                    let handle = format!("{session}-{serial}");
                    let stage_name = text("stage")?.to_string();
                    let captured = ServiceEntry::new(captured, handle.clone(), &root);
                    let evidence = captured.evidence();
                    let frames:Vec<_>=evidence.frames.iter().map(|f|json!({"name":f.name,"png":base64::engine::general_purpose::STANDARD.encode(&f.png),"regions":f.regions.iter().map(|r|r.receipt.clone()).collect::<Vec<_>>()})).collect();
                    let response =
                        json!({"ok":true,"handle":handle,"report":evidence.report,"frames":frames,"approvedReference":captured.approved_reference().map(|a|json!({"png":base64::engine::general_purpose::STANDARD.encode(&a.png),"proof":a.proof}))});
                    if serde_json::to_vec(&response)
                        .map_err(|e| e.to_string())?
                        .len()
                        > 64 * 1024 * 1024
                    {
                        return Err("response budget exceeded".into());
                    }
                    latest.insert(stage_name, handle.clone());
                    active.insert(handle.clone());
                    captures.insert(handle, (Instant::now(), Box::new(captured)));
                    Ok(response)
                }
                "/verify" => {
                    let handle = text("handle")?;
                    if !active.contains(handle) {
                        return Err("unknown or released capture".into());
                    }
                    let (_, capture) = captures.get(handle).ok_or("unknown capture")?;
                    capture.verify_current()?;
                    Ok(json!({"ok":true}))
                }
                "/release" => Ok(json!({"ok":active.remove(text("handle")?)})),
                "/audit" => {
                    let stage = text("stage")?;
                    if !matches!(stage, "hero" | "responsive") {
                        return Err("invalid stage".into());
                    }
                    let id = latest.get(stage).ok_or("no host capture for stage")?;
                    let (_, capture) = captures.get(id).ok_or("missing host capture")?;
                    let saved_evidence = audit_saved(&root, stage, capture.as_ref())?;
                    Ok(
                        json!({"ok":true,"captureId":id,"inputSnapshot":capture.evidence().report["inputSnapshot"],"manifest":capture.evidence().report["manifest"],"savedEvidence":saved_evidence,"stage":stage}),
                    )
                }
                _ => Err("unknown operation".into()),
            }
        })();
        let (status, body) = match answer {
            Ok(v) => (200, v),
            Err(e) => (400, json!({"ok":false,"error":e})),
        };
        let bytes = serde_json::to_vec(&body)?;
        let header = format!(
            "HTTP/1.1 {status} Result\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
            bytes.len()
        );
        let _ = stream
            .write_all(header.as_bytes())
            .and_then(|_| stream.write_all(&bytes));
    }
    Ok(())
}

struct ServiceEntry {
    source: Box<dyn CapturedEntry>,
    evidence: impeccable_comp_verbs::entry_capture::EntryEvidence,
}
impl ServiceEntry {
    fn new(source: Box<dyn CapturedEntry>, id: String, root: &std::path::Path) -> Self {
        use impeccable_comp_verbs::{
            asset_capture::AssetCapture,
            entry_capture::{EntryEvidence, FrameEvidence},
        };
        let e = source.evidence();
        let mut report = e.report.clone();
        report["captureService"] =
            json!({"schema":"native-capture-service-v1","id":id,"registeredRoot":root});
        let frames = e
            .frames
            .iter()
            .map(|f| FrameEvidence {
                name: f.name.clone(),
                png: f.png.clone(),
                regions: f
                    .regions
                    .iter()
                    .map(|r| AssetCapture {
                        receipt: r.receipt.clone(),
                        images: vec![],
                    })
                    .collect(),
            })
            .collect();
        Self {
            source,
            evidence: EntryEvidence { report, frames },
        }
    }
}
impl CapturedEntry for ServiceEntry {
    fn approved_reference(&self)->Option<&impeccable_comp_verbs::entry_capture::ApprovedReference>{self.source.approved_reference()}
    fn evidence(&self) -> &impeccable_comp_verbs::entry_capture::EntryEvidence {
        &self.evidence
    }
    fn verify_current(&self) -> Result<(), String> {
        self.source.verify_current()
    }
}

fn saved(root: &std::path::Path, relative: &str) -> Result<Vec<u8>, String> {
    let mut path = root.to_path_buf();
    for c in std::path::Path::new(relative).components() {
        let std::path::Component::Normal(c) = c else {
            return Err("invalid saved evidence path".into());
        };
        path.push(c);
        if std::fs::symlink_metadata(&path)
            .map_err(|e| e.to_string())?
            .file_type()
            .is_symlink()
        {
            return Err("symlink in saved evidence".into());
        }
    }
    let file = std::fs::File::open(path).map_err(|e| e.to_string())?;
    if !file.metadata().map_err(|e| e.to_string())?.is_file() {
        return Err("saved evidence is not a file".into());
    }
    let mut bytes = Vec::new();
    file.take(64 * 1024 * 1024 + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| e.to_string())?;
    if bytes.len() > 64 * 1024 * 1024 {
        return Err("saved evidence exceeds budget".into());
    }
    Ok(bytes)
}
fn audit_saved(
    root: &std::path::Path,
    stage: &str,
    capture: &dyn CapturedEntry,
) -> Result<Vec<Value>, String> {
    capture.verify_current()?;
    let base = format!(".impeccable/review/native/{stage}");
    let evidence = capture.evidence();
    let mut files = Vec::new();
    let mut read = |name: &str| -> Result<Vec<u8>, String> {
        let path = format!("{base}/{name}");
        let bytes = saved(root, &path)?;
        files.push(json!({"path":path,"bytes":bytes.len(),"sha256":impeccable_comp_verbs::asset_capture::capture_sha256(&bytes)}));
        Ok(bytes)
    };
    let report: Value = serde_json::from_slice(&read("inputs.json")?).map_err(|e| e.to_string())?;
    if report != evidence.report {
        return Err("saved capture report differs from host evidence".into());
    }
    if let Some(approved)=capture.approved_reference(){if read("human-approved.png")?!=approved.png{return Err("saved human reference differs from reviewed capture".into())}}
    for frame in &evidence.frames {
        if read(&format!("{}.png", frame.name))? != frame.png {
            return Err("saved frame differs from host capture".into());
        }
        let observations: Value =
            serde_json::from_slice(&read(&format!("{}-observations.json", frame.name))?)
                .map_err(|e| e.to_string())?;
        let expected: Vec<_> = frame.regions.iter().map(|r| r.receipt.clone()).collect();
        if observations != json!(expected) {
            return Err("saved observations differ from host capture".into());
        }
    }
    capture.verify_current()?;
    Ok(files)
}

#[derive(Clone)]
pub struct RemoteEntryRenderer {
    port: u16,
    key: String,
}

/// Pending binds only while the spec being captured owes a kit review: a spec with
/// nothing to decide never produces a kit to approve. The requested spec, not the
/// default path, so a capture cannot borrow another file's exemption.
fn capture_owes_review(root: &Path, spec: &str) -> bool {
    impeccable_context::component_review::plan::spec_file_needs_review(&root.join(spec))
}
fn require_component_review(pending: bool, tool: &str) -> Result<(), String> {
    if pending {
        return Err(format!("Component kit approval is pending. Call {tool} with the component manifest's manifest_path and wait for the user's decisions before assembled-page comparison. No page comparison was performed."));
    }
    Ok(())
}
impl RemoteEntryRenderer {
    pub fn from_env(env: &HashMap<String, String>) -> Result<Option<Self>, String> {
        match (
            env.get("IMPECCABLE_CAPTURE_PORT"),
            env.get("IMPECCABLE_CAPTURE_CAPABILITY"),
        ) {
            (None, None) => Ok(None),
            (Some(port), Some(key))
                if key.len() == 64 && key.bytes().all(|b| b.is_ascii_hexdigit()) =>
            {
                let port: u16 = port.parse().map_err(|_| "invalid native capture port")?;
                if port == 0 {
                    return Err("invalid native capture port".into());
                }
                Ok(Some(Self {
                    port,
                    key: key.clone(),
                }))
            }
            _ => Err("incomplete native capture service configuration".into()),
        }
    }
    fn call(&self, route: &str, body: Value) -> Result<Value, String> {
        let body = serde_json::to_vec(&body).map_err(|e| e.to_string())?;
        let mut stream = TcpStream::connect_timeout(
            &std::net::SocketAddr::from(([127, 0, 0, 1], self.port)),
            Duration::from_secs(3),
        )
        .map_err(|e| e.to_string())?;
        stream
            .set_read_timeout(Some(Duration::from_secs(150)))
            .map_err(|e| e.to_string())?;
        stream
            .set_write_timeout(Some(Duration::from_secs(5)))
            .map_err(|e| e.to_string())?;
        write!(stream,"POST {route} HTTP/1.1\r\nHost: 127.0.0.1\r\nX-Capture-Key: {}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",self.key,body.len()).map_err(|e|e.to_string())?;
        stream.write_all(&body).map_err(|e| e.to_string())?;
        let mut bytes = Vec::new();
        stream
            .take(64 * 1024 * 1024 + 8193)
            .read_to_end(&mut bytes)
            .map_err(|e| e.to_string())?;
        if bytes.len() > 64 * 1024 * 1024 + 8192 {
            return Err("native capture response too large".into());
        }
        let split = bytes
            .windows(4)
            .position(|v| v == b"\r\n\r\n")
            .filter(|n| *n < 8192)
            .ok_or("invalid native capture HTTP response")?;
        let response: Value =
            serde_json::from_slice(&bytes[split + 4..]).map_err(|e| e.to_string())?;
        if response["ok"] != true {
            return Err(response["error"]
                .as_str()
                .unwrap_or("native service rejected capture")
                .into());
        }
        Ok(response)
    }
}
struct RemoteEntry {
    renderer: RemoteEntryRenderer,
    approved: Option<impeccable_comp_verbs::entry_capture::ApprovedReference>,
    id: String,
    evidence: impeccable_comp_verbs::entry_capture::EntryEvidence,
}
impl CapturedEntry for RemoteEntry {
    fn approved_reference(&self)->Option<&impeccable_comp_verbs::entry_capture::ApprovedReference>{self.approved.as_ref()}
    fn evidence(&self) -> &impeccable_comp_verbs::entry_capture::EntryEvidence {
        &self.evidence
    }
    fn verify_current(&self) -> Result<(), String> {
        self.renderer
            .call("/verify", json!({"handle":self.id}))
            .map(|_| ())
    }
}
impl Drop for RemoteEntry {
    fn drop(&mut self) {
        let _ = self.renderer.call("/release", json!({"handle":self.id}));
    }
}
impl EntryRenderer for RemoteEntryRenderer {
    fn capture_entry(&self, r: &EntryRequest) -> Result<Box<dyn CapturedEntry>, String> {
        let stage = match r.stage {
            EntryStage::Hero => "hero",
            EntryStage::Responsive => "responsive",
        };
        let result = self.call(
            "/capture",
            json!({"entry":r.artifact,"spec":r.spec,"reference":r.reference,"stage":stage}),
        )?;
        let id = result["handle"]
            .as_str()
            .ok_or("missing native capture handle")?
            .to_string();
        let parsed = parse_capture(&result, r, stage, &id).map(|(evidence, approved)| {
            Box::new(RemoteEntry {
                approved,
                renderer: self.clone(),
                id: id.clone(),
                evidence,
            }) as Box<dyn CapturedEntry>
        });
        if parsed.is_err() {
            let _ = self.call("/release", json!({"handle":id}));
        }
        parsed
    }
}

/// The kind of capture a spec calls for, read from the spec bytes the service
/// froze: the raster region ids in spec order (empty for a first viewport drawn
/// entirely in code) and whether the comp is portrait.
fn bound_spec_raster(report: &Value, r: &EntryRequest) -> Result<(Vec<String>, bool), String> {
    let root = std::fs::canonicalize(&r.root).map_err(|e| e.to_string())?;
    let bytes = std::fs::read(root.join(&r.spec)).map_err(|e| format!("cannot read bound spec: {e}"))?;
    let frozen = report["manifest"]["files"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|f| f["path"] == r.spec.as_str())
        .ok_or("native capture did not freeze the bound spec")?;
    if frozen["sha256"] != impeccable_comp_verbs::asset_capture::capture_sha256(&bytes) {
        return Err("native capture binding mismatch: spec changed".into());
    }
    let spec: Value = serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
    let portrait = impeccable_comp_verbs::comp_spec::spec_is_portrait(Some(&spec));
    let ids = spec["regions"]
        .as_array()
        .ok_or("missing spec regions")?
        .iter()
        .filter(|g| g["medium"] == "raster")
        .map(|g| g["id"].as_str().map(str::to_string).ok_or_else(|| "raster region missing id".to_string()))
        .collect::<Result<Vec<_>, _>>()?;
    Ok((ids, portrait))
}

/// Validate a service capture against the request and the spec it froze. The
/// spec decides the kind, not the response: a spec with raster regions needs one
/// receipt per measured region in every frame, and a spec without any needs the
/// assembled-page capture, whose frames carry no receipts. A raster capture
/// that comes back with no receipts, or a text-only claim for a raster spec, is
/// refused before build-phase sees it.
fn parse_capture(
    result: &Value,
    r: &EntryRequest,
    stage: &str,
    id: &str,
) -> Result<(EntryEvidence, Option<ApprovedReference>), String> {
    use crate::{capture_snapshot::MAX_CAPTURE_REGIONS, entry_capture::TEXT_ONLY_RASTER_SHARE_MAX};
    use impeccable_comp_verbs::asset_capture::AssetCapture;
    let report = &result["report"];
    let root = std::fs::canonicalize(&r.root).map_err(|e| e.to_string())?;
    if report["captureService"]["registeredRoot"] != json!(root)
        || report["captureService"]["id"] != id
        || report["stage"] != stage
        || report["artifact"] != r.artifact
    {
        return Err("native capture binding mismatch".into());
    }
    let (raster, portrait) = bound_spec_raster(report, r)?;
    let text_only = raster.is_empty();
    if text_only != (report["captureMethod"] == "assembled-page-viewport") {
        return Err(if text_only {
            "native capture method does not match a spec without raster regions".into()
        } else {
            "native capture method does not match a spec with raster regions".into()
        });
    }
    if text_only
        && !matches!(report["dependencyPolicy"].as_str(), Some("hero-review-manifest" | "static-inventory"))
    {
        return Err("invalid native capture dependency policy".into());
    }
    // Either kind: the page is never served the spec or the comp, by its list
    // of served files or by the input manifest's own served flags.
    let served = report["servedToPage"].as_array().ok_or("missing native capture page inventory")?;
    let bound = |f: &Value| f["path"] == r.spec.as_str() || f["path"] == r.reference.as_str();
    if served.iter().any(bound)
        || report["manifest"]["files"].as_array().into_iter().flatten().any(|f| bound(f) && f["served"] != false)
    {
        return Err("native capture served a bound input to the page".into());
    }
    let expected = if stage == "hero" {
        vec!["hero"]
    } else {
        vec!["desktop", "mobile"]
    };
    let frames = result["frames"]
        .as_array()
        .filter(|f| f.len() == expected.len())
        .ok_or("invalid native capture frames")?;
    let frames = frames
        .iter()
        .zip(expected)
        .map(|(f, name)| -> Result<FrameEvidence, String> {
            if f["name"] != name {
                return Err("invalid native capture frame name".into());
            }
            let png = base64::engine::general_purpose::STANDARD
                .decode(f["png"].as_str().ok_or("missing frame PNG")?)
                .map_err(|e| e.to_string())?;
            let receipts = f["regions"].as_array().ok_or("invalid native capture regions")?;
            // Every frame proves images stayed under the share limit: anywhere
            // for a text-only spec, outside the declared raster regions otherwise.
            let share = report["frameProofs"][name]["rasterCoverage"]["share"].as_f64();
            if !share.is_some_and(|s| (0. ..TEXT_ONLY_RASTER_SHARE_MAX).contains(&s)) {
                return Err("invalid native capture regions".into());
            }
            if text_only {
                // No raster region, so nothing to measure: the frame's evidence is its proof.
                if !receipts.is_empty() {
                    return Err("invalid native capture regions".into());
                }
            } else {
                // The reflow frame (mobile for landscape, desktop for portrait) measures
                // only the first raster region (see entry_capture).
                let reflow = if portrait { "desktop" } else { "mobile" };
                let wanted = if name == reflow { &raster[..1] } else { &raster[..] };
                // Every receipt must name its region: one without an id is malformed, not skipped.
                let mut got: Vec<Option<&str>> = receipts.iter().map(|g| g["regionId"].as_str()).collect();
                got.sort_unstable();
                let mut want: Vec<Option<&str>> = wanted.iter().map(|w| Some(w.as_str())).collect();
                want.sort_unstable();
                if receipts.is_empty() || receipts.len() > MAX_CAPTURE_REGIONS || got != want {
                    return Err("invalid native capture regions".into());
                }
            }
            Ok(FrameEvidence {
                name: name.into(),
                png,
                regions: receipts
                    .iter()
                    .map(|g| AssetCapture {
                        receipt: g.clone(),
                        images: vec![],
                    })
                    .collect(),
            })
        })
        .collect::<Result<Vec<_>, _>>()?;
    let approved = if result["approvedReference"].is_null() {
        None
    } else {
        let a = &result["approvedReference"];
        let png = base64::engine::general_purpose::STANDARD
            .decode(a["png"].as_str().ok_or("missing reviewed PNG")?)
            .map_err(|e| e.to_string())?;
        if a["proof"]["schema"] != "human-assembled-reference-v1"
            || a["proof"]["sha256"] != impeccable_comp_verbs::asset_capture::capture_sha256(&png)
            || a["proof"] != report["humanTextReview"]
        {
            return Err("invalid human reference proof".into());
        }
        Some(ApprovedReference { png, proof: a["proof"].clone() })
    };
    Ok((EntryEvidence { report: report.clone(), frames }, approved))
}

#[cfg(test)]
mod tests {
    use super::*;
    fn parse(bytes: String) -> Result<(String, Value), String> {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let writer = std::thread::spawn(move || {
            let mut s = TcpStream::connect(addr).unwrap();
            let _ = s.write_all(bytes.as_bytes());
        });
        let (stream, _) = listener.accept().unwrap();
        stream
            .set_read_timeout(Some(Duration::from_secs(1)))
            .unwrap();
        let result = request(&stream, &"a".repeat(64));
        writer.join().unwrap();
        result
    }
    #[test]
    fn request_parser_rejects_origin_ambiguity_and_unbounded_inputs() {
        let header = format!(
            "POST /capture HTTP/1.1\r\nX-Capture-Key: {}\r\n",
            "a".repeat(64)
        );
        assert!(parse(format!("{header}Content-Length: 2\r\n\r\n{{}}")).is_ok());
        for extra in [
            "Origin: http://example.com\r\n",
            "Transfer-Encoding: chunked\r\n",
            "Content-Length: 2\r\n",
            "X-Capture-Key: wrong\r\n",
        ] {
            assert!(parse(format!("{header}{extra}Content-Length: 2\r\n\r\n{{}}")).is_err());
        }
        assert!(parse("POST /capture HTTP/1.1\r\nContent-Length: 2\r\n\r\n{}".into()).is_err());
        assert!(parse(format!("{header}Content-Length: 16385\r\n\r\n")).is_err());
        assert!(
            parse(format!(
                "{header}X-Large: {}\r\nContent-Length: 2\r\n\r\n{{}}",
                "x".repeat(8192)
            ))
            .is_err()
        );
        for body in [r#"{"root":"/"}"#, r#"{"url":"file:///outside"}"#, "[]"] {
            assert!(
                parse(format!(
                    "{header}Content-Length: {}\r\n\r\n{body}",
                    body.len()
                ))
                .is_err()
            );
        }
    }
    #[test]
    fn capability_compare_and_ready_file_are_exact() {
        assert!(same_key(b"abcd", b"abcd"));
        assert!(!same_key(b"abcd", b"abce") && !same_key(b"abc", b"abcd") && !same_key(b"", b"a"));
        let dir = std::env::temp_dir().join(format!("impeccable-ready-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let ready = dir.join("ready.json");
        write_ready(&ready, b"{\"port\":1}").unwrap();
        assert_eq!(std::fs::read(&ready).unwrap(), b"{\"port\":1}");
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 1, "temp file must not remain");
        assert!(write_ready(&dir.join("missing/ready.json"), b"{}").is_err());
        std::fs::remove_dir_all(&dir).unwrap();
    }
    #[test]
    fn partial_service_configuration_never_falls_back_to_local_capture() {
        assert!(
            RemoteEntryRenderer::from_env(&HashMap::new())
                .unwrap()
                .is_none()
        );
        let mut env = HashMap::from([("IMPECCABLE_CAPTURE_PORT".into(), "12345".into())]);
        assert!(RemoteEntryRenderer::from_env(&env).is_err());
        env.insert("IMPECCABLE_CAPTURE_CAPABILITY".into(), "a".repeat(64));
        assert!(RemoteEntryRenderer::from_env(&env).unwrap().is_some());
        env.insert(
            "IMPECCABLE_CAPTURE_PORT".into(),
            "http://example.com".into(),
        );
        assert!(RemoteEntryRenderer::from_env(&env).is_err());
    }
}

#[cfg(test)]
mod component_boundary_tests {
    use super::*;
    #[test]
    fn page_capture_requires_configured_human_boundary_before_rendering() {
        let error = require_component_review(true, "component_review").unwrap_err();
        assert!(error.contains("Component kit approval is pending"));
        assert!(error.contains("No page comparison was performed"));
        assert!(require_component_review(false, "component_review").is_ok());
    }
    #[test]
    fn pending_binds_only_while_the_captured_spec_owes_a_review() {
        let root = std::env::temp_dir().join(format!("impeccable-capture-owed-{}", std::process::id()));
        std::fs::create_dir_all(root.join("specs")).unwrap();
        let write = |name: &str, body: &str| std::fs::write(root.join("specs").join(name), body).unwrap();
        write("text.json", r#"{"regions":[{"id":"copy","kind":"text","box":{"x":0,"y":0,"w":1,"h":1}}]}"#);
        write("plate.json", r#"{"regions":[{"id":"art","kind":"plate","box":{"x":0,"y":0,"w":1,"h":1}}]}"#);
        write("invalid.json", "{}");
        assert!(!capture_owes_review(&root, "specs/text.json"));
        assert!(capture_owes_review(&root, "specs/plate.json"));
        assert!(capture_owes_review(&root, "specs/invalid.json"), "no regions array is not a measured spec");
        assert!(capture_owes_review(&root, "specs/missing.json"));
        assert!(require_component_review(true && capture_owes_review(&root, "specs/plate.json"), "component_review").is_err());
        assert!(require_component_review(true && capture_owes_review(&root, "specs/text.json"), "component_review").is_ok());
        let _ = std::fs::remove_dir_all(&root);
    }
}

#[cfg(test)]
mod parse_tests {
    use super::*;
    use impeccable_comp_verbs::asset_capture::capture_sha256;
    const SPEC: &str = ".impeccable/build/spec.json";
    struct Root(PathBuf);
    impl Drop for Root {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }
    fn root(name: &str, raster: usize) -> (Root, EntryRequest, Value) {
        let dir = std::env::temp_dir().join(format!("capsvc-parse-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join(".impeccable/build")).unwrap();
        let mut regions = vec![json!({"id":"headline","kind":"text","medium":"semantic"})];
        regions.extend((0..raster).map(|i| json!({"id":format!("art-{i}"),"kind":"plate","medium":"raster"})));
        let spec = serde_json::to_vec(&json!({"comp":"comp.png","regions":regions})).unwrap();
        std::fs::write(dir.join(SPEC), &spec).unwrap();
        let request = EntryRequest {
            root: dir.clone(),
            artifact: "index.html".into(),
            spec: SPEC.into(),
            reference: "comp.png".into(),
            stage: EntryStage::Hero,
        };
        let canonical = std::fs::canonicalize(&dir).unwrap();
        let mut report = json!({"stage":"hero","artifact":"index.html",
            "captureService":{"id":"h-1","registeredRoot":canonical},
            "manifest":{"files":[{"path":SPEC,"sha256":capture_sha256(&spec),"served":false},{"path":"comp.png","sha256":"0","served":false}]},
            "servedToPage":[{"path":"index.html"}],
            "frameProofs":{"hero":{"rasterCoverage":{"share":0.01}},"desktop":{"rasterCoverage":{"share":0.01}},"mobile":{"rasterCoverage":{"share":0.01}}}});
        if raster == 0 {
            report["captureMethod"] = json!("assembled-page-viewport");
            report["dependencyPolicy"] = json!("static-inventory");
        }
        (Root(dir), request, report)
    }
    fn frame(regions: Vec<Value>) -> Value {
        json!({"name":"hero","png":"","regions":regions})
    }
    fn receipts(n: usize) -> Vec<Value> {
        (0..n).map(|i| json!({"regionId":format!("art-{i}")})).collect()
    }
    /// The parsed report and per-frame receipt counts.
    fn parse(request: &EntryRequest, report: &Value, frame: Value) -> Result<(Value, Vec<usize>), String> {
        parse_frames(request, report, "hero", vec![frame])
    }
    fn parse_frames(request: &EntryRequest, report: &Value, stage: &str, frames: Vec<Value>) -> Result<(Value, Vec<usize>), String> {
        let result = json!({"report":report,"frames":frames,"approvedReference":null});
        parse_capture(&result, request, stage, "h-1")
            .map(|(e, _)| (e.report, e.frames.iter().map(|f| f.regions.len()).collect()))
    }
    fn named(name: &str, regions: Vec<Value>) -> Value {
        json!({"name":name,"png":"","regions":regions})
    }

    #[test]
    fn text_only_capture_crosses_the_transport_without_receipts() {
        let (_root, request, report) = root("text", 0);
        let (parsed, counts) = parse(&request, &report, frame(vec![])).unwrap();
        assert_eq!(counts, [0]);
        assert_eq!(parsed["dependencyPolicy"], "static-inventory");
        // Text-only frames never carry receipts, and their proofs bound images.
        assert!(parse(&request, &report, frame(vec![json!({"regionId":"x"})])).is_err());
        for (pointer, value) in [
            ("/frameProofs/hero/rasterCoverage/share", json!(0.15)),
            ("/frameProofs/hero", json!(null)),
            ("/dependencyPolicy", json!("caller")),
            ("/servedToPage", json!([{"path":"index.html"},{"path":"comp.png"}])),
            ("/servedToPage", json!([{"path":SPEC}])),
        ] {
            let mut broken = report.clone();
            *broken.pointer_mut(pointer).unwrap() = value;
            assert!(parse(&request, &broken, frame(vec![])).is_err(), "{pointer}");
        }
        // The spec, not the response, decides the kind.
        let mut claimed = report.clone();
        claimed["captureMethod"] = json!("native-raster");
        let e = parse(&request, &claimed, frame(vec![])).unwrap_err();
        assert!(e.contains("method"), "{e}");
    }

    #[test]
    fn raster_capture_without_receipts_still_fails_closed() {
        let (_root, request, report) = root("raster", 2);
        assert!(parse(&request, &report, frame(receipts(2))).is_ok());
        let e = parse(&request, &report, frame(vec![])).unwrap_err();
        assert_eq!(e, "invalid native capture regions");
        // The page is never served the comp, and every frame proves images
        // outside the raster regions stayed under the limit.
        for (pointer, value) in [
            ("/frameProofs/hero/rasterCoverage/share", json!(0.15)),
            ("/frameProofs/hero", json!(null)),
            ("/servedToPage", json!([{"path":"index.html"},{"path":"comp.png"}])),
            ("/servedToPage", json!(null)),
            ("/manifest/files/1/served", json!(true)),
        ] {
            let mut broken = report.clone();
            *broken.pointer_mut(pointer).unwrap() = value;
            assert!(parse(&request, &broken, frame(receipts(2))).is_err(), "{pointer}");
        }
        // Claiming the text-only method does not excuse a raster spec.
        let mut claimed = report.clone();
        claimed["captureMethod"] = json!("assembled-page-viewport");
        claimed["frameProofs"] = json!({"hero":{"rasterCoverage":{"share":0.0}}});
        claimed["dependencyPolicy"] = json!("static-inventory");
        claimed["servedToPage"] = json!([]);
        let e = parse(&request, &claimed, frame(vec![])).unwrap_err();
        assert!(e.contains("method"), "{e}");
        // Every raster region needs its own receipt; a missing one is refused.
        assert!(parse(&request, &report, frame(receipts(1))).is_err());
        // So is a receipt that names no region, even beside a full set.
        let mut extra = receipts(2);
        extra.push(json!({"regionId":null}));
        assert!(parse(&request, &report, frame(extra)).is_err());
        let mut twice = receipts(1);
        twice.push(json!({"regionId":"art-0"}));
        assert!(parse(&request, &report, frame(twice)).is_err());
        // Responsive: desktop measures every raster region, mobile only the first.
        let mut responsive = report.clone();
        responsive["stage"] = json!("responsive");
        let (_, counts) = parse_frames(&request, &responsive, "responsive", vec![named("desktop", receipts(2)), named("mobile", receipts(1))]).unwrap();
        assert_eq!(counts, [2, 1]);
        for (desktop, mobile) in [(receipts(1), receipts(1)), (receipts(2), receipts(2)), (receipts(2), vec![json!({"regionId":"art-1"})]), (receipts(2), vec![])] {
            assert!(parse_frames(&request, &responsive, "responsive", vec![named("desktop", desktop), named("mobile", mobile)]).is_err());
        }
        // A spec edited after the capture no longer binds it.
        std::fs::write(request.root.join(SPEC), b"{\"regions\":[]}").unwrap();
        let e = parse(&request, &report, frame(receipts(2))).unwrap_err();
        assert!(e.contains("spec changed"), "{e}");
    }

    #[test]
    fn receipt_cap_is_the_native_batch_bound() {
        use crate::capture_snapshot::MAX_CAPTURE_REGIONS;
        let (_root, request, report) = root("cap", MAX_CAPTURE_REGIONS);
        assert!(parse(&request, &report, frame(receipts(MAX_CAPTURE_REGIONS))).is_ok());
        let (_root, request, report) = root("over", MAX_CAPTURE_REGIONS + 1);
        let e = parse(&request, &report, frame(receipts(MAX_CAPTURE_REGIONS + 1))).unwrap_err();
        assert_eq!(e, "invalid native capture regions");
    }

    #[test]
    fn portrait_spec_responsive_validates_all_rasters_on_mobile_and_one_on_desktop() {
        let (_root, request, mut report) = root("portrait-resp", 2);
        let spec_bytes = serde_json::to_vec(&json!({
            "orientation": "portrait",
            "compSize": {"width": 876, "height": 1898},
            "regions": [
                {"id": "art-0", "medium": "raster"},
                {"id": "art-1", "medium": "raster"}
            ]
        }))
        .unwrap();
        std::fs::write(request.root.join(SPEC), &spec_bytes).unwrap();
        report["manifest"]["files"][0]["sha256"] =
            json!(impeccable_comp_verbs::asset_capture::capture_sha256(&spec_bytes));
        report["stage"] = json!("responsive");
        let (_, counts) = parse_frames(
            &request,
            &report,
            "responsive",
            vec![named("desktop", receipts(1)), named("mobile", receipts(2))],
        )
        .unwrap();
        assert_eq!(counts, [1, 2]);
        for (desktop, mobile) in [
            (receipts(2), receipts(1)),
            (receipts(1), receipts(1)),
            (receipts(2), receipts(2)),
            (vec![json!({"regionId": "art-1"})], receipts(2)),
        ] {
            assert!(parse_frames(
                &request,
                &report,
                "responsive",
                vec![named("desktop", desktop), named("mobile", mobile)],
            )
            .is_err());
        }
    }
}
