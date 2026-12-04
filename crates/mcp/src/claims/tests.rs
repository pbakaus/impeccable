use super::*;
use std::os::unix::fs::PermissionsExt;

const SESSION: &str = "0b5c6f4e-2c1d-4a8e-9f3b-7d6e5c4b3a21";
const USER: &str = "01a18631-cef8-710a-a804-1e4ec1422235";
const DELIVERY: &str = "11111111-2222-4333-8444-555555555555";

type Script = Arc<dyn Fn(&Value) -> Result<Value, Answer> + Send + Sync>;
/// The claims door as a script: every body it gets is kept, and `answer` says what it replies.
struct Fake {
    log: Mutex<Vec<Value>>,
    answer: Script,
    switch: Option<bool>,
}
impl Door for Fake {
    fn post(&self, body: &Value, _deadline: Duration) -> Result<Value, Answer> {
        self.log.lock().unwrap().push(body.clone());
        (self.answer)(body)
    }
    fn issuer(&self) -> Option<String> {
        Some("https://api.impeccable-staging.style".into())
    }
    fn switch(&self) -> Option<bool> {
        self.switch
    }
}
fn fake(answer: impl Fn(&Value) -> Result<Value, Answer> + Send + Sync + 'static) -> Arc<Fake> {
    Arc::new(Fake { log: Mutex::default(), answer: Arc::new(answer), switch: Some(true) })
}
fn grants(body: &Value) -> Result<Value, Answer> {
    Ok(match body["action"].as_str() {
        Some("claim") => json!({ "claim": "c1aim-1", "generation": 7, "leaseSeconds": 60, "userId": USER }),
        _ => json!({ "ok": true, "leaseSeconds": 60 }),
    })
}
fn actions(f: &Fake) -> Vec<String> {
    f.log.lock().unwrap().iter().map(|b| b["action"].as_str().unwrap_or("").to_string()).collect()
}
/// Whether `f` comes true within three seconds.
fn soon(f: impl Fn() -> bool) -> bool {
    let until = std::time::Instant::now() + Duration::from_secs(3);
    while std::time::Instant::now() < until {
        if f() {
            return true;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    f()
}

struct Dir {
    root: PathBuf,
}
impl Dir {
    fn new(tag: &str) -> Dir {
        let root = std::env::temp_dir().join(format!("impeccable-claims-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("home/Library/Application Support/Impeccable Reviews/Loop")).unwrap();
        std::fs::create_dir_all(root.join("impeccable")).unwrap();
        Dir { root }
    }
    fn loop_root(&self) -> PathBuf {
        loop_root(&HashMap::from([("HOME".to_string(), self.root.join("home").display().to_string())])).unwrap()
    }
    fn place(&self, name: Option<&str>) -> Place {
        let hash = session_hash("claude", SESSION);
        Place {
            harness: "claude",
            session: SESSION.into(),
            project: "a".repeat(64),
            branch: Some("main".into()),
            folder: Some("web".into()),
            installation: Some(installation(&self.root.join("impeccable")).unwrap()),
            home: self.root.join("impeccable"),
            proof: self.loop_root().join("claims").join(format!("{hash}.json")),
            rebind: self.root.join("impeccable/claims").join(format!("{hash}.json")),
            name: name.map(str::to_string),
        }
    }
    fn record(&self, name: &str, record: Value, mode: u32) {
        let path = self.loop_root().join(name);
        std::fs::write(&path, record.to_string()).unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(mode)).unwrap();
    }
}
impl Drop for Dir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

fn read(p: &Path) -> Option<Value> {
    serde_json::from_slice(&std::fs::read(p).ok()?).ok()
}
fn mode(p: &Path) -> u32 {
    std::fs::metadata(p).unwrap().permissions().mode() & 0o777
}

// Catches a record for another process (a reused pid, another start) taken for this session's, and a record anyone
// could have written read at all.
#[test]
fn finds_the_session_only_from_a_private_record_that_names_this_process() {
    let d = Dir::new("find");
    let h = Harness { name: "claude", pid: 4242, started: Some((1_764_000_000, 123_456)), lstart: "Thu Nov 27 09:00:00 2026".into(), session_name: None };
    let mine = json!({ "pid": 4242, "startSec": 1_764_000_000u64, "startUsec": 123_456 });
    assert!(record_matches(&mine, &h));
    assert!(!record_matches(&json!({ "pid": 4242, "startSec": 1_764_000_000u64, "startUsec": 1 }), &h));
    assert!(!record_matches(&json!({ "pid": 4243, "start": "Thu Nov 27 09:00:00 2026" }), &h));
    assert!(record_matches(&json!({ "pid": 4242, "start": "Thu Nov  27 09:00:00 2026" }), &h));
    assert!(!record_matches(&json!({ "pid": 4242, "startSec": 1, "start": "Thu Nov 27 09:00:00 2026" }), &h));
    d.record(&format!("claude-{SESSION}.json"), mine.clone(), 0o644);
    d.record("claude-not-a-session.json", mine.clone(), 0o600);
    d.record(&format!("codex-{SESSION}.json"), mine.clone(), 0o600);
    assert_eq!(harness_session(&d.loop_root(), &h), None);
    d.record(&format!("claude-{SESSION}.json"), mine, 0o600);
    assert_eq!(harness_session(&d.loop_root(), &h).as_deref(), Some(SESSION));
}

// Catches two processes starting together each making an installation handle, and an installation file left empty by
// a cut-off write keeping every later start from claiming.
#[test]
fn one_installation_handle_per_home() {
    let d = Dir::new("installation");
    let home = d.root.join("impeccable");
    let handles: Vec<_> = (0..8).map(|_| { let h = home.clone(); std::thread::spawn(move || installation(&h)) }).collect();
    let got: std::collections::BTreeSet<_> = handles.into_iter().map(|t| t.join().unwrap().unwrap()).collect();
    assert_eq!(got.len(), 1, "{got:?}");
    std::fs::write(home.join("installation"), "").unwrap();
    let made = installation(&home).unwrap();
    assert!(handle_ok(&made));
    assert_eq!(installation(&home), Some(made));
}

// Catches a claim sent without its handles or session, a proof Loop would refuse, the header sent while nothing is
// held, a receipt for a claim not held, and a session end that leaves Loop a proof or a rebind file.
#[test]
fn claims_proves_receipts_and_releases() {
    let d = Dir::new("life");
    let place = d.place(Some("web"));
    let door = fake(grants);
    let claims = Claims::start(door.clone(), { let p = place.clone(); move || Some(p) }).unwrap();
    assert!(soon(|| claims.instance().is_some()));
    let instance = claims.instance().unwrap();
    let claim = door.log.lock().unwrap()[0].clone();
    assert_eq!(claim["instance"], json!(instance));
    assert_eq!(claim["installation"], json!(place.installation.as_deref().unwrap()));
    assert_eq!((claim["name"].as_str(), claim["session"].as_str()), (Some("web"), Some(SESSION)));
    assert_eq!(claim["context"], json!({ "harness": "claude", "branch": "main", "folder": "web" }));
    assert!(soon(|| read(&place.proof).is_some()));
    assert_eq!(
        read(&place.proof).unwrap(),
        json!({ "harness": "claude", "session": SESSION, "claimId": "c1aim-1", "generation": "7", "userId": USER, "issuer": "https://api.impeccable-staging.style" })
    );
    assert_eq!(mode(&place.proof), 0o600);
    assert_eq!(read(&place.rebind), Some(json!({ "name": "web", "claim": "c1aim-1" })));
    // No handle on disk.
    assert!(!std::fs::read_to_string(&place.proof).unwrap().contains(&instance));

    claims.received(vec![DELIVERY.into()]);
    assert!(soon(|| actions(&door).contains(&"receipt".to_string())));
    let receipt = door.log.lock().unwrap().iter().find(|b| b["action"] == "receipt").cloned().unwrap();
    assert_eq!(receipt, json!({ "action": "receipt", "claim": "c1aim-1", "generation": "7", "instance": instance, "deliveries": [DELIVERY] }));

    claims.stop();
    assert_eq!(actions(&door).last().map(String::as_str), Some("release"));
    assert!(claims.instance().is_none());
    assert!(!place.proof.exists() && !place.rebind.exists());
}

// Catches (review of #1801, finding 2) a released session removing a rebind file a newer claim wrote since.
#[test]
fn a_release_leaves_a_rebind_file_another_claim_wrote() {
    let d = Dir::new("rebind");
    let place = d.place(Some("web"));
    let door = fake(grants);
    let claims = Claims::start(door.clone(), { let p = place.clone(); move || Some(p) }).unwrap();
    assert!(soon(|| read(&place.rebind).is_some()));
    write_private(&place.rebind, json!({ "name": "web", "claim": "c1aim-2" }).to_string().as_bytes());
    claims.stop();
    assert_eq!(actions(&door).last().map(String::as_str), Some("release"));
    assert_eq!(read(&place.rebind), Some(json!({ "name": "web", "claim": "c1aim-2" })));
}

// Catches a session that lost its inbox removing the new holder's proof or rebind file on its way out.
#[test]
fn a_refused_release_leaves_the_new_holders_files() {
    let d = Dir::new("refused");
    let place = d.place(Some("web"));
    let door = fake(|b| if b["action"] == "release" { Err(Answer::Conflict) } else { grants(b) });
    let claims = Claims::start(door.clone(), { let p = place.clone(); move || Some(p) }).unwrap();
    assert!(soon(|| read(&place.proof).is_some()));
    // Another session's claim has taken Loop's proof.
    write_private(&place.proof, json!({ "claimId": "c1aim-2" }).to_string().as_bytes());
    claims.stop();
    assert_eq!(read(&place.proof), Some(json!({ "claimId": "c1aim-2" })));
    assert!(place.rebind.exists());
}

// Catches a claim body sent, or a file written, while the service's switch is off.
#[test]
fn nothing_is_sent_or_written_while_the_switch_is_off() {
    let d = Dir::new("off");
    // The installation handle not made yet: an off switch mustn't make it.
    let place = Place { installation: None, home: d.root.join("fresh-home"), ..d.place(Some("web")) };
    let door = Arc::new(Fake { log: Mutex::default(), answer: Arc::new(grants), switch: Some(false) });
    let claims = Claims::start(door.clone(), { let p = place.clone(); move || Some(p) }).unwrap();
    claims.named("web");
    claims.called();
    std::thread::sleep(Duration::from_millis(200));
    claims.stop();
    assert!(door.log.lock().unwrap().is_empty());
    assert!(!place.proof.exists() && !place.rebind.exists());
    assert!(!d.root.join("fresh-home").exists(), "no installation handle written");
}

// Catches GitHub Copilot CLI sessions (a node script named copilot) never found, so never claiming.
#[test]
fn finds_copilot_as_a_harness() {
    let p = crate::presence::Proc { pid: 9, ppid: 1, start: "Wed Dec  2 01:00:00 2026".into(), args: vec!["node".into(), "/opt/homebrew/bin/copilot".into()] };
    assert_eq!(crate::presence::harness_name(&p).and_then(loop_harness), Some("copilot"));
}

// Catches a request stuck past its deadline (a sign-in refresh waiting on the machine's lock) holding the lease's
// retry back: it counts as a passing failure at the deadline.
#[test]
fn a_door_that_hangs_fails_at_the_deadline() {
    let door = fake(|_| {
        std::thread::sleep(Duration::from_secs(3));
        Ok(json!({}))
    });
    let started = std::time::Instant::now();
    assert_eq!(within(door, json!({}), Duration::from_millis(200)), Err(Answer::Failed));
    assert!(started.elapsed() < Duration::from_secs(1));
}

// Catches a name given before the session was found being lost, and a conflict told more than once or not at all.
#[test]
fn a_late_name_claims_and_a_conflict_is_told_once() {
    let d = Dir::new("conflict");
    let place = d.place(None);
    let taken = Arc::new(std::sync::atomic::AtomicBool::new(true));
    let held = taken.clone();
    let door = fake(move |b| if b["action"] == "claim" && held.load(std::sync::atomic::Ordering::SeqCst) { Err(Answer::Conflict) } else { grants(b) });
    let claims = Claims::start(door.clone(), { let p = place.clone(); move || { std::thread::sleep(Duration::from_millis(50)); Some(p) } }).unwrap();
    claims.named("web");
    assert!(soon(|| actions(&door) == ["claim"]));
    assert!(soon(|| claims.take_note().is_some_and(|n| n == "Another session holds web in this project.")));
    claims.called();
    std::thread::sleep(Duration::from_millis(100));
    assert_eq!(claims.take_note(), None);
    assert!(claims.instance().is_none());
    claims.stop();
}

// Catches (#1818 review) a later caller's wait counted against the door's own answers: after the first claim is
// rejected (an answer the driver posts to itself), a post's `settle` must still wait for its own call to be taken in
// and for the claim that call starts, not return at once with no instance.
#[test]
fn a_later_post_waits_for_its_own_claim_after_a_door_answer() {
    let d = Dir::new("later-post");
    let place = d.place(Some("web"));
    let claims_seen = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let n = claims_seen.clone();
    let door = fake(move |b| {
        if b["action"] != "claim" {
            return grants(b);
        }
        if n.fetch_add(1, std::sync::atomic::Ordering::SeqCst) == 0 {
            return Err(Answer::Rejected);
        }
        std::thread::sleep(Duration::from_millis(200));
        grants(b)
    });
    let claims = Claims::start(door.clone(), { let p = place.clone(); move || Some(p) }).unwrap();
    // The first claim is answered (rejected): the session rests until the agent's next call.
    assert!(soon(|| actions(&door) == ["claim"] && claims.instance().is_none()));
    std::thread::sleep(Duration::from_millis(100));
    let ticket = claims.called();
    claims.settle(ticket, Duration::from_secs(3));
    assert!(claims.instance().is_some(), "settle returned before the post's own claim landed");
    claims.stop();
}
