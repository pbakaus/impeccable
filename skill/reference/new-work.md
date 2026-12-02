# New visual work

Use this flow for a new surface or replacement visual identity. PRODUCT.md owns product truth; DESIGN.md owns durable visual decisions; a surface brief owns route/artifact strategy. Complete [init.md](init.md) first if PRODUCT.md is missing (missing DESIGN.md does not route back to init). For a chosen comp's region map, see [region-map.md](region-map.md).

## 1. Decide what is already true

Read DESIGN.md, representative code, tokens, components, and assets.

- **Redesign:** preserve product truth, content, function, constraints, and explicit brand commitments; replace the old visual world rather than polishing it. The old look is evidence of what the subject is, not authority over what it becomes.
- **Established world:** inherit it. Missing DESIGN.md never erases coherent code identity; document it instead of inventing one. <!-- rule:skill-new-work-gate -->
- **Incomplete brand:** preserve confirmed assets and recognizable traits, then expand the system with the user for this surface.
- **Seeded world:** DESIGN.md frontmatter names a catalog `world:` (written by `impeccable world <id>`) and no code carries it yet (starter CSS doesn't count). Treat it as established even if boot reports no visual authority: never roll or replace unasked (explicit user redesign overrides via step 4 of [new-work-world.md](new-work-world.md)). Its prose/colors are directional; first build resolves them and `document` records the real system after. Surface roll deals structures only for that world. With no page to screenshot yet, DESIGN.md's `Reference image:` line is the anchor: on comp-led builds pass it as reference; on code-led builds download it into `.impeccable/reference/` (never `.impeccable/mocks/`) and open the relative path before coding.
- **No visual authority:** create a new world with the user.

A section, component, feature, or state inside an established surface inherits that surface; never turn a local addition into an identity exercise.

## 2. Ask what will change the work

Before implementation, get the user's answer through the structured question tool when available. Ask two or three related questions; a precise request needs only a compact confirmation. Skip settled facts, not the confirmation: DESIGN.md settles the visual world, not this surface's purpose or concept.

- **Persuade:** who must act, what they should believe, which real proof, content, or assets earn that belief.
- **Operate:** the task, information, important states, frequency, constraints.
- **Read:** the reader's question, source material, structure, wayfinding.
- **Experience:** what leads, how exploration unfolds, which interaction or transition matters.

Across modes, ask what success looks like, what must remain untouched, and what would make a polished result feel wrong. Never ask for CSS values or canned aesthetic lanes. On a new or replacement world these are product questions only: propose no look of your own before concept-seed has run, because a direction named in a question is the one the answer confirms.

## 3. Choose the right amount of invention

### Extend an existing surface

Inherit its world and composition. Resolve only the new purpose, content, hierarchy, states, interaction, and integration. No concept tournament, and no DESIGN.md rewrite unless the user approves a durable system change.

### Create a whole surface inside an established world

Keep the visual system fixed. Derive 5-7 materially different structures from content, task, and behavior, ordered by resonance. For an open whole page, screen, or flow, run:

`{{scripts_path}}/impeccable concept-seed --scope surface --mode <mode>`

It deals three of your structures. Present them as equal-salience cards on the decision page (dealt lead under kicker THE ROLL, with steer and re-roll). Each card declares `kind`: `assigned` (dealt lead), `dealt` (other dealt structures), or `challenger` + `catalogId` (SOURCE ID). No canon or pick card at surface scope.
- **Comp-led** (per PRESENTATION block, with image gen): declare a `comp` under `.impeccable/mocks/decision/` per card, generated after serving in reading order under [visualize.md](visualize.md) and concept-seed's MODE RULES block. Anchor each comp with a screenshot of an existing page (or seeded `Reference image:`) via reference image input (`impeccable generate-image --ref`), never prose paraphrase alone.
- **Code-led** (or no image gen): give each card a first-viewport `html` sketch per PRESENTATION block (fallback: `wireframe` per `impeccable serve-question --schema`).
- Locking a comp builds comp-led (discharging [visualize.md](visualize.md)'s 3-option round); locking a sketch builds code-led matching that composition. Skip the roll for local extensions or precisely specified narrow requests.

### Create or replace the visual world

Read [new-work-world.md](new-work-world.md) now and follow it. Return for step 4 once a direction is locked.

### The build path of a decision round

Never ask comp-led vs code-led inside a round; follow concept-seed's PRESENTATION block and let the page's toggle handle exceptions.
- **Default:** Operate and Read are always code-led. Persuade and Experience use `.impeccable/config.local.json` over `.impeccable/config.json` (`buildPath`); unset defaults to comp-led when image gen exists, else code-led (stated in one line, no toggle).
- **Toggle:** pass `buildPath: { "value": <default>, "toggle": true }` whenever image gen exists. A flip binds that session only, with one exception: if `buildPathFlipped` is true on Persuade/Experience in a project with no recorded `buildPath`, ask once after the round whether to make it the standing default; write the chosen value (`yes` -> flipped, `no, just this once` -> original default) to `.impeccable/config.json`. Never ask when untouched or on Operate/Read; if the user explicitly asks to change the standing default, update without asking.
- **Comp-led:** chosen comp is law (non-optional); finish review audits the build against it.
- **Code-led:** chosen HTML sketch is the composition; QUALITY BAR boards calibrate finish; ambition lives in FIRST VIEWPORT plus named signature interaction and motion grammar. Still declare each card's `comp` path as a flip reserve: if `--wait` returns `BUILD PATH FLIPPED`, generate open cards' comps (lead first) and wait again.
- Structured-tool fallback has no toggle and builds on PRESENTATION's path. `followup: true` delivers any later round via `--update`. <!-- rule:skill-build-path-round -->

## 4. Commit the world

Pick a color strategy first: **Restrained** (world-tinted neutrals + one accent; common on Operate/Read), **Committed** (one saturated color owns 30-60%), **Full palette** (3-4 named roles), or **Drenched** (surface IS the color). Persuade and Experience have permission for bolder strategies; commit color at page scale, not scattered accents. Pick dark/light from a one-sentence physical use scene (who, where, ambient light), never habit. <!-- rule:skill-color-strategy -->

Choose typefaces like objects from the subject's world. Operate/Read suit system/workhorse UI faces; Persuade/Experience want distinct voices. Avoid these training-data defaults unless no other face satisfies a non-stereotypical reason: Fraunces, Playfair Display, Cormorant, Lora, Crimson, Newsreader, Syne, Space Grotesk, Space Mono, IBM Plex, Inter-as-display, DM Sans, DM Serif, Outfit, Plus Jakarta Sans, Instrument Sans. <!-- rule:skill-typo-reflex-faces -->

**Calibration:** where the brief leaves aesthetics open, rework if you land in a saturated AI cluster (warm cream + high-contrast serif + terracotta/signal-red; near-black + neon glow; broadsheet hairlines + italic serif + tracked mono labels; flat ink + hard offset shadows + heavy condensed type) or any look guessable from category alone. <!-- rule:skill-calibration-saturated-looks --> Negative constraints (no gamification, no hype) and product adjectives (quiet support, calm coaching) rule out devices, not visual energy. <!-- rule:skill-constraints-rule-out-devices-not-energy --> Bookish, warm, or child-facing subjects span full saturated bookcloth/jacket/endpaper palettes, not default cream + serif. <!-- rule:skill-book-subject-not-cream-license --> A pinned world keeps its full material range rather than its softest cliché. <!-- rule:skill-pinned-world-not-default-rendition -->

<claude>
Measured rendition prior: warm, bookish, family, and child-facing subjects drift toward cream/parchment/ivory/lamplight + serif italic even when unasked. Treat that palette as spent. Before coding an unpinned Persuade surface, check OWN-WORLD and rework from saturated world materials (bookcloth, thread, jackets, endpapers) if it landed on cream or parchment.
</claude>

## 5. Record the decision

Before code, record the chosen direction as a development-only contract under `## Direction contract` in the relevant surface brief (create or update even if no other strategy needs persistence). Six short blocks (~150 words; don't spend tool calls counting):
- **THESIS:** the one idea owned and the category default refused.
- **OWN-WORLD:** palette and component language, recognizable with content removed.
- **STORY:** what the visitor understands, believes, and does.
- **FIRST VIEWPORT:** exact composition, scale, and primary action placement.
- **FORM:** chosen form, ordered-list position, and the SEED REFERENCE concept-seed printed (`seed:` + 16 hex), never the raw seed key (for unavailable: `seed: none (unavailable)`; for a direction pinned whole skipping the roll: write `seed: none (pinned)` in place of both the list position and the reference, followed by the quoted words that pin it).
- **FINISH:** verbatim `"unreviewed and undocumented is unfinished; this build ends with the finish review, the verdict, DESIGN.md, and every shipping raster carrying its provenance"`.

If a block reads like a mood, the direction isn't decided yet. <!-- rule:skill-decide-then-build -->

Never copy the direction contract into implementation source or any browser-delivered artifact: no HTML or framework comments, hidden DOM, `<template>` elements, `data-*` attributes, rendered JSX/TSX, serialized props or state, React Server Component payloads, client bundles, metadata or JSON-LD, accessibility-only text, or sibling served files.

On a new or replacement world, DESIGN.md is written at finish from the built world (section 7); ordinary extensions do not rewrite DESIGN.md. <!-- rule:skill-design-md-from-the-build -->

Read before updating, then write and verify:
- `{{scripts_path}}/impeccable surface-brief read <primary-target>`
- `{{scripts_path}}/impeccable surface-brief write <primary-target> <body-file> [related-target ...]`
- Read the brief once more and verify all six contract blocks and the seed reference (`seed: none (unavailable)` or `seed: none (pinned)` when a direction pinned whole skipped it) are present before building. Keep the brief small (scope, mode, audience/job/proof/constraints, direction, open decisions); don't duplicate PRODUCT.md or DESIGN.md tokens.

On a comp-led build with image generation available, never skip [visualize.md](visualize.md) (3 compositional options: chosen decision comp + 2 variations; already discharged if a surface round locked a comp). On code-led builds, skip by contract and enforce ambition via FIRST VIEWPORT + signature interaction. <!-- rule:skill-visualize-before-build -->

For `shape`, return the selected direction to [shape.md](shape.md) and stop before persistence or implementation.

## 6. Build with full commitment

Build the assigned direction at full commitment (never a safer rendition); rebuild every atom (nav, buttons, inputs, links) in the form's vocabulary. <!-- rule:skill-commit-every-atom -->

### Comp-led: the comp is a measured contract

On a comp-led build, read [new-work-comp.md](new-work-comp.md) before writing the spec or any code, and follow its measured contract, spec, and build-phase gates.

### Both paths

- **First viewport = thesis, not header.** Demonstrate the mechanism immediately at real scale; if a visitor after one viewport could only name a mood, commit further.
- **Prove, don't claim.** Show the interface/mechanism at work; author full-fidelity synthetic demonstration data (labeled synthetic), never invent factual claims.
- **Author assets, never substitute chrome.** Author real names, entries, copy, covers, textures; never substitute gradients, glass, icon tiles, or many-vertex `clip-path` polygons (detector flags the last two). <!-- rule:skill-author-assets-not-chrome -->
- **Print techniques on code-led builds:** engraved/etched/pen-and-ink worlds use line strokes, clipped SVG hatching patterns, and translucent washes, not flat clip-art fills; one drawn subject per plate, never write a drawing engine.
- **Build web leverage:** implement named techniques (canvas, WebGL, view transitions, generative motion) for real, not static imitations.
- **Pace the scroll:** vary density, scale, imagery, motion, and quiet inside one spacing rhythm (more space above headings than below), anchored by a real close.
- **Verified imagery:** search for the subject's physical object; verify stock URLs resolve.
- **Orchestrated motion:** author the form's native motion once; bound expensive effects; keep content visible by default.

Preserve semantics, accessibility, performance, responsiveness, project conventions, and working behavior.

## 7. Inspect and finish

### Capture and self-check

Capture target sizes in one pass per breakpoint:
- **Web:** `{{scripts_path}}/impeccable first-viewport <page> --thesis <FIRST VIEWPORT selector> --action <primary action selector> --capture .impeccable/review` (writes `desktop.png`, `mobile.png`, checks fold/gaps/sample labels/`--figures-supplied`/dead action; build no custom screenshot harness). Add `user-<width>.png` when the harness reports the user's viewport width.
- **Native:** shipped device classes per OS (e.g. `phone.png`, `tablet.png`, suffixed per OS on adaptive) per the platform reference.
- **Interactive surfaces:** one additional pass driving every reachable state (open, closed, hover, focus, error, empty, overlong) for overlap and clipping.

Validate every capture before sending: settle/disable entrance motion, capture full-page from document top, capture comp comparison at comp dimensions, open each image once to confirm no blank/wrong/half-loaded regions (invalid captures waste the review on `disposition: recapture`). <!-- rule:skill-capture-validity -->

Walk the direction contract over the captures (every STORY action works; every code-drawn subject reads at shipped size; Persuade communicates what/why/action in seconds). On comp-led builds, also run `{{scripts_path}}/impeccable comp-diff --comp <approved comp> --build .impeccable/review/desktop.png --spec .impeccable/build/spec.json --out-dir .impeccable/review/diff/final` and fix missing/contradicted regions. Fix material gaps in one batch and confirm once (no per-tweak loops; open build-phase gates stay open until passed).

After confirmation, stop in-thread defect hunts. On hookless web builds, run `{{scripts_path}}/impeccable detect --json` once on changed targets, fix mechanical issues, and pass remaining findings to the reviewer (native platforms skip `detect` and state so in the packet).

### Finish review handoff

Spawn the shipped `impeccable-finish-reviewer` (`impeccable_finish_reviewer` in Codex; `/impeccable-finish-reviewer` in Cursor; Copilot: "Use the impeccable-finish-reviewer agent") **fresh with no forked history** (`fork_turns: 0` in Codex; never read agent definition files first; wait with one long timeout; respawn once on empty/thrashed return). Pass: original request, confirmed answers, artifact path, `.impeccable/review/` screenshot paths (required list), direction contract, hook/detector findings, QUALITY BAR + approved comp (or decision comp on code-led), comp-led build state/spec/diff dirs (`.impeccable/build/state.json`, spec, `.impeccable/review/diff/hero/` + `final/`), `craft-floor.md` path, whether code-led and whether image gen existed, and on native `[ios.md](ios.md)`/`[android.md](android.md)` + "no detector ran". Only harnesses with zero subagent capability run [degraded/finish-reviewer.md](degraded/finish-reviewer.md) inline after stepping out of build context, disclosed in one line. <!-- rule:skill-finish-separate-reviewer -->

Act on the disposition (exactly four):
- **recapture:** evidence failed; recapture cleanly and run a fresh full review (never a verdict pass).
- **rebuild:** wholesale fidelity failure; re-derive named regions/assets immediately and send for a fresh full review (inform user; consult only on a second rebuild or if discarding user-approved content).
- **ship:** report verdict at scope and proceed to documenter.
- **fix:** apply material fixes in one batch (work strictly from reviewer findings; no second detector), rebuild once, recapture same files (comp-led: rerun `build-phase advance` if open), and return recaptures to the same reviewer for a Verdict Pass (or [degraded/finish-reviewer.md](degraded/finish-reviewer.md)'s Verdict Pass). Unattended runs get **one** correction round, and the follow-up review/verdict is final (report open items). Attended runs may run a second batch if fixes stay partial/unresolved; if still open after the second verdict, let the user choose ship vs another round. Stop whenever a round resolves nothing. <!-- rule:skill-verdict-bounds-the-finish -->

**Late raster provenance:** any raster created/replaced in a fix or rebuild round keeps provenance under [visualize.md](visualize.md)'s Produce rules; delete abandoned rasters in the same batch. Run `{{scripts_path}}/impeccable embed-prompt --scan <asset-dir...>` before review/verdict and embed missing prompts/origins (never delete flagged shipping rasters). <!-- rule:skill-late-raster-provenance -->

Report the final verdict under its exact disposition word and scope (a verdict pass proves listed fixes resolved, not whole-surface cleanliness; never soften open material findings). If the user presents counter-evidence (screenshot, comp mismatch), put it in a fresh full review packet instead of patching inline and self-certifying. <!-- rule:skill-user-evidence-reopens-review -->

### Documentation and close

After the last correction, on a new/replacement world or approved system change where `DESIGN.md` exists at the write boundary, show the existing file first. {{ask_instruction}} Offer refresh, overwrite, or merge (exception: a seeded world's first build auto-refreshes, keeping `world:` and sidecar `seededFrom`). Then spawn the shipped documenter, `impeccable-documenter` (`impeccable_documenter` in Codex), in parallel with the post-correction verdict/review request (and re-spawn after any later batch once the prior documenter returns) with: project root, artifact path, direction contract, PRODUCT.md, [document.md](document.md), write boundary, and the user's choice. Without subagents, load [degraded/documenter.md](degraded/documenter.md) and [document.md](document.md). Verify outcome: new/replacement/seeded worlds and approved system changes require token-bearing `DESIGN.md` **and** `.impeccable/design.json`; ordinary extensions check against the incumbent system, preserve files, report evidence, and leave pre-existing drift alone. Finish only when review and documentation are complete. <!-- rule:skill-documenter-records-the-world -->

On comp-led builds, record `{{scripts_path}}/impeccable build-phase finish --disposition <ship|fix|rebuild|recapture>` before closing (re-run `finish --disposition ship` after any post-ship edit; report any refused/open phase rather than recording `fix` over it).

Open the final response with the result: one line stating the page is ready and how to open it (running URL, serve command, or file path), or what remains, followed by the verdict at scope. Report findings only on shipping files (never `.impeccable/` mocks/snapshots). <!-- rule:skill-finish-opens-with-the-result -->
