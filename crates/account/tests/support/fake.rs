//! A fake Impeccable account service on 127.0.0.1 for tests: OAuth metadata,
//! the consent dialog (which approves at once), the token endpoint with
//! refresh rotation and reuse detection, revocation, and the CLI resource.
#![allow(dead_code)]

use sha2::{Digest, Sha256};
use std::collections::{HashMap, HashSet};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::PathBuf;
use std::sync::{Arc, Condvar, Mutex};

#[derive(Default)]
pub struct Knobs {
    /// The `iss` the consent dialog sends back (default: the issuer).
    pub callback_iss: Option<String>,
    /// The `state` it sends back (default: the request's).
    pub callback_state: Option<String>,
    pub entitled: bool,
    pub access_ttl: u64,
    pub omit_token_scope: bool,
    /// When set, `POST /oauth/token` emits this `"sub"` value (default: `"user-1"`).
    pub sub: Option<String>,
    /// When true, `POST /oauth/token` omits `"sub"` entirely (simulates older servers).
    pub omit_token_sub: bool,
    /// Design health switched on: `scopes_supported` lists `health:write`
    /// and the two `/cli/v1/health` routes answer (404 otherwise).
    pub health: bool,
    pub setup: bool,
    pub setup_denied: bool,
    pub taste: bool,
    pub taste_denied: bool,
    /// Service runs Taste as an opt-in beta (`impeccable_taste_beta: true`).
    pub taste_beta: bool,
    /// When `taste_beta` is true, whether this person opted into Taste beta on
    /// the server (so `/app/oauth/authorize` grants `taste:read` on consent).
    pub taste_beta_joined: bool,
    pub foundations: bool,
    pub foundations_denied: bool,
    pub design: bool,
    pub design_denied: bool,
    pub design_read: bool,
    pub design_read_denied: bool,
    pub critiques: bool,
    pub critiques_denied: bool,
    /// Answer an attach that carries marks with 400, as the service does for a bad mark.
    pub refuse_marks: bool,
    /// When true, OAuth metadata advertises `impeccable_critique_uploads: false`.
    pub critique_uploads_off: bool,
    /// When true, OAuth metadata omits `impeccable_critique_uploads` entirely (simulates older servers).
    pub critique_uploads_omitted: bool,
    /// `scopes_supported` lists `worlds:read`.
    pub worlds: bool,
    /// The service's CLI sign-in also serves /mcp (`impeccable_cli_mcp`), listing the MCP scopes.
    pub cli_mcp: bool,
    /// The service stops offering sign-in (`impeccable_sign_in_open` false), as production does before launch.
    pub sign_in_closed: bool,
    /// Journeys switched on: `scopes_supported` lists `journeys:start` and `journeys:share`.
    pub journeys: bool,
    /// The person left Share journeys publicly unticked: the grant lacks `journeys:share`.
    pub share_denied: bool,
    /// The grant lacks `health:write` (the person unchecked it): uploads 403.
    pub health_denied: bool,
    /// Extra routes, answered before the built-in ones:
    /// `(method, path) -> (status, headers, body)`.
    pub routes: HashMap<(String, String), (u16, Vec<(String, String)>, Vec<u8>)>,
    /// Paths whose answers wait until their gate opens (see [`Fake::hold`]).
    pub gates: HashMap<String, Arc<Gate>>,
    /// Scopes the next token renewals no longer grant.
    pub refresh_drops: Vec<&'static str>,
    /// The path metadata names as `revocation_endpoint` (default `/oauth/revoke`); both paths answer.
    pub revocation_path: Option<String>,
}

/// Holds a response until [`Gate::open`].
#[derive(Default)]
pub struct Gate(Mutex<bool>, Condvar);

impl Gate {
    pub fn open(&self) {
        *self.0.lock().unwrap() = true;
        self.1.notify_all();
    }
    fn pass(&self) {
        let mut open = self.0.lock().unwrap();
        while !*open {
            open = self.1.wait(open).unwrap();
        }
    }
}

#[derive(Default)]
pub struct Record {
    pub hits: HashMap<String, usize>,
    /// Requests that used a sign-in: a bearer token, or a refresh token at `/oauth/token`.
    pub signed: usize,
    pub taste_calls: Vec<serde_json::Value>,
    pub taste_reads: Vec<(String, Option<String>)>,
    pub revoked: Vec<String>,
    /// The `successor_token` each revoke named, if any, in `revoked`'s order.
    pub successors: Vec<Option<String>>,
    /// The path each revoke was sent to, in `revoked`'s order.
    pub revoke_paths: Vec<String>,
    /// The `reason` each revoke gave, if any, in `revoked`'s order.
    pub reasons: Vec<Option<String>>,
    /// The `scope` of each authorize request.
    pub scopes: Vec<String>,
    /// Each health upload that passed the service's checks.
    pub scans: Vec<serde_json::Value>,
    pub foundations: Vec<serde_json::Value>,
    pub critiques: Vec<serde_json::Value>,
    pub captures: Vec<serde_json::Value>,
    /// Attaches refused for their marks ([`Knobs::refuse_marks`]).
    pub refused_attaches: usize,
    capture_reservations: HashMap<String, (String, usize, bool)>,
    /// Each prototype record, as `POST /cli/v1/prototypes` parsed it.
    pub prototypes: Vec<serde_json::Value>,
    /// Each body the service refused, with why.
    pub refused: Vec<(String, serde_json::Value)>,
    pub forgets: usize,
    pub setups: Vec<serde_json::Value>,
    /// The `Impeccable-Project` header of each setup read (`GET /cli/v1/setup`).
    pub setup_projects: Vec<Option<String>>,
    /// The `Impeccable-Project` header of each MCP call (`POST /mcp`).
    pub mcp_projects: Vec<Option<String>>,
    pub designs: Vec<serde_json::Value>,
    /// Each `GET /cli/v1/design/file`: `(Impeccable-Project, If-None-Match)`.
    pub design_file_reads: Vec<(Option<String>, Option<String>)>,
    /// The query of each browser landing on Your setup.
    pub setup_landings: Vec<String>,
    /// The query of each `GET /cli/v1/agents`.
    pub agents_reads: Vec<String>,
    /// Each `GET /v1/worlds/roll`: `(query, X-Impeccable-Client, X-Impeccable-Telemetry, had_bearer)`.
    pub world_rolls: Vec<(String, Option<String>, Option<String>, bool)>,
    /// Each JSON body sent to an extra route ([`Fake::route`]), with its path.
    pub bodies: Vec<(String, serde_json::Value)>,
    /// Each request to an extra route ([`Fake::route`]): its path and its query.
    pub routed: Vec<(String, String)>,
    codes: HashMap<String, (String, String, String)>,
    grant_scopes: HashMap<u64, String>,
    live_refresh: HashSet<String>,
    spent_refresh: HashSet<String>,
    access: HashSet<String>,
    /// Which grant each token belongs to, so a revoke ends the whole grant.
    grant_of: HashMap<String, u64>,
    next: u64,
}

impl Record {
    fn has_scope(&self, token: Option<&str>, scope: &str) -> bool {
        token
            .and_then(|t| self.grant_of.get(t))
            .and_then(|g| self.grant_scopes.get(g))
            .is_some_and(|s| s.split_whitespace().any(|s| s == scope))
    }

