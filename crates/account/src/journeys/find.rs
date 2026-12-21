//! Finding a past journey again: `journeys list`, and `journeys status <link>`
//! for a link that does not carry the journey's id (a replay or a share link).
//!
//! Both routes are newer than journeys themselves. A service without them
//! answers a bare 404, which reads as "not yet" here (`not-built`), never as
//! journeys being off and never as "update the CLI".
use super::{id_shape, one_line, plain, report, Door, Say, Stop, Step, JOURNEYS, MAX_ANSWER};
use crate::http::ApiError;
use crate::session::SessionError;
use impeccable_common::Io;
use serde_json::{Map, Value};

/// A read whose 404 the caller names: `Err(Ok(code))` for a 404 (its code,
/// `None` for a bare one), else the read's stop.
fn read(door: &mut Door, path: &str) -> Result<Value, Result<Option<String>, Stop>> {
    door.session.get(path).map_err(|e| match e {
        SessionError::Api(ApiError::Status { status: 404, code, .. }) => Ok(code),
        e => Err(super::stop_of(e, &door.env)),
    })
}

/// Which journeys `journeys list` asks for.
pub(super) struct Page<'a> {
    pub repo: Option<&'a str>,
    pub app: Option<&'a str>,
    /// Everyone's journeys Impeccable walked on this pull request.
    pub pr: Option<u64>,
    /// Only those in this state (`done`, `walking`, ...).
    pub state: Option<&'a str>,
    /// Only those asked for at or after this time.
    pub after: Option<&'a str>,
    /// How many (the service's default when `None`).
    pub limit: Option<u32>,
    /// Only those asked for before this time.
    pub before: Option<&'a str>,
}

/// Pages read for one `journeys list` at most: a short page that says
/// there are older ones is read on from there.
const PAGES: usize = 5;

