//! The verbs: `help`, `check`, `install`, `link`, `update`, and the
//! `skills` router. JS: skills.mjs `showHelp` / `check` / `install` / `link`
//! / `update` / `run` plus the install-plan prompts
//! (`chooseInstallPlan` and friends) and `decideHookInstall`.

use impeccable_common::Io;
use serde_json::{json, Value};

use crate::bundle::{self, download};
use crate::engine_binary::install_engine_binaries;
use crate::hook_manifest::{self, copy_provider_hooks, hook_installed_for_provider, hook_installed_for_provider_at_scope, planned_hook_dests, HOOK_EXPLAINER};
use crate::prompt::{CheckboxOption, Prompt, RadioOption};
use crate::providers::*;
use crate::util::{self, pad_end, utf16_len, utf16_prefix};
use crate::{Flow, R};

/// JS: skills.mjs#run(args)
/// JS: skills.mjs#SUBCOMMAND_HELP (#708). Static help for a sub-command, so
/// `install --help` never enters an operational path.
const SUBCOMMAND_HELP: &[(&str, &str)] = &[
    (
        "install",
        "Usage: impeccable install [options]\n\nInstall compiled Impeccable skills into project or user-level harness folders.\n\nOptions:\n  -y, --yes              Accept detected defaults without prompting\n  --providers=<names>    Comma-separated harnesses to install\n  --scope=<scope>        Install scope: project or global\n  --project              Install into the current project\n  --user, --global       Install at the user level\n  --no-hooks             Install skills without provider hook manifests\n  --trust-hooks          Auto-enable/trust user-level hooks across harnesses\n  --force                Replace an existing installation\n  --dry-run              Print the install plan without writing files\n  --json                 With --dry-run, print the plan as JSON\n  --channel=<name>       Release channel to follow and save: stable or beta\n  -h, --help             Show this help message",
    ),
    (
        "link",
        "Usage: impeccable link [options]\n\nLink Impeccable skills from a local checkout or submodule.\n\nOptions:\n  --source=<path>        Source checkout (default: .impeccable)\n  --providers=<names>    Comma-separated harnesses to link\n  -y, --yes              Accept detected defaults without prompting\n  --force                Replace existing skill folders with links\n  -h, --help             Show this help message",
    ),
    (
        "update",
        "Usage: impeccable update [options]\n\nUpdate an existing Impeccable skill installation.\n\nOptions:\n  -y, --yes              Accept detected defaults without prompting\n  --providers=<names>    Comma-separated harnesses to update\n  --scope=<scope>        Update scope: project or global\n  --project              Update the current project installation\n  --user, --global       Update the user-level installation\n  --no-hooks             Update skills without changing hook manifests\n  --trust-hooks          Auto-enable/trust user-level hooks across harnesses\n  --force                Replace installed skill files\n  --channel=<name>       Release channel to follow and save: stable or beta\n  -h, --help             Show this help message",
    ),
    (
        "check",
        "Usage: impeccable check [options]\n\nCheck whether installed Impeccable skills are up to date.\n\nOptions:\n  -h, --help             Show this help message",
    ),
];

fn subcommand_help(sub: &str) -> Option<&'static str> {
    SUBCOMMAND_HELP.iter().find(|(k, _)| *k == sub).map(|(_, v)| *v)
}

pub fn run(args: &[String], io: &mut Io) -> R<()> {
    let sub = args.first().map(String::as_str).unwrap_or("");
    let rest: Vec<String> = args.iter().skip(1).cloned().collect();
    if let Some(help) = subcommand_help(sub) {
        if rest.iter().any(|a| a == "--help" || a == "-h") {
            out(io, help);
            return Ok(());
        }
    }
    match sub {
        "" | "help" | "--help" | "-h" => show_help(io),
        "install" => install(&rest, io),
        "link" => link(&rest, io),
        "update" => update(&rest, io),
        "check" => check(io),
        other => {
            io.err(&format!("Unknown skills command: {other}\n"));
            io.err("Run 'impeccable --help' for available commands.\n");
            Err(Flow::Exit(1))
        }
    }
}

fn ctx(io: &Io) -> (Sys, Prompt) {
    let sys = Sys::new(io.env.clone(), io.cwd.to_string_lossy().into_owned());
    let prompt = Prompt::new(io);
    (sys, prompt)
}

/// `--channel stable|beta` on install and update: refuses anything else before a
/// write or a fetch, saves a valid choice in the user config (beside `telemetry`,
/// under its lock), and makes this run follow it whatever `IMPECCABLE_CHANNEL`
/// says. No flag changes nothing and prints nothing. `persist` is false on
/// `install --dry-run`: the value is still checked, the config is not written.
fn apply_channel_flag(sys: &mut Sys, flags: &[String], io: &mut Io, persist: bool) -> R<()> {
    use impeccable_context::channel::{save, Channel};
    let named = flags.iter().any(|f| f == "--channel" || f.starts_with("--channel="));
    if !named {
        return Ok(());
    }
    let value = get_flag_value(flags, "--channel").unwrap_or("");
    let Some(channel) = Channel::parse(value) else {
        let shown = if value.is_empty() { "(none)" } else { value };
        err(io, &format!("Unknown channel: {shown}. Use --channel stable or --channel beta."));
        return Err(Flow::Exit(1));
    };
    if !persist {
        return Ok(());
    }
    if let Err(e) = save(&sys.env, channel) {
        err(io, &format!("Could not save the release channel: {e}"));
        return Err(Flow::Exit(1));
    }
    sys.env.insert("IMPECCABLE_CHANNEL".into(), channel.as_str().into());
    out(io, match channel {
        Channel::Beta => "Following the beta channel: every release, before it reaches stable. Switch back with --channel stable.",
        Channel::Stable => "Following the stable channel.",
    });
    Ok(())
}

fn has_flag(flags: &[String], name: &str) -> bool {
    flags.iter().any(|f| f == name)
}

fn out(io: &mut Io, line: &str) {
    io.out(&format!("{line}\n"));
}

fn err(io: &mut Io, line: &str) {
    io.err(&format!("{line}\n"));
}

/// The manifest paths a hook install wrote, home-relative paths shown as `~/...`.
fn hook_paths_line(sys: &Sys, dests: &[String]) -> String {
    dests.iter().map(|d| sys.format_path_for_display(d)).collect::<Vec<_>>().join(", ")
}

// ─── help ────────────────────────────────────────────────────────────────────

/// JS: showHelp()
/// The one next step install leaves a person with; login's install says the same (REN-2886).
pub const NEXT: &str = "Next: in your agent's chat (not this terminal), type /impeccable init, then ask it to /impeccable critique a page.";

fn show_help(io: &mut Io) -> R<()> {
    let commands: Vec<Value> = match download(&format!("{API_BASE}/api/commands"))
        .ok()
        .and_then(|bytes| serde_json::from_slice::<Value>(&bytes).ok())
    {
        Some(Value::Array(a)) => a,
        _ => {
            err(io, "Could not fetch command list from impeccable.style. Check your network connection.");
            return Err(Flow::Exit(1));
        }
    };
    let pad = |s: &str, n: usize| -> String {
        let len = utf16_len(s);
        format!("{s}{}", " ".repeat(n.saturating_sub(len)))
    };
    out(io, "\n  Impeccable Skills & Commands\n");
    out(io, "  Install:  npx impeccable install");
    out(io, "  Link:     npx impeccable link --source=.impeccable");
    out(io, "  Update:   npx impeccable update");
    out(io, "  Docs:     https://impeccable.style/cheatsheet\n");
    out(io, &format!("  {} Description", pad("Command", 22)));
    out(io, &format!("  {} {}", "-".repeat(22), "-".repeat(52)));

    let mut sorted: Vec<(String, String)> = commands
        .iter()
        .map(|c| {
            let id = c.get("id").and_then(Value::as_str).unwrap_or("").to_string();
            let desc = c.get("description").and_then(Value::as_str).unwrap_or("").to_string();
            (id, desc)
        })
        .collect();
    sorted.sort_by(|a, b| locale_compare(&a.0, &b.0));
    for (id, description) in &sorted {
        let desc = if utf16_len(description) > 72 {
            format!("{}...", utf16_prefix(description, 69))
        } else {
            description.clone()
        };
        out(io, &format!("  {} {desc}", pad(&format!("/{id}"), 22)));
    }
    out(io, &format!("\n  {} commands available. Run /<command> in your AI harness.\n", commands.len()));
    Ok(())
}

/// `a.localeCompare(b)` for the ASCII command ids: case-insensitive first,
/// then code point order as the tiebreak.
fn locale_compare(a: &str, b: &str) -> std::cmp::Ordering {
    a.to_lowercase().cmp(&b.to_lowercase()).then_with(|| a.cmp(b))
}

// ─── check ───────────────────────────────────────────────────────────────────

/// JS: check()
fn check(io: &mut Io) -> R<()> {
    let (sys, _) = ctx(io);
    let root = sys.find_project_root();
    // A home-rooted tree is either the user-level install or a project
    // install under ~. Pick one scope so leftover dirs on the other layout
    // cannot make a current copy look stale (#824). Inferred scope walks
    // both, which is what produced the false "Updates available".
    let scope = if sys.is_home_dir(&root) {
        if sys.is_already_installed(&root, Some(Scope::User)).is_some() {
            Some(Scope::User)
        } else {
            Some(Scope::Project)
        }
    } else {
        None
    };
    if sys.is_already_installed(&root, scope).is_none() {
        out(io, "Impeccable is not installed in this project.");
        out(io, "Run `npx impeccable install` to install.");
        return Err(Flow::Exit(0));
    }
    let providers = sys.find_impeccable_providers(&root, scope);
    out(io, "Checking for updates...\n");
    let result = (|| -> Result<bool, String> {
        let bundle_dir = bundle::download_and_extract_bundle(&sys)?;
        let up_to_date = bundle::is_up_to_date(&sys, &root, &providers, &bundle_dir, scope, scope)?;
        util::rm_rf(&bundle_dir);
        Ok(up_to_date)
    })();
    match result {
        Ok(true) => {
            let v = sys.get_skills_version(&root, scope);
            out(io, &format!("Skills are up to date{}.", version_suffix(&v)));
        }
        Ok(false) => {
            out(io, "Updates available.");
            out(io, "Run `npx impeccable update` to update.");
        }
        Err(e) => {
            err(io, &format!("Could not check for updates: {e}"));
            return Err(Flow::Exit(1));
        }
    }
    Ok(())
}

fn version_suffix(v: &Option<String>) -> String {
    match v {
        Some(v) => format!(" (v{v})"),
        None => String::new(),
    }
}

fn to_version_suffix(v: &Option<String>) -> String {
    match v {
        Some(v) => format!(" to v{v}"),
        None => String::new(),
    }
}

// ─── install plan (prompts) ──────────────────────────────────────────────────

/// JS: printInstallIntro()
fn print_install_intro(prompt: &Prompt, io: &mut Io) {
    if !prompt.interactive() {
        return;
    }
    out(io, &format!("{} {}", prompt.accent(&prompt.bold("impeccable")), prompt.dim("install")));
    out(io, "");
}

/// JS: formatInstallDetectionLines(projectRoot, detections, home, {styled})
pub fn format_install_detection_lines(sys: &Sys, prompt: &Prompt, project_root: &str, detections: &[Detection], styled: bool) -> Vec<String> {
    if detections.is_empty() {
        let message = format!(
            "No harnesses detected under {} or {}.",
            sys.format_path_for_display(project_root),
            sys.format_path_for_display(&sys.home)
        );
        return if styled {
            vec![
                format!("{} {}", prompt.accent("◇"), prompt.bold("Detected harnesses")),
                format!("  {}", prompt.dim(&message)),
            ]
        } else {
            vec![message]
        };
    }
    let names: Vec<String> = detections.iter().map(|d| d.label().to_string()).collect();
    let paths: Vec<String> = detections.iter().map(|d| sys.format_path_for_display(&d.found_path)).collect();
    let name_width = names.iter().map(|n| utf16_len(n)).max().unwrap_or(0);
    let heading = if styled {
        format!("{} {}", prompt.accent("◇"), prompt.bold("Detected harnesses"))
    } else {
        "Detected harnesses:".to_string()
    };
    let mut lines = vec![heading];
    for (index, _) in detections.iter().enumerate() {
        let raw_name = pad_end(&names[index], name_width);
        let raw_found = &paths[index];
        let name = if styled { prompt.bold(&raw_name) } else { raw_name.clone() };
        let found = if styled { prompt.dim(raw_found) } else { raw_found.clone() };
        lines.push(format!("  {name}  {found}"));
    }
    lines
}

