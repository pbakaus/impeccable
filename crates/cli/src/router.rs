use crate::font_render;
use crate::VERSION;
use impeccable_common::Io;

/// Build-time composition of native scan hooks.
pub type InstalledPack =
    impeccable_core::rule_pack::RulePackSet<dyn impeccable_html::StaticRulePack>;

// Buffer only finite commands that emit one JSON document. Live polling,
// servers and generation must expose stdout while they are still running.
fn buffers_upload_json(args: &[String], io: &Io) -> bool {
    if !args.iter().any(|a| matches!(a.as_str(), "--json" | "-json"))
        || args.iter().any(|a| a == "--stream")
    {
        return false;
    }
    args.first().is_some_and(|verb| match verb.as_str() {
        "detect" | "live-accept" => true,
        "critique-storage" | "audit-storage" => args.get(1).is_some_and(|a| a == "write"),
        v if v.starts_with("live") => false,
        v => !matches!(v, "hook" | "hook-before-edit") && is_scan(args, io),
    })
}


/// Route a CLI invocation using this build's hooks. Callers own stream flushing
/// and process exit; registry registration is process-wide and idempotent.
pub fn run(args: &[String], io: &mut Io, pack: InstalledPack) -> i32 {
    // A binary whose own entry didn't apply a hidden target flag gets it applied here.
    let flagged;
    let args = if args.first().is_some_and(|a| a == "--local" || a == "--staging") {
        let mut owned = args.to_vec();
        if let Err(e) = crate::try_target::take_flag(&mut owned, &mut io.env, true) {
            io.err(&format!("impeccable: {e}\n"));
            return 2;
        }
        flagged = owned;
        &flagged[..]
    } else {
        args
    };
    if buffers_upload_json(args, io) {
        let (mut capture, cap) = Io::captured("", io.cwd.clone(), io.env.clone());
        std::mem::swap(&mut io.stdout, &mut capture.stdout);
        let (code, mut urls) = impeccable_account::receipt::capture(|| run_inner(args, io, pack));
        std::mem::swap(&mut io.stdout, &mut capture.stdout);
        if args.iter().any(|a| matches!(a.as_str(), "--quiet" | "--github")) {
            urls.clear();
        }
        let out = cap.stdout.borrow();
        let value = serde_json::from_slice::<serde_json::Value>(&out).or_else(|e| {
            if matches!(args.first().map(String::as_str), Some("critique-storage" | "audit-storage")) && code == 0 {
                let text = String::from_utf8_lossy(&out);
                let text = text.trim();
                // Reports off writes no file: say so, never as a path a script would read.
                Ok(match text.strip_prefix("REPORTS OFF:") {
                    Some(_) => serde_json::json!({"saved": false, "reportsOff": true, "message": text}),
                    None => serde_json::json!({"path": text}),
                })
            } else { Err(e) }
        });
        if let Ok(mut value) = value {
            if let Some(url) = urls.first() {
                if value.is_array() { value = serde_json::json!({"findings": value}); }
                if value.is_object() {
                    value["savedTo"] = url.as_str().into();
                    if urls.len() > 1 { value["savedPages"] = serde_json::json!(urls); }
                }
            }
            io.out(&format!("{}\n", serde_json::to_string_pretty(&value).unwrap()));
        } else { io.out(&String::from_utf8_lossy(&out)); }
        return code;
    }
    run_inner(args, io, pack)
}


