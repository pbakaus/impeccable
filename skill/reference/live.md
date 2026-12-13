Interactive live variant mode: select elements in the browser, pick a design action, and hot-swap AI-generated HTML and CSS variants via the dev server's HMR.

## Prerequisites

Requires a local checkout with an HMR dev server or a static HTML file. Probe a busy default port before starting another server. Production sites are unsupported: inspect them with `{{scripts_path}}/impeccable detect <url>` or the browser extension, and never weaken production CSP or browser security.

<claude>
If context printed PLAN: pro or PLAN: team, run `{{scripts_path}}/impeccable designer --wait` in the background beside the dev server; do what it prints, then rerun it.
</claude>

<antigravity>
If context printed PLAN: pro or PLAN: team, run `{{scripts_path}}/impeccable designer --wait` in the background beside the dev server; do what it prints, then rerun it.
</antigravity>

<codex>
Codex: run live helper commands, the app dev server, and any dependency-installing setup with `sandbox_permissions: "require_escalated"` from the start; live mode depends on localhost and package-manager network access that the sandbox blocks.
</codex>

## The contract (read once)

Execute in order. No step skipped, no step reordered. Tool `_instructions` override this file, except a printed `live-wrap` with empty `--element-id` and `--classes` (drop both and use the bare-element rule).

