//! Foundations: the roadmap every project needs. A full `detect` and
//! `impeccable foundations` settle what they can from the project's files,
//! the detector and the deployed site those files name (`site`), and a signed-in CLI with foundations consent
//! uploads the states (`impeccable_account::health`). An item with no
//! evidence either way is left out, never sent as a pass.

mod local;
pub(crate) mod registry;
pub(crate) mod site;

#[cfg(test)]
#[path = "foundations/golden.rs"]
mod golden;

use impeccable_common::Io;
use std::collections::BTreeMap;

/// Every item, in roadmap order: launch, then paying, then scale. The
/// service rejects a whole upload with an id it doesn't know.
const ITEMS: &[(&str, &str, &str)] = &[
    (
        "secrets-out-of-repo",
        "No secrets in the repository",
        "A key in a tracked file is a key anyone with the code can use.",
    ),
    (
        "https-enforced",
        "HTTPS only",
        "Without HTTPS, anyone on the same wifi can read or change what your visitors see and send.",
    ),
    (
        "certificate-renews",
        "Certificate renewing",
        "An expired certificate takes the whole site down behind a browser warning.",
    ),
    (
        "readable-contrast",
        "Readable contrast",
        "Text people can't read is text that isn't there.",
    ),
    (
        "no-generic-ai-patterns",
        "No generic AI patterns",
        "Stock gradients and card grids make a product look like every other one.",
    ),
    (
        "not-found-page",
        "A real not-found page",
        "A broken link should land somewhere helpful, not on a blank error.",
    ),
    (
        "app-icons",
        "App icons",
        "Tabs, bookmarks and home screens show your icon, or a generic one.",
    ),
    (
        "social-previews",
        "Social previews",
        "A shared link with an image gets clicked; a bare URL gets scrolled past.",
    ),
    (
        "legal-pages",
        "Legal pages",
        "Payment providers, app stores and people signing up look for them.",
    ),
    (
        "readme-runs",
        "A README that runs",
        "The next person, or agent, starts from the README's commands.",
    ),
    (
        "ci-runs-tests",
        "CI runs the tests",
        "Tests that only run on one laptop stop running.",
    ),
    (
        "design-tokens",
        "Design tokens",
        "Named colors keep a product consistent as it grows.",
    ),
    (
        "reduced-motion",
        "Reduced motion respected",
        "Some people get sick from motion; their system asks you to tone it down.",
    ),
    (
        "real-packages",
        "Only real packages",
        "An agent can invent a package name that someone else then registers.",
    ),
    (
        "dependency-scanning",
        "Dependency scanning",
        "Known holes in old packages get patched only if someone hears about them.",
    ),
    (
        "security-headers",
        "Security headers",
        "A few response headers stop whole classes of attacks, like your page framed inside someone else's.",
    ),
    (
        "email-authentication",
        "Email can't be spoofed",
        "Without SPF and DMARC anyone can send email as your domain, and your own emails land in spam.",
    ),
    (
        "security-txt",
        "A security contact",
        "People who find a hole in your product need a way to tell you first.",
    ),
    (
        "error-tracking",
        "Error tracking",
        "You hear about errors from a dashboard, not from customers leaving.",
    ),
    (
        "reversible-migrations",
        "Reversible migrations",
        "A bad migration you can undo is an incident; one you can't is an outage.",
    ),
    (
        "no-giant-files",
        "No giant files",
        "Files past 1,000 lines are where agents and people make mistakes.",
    ),
    (
        "current-dependencies",
        "Current dependencies",
        "Far-behind packages turn every upgrade into a project.",
    ),
    (
        "infrastructure-as-code",
        "Infrastructure as code",
        "Hosting set up in files can be rebuilt, reviewed and moved.",
    ),
];