fn run_inner(args: &[String], io: &mut Io, pack: InstalledPack) -> i32 {
    pack.install();
    let html = impeccable_html::StaticHtmlEngine {
        static_rule_pack: pack.static_rule_pack,
    };
    let engines = impeccable_detect::Engines {
        html: &html,
        url: Some(url_engine()),
    };
    // cli/bin/cli.js dispatch: help / version / detect / ignores / skills verbs
    let Some(verb) = args.first().map(String::as_str) else {
        io.out(&root_usage(io));
        return 0;
    };
    let rest = &args[1..];
    // Only this router names the plan for `context`: a value from outside never reaches it.
    io.env.remove(impeccable_account::plan_hint::ENV);
    io.env.remove(impeccable_context::context_cli::FOUNDATIONS_CONNECT_ENV);
    // The same for its How we build choices.
    io.env.remove(impeccable_context::context_cli::HOW_WE_BUILD_ENV);
    // And for an account-served DESIGN.md fallback (both path and repo binding).
    io.env.remove(impeccable_context::context::ACCOUNT_DESIGN_FILE_ENV);
    io.env.remove(impeccable_context::context::ACCOUNT_DESIGN_REPO_ROOT_ENV);
    // Chrome starts the binary as the Impeccable extension's native-messaging host, its origin first (REN-2053).
    if impeccable_mcp::browser::is_extension_origin(verb) {
        return impeccable_mcp::native_host(args, io);
    }
    crate::engine_cleanup::note_engine_change(io, verb);
    crate::engine_cleanup::consolidate_once(io, verb, rest);
    if verb == "context" {
        if let Err(message) = impeccable_context::taste::explicit_focus(rest) {
            io.err(&format!("{message}\n"));
            return 1;
        }
    }
    // A small allowlist excludes every hook and internal verb. All I/O beyond
    // the cheap daily gate belongs to a detached process.
    let mut boot_origin = None;
    if schedules_background(verb, rest) {
        crate::setup_report::schedule(io);
        let focus = if verb == "context" {
            impeccable_context::taste::request_focus(rest, io)
        } else if verb == "detect" {
            let target = rest.iter().find(|a| !a.starts_with('-'));
            let args = target.map(|t| vec!["--target".into(), t.clone()]).unwrap_or_default();
            impeccable_context::taste::request_focus(&args, io)
        } else { None };
        // One origin read serves Taste here and, for `context`, its How we build lines below.
        let origin = impeccable_account::repo::Origin::read(&io.cwd.to_string_lossy());
        if let Some(repo) = origin.github_repository() {
            io.env.insert("IMPECCABLE_TASTE_REPOSITORY".into(), repo);
        } else {
            io.env.remove("IMPECCABLE_TASTE_REPOSITORY");
        }
        crate::setup_report::schedule_taste(io, focus);
        boot_origin = Some(origin);
        if verb == "context" {
            crate::switch_sync::schedule(io);
            if impeccable_account::plan_hint::claim_refresh(io) {
                crate::setup_report::spawn_refresh(io, "plan-refresh");
            }
        }
    }
    match verb {
        "--help" | "-h" => {
            io.out(&root_usage(io));
            0
        }
        "--version" | "-v" => {
            // The same line the npm shim prints: the release, then this engine. The
            // release is the shim's, else the installed skill's; without either it
            // is left out rather than guessed.
            let release = crate::loop_connect::cli_version(io).map(|v| format!(" {v}")).unwrap_or_default();
            io.out(&format!("impeccable{release} (engine {VERSION})\n"));
            0
        }
        // Launcher handshake: a cheap discriminator so the launchers can tell
        // this engine apart from the retired 3.x npm CLI (which answers any
        // unknown verb with `Unknown command`, exit 1) before exec'ing a
        // candidate found on PATH or in the unversioned user cache. Kept out
        // of --help on purpose; not part of the user-facing contract.
        "engine-probe" => {
            io.out(&format!("impeccable-engine {VERSION}\n"));
            0
        }
        "motion-capture" => impeccable_browser::motion::run(rest, io),
        // Hidden: a fresh person on a local or staging service (not in help or the contract).
        "try" => crate::try_target::run(rest, io),
        "detect" => detect(rest, io, &engines, pack.rule_pack),
        "ignores" | "ignore" => impeccable_detect::run_ignores(rest, io),
        // Account sign-in. These never dispatch to the Pro engine.
        "login" => {
            // `login --agent-files yes|no --setup-report yes|no` records the answers a person gave
            // their agent, and signs in to nothing.
            if let Some(code) = crate::login_questions::record(rest, io) {
                return code;
            }
            // Login is the one setup command: with no skill in place for this machine's
            // agents yet, it installs as `install -y` does, then signs in.
            let help = rest.iter().any(|a| a == "--help" || a == "-h");
            let auth_only = rest.iter().any(|a| a == "--auth-only");
            // While the service keeps sign-in closed (production before launch), a missing
            // skill is installed and login stops there, naming no account.
            // Only a valid login installs: help, `--auth-only`, or a mistyped option goes
            // straight to login, and nothing is installed.
            let valid = rest
                .iter()
                .all(|a| matches!(a.as_str(), "--no-browser" | "--force" | "--auth-only"));
            if valid && !auth_only && !impeccable_skills::commands::installed(io) {
                // Login is a machine-level setup step, so its initial skill install targets
                // user scope (`--user`): skills work across repos and Codex hooks land in
                // `$CODEX_HOME/hooks.json` (`~/.codex/hooks.json`) instead of an untrusted
                // project `.codex/hooks.json`.
                // `-y` answers for the skill alone: the design hook in the agents' user settings,
                // outside any project, is asked for at a terminal and skipped otherwise.
                let install = vec![
                    "install".to_string(),
                    "-y".to_string(),
                    "--user".to_string(),
                    "--ask-user-hooks".to_string(),
                ];
                if !impeccable_account::sign_in_offered(io) {
                    let code = impeccable_skills::run(&install, io);
                    if code == 0 {
                        crate::hook_trust::after_install(&[], io, false);
                        register_browser_host(&[], io);
                    }
                    return code;
                }
                // On stderr, so a script still finds the sign-in link alone on stdout.
                let code = on_stderr(io, |io| {
                    let code = impeccable_skills::run(&install, io);
                    if code == 0 {
                        crate::hook_trust::after_install(&[], io, true);
                        register_browser_host(&[], io);
                    }
                    code
                });
                if code != 0 {
                    return code;
                }
            }
            let code = impeccable_account::run_login(rest, io);
            // Help exits 0 too; only a full finished sign-in earns the follow-ups.
            if code == 0 && !help && !auth_only {
                if let Ok(account) = impeccable_account::config::Account::from_env(&io.env) {
                    impeccable_account::uploads::sync_from_server(io, &account);
                }
                if impeccable_account::uploads::at_terminal(io) {
                    impeccable_account::uploads::ask_in_place(
                        io,
                        impeccable_account::uploads::Kind::Setup,
                        None,
                        false,
                    );
                }
                crate::setup_report::schedule(io);
                // Impeccable's tools for every coding agent here, as install's sign-in adds them.
                let tools_added = crate::install_sign_in::add_mcp(io);
                crate::loop_install::after_login(io);
                // Read after the steps above, so the lines include what they just connected (REN-3177, Paul:
                // "the formatting and line breaks in the cli are all over the place").
                let setup = impeccable_account::setup_status::after_login_here(io, tools_added);
                sign_in_summary(io, setup.as_ref());
                // What the plan adds, each with the words that use it: the agent that ran login reads it too.
                if let Some(v) = setup.as_ref() {
                    impeccable_account::setup_status::print_news(io, v);
                }
                // No one at a terminal: the decisions only the person can make, for their agent to ask.
                crate::login_questions::print_for_agent(io);
            }
            code
        }
        "setup" => impeccable_account::setup::run(rest, io),
        "setup-report" => crate::setup_report::run(io),
        "logout" => {
            // Agents' files are never cleaned from a sign-in kept in its own Impeccable home (a walk or
            // a rehearsal), whose agents are the machine's. From the machine's own home they are, signed in
            // or not, so a logout run again after a failed cleanup finishes it.
            // Nor while another service's sign-in stands in this home: the lines are the same for both.
            let clean_agents = !crate::install_sign_in::own_home(&io.env) && !impeccable_account::other_sign_in_recorded(io);
            let code = impeccable_account::run_logout(rest, io);
            // How we build needs a sign-in: session hooks go with it (Claude keeps its hook while Loop is connected).
            // Also after a sign-out that failed to clear the stored sign-in: the person asked to leave, and the
            // files are cleaned the same either way. Bad arguments (a non-empty `rest`) clean nothing.
            if rest.is_empty() && clean_agents {
                let mut failed = crate::claude_session::remove_unused(io);
                failed.extend(crate::codex_session::remove(io));
                // And the lines Impeccable put in the agents' rule files.
                let (changed, stripped_failed) = crate::switch_sync::strip_on_logout(io);
                failed.extend(stripped_failed);
                // Each lock that was held says so once.
                let mut seen = Vec::new();
                failed.retain(|f| { let new = !seen.contains(f); if new { seen.push(f.clone()); } new });
                let home = std::path::PathBuf::from(impeccable_context::util::homedir(&io.env));
                let shown = |p: &std::path::Path| match p.strip_prefix(&home) {
                    Ok(rest) => format!("~/{}", rest.to_string_lossy().replace('\\', "/")),
                    Err(_) => p.to_string_lossy().replace('\\', "/"),
                };
                for file in &changed {
                    io.err(&format!("Took Impeccable's lines out of {}.\n", shown(file)));
                }
                for (file, e) in &failed {
                    let what = if file.as_os_str().is_empty() { "your agents' rule files".to_string() } else { shown(file) };
                    io.err(&format!("Couldn't take Impeccable's lines out of {what}: {e}\n"));
                }
                if !failed.is_empty() {
                    return 1;
                }
            }
            code
        }
        "whoami" => impeccable_account::run_whoami(rest, io),
        "status" => {
            let help_or_json = rest.iter().any(|a| matches!(a.as_str(), "--help" | "-h" | "--json"));
            if !help_or_json {
                if let Ok(account) = impeccable_account::config::Account::from_env(&io.env) {
                    impeccable_account::uploads::sync_from_server(io, &account);
                }
            }
            // What the Impeccable block holds in each agent's rule file (REN-2056), read here.
            let local_mcp = crate::loop_connect::any_mcp_registered(io);
            let code = impeccable_account::setup_status::run_with(rest, io, local_mcp, &|io, setup| {
                // The live answer's plan, so a lapsed copy on file never hides it here.
                let plan = if impeccable_account::setup_status::plan_includes_loop(setup) && impeccable_account::sign_in_offered(io) {
                    let verbs: Vec<_> = plan_rows().into_iter().filter_map(row_verb).collect();
                    format!("Your plan adds: {}. Start with: impeccable journeys --help\n", verbs.join(", "))
                } else {
                    String::new()
                };
                format!("{plan}Impeccable lines in your agents' rule files:\n{}", crate::agent_block::listing(io))
            });
            if code == 0 && !help_or_json && impeccable_account::uploads::at_terminal(io) {
                if impeccable_account::uploads::ask_in_place(
                    io,
                    impeccable_account::uploads::Kind::Setup,
                    None,
                    false,
                ) {
                    crate::setup_report::schedule(io);
                }
            }
            code
        }
        "taste" => impeccable_account::taste::run(rest, io),
        "taste-refresh" => impeccable_account::taste::run_refresh(rest, io),
        "world" => impeccable_account::world::run(rest, io),
        // What Pro and Team add, only when asked and only once sign-in is open (REN-3177);
        // before launch it is unknown, as every other verb that would reveal Pro.
        "pro" => {
            if rest.is_empty() && impeccable_account::sign_in_offered(io) {
                // Signed in on a paid plan: what it adds comes first, as login said it. Read quietly and briefly, so
                // the help never waits on a Keychain prompt or a slow service.
                let news = impeccable_account::config::Account::from_env(&io.env)
                    .ok()
                    .and_then(|account| impeccable_account::setup_status::news_quietly(io, &account));
                if let Some(text) = news {
                    io.out(&format!("{text}\n"));
                }
                io.out(impeccable_detect::PRO_USAGE);
                return 0;
            }
            io.err("Unknown command: \"pro\"\n\nTo see a list of supported commands, run:\n  impeccable --help\n");
            1
        }
        "critique-frames" => crate::critique_frames::run(rest, io),
        "critiques-refresh" => impeccable_account::critiques::run_refresh(rest, io),
        "critiques" => impeccable_account::critiques::run(rest, io),
        "journeys" => impeccable_account::journeys::run(rest, io),
        "design-refresh" => impeccable_account::design_sync::run_refresh(rest, io),
        "design-file-refresh" => impeccable_account::design_file::run_refresh(rest, io),
        // Background Pro renewal (pro dispatch spawns it). Not in --help.
        "pro-refresh" => impeccable_account::pro::run_refresh(rest, io),
        "sign-in-offer-refresh" => impeccable_account::run_sign_in_offer_refresh(rest, io),
        "plan-refresh" => impeccable_account::plan_hint::run_refresh(rest, io),
        "skills" => {
            let code = impeccable_skills::run(rest, io);
            let sub = rest.first().map(String::as_str);
            let flags = rest.get(1..).unwrap_or(&[]);
            let dry_run = sub == Some("install") && install_is_dry_run(flags);
            // The launcher finds the newest engine itself, so only install registers it, never update.
            if code == 0 && sub == Some("install") && !dry_run {
                register_browser_host(flags, io);
            }
            if code == 0 && matches!(sub, Some("install" | "update")) && !dry_run {
                crate::hook_trust::after_install(flags, io, false);
                crate::engine_cleanup::consolidate_force(io, flags);
                if sub == Some("update") {
                    crate::install_sign_in::migrate_keychain_after_update(flags, io);
                    crate::engine_cleanup::warn_stale_path_binaries(flags, io);
                }
            }
            code
        }
        "loop" => crate::loop_install::run(rest, io),
        "designer" => crate::designer::run(rest, io),
        "designer-hook" => crate::designer_hook::run(io),
        "switches" => crate::agent_block::run(rest, io),
        // Hidden: the harness catalog Pristine mirrors (REN-3043).
        "harnesses" => crate::harness_catalog::run(rest, io),
        "agent-lines" => crate::agent_lines::run(rest, io),
        "switches-refresh" => crate::switch_sync::run_refresh(rest, io),
        "agent-lines-refresh" => impeccable_account::switches::run_refresh(rest, io),
        "walkthrough" => crate::walkthrough::run(rest, io),
        // The one MCP server an agent runs, over stdio (REN-2053). Never schedules a report: it serves for the agent's whole session.
        "mcp" => impeccable_mcp::run(rest, io),
        // `running` lists the agent sessions running now (REN-2124), beside the engine's own protocol verbs.
        "agents" => match rest.split_first() {
            Some((sub, more)) if sub == "running" => impeccable_mcp::presence::run(more, io),
            _ => impeccable_agents::run(rest, io),
        },
        "install" => {
            let code = impeccable_skills::run(args, io);
            if code == 0 && !install_is_dry_run(rest) {
                crate::hook_trust::after_install(rest, io, false);
                register_browser_host(rest, io);
                crate::engine_cleanup::consolidate_force(io, rest);
            }
            code
        }
        "update" => {
            let code = impeccable_skills::run(args, io);
            if code == 0 {
                crate::hook_trust::after_install(rest, io, false);
                crate::engine_cleanup::consolidate_force(io, rest);
                crate::install_sign_in::migrate_keychain_after_update(rest, io);
                crate::engine_cleanup::warn_stale_path_binaries(rest, io);
            }
            code
        }
        "help" | "link" | "check" => {
            let code = impeccable_skills::run(args, io);
            // The skills list names no terminal command; a plan's own follow it, as in `--help`.
            if code == 0 && verb == "help" && rest.is_empty() && plan_commands_here(io) {
                let rows: String = plan_commands().lines().map(|l| format!("  {l}\n")).collect();
                io.out(&format!("{rows}\n"));
            }
            code
        }
        // skill scripts
        // No ACCOUNT line: Free needs no account, so the skill never sends anyone to sign in (REN-3034).
        // A `PLAN:` line for a signed-in Pro or Team person, only while sign-in is offered. From
        // files alone; a hint for skill text, and the service still decides every Pro call.
        "context" => {
            if let Some(plan) = impeccable_account::plan_hint::at_boot(io) {
                io.env.insert(impeccable_account::plan_hint::ENV.into(), plan.into());
                if let Some(url) = foundations_connect_url(io) {
                    io.env.insert(
                        impeccable_context::context_cli::FOUNDATIONS_CONNECT_ENV.into(),
                        url,
                    );
                }
            }
            // `HOW_WE_BUILD:` lines for the choices that change how the skill works, from the
            // cached How we build reply alone (never the network).
            // A missing or minute-old copy is read again by a detached worker, as Taste is: this
            // boot prints what is cached, the next one what the worker kept.
            let key = boot_origin.as_ref().and_then(|origin| impeccable_account::switches::boot_key(io, origin));
            if let Some(key) = key {
                if impeccable_account::switches::refresh_wanted(io, key.as_deref()) {
                    let args = match key.as_deref() { Some(k) => vec!["--key", k], None => vec!["--personal"] };
                    impeccable_common::proc::spawn_refresh_args(io, &io.cwd, "agent-lines-refresh", &args);
                }
                if let Some(on) = impeccable_account::switches::boot_choices(io, key.as_deref()) {
                    // A sign-in that can't read Taste gets no line sending the agent to it.
                    let lacks_taste = impeccable_account::sign_in_lacks_taste_read(io);
                    let on: Vec<&str> = on.split(',').filter(|id| !(lacks_taste && *id == "taste")).collect();
                    if !on.is_empty() {
                        io.env.insert(impeccable_context::context_cli::HOW_WE_BUILD_ENV.into(), on.join(","));
                    }
                }
            }
            // Account-served DESIGN.md fallback: only for signed-in users with `design:read`
            // and only when the resolved target repository has no local DESIGN.md.
            if impeccable_account::design_file::signed_in_for_read(io) {
                let cwd = io.cwd.to_string_lossy();
                let resolved =
                    impeccable_context::context::resolve_target_context(rest, &cwd, &io.env, true);
                if resolved.design_path.is_none() {
                    let target_origin =
                        impeccable_account::repo::Origin::read(&resolved.repo_root);
                    if let Some(key) = impeccable_account::design_file::boot_key_at(
                        io,
                        &target_origin,
                        &resolved.repo_root,
                    ) {
                        if impeccable_account::design_file::claim_refresh(io, &key) {
                            impeccable_common::proc::spawn_refresh_args(
                                io,
                                &io.cwd,
                                "design-file-refresh",
                                &["--key", &key],
                            );
                        }
                        if let Some(path) =
                            impeccable_account::design_file::boot_cached_path(io, &key)
                        {
                            io.env.insert(
                                impeccable_context::context::ACCOUNT_DESIGN_FILE_ENV.into(),
                                path.to_string_lossy().into_owned(),
                            );
                            io.env.insert(
                                impeccable_context::context::ACCOUNT_DESIGN_REPO_ROOT_ENV.into(),
                                resolved.repo_root,
                            );
                        }
                    }
                }
            }
            impeccable_hook::run_context(rest, io)
        }
        "pin" => impeccable_context::run_pin(rest, io),
        "detect-csp" => impeccable_context::run_detect_csp(rest, io),
        "palette" => impeccable_context::run_palette(rest, io),
        "surface-brief" => impeccable_context::run_surface_brief(rest, io),
        "critique-storage" => {
            let mut saved = None;
            let code = impeccable_context::critique_storage::run_with_saved(rest, io, &mut |s| {
                saved = Some(s)
            });
            if let Some(snapshot) = saved {
                let quiet = rest
                    .iter()
                    .any(|a| matches!(a.as_str(), "--quiet" | "--json" | "-json" | "--github"));
                impeccable_account::critiques::after_save(io, &snapshot, impeccable_account::critiques::Report::Critique, quiet);
            }
            // A critique's first storage call: for a Pro account whose critiques upload, its page
            // opens now and fills in when the report is saved.
            if code == 0 && rest.first().is_some_and(|a| a == "slug") {
                let cwd = io.cwd.to_string_lossy().into_owned();
                let target = rest.get(1).map(String::as_str).unwrap_or("");
                if let Some((root, slug)) = impeccable_context::critique_storage::root_and_slug(target, &cwd, &io.env) {
                    impeccable_account::critique_run::begin(io, impeccable_account::critiques::Report::Critique, &root, &slug);
                }
            }
            code
        }
        "audit-storage" => {
            let mut saved = None;
            let code = impeccable_context::critique_storage::run_audit_with_saved(rest, io, &mut |s| {
                saved = Some(s)
            });
            if let Some(snapshot) = saved {
                let quiet = rest.iter().any(|a| matches!(a.as_str(), "--quiet" | "--json" | "-json" | "--github"));
                impeccable_account::critiques::after_save(io, &snapshot, impeccable_account::critiques::Report::Audit, quiet);
            }
            if code == 0 && rest.first().is_some_and(|a| a == "slug") {
                let cwd = io.cwd.to_string_lossy().into_owned();
                let target = rest.get(1).map(String::as_str).unwrap_or("");
                if let Some((root, slug)) = impeccable_context::critique_storage::root_and_slug(target, &cwd, &io.env) {
                    impeccable_account::critique_run::begin(io, impeccable_account::critiques::Report::Audit, &root, &slug);
                }
            }
            code
        }
        "embed-prompt" => impeccable_context::run_embed_prompt(rest, io),
        "signals" | "context-signals" => impeccable_context::run_signals(rest, io),
        "design-sidecar" => impeccable_context::design_sidecar::run(rest, io),
        "doctor" => {
            let stale: Vec<(String, String)> = if rest.iter().any(|a| a == "--help" || a == "-h") {
                Vec::new()
            } else {
                crate::engine_cleanup::find_stale_path_binaries_cached(io)
                    .into_iter()
                    .map(|b| (b.path.display().to_string(), b.version))
                    .collect()
            };
            impeccable_context::doctor::run_with_stale_binaries(rest, io, &stale, VERSION)
        }
        "design-compact" => impeccable_context::run_design_compact(rest, io),
        "design-lookup" => {
            if impeccable_account::design_file::signed_in_for_read(io) {
                let cwd = io.cwd.to_string_lossy();
                let resolved =
                    impeccable_context::context::resolve_target_context(rest, &cwd, &io.env, false);
                if resolved.design_path.is_none() {
                    let target_origin =
                        impeccable_account::repo::Origin::read(&resolved.repo_root);
                    if let Some(key) = impeccable_account::design_file::boot_key_at(
                        io,
                        &target_origin,
                        &resolved.repo_root,
                    ) {
                        if let Some(path) =
                            impeccable_account::design_file::boot_cached_path(io, &key)
                        {
                            io.env.insert(
                                impeccable_context::context::ACCOUNT_DESIGN_FILE_ENV.into(),
                                path.to_string_lossy().into_owned(),
                            );
                            io.env.insert(
                                impeccable_context::context::ACCOUNT_DESIGN_REPO_ROOT_ENV.into(),
                                resolved.repo_root,
                            );
                        }
                    }
                }
            }
            impeccable_context::run_design_lookup(rest, io)
        }
        "font-fetch" => impeccable_context::run_font_fetch(rest, io),
        "concept-seed" => {
            let env = io.env.clone();
            impeccable_context::concept_seed::run_with_roll(
                rest,
                io,
                Some(&mut |qs, client_hdr, telemetry_off, timeout| {
                    impeccable_account::world::roll(
                        &env,
                        qs,
                        client_hdr,
                        telemetry_off,
                        std::time::Instant::now() + timeout,
                    )
                }),
            )
        }
        "telemetry" => impeccable_context::run_telemetry(rest, io),
        "generate-image" => impeccable_context::run_generate_image(rest, io),
        "serve-question" => impeccable_context::run_serve_question(rest, io),
        "component-review" => impeccable_context::component_review::run_with_capturer(
            rest,
            io,
            Some(&mut crate::component_capture::NativeComponentCapturer),
        ),
        // comp-fidelity verbs (crates/comp-verbs over crates/comp)
        "first-viewport" => crate::first_viewport::run(rest, io),
        "shot" => crate::shot::run(rest, io),
        "measure" => crate::measure::run(rest, io),
        "comp-spec" => impeccable_comp_verbs::run_comp_spec(rest, io),
        "comp-diff" => impeccable_comp_verbs::run_comp_diff(rest, io),
        "font-match" => {
            let mut renderer = font_render::CdpFontRenderer::from_process_env();
            impeccable_comp_verbs::run_font_match(rest, io, &mut renderer)
        }
        "capture-server" => match crate::capture_service::serve(rest) {
            Ok(()) => 0,
            Err(e) => {
                io.err(&format!("Native capture service: {e}\n"));
                1
            }
        },
        "build-phase" => {
            // Inject the organic-clip-path CSS scanner (a rule that lives in the
            // closed `core` crate) so comp-verbs stays core-free.
            let organic = |html: &str| -> Vec<(Option<String>, String)> {
                impeccable_core::checks::css_scan::scan_css_text_for_organic_clip_path(html)
                    .into_iter()
                    .map(|f| (f.selector, f.snippet))
                    .collect()
            };
            let code = match crate::capture_service::RemoteEntryRenderer::from_env(&io.env) {
                Ok(Some(renderer)) => impeccable_comp_verbs::build_phase::run_with_renderer(
                    rest,
                    io,
                    &organic,
                    Some(&renderer),
                ),
                Ok(None) => {
                    let renderer = crate::reviewed_entry::ReviewedEntryRenderer::local(
                        &io.cwd,
                        io.home().as_deref(),
                    );
                    impeccable_comp_verbs::build_phase::run_with_renderer(
                        rest,
                        io,
                        &organic,
                        Some(&renderer),
                    )
                }
                Err(e) => {
                    io.err(&format!("Native capture service: {e}\n"));
                    1
                }
            };
            if code == 0 && is_build_finish_ship(rest) {
                if let Some(hint) = foundations_connect_hint(io) {
                    io.out(&hint);
                }
            }
            code
        }
        "hook" => impeccable_hook::run_hook_with_session_lines(io, engines.html, pack.rule_pack, &mut |io, harness| {
            crate::agent_lines::for_session(io, harness);
        }),
        "hook-before-edit" => {
            impeccable_hook::run_hook_before_edit_with_pack(rest, io, engines.html, pack.rule_pack)
        }
        "hooks" | "hook-admin" => match rest.split_first() {
            Some((sub, more)) if sub == "trust" => crate::hook_trust::run_hooks_trust(more, io),
            _ => impeccable_hook::run_hook_admin(rest, io),
        },
        // A successful variant accept records the prototyping session (REN-1917), after its result is out.
        v if v.starts_with("live") => impeccable_live::run_with_accepted(v, rest, io, &mut |io, a| {
            let json = rest.iter().any(|a| matches!(a.as_str(), "--json" | "-json"));
            let silent = rest.iter().any(|a| matches!(a.as_str(), "--quiet" | "--github"));
            let quiet = json || silent;
            // live-poll streams unbuffered, so its accepted event carries the page itself (REN-2403).
            // The upload runs on its own thread: the event waits two seconds at most, even when
            // DNS stalls (ureq leaves lookups unbounded), and a slow upload still finishes behind it.
            if json && v.ends_with("poll") {
                let (cwd, env) = (io.cwd.clone(), io.env.clone());
                let (tx, rx) = std::sync::mpsc::channel();
                std::thread::spawn(move || {
                    let (mut io, _) = Io::captured("", cwd, env);
                    let (_, urls) = impeccable_account::receipt::capture(|| {
                        impeccable_account::prototypes::after_accept_quiet(&mut io, &a.session_id, &a.root, &a.target, a.variants, (&a.accepted_at, a.accepted_ms), true)
                    });
                    let _ = tx.send(urls.into_iter().next());
                });
                let url = rx.recv_timeout(std::time::Duration::from_secs(2)).ok().flatten();
                return url.filter(|_| !silent);
            }
            impeccable_account::prototypes::after_accept_quiet(io, &a.session_id, &a.root, &a.target, a.variants, (&a.accepted_at, a.accepted_ms), quiet);
            None
        }),
        // `npx impeccable src/` shorthand: a path-shaped, flag, URL, or existing
        // first arg is a detect target (cli.js looksLikeDetectTarget).
        v if impeccable_detect::looks_like_detect_target(v, &io.cwd.to_string_lossy()) => {
            detect(args, io, &engines, pack.rule_pack)
        }
        "init" => {
            io.err(impeccable_detect::INIT_MESSAGE);
            1
        }
        // A near miss of `journeys`, for a machine whose plan has it; anyone else gets the line below.
        v if matches!(v, "journey" | "persona" | "personas") && plan_commands_here(io) => {
            io.err(&format!("Unknown command: \"{v}\". Did you mean `impeccable journeys`? See: impeccable journeys --help\n"));
            2
        }
        other => {
            io.err(&format!(
                "Unknown command: \"{other}\"\n\nTo see a list of supported commands, run:\n  impeccable --help\n"
            ));
            1
        }
    }
}

