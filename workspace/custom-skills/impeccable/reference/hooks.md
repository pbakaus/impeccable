# /impeccable hooks

Manage the **design detector hook** for the current project.

The hook runs the design detector on direct edits to UI files (`.tsx`, `.jsx`, `.html`, `.vue`, `.svelte`, `.astro`, `.css`, `.scss`, `.sass`, `.less`, plus `.ts` and `.js` in projects with PRODUCT.md, DESIGN.md, or `.impeccable/`). Rules run in two tiers: per-edit scans flag immediate mechanical defects (broken images, overflow, contrast failures, gradient text, glow shadows, design-system drift), while broader taste and rhythm checks run once in a deduplicated `Stop` deep pass over touched UI files (silent when clean). Set `hook.perEditRules: "all"` in `.impeccable/config.json` to run every rule per edit. On Claude Code, Codex, Hermes Agent (`pre_verify`), Pi (`agent_before_settle`), and DeepSeek Harness (`agent/turn-stopping`), the Stop pass runs automatically; Grok Build and GitHub Copilot run the full detector per edit because their stop events do not return model context. Clean plain `.ts`/`.js` files stay silent unless an issue fires; clean UI files emit a short ack unless `hook.quiet: true`. Reflexes no scanner catches live in [craft-floor.md](craft-floor.md); unwired sessions receive `MANUAL_DETECTOR_REQUIRED` from `impeccable context` for one end-of-session detector run.

**Config and scope.** Shared settings live in `.impeccable/config.json` under `hook` (`enabled`, `quiet`, `auditLog`, `perEditRules`) and `detector` (`ignoreRules`, `ignoreFiles`, `ignoreValues`, `designSystem.enabled`, `extensions`). Developer overrides and install consent (`hook.consent`) live in gitignored `.impeccable/config.local.json`. Legacy env overrides (`IMPECCABLE_HOOK_DISABLED`, `IMPECCABLE_HOOK_QUIET`, `IMPECCABLE_HOOK_LOG`) still win when set. Add server template stacks under `detector.extensions` as `{ "ext": ".blade.php", "engine": "html" }` (`engine` defaults to `"html"` or accepts `"text"`; suffix matching supports double extensions like `.html.erb` and adds to built-ins). Manual `workspace/custom-skills/impeccable/scripts/impeccable detect` reads the same `detector` filters (`--no-config` bypasses them; `workspace/custom-skills/impeccable/scripts/impeccable ignores` edits them directly); `hook.enabled` affects automatic hooks only.

**Supported harnesses and manifests:**
- **Claude Code**: project `.claude/settings.local.json` (shared `.claude/settings.json` honored in place) or user `$CLAUDE_CONFIG_DIR/settings.json` (default `~/.claude/settings.json`). Without a project skill, `hooks on` wires the active account's skill using its absolute path (an explicit `CLAUDE_CONFIG_DIR` is exclusive and relative paths resolve from cwd).
- **Codex**: `.codex/hooks.json` or `$CODEX_HOME/hooks.json` (default `~/.codex/hooks.json`); approve once via `/hooks`.
- **Grok Build**: `.cursor/hooks.json` or `~/.cursor/hooks.json` (`postToolUse` on `Write` returning `additional_context`; legacy `preToolUse` gates migrate on `hooks on`, `impeccable update`, or `impeccable doctor --fix`; confirm Settings, then Hooks is enabled).
- **GitHub Copilot**: committed `.github/hooks/impeccable.json` (CLI loads it once committed to the default branch; cloud agent reads it from the repo).
- **Hermes Agent**: `~/.hermes/plugins/impeccable-design-hook` enabled via `hermes plugins enable impeccable-design-hook` (project launchers need `hermes skills trust`); per-edit findings arrive in the `write_file`/`patch` `impeccable` field.
- **Pi** (0.87.0+): `impeccable-design-hook` extension in `.pi/extensions/` or `~/.pi/agent/extensions/`, loaded on `/reload`; per-edit findings join `write`/`edit` results.
- **DeepSeek Harness**: `impeccable-design-hook` bundle in the skill; add it once from Plugins → Add plugin.
- **Gemini**: `.gemini/settings.json` (merges comments safely, backs up to `settings.json.bak`, leaves invalid JSON untouched) for session/completion hooks only, no per-edit detector; `BeforeTool` rewrites `build-phase` on macOS and Linux only (not Windows).

`status` checks actual current event entries and matchers (reporting legacy, partial, or missing manifests as unwired and naming `impeccable hooks on` when enabled but unwired). When `hook.consent` is `"accepted"` in local `config.local.json` and the hook is enabled, `impeccable context` auto-repairs missing or stale manifests for installed skills without touching unrelated hooks or malformed files (shared config consent never authorizes writes; disabled hooks stay disabled; without local consent `MANUAL_DETECTOR_REQUIRED` remains). DeepSeek Harness has no manifest: `status` reads the profile bundle list; a patch disable wins.

## Routing

First argument is the action (default: `status`).

