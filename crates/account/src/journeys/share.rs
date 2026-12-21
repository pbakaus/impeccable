//! `journeys share <id>`: the link a journey's page makes with Share, made
//! from the terminal. Anyone with it can watch the ended journey without
//! signing in, for 30 days. Only one link stands per journey, so making
//! another turns the one before off; `--revoke` turns it off.
//! `POST /cli/v1/journeys/<id>/share` with `{}`, or `{revoke: true}`.
use super::{Door, Say, Stop, JOURNEYS, NO_OUTING};
use crate::http::ApiError;
use crate::session::SessionError;
use impeccable_common::Io;
use serde_json::{json, Value};

pub(super) fn command(id: &str, revoke: bool, door: &mut Door, say: &Say, io: &mut Io) -> Result<i32, Stop> {
    let url = format!("{}{JOURNEYS}/{id}/share", door.account.issuer);
    let body = if revoke { json!({ "revoke": true }) } else { json!({}) };
    let answer = match door.session.call(|client, token| client.post_json(&url, token, body.clone())) {
        Ok(answer) => answer,
        // A service without the route: the journey itself still reads there.
        Err(SessionError::Api(ApiError::Status { status: 404, code: None, .. })) => {
            return match door.session.get(&format!("{JOURNEYS}/{id}")) {
                Ok(_) => Err(Stop::Said("not-built", "Impeccable can't share journeys from the terminal yet. Use Share on the journey's page.".into())),
                Err(e) => Err(super::stop_of(e, &door.env)),
            };
        }
        Err(e) => {
            let line = match &e {
                SessionError::Api(ApiError::Status { status: 403 | 404 | 409, code: Some(code), .. }) => refused(code, id, door),
                _ => None,
            };
            return Err(line.unwrap_or_else(|| super::stop_of(e, &door.env)));
        }
    };
    let link = match &answer["link"] {
        Value::Null if revoke => None,
        Value::String(link) if !revoke && url::Url::parse(link).is_ok_and(|u| matches!(u.scheme(), "http" | "https")) => Some(link.clone()),
        _ => return Err(Stop::Outdated),
    };
    if say.json {
        say.out(io, &answer.to_string());
        return Ok(0);
    }
    match link {
        Some(link) => {
            say.info(io, "Anyone with this link can watch the journey without signing in, for 30 days. Any link made for it before no longer opens.");
            say.out(io, &link);
            let revoke_cmd = crate::next_step::command(&io.env, &format!("journeys share {id} --revoke"));
            say.info(io, &format!("Turn it off with `{revoke_cmd}`."));
        }
        None => say.info(io, "The link is off. Anyone who opens it now sees nothing."),
    }
    Ok(0)
}

/// The line for each refusal the share route sends.
fn refused(code: &str, id: &str, door: &Door) -> Option<Stop> {
    Some(match code {
        "no-outing" => Stop::Said("no-outing", NO_OUTING.into()),
        "no-access" => Stop::Said("no-access", "GitHub doesn't let you write to that journey's repository now, so no link was made.".into()),
        "not-ended" => {
            let share_cmd = crate::next_step::command(&door.env, &format!("journeys share {id}"));
            Stop::Said("not-ended", format!("That journey hasn't ended yet. Share it once it has, with `{share_cmd}`."))
        }
        "not-shareable" => Stop::Said("not-shareable", "Impeccable can't make or turn off a link for that journey right now. Use Share on its page in Impeccable.".into()),
        // Making a link is its own permission, off unless ticked at sign-in; turning one off never needs it.
        "insufficient_scope" => {
            let login_cmd = crate::next_step::command(&door.env, "login --force");
            Stop::Said("insufficient_scope", format!("This sign-in isn't allowed to make share links. Run `{login_cmd}`, tick Share journeys publicly, then try again."))
        }
        _ => return None,
    })
}