/// `detect`, then DESIGN.md sync of a full scan once the output is out. It never changes what detect printed or its
/// exit code. Hook scans don't come through here.
fn detect(
    args: &[String],
    io: &mut Io,
    engines: &impeccable_detect::Engines,
    rule_pack: Option<&'static dyn impeccable_core::rule_pack::RulePack>,
) -> i32 {
    use std::io::Write;
    let wants_help = args.iter().any(|a| a == "--help");
    if !wants_help {
        if args.iter().any(|a| a == "--fix") {
            return impeccable_distill::run_detect_fix(args, io);
        }
        if args.iter().any(|a| a == "--write") {
            io.err("Error: --write requires --fix\n");
            return 1;
        }
        if args
            .iter()
            .any(|a| a == "--rule" || a.starts_with("--rule="))
        {
            io.err("Error: --rule requires --fix\n");
            return 1;
        }
    }
    let quiet = args
        .iter()
        .any(|a| matches!(a.as_str(), "--quiet" | "--json" | "-json" | "--github"));
    // Most runs can't upload (signed out, CI, declined): those don't pay for a report.
    if !impeccable_account::design_sync::wanted(io, quiet) {
        return impeccable_detect::cli::run_detect_with_pack(args, io, engines, rule_pack);
    }
    let mut report = None;
    let code =
        impeccable_detect::cli::run_detect_reporting(args, io, engines, rule_pack, &mut report);
    if let Some(full) = report {
        let _ = io.stdout.flush();
        let _ = io.stderr.flush();
        impeccable_account::design_sync::after_scan(io, std::path::Path::new(&full.root), quiet);
    }
    code
}

