//! `scan_listing` as a host drives it: fetch what each pass wants until it
//! wants nothing. (The CLI's own tests check it against a disk scan of the
//! same checkout.)
use impeccable_foundations_scan::{
    scan_listing, ListingOptions, ListingScan, Outcome, State, MAX_FILE,
};
use std::collections::BTreeMap;

fn settle(tree: &[(&str, &str)], options: ListingOptions) -> (Outcome, usize) {
    let files: Vec<(String, u64)> = tree
        .iter()
        .map(|(p, t)| (p.to_string(), t.len() as u64))
        .collect();
    let mut contents = BTreeMap::new();
    for pass in 1..10 {
        let out = scan_listing(&files, &contents, options);
        if out.wanted.is_empty() {
            return (out, pass);
        }
        for path in &out.wanted {
            let text = tree.iter().find(|(p, _)| p == path).expect("listed").1;
            contents.insert(path.clone(), Some(text.to_string()));
        }
    }
    panic!("never settled");
}

const TREE: &[(&str, &str)] = &[
    (
        "package.json",
        r#"{"dependencies":{"react":"19.0.0"},"scripts":{"dev":"vite"}}"#,
    ),
    ("README.md", "```\nnpm install\nnpm run dev\n```\n"),
    (
        ".github/workflows/ci.yml",
        "on: [push]\njobs:\n  test:\n    steps:\n      - run: npm test\n",
    ),
    ("index.html", "<!doctype html><p>Hi</p>"),
    ("src/app.css", ".a { transition: opacity 1s; }\n"),
    ("node_modules/left-pad/index.js", "module.exports = 1;\n"),
];

#[test]
fn a_host_loop_settles_and_never_fetches_ignored_files() {
    // Catches: a pass that wants files the walk ignores, wants one twice, or
    // never settles.
    let (out, passes) = settle(TREE, ListingOptions::default());
    assert!(passes > 1);
    assert_eq!(out.items.get("ci-runs-tests"), Some(&State::Checked));
    assert_eq!(out.items.get("readme-runs"), Some(&State::Checked));
    assert_eq!(out.items.get("reduced-motion"), Some(&State::Failing));
    assert_eq!(out.items.get("secrets-out-of-repo"), Some(&State::Checked));
    let first = scan_listing(
        &TREE
            .iter()
            .map(|(p, t)| (p.to_string(), t.len() as u64))
            .collect::<Vec<_>>(),
        &BTreeMap::new(),
        ListingOptions::default(),
    );
    assert!(
        first.wanted.iter().all(|p| !p.starts_with("node_modules/")),
        "{:?}",
        first.wanted
    );
    assert_eq!(
        serde_json::to_value(&out).unwrap()["items"]["ci-runs-tests"],
        "checked"
    );
}

#[test]
fn a_capped_listing_fails_nothing_on_absence() {
    // Catches: a truncated tree failing items whose evidence may sit in the
    // part not listed, or passing the secrets scan over a partial list.
    let (out, _) = settle(
        TREE,
        ListingOptions {
            capped: true,
            ..ListingOptions::default()
        },
    );
    assert_eq!(out.items.get("ci-runs-tests"), Some(&State::Checked));
    for id in [
        "reduced-motion",
        "readme-runs",
        "secrets-out-of-repo",
        "app-icons",
    ] {
        assert_eq!(out.items.get(id), None, "{id}: {:?}", out.items);
    }
}

#[test]
fn a_pass_wants_no_more_than_the_secrets_budget() {
    // Catches: the first pass asking a host to fetch every tracked file
    // whatever their combined size, when the scan would stop at its budget.
    let mb = 1024 * 1024;
    let files: Vec<(String, u64)> = ["a.txt", "b.txt", "c.txt"]
        .iter()
        .map(|p| (p.to_string(), 200 * mb))
        .collect();
    let out = scan_listing(&files, &BTreeMap::new(), ListingOptions::default());
    assert_eq!(out.wanted, ["a.txt", "b.txt"]);
}

