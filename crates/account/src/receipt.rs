//! Page receipts shared by CLI uploads.
use crate::config::Account;
use impeccable_common::Io;

pub fn page(account: &Account, page: &str, label: Option<&str>) -> Option<String> {
    let mut url = url::Url::parse(&format!("{}/-/{page}", account.home_url()?)).ok()?;
    if let Some(label) = label {
        url.query_pairs_mut().append_pair("repo", label);
    }
    Some(url.into())
}

/// The page the service says an upload landed on (its answer's http(s) `url`),
/// else [`page`]'s link built here (REN-2343).
/// Only a whole http(s) address with a host and no control characters, so a
/// bad answer can't print a dead link or extra terminal lines.
pub fn landed(answer: &serde_json::Value, built: Option<String>) -> Option<String> {
    answer["url"]
        .as_str()
        .filter(|u| !u.chars().any(char::is_control))
        .and_then(|u| url::Url::parse(u).ok())
        .filter(|u| matches!(u.scheme(), "http" | "https") && u.host_str().is_some_and(|h| !h.is_empty()))
        .map(String::from)
        .or(built)
}

thread_local! {
    static JSON_RECEIPTS: std::cell::RefCell<Option<Vec<(bool, String)>>> = const { std::cell::RefCell::new(None) };
    static JSON_NEXT: std::cell::RefCell<Option<Option<serde_json::Value>>> = const { std::cell::RefCell::new(None) };
}

/// Collect page receipts while a machine-output command runs. Other notices
/// still obey the caller's quiet flag; no receipt text enters its streams.
/// A [`saved_first`] page leads the list, whatever its address looks like.
pub fn capture<T>(run: impl FnOnce() -> T) -> (T, Vec<String>) {
    JSON_RECEIPTS.with(|receipts| *receipts.borrow_mut() = Some(Vec::new()));
    JSON_NEXT.with(|next| *next.borrow_mut() = Some(None));
    let result = run();
    let mut urls = JSON_RECEIPTS.with(|receipts| receipts.borrow_mut().take().unwrap_or_default());
    urls.sort_by_key(|(first, _)| !first);
    (result, urls.into_iter().map(|(_, url)| url).collect())
}

pub fn saved(io: &mut Io, url: Option<String>, quiet: bool) {
    record(io, url, quiet, false);
}

/// [`saved`] for the page a scan's JSON `savedTo` names when it saved several:
/// Foundations.
pub fn saved_first(io: &mut Io, url: Option<String>, quiet: bool) {
    record(io, url, quiet, true);
}

fn record(io: &mut Io, url: Option<String>, quiet: bool, first: bool) {
    if let Some(url) = url {
        let captured = JSON_RECEIPTS.with(|receipts| {
            if let Some(urls) = receipts.borrow_mut().as_mut() {
                urls.push((first, url.clone()));
                true
            } else { false }
        });
        if !captured && !quiet {
            io.err(&format!("Saved to Impeccable: {url}\n"));
        }
    }
}

/// The first thing to fix a Foundations upload answered (`next`, REN-2687):
/// printed for a person, or kept for a JSON scan's `next` while [`capture`]
/// runs. Its words are the service's, so only short text with no control
/// characters reaches the terminal; anything else is dropped.
pub fn next(io: &mut Io, answer: &serde_json::Value, quiet: bool) {
    let Some(item) = answer["next"].get(0) else { return };
    let text = |key: &str| item[key].as_str().filter(|s| !s.is_empty() && s.len() <= 600 && !s.chars().any(char::is_control));
    let (Some(id), Some(name)) = (text("id"), text("name")) else { return };
    let ask = text("ask");
    let kept = JSON_NEXT.with(|next| match next.borrow_mut().as_mut() {
        Some(slot) => { *slot = Some(serde_json::json!({ "id": id, "name": name, "ask": ask })); true }
        None => false,
    });
    if !kept && !quiet {
        match ask {
            Some(ask) => io.err(&format!("Next to fix: {name}. For your agent: {ask}\n")),
            None => io.err(&format!("Next to fix: {name}.\n")),
        }
    }
}

/// The next step a [`capture`] kept, taken once.
pub fn take_next() -> Option<serde_json::Value> {
    JSON_NEXT.with(|next| next.borrow_mut().take().flatten())
}

pub fn failed(io: &mut Io, what: &str, quiet: bool) {
    if !quiet {
        io.err(&format!("Not saved to Impeccable: {what}. Run it again to save it.\n"));
    }
}

/// One plain line for an upload that didn't land: what, why in the person's words, and the one step.
pub fn failed_upload(io: &mut Io, what: &str, error: &crate::http::ApiError, quiet: bool) {
    if quiet { return; }
    use crate::http::ApiError::{Network, Status};
    let (why, step) = match error {
        Network(_) => ("Impeccable couldn't be reached", "Run it again to save it."),
        Status { status: 401, .. } => ("your sign-in has expired", "Run npx impeccable login."),
        Status { status: 429, .. } => ("too many uploads just now", "Run it again later to save it."),
        Status { .. } => ("Impeccable had a problem", "Run it again to save it."),
    };
    io.err(&format!("{what} not saved to Impeccable: {why}. {step}\n"));
}