/// The states a full scan supports: the project's own files, then the
/// detector's two classes. A detector failure wins over a file pass.
pub(crate) fn from_scan(
    root: &str,
    full: &impeccable_detect::cli::FullScan,
    foundations_wanted: bool,
    env: &std::collections::HashMap<String, String>,
) -> BTreeMap<String, String> {
    let mut items: BTreeMap<String, String> = BTreeMap::new();
    // Only a git work tree's top uploads, and only with foundations
    // consent: anything else pays nothing here.
    if !foundations_wanted || !std::path::Path::new(root).join(".git").exists() {
        return items;
    }
    let local = local::scan(std::path::Path::new(root));
    for (id, s) in &local.items {
        items.insert(id.to_string(), s.as_str().to_string());
    }
    for (id, s) in detector(full, &local) {
        items.insert(id.to_string(), s.to_string());
    }
    for (id, s) in outside(std::path::Path::new(root), env, false) {
        items.insert(id.to_string(), s.to_string());
    }
    for (id, s) in packages(std::path::Path::new(root), env).items {
        items.insert(id.to_string(), s.to_string());
    }
    items
}

/// The registry's two items, only for a git work tree's top: a subfolder's
/// package.json isn't the one its repository installs first.
fn packages(root: &std::path::Path, env: &std::collections::HashMap<String, String>) -> registry::Report {
    if !root.join(".git").exists() {
        return registry::Report::default();
    }
    registry::check(root, env)
}

/// The deployed site's items, only for a git work tree's top: a subfolder
/// can't speak for the site its repository names.
fn outside(
    root: &std::path::Path,
    env: &std::collections::HashMap<String, String>,
    recheck: bool,
) -> site::Items {
    if !root.join(".git").exists() {
        return site::Items::new();
    }
    site::check(root, env, recheck)
}

/// The detector's two classes. A pass means "none found by the scan", and
/// only where the scan ran those rules on files they can judge.
fn detector(
    full: &impeccable_detect::cli::FullScan,
    local: &local::Report,
) -> BTreeMap<&'static str, &'static str> {
    let slop: Vec<&str> = impeccable_core::registry::ANTIPATTERNS
        .iter()
        .filter(|r| r.category == "slop")
        .map(|r| r.id)
        .collect();
    let class = |rule: &str| {
        if rule == "low-contrast" {
            Some("readable-contrast")
        } else if slop.contains(&rule) {
            Some("no-generic-ai-patterns")
        } else {
            None
        }
    };
    let mut out = BTreeMap::new();
    let mut advisory = Vec::new();
    for f in &full.findings {
        let Some(id) = class(&f.antipattern) else {
            continue;
        };
        if f.advisory == Some(true) {
            advisory.push(id);
        } else {
            out.insert(id, "failing");
        }
    }
    let enabled = |id: &str| full.ruleset.iter().any(|r| r == id);
    // `--no-advisory` hides the uncertain findings a pass must not ignore.
    if full.ruleset.iter().any(|r| r == "no-advisory=true") {
        return out;
    }
    // Element rules run only where the static HTML engine reads the page,
    // so a component the regex engine read leaves a pass unproven; so do
    // ignores (inline or configured values), which can hide a finding, and
    // pages styled from outside (a remote stylesheet, linked or imported,
    // or any script).
    let ignores = local.inline_ignores
        || full
            .ruleset
            .iter()
            .any(|r| r.starts_with("ignore-values=") && r != "ignore-values=[]");
    // A capped walk leaves pages unseen: nothing proves "none found".
    let judged = full.html_files_scanned > 0
        && full.regex_component_files == 0
        && !ignores
        && !local.incomplete;
    if judged
        && !local.unresolved_pages
        && enabled("low-contrast")
        && !advisory.contains(&"readable-contrast")
    {
        out.entry("readable-contrast").or_insert("checked");
    }
    if judged && slop.iter().all(|r| enabled(r)) && !advisory.contains(&"no-generic-ai-patterns") {
        out.entry("no-generic-ai-patterns").or_insert("checked");
    }
    out
}