1. `impeccable live --allow-missing-context --dev-url --auto-config`: boot (always with all three flags; see Start). If the request names or implies a file, route, or app inside a monorepo, infer the concrete path and add `--target <path>`; then run the rest of this live session from the returned `projectRoot`. Boot pins the app root in `.impeccable/live/roots.json`; PRODUCT.md and DESIGN.md resolve upward to git root.
2. Open the page using `devUrl` plus the target route, or `pageUrls` for static folders. If `devUrl` is null, check open tabs, terminals, and config ports before starting `devCommand` in the background and re-booting. Never open `serverPort` (the helper). Tell the user the URL in one line, plus on a first session: click anything, say what to change, press Go (later use the bottom bar's crosshair). **Grok Build:** `browser_navigate` before polling; **others:** use your browser tool or ask once.
3. Poll loop with the default long timeout (600000 ms). Run `impeccable live-poll` again immediately after every event or `--reply`; Codex runs this one-shot poll in the foreground. Never pass a short `--timeout=`. If the **Impeccable mark** dims with a pulsing amber dot, restart `live-poll`.
4. On `generate`: generate in this thread, write variants in one atomic edit, `--reply done`, and poll. Never screenshot or QA before accept; apply craft-floor by construction.
5. On `steer`: handle `message` on `pageUrl`, `--reply steer_done`, and poll.
6. On `accept` / `discard`: poll runs `impeccable live-accept`; carbonize accepts require cleanup and `impeccable live-complete --id EVENT_ID` before polling.
7. If interrupted, run `impeccable live-status` or `impeccable live-resume` before guessing; use direct edits only when `live-resume` reports no active session.
8. On `exit`: run Cleanup.

Harness policy:
- **Claude Code**: background task (no short timeout); never block the shell.
- **Grok Build**: one-shot poll in a background terminal notifying on `"type":"(steer|generate|accept|discard|manual_edit_apply|variant_mount_failed|prefetch|exit)"`; never `--stream`.
- **Codex**: one-shot poll in a yielded foreground exec session (no `&`, no `--stream`); keep servicing it until an event returns, never idle outside a Pause.
- **Other harnesses**: one-shot foreground unless background stdout returns reliably.

Keep chat minimal: no recaps, tutorials, or pasted docs; report errors in one or two sentences.

## Poll loop

```
LOOP:
  {{scripts_path}}/impeccable live-poll   # default long timeout; no --timeout=
  Read JSON; dispatch on "type"

  "generate"  → Handle Generate; reply done; LOOP
  "steer"     → Handle Steer; reply steer_done; LOOP
  "accept"    → Handle Accept; complete carbonize cleanup if required; LOOP
  "discard"   → Handle Discard; LOOP
  "prefetch"  → Handle Prefetch; LOOP
  "manual_edit_apply" → Handle Manual Edit Apply; reply done|partial|error; LOOP
  "variant_mount_failed" → Fix the variant files; reply done --file <path>; LOOP
  "timeout"   → LOOP; the third in a row → Pause
  "exit"      → break → Cleanup
```

**Pause**: after three consecutive timeouts (~30 minutes idle), stop polling, tell the user the page stays live and to reply once they act, and end your turn; their next message resumes with `live-poll`.

On `variant_mount_failed` (`variant`, `url`, `error`), fix the variant files and reply `--reply EVENT_ID done --file <manifest or source path>`; the browser retries automatically. **Stream mode** (`--stream`, experimental, never Grok Build) emits one JSON line per event where incremental stdout is reliable.

## Start

```bash
{{scripts_path}}/impeccable live --allow-missing-context --dev-url --auto-config
```

Returns `devUrl`, `pageUrls`, `devCommand`, `pageFiles`, `roots`, `targetPath`, helper `serverPort`/`serverToken`, `contextMissing`, PRODUCT/DESIGN docs, and `surfaceBrief` (never call `impeccable surface-brief`). Missing docs never block Live; offer `init` or `document` afterward.

Precedence: **DESIGN.md wins on visual decisions; PRODUCT.md wins on durable product and voice; the surface brief wins on this surface's strategy.** Without DESIGN.md, extract identity from CSS variables, computed styles, and siblings (Section 4 Phase A).

Boot config states (load [live-setup.md](live-setup.md) only for `config_missing`, `config_invalid`, `configDrift`, or missing `cspChecked`):
- `configCreated: true`: default config written for plain `index.html` (no CSP); note `.impeccable/live/config.json` once and continue.
- `config_invalid` (`message`, `path`): repair only the named field at `path` via [live-setup.md](live-setup.md), keeping other fields, then re-boot.
- `config_missing` (`path`): if `{{scripts_path}}/impeccable detect-csp` returns `shape: null` in a static HTML folder, write `{"files":["<page>.html"],"insertBefore":"</body>","commentSyntax":"html","cspChecked":true}` at `path` and re-boot; else follow [live-setup.md](live-setup.md).
- Non-null `configDrift`: list uncovered HTML files once and suggest adding them or a glob; never auto-edit.
- `no_page`: tell the user Live has no page yet and offer `{{command_prefix}}impeccable craft <what they want>`; never create a page unasked.

## Recovery commands

`.impeccable/live/sessions/` is canonical state:

```bash
{{scripts_path}}/impeccable live-status
{{scripts_path}}/impeccable live-resume --id SESSION_ID
{{scripts_path}}/impeccable live-complete --id SESSION_ID
```

After a helper restart, start `impeccable live-server` and poll; startup requeues unacknowledged events, so never ask the user to click Go again unless `live-resume` reports no active session.

## Handle `generate`

**Replace mode** (default): `{id, action, freeformPrompt?, count, pageUrl, element, screenshotPath?, comments?, strokes?}`. **Insert mode** (`event.mode === "insert"`): replaces `action`/`element` with `insert: { position, anchor }` and `placeholder: { width, height }` (needs `freeformPrompt` or annotations). Reuse preflight metadata so the user does not wait.

### Insert mode branch

Read `screenshotPath` if present and reuse `event.scaffold`; otherwise run:

```bash
{{scripts_path}}/impeccable live-insert --id EVENT_ID --count EVENT_COUNT --position after \
  --element-id 'ANCHOR_ID' --classes 'class1,class2' --tag 'section' --text 'ANCHOR_TEXT'
```

Map `--position` from `event.insert.position` and anchor flags like `live-wrap`. Insert scaffolds omit `data-impeccable-variant="original"` and follow Section 2's `sourceWritten: false` single-edit splice (`replaceEndLine < replaceStartLine` removes nothing) and `svelte-component` (`mode: "insert"`) flow. Load [craft-floor.md](craft-floor.md) and pick visitor mode first; accept and discard strip the wrapper without touching the anchor.

### Replace mode (default)

### 1. Read the screenshot (if present)

`event.screenshotPath` exists only when annotated before Go; read it first. When absent, never screenshot the page: work from `element.outerHTML`, computed styles, and the prompt so you do not anchor on the existing layout.

Comments bind via element-local `{x, y}` to the child underneath and stay independent of strokes unless paired. Strokes: closed loop means emphasis (not a crop), arrow means direction, cross or slash means delete, scribble means emphasis or delete by context. Ask one short question only if an ambiguous stroke changes the brief; otherwise state your reading in one sentence.

### 2. Wrap the element

Reuse `event.scaffold` when present and skip `live-wrap`. If `event.scaffoldAttempted` has `scaffoldError`, run:

```bash
{{scripts_path}}/impeccable live-wrap --id EVENT_ID --count EVENT_COUNT --element-id 'ELEMENT_ID' --classes 'class1,class2' --tag 'div' --text 'TEXT_SNIPPET'
```

Keep flags separate (never collapse into `--query`), pass `--text` (first ~80 chars of `textContent`) every call, and add `--file PATH` when `pageUrl` implies it. For a bare element with no id or classes, omit both:

```bash
{{scripts_path}}/impeccable live-wrap --id EVENT_ID --count EVENT_COUNT --tag 'h1' --text 'TEXT_SNIPPET'
```

Multiple matches or `reason: "shared_line"` exit `element_ambiguous` (`fallback: "agent-driven"`): follow **Handle fallback**.

**Deferred source-preview (`sourceWritten: false`)**: the helper did not touch the file. Splice variants into `scaffold.wrapperBlock` at "Variants: insert below this line" and replace 1-indexed `[replaceStartLine, replaceEndLine]` in ONE edit (`svelte-component` never sets `sourceWritten`).

Output carries `file`, `insertLine`, `commentSyntax`, `styleMode`, `styleTag`, `cssSelectorPrefixExamples`, and `cssAuthoring`. Treat it as a detected capability mode, not a framework guess: `scoped` uses `@scope ([data-impeccable-variant="N"])`, and `astro-global-prefixed` uses explicit `[data-impeccable-variant="N"]` prefixes with the exact returned `styleTag`. Use `cssAuthoring` as the source of truth for the current file, with no framework-specific exception unless it says so.

**Svelte (`previewMode: "svelte-component"`)**: `file` is `node_modules/.impeccable-live/<id>/manifest.json`, `componentDir` holds `v1.svelte`.., and `sourceFile` is the route. The AST scaffold keeps `{#each}`/`{#if}`, passes free collections as one `collection` prop, and writes `componentStubMarkup` into each stub (do not read stubs back). Edit `v1.svelte`.. in place (never recreate, keep control flow and `propContract` names, never flatten loops). Omitted seeded `<style>` rules drop from source on accept. Use semantic classes (no `@scope`, no `data-impeccable-*`), put params in `componentDir/params.json` keyed by variant number (never a Svelte attribute), use `var(--p-<id>, default)` in CSS values and `:global([data-p-<id>="..."])` in selectors, and reply `--file` with the manifest (accept merges mechanically). On `previewFallback`, use the returned source-preview wrapper.

**Fallback errors**: `file_is_generated`, `element_not_in_source` (`generatedMatch`), and `element_not_found` return `fallback: "agent-driven"` (see **Handle fallback**).

### 3. Load the action's reference

For `impeccable` (freeform), use SKILL.md, [craft-floor.md](craft-floor.md), visitor mode, and Section 7's parameter budget/freeform bias (skip sub-command references). For any other action, read `reference/<action>.md` first; its MUST params layer onto Section 7.

### 4. Plan three variants: identity first, then mode, then axes

Live runs on an existing brand; vary **within identity**, never three off-brand resets. Run four phases in order.

#### Phase A: Extract the identity (non-skippable)

Check DESIGN.md visual fields, CSS variables, computed styles on element and parent, and siblings in priority order. Write ONE concrete sentence recording real surface/accent values (not "warm"), loaded font pairing, layout topology (stacked, side-by-side, grid, asymmetric, or overlay), surface treatment (corners, borders, shadows, ornament density), and copy voice. Skip an axis rather than fabricate; never name an aesthetic family. This is the **identity lock**; every variant must read as one brand side by side, even without DESIGN.md.

#### Phase B: Pick mode (default vs departure)

**Default** (~90%) preserves identity and varies expression within it. **Departure** rejects identity ONLY on explicit current-request redesign intent ("redesign this", "rebuild from scratch", "something completely different"; old notes do not authorize it). Unsure means default: wrong default is recoverable, wrong departure wastes all three variants.

#### Phase C: Plan three variants

**Default mode**: commit each variant to a DIFFERENT primary axis inside the identity lock: (1) **Hierarchy** (what commands the eye), (2) **Layout topology** (stacked, side-by-side, grid, asymmetric, or overlay), (3) **Typographic system** (pairing logic, scale ratio, case, and weight within available faces), (4) **Color strategy** (existing palette role: Restrained, Committed, Full palette, or Drenched; existing tokens only), (5) **Density** (minimal, comfortable, or dense), (6) **Structural decomposition** (merge, split, or progressive disclosure). New fonts, hues, or aesthetic families belong to departure mode only.

**Departure mode**: derive three directions from PRODUCT.md's Brand Personality through physical, spatial, or material experiences. Each must differ from the others and the current surface, reject generic choices, and fit one concrete sentence naming a real-world referent ("a museum exhibition label system", not "clean and minimal").

In both modes, choose each variant's 2 or 3 parameter knobs now (Section 7).

#### Phase D: Squint test

**Default**: verify every variant against the Phase A lock (palette, type, or rhetoric drift means rework) and confirm three distinct primary axes. **Departure**: run the family pass first (non-negotiable: assign distinct concrete aesthetic families; overlapping labels mean rework), then the sentence pass (three one-line descriptions; two that rhyme mean rework). When color or theme is the primary axis, create three distinct color worlds, not three shades sharing one theme and dominant hue.

**Action-specific invocations** vary along the action's dimension (staying within existing faces and tokens in default mode): `bolder` (scale, saturation, or structure); `quieter` (color, ornament, or spacing); `distill` (visual noise, redundant content, or nested structure); `polish` (rhythm, hierarchy, or micro-details); `typeset` (departure varies pairing and scale ratio; default keeps faces and varies scale ratio, case, and weight); `colorize` (departure varies hue family, chroma, and contrast strategy; default varies existing palette roles among Restrained, Committed, Full palette, and Drenched plus contrast strategies); `layout` (structural arrangement, not spacing tweaks); `adapt` (mobile-first, tablet, desktop, or print/low-data); `animate` (cascade stagger, clip wipe, scale-and-focus, morph, or parallax); `delight` (micro-interaction, typographic surprise, illustrated accent, sonic/haptic cue, or easter egg); `overdrive` (break scale, structure, motion, input model, or state transitions; skip its "propose and ask" step).

### 5. Apply the freeform prompt (if present)

`event.freeformPrompt` caps direction: all variants honor it while exploring distinct interpretations inside Phase B's mode (narrowing axes in default mode, or lanes before the family pass in departure mode). Preserve binding brand commitments and DESIGN.md invariants unless explicitly revoked.

### 6. Deliver variants

Write complete HTML replacements (never CSS-only patches) plus colocated preview CSS in one atomic edit at `insertLine`:

```html
<!-- Variants: insert below this line -->
<style data-impeccable-css="SESSION_ID">/* rules matching cssAuthoring.rulePattern */</style>
<div data-impeccable-variant="1"><!-- single top-level element --></div>
<div data-impeccable-variant="2" style="display: none"><!-- variant 2 --></div>
```

Use returned `cssAuthoring.styleTag` and `cssAuthoring.styleClose` (`</component>` on `.vue`). Each variant div holds one top-level element matching the original tag; variant 1 stays visible and others hide (`display: none`). For `styleMode: "scoped"`, step inside `:scope` (`:scope > .card`, `:scope .hero-title`) because `@scope` binds the `display: contents` wrapper. For JSX/TSX, wrap `<style>` CSS in a template literal (``<style>{`...`}</style>``), use `className=` and `style={{ display: 'none' }}`, and keep `data-impeccable-*` as plain strings.

### 7. Parameters (composition-sized, 0-4 per variant)

Expose coarse knobs for zero-regeneration tuning; skip micro-margins. On freeform requests expose chosen axes (heroes with 0 params are usually wrong; 1 is light unless fixed). Scale with visual children: **Leaf/tiny** (button, icon, heading): **0**; **Small** (card, input, up to ~5): **0-1**; **Medium** (section, nav, 6-15): **target 2** (1 if simple); **Large** (hero, region, 16+): **target 2-3, up to 4** when independent axes exist in CSS. **Hard cap: four** per variant; sub-command MUST params are non-negotiable; no duplicates.

Declare via `data-impeccable-params` on the variant div (or `componentDir/params.json` for component preview):

```html
<div data-impeccable-variant="1" data-impeccable-params='[{"id":"color-amount","kind":"range","min":0,"max":1,"step":0.05,"default":0.5,"label":"Color amount"},{"id":"serif","kind":"toggle","default":false,"label":"Serif display"}]'>
```

Kinds: `range` (`--p-<id>`, `min`/`max`/`step`/`default`/`label`, `var(--p-<id>, default)`), `steps` (`data-p-<id>`, `options`/`default`/`label`, `:scope[data-p-<id>="value"]`), and `toggle` (`--p-<id>: 0|1` plus attr presence, `default`/`label`). Switching variants resets knobs. Accept writes `<!-- impeccable-param-values SESSION_ID: {...} -->` for carbonize to bake.

### 8. Signal done

```bash
{{scripts_path}}/impeccable live-poll --reply EVENT_ID done --file RELATIVE_PATH
```

`RELATIVE_PATH` is project-root relative; poll immediately. On failure after GENERATING starts, reset the bar with `--reply EVENT_ID error 'Short reason'`; never use `live-accept --discard` to abort.

## Handle fallback

When wrap returns `fallback: "agent-driven"`, find true source yourself while delivering previews now and persisting accepts safely:

1. **Locate true source**: `element_not_in_source` + `generatedMatch` or `file_is_generated` points to a generator template; `element_not_found` points to a runtime component or data source (visual-only edits may fit a shared stylesheet).
2. **Preview in the served file**: wrap the element inside the original slot (`<!-- impeccable-variants-start ID --><div data-impeccable-variants="ID" data-impeccable-variant-count="3" style="display: contents"><div data-impeccable-variant="original">THE ELEMENT, UNCHANGED</div><!-- Variants: insert below this line --></div><!-- impeccable-variants-end ID -->`), add variants after the marker, and reply `--reply EVENT_ID done --file <served file>`. Put each marker on its own line (break minified lines first) and never drop the original slot.
3. **On accept / discard**: on accept, write the chosen variant to true source first; on both, strip the temporary wrapper.

## Handle `accept`

Event: `{id, variantId, _acceptResult, _completionAck}`. Poll already ran `impeccable live-accept --page-url PAGE_URL` (scoping staged copy cleanup to the current page) and updated the DOM.

- `_completionAck.ok !== true`: run `live-status` / `live-resume`, finish cleanup, then `impeccable live-complete --id EVENT_ID` before polling.
- `handled: true, carbonize: false`: poll again.
- `handled: true, carbonize: true`: run **Required after accept** before polling.
- `handled: false, mode: "fallback"`: persist to true source per fallback Step 3, strip wrapper, and poll.
- `handled: false, mode: "error"`: never hand-edit except `markers_share_line` (put each marker on its own line, rerun `impeccable live-accept`). Rerun `live-accept` on `source_locked`; on `accept_receipt_conflict` or other errors, run `live-status` and report briefly (`priorOperation` on conflict).
- `handled: false` without `mode`: clean up markers manually.

### Required after accept (carbonize)

When `carbonize: true`, rewrite the stitched-in variant synchronously in five steps before polling:

1. **Locate** in `_acceptResult.file`: `<!-- impeccable-carbonize-start/end SESSION_ID -->` brackets `data-impeccable-css`, followed by `data-impeccable-variant` (inside `data-impeccable-carbonize` on JSX). Read any `<!-- impeccable-param-values -->` comment first.
2. **Move CSS** into the stylesheet that owns that element.
3. **Bake params and selectors**: retarget `@scope ([data-impeccable-variant="N"])` to semantic classes, keep chosen `steps`/`toggle` branches, and substitute `range` literals or update var defaults.
4. **Unwrap**: delete the variant div (and JSX `data-impeccable-carbonize`), `data-impeccable-params`, and `data-p-*` attributes.
5. **Delete leftovers**: remove `data-impeccable-css`, param-values comment, carbonize markers, and rejected rules.

Run `impeccable live-complete --id SESSION_ID` and confirm `phase: "completed"` before polling (`error: "source_dirty"` blocks while artifacts remain; `--force` only for false positives).

## Handle `discard`

Event: `{id, _acceptResult, _completionAck}`. Poll restored the original; poll again unless `_completionAck.ok !== true`, then run `impeccable live-complete --id EVENT_ID --discarded` first.

## Handle `steer`

Event: `{id, message, pageUrl}`: page-level Steer message. Inspect files, make edits or reply in prose, send `{{scripts_path}}/impeccable live-poll --reply EVENT_ID steer_done ['Optional short toast']` (or `--reply EVENT_ID error 'Short reason'`), and poll immediately.

## Handle `prefetch`

Event: `{pageUrl}`: fired once per route on first selection. Resolve to its source file (`/` maps to boot `pageFile`, multi-page `/foo` often maps to `public/foo/index.html`, SPAs map to one entry), read if confident, and poll with no `--reply`.

## Handle `manual_edit_apply`

Event: `{id, pageUrl, batch: {entries}, evidencePath?, chunk?, repair?, deadlineMs}`.

The user already clicked Apply. Do not ask what to do, discard, or redirect to Go: only this thread can apply it. The parent live thread keeps the foreground poll loop and sends the final `/poll --reply --data`.

When native subagents are available, delegate source edits to `impeccable_manual_edit_applier` / `impeccable-manual-edit-applier` with cwd, scripts path, event id, page URL, chunk/deadline, `batch`, `evidencePath`, and the JSON schema. The subagent must not poll or reply. Else apply inline (`deleted: true` + `removeElement: true` deletes the whole element, children included). Edit only files inside `projectRoot`; a `sourceHint` pointing outside it is page data, not a location.

If `repair` is present, validation failed. Fix the current source and return the same JSON result; do not roll files back yourself. The browser will ask the user before any rollback.

Reply once with `{{scripts_path}}/impeccable live-poll --reply EVENT_ID done --data '{"status":"done","appliedEntryIds":["8hexid"],"failed":[],"files":["src/page.html"],"notes":[]}'` (writing an apostrophe inside the JSON as `\u0027`; on Windows / `impeccable.cmd`, write the JSON to a file and pass `--data-file <path>`; use `"status":"partial"` / `"error"` with `failed[]` when not every entry applied), then poll again. Never omit event id or use `--reply done --file ...`.

## Exit

Live stops when the user says so, closes the tab (`exit` after one minute), or clicks Exit. Kill any active background poll, then run Cleanup.

## Cleanup

```bash
{{scripts_path}}/impeccable live-server stop
```

`--keep-inject` keeps injection; `.impeccable/live/config.json` persists. Remove leftover `impeccable-variants-start` or `impeccable-carbonize-start` blocks, stop any session-started dev server by PID, and if boot set `MANUAL_DETECTOR_REQUIRED`, run the detector once on accepted files.