    /// The refresh tokens the service would still accept.
    pub fn live_refresh_tokens(&self) -> Vec<String> {
        self.live_refresh.iter().cloned().collect()
    }
    /// Whether a refresh token would still be accepted.
    pub fn refresh_is_live(&self, token: &str) -> bool {
        self.live_refresh.contains(token)
    }
    /// End a grant, as `/oauth/revoke` or the service itself does: every
    /// token of the grant `token` belongs to stops working.
    pub fn end_grant_of(&mut self, token: &str) {
        let Some(grant) = self.grant_of.get(token).copied() else {
            return;
        };
        let ended: Vec<String> = self
            .grant_of
            .iter()
            .filter(|(_, g)| **g == grant)
            .map(|(t, _)| t.clone())
            .collect();
        for t in ended {
            self.live_refresh.remove(&t);
            self.access.remove(&t);
        }
    }
}

pub struct Fake {
    pub url: String,
    pub knobs: Arc<Mutex<Knobs>>,
    pub record: Arc<Mutex<Record>>,
    /// Every home `env` made, removed when the fake goes: a test that copies the debug binary
    /// into a home leaks about 111 MiB a run without it.
    homes: Mutex<Vec<TempHome>>,
}

impl Fake {
    pub fn start() -> Fake {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://127.0.0.1:{}", listener.local_addr().unwrap().port());
        let knobs = Arc::new(Mutex::new(Knobs {
            entitled: true,
            access_ttl: 900,
            ..Default::default()
        }));
        let record = Arc::new(Mutex::new(Record::default()));
        let (k, r, u) = (knobs.clone(), record.clone(), url.clone());
        std::thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                let (k, r, u) = (k.clone(), r.clone(), u.clone());
                std::thread::spawn(move || serve(stream, &u, &k, &r));
            }
        });
        Fake { url, knobs, record, homes: Mutex::new(Vec::new()) }
    }

    pub fn hits(&self, path: &str) -> usize {
        *self.record.lock().unwrap().hits.get(path).unwrap_or(&0)
    }

    pub fn signed_requests(&self) -> usize {
        self.record.lock().unwrap().signed
    }

    pub fn route(
        &self,
        method: &str,
        path: &str,
        status: u16,
        headers: Vec<(&str, String)>,
        body: impl Into<Vec<u8>>,
    ) {
        self.knobs.lock().unwrap().routes.insert(
            (method.into(), path.into()),
            (
                status,
                headers
                    .into_iter()
                    .map(|(a, b)| (a.to_string(), b))
                    .collect(),
                body.into(),
            ),
        );
    }

    /// Hold every answer on `path` until the returned gate opens (the
    /// request is counted in `hits` as it arrives).
    pub fn hold(&self, path: &str) -> Arc<Gate> {
        let gate = Arc::new(Gate::default());
        self.knobs
            .lock()
            .unwrap()
            .gates
            .insert(path.to_string(), gate.clone());
        gate
    }

    /// Wait (up to ten seconds) until `path` has been asked `n` times.
    pub fn wait_for_hits(&self, path: &str, n: usize) {
        let until = std::time::Instant::now() + std::time::Duration::from_secs(10);
        while self.hits(path) < n {
            assert!(std::time::Instant::now() < until, "{path} never reached {n} hits");
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
    }

    /// An env for one test: a fresh IMPECCABLE_HOME, this service, the file backend.
    pub fn env(&self, name: &str) -> HashMap<String, String> {
        let home = temp_home(name).keep_in(&self.homes);
        // Someone who installed the skill already, globally: `login` only signs them in.
        let skill = home.join(".claude/skills/impeccable");
        std::fs::create_dir_all(&skill).unwrap();
        std::fs::write(skill.join("SKILL.md"), "---\nname: impeccable\nversion: 9.9.9\n---\n").unwrap();
        HashMap::from([
            (
                "IMPECCABLE_HOME".to_string(),
                home.to_string_lossy().into_owned(),
            ),
            ("IMPECCABLE_ACCOUNT_URL".to_string(), self.url.clone()),
            (
                "IMPECCABLE_CREDENTIAL_STORE".to_string(),
                "file".to_string(),
            ),
            ("HOME".to_string(), home.to_string_lossy().into_owned()),
            // The binary refuses any agent configuration under the real home (its test guard).
            ("IMPECCABLE_TEST_REAL_HOME".to_string(), std::env::var("HOME").unwrap_or_default()),
            // A loaded Windows runner has taken over git's 2 s to answer (REN-2117).
            (
                "IMPECCABLE_TEST_GIT_DEADLINE_MS".to_string(),
                "15000".to_string(),
            ),
            // Windows allows the file backend only inside the user profile.
            (
                "USERPROFILE".to_string(),
                home.to_string_lossy().into_owned(),
            ),
        ])
    }
}

/// A fresh folder under the system temp dir, removed when it goes out of scope (or, through
/// [`Fake::env`], when the fake does).
pub struct TempHome(PathBuf);

impl TempHome {
    /// Hands the folder to `homes` and returns its path, so it lives as long as that list.
    fn keep_in(self, homes: &Mutex<Vec<TempHome>>) -> PathBuf {
        let path = self.0.clone();
        homes.lock().unwrap().push(self);
        path
    }
}