/// `impeccable foundations [path] [--json]`.
pub(crate) fn run(
    args: &[String],
    io: &mut Io,
    engines: &impeccable_detect::Engines,
    rule_pack: Option<&'static dyn impeccable_core::rule_pack::RulePack>,
) -> i32 {
    let mut json = false;
    let mut quiet = false;
    let mut recheck = false;
    let mut path = None;
    for a in args {
        match a.as_str() {
            "--json" | "-json" => json = true,
            "--quiet" | "--github" => quiet = true,
            "--recheck" => recheck = true,
            "--help" | "-h" => {
                io.out(USAGE);
                return 0;
            }
            s if s.starts_with('-') => {
                io.err(&format!("Unknown option: {s}\n\n{USAGE}"));
                return 1;
            }
            s if path.is_none() => path = Some(s.to_string()),
            _ => {
                io.err(USAGE);
                return 1;
            }
        }
    }
    let root = io.cwd.join(path.as_deref().unwrap_or("."));
    let Ok(root) = root.canonicalize() else {
        io.err(&format!("No such folder: {}\n", root.display()));
        return 1;
    };
    if !root.is_dir() {
        io.err(&format!("Not a folder: {}\n", root.display()));
        return 1;
    }
    let started = std::time::SystemTime::now();
    let local = local::scan(&root);
    // The detector's two classes, through the same full scan `detect` runs,
    // with its output kept off the terminal.
    let mut full = None;
    if !local.empty {
        let stdout = std::mem::replace(&mut io.stdout, Box::new(std::io::sink()));
        let stderr = std::mem::replace(&mut io.stderr, Box::new(std::io::sink()));
        let scan_args = vec!["--json".to_string(), root.to_string_lossy().into_owned()];
        impeccable_detect::cli::run_detect_reporting(&scan_args, io, engines, rule_pack, &mut full);
        io.stdout = stdout;
        io.stderr = stderr;
    }
    let mut items: BTreeMap<String, String> = local
        .items
        .iter()
        .map(|(id, s)| (id.to_string(), s.as_str().to_string()))
        .collect();
    if let Some(full) = &full {
        for (id, s) in detector(full, &local) {
            items.insert(id.to_string(), s.to_string());
        }
    }
    if !local.empty {
        for (id, s) in outside(&root, &io.env, recheck) {
            items.insert(id.to_string(), s.to_string());
        }
    }
    let registry = if local.empty {
        registry::Report::default()
    } else {
        packages(&root, &io.env)
    };
    for (id, s) in &registry.items {
        items.insert(id.to_string(), s.to_string());
    }
    let next = ITEMS
        .iter()
        .find(|(id, ..)| items.get(*id).map(String::as_str) == Some("failing"))
        .map(|(id, ..)| *id);
    // What doesn't apply to this project, never also in `items` (REN-3206).
    let mut not_applicable: Vec<(&'static str, &'static str)> =
        local.not_applicable.iter().filter(|(id, _)| !items.contains_key(**id)).map(|(id, why)| (*id, *why)).collect();
    // The detector's two items judge interface files too: with none, they can't apply either.
    if local.not_applicable.get("design-tokens") == Some(&"no-ui") {
        for id in ["readable-contrast", "no-generic-ai-patterns"] {
            if !items.contains_key(id) {
                not_applicable.push((id, "no-ui"));
            }
        }
    }
    if json {
        let na: Vec<serde_json::Value> = not_applicable.iter().map(|(id, why)| serde_json::json!({ "id": id, "why": why })).collect();
        let body = serde_json::json!({ "items": items, "notApplicable": na, "next": next });
        io.out(&format!(
            "{}\n",
            serde_json::to_string_pretty(&body).unwrap_or_default()
        ));
    } else {
        print_roadmap(io, &items, &not_applicable, next, &local, &registry);
    }
    // Upload exactly as a full `detect` does: only a real full scan, and
    // only of a git work tree's top (health checks both).
    if let Some(full) = full {
        if impeccable_account::health::wanted(io) {
            let scan = crate::router::health_scan(full, items, started);
            impeccable_account::health::after_scan(io, &scan, json || quiet);
        } else if !json && !quiet && impeccable_account::health::ready(io) {
            match impeccable_account::critiques::opt_out_nudge(io, &io.cwd) {
                Some(line) => io.err(&line),
                None => impeccable_account::uploads::skipped(io, impeccable_account::uploads::Kind::Health, false),
            }
        }
    }
    0
}

