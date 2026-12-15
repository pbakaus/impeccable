> **Additional context needed**: only the target element, when the request does not name one that resolves uniquely on the page.

Generate is the fast lane into live mode: one command boots the helper, selects the element in the browser, and fires Go; one edit writes variants; one call replies and waits for the user's choice. This file owns the lane's plumbing; design planning, authoring, and accept cleanup belong to [live.md](live.md), so read it now if you have not this session. Setup still runs as usual (`impeccable context`, this file, and `craft-floor.md` before editing).

**Web only.** Live mode has no native overlay; on `ios`, `android`, or `adaptive` projects, decline and offer `bolder` or `quieter` on source instead.

Three prohibitions prevent the common failures:
- **Never run init or document, and never ask for PRODUCT.md or DESIGN.md.** If they exist, `boot` prints them; if absent (`contextMissing`, `contextNote`), extract identity from the event and offer `init` in one line after the session ends.
- **Never hand-write a variants wrapper or invent a session id.** Only the browser mints 8-hex session ids at Go; fix a missing event by rerunning Step 2.
- **Do not act on hook findings while live markers are in the file**, and do not restyle variants to appease them; accept verifies the file once permanent.

## Step 1: Parse the request

Extract three parts from the user's sentence:
- **Count**: any number in the request, defaulting to 3 (protocol cap: 8).
- **Action** (map wording onto the live vocabulary; never invent a value):
  - bold, bolder, stronger, punchier: `bolder`
  - quiet, calmer, softer, toned down: `quieter`
  - simpler, minimal, stripped: `distill`
  - refined, tightened, polished: `polish`
  - font and type words: `typeset`
  - color words: `colorize`
  - arrangement and spacing words: `layout`
  - device and breakpoint words: `adapt`
  - motion words: `animate`
  - playful words: `delight`
  - rule-breaking words: `overdrive`
  - Intent without a vocabulary word ("feel like a bank", "warmer", "more premium"): `impeccable`, passing the wording as `--prompt`.
  - Vocabulary word plus extra intent ("bolder, keep it monochrome"): that action plus the remainder as `--prompt`.
  - No direction at all ("better", "improve", "different", "fresh", "redesign", "options", or bare "variants"): Ask with Codex's structured user-input/question tool when available, or directly in chat if it is not, and wait for the answer before continuing. Ask one question offering the vocabulary: *"Which direction should the variants take? bolder, quieter, simpler (distill), polished, typography (typeset), color (colorize), layout, motion (animate), playful (delight), or rule-breaking (overdrive)."* Map the reply above; an open reply ("surprise me", "you pick") becomes `impeccable` with the original wording as `--prompt`.
- **Element description** ("the pricing cards", "the hero heading"): Step 2 resolves it to a selector.

Done when you have a vocabulary action, a count from 1 to 8, and the element description.

## Step 2: Reuse the page, then start

Reuse the running dev server and existing browser tab rather than spawning a second server or window.

1. **Find the dev server** (stop at the first hit): user message, an open browser tab (Claude Code: `tabs_context`), a harness-started server (Claude Code: `preview_list`), or terminal output. Use its origin as `--dev-url`. With no hit, omit `--dev-url` and run without waiting so boot probes and returns a verdict: on `browser_needed` open `devUrl` per step 2 and rerun with `--dev-url <devUrl> --wait-for-browser 60000`; on `no_dev_server` start the dev script as instructed (Claude Code: `preview_start`; Grok Build: background terminal; Codex: yielded exec), wait for its URL, then rerun with `--dev-url <url>`.
2. **Open the element's route, then start.** Use the route the request names or that `--target` serves (`--dev-url` takes only the origin):
   - **Grok Build** (`browser_navigate`) and **Claude Code** (`navigate`, reusing any matching `tabId` from `tabs_context`): open the URL, then run `live-generate` with `--dev-url <url> --wait-for-browser 60000` (these harnesses ignore `--open`).
   - **No browser tool** (Codex, others): run with `--open --wait-for-browser 120000`. On `browser_open_failed`, print `url` in one line and rerun with `--wait-for-browser 120000`.