/// JS: printInstallDetections(projectRoot, detections)
fn print_install_detections(sys: &Sys, prompt: &Prompt, io: &mut Io, project_root: &str, detections: &[Detection]) {
    for line in format_install_detection_lines(sys, prompt, project_root, detections, prompt.interactive()) {
        out(io, &line);
    }
    out(io, "");
}

/// JS: providerPromptOptions()
fn provider_prompt_options() -> Vec<(&'static str, &'static str, CheckboxOption)> {
    PROVIDER_INPUT_ORDER
        .iter()
        .map(|input| {
            let (provider, label) = harness_display_name(input).expect("every picker input has a PROVIDER_DISPLAY row");
            let label = label.to_string();
            let hint = format!("({provider}/{})", skills_dir_name(provider));
            let search_text = format!("{label} {input} {provider} {hint}");
            (*input, provider, CheckboxOption { label, hint: Some(hint), search_text })
        })
        .collect()
}

/// JS: promptForProviders(defaultProviders)
fn prompt_for_providers(prompt: &mut Prompt, io: &mut Io, defaults: &[&Detection]) -> R<Vec<&'static str>> {
    if prompt.interactive() {
        let options = provider_prompt_options();
        let selected: Vec<usize> = options
            .iter()
            .enumerate()
            .filter(|(_, (harness, _, _))| defaults.iter().any(|d| d.harness == *harness))
            .map(|(i, _)| i)
            .collect();
        let boxes: Vec<CheckboxOption> = options
            .iter()
            .map(|(_, _, o)| CheckboxOption { label: o.label.clone(), hint: o.hint.clone(), search_text: o.search_text.clone() })
            .collect();
        let chosen = prompt.checkbox(io, "Select harnesses", &boxes, &selected)?;
        let mut providers: Vec<&'static str> = Vec::new();
        for i in chosen {
            if !providers.contains(&options[i].1) {
                providers.push(options[i].1);
            }
        }
        return Ok(providers);
    }
    let choices = PROVIDER_INPUT_ORDER.join(", ");
    let suffix = if !defaults.is_empty() {
        format!(" [blank keeps {}]", unique_harnesses(defaults).join(", "))
    } else {
        String::new()
    };
    loop {
        let answer = prompt.ask(io, &format!("Select harnesses (comma-separated: {choices}){suffix}: "))?;
        if answer.is_empty() && !defaults.is_empty() {
            return Ok(unique_providers(defaults));
        }
        let (providers, invalid) = parse_provider_list(&answer);
        if !providers.is_empty() && invalid.is_empty() {
            return Ok(providers);
        }
        // No terminal and no more answers (an agent's shell, a script, CI): asking again would loop forever.
        if prompt.stdin_exhausted() {
            return Err(Flow::Throw(
                "No harness chosen and no more input to read. Run npx impeccable install -y, or name them with --providers=claude,codex.".into(),
            ));
        }
        if !invalid.is_empty() {
            out(io, &format!("Unknown provider(s): {}", invalid.join(", ")));
            continue;
        }
        out(io, "Choose at least one provider.");
    }
}

#[derive(PartialEq, Eq)]
enum DetectedMode {
    Detected,
    Add,
}

/// JS: promptDetectedInstallMode(detectedProviders)
fn prompt_detected_install_mode(prompt: &mut Prompt, io: &mut Io, detected: &[&Detection]) -> R<DetectedMode> {
    let detected_names = unique_harnesses(detected).join(", ");
    if prompt.interactive() {
        let options = [
            RadioOption { label: "Detected only".to_string(), hint: Some(format!("({detected_names})")) },
            RadioOption { label: "Customize...".to_string(), hint: None },
        ];
        let index = prompt.radio(io, "Install for detected harnesses only, or add more?", &options, 0)?;
        return Ok(if index == 0 { DetectedMode::Detected } else { DetectedMode::Add });
    }
    loop {
        let answer = prompt.ask(io, &format!("Install target: [1] Detected only ({detected_names})  [2] Customize [1]: "))?;
        if answer.is_empty() || ["1", "detected", "detected only", "only", "d"].contains(&answer.as_str()) {
            return Ok(DetectedMode::Detected);
        }
        if ["2", "customize", "customise", "add", "add more", "more", "a", "n", "no"].contains(&answer.as_str()) {
            return Ok(DetectedMode::Add);
        }
        out(io, "Choose 1 for detected only, or 2 to customize.");
    }
}

struct ProviderChoice {
    targets: Vec<&'static str>,
    detections: Vec<Detection>,
    /// The user named these targets (`--providers` or a picker), so a target with no install is installed fresh even when another harness already has one.
    explicit: bool,
}

/// JS: chooseInstallProviders(projectRoot, providersValue, {yes}). A thrown
/// `Error` surfaces as `Err(Flow::Throw)`.
fn choose_install_providers(sys: &Sys, prompt: &mut Prompt, io: &mut Io, project_root: &str, providers_value: Option<&str>, yes: bool) -> R<ProviderChoice> {
    let detections = sys.collect_install_detections(project_root);
    if let Some(value) = providers_value {
        let (providers, invalid) = parse_provider_list(value);
        if !invalid.is_empty() {
            return Err(Flow::Throw(format!("Unknown provider(s): {}", invalid.join(", "))));
        }
        return Ok(ProviderChoice { targets: providers, detections, explicit: true });
    }
    if yes {
        return Ok(ProviderChoice { targets: sys.resolve_install_targets(project_root, None), detections, explicit: false });
    }
    print_install_detections(sys, prompt, io, project_root, &detections);
    let defaults = default_detections(&detections);
    if defaults.is_empty() {
        let targets = prompt_for_providers(prompt, io, &[])?;
        return Ok(ProviderChoice { targets, detections, explicit: true });
    }
    let mode = prompt_detected_install_mode(prompt, io, &defaults)?;
    let targets = if mode == DetectedMode::Add { prompt_for_providers(prompt, io, &defaults)? } else { unique_providers(&defaults) };
    Ok(ProviderChoice { targets, detections, explicit: mode == DetectedMode::Add })
}

