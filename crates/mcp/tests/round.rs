//! A design round to Loop in one call (REN-3035): `loop.post` with `round` posts the looks as one card and sends
//! their pictures from here; the agent reads the card and which letter is which look, never an upload address.
use impeccable_mcp::{serve_limited, serve_session, Failure, Limits, Upstream};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::io::{BufRead, Read, Write};
use std::path::Path;
use std::sync::{mpsc, Arc, Mutex};
use std::time::{Duration, Instant, SystemTime};

/// The account service: lists `loop.post` (with or without `_meta.latePictures`), takes a post and answers with a
/// place for each picture, optionally refuses or blocks matching uploads or reports Loop closed, and records every
/// call/upload.
struct Service {
    loop_listed: bool,
    late_pictures: bool,
    closed: bool,
    refuse_upload_containing: Option<String>,
    block_upload_containing: Option<(String, Mutex<Option<mpsc::Receiver<()>>>)>,
    calls: Mutex<Vec<Value>>,
    uploads: Mutex<Vec<(String, String, Vec<u8>)>>,
    upload_attempts: Mutex<Vec<(String, usize)>>,
}
impl Service {
    fn new(loop_listed: bool) -> Arc<Self> {
        Arc::new(Service {
            loop_listed,
            late_pictures: false,
            closed: false,
            refuse_upload_containing: None,
            block_upload_containing: None,
            calls: Mutex::new(Vec::new()),
            uploads: Mutex::new(Vec::new()),
            upload_attempts: Mutex::new(Vec::new()),
        })
    }
    fn with_late_pictures() -> Arc<Self> {
        Arc::new(Service {
            loop_listed: true,
            late_pictures: true,
            closed: false,
            refuse_upload_containing: None,
            block_upload_containing: None,
            calls: Mutex::new(Vec::new()),
            uploads: Mutex::new(Vec::new()),
            upload_attempts: Mutex::new(Vec::new()),
        })
    }
}
impl Upstream for Service {
    fn call(&self, r: &Value) -> Result<Value, Failure> {
        let result = match r["method"].as_str() {
            Some("tools/list") if self.loop_listed => {
                let mut post = json!({ "name": "loop.post", "inputSchema": { "type": "object", "properties": { "title": {} } } });
                if self.late_pictures {
                    post["_meta"] = json!({ "latePictures": true });
                }
                json!({ "tools": [post, { "name": "taste.get" }] })
            }
            Some("tools/list") => json!({ "tools": [{ "name": "taste.get" }] }),
            Some("tools/call") => {
                self.calls.lock().unwrap().push(r["params"].clone());
                let args = &r["params"]["arguments"];
                let answer = match r["params"]["name"].as_str() {
                    Some("loop.answer") => json!({ "items": [{ "id": "card-1", "state": "answered", "answer": { "chose": [{ "id": "B" }], "words": "calmer" } }] }),
                    _ => {
                        let places: Vec<Value> = args["attachments"].as_array().map(Vec::as_slice).unwrap_or_default().iter()
                            .map(|a| json!({ "id": a["id"], "url": format!("https://api.example/api/needs-you/image?token={}", a["id"].as_str().unwrap()), "expiresAt": "t" }))
                            .collect();
                        let mut sent = json!({ "id": "card-1", "state": "open" });
                        if self.closed {
                            sent["loop"] = json!({ "connected": false, "next": "ask in your reply" });
                        }
                        if !places.is_empty() {
                            sent["attachmentUploads"] = json!(places);
                        }
                        sent
                    }
                };
                json!({ "content": [{ "type": "text", "text": answer.to_string() }] })
            }
            _ => json!({}),
        };
        Ok(json!({ "jsonrpc": "2.0", "id": r["id"], "result": result }))
    }
    fn sign_in(&self) -> Result<(), String> {
        Ok(())
    }
    fn upload(&self, url: &str, content_type: &str, bytes: &[u8]) -> Result<(), String> {
        self.upload_attempts.lock().unwrap().push((url.to_string(), bytes.len()));
        if let Some((needle, gate)) = &self.block_upload_containing {
            if url.contains(needle) {
                if let Some(rx) = gate.lock().unwrap().take() {
                    let _ = rx.recv_timeout(Duration::from_secs(10));
                }
            }
        }
        if self.refuse_upload_containing.as_deref().is_some_and(|needle| url.contains(needle)) {
            return Err("upload refused by upstream".into());
        }
        self.uploads.lock().unwrap().push((url.to_string(), content_type.to_string(), bytes.to_vec()));
        Ok(())
    }
}