/// A person at a terminal ends a sign-in on one tidy summary of where things stand; anything else ends as before.
pub(crate) fn sign_in_summary(io: &mut Io, setup: Option<&serde_json::Value>) {
    let Some(steps) = impeccable_common::steps::Steps::new(io) else {
        return;
    };
    let rows = sign_in_summary_rows(io, setup);
    steps.summary(io, "You're signed in", &rows);
}

fn sign_in_summary_rows(io: &Io, setup: Option<&serde_json::Value>) -> Vec<(&'static str, String)> {
    let mut rows = vec![];
    if let Ok(account) = impeccable_account::config::Account::from_env(&io.env) {
        rows.push((
            "Account",
            impeccable_account::setup_status::account_label(&account, setup),
        ));
    }
    if let Some(said) = crate::loop_install::last_loop() {
        rows.push(("Loop", said));
    }
    rows
}

/// Lets Chrome start the browser relay (REN-2053): the launcher and each present browser's host manifest. Install
/// prints what changed; a failure is named and never fails it. `args` are the verb's own: asking for
/// help changes nothing.
/// Runs `f` with everything it prints sent to stderr.
fn on_stderr<T>(io: &mut Io, f: impl FnOnce(&mut Io) -> T) -> T {
    use std::{cell::RefCell, io::Write, rc::Rc};
    struct Shared(Rc<RefCell<Box<dyn Write>>>);
    impl Write for Shared {
        fn write(&mut self, b: &[u8]) -> std::io::Result<usize> { self.0.borrow_mut().write(b) }
        fn flush(&mut self) -> std::io::Result<()> { self.0.borrow_mut().flush() }
    }
    let err = Rc::new(RefCell::new(std::mem::replace(&mut io.stderr, Box::new(std::io::sink()))));
    let out = std::mem::replace(&mut io.stdout, Box::new(Shared(err.clone())));
    io.stderr = Box::new(Shared(err.clone()));
    let result = f(io);
    io.stdout = out;
    io.stderr = Box::new(std::io::sink());
    io.stderr = Rc::try_unwrap(err).ok().expect("no other writer holds stderr").into_inner();
    result
}