/// JS: chooseInstallScope(projectRoot, targets, detections, {yes, scopeValue})
fn choose_install_scope(sys: &Sys, prompt: &mut Prompt, io: &mut Io, project_root: &str, targets: &[&'static str], detections: &[Detection], yes: bool, scope_value: Option<&str>) -> R<Scope> {
    let explicit = scope_value.and_then(normalize_install_scope);
    if let Some(v) = scope_value {
        if explicit.is_none() {
            return Err(Flow::Throw(format!("Unknown install scope: {v}. Use --scope=project or --scope=global.")));
        }
    }
    // User-only providers (Muse) have no project skills folder: Muse reads
    // ~/workspace/custom-skills only, so a project destination can never be
    // read back. When Muse is among the targets its copy still lands in the
    // global dir (see copy_provider_skills); when it is the only target the
    // install as a whole is global, and an explicit project scope is an
    // error rather than a silent install into <project>/workspace/skills.
    let muse_only = !targets.is_empty() && targets.iter().all(|t| is_user_only_provider(t));
    if muse_only {
        if explicit == Some(Scope::Project) {
            return Err(Flow::Throw(
                "Muse is a global-only harness: it reads skills from ~/workspace/custom-skills, so --scope=project has nowhere valid to install. Re-run with --scope=global.".to_string(),
            ));
        }
        return Ok(Scope::User);
    }
    if targets.iter().any(|t| is_user_only_provider(t)) && explicit == Some(Scope::Project) {
        out(io, "Note: Muse is global-only; its skill installs into ~/workspace/custom-skills regardless of the project scope chosen for the other harnesses.");
    }
    if let Some(s) = explicit {
        return Ok(s);
    }
    if yes {
        return Ok(Scope::Project);
    }
    let fallback = default_install_scope(detections, targets);
    if prompt.interactive() {
        let options = [
            RadioOption { label: "Project".to_string(), hint: Some(format!("({})", sys.format_path_for_display(project_root))) },
            RadioOption { label: "Global".to_string(), hint: Some(format!("({})", sys.format_path_for_display(&sys.home))) },
        ];
        let index = prompt.radio(io, "Install location", &options, if fallback == Scope::User { 1 } else { 0 })?;
        return Ok(if index == 1 { Scope::User } else { Scope::Project });
    }
    let fallback_label = if fallback == Scope::User { "global" } else { fallback.as_str() };
    let answer = prompt.ask(
        io,
        &format!(
            "Install location: project ({}) or global ({})? [{fallback_label}] ",
            sys.format_path_for_display(project_root),
            sys.format_path_for_display(&sys.home)
        ),
    )?;
    if answer.is_empty() {
        return Ok(fallback);
    }
    match normalize_install_scope(&answer) {
        Some(s) => Ok(s),
        None => {
            out(io, &format!("Unknown install location \"{answer}\", using {}.", fallback.as_str()));
            Ok(fallback)
        }
    }
}

struct InstallPlan {
    targets: Vec<&'static str>,
    scope: Scope,
    install_root: String,
    hook_root: String,
    explicit: bool,
}

/// JS: chooseInstallPlan(projectRoot, flags, {yes})
fn choose_install_plan(sys: &Sys, prompt: &mut Prompt, io: &mut Io, project_root: &str, flags: &[String], yes: bool) -> R<InstallPlan> {
    let providers_value = get_flag_value(flags, "--providers");
    let scope_value = get_install_scope_value(flags);
    let choice = choose_install_providers(sys, prompt, io, project_root, providers_value, yes)?;
    if choice.targets.is_empty() {
        return Err(Flow::Throw("Could not determine a target harness folder.".to_string()));
    }
    let scope = choose_install_scope(sys, prompt, io, project_root, &choice.targets, &choice.detections, yes, scope_value.as_deref())?;
    let install_root = if scope == Scope::User { sys.home.clone() } else { project_root.to_string() };
    // Said before anything is written, -y included: a run from the wrong folder sees it in time (REN-2886).
    let shown = sys.format_path_for_display(&install_root);
    let what = if scope == Scope::User { "for all your projects (global)" } else { "for this project only" };
    if !has_flag(flags, "--dry-run") {
        out(io, &format!("Installing {what}, in {shown}."));
    }
    Ok(InstallPlan { targets: choice.targets, scope, install_root, hook_root: project_root.to_string(), explicit: choice.explicit })
}

/// Prints the hook manifest paths written this run, plus the one step
/// Hermes leaves to the user (#1178) whenever its hook was wanted and the
/// plugin is installed but not enabled, so a repeat install that writes
/// nothing still says it and a bundle without the plugin never does.
fn report_hook_targets(sys: &Sys, io: &mut Io, written: &[String], wanted: &[&'static str]) {
    if !written.is_empty() {
        out(io, &format!("Installed hooks into: {}", hook_paths_line(sys, written)));
    }
    if wanted.contains(&".hermes") && hook_manifest::hermes_plugin_installed(sys) && !hook_manifest::hermes_plugin_enabled(sys) {
        out(io, "Enable the Hermes plugin once: hermes plugins enable impeccable-design-hook (a running gateway reloads it; otherwise restart Hermes).");
    }
}

/// JS: decideHookInstall(root, targets, {yes}). `user_scope`: the hooks
/// already in place are looked up where a global install writes them.
fn decide_hook_install(sys: &Sys, prompt: &mut Prompt, io: &mut Io, root: &str, targets: &[&'static str], yes: bool, user_scope: bool, persist_consent: bool) -> R<bool> {
    if targets.is_empty() {
        return Ok(false);
    }
    if user_scope {
        // A global hook lands in the agents' user settings, outside any project. Only a yes to
        // that counts: `-y` from the person, or an answer at the terminal now. A project's earlier
        // consent, or a hook an older version put there, never stands in for it, and a run
        // nobody is watching leaves the user settings as they are. A "no" always counts.
        if hook_manifest::get_hook_consent(root).as_deref() == Some("declined") {
            return Ok(false);
        }
        if yes {
            return Ok(true);
        }
        if !prompt.stdin_tty {
            io.out(USER_HOOK_SKIPPED);
            return Ok(false);
        }
        io.out(USER_HOOK_EXPLAINER);
        let ans = prompt.ask(io, "Install the design hook in your agents' user settings? (Y/n) ")?;
        return Ok(!(ans == "n" || ans == "no"));
    }
    match hook_manifest::get_hook_consent(root).as_deref() {
        Some("declined") => return Ok(false),
        Some("accepted") => return Ok(true),
        _ => {}
    }
    let installed = |p: &&'static str| {
        if user_scope {
            let manifest_root = if *p == ".claude" { sys.home.as_str() } else { root };
            hook_installed_for_provider_at_scope(sys, manifest_root, p, true)
        } else {
            hook_installed_for_provider(sys, root, p)
        }
    };
    if targets.iter().all(installed) {
        return Ok(true);
    }
    if yes {
        return Ok(true);
    }
    if !prompt.stdin_tty {
        return Ok(true);
    }
    io.out(HOOK_EXPLAINER);
    let ans = prompt.ask(io, "Install the design hook? (Y/n) ")?;
    let accepted = !(ans == "n" || ans == "no");
    if persist_consent {
        hook_manifest::set_hook_consent(root, if accepted { "accepted" } else { "declined" }).map_err(Flow::Throw)?;
    }
    Ok(accepted)
}

/// The explainer for a global install: its hook goes in the agents' user settings.
const USER_HOOK_EXPLAINER: &str = "\nImpeccable can install a design hook for all your projects. It checks UI files\nafter your agent edits them and feeds the findings back to the agent. It is\nwritten into your agents' user settings (such as ~/.claude/settings.json),\noutside this project. Change it later with /impeccable hooks on|off.\n";

/// What a global install without a terminal or `-y` says instead of writing user settings.
const USER_HOOK_SKIPPED: &str = "\nSkipped the design hook: for all your projects it is written into your agents'\nuser settings, outside this project, so it waits for a yes. Run this install at a\nterminal, or add -y to accept it.\n";

/// Update's hook self-heal (triage E8, and the retired Cursor gate): repairs
/// the manifests at `hook_root` against the skill at `skill_root`. In user
/// scope those differ (project manifests, home skill), and the home manifests
/// are repaired as well, since that is where a global install writes the
/// Cursor and Codex hooks (#1190). They are repaired, never pruned: a
/// home manifest is global, so removing its entry would drop the hook from
/// every other project. A stale project copy is pruned only once the home
/// hook is written (`prune_duplicate_home_hooks`); until then a home and a
/// project hook firing for one edit is settled inside the hook (`hook_claim`).
fn repair_update_hook_manifests(sys: &crate::providers::Sys, hook_root: &str, skill_root: &str, providers: &[&'static str]) -> Result<(), String> {
    hook_manifest::repair_stale_hook_manifests(sys, hook_root, providers, Some(skill_root))?;
    if hook_root != skill_root {
        hook_manifest::repair_stale_hook_manifests(sys, skill_root, providers, None)?;
    }
    Ok(())
}

/// An Impeccable skill under `<root>/.codex/skills`, which `update` never
/// refreshes: `.codex/skills` is not an install target. Codex reads repository
/// skills from `.agents/skills` only (its loader joins that onto each directory
/// from the project root to the cwd), and the user-level install Impeccable
/// maintains is `~/.agents/skills`, so a copy there (an unzipped bundle, a
/// hand copy) stays at the version it was. `managed` holds the real paths of
/// the skills dirs this run updates: an entry that resolves into one of them
/// (the entry linked, or `.codex/skills` itself linked), or to the same place
/// as its namesake there (both linked onto one checkout), is that install,
/// not a copy, and is skipped without hiding a copy beside it. Returns the
/// first copy's name.
fn unmanaged_codex_skill(root: &str, managed: &[String]) -> Option<String> {
    let skills_dir = util::jsp::join(&[root, ".codex", "skills"]);
    util::read_dir_names(&skills_dir)?.into_iter().find(|n| {
        if !is_impeccable_skill_name(n) || !is_skill_dir(&skills_dir, n) {
            return false;
        }
        let skill_dir = util::jsp::join(&[&skills_dir, n]);
        let real = util::realpath(&skill_dir).unwrap_or(skill_dir);
        let parent = util::jsp::dirname(&real);
        !managed.iter().any(|m| {
            let twin = util::jsp::join(&[m, n]);
            *m == parent || util::realpath(&twin).unwrap_or(twin) == real
        })
    })
}

/// Says so when `root` carries such a copy, so a run that reports the install
/// as current or absent does not leave it sitting there unexplained (#1391).
/// `has_agents`: the `.agents` install at this root is the one being updated,
/// so the copy is a leftover; otherwise the install Codex reads is still to
/// be made.
fn note_unmanaged_codex_skill(sys: &Sys, io: &mut Io, root: &str, user: bool, has_agents: bool, managed: &[String]) {
    let Some(name) = unmanaged_codex_skill(root, managed) else { return };
    let shown = if user { format!("{}/.codex/skills/{name}", sys.format_path_for_display(root)) } else { format!(".codex/skills/{name}") };
    let reads = if user {
        "the user-level install Impeccable maintains is ~/.agents/skills/impeccable"
    } else {
        "Codex reads repository skills from .agents/skills, so that copy is never loaded"
    };
    let install = if user { "`npx impeccable install --providers=codex --scope=global`" } else { "`npx impeccable install --providers=codex`" };
    let tail = if user { " so Codex loads one copy" } else { "" };
    let step = if has_agents {
        format!("Delete {shown}{tail}")
    } else {
        format!("Run {install} to install it there, then delete {shown}{tail}")
    };
    out(io, &format!("Found an Impeccable skill at {shown}, which update does not manage: {reads}. {step}."));
}

/// Ends an update with the doctor pass over the project: the skill just
/// refreshed may read PRODUCT.md, DESIGN.md and the config differently from
/// the version that wrote them. A report only; update repairs nothing in it.
/// The fixes it names are the agent's to offer, so a run that installed a new
/// version ends by sending the user to the `doctor` command there.
fn report_doctor(sys: &Sys, io: &mut Io, root: &str, providers: &[&'static str], scope: Option<Scope>, updated: bool) {
    let skill_dirs: Vec<String> =
        sys.deduplicate_providers(root, providers, scope).into_iter().map(|(_, dir)| util::jsp::join(&[&dir, "impeccable"])).collect();
    let cwd = io.cwd.to_string_lossy().into_owned();
    if let Some((report, command)) = impeccable_context::doctor::report_for_skills(&skill_dirs, &cwd, &io.env) {
        out(io, &format!("\n{}", report.trim_end()));
        if updated {
            out(io, &format!("\nNext step: run {command} doctor in your coding agent. It checks this project's setup against the version you just installed and offers the fixes."));
        }
    }
}

// ─── link ────────────────────────────────────────────────────────────────────

/// JS: link(flags)
fn link(flags: &[String], io: &mut Io) -> R<()> {
    let (sys, mut prompt) = ctx(io);
    let force = has_flag(flags, "--force");
    let yes = has_flag(flags, "-y") || has_flag(flags, "--yes");
    let source_value = get_flag_value(flags, "--source");
    let providers_value = get_flag_value(flags, "--providers");
    let root = sys.find_project_root();

    let source = match bundle::resolve_link_source(source_value, &root) {
        Ok(s) => s,
        Err(e) => {
            err(io, &e);
            return Err(Flow::Exit(1));
        }
    };
    let targets = sys.resolve_install_targets(&root, providers_value);
    if targets.is_empty() {
        err(io, "Could not determine a target harness folder.");
        err(io, "Pass one explicitly, e.g. --providers=claude,cursor");
        return Err(Flow::Exit(1));
    }
    if !yes {
        out(io, &format!("Source checkout: {}", source.checkout_root));
        out(io, &format!("Target harness folder(s): {}", targets.join(", ")));
        let ans = prompt.ask(io, &format!("Link impeccable skills into {} folder(s)? (Y/n) ", targets.len()))?;
        if ans == "n" || ans == "no" {
            out(io, "Aborted. Re-run with --providers=<names> to choose explicitly (e.g. --providers=claude,cursor).");
            return Err(Flow::Exit(0));
        }
    }
    let result = bundle::link_provider_skills(&sys, io, &source.bundle_root, &root, &targets, force).map_err(Flow::Throw)?;
    // Linked installs are excluded from install/update refreshes (overwriting
    // a symlink would destroy the link), so this is the only path that can
    // deliver the OpenCode command bridge to them. A copy, not a symlink: the
    // bridge is static and OpenCode scans the real commands dir. No-ops when
    // the source checkout has no built commands (#483).
    bundle::copy_provider_commands(&sys, &source.bundle_root, &root, &targets, Some(Scope::Project));
    if result.linked == 0 && result.already == 0 {
        if result.skipped > 0 {
            err(io, "Nothing was linked because matching skill folders already exist.");
            err(io, "Existing skills were left untouched. Re-run with --force to replace them with links.");
        } else {
            err(io, &format!("Nothing was linked: {} had no variants for {}.", source.bundle_root, targets.join(", ")));
        }
        return Err(Flow::Exit(1));
    }
    // Linked skill dirs resolve into the source checkout; repair the
    // launcher/binary executable bit there too (through the symlink), so a
    // checkout whose copier dropped modes still runs.
    for provider in &targets {
        let skills_dir = if is_user_only_provider(provider) {
            // Muse links land in the global dir under home (see
            // link_provider_skills), not under the project root.
            sys.user_provider_skills_dir(&sys.home, provider)
        } else {
            util::jsp::join(&[&root, provider, skills_dir_name(provider)])
        };
        for skill in util::read_dir_names(&skills_dir).unwrap_or_default() {
            let dir = util::jsp::join(&[&skills_dir, &skill]);
            if util::is_dir(&dir) {
                crate::engine_binary::ensure_executable_scripts(&dir);
            }
        }
    }
    let mut parts = Vec::new();
    if result.linked > 0 {
        parts.push(format!("{} linked", result.linked));
    }
    if result.already > 0 {
        parts.push(format!("{} already linked", result.already));
    }
    if result.skipped > 0 {
        parts.push(format!("{} skipped", result.skipped));
    }
    out(io, &format!("Linked impeccable into: {} ({}).", targets.join(", "), parts.join(", ")));
    out(io, "Update with `git submodule update --remote` from your project root, then rerun this command if new skills are added.\n");
    Ok(())
}

// ─── install ─────────────────────────────────────────────────────────────────

struct PlanRow {
    provider: &'static str,
    path: String,
    action: &'static str,
    note: Option<&'static str>,
}

fn scope_label(scope: Scope) -> &'static str {
    match scope {
        Scope::Project => "project",
        Scope::User => "global",
    }
}

/// Host separators collapsed to `/`, trailing `/` dropped, so a Windows dest
/// from `jsp::join` still matches a root that kept a `/` from the caller.
fn posix_plan_path(p: &str) -> String {
    p.replace('\\', "/").trim_end_matches('/').to_string()
}

fn posix_plan_paths_equal(a: &str, b: &str) -> bool {
    if cfg!(windows) {
        a.eq_ignore_ascii_case(b)
    } else {
        a == b
    }
}

fn posix_plan_path_starts_with(path: &str, prefix: &str) -> bool {
    if cfg!(windows) {
        path.len() >= prefix.len() && path.as_bytes()[..prefix.len()].eq_ignore_ascii_case(prefix.as_bytes())
    } else {
        path.starts_with(prefix)
    }
}

/// Project-relative `/` path when `abs` is under one of `roots`. Global dests
/// under home stay relative to home the same way; dests outside every root
/// stay for `format_path_for_display`.
fn relative_plan_path(abs: &str, roots: &[&str]) -> Option<String> {
    let abs_posix = posix_plan_path(abs);
    for root in roots {
        let root_posix = posix_plan_path(root);
        if root_posix.is_empty() {
            continue;
        }
        if posix_plan_paths_equal(&abs_posix, &root_posix) {
            return Some(".".to_string());
        }
        let n = root_posix.len();
        if abs_posix.len() > n && posix_plan_path_starts_with(&abs_posix, &root_posix) && abs_posix.as_bytes()[n] == b'/' {
            return Some(abs_posix[n + 1..].to_string());
        }
    }
    None
}

fn display_plan_path(sys: &Sys, abs: &str, roots: &[&str]) -> String {
    relative_plan_path(abs, roots).unwrap_or_else(|| sys.format_path_for_display(abs))
}

fn provider_skill_dest(sys: &Sys, root: &str, provider: &str, scope: Option<Scope>) -> Option<String> {
    let candidates = sys.provider_skills_dir_candidates(root, provider, scope);
    for dir in &candidates {
        if let Some(entries) = util::read_dir_names(dir) {
            if let Some(name) = entries.iter().find(|e| is_impeccable_skill_name(e) && is_skill_dir(dir, e)) {
                return Some(util::jsp::join(&[dir, name]));
            }
        }
    }
    candidates.first().map(|dir| util::jsp::join(&[dir, "impeccable"]))
}

fn provider_has_impeccable(sys: &Sys, root: &str, provider: &str, scope: Option<Scope>) -> bool {
    sys.provider_skills_dir_candidates(root, provider, scope).iter().any(|skills_dir| {
        util::read_dir_names(skills_dir).is_some_and(|entries| {
            entries.iter().any(|e| is_impeccable_skill_name(e) && is_skill_dir(skills_dir, e))
        })
    })
}

fn print_plan_row(io: &mut Io, row: &PlanRow) {
    let line = match row.note {
        Some(note) => format!("  {} {}  ({note})", pad_end(row.action, 6), row.path),
        None => format!("  {} {}", pad_end(row.action, 6), row.path),
    };
    out(io, &line);
}

/// Classify dests and print the plan. Writes nothing: no bundle fetch, no
/// copies, no channel save (handled by the caller), no plugin trees.
fn emit_install_dry_run(
    sys: &Sys,
    prompt: &mut Prompt,
    io: &mut Io,
    flags: &[String],
    plan: &InstallPlan,
    force: bool,
    hooks_yes: bool,
    install_hooks: bool,
    home_project: bool,
) -> R<()> {
    let InstallPlan { targets, scope, install_root, hook_root, explicit } = plan;
    let scope_opt = Some(*scope);
    let user_scope = *scope == Scope::User;
    let existing = sys.is_already_installed(install_root, scope_opt);
    let will_copy_missing = force || *explicit || existing.is_none();
    let roots = [install_root.as_str(), hook_root.as_str()];

    let mut skills: Vec<PlanRow> = Vec::new();
    for provider in targets {
        let Some(dest) = provider_skill_dest(sys, install_root, provider, scope_opt) else {
            continue;
        };
        let has_skill = provider_has_impeccable(sys, install_root, provider, scope_opt);
        let action = if has_skill {
            if force { "replace" } else { "skip" }
        } else if will_copy_missing {
            "copy"
        } else {
            "skip"
        };
        skills.push(PlanRow {
            provider,
            path: display_plan_path(sys, &dest, &roots),
            action,
            note: None,
        });
    }

    let want_hooks = install_hooks
        && decide_hook_install(
            sys,
            prompt,
            io,
            hook_root,
            targets,
            hooks_yes,
            user_scope || home_project || targets.contains(&".hermes"),
            false,
        )?;

    let mut hooks: Vec<PlanRow> = Vec::new();
    if want_hooks {
        for provider in targets {
            let dests = planned_hook_dests(sys, hook_root, install_root, provider, user_scope);
            if dests.is_empty() {
                continue;
            }
            let manifest_root = if user_scope && matches!(*provider, ".claude" | ".agent") {
                install_root.as_str()
            } else {
                hook_root.as_str()
            };
            let installed = hook_installed_for_provider_at_scope(sys, manifest_root, provider, user_scope);
            let action = if installed {
                if force { "replace" } else { "skip" }
            } else {
                "write"
            };
            let note = if action == "skip" { Some("already wired") } else { None };
            for dest in dests {
                hooks.push(PlanRow {
                    provider,
                    path: display_plan_path(sys, &dest, &roots),
                    action,
                    note,
                });
            }
        }
    }

    let would_download = skills.iter().any(|r| r.action != "skip") || hooks.iter().any(|r| r.action != "skip");

    if has_flag(flags, "--json") {
        let body = json!({
            "dryRun": true,
            "scope": scope_label(*scope),
            "installRoot": install_root,
            "providers": targets.iter().map(|p| provider_input_name(p)).collect::<Vec<_>>(),
            "skills": skills.iter().map(|r| json!({
                "provider": provider_input_name(r.provider),
                "path": r.path,
                "action": r.action,
            })).collect::<Vec<_>>(),
            "hooks": hooks.iter().map(|r| json!({
                "provider": provider_input_name(r.provider),
                "path": r.path,
                "action": r.action,
            })).collect::<Vec<_>>(),
            "hooksEnabled": want_hooks,
            "wouldDownload": would_download,
        });
        out(io, &util::json_pretty(&body));
        return Ok(());
    }

    out(io, "Dry run: nothing will be written.");
    out(io, "");
    out(io, &format!("Scope:  {}", scope_label(*scope)));
    out(io, &format!("Root:   {}", sys.format_path_for_display(install_root)));
    out(io, "");
    let skills_heading = if !skills.is_empty() && skills.iter().all(|r| r.action == "skip") {
        "Skills already present:"
    } else {
        "Skills:"
    };
    out(io, skills_heading);
    for row in &skills {
        print_plan_row(io, row);
    }
    if want_hooks && !hooks.is_empty() {
        out(io, "");
        out(io, "Hooks:");
        for row in &hooks {
            print_plan_row(io, row);
        }
    }
    out(io, "");
    if would_download {
        out(io, "Would download the skill bundle.");
    } else {
        out(io, "Would not download the skill bundle.");
    }
    out(io, "");
    if would_download {
        out(io, "Re-run without --dry-run to install.");
    } else {
        out(io, "Re-run with --force to reinstall, or omit --dry-run to apply.");
    }
    Ok(())
}

/// Sentinel for the JS `process.exit(1)` inside install's already-installed
/// `try` block (an exit, not an error, so no "Install check failed" line).
const EXIT_1: &str = "\u{0}exit1";

/// JS: install(flags)
/// Whether the skills are in place here, in this project or globally, so `login`
/// installs first (as `install -y` does) only when they're missing. Decided on a
/// silent copy of `io`: the plan's notes are install's to print, not login's. A
/// machine with no agent to install into counts as installed: login still signs in.
pub fn installed(io: &Io) -> bool {
    let (mut quiet, _) = Io::captured("", io.cwd.clone(), io.env.clone());
    let (sys, mut prompt) = ctx(&quiet);
    let project_root = sys.find_project_root();
    match choose_install_plan(&sys, &mut prompt, &mut quiet, &project_root, &[], true) {
        // A global install counts as well as the project one `-y` would write.
        Ok(plan) => sys.is_already_installed(&plan.install_root, Some(plan.scope)).is_some()
            || sys.is_already_installed(&sys.home, Some(Scope::User)).is_some(),
        Err(_) => true,
    }
}

fn install(flags: &[String], io: &mut Io) -> R<()> {
    let (mut sys, mut prompt) = ctx(io);
    apply_channel_flag(&mut sys, flags, io, !has_flag(flags, "--dry-run"))?;
    let force = has_flag(flags, "--force");
    let yes = has_flag(flags, "-y") || has_flag(flags, "--yes");
    // `--ask-user-hooks` (login's own install): yes to everything but the hooks in the agents'
    // user settings, on the fresh path and the already-installed one alike.
    let hooks_yes = yes && !has_flag(flags, "--ask-user-hooks");
    let install_hooks = !has_flag(flags, "--no-hooks");
    let project_root = sys.find_project_root();
    // A "project" at the home folder is the agents' user settings, and Hermes keeps its plugin in
    // its user home even on a project install: either way the hook is asked for as a global one
    // is, never written by a run nobody is watching.
    let home_project = std::fs::canonicalize(&project_root).ok().is_some_and(|p| std::fs::canonicalize(&sys.home).ok().is_some_and(|h| h == p));
    if !yes {
        print_install_intro(&prompt, io);
    }
    let plan = match choose_install_plan(&sys, &mut prompt, io, &project_root, flags, yes) {
        Ok(p) => p,
        Err(Flow::Throw(msg)) => {
            err(io, &msg);
            err(io, "Pass providers explicitly, e.g. --providers=claude,cursor");
            return Err(Flow::Exit(1));
        }
        Err(other) => return Err(other),
    };
    if has_flag(flags, "--dry-run") {
        return emit_install_dry_run(&sys, &mut prompt, io, flags, &plan, force, hooks_yes, install_hooks, home_project);
    }
    let InstallPlan { targets, scope, install_root, hook_root, explicit } = plan;
    let scope_opt = Some(scope);
    let existing = sys.is_already_installed(&install_root, scope_opt);
    let installed_targets: Vec<&'static str> = if existing.is_some() {
        sys.find_installed_providers(&install_root, scope_opt)
    } else {
        Vec::new()
    };
    let missing_selected_targets: Vec<&'static str> = if existing.is_some() && !force && explicit {
        targets.iter().copied().filter(|p| !installed_targets.contains(p)).collect()
    } else {
        Vec::new()
    };

    if let (Some(existing), true) = (existing, !force && missing_selected_targets.len() < targets.len()) {
        out(io, &format!("Impeccable skills are already installed (found in {existing}/)."));
        let selected_installed: Vec<&'static str> = targets.iter().copied().filter(|p| installed_targets.contains(p)).collect();
        let linked_targets = sys.find_linked_providers(&install_root, &selected_installed, scope_opt);
        let copy_targets: Vec<&'static str> = selected_installed.iter().copied().filter(|p| !linked_targets.contains(p)).collect();
        let hook_targets: Vec<&'static str> = selected_installed.iter().chain(missing_selected_targets.iter()).copied().collect();
        let want_hooks = install_hooks && decide_hook_install(&sys, &mut prompt, io, &hook_root, &hook_targets, hooks_yes, scope == Scope::User || home_project || hook_targets.contains(&".hermes"), true)?;
        let mut bundle_dir: Option<String> = None;
        let outcome: Result<(), String> = (|| {
            if !linked_targets.is_empty() {
                out(io, &format!("Linked skills found in: {}", linked_targets.join(", ")));
                out(io, "Update the source checkout with `git submodule update --remote`, then rerun `npx impeccable link --source=.impeccable` if new skills are added.");
                if !copy_targets.is_empty() {
                    out(io, &format!("Continuing with copied installs in: {}\n", copy_targets.join(", ")));
                }
            }
            let mut updated = 0usize;
            let missing_hook_targets: Vec<&'static str> = if want_hooks {
                hook_targets
                    .iter()
                    .copied()
                    .filter(|p| {
                        let manifest_root = if scope == Scope::User && matches!(*p, ".claude" | ".agent") { &install_root } else { &hook_root };
                        !hook_installed_for_provider_at_scope(&sys, manifest_root, p, scope == Scope::User)
                    })
                    .collect()
            } else {
                Vec::new()
            };
            let mut update_check_skipped = false;
            if !copy_targets.is_empty() || !missing_hook_targets.is_empty() || !missing_selected_targets.is_empty() {
                match bundle::download_and_extract_bundle(&sys) {
                    Ok(dir) => bundle_dir = Some(dir),
                    Err(e) => {
                        if e.is_fatal_over_existing_install()
                            || !missing_hook_targets.is_empty() || !missing_selected_targets.is_empty() {
                            return Err(e.into());
                        }
                        update_check_skipped = true;
                        out(io, &format!("Could not check for skill updates: {}", e.summary()));
                    }
                }
            }
            let bdir = bundle_dir.clone().unwrap_or_default();

            if !update_check_skipped && !copy_targets.is_empty() && !bundle::is_up_to_date(&sys, &install_root, &copy_targets, &bdir, scope_opt, scope_opt)? {
                sys.migrate_unprefix_impeccable(&install_root, scope_opt, PROVIDER_DIRS);
                let refreshed = bundle::refresh_provider_skills(&sys, &bdir, &install_root, &copy_targets, scope_opt)?;
                updated = refreshed.len();
                let agents = bundle::copy_provider_agents(&sys, &bdir, &install_root, &copy_targets, scope_opt)?;
                bundle::report_provider_agents(&sys, io, &agents);
                bundle::copy_provider_commands(&sys, &bdir, &install_root, &copy_targets, scope_opt);
                let v = sys.get_skills_version(&install_root, scope_opt);
                out(io, &format!("Updated {updated} skill(s){}.", to_version_suffix(&v)));
                install_engine_binaries(&sys, io, &refreshed);
            }

            let mut fresh_written = 0usize;
            if !update_check_skipped && !missing_selected_targets.is_empty() {
                let copied = bundle::copy_provider_skills(&sys, &bdir, &install_root, &missing_selected_targets, scope_opt)?;
                fresh_written = copied.written.len();
                // A preserved linked install is satisfied, not a missing
                // bundle variant: only an empty result on both sides means
                // the bundle had nothing for these targets.
                if copied.written.is_empty() && copied.preserved_links.is_empty() {
                    err(io, &format!("Nothing was installed: the bundle had no variants for {}.", missing_selected_targets.join(", ")));
                    return Err(EXIT_1.to_string());
                }
                if !copied.written.is_empty() {
                    out(io, &format!(
                        "Installed impeccable into: {} ({})",
                        missing_selected_targets.join(", "),
                        if scope == Scope::User { "global" } else { "project" }
                    ));
                }
                if !copied.preserved_links.is_empty() {
                    out(io, "A linked install is already in place and was left unchanged.");
                }
                install_engine_binaries(&sys, io, &copied.written);
                let agents = bundle::copy_provider_agents(&sys, &bdir, &install_root, &missing_selected_targets, scope_opt)?;
                bundle::report_provider_agents(&sys, io, &agents);
                bundle::copy_provider_commands(&sys, &bdir, &install_root, &missing_selected_targets, scope_opt);
            }

            let written_hook_targets = if !missing_hook_targets.is_empty() {
                copy_provider_hooks(&sys, &bdir, &hook_root, &missing_hook_targets, false, Some(&install_root), None, scope_opt)?
            } else {
                Vec::new()
            };
            report_hook_targets(&sys, io, &written_hook_targets, if want_hooks { &hook_targets } else { &[] });
            // Self-heal any pre-launcher (`node .../hook.mjs`) manifest left by a
            // v3 install into a present provider dir (triage E8). Independent of
            // hook consent: it repairs an existing hook rather than adding one.
            // It runs before the duplicate cleanup below, as `update` does, so a
            // stale project manifest it retargets at the home skill is then
            // pruned rather than left as a second home hook.
            // Not where the person just held back the hook in their agents' user settings: a
            // repair there could bring a dead hook back to life without their yes.
            let user_settings = scope == Scope::User || home_project || hook_targets.contains(&".hermes");
            if want_hooks || !user_settings {
                hook_manifest::repair_stale_hook_manifests(&sys, &hook_root, &hook_targets, Some(&install_root))?;
            }
            // A repeat user-scope install whose user hook is already current
            // never sends Claude through copy_provider_hooks, so the
            // duplicate-hook cleanup that function ends with runs here as well.
            // A legacy or dangling user hook is not current: it was rewritten
            // above, and the cleanup itself re-checks before pruning.
            if want_hooks && scope == Scope::User && hook_targets.contains(&".claude") {
                hook_manifest::prune_duplicate_claude_hooks(&sys, &install_root, &hook_root)?;
            }
            if want_hooks && scope == Scope::User && hook_targets.contains(&".agent") {
                hook_manifest::prune_dead_project_antigravity_hook(&sys, &install_root, &hook_root)?;
            }
            // The same for Codex and Cursor, whose global hook is in
            // home (#1190): a project an older global install wrote a
            // manifest into loses only that stale copy.
            if want_hooks && scope == Scope::User {
                hook_manifest::prune_duplicate_home_hooks(&sys, &install_root, &hook_root, &hook_targets)?;
            }

            if update_check_skipped {
                out(io, "Existing skills were left unchanged.");
                out(io, "Run with --force to reinstall.\n");
            } else if updated == 0 && written_hook_targets.is_empty() && fresh_written == 0 {
                let v = sys.get_skills_version(&install_root, scope_opt);
                out(io, &format!("Skills are up to date{}.", version_suffix(&v)));
                out(io, "Run with --force to reinstall.\n");
            } else {
                out(io, "Done!\n");
            }
            name_global_copy(&sys, io, &install_root, scope, &targets);
            Ok(())
        })();
        if let Some(dir) = &bundle_dir {
            util::rm_rf(dir);
        }
        return match outcome {
            Ok(()) => Err(Flow::Exit(0)),
            Err(e) if e == EXIT_1 => Err(Flow::Exit(1)),
            Err(e) => {
                err(io, &format!("Install check failed: {}", util::with_write_denied_advice(&e)));
                Err(Flow::Exit(1))
            }
        };
    }

    if targets.is_empty() {
        err(io, "Could not determine a target harness folder.");
        err(io, "Pass one explicitly, e.g. --providers=.claude,.cursor");
        return Err(Flow::Exit(1));
    }

    let want_hooks = install_hooks && decide_hook_install(&sys, &mut prompt, io, &hook_root, &targets, hooks_yes, scope == Scope::User || home_project || targets.contains(&".hermes"), true)?;

    // A person at a terminal watches it download in place (impeccable_common::steps); anything else the plain line.
    let steps = impeccable_common::steps::Steps::new(io);
    let downloading = match &steps {
        Some(steps) => Some(steps.progress(io, "Downloading impeccable skills")),
        None => {
            out(io, "\nDownloading impeccable skills...");
            None
        }
    };
    let bundle_dir = match bundle::download_and_extract_bundle(&sys) {
        Ok(d) => d,
        Err(e) => {
            drop(downloading);
            err(io, &format!("Download failed: {e}"));
            return Err(Flow::Exit(1));
        }
    };

    sys.migrate_unprefix_impeccable(&install_root, scope_opt, PROVIDER_DIRS);

    let outcome: Result<(bundle::CopySkillsResult, Vec<bundle::AgentResult>, Vec<String>), String> = (|| {
        let copied = bundle::copy_provider_skills(&sys, &bundle_dir, &install_root, &targets, scope_opt)?;
        let agents = bundle::copy_provider_agents(&sys, &bundle_dir, &install_root, &targets, scope_opt)?;
        bundle::copy_provider_commands(&sys, &bundle_dir, &install_root, &targets, scope_opt);
        let hooks = if want_hooks {
            copy_provider_hooks(&sys, &bundle_dir, &hook_root, &targets, force, Some(&install_root), None, scope_opt)?
        } else {
            Vec::new()
        };
        Ok((copied, agents, hooks))
    })();
    let (copied, agent_results, hook_targets) = match outcome {
        Ok(v) => v,
        Err(e) => {
            util::rm_rf(&bundle_dir);
            drop(downloading);
            err(io, &format!("Install failed: {}", util::with_write_denied_advice(&e)));
            return Err(Flow::Exit(1));
        }
    };
    util::rm_rf(&bundle_dir);

    if copied.written.is_empty() && copied.preserved_links.is_empty() {
        drop(downloading);
        err(io, &format!("Nothing was installed: the bundle had no variants for {}.", targets.join(", ")));
        return Err(Flow::Exit(1));
    }
    if copied.written.is_empty() {
        drop(downloading);
    } else {
        let installed = format!("{} ({})", targets.join(", "), if scope == Scope::User { "global" } else { "project" });
        match (&steps, downloading) {
            (Some(steps), Some(downloading)) => downloading.done(steps, io, &format!("Installed impeccable into {installed}"), &[]),
            _ => out(io, &format!("Installed impeccable into: {installed}")),
        }
    }
    if !copied.preserved_links.is_empty() {
        out(io, "A linked install is already in place and was left unchanged.");
    }
    install_engine_binaries(&sys, io, &copied.written);
    bundle::report_provider_agents(&sys, io, &agent_results);
    report_hook_targets(&sys, io, &hook_targets, if want_hooks { &targets } else { &[] });
    name_global_copy(&sys, io, &install_root, scope, &targets);
    match &steps {
        Some(steps) => steps.done(io, "Done", &[NEXT]),
        None => out(io, &format!("\nDone! {NEXT}\n")),
    }
    Ok(())
}