const USAGE: &str = "Usage: impeccable foundations [path] [--json] [--recheck]\n\nChecks the product foundations this project's files and its deployed site can show: CI, icons, 404 page, secrets, HTTPS and more. The site's answers are kept for a day; --recheck asks it again.\n";

fn print_roadmap(
    io: &mut Io,
    items: &BTreeMap<String, String>,
    not_applicable: &[(&'static str, &'static str)],
    next: Option<&str>,
    local: &local::Report,
    registry: &registry::Report,
) {
    if local.empty {
        io.out("Nothing to check yet: this folder has no files. Run it again once the project has some.\n");
        return;
    }
    let state = |id: &str| items.get(id).map(String::as_str);
    let in_place = items.values().filter(|s| *s != "failing").count();
    io.out(&format!(
        "Foundations: {in_place} of {} in place\n",
        items.len()
    ));
    if let Some(id) = next {
        let (_, title, why) = ITEMS.iter().find(|(i, ..)| *i == id).expect("listed item");
        io.out(&format!("\nNext up: {title}\n  {why}\n"));
        if id == "secrets-out-of-repo" {
            for s in local.secrets.iter().take(5) {
                io.out(&format!("  {}:{} ({})\n", s.file, s.line, s.kind));
            }
        }
        if id == "real-packages" {
            for name in registry.missing.iter().take(5) {
                io.out(&format!("  {name} (not on npm)\n"));
            }
        }
        if id == "current-dependencies" {
            for (name, declared, latest) in registry.behind.iter().take(5) {
                io.out(&format!("  {name} {declared} (latest {latest})\n"));
            }
        }
        if id == "no-giant-files" {
            for (f, lines) in local.giant_files.iter().take(5) {
                io.out(&format!("  {f} ({lines} lines)\n"));
            }
        }
        io.out(&format!("  Ask your agent: /impeccable foundations {id}\n"));
    } else if !items.is_empty() {
        io.out("\nEverything checked is in place.\n");
    }
    io.out("\n");
    let skipped = |id: &str| not_applicable.iter().any(|(i, _)| *i == id);
    for (id, title, _) in ITEMS {
        if Some(*id) == next || skipped(id) {
            continue;
        }
        let line = match state(id) {
            Some("failing") => format!("✗ {title}  ({id})"),
            Some(_) => format!("✓ {title}"),
            None => format!("· {title}  (not checked)"),
        };
        io.out(&format!("{line}\n"));
    }
    // One line per reason, in the roadmap's order, instead of a row each that could never be checked.
    let mut reasons: Vec<&str> = Vec::new();
    for (id, ..) in ITEMS {
        if let Some((_, why)) = not_applicable.iter().find(|(i, _)| i == id) {
            if !reasons.contains(why) {
                reasons.push(why);
            }
        }
    }
    if !reasons.is_empty() {
        io.out("\n");
    }
    for why in reasons {
        let titles: Vec<&str> = ITEMS
            .iter()
            .filter(|(id, ..)| not_applicable.iter().any(|(i, w)| i == id && *w == why))
            .map(|(_, title, _)| *title)
            .collect();
        io.out(&format!("Not applicable here ({}): {}\n", not_applicable_reason(why), titles.join(", ")));
    }
}

/// Why an item doesn't apply, in the person's words.
fn not_applicable_reason(why: &str) -> &'static str {
    match why {
        "no-web-app" => "no web app",
        "no-migrations" => "no database migrations",
        "library" => "a library, with nothing of its own to deploy",
        "notes-only" => "notes only, no code",
        "no-ui" => "no interface files",
        _ => "doesn't apply",
    }
}