impl Drop for TempHome {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

impl std::ops::Deref for TempHome {
    type Target = PathBuf;
    fn deref(&self) -> &PathBuf {
        &self.0
    }
}

impl AsRef<std::path::Path> for TempHome {
    fn as_ref(&self) -> &std::path::Path {
        &self.0
    }
}

pub fn temp_home(name: &str) -> TempHome {
    let dir =
        std::env::temp_dir().join(format!("impeccable-account-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    TempHome(dir)
}

/// What a browser does with the authorization URL: follow the consent
/// dialog's redirect to the loopback callback. On a thread, since the CLI
/// is waiting on that callback.
pub fn browser(url: &str) {
    let url = url.to_string();
    std::thread::spawn(move || {
        let _ = ureq::AgentBuilder::new()
            .redirects(5)
            .build()
            .get(&url)
            .call();
    });
}

pub fn b64(bytes: &[u8]) -> String {
    use base64::Engine;
    base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(bytes)
}

fn serve(mut stream: TcpStream, issuer: &str, knobs: &Mutex<Knobs>, record: &Mutex<Record>) {
    let mut reader = BufReader::new(stream.try_clone().unwrap());
    let mut line = String::new();
    if reader.read_line(&mut line).is_err() {
        return;
    }
    let mut parts = line.split_whitespace();
    let (method, target) = (
        parts.next().unwrap_or("").to_string(),
        parts.next().unwrap_or("").to_string(),
    );
    let mut headers = HashMap::new();
    loop {
        let mut h = String::new();
        if reader.read_line(&mut h).is_err() || h == "\r\n" || h.is_empty() {
            break;
        }
        if let Some((k, v)) = h.trim_end().split_once(':') {
            headers.insert(k.trim().to_ascii_lowercase(), v.trim().to_string());
        }
    }
    let len: usize = headers
        .get("content-length")
        .and_then(|v| v.parse().ok())
        .unwrap_or(0);
    let mut body = vec![0; len];
    let _ = reader.read_exact(&mut body);
    let (path, query) = target.split_once('?').unwrap_or((&target, ""));
    *record
        .lock()
        .unwrap()
        .hits
        .entry(path.to_string())
        .or_default() += 1;
    if path == "/app/-/setup" {
        record.lock().unwrap().setup_landings.push(query.to_string());
    }
    if path == "/cli/v1/agents" {
        assert_eq!(headers.get("user-agent").map(String::as_str), Some(concat!("impeccable/", env!("CARGO_PKG_VERSION"))));
        record.lock().unwrap().agents_reads.push(query.to_string());
    }
    if path == "/cli/v1/taste" {
        record.lock().unwrap().taste_reads.push((query.to_string(), headers.get("if-none-match").cloned()));
    }
    if path == "/cli/v1/taste/calls" {
        record.lock().unwrap().taste_calls.push(serde_json::from_slice(&body).unwrap());
    }
    let q: HashMap<String, String> = url::form_urlencoded::parse(query.as_bytes())
        .into_owned()
        .collect();
    let form: HashMap<String, String> = url::form_urlencoded::parse(&body).into_owned().collect();
    let bearer = headers
        .get("authorization")
        .and_then(|a| a.strip_prefix("Bearer "))
        .map(str::to_string);
    if bearer.is_some() || form.contains_key("refresh_token") {
        record.lock().unwrap().signed += 1;
    }

    let custom = {
        let k = knobs.lock().unwrap();
        k.routes.get(&(method.clone(), target.to_string()))
            .or_else(|| k.routes.get(&(method.clone(), path.to_string()))).cloned()
    };
    if method == "GET" && path == "/cli/v1/setup" {
        record.lock().unwrap().setup_projects.push(headers.get("impeccable-project").cloned());
    }
    if method == "GET" && path == "/cli/v1/design/file" {
        record.lock().unwrap().design_file_reads.push((
            headers.get("impeccable-project").cloned(),
            headers.get("if-none-match").cloned(),
        ));
    }
    if method == "POST" && path == "/mcp" {
        record.lock().unwrap().mcp_projects.push(headers.get("impeccable-project").cloned());
    }
    let (status, extra, out): (u16, Vec<(String, String)>, Vec<u8>) = if let Some(c) = custom {
        let authorized = bearer
            .as_ref()
            .is_some_and(|t| record.lock().unwrap().access.contains(t));
        if path.starts_with("/cli/") && !authorized {
            (401, vec![], vec![])
        } else {
            record.lock().unwrap().routed.push((path.to_string(), query.to_string()));
            if let Ok(sent) = serde_json::from_slice(&body) {
                record.lock().unwrap().bodies.push((path.to_string(), sent));
            }
            c
        }
    } else {
        match (method.as_str(), path) {
            ("POST", _) if path.starts_with("/cli/v1/critiques/") && path.contains("/captures") => {
                let (enabled, denied) = {
                    let k = knobs.lock().unwrap();
                    (k.critiques, k.critiques_denied)
                };
                let mut r = record.lock().unwrap();
                if !enabled {
                    (404, vec![], vec![])
                } else if !bearer.as_ref().is_some_and(|t| r.access.contains(t)) {
                    (401, vec![], vec![])
                } else if denied || !r.has_scope(bearer.as_deref(), "critiques:write") {
                    (403, vec![], vec![])
                } else if method == "POST" && path == "/cli/v1/critiques/captures" {
                    let v: serde_json::Value = serde_json::from_slice(&body).unwrap();
                    assert_eq!(v.as_object().unwrap().len(), 3);
                    assert_eq!(v["contentType"], "image/jpeg");
                    let hash = v["sha256"].as_str().unwrap();
                    assert!(hash.len() == 64 && hash.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b)));
                    let bytes = v["bytes"].as_u64().unwrap() as usize;
                    assert!((12..=300_000).contains(&bytes));
                    let held = r.capture_reservations.iter().find(|(_, (h, _, done))| h == hash && *done).map(|(k, _)| k.clone());
                    if let Some(key) = held {
                        json(200, serde_json::json!({"key": key}))
                    } else {
                        let key = format!("frame-{}", r.capture_reservations.len());
                        r.capture_reservations.insert(key.clone(), (hash.to_string(), bytes, false));
                        json(200, serde_json::json!({"key": key, "uploadUrl": format!("{issuer}/cli/v1/critiques/captures/{key}")}))
                    }
                } else if path.starts_with("/cli/v1/critiques/captures/") {
                    let key = path.strip_prefix("/cli/v1/critiques/captures/").unwrap();
                    let (hash, size, done) = r.capture_reservations.get_mut(key).expect("reserved key");
                    assert_eq!(headers.get("content-type").map(String::as_str), Some("image/jpeg"));
                    assert_eq!(headers["content-length"].parse::<usize>().unwrap(), body.len());
                    assert_eq!(*size, body.len());
                    assert!(body.len() <= 300_000 && body.len() >= 12);
                    assert_eq!(&body[..3], &[0xFF, 0xD8, 0xFF]);
                    assert_eq!(*hash, sha256_hex(&body));
                    *done = true;
                    json(200, serde_json::json!({"key": key}))
                } else {
                    let id = path.strip_prefix("/cli/v1/critiques/").unwrap().strip_suffix("/captures").unwrap();
                    if !r.critiques.iter().any(|c| c["critiqueId"] == id) {
                        json(404, serde_json::json!({}))
                    } else {
                        let v: serde_json::Value = serde_json::from_slice(&body).unwrap();
                        assert_eq!(v.as_object().unwrap().len(), 1);
                        let captures = v["captures"].as_array().unwrap();
                        assert!((1..=8).contains(&captures.len()));
                        assert!(body.len() <= 24 * 1024);
                        let marked = captures.iter().any(|c| c.get("marks").is_some());
                        if marked && knobs.lock().unwrap().refuse_marks {
                            r.refused_attaches += 1;
                            json(400, serde_json::json!({"error": "invalid", "field": "captures"}))
                        } else {
                        for c in captures {
                            assert!(c.as_object().unwrap().keys().all(|k| ["key", "viewport", "width", "height", "label", "marks", "cut"].contains(&k.as_str())));
                            if let Some(cut) = c.get("cut") { assert_eq!(cut, &serde_json::Value::Bool(true), "false is refused"); }
                            // The service's own rule: any bad mark refuses the whole attach.
                            if let Some(marks) = c.get("marks") {
                                let (w, h) = (c["width"].as_u64().unwrap(), c["height"].as_u64().unwrap());
                                let marks = marks.as_array().unwrap();
                                assert!((1..=24).contains(&marks.len()));
                                let mut ids = std::collections::HashSet::new();
                                for m in marks {
                                    assert_eq!(m.as_object().unwrap().len(), 2);
                                    let id = m["id"].as_str().unwrap();
                                    let b = id.as_bytes();
                                    assert!((2..=3).contains(&b.len()) && b[0].is_ascii_uppercase() && (b'1'..=b'9').contains(&b[1]) && b[2..].iter().all(u8::is_ascii_digit), "{id}");
                                    assert!(ids.insert(id.to_string()));
                                    let bx: Vec<u64> = m["box"].as_array().unwrap().iter().map(|n| n.as_u64().unwrap()).collect();
                                    assert_eq!(bx.len(), 4);
                                    assert!(bx[0] < w && bx[1] < h && bx[2] >= 1 && bx[3] >= 1 && bx[0] + bx[2] <= w && bx[1] + bx[3] <= h, "{bx:?} in {w}x{h}");
                                }
                            }
                            assert!(r.capture_reservations.get(c["key"].as_str().unwrap()).is_some_and(|(_, _, done)| *done));
                            assert!(matches!(c["viewport"].as_str(), Some("desktop" | "phone")));
                            assert!(c["width"].as_u64().is_some_and(|n| n > 0));
                            assert!(c["height"].as_u64().is_some_and(|n| n > 0));
                            if let Some(label) = c.get("label") { assert!(label.as_str().is_some_and(|s| !s.is_empty())); }
                            r.captures.push(c.clone());
                        }
                        json(200, serde_json::json!({"attached": captures.len()}))
                        }
                    }
                }
            }

            ("GET", "/v1/worlds/roll") => {
                let client_hdr = headers.get("x-impeccable-client").cloned();
                let tel_hdr = headers.get("x-impeccable-telemetry").cloned();
                let has_auth_header = headers.contains_key("authorization");
                let mut r = record.lock().unwrap();
                r.world_rolls.push((query.to_string(), client_hdr, tel_hdr, bearer.is_some()));
                let invalid_auth = has_auth_header
                    && !bearer.as_ref().is_some_and(|t| r.access.contains(t));
                let pro = !invalid_auth
                    && knobs.lock().unwrap().entitled
                    && r.has_scope(bearer.as_deref(), "worlds:read");
                drop(r);
                if invalid_auth {
                    (401, vec![("www-authenticate".into(), "Bearer".into())], vec![])
                } else {
                    let (id, form, approved, catalog, board, hero) = if pro {
                        (
                            "airbrushed-night-garden-stage-poster",
                            "Airbrushed Night Garden Stage Poster",
                            370,
                            628,
                            "https://impeccable.style/worlds/cards/airbrushed-night-garden-stage-poster-sm.webp",
                            "https://impeccable.style/worlds/cards/airbrushed-night-garden-stage-poster-hero-sm.webp",
                        )
                    } else {
                        (
                            "swiss-grid-specimen",
                            "Swiss Grid Specimen",
                            306,
                            564,
                            "https://impeccable.style/worlds/cards/swiss-grid-specimen.webp",
                            "https://impeccable.style/worlds/cards/swiss-grid-specimen-hero.webp",
                        )
                    };
                    json(
                        200,
                        serde_json::json!({
                            "poolRevision": "abcdef012345",
                            "handId": "0123456789abcdef0123456789abcdef",
                            "approvedCount": approved,
                            "catalogCount": catalog,
                            "challengers": [{
                                "id": id,
                                "form": form,
                                "spark": "Test spark",
                                "system": ["Rule one"],
                                "webLeverage": "Test web leverage",
                                "cardBoard": board,
                                "cardHero": hero,
                            }],
                            "compositions": [],
                        }),
                    )
                }
            }

            ("GET", "/.well-known/oauth-authorization-server") => {
                let mut doc = serde_json::json!({
                    "issuer": issuer,
                    "authorization_endpoint": format!("{issuer}/app/oauth/authorize"),
                    "token_endpoint": format!("{issuer}/oauth/token"),
                    "revocation_endpoint": revocation_endpoint(issuer, knobs),
                    "code_challenge_methods_supported": ["S256"],
                    "authorization_response_iss_parameter_supported": true,
                    "scopes_supported": ({
                        let k = knobs.lock().unwrap();
                        let mut scopes = vec!["account:read", "rules:read"];
                        if k.health { scopes.push("health:write"); }
                        if k.setup { scopes.push("setup:write"); }
                        if k.foundations { scopes.push("foundations:write"); }
                        if k.taste { scopes.push("taste:read"); }
                        if k.design { scopes.push("design:write"); }
                        if k.design_read { scopes.push("design:read"); }
                        if k.critiques { scopes.push("critiques:write"); }
                        if k.worlds { scopes.push("worlds:read"); }
                        if k.journeys { scopes.extend(["journeys:start", "journeys:share"]); }
                        if k.cli_mcp {
                            for s in ["needs-you:read", "needs-you:write", "personas:read", "personas:write", "taste:read", "taste:write", "journeys:start", "artifacts:write"] {
                                if !scopes.contains(&s) { scopes.push(s); }
                            }
                        }
                        scopes
                    }),
                    "impeccable_cli_mcp": knobs.lock().unwrap().cli_mcp,
                    "impeccable_taste_beta": knobs.lock().unwrap().taste_beta,
                    "impeccable_sign_in_open": !knobs.lock().unwrap().sign_in_closed,
                });
                let (off, omitted) = {
                    let k = knobs.lock().unwrap();
                    (k.critique_uploads_off, k.critique_uploads_omitted)
                };
                if !omitted {
                    doc["impeccable_critique_uploads"] = serde_json::Value::Bool(!off);
                }
                json(200, doc)
            }
            ("GET", "/app/oauth/authorize") => {
                let redirect = q.get("redirect_uri").cloned().unwrap_or_default();
                let scope = q.get("scope").cloned().unwrap_or_default();
                record.lock().unwrap().scopes.push(scope.clone());
                // The real service refuses a scope it doesn't list.
                let scope_ok = {
                    let k = knobs.lock().unwrap();
                    scope.split_whitespace().all(|s| match s {
                        "account:read" | "rules:read" => true,
                        "health:write" => k.health,
                        "critiques:write" => k.critiques,
                        "setup:write" => k.setup,
                        "foundations:write" => k.foundations,
                        "taste:read" => k.taste || k.cli_mcp,
                        "design:write" => k.design,
                        "design:read" => k.design_read,
                        "worlds:read" => k.worlds,
                        "journeys:start" => k.journeys || k.cli_mcp,
                        "journeys:share" => k.journeys,
                        "needs-you:read" | "needs-you:write" | "personas:read" | "personas:write" | "taste:write" | "artifacts:write" => k.cli_mcp,
                        _ => false,
                    })
                };
                let ok = q.get("client_id").map(String::as_str) == Some("impeccable-cli")
                    && q.get("resource") == Some(&format!("{issuer}/cli"))
                    && q.get("code_challenge_method").map(String::as_str) == Some("S256")
                    && q.get("code_challenge").is_some_and(|c| c.len() == 43)
                    && scope_ok
                    && redirect.starts_with("http://127.0.0.1:")
                    && redirect.ends_with("/callback");
                if !ok {
                    (400, vec![], b"bad authorize request".to_vec())
                } else {
                    let k = knobs.lock().unwrap();
                    let mut r = record.lock().unwrap();
                    r.next += 1;
                    let code = format!("code-{}", r.next);
                    r.codes.insert(
                        code.clone(),
                        (
                            q["code_challenge"].clone(),
                            redirect.clone(),
                            {
                                let mut granted: Vec<&str> = scope
                                    .split_whitespace()
                                    .filter(|s| match *s {
                                        "health:write" => !k.health_denied,
                                        "setup:write" => !k.setup_denied,
                                        "foundations:write" => !k.foundations_denied,
                                        "taste:read" => !k.taste_denied && (!k.taste_beta || k.taste_beta_joined),
                                        "taste:write" => !k.taste_denied && (!k.taste_beta || k.taste_beta_joined),
                                        "design:write" => !k.design_denied,
                                        "design:read" => !k.design_read_denied,
                                        "critiques:write" => !k.critiques_denied,
                                        "journeys:share" => !k.share_denied,
                                        _ => true,
                                    })
                                    .collect();
                                if k.taste_beta && k.taste_beta_joined && !k.taste_denied {
                                    if !granted.contains(&"taste:read") {
                                        granted.push("taste:read");
                                    }
                                    if k.cli_mcp && !granted.contains(&"taste:write") {
                                        granted.push("taste:write");
                                    }
                                }
                                granted.join(" ")
                            },
                        ),
                    );
                    let mut loc = url::Url::parse(&redirect).unwrap();
                    loc.query_pairs_mut()
                        .append_pair("code", &code)
                        .append_pair(
                            "state",
                            k.callback_state
                                .as_deref()
                                .unwrap_or(q.get("state").map(String::as_str).unwrap_or("")),
                        )
                        .append_pair("iss", k.callback_iss.as_deref().unwrap_or(issuer));
                    (303, vec![("location".into(), loc.to_string())], vec![])
                }
            }
            ("POST", "/oauth/token") => token(&form, issuer, knobs, record),
            ("POST", p) if p == "/oauth/revoke" || knobs.lock().unwrap().revocation_path.as_deref() == Some(p) => {
                let token = form.get("token").cloned().unwrap_or_default();
                let mut r = record.lock().unwrap();
                r.revoke_paths.push(p.to_string());
                r.end_grant_of(&token);
                r.revoked.push(token);
                r.successors.push(form.get("successor_token").cloned());
                r.reasons.push(form.get("reason").cloned());
                (200, vec![], vec![])
            }
            ("GET", "/cli/v1/entitlement") => {
                if !bearer.is_some_and(|t| record.lock().unwrap().access.contains(&t)) {
                    (401, vec![], vec![])
                } else if knobs.lock().unwrap().entitled {
                    json(
                        200,
                        serde_json::json!({ "pro": true, "reason": "operator" }),
                    )
                } else {
                    json(
                        200,
                        serde_json::json!({ "pro": false, "reason": "not_entitled" }),
                    )
                }
            }
            ("POST", "/cli/v1/setup/reports" | "/cli/v1/setup/forget") => {
                let k = knobs.lock().unwrap();
                if !k.setup {
                    (404, vec![], vec![])
                } else if !bearer
                    .as_ref()
                    .is_some_and(|t| record.lock().unwrap().access.contains(t))
                {
                    (401, vec![], vec![])
                } else if k.setup_denied
                    || !record
                        .lock()
                        .unwrap()
                        .has_scope(bearer.as_deref(), "setup:write")
                {
                    (403, vec![], vec![])
                } else {
                    let body: serde_json::Value = serde_json::from_slice(&body).unwrap();
                    if path.ends_with("reports") {
                        record.lock().unwrap().setups.push(body);
                    }
                    json(200, serde_json::json!({"forgot":true,"outcome":"recorded"}))
                }
            }
            ("POST", "/cli/v1/foundations") => {
                if !knobs.lock().unwrap().foundations {
                    (404, vec![], vec![])
                } else if !bearer
                    .as_ref()
                    .is_some_and(|t| record.lock().unwrap().access.contains(t))
                {
                    (401, vec![], vec![])
                } else if !bearer
                    .as_ref()
                    .and_then(|t| {
                        let r = record.lock().unwrap();
                        r.grant_of
                            .get(t)
                            .and_then(|g| r.grant_scopes.get(g))
                            .cloned()
                    })
                    .is_some_and(|s| s.split_whitespace().any(|s| s == "foundations:write"))
                {
                    (403, vec![], vec![])
                } else {
                    let v: serde_json::Value = serde_json::from_slice(&body).unwrap();
                    // Exactly the contract's keys; `label` is optional (pristine#4721).
                    let keys: std::collections::BTreeSet<&str> =
                        v.as_object().unwrap().keys().map(String::as_str).collect();
                    let required: std::collections::BTreeSet<&str> = [
                        "version",
                        "scanId",
                        "repoKey",
                        "scannedAt",
                        "productType",
                        "items",
                    ]
                    .into();
                    assert!(
                        keys.is_superset(&required) && keys.len() <= required.len() + 2,
                        "{keys:?}"
                    );
                    assert!(
                        keys.iter().all(|k| required.contains(k) || ["label", "was"].contains(k)),
                        "{keys:?}"
                    );
                    assert!(valid_was(&v), "{v}");
                    assert_eq!(v["version"], 1);
                    assert_eq!(v["scanId"].as_str().unwrap().len(), 36);
                    assert_eq!(v["repoKey"].as_str().unwrap().len(), 64);
                    assert!(v["productType"].is_null());
                    assert!(v["scannedAt"].as_str().unwrap().ends_with('Z'));
                    assert!(parse_label(v.get("label")).is_ok(), "{v}");
                    // The service refuses the whole upload over one unknown id.
                    for (id, state) in v["items"].as_object().unwrap() {
                        assert!(FOUNDATION_IDS.contains(&id.as_str()), "{id}");
                        assert!(
                            ["checked", "failing", "covered"].contains(&state.as_str().unwrap()),
                            "{state}"
                        );
                    }
                    record.lock().unwrap().foundations.push(v);
                    json(
                        200,
                        serde_json::json!({"outcome":"recorded", "inPlace":0, "failing":1}),
                    )
                }
            }
            ("POST", "/cli/v1/design") => {
                let k = knobs.lock().unwrap();
                if !k.design {
                    (404, vec![], vec![])
                } else if k.design_denied
                    || !record
                        .lock()
                        .unwrap()
                        .has_scope(bearer.as_deref(), "design:write")
                {
                    (403, vec![], vec![])
                } else if !bearer
                    .as_ref()
                    .is_some_and(|t| record.lock().unwrap().access.contains(t))
                {
                    (401, vec![], vec![])
                } else {
                    let v: serde_json::Value = serde_json::from_slice(&body).unwrap();
                    assert!(v.as_object().unwrap().keys().all(|k| [
                        "version",
                        "uploadId",
                        "repoKey",
                        "changedAt",
                        "text",
                        "sidecar",
                        "label",
                        "was"
                    ]
                    .contains(&k.as_str())));
                    assert!(valid_was(&v), "{v}");
                    assert_eq!(v["version"], 1);
                    assert_eq!(v["repoKey"].as_str().unwrap().len(), 64);
                    assert_eq!(v["uploadId"].as_str().unwrap().len(), 36);
                    assert_eq!(v["changedAt"].as_str().unwrap().len(), 24);
                    if parse_label(v.get("label")).is_err() {
                        record.lock().unwrap().refused.push(("label".into(), v));
                        json(
                            400,
                            serde_json::json!({"error":"invalid_request", "field":"label"}),
                        )
                    } else {
                        let text = v["text"].as_str().unwrap();
                        assert!(
                            !text.trim().is_empty() && !text.contains('\0') && text.len() <= 65536
                        );
                        assert!(body.len() <= 160 * 1024);
                        record.lock().unwrap().designs.push(v);
                        json(
                            200,
                            serde_json::json!({"outcome":"recorded", "masked":false}),
                        )
                    }
                }
            }
            ("POST", "/cli/v1/critiques" | "/cli/v1/critiques/forget" | "/cli/v1/prototypes") => {
                let k = knobs.lock().unwrap();
                if !k.critiques {
                    (404, vec![], vec![])
                } else if !bearer
                    .as_ref()
                    .is_some_and(|t| record.lock().unwrap().access.contains(t))
                {
                    (401, vec![], vec![])
                } else if k.critiques_denied
                    || !record
                        .lock()
                        .unwrap()
                        .has_scope(bearer.as_deref(), "critiques:write")
                {
                    (403, vec![], vec![])
                } else if path.ends_with("/forget") {
                    json(200, serde_json::json!({"forgot": 1}))
                } else if path.ends_with("/prototypes") {
                    // As the service parses it: these keys only, nothing of the variants.
                    let v: serde_json::Value = serde_json::from_slice(&body).unwrap();
                    let o = v.as_object().unwrap();
                    assert!(o.keys().all(|k| ["prototypeId", "target", "repoKey", "variants", "createdAt", "was"].contains(&k.as_str())), "{v}");
                    assert!(valid_was(&v) && (v.get("was").is_none() || v.get("repoKey").is_some()), "{v}");
                    assert_eq!(v["prototypeId"].as_str().unwrap().split('-').map(str::len).collect::<Vec<_>>(), [8, 4, 4, 4, 12]);
                    assert!((1..=24).contains(&v["variants"].as_u64().unwrap()));
                    assert!(v["createdAt"].as_str().unwrap().ends_with('Z'));
                    let mut r = record.lock().unwrap();
                    let repeat = r.prototypes.iter().any(|p| p["prototypeId"] == v["prototypeId"]);
                    r.prototypes.push(v);
                    json(200, serde_json::json!({"outcome": if repeat { "repeat" } else { "recorded" }}))
                } else {
                    let v: serde_json::Value = serde_json::from_slice(&body).unwrap();
                    let allowed = [
                        "version",
                        "critiqueId",
                        "createdAt",
                        "target",
                        "title",
                        "repoKey",
                        "label",
                        "branch",
                        "headSha",
                        "pr",
                        "score",
                        "na",
                        "heuristics",
                        "counts",
                        "body",
                        "kind",
                        "was",
                    ];
                    assert!(v
                        .as_object()
                        .unwrap()
                        .keys()
                        .all(|k| allowed.contains(&k.as_str())));
                    assert_eq!(v["version"], 1);
                    let na = v["na"].as_array().unwrap();
                    let max = v["score"]["max"].as_u64().unwrap();
                    // As the service parses it: an audit is out of 20 with nothing n/a.
                    match v.get("kind").and_then(|k| k.as_str()) {
                        Some("audit") => assert!(max == 20 && na.is_empty()),
                        None => assert_eq!(max, 4 * (10 - na.len() as u64)),
                        Some(other) => panic!("unknown kind {other}"),
                    }
                    assert!(v["score"]["total"].as_u64().unwrap() <= max);
                    // As the service parses it: all ten rows, n/a as null, adding up to the total.
                    if let Some(rows) = v["heuristics"].as_array() {
                        assert_eq!(rows.len(), 10);
                        let mut sum = 0;
                        for (i, row) in rows.iter().enumerate() {
                            assert_eq!(row["n"].as_u64(), Some(i as u64 + 1));
                            if na.contains(&row["n"]) {
                                assert!(row["score"].is_null());
                            } else {
                                sum += row["score"].as_u64().filter(|s| *s <= 4).unwrap();
                            }
                        }
                        assert_eq!(sum, v["score"]["total"].as_u64().unwrap());
                    }
                    for k in ["p0", "p1"] {
                        assert!(v["counts"][k].as_u64().unwrap() <= 100);
                    }
                    let text = v["body"].as_str().unwrap();
                    assert!(!text.trim().is_empty() && text.len() <= 65536 && !text.contains('\0'));
                    let id = v["critiqueId"].as_str().unwrap();
                    assert_eq!(
                        id.split('-').map(str::len).collect::<Vec<_>>(),
                        [8, 4, 4, 4, 12]
                    );
                    if let Err(field) = parse_critique_label(&v) {
                        record.lock().unwrap().refused.push((field.into(), v));
                        json(
                            400,
                            serde_json::json!({"error": "invalid_request", "field": field}),
                        )
                    } else {
                        let n = {
                            let mut r = record.lock().unwrap();
                            r.critiques.push(v);
                            r.critiques.len()
                        };
                        // As the service answers while the critiques page is served.
                        json(200, serde_json::json!({"outcome": "recorded", "url": format!("{issuer}/app/-/critiques?report=fake{n}")}))
                    }
                }
            }
            ("POST", "/cli/v1/health/scans" | "/cli/v1/health/forget") => {
                let k = knobs.lock().unwrap();
                let authorized = bearer
                    .as_ref()
                    .is_some_and(|t| record.lock().unwrap().access.contains(t));
                if !k.health {
                    (404, vec![], vec![])
                } else if !authorized {
                    (401, vec![], vec![])
                } else if k.health_denied
                    || !record
                        .lock()
                        .unwrap()
                        .has_scope(bearer.as_deref(), "health:write")
                {
                    (
                        403,
                        vec![(
                            "www-authenticate".into(),
                            r#"Bearer error="insufficient_scope", scope="health:write""#.into(),
                        )],
                        vec![],
                    )
                } else if path.ends_with("/forget") {
                    record.lock().unwrap().forgets += 1;
                    json(200, serde_json::json!({ "forgot": 1 }))
                } else {
                    let v: serde_json::Value =
                        serde_json::from_slice(&body).unwrap_or(serde_json::Value::Null);
                    match parse_scan(&v) {
                        Ok(()) => {
                            record.lock().unwrap().scans.push(v);
                            json(
                                200,
                                serde_json::json!({ "outcome": "recorded", "new": null, "fixed": null }),
                            )
                        }
                        Err(field) => {
                            record.lock().unwrap().refused.push((field.to_string(), v));
                            json(
                                400,
                                serde_json::json!({ "error": "invalid_request", "field": field }),
                            )
                        }
                    }
                }
            }
            _ => (404, vec![], vec![]),
        }
    };
    // Status zero on a custom route simulates a connection closed without an answer.
    if status == 0 { return; }
    let mut head = format!(
        "HTTP/1.1 {status} X\r\ncontent-length: {}\r\nconnection: close\r\n",
        out.len()
    );
    for (k, v) in extra {
        head.push_str(&format!("{k}: {v}\r\n"));
    }
    head.push_str("\r\n");
    let gate = knobs.lock().unwrap().gates.get(path).cloned();
    if let Some(gate) = gate {
        gate.pass();
    }
    let _ = stream.write_all(head.as_bytes());
    let _ = stream.write_all(&out);
}

fn json(status: u16, v: serde_json::Value) -> (u16, Vec<(String, String)>, Vec<u8>) {
    (
        status,
        vec![("content-type".into(), "application/json".into())],
        v.to_string().into_bytes(),
    )
}

fn token(
    form: &HashMap<String, String>,
    issuer: &str,
    knobs: &Mutex<Knobs>,
    record: &Mutex<Record>,
) -> (u16, Vec<(String, String)>, Vec<u8>) {
    let invalid = || json(400, serde_json::json!({ "error": "invalid_grant" }));
    if form.get("client_id").map(String::as_str) != Some("impeccable-cli")
        || form.get("resource") != Some(&format!("{issuer}/cli"))
    {
        return json(400, serde_json::json!({ "error": "invalid_target" }));
    }
    let (ttl, omit_scope, drops, sub, omit_sub) = {
        let k = knobs.lock().unwrap();
        (
            k.access_ttl,
            k.omit_token_scope,
            k.refresh_drops.clone(),
            k.sub.clone(),
            k.omit_token_sub,
        )
    };
    let mut r = record.lock().unwrap();
    let grant = match form.get("grant_type").map(String::as_str) {
        Some("authorization_code") => {
            let Some((challenge, redirect, scope)) =
                form.get("code").and_then(|c| r.codes.remove(c))
            else {
                return invalid();
            };
            let verifier = form.get("code_verifier").cloned().unwrap_or_default();
            if b64(&Sha256::digest(verifier.as_bytes())) != challenge
                || form.get("redirect_uri") != Some(&redirect)
            {
                return invalid();
            }
            let grant = r.next + 1;
            r.grant_scopes.insert(grant, scope);
            grant
        }
        Some("refresh_token") => {
            let t = form.get("refresh_token").cloned().unwrap_or_default();
            if r.spent_refresh.contains(&t) {
                // Reuse: the real service revokes the whole grant.
                r.live_refresh.clear();
                r.access.clear();
                return invalid();
            }
            if !r.live_refresh.remove(&t) {
                return invalid();
            }
            let grant = r.grant_of.get(&t).copied().unwrap_or(0);
            r.spent_refresh.insert(t);
            if let Some(scope) = r.grant_scopes.get_mut(&grant) {
                *scope = scope.split_whitespace().filter(|s| !drops.contains(s))
                    .collect::<Vec<_>>().join(" ");
            }
            grant
        }
        _ => {
            return json(
                400,
                serde_json::json!({ "error": "unsupported_grant_type" }),
            )
        }
    };
    r.next += 1;
    let (access, refresh) = (format!("at-{}", r.next), format!("rt-{}", r.next));
    r.grant_of.insert(access.clone(), grant);
    r.grant_of.insert(refresh.clone(), grant);
    r.access.insert(access.clone());
    r.live_refresh.insert(refresh.clone());
    let mut answer = serde_json::json!({ "access_token": access, "token_type": "Bearer", "expires_in": ttl, "refresh_token": refresh, "scope": r.grant_scopes.get(&grant).cloned().unwrap_or_default() });
    if !omit_sub {
        answer["sub"] = serde_json::json!(sub.as_deref().unwrap_or("user-1"));
    }
    if omit_scope {
        answer.as_object_mut().unwrap().remove("scope");
    }
    json(200, answer)
}

// --- Pro releases and leases -------------------------------------------------
use ring::rand::SystemRandom;
use ring::signature::{Ed25519KeyPair, KeyPair};

pub fn keypair() -> Ed25519KeyPair {
    Ed25519KeyPair::from_pkcs8(
        Ed25519KeyPair::generate_pkcs8(&SystemRandom::new())
            .unwrap()
            .as_ref(),
    )
    .unwrap()
}

/// `IMPECCABLE_PRO_RELEASE_KEYS` for one release key.
pub fn release_keys_json(kid: &str, key: &Ed25519KeyPair) -> String {
    let hex: String = key
        .public_key()
        .as_ref()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    serde_json::json!({ kid: hex }).to_string()
}

pub fn sha256_hex(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}

pub fn unix_now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs()
}

