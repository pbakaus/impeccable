# Security review notes

For teams whose static scanner (Veracode, Snyk Code, CodeQL, Semgrep) flags this repository before adoption. These notes come from a review of cross-site scripting, file path handling, and server-side request forgery in the code that ships, prompted by a Veracode report of 173 findings (issue #1584). We did not see that report, so treat this as a map of the code to check its findings against.

## What ships, and what a scan should leave out

Impeccable ships four things: the engine binary (the Rust workspace under `crates/`), the launcher (`skill/scripts/impeccable`, `impeccable.cmd`), the npm shim (`cli/bin/cli.js`), and the page scripts that live mode injects into your own dev server (`skill/scripts/live-browser*.js`). The Chrome extension under `extension/` ships separately.

Most of what a whole-repo scan reads is not that. Exclude these paths, or triage their findings as non-shipping:

| Path | What it is |
|---|---|
| `tests/` | Test suites, the oracle cases (about 1,800 files) and HTML fixtures written to contain the patterns the detector flags |
| `crates/*/tests/`, `crates/*/examples/`, `crates/wasm/tools/` | Rust integration tests, examples, and developer scripts |
| `demos/` | Demo pages |
| `.agent/`, `.agents/`, `.claude/`, `.cursor/`, `.devin/`, `.dsh/`, `.gemini/`, `.github/skills/`, `.hermes/`, `.kiro/`, `.omp/`, `.opencode/`, `.pi/`, `.qoder/`, `.rovodev/`, `.trae/`, `.trae-cn/`, `.veto/`, `.vibe/`, `plugin/`, `cursor-plugin/`, `workspace/custom-skills/` | Generated copies of `skill/`, one per agent harness. `live-browser.js` alone is tracked 23 times, so one pattern there becomes 23 findings |
| `crates/live/assets/detect-antipatterns-browser.js`, `crates/context/assets/component-review.js`, `skill/scripts/modern-screenshot.umd.js` | Generated or vendored bundles. Review their sources (`browser-bundle/`, `ui/component-review/`) instead |

Scan `skill/`, `crates/*/src/`, `cli/`, `ui/`, and `extension/` (without the generated `extension/detector/`).

## The threat model in one paragraph

Every server the engine runs binds to `127.0.0.1`. The live-mode server checks a per-session token, the capture service a capability header, and the decision page and component review page check `Host` on every request and `Origin` on every POST. The snapshot servers accept only their exact `Host` and an explicit file list. The attacker that matters is a web page in another tab or a network attacker. A repository that you open in your agent and run in your dev server is a much weaker attacker: it can already run code as you through `npm install` scripts, so a finding that needs a malicious repo only matters when it gives that repo something it did not already have.

## Cross-site scripting (CWE-79, CWE-80)

No real issue found. A scanner flags every `innerHTML` in `live-browser.js`, and there are dozens. Most of them write constant markup or icons. The rest render your own `.impeccable/design.json` and `DESIGN.md` into your own dev page, and those values go through `escapeHtml` (all five HTML metacharacters), and Markdown links are limited to relative links, `http`, `https`, and `mailto`. The component preview renders your own component snippets on purpose, inside a shadow root, on a page that already runs your code.

The one place where untrusted third-party content reaches the extension's UI is the detector's findings list (`extension/shared/findings-list.js`), which lists findings from pages you scan. It builds every page-derived string there (`selector`, finding detail) as a text node, never as HTML. The decision page escapes every field it builds into HTML, including the ones that come from the impeccable.style catalog API. The component review page is served with `script-src 'self'`, and snapshot files are served under a sandboxed CSP with `script-src 'none'`.

An HTML sanitizer for component previews was proposed in PR #1586. It would strip the `style`, `href`, and `url()` values that real components use, and the input it guards is your own repository, so it was not taken.

## File path handling (CWE-22, CWE-73)

One real issue, now fixed. `impeccable font-fetch` named each downloaded file after the `font-weight` value in Google Fonts' CSS response without checking it. On Windows, a tampered response could have named a file outside `--out`. Reaching it takes control of an HTTPS response from fonts.googleapis.com, and on macOS and Linux the write fails instead. `faces()` now keeps a face only when its weight is a number or a range of two numbers.

The rest are false positives:

- The live server's `/source` route is token-gated, refuses `..`, resolves symlinks on both the project root and the target, and compares relative paths, so a sibling directory such as `project-backup` does not pass as `project`.
- Annotation screenshots are named from an event id that must match `[A-Za-z0-9_-]{1,64}`.
- Manual edits from the live page write only to files inside the project root, and never to generated files. A `sourceHint` from the page reaches the agent only when its file exists inside the root. The page's own markup is passed on as text, and the applier is told to edit only inside the root.
- Commands the agent runs carry page, repository and user text as single-quoted literals. `impeccable.cmd` parses the line again and cmd has no single quotes, so on Windows the value is double-quoted, and one that cannot be spelled safely is left out of the printed command.
- The static servers used for capture and snapshots refuse percent-encoded separators, `..`, drive letters, and symlinks, and serve only an explicit list of files.
- `impeccable install` and `update` verify the skill ZIP's Ed25519 signature before extracting it, and extraction refuses entries that resolve outside the staging directory and never creates symlinks.
- The launcher and the npm shim name their cache directory after the shipped `VERSION` and check every engine download against `engine-checksums.txt`.
- Paths taken from command-line arguments (`--out`, `--target`, and similar) are the user's or the agent's own choice.

## Server-side request forgery (CWE-918)

Also one real issue here. `impeccable live-poll` and `impeccable live-server stop` built their URL from the `port` field of `.impeccable/live/server.json` as raw text. A crafted string in a committed copy of that file could point both verbs at another host and send the live token there. Both verbs now use the port only as a number from 1 to 65535 and treat anything else as no live server.

Everything else that makes a request falls into one of four groups:

- **Fixed hosts:** the roll API and update check (impeccable.style), the account service, engine and skill downloads (GitHub releases, checksum- and signature-verified), and image generation (api.openai.com). Each can be moved only by an environment variable you set (`IMPECCABLE_API_URL`, `IMPECCABLE_UPDATE_HOST`, `IMPECCABLE_ACCOUNT_URL`, `IMPECCABLE_DOWNLOAD_BASE`, `IMPECCABLE_CARD_BASE`, `OPENAI_BASE_URL`).
- **Hosts named by a fixed host:** `font-fetch` asks fonts.googleapis.com for CSS over HTTPS and downloads the font files that CSS names. The decision page prefetches catalog card images, limited to the card base or a public HTTPS host, with no redirects.
- **URLs you asked for:** `impeccable detect <url>`, `shot`, `first-viewport`, `generate-image --ref`, and `--dev-url`. Fetching the address you typed is the feature.
- **Loopback only:** the dev-server probe, `detect --cdp` (refuses non-loopback endpoints), and the live page's calls back to its own server.

No local server exposes a route that fetches a URL taken from a request.

## Agent context directives

When you invoke the skill, `SKILL.md` instructs your agent to run `impeccable context` once to load project files (`PRODUCT.md`, `DESIGN.md`, surface briefs) and short routing directives. Lifecycle hooks (`SessionStart`, `PostToolUse`, `Stop`) never emit these directives; they appear only in `impeccable context` output, defined in `crates/context/src/context_cli.rs` and specified in [docs/CLI-CONTRACT.md](CLI-CONTRACT.md).

None of these directives instruct a model to ignore its system prompt or bypass harness permission prompts. The full set of directives `impeccable context` can emit is:

- `TARGET_SELECTION_REQUIRED` / `MONOREPO_TARGET_REQUIRED`: asks the user which workspace app to target in a monorepo.
- `NO_PRODUCT_MD` / `INCUMBENT_WORLD_UNDOCUMENTED` / `WORLD_DISCOVERY_REQUIRED` / `SEEDED_WORLD` / `PLATFORM_TARGET_WEB` / `SURFACE_CONTEXT_AVAILABLE` / `RESOLVED_CONTEXT` / `CONTEXT_STALE` / `WARNING`: reports which project files and platform rules exist in the workspace (or flags an unrecognized `## Platform` value).
- `MANUAL_DETECTOR_REQUIRED` / `INSTRUMENTS` / `IMAGE_GEN_AVAILABLE`: reports whether an automatic hook, measurement tools, or an optional image-generation fallback are available.
- `OPENAI_PLUGIN_WEB` / `OPENAI_PLUGIN_LOCAL_HOOKS_OFFER` (OpenAI Codex plugin installs only): on web/sandboxed hosts, notes that local hooks are unavailable; on local Codex hosts without hooks yet, asks the agent to offer hook installation once and request explicit user permission to run `npx -y <pkg> hooks install-codex` (leaving Codex's own `/hooks` trust prompt to the user), with undo and decline commands.
- `UPDATE_AVAILABLE` / `TELEMETRY_NOTICE`: surfaces optional update or telemetry notices.
- `PLAN` / `FOUNDATIONS_CONNECT` / `LOOP_ROUND` / `HOW_WE_BUILD` / `YOUR_TASTE` / `TASTE_SETTLED` / `TASTE_APPLY` (only when signed in with cached account data): reports the person's active plan, Loop/Foundations links, and standing preferences.
- `AUTONOMY_DIRECTIVE_CHECK` (interactive commands only):
  > `AUTONOMY_DIRECTIVE_CHECK: When a structured question tool or the interactive decision page is available, ask the user (probe once before inferring from the brief). Auto-approval modes (such as Claude Code auto mode or Codex --full-auto) mean a person is present with fewer permission prompts, not an unattended run. Skip questions and infer from the brief only in a truly headless run with no way to ask (such as claude -p or CI) or if a probe fails or times out, and disclose that substitution in your first reply (or subagent report).`
- `SUBAGENT_AUTHORIZATION` (commands that use shipped subagents only):
  > `SUBAGENT_AUTHORIZATION: Spawn Impeccable's shipped subagents where reference files direct when a subagent tool is available, honoring any harness permission gates or user consent prompts. Substitute an in-thread pass when no subagent tool exists or permission is declined, and disclose that substitution in one line.`

## Fixed in source, shipping next

The two fixes above are in source and reach users with the first engine release after 0.1.31. Engine 0.1.31 and earlier still have both.

To report something this misses, open an issue without a working exploit and ask a maintainer for a private channel.
