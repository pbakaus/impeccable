//! `impeccable journeys`: one of an app's personas takes a saved journey,
//! or a goal given for the occasion, through the app at an address, and the
//! command reports each step, the issues they hit and where to watch it again.
//!
//! The service runs the journey (`/cli/v1/journeys` and `/cli/v1/workflows`,
//! scope `journeys:start`). In the person's own Chrome it runs through the
//! Impeccable extension, which takes it over from the journey's page. This
//! file starts one, opens that page, polls until the journey ends and prints
//! what the service says. Every refusal is a code with one fixed line here:
//! no sentence of the service's and no token is ever printed. With `--json`
//! stdout carries exactly one JSON object and the lines go to stderr.
//! docs/CLI-CONTRACT.md ("Journeys") has the whole contract.
use std::collections::HashMap;
use crate::config::Account;
use crate::http::{ApiError, Client};
use crate::session::{Session, SessionError};
use impeccable_common::Io;
use serde_json::{json, Map, Value};
use std::io::Write;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::LazyLock;
use std::time::{Duration, Instant};

mod approve;
mod find;
mod lines;
mod report;
mod share;

const JOURNEYS: &str = "/cli/v1/journeys";
const WORKFLOWS: &str = "/cli/v1/workflows";
const PERSONAS: &str = "/cli/v1/personas";

/// The states the service names, and the three a journey ends in. They are
/// the service's wire words; none reaches the person.
const STATES: [&str; 6] = [
    "queued",
    "waiting_for_browser",
    "walking",
    "done",
    "failed",
    "cancelled",
];
const ENDED: [&str; 3] = ["done", "failed", "cancelled"];
/// A persona's options (`devices`, `sees`, `disabilities`) as the service
/// names them, and the everyday words taken for some (`phone` for `mobile`).
/// The extension reads the same file, so every surface offers the same ones.
static OPTIONS: LazyLock<Value> = LazyLock::new(|| {
    serde_json::from_str(include_str!("../../../extension/walks/persona-options.json"))
        .expect("persona-options.json is JSON")
});
/// In place of a persona's slug: the service picks one of the app's personas.
const ANYONE: &str = "auto";

const MAX_SLUG: usize = 64;
const MAX_GOAL: usize = 2000;
const MAX_URL: usize = 2048;
/// Characters of a persona's answer the result prints.
const MAX_ANSWER: usize = 600;
/// The largest still `journeys still` takes.
const MAX_STILL: u64 = 5 * 1024 * 1024;

const POLL: Duration = Duration::from_secs(1);
/// How long a journey is watched before the command stops watching.
const JOURNEY_TIMEOUT: Duration = Duration::from_secs(20 * 60);
/// How long a journey may wait for the person's Chrome: just past the
/// service's own five minutes for a journey a command started, so its ending,
/// which says why, comes first. The lines say "five minutes".
const BROWSER_WAIT: Duration = Duration::from_secs(5 * 60 + 30);

/// How long an allowed journey waits for a busy Chrome before the command
/// says so, once.
const BUSY_NOTE: Duration = Duration::from_secs(30);

/// [`BUSY_NOTE`], unless a test shortens it with `IMPECCABLE_TEST_BUSY_NOTE_MS`.
fn busy_note(io: &Io) -> Duration {
    io.env("IMPECCABLE_TEST_BUSY_NOTE_MS")
        .and_then(|v| v.parse().ok())
        .map_or(BUSY_NOTE, Duration::from_millis)
}

/// [`BROWSER_WAIT`], unless a test shortens it with
/// `IMPECCABLE_TEST_BROWSER_WAIT_MS`.
fn browser_wait(io: &Io) -> Duration {
    io.env("IMPECCABLE_TEST_BROWSER_WAIT_MS")
        .and_then(|ms| ms.parse().ok())
        .map_or(BROWSER_WAIT, Duration::from_millis)
}

/// Polls in a row that may go unanswered before the command gives up.
const MISSES: u32 = 5;
/// How long `--pr` waits for a preview that isn't there yet.
const PREVIEW_WAIT: Duration = Duration::from_secs(3 * 60);

/// Where the Impeccable extension is installed and updated: the tests' own
/// copy, as the lines say it from the table's `store`.
#[cfg(test)]
macro_rules! store {
    () => {
        "https://chromewebstore.google.com/detail/impeccable/bdkgmiklpdmaojlpflclinlofgjfpabf"
    };
}
/// No Impeccable extension set up in the person's Chrome: what to do, in order.
fn no_extension() -> String {
    lines::said("chrome", "no-extension")
}
/// An extension too old for the journey: what to do, in order.
fn old_extension() -> String {
    lines::said("ended", "protocol")
}

/// How long a sign-in answered from here may stand before it is asked again:
/// the person may have pressed Enter before they had finished.
const SIGN_IN_AGAIN: Duration = Duration::from_secs(10);

const USAGE: &str = "Usage:
  impeccable journeys <saved journey | \"a goal in plain words\"> (--url <address> | --pr <n>) [options]
      one of your app's personas takes the saved journey, or the goal,
      through your app and reports each step, the issues they hit and a
      link to watch it again
  impeccable journeys saved [--repo <owner/name>] [--app <key>] [--json]
      list the app's saved journeys
  impeccable journeys personas [--repo <owner/name>] [--app <key>] [--json]
      list the app's personas: who can take a journey, by name and role;
      outside a repository, your own
  impeccable journeys list [--repo <owner/name>] [--app <key>] [--pr <n>] [--state <state>]
                           [--after <time>] [--before <time>] [--limit <n>] [--json]
      your journeys in every repository, newest first, with the id to read
      each one by and its repository; with --pr, everyone's journeys
      Impeccable ran on that pull request
  impeccable journeys status <id | run id | link> [--wait <seconds>] [--steps] [--json]
      how a journey went, or where it stands: the result and the issues
      they hit; with --steps or --json, everything its replay shows; with
      --wait, follow it for at most that long first
  impeccable journeys stop <id> [--json]
      call a journey off
  impeccable journeys answer <id> yes|no|continue [--json]
      answer what a journey is waiting on: its plan, a Yes or No, or
      continue once you have signed in yourself
  impeccable journeys personas create \"who they are\" [--device <size>] [--disability <kind>] [--json]
      make a persona of your own from a sentence or two: Impeccable writes
      their card, and they take journeys on any site with --as <slug>
  impeccable journeys personas remove <slug> [--json]
      delete one of your own personas for good
  impeccable journeys still <id> <step> [after] [--json]
      save a step's picture to a file and print where, or with `after` the
      page once the step's action settled; its link on the journey's page
      needs a web sign-in, this uses your login
  impeccable journeys share <id> [--revoke] [--json]
      make the link an ended journey's page makes with Share: anyone with
      it can watch the journey without signing in, for 30 days, and a new
      one turns the one before off; --revoke turns it off