impl Fake {
    /// Serve a signed manifest for this engine and platform, and its artifact.
    /// `sign_with` lets a test sign with a key other than the pinned one.
    pub fn publish(
        &self,
        kid: &str,
        sign_with: &Ed25519KeyPair,
        artifact: &[u8],
        revision: u64,
    ) -> String {
        let sha = sha256_hex(artifact);
        let manifest = serde_json::json!({
            "schema": 1, "key_id": kid, "engine": impeccable_account::pro::ENGINE,
            "target": impeccable_account::pro::target(), "artifact_revision": revision,
            "artifact_sha256": sha, "size": artifact.len(), "pack_version": "test",
        })
        .to_string();
        let signature = b64(sign_with.sign(manifest.as_bytes()).as_ref());
        self.route(
            "GET",
            "/cli/v1/manifest",
            200,
            vec![("x-impeccable-signature", signature)],
            manifest,
        );
        self.route(
            "GET",
            &format!("/cli/v1/artifact/{sha}"),
            200,
            vec![],
            artifact.to_vec(),
        );
        sha
    }

    /// Answer `POST /cli/v1/lease` with a lease for `sha`, signed by `key` as `kid`.
    pub fn lease(&self, kid: &str, key: &Ed25519KeyPair, sha: &str, exp: u64) {
        let h = b64(
            serde_json::json!({ "alg": "EdDSA", "typ": "JWT", "kid": kid })
                .to_string()
                .as_bytes(),
        );
        let p = b64(serde_json::json!({ "sub": "user", "gid": "grant", "artifact_sha256": sha, "iat": unix_now(), "exp": exp }).to_string().as_bytes());
        let s = b64(key.sign(format!("{h}.{p}").as_bytes()).as_ref());
        let body = serde_json::json!({ "lease": format!("{h}.{p}.{s}") }).to_string();
        self.route(
            "POST",
            "/cli/v1/lease",
            200,
            vec![("content-type", "application/json".into())],
            body,
        );
    }