/// `journeys list`: the person's own journeys, newest first.
pub(super) fn list(door: &mut Door, page: Page, say: &Say, io: &mut Io) -> Result<i32, Stop> {
    let want = page.limit.unwrap_or(20) as usize;
    // The filters as flags and as the service's query, in one order: for every page, the hint to older ones and an empty list.
    let pr = page.pr.map(|n| n.to_string());
    let filters: Vec<(&str, &str)> = [("repo", page.repo), ("app", page.app), ("pr", pr.as_deref()), ("state", page.state), ("after", page.after)]
        .into_iter()
        .filter_map(|(k, v)| Some((k, v?)))
        .collect();
    let flags: String = filters.iter().map(|(k, v)| format!(" --{k} {v}")).collect();
    let mut before = page.before.map(str::to_string);
    let mut rows: Vec<Value> = Vec::new();
    let mut first: Option<Value> = None;
    let mut older: Option<String> = None;
    let mut pages = 0;
    for _ in 0..PAGES {
        pages += 1;
        let mut query = url::form_urlencoded::Serializer::new(String::new());
        query.extend_pairs(&filters);
        // Later pages ask for what is still wanted, so the list stays within --limit.
        if let Some(limit) = page.limit {
            query.append_pair("limit", &(limit as usize - rows.len()).to_string());
        }
        if let Some(before) = &before {
            query.append_pair("before", before);
        }
        let query = query.finish();
        let path = if query.is_empty() { JOURNEYS.to_string() } else { format!("{JOURNEYS}?{query}") };
        let answer = match read(door, &path) {
            Ok(v) => v,
            Err(Ok(None)) => {
                let status_cmd = crate::next_step::command(&io.env, "journeys status <id>");
                return Err(Stop::Said(
                    "not-built",
                    format!("Impeccable can't list journeys yet. Read one by the id it printed with `{status_cmd}`."),
                ));
            }
            Err(Ok(Some(code))) => return Err(super::stop_of(not_found(code), &door.env)),
            // A pull request's journeys are for whoever can read its repository on GitHub.
            Err(Err(Stop::Refusal(code))) if code == "no-access" && page.pr.is_some() => {
                return Err(Stop::Said(
                    "no-access",
                    format!(
                        "You can't see the journeys on {}#{}: you can't read that repository on GitHub, or it isn't connected to Impeccable.",
                        plain(page.repo.unwrap_or("")),
                        pr.as_deref().unwrap_or("")
                    ),
                ));
            }
            Err(Err(stop)) => return Err(stop),
        };
        let list = answer["journeys"]
            .as_array()
            .filter(|list| list.iter().all(|j| j["id"].as_str().is_some_and(id_shape)))
            .ok_or(Stop::Outdated)?;
        rows.extend(list.iter().cloned());
        // Where the next page starts; a page may be short, even empty, and still have one.
        older = answer["older"].as_str().map(str::to_string);
        first.get_or_insert(answer);
        if rows.len() >= want || older.is_none() {
            break;
        }
        before = older.clone();
    }
    let first = first.unwrap_or_default();
    if say.json {
        // One page as the service sent it; several as one list and where the next starts.
        let json = if pages == 1 {
            first
        } else {
            let mut json = serde_json::json!({ "journeys": rows });
            if let Some(older) = &older {
                json["older"] = older.clone().into();
            }
            json
        };
        say.out(io, &json.to_string());
        return Ok(0);
    }
    if rows.is_empty() && older.is_none() {
        // A filter that matches nothing is not an account with no journeys.
        let asked = flags.clone() + &page.before.map_or(String::new(), |b| format!(" --before {b}"));
        if asked.is_empty() {
            let start_cmd = crate::next_step::command(&io.env, "journeys \"what to try\" --url <address>");
            say.out(io, &format!("No journeys yet. Start one with `{start_cmd}`."));
        } else {
            say.out(io, &format!("No journeys match{}.", plain(&asked)));
        }
        return Ok(0);
    }
    for j in &rows {
        let at = j["startedAt"].as_str().or_else(|| j["createdAt"].as_str());
        let when = at.map_or(String::new(), when);
        let who = match &j["persona"] {
            Value::String(name) => plain(name),
            p => plain(p["name"].as_str().unwrap_or("")),
        };
        let how = match (j["verdict"]["words"].as_str(), j["state"].as_str().unwrap_or("")) {
            (Some(words), _) => plain(words),
            (None, "walking") => "Still going".into(),
            (None, "queued" | "waiting_for_browser") => "Not started yet".into(),
            (None, "failed") => "Stopped partway".into(),
            (None, "cancelled") => "Cancelled".into(),
            (None, _) => "Ended".into(),
        };
        let task = one_line(j["task"].as_str().unwrap_or(""), 80);
        let id = plain(j["id"].as_str().unwrap_or(""));
        // Which repository it ran in; none for one in the person's own space.
        let repo = j["repo"].as_str().map_or(String::new(), |r| say.dim(&format!("  {}", plain(r))));
        say.out(io, &format!("  {}  {}  {who} · {how}{repo}", say.bold(&id), say.dim(&when)));
        if !task.is_empty() {
            say.out(io, &format!("      {task}"));
        }
        // A pull request's journeys: the commit each push walked, what its review kept, and its replay.
        if page.pr.is_some() {
            let head = j["head"].as_str().filter(|h| h.bytes().all(|b| b.is_ascii_hexdigit()));
            let mut about: Vec<String> = head.map(|h| format!("commit {}", &h[..h.len().min(7)])).into_iter().collect();
            if let Some(n) = j["findings"].as_u64() {
                about.push(if n == 0 { "nothing to fix".into() } else { super::plural(n, "thing") + " to fix" });
            }
            if !about.is_empty() {
                say.out(io, &say.dim(&format!("      {}", about.join(" · "))));
            }
            if let Some(replay) = j["page"].as_str().and_then(|p| super::own_page(&door.account.issuer, p)) {
                say.out(io, &format!("      {replay}"));
            }
        }
    }
    // The older ones (`more`: a count, from services before `older`).
    if let Some(older) = older.as_deref().filter(|o| super::time_shape(o)) {
        let older_cmd = crate::next_step::command(&io.env, &format!("journeys list{flags} --before {older}"));
        say.out(io, &say.dim(&format!("Older ones: `{older_cmd}`.")));
    } else if let Some(more) = first["more"].as_u64().filter(|n| *n > 0) {
        say.out(io, &say.dim(&format!("{more} older not shown. Narrow it with --repo owner/name.")));
    }
    let status_cmd = crate::next_step::command(&io.env, "journeys status <id>");
    // Everyone's journeys on a pull request: each opens at its link, and status reads only your own.
    let read = if page.pr.is_some() { "Open one at its link, or read your own with" } else { "Read one with" };
    say.out(io, &say.dim(&format!("{read} `{status_cmd}`.")));
    Ok(0)
}

