# Harness Skills Capabilities Reference

Source of truth for what each AI coding harness supports in terms of agent skills.
Used to inform provider configs in `scripts/lib/transformers/providers.js`.

Last verified: 2026-04-28 (subagent landscape spot-checked 2026-06-28; Mistral Vibe row verified 2026-07-16; Grok Build skills row verified 2026-07-21; Grok Build hook stdin captured 2026-08-24; DeepSeek Harness row verified 2026-09-06; DeepSeek Harness hook verified 2026-12-02)

> This file is point-in-time. Capabilities move fast; verify live before relying
> on any "only X supports Y" claim. Notably, the subagent table below lists
> Impeccable's *emission targets*, not the support landscape (see its note).

## Official Documentation

| Harness | Docs URL |
|---------|----------|
| Claude Code | https://code.claude.com/docs/en/skills |
| Grok Build | https://docs.x.ai/build/overview |
| DeepSeek Harness | https://github.com/deepseek-ai/deepseek-harness |
| Gemini CLI | https://geminicli.com/docs/cli/skills/ |
| Codex CLI | https://developers.openai.com/codex/skills |
| Replit Agent | https://docs.replit.com/replitai/skills |
| GitHub Copilot (Agents) | https://code.visualstudio.com/docs/copilot/customization/agent-skills |
| Kiro | https://kiro.dev/docs/skills/ |
| OpenCode | https://opencode.ai/docs/skills/ |
| Pi | https://github.com/badlogic/pi-mono/blob/main/packages/coding-agent/docs/skills.md |
| Qoder | https://docs.qoder.com/extensions/skills |
| Trae | TBD (no official skills docs found yet) |
| Rovo Dev | https://support.atlassian.com/rovo/docs/extend-rovo-dev-cli-with-agent-skills |
| Mistral Vibe | https://docs.mistral.ai/vibe/code/cli/skills |
| Grok Build TUI | https://docs.x.ai/build/features/skills-plugins-marketplaces |
| Hermes Agent | https://hermes-agent.nousresearch.com/docs/ |
| Antigravity | https://antigravity.google/docs/skills |
| Devin | https://docs.devin.ai/cli/extensibility/skills/overview |

## Spec Compliance