    /// Publish lease verification keys, current first.
    pub fn lease_keys(&self, keys: &[(&str, &Ed25519KeyPair)]) {
        let keys: Vec<_> = keys
            .iter()
            .map(|(kid, k)| serde_json::json!({ "kty": "OKP", "crv": "Ed25519", "x": b64(k.public_key().as_ref()), "kid": kid, "use": "sig", "alg": "EdDSA" }))
            .collect();
        self.route(
            "GET",
            "/.well-known/impeccable-cli-keys.json",
            200,
            vec![("content-type", "application/json".into())],
            serde_json::json!({ "keys": keys }).to_string(),
        );
    }
}

fn parse_critique_label(body: &serde_json::Value) -> Result<(), &'static str> {
    if let Some(key) = body.get("repoKey").filter(|v| !v.is_null()) {
        if !key.as_str().is_some_and(|s| {
            s.len() == 64
                && s.bytes()
                    .all(|c| c.is_ascii_digit() || (b'a'..=b'f').contains(&c))
        }) {
            return Err("repoKey");
        }
    }
    if parse_label(body.get("label"))?.is_some() && body.get("repoKey").is_none_or(|v| v.is_null())
    {
        return Err("label");
    }
    // Where a local critique ran (REN-2377): each refused by its own name, each only with repoKey.
    let keyed = body.get("repoKey").is_some_and(|v| !v.is_null());
    if let Some(b) = body.get("branch") {
        let ok = b.as_str().is_some_and(|b| (1..=255).contains(&b.chars().count()) && !b.chars().any(char::is_control));
        if !ok || !keyed { return Err("branch"); }
    }
    if let Some(h) = body.get("headSha") {
        let ok = h.as_str().is_some_and(|h| matches!(h.len(), 40 | 64) && h.bytes().all(|c| c.is_ascii_digit() || (b'a'..=b'f').contains(&c)));
        if !ok || !keyed { return Err("headSha"); }
    }
    if let Some(n) = body.get("pr") {
        if !n.as_u64().is_some_and(|n| n >= 1) || !keyed { return Err("pr"); }
    }
    if !valid_was(body) || (body.get("was").is_some() && !keyed) {
        return Err("was");
    }
    Ok(())
}