/// A project install beside a different global copy for the same harness: it
/// loads both, and the older one can answer instead, so name the harness and
/// the command that updates its copy. A copy in another harness's folder is
/// one this harness never reads, so it is not named (#1784).
fn name_global_copy(sys: &Sys, io: &mut Io, root: &str, scope: Scope, targets: &[&'static str]) {
    for provider in targets {
        if let Some(line) = global_copy_line(
            scope == Scope::Project && !sys.is_home_dir(root),
            provider,
            sys.provider_skills_version(&sys.home, provider, Some(Scope::User)),
            sys.provider_skills_version(root, provider, Some(Scope::Project)),
        ) {
            out(io, &line);
        }
    }
}

fn global_copy_line(project: bool, provider: &str, global: Option<String>, here: Option<String>) -> Option<String> {
    let (global, here) = (global?, here?);
    (project && global != here).then(|| format!(
        "\n{} also has Impeccable {global} installed for all projects and may use it instead of {here}. Update it with: npx impeccable update --user --providers={} --yes",
        provider_display_name(provider),
        provider_input_name(provider)
    ))
}

// ─── update ──────────────────────────────────────────────────────────────────

/// JS: update(flags)
fn update(flags: &[String], io: &mut Io) -> R<()> {
    let (mut sys, mut prompt) = ctx(io);
    apply_channel_flag(&mut sys, flags, io, true)?;
    let yes = has_flag(flags, "-y") || has_flag(flags, "--yes");
    let force = has_flag(flags, "--force");
    let install_hooks = !has_flag(flags, "--no-hooks");
    let scope_value = get_install_scope_value(flags);
    let explicit_scope = scope_value.as_deref().and_then(normalize_install_scope);
    if let Some(v) = &scope_value {
        if explicit_scope.is_none() {
            err(io, &format!("Unknown update scope: {v}. Use --project or --user."));
            return Err(Flow::Exit(1));
        }
    }

    let only = match get_flag_value(flags, "--providers").map(parse_provider_list) {
        Some((_, invalid)) if !invalid.is_empty() => {
            err(io, &format!("Unknown provider(s): {}", invalid.join(", ")));
            return Err(Flow::Exit(1));
        }
        only => only.map(|(providers, _)| providers),
    };
    // A run scoped away from Codex says nothing about its `.codex/skills` copy:
    // the `.agents` install that note weighs it against is not in view.
    let codex_in_scope = only.as_ref().map_or(true, |o| o.contains(&".agents"));

    let project_root = sys.find_project_root();
    let home = sys.home.clone();

    let target = sys.resolve_update_target(&project_root, explicit_scope, only.as_deref());
    let Some(target) = target else {
        let home_rooted = sys.is_home_dir(&project_root);
        let mut removed_grok = false;
        if only.is_none() {
            if explicit_scope != Some(Scope::User) && !home_rooted {
                removed_grok |= hook_manifest::prune_retired_grok_install(&project_root).unwrap_or(false);
            }
            if explicit_scope != Some(Scope::Project) {
                removed_grok |= hook_manifest::prune_retired_grok_install(&home).unwrap_or(false);
            }
        }
        if removed_grok {
            out(io, "Removed retired .grok install (Grok Build TUI is no longer supported).");
            return Err(Flow::Exit(0));
        }
        match explicit_scope {
            Some(scope) => {
                let where_ = if scope == Scope::User {
                    format!("user level ({})", sys.format_path_for_display(&home))
                } else {
                    format!("this project ({project_root})")
                };
                out(io, &format!("No impeccable skill folders found at the {where_}."));
            }
            None => out(io, "No impeccable skill folders found in this project or at the user level."),
        }
        if codex_in_scope && explicit_scope != Some(Scope::User) && !home_rooted {
            note_unmanaged_codex_skill(&sys, io, &project_root, false, false, &[]);
        }
        if codex_in_scope && explicit_scope != Some(Scope::Project) {
            note_unmanaged_codex_skill(&sys, io, &home, true, false, &[]);
        }
        out(io, "Run `npx impeccable install` to install first.");
        return Err(Flow::Exit(1));
    };

    // An unscoped run that found no project install and fell back to the user
    // one: the project may still hold a `.codex/skills` copy, which is why
    // nothing was found there, so that root is checked as well.
    let fell_back_to_user = matches!(target, UpdateTarget::Resolved { scope: Some(Scope::User), .. }) && explicit_scope.is_none();
    let (root, scope, agent_scope, providers, scope_label) = match target {
        UpdateTarget::Resolved { root, scope, agent_scope, providers, scope_label } => (root, scope, agent_scope, providers, scope_label),
        UpdateTarget::Ambiguous { project_providers, user_providers } => {
            out(io, "Impeccable is installed both here and at the user level:");
            out(io, &format!("  project    {project_root}  ({})", project_providers.join(", ")));
            out(io, &format!("  user level {}  ({})", sys.format_path_for_display(&home), user_providers.join(", ")));
            let mut pick_user = false;
            if !yes && prompt.stdin_tty {
                let ans = prompt.ask(io, "Update which? [project]/user: ")?;
                pick_user = ["user", "u", "global", "home"].contains(&ans.as_str());
            } else {
                out(io, "Defaulting to the project. Re-run with --user to update the user-level install instead.");
            }
            if pick_user {
                (home.clone(), Some(Scope::User), Some(Scope::User), user_providers, "user level")
            } else {
                (project_root.clone(), Some(Scope::Project), Some(Scope::Project), project_providers, "project")
            }
        }
    };

    out(io, &format!("Updating the {scope_label} install: {} ({})", sys.format_path_for_display(&root), providers.join(", ")));
    let user_root = scope != Some(Scope::Project);
    let has_agents = providers.contains(&".agents");
    let managed: Vec<String> = sys
        .deduplicate_providers(&root, &providers, scope)
        .into_iter()
        .map(|(_, dir)| util::realpath(&dir).unwrap_or(dir))
        .collect();
    // Hook manifests follow install's placement: a user-scope install writes
    // the Claude, Codex and Cursor hooks under home and the rest
    // (Copilot, Gemini) into the project, against the home skill root
    // (`copy_provider_hooks` picks each destination). `hook_root` is that
    // project, where consent is read and the project manifests are repaired.
    let hook_root = if scope == Some(Scope::User) { project_root.clone() } else { root.clone() };
    let linked_providers = sys.find_linked_providers(&root, &providers, scope);
    let copy_providers: Vec<&'static str> = providers.iter().copied().filter(|p| !linked_providers.contains(p)).collect();

    if !linked_providers.is_empty() {
        out(io, &format!("Linked skills found in: {}", linked_providers.join(", ")));
        out(io, "Update the source checkout with `git submodule update --remote`, then rerun `npx impeccable link --source=.impeccable` if new skills are added.");
        if copy_providers.is_empty() {
            if only.is_none() {
                let cleanup: Result<bool, String> = (|| {
                    let mut removed = hook_manifest::prune_retired_grok_install(&root)?;
                    if hook_root != root {
                        removed |= hook_manifest::prune_retired_grok_install(&hook_root)?;
                    }
                    Ok(removed)
                })();
                match cleanup {
                    Ok(true) => out(io, "Removed retired .grok install (Grok Build TUI is no longer supported)."),
                    Ok(false) => {}
                    Err(e) => {
                        err(io, &format!("Update failed: {}", util::with_write_denied_advice(&e)));
                        return Err(Flow::Exit(1));
                    }
                }
            }
            return Err(Flow::Exit(0));
        }
        out(io, &format!("Continuing with copied installs in: {}\n", copy_providers.join(", ")));
    }

    out(io, "Checking for updates...");

    let tmp_dir = match bundle::download_and_extract_bundle(&sys) {
        Ok(d) => d,
        Err(e) => {
            err(io, &format!("Download failed: {e}"));
            return Err(Flow::Exit(1));
        }
    };

    let up_to_date = match bundle::is_up_to_date(&sys, &root, &copy_providers, &tmp_dir, scope, agent_scope) {
        Ok(v) => v,
        Err(e) => {
            // JS: an fs error inside isUpToDate is uncaught (main's catch).
            return Err(Flow::Throw(e));
        }
    };
    if up_to_date {
        let outcome: R<(Vec<String>, bool, bool)> = (|| {
            // Repair any stale pre-launcher (`node .../hook.mjs`) manifest a v3
            // install left behind, regardless of hook consent (triage E8).
            repair_update_hook_manifests(&sys, &hook_root, &root, &copy_providers).map_err(Flow::Throw)?;
            let want_hooks = install_hooks && decide_hook_install(&sys, &mut prompt, io, &hook_root, &copy_providers, yes, scope == Some(Scope::User), true)?;
            let hook_targets = if want_hooks {
                copy_provider_hooks(&sys, &tmp_dir, &hook_root, &copy_providers, force, Some(&root), Some(&project_root), scope).map_err(Flow::Throw)?
            } else {
                Vec::new()
            };
            let mut removed_grok = false;
            if only.is_none() {
                removed_grok |= hook_manifest::prune_retired_grok_install(&root).map_err(Flow::Throw)?;
                if hook_root != root {
                    removed_grok |= hook_manifest::prune_retired_grok_install(&hook_root).map_err(Flow::Throw)?;
                }
            }
            Ok((hook_targets, want_hooks, removed_grok))
        })();
        util::rm_rf(&tmp_dir);
        return match outcome {
            Ok((hook_targets, want_hooks, removed_grok)) => {
                let v = providers.iter().find_map(|p| sys.provider_skills_version(&root, p, scope));
                out(io, &format!("Skills are up to date{}.", version_suffix(&v)));
                if removed_grok {
                    out(io, "Removed retired .grok install (Grok Build TUI is no longer supported).");
                }
                report_hook_targets(&sys, io, &hook_targets, if want_hooks { &copy_providers } else { &[] });
                if codex_in_scope {
                    note_unmanaged_codex_skill(&sys, io, &root, user_root, has_agents, &managed);
                }
                if codex_in_scope && fell_back_to_user {
                    note_unmanaged_codex_skill(&sys, io, &project_root, false, false, &managed);
                }
                out(io, "Nothing else to do.");
                report_doctor(&sys, io, &root, &copy_providers, scope, false);
                Err(Flow::Exit(0))
            }
            Err(Flow::Throw(e)) => {
                err(io, &format!("Update failed: {}", util::with_write_denied_advice(&e)));
                Err(Flow::Exit(1))
            }
            // JS: the try/catch around decideHookInstall swallows the prompt
            // abort too, printing its message.
            Err(Flow::Abort) => {
                err(io, "Update failed: Aborted.");
                Err(Flow::Exit(1))
            }
            Err(other) => Err(other),
        };
    }

    out(io, &format!("Found skills in: {}", copy_providers.join(", ")));

    if !yes {
        if !prompt.stdin_tty {
            util::rm_rf(&tmp_dir);
            let mut retry = String::from("npx impeccable update");
            match scope {
                Some(Scope::User) => retry.push_str(" --user"),
                Some(Scope::Project) => retry.push_str(" --project"),
                None => {}
            }
            if let Some(p) = get_flag_value(flags, "--providers") {
                retry.push_str(&format!(" --providers={p}"));
            }
            if let Some(c) = get_flag_value(flags, "--channel") {
                retry.push_str(&format!(" --channel={c}"));
            }
            if !install_hooks {
                retry.push_str(" --no-hooks");
            }
            retry.push_str(" --yes");
            err(
                io,
                &format!(
                    "Cannot prompt for confirmation because stdin is not a TTY. Re-run with `{retry}`."
                ),
            );
            return Err(Flow::Exit(1));
        }
        let ans = prompt.ask(io, &format!("Update skills in {} provider folder(s)? (Y/n) ", copy_providers.len()))?;
        if ans == "n" || ans == "no" {
            util::rm_rf(&tmp_dir);
            out(io, "Aborted.");
            return Err(Flow::Exit(0));
        }
    }

    let outcome: R<()> = (|| {
        let migrated = sys.migrate_unprefix_impeccable(&root, scope, &providers);
        if migrated > 0 {
            out(io, "Migrated a prefixed install back to /impeccable (the i- prefix is no longer used).");
        }
        let refreshed = bundle::refresh_provider_skills(&sys, &tmp_dir, &root, &copy_providers, scope).map_err(Flow::Throw)?;
        let agents = bundle::copy_provider_agents(&sys, &tmp_dir, &root, &copy_providers, agent_scope).map_err(Flow::Throw)?;
        bundle::report_provider_agents(&sys, io, &agents);
        bundle::copy_provider_commands(&sys, &tmp_dir, &root, &copy_providers, scope);
        // Repair any stale pre-launcher (`node .../hook.mjs`) manifest a v3
        // install left behind, regardless of hook consent (triage E8).
        repair_update_hook_manifests(&sys, &hook_root, &root, &copy_providers).map_err(Flow::Throw)?;
        let want_hooks = install_hooks && decide_hook_install(&sys, &mut prompt, io, &hook_root, &providers, yes, scope == Some(Scope::User), true)?;
        let hook_targets = if want_hooks {
            copy_provider_hooks(&sys, &tmp_dir, &hook_root, &providers, force, Some(&root), Some(&project_root), scope).map_err(Flow::Throw)?
        } else {
            Vec::new()
        };
        if only.is_none() {
            let mut removed_grok = hook_manifest::prune_retired_grok_install(&root).map_err(Flow::Throw)?;
            if hook_root != root {
                removed_grok |= hook_manifest::prune_retired_grok_install(&hook_root).map_err(Flow::Throw)?;
            }
            if removed_grok {
                out(io, "Removed retired .grok install (Grok Build TUI is no longer supported).");
            }
        }
        util::rm_rf(&tmp_dir);
        // The updated providers' version, not the first copy in any folder (`--providers`).
        let v = providers.iter().find_map(|p| sys.provider_skills_version(&root, p, scope));
        out(io, &format!("Updated {} skill(s){}.", refreshed.len(), to_version_suffix(&v)));
        install_engine_binaries(&sys, io, &refreshed);
        report_hook_targets(&sys, io, &hook_targets, if want_hooks { &providers } else { &[] });
        if codex_in_scope {
            note_unmanaged_codex_skill(&sys, io, &root, user_root, has_agents, &managed);
        }
        if codex_in_scope && fell_back_to_user {
            note_unmanaged_codex_skill(&sys, io, &project_root, false, false, &managed);
        }
        out(io, "Done!");
        report_doctor(&sys, io, &root, &copy_providers, scope, true);
        Ok(())
    })();
    match outcome {
        Ok(()) => Ok(()),
        Err(Flow::Throw(e)) => {
            err(io, &format!("Update failed: {}", util::with_write_denied_advice(&e)));
            util::rm_rf(&tmp_dir);
            Err(Flow::Exit(1))
        }
        Err(Flow::Abort) => {
            err(io, "Update failed: Aborted.");
            util::rm_rf(&tmp_dir);
            Err(Flow::Exit(1))
        }
        Err(other) => Err(other),
    }
}

#[cfg(test)]
mod offline_install_tests {
    //! `install` over an existing installation when the bundle cannot be
    //! fetched (#1138): only an authentication failure is fatal.

    use std::collections::HashMap;
    use std::path::PathBuf;

    use crate::bundle::{test_seam, BundleError};
    use crate::engine_binary::platform_tag;
    use impeccable_common::Io;

    struct Fixture {
        root: String,
        project: String,
        env: HashMap<String, String>,
    }

    impl Drop for Fixture {
        fn drop(&mut self) {
            std::fs::remove_dir_all(&self.root).ok();
        }
    }

    fn fixture(name: &str) -> Fixture {
        let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0);
        let root = std::env::temp_dir().join(format!("impeccable-{name}-{}-{nanos}", std::process::id())).to_string_lossy().into_owned();
        let project = format!("{root}/project");
        let home = format!("{root}/home");
        let tmp = format!("{root}/tmp");
        for d in [&project, &home, &tmp] {
            std::fs::create_dir_all(d).unwrap();
        }
        std::fs::create_dir_all(format!("{project}/.git")).unwrap();
        let env: HashMap<String, String> = [("HOME", &home), ("USERPROFILE", &home), ("TMPDIR", &tmp), ("TEMP", &tmp)]
            .into_iter()
            .map(|(k, v)| (k.to_string(), v.clone()))
            .collect();
        Fixture { root, project, env }
    }

    fn run(fx: &Fixture, extra_env: &[(&str, &str)]) -> (i32, String, String) {
        run_args(fx, &["install", "-y", "--providers=claude", "--scope=project", "--no-hooks"], extra_env)
    }

    fn run_args(fx: &Fixture, args: &[&str], extra_env: &[(&str, &str)]) -> (i32, String, String) {
        let mut env = fx.env.clone();
        for (k, v) in extra_env {
            env.insert((*k).into(), (*v).into());
        }
        let (mut io, captured) = Io::captured("", PathBuf::from(&fx.project), env);
        let args: Vec<String> = args.iter().map(|a| a.to_string()).collect();
        let code = crate::run(&args, &mut io);
        let stdout = String::from_utf8_lossy(&captured.stdout.borrow()).into_owned();
        let stderr = String::from_utf8_lossy(&captured.stderr.borrow()).into_owned();
        (code, stdout, stderr)
    }

    /// Installs from a local bundle dir, so the next run finds existing skills.
    fn install_existing(fx: &Fixture) -> Option<String> {
        let (os, arch) = platform_tag()?;
        let bundle = format!("{}/bundle", fx.root);
        let skill = format!("{bundle}/.claude/skills/impeccable");
        std::fs::create_dir_all(format!("{skill}/scripts/bin/{os}-{arch}")).unwrap();
        std::fs::write(format!("{skill}/SKILL.md"), "---\nname: impeccable\nversion: 9.9.9\n---\n# impeccable\n").unwrap();
        // A staged engine binary keeps install_engine_binaries off the network.
        std::fs::write(format!("{skill}/scripts/bin/{os}-{arch}/impeccable"), "#!/bin/sh\nexit 0\n").unwrap();
        let (code, stdout, stderr) = run(fx, &[("IMPECCABLE_BUNDLE_PATH", &bundle)]);
        assert_eq!(code, 0, "seed install failed.\nstdout:\n{stdout}\nstderr:\n{stderr}");
        Some(format!("{}/.claude/skills/impeccable/SKILL.md", fx.project))
    }

    /// A local bundle with one skill, so install stays off the network.
    fn local_bundle(fx: &Fixture) -> Option<String> {
        let (os, arch) = platform_tag()?;
        let bundle = format!("{}/bundle", fx.root);
        let skill = format!("{bundle}/.claude/skills/impeccable");
        std::fs::create_dir_all(format!("{skill}/scripts/bin/{os}-{arch}")).unwrap();
        std::fs::write(format!("{skill}/SKILL.md"), "---\nname: impeccable\nversion: 9.9.9\n---\n# impeccable\n").unwrap();
        std::fs::write(format!("{skill}/scripts/bin/{os}-{arch}/impeccable"), "#!/bin/sh\nexit 0\n").unwrap();
        Some(bundle)
    }

    #[test]
    fn dry_run_does_not_call_download_and_extract_bundle() {
        let fx = fixture("dry-run-no-fetch");
        struct ClearSeam;
        impl Drop for ClearSeam {
            fn drop(&mut self) {
                test_seam::clear();
            }
        }
        let _clear = ClearSeam;
        test_seam::force(Err(BundleError::Download("forced: dry-run must not fetch".into())));
        let (code, stdout, stderr) = run_args(
            &fx,
            &["install", "--dry-run", "-y", "--providers=claude", "--scope=project", "--no-hooks"],
            &[],
        );
        assert_eq!(code, 0, "stdout:\n{stdout}\nstderr:\n{stderr}");
        assert!(stdout.contains("Dry run: nothing will be written."), "{stdout}");
        assert!(!stderr.contains("forced: dry-run must not fetch"), "{stderr}");
        assert!(!std::path::Path::new(&format!("{}/.claude", fx.project)).exists());
    }

    #[test]
    fn a_global_install_nobody_is_watching_leaves_the_agents_user_settings_alone() {
        // Catches: a global install run without a terminal or -y writing the design hook into
        // the agents' user settings, outside the project, with no one asked.
        let fx = fixture("global-hook-unattended");
        let Some(bundle) = local_bundle(&fx) else { return };
        let home = fx.env["HOME"].clone();
        std::fs::create_dir_all(format!("{home}/.claude")).unwrap();
        let (code, stdout, stderr) =
            run_args(&fx, &["install", "--providers=claude", "--scope=user"], &[("IMPECCABLE_BUNDLE_PATH", &bundle)]);
        assert_eq!(code, 0, "stdout:\n{stdout}\nstderr:\n{stderr}");
        assert!(stdout.contains("Skipped the design hook"), "{stdout}");
        assert!(!std::path::Path::new(&format!("{home}/.claude/settings.json")).exists(), "user settings were written");
        assert!(std::path::Path::new(&format!("{home}/.claude/skills/impeccable/SKILL.md")).exists(), "the chosen global skill install still happens");

        // A project's earlier yes to its own hook is not a yes to the user settings.
        crate::hook_manifest::set_hook_consent(&fx.project, "accepted").unwrap();
        let (code, stdout, _) =
            run_args(&fx, &["install", "--force", "--providers=claude", "--scope=user"], &[("IMPECCABLE_BUNDLE_PATH", &bundle)]);
        assert_eq!(code, 0);
        assert!(stdout.contains("Skipped the design hook"), "{stdout}");
        assert!(!std::path::Path::new(&format!("{home}/.claude/settings.json")).exists(), "project consent opened the user settings");
    }

    #[test]
    fn logins_own_first_install_never_answers_for_the_agents_user_settings() {
        // Catches: login's internal -y on a fresh install counting as a yes to the design hook
        // in the agents' user settings.
        let fx = fixture("login-first-install");
        let Some(bundle) = local_bundle(&fx) else { return };
        let home = fx.env["HOME"].clone();
        std::fs::create_dir_all(format!("{home}/.claude")).unwrap();
        let (code, stdout, stderr) = run_args(
            &fx,
            &["install", "-y", "--user", "--ask-user-hooks", "--providers=claude"],
            &[("IMPECCABLE_BUNDLE_PATH", &bundle)],
        );
        assert_eq!(code, 0, "stdout:\n{stdout}\nstderr:\n{stderr}");
        assert!(stdout.contains("Skipped the design hook"), "{stdout}");
        assert!(!std::path::Path::new(&format!("{home}/.claude/settings.json")).exists(), "user settings were written");
    }

    #[test]
    fn a_project_install_at_the_home_folder_asks_like_a_global_one() {
        // Catches: a "project" install run from the home folder writing the design hook into the
        // agents' user settings with no one asked, because there the project is home.
        let fx = fixture("home-as-project");
        let Some(bundle) = local_bundle(&fx) else { return };
        let home = fx.env["HOME"].clone();
        std::fs::create_dir_all(format!("{home}/.claude")).unwrap();
        let mut env = fx.env.clone();
        env.insert("IMPECCABLE_BUNDLE_PATH".into(), bundle);
        let (mut io, captured) = impeccable_common::Io::captured("", PathBuf::from(&home), env);
        let args: Vec<String> = ["install", "--providers=claude", "--scope=project"].iter().map(|a| a.to_string()).collect();
        let code = crate::run(&args, &mut io);
        let stdout = String::from_utf8_lossy(&captured.stdout.borrow()).into_owned();
        assert_eq!(code, 0, "{stdout}");
        assert!(stdout.contains("Skipped the design hook"), "{stdout}");
        assert!(!std::path::Path::new(&format!("{home}/.claude/settings.json")).exists(), "user settings were written");
    }

    #[test]
    fn offline_over_existing_skills_leaves_them_and_exits_zero() {
        let fx = fixture("offline-existing");
        let Some(skill_md) = install_existing(&fx) else { return };
        let before = std::fs::read(&skill_md).unwrap();

        test_seam::force(Err(BundleError::Download("Network Error: Dns Failed: resolve dns name 'impeccable.style:443'".into())));
        let (code, stdout, stderr) = run(&fx, &[]);
        assert_eq!(code, 0, "stdout:\n{stdout}\nstderr:\n{stderr}");
        assert!(stdout.contains("Could not check for skill updates: Could not download skill bundle: Network Error"), "{stdout}");
        assert!(stdout.contains("Existing skills were left unchanged."), "{stdout}");
        assert!(!stdout.contains("verify") && !stdout.contains("report it"), "{stdout}");
        assert_eq!(std::fs::read(&skill_md).unwrap(), before, "existing skill was modified");
    }

    #[test]
    fn failed_verification_over_existing_skills_is_fatal() {
        let fx = fixture("verify-existing");
        let Some(skill_md) = install_existing(&fx) else { return };
        let before = std::fs::read(&skill_md).unwrap();

        test_seam::force(Err(BundleError::Verify("ZIP digest does not match the signed release".into())));
        let (code, stdout, stderr) = run(&fx, &[]);
        assert_eq!(code, 1, "stdout:\n{stdout}\nstderr:\n{stderr}");
        assert!(stderr.contains("Install check failed: Could not verify skill bundle: ZIP digest"), "{stderr}");
        assert!(!stdout.contains("Could not check for skill updates"), "{stdout}");
        assert_eq!(std::fs::read(&skill_md).unwrap(), before, "existing skill was modified");
    }

    #[test]
    fn offline_fresh_install_fails_as_a_download() {
        let fx = fixture("offline-fresh");
        test_seam::force(Err(BundleError::Download("Network Error: Dns Failed".into())));
        let (code, stdout, stderr) = run(&fx, &[]);
        assert_eq!(code, 1, "stdout:\n{stdout}\nstderr:\n{stderr}");
        assert!(stderr.contains("Download failed: Could not download skill bundle: Network Error"), "{stderr}");
        assert!(!stderr.contains("verify"), "{stderr}");
        assert!(!std::path::Path::new(&format!("{}/.claude/skills/impeccable", fx.project)).exists());
    }

    /// Runs `args` with `dir` made read-only, the way a coding agent's sandbox
    /// refuses writes there; `None` when the mode is not enforced (root).
    #[cfg(unix)]
    fn run_read_only(fx: &Fixture, dir: &str, args: &[&str], extra_env: &[(&str, &str)]) -> Option<(i32, String, String)> {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o555)).unwrap();
        let probe = format!("{dir}/probe");
        let enforced = std::fs::write(&probe, "").is_err();
        let result = enforced.then(|| run_args(fx, args, extra_env));
        std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o755)).unwrap();
        std::fs::remove_file(&probe).ok();
        result
    }

    #[cfg(unix)]
    fn assert_names_the_sandbox(stderr: &str, failed: &str, path_suffix: &str) {
        assert!(stderr.starts_with(&format!("{failed}: EACCES: permission denied, ")), "{stderr}");
        assert!(stderr.contains("sandbox, or the folder's permissions, blocked writing to "), "{stderr}");
        assert!(stderr.contains(&format!("{path_suffix}. Run the same command again with permission to write outside the sandbox")), "{stderr}");
        assert!(!stderr.contains("retry") && !stderr.contains("report it"), "{stderr}");
    }

    #[cfg(unix)]
    #[test]
    fn a_refused_copy_into_the_project_says_the_sandbox_blocked_it() {
        // Catches (#1785): Codex's sandbox refusing `.agents/skills/impeccable`, reported as a bare EACCES.
        let fx = fixture("denied-install");
        let bundle = format!("{}/bundle", fx.root);
        std::fs::create_dir_all(format!("{bundle}/.claude/skills/impeccable")).unwrap();
        std::fs::write(format!("{bundle}/.claude/skills/impeccable/SKILL.md"), "---\nname: impeccable\n---\n").unwrap();
        let provider = format!("{}/.claude", fx.project);
        std::fs::create_dir(&provider).unwrap();
        let args = ["install", "-y", "--providers=claude", "--scope=project", "--no-hooks"];
        let Some((code, stdout, stderr)) = run_read_only(&fx, &provider, &args, &[("IMPECCABLE_BUNDLE_PATH", &bundle)]) else { return };
        assert_eq!(code, 1, "stdout:\n{stdout}\nstderr:\n{stderr}");
        assert_names_the_sandbox(&stderr, "Install failed", "/.claude/skills/impeccable");
    }

    #[cfg(unix)]
    #[test]
    fn a_refused_write_on_update_says_the_sandbox_blocked_it() {
        let fx = fixture("denied-update");
        if install_existing(&fx).is_none() {
            return;
        }
        // A file the installed copy lacks, so the update has to create one in the skill dir.
        let bundle = format!("{}/bundle", fx.root);
        std::fs::write(format!("{bundle}/.claude/skills/impeccable/NEW.md"), "new\n").unwrap();
        let skill = format!("{}/.claude/skills/impeccable", fx.project);
        let args = ["update", "-y", "--project", "--no-hooks"];
        let Some((code, stdout, stderr)) = run_read_only(&fx, &skill, &args, &[("IMPECCABLE_BUNDLE_PATH", &bundle)]) else { return };
        assert_eq!(code, 1, "stdout:\n{stdout}\nstderr:\n{stderr}");
        assert_names_the_sandbox(&stderr, "Update failed", "/.claude/skills/impeccable/NEW.md");
    }

    #[cfg(unix)]
    #[test]
    fn an_unreadable_local_bundle_gets_no_write_advice() {
        // Catches (#1791 review): a refused read of the IMPECCABLE_BUNDLE_PATH archive told as a blocked write.
        use std::os::unix::fs::PermissionsExt;
        let fx = fixture("unreadable-bundle");
        let zip = format!("{}/bundle.zip", fx.root);
        std::fs::write(&zip, "never read").unwrap();
        std::fs::set_permissions(&zip, std::fs::Permissions::from_mode(0o000)).unwrap();
        let enforced = std::fs::read(&zip).is_err();
        let (code, stdout, stderr) = run(&fx, &[("IMPECCABLE_BUNDLE_PATH", &zip)]);
        std::fs::set_permissions(&zip, std::fs::Permissions::from_mode(0o644)).unwrap();
        if !enforced {
            return; // root ignores the mode
        }
        assert_eq!(code, 1, "stdout:\n{stdout}\nstderr:\n{stderr}");
        assert!(stderr.starts_with(&format!("Download failed: EACCES: permission denied, open '{zip}'")), "{stderr}");
        assert!(!stderr.contains("blocked writing") && !stderr.contains("sandbox"), "{stderr}");
    }

    #[test]
    fn non_tty_update_without_yes_fails_fast_and_names_yes() {
        let fx = fixture("non-tty-update");
        let Some(skill_md) = install_existing(&fx) else { return };
        let before = std::fs::read(&skill_md).unwrap();
        let bundle = format!("{}/bundle", fx.root);
        std::fs::write(format!("{bundle}/.claude/skills/impeccable/NEW.md"), "new\n").unwrap();

        let (code, stdout, stderr) = run_args(
            &fx,
            &["update", "--project", "--providers=claude", "--no-hooks"],
            &[("IMPECCABLE_BUNDLE_PATH", &bundle)],
        );
        assert_eq!(code, 1, "stdout:\n{stdout}\nstderr:\n{stderr}");
        assert!(stderr.contains("stdin is not a TTY"), "{stderr}");
        assert!(
            stderr.contains("npx impeccable update --project --providers=claude --no-hooks --yes"),
            "{stderr}"
        );
        assert!(!stdout.contains("Update skills in"), "must not print confirmation prompt when non-TTY:\n{stdout}");
        assert_eq!(std::fs::read(&skill_md).unwrap(), before, "existing skill must remain untouched");
        assert!(!std::path::Path::new(&format!("{}/.claude/skills/impeccable/NEW.md", fx.project)).exists());
    }
}