| Action | What it does |
|---|---|
| `status` | Print hook state, shared/local config paths, ignores, env overrides, and actual manifest wiring per harness. |
| `on` | Set `hook.enabled: true`, record local consent as accepted, and install or repair manifests for installed skills. |
| `off` | Set `hook.enabled: false` in `.impeccable/config.json`. |
| `ignore-rule <id>` | Append `<id>` to `detector.ignoreRules` (`overused-font` requires `--all-values`); project-wide suppression. |
| `ignore-file <glob>` | Append `<glob>` to `detector.ignoreFiles`; suppresses **every** rule for matching files. |
| `ignore-value <id> <value> [--shared] [--reason '...']` | Append a shared rule/value suppression to `.impeccable/config.json`. |
| `ignore-value <id> <value> --local [--reason '...']` | Append a private suppression to `.impeccable/config.local.json`. |
| `ignore-value <id> '*' --file <glob> [--file <glob>...]` | Disable one rule in matching files only (bare `'*'` without `--file` is refused). |
| `reset` | Remove project config, dedup cache, Grok Build pending queue, and hook entries from every manifest `on` manages (never touches team-shared `.claude/settings.json`). |

## Flow

1. Resolve the action (default `status`) and run verbatim:

   ```bash
   workspace/custom-skills/impeccable/scripts/impeccable hooks <action> [args...]
   ```

2. On `off`, add one line: "Done. New edits will not trigger the design hook in this project until you run `/impeccable hooks on`."
3. On `on`, report what was installed or repaired. If no skill folders were found or settings were skipped, surface that without claiming the hook will run; otherwise note that the harness must reload settings and satisfy trust requirements. On Hermes Agent, `on` cannot install or enable the plugin: if `impeccable context` printed `MANUAL_DETECTOR_REQUIRED`, tell the user to run `npx impeccable install` and `hermes plugins enable impeccable-design-hook`. On Pi: `npx impeccable install`, then `/reload`.
4. On `ignore-value`, `ignore-file`, or `ignore-rule`, print the output (default is shared `.impeccable/config.json`; pass `--local` only when asked for a private exception).
5. On `status`, print the output without commentary unless asked a follow-up.

## Triage findings

The hook never writes ignore config; route every exception through `impeccable hooks`. Triage each finding into three outcomes:
- **Real design problem**: fix it; never add an ignore to skip a fix.
- **Confident false positive or sanctioned exception**: persist the narrowest ignore yourself and disclose it. Name concrete evidence in `--reason` as `'<who decided: evidence>'` (demo/fixture, bad-design docs, literal domain motion, or an actual user confirmation; write "user confirmed" only when they did).
- **Unsure**: leave it standing with a one-line reason; ask only when you cannot decide.

Self-serve stops at `ignore-value`; ask the user before adding `ignore-file` or `ignore-rule`. Follow the narrowest-scope ladder:
1. **Value-specific** (`overused-font`, `bounce-easing`, or any line printing `ignore-value <rule> <value>`): run `impeccable hooks ignore-value` with `--reason` (never `ignore-rule overused-font` for one font).
2. **One rule in one file** (no value command, such as `side-tab`): inspect with `workspace/custom-skills/impeccable/scripts/impeccable detect <path>`, then run `impeccable hooks ignore-value <id> '*' --file '<path>' --reason '...'`.
3. **Whole file** (`ignore-file <path>`): only when the entire file is out of review scope (fixture, generated artifact, deliberate slop demo); it silences all current and future rules permanently.
4. **Whole rule** (`ignore-rule <id>`, or `ignore-rule overused-font --all-values`): only when the user asks to suppress that rule project-wide.
5. **Inline waivers**: prefer config ignores; use `impeccable-disable <rule>` (whole file) or `impeccable-disable-line` / `impeccable-disable-next-line` (one line, optional reason after `:` or `--`) only when a standalone exported file must carry its own waiver (`--no-inline-ignores` or `--no-config` bypasses it).

```bash
workspace/custom-skills/impeccable/scripts/impeccable hooks ignore-value overused-font Inter --shared --reason 'User confirmed Inter is intentional'
workspace/custom-skills/impeccable/scripts/impeccable hooks ignore-value bounce-easing bounce-ball --shared --reason 'Agent: literal ball-bounce animation'
workspace/custom-skills/impeccable/scripts/impeccable hooks ignore-value design-system-font-size '*' --file 'src/overlay/widget.js' --reason 'Widget uses its own type scale'
workspace/custom-skills/impeccable/scripts/impeccable hooks ignore-rule overused-font --all-values --reason 'User asked to ignore overused fonts generally'
workspace/custom-skills/impeccable/scripts/impeccable hooks ignore-file 'src/legacy/Card.tsx'
```

## Constraints and failure modes

- Never hand-edit `.impeccable/config.json` or `.impeccable/config.local.json` from this command; always use `impeccable hooks` so schema validation runs. Exception: `detector.extensions` has no admin subcommand, so edit only that field when adding a template stack.
- Never modify the hook launcher or engine binary from this flow.
- **Trust disclosure**: when asked, state plainly that the hook runs the engine unsandboxed with the agent's environment and network access (including in the Copilot cloud agent once `.github/hooks/impeccable.json` is committed), and that the launcher verifies downloaded binaries against `workspace/custom-skills/impeccable/scripts/engine-checksums.txt` before first run; **never** call it sandboxed.
- Post-edit hooks emit reminders and never block writes (only legacy Grok Build `preToolUse` gates block until migrated).
- Malformed `.impeccable/config.json` or `config.local.json` files are ignored gracefully and flagged by `impeccable hooks status`.
- For project-wide disable requests, lead with `/impeccable hooks off` (`IMPECCABLE_HOOK_DISABLED=1` overrides a single shell).