/// pristine#8070 (REN-2047): `was` is optional, and when present it is the
/// 64-hex lowercase key the repository had before it gained an origin.
fn valid_was(body: &serde_json::Value) -> bool {
    body.get("was").is_none_or(|w| {
        w.as_str().is_some_and(|s| s.len() == 64 && s.bytes().all(|c| c.is_ascii_digit() || (b'a'..=b'f').contains(&c)))
    })
}

/// The service's `parseScan` (pristine src/health/payload.ts, REN-1559 v1),
/// ported so a body it would refuse fails a test here first. The clock
/// window is left out: tests don't control the CLI's clock.
pub fn parse_scan(b: &serde_json::Value) -> Result<(), &'static str> {
    use serde_json::Value;
    let hex = |s: &str, n: usize| {
        s.len() == n
            && s.bytes()
                .all(|c| c.is_ascii_digit() || (b'a'..=b'f').contains(&c))
    };
    let count = |v: &Value| v.as_u64().is_some_and(|n| n <= 1_000_000);
    let o = b.as_object().ok_or("not an object")?;
    const KEYS: &[&str] = &[
        "version",
        "scanId",
        "repoKey",
        "streamKey",
        "scannedAt",
        "coverage",
        "rulesetId",
        "fingerprintVersion",
        "engineVersion",
        "filesScanned",
        "findings",
        "advisory",
        "rules",
        "fingerprints",
        "truncated",
        "label",
        "was",
    ];
    if o.keys().any(|k| !KEYS.contains(&k.as_str())) {
        return Err("unknown field");
    }
    if !valid_was(b) {
        return Err("was");
    }
    if b["version"] != 1 { return Err("version"); }
    if b["coverage"] != "full" { return Err("coverage"); }
    let id = b["scanId"].as_str().ok_or("scanId")?;
    let parts: Vec<&str> = id.split('-').collect();
    if parts.iter().map(|p| p.len()).collect::<Vec<_>>() != [8, 4, 4, 4, 12] || !parts.iter().all(|p| hex(p, p.len())) {
        return Err("scanId");
    }
    for k in ["repoKey", "streamKey", "rulesetId"] {
        if !b[k].as_str().is_some_and(|s| hex(s, 64)) { return Err("key"); }
    }
    let at = b["scannedAt"].as_str().ok_or("scannedAt")?;
    if at.len() != 24 || !at.ends_with('Z') || &at[10..11] != "T" { return Err("scannedAt"); }
    if !b["fingerprintVersion"].as_u64().is_some_and(|n| (1..=1000).contains(&n)) { return Err("fingerprintVersion"); }
    let ev = b["engineVersion"].as_str().ok_or("engineVersion")?;
    if ev.len() > 64 || ev.split(['-', '+']).next().unwrap().split('.').count() != 3 { return Err("engineVersion"); }
    for k in ["filesScanned", "findings", "advisory"] {
        if !count(&b[k]) { return Err("count"); }
    }
    let rules = b["rules"].as_object().ok_or("rules")?;
    if rules.len() > 300 { return Err("rules"); }
    let (mut f, mut a) = (0, 0);
    for (id, r) in rules {
        let ok = !id.is_empty() && id.len() <= 80
            && id.bytes().next().is_some_and(|c| c.is_ascii_lowercase() || c.is_ascii_digit())
            && id.bytes().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'/' || c == b'-');
        let r = r.as_object().ok_or("rules")?;
        if !ok || r.keys().any(|k| k != "findings" && k != "advisory") || !count(&r["findings"]) || !count(&r["advisory"]) {
            return Err("rules");
        }
        f += r["findings"].as_u64().unwrap();
        a += r["advisory"].as_u64().unwrap();
    }
    if Some(f) != b["findings"].as_u64() || Some(a) != b["advisory"].as_u64() { return Err("rules do not sum"); }
    if b["fingerprints"].is_null() {
        if b["truncated"] != true { return Err("fingerprints"); }
    } else {
        if !(b.get("truncated").is_none() || b["truncated"] == false) { return Err("truncated"); }
        let fps = b["fingerprints"].as_object().ok_or("fingerprints")?;
        if fps.len() > 5000 { return Err("fingerprints"); }
        let mut total = 0;
        for (fp, n) in fps {
            if !hex(fp, 32) || !count(n) || n == 0 { return Err("fingerprints"); }
            total += n.as_u64().unwrap();
        }
        if Some(total) != b["findings"].as_u64() {
            return Err("fingerprints do not sum");
        }
    }
    parse_label(b.get("label"))?;
    if serde_json::to_vec(b).unwrap().len() > 256 * 1024 {
        return Err("too_large");
    }
    Ok(())
}