#[cfg(test)]
mod global_copy_tests {
    use super::global_copy_line;

    // Catches a project install staying silent beside a different global copy, or
    // naming it when the two match or the install was the global one.
    #[test]
    fn names_a_different_global_copy_after_a_project_install() {
        let v = |s: &str| Some(s.to_string());
        let line = global_copy_line(true, ".agents", v("4.8.0"), v("4.9.1")).unwrap();
        assert!(
            line.contains("Codex CLI")
                && line.contains("4.8.0")
                && line.contains("npx impeccable update --user --providers=codex --yes"),
            "{line}"
        );
        assert_eq!(global_copy_line(true, ".claude", v("4.9.1"), v("4.9.1")), None);
        assert_eq!(global_copy_line(false, ".claude", v("4.8.0"), v("4.9.1")), None);
        assert_eq!(global_copy_line(true, ".claude", None, v("4.9.1")), None);
    }

    #[cfg(unix)]
    #[test]
    fn linked_only_update_still_prunes_retired_grok_when_unscoped() {
        let base = std::env::temp_dir().join(format!("imp-linked-grok-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let project = base.join("proj");
        let home = base.join("home");
        let source_skill = base.join("src/impeccable");
        std::fs::create_dir_all(project.join(".git")).unwrap();
        std::fs::create_dir_all(project.join(".claude/skills")).unwrap();
        std::fs::create_dir_all(project.join(".grok/skills/impeccable")).unwrap();
        std::fs::create_dir_all(&home).unwrap();
        std::fs::create_dir_all(&source_skill).unwrap();
        std::fs::write(source_skill.join("SKILL.md"), "---\nname: impeccable\n---\n").unwrap();
        std::fs::write(project.join(".grok/skills/impeccable/SKILL.md"), "---\nname: impeccable\n---\n").unwrap();
        std::os::unix::fs::symlink(&source_skill, project.join(".claude/skills/impeccable")).unwrap();

        let mut env = std::collections::HashMap::new();
        env.insert("HOME".into(), home.to_string_lossy().into_owned());

        // Scoped to --providers=claude keeps .grok untouched.
        let (mut io_scoped, _) = impeccable_common::Io::captured("", project.clone(), env.clone());
        let code_scoped = crate::run(&["update".into(), "--project".into(), "--providers=claude".into(), "-y".into()], &mut io_scoped);
        assert_eq!(code_scoped, 0);
        assert!(project.join(".grok/skills/impeccable").exists());

        // Unscoped update on linked-only install still prunes retired .grok.
        let (mut io, cap) = impeccable_common::Io::captured("", project.clone(), env);
        let code = crate::run(&["update".into(), "--project".into(), "-y".into()], &mut io);
        assert_eq!(code, 0);
        let stdout = String::from_utf8_lossy(&cap.stdout.borrow()).into_owned();
        assert!(stdout.contains("Removed retired .grok install"), "{stdout}");
        assert!(!project.join(".grok/skills/impeccable").exists());

        let _ = std::fs::remove_dir_all(&base);
    }
}

#[cfg(test)]
mod display_plan_path_tests {
    use super::relative_plan_path;

    #[test]
    fn project_dest_is_relative_with_forward_slashes() {
        assert_eq!(
            relative_plan_path("/tmp/app/.claude/skills/impeccable", &["/tmp/app"]),
            Some(".claude/skills/impeccable".into())
        );
        assert_eq!(
            relative_plan_path("/tmp/app/.claude/settings.local.json", &["/tmp/app"]),
            Some(".claude/settings.local.json".into())
        );
        assert_eq!(relative_plan_path("/tmp/app", &["/tmp/app"]), Some(".".into()));
    }

    #[test]
    fn windows_dest_under_mixed_separator_root_is_project_relative() {
        // Windows CI: canonicalize + `{root}/project` keeps a `/`, while
        // `jsp::join` emits `\project\.claude\...`. A `{root}/` prefix miss
        // printed the full `C:\...` dest.
        let root = r"C:\Windows\SystemTemp\impeccable-dry-run-json-1/project";
        let dest = r"C:\Windows\SystemTemp\impeccable-dry-run-json-1\project\.claude\skills\impeccable";
        assert_eq!(relative_plan_path(dest, &[root]), Some(".claude/skills/impeccable".into()));
        let hook = r"C:\Windows\SystemTemp\impeccable-dry-run-json-1\project\.claude\settings.local.json";
        assert_eq!(relative_plan_path(hook, &[root]), Some(".claude/settings.local.json".into()));
    }

    #[test]
    fn windows_backslash_root_and_dest_still_use_forward_slashes() {
        let root = r"C:\Users\me\app";
        let dest = r"C:\Users\me\app\.cursor\skills\impeccable";
        assert_eq!(relative_plan_path(dest, &[root]), Some(".cursor/skills/impeccable".into()));
    }

    #[test]
    fn global_home_dest_stays_relative_to_home_not_the_project() {
        let home = "/Users/me";
        let project = "/Users/me/code/app";
        let dest = "/Users/me/.claude/skills/impeccable";
        assert_eq!(relative_plan_path(dest, &[home, project]), Some(".claude/skills/impeccable".into()));
        let project_hook = "/Users/me/code/app/.github/hooks/impeccable.json";
        assert_eq!(
            relative_plan_path(project_hook, &[home, project]),
            Some("code/app/.github/hooks/impeccable.json".into())
        );
    }

    #[test]
    fn dest_outside_roots_and_sibling_prefix_are_not_stripped() {
        assert_eq!(relative_plan_path("/home/me/.claude/skills/impeccable", &["/tmp/project"]), None);
        assert_eq!(relative_plan_path("/tmp/project-2/.claude/skills/impeccable", &["/tmp/project"]), None);
        assert_eq!(
            relative_plan_path(r"C:\Temp\other\.claude\skills\impeccable", &[r"C:\Temp\project"]),
            None
        );
    }
}