```bash
.agents/skills/impeccable/scripts/impeccable live-generate --target src/App.jsx --dev-url http://127.0.0.1:5173/ --selector ".pricing-grid" --action bolder --count 3 --boot --wait-for-browser 60000
```

Run in the foreground on Grok Build and Claude Code, and in a yielded foreground exec on Codex. Flags: `--target` (obvious rendering file, optional), `--dev-url` (origin from step 1), `--selector` (prefer a unique class, then landmark + class, id last since variants duplicate the element; for plural repeated items like "the pricing cards", target their container; one source read or `--dry-run` is allowed if unsure), `--boot` (loads docs, tolerates missing files, hides bottom bar, reuses running helper), plus optional `--prompt`, `--text`, and 1-based `--index`.

Read `boot` first, then `event`. Every verdict's `_instructions` win over this file; decisions you own:
- `ambiguous`: target the listed candidates' common container, or rerun with `--text '<visible text>'` or `--index <n>`.
- `dev_server_gone`: restart the dev server as instructed, then rerun with `--dev-url <url>`.
- `no_match`: navigate to the route rendering the element, or refine `--selector` / `--text`.
- `config_missing` / `config_invalid` (`bootError`): follow [live-setup.md](live-setup.md) first, then rerun.
- `event: null` with `ok: true`: run `.agents/skills/impeccable/scripts/impeccable live-poll` once to collect it.

Done when output has `ok: true`, `sessionId`, and `event`, with at most one server started and one tab opened.

## Step 3: Generate

Handle `event` strictly per [live.md](live.md)'s **Handle generate** (action reference, `craft-floor.md`, Section 4 planning, Section 7 knobs, Section 6 atomic single-edit delivery; never screenshot before accept). For `svelte-component`, `mode: "insert"`, `variant_mount_failed`, `steer`, `manual_edit_apply`, or `fallback: "agent-driven"`, follow the matching section of [live.md](live.md).

Reply and wait for the user's choice in one call:

```bash
.agents/skills/impeccable/scripts/impeccable live-poll --reply EVENT_ID done --file src/App.jsx --then-poll
```

Wait per harness (no short `--timeout=`, never sleep or poll on a timer): **Claude Code** foreground with 600000 ms timeout; **Codex** yielded foreground exec; **Grok Build** background terminal notifying on `"type":"(accept|discard|variant_mount_failed|exit)"`. On `{"type":"timeout"}`, re-poll at most twice (~30 minutes total); after the third timeout, tell the user the variants stay live on the page to Accept or Discard and message you, then end your turn (one `live-poll` resumes into Step 4). On edit failure after GENERATING, run `--reply EVENT_ID error 'Short reason'` without `--then-poll`.

Tell the user in one line where their variants are: *"Three [bolder] variants are live on [the pricing cards]: cycle with the floating bar's arrows, adjust the Tune knobs, and Accept the keeper."*

## Step 4: Accept and close

Step 3 returns `discard` (nothing to do) or `accept`. When `_acceptResult.carbonize` is true, complete [live.md](live.md)'s **Required after accept** synchronously and verify `.agents/skills/impeccable/scripts/impeccable live-complete --id SESSION_ID` returns `phase: "completed"` (`baked: true` from `--bake` needs no `live-complete`).

Close immediately without being asked:

```bash
.agents/skills/impeccable/scripts/impeccable live-server stop
```

Stopping strips the injected script and reloads once into the accepted design. **Never kill or restart the dev server**, even if Step 2 started it. If the user asks for more variants before you close, skip stopping and run Step 2 for the next element (reusing the helper). If interrupted or unsure of state, run `.agents/skills/impeccable/scripts/impeccable live-status` and `live-resume` (`.impeccable/live/sessions/` is canonical).