/// The service's shared parseLabel (pristine#4721): reject forbidden characters
/// before trimming, so a tab or BOM is never repaired into a valid name.
pub fn parse_label(value: Option<&serde_json::Value>) -> Result<Option<String>, &'static str> {
    let Some(value) = value.filter(|v| !v.is_null()) else {
        return Ok(None);
    };
    let name = value.as_str().ok_or("label")?;
    // Unicode Cf, matching the server's property escape. Rust strings cannot
    // contain lone surrogates (Cs); is_control covers Cc.
    let format = |c| {
        matches!(c, '\u{AD}' | '\u{600}'..='\u{605}' | '\u{61C}' | '\u{6DD}' | '\u{70F}'
        | '\u{890}'..='\u{891}' | '\u{8E2}' | '\u{180E}' | '\u{200B}'..='\u{200F}'
        | '\u{202A}'..='\u{202E}' | '\u{2060}'..='\u{2064}' | '\u{2066}'..='\u{206F}'
        | '\u{FEFF}' | '\u{FFF9}'..='\u{FFFB}' | '\u{110BD}' | '\u{110CD}'
        | '\u{13430}'..='\u{1343F}' | '\u{1BCA0}'..='\u{1BCA3}' | '\u{1D173}'..='\u{1D17A}'
        | '\u{E0001}' | '\u{E0020}'..='\u{E007F}')
    };
    if name
        .chars()
        .any(|c| matches!(c, '@' | ':' | '/' | '\\') || c.is_control() || format(c))
    {
        return Err("label");
    }
    let name = name.trim();
    if name.is_empty() || name.chars().count() > 100 {
        return Err("label");
    }
    Ok(Some(name.to_string()))
}

/// The foundations ids the service accepts.
const FOUNDATION_IDS: &[&str] = &[
    "design-tokens",
    "no-generic-ai-patterns",
    "readable-contrast",
    "reduced-motion",
    "app-icons",
    "not-found-page",
    "social-previews",
    "secrets-out-of-repo",
    "real-packages",
    "dependency-scanning",
    "reversible-migrations",
    "ci-runs-tests",
    "error-tracking",
    "infrastructure-as-code",
    "legal-pages",
    "readme-runs",
    "no-giant-files",
    "current-dependencies",
];

/// The revocation endpoint metadata names, with the lock released before the caller's next one.
fn revocation_endpoint(issuer: &str, knobs: &Mutex<Knobs>) -> String {
    let path = knobs.lock().unwrap().revocation_path.clone();
    format!("{issuer}{}", path.as_deref().unwrap_or("/oauth/revoke"))
}
