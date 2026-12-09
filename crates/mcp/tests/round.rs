//! A design round to Loop in one call (REN-3035): `loop.post` with `round` posts the looks as one card and sends
//! their pictures from here; the agent reads the card and which letter is which look, never an upload address.
use impeccable_mcp::{serve_session, Failure, Upstream};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::path::Path;
use std::sync::{Arc, Mutex};

/// The account service: lists `loop.post` (or doesn't), takes a post and answers with a place for each picture, and
/// records every call and upload.
struct Service {
    loop_listed: bool,
    calls: Mutex<Vec<Value>>,
    uploads: Mutex<Vec<(String, String, usize)>>,
}
impl Service {
    fn new(loop_listed: bool) -> Arc<Self> {
        Arc::new(Service { loop_listed, calls: Mutex::new(Vec::new()), uploads: Mutex::new(Vec::new()) })
    }
}
impl Upstream for Service {
    fn call(&self, r: &Value) -> Result<Value, Failure> {
        let result = match r["method"].as_str() {
            Some("tools/list") if self.loop_listed => json!({ "tools": [{ "name": "loop.post", "inputSchema": { "type": "object", "properties": { "title": {} } } }, { "name": "taste.get" }] }),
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
        self.uploads.lock().unwrap().push((url.to_string(), content_type.to_string(), bytes.len()));
        Ok(())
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

fn post(id: u32, args: Value) -> Value {
    json!({ "jsonrpc": "2.0", "id": id, "method": "tools/call", "params": { "name": "loop.post", "arguments": args } })
}

fn project(name: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("impeccable-round-e2e-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join(".impeccable/mocks/decision")).unwrap();
    for (file, bytes) in [("assigned.png", 1000), ("zine.webp", 2000), ("canon.png", 3000)] {
        std::fs::write(dir.join(".impeccable/mocks/decision").join(file), vec![7u8; bytes]).unwrap();
    }
    let look = |id: &str, label: &str, file: &str| json!({ "id": id, "label": label, "thesis": format!("{label} in one sentence."), "picture": format!(".impeccable/mocks/decision/{file}") });
    let payload = json!({ "title": "Pick a look for Cutting Board",
        "options": [look("assigned", "Tin label", "assigned.png"), look("zine", "Photocopied zine", "zine.webp")],
        "canonCard": { "label": "The usual", "thesis": "What most shops look like.", "picture": ".impeccable/mocks/decision/canon.png" } });
    std::fs::write(dir.join(".impeccable/mocks/decision/payload.json"), payload.to_string()).unwrap();
    dir
}

// Catches a round that takes more than one call, a picture's bytes or upload address reaching the model, the agent's
// own post fields (from, question_key) lost on the way, and a pick the agent can't map back to a card id.
#[test]
fn one_post_sends_three_looks_and_their_pictures() {
    let dir = project("one");
    let service = Service::new(true);
    let replies = talk(&service, &dir, &[
        json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/list" }),
        post(2, json!({ "round": ".impeccable/mocks/decision/payload.json", "from": "my-session", "question_key": "look", "priority": "normal", "wait_seconds": 20 })),
    ]);

    // The listed loop.post takes a round.
    let listed = replies[0]["result"]["tools"].as_array().unwrap().iter().find(|t| t["name"] == "loop.post").unwrap().clone();
    assert!(listed["inputSchema"]["properties"]["round"]["description"].as_str().unwrap().contains("payload"));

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
    let uploads: Vec<(String, usize)> = service.uploads.lock().unwrap().iter().map(|u| (u.1.clone(), u.2)).collect();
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
    let service = Service::new(true);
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
        std::fs::write(dir.join(".impeccable/mocks/decision/payload.json"), payload.to_string()).unwrap();
        let replies = talk(&service, &dir, &[post(at as u32 + 1, json!({ "round": ".impeccable/mocks/decision/payload.json" }))]);
        assert_eq!(replies[0]["result"]["isError"], true, "{picture}");
        assert!(replies[0]["result"]["content"][0]["text"].as_str().unwrap().contains("outside the payload's folder"), "{picture}: {}", replies[0]);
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
    let replies = talk(&without, &dir, &[json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/list" })]);
    assert!(!replies[0].to_string().contains("round"), "{}", replies[0]);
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
    std::fs::write(decision.join("payload.json"), payload.to_string()).unwrap();
    let service = Service::new(true);
    let replies = talk(&service, &dir, &[post(1, json!({ "round": ".impeccable/mocks/decision/payload.json", "from": "s", "question_key": "look", "wait_seconds": 20 }))]);

    // Posted at once with the late look declared at the cap, and no wait while it is drawing.
    let calls = service.calls.lock().unwrap().clone();
    assert_eq!(calls.iter().map(|c| c["name"].as_str().unwrap()).collect::<Vec<_>>(), ["loop.post"]);
    assert_eq!(calls[0]["arguments"]["attachments"], json!([{ "id": "look-a", "format": "png", "bytes": 1000 }, { "id": "look-b", "format": "webp", "bytes": 1_500_000 }]));
    let said: Vec<&str> = replies[0]["result"]["content"].as_array().unwrap().iter().filter_map(|c| c["text"].as_str()).collect();
    assert!(said.iter().any(|t| t.contains("still drawing") && t.contains("loop.answer")), "{said:?}");
    assert_eq!(service.uploads.lock().unwrap().len(), 1, "only the look on disk goes up at once");

    // The shot lands, wider than the card takes; it goes to its own slot as a webp, fitted.
    std::fs::create_dir_all(decision.join("zine")).unwrap();
    image::RgbImage::from_pixel(2600, 160, image::Rgb([20, 40, 60])).save(decision.join("zine/1440x900.png")).unwrap();
    let until = std::time::Instant::now() + std::time::Duration::from_secs(30);
    while service.uploads.lock().unwrap().len() < 2 && std::time::Instant::now() < until {
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
    let uploads = service.uploads.lock().unwrap().clone();
    assert_eq!(uploads.len(), 2, "the late look landed");
    assert!(uploads[1].0.ends_with("token=look-b") && uploads[1].1 == "image/webp" && uploads[1].2 as u64 <= 1_500_000, "{:?}", uploads[1]);
    let _ = std::fs::remove_dir_all(&dir);
}