Options:
  --url <address>      where the journey starts, such as http://localhost:5173/todos
  --pr <n>             start on pull request <n>'s preview instead
  --as <persona>       who takes it, by their slug (default: one of the app's personas)
  --new                they arrive as someone new (default: someone who has been before)
  --device <size>      phone, tablet or desktop (default: the persona's own
                       device); several, such as phone,tablet, run one after
                       another. personas create takes one
  --disability <kind>  personas create: low-vision, blind, colour-blind,
                       motor, hearing, cognitive or dyslexia
  --plan <id>          start the plan an earlier run printed, steps that
                       can't be undone included (within 30 minutes)
  --no-wait-preview    with --pr, stop at once if the preview isn't ready
                       (default: wait up to 3 minutes for it)
  --save <name>        save the goal as a journey called <name>, then run it
  --detach             exit once the journey has started, printing its id and
                       page; it goes on, and `journeys status <id>` says how it went
  --wait <seconds>     journeys status: follow the journey for at most that long
                       (default: read it once)
  --steps              also print every step with what the persona said, its
                       pictures and what a screen reader read, their recap,
                       and the map of where they went with its notes
  --limit <n>          journeys list: how many (default 20, at most 50)
  --before <time>      journeys list: only ones asked for before this time,
                       such as the one it printed for older journeys
  --after <time>       journeys list: only ones asked for at or after this time
  --state <state>      journeys list: only ones in this state, such as done,
                       failed or cancelled
  --repo <owner/name>  the repository (default: this checkout's origin).
                       Outside a checkout, a journey with --url runs in your
                       own space, with your own personas. journeys list
                       covers every repository, unless --repo, --app or --pr
                       picks one
  --app <key>          the app (default main, or the repository's only app;
                       journeys list: every app)
  --json               print only the result, as one JSON object with
                       everything Impeccable sent, every step included
  -h, --help           show this help

Journeys need your Impeccable account: run `impeccable login` once.

The journey's page opens in your browser only when someone is at this
terminal: not under CI, with --json, or when output goes to a pipe or a
file. IMPECCABLE_NO_BROWSER=1 never opens it. The link is printed either way.

Asking for a journey on an address is your yes for Chrome to open it. A
journey started with --url and a goal shows its plan first. If a step
can't be undone (it deletes, pays or sends), it starts only after your yes.
When a journey it follows waits on you (that yes, a Yes or No before a
risky step, a sign-in you do yourself in the journey's tab), the command
asks right here if someone is at this terminal. It never asks for a
password.
Otherwise (CI, --json, --detach, or input or output not a terminal) it
never asks: it prints what the journey waits for and the command that
answers it, and exits 3. A plan that needs a yes then doesn't start: run
the same command again with --plan <id> to start it.

Exit codes:
  0  the journey reached its goal
  1  it ended without getting there, or stopped partway
  2  it couldn't start (a refusal, bad usage), or the command stopped
     watching before the end (timeout, Ctrl-C)
  3  it is waiting on you (see above), or a plan waits for your yes; for
     journeys status, also that it is still going
  4  not signed in: run `impeccable login`, then try again
  With several devices: 2 if any couldn't start, else 1 if any didn't get
  there, else 0. --detach exits 0 once the journey has started, journeys
  stop 0 once it is called off (or had already ended), journeys answer
  0 once the answer is taken, and journeys share 0 once the link is made
  or turned off.";

/// The help, naming the sign-in command as this run's sign-in lines spell it.
pub(crate) fn usage(env: &HashMap<String, String>) -> String {
    USAGE.replace("`impeccable login`", &format!("`{}`", crate::next_step::login_command(env)))
}

/// What the command was run on, for the lines that name it.
#[derive(Default, Clone)]
struct Ctx {
    repo: String,
    app: String,
    workflow: Option<String>,
    url: Option<String>,
    pr: Option<u64>,
    persona: Option<String>,
    save: Option<String>,
    id: Option<String>,
    /// The journey's page, once the service has named one this CLI may open.
    page: Option<String>,
    /// The device the journey is at, once the service has said.
    device: Option<String>,
    /// Whether the journey was called off when the command stopped watching it.
    cancelled: bool,
    /// Whether a read asks for everything the replay shows (`?detail=1`).
    detail: bool,
    /// Whether this journey is one of several devices run one after another.
    series: bool,
    /// How this run spells itself in the commands its lines name.
    cli: Option<String>,
    /// Whether the journey was asked to run in the cloud (--cloud), which opens previews only.
    cloud: bool,
}

impl Ctx {
    /// `<self> <subcommand>`: [`crate::next_step::command`] for this run.
    fn command(&self, subcommand: &str) -> String {
        format!("{} {subcommand}", self.cli.as_deref().unwrap_or(crate::next_step::NPX))
    }
}

/// Why the command stopped short.
enum Stop {
    /// The service's refusal code. One [`refusal_line`] has no line for
    /// reads as [`Stop::Unknown`] but keeps its code for `--json`.
    Refusal(String),
    Timeout,
    /// The journey waited in Chrome for longer than [`BROWSER_WAIT`], and the
    /// service said nothing of Chrome: closed, or never took it. Its line is
    /// true of both.
    NotStarted,
    Stopped,
    Unreachable,
    Outdated,
    Unknown,
    NoRepo,
    /// `no-app`, with the app keys the service listed.
    NoApp(Vec<String>),
    Usage(String),
    /// No sign-in this command can use, and the line that says what to do.
    SignIn(String),
    /// A code, and the line the command that met it gives it.
    Said(&'static str, String),
    /// A refusal code and which of its cases the service said it was
    /// (`why`), one [`because_line`] has a line for.
    Because(String, String),
}

/// No journey of the person's has the id they gave.
fn no_outing() -> String {
    lines::line("refused", "no-outing", "cli", &[]).unwrap_or_default()
}

/// The address the journey was asked to open, as a line may print it: never
/// with the user name or password it may carry.
fn shown_url(c: &Ctx) -> String {
    let Some(given) = &c.url else { return "that address".into() };
    match url::Url::parse(given) {
        Ok(mut u) if !u.username().is_empty() || u.password().is_some() => {
            let _ = u.set_username("");
            let _ = u.set_password(None);
            u.to_string()
        }
        // Not an address this can read: never echoed, as it may carry a password.
        Err(_) => "that address".into(),
        Ok(_) => given.clone(),
    }
}

/// One line for each refusal code the service's contract lists, from the
/// table every door reads ([`lines`]).
fn refusal_line(code: &str, c: &Ctx) -> Option<String> {
    let (repo, app) = (c.repo.as_str(), c.app.as_str());
    let pr = c.pr.unwrap_or(0).to_string();
    let url = match code {
        // The preview isn't one the repository's host is known to deploy: the line names what was asked for.
        "needs-plan" => c.url.clone().unwrap_or_else(|| format!("the preview of pull request #{pr}")),
        _ => shown_url(c),
    };
    let personas = c.command(&format!(
        "journeys personas{}{}",
        if repo.is_empty() { String::new() } else { format!(" --repo {repo}") },
        if app == "main" { String::new() } else { format!(" --app {app}") }
    ));
    let persona = c.persona.as_deref().map(|p| p.strip_prefix("default:").unwrap_or(p)).unwrap_or_default();
    let setup = c.command("");
    let setup = setup.trim_end();
    let vars = [
        ("repo", repo),
        ("repo-name", repo.split('/').nth(1).unwrap_or("")),
        ("owner", repo.split('/').next().unwrap_or("")),
        ("app", app),
        ("persona", persona),
        ("workflow", c.workflow.as_deref().unwrap_or_default()),
        ("save", c.save.as_deref().unwrap_or_default()),
        ("url", &url),
        ("pr", &pr),
        ("login", &c.command("login")),
        ("setup", setup),
        ("personas", &personas),
        ("saved", &c.command("journeys saved")),
        ("plan-page", PLAN_PAGE),
    ];
    // A --pr start has no address of its own to name: the refusal is of the pull request's preview.
    let key = if code == "bad-url" && c.url.is_none() { "cli-pr" } else if code == "bad-url" && c.cloud { "cli-cloud" } else { "cli" };
    // Outside a repository the person's own space is asked: its rows have a `cli-own` line where they differ.
    let own = if c.repo.is_empty() { lines::line("refused", code, "cli-own", &vars) } else { None };
    own.or_else(|| lines::line("refused", code, key, &vars))
}

/// Where an account without Pro starts its trial, when no sign-in says which service.
const PLAN_PAGE: &str = "https://app.impeccable.style/app/-/account?tab=plan";

/// An account without Impeccable Pro: journeys come with it, and its Plan page
/// starts the trial. A test or local service has no app of its own to link.
fn not_pro(env: &HashMap<String, String>) -> String {
    let home = Account::from_env(env).ok().and_then(|a| a.home_url()).unwrap_or("https://app.impeccable.style/app");
    let plan = format!("{home}/-/account?tab=plan");
    lines::line("refused", "not-pro", "cli", &[("plan-page", &plan)]).unwrap_or_default()
}

/// The line for a refusal whose service said which of its code's cases it
/// was (`why`). A `why` this version has no line for keeps the code's own.
fn because_line(code: &str, why: &str, c: &Ctx) -> Option<String> {
    const AGAIN: &str = "Run the same command without --plan for a new plan.";
    let no_access = |key: &str| {
        lines::line("refused", "no-access", key, &[("repo", &c.repo), ("owner", c.repo.split('/').next().unwrap_or(""))])
    };
    Some(match (code, why) {
        ("no-access", "no-workspace") => no_access("cli-no-workspace")?,
        ("no-access", "moved") => no_access("cli-moved")?,
        ("bad-plan", "expired") => format!("That plan is more than 30 minutes old. {AGAIN}"),
        ("bad-plan", "other-journey") => {
            format!("That plan was made for another goal, address, persona, device, repository or app. {AGAIN}")
        }
        ("bad-plan", "used") => format!("That plan started a journey already. {AGAIN}"),
        _ => return None,
    })
}

/// Why a journey that started ended `failed`, by the journey's own code,
/// for Impeccable's own reasons and Chrome's ([`report::stopped_line`] has
/// the page's, the tab's and the person's). `who` is the persona the
/// service named. The codes are free-form: the ones the table has get a line
/// of their own.
fn failure_line(code: &str, c: &Ctx, who: Option<&str>) -> String {
    let vars = [
        ("persona", who.or(c.persona.as_deref()).unwrap_or_default()),
        ("app", c.app.as_str()),
        ("url", c.url.as_deref().unwrap_or_default()),
        ("page", c.page.as_deref().unwrap_or_default()),
    ];
    // Outside a repository the persona was one of the person's own: those rows have a `cli-own` line.
    let own = if c.repo.is_empty() { lines::line("ended", code, "cli-own", &vars) } else { None };
    own.or_else(|| lines::line("ended", code, "cli", &vars)).unwrap_or_else(|| match &c.page {
        Some(page) => format!("Something went wrong on Impeccable's side. Run it again, or see what happened at {page}"),
        None => "Something went wrong on Impeccable's side. Run it again.".into(),
    })
}

pub(crate) fn signed_out(env: &HashMap<String, String>) -> String {
    format!("Journeys need your Impeccable account. {}", crate::next_step::run_login(env))
}
pub(crate) fn expired(env: &HashMap<String, String>) -> String {
    format!("Your sign-in expired. {}", crate::next_step::run_login(env))
}
pub(crate) fn unreadable(env: &HashMap<String, String>) -> String {
    format!("Impeccable couldn't read the sign-in saved on this computer. {}", crate::next_step::run_login(env))
}

impl Stop {
    /// The code `--json` prints.
    fn code(&self) -> &str {
        match self {
            Stop::Refusal(code) => code,
            Stop::Timeout => "timeout",
            Stop::NotStarted => "no-browser",
            Stop::Stopped => "stopped",
            Stop::Unreachable => "unreachable",
            Stop::Outdated => "outdated",
            Stop::Unknown => "unknown",
            Stop::NoRepo | Stop::Usage(_) => "bad-usage",
            Stop::NoApp(_) => "no-app",
            Stop::SignIn(_) => "not-signed-in",
            Stop::Said(code, _) => code,
            Stop::Because(code, _) => code,
        }
    }

    fn line(&self, c: &Ctx) -> String {
        let minutes = JOURNEY_TIMEOUT.as_secs() / 60;
        let at = |words: &str| match &c.page {
            Some(page) => format!("{words} at {page}"),
            None => format!("{words}."),
        };
        match self {
            Stop::Refusal(code) => refusal_line(code, c).unwrap_or_else(|| Stop::Unknown.line(c)),
            Stop::Timeout if c.cancelled => format!("The journey took longer than {minutes} minutes, so it was called off."),
            Stop::Timeout => at(&format!("The journey is taking longer than {minutes} minutes, so this stopped watching. It may still be going")),
            // A service that says nothing of Chrome: the line is true whether Chrome is closed or never took it.
            Stop::NotStarted if c.cancelled => {
                "The journey didn't begin in your Chrome within five minutes, so it ended. Check Chrome is open and the Impeccable extension is on and signed in, then run this again.".into()
            }
            Stop::NotStarted => at("The journey didn't begin in your Chrome within five minutes, so this stopped watching. It may still be waiting"),
            Stop::Stopped if c.id.is_none() => "Stopped before the next journey started.".into(),
            Stop::Stopped if c.cancelled => "Stopped. The journey is called off.".into(),
            Stop::Stopped => at("Stopped watching. The journey may still be going"),
            Stop::Unreachable => "Impeccable didn't answer. Try again in a minute.".into(),
            // This version of the command can't read the service: a newer one can.
            Stop::Outdated | Stop::Unknown => lines::line("refused", "bad-request", "cli", &[]).unwrap_or_default(),
            Stop::NoRepo => "Run this in a checkout of your GitHub repository, or name it with --repo owner/name.".into(),
            Stop::NoApp(keys) if keys.is_empty() => refusal_line("no-app", c).unwrap_or_default(),
            Stop::NoApp(keys) => format!("{} has no app called {}. Its apps are {}: pick one with --app <key>.", c.repo, c.app, keys.join(", ")),
            Stop::Usage(line) | Stop::SignIn(line) | Stop::Said(_, line) => line.clone(),
            Stop::Because(code, why) => because_line(code, why, c).unwrap_or_else(|| Stop::Refusal(code.clone()).line(c)),
        }
    }

    fn exit(&self) -> i32 {
        if matches!(self, Stop::SignIn(_)) {
            crate::next_step::SIGNED_OUT
        } else {
            2
        }
    }
}

/// A refused request's situation: its code's (with [`Stop::Unknown`]'s line
/// for one this version has none for), the sign-in lines for a grant the
/// service won't take, `unreachable` for no answer or a server error, else
/// `unknown`.
fn stop_of(e: SessionError, env: &HashMap<String, String>) -> Stop {
    // A refusal the service said which case of it was, with a line for that case.
    if let SessionError::Api(ApiError::Status { code: Some(code), why: Some(why), .. }) = &e {
        if because_line(code, why, &Ctx::default()).is_some() {
            return Stop::Because(code.clone(), why.clone());
        }
    }
    // The codes and exits each had before, with what stopped them said instead.
    if crate::codex::blocked(env, &e) {
        let line = crate::codex::BLOCKED.to_string();
        return if matches!(e, SessionError::Api(_)) { Stop::Said("unreachable", line) } else { Stop::SignIn(line) };
    }
    match e {
        SessionError::NotSignedIn => Stop::SignIn(signed_out(env)),
        SessionError::Expired | SessionError::Api(ApiError::Status { status: 401, .. }) => {
            Stop::SignIn(expired(env))
        }
        SessionError::Api(ApiError::Status { status, code, apps, .. }) => match code.as_deref().filter(|c| !c.is_empty()) {
            Some("not-signed-in") => Stop::SignIn(expired(env)),
            Some("no-app") => Stop::NoApp(apps),
            // A sign-in from before journeys: the grant lacks their scope.
            Some("insufficient_scope") => Stop::SignIn(format!(
                "Journeys need a fresh sign-in. {}",
                crate::next_step::run_login(env)
            )),
            // Its line links the Plan page of the service this CLI is signed in to.
            Some("not-pro") => Stop::Said("not-pro", not_pro(env)),
            Some(code) if refusal_line(code, &Ctx::default()).is_some() => {
                Stop::Refusal(code.into())
            }
            // Where journeys are switched off the door is not there at all.
            None if status == 404 => Stop::Refusal("not-enabled".into()),
            _ if status >= 500 => Stop::Unreachable,
            // A code from a newer service: its line says to update, its code is the service's own.
            Some(code) => Stop::Refusal(code.into()),
            None => Stop::Unknown,
        },
        SessionError::Api(ApiError::Network(_)) => Stop::Unreachable,
        SessionError::Busy(_)
        | SessionError::CredentialStore(_)
        | SessionError::KeychainMigrationRefused(_)
        | SessionError::Local(_) => Stop::SignIn(unreadable(env)),
    }
}

/* ------------------------------- output ------------------------------- */

/// Where lines go, and whether they carry colour. With `--json`, stdout
/// carries the one object and every line goes to stderr.
struct Say {
    json: bool,
    color: bool,
    /// `--steps`: every step with what the persona said, and their recap.
    steps: bool,
    /// Someone is at this terminal to ask (stdin and stdout are terminals,
    /// not CI, not `--json`).
    ask: bool,
}

impl Say {
    fn out(&self, io: &mut Io, line: &str) {
        io.out(&format!("{line}\n"));
        let _ = io.stdout.flush();
    }
    fn info(&self, io: &mut Io, line: &str) {
        if self.json {
            io.err(&format!("{line}\n"));
            let _ = io.stderr.flush();
        } else {
            self.out(io, line);
        }
    }
    /// The link on a line of its own, bare, so it copies whole.
    fn link(&self, io: &mut Io, words: &str, url: &str) {
        self.info(io, words);
        self.info(io, url);
    }
    fn ink(&self, open: &str, close: &str, s: &str) -> String {
        if self.color {
            format!("\x1b[{open}m{s}\x1b[{close}m")
        } else {
            s.to_string()
        }
    }
    fn bold(&self, s: &str) -> String {
        self.ink("1", "22", s)
    }
    fn dim(&self, s: &str) -> String {
        self.ink("2", "22", s)
    }
    fn green(&self, s: &str) -> String {
        self.ink("32", "39", s)
    }
    fn red(&self, s: &str) -> String {
        self.ink("31", "39", s)
    }
    fn yellow(&self, s: &str) -> String {
        self.ink("33", "39", s)
    }
}

fn color(io: &Io) -> bool {
    use std::io::IsTerminal;
    std::io::stdout().is_terminal()
        && io.env("NO_COLOR").is_none_or(|v| v.is_empty())
        && io.env("TERM").is_none_or(|t| t != "dumb")
}

/// Text from the service (what the persona did and found, workflow names)
/// reaches the terminal without its control characters, so no escape
/// sequence in it can move the cursor or recolour the screen.
fn plain(s: &str) -> String {
    s.chars().filter(|c| !c.is_control()).collect()
}

/// Longer text from the service (a persona's answer) as one line of at most
/// `max` characters: each run of whitespace one space, no control characters.
fn one_line(s: &str, max: usize) -> String {
    let words = plain(&s.replace(char::is_whitespace, " "));
    let line = words.split_whitespace().collect::<Vec<_>>().join(" ");
    if line.chars().count() <= max {
        return line;
    }
    let cut: String = line.chars().take(max - 1).collect();
    format!("{}…", cut.trim_end())
}

/// 48s, 1m 04s.
fn duration(ms: u64) -> String {
    let s = (ms + 500) / 1000;
    if s < 60 {
        format!("{s}s")
    } else {
        format!("{}m {:02}s", s / 60, s % 60)
    }
}

fn plural(n: u64, one: &str) -> String {
    format!("{n} {one}{}", if n == 1 { "" } else { "s" })
}

/// How a device reads to a person.
fn device_word(device: &str) -> &str {
    if device == "mobile" {
        "phone"
    } else {
        device
    }
}

fn on_device(device: Option<&str>) -> String {
    device.map_or(String::new(), |d| format!(" on a {}", device_word(d)))
}

/* ------------------------------- shapes ------------------------------- */

/// A workflow's slug: lowercase letters and digits in runs joined by single
/// hyphens.
fn slug_shape(v: &str) -> bool {
    !v.is_empty()
        && v.bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
        && !v.starts_with('-')
        && !v.ends_with('-')
        && !v.contains("--")
}

fn is_slug(v: &str) -> bool {
    v.len() <= MAX_SLUG && slug_shape(v)
}

/// `owner/name`, as GitHub spells them.
fn repo_shape(v: &str) -> bool {
    let name = |s: &str, max: usize, extra: &[u8]| {
        (1..=max).contains(&s.len())
            && s.bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-' || extra.contains(&b))
    };
    v.split_once('/')
        .is_some_and(|(owner, repo)| name(owner, 39, b"") && name(repo, 100, b"._"))
}

fn app_shape(v: &str) -> bool {
    (1..=80).contains(&v.len())
        && v.as_bytes()[0].is_ascii_alphanumeric()
        && v.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
}

/// A journey's id goes into a URL path, so nothing else is allowed through.
fn id_shape(v: &str) -> bool {
    (1..=100).contains(&v.len())
        && v.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}

/// A plan's id as the service signs it, `<body>.<signature>` in base64url,
/// printed into a command to copy, so only characters a shell leaves alone
/// get through. Its body carries the plan's steps, so it runs to a few
/// thousand characters.
fn plan_shape(v: &str) -> bool {
    (1..=8192).contains(&v.len())
        && v.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"_-.".contains(&b))
}

/// The states `journeys list --state` takes, as the service names them.
const LISTED_STATES: [&str; 7] = ["queued", "waiting_for_browser", "walking", "reviewing", "done", "failed", "cancelled"];

/// A time `journeys list --before` takes, as the service writes one
/// (`2026-12-14`, `2026-12-14T09:30:00.000Z`).
fn time_shape(t: &str) -> bool {
    (1..=40).contains(&t.len()) && t.bytes().all(|b| b.is_ascii_digit() || b"-:.TZ".contains(&b))
}

/// The id of a journey's run (`i181003016-…` in a workspace, `p42-…` in a
/// person's own space), as the check's and the replay's links carry it,
/// which reads the journey it walked under that journey's id.
fn run_shape(v: &str) -> bool {
    v.strip_prefix(['i', 'p'])
        .and_then(|rest| rest.split_once('-'))
        .is_some_and(|(n, _)| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
}

/// The journey a link to its page names (`…/outings/<id>`), by the id in it.
fn id_in_link(link: &str) -> Option<String> {
    let page = url::Url::parse(link).ok()?;
    if !matches!(page.scheme(), "http" | "https") {
        return None;
    }
    let path: Vec<&str> = page.path_segments()?.collect();
    path.windows(2)
        .find(|w| w[0] == "outings")
        .map(|w| w[1].to_string())
        .filter(|id| id_shape(id))
}

/// The service's name for one of a persona's `options` (OPTIONS), given by
/// that name or by its everyday word; `None` when it is none of them.
fn option_named(options: &str, given: &str) -> Option<&'static str> {
    let all: &'static Value = &OPTIONS;
    let name = all["aliases"][given].as_str().unwrap_or(given);
    all[options].as_array()?.iter().filter_map(Value::as_str).find(|o| *o == name)
}

/// The devices `--device` names, in the order given, each once; `None` when
/// one is no device. `phone` is `mobile` by its everyday name.
fn parse_devices(given: &[String]) -> Option<Vec<String>> {
    let mut devices: Vec<String> = Vec::new();
    for name in given.iter().flat_map(|g| g.split(',')) {
        let device = option_named("devices", &name.trim().to_ascii_lowercase())?;
        if !devices.iter().any(|d| d == device) {
            devices.push(device.to_string());
        }
    }
    Some(devices)
}

fn device_of(v: &Value) -> Option<String> {
    v.as_str()
        .and_then(|d| option_named("devices", d))
        .map(str::to_string)
}

/// A page of the service's this CLI may show and open: https (http only
/// between a loopback service and a loopback page), without credentials, on
/// the service's own host or the site above it (`api.example.com` and
/// `example.com`). The CLI never builds a page address itself.
fn own_page(issuer: &str, raw: &str) -> Option<String> {
    let page = url::Url::parse(raw).ok()?;
    let service = url::Url::parse(issuer).ok()?;
    let loopback = crate::config::loopback_url(&service);
    let secure = page.scheme() == "https"
        || (loopback && page.scheme() == "http" && crate::config::loopback_url(&page));
    let same = match (page.host_str(), service.host_str()) {
        (Some(p), Some(s)) => {
            p == s
                || (loopback && crate::config::loopback_url(&page))
                || matches!(service.host(), Some(url::Host::Domain(_)))
                    && s.split_once('.').is_some_and(|(_, parent)| {
                        // Never a country-code suffix (service.co.uk -> co.uk).
                        parent
                            .rsplit_once('.')
                            .is_some_and(|(_, tld)| tld.len() > 2)
                            && (p == parent || p.ends_with(&format!(".{parent}")))
                    })
        }
        _ => false,
    };
    (secure && same && page.username().is_empty() && page.password().is_none())
        .then(|| page.into())
}

struct Step {
    n: u64,
    did: String,
    /// What the persona said at this step.
    said: Option<String>,
    /// The step's picture, and the one once its action settled, each a link
    /// this CLI may show.
    still: Option<String>,
    after_still: Option<String>,
    issue: Option<String>,
    /// Tried, and nothing on the page came of it.
    missed: bool,
    /// The person said No to this step, or to one before it.
    said_no: bool,
}

/// Where a journey stands, as `GET /cli/v1/journeys/<id>` answers.
struct Status {
    id: String,
    state: String,
    steps: Vec<Step>,
    /// How it ended; `None` until it has.
    outcome: Option<Map<String, Value>>,
    error: Option<String>,
    device: Option<String>,
    page: Option<String>,
    /// Who is taking it: name, and role when the persona has one.
    persona: Option<(String, Option<String>)>,
    /// The whole answer, which `--json` passes on.
    raw: Value,
    /// Who answered it, for the links this CLI may show.
    issuer: String,
}

/// A journey answer's persona, `{slug, name, role}`: name, and role when it
/// has one. Null (a preset walk, a cast not read yet) is none.
fn persona_of(v: &Value) -> Option<(String, Option<String>)> {
    let p = v.get("persona")?;
    Some((plain(p["name"].as_str()?), p["role"].as_str().map(plain)))
}

/// "Mira (Returning shopper)", or "Mira" with no role.
fn named(name: &str, role: Option<&str>) -> String {
    match role {
        Some(role) => format!("{name} ({role})"),
        None => name.to_string(),
    }
}

fn outcome_shape(v: &Value) -> bool {
    let list = |k: &str, each: &dyn Fn(&Value) -> bool| {
        v.get(k)
            .and_then(Value::as_array)
            .is_some_and(|a| a.iter().all(each))
    };
    v.get("finished").is_some_and(Value::is_boolean)
        && v.get("steps").is_some_and(Value::is_u64)
        && v.get("ms").is_some_and(Value::is_u64)
        && list("doneWhen", &|d| d["text"].is_string() && (d["met"].is_boolean() || d["met"].is_null()))
        && list("issues", &|i| i["step"].is_u64() && i["what"].is_string())
        && v.get("replayUrl")
            .is_some_and(|u| u.is_null() || u.is_string())
}

impl Status {
    fn read(v: &Value, id: &str, issuer: &str) -> Option<Status> {
        let state = v["state"].as_str().filter(|s| STATES.contains(s))?;
        // A journey's id is a UUID, which the service spells in lower case; a run id reads as its journey's.
        if !v["id"].as_str().is_some_and(|got| got.eq_ignore_ascii_case(id) || (run_shape(id) && id_shape(got))) {
            return None;
        }
        let mut steps = Vec::new();
        for s in v["steps"].as_array()? {
            let issue = match s.get("issue") {
                None => None,
                Some(i) => Some(i.as_str()?.to_string()),
            };
            steps.push(Step {
                n: s["n"].as_u64()?,
                did: s["did"].as_str()?.to_string(),
                said: s["said"].as_str().map(str::to_string),
                still: s["still"].as_str().and_then(|u| own_page(issuer, u)),
                after_still: s["afterStill"].as_str().and_then(|u| own_page(issuer, u)),
                issue,
                missed: s["missed"] == true,
                said_no: s["refused"] == "no",
            });
        }
        let outcome = match v.get("outcome")? {
            Value::Null => None,
            o if outcome_shape(o) => o.as_object().cloned(),
            _ => return None,
        };
        let error = match v.get("error") {
            None | Some(Value::Null) => None,
            Some(e) => Some(e.as_str()?.to_string()),
        };
        let device = match v.get("device") {
            None => None,
            Some(d) => Some(device_of(d)?),
        };
        Some(Status {
            id: v["id"].as_str()?.to_string(),
            state: state.to_string(),
            steps,
            outcome,
            error,
            device,
            page: v["page"].as_str().and_then(|p| own_page(issuer, p)),
            persona: persona_of(v),
            raw: v.clone(),
            issuer: issuer.to_string(),
        })
    }

    /// The issues of the steps so far.
    fn issues(&self) -> Vec<Value> {
        self.steps
            .iter()
            .filter_map(|s| {
                let what = s.issue.as_ref()?;
                Some(json!({ "step": s.n, "page": "", "what": what }))
            })
            .collect()
    }

    /// What a journey that has ended answers with. The service fills
    /// `outcome` once it has ended; should it not, the result says what the
    /// steps say and no more.
    fn outcome(&self) -> Map<String, Value> {
        self.outcome.clone().unwrap_or_else(|| {
            json!({
                "finished": false, "steps": self.steps.len(), "ms": null,
                "doneWhen": [], "issues": self.issues(), "replayUrl": null,
            })
            .as_object()
            .cloned()
            .unwrap_or_default()
        })
    }
}

/* ------------------------------- the service ------------------------------- */

/// The signed-in session, and the calls a journey makes with it.
struct Door {
    session: Session,
    account: Account,
    /// The run's environment, for the command a sign-in failure names.
    env: HashMap<String, String>,
}

impl Door {
    fn open(io: &Io) -> Result<Door, Stop> {
        let account = Account::from_env(&io.env).map_err(|e| Stop::Usage(format!("{e}.")))?;
        let session = Session::load(&account).map_err(|e| stop_of(e, &io.env))?;
        Ok(Door { session, account, env: io.env.clone() })
    }

    /// One whole request takes at most `deadline`, connect to last byte.
    fn within(&mut self, deadline: Duration) {
        self.session.client = Client::with_deadline(&self.account, deadline);
    }

    fn get(&mut self, path: &str) -> Result<Value, Stop> {
        self.session.get(path).map_err(|e| stop_of(e, &self.env))
    }

    /// A read over by `by`, though a token refresh it started runs to its end.
    /// Out of time for the sign-in step, it is a read that didn't answer.
    fn get_by(&mut self, path: &str, by: Instant) -> Result<Value, Stop> {
        self.session.get_by(path, by).map_err(|e| match e {
            SessionError::Busy(_) | SessionError::Local(_) if Instant::now() >= by => Stop::Unreachable,
            e => stop_of(e, &self.env),
        })
    }

    fn post(&mut self, path: &str, body: Value) -> Result<Value, Stop> {
        let url = format!("{}{path}", self.account.issuer);
        self.session
            .call(|client, token| client.post_json(&url, token, body.clone()))
            .map_err(|e| stop_of(e, &self.env))
    }
}

/// The GitHub repository this checkout's `origin` names, as `owner/name`.
fn checkout_repo(io: &Io) -> Option<String> {
    let remote = crate::repo::git(&io.cwd.to_string_lossy(), &["remote", "get-url", "origin"])?;
    let slug = crate::repo::normalize_remote(&remote)?
        .strip_prefix("https://github.com/")?
        .to_string();
    repo_shape(&slug).then_some(slug)
}

/// Ctrl-C stops watching, and the journey is called off on the way out.
static CTRL_C: AtomicBool = AtomicBool::new(false);

#[cfg(unix)]
fn watch_ctrl_c() {
    extern "C" fn on(_: libc::c_int) {
        CTRL_C.store(true, Ordering::SeqCst);
        // A second Ctrl-C ends the command at once.
        unsafe { libc::signal(libc::SIGINT, libc::SIG_DFL) };
    }
    unsafe { libc::signal(libc::SIGINT, on as extern "C" fn(libc::c_int) as libc::sighandler_t) };
}
#[cfg(not(unix))]
fn watch_ctrl_c() {}

fn ctrl_c() -> bool {
    CTRL_C.load(Ordering::SeqCst)
}

/// Opens `url` in the system browser, unless nobody is at this terminal to
/// see it (`CI`, `--json`, stdout not a terminal) or `IMPECCABLE_NO_BROWSER`
/// is set, as `impeccable login` reads it. The link is printed either way.
fn open(io: &Io, json: bool, url: &str) -> bool {
    use std::io::IsTerminal;
    let someone = !json && std::io::stdout().is_terminal() && !io.env_truthy("CI");
    someone && !io.env_truthy("IMPECCABLE_NO_BROWSER") && crate::open_browser(url)
}

/// Someone is at this terminal to answer a question: stdin and stdout are
/// terminals, and it isn't CI.
fn someone_here(io: &Io) -> bool {
    use std::io::IsTerminal;
    std::io::stdin().is_terminal() && std::io::stdout().is_terminal() && !io.env_truthy("CI")
}

/* ------------------------------- commands ------------------------------- */

#[derive(Default)]
struct Args {
    url: Option<String>,
    pr: Option<String>,
    persona: Option<String>,
    save: Option<String>,
    wait: Option<String>,
    repo: Option<String>,
    app: Option<String>,
    devices: Vec<String>,
    /// `--plan`: the id of a plan an earlier run printed, to start it.
    plan: Option<String>,
    limit: Option<String>,
    before: Option<String>,
    after: Option<String>,
    state: Option<String>,
    /// `--disability`: how a persona `personas create` makes lives with one.
    disability: Option<String>,
    new: bool,
    no_wait_preview: bool,
    /// `--cloud`, kept so scripts that pass it still run; not in --help.
    cloud: bool,
    detach: bool,
    json: bool,
    steps: bool,
    /// `--revoke`: `journeys share` turns the link off.
    revoke: bool,
    help: bool,
    words: Vec<String>,
}

/// `None` for an option this command doesn't have, or one missing its value.
fn parse_args(args: &[String]) -> Option<Args> {
    let mut a = Args::default();
    let mut rest = args.iter();
    while let Some(arg) = rest.next() {
        let (name, inline) = match arg.split_once('=') {
            Some((name, value)) if name.starts_with("--") => (name, Some(value.to_string())),
            _ => (arg.as_str(), None),
        };
        let flag = match name {
            "--new" => Some(&mut a.new),
            "--cloud" => Some(&mut a.cloud),
            "--detach" => Some(&mut a.detach),
            "--json" => Some(&mut a.json),
            "--steps" => Some(&mut a.steps),
            "--revoke" => Some(&mut a.revoke),
            "--no-wait-preview" => Some(&mut a.no_wait_preview),
            "--help" | "-h" => Some(&mut a.help),
            _ => None,
        };
        if let Some(flag) = flag {
            if inline.is_some() {
                return None;
            }
            *flag = true;
            continue;
        }
        if !name.starts_with('-') || name == "-" {
            a.words.push(arg.clone());
            continue;
        }
        let value = inline.or_else(|| rest.next().cloned())?;
        match name {
            "--url" => a.url = Some(value),
            "--pr" => a.pr = Some(value),
            "--as" => a.persona = Some(value),
            "--save" => a.save = Some(value),
            "--wait" => a.wait = Some(value),
            "--repo" => a.repo = Some(value),
            "--app" => a.app = Some(value),
            "--device" => a.devices.push(value),
            "--limit" => a.limit = Some(value),
            "--before" => a.before = Some(value),
            "--after" => a.after = Some(value),
            "--state" => a.state = Some(value),
            "--plan" => a.plan = Some(value),
            "--disability" => a.disability = Some(value),
            _ => return None,
        }
    }
    Some(a)
}

/// What one journey answers with: its exit code, and the object `--json`
/// prints for it.
#[derive(Default)]
struct Done {
    code: i32,
    json: Value,
    device: Option<String>,
    /// The replay's own address, to open; `json` says it once, as `page`.
    replay: Option<String>,
}

/// `--save`: the goal saved as a workflow, once, before any journey; what
/// the journeys then name. Answers the part of the start request that says
/// what to do.
fn goal_of(
    target: &str,
    a: &Args,
    door: &mut Door,
    ctx: &mut Ctx,
    say: &Say,
    io: &mut Io,
) -> Result<Value, Stop> {
    if is_slug(target) {
        return Ok(json!({ "errand": target }));
    }
    let goal = target.trim();
    let Some(save) = &a.save else {
        return Ok(json!({ "goal": goal, "doneWhen": [] }));
    };
    let start_path = a
        .url
        .as_deref()
        .and_then(|u| url::Url::parse(u).ok())
        .map_or("/".to_string(), |u| u.path().to_string());
    // The first words of the goal, as the saved workflow's name.
    let words: Vec<&str> = goal.split_whitespace().take(6).collect();
    let name: String = words.join(" ").chars().take(60).collect();
    let name = name.trim_end().trim_end_matches(['.', ',', ';', ':', '!', '?']);
    let saved = door.post(
        WORKFLOWS,
        json!({
            "repo": ctx.repo, "app": ctx.app, "slug": save, "name": name, "goal": goal,
            "doneWhen": [], "startPath": start_path, "persona": a.persona,
        }),
    )?;
    let slug = saved["errand"]["slug"]
        .as_str()
        .filter(|s| is_slug(s))
        .ok_or(Stop::Outdated)?;
    ctx.workflow = Some(slug.to_string());
    let rerun_cmd = crate::next_step::command(&io.env, &format!("journeys {slug}"));
    say.info(
        io,
        &format!(
            "Saved as {}. Run it again any time with `{rerun_cmd}`.",
            say.bold(slug)
        ),
    );
    Ok(json!({ "errand": slug }))
}

/// One journey, at `device` or the persona's own: started, opened in Chrome
/// when Chrome needs the page, watched to its end (or left going with `--detach`).
fn journey(
    goal: &Value,
    device: Option<&str>,
    a: &Args,
    door: &mut Door,
    ctx: &mut Ctx,
    say: &Say,
    io: &mut Io,
) -> Result<Done, Stop> {
    // Ctrl-C between journeys starts no further ones.
    if ctrl_c() {
        return Err(Stop::Stopped);
    }
    let persona = a.persona.as_deref().unwrap_or(ANYONE);
    let chrome = !a.cloud;
    let mut body = goal.clone();
    // None for the person's own space: the service starts it there only when both are left out.
    if !ctx.repo.is_empty() {
        body["repo"] = ctx.repo.clone().into();
        body["app"] = ctx.app.clone().into();
    }
    match (&ctx.url, ctx.pr) {
        (Some(url), _) => body["url"] = url.clone().into(),
        (None, pr) => body["pr"] = pr.into(),
    }
    body["persona"] = persona.into();
    body["browser"] = if chrome { "chrome" } else { "cloud" }.into();
    body["visitMode"] = if a.new { "new" } else { "returning" }.into();
    if let Some(device) = device {
        body["device"] = device.into();
    }
    // The plan an earlier run printed: the service starts it only if it is this journey's.
    if let Some(plan) = &a.plan {
        body["plan"] = plan.clone().into();
    }
    let mut started = start(door, &body, ctx.pr.filter(|_| !a.no_wait_preview), io)?;
    // Said yes to, here or with --plan: a plan the service still holds for its yes is answered at once.
    let mut approved = a.plan.is_some();
    // Shown already, so not shown again once it starts.
    let mut plan_shown = false;
    if started["state"] == "needs_confirm" {
        // Nothing started: a plan with steps that can't be undone waits for a yes. A plan sent back is one the
        // service wouldn't take.
        let plan = started["plan"].clone();
        let plan_id = plan["id"]
            .as_str()
            .filter(|p| plan_shape(p))
            .ok_or(Stop::Outdated)?
            .to_string();
        let steps = approve::plan_steps(&plan["steps"]).ok_or(Stop::Outdated)?;
        if a.plan.is_some() {
            return Err(Stop::Refusal("bad-plan".into()));
        }
        say.info(io, "Here's the plan. Some of it can't be undone:");
        for line in approve::plan_lines(&steps, say) {
            say.info(io, &line);
        }
        if !say.ask || a.detach {
            // Nobody to ask: it doesn't start, and the plan is kept for a run that starts it.
            // One of several devices: its plan starts that device's journey alone.
            let again = match (ctx.series, device) {
                (true, Some(d)) => format!("run it again for this device alone with --device {d} --plan {plan_id}"),
                _ => format!("run the same command again with --plan {plan_id}"),
            };
            // Within the time its id still works, from the service's `plan.until`; 30 minutes from one that sends none.
            let within = plan["until"].as_str().and_then(approve::left_until).unwrap_or_else(|| "30 minutes".into());
            say.info(io, &format!("Nothing started. To start it, {again} within {within}."));
            let mut json = json!({ "state": "needs_confirm", "plan": plan });
            if let Some(device) = device {
                json["device"] = device.into();
            }
            return Ok(Done { code: 3, json, device: device.map(str::to_string), ..Done::default() });
        }
        // Only a reply typed once the plan shows is its yes.
        approve::forget();
        if let Some(line) = approve::plan_left_line(&plan, approve::now()) {
            say.info(io, &line);
        }
        io.out("Start it? [y/n]: ");
        let _ = io.stdout.flush();
        let reply = approve::next_line(ctrl_c);
        if ctrl_c() {
            return Err(Stop::Stopped);
        }
        if reply.as_deref().and_then(approve::yes_or_no) != Some(true) {
            return Err(Stop::Said("declined", "OK, nothing ran.".into()));
        }
        body["plan"] = plan_id.into();
        started = start(door, &body, None, io)?;
        if started["state"] == "needs_confirm" {
            return Err(Stop::Refusal("bad-plan".into()));
        }
        (approved, plan_shown) = (true, true);
    }
    let id = started["id"]
        .as_str()
        .filter(|id| id_shape(id))
        .ok_or(Stop::Outdated)?
        .to_string();
    let state = started["state"]
        .as_str()
        .filter(|s| STATES.contains(s))
        .ok_or(Stop::Outdated)?;
    ctx.id = Some(id.clone());
    // What it is actually at: the service's word, so a journey without
    // --device names the persona's own.
    ctx.device = match started.get("device") {
        None => device.map(str::to_string),
        Some(d) => Some(device_of(d).ok_or(Stop::Outdated)?),
    };
    // The journey's page is what hands the journey to the extension, so a
    // journey with no page this CLI may open cannot be shown or run.
    let page = started["page"]
        .as_str()
        .and_then(|p| own_page(&door.account.issuer, p))
        .ok_or(Stop::Outdated)?;
    ctx.page = Some(page.clone());

    // No extension has ever checked in for this account: nothing can begin it, so it is called off now, not waited on.
    if chrome && approve::no_extension(&started) {
        door.within(Duration::from_secs(3));
        ctx.cancelled = door.post(&format!("{JOURNEYS}/{id}/cancel"), json!({})).is_ok();
        return Err(Stop::Said("no-browser", no_extension()));
    }
    // The persona the service named, the one it picked included; else the slug asked for.
    let picked = persona_of(&started).map(|(name, role)| named(&name, role.as_deref()));
    let who = match &picked {
        Some(n) => n.as_str(),
        None if persona == ANYONE => "one of the app's personas",
        None => persona,
    };
    let what = match goal["errand"].as_str() {
        Some(workflow) => workflow.to_string(),
        None => format!("\"{}\"", goal["goal"].as_str().unwrap_or("")),
    };
    let on = match (&ctx.url, ctx.pr) {
        (Some(url), _) => url.clone(),
        (None, pr) => format!("the preview of #{}", pr.unwrap_or(0)),
    };
    let at = ctx
        .device
        .as_deref()
        .map_or(String::new(), |d| format!(",{}", on_device(Some(d))));
    say.info(
        io,
        &format!(
            "Off we go: {} is taking {} on {on}{at}.",
            say.bold(who),
            say.bold(&what)
        ),
    );
    // The plan it walks by, unless it waits for its yes (asked below) or was shown already.
    if let Some(steps) = approve::plan_steps(&started["plan"]["steps"]).filter(|_| !plan_shown && started["needs"]["kind"] != "plan") {
        let name = persona_of(&started).map_or("They".to_string(), |(n, _)| n);
        say.info(io, &format!("{name} will:"));
        for line in approve::plan_lines(&steps, say) {
            say.info(io, &line);
        }
    }
    // Said yes to already: the plan held on the person's Loop is answered from here too, and the first answer wins.
    if approved && started["needs"]["kind"] == "plan" {
        approve::confirm_plan(door, &id, started["needs"]["q"].as_str().filter(|q| !q.is_empty()))?;
    }
    // Watched from here, the page says so, which lets the extension close
    // that page once the journey's tab is open, and that tab at the end.
    let hand_off = if chrome && !a.detach {
        let mut u = url::Url::parse(&page).map_err(|_| Stop::Outdated)?;
        u.query_pairs_mut().append_pair("from", "terminal");
        u.to_string()
    } else {
        page.clone()
    };
    // Allowed, by the service's word, to a Chrome that acts on it: Chrome starts
    // it with no page, so none is opened here to put a second Start in front of
    // the person. So too for any Chrome the service says acts on it: only an
    // older service or extension still needs the page and its Start.
    let older = !started["chrome"].is_object() || approve::chrome_only(&started);
    let words = if !chrome {
        "Watch it here:"
    } else if approve::starts_by_itself(&started) {
        "Chrome starts it by itself once it's free, no click needed. Follow along here:"
    } else if !older {
        "It starts in your Chrome with the Impeccable extension, no click needed. Follow along here:"
    } else if open(io, a.json, &hand_off) {
        "It's in your Chrome now:"
    } else {
        "It's waiting in Chrome: open this page there, with the Impeccable extension, to start it."
    };
    say.link(io, words, &page);
    if let Some(line) = approve::chrome_line(&started).filter(|_| chrome) {
        say.info(io, &line);
    }
    if let Some(line) = approve::begin_line(&started, approve::now()) {
        say.info(io, &line);
    }
    if a.detach {
        let status_cmd = crate::next_step::command(&io.env, &format!("journeys status {id}"));
        let stop_cmd = crate::next_step::command(&io.env, &format!("journeys stop {id}"));
        // Waiting on the person from the start (a plan held for its yes): what, and the command that answers it.
        if let Some((need, _)) = approve::need_of(&started).filter(|_| !approved) {
            let name = persona_of(&started).map(|(n, _)| n);
            for line in approve::waiting_lines(&need, &id, name.as_deref(), approve::chrome_only(&started), say, io) {
                say.info(io, &line);
            }
        }
        say.info(io, &format!("It goes on without this. See how it's going with `{status_cmd}`, or stop it with `{stop_cmd}`."));
        let mut json = json!({ "id": id, "state": state, "page": page });
        if let Some(device) = &ctx.device {
            json["device"] = device.clone().into();
        }
        for key in ["needs", "chrome", "chromeUntil"] {
            if let Some(v) = started.get(key) {
                json[key] = v.clone();
            }
        }
        return Ok(Done {
            code: 0,
            json,
            device: ctx.device.clone(),
            ..Done::default()
        });
    }

    match watch(&id, chrome, None, door, ctx, say, io) {
        Ok(done) => {
            // The result's page opens in the Chrome that ran it, beside the line that links it.
            if let Some(replay) = done
                .replay
                .as_deref()
                .filter(|_| chrome)
                .and_then(|u| own_page(&door.account.issuer, u))
            {
                open(io, a.json, &replay);
            }
            Ok(done)
        }
        Err(stop) => {
            // Stopped watching while it is under way (Ctrl-C, the timeout,
            // nothing starting it in Chrome): it is called off, best effort.
            if matches!(stop, Stop::Stopped | Stop::Timeout) || stop.code() == "no-browser" {
                door.within(Duration::from_secs(3));
                ctx.cancelled = door
                    .post(&format!("{JOURNEYS}/{id}/cancel"), json!({}))
                    .is_ok();
            }
            // Why Chrome never took it says the journey ended: only once it was called off. If not, it may still wait.
            if !ctx.cancelled && matches!(stop, Stop::Said("no-browser", _)) {
                return Err(Stop::NotStarted);
            }
            Err(stop)
        }
    }
}

/// Starts the journey. With `--pr` (`pr`), a preview that isn't there yet
/// is waited for, up to [`PREVIEW_WAIT`], asking again less and less often.
fn start(door: &mut Door, body: &Value, pr: Option<u64>, io: &mut Io) -> Result<Value, Stop> {
    let since = Instant::now();
    let mut pause = Duration::from_secs(2);
    // When progress was last said, on stderr.
    let mut told: Option<Duration> = None;
    // A retry gets at least this long to answer, and never runs past PREVIEW_WAIT.
    const TRY: Duration = Duration::from_secs(5);
    let mut retry = false;
    loop {
        if retry {
            door.within(PREVIEW_WAIT.saturating_sub(since.elapsed()).min(crate::http::REQUEST_DEADLINE));
        }
        let sent = door.post(JOURNEYS, body.clone());
        if retry {
            door.within(crate::http::REQUEST_DEADLINE);
        }
        retry = true;
        match (sent, pr) {
            (Err(Stop::Refusal(code)), Some(n)) if code == "no-preview" && since.elapsed() + pause + TRY < PREVIEW_WAIT => {
                let waited = since.elapsed();
                let line = match told {
                    None => Some(format!("Pull request #{n} has no preview yet. Waiting up to 3 minutes for it (--no-wait-preview not to).")),
                    Some(t) if waited >= t + Duration::from_secs(60) => {
                        Some(format!("Still waiting for the preview of #{n} ({}).", duration(waited.as_millis() as u64)))
                    }
                    Some(_) => None,
                };
                if let Some(line) = line {
                    io.err(&format!("{line}\n"));
                    told = Some(waited);
                }
                let wake = Instant::now() + pause;
                while Instant::now() < wake {
                    if ctrl_c() {
                        return Err(Stop::Stopped);
                    }
                    std::thread::sleep(Duration::from_millis(50));
                }
                pause = (pause * 2).min(Duration::from_secs(15));
            }
            // On a start it may also be the plan's check that couldn't be made: a line true of both.
            (Err(Stop::Refusal(code)), _) if code == "not-started" => {
                return Err(Stop::Said("not-started", "Impeccable couldn't start the journey just now. Try again in a minute.".into()));
            }
            (answer, _) => return answer,
        }
    }
}

/// The journeys `--device` asks for, one after another (one Chrome): each
/// under a heading naming its device, then a short combined result. One that
/// can't start or is stopped ends the series, and the rest are not run.
fn journeys(
    target: &str,
    devices: &[String],
    a: &Args,
    door: &mut Door,
    ctx: &mut Ctx,
    say: &Say,
    io: &mut Io,
) -> Result<i32, Stop> {
    let goal = goal_of(target, a, door, ctx, say, io)?;
    if devices.len() <= 1 {
        let done = journey(&goal, devices.first().map(String::as_str), a, door, ctx, say, io)?;
        if a.json {
            say.out(io, &done.json.to_string());
        }
        return Ok(done.code);
    }
    let mut results: Vec<Done> = Vec::new();
    let mut ended = false;
    for (i, device) in devices.iter().enumerate() {
        if ended {
            results.push(Done {
                code: 2,
                json: json!({ "error": "not-run", "device": device }),
                device: Some(device.clone()),
                ..Done::default()
            });
            continue;
        }
        let mut each = Ctx {
            id: None,
            page: None,
            cancelled: false,
            series: true,
            device: Some(device.clone()),
            ..ctx.clone()
        };
        if !a.json {
            let word = device_word(device);
            let heading = format!("{}{}", word[..1].to_uppercase(), &word[1..]);
            let gap = if i > 0 { "\n" } else { "" };
            say.out(
                io,
                &format!(
                    "{gap}{} {}",
                    say.bold(&heading),
                    say.dim(&format!("({} of {})", i + 1, devices.len()))
                ),
            );
        }
        match journey(&goal, Some(device), a, door, &mut each, say, io) {
            Ok(done) => {
                // One waiting on the person holds the Chrome the rest would use.
                ended = done.code == 3;
                results.push(done);
            }
            // Nothing ran yet: a refusal of the whole run is answered for the whole run.
            Err(stop) if i == 0 && whole(&stop, ctx) => return Err(stop),
            Err(stop) => {
                say.info(io, &stop.line(&each));
                let at = each.device.clone().unwrap_or_else(|| device.clone());
                let mut json = json!({ "error": stop.code(), "device": at });
                if let Stop::Because(_, why) = &stop {
                    json["why"] = why.clone().into();
                }
                if let Some(id) = &each.id {
                    json["id"] = id.clone().into();
                }
                results.push(Done {
                    code: stop.exit(),
                    json,
                    device: Some(device.clone()),
                    ..Done::default()
                });
                ended = true;
            }
        }
    }
    if a.json {
        let all: Vec<&Value> = results.iter().map(|r| &r.json).collect();
        say.out(io, &json!({ "journeys": all }).to_string());
    } else {
        say.out(io, "");
        say.out(io, &say.bold("All together:"));
        let word = |r: &Done| device_word(r.device.as_deref().unwrap_or("")).to_string();
        let width = results.iter().map(|r| word(r).len()).max().unwrap_or(0);
        for r in &results {
            let how = if r.code == 0 {
                say.green("made it")
            } else if r.code == 3 {
                say.yellow("waiting on you")
            } else if r.json["error"] == "not-run" {
                say.dim("not run")
            } else if r.code >= 2 {
                "couldn't finish watching".into()
            } else if r.json["state"] == "done" {
                "didn't get there".into()
            } else if r.json["state"] == "cancelled" {
                "was cancelled".into()
            } else if never_began(&r.json) {
                "didn't start".into()
            } else {
                "stopped partway".into()
            };
            let issues = report::to_fix(&r.json).map_or(String::new(), |n| format!(", {n}"));
            say.out(io, &format!("  {:width$}  {how}{issues}", word(r)));
        }
    }
    Ok(results
        .iter()
        .map(|r| r.code)
        .find(|c| *c >= 2)
        .or_else(|| results.iter().map(|r| r.code).find(|c| *c == 1))
        .unwrap_or(0))
}

/// Polls the journey until it ends: each new step as it lands, then the
/// result. With `limit` (`journeys status`), the time is the caller's to
/// give: once it is up, the answer is where the journey stands, and one
/// waiting for Chrome is still going.
fn watch(
    id: &str,
    chrome: bool,
    limit: Option<Duration>,
    door: &mut Door,
    ctx: &mut Ctx,
    say: &Say,
    io: &mut Io,
) -> Result<Done, Stop> {
    let started = Instant::now();
    let total = limit.unwrap_or(JOURNEY_TIMEOUT);
    let path = format!("{JOURNEYS}/{id}{}", if ctx.detail { "?detail=1" } else { "" });
    let mut last: Option<Status> = None;
    let mut shown = 0;
    let mut misses = 0;
    let mut waiting_since: Option<Instant> = None;
    // Since when the journey has waited, allowed, for a busy Chrome, and whether that was said.
    let mut busy_since: Option<Instant> = None;
    let mut busy_said = false;
    let mut first = true;
    // `journeys status` with no --wait: one look, tried once more if it goes unanswered.
    let one_look = limit == Some(Duration::ZERO);
    // Whether any step was printed, so the result is set apart from them.
    let mut printed = false;
    // The deadline the client was last built with.
    let mut bound: Option<Duration> = None;
    // The need last asked about here, so it is asked once, and the question open now.
    let mut asked: Option<String> = None;
    let mut asking: Option<(approve::Need, String)> = None;
    // When the last answer from here was sent: a sign-in still standing a while after is asked again.
    let mut answered_at: Option<Instant> = None;
    loop {
        if ctrl_c() {
            return Err(Stop::Stopped);
        }
        let again = one_look && last.is_none() && misses < 2;
        let Some(budget) = read_budget(total.saturating_sub(started.elapsed()), first, again) else {
            if limit.is_none() {
                return Err(Stop::Timeout);
            }
            // Time is up: where it stands, or that Impeccable didn't answer in time.
            return match &last {
                Some(status) => Ok(going(status, ctx, say, io)),
                None => Err(Stop::Unreachable),
            };
        };
        first = false;
        if bound.is_none_or(|b| budget < b) {
            door.within(budget);
            bound = Some(budget);
        }
        match door.get_by(&path, Instant::now() + budget) {
            Err(Stop::Unreachable) => {
                misses += 1;
                if misses >= MISSES {
                    return Err(Stop::Unreachable);
                }
            }
            Err(stop) => return Err(stop),
            Ok(v) => {
                misses = 0;
                let mut status =
                    Status::read(&v, id, &door.account.issuer).ok_or(Stop::Outdated)?;
                if let Some(page) = &status.page {
                    ctx.page = Some(page.clone());
                }
                status.steps.sort_by_key(|s| s.n);
                let need = approve::need_of(&status.raw);
                // The open question went (answered in Chrome, Chrome took the journey) or became another.
                if asking.as_ref().is_some_and(|(_, k)| need.as_ref().is_none_or(|(_, n)| n != k)) {
                    asking = None;
                    approve::forget();
                    say.out(io, "");
                    say.out(io, "Not needed anymore.");
                }
                let from = shown;
                // A journey `status` finds already ended leads with its result: its steps only with --steps.
                let after = limit.is_some() && last.is_none() && from == 0 && ENDED.contains(&status.state.as_str());
                for step in status.steps.iter().filter(|s| s.n > from) {
                    if !say.json && (say.steps || !after) {
                        let read = status.raw["steps"].as_array().and_then(|a| a.iter().find(|s| s["n"] == step.n));
                        report::step_read(say, io, step, read.unwrap_or(&Value::Null));
                        printed = true;
                    }
                    shown = step.n;
                }
                // Waiting on the person in Chrome is theirs to answer there, never Chrome failing to turn up.
                let in_chrome = matches!(need, Some((approve::Need::Elsewhere, _)));
                if let Some((need, key)) = need.filter(|_| !one_look) {
                    let name = status.persona.as_ref().map(|(n, _)| n.as_str());
                    let chrome_only = approve::chrome_only(&status.raw);
                    let sign_in = matches!(need, approve::Need::SignIn { .. });
                    if sign_in && asking.is_none() && asked.as_ref() == Some(&key) && answered_at.is_some_and(|t| t.elapsed() >= SIGN_IN_AGAIN) {
                        // Enter was pressed, and the sign-in still stands: asked again.
                        asked = None;
                    }
                    if say.ask && approve::asked_here(&need, chrome_only) {
                        // Someone is here while it is followed: asked once, the journey followed meanwhile.
                        if asked.as_ref() != Some(&key) {
                            asked = Some(key.clone());
                            answered_at = None;
                            approve::open(&need, name, say, io);
                            asking = Some((need, key));
                        }
                    } else if !say.ask && approve::holds(&need) {
                        // Nobody to ask: what it waits for and how to answer, exit 3.
                        return Ok(going(&status, ctx, say, io));
                    } else if asked.as_ref() != Some(&key) {
                        // Answered in Chrome only, or waiting there: said once, and followed on.
                        asked = Some(key.clone());
                        for line in approve::waiting_lines(&need, id, name, chrome_only, say, io) {
                            say.info(io, &line);
                        }
                        if let (approve::Need::Elsewhere, Some(page)) = (&need, &ctx.page) {
                            say.info(io, page);
                        }
                    }
                }
                if let Some(line) = asking.as_ref().and_then(|_| approve::typed()) {
                    if let Some((need, _)) = asking.take() {
                        approve::settle(&need, &line, total.saturating_sub(started.elapsed()), id, door, ctx, say, io)?;
                        answered_at = Some(Instant::now());
                    }
                    bound = None;
                    waiting_since = None;
                }
                if ENDED.contains(&status.state.as_str()) {
                    let done = result(&status, ctx, printed, say, io);
                    // Followed with --json: one line at the end on stderr, as at the start.
                    if say.json && limit.is_none() {
                        let outcome = status.outcome();
                        let (line, _) = report::headline(&status, &outcome, done.code, done.device.as_deref());
                        say.info(io, &line);
                    }
                    return Ok(done);
                }
                // A journey allowed to a Chrome that acts on it waits there
                // while Chrome walks another one: said once, in text, if it
                // goes on a while.
                let busy = status.state == "waiting_for_browser"
                    && chrome
                    && asking.is_none()
                    && approve::starts_by_itself(&status.raw);
                if !busy {
                    busy_since = None;
                } else if !busy_said
                    && !say.json
                    && limit.is_none()
                    && busy_since.get_or_insert_with(Instant::now).elapsed() >= busy_note(io)
                {
                    busy_said = true;
                    say.out(io, "Chrome is busy with another journey. This one begins when that one ends. This waits five minutes.");
                }
                // Only the person's Chrome can fail to turn up; any other wait
                // counts towards the overall timeout. A question
                // open here is the person's time, not Chrome's. An allowed
                // journey waiting for a busy Chrome is ended by the service's own
                // wait, with why.
                if status.state == "waiting_for_browser"
                    && chrome
                    && limit.is_none()
                    && asking.is_none()
                    && !busy
                    && !in_chrome
                {
                    let since = *waiting_since.get_or_insert_with(Instant::now);
                    if since.elapsed() >= browser_wait(io) {
                        // Why, from what the last read said of Chrome. A read that doesn't say gets the line true of
                        // a Chrome closed or one that never took it.
                        return Err(match approve::gave_up_line(&status.raw) {
                            Some(line) => Stop::Said("no-browser", line),
                            None => Stop::NotStarted,
                        });
                    }
                } else {
                    waiting_since = None;
                }
                last = Some(status);
            }
        }
        // The one look's second try waits the poll; else nothing waits past the time given.
        let pause = if again { POLL } else { POLL.min(total.saturating_sub(started.elapsed())) };
        let wake = Instant::now() + pause;
        while Instant::now() < wake && !ctrl_c() {
            std::thread::sleep(Duration::from_millis(50));
        }
    }
}

/// How long the next read may take with `left` of the watch to go. `journeys
/// status` without `--wait` is one look with the whole deadline, tried `again`
/// once if it goes unanswered. Otherwise the first read always runs; after
/// it, none starts once the time is up and none runs past it.
fn read_budget(left: Duration, first: bool, again: bool) -> Option<Duration> {
    let most = Duration::from_secs(10);
    if again {
        return Some(most);
    }
    if first {
        return Some(left.clamp(Duration::from_secs(2), most));
    }
    (!left.is_zero()).then(|| left.min(most))
}

/// A journey that has ended: exit 0 when it reached its goal, else 1.
fn result(status: &Status, ctx: &Ctx, printed: bool, say: &Say, io: &mut Io) -> Done {
    let outcome = status.outcome();
    let finished = outcome["finished"] == true;
    let code = if status.state == "done" && finished { 0 } else { 1 };
    // The code a failed journey passes on: the service's when it is shaped
    // like a code, else `unknown`.
    let failure = (status.state == "failed").then(|| {
        status
            .error
            .as_deref()
            .filter(|e| {
                (1..=64).contains(&e.len())
                    && e.as_bytes()[0].is_ascii_alphanumeric()
                    && e.bytes().all(|b| {
                        b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_' || b == b'-'
                    })
            })
            .unwrap_or("unknown")
            .to_string()
    });
    let device = status.device.clone().or_else(|| ctx.device.clone());
    let mut json = report::json(status, &outcome, ctx.page.as_deref());
    json["id"] = status.id.clone().into();
    json["state"] = status.state.clone().into();
    if let Some(device) = &device {
        json["device"] = device.clone().into();
    }
    if let Some(failure) = &failure {
        json["error"] = failure.clone().into();
    }
    if !say.json {
        let end = report::Ending {
            code,
            failure: failure.as_deref(),
            device: device.as_deref(),
            gap: printed || say.steps,
        };
        report::print(status, &outcome, end, ctx, say, io);
    }
    let replay = outcome.get("replayUrl").and_then(Value::as_str).map(str::to_string);
    Done { code, json, device, replay }
}

/// Whether a failed journey never began: Chrome never took it (the service
/// sends `startedAt: null`), or its first page didn't load. Without
/// `startedAt` (an older service) only the page that didn't load says so.
fn never_began(v: &Value) -> bool {
    v["state"] == "failed" && (v["error"] == "unreachable" || v.get("startedAt").is_some_and(Value::is_null))
}

/// "Mira's journey", or "The journey" when the service named no one.
fn journey_of(who: Option<&str>) -> String {
    who.map_or("The journey".into(), |name| format!("{name}'s journey"))
}

/// How a journey ended, in the web's words: "Got through", or after a name
/// "Mira got through" ("Mira got through with friction" for With friction).
fn ended(who: Option<&str>, words: &str, rest: &str) -> String {
    match who {
        None => format!("{words}{rest}"),
        Some(name) if words == "With friction" => format!("{name} got through with friction{rest}"),
        Some(name) => format!("{name} {}{rest}", words.to_lowercase()),
    }
}

/// A journey that has not ended, as `journeys status` answers it: exit 3,
/// its steps and issues so far, and where to watch it.
fn going(status: &Status, ctx: &Ctx, say: &Say, io: &mut Io) -> Done {
    let device = status.device.clone().or_else(|| ctx.device.clone());
    let mut json = json!({
        "id": status.id, "state": status.state, "steps": status.steps.len(), "issues": status.issues(),
        "transcript": status.raw.get("steps").cloned().unwrap_or_else(|| json!([])),
    });
    if let Some(device) = &device {
        json["device"] = device.clone().into();
    }
    if let Some(page) = &ctx.page {
        json["page"] = page.clone().into();
    }
    for key in ["needs", "chrome", "chromeUntil"] {
        if let Some(v) = status.raw.get(key) {
            json[key] = v.clone();
        }
    }
    let chrome_only = approve::chrome_only(&status.raw);
    let name = status.persona.as_ref().map(|(n, _)| n.as_str());
    let need = approve::need_of(&status.raw).map(|(need, _)| approve::waiting_lines(&need, &status.id, name, chrome_only, say, io));
    let done = Done {
        code: 3,
        json,
        device,
        ..Done::default()
    };
    if say.json {
        // The one line that says how to answer, beside the object.
        if let Some(lines) = &need {
            say.info(io, &lines.join(" "));
        }
        return done;
    }
    say.out(io, "");
    let headline = match status.state.as_str() {
        "walking" => format!(
            "Still going{}: {} so far.",
            on_device(done.device.as_deref()),
            plural(status.steps.len() as u64, "step")
        ),
        "waiting_for_browser" => {
            "Not started yet: waiting for Chrome with the Impeccable extension.".into()
        }
        _ => "Not started yet.".into(),
    };
    say.out(io, &say.bold(&headline));
    // Said once: the waiting lines already send an extension that takes it only in Chrome there.
    if let Some(line) = approve::chrome_line(&status.raw).filter(|_| status.state != "walking" && !(chrome_only && need.is_some())) {
        say.out(io, &line);
    }
    if let Some(line) = approve::begin_line(&status.raw, approve::now()) {
        say.out(io, &line);
    }
    for line in need.iter().flatten() {
        say.out(io, line);
    }
    let status_cmd = crate::next_step::command(&io.env, &format!("journeys status {} --wait 60", status.id));
    let again = format!("Check again with `{status_cmd}`");
    match &ctx.page {
        Some(page) => say.link(io, &format!("{again}, or watch it here:"), page),
        None => say.out(io, &format!("{again}.")),
    }
    done
}

/// `journeys stop <id>`: the cancel Ctrl-C sends. A journey that had
/// already ended answers with the state it ended in.
fn stop(id: &str, door: &mut Door, say: &Say, io: &mut Io) -> Result<i32, Stop> {
    let answer = door.post(&format!("{JOURNEYS}/{id}/cancel"), json!({}))?;
    let state = answer["state"]
        .as_str()
        .filter(|s| STATES.contains(s))
        .ok_or(Stop::Outdated)?;
    if say.json {
        say.out(io, &json!({ "id": id, "state": state }).to_string());
    }
    say.info(
        io,
        &if state == "cancelled" {
            "The journey is called off.".to_string()
        } else {
            let status_cmd = crate::next_step::command(&io.env, &format!("journeys status {id}"));
            format!("That journey had already ended. See how it went with `{status_cmd}`.")
        },
    );
    Ok(0)
}

/// `journeys still`: one step's picture, or the one `after` its action, read
/// with this login and saved where an agent can open it. A still's link on the
/// journey's page needs a web sign-in, which an agent in a terminal does not have.
fn still(id: &str, step: u32, after: bool, door: &mut Door, say: &Say, io: &mut Io) -> Result<i32, Stop> {
    if after {
        // Asked of the journey first: a service that doesn't know `after` would send the step's own picture in its place.
        let journey = door.get(&format!("{JOURNEYS}/{id}?detail=1"))?;
        let steps = journey["steps"].as_array().map(Vec::as_slice).unwrap_or_default();
        if !steps.iter().any(|s| s["n"] == step && s["afterStill"].is_string()) {
            return Err(no_after(&journey, step));
        }
    }
    let (query, suffix) = if after { ("?after=1", "-after") } else { ("", "") };
    let url = format!("{}{JOURNEYS}/{id}/stills/{step}{query}", door.account.issuer);
    let (bytes, kind) = door
        .session
        .call(|client, token| client.get_bytes(&url, token, Some("content-type"), MAX_STILL))
        .map_err(|e| no_still(e, id, step, door))?;
    let ext = match kind.as_deref().and_then(|t| t.split(';').next()).map(str::trim) {
        Some("image/png") => "png",
        Some("image/webp") => "webp",
        Some("image/jpeg") => "jpg",
        _ => return Err(Stop::Outdated),
    };
    let file = std::env::temp_dir().join(format!("impeccable-journey-{id}-step-{step}{suffix}.{ext}"));
    std::fs::write(&file, &bytes)
        .map_err(|e| Stop::Said("not-saved", format!("Couldn't save the picture to {}: {e}.", file.display())))?;
    let shown = file.display().to_string();
    if say.json {
        let mut saved = json!({ "id": id, "step": step, "file": shown });
        if after {
            saved["after"] = json!(true);
        }
        say.out(io, &saved.to_string());
    }
    let which = if after { format!("The picture after step {step}") } else { format!("Step {step}'s picture") };
    say.info(io, &format!("{which} is saved to {shown}"));
    Ok(0)
}

/// Why a step has no picture after it: the service's own reason (`aftersNote`)
/// for a journey that keeps them back, else that this step has none.
fn no_after(journey: &Value, step: u32) -> Stop {
    let why = journey["aftersNote"].as_str().map(|w| one_line(w, MAX_ANSWER)).filter(|w| !w.is_empty());
    Stop::Said("no-still", why.unwrap_or_else(|| format!("Impeccable has no picture after step {step} of that journey.")))
}

/// Why `journeys still` got no picture. A service from before stills reached
/// the terminal has no route for them, a 404 with no code. One with the route
/// answers `no-outing` both for a journey that isn't theirs and for a step with
/// no picture; the journey's own status tells those apart.
fn no_still(e: SessionError, id: &str, step: u32, door: &mut Door) -> Stop {
    let no_route = matches!(e, SessionError::Api(ApiError::Status { status: 404, code: None, .. }));
    let stop = stop_of(e, &door.env);
    if !no_route && stop.code() != "no-outing" {
        return stop;
    }
    let journey = match door.get(&format!("{JOURNEYS}/{id}")) {
        Ok(journey) => journey,
        Err(stop) => return stop,
    };
    if no_route {
        return Stop::Said("not-built", "Impeccable doesn't send a journey's pictures to the terminal yet. See them on the journey's page.".into());
    }
    let steps = journey["steps"].as_array().map_or(0, Vec::len);
    let line = format!("Impeccable has no picture for step {step} of that journey.");
    Stop::Said("no-still", match steps {
        0 => format!("{line} It has no steps yet."),
        1 if step > 1 => format!("{line} Only step 1 has one."),
        _ if step as usize > steps => format!("{line} Steps 1 to {steps} have one."),
        _ => line,
    })
}

/// `journeys personas`: who can take a journey in the app, by name and role.
fn personas(door: &mut Door, ctx: &Ctx, say: &Say, io: &mut Io) -> Result<i32, Stop> {
    // The person's own when there is no repository: asked with no query at all.
    let path = if ctx.repo.is_empty() {
        PERSONAS.to_string()
    } else {
        let query: String = url::form_urlencoded::Serializer::new(String::new())
            .append_pair("repo", &ctx.repo)
            .append_pair("app", &ctx.app)
            .finish();
        format!("{PERSONAS}?{query}")
    };
    let answer = door.get(&path).map_err(|stop| read_refused(stop, "cli-personas", ctx))?;
    let list = answer["personas"]
        .as_array()
        .filter(|list| list.iter().all(|p| p["slug"].is_string() && p["name"].is_string() && (p["role"].is_null() || p["role"].is_string())))
        .ok_or(Stop::Outdated)?;
    if say.json {
        say.out(io, &answer.to_string());
        return Ok(0);
    }
    if list.is_empty() && ctx.repo.is_empty() {
        say.out(io, "You have no personas yet. Make one in Impeccable first.");
        return Ok(0);
    }
    if list.is_empty() {
        let app = if ctx.app == "main" { String::new() } else { format!(" ({})", ctx.app) };
        say.out(io, &format!("{}{app} has no personas yet. Add them in Impeccable first.", ctx.repo));
        return Ok(0);
    }
    let text = |p: &Value, k: &str| plain(p[k].as_str().unwrap_or(""));
    let width = list.iter().map(|p| text(p, "slug").len()).max().unwrap_or(0);
    for p in list {
        let slug = say.bold(&format!("{:width$}", text(p, "slug")));
        let role = p["role"].as_str().map_or(String::new(), |r| format!(", {}", plain(r)));
        say.out(io, &format!("  {slug}  {}{role}", text(p, "name")));
    }
    say.out(io, &say.dim("Pick one with --as <slug>."));
    Ok(0)
}

/// The disabilities `personas create --disability` takes, as the service names them.
const DISABILITIES: [&str; 7] = ["low-vision", "blind", "colour-blind", "motor", "hearing", "cognitive", "dyslexia"];

/// `journeys personas create "<who they are>"` and `journeys personas remove
/// <slug>`: one of the person's own personas, made or deleted. They are the
/// person's, not an app's, so no repository is read.
fn own_persona(a: &Args, say: &Say, io: &mut Io) -> Result<i32, Stop> {
    let usage = |line: String| Stop::Usage(format!("{line}\n\n{USAGE}"));
    let other = a.url.is_some() || a.pr.is_some() || a.persona.is_some() || a.save.is_some() || a.wait.is_some()
        || a.repo.is_some() || a.app.is_some() || a.plan.is_some() || a.limit.is_some() || a.before.is_some()
        || a.new || a.no_wait_preview || a.cloud || a.detach || a.steps;
    let cmd = |sub: &str| crate::next_step::command(&io.env, sub);
    match (a.words[1].as_str(), &a.words[2..]) {
        ("create", words) if !words.is_empty() && !other => {
            let description = words.join(" ").trim().to_string();
            if !(8..=1500).contains(&description.chars().count()) || description.chars().any(char::is_control) {
                return Err(usage("Describe them in 8 to 1500 characters of plain text, such as \"Gloria, a retired teacher who shops on a tablet\".".into()));
            }
            let device = match parse_devices(&a.devices) {
                Some(d) if d.len() <= 1 => d.into_iter().next(),
                _ => return Err(usage("--device takes one of phone, tablet or desktop.".into())),
            };
            if a.disability.as_deref().is_some_and(|d| !DISABILITIES.contains(&d)) {
                return Err(usage(format!("--disability takes one of {}.", DISABILITIES.join(", "))));
            }
            let mut body = json!({ "description": description, "requestId": crate::oauth::random_b64(16) });
            if let Some(device) = device {
                body["device"] = device.into();
            }
            if let Some(disability) = &a.disability {
                body["disability"] = disability.clone().into();
            }
            let mut door = Door::open(io)?;
            // Impeccable writes the card with a model, which can take most of half a minute.
            door.within(Duration::from_secs(60));
            let answer = own_write(&mut door, PERSONAS, body, true)?;
            let (Some(slug), Some(name)) = (answer["slug"].as_str(), answer["persona"]["name"].as_str()) else {
                return Err(Stop::Outdated);
            };
            if say.json {
                say.out(io, &answer.to_string());
                return Ok(0);
            }
            if let Some(taken) = answer["taken"].as_str() {
                let (taken, name) = (plain(taken), plain(name));
                let remove = cmd("journeys personas remove <slug>");
                say.out(io, &format!("You already have a persona called {taken}, so this one is called {name}. To use the name {taken}, remove the other one with `{remove}` first."));
            }
            let role = answer["persona"]["role"].as_str().filter(|r| !r.is_empty()).map_or(String::new(), |r| format!(", {}", plain(r)));
            say.out(io, &format!("Made {}{role}.", plain(name)));
            say.out(io, &say.dim(&format!("Send them on a journey with --as {}.", plain(slug))));
            Ok(0)
        }
        ("remove", [slug]) if !other && a.devices.is_empty() && a.disability.is_none() => {
            if !is_slug(slug) {
                return Err(usage(format!("Name the persona by its slug, as `{}` lists it.", cmd("journeys personas"))));
            }
            let mut door = Door::open(io)?;
            let answer = own_write(&mut door, &format!("{PERSONAS}/{slug}/remove"), json!({}), false)?;
            if say.json {
                say.out(io, &answer.to_string());
            } else {
                say.out(io, &format!("Removed {slug}."));
            }
            Ok(0)
        }
        ("create", _) => Err(usage(format!("Say who they are in quotes, such as `{}`. It takes only --device, --disability and --json.", cmd("journeys personas create \"Gloria, a retired teacher who shops on a tablet\"")))),
        ("remove", _) => Err(usage(format!("Name one persona of your own by its slug, such as `{}`. It takes only --json.", cmd("journeys personas remove gloria")))),
        _ => Err(Stop::Usage(USAGE.into())),
    }
}

/// A `personas create` or `remove` sent to the service. One from before these
/// doors has no route for them, which is not journeys being off.
fn own_write(door: &mut Door, path: &str, body: Value, create: bool) -> Result<Value, Stop> {
    let url = format!("{}{path}", door.account.issuer);
    match door.session.call(|client, token| client.post_json(&url, token, body.clone())) {
        Ok(answer) => Ok(answer),
        Err(SessionError::Api(ApiError::Status { status: 404, code: None, .. })) => {
            let what = if create { "make" } else { "remove" };
            Err(Stop::Said("not-built", format!("Impeccable can't {what} personas from the terminal yet. Your agent can, with Impeccable's MCP.")))
        }
        Err(e) => Err(own_refused(stop_of(e, &door.env), create, &door.env)),
    }
}

/// A refusal of `personas create` or `remove`, in its own words: the service's
/// code for the persona, never a journey's line for it.
fn own_refused(stop: Stop, create: bool, env: &HashMap<String, String>) -> Stop {
    let (Stop::Refusal(_) | Stop::Said("not-pro", _)) = &stop else { return stop };
    let cmd = |sub: &str| crate::next_step::command(env, sub);
    let (code, line): (&'static str, String) = match stop.code() {
        "invalid" if create => ("invalid", "Describe them in 8 to 1500 characters of plain text.".into()),
        "invalid" => ("invalid", "Only your own personas can be removed, not Impeccable's.".into()),
        "not-found" => ("not-found", format!("None of your own personas has that slug. See them with `{}`.", cmd("journeys personas"))),
        "limit" => ("limit", format!("You have as many personas of your own as there can be. Remove one with `{}` first.", cmd("journeys personas remove <slug>"))),
        "quota" => ("quota", "That's a lot of personas for now. Try again later.".into()),
        "not-pro" => {
            let home = Account::from_env(env).ok().and_then(|a| a.home_url()).unwrap_or("https://app.impeccable.style/app");
            ("not-pro", format!("Personas of your own come with Impeccable Pro. Start your 14-day trial at {home}/-/account?tab=plan"))
        }
        "no-access" => ("no-access", "Personas of your own aren't on for this account.".into()),
        "not-enabled" => ("not-enabled", "Impeccable isn't making personas of your own yet.".into()),
        _ => return stop,
    };
    Stop::Said(code, line)
}

/// `journeys saved`: the app's saved journeys.
fn saved(door: &mut Door, ctx: &Ctx, say: &Say, io: &mut Io) -> Result<i32, Stop> {
    let query: String = url::form_urlencoded::Serializer::new(String::new())
        .append_pair("repo", &ctx.repo)
        .append_pair("app", &ctx.app)
        .finish();
    let answer = door.get(&format!("{WORKFLOWS}?{query}")).map_err(|stop| read_refused(stop, "cli-saved", ctx))?;
    let list = answer["errands"]
        .as_array()
        .filter(|list| {
            list.iter().all(|e| {
                e["slug"].is_string()
                    && e["name"].is_string()
                    && (e["persona"].is_null() || e["persona"].is_string())
            })
        })
        .ok_or(Stop::Outdated)?;
    if say.json {
        say.out(io, &answer.to_string());
        return Ok(0);
    }
    if list.is_empty() {
        let app = if ctx.app == "main" {
            String::new()
        } else {
            format!(" ({})", ctx.app)
        };
        let save_cmd = crate::next_step::command(&io.env, "journeys \"what to try\" --url <address> --save <name>");
        say.out(io, &format!("No saved journeys for {}{app} yet. Save one with `{save_cmd}`.", ctx.repo));
        return Ok(0);
    }
    let text = |e: &Value, k: &str| plain(e[k].as_str().unwrap_or(""));
    let width = list.iter().map(|e| text(e, "slug").len()).max().unwrap_or(0);
    for e in list {
        let usually = match e["persona"].as_str() {
            Some(persona) => say.dim(&format!("  · usually {}", plain(persona))),
            None => String::new(),
        };
        let slug = say.bold(&format!("{:width$}", text(e, "slug")));
        say.out(io, &format!("  {slug}  {}{usually}", text(e, "name")));
    }
    Ok(0)
}

/// A list refused `no-access` says what the person can't see, never that a
/// journey can't start: nothing was being started. The code stays `no-access`.
/// One whose `why` has a line of its own ([`because_line`]) keeps that line.
fn read_refused(stop: Stop, key: &str, c: &Ctx) -> Stop {
    if !matches!(&stop, Stop::Refusal(code) if code == "no-access") {
        return stop;
    }
    lines::line("refused", "no-access", key, &[("repo", &c.repo)]).map_or(stop, |line| Stop::Said("no-access", line))
}

pub fn run(args: &[String], io: &mut Io) -> i32 {
    let Some(a) = parse_args(args) else {
        if args.iter().any(|x| x == "--json") {
            io.out("{\"error\":\"bad-usage\"}\n");
            io.err(&format!("{}\n", usage(&io.env)));
        } else {
            io.out(&format!("{}\n", usage(&io.env)));
        }
        return 2;
    };
    if a.help {
        io.out(&format!("{}\n", usage(&io.env)));
        return 0;
    }
    // A workflow may be called `status` too: with somewhere to start, it is
    // that workflow.
    let sub = match a.words.first().map(String::as_str) {
        Some(s @ ("status" | "stop" | "saved" | "personas" | "list" | "answer" | "still" | "share"))
            if a.url.is_none() && (a.pr.is_none() || s == "list") =>
        {
            Some(s)
        }
        _ => None,
    };
    let say = Say {
        json: a.json,
        color: !a.json && color(io),
        steps: a.steps && !a.json,
        ask: !a.json && someone_here(io),
    };
    let mut ctx = Ctx {
        repo: a.repo.clone().unwrap_or_default(),
        app: a.app.clone().unwrap_or_else(|| "main".into()),
        url: a.url.clone(),
        persona: a.persona.clone(),
        save: a.save.clone(),
        cli: Some(crate::next_step::cli_prefix(&io.env)),
        cloud: a.cloud,
        ..Ctx::default()
    };
    match go(&a, sub, &mut ctx, &say, io) {
        Ok(code) => code,
        Err(stop) => {
            if a.json {
                let mut json = json!({ "error": stop.code() });
                if let Stop::Because(_, why) = &stop {
                    json["why"] = why.clone().into();
                }
                if let Some(device) = &ctx.device {
                    json["device"] = device.clone().into();
                }
                if let Some(id) = &ctx.id {
                    json["id"] = id.clone().into();
                }
                say.out(io, &json.to_string());
            }
            say.info(io, &stop.line(&ctx));
            stop.exit()
        }
    }
}

fn go(a: &Args, sub: Option<&str>, ctx: &mut Ctx, say: &Say, io: &mut Io) -> Result<i32, Stop> {
    let help = usage(&io.env);
    let usage = |line: String| Stop::Usage(format!("{line}\n\n{help}"));
    let target = a.words.join(" ").trim().to_string();
    let starts = a.detach
        || a.save.is_some()
        || !a.devices.is_empty()
        || a.persona.is_some()
        || a.new
        || a.plan.is_some()
        || a.no_wait_preview
        || a.cloud
        || a.disability.is_some();
    if (a.limit.is_some() || a.before.is_some() || a.after.is_some() || a.state.is_some()) && sub != Some("list") {
        return Err(usage("--limit, --before, --after and --state go with `journeys list`.".into()));
    }
    if a.revoke && sub != Some("share") {
        return Err(usage("--revoke goes with `journeys share <id>`.".into()));
    }
    let mut devices = Vec::new();
    match sub {
        Some("share") => {
            let id = a.words.get(1).filter(|_| a.words.len() == 2).and_then(|w| if id_shape(w) { Some(w.clone()) } else { id_in_link(w) });
            let Some(id) = id else {
                let example_cmd = crate::next_step::command(&io.env, "journeys share <id>");
                return Err(usage(format!("Name the journey by the id it printed, such as `{example_cmd}`.")));
            };
            if starts || a.wait.is_some() {
                return Err(usage("journeys share takes only the journey's id, --revoke and --json.".into()));
            }
            let mut door = Door::open(io)?;
            ctx.id = Some(id.clone());
            return share::command(&id, a.revoke, &mut door, say, io);
        }
        Some("answer") => {
            let word = a.words.get(1);
            let id = word.and_then(|w| if id_shape(w) { Some(w.clone()) } else { id_in_link(w) });
            let body = match (a.words.get(2).map(String::as_str), a.words.len()) {
                (Some(v @ ("yes" | "no" | "continue")), 3) => Some(json!({ "answer": v })),
                _ => None,
            };
            let (Some(id), Some(body)) = (id, body) else {
                let example_cmd = crate::next_step::command(&io.env, "journeys answer <id> yes");
                return Err(usage(format!("Name the journey by the id it printed, and the answer: yes, no or continue, such as `{example_cmd}`.")));
            };
            if starts || a.wait.is_some() {
                return Err(usage("journeys answer takes only the journey's id, the answer and --json.".into()));
            }
            let mut door = Door::open(io)?;
            ctx.id = Some(id.clone());
            return approve::command(&id, body, &mut door, say, io);
        }
        Some("still") => {
            let id = a.words.get(1).and_then(|w| if id_shape(w) { Some(w.clone()) } else { id_in_link(w) });
            let step = a.words.get(2).filter(|n| n.len() <= 5).and_then(|n| n.parse::<u32>().ok()).filter(|n| *n >= 1);
            let after = a.words.get(3).is_some_and(|w| w == "after");
            let (Some(id), Some(step), true) = (id, step, a.words.len() == if after { 4 } else { 3 }) else {
                let example_cmd = crate::next_step::command(&io.env, "journeys still <id> 2");
                return Err(usage(format!("Name the journey by the id it printed, and the step by its number, such as `{example_cmd}`. Add `after` for the page after it.")));
            };
            if starts || a.wait.is_some() {
                return Err(usage("journeys still takes only the journey's id, the step's number, after and --json.".into()));
            }
            let mut door = Door::open(io)?;
            ctx.id = Some(id.clone());
            return still(&id, step, after, &mut door, say, io);
        }
        Some(sub @ ("status" | "stop")) => {
            let word = a.words.get(1).filter(|_| a.words.len() == 2);
            // The id, or a link to the journey's page, which carries it; `status` asks Impeccable about any other link.
            let id = word.and_then(|w| if id_shape(w) { Some(w.clone()) } else { id_in_link(w) });
            let link = word.filter(|w| {
                id.is_none()
                    && sub == "status"
                    && w.len() <= MAX_URL
                    && url::Url::parse(w).is_ok_and(|u| matches!(u.scheme(), "http" | "https"))
            });
            if id.is_none() && link.is_none() {
                let example_cmd = crate::next_step::command(&io.env, &format!("journeys {sub} <id>"));
                return Err(usage(format!("Name the journey by the id it printed, such as `{example_cmd}`.")));
            }
            if starts {
                let wait = if sub == "status" { ", --wait, --steps" } else { "" };
                return Err(usage(format!("journeys {sub} takes only the journey's id{wait} and --json.")));
            }
            let wait = match (&a.wait, sub) {
                (None, _) => 0,
                (Some(_), "stop") => return Err(usage("journeys stop takes no --wait.".into())),
                (Some(w), _) => w
                    .parse::<u32>()
                    .ok()
                    .filter(|_| w.len() <= 5)
                    .ok_or_else(|| usage("--wait needs a number of seconds, such as --wait 60.".into()))?,
            };
            let mut door = Door::open(io)?;
            let id = match (id, link) {
                (Some(id), _) => id,
                (None, link) => match find::lookup(&mut door, link.map_or("", String::as_str))? {
                    find::Found::Shared(read) => return Ok(report::shared(&read, &door.account.issuer, say, io)),
                    find::Found::Id(id) => id,
                },
            };
            ctx.id = Some(id.clone());
            if sub == "stop" {
                return stop(&id, &mut door, say, io);
            }
            watch_ctrl_c();
            // Read whole: everything the replay shows, which a service without it answers as without.
            ctx.detail = a.steps || a.json;
            let done = watch(&id, true, Some(Duration::from_secs(wait.into())), &mut door, ctx, say, io)?;
            if a.json {
                say.out(io, &done.json.to_string());
            }
            return Ok(done.code);
        }
        Some("list") => {
            if a.words.len() != 1 || starts || a.wait.is_some() {
                return Err(usage("journeys list takes only --repo, --app, --pr, --state, --after, --before, --limit and --json.".into()));
            }
            let pr = match &a.pr {
                None => None,
                Some(n) => Some(n.parse::<u64>().ok().filter(|n| *n > 0).ok_or_else(|| usage("--pr needs a pull request number.".into()))?),
            };
            if a.repo.as_deref().is_some_and(|r| !repo_shape(r)) {
                return Err(Stop::Usage("--repo needs a repository as owner/name, such as acme/storefront.".into()));
            }
            let limit = match &a.limit {
                None => None,
                Some(n) => Some(
                    n.parse::<u32>()
                        .ok()
                        .filter(|n| (1..=50).contains(n))
                        .ok_or_else(|| usage("--limit needs a number from 1 to 50.".into()))?,
                ),
            };
            for (flag, t) in [("--before", &a.before), ("--after", &a.after)] {
                if t.as_deref().is_some_and(|t| !time_shape(t)) {
                    return Err(usage(format!("{flag} needs a time, such as 2026-12-14 or 2026-12-14T09:30:00Z.")));
                }
            }
            if a.state.as_deref().is_some_and(|s| !LISTED_STATES.contains(&s)) {
                return Err(usage(format!("--state needs one of {}.", LISTED_STATES.join(", "))));
            }
            if a.app.as_deref().is_some_and(|k| !app_shape(k)) {
                return Err(usage("--app needs the app's key, such as main.".into()));
            }
            // A pull request's journeys, and an app's, are its repository's: this checkout's when --repo is left out.
            let repo = match (&a.repo, pr.is_some() || a.app.is_some()) {
                (Some(repo), _) => Some(repo.clone()),
                (None, true) => Some(checkout_repo(io).ok_or(Stop::NoRepo)?),
                (None, false) => None,
            };
            let mut door = Door::open(io)?;
            let page = find::Page {
                repo: repo.as_deref(),
                app: a.app.as_deref(),
                pr,
                state: a.state.as_deref(),
                after: a.after.as_deref(),
                limit,
                before: a.before.as_deref(),
            };
            return find::list(&mut door, page, say, io);
        }
        Some("personas") if a.words.len() > 1 => return own_persona(a, say, io),
        Some(_) => {
            if a.words.len() != 1 || starts || a.wait.is_some() {
                return Err(Stop::Usage(help.clone()));
            }
        }
        None => {
            let pr = a.pr.as_deref().map(|pr| pr.parse::<u64>().ok().filter(|n| *n > 0));
            let http = |u: &str| {
                let u = u.to_ascii_lowercase();
                u.starts_with("http://") || u.starts_with("https://")
            };
            let line = if target.is_empty() {
                Some("Name a saved journey, or say what to try in quotes.".to_string())
            } else if matches!(target.as_str(), "create" | "remove") {
                // Never a journey called "create": the person meant a persona.
                let cmd = crate::next_step::command(&io.env, &format!("journeys personas {target}"));
                Some(format!("To {target} a persona, run `{cmd}`."))
            } else if a.disability.is_some() {
                Some("--disability goes with `journeys personas create`.".into())
            } else if a.url.is_some() == a.pr.is_some() {
                Some("Give exactly one of --url <address> or --pr <number>.".into())
            } else if pr == Some(None) {
                Some("--pr needs a pull request number.".into())
            } else if a.url.as_deref().is_some_and(|u| !http(u)) {
                Some("--url needs a full address, such as http://localhost:5173/todos.".into())
            } else if slug_shape(&target) && !is_slug(&target) {
                Some(format!("A saved journey's name is at most {MAX_SLUG} characters."))
            } else if target.chars().count() > MAX_GOAL {
                Some(format!("Say what to try in at most {MAX_GOAL} characters."))
            } else if a.url.as_deref().is_some_and(|u| u.len() > MAX_URL) {
                Some(format!("--url is at most {MAX_URL} characters."))
            } else if a.save.is_some() && is_slug(&target) {
                Some("--save goes with a goal in plain words, not a saved journey.".into())
            } else if a.save.as_deref().is_some_and(|s| !is_slug(s)) {
                Some(format!("--save needs a name of at most {MAX_SLUG} characters, in lowercase words joined by -, such as add-a-todo."))
            } else if a.persona.as_deref().is_some_and(|p| !is_slug(p.strip_prefix("default:").unwrap_or(p))) {
                Some("--as needs a persona's slug, such as dana.".into())
            } else if a.wait.is_some() {
                Some("--wait goes with `journeys status <id>`.".into())
            } else {
                None
            };
            if let Some(line) = line {
                return Err(usage(line));
            }
            ctx.pr = pr.flatten();
            ctx.workflow = is_slug(&target).then(|| target.clone());
            devices = parse_devices(&a.devices).ok_or(Stop::Refusal("bad-device".into()))?;
            // Several journeys run one after another in one Chrome, so only one can be left going.
            if a.detach && devices.len() > 1 {
                return Err(usage("--detach takes one device at a time.".into()));
            }
            // A plan starts one journey: each device drafts its own.
            if a.plan.is_some() && devices.len() > 1 {
                return Err(usage("--plan takes one device at a time.".into()));
            }
            if a.plan.as_deref().is_some_and(|p| !plan_shape(p)) {
                return Err(usage("--plan takes the id a plan was printed with, as it was printed.".into()));
            }
        }
    }
    if a.repo.as_deref().is_some_and(|r| !repo_shape(r)) {
        return Err(Stop::Usage(
            "--repo needs a repository as owner/name, such as acme/storefront.".into(),
        ));
    }
    if a.app.as_deref().is_some_and(|k| !app_shape(k)) {
        return Err(Stop::Usage("--app needs an app's key, such as storefront.".into()));
    }
    // Outside a checkout, with no --repo: the person's own space, as MCP has it. It holds personas and journeys on
    // an address in Chrome, never an app's saved journeys or a pull request.
    ctx.repo = match &a.repo {
        Some(repo) => repo.clone(),
        None => checkout_repo(io).unwrap_or_default(),
    };
    if ctx.repo.is_empty() && (a.app.is_some() || sub == Some("saved") || a.save.is_some() || ctx.workflow.is_some() || ctx.pr.is_some() || a.cloud) {
        return Err(Stop::NoRepo);
    }
    let mut door = Door::open(io)?;
    let mut picked = false;
    loop {
        let done = match sub {
            Some("personas") => personas(&mut door, ctx, say, io),
            Some(_) => saved(&mut door, ctx, say, io),
            None => {
                watch_ctrl_c();
                journeys(&target, &devices, a, &mut door, ctx, say, io)
            }
        };
        match done {
            // No --app, and the repository has one app: that one is meant, as MCP picks it.
            Err(Stop::NoApp(keys)) if a.app.is_none() && !picked && keys.len() == 1 => {
                ctx.app = keys[0].clone();
                picked = true;
            }
            // A service that can't reach the person's own space reads a call without a repository as malformed.
            Err(stop) if ctx.repo.is_empty() && stop.code() == "bad-request" => return Err(Stop::NoRepo),
            // The own space is Pro's: a Team plan covers its repositories instead.
            Err(stop) if ctx.repo.is_empty() && stop.code() == "not-pro" => return Err(Stop::Said("not-pro", OWN_SPACE_NOT_PRO.into())),
            done => return done,
        }
    }
}

/// `not-pro` outside a repository: the person's own space comes with Pro, and a Team plan covers its repositories.
const OWN_SPACE_NOT_PRO: &str = "Journeys outside a repository run in your own space, which comes with Impeccable Pro. If you have a Team plan, name one of its repositories with --repo owner/name.";

/// A refusal `go` answers for the whole run rather than for one device:
/// an app to pick or name, or an own space the service can't start in.
fn whole(stop: &Stop, ctx: &Ctx) -> bool {
    matches!(stop, Stop::NoApp(_)) || (ctx.repo.is_empty() && matches!(stop.code(), "bad-request" | "not-pro"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_page_is_opened_only_on_the_services_own_site() {
        // Catches: a start answer naming another site's page, which the CLI would open in the person's browser and print as the journey's.
        let api = "https://api.impeccable.style";
        for page in [
            "https://impeccable.style/app/acme/journeys/j1",
            "https://api.impeccable.style/j/1",
        ] {
            assert!(own_page(api, page).is_some(), "{page}");
        }
        for page in [
            "http://impeccable.style/j/1",
            "https://evil.example/j/1",
            "https://impeccable.style.evil.example/j/1",
            "https://user:pw@impeccable.style/j/1",
            "javascript:alert(1)",
        ] {
            assert!(own_page(api, page).is_none(), "{page}");
        }
        let local = "http://127.0.0.1:8787";
        assert!(own_page(local, "http://localhost:5173/j/1").is_some());
        assert!(own_page(local, "http://evil.example/j/1").is_none());
    }

    #[test]
    fn devices_are_named_once_each_and_a_phone_is_mobile() {
        // Catches: `--device phone,phone,tablet` running the phone twice, or an unknown size starting a journey at the default.
        let given = |v: &[&str]| parse_devices(&v.iter().map(|s| s.to_string()).collect::<Vec<_>>());
        assert_eq!(
            given(&["phone, Tablet", "mobile"]),
            Some(vec!["mobile".to_string(), "tablet".to_string()])
        );
        assert_eq!(given(&["watch"]), None);
        assert_eq!(given(&[]), Some(vec![]));
        // Catches: the CLI and the extension offering different devices, or `phone` no longer taken once the list moved.
        let shared: Vec<String> = OPTIONS["devices"].as_array().unwrap().iter().map(|d| d.as_str().unwrap().to_string()).collect();
        assert_eq!(given(&["desktop,tablet,mobile"]), Some(shared));
        assert_eq!(given(&["phone"]), Some(vec!["mobile".to_string()]));
        assert_eq!(given(&["older"]), None, "an everyday word for a sight is no device");
    }

    #[test]
    fn a_watch_reads_once_then_never_past_its_time() {
        // Catches: `status --wait` starting a read after its time is up or allowing one longer than what is left, or plain `status` skipping its one look.
        let s = Duration::from_secs;
        for (left, first, again, budget) in [
            (s(0), true, true, Some(s(10))),
            (s(0), false, true, Some(s(10))),
            (s(1), true, false, Some(s(2))),
            (s(60), true, false, Some(s(10))),
            (s(3), false, false, Some(s(3))),
            (s(60), false, false, Some(s(10))),
            (s(0), false, false, None),
        ] {
            assert_eq!(read_budget(left, first, again), budget, "{left:?} first={first} again={again}");
        }
    }

    #[test]
    fn a_journey_nobody_started_in_chrome_is_not_blamed_on_a_missing_chrome() {
        // Catches: a journey the service said nothing of Chrome for told that no extension is set up, or the line
        // losing the page while the journey may still be waiting.
        let page = "https://impeccable.style/app/acme/journeys/j1";
        for cancelled in [true, false] {
            let c = Ctx { page: Some(page.into()), cancelled, ..Ctx::default() };
            let line = Stop::NotStarted.line(&c);
            assert!(!line.contains(store!()), "cancelled={cancelled}: {line}");
            assert_eq!(line.contains(page), !cancelled, "{line}");
        }
        assert_eq!((Stop::NotStarted.code(), Stop::NotStarted.exit()), ("no-browser", 2));
    }

    #[test]
    fn chrome_that_never_took_a_journey_is_named_by_what_the_service_knows() {
        // Catches: an extension gone quiet (Chrome closed, the extension off, or signed in with another account) told
        // only that Chrome isn't open, and one signed out after it was seen read as Chrome closed, not the sign-in steps.
        let seen = json!({ "connected": false, "seenAt": "2026-12-18T17:12:58.822Z", "grants": true });
        let quiet = json!({ "chrome": seen });
        let signed_out = json!({ "chrome": seen, "install": store!() });
        for line in [approve::gave_up_line(&quiet), approve::why_line("extension-offline"), approve::chrome_line(&quiet)] {
            let line = line.unwrap();
            assert!(line.contains("chrome://extensions") && !line.contains(store!()), "{line}");
        }
        assert_eq!(approve::gave_up_line(&signed_out).as_deref(), Some(no_extension().as_str()));
        assert_eq!(approve::chrome_line(&signed_out).as_deref(), Some(no_extension().as_str()));
    }

    #[test]
    fn the_services_words_lose_their_control_characters() {
        // Catches: an escape sequence in a step's text recolouring or clearing the person's terminal.
        assert_eq!(plain("Clicked \x1b[31mSave\x1b[0m\x07"), "Clicked [31mSave[0m");
    }

    #[test]
    fn refusals_spell_their_commands_as_this_run_was_started() {
        // Catches: a refusal naming plain `npx impeccable`, which can run an older
        // copy than the one that printed it, or ignoring the launcher this run used.
        let mut ctx = Ctx { repo: "acme/web".into(), app: "main".into(), workflow: Some("checkout".into()), ..Ctx::default() };
        assert!(refusal_line("no-errand", &ctx).unwrap().contains("`npx impeccable@latest journeys saved`"));
        ctx.cli = Some("/p/impeccable".into());
        assert!(refusal_line("no-errand", &ctx).unwrap().contains("`/p/impeccable journeys saved`"));
        assert!(refusal_line("no-persona", &ctx).unwrap().contains("`/p/impeccable journeys personas --repo acme/web`"));
        assert!(refusal_line("no-github", &ctx).unwrap().contains("`/p/impeccable login`"));
        assert!(refusal_line("bad-request", &ctx).unwrap().contains("`npx impeccable@latest`"));
    }

    #[test]
    fn a_cloud_journey_refused_an_address_says_it_opens_previews_only() {
        // Catches: a --cloud start refused a public site told a journey opens public websites and localhost, which only
        // a journey in the person's Chrome does.
        let mut c = Ctx { repo: "acme/web".into(), url: Some("https://www.iana.org/".into()), ..Ctx::default() };
        assert!(refusal_line("bad-url", &c).unwrap().contains("public websites"));
        c.cloud = true;
        let line = refusal_line("bad-url", &c).unwrap();
        assert!(line.contains("https://www.iana.org/") && line.contains("previews only") && line.contains("leave out --cloud"), "{line}");
    }

    #[test]
    fn a_journey_that_stopped_for_a_reason_outside_impeccable_is_not_blamed_on_impeccable() {
        // Catches: a site that was down, a page that left the site, a closed tab or Chrome, an old extension or a
        // removed persona reading as Impeccable's fault, and a line dropping the address, the page, the persona, the
        // step or the store link it is there to carry.
        let (url, page) = ("https://shop.example", "https://impeccable.style/app/acme/journeys/j1");
        let c = Ctx { url: Some(url.into()), page: Some(page.into()), ..Ctx::default() };
        let line = |code: &str| {
            report::stopped_line(code, Some("Mira"), c.page.as_deref(), Some(4)).unwrap_or_else(|| failure_line(code, &c, Some("Mira")))
        };
        for (code, carries) in [
            ("unreachable", url),
            ("bad-url", url),
            ("left-site", page),
            ("unanswered", page),
            ("unanswered", "Mira"),
            ("sign-in", "Mira"),
            ("off-plan", "4"),
            ("no-persona", "Mira"),
            ("protocol", store!()),
            ("no-cover", store!()),
            ("tab-closed", ""),
            ("browser-gone", ""),
            ("no-browser", ""),
            ("held-too-long", ""),
            ("walk-paused", ""),
            ("plan", ""),
            ("person-gone", ""),
        ] {
            let line = line(code);
            assert!(!line.contains("Impeccable's side") && line.contains(carries), "{code}: {line}");
        }
        assert!(!failure_line("unreachable", &Ctx::default(), None).contains(url));
    }

    #[test]
    fn a_status_the_cli_cannot_read_is_refused_whole() {
        // Catches: a half-read status printing steps for another journey, or a state this version has no line for.
        let ok = json!({ "id": "j1", "state": "walking", "steps": [{ "n": 1, "did": "Opened /", "said": "" }], "outcome": null, "error": null, "device": "mobile" });
        let read = |v: &Value| Status::read(v, "j1", "https://api.impeccable.style");
        assert!(read(&ok).is_some());
        for (key, bad) in [
            ("id", json!("j2")),
            ("state", json!("flying")),
            ("steps", json!([{ "n": "1", "did": "x" }])),
            ("outcome", json!({ "finished": true })),
            ("device", json!("watch")),
        ] {
            let mut v = ok.clone();
            v[key] = bad;
            assert!(read(&v).is_none(), "{key}");
        }
    }

    #[test]
    fn how_a_journey_ended_is_the_services_ending_when_it_sends_one() {
        // Catches: the terminal working out on its own how a journey ended when the service says it, so a No, minutes
        // that ran out, a journey that never began or one the person stopped read as partway or "stopped partway".
        let headline = |state: &str, ending: Option<&str>| {
            let mut v = json!({ "id": "j1", "state": state, "error": null, "persona": { "name": "Mira" },
                "steps": [{ "n": 2, "did": "click: Buy", "said": "", "refused": "no" }],
                "outcome": { "finished": false, "steps": 2, "ms": 2000, "doneWhen": [], "issues": [], "replayUrl": null },
                "verdict": { "outcome": "partway", "words": "Got partway" } });
            if let Some(how) = ending {
                v["ending"] = json!({ "outcome": how, "words": "" });
            }
            let status = Status::read(&v, "j1", "https://api.impeccable.style").unwrap();
            report::headline(&status, status.outcome.as_ref().unwrap(), 1, None).0
        };
        for (how, says) in [
            ("through", "Mira got through"),
            ("friction", "Mira got through with friction"),
            ("partway", "Mira got partway"),
            ("stuck", "Mira got stuck"),
            ("said-no", "you said No at step 2"),
            ("out-of-time", "Mira ran out of time"),
            ("stopped", "Mira's journey stopped after 2 steps"),
            ("not-started", "Mira's journey didn't start"),
            ("failed", "Mira's journey stopped early"),
        ] {
            let line = headline("failed", Some(how));
            assert!(line.contains(says), "{how}: {line}");
        }
        // An older service, or a value this CLI doesn't know: read from the state, as before.
        for ending in [None, Some("some-day")] {
            assert_eq!(headline("cancelled", ending), "Mira's journey was cancelled after 2 steps.");
        }
    }

    #[test]
    fn a_journey_that_waited_on_the_person_says_its_whole_time() {
        // Catches: "4 steps in 39s" for a journey that ran almost eleven minutes, the walk's own time leaving out the wait.
        let at = |start: &str, end: &str| {
            let mut v = json!({ "id": "j1", "state": "failed", "error": "held-too-long", "device": "desktop", "steps": [],
                "outcome": { "finished": false, "steps": 4, "ms": 39374, "doneWhen": [], "issues": [], "replayUrl": null } });
            if !start.is_empty() {
                v["startedAt"] = json!(start);
                v["finishedAt"] = json!(end);
            }
            let status = Status::read(&v, "j1", "https://api.impeccable.style").unwrap();
            report::headline(&status, &status.outcome(), 1, None).0
        };
        let line = at("2026-12-14T10:00:10.023Z", "2026-12-14T10:10:57.022Z");
        assert!(line.ends_with(": 4 steps in 10m 47s (39s of it walking)."), "{line}");
        // No wait to speak of: the whole time alone. A service that sends no times: the walk's, as before.
        let line = at("2026-12-14T10:00:00.000Z", "2026-12-14T10:00:52.000Z");
        assert!(line.ends_with(": 4 steps in 52s."), "{line}");
        let line = at("", "");
        assert!(line.ends_with(": 4 steps in 39s."), "{line}");
    }

    #[test]
    fn no_repo_refusal_names_npx_impeccable() {
        let mut ctx = Ctx::default();
        ctx.repo = "acme/web".into();
        let line = refusal_line("no-repo", &ctx).expect("no-repo refusal line");
        assert!(line.contains("`npx impeccable@latest`"), "{line}");
        assert!(!line.contains("@impeccable/reviews"), "{line}");
    }

    #[test]
    fn an_account_without_pro_hears_where_to_start_the_trial() {
        // Catches: a free account told only that journeys aren't on, with no word of Pro or its trial, and a staging sign-in sent to production's Plan page.
        let refused = || SessionError::Api(ApiError::Status { status: 403, code: Some("not-pro".into()), field: None, why: None, apps: vec![] });
        for (service, plan) in [
            (None, "https://app.impeccable.style/app/-/account?tab=plan"),
            (Some("https://api.impeccable-staging.style"), "https://app.impeccable-staging.style/app/-/account?tab=plan"),
        ] {
            let mut env = HashMap::from([("IMPECCABLE_HOME".to_string(), "/tmp/impeccable-not-pro".to_string())]);
            if let Some(url) = service {
                env.insert("IMPECCABLE_ACCOUNT_URL".into(), url.into());
            }
            let stop = stop_of(refused(), &env);
            let line = stop.line(&Ctx::default());
            assert_eq!(stop.code(), "not-pro");
            assert!(line.contains("Pro") && line.contains("trial") && line.ends_with(plan), "{line}");
        }
    }
}