All harnesses follow the [Agent Skills specification](https://agentskills.io/specification) to varying degrees. The spec defines these frontmatter fields: `name`, `description`, `license`, `compatibility`, `metadata`, `allowed-tools`.

Provider-specific extensions beyond the spec: `user-invocable`, `argument-hint`, `disable-model-invocation`, `allowed-tools` (extended syntax), `model`, `effort`, `context`, `agent`, `hooks`, `subtask`, `mcp`.

## Frontmatter Support

Fields marked with * are spec-standard. Others are provider extensions.

| Field | Claude Code | Grok Build | Gemini | Codex | Copilot | Grok TUI | Hermes | Kiro | OpenCode | Pi | Qoder | Rovo Dev | Mistral Vibe | Antigravity | DSH |
|-------|:-----------:|:------:|:------:|:-----:|:-------:|:----:|:------:|:----:|:--------:|:--:|:-----:|:--------:|:------------:|:-----------:|:------:|
| `name`* | Yes | Yes | Yes | Yes | Yes | Yes | Yes | Yes | Yes | Yes | Yes | Yes | Yes | Yes | Yes |
| `description`* | Yes | Yes | Yes | Yes | Yes | Yes | Yes | Yes | Yes | Yes | Yes | Yes | Yes | Yes | Yes |
| `license`* | Yes | Yes | Ignored | No | Yes | Yes | Yes | Yes | Yes | Yes | Yes | Yes | Yes | Yes | Ignored |
| `compatibility`* | Yes | Yes | Ignored | No | Yes | Yes | Yes | Yes | Yes | Yes | Yes | Yes | Yes | Yes | Ignored |
| `metadata`* | Yes | Yes | Ignored | No | Yes | Yes | Yes | Yes | Yes | Yes | Yes | Yes | Yes | Yes | Yes |
| `allowed-tools`* | Yes | No | Ignored | No | No | Yes | No | No | No | Yes | Yes | Yes | Yes | Yes | No |
| `user-invocable` | Yes | No | No | No | Yes | Yes | No | No | No | No | Yes | Yes | Yes | No | Yes |
| `argument-hint` | Yes | No | No | No | Yes | Yes | No | No | No | No | Yes | Yes | No | No | No |
| `disable-model-invocation` | Yes | Yes | No | No | Yes | Yes | No | No | Yes | Yes | TBD | TBD | No | No | Yes |
| `model` | Yes | No | No | No | No | Yes | No | No | No | No | No | No | No | No | No |
| `effort` | Yes | No | No | No | No | Yes | No | No | No | No | No | No | No | No | No |
| `context` | Yes | No | No | No | No | No | No | No | No | No | No | No | No | No | No |
| `agent` | Yes | No | No | No | No | No | No | No | No | No | No | No | No | No | No |
| `hooks` | Yes | No | No | Yes | No | Yes | No | No | No | No | No | No | No | No | No |

Notes:
- Gemini CLI validates only `name` and `description`; other spec fields are parsed but ignored.
- Codex CLI uses a separate `agents/openai.yaml` sidecar for skill metadata (icons, branding, MCP tools, invocation control). Codex also auto-discovers subagents bundled inside an installed skill's `agents/` folder (TOML), which is how Impeccable ships its asset-producer. Standalone custom agents can still live under `.codex/agents/` or `~/.codex/agents/`, but Impeccable no longer installs anything there.
- Codex CLI hooks ship under `[features].hooks = true` (still flagged), require `/hooks` trust ceremony per-update, and are disabled on Windows.
- Grok Build is Claude Code compatible with zero config: it also reads `.claude/skills/`, `.claude/settings.json` hooks, and Claude plugin layouts. Native paths are `.grok/skills/`, `.grok/hooks/*.json`, and `.grok/agents/`. Skill frontmatter supports `when-to-use` in addition to the fields above. Project hooks require `/hooks-trust` (or `--trust`). See https://docs.x.ai/build/features/skills-plugins-marketplaces and https://docs.x.ai/build/features/hooks.
- Hermes Agent reads the Agent Skills spec as-is. Spec-defined fields (`name`, `description`, `license`, `compatibility`, `metadata`) are parsed and stored; harness-specific extensions (`user-invocable`, `argument-hint`, `allowed-tools`, `disable-model-invocation`, `model`, `effort`, `context`, `agent`, `hooks`) are unknown keys and silently ignored. Hermes hooks are in-process Python plugin callbacks rather than a frontmatter field or manifest (so the design hook ships as a plugin; see the hook table below). It has no per-skill tool ACL and no slash-command equivalent of `user-invocable` (skills are loaded via `/skill <name>` or auto-loaded; sub-commands like `/impeccable polish` are routed from the skill body, not declared in frontmatter). Hermes adds two frontmatter fields not in the spec: `platforms:` (OS filter; default = all) and `environments:` (relevance gate over `kanban`, `docker`, `s6`). Unknown fields are silently ignored.
- Kiro recognizes `user-invocable` and `disable-model-invocation` per community reports but does not formally document them.
- Antigravity supports standard Agent Skills spec frontmatter fields (`name`, `description`, `license`, `compatibility`, `metadata`, `allowed-tools`).
- OpenCode 1.18.10 recognises only the spec subset on SKILL.md (`name`, `description`, `license`, `compatibility`, `metadata`). Claude-style extensions (`user-invocable`, `argument-hint`, `allowed-tools`, `model`, `agent`) are silently ignored; Impeccable still emits them today for other harnesses, but they have no effect in OpenCode. Use `commands/<name>.md` (see Placeholder / Variable Substitution below) for slash UX; OpenCode honours only `description`, `agent`, `model`, `variant`, `subtask` on command files.
- DeepSeek Harness parses the Agent Skills frontmatter and requires `name` and `description`; it reads `metadata`, `user-invocable`, and `disable-model-invocation`. Spec fields it does not consume (`license`, `compatibility`, `allowed-tools`) and Claude-style extensions (`argument-hint`, `model`, `effort`, `context`, `agent`, `hooks`) are silently ignored. Hooks are in-process plugins loaded from a bundle, not on-disk manifests, so there is no settings entry to merge. Impeccable ships one anyway: a DSH plugin bundle inside the skill payload (`dsh-plugin/`), which the user installs once from Plugins → Add plugin. It sends a PostToolUse-shaped event from `tools/post-execute` and the Stop event from `agent/turn-stopping`. Subagents exist but are composed from preset config, not an on-disk skill-adjacent format. Verified against the [filesystem skill provider](https://github.com/deepseek-ai/deepseek-harness/blob/master/packages/skill/skill-filesystem/README.md).
- Oh My Pi supports standard Agent Skills frontmatter fields and `disable-model-invocation`; other harness-specific extensions are ignored.
- Devin's skill frontmatter carries `name`, `description`, `argument-hint`, `allowed-tools`, `triggers`, `model`, `subagent`, `agent`, and `permissions` (the last four are documented for the CLI). It has no `user-invocable`; `triggers` defaults to user and model, so Impeccable omits it. The CLI docs describe `allowed-tools` as an auto-approve list and the web docs as a restriction, and Impeccable's Claude-syntax entries match no Devin tool (`read`, `grep`, `glob`, `exec`), so Impeccable omits it too. The CLI has lifecycle hooks (`.devin/hooks.v1.json`, plus Claude-format hooks read from `.claude/settings.json`) and subagent profiles (`.devin/agents/`, `.agents/agents/`, `~/.config/devin/agents/`, same frontmatter as skills with Devin tool names); Impeccable targets neither yet, so Devin gets the skill without an edit hook and runs the agent roles inline from `reference/degraded/`. Verified 2026-10-26 against the bundled docs of Devin CLI 3000.11.205 and [docs.devin.ai](https://docs.devin.ai/cli/extensibility/skills/overview).
- Muse (Meta's personal AI agent) reads `name` and `description` from SKILL.md frontmatter in `~/workspace/custom-skills/<name>/`; it has no dot-dir config folder and reads `~/AGENTS.md` for operating instructions. Consumer Muse exposes no native lifecycle hooks or subagent file format an installer can emit, so Impeccable ships the skill alone (version under `metadata`, like Codex) and the agent roles run inline from `reference/degraded/`. Sources for this layout are community, not Meta: Meta publishes no documentation for custom Muse skills (its [Help Center](https://www.meta.com/help/superintelligence/2797651547267109/) states skills are built-in and Meta-developed, with no install step). The `~/workspace/custom-skills/<name>/SKILL.md` layout is documented by a [mirror of a real Muse home](https://github.com/nyanshiba/muse-tan/commit/48ba47e43ce130cafc4c1998a9cb7696f82bb388) and community installers ([Skill Harbor](https://theskillharbor.com/connect/), [Git-FED](https://github.com/Git-FED/MuseAi-Skill-video-editing)); `~/AGENTS.md` and the home working directory come from a [published copy of Muse's system prompt](https://davidjette.github.io/muse-system-prompt/muse-system-prompt-2026-09-30.pdf) (a community-hosted copy, not Meta-confirmed); and the lack of native lifecycle hooks for installers is described in [Kata's harness notes](https://www.katatracker.com/docs/workflows/agents/#hookless-harnesses).
- Unknown fields are silently ignored by all harnesses.

## Hook surface used by Impeccable

| Harness | Edit hook | Startup hook | Manifest location | Notes |
|---------|:---------:|:------------:|-------------------|-------|
| Claude Code | Yes (`PostToolUse`) | No | `.claude/settings.json` | Project-local settings entry installed by `npx impeccable skills install/update`. Runs the launcher's `hook` verb (`.claude/skills/impeccable/scripts/impeccable hook`). |
| Codex CLI | Yes (`PostToolUse`) | No | `.codex/hooks.json` | Project-local manifest installed with the `.agents/skills/impeccable` payload. Runs the launcher's `hook` verb (`.agents/skills/impeccable/scripts/impeccable hook`) from the git root. Requires normal `/hooks` trust approval. |
| Grok Build | Yes (`postToolUse`) | No | `.cursor/hooks.json` | Project-level manifest installed with `.cursor/skills/impeccable`. Runs the launcher's `hook` verb after each `Write` and returns findings as `additional_context`; no Stop pass. Reloads on save; restart Grok Build if hooks do not pick up. |
| Grok Build TUI | Yes (`PostToolUse`) | No | `.grok/hooks/impeccable.json` | Project-local manifest installed with `.grok/skills/impeccable`. Claude-compatible matchers (`Edit\|Write\|MultiEdit`) alias to Grok `search_replace`. PostToolUse runs the scan and warms the session cache; Grok ignores that stdout. Stop `additionalContext` is the user-visible pass. Ignore Grok's observe-only Stop with `reason: "shutdown"`. Requires `/hooks-trust` or `--trust`. Plugin installs use `plugin/hooks/hooks.json` with `${CLAUDE_PLUGIN_ROOT}` (aliased to `GROK_PLUGIN_ROOT`). |
| Hermes Agent | Yes (`transform_tool_result` plugin hook) | No | `~/.hermes/plugins/impeccable-design-hook/` | A Python plugin, not a manifest: it runs the skill's launcher on `write_file` / `patch` results and runs the Stop deep pass from `pre_verify`. Plugins are an opt-in allow-list, so enable it once with `hermes plugins enable impeccable-design-hook`. |
| DeepSeek Harness | Yes (`tools/post-execute` plugin hook) | No | `<skills dir>/impeccable/dsh-plugin/` (inside the skill payload) | A host plugin bundle, not a manifest: it runs the launcher after edit-shaped tool calls and sends the Stop deep pass from `agent/turn-stopping`, steering one extra step when findings remain. `apply_patch` takes only `input`, so the paths come from the patch text. The plugin sets `IMPECCABLE_HOOK_HARNESS=dsh`; the engine's clean pass is silent, so no text is ever recognized by its wording. Opt-in: install the bundle once from Plugins → Add plugin. Verified on Linux x64 with an engine built from this branch; Windows is untested and unsupported for now. Native plugin rather than `dsh-hooks-claude-code`: the bridge reads one `hooks.json` per process and needs a second plugin installed, and its Stop has no per-turn steering budget or session dedupe, which is what keeps an advisory hook from looping. |
| Oh My Pi | No | No | n/a | Runtime hooks use `pi-extension`; no `hooks.json` manifest surface. |
| Devin | No | No | n/a | Devin CLI discovers `.devin/hooks.v1.json` and Claude-format `.claude/settings.json` hooks; Impeccable does not install a Devin manifest yet. |
| All other harnesses | No | No | n/a | No documented hook surface today. Skill and commands still ship. |

## Skill Directory Structure

| Harness | Native directory | Also reads |
|---------|-----------------|------------|
| Claude Code | `.claude/skills/` | - |
| Grok Build | `.cursor/skills/` | `.agents/skills/`, `.claude/skills/` |
| DeepSeek Harness | `.dsh/skills/` (project), `~/.dsh/skills/` (global; `$DSH_HOME/skills` when set) | `.agents/skills/` (project), `~/.agents/skills/` (global) |
| Gemini CLI | `.gemini/skills/` | `.agents/skills/` |
| Codex CLI | `.agents/skills/` (primary) | - |
| Replit Agent | `.agents/skills/` (primary, shared with Codex CLI) | - |
| GitHub Copilot | `.github/skills/` | `.agents/skills/`, `.claude/skills/` |
| Kiro | `.kiro/skills/` | - |
| OpenCode | `.opencode/skills/` | `.agents/skills/`, `.claude/skills/` |
| Pi | `.pi/skills/` (project), `~/.pi/agent/skills/` (global) | `.agents/skills/` |
| Oh My Pi | `.omp/skills/` (project), `~/.omp/agent/skills/` (global) | `.agents/skills/` |
| Qoder | `.qoder/skills/` | `~/.qoder/skills/` (user-level) |
| Trae China | `.trae-cn/skills/` | TBD |
| Trae International | `.trae/skills/` | TBD |
| Rovo Dev | `.rovodev/skills/` | `~/.rovodev/skills/` (user-level) |
| Mistral Vibe | `.vibe/skills/` (project), `~/.vibe/skills/` (global) | `.agents/skills/` (project), `~/.agents/skills/` (global) |
| Grok Build TUI | `.grok/skills/` (project), `~/.grok/skills/` (global) | `.agents/skills/`, `.claude/skills/`, `.cursor/skills/` (Claude/Grok Build compat, configurable) |
| Hermes Agent | `.hermes/skills/` (project), `~/.hermes/skills/` (global) | `skills.external_dirs` config (no automatic `.agents/skills/` fallback) |
| Antigravity | `.agent/skills/` (project), `~/.gemini/config/skills/` (global) | `.agents/skills/` (project), `~/.agents/skills/` (global) |
| Devin | `.devin/skills/` (project), `~/.config/devin/skills/` (global, shared by CLI and Desktop; `%APPDATA%\devin\skills\` on Windows) | `.agents/skills/` and `.cognition/skills/` (project), `~/.agents/skills/` and `~/.config/cognition/skills/` (global), `.windsurf/skills/` (legacy), `~/.codeium/windsurf/skills/` (Desktop legacy global). The CLI also imports `.claude/skills/`, `.cursor/skills/`, and `.github/skills/` through `read_config_from`; Devin web scans `.github/skills/`, `.claude/skills/`, `.cognition/skills/`, and `.windsurf/skills/` |
| Muse | `~/workspace/custom-skills/` (user-level only; no project skills folder) | - |

All harnesses support the `{skill-name}/SKILL.md` directory structure with optional `reference/`, `scripts/`, and `assets/` subdirectories.

## Native Subagent Directory Structure (Impeccable emission targets)

> **Scope:** this table is **where Impeccable emits native subagent files**, not a
> map of which harnesses support subagents. Subagents are broadly supported now:
> Grok Build (formerly Cursor; auto-delegation + `/name` invocation),
> GitHub Copilot, and Google Antigravity ship them too. Impeccable only writes
> native files where there is a stable, documented on-disk format to target.

| Harness | Native directory | File format |
|---------|------------------|-------------|
| Claude Code | `.claude/agents/` (installed plugin) | Markdown with YAML frontmatter |
| Grok Build TUI | `.grok/agents/` (project) and plugin `agents/` | Markdown with YAML frontmatter (Claude-compatible) |
| Codex CLI | `<skill>/agents/` (nested, auto-discovered) | TOML |

Impeccable keeps canonical agent prompts under `skill/agents/` and emits provider-native files only for harnesses with a documented on-disk subagent format. Claude reads its agents from the installed plugin; Grok reads the same markdown agents from the plugin package and from project `.grok/agents/`; Codex auto-discovers the TOML bundled inside the installed skill's own `agents/` folder, so the normal skills install carries it with no separate sidecar.

**Spawn / permission model** (matters more than directory support when building skills):

| Harness | Who can spawn a subagent |
|---------|--------------------------|
| Claude Code | Programmatically, from within the skill/agent flow. |
| Grok Build TUI | Programmatically via `spawn_subagent` (built-in types plus project/user agents under `.grok/agents/`). |
| Codex CLI | Only if the user has allowed sub-agents / parallel work; otherwise the skill must ask once, then stop (see `skill/reference/critique.md` `<codex>` gate). |
| Grok Build | Agent-chosen: auto-delegated by the Agent, or user-invoked via `/name`. Not reliably skill-spawnable. |
| Others | Varies; treat as unavailable unless verified, and degrade loudly. |

## Placeholder / Variable Substitution

Claude Code supports runtime variable substitution directly in SKILL.md bodies: `$ARGUMENTS`, `$0`-`$N`, `${CLAUDE_SKILL_DIR}`, `${CLAUDE_SESSION_ID}`. No other harness supports substitution in skills.

Some harnesses have separate "custom commands" systems (distinct from skills) with their own substitution:

| Harness | Command system | Substitution syntax |
|---------|---------------|-------------------|
| OpenCode | `.opencode/commands/` (Markdown) | `$ARGUMENTS`, `$1`-`$N`, `` !`shell` ``, `@file` |
| Gemini CLI | `.gemini/commands/` (TOML) | `{{args}}`, `!{shell}`, `@{file}` |
| Codex CLI | `.codex/prompts/` | `$ARGNAME` |

Our build system handles cross-provider placeholders at compile time via `replacePlaceholders()` for `{{model}}`, `{{config_file}}`, `{{ask_instruction}}`, and `{{available_commands}}`.