fn install_is_dry_run(flags: &[String]) -> bool {
    flags.iter().any(|a| a == "--dry-run")
}

fn register_browser_host(args: &[String], io: &mut Io) {
    // CI runs install in throwaway machines: no browser to register with, and no files left behind.
    if io.env.get("CI").is_some_and(|v| !v.is_empty()) || args.iter().any(|a| a == "-h" || a == "--help") {
        return;
    }
    let Some(home) = impeccable_account::config::impeccable_home(&io.env) else { return };
    let user_home = home.parent().map(std::path::Path::to_path_buf).unwrap_or_default();
    let user_home = io.env.get("HOME").filter(|h| !h.is_empty()).map(std::path::PathBuf::from).unwrap_or(user_home);
    let config_home = io.env.get("XDG_CONFIG_HOME").filter(|v| !v.is_empty()).map(std::path::PathBuf::from);
    for line in impeccable_mcp::host_setup::register(&user_home, &home, config_home.as_deref()) {
        let _ = writeln!(io.stdout, "{line}");
    }
}

/// Whether this invocation is a scan the Pro engine may take over: the
/// verbs that run rule packs (`detect`, its path shorthand, and the hooks).
/// `detect --before` / `--kept` / `--element` run no rules, and a Pro build
/// older than those flags would ignore them and scan instead, so they stay here.
pub fn is_scan(args: &[String], io: &Io) -> bool {
    if args.iter().any(|a| {
        a == "--before" || a == "--kept" || a == "--element" || a.starts_with("--element=")
    }) {
        return false;
    }
    match args.first().map(String::as_str) {
        Some("detect" | "hook" | "hook-before-edit") => true,
        // Chrome starting the extension's native host: never a path to scan, never through Pro dispatch.
        Some(v) if impeccable_mcp::browser::is_extension_origin(v) => false,
        Some(v) if !KNOWN_VERBS.contains(&v) && !v.starts_with("live") => {
            impeccable_detect::looks_like_detect_target(v, &io.cwd.to_string_lossy())
        }
        _ => false,
    }
}