#[test]
fn secrets_off_reads_nothing_whole_and_claims_no_secrets_item() {
    // Catches: a host that turned the secrets scan off still fetching every
    // tracked file for it, or getting a secrets state it never paid for.
    let mut tree = TREE.to_vec();
    tree.push((".env", "SECRET_KEY=s3cr3tvalue\n"));
    let off = ListingOptions {
        secrets: false,
        ..ListingOptions::default()
    };
    let files: Vec<(String, u64)> = tree
        .iter()
        .map(|(p, t)| (p.to_string(), t.len() as u64))
        .collect();
    // The content checks alone never read `.env`; only the secrets scan does.
    let on = scan_listing(&files, &BTreeMap::new(), ListingOptions::default());
    assert!(on.wanted.iter().any(|p| p == ".env"), "{:?}", on.wanted);
    let first = scan_listing(&files, &BTreeMap::new(), off);
    assert!(
        !first.wanted.iter().any(|p| p == ".env"),
        "{:?}",
        first.wanted
    );
    let (without, _) = settle(&tree, off);
    let (mut with, _) = settle(&tree, ListingOptions::default());
    assert_eq!(
        with.items.remove("secrets-out-of-repo"),
        Some(State::Failing)
    );
    assert_eq!(without.items.get("secrets-out-of-repo"), None);
    assert_eq!(without.items, with.items);
}

#[test]
fn streaming_scan_keeps_facts_instead_of_ui_file_text() {
    let text = format!(
        ".x {{ transition: opacity 1s; }}\n{}",
        ".x { color: #123456; }\n".repeat(40)
    );
    let files: Vec<(String, u64)> = (0..64)
        .map(|i| (format!("src/styles/{i}.css"), text.len() as u64))
        .collect();
    let contents: BTreeMap<String, String> = files
        .iter()
        .map(|(path, _)| (path.clone(), text.clone()))
        .collect();
    let mut scan = ListingScan::new(
        &files,
        ListingOptions {
            secrets: false,
            ..ListingOptions::default()
        },
    );
    let mut final_out = None;
    for _ in 0..8 {
        let out = scan.pass();
        if out.wanted.is_empty() {
            final_out = Some(out);
            break;
        }
        for path in out.wanted {
            scan.add(&path, contents.get(&path).map(String::as_str));
        }
    }
    let out = final_out.expect("streaming listing settles");
    assert!(out.items.contains_key("design-tokens"));
    assert!(scan.held_bytes() < contents.values().map(String::len).sum::<usize>() / 2);
}

#[test]
fn streaming_scan_does_not_request_oversized_content_files() {
    let files = vec![("src/large.ts".to_string(), MAX_FILE + 1)];
    let scan = ListingScan::new(
        &files,
        ListingOptions {
            secrets: false,
            ..ListingOptions::default()
        },
    );

    assert!(scan.pass().wanted.is_empty());
}

#[test]
fn many_pages_are_asked_for_together_not_one_a_pass() {
    // Catches: a check that stops at the first page it hasn't read, so a host
    // fetches one page a pass (pristine's own tree took 149 passes).
    let pages: Vec<(String, String)> = (0..40)
        .map(|i| (format!("test/fixtures/p{i:02}/index.html"), format!("<!doctype html><p>{i}</p>")))
        .collect();
    let mut tree: Vec<(&str, &str)> = TREE.to_vec();
    tree.extend(pages.iter().map(|(p, t)| (p.as_str(), t.as_str())));
    let (_, passes) = settle(&tree, ListingOptions { capped: false, secrets: false });
    assert!(passes <= 4, "settled in {passes} passes");
}

#[test]
fn many_workflows_are_asked_for_together_not_one_a_pass() {
    // Catches: the CI check stopping at the first workflow it hasn't read, so
    // a host fetches one workflow a pass until the one that runs tests.
    let flows: Vec<(String, String)> = (0..30)
        .map(|i| (format!(".github/workflows/a{i:02}.yml"), "on: [push]\njobs:\n  x:\n    steps:\n      - run: echo hi\n".to_string()))
        .collect();
    let mut tree: Vec<(&str, &str)> = TREE.to_vec();
    tree.extend(flows.iter().map(|(p, t)| (p.as_str(), t.as_str())));
    let (out, passes) = settle(&tree, ListingOptions { capped: false, secrets: false });
    assert!(passes <= 4, "settled in {passes} passes");
    assert_eq!(out.items.get("ci-runs-tests"), Some(&State::Checked));
}

fn not_applicable(out: &Outcome) -> BTreeMap<String, String> {
    out.not_applicable.iter().map(|n| (n.id.clone(), n.why.clone())).collect()
}