/// Line-by-line interactive reader/writer over channels so multi-turn tests wait for each reply before acting.
struct PipeReader {
    rx: mpsc::Receiver<String>,
    buf: Vec<u8>,
    pos: usize,
}
impl Read for PipeReader {
    fn read(&mut self, out: &mut [u8]) -> std::io::Result<usize> {
        let data = self.fill_buf()?;
        let n = data.len().min(out.len());
        out[..n].copy_from_slice(&data[..n]);
        self.consume(n);
        Ok(n)
    }
}
impl BufRead for PipeReader {
    fn fill_buf(&mut self) -> std::io::Result<&[u8]> {
        if self.pos >= self.buf.len() {
            self.buf.clear();
            self.pos = 0;
            if let Ok(line) = self.rx.recv() {
                self.buf.extend_from_slice(line.as_bytes());
                self.buf.push(b'\n');
            }
        }
        Ok(&self.buf[self.pos..])
    }
    fn consume(&mut self, amt: usize) {
        self.pos = (self.pos + amt).min(self.buf.len());
    }
}
struct PipeWriter {
    tx: mpsc::Sender<Value>,
    buf: Vec<u8>,
}
impl Write for PipeWriter {
    fn write(&mut self, data: &[u8]) -> std::io::Result<usize> {
        self.buf.extend_from_slice(data);
        while let Some(at) = self.buf.iter().position(|&b| b == b'\n') {
            let line: Vec<u8> = self.buf.drain(..=at).collect();
            if let Ok(v) = serde_json::from_slice::<Value>(&line) {
                let _ = self.tx.send(v);
            }
        }
        Ok(data.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

struct Interactive {
    in_tx: Option<mpsc::Sender<String>>,
    out_rx: mpsc::Receiver<Value>,
    thread: Option<std::thread::JoinHandle<()>>,
}
impl Interactive {
    fn start(service: Arc<dyn Upstream>, dir: &Path, limits: Limits) -> Self {
        let (in_tx, in_rx) = mpsc::channel();
        let (out_tx, out_rx) = mpsc::channel();
        let dir = dir.to_path_buf();
        let thread = std::thread::spawn(move || {
            let reader = PipeReader { rx: in_rx, buf: Vec::new(), pos: 0 };
            let mut writer = PipeWriter { tx: out_tx, buf: Vec::new() };
            let env = HashMap::new();
            serve_limited(reader, &mut writer, &mut Vec::new(), service, None, Some((&env, &dir)), limits);
        });
        Interactive { in_tx: Some(in_tx), out_rx, thread: Some(thread) }
    }
    fn send(&self, msg: Value) -> Value {
        self.in_tx.as_ref().unwrap().send(msg.to_string()).unwrap();
        self.out_rx.recv_timeout(Duration::from_secs(15)).expect("session reply")
    }
    fn close(mut self) {
        drop(self.in_tx.take());
        if let Some(t) = self.thread.take() {
            t.join().unwrap();
        }
    }
}

fn talk(service: &Arc<Service>, dir: &Path, lines: &[Value]) -> Vec<Value> {
    let input: String = lines.iter().map(|l| format!("{l}\n")).collect();
    let mut out = Vec::new();
    let env = HashMap::new();
    serve_session(input.as_bytes(), &mut out, &mut Vec::new(), service.clone(), None, Some((&env, dir)));
    let mut replies: Vec<Value> = String::from_utf8(out).unwrap().lines().map(|l| serde_json::from_str(l).unwrap()).filter(|r: &Value| r.get("id").is_some()).collect();
    replies.sort_by_key(|r| r["id"].as_u64());
    replies
}

fn tools_list(id: u32) -> Value {
    json!({ "jsonrpc": "2.0", "id": id, "method": "tools/list" })
}

fn post(id: u32, args: Value) -> Value {
    json!({ "jsonrpc": "2.0", "id": id, "method": "tools/call", "params": { "name": "loop.post", "arguments": args } })
}

fn answer_call(id: u32, args: Value) -> Value {
    json!({ "jsonrpc": "2.0", "id": id, "method": "tools/call", "params": { "name": "loop.answer", "arguments": args } })
}

fn write_payload_older(decision: &Path, payload: Value) {
    let file = decision.join("payload.json");
    std::fs::write(&file, payload.to_string()).unwrap();
    // Backdate the payload so pre-existing pictures written before it count as this round's shots.
    let older = SystemTime::now() - Duration::from_secs(60);
    std::fs::OpenOptions::new().write(true).open(&file).unwrap().set_modified(older).unwrap();
}

fn project(name: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("impeccable-round-e2e-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let decision = dir.join(".impeccable/mocks/decision");
    std::fs::create_dir_all(&decision).unwrap();
    for (file, bytes) in [("assigned.png", 1000), ("zine.webp", 2000), ("canon.png", 3000)] {
        std::fs::write(decision.join(file), vec![7u8; bytes]).unwrap();
    }
    let look = |id: &str, label: &str, file: &str| json!({ "id": id, "label": label, "thesis": format!("{label} in one sentence."), "picture": format!(".impeccable/mocks/decision/{file}") });
    let payload = json!({ "title": "Pick a look for Cutting Board",
        "options": [look("assigned", "Tin label", "assigned.png"), look("zine", "Photocopied zine", "zine.webp")],
        "canonCard": { "label": "The usual", "thesis": "What most shops look like.", "picture": ".impeccable/mocks/decision/canon.png" } });
    write_payload_older(&decision, payload);
    dir
}

// Catches a round that takes more than one call, a picture's bytes or upload address reaching the model, the agent's
// own post fields (from, question_key) lost on the way, and a pick the agent can't map back to a card id.
#[test]
fn one_post_sends_three_looks_and_their_pictures() {
    let dir = project("one");
    let service = Service::new(true);
    let replies = talk(&service, &dir, &[
        tools_list(1),
        post(2, json!({ "round": ".impeccable/mocks/decision/payload.json", "from": "my-session", "question_key": "look", "priority": "normal", "wait_seconds": 20 })),
    ]);

    // Without `_meta.latePictures`, the listed loop.post teaches the shoot-first flow.
    let listed = replies[0]["result"]["tools"].as_array().unwrap().iter().find(|t| t["name"] == "loop.post").unwrap().clone();
    let desc = listed["inputSchema"]["properties"]["round"]["description"].as_str().unwrap();
    assert!(desc.contains("payload") && desc.contains("First shoot each sketch") && !desc.contains("before any sketch is shot"), "{desc}");

    // One post, as a looks card of the three looks in the order drawn, under the agent's own fields; then the wait.
    let calls = service.calls.lock().unwrap().clone();
    assert_eq!(calls.iter().map(|c| c["name"].as_str().unwrap()).collect::<Vec<_>>(), ["loop.post", "loop.answer"]);
    let sent = &calls[0]["arguments"];
    assert_eq!((sent["title"].as_str(), sent["from"].as_str(), sent["question_key"].as_str(), sent.get("round")), (Some("Pick a look for Cutting Board"), Some("my-session"), Some("look"), None));
    assert_eq!(sent["interaction"]["kind"], "looks");
    let variants: Vec<(&str, &str)> = sent["interaction"]["variants"].as_array().unwrap().iter().map(|v| (v["id"].as_str().unwrap(), v["name"].as_str().unwrap())).collect();
    assert_eq!(variants, [("A", "Tin label"), ("B", "Photocopied zine"), ("C", "The usual")]);
    assert_eq!(sent["interaction"]["variants"][1]["note"], "Photocopied zine in one sentence.");
    assert_eq!(sent["attachments"], json!([{ "id": "look-a", "format": "png", "bytes": 1000 }, { "id": "look-b", "format": "webp", "bytes": 2000 }, { "id": "look-c", "format": "png", "bytes": 3000 }]));
    assert_eq!(calls[1]["arguments"], json!({ "id": "card-1", "wait_seconds": 20, "from": "my-session" }));

    // Each picture went from here, with its type and exact length.
    let uploads: Vec<(String, usize)> = service.uploads.lock().unwrap().iter().map(|u| (u.1.clone(), u.2.len())).collect();
    assert_eq!(uploads, [("image/png".to_string(), 1000), ("image/webp".to_string(), 2000), ("image/png".to_string(), 3000)]);

    // The agent reads the card, each letter's card id and the answer; no address, no bytes.
    let content = replies[1]["result"]["content"].as_array().unwrap();
    let text = content[0]["text"].as_str().unwrap();
    assert!(!text.contains("token") && !text.contains("attachmentUploads"), "{text}");
    let read: Value = serde_json::from_str(text).unwrap();
    assert_eq!((read["id"].as_str(), &read["looks"]), (Some("card-1"), &json!({ "A": "assigned", "B": "zine", "C": "canon" })));
    assert!(content[1]["text"].as_str().unwrap().contains("calmer"));
    assert!(replies[1]["result"].get("isError").is_none());
    let _ = std::fs::remove_dir_all(&dir);
}

// Catches a round reaching for a file outside its payload's folder (impeccable-lead's condition): nothing is posted
// and nothing uploaded, so no hidden card is left behind either.
#[test]
fn a_picture_from_outside_the_rounds_folder_posts_nothing() {
    let dir = project("outside");
    std::fs::write(dir.join("elsewhere.png"), vec![1u8; 10]).unwrap();
    let service = Service::with_late_pictures();
    let mut named = vec!["elsewhere.png".to_string(), ".impeccable/mocks/decision/../../../elsewhere.png".to_string(), dir.join("elsewhere.png").to_str().unwrap().to_string()];
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(dir.join("elsewhere.png"), dir.join(".impeccable/mocks/decision/link.png")).unwrap();
        named.push(".impeccable/mocks/decision/link.png".to_string());
        std::fs::create_dir_all(dir.join("far")).unwrap();
        std::fs::write(dir.join("far/x.png"), vec![1u8; 10]).unwrap();
        std::os::unix::fs::symlink(dir.join("far"), dir.join(".impeccable/mocks/decision/far")).unwrap();
        named.push(".impeccable/mocks/decision/far/x.png".to_string());
    }
    for (at, picture) in named.iter().enumerate() {
        let payload = json!({ "options": [
            { "id": "a", "label": "A", "picture": ".impeccable/mocks/decision/assigned.png" },
            { "id": "b", "label": "B", "picture": picture }] });
        write_payload_older(&dir.join(".impeccable/mocks/decision"), payload);
        let replies = talk(&service, &dir, &[tools_list(at as u32 * 2 + 1), post(at as u32 * 2 + 2, json!({ "round": ".impeccable/mocks/decision/payload.json" }))]);
        assert_eq!(replies[1]["result"]["isError"], true, "{picture}");
        assert!(replies[1]["result"]["content"][0]["text"].as_str().unwrap().contains("outside the payload's folder"), "{picture}: {}", replies[1]);
    }
    assert!(service.calls.lock().unwrap().is_empty());
    assert!(service.uploads.lock().unwrap().is_empty());
    let _ = std::fs::remove_dir_all(&dir);
}

// Catches an ordinary post changed on its way, and a round offered where Loop isn't (signed out, or no Loop tools):
// the list gains nothing there.
#[test]
fn an_ordinary_post_is_untouched_and_no_loop_means_no_round() {
    let dir = project("plain");
    let service = Service::new(true);
    let args = json!({ "title": "Which one?", "from": "me", "interaction": { "kind": "ask" } });
    talk(&service, &dir, &[post(1, args.clone())]);
    assert_eq!(service.calls.lock().unwrap()[0], json!({ "name": "loop.post", "arguments": args }));
    assert!(service.uploads.lock().unwrap().is_empty());

    let without = Service::new(false);
    let replies = talk(&without, &dir, &[tools_list(1)]);
    assert!(!replies[0].to_string().contains("round"), "{}", replies[0]);
    let _ = std::fs::remove_dir_all(&dir);
}

// Catches posting late looks to a server that doesn't advertise `_meta.latePictures: true`: refused before posting,
// while shoot-first rounds (pictures written before payload.json) still succeed.
#[test]
fn without_late_pictures_flag_missing_shots_are_refused_before_posting() {
    let dir = project("gate-off");
    let decision = dir.join(".impeccable/mocks/decision");
    let payload = json!({ "title": "Pick a look", "options": [
        { "id": "assigned", "label": "Tin label", "picture": ".impeccable/mocks/decision/assigned.png" },
        { "id": "zine", "label": "Photocopied zine", "picture": "zine/1440x900.png" } ] });
    write_payload_older(&decision, payload);
    let service = Service::new(true);
    let replies = talk(&service, &dir, &[
        tools_list(1),
        post(2, json!({ "round": ".impeccable/mocks/decision/payload.json", "from": "s", "question_key": "look" })),
    ]);
    assert_eq!(replies[1]["result"]["isError"], true);
    let msg = replies[1]["result"]["content"][0]["text"].as_str().unwrap();
    assert!(msg.contains("shoot each sketch first, then post") && msg.contains("zine/1440x900.png"), "{msg}");
    assert!(service.calls.lock().unwrap().is_empty(), "must refuse before posting");

    // Once shot (even if payload.json is written AFTER the pictures, as in shoot-first flow), it posts cleanly.
    let earlier = SystemTime::now() - Duration::from_secs(60);
    std::fs::create_dir_all(decision.join("zine")).unwrap();
    std::fs::write(decision.join("zine/1440x900.png"), vec![5u8; 500]).unwrap();
    std::fs::OpenOptions::new().write(true).open(decision.join("zine/1440x900.png")).unwrap().set_modified(earlier).unwrap();
    std::fs::write(decision.join("payload.json"), json!({ "title": "Pick a look", "options": [
        { "id": "assigned", "label": "Tin label", "picture": ".impeccable/mocks/decision/assigned.png" },
        { "id": "zine", "label": "Photocopied zine", "picture": "zine/1440x900.png" } ] }).to_string()).unwrap();
    let replies = talk(&service, &dir, &[
        tools_list(3),
        post(4, json!({ "round": ".impeccable/mocks/decision/payload.json", "from": "s", "question_key": "look" })),
    ]);
    assert!(replies[1]["result"].get("isError").is_none(), "{}", replies[1]);
    assert_eq!(service.uploads.lock().unwrap().len(), 2);
    let _ = std::fs::remove_dir_all(&dir);
}

// Catches (REN-3105, measured on staging): the card posting only after every sketch is shot, about 130 s after the
// local page shows its first picture; a late shot never reaching its slot; and the agent held in a wait while its
// looks are still to be shot.
#[test]
fn the_card_posts_first_and_a_late_look_lands_when_its_shot_does() {
    let dir = project("later");
    let decision = dir.join(".impeccable/mocks/decision");
    let payload = json!({ "title": "Pick a look", "options": [
        { "id": "assigned", "label": "Tin label", "picture": ".impeccable/mocks/decision/assigned.png" },
        { "id": "zine", "label": "Photocopied zine", "picture": "zine/1440x900.png" } ] });
    write_payload_older(&decision, payload);
    let service = Service::with_late_pictures();
    let session = Interactive::start(service.clone(), &dir, Limits::default());

    let listed = session.send(tools_list(1));
    let tool = listed["result"]["tools"].as_array().unwrap().iter().find(|t| t["name"] == "loop.post").unwrap();
    let desc = tool["inputSchema"]["properties"]["round"]["description"].as_str().unwrap();
    assert!(desc.contains("before any sketch is shot"), "{desc}");

    let posted = session.send(post(2, json!({ "round": ".impeccable/mocks/decision/payload.json", "from": "s", "question_key": "look", "wait_seconds": 20 })));

    // Posted at once with the late look declared at the cap, watched path named, and no wait while it is drawing.
    let calls = service.calls.lock().unwrap().clone();
    assert_eq!(calls.iter().map(|c| c["name"].as_str().unwrap()).collect::<Vec<_>>(), ["loop.post"]);
    assert_eq!(calls[0]["arguments"]["attachments"], json!([{ "id": "look-a", "format": "png", "bytes": 1000 }, { "id": "look-b", "format": "webp", "bytes": 1_500_000 }]));
    let said: Vec<&str> = posted["result"]["content"].as_array().unwrap().iter().filter_map(|c| c["text"].as_str()).collect();
    assert!(said.iter().any(|t| t.contains("still drawing") && t.contains(".impeccable/mocks/decision/zine/1440x900.png") && t.contains("loop.answer")), "{said:?}");
    assert_eq!(service.uploads.lock().unwrap().len(), 1, "only the look on disk goes up at once");

    // The shot lands, wider than the card takes; it goes to its own slot as a webp, fitted.
    std::fs::create_dir_all(decision.join("zine")).unwrap();
    image::RgbImage::from_pixel(2600, 160, image::Rgb([20, 40, 60])).save(decision.join("zine/1440x900.png")).unwrap();

    // Calling loop.answer right after shooting settles for the fresh upload and keeps wait_seconds intact.
    let ans = session.send(answer_call(3, json!({ "id": "card-1", "wait_seconds": 30 })));
    let uploads = service.uploads.lock().unwrap().clone();
    assert_eq!(uploads.len(), 2, "the late look landed");
    assert!(uploads[1].0.ends_with("token=look-b") && uploads[1].1 == "image/webp" && uploads[1].2.len() as u64 <= 1_500_000, "{:?}", uploads[1].0);
    let calls = service.calls.lock().unwrap().clone();
    assert_eq!(calls[1]["name"], "loop.answer");
    assert_eq!(calls[1]["arguments"]["wait_seconds"], 30, "all looks landed so wait_seconds stays intact");
    assert_eq!(ans["result"]["content"].as_array().unwrap().len(), 1, "no unlanded warning: {ans}");

    session.close();
    let _ = std::fs::remove_dir_all(&dir);
}

// Catches (advisor item): a stale shot on disk from an earlier round uploaded immediately; instead it waits until
// overwritten after payload.json and PUTs the new bytes.
#[test]
fn a_stale_shot_waits_for_overwrite_and_puts_the_new_bytes() {
    let dir = project("stale-e2e");
    let decision = dir.join(".impeccable/mocks/decision");
    std::fs::create_dir_all(decision.join("canon")).unwrap();
    let shot_path = decision.join("canon/1440x900.png");
    image::RgbImage::from_pixel(100, 80, image::Rgb([10, 10, 10])).save(&shot_path).unwrap();
    let earlier = SystemTime::now() - Duration::from_secs(60);
    std::fs::OpenOptions::new().write(true).open(&shot_path).unwrap().set_modified(earlier).unwrap();
    // Write payload.json NOW (newer than canon/1440x900.png), while assigned.png is fresh.
    std::fs::write(decision.join("payload.json"), json!({ "title": "Round 2", "options": [
        { "id": "assigned", "label": "Tin label", "picture": ".impeccable/mocks/decision/assigned.png" },
        { "id": "canon", "label": "The usual", "picture": "canon/1440x900.png" } ] }).to_string()).unwrap();
    // Ensure assigned.png is at least as new as payload.json so only canon is stale.
    std::fs::write(decision.join("assigned.png"), vec![7u8; 1000]).unwrap();

    let service = Service::with_late_pictures();
    let session = Interactive::start(service.clone(), &dir, Limits::default());
    session.send(tools_list(1));
    let posted = session.send(post(2, json!({ "round": ".impeccable/mocks/decision/payload.json", "question_key": "look" })));
    let text: String = posted["result"]["content"].as_array().unwrap().iter().filter_map(|c| c["text"].as_str()).collect::<Vec<_>>().join("\n");
    assert!(text.contains("still drawing") && text.contains("canon/1440x900.png"), "{text}");
    assert_eq!(service.uploads.lock().unwrap().len(), 1, "stale shot must not be uploaded");

    // Wait past one poll tick to confirm the stale file on disk is still ignored.
    std::thread::sleep(Duration::from_millis(900));
    assert_eq!(service.uploads.lock().unwrap().len(), 1, "stale shot still ignored");

    // Overwrite with a new shot (different dimensions/color); watcher PUTs the new bytes.
    image::RgbImage::from_pixel(240, 150, image::Rgb([220, 60, 40])).save(&shot_path).unwrap();
    let until = Instant::now() + Duration::from_secs(10);
    while service.uploads.lock().unwrap().len() < 2 && Instant::now() < until {
        std::thread::sleep(Duration::from_millis(100));
    }
    let uploads = service.uploads.lock().unwrap().clone();
    assert_eq!(uploads.len(), 2, "overwritten shot uploaded");
    let decoded = image::load_from_memory(&uploads[1].2).unwrap();
    assert_eq!((decoded.width(), decoded.height()), (240, 150));

    session.close();
    let _ = std::fs::remove_dir_all(&dir);
}

// Catches (advisor item): starting a 20-minute watcher when Loop is closed, or suggesting `--ready` while looks are
// still drawing.
#[test]
fn closed_loop_starts_no_watcher_and_omits_ready_when_drawing() {
    let dir = project("closed-late");
    let decision = dir.join(".impeccable/mocks/decision");
    write_payload_older(&decision, json!({ "title": "Pick a look", "options": [
        { "id": "assigned", "label": "Tin label", "picture": ".impeccable/mocks/decision/assigned.png" },
        { "id": "zine", "label": "Photocopied zine", "picture": "zine/1440x900.png" } ] }));
    let service = Arc::new(Service {
        loop_listed: true,
        late_pictures: true,
        closed: true,
        refuse_upload_containing: None,
        block_upload_containing: None,
        calls: Mutex::new(Vec::new()),
        uploads: Mutex::new(Vec::new()),
        upload_attempts: Mutex::new(Vec::new()),
    });
    let session = Interactive::start(service.clone(), &dir, Limits::default());
    session.send(tools_list(1));
    let posted = session.send(post(2, json!({ "round": ".impeccable/mocks/decision/payload.json", "question_key": "look" })));
    let content = posted["result"]["content"].as_array().unwrap();
    assert_eq!(content.len(), 1, "no drawing line when Loop is closed: {posted}");
    let text = content[0]["text"].as_str().unwrap();
    assert!(text.contains("serve-question --start --payload") && !text.contains("--ready"), "{text}");

    // Writing the late shot afterward must trigger zero uploads because no watcher started.
    std::fs::create_dir_all(decision.join("zine")).unwrap();
    image::RgbImage::from_pixel(40, 40, image::Rgb([1, 2, 3])).save(decision.join("zine/1440x900.png")).unwrap();
    std::thread::sleep(Duration::from_millis(1000));
    assert_eq!(service.uploads.lock().unwrap().len(), 1, "late shot must not upload for closed Loop");

    session.close();
    let _ = std::fs::remove_dir_all(&dir);
}

// Catches (impeccable-lead condition, Greptile P2): a refused PUT (including a server refusing a shot smaller than the
// declared 1.5 MB cap) silently giving up after 3 retries and leaving the agent hanging on `loop.answer` without ever
// knowing which look failed or how to recover.
#[test]
fn refused_late_upload_forces_wait_zero_and_reaches_agent_on_loop_answer() {
    let dir = project("refuse-put");
    let decision = dir.join(".impeccable/mocks/decision");
    write_payload_older(&decision, json!({ "title": "Pick a look", "options": [
        { "id": "assigned", "label": "Tin label", "picture": ".impeccable/mocks/decision/assigned.png" },
        { "id": "zine", "label": "Photocopied zine", "picture": "zine/1440x900.png" } ] }));
    let service = Arc::new(Service {
        loop_listed: true,
        late_pictures: true,
        closed: false,
        refuse_upload_containing: Some("token=look-b".into()),
        block_upload_containing: None,
        calls: Mutex::new(Vec::new()),
        uploads: Mutex::new(Vec::new()),
        upload_attempts: Mutex::new(Vec::new()),
    });
    let session = Interactive::start(service.clone(), &dir, Limits::default());
    session.send(tools_list(1));
    session.send(post(2, json!({ "round": ".impeccable/mocks/decision/payload.json", "question_key": "look-fail" })));

    // Write the shot (much smaller than the declared 1_500_000 byte cap); upstream refuses look-b three times.
    std::fs::create_dir_all(decision.join("zine")).unwrap();
    image::RgbImage::from_pixel(80, 50, image::Rgb([90, 90, 90])).save(decision.join("zine/1440x900.png")).unwrap();

    // Agent calls loop.answer with wait_seconds 120: must force wait_seconds 0 and report the failed look + fixes.
    let reply = session.send(answer_call(3, json!({ "id": "card-1", "wait_seconds": 120 })));
    let calls = service.calls.lock().unwrap().clone();
    assert_eq!(calls[1]["name"], "loop.answer");
    assert_eq!(calls[1]["arguments"]["wait_seconds"], 0, "must force wait_seconds 0 when a look failed");
    let look_b_attempts: Vec<usize> = service.upload_attempts.lock().unwrap().iter().filter(|(u, _)| u.contains("token=look-b")).map(|(_, n)| *n).collect();
    assert_eq!(look_b_attempts.len(), 3, "retried three times in all");
    assert!(look_b_attempts.iter().all(|&n| n > 0 && (n as u64) < 1_500_000), "smaller-than-cap PUT refused: {look_b_attempts:?}");
    let texts: Vec<&str> = reply["result"]["content"].as_array().unwrap().iter().filter_map(|c| c["text"].as_str()).collect();
    let note = texts.last().unwrap();
    assert!(
        note.contains(".impeccable/mocks/decision/zine/1440x900.png")
            && note.contains("upload failed")
            && note.contains("question_key (look-fail)")
            && note.contains("serve-question --start --ready --payload"),
        "{note}"
    );

    // A loop.answer for an unrelated card is untouched.
    let other = session.send(answer_call(4, json!({ "id": "other-card", "wait_seconds": 90 })));
    assert_eq!(service.calls.lock().unwrap()[2]["arguments"]["wait_seconds"], 90);
    assert_eq!(other["result"]["content"].as_array().unwrap().len(), 1);

    session.close();
    let _ = std::fs::remove_dir_all(&dir);
}

// Catches: calling loop.answer before shooting a look (still drawing) forces wait_seconds 0 immediately and tells the
// agent where to shoot, without waiting out the settle window.
#[test]
fn unshot_late_look_forces_wait_zero_immediately_on_loop_answer() {
    let dir = project("still-drawing");
    let decision = dir.join(".impeccable/mocks/decision");
    write_payload_older(&decision, json!({ "title": "Pick a look", "options": [
        { "id": "assigned", "label": "Tin label", "picture": ".impeccable/mocks/decision/assigned.png" },
        { "id": "zine", "label": "Photocopied zine", "picture": "zine/1440x900.png" } ] }));
    let service = Service::with_late_pictures();
    let session = Interactive::start(service.clone(), &dir, Limits::default());
    session.send(tools_list(1));
    session.send(post(2, json!({ "round": ".impeccable/mocks/decision/payload.json", "question_key": "look-open" })));

    let started = Instant::now();
    let reply = session.send(answer_call(3, json!({ "id": "card-1", "wait_seconds": 120 })));
    assert!(started.elapsed() < Duration::from_secs(2), "must not wait when shot file is missing");
    assert_eq!(service.calls.lock().unwrap()[1]["arguments"]["wait_seconds"], 0);
    let note = reply["result"]["content"].as_array().unwrap().last().unwrap()["text"].as_str().unwrap();
    assert!(
        note.contains(".impeccable/mocks/decision/zine/1440x900.png")
            && note.contains("still drawing")
            && note.contains("serve-question --start --payload")
            && !note.contains("--ready"),
        "{note}"
    );

    session.close();
    let _ = std::fs::remove_dir_all(&dir);
}

// Catches (impeccable-lead condition): a shot that never lands within the watcher's budget silently hanging the agent.
#[test]
fn timed_out_late_shot_forces_wait_zero_and_reaches_agent_by_question_key() {
    let dir = project("timeout-shot");
    let decision = dir.join(".impeccable/mocks/decision");
    write_payload_older(&decision, json!({ "title": "Pick a look", "options": [
        { "id": "assigned", "label": "Tin label", "picture": ".impeccable/mocks/decision/assigned.png" },
        { "id": "zine", "label": "Photocopied zine", "picture": "zine/1440x900.png" } ] }));
    let service = Service::with_late_pictures();
    let limits = Limits { late_shot: Duration::from_millis(120), ..Limits::default() };
    let session = Interactive::start(service.clone(), &dir, limits);
    session.send(tools_list(1));
    session.send(post(2, json!({ "round": ".impeccable/mocks/decision/payload.json", "question_key": "look-timeout" })));

    // Wait past the short watcher budget without writing zine/1440x900.png.
    std::thread::sleep(Duration::from_millis(250));

    let reply = session.send(answer_call(3, json!({ "question_key": "look-timeout", "wait_seconds": 60 })));
    let calls = service.calls.lock().unwrap().clone();
    assert_eq!(calls[1]["arguments"]["wait_seconds"], 0);
    let note = reply["result"]["content"].as_array().unwrap().last().unwrap()["text"].as_str().unwrap();
    assert!(
        note.contains(".impeccable/mocks/decision/zine/1440x900.png")
            && note.contains("shot never arrived")
            && note.contains("serve-question --start --payload")
            && !note.contains("--ready"),
        "{note}"
    );

    session.close();
    let _ = std::fs::remove_dir_all(&dir);
}

// Catches: a corrupt/unreadable stable shot spinning the watcher forever, and a failed round poisoning later
// unscoped `loop.answer()` calls for unrelated cards.
#[test]
fn unreadable_late_shot_fails_cleanly_and_unscoped_answer_reports_once() {
    let dir = project("unreadable");
    let decision = dir.join(".impeccable/mocks/decision");
    write_payload_older(&decision, json!({ "title": "Pick a look", "options": [
        { "id": "assigned", "label": "Tin label", "picture": ".impeccable/mocks/decision/assigned.png" },
        { "id": "zine", "label": "Photocopied zine", "picture": "zine/1440x900.png" } ] }));
    let service = Service::with_late_pictures();
    let session = Interactive::start(service.clone(), &dir, Limits::default());
    session.send(tools_list(1));
    session.send(post(2, json!({ "round": ".impeccable/mocks/decision/payload.json", "question_key": "look-bad" })));

    // Write invalid bytes where the PNG should land; after 3 stable ticks the watcher records failure.
    std::fs::create_dir_all(decision.join("zine")).unwrap();
    std::fs::write(decision.join("zine/1440x900.png"), b"not a valid png").unwrap();

    // First unscoped loop.answer settles until the watcher marks failure, forces wait_seconds 0, and reports it.
    let first = session.send(answer_call(3, json!({ "wait_seconds": 60 })));
    assert_eq!(service.calls.lock().unwrap()[1]["arguments"]["wait_seconds"], 0);
    let note = first["result"]["content"].as_array().unwrap().last().unwrap()["text"].as_str().unwrap();
    assert!(
        note.contains(".impeccable/mocks/decision/zine/1440x900.png")
            && note.contains("couldn't read picture")
            && note.contains("serve-question --start --payload")
            && !note.contains("--ready"),
        "{note}"
    );

    // A later unscoped loop.answer for unrelated cards is not poisoned forever; explicit id still reports the failure.
    let second = session.send(answer_call(4, json!({ "wait_seconds": 60 })));
    assert_eq!(service.calls.lock().unwrap()[2]["arguments"]["wait_seconds"], 60);
    assert_eq!(second["result"]["content"].as_array().unwrap().len(), 1);

    let explicit = session.send(answer_call(5, json!({ "id": "card-1", "wait_seconds": 60 })));
    assert_eq!(service.calls.lock().unwrap()[3]["arguments"]["wait_seconds"], 0);
    assert_eq!(explicit["result"]["content"].as_array().unwrap().len(), 2);

    // Withdrawing the card clears it from tracking so even explicit loop.answer is untouched afterward.
    session.send(json!({ "jsonrpc": "2.0", "id": 6, "method": "tools/call", "params": { "name": "loop.withdraw", "arguments": { "id": "card-1" } } }));
    let after = session.send(answer_call(7, json!({ "id": "card-1", "wait_seconds": 60 })));
    assert_eq!(service.calls.lock().unwrap()[5]["arguments"]["wait_seconds"], 60);
    assert_eq!(after["result"]["content"].as_array().unwrap().len(), 1);

    session.close();
    let _ = std::fs::remove_dir_all(&dir);
}

// Catches (Greptile P2): one slow or stalled upload (up to the 600 s HTTP upload deadline) blocking other looks'
// shots from landing on the card.
#[test]
fn a_slow_upload_on_one_look_never_blocks_another_look_from_landing() {
    let dir = project("parallel-put");
    let decision = dir.join(".impeccable/mocks/decision");
    write_payload_older(&decision, json!({ "title": "Pick a look", "options": [
        { "id": "alpha", "label": "Alpha", "picture": "alpha/1440x900.png" },
        { "id": "beta", "label": "Beta", "picture": "beta/1440x900.png" } ] }));
    let (release_tx, release_rx) = mpsc::channel();
    let service = Arc::new(Service {
        loop_listed: true,
        late_pictures: true,
        closed: false,
        refuse_upload_containing: None,
        block_upload_containing: Some(("token=look-a".into(), Mutex::new(Some(release_rx)))),
        calls: Mutex::new(Vec::new()),
        uploads: Mutex::new(Vec::new()),
        upload_attempts: Mutex::new(Vec::new()),
    });
    let session = Interactive::start(service.clone(), &dir, Limits::default());
    session.send(tools_list(1));
    session.send(post(2, json!({ "round": ".impeccable/mocks/decision/payload.json", "question_key": "look-par" })));

    // Write both shots; look-a's upload blocks on release_rx while look-b must still land immediately.
    std::fs::create_dir_all(decision.join("alpha")).unwrap();
    std::fs::create_dir_all(decision.join("beta")).unwrap();
    image::RgbImage::from_pixel(60, 40, image::Rgb([10, 20, 30])).save(decision.join("alpha/1440x900.png")).unwrap();
    image::RgbImage::from_pixel(60, 40, image::Rgb([40, 50, 60])).save(decision.join("beta/1440x900.png")).unwrap();

    let until = Instant::now() + Duration::from_secs(5);
    while !service.uploads.lock().unwrap().iter().any(|u| u.0.contains("token=look-b")) && Instant::now() < until {
        std::thread::sleep(Duration::from_millis(50));
    }
    assert!(
        service.uploads.lock().unwrap().iter().any(|u| u.0.contains("token=look-b")),
        "look-b must land while look-a's upload is blocked"
    );
    assert!(
        !service.uploads.lock().unwrap().iter().any(|u| u.0.contains("token=look-a")),
        "look-a is still blocked on release_rx"
    );

    // Release look-a; both uploads complete and loop.answer keeps wait_seconds intact.
    let _ = release_tx.send(());
    let ans = session.send(answer_call(3, json!({ "id": "card-1", "wait_seconds": 30 })));
    assert_eq!(service.uploads.lock().unwrap().len(), 2);
    assert_eq!(service.calls.lock().unwrap()[1]["arguments"]["wait_seconds"], 30);
    assert_eq!(ans["result"]["content"].as_array().unwrap().len(), 1);

    session.close();
    let _ = std::fs::remove_dir_all(&dir);
}

/// Account service that also advertises `artifact.create` and `artifact.asset`, for Studio-artifact round tests.
struct StudioService {
    late_pictures: bool,
    loop_reply_listed: bool,
    closed: bool,
    artifact_create_listed: bool,
    artifact_asset_listed: bool,
    artifact_can_why: Option<String>,
    fail_artifact_create: bool,
    auth_fail_on: Option<&'static str>,
    artifact_url: String,
    sign_out_on_reserve: bool,
    switch_login_after_create: Option<u64>,
    fail_answer_once: Mutex<bool>,
    /// The next `loop.answer` takes this long, past a short call limit.
    slow_answer_once: Mutex<Option<Duration>>,
    login: Mutex<Option<u64>>,
    sign_in_count: Mutex<usize>,
    calls: Mutex<Vec<Value>>,
    uploads: Mutex<Vec<(String, String, Vec<u8>)>>,
}
impl StudioService {
    fn new(artifact_create_listed: bool, fail_artifact_create: bool) -> Arc<Self> {
        Arc::new(Self {
            late_pictures: false,
            loop_reply_listed: false,
            closed: false,
            artifact_create_listed,
            artifact_asset_listed: artifact_create_listed,
            artifact_can_why: None,
            fail_artifact_create,
            auth_fail_on: None,
            artifact_url: "https://app.impeccable.style/app/-/artifacts/art-42".into(),
            sign_out_on_reserve: false,
            switch_login_after_create: None,
            fail_answer_once: Mutex::new(false),
            slow_answer_once: Mutex::new(None),
            login: Mutex::new(Some(1)),
            sign_in_count: Mutex::new(0),
            calls: Mutex::new(Vec::new()),
            uploads: Mutex::new(Vec::new()),
        })
    }
    fn late_with_reply() -> Arc<Self> {
        Arc::new(Self {
            late_pictures: true,
            loop_reply_listed: true,
            closed: false,
            artifact_create_listed: true,
            artifact_asset_listed: true,
            artifact_can_why: None,
            fail_artifact_create: false,
            auth_fail_on: None,
            artifact_url: "https://app.impeccable.style/app/-/artifacts/art-42".into(),
            sign_out_on_reserve: false,
            switch_login_after_create: None,
            fail_answer_once: Mutex::new(false),
            slow_answer_once: Mutex::new(None),
            login: Mutex::new(Some(1)),
            sign_in_count: Mutex::new(0),
            calls: Mutex::new(Vec::new()),
            uploads: Mutex::new(Vec::new()),
        })
    }
}
impl Upstream for StudioService {
    fn call(&self, r: &Value) -> Result<Value, Failure> {
        if r["method"].as_str() == Some("tools/call")
            && self.auth_fail_on.is_some_and(|n| r["params"]["name"].as_str() == Some(n))
        {
            self.calls.lock().unwrap().push(r["params"].clone());
            return Err(Failure::Auth);
        }
        let result = match r["method"].as_str() {
            Some("tools/list") => {
                let mut post = json!({ "name": "loop.post", "inputSchema": { "type": "object", "properties": { "title": {} } } });
                if self.late_pictures {
                    post["_meta"] = json!({ "latePictures": true });
                }
                let mut tools = vec![post, json!({ "name": "loop.answer" })];
                if self.loop_reply_listed {
                    tools.push(json!({ "name": "loop.reply" }));
                }
                if self.artifact_create_listed {
                    tools.push(json!({ "name": "artifact.create" }));
                }
                if self.artifact_asset_listed {
                    tools.push(json!({ "name": "artifact.asset", "inputSchema": { "required": ["sha256", "bytes", "contentType"] } }));
                }
                json!({ "tools": tools })
            }
            Some("tools/call") => {
                self.calls.lock().unwrap().push(r["params"].clone());
                let args = &r["params"]["arguments"];
                match r["params"]["name"].as_str() {
                    Some("artifact.asset") => {
                        if self.sign_out_on_reserve {
                            *self.login.lock().unwrap() = None;
                        }
                        let sha = args["sha256"].as_str().unwrap();
                        let answer = json!({
                            "key": sha,
                            "upload": { "url": format!("https://api.example/api/artifacts/asset?token={sha}"), "expiresAt": "t" }
                        });
                        json!({ "content": [{ "type": "text", "text": answer.to_string() }] })
                    }
                    Some("artifact.create") if self.fail_artifact_create => {
                        json!({ "content": [{ "type": "text", "text": "storage full" }], "isError": true })
                    }
                    Some("artifact.create") => {
                        if let Some(next_login) = self.switch_login_after_create {
                            *self.login.lock().unwrap() = Some(next_login);
                        }
                        let seq = 41 + self.calls.lock().unwrap().iter().filter(|c| c["name"] == "artifact.create").count();
                        let aid = format!("art-{seq}");
                        let url = self.artifact_url.replace("art-42", &aid);
                        let answer = json!({ "id": aid, "version": 1, "url": url });
                        json!({ "content": [{ "type": "text", "text": answer.to_string() }] })
                    }
                    Some("artifact.can") => {
                        let answer = match &self.artifact_can_why {
                            Some(why) => json!({ "can": false, "why": why }),
                            None => json!({ "can": true, "workspace": "-" }),
                        };
                        json!({ "content": [{ "type": "text", "text": answer.to_string() }] })
                    }
                    Some("loop.reply") => {
                        json!({ "content": [{ "type": "text", "text": json!({ "id": args["id"], "ok": true }).to_string() }] })
                    }
                    Some("loop.answer") => {
                        let slow = self.slow_answer_once.lock().unwrap().take();
                        if let Some(wait) = slow {
                            std::thread::sleep(wait);
                        }
                        let mut fail = self.fail_answer_once.lock().unwrap();
                        if *fail {
                            *fail = false;
                            json!({ "content": [{ "type": "text", "text": "transient error" }], "isError": true })
                        } else {
                            let answer = json!({ "items": [{ "id": "card-1", "state": "answered", "answer": { "chose": [{ "id": "B" }], "words": "sharper" } }] });
                            json!({ "content": [{ "type": "text", "text": answer.to_string() }] })
                        }
                    }
                    _ => {
                        let places: Vec<Value> = args["attachments"].as_array().map(Vec::as_slice).unwrap_or_default().iter()
                            .map(|a| json!({ "id": a["id"], "url": format!("https://api.example/api/needs-you/image?token={}", a["id"].as_str().unwrap()), "expiresAt": "t" }))
                            .collect();
                        let mut sent = json!({ "id": "card-1", "state": "open" });
                        if self.closed {
                            sent["loop"] = json!({ "connected": false, "next": "ask in your reply" });
                        }
                        if !places.is_empty() {
                            sent["attachmentUploads"] = json!(places);
                        }
                        json!({ "content": [{ "type": "text", "text": sent.to_string() }] })
                    }
                }
            }
            _ => json!({}),
        };
        Ok(json!({ "jsonrpc": "2.0", "id": r["id"], "result": result }))
    }
    fn sign_in(&self) -> Result<(), String> {
        *self.sign_in_count.lock().unwrap() += 1;
        *self.login.lock().unwrap() = Some(99);
        Ok(())
    }
    fn signed_in_as(&self) -> Option<u64> {
        *self.login.lock().unwrap()
    }
    fn upload(&self, url: &str, content_type: &str, bytes: &[u8]) -> Result<(), String> {
        self.uploads.lock().unwrap().push((url.to_string(), content_type.to_string(), bytes.to_vec()));
        Ok(())
    }
}

#[test]
fn ready_html_round_publishes_studio_artifact_and_links_it_from_loop_card() {
    let dir = project("studio-ready");
    let decision = dir.join(".impeccable/mocks/decision");
    std::fs::create_dir_all(decision.join("assets")).unwrap();
    std::fs::write(decision.join("a.png"), b"png-a").unwrap();
    std::fs::write(decision.join("b.png"), b"png-b").unwrap();
    std::fs::write(decision.join("assets/logo.png"), b"logo-bytes").unwrap();
    std::fs::write(decision.join("assets/grain.webp"), b"grain-bytes").unwrap();
    std::fs::write(
        decision.join("a.html"),
        "<!doctype html><head><link rel=\"stylesheet\" href=\"https://fonts.googleapis.com/css2?family=Inter\"><style>body{background:url('assets/grain.webp')}</style></head><body><a href=\"/pricing\">Pricing</a><img src=\"assets/logo.png#mark\"></body>",
    ).unwrap();
    std::fs::write(decision.join("b.html"), "<!doctype html><body><h1>Direction B</h1></body>").unwrap();
    write_payload_older(&decision, json!({
        "title": "Pick a direction",
        "options": [
            { "id": "editorial", "label": "Editorial", "thesis": "Broadsheet calm.", "picture": "a.png", "html": "a.html" },
            { "id": "atelier", "label": "Atelier", "thesis": "Tactile studio.", "picture": "b.png", "html": "b.html" }
        ]
    }));

    let service = StudioService::new(true, false);
    let session = Interactive::start(service.clone(), &dir, Limits::default());
    session.send(tools_list(1));
    let reply = session.send(post(2, json!({ "round": ".impeccable/mocks/decision/payload.json", "workspace": "acme", "from": "claude" })));
    assert_ne!(reply["result"]["isError"], true, "{reply}");
    let body: Value = serde_json::from_str(reply["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(body["looks"], json!({ "A": "editorial", "B": "atelier" }));
    assert_eq!(body["artifact"], json!({ "id": "art-42", "url": "https://app.impeccable.style/app/-/artifacts/art-42" }));

    let calls = service.calls.lock().unwrap().clone();
    let create = calls.iter().find(|c| c["name"] == "artifact.create").expect("artifact.create should be called");
    let cargs = &create["arguments"];
    assert_eq!(cargs["title"], "Pick a direction");
    assert_eq!(cargs["workspace"], "acme");
    assert_eq!(cargs["from"], "claude");
    assert_eq!(cargs["votes"], json!({ "kind": "pick", "items": [{ "id": "A", "label": "Editorial" }, { "id": "B", "label": "Atelier" }] }));
    let variants = cargs["variants"].as_array().unwrap();
    assert_eq!(variants.len(), 2);
    assert_eq!(variants[0]["id"], "A");
    assert_eq!(variants[0]["entry"], "index.html");
    assert_eq!(variants[1]["id"], "B");
    assert_eq!(variants[1]["entry"], "b.html");
    assert!(variants[0]["preview"].is_string() && variants[1]["preview"].is_string());

    // Local relative assets rewritten to @assets/<sha256> and listed in assets; external font and <a href> untouched.
    let files = cargs["files"].as_array().unwrap();
    let index_html = files.iter().find(|f| f["path"] == "index.html").unwrap()["text"].as_str().unwrap();
    assert!(index_html.contains("https://fonts.googleapis.com/css2?family=Inter"), "{index_html}");
    assert!(index_html.contains("<a href=\"/pricing\">"), "{index_html}");
    assert!(!index_html.contains("assets/logo.png") && !index_html.contains("assets/grain.webp"), "{index_html}");
    assert!(index_html.contains("@assets/") && index_html.contains("#mark"), "{index_html}");
    let assets = cargs["assets"].as_array().unwrap();
    // 2 local sketch assets + 2 variant preview images = 4 distinct asset keys.
    assert_eq!(assets.len(), 4, "{assets:?}");

    // Loop card notes carry the Studio link while keeping the looks interaction and previews intact.
    let loop_post = calls.iter().find(|c| c["name"] == "loop.post").expect("loop.post should be called");
    let notes = loop_post["arguments"]["notes"].as_str().unwrap();
    assert!(notes.contains("[Open interactive preview in Studio](https://app.impeccable.style/app/-/artifacts/art-42)"), "{notes}");
    assert_eq!(loop_post["arguments"]["interaction"]["kind"], "looks");

    session.close();
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_timed_out_answer_leaves_the_studio_link_for_the_next_one() {
    // Catches: a `loop.answer` the session already timed out (the agent was told to try again) still consuming the
    // round's Studio artifact when its worker finished later, so no answer ever carried the link.
    let dir = project("studio-timeout");
    let decision = dir.join(".impeccable/mocks/decision");
    std::fs::create_dir_all(&decision).unwrap();
    std::fs::write(decision.join("a.png"), b"png-a").unwrap();
    std::fs::write(decision.join("b.png"), b"png-b").unwrap();
    std::fs::write(decision.join("a.html"), "<!doctype html><body><h1>A</h1></body>").unwrap();
    std::fs::write(decision.join("b.html"), "<!doctype html><body><h1>B</h1></body>").unwrap();
    write_payload_older(&decision, json!({
        "title": "Pick a direction",
        "options": [
            { "id": "editorial", "label": "Editorial", "thesis": "Broadsheet calm.", "picture": "a.png", "html": "a.html" },
            { "id": "atelier", "label": "Atelier", "thesis": "Tactile studio.", "picture": "b.png", "html": "b.html" }
        ]
    }));
    let service = StudioService::new(true, false);
    let limits = Limits { call: Duration::from_millis(800), ..Limits::default() };
    let session = Interactive::start(service.clone(), &dir, limits);
    session.send(tools_list(1));
    let posted = session.send(post(2, json!({ "round": ".impeccable/mocks/decision/payload.json", "workspace": "acme", "from": "claude" })));
    assert_ne!(posted["result"]["isError"], true, "{posted}");

    *service.slow_answer_once.lock().unwrap() = Some(Duration::from_millis(2000));
    let timed_out = session.send(answer_call(3, json!({ "id": "card-1", "workspace": "acme" })));
    assert_eq!(timed_out["result"]["isError"], true, "{timed_out}");
    // The slow answer finishes behind the agent's back.
    std::thread::sleep(Duration::from_millis(2500));

    let next = session.send(answer_call(4, json!({ "id": "card-1", "workspace": "acme" })));
    let parsed: Value = serde_json::from_str(next["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(parsed["artifact"], json!({ "id": "art-42", "url": "https://app.impeccable.style/app/-/artifacts/art-42" }), "{next}");
    // Delivered once: the answer after that carries no link.
    let after = session.send(answer_call(5, json!({ "id": "card-1", "workspace": "acme" })));
    let parsed: Value = serde_json::from_str(after["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
    assert!(parsed.get("artifact").is_none(), "{after}");

    session.close();
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn studio_artifact_failure_fails_open_and_still_posts_loop_card() {
    let dir = project("studio-fail-open");
    let decision = dir.join(".impeccable/mocks/decision");
    std::fs::write(decision.join("a.png"), b"png-a").unwrap();
    std::fs::write(decision.join("b.png"), b"png-b").unwrap();
    std::fs::write(decision.join("a.html"), "<!doctype html><body>A</body>").unwrap();
    std::fs::write(decision.join("b.html"), "<!doctype html><body>B</body>").unwrap();
    write_payload_older(&decision, json!({
        "title": "Pick a direction",
        "options": [
            { "id": "a", "label": "Alpha", "picture": "a.png", "html": "a.html" },
            { "id": "b", "label": "Beta", "picture": "b.png", "html": "b.html" }
        ]
    }));

    let service = StudioService::new(true, true);
    let session = Interactive::start(service.clone(), &dir, Limits::default());
    session.send(tools_list(1));
    let reply = session.send(post(2, json!({ "round": ".impeccable/mocks/decision/payload.json" })));
    assert_ne!(reply["result"]["isError"], true, "{reply}");
    let body: Value = serde_json::from_str(reply["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(body["id"], "card-1");
    assert!(body.get("artifact").is_none(), "{body}");

    let calls = service.calls.lock().unwrap().clone();
    assert!(calls.iter().any(|c| c["name"] == "artifact.create"));
    let loop_post = calls.iter().find(|c| c["name"] == "loop.post").expect("loop.post must still run");
    assert!(!loop_post["arguments"]["notes"].as_str().unwrap_or("").contains("Studio"));

    session.close();
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn html_sketch_and_relative_asset_escapes_are_refused_before_any_upstream_call() {
    let dir = project("studio-escape");
    let decision = dir.join(".impeccable/mocks/decision");
    std::fs::write(dir.join("secret.html"), "<!doctype html><body>secret</body>").unwrap();
    std::fs::write(dir.join("secret.png"), b"secret-img").unwrap();
    std::fs::write(decision.join("a.png"), b"png-a").unwrap();
    std::fs::write(decision.join("b.png"), b"png-b").unwrap();
    std::fs::write(decision.join("b.html"), "<!doctype html><body>B</body>").unwrap();

    let service = StudioService::new(true, false);
    let session = Interactive::start(service.clone(), &dir, Limits::default());
    session.send(tools_list(1));

    // 1. Path traversal in card.html.
    write_payload_older(&decision, json!({
        "options": [
            { "id": "a", "label": "A", "picture": "a.png", "html": "../../../secret.html" },
            { "id": "b", "label": "B", "picture": "b.png", "html": "b.html" }
        ]
    }));
    let r1 = session.send(post(2, json!({ "round": ".impeccable/mocks/decision/payload.json" })));
    assert_eq!(r1["result"]["isError"], true, "{r1}");
    assert!(r1["result"]["content"][0]["text"].as_str().unwrap().contains("outside the payload's folder"), "{r1}");

    // 2. Relative asset traversal in <img src> and CSS url().
    std::fs::write(decision.join("a.html"), "<!doctype html><body><img src=\"../../../secret.png\"></body>").unwrap();
    write_payload_older(&decision, json!({
        "options": [
            { "id": "a", "label": "A", "picture": "a.png", "html": "a.html" },
            { "id": "b", "label": "B", "picture": "b.png", "html": "b.html" }
        ]
    }));
    let r2 = session.send(post(3, json!({ "round": ".impeccable/mocks/decision/payload.json" })));
    assert_eq!(r2["result"]["isError"], true, "{r2}");
    assert!(r2["result"]["content"][0]["text"].as_str().unwrap().contains("outside the payload's folder"), "{r2}");

    std::fs::write(decision.join("a.html"), "<!doctype html><style>body{background:url(/etc/passwd)}</style>").unwrap();
    let r3 = session.send(post(4, json!({ "round": ".impeccable/mocks/decision/payload.json" })));
    assert_eq!(r3["result"]["isError"], true, "{r3}");

    // 3. Symlinked HTML sketch and symlinked asset escaping the payload folder.
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(dir.join("secret.html"), decision.join("link.html")).unwrap();
        write_payload_older(&decision, json!({
            "options": [
                { "id": "a", "label": "A", "picture": "a.png", "html": "link.html" },
                { "id": "b", "label": "B", "picture": "b.png", "html": "b.html" }
            ]
        }));
        let r4 = session.send(post(5, json!({ "round": ".impeccable/mocks/decision/payload.json" })));
        assert_eq!(r4["result"]["isError"], true, "{r4}");

        std::os::unix::fs::symlink(dir.join("secret.png"), decision.join("link.png")).unwrap();
        std::fs::write(decision.join("a.html"), "<!doctype html><body><img src=\"link.png\"></body>").unwrap();
        write_payload_older(&decision, json!({
            "options": [
                { "id": "a", "label": "A", "picture": "a.png", "html": "a.html" },
                { "id": "b", "label": "B", "picture": "b.png", "html": "b.html" }
            ]
        }));
        let r5 = session.send(post(6, json!({ "round": ".impeccable/mocks/decision/payload.json" })));
        assert_eq!(r5["result"]["isError"], true, "{r5}");
    }

    assert!(service.calls.lock().unwrap().is_empty(), "refused rounds must never call upstream");
    assert!(service.uploads.lock().unwrap().is_empty(), "refused rounds must never upload bytes");

    session.close();
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn session_without_artifact_create_leaves_html_round_untouched() {
    let dir = project("studio-unlisted");
    let decision = dir.join(".impeccable/mocks/decision");
    std::fs::write(decision.join("a.png"), b"png-a").unwrap();
    std::fs::write(decision.join("b.png"), b"png-b").unwrap();
    std::fs::write(decision.join("a.html"), "<!doctype html><body>A</body>").unwrap();
    std::fs::write(decision.join("b.html"), "<!doctype html><body>B</body>").unwrap();
    write_payload_older(&decision, json!({
        "title": "Pick a direction",
        "options": [
            { "id": "a", "label": "Alpha", "picture": "a.png", "html": "a.html" },
            { "id": "b", "label": "Beta", "picture": "b.png", "html": "b.html" }
        ]
    }));

    let service = StudioService::new(false, false);
    let session = Interactive::start(service.clone(), &dir, Limits::default());
    session.send(tools_list(1));
    let reply = session.send(post(2, json!({ "round": ".impeccable/mocks/decision/payload.json" })));
    assert_ne!(reply["result"]["isError"], true, "{reply}");
    let body: Value = serde_json::from_str(reply["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(body["id"], "card-1");
    assert!(body.get("artifact").is_none(), "{body}");

    let calls = service.calls.lock().unwrap().clone();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0]["name"], "loop.post");
    assert!(!calls[0]["arguments"]["notes"].as_str().unwrap_or("").contains("Studio"));

    session.close();
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn sign_out_mid_publication_and_foreign_origin_abort_studio_link_cleanly() {
    let dir = project("studio-pin-origin");
    let decision = dir.join(".impeccable/mocks/decision");
    std::fs::create_dir_all(decision.join("assets")).unwrap();
    std::fs::write(decision.join("a.png"), b"png-a").unwrap();
    std::fs::write(decision.join("b.png"), b"png-b").unwrap();
    std::fs::write(decision.join("assets/logo.png"), b"logo").unwrap();
    std::fs::write(decision.join("a.html"), "<!doctype html><body><img src=\"assets/logo.png\"></body>").unwrap();
    std::fs::write(decision.join("b.html"), "<!doctype html><body>B</body>").unwrap();
    write_payload_older(&decision, json!({
        "title": "Pick a direction",
        "options": [
            { "id": "a", "label": "Alpha", "picture": "a.png", "html": "a.html" },
            { "id": "b", "label": "Beta", "picture": "b.png", "html": "b.html" }
        ]
    }));

    // 1. Sign-out between artifact.asset reservation and PUT stops artifact uploads and artifact.create.
    let signed_out = Arc::new(StudioService {
        late_pictures: false,
        loop_reply_listed: false,
        closed: false,
        artifact_create_listed: true,
        artifact_asset_listed: true,
        artifact_can_why: None,
        fail_artifact_create: false,
        auth_fail_on: None,
        artifact_url: "https://app.impeccable.style/app/-/artifacts/art-42".into(),
        sign_out_on_reserve: true,
        switch_login_after_create: None,
        fail_answer_once: Mutex::new(false),
            slow_answer_once: Mutex::new(None),
        login: Mutex::new(Some(7)),
        sign_in_count: Mutex::new(0),
        calls: Mutex::new(Vec::new()),
        uploads: Mutex::new(Vec::new()),
    });
    let session = Interactive::start(signed_out.clone(), &dir, Limits::default());
    session.send(tools_list(1));
    let r1 = session.send(post(2, json!({ "round": ".impeccable/mocks/decision/payload.json" })));
    assert_ne!(r1["result"]["isError"], true, "{r1}");
    let calls1 = signed_out.calls.lock().unwrap().clone();
    assert!(!calls1.iter().any(|c| c["name"] == "artifact.create"), "must not create after sign-out");
    assert!(!signed_out.uploads.lock().unwrap().iter().any(|u| u.0.contains("/artifacts/asset")), "must not PUT artifact asset after sign-out");
    session.close();

    // 2. Foreign Studio origin returned by artifact.create is rejected (no link appended).
    let foreign = Arc::new(StudioService {
        late_pictures: false,
        loop_reply_listed: false,
        closed: false,
        artifact_create_listed: true,
        artifact_asset_listed: true,
        artifact_can_why: None,
        fail_artifact_create: false,
        auth_fail_on: None,
        artifact_url: "https://evil.example/app/-/artifacts/art-42".into(),
        sign_out_on_reserve: false,
        switch_login_after_create: None,
        fail_answer_once: Mutex::new(false),
            slow_answer_once: Mutex::new(None),
        login: Mutex::new(Some(7)),
        sign_in_count: Mutex::new(0),
        calls: Mutex::new(Vec::new()),
        uploads: Mutex::new(Vec::new()),
    });
    let session2 = Interactive::start(foreign.clone(), &dir, Limits::default());
    session2.send(tools_list(1));
    let r2 = session2.send(post(2, json!({ "round": ".impeccable/mocks/decision/payload.json" })));
    assert_ne!(r2["result"]["isError"], true, "{r2}");
    let body2: Value = serde_json::from_str(r2["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
    assert!(body2.get("artifact").is_none(), "{body2}");
    let lp2 = foreign.calls.lock().unwrap().iter().find(|c| c["name"] == "loop.post").cloned().unwrap();
    assert!(!lp2["arguments"]["notes"].as_str().unwrap_or("").contains("Studio"));
    session2.close();

    // 3. Auth failure on artifact.create or artifact.asset never calls sign_in() or retries under another account.
    for tool_name in ["artifact.asset", "artifact.create"] {
        let auth_fail = Arc::new(StudioService {
            late_pictures: false,
            loop_reply_listed: false,
            closed: false,
            artifact_create_listed: true,
            artifact_asset_listed: true,
            artifact_can_why: None,
            fail_artifact_create: false,
            auth_fail_on: Some(tool_name),
            artifact_url: "https://app.impeccable.style/app/-/artifacts/art-42".into(),
            sign_out_on_reserve: false,
            switch_login_after_create: None,
            fail_answer_once: Mutex::new(false),
            slow_answer_once: Mutex::new(None),
            login: Mutex::new(Some(7)),
            sign_in_count: Mutex::new(0),
            calls: Mutex::new(Vec::new()),
            uploads: Mutex::new(Vec::new()),
        });
        let s = Interactive::start(auth_fail.clone(), &dir, Limits::default());
        s.send(tools_list(1));
        let r = s.send(post(2, json!({ "round": ".impeccable/mocks/decision/payload.json" })));
        assert_ne!(r["result"]["isError"], true, "{tool_name}: {r}");
        assert_eq!(*auth_fail.sign_in_count.lock().unwrap(), 0, "{tool_name}: Studio publish must never trigger sign_in");
        let calls = auth_fail.calls.lock().unwrap().clone();
        assert_eq!(calls.iter().filter(|c| c["name"] == tool_name).count(), 1, "{tool_name}: must not retry");
        assert!(calls.iter().any(|c| c["name"] == "loop.post"), "{tool_name}: loop.post must still run");
        s.close();
    }

    // 4. Studio-only sketch limits (>512 KB sketch or local .ico favicon) skip Studio publish without blocking Loop,
    // both when artifact.create is advertised and when it is absent.
    std::fs::write(decision.join("assets/favicon.ico"), b"ico").unwrap();
    std::fs::write(decision.join("a.html"), "<!doctype html><head><link rel=\"icon\" href=\"assets/favicon.ico\"></head><body>A</body>").unwrap();
    for listed in [true, false] {
        let svc = StudioService::new(listed, false);
        let s = Interactive::start(svc.clone(), &dir, Limits::default());
        s.send(tools_list(1));
        let r = s.send(post(2, json!({ "round": ".impeccable/mocks/decision/payload.json" })));
        assert_ne!(r["result"]["isError"], true, "listed={listed}: {r}");
        let calls = svc.calls.lock().unwrap().clone();
        assert!(!calls.iter().any(|c| c["name"] == "artifact.create"), "listed={listed}: must skip Studio publish");
        assert!(calls.iter().any(|c| c["name"] == "loop.post"), "listed={listed}: Loop card must still post");
        s.close();
    }

    let _ = std::fs::remove_dir_all(&dir);
}

#[cfg(unix)]
#[test]
fn late_pictures_html_round_publishes_studio_artifact_once_posts_loop_reply_and_attaches_to_answer() {
    let dir = project("studio-late-html");
    let decision = dir.join(".impeccable/mocks/decision");
    write_payload_older(&decision, json!({
        "title": "Pick a direction",
        "options": [
            { "id": "editorial", "label": "Editorial", "thesis": "Broadsheet calm.", "picture": "editorial/1440x900.png", "html": "editorial.html" },
            { "id": "atelier", "label": "Atelier", "thesis": "Tactile studio.", "picture": "atelier/1440x900.png", "html": "atelier.html" }
        ]
    }));

    let service = StudioService::late_with_reply();
    let session = Interactive::start(service.clone(), &dir, Limits::default());
    session.send(tools_list(1));
    let posted = session.send(post(2, json!({
        "round": ".impeccable/mocks/decision/payload.json",
        "workspace": "acme",
        "from": "claude",
        "question_key": "look-late"
    })));
    assert_ne!(posted["result"]["isError"], true, "{posted}");
    // Nothing on disk yet: card posts with drawing slots and zero Studio calls so far.
    assert!(!service.calls.lock().unwrap().iter().any(|c| c["name"] == "artifact.create"));

    // Write sketches, local asset, and both shots.
    std::fs::create_dir_all(decision.join("assets")).unwrap();
    std::fs::create_dir_all(decision.join("editorial")).unwrap();
    std::fs::create_dir_all(decision.join("atelier")).unwrap();
    std::fs::write(decision.join("assets/logo.png"), b"logo-bytes").unwrap();
    std::fs::write(decision.join("editorial.html"), "<!doctype html><body><img src=\"assets/logo.png\"></body>").unwrap();
    std::fs::write(decision.join("atelier.html"), "<!doctype html><body><h1>Atelier</h1></body>").unwrap();
    image::RgbImage::from_pixel(120, 80, image::Rgb([20, 40, 60])).save(decision.join("editorial/1440x900.png")).unwrap();
    image::RgbImage::from_pixel(120, 80, image::Rgb([200, 140, 60])).save(decision.join("atelier/1440x900.png")).unwrap();

    // Missing workspace on answer must NOT match a workspace-scoped round (Item B), and must leave it intact.
    let no_ws = session.send(answer_call(3, json!({ "id": "card-1", "wait_seconds": 30 })));
    let no_ws_parsed: Value = serde_json::from_str(no_ws["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
    assert!(no_ws_parsed.get("artifact").is_none(), "omitted workspace must not match acme round: {no_ws_parsed}");

    // Matching workspace receives the deferred Studio artifact.
    let ans = session.send(answer_call(4, json!({ "id": "card-1", "workspace": "acme", "wait_seconds": 30 })));
    assert_ne!(ans["result"]["isError"], true, "{ans}");
    let content = ans["result"]["content"].as_array().unwrap();
    assert_eq!(content.len(), 1, "artifact merges into answer JSON without extra warnings: {ans}");
    let parsed: Value = serde_json::from_str(content[0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(parsed["artifact"], json!({ "id": "art-42", "url": "https://app.impeccable.style/app/-/artifacts/art-42" }));

    let calls = service.calls.lock().unwrap().clone();
    let creates: Vec<&Value> = calls.iter().filter(|c| c["name"] == "artifact.create").collect();
    assert_eq!(creates.len(), 1, "late Studio artifact must publish exactly once: {calls:?}");
    let cargs = &creates[0]["arguments"];
    assert_eq!(cargs["workspace"], "acme");
    assert_eq!(cargs["from"], "claude");
    assert_eq!(cargs["votes"], json!({ "kind": "pick", "items": [{ "id": "A", "label": "Editorial" }, { "id": "B", "label": "Atelier" }] }));
    let index_html = cargs["files"][0]["text"].as_str().unwrap();
    assert!(index_html.contains("@assets/") && !index_html.contains("assets/logo.png"), "{index_html}");

    let replies: Vec<&Value> = calls.iter().filter(|c| c["name"] == "loop.reply").collect();
    assert_eq!(replies.len(), 1, "late Studio publish posts one loop.reply: {calls:?}");
    assert_eq!(replies[0]["arguments"]["id"], "card-1");
    assert_eq!(replies[0]["arguments"]["from"], "claude");
    assert_eq!(replies[0]["arguments"]["request_id"], "studio-card-1");
    assert!(replies[0]["arguments"].get("workspace").is_none(), "loop.reply schema rejects workspace");
    assert_eq!(replies[0]["arguments"]["text"], "[Open interactive preview in Studio](https://app.impeccable.style/app/-/artifacts/art-42)");

    session.close();
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn comp_led_round_ready_and_late_publishes_studio_artifact_and_loop_card() {
    let dir = project("studio-comp");
    let decision = dir.join(".impeccable/mocks/decision");
    image::RgbImage::from_pixel(120, 80, image::Rgb([30, 50, 90])).save(decision.join("alpha.png")).unwrap();
    image::RgbImage::from_pixel(120, 80, image::Rgb([190, 90, 40])).save(decision.join("beta.webp")).unwrap();
    write_payload_older(&decision, json!({
        "title": "Choose a visual comp",
        "options": [
            { "id": "alpha", "label": "Alpha <1>", "thesis": "Warm & crisp.", "comp": ".impeccable/mocks/decision/alpha.png" },
            { "id": "beta", "label": "Beta", "thesis": "Dense poster.", "comp": "beta.webp" }
        ]
    }));

    // 1. Ready comp-led round publishes Studio artifact + Loop looks card with Studio link in notes.
    let service = StudioService::new(true, false);
    let session = Interactive::start(service.clone(), &dir, Limits::default());
    session.send(tools_list(1));
    let reply = session.send(post(2, json!({ "round": ".impeccable/mocks/decision/payload.json", "from": "claude" })));
    assert_ne!(reply["result"]["isError"], true, "{reply}");
    let body: Value = serde_json::from_str(reply["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(body["artifact"], json!({ "id": "art-42", "url": "https://app.impeccable.style/app/-/artifacts/art-42" }));
    assert_eq!(body["looks"], json!({ "A": "alpha", "B": "beta" }));
    let calls = service.calls.lock().unwrap().clone();
    let create = calls.iter().find(|c| c["name"] == "artifact.create").expect("comp round creates Studio artifact");
    let index_html = create["arguments"]["files"][0]["text"].as_str().unwrap();
    assert!(index_html.contains("@assets/") && index_html.contains("Alpha &lt;1&gt;") && index_html.contains("Warm &amp; crisp."), "{index_html}");
    let loop_post = calls.iter().find(|c| c["name"] == "loop.post").unwrap();
    assert!(loop_post["arguments"]["notes"].as_str().unwrap().contains("Open interactive preview in Studio"));
    session.close();

    // 2. Late comp-led round posts drawing slots first, then publishes Studio artifact + loop.reply once comps land (Unix).
    #[cfg(unix)]
    {
        write_payload_older(&decision, json!({
            "title": "Late comps",
            "options": [
                { "id": "one", "label": "One", "thesis": "First comp.", "comp": "late-one.png" },
                { "id": "two", "label": "Two", "thesis": "Second comp.", "comp": "late-two.png" }
            ]
        }));
        let late_svc = StudioService::late_with_reply();
        let late_session = Interactive::start(late_svc.clone(), &dir, Limits::default());
        late_session.send(tools_list(1));
        let posted = late_session.send(post(2, json!({ "round": ".impeccable/mocks/decision/payload.json", "from": "claude", "question_key": "comp-late" })));
        assert_ne!(posted["result"]["isError"], true, "{posted}");
        assert!(!late_svc.calls.lock().unwrap().iter().any(|c| c["name"] == "artifact.create"));
        image::RgbImage::from_pixel(100, 60, image::Rgb([10, 20, 30])).save(decision.join("late-one.png")).unwrap();
        image::RgbImage::from_pixel(100, 60, image::Rgb([90, 80, 70])).save(decision.join("late-two.png")).unwrap();
        let ans = late_session.send(answer_call(3, json!({ "id": "card-1", "wait_seconds": 30 })));
        let ans_body: Value = serde_json::from_str(ans["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
        assert_eq!(ans_body["artifact"], json!({ "id": "art-42", "url": "https://app.impeccable.style/app/-/artifacts/art-42" }));
        let late_calls = late_svc.calls.lock().unwrap().clone();
        assert_eq!(late_calls.iter().filter(|c| c["name"] == "artifact.create").count(), 1);
        assert_eq!(late_calls.iter().filter(|c| c["name"] == "loop.reply").count(), 1);
        late_session.close();
    }

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn closed_loop_prefers_studio_artifact_and_probes_artifact_can_when_unavailable() {
    let dir = project("studio-closed-loop");
    let decision = dir.join(".impeccable/mocks/decision");
    std::fs::write(decision.join("a.png"), b"png-a").unwrap();
    std::fs::write(decision.join("b.png"), b"png-b").unwrap();
    std::fs::write(decision.join("a.html"), "<!doctype html><body>A</body>").unwrap();
    std::fs::write(decision.join("b.html"), "<!doctype html><body>B</body>").unwrap();
    write_payload_older(&decision, json!({
        "title": "Pick a look",
        "options": [
            { "id": "a", "label": "Alpha", "picture": "a.png", "html": "a.html" },
            { "id": "b", "label": "Beta", "picture": "b.png", "html": "b.html" }
        ]
    }));

    // A. Ready HTML round + closed Loop + artifact.create: points straight to the live Studio URL.
    let closed_ready = Arc::new(StudioService {
        late_pictures: false,
        loop_reply_listed: false,
        closed: true,
        artifact_create_listed: true,
        artifact_asset_listed: true,
        artifact_can_why: None,
        fail_artifact_create: false,
        auth_fail_on: None,
        artifact_url: "https://app.impeccable.style/app/-/artifacts/art-42".into(),
        sign_out_on_reserve: false,
        switch_login_after_create: None,
        fail_answer_once: Mutex::new(false),
            slow_answer_once: Mutex::new(None),
        login: Mutex::new(Some(1)),
        sign_in_count: Mutex::new(0),
        calls: Mutex::new(Vec::new()),
        uploads: Mutex::new(Vec::new()),
    });
    let s1 = Interactive::start(closed_ready.clone(), &dir, Limits::default());
    s1.send(tools_list(1));
    let r1 = s1.send(post(2, json!({ "round": ".impeccable/mocks/decision/payload.json" })));
    let b1: Value = serde_json::from_str(r1["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
    let n1 = b1["loop"]["next"].as_str().unwrap();
    assert!(n1.contains("https://app.impeccable.style/app/-/artifacts/art-42") && n1.contains("artifact.votes"), "{n1}");
    assert_eq!(b1["artifact"]["id"], "art-42");
    assert!(!closed_ready.calls.lock().unwrap().iter().any(|c| c["name"] == "artifact.can"));
    s1.close();

    // B. Late round (not yet written) + closed Loop + artifact.create: instructs artifact.create before serve-question.
    write_payload_older(&decision, json!({
        "title": "Pick a look",
        "options": [
            { "id": "a", "label": "Alpha", "picture": "missing-a/1440x900.png", "html": "missing-a.html" },
            { "id": "b", "label": "Beta", "picture": "missing-b/1440x900.png", "html": "missing-b.html" }
        ]
    }));
    let closed_late = Arc::new(StudioService {
        late_pictures: true,
        loop_reply_listed: true,
        closed: true,
        artifact_create_listed: true,
        artifact_asset_listed: true,
        artifact_can_why: None,
        fail_artifact_create: false,
        auth_fail_on: None,
        artifact_url: "https://app.impeccable.style/app/-/artifacts/art-42".into(),
        sign_out_on_reserve: false,
        switch_login_after_create: None,
        fail_answer_once: Mutex::new(false),
            slow_answer_once: Mutex::new(None),
        login: Mutex::new(Some(1)),
        sign_in_count: Mutex::new(0),
        calls: Mutex::new(Vec::new()),
        uploads: Mutex::new(Vec::new()),
    });
    let s2 = Interactive::start(closed_late.clone(), &dir, Limits::default());
    s2.send(tools_list(1));
    let r2 = s2.send(post(2, json!({ "round": ".impeccable/mocks/decision/payload.json" })));
    let b2: Value = serde_json::from_str(r2["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
    let n2 = b2["loop"]["next"].as_str().unwrap();
    assert!(n2.contains("artifact.create") && n2.contains("serve-question --start --payload") && !n2.contains("--ready"), "{n2}");
    s2.close();

    // C. Closed Loop without artifact.create: probes artifact.can once and surfaces its plain reason.
    write_payload_older(&decision, json!({
        "title": "Pick a look",
        "options": [
            { "id": "a", "label": "Alpha", "picture": "a.png", "html": "a.html" },
            { "id": "b", "label": "Beta", "picture": "b.png", "html": "b.html" }
        ]
    }));
    let closed_unlisted = Arc::new(StudioService {
        late_pictures: false,
        loop_reply_listed: false,
        closed: true,
        artifact_create_listed: false,
        artifact_asset_listed: false,
        artifact_can_why: Some("Run impeccable login and allow Make artifacts.".into()),
        fail_artifact_create: false,
        auth_fail_on: None,
        artifact_url: "https://app.impeccable.style/app/-/artifacts/art-42".into(),
        sign_out_on_reserve: false,
        switch_login_after_create: None,
        fail_answer_once: Mutex::new(false),
            slow_answer_once: Mutex::new(None),
        login: Mutex::new(Some(1)),
        sign_in_count: Mutex::new(0),
        calls: Mutex::new(Vec::new()),
        uploads: Mutex::new(Vec::new()),
    });
    let s3 = Interactive::start(closed_unlisted.clone(), &dir, Limits::default());
    s3.send(tools_list(1));
    let r3 = s3.send(post(2, json!({ "round": ".impeccable/mocks/decision/payload.json" })));
    let b3: Value = serde_json::from_str(r3["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
    let n3 = b3["loop"]["next"].as_str().unwrap();
    assert!(n3.contains("Run impeccable login and allow Make artifacts.") && n3.contains("serve-question --start --ready"), "{n3}");
    assert_eq!(closed_unlisted.calls.lock().unwrap().iter().filter(|c| c["name"] == "artifact.can").count(), 1);
    assert_eq!(*closed_unlisted.sign_in_count.lock().unwrap(), 0);
    s3.close();

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn late_studio_aborts_on_sign_out_auth_failure_or_post_land_symlink_escape() {
    let dir = project("studio-late-sec");
    let decision = dir.join(".impeccable/mocks/decision");

    // 1. Sign-out before late shots land aborts late Studio publication cleanly with zero sign_in().
    write_payload_older(&decision, json!({
        "title": "Pick a look",
        "options": [
            { "id": "a", "label": "Alpha", "picture": "s1a/1440x900.png", "html": "s1a.html" },
            { "id": "b", "label": "Beta", "picture": "s1b/1440x900.png", "html": "s1b.html" }
        ]
    }));
    let signed_out = StudioService::late_with_reply();
    let s1 = Interactive::start(signed_out.clone(), &dir, Limits::default());
    s1.send(tools_list(1));
    s1.send(post(2, json!({ "round": ".impeccable/mocks/decision/payload.json", "question_key": "sec1" })));
    // Account signs out while sketches are being drawn.
    *signed_out.login.lock().unwrap() = None;
    std::fs::create_dir_all(decision.join("s1a")).unwrap();
    std::fs::create_dir_all(decision.join("s1b")).unwrap();
    std::fs::write(decision.join("s1a.html"), "<!doctype html><body>A</body>").unwrap();
    std::fs::write(decision.join("s1b.html"), "<!doctype html><body>B</body>").unwrap();
    image::RgbImage::from_pixel(80, 60, image::Rgb([10, 20, 30])).save(decision.join("s1a/1440x900.png")).unwrap();
    image::RgbImage::from_pixel(80, 60, image::Rgb([40, 50, 60])).save(decision.join("s1b/1440x900.png")).unwrap();
    let a1 = s1.send(answer_call(3, json!({ "id": "card-1", "wait_seconds": 30 })));
    let b1: Value = serde_json::from_str(a1["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
    assert!(b1.get("artifact").is_none(), "{b1}");
    let c1 = signed_out.calls.lock().unwrap().clone();
    assert!(!c1.iter().any(|c| matches!(c["name"].as_str(), Some("artifact.create" | "artifact.asset" | "loop.reply"))), "{c1:?}");
    assert_eq!(*signed_out.sign_in_count.lock().unwrap(), 0);
    s1.close();

    // 2. Auth failure on late artifact.create never calls sign_in().
    write_payload_older(&decision, json!({
        "title": "Pick a look",
        "options": [
            { "id": "a", "label": "Alpha", "picture": "s2a/1440x900.png", "html": "s2a.html" },
            { "id": "b", "label": "Beta", "picture": "s2b/1440x900.png", "html": "s2b.html" }
        ]
    }));
    let auth_fail = Arc::new(StudioService {
        late_pictures: true,
        loop_reply_listed: true,
        closed: false,
        artifact_create_listed: true,
        artifact_asset_listed: true,
        artifact_can_why: None,
        fail_artifact_create: false,
        auth_fail_on: Some("artifact.create"),
        artifact_url: "https://app.impeccable.style/app/-/artifacts/art-42".into(),
        sign_out_on_reserve: false,
        switch_login_after_create: None,
        fail_answer_once: Mutex::new(false),
            slow_answer_once: Mutex::new(None),
        login: Mutex::new(Some(1)),
        sign_in_count: Mutex::new(0),
        calls: Mutex::new(Vec::new()),
        uploads: Mutex::new(Vec::new()),
    });
    let s2 = Interactive::start(auth_fail.clone(), &dir, Limits::default());
    s2.send(tools_list(1));
    s2.send(post(2, json!({ "round": ".impeccable/mocks/decision/payload.json", "question_key": "sec2" })));
    std::fs::create_dir_all(decision.join("s2a")).unwrap();
    std::fs::create_dir_all(decision.join("s2b")).unwrap();
    std::fs::write(decision.join("s2a.html"), "<!doctype html><body>A</body>").unwrap();
    std::fs::write(decision.join("s2b.html"), "<!doctype html><body>B</body>").unwrap();
    image::RgbImage::from_pixel(80, 60, image::Rgb([10, 20, 30])).save(decision.join("s2a/1440x900.png")).unwrap();
    image::RgbImage::from_pixel(80, 60, image::Rgb([40, 50, 60])).save(decision.join("s2b/1440x900.png")).unwrap();
    let a2 = s2.send(answer_call(3, json!({ "id": "card-1", "wait_seconds": 30 })));
    let b2: Value = serde_json::from_str(a2["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
    assert!(b2.get("artifact").is_none(), "{b2}");
    assert_eq!(*auth_fail.sign_in_count.lock().unwrap(), 0);
    assert!(!auth_fail.calls.lock().unwrap().iter().any(|c| c["name"] == "loop.reply"));
    s2.close();

    // 3. Symlinked HTML sketch written after loop.post fails closed and uploads nothing to Studio.
    #[cfg(unix)]
    {
        std::fs::write(dir.join("secret.html"), "<!doctype html><body>secret</body>").unwrap();
        write_payload_older(&decision, json!({
            "title": "Pick a look",
            "options": [
                { "id": "a", "label": "Alpha", "picture": "s3a/1440x900.png", "html": "s3a.html" },
                { "id": "b", "label": "Beta", "picture": "s3b/1440x900.png", "html": "s3b.html" }
            ]
        }));
        let symlink_svc = StudioService::late_with_reply();
        let s3 = Interactive::start(symlink_svc.clone(), &dir, Limits::default());
        s3.send(tools_list(1));
        s3.send(post(2, json!({ "round": ".impeccable/mocks/decision/payload.json", "question_key": "sec3" })));
        std::fs::create_dir_all(decision.join("s3a")).unwrap();
        std::fs::create_dir_all(decision.join("s3b")).unwrap();
        std::os::unix::fs::symlink(dir.join("secret.html"), decision.join("s3a.html")).unwrap();
        std::fs::write(decision.join("s3b.html"), "<!doctype html><body>B</body>").unwrap();
        image::RgbImage::from_pixel(80, 60, image::Rgb([10, 20, 30])).save(decision.join("s3a/1440x900.png")).unwrap();
        image::RgbImage::from_pixel(80, 60, image::Rgb([40, 50, 60])).save(decision.join("s3b/1440x900.png")).unwrap();
        let a3 = s3.send(answer_call(3, json!({ "id": "card-1", "wait_seconds": 30 })));
        let b3: Value = serde_json::from_str(a3["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
        assert!(b3.get("artifact").is_none(), "{b3}");
        let c3 = symlink_svc.calls.lock().unwrap().clone();
        assert!(!c3.iter().any(|c| matches!(c["name"].as_str(), Some("artifact.create" | "artifact.asset" | "loop.reply"))), "{c3:?}");
        s3.close();
    }

    let _ = std::fs::remove_dir_all(&dir);
}

#[cfg(unix)]
#[test]
fn unscoped_or_other_account_answer_never_receives_artifact_and_ready_repost_reuses_deferred_artifact() {
    let dir = project("studio-scope-dedup");
    let decision = dir.join(".impeccable/mocks/decision");
    write_payload_older(&decision, json!({
        "title": "Pick a direction",
        "options": [
            { "id": "editorial", "label": "Editorial", "thesis": "Broadsheet calm.", "picture": "ed/1440x900.png", "html": "ed.html" },
            { "id": "atelier", "label": "Atelier", "thesis": "Tactile studio.", "picture": "at/1440x900.png", "html": "at.html" }
        ]
    }));

    let service = StudioService::late_with_reply();
    let session = Interactive::start(service.clone(), &dir, Limits::default());
    session.send(tools_list(1));
    let posted = session.send(post(2, json!({
        "round": ".impeccable/mocks/decision/payload.json",
        "workspace": "acme",
        "from": "claude",
        "question_key": "shared-qk"
    })));
    assert_ne!(posted["result"]["isError"], true, "{posted}");

    std::fs::create_dir_all(decision.join("ed")).unwrap();
    std::fs::create_dir_all(decision.join("at")).unwrap();
    std::fs::write(decision.join("ed.html"), "<!doctype html><body>Editorial</body>").unwrap();
    std::fs::write(decision.join("at.html"), "<!doctype html><body>Atelier</body>").unwrap();
    image::RgbImage::from_pixel(100, 70, image::Rgb([30, 60, 90])).save(decision.join("ed/1440x900.png")).unwrap();
    image::RgbImage::from_pixel(100, 70, image::Rgb([190, 90, 40])).save(decision.join("at/1440x900.png")).unwrap();

    // Wait for deferred Studio publish to finish.
    let until = Instant::now() + Duration::from_secs(10);
    while !service.calls.lock().unwrap().iter().any(|c| c["name"] == "loop.reply") && Instant::now() < until {
        std::thread::sleep(Duration::from_millis(50));
    }
    assert_eq!(service.calls.lock().unwrap().iter().filter(|c| c["name"] == "artifact.create").count(), 1);

    // 1. Unscoped loop.answer({}) under login 1 must NOT attach the artifact (and must not consume it).
    let unscoped = session.send(answer_call(3, json!({ "wait_seconds": 0 })));
    let u_body: Value = serde_json::from_str(unscoped["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
    assert!(u_body.get("artifact").is_none(), "unscoped answer must not receive artifact: {u_body}");

    // 2. Scoped loop.answer under account 2 must NOT receive account 1's artifact (and must not consume it).
    *service.login.lock().unwrap() = Some(2);
    let other_acct = session.send(answer_call(4, json!({ "id": "card-1", "workspace": "acme", "wait_seconds": 0 })));
    let o_body: Value = serde_json::from_str(other_acct["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
    assert!(o_body.get("artifact").is_none(), "other account must not receive artifact: {o_body}");

    // 3. Re-posting the exact same unchanged now-ready round under login 1 reuses art-42 without calling artifact.create a second time.
    *service.login.lock().unwrap() = Some(1);
    let repost = session.send(post(5, json!({
        "round": ".impeccable/mocks/decision/payload.json",
        "workspace": "acme",
        "from": "claude",
        "question_key": "shared-qk"
    })));
    assert_ne!(repost["result"]["isError"], true, "{repost}");
    let r_body: Value = serde_json::from_str(repost["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(r_body["artifact"], json!({ "id": "art-42", "url": "https://app.impeccable.style/app/-/artifacts/art-42" }));
    assert_eq!(
        service.calls.lock().unwrap().iter().filter(|c| c["name"] == "artifact.create").count(),
        1,
        "unchanged ready re-post must reuse existing Studio artifact instead of creating a duplicate"
    );

    // 4. Item E: rewriting a sketch invalidates reuse, publishes a fresh artifact (art-43), and binds card-1 to art-43.
    std::fs::write(decision.join("ed.html"), "<!doctype html><body>Editorial v2</body>").unwrap();
    let repost_v2 = session.send(post(6, json!({
        "round": ".impeccable/mocks/decision/payload.json",
        "workspace": "acme",
        "from": "claude",
        "question_key": "shared-qk"
    })));
    assert_ne!(repost_v2["result"]["isError"], true, "{repost_v2}");
    let r2_body: Value = serde_json::from_str(repost_v2["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(r2_body["artifact"], json!({ "id": "art-43", "url": "https://app.impeccable.style/app/-/artifacts/art-43" }));
    assert_eq!(
        service.calls.lock().unwrap().iter().filter(|c| c["name"] == "artifact.create").count(),
        2,
        "rewritten sketch must not reuse stale Studio artifact"
    );

    // 5. Item F: an error loop.answer does NOT consume the updated artifact; the next successful answer receives art-43 (not stale art-42).
    *service.fail_answer_once.lock().unwrap() = true;
    let err_ans = session.send(answer_call(7, json!({ "id": "card-1", "workspace": "acme", "wait_seconds": 0 })));
    assert_eq!(err_ans["result"]["isError"], true, "{err_ans}");

    let scoped = session.send(answer_call(8, json!({ "id": "card-1", "workspace": "acme", "wait_seconds": 0 })));
    let s_body: Value = serde_json::from_str(scoped["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(s_body["artifact"], json!({ "id": "art-43", "url": "https://app.impeccable.style/app/-/artifacts/art-43" }));

    session.close();
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn account_switch_between_eager_publish_and_loop_post_drops_studio_link() {
    let dir = project("studio-switch-drop-link");
    let decision = dir.join(".impeccable/mocks/decision");
    std::fs::write(decision.join("a.png"), b"png-a").unwrap();
    std::fs::write(decision.join("b.png"), b"png-b").unwrap();
    std::fs::write(decision.join("a.html"), "<!doctype html><body>A</body>").unwrap();
    std::fs::write(decision.join("b.html"), "<!doctype html><body>B</body>").unwrap();
    write_payload_older(&decision, json!({
        "title": "Pick a look",
        "options": [
            { "id": "a", "label": "Alpha", "picture": "a.png", "html": "a.html" },
            { "id": "b", "label": "Beta", "picture": "b.png", "html": "b.html" }
        ]
    }));

    // Login switches from account 1 -> account 2 right after artifact.create succeeds, before loop.post sends.
    let service = Arc::new(StudioService {
        late_pictures: false,
        loop_reply_listed: false,
        closed: false,
        artifact_create_listed: true,
        artifact_asset_listed: true,
        artifact_can_why: None,
        fail_artifact_create: false,
        auth_fail_on: None,
        artifact_url: "https://app.impeccable.style/app/-/artifacts/art-42".into(),
        sign_out_on_reserve: false,
        switch_login_after_create: Some(2),
        fail_answer_once: Mutex::new(false),
            slow_answer_once: Mutex::new(None),
        login: Mutex::new(Some(1)),
        sign_in_count: Mutex::new(0),
        calls: Mutex::new(Vec::new()),
        uploads: Mutex::new(Vec::new()),
    });
    let session = Interactive::start(service.clone(), &dir, Limits::default());
    session.send(tools_list(1));
    let reply = session.send(post(2, json!({ "round": ".impeccable/mocks/decision/payload.json", "from": "claude" })));
    assert_ne!(reply["result"]["isError"], true, "{reply}");
    let body: Value = serde_json::from_str(reply["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
    assert!(body.get("artifact").is_none(), "switched account must not receive account 1's artifact: {body}");
    let loop_post = service.calls.lock().unwrap().iter().find(|c| c["name"] == "loop.post").cloned().expect("plain loop.post ran");
    assert!(
        !loop_post["arguments"]["notes"].as_str().unwrap_or("").contains("Studio"),
        "switched account's Loop card must not carry account 1's Studio link: {loop_post}"
    );

    session.close();
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn mixed_html_sketch_and_comp_round_publishes_studio_artifact() {
    let dir = project("studio-mixed");
    let decision = dir.join(".impeccable/mocks/decision");
    std::fs::create_dir_all(decision.join("assets")).unwrap();
    std::fs::write(decision.join("assets/logo.png"), b"logo-bytes").unwrap();
    std::fs::write(decision.join("sketch.html"), "<!doctype html><body><img src=\"assets/logo.png\"><h1>Sketch</h1></body>").unwrap();
    image::RgbImage::from_pixel(120, 80, image::Rgb([30, 60, 90])).save(decision.join("sketch.png")).unwrap();
    image::RgbImage::from_pixel(120, 80, image::Rgb([200, 120, 40])).save(decision.join("comp.webp")).unwrap();
    write_payload_older(&decision, json!({
        "title": "Mixed round",
        "options": [
            { "id": "live", "label": "Live HTML", "thesis": "Interactive sketch.", "picture": "sketch.png", "html": "sketch.html" },
            { "id": "visual", "label": "Visual Comp", "thesis": "Generated comp.", "comp": "comp.webp" }
        ]
    }));

    let service = StudioService::new(true, false);
    let session = Interactive::start(service.clone(), &dir, Limits::default());
    session.send(tools_list(1));
    let reply = session.send(post(2, json!({ "round": ".impeccable/mocks/decision/payload.json", "from": "claude" })));
    assert_ne!(reply["result"]["isError"], true, "{reply}");
    let body: Value = serde_json::from_str(reply["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(body["artifact"], json!({ "id": "art-42", "url": "https://app.impeccable.style/app/-/artifacts/art-42" }));

    let calls = service.calls.lock().unwrap().clone();
    let create = calls.iter().find(|c| c["name"] == "artifact.create").expect("mixed round creates Studio artifact");
    let files = create["arguments"]["files"].as_array().unwrap();
    assert_eq!(files.len(), 2);
    let html_a = files[0]["text"].as_str().unwrap();
    let html_b = files[1]["text"].as_str().unwrap();
    assert!(html_a.contains("<h1>Sketch</h1>") && html_a.contains("@assets/") && !html_a.contains("assets/logo.png"), "{html_a}");
    assert!(html_b.contains("<figure>") && html_b.contains("Visual Comp") && html_b.contains("@assets/"), "{html_b}");

    session.close();
    let _ = std::fs::remove_dir_all(&dir);
}