/// The named verbs `run` matches before the detect shorthand (other than the
/// scan verbs), so a same-named path in the working directory never makes
/// one of them a scan.
const KNOWN_VERBS: &[&str] = &[
    "--help",
    "-h",
    "--version",
    "-v",
    "engine-probe",
    "try",
    "motion-capture",
    "ignores",
    "ignore",
    "login",
    "logout",
    "pro",
    "whoami",
    "status",
    "world",
    "journeys",
    "setup",
    "setup-report",
    "design-refresh",
    "design-file-refresh",
    "critiques",
    "critiques-refresh",
    "critique-frames",
    "taste",
    "taste-refresh",
    "pro-refresh",
    "sign-in-offer-refresh",
    "plan-refresh",
    "agents",
    "loop",
    "designer",
    "designer-hook",
    "switches",
    "harnesses",
    "agent-lines",
    "switches-refresh",
    "agent-lines-refresh",
    "walkthrough",
    "mcp",
    "skills",
    "help",
    "install",
    "link",
    "update",
    "check",
    "context",
    "pin",
    "detect-csp",
    "palette",
    "surface-brief",
    "critique-storage",
    "audit-storage",
    "embed-prompt",
    "signals",
    "context-signals",
    "design-sidecar",
    "doctor",
    "design-compact",
    "design-lookup",
    "font-fetch",
    "concept-seed",
    "telemetry",
    "generate-image",
    "serve-question",
    "component-review",
    "first-viewport",
    "shot",
    "measure",
    "comp-spec",
    "comp-diff",
    "font-match",
    "capture-server",
    "build-phase",
    "hooks",
    "hook-admin",
    "init",
];

// --- browser engine (crates/browser) -------------------------------------
/// The URL engine, built once from the process environment (browser
/// discovery reads `IMPECCABLE_BROWSER` / `PUPPETEER_EXECUTABLE_PATH` /
/// `CHROME_PATH`, sandbox flags read `CI`).
fn url_engine() -> &'static impeccable_browser::BrowserEngine {
    static ENGINE: std::sync::OnceLock<impeccable_browser::BrowserEngine> =
        std::sync::OnceLock::new();
    ENGINE.get_or_init(impeccable_browser::BrowserEngine::from_process_env)
}
// -------------------------------------------------------------------------

#[cfg(test)]
mod verb_tests {
    #[test]
    fn taste_refresh_is_a_known_internal_verb() {
        assert!(super::KNOWN_VERBS.contains(&"taste-refresh"));
    }

    /// Catches (review, Greptile and Cursor): a verb `run` handles by name but
    /// missing from `KNOWN_VERBS`, so a same-named path in the working
    /// directory sends it through Pro dispatch as if it were a scan.
    #[test]
    fn every_named_verb_is_known_or_a_scan() {
        let src = include_str!("router.rs");
        let body = &src[src.find("pub fn run(").unwrap()..src.find("pub fn is_scan(").unwrap()];
        let mut named = Vec::new();
        for line in body.lines() {
            let line = line.trim_start();
            let Some((arm, _)) = line.split_once("=>") else {
                continue;
            };
            if !arm.starts_with('"') {
                continue;
            }
            named.extend(
                arm.split('|')
                    .map(|v| v.trim().trim_matches('"').to_string()),
            );
        }
        assert!(named.len() > 30, "parsed {named:?}");
        let scans = ["detect", "hook", "hook-before-edit"];
        let missing: Vec<_> = named
            .iter()
            .filter(|v| !scans.contains(&v.as_str()) && !super::KNOWN_VERBS.contains(&v.as_str()))
            .collect();
        assert!(
            missing.is_empty(),
            "verbs run handles but KNOWN_VERBS lacks: {missing:?}"
        );
    }

    /// The wiring check runs no rules, so it never goes to a Pro build that
    /// may predate its flags (#1291).
    #[test]
    fn the_wiring_check_is_not_a_scan() {
        let (io, _) = impeccable_common::Io::captured("", std::env::temp_dir(), Default::default());
        let args = |a: &[&str]| a.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        assert!(super::is_scan(&args(&["detect", "page.html"]), &io));
        assert!(!super::is_scan(&args(&["detect", "--before", "page.html"]), &io));
        assert!(!super::is_scan(&args(&["detect", "--element", ".hero", "http://localhost:5173"]), &io));
        assert!(!super::is_scan(&args(&["detect", "--element=.hero", "http://localhost:5173"]), &io));
        assert!(!super::is_scan(&args(&["detect", "--kept", "--json", "page.html"]), &io));
        assert!(!super::is_scan(&args(&["--kept", "page.html"]), &io));
    }