// Catches (REN-3206): a CLI or library repository showing seven "not checked yet" rows that can never apply (no web
// app, no migrations, nothing to deploy, no interface), an item both checked and not applicable, and a web app's own
// items marked not applicable.
#[test]
fn what_doesnt_apply_is_named_with_why_and_never_also_checked() {
    let crate_tree: &[(&str, &str)] = &[
        ("Cargo.toml", "[package]\nname = \"tool\"\nversion = \"0.1.0\"\n"),
        ("src/main.rs", "fn main() { println!(\"hi\"); }\n"),
        ("README.md", "```\ncargo run\n```\n"),
    ];
    let (out, _) = settle(crate_tree, ListingOptions::default());
    let na = not_applicable(&out);
    for id in ["app-icons", "not-found-page", "social-previews", "legal-pages", "error-tracking"] {
        assert_eq!(na.get(id).map(String::as_str), Some("no-web-app"), "{id}: {na:?}");
    }
    assert_eq!(na.get("reversible-migrations").map(String::as_str), Some("no-migrations"));
    assert_eq!(na.get("infrastructure-as-code").map(String::as_str), Some("library"));
    assert_eq!(na.get("design-tokens").map(String::as_str), Some("no-ui"));
    assert_eq!(na.get("reduced-motion").map(String::as_str), Some("no-ui"));
    // The detector's items too, so the GitHub scan (which runs no detector) never shows them for a library.
    assert_eq!(na.get("readable-contrast").map(String::as_str), Some("no-ui"));
    assert_eq!(na.get("no-generic-ai-patterns").map(String::as_str), Some("no-ui"));
    assert!(na.keys().all(|id| !out.items.contains_key(id)), "overlap: {na:?} / {:?}", out.items);

    // A web app: its own items apply (checked or couldn't-check, never not applicable).
    let (out, _) = settle(TREE, ListingOptions::default());
    let na = not_applicable(&out);
    for id in ["app-icons", "not-found-page", "social-previews", "legal-pages", "error-tracking", "design-tokens", "reduced-motion", "readable-contrast", "no-generic-ai-patterns"] {
        assert!(!na.contains_key(id), "{id}: {na:?}");
    }
    assert!(na.keys().all(|id| !out.items.contains_key(id)));

    // Notes only: no CI to run tests and nothing to deploy.
    let (out, _) = settle(&[("README.md", "# Notes\n"), ("ideas.md", "- one\n")], ListingOptions::default());
    let na = not_applicable(&out);
    assert_eq!(na.get("ci-runs-tests").map(String::as_str), Some("notes-only"));
    assert_eq!(na.get("infrastructure-as-code").map(String::as_str), Some("notes-only"));

    // Applicability comes from the layout, so a capped listing still names it.
    let (out, _) = settle(crate_tree, ListingOptions { capped: true, ..ListingOptions::default() });
    assert_eq!(not_applicable(&out).get("app-icons").map(String::as_str), Some("no-web-app"));
}

// Catches (Greptile on #1956): `no-ui` claimed for a site whose interface is server templates or scripts, and
// `no-web-app` claimed when the manifest that would name the framework couldn't be read.
#[test]
fn not_applicable_is_never_claimed_without_the_evidence() {
    let templates: &[(&str, &str)] = &[
        ("Gemfile", "source 'https://rubygems.org'\n"),
        ("app/views/home/index.html.erb", "<h1><%= @title %></h1>\n"),
        ("views/layout.ejs", "<main><%- body %></main>\n"),
    ];
    let (out, _) = settle(templates, ListingOptions::default());
    let na = not_applicable(&out);
    for id in ["design-tokens", "reduced-motion", "readable-contrast", "no-generic-ai-patterns"] {
        assert!(!na.contains_key(id), "{id}: {na:?}");
    }
    // package.json listed but unreadable (binary or failed): whether this is a web app is unknown.
    let files = vec![("package.json".to_string(), 40u64), ("src/main.ts".to_string(), 20u64)];
    let mut contents = BTreeMap::new();
    contents.insert("package.json".to_string(), None);
    contents.insert("src/main.ts".to_string(), Some("export {}\n".to_string()));
    let out = scan_listing(&files, &contents, ListingOptions::default());
    let na = not_applicable(&out);
    for id in ["app-icons", "not-found-page", "social-previews", "legal-pages", "error-tracking"] {
        assert!(!na.contains_key(id), "{id}: {na:?}");
    }
}