/// "2026-12-14 10:02 UTC" from the service's ISO time.
fn when(iso: &str) -> String {
    match (iso.get(..10), iso.get(11..16)) {
        (Some(day), Some(time)) if iso.ends_with('Z') => format!("{day} {time} UTC"),
        _ => plain(iso),
    }
}

/// A 404 with a code the route has no line of its own for, as any read's.
fn not_found(code: String) -> SessionError {
    SessionError::Api(ApiError::Status { status: 404, code: Some(code), field: None })
}

/// What a link names: the id of the person's own journey, or a shared read.
pub(super) enum Found {
    Id(String),
    Shared(Value),
}

/// `journeys status <link>` for a replay or share link: the service says
/// which journey it is, or sends the shared read.
pub(super) fn lookup(door: &mut Door, link: &str) -> Result<Found, Stop> {
    let query = url::form_urlencoded::Serializer::new(String::new())
        .append_pair("link", link)
        .finish();
    let instead = "Use the id it printed, or the link to its page (…/outings/<id>).";
    let said = |code, line: String| Err(Stop::Said(code, line));
    match read(door, &format!("{JOURNEYS}/lookup?{query}")) {
        Ok(v) => {
            let id = v["id"].as_str().filter(|id| id_shape(id));
            match (id, v.get("shared").filter(|s| s.is_object())) {
                (Some(id), _) => Ok(Found::Id(id.to_string())),
                (None, Some(shared)) => Ok(Found::Shared(shared.clone())),
                _ => Err(Stop::Outdated),
            }
        }
        Err(Ok(None)) => said(
            "not-built",
            format!("Impeccable can't read a journey from that link yet. {instead}"),
        ),
        // A teammate's journey or one that's gone; or a service without this route, which reads `lookup` as a
        // journey's id. That one has no list either, so a bare 404 there says which.
        Err(Ok(Some(code))) if code == "no-outing" => match read(door, &format!("{JOURNEYS}?limit=1")) {
            Err(Ok(None)) => said(
                "not-built",
                format!("Impeccable can't read a journey from that link yet. {instead}"),
            ),
            // No answer, or a sign-in it won't take: that, not a journey missing.
            Err(Err(stop)) => Err(stop),
            _ => said(
                "no-outing",
                format!("Impeccable can't find one of your journeys at that link. {instead}"),
            ),
        },
        Err(Ok(Some(code))) if code == "no-share" => said(
            "no-share",
            "Impeccable can't find a journey at that link. Check the link, or use the journey's id.".into(),
        ),
        Err(Ok(Some(code))) => Err(super::stop_of(not_found(code), &door.env)),
        Err(Err(stop)) => Err(stop),
    }
}

/// A journey someone shared: how it ended, the task, the things to fix and
/// the replay; with `--steps` every step and what the persona said.
pub(super) fn shared(read: &Value, say: &Say, io: &mut Io) -> i32 {
    if say.json {
        say.out(io, &serde_json::json!({ "shared": read }).to_string());
        return 0;
    }
    if say.steps {
        for (i, s) in read["steps"].as_array().into_iter().flatten().enumerate() {
            let step = Step {
                n: s["n"].as_u64().unwrap_or(i as u64 + 1),
                did: s["did"].as_str().unwrap_or("").to_string(),
                said: s["said"].as_str().map(str::to_string),
                still: None,
                after_still: None,
                issue: None,
                said_no: false,
            };
            report::step(say, io, &step);
        }
        say.out(io, "");
    }
    let ended = one_line(read["ended"].as_str().unwrap_or(""), MAX_ANSWER);
    let who = one_line(read["persona"].as_str().unwrap_or(""), 80);
    let headline = match (ended.is_empty(), who.is_empty()) {
        (false, _) => ended,
        (true, false) => format!("{who}'s journey, shared with you."),
        (true, true) => "A journey shared with you.".into(),
    };
    say.out(io, &say.bold(&headline));
    let task = one_line(read["task"].as_str().unwrap_or(""), MAX_ANSWER);
    if !task.is_empty() {
        say.out(io, &format!("Task: {task}"));
    }
    report::things_to_fix(read, &Map::new(), None, say, io);
    if let Some(replay) = read["replay"].as_str() {
        say.out(io, &format!("Watch it again: {}", plain(replay)));
    }
    0
}