    /// Catches asking install or update for help registering a browser host, and CI leaving one behind (#1533).
    #[test]
    fn help_and_ci_register_no_browser_host() {
        let home = std::env::temp_dir().join(format!("imp-router-host-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&home);
        let launcher = home.join(".impeccable/browser/host");
        let run = |args: &[&str], ci: bool| {
            let mut env: std::collections::HashMap<String, String> = [("HOME".to_string(), home.to_string_lossy().into_owned())].into();
            if ci {
                env.insert("CI".into(), "true".into());
            }
            let (mut io, _) = impeccable_common::Io::captured("", std::env::temp_dir(), env);
            super::register_browser_host(&args.iter().map(|s| s.to_string()).collect::<Vec<_>>(), &mut io);
        };
        // A verified engine in the cache, so only help and CI stand in the way.
        let bin = home.join(".impeccable/bin/1.0.0/impeccable");
        std::fs::create_dir_all(bin.parent().unwrap()).unwrap();
        std::fs::write(&bin, b"#!/bin/sh\n").unwrap();
        std::thread::sleep(std::time::Duration::from_millis(1100));
        std::fs::write(bin.with_file_name("impeccable.verified"), b"abc 10\n").unwrap();
        run(&["--help"], false);
        run(&["-y"], true);
        assert!(!launcher.exists());
        run(&["-y"], false);
        assert_eq!(launcher.exists(), cfg!(unix));
        let _ = std::fs::remove_dir_all(&home);
    }

    /// `--dry-run` must not register a browser host, trust hooks, or consolidate
    /// the engine cache, even on exit 0, through both `install` and `skills install`.
    #[test]
    fn install_dry_run_skips_post_install_side_effects() {
        let root = std::env::temp_dir().join(format!("imp-router-dry-run-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let home = root.join("home");
        let project = root.join("project");
        std::fs::create_dir_all(project.join(".git")).unwrap();
        std::fs::create_dir_all(&home).unwrap();
        let bin = home.join(".impeccable/bin/1.0.0/impeccable");
        std::fs::create_dir_all(bin.parent().unwrap()).unwrap();
        std::fs::write(&bin, b"#!/bin/sh\n").unwrap();
        std::thread::sleep(std::time::Duration::from_millis(1100));
        std::fs::write(bin.with_file_name("impeccable.verified"), b"abc 10\n").unwrap();

        let env = || {
            let mut env: std::collections::HashMap<String, String> = std::collections::HashMap::new();
            env.insert("HOME".into(), home.to_string_lossy().into_owned());
            env.insert("USERPROFILE".into(), home.to_string_lossy().into_owned());
            env
        };
        let args = |argv: &[&str]| argv.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        let invocations = [
            args(&["install", "--dry-run", "-y", "--providers=claude", "--scope=project", "--no-hooks", "--channel=beta"]),
            args(&["skills", "install", "--dry-run", "-y", "--providers=claude", "--scope=project", "--no-hooks"]),
        ];
        for argv in invocations {
            let (mut io, cap) = impeccable_common::Io::captured("", project.clone(), env());
            let code = super::run(&argv, &mut io, super::InstalledPack::NONE);
            let stdout = String::from_utf8_lossy(&cap.stdout.borrow()).into_owned();
            assert_eq!(code, 0, "{argv:?}\n{stdout}");
            assert!(stdout.contains("Dry run: nothing will be written."), "{argv:?}\n{stdout}");
            assert!(!project.join(".claude").exists(), "{argv:?} wrote skill files");
            assert!(!home.join(".impeccable/browser/host").exists(), "{argv:?} registered a browser host");
            assert!(!home.join(".impeccable/config.json").exists(), "{argv:?} wrote user config");
        }
        let _ = std::fs::remove_dir_all(&root);
    }
}

#[cfg(test)]
#[path = "../../account/tests/support/fake.rs"]
mod receipt_fake;

#[cfg(test)]
mod receipt_tests {
    use super::*;

    #[test]
    fn report_json_with_reports_off_names_no_path() {
        let fake = super::receipt_fake::Fake::start();
        let env = fake.env("receipt-off");
        let root = std::path::PathBuf::from(&env["IMPECCABLE_HOME"]);
        std::fs::create_dir_all(root.join(".impeccable")).unwrap();
        std::fs::write(root.join(".impeccable/config.json"), r#"{"reports":{"enabled":false}}"#).unwrap();
        std::fs::write(root.join("body.md"), "Report").unwrap();
        let mut env = env;
        env.insert("IMPECCABLE_CRITIQUE_META".into(), r#"{"target":"Home","total_score":24,"max_score":40,"p0_count":0,"p1_count":0}"#.into());
        let (mut io, cap) = Io::captured("", root.clone(), env);
        let body = root.join("body.md").to_string_lossy().into_owned();
        let args = ["critique-storage", "write", "home", body.as_str(), "--json"].map(str::to_owned);
        assert_eq!(run(&args, &mut io, InstalledPack::NONE), 0);
        let output: serde_json::Value = serde_json::from_slice(&cap.stdout.borrow()).unwrap();
        assert_eq!(output["reportsOff"], true, "{output}");
        assert!(output.get("path").is_none(), "{output}");
    }

    #[test]
    fn streaming_live_commands_are_never_buffered() {
        let home = super::receipt_fake::temp_home("receipt-stream-predicate");
        let (io, _) = Io::captured("", home.clone(), Default::default());
        for verb in ["live-poll", "live-server", "live-generate", "serve-question", "mcp", "hook"] {
            std::fs::create_dir_all(home.join(verb)).unwrap();
            for flags in [vec!["--json"], vec!["--stream", "--json"]] {
                let args = std::iter::once(verb).chain(flags).map(str::to_owned).collect::<Vec<_>>();
                assert!(!buffers_upload_json(&args, &io), "{args:?}");
            }
        }
        assert!(buffers_upload_json(&["live-accept".into(), "--json".into()], &io));
        std::fs::remove_dir_all(home).unwrap();
    }

    #[test]
    fn local_report_json_does_not_require_an_upload() {
        let home = super::receipt_fake::temp_home("local-report-json");
        let body = home.join("body.md");
        std::fs::write(&body, "Report").unwrap();
        for verb in ["critique-storage", "audit-storage"] {
            for opted_out in [false, true] {
                let mut env = std::collections::HashMap::from([
                    ("IMPECCABLE_HOME".into(), home.to_string_lossy().into_owned()),
                ]);
                if opted_out { env.insert("DO_NOT_TRACK".into(), "1".into()); }
                let (mut io, cap) = Io::captured("", home.clone(), env);
                let args = [verb, "write", "home", body.to_str().unwrap(), "--json"].map(str::to_owned);
                assert_eq!(run(&args, &mut io, InstalledPack::NONE), 0);
                let value: serde_json::Value = serde_json::from_slice(&cap.stdout.borrow()).unwrap();
                assert!(std::path::Path::new(value["path"].as_str().unwrap()).is_file());
                assert_eq!(value.as_object().unwrap().len(), 1);
                assert!(cap.stderr.borrow().is_empty());
            }
        }
        std::fs::remove_dir_all(home).unwrap();
    }

    #[test]
    fn report_json_carries_the_server_url_without_extra_output() {
        let fake = super::receipt_fake::Fake::start();
        fake.knobs.lock().unwrap().critiques = true;
        let mut env = fake.env("receipt-json");
        impeccable_account::login(&env, &mut |u| super::receipt_fake::browser(u), std::time::Duration::from_secs(10)).unwrap();
        let account = impeccable_account::config::Account::from_env(&env).unwrap();
        impeccable_account::uploads::seed(&account, &impeccable_account::uploads::Kind::ALL);
        let root = std::path::PathBuf::from(&env["IMPECCABLE_HOME"]);
        std::fs::write(root.join("body.md"), "Report").unwrap();
        env.insert("IMPECCABLE_CRITIQUE_META".into(), r#"{"target":"Home","total_score":24,"max_score":40,"p0_count":0,"p1_count":0}"#.into());
        let (mut io, cap) = Io::captured("", root.clone(), env.clone());
        let body = root.join("body.md").to_string_lossy().into_owned();
        let args = ["critique-storage", "write", "home", body.as_str(), "--json"].map(str::to_owned);
        let code = run(&args, &mut io, InstalledPack::NONE);
        assert_eq!(code, 0, "{}", String::from_utf8_lossy(&cap.stderr.borrow()));
        let output: serde_json::Value = serde_json::from_slice(&cap.stdout.borrow()).unwrap();
        assert!(output["savedTo"].as_str().unwrap().contains("/app/-/critiques?report="));
        assert!(output["path"].as_str().is_some());
        assert!(cap.stderr.borrow().is_empty());
        fake.route("POST", "/cli/v1/critiques", 500, vec![], "{}");
        let before = fake.hits("/cli/v1/critiques");
        for verb in ["critique-storage", "audit-storage"] {
            env.insert("IMPECCABLE_REPORT_META".into(), format!(
                "{{\"target\":\"Home\",\"total_score\":16,\"max_score\":{},\"p0_count\":0,\"p1_count\":0}}",
                if verb == "audit-storage" { 20 } else { 40 },
            ));
            let (mut io, cap) = Io::captured("", root.clone(), env.clone());
            let args = [verb, "write", "home", body.as_str(), "--json"].map(str::to_owned);
            assert_eq!(run(&args, &mut io, InstalledPack::NONE), 0);
            let output: serde_json::Value = serde_json::from_slice(&cap.stdout.borrow()).unwrap();
            assert!(output["path"].as_str().is_some());
            assert!(output.get("savedTo").is_none());
            assert!(cap.stderr.borrow().is_empty());
        }
        // Each 500 triggers one transient retry, so two saves produce four POST attempts.
        assert_eq!(fake.hits("/cli/v1/critiques"), before + 4);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn build_finish_foundations_hint_shows_only_for_pro_without_github_remote() {
        let root = std::env::temp_dir().join(format!("impeccable-foundations-hint-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let plain = root.join("plain");
        let gh_repo = root.join("gh-repo");
        let home = root.join("impeccable-home");
        std::fs::create_dir_all(&plain).unwrap();
        std::fs::create_dir_all(&gh_repo).unwrap();
        let git = |args: &[&str]| {
            assert!(
                std::process::Command::new("git")
                    .args(args)
                    .current_dir(&gh_repo)
                    .status()
                    .unwrap()
                    .success(),
                "{args:?}"
            );
        };
        git(&["init", "-q"]);
        git(&["remote", "add", "origin", "https://github.com/acme/demo.git"]);

        let base_env = |issuer: Option<&str>| {
            let mut env = std::collections::HashMap::from([
                ("IMPECCABLE_HOME".into(), home.to_string_lossy().into_owned()),
            ]);
            if let Some(url) = issuer {
                env.insert("IMPECCABLE_ACCOUNT_URL".into(), url.into());
            }
            env
        };

        // Signed out: never shows Foundations hint.
        let (io_out, _) = Io::captured("", plain.clone(), base_env(None));
        assert_eq!(foundations_connect_hint(&io_out), None);

        // Seed a signed-in Pro account with sign-in offered for production and staging.
        let seed_pro = |env: &std::collections::HashMap<String, String>| {
            let account = impeccable_account::config::Account::from_env(env).unwrap();
            let dir = account.dir();
            impeccable_account::store::private_dir(&dir).unwrap();
            let future = impeccable_account::session::now() + 3_600;
            impeccable_account::store::write_private(&dir.join("plan"), format!("pro {future}\n").as_bytes()).unwrap();
            let state = serde_json::json!({
                "schema": 1,
                "issuer": account.issuer,
                "backend": "file",
                "generation": 1,
                "signed_in": true,
                "token_endpoint": format!("{}/oauth/token", account.issuer),
                "login": 1,
            });
            impeccable_account::store::write_private(&dir.join("state.json"), state.to_string().as_bytes()).unwrap();
            impeccable_account::store::write_private(&dir.join("sign-in-open"), format!("1 {future}\n").as_bytes()).unwrap();
        };

        let prod_env = base_env(None);
        seed_pro(&prod_env);
        let (io_plain, _) = Io::captured("", plain.clone(), prod_env.clone());
        let line = foundations_connect_hint(&io_plain).expect("plain folder with Pro gets hint");
        assert!(line.contains("Foundations") && line.contains("https://app.impeccable.style/app/-/connect"), "{line}");

        // GitHub-connected repo stays silent.
        let (io_gh, _) = Io::captured("", gh_repo.clone(), prod_env);
        assert_eq!(foundations_connect_hint(&io_gh), None);

        // Staging account points to the staging connect URL.
        let staging_env = base_env(Some("https://api.impeccable-staging.style"));
        seed_pro(&staging_env);
        let (io_staging, _) = Io::captured("", plain.clone(), staging_env);
        let staging_line = foundations_connect_hint(&io_staging).expect("staging plain folder gets hint");
        assert!(staging_line.contains("https://app.impeccable-staging.style/app/-/connect"), "{staging_line}");

        // Only `finish --disposition ship` (non-JSON) triggers the hint.
        assert!(is_build_finish_ship(&["finish".into(), "--disposition".into(), "ship".into()]));
        assert!(is_build_finish_ship(&["finish".into(), "--disposition=ship".into()]));
        assert!(!is_build_finish_ship(&["finish".into(), "--disposition".into(), "fix".into()]));
        assert!(!is_build_finish_ship(&["status".into()]));
        assert!(!is_build_finish_ship(&["finish".into(), "--disposition".into(), "ship".into(), "--json".into()]));

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn sign_in_summary_account_row_shows_signed_in_person_name() {
        let env = std::collections::HashMap::from([("IMPECCABLE_HOME".into(), "/tmp/impeccable-test".into())]);
        let (io, _) = Io::captured("", std::path::PathBuf::from("."), env);
        let setup = serde_json::json!({
            "version": 1,
            "person": { "name": "Jane Doe", "login": "janedoe" },
            "places": []
        });
        let rows = sign_in_summary_rows(&io, Some(&setup));
        assert_eq!(rows[0], ("Account", "Jane Doe (@janedoe)".to_string()));
        let fallback = sign_in_summary_rows(&io, None);
        assert_eq!(fallback[0], ("Account", "Impeccable".to_string()));
    }
}

fn is_build_finish_ship(rest: &[String]) -> bool {
    rest.first().map(String::as_str) == Some("finish")
        && !rest.iter().any(|a| a == "--json")
        && (rest.windows(2).any(|w| w[0] == "--disposition" && w[1] == "ship")
            || rest.iter().any(|a| a == "--disposition=ship"))
}

fn foundations_connect_url(io: &Io) -> Option<String> {
    impeccable_account::plan_hint::at_boot(io)?;
    if impeccable_account::repo::github_repository(&io.cwd.to_string_lossy()).is_some() {
        return None;
    }
    let home = impeccable_account::config::Account::from_env(&io.env)
        .ok()
        .and_then(|a| a.home_url())
        .unwrap_or("https://app.impeccable.style/app");
    Some(format!("{home}/-/connect"))
}

fn foundations_connect_hint(io: &Io) -> Option<String> {
    let url = foundations_connect_url(io)?;
    Some(format!(
        "Foundations checks your code for the basics every good app needs. To start yours, push this folder to GitHub and connect it at {url}.\n"
    ))
}

/// `impeccable --help` lists only free commands (REN-3177): Pro's are explained by `impeccable pro`,
/// whose row shows once sign-in is open (the boot cache only, no network; missing or stale is closed).
/// Before launch nothing may reveal Pro. A machine signed in to a plan that has those commands
/// sees them too ([`plan_commands_here`]), so an agent reading help finds them.
fn root_usage(io: &Io) -> String {
    help_for(
        impeccable_account::sign_in_offered_cached(io),
        plan_commands_here(io),
    )
}

fn help_for(open: bool, paid: bool) -> String {
    let mut help = String::new();
    for line in impeccable_detect::ROOT_USAGE.lines() {
        if !open && row_verb(line) == Some("pro") {
            continue;
        }
        if paid && line == "Options:" {
            help.push_str(&plan_commands());
            help.push('\n');
        }
        help.push_str(line);
        help.push('\n');
    }
    help
}

/// Whether this sign-in's last-known plan has the commands `impeccable pro` lists, from files
/// alone even past the copy's day. Only then does a lapsed copy start the background
/// `plan-refresh` `context` starts, so the next run follows the service; signed out, Free and
/// sign-in closed start nothing.
fn plan_commands_here(io: &Io) -> bool {
    let paid = impeccable_account::plan_hint::last_known(io).is_some();
    if paid && impeccable_account::plan_hint::claim_refresh(io) {
        crate::setup_report::spawn_refresh(io, "plan-refresh");
    }
    paid
}

/// The commands a plan adds, as `impeccable pro` lists them (`login` aside: it's signed in),
/// `journeys` first.
fn plan_rows() -> Vec<&'static str> {
    let usage: &'static str = impeccable_detect::PRO_USAGE;
    let mut rows: Vec<_> = usage.lines().filter(|l| row_verb(l).is_some_and(|v| v != "login")).collect();
    rows.sort_by_key(|l| row_verb(l) != Some("journeys"));
    rows
}

fn plan_commands() -> String {
    let rows: String = plan_rows().into_iter().map(|r| format!("{r}\n")).collect();
    format!("Your plan adds:\n{rows}")
}

fn row_verb(line: &str) -> Option<&str> {
    line.strip_prefix("  ").and_then(|r| r.split_whitespace().next())
}

/// Whether `verb` + `rest` may schedule detached background workers
/// (`setup-report`, `taste-refresh`). Explicitly excludes `agents running`,
/// which Loop polls every 30 seconds.
pub(crate) fn schedules_background(verb: &str, rest: &[String]) -> bool {
    if verb == "agents" && rest.first().map(String::as_str) == Some("running") {
        return false;
    }
    matches!(
        verb,
        "context"
            | "detect"
            | "doctor"
            | "whoami"
            | "agents"
            | "skills"
            | "install"
            | "update"
            | "check"
    )
}

#[cfg(test)]
mod router_schedule_tests {
    use super::schedules_background;

    #[test]
    fn agents_running_never_schedules_background_workers() {
        assert!(!schedules_background("agents", &["running".into(), "--json".into()]));
        assert!(!schedules_background("agents", &["running".into()]));
        assert!(schedules_background("agents", &["list".into()]));
        assert!(schedules_background("context", &[]));
        assert!(!schedules_background("loop", &["status".into()]));
        assert!(!schedules_background("mcp", &[]));
    }
}
