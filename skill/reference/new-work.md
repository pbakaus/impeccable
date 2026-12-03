# New visual work

Use this flow for a new surface or a replacement visual identity. PRODUCT.md owns product truth, DESIGN.md owns durable visual decisions, and a surface brief holds strategy for one route or artifact. Complete [init.md](init.md) first when PRODUCT.md is missing; a missing DESIGN.md does not route back to init. For a chosen comp's region map, see [region-map.md](region-map.md).

## 1. Decide what is already true

Read DESIGN.md, representative code, tokens, components, and assets.

- **Redesign:** preserve product truth, content, function, constraints, and explicit brand commitments; replace the old visual world rather than polishing it. The old look is evidence of what the subject is, not authority over what it becomes.
- **Established world:** inherit it. Missing DESIGN.md never erases coherent code identity; document it instead of inventing one. <!-- rule:skill-new-work-gate -->
- **Incomplete brand:** preserve confirmed assets and recognizable traits, then expand the system with the user for this surface.
- **Seeded world:** DESIGN.md's frontmatter names a catalog `world:` (from `impeccable world <id>`) with no code carrying it yet (starter CSS does not count). Treat it as established even when boot reports no visual authority, and never roll or replace it unless the user explicitly asks for a redesign (step 4 of [new-work-world.md](new-work-world.md)). Its prose and colors stay directional until the first build resolves them and `document` records the system. Surface rolls deal structures only for this world. Pass DESIGN.md's `Reference image:` as the comp reference, or on code-led builds download it into `.impeccable/reference/` (never `.impeccable/mocks/`) and open that path before coding.
- **No visual authority:** create a new world with the user.

A section, component, feature, or state inside an established surface inherits that surface. Never turn a local addition into a new identity exercise.

## 2. Ask what will change the work

Before implementation, get the user's answer through the structured question tool when available. Ask two or three related questions. Skip settled facts, not the questions: DESIGN.md settles the visual world, not this surface's purpose or concept.

- **Persuade:** who must act, what they should believe, which real proof, content, or assets earn that belief.
- **Operate:** the task, information, important states, frequency, constraints.
- **Read:** the reader's question, source material, structure, wayfinding.
- **Experience:** what leads, how exploration unfolds, which interaction or transition matters.

Across modes, ask what success looks like, what must remain untouched, and what would make a polished result feel wrong. Never ask for CSS values or canned aesthetic lanes. On a new or replacement world these are product questions only: propose no look of your own before concept-seed has run, because a direction named in a question is the one the answer confirms.

## 3. Choose the right amount of invention

### Extend an existing surface

Inherit its world and composition. Resolve only the new purpose, content, hierarchy, states, interaction, and how the addition joins the surrounding experience. No concept tournament, and no DESIGN.md change unless the user approves a durable system change.

### Create a whole surface inside an established world

Keep the visual system fixed. Derive five to seven materially different structures from the content, task, and user behavior, ordered by resonance. A whole new page, screen, or flow is open unless the person's own words fix its layout; the kind of content (a pricing table, a list of dates, a form) never settles it. When the boot printed HOW_WE_BUILD: skip-layouts, the person turned this round off: derive the structure yourself and build it, with no decision page. Run:

`{{scripts_path}}/impeccable concept-seed --scope surface --mode <mode>`

The script deals three structures so the user gets a real choice outside the ranking rut. Present them on the decision page as equal-salience cards, with the dealt lead first plus steer and re-roll controls, each card's `label` and `thesis` in the plain words a direction round uses and a `title` like "Pick a layout for your Subscribe page". Each card declares `kind`: `assigned` for the dealt lead, `dealt` for the other dealt structures, or `challenger` with `catalogId` (SOURCE ID) for a winning challenger; include no canon or pick card at surface scope.

- **Comp-led (with image generation):** Follow concept-seed's PRESENTATION block. Declare a `comp` under `.impeccable/mocks/decision/` on each card and generate them after serving in reading order under [visualize.md](visualize.md) and MODE RULES. Anchor each comp on an existing page screenshot (or a seeded world's `Reference image:`) via reference image (`impeccable generate-image --ref` or the harness tool), because pixel references stay faithful while prose paraphrases drift.
- **Code-led (or without image generation):** Give each card a first-viewport `html` sketch per the PRESENTATION block, or fall back to `wireframe` (`impeccable serve-question --schema`). Where pages already built in this world exist, the round is code-led whatever the PRESENTATION block printed, with `buildPath.value` `code`: sketches, never generated comps, unless the person asks for pictures.
- **Locking a card sets the build path:** A locked comp builds comp-led and discharges [visualize.md](visualize.md)'s three-option round; a locked sketch builds code-led matching that composition. Skip the roll for local extensions or narrow, precisely specified requests.

### Create or replace the visual world

Read [new-work-world.md](new-work-world.md), follow it, and return for step 4 once a direction is locked.

### The build path of a decision round

Never ask comp-led versus code-led inside a round; follow concept-seed's PRESENTATION block, and let a user who wants the other path say so in chat.

- **Defaults:** Operate and Read surfaces are always code-led. Persuade and Experience surfaces use `buildPath` from `.impeccable/config.local.json` over `.impeccable/config.json`, defaulting to comp-led with image generation; without image generation, state code-led in one line with no toggle.
- **Payload:** With image generation, pass `buildPath: { "value": <default>, "toggle": true }`; the page draws no switch, and ANSWER returns `buildPath` and `buildPathFlipped`. A flip binds this session only, except when `buildPathFlipped` is true on Persuade or Experience with no recorded `buildPath`: ask once after the round whether to make it the standing default, writing yes (flipped value) or "no, just this once" (original default) to `.impeccable/config.json`. Never ask on Operate, Read, or an untouched default; update without asking when the user requests a new default in words.
- **Comp-led:** The chosen comp is law, generated before building if missing, and audited by the finish review; fix rounds are expected.
- **Code-led:** The chosen HTML sketch sets the composition, QUALITY BAR boards calibrate finish, and ambition lives in FIRST VIEWPORT plus a named signature interaction and motion grammar. Still declare each card's `comp` path as a flip reserve: if `--wait` ever returns `BUILD PATH FLIPPED`, generate open cards' comps (lead first) and wait again.
- **Fallback:** Structured-tool fallbacks carry no toggle and follow PRESENTATION's path. Use `followup: true` via `--update` for later rounds over the same table. <!-- rule:skill-build-path-round -->

## 4. Commit the world

Pick a color strategy before picking colors: Restrained (neutrals tinted from the world plus one accent; common on screens people operate or read, where the mode's rules still ask colour to do real jobs), Committed (one saturated color carries 30-60% of the surface), Full palette (3-4 named roles), or Drenched (the surface IS the color). Persuade and Experience surfaces have permission for the bolder strategies; take them when the brief allows. Color commits at page scale: fields that own whole regions, not accents scattered over a neutral ground. Dark or light is never a default: write one sentence of physical scene (who uses this, where, under what light) and let it force the answer. <!-- rule:skill-color-strategy -->

Choose faces like objects from the subject's world, in the mode's register. Operate and Read surfaces are well served by system stacks and workhorse UI faces; Persuade and Experience surfaces want faces with a point of view, and these training-data defaults mean you stopped looking: Fraunces, Playfair Display, Cormorant, Lora, Crimson, Newsreader, Syne, Space Grotesk, Space Mono, IBM Plex, Inter-as-display, DM Sans, DM Serif, Outfit, Plus Jakarta Sans, Instrument Sans. Naming one of these faces anyway requires a reason no other face could satisfy, and a subject association is never that reason: books wanting a serif, bookshops wanting hand-lettering, and tech wanting a mono are the associations the list exists to break. <!-- rule:skill-typo-reflex-faces -->

Calibration: AI-generated interfaces cluster around a few looks regardless of subject: warm cream ground, high-contrast serif display, and a terracotta or signal-red accent; near-black with one neon accent and glowing edges; broadsheet-editorial hairlines, italic display serif, and small tracked mono labels; flat saturated ink with black boxes, hard offset shadows, and heavy condensed display type. All are legitimate when the brief calls for them. Where the brief leaves the aesthetic free, landing in one means the self-check failed: if someone could guess your aesthetic from the category alone, or from category-plus-avoidance, rework until neither answer is obvious. <!-- rule:skill-calibration-saturated-looks --> Energy is not the enemy of trust: a brief's negative constraints (no gamification, no hype) rule out those devices, not exuberance, and adjectives describing the product's behavior (quiet support, calm coaching) do not dictate the surface's energy. <!-- rule:skill-constraints-rule-out-devices-not-energy --> A bookish, warm, or child-facing subject does not soften the calibration: book cloth, thread, jackets, endpapers, and shelf ephemera span the whole saturated spectrum, and cream paper is the smallest corner of that world; landing on cream plus serif for a book subject is the default wearing the subject's clothes. <!-- rule:skill-book-subject-not-cream-license --> A brief-pinned world pins the world, not its softest rendition: the pinned world's full material range stays in play, and a rendition matching what any model ships for that world failed the self-check at execution rather than selection. <!-- rule:skill-pinned-world-not-default-rendition -->

<claude>
Your measured rendition prior: warm, bookish, family, and child-facing subjects come out as cream grounds, serif display with italic accents, and lamplight, even when the assigned direction never asked for them. Treat that first palette as already spent. Before writing code, reread your OWN-WORLD block: when it says cream, paper, parchment, ivory, or lamplight for a Persuade surface the brief did not pin, the rendition failed and you rework it from the world's saturated materials first. The same subject renders as bookcloth, thread, jacket, and endpaper color on other models; nothing about the subject requires your default.
</claude>

## 5. Record the decision

Before writing code, record the chosen direction as a development-only contract under `## Direction contract` in the relevant surface brief (creating or updating it even when no other strategy needs persistence). Write six short blocks totaling roughly 150 words without counting words:

- **THESIS:** The one idea this surface owns and the category default it refuses.
- **OWN-WORLD:** The palette and component language, recognizable with all content removed.
- **STORY:** What the visitor understands, believes, and does.
- **FIRST VIEWPORT:** The exact composition, scale, and primary action placement.
- **FORM:** The chosen form, its ordered-list position, and the SEED REFERENCE concept-seed printed (`seed:` and 16 hex), never the raw seed key (use `seed: none (unavailable)` if unavailable, or write `seed: none (pinned)` in place of both the list position and the reference, followed by the quoted words that pin it, when a direction pinned whole skipped the roll).
- **FINISH:** Verbatim: `"unreviewed and undocumented is unfinished; this build ends with the finish review, the verdict, DESIGN.md, and every shipping raster carrying its provenance"`.

If any block reads like a mood, the direction is not decided yet. <!-- rule:skill-decide-then-build -->

Never copy the direction contract into implementation source or any browser-delivered artifact: no HTML or framework comments, hidden DOM, `<template>` elements, `data-*` attributes, rendered JSX or TSX, serialized props or state, React Server Component payloads, client bundles, metadata or JSON-LD, accessibility-only text, or sibling served files.

On a new or replacement world, the shipped documenter writes DESIGN.md from the built world at finish (section 7); ordinary extensions do not rewrite DESIGN.md. <!-- rule:skill-design-md-from-the-build -->

Read before updating, write, then read the brief once more to verify all six contract blocks and the seed reference (`seed: none (unavailable)` or `seed: none (pinned)` when a direction pinned whole skipped it) are present before building:

- `{{scripts_path}}/impeccable surface-brief read <primary-target>`
- `{{scripts_path}}/impeccable surface-brief write <primary-target> <body-file> [related-target ...]`

Keep the brief small (scope, mode, audience, job, proof, constraints, direction, open decisions) without duplicating PRODUCT.md or DESIGN.md tokens.

On a comp-led build with any image generation available (native tool or API fallback), never skip [visualize.md](visualize.md) (three compositional options: chosen decision comp plus two variations, unless a surface roll already locked a comp). This step is proven to produce the most compositional and ambitious work. On a code-led build, skip by contract and carry ambition in FIRST VIEWPORT and the named signature interaction. <!-- rule:skill-visualize-before-build -->

For `shape`, return the selected direction to [shape.md](shape.md) and stop before persistence or implementation.

## 6. Build with full commitment

Build the assigned direction, not a safer interpretation of it. The form supplies structure, reading order, component conventions, and native motion; the product supplies every fact. Commit every atom: nav, buttons, inputs, and links are rebuilt in the form's vocabulary, and a stock component inside a committed form is a lapse. Land the first build fully committed; the passes that follow exist to make the committed thing clear and effective, never to dilute it. In unattended work, the safe rendition is the known risk. <!-- rule:skill-commit-every-atom -->

### Comp-led: the comp is a measured contract

On a comp-led build, read [new-work-comp.md](new-work-comp.md) before writing the spec or any code, and follow it: the measured contract, the spec, and the build-phase gates live there.

### Both paths

- **The first viewport is a thesis, not a header.** Demonstrate the mechanism immediately, at the scale the form has in life; do not trap the concept inside a standard hero or card shell. The memory test: if someone left after one viewport, what would they describe an hour later? If the honest answer is a mood, the concept has not committed yet.
- **Prove, don't claim.** Show the subject doing its job: the interface at work, the mechanism dramatized, specifics a competitor could not copy-paste. Demonstration data is design material: author it at full fidelity and label it synthetic; claims stay uninventable.
- **Author the assets; never substitute chrome.** Great surfaces live on carefully made content: names, entries, copy, covers, thumbnails, textures. In greenfield work every blank the ask round left open is yours to author at production fidelity; content is authorable, claims are labelable, no section is omittable. Gradients, glass, generic icon tiles, and many-vertex `clip-path` polygons where an authored asset belongs are the gap wearing chrome; the detector flags the last two. <!-- rule:skill-author-assets-not-chrome -->
- **Draw a print material in its own technique.** On a code-led build, a world whose illustration is engraved, etched, or pen-and-ink is drawn as line: strokes carry the form, hatching (SVG patterns clipped to each shape) carries the tone, and colour sits inside the lines as a translucent wash. Flat fills under a thin outline read as clip-art, which the finish reviewer sends back for a rebuild. Use the world's own assets or one drawn subject per plate; never write a drawing engine.
- **Build the form's web leverage.** When the chosen world names a technique (canvas, WebGL, view transitions, generative motion), build the technique itself, not a static imitation of it.
- **Pace the scroll like a studio.** Vary density, scale, image, motion, and quiet inside one grammar; a dense passage earns a quiet one, and the page ends anchored by a real close. One spacing rhythm throughout, with more space above a heading than below it.
- **Use real, verified imagery when the brief implies it.** Search for the subject's physical object rather than the category; one decisive photo beats five mediocre ones. Verify stock URLs resolve.
- **Author motion as material.** Give the page the form's native motion once, orchestrated, rather than scattered hover effects. Bound expensive effects and keep content visible by default.

Preserve semantics, accessibility, performance, responsiveness, project conventions, and working behavior.

## 7. Inspect and finish

### Capture and self-check

Inspect target sizes in one capture pass per breakpoint into `.impeccable/review/`:

- **Web:** Run `{{scripts_path}}/impeccable first-viewport <page> --thesis <FIRST VIEWPORT selector> --action <primary action selector> --capture .impeccable/review` (writes `desktop.png` and `mobile.png`, checks fold, gaps, sample labels with `--figures-supplied`, and dead actions; build no custom harness). Add `user-<width>.png` if the harness reports the user's viewport width.
- **Native:** Capture shipped device classes per OS (`phone.png`, `tablet.png`, suffixed per OS on adaptive) per the platform reference.
- **Interactive surfaces:** Run one pass driving every reachable state (open, closed, hover, focus, error, empty, overlong content) for overlap and clipping.

Validate captures before sending: settle entrance motion first, capture full-page shots from the top, match comp pixel dimensions for comp comparisons, and open every image once to confirm no blank, wrong, or half-loaded regions (invalid captures force `disposition: recapture`). <!-- rule:skill-capture-validity -->

Walk the direction contract over the captures to verify every STORY action works, code-drawn subjects read at shipped size, and Persuade surfaces explain what, why, and the primary action within seconds. On comp-led builds, run `{{scripts_path}}/impeccable comp-diff --comp <approved comp> --build .impeccable/review/desktop.png --spec .impeccable/build/spec.json --out-dir .impeccable/review/diff/final` and fix missing or contradicted regions. Fix material gaps in one batch and confirm once; open build-phase gates stay open until passed.

After confirmation, stop in-thread defect hunts. On hookless web builds, run `{{scripts_path}}/impeccable detect --json` once on changed targets, fix mechanical issues, and pass remaining findings to the reviewer; native platforms skip the detector and note so in the packet.

### Finish review handoff

Spawn `impeccable-finish-reviewer` (`impeccable_finish_reviewer` in Codex; `/impeccable-finish-reviewer` in Cursor; on Copilot, say "Use the impeccable-finish-reviewer agent") fresh with no forked history (`fork_turns: 0` in Codex). Never read agent definitions first; wait with one long timeout and respawn once on empty or thrashed returns. Pass the request, confirmed answers, artifact path, `.impeccable/review/` screenshots, direction contract, hook or detector findings, QUALITY BAR and approved comp paths (or chosen decision comp on code-led builds), comp-led `.impeccable/build/state.json`, spec, `.impeccable/review/diff/hero/` and `final/`, `craft-floor.md`, whether code-led and whether image generation existed, and on native `[ios.md](ios.md)` or `[android.md](android.md)` plus "no detector ran". Only harnesses without subagents run [degraded/finish-reviewer.md](degraded/finish-reviewer.md) inline after leaving build context, disclosed in one line. <!-- rule:skill-finish-separate-reviewer -->

Act on the disposition word (always one of four):

- **recapture:** Evidence failed; recapture cleanly and run a fresh full review, never a verdict pass.
- **rebuild:** Fidelity failed wholesale; re-derive named regions and assets immediately and send recaptures for a fresh full review. Inform the user; consult only on a second rebuild or when discarding approved content.
- **ship:** Report the verdict at scope and proceed to documentation.
- **fix:** Apply material fixes in one batch strictly from reviewer findings (never run a second detector), rebuild once, and recapture the same files (on comp-led builds, rerun `{{scripts_path}}/impeccable build-phase advance` while a phase stays open). Return recaptures to the same reviewer for a Verdict Pass (or [degraded/finish-reviewer.md](degraded/finish-reviewer.md)). Unattended runs get one correction round and that verdict is final. Attended runs may run a second batch if fixes stay partial; if still open after the second verdict, let the user choose between shipping and another round. Stop whenever a round resolves nothing. <!-- rule:skill-verdict-bounds-the-finish -->

Rasters created or replaced in a rebuild or fix round keep [visualize.md](visualize.md)'s provenance rules, and abandoned rasters are deleted in the same batch. Before sending recaptures back, run `{{scripts_path}}/impeccable embed-prompt --scan <asset-dir...>` across shipping raster directories and embed the missing prompt or origin on flagged files without deleting them. <!-- rule:skill-late-raster-provenance -->

Report the final verdict under the reviewer's disposition word and scope without softening open findings or calling a Verdict Pass whole-surface approval. When the user challenges `ship` with their own evidence, put it in a fresh packet and spawn a fresh reviewer for a full review rather than patching inline. <!-- rule:skill-user-evidence-reopens-review -->

### Documentation and close

After the last correction, if DESIGN.md exists at the write boundary on a new or replacement world or approved system change, show it first. {{ask_instruction}} Offer refresh, overwrite, or merge (seeded worlds' first builds auto-refresh, keeping `world:` and sidecar `seededFrom`). Then spawn the shipped documenter, `impeccable-documenter` (`impeccable_documenter` in Codex), in parallel with the post-correction verdict or review (respawning after any later batch once the prior run returns), passing the project root, artifact path, direction contract, PRODUCT.md, [document.md](document.md), write boundary, and that choice. Without subagents, load [degraded/documenter.md](degraded/documenter.md) and [document.md](document.md). New, replacement, seeded worlds, and approved system changes must produce token-bearing DESIGN.md and `.impeccable/design.json`; ordinary extensions compare against the incumbent system, preserve files, report evidence, and leave pre-existing drift alone. Finish only once review and documentation complete. <!-- rule:skill-documenter-records-the-world -->

On comp-led builds, run `{{scripts_path}}/impeccable build-phase finish --disposition <ship|fix|rebuild|recapture>` before closing; any edit after the last captured gate requires rerunning `finish --disposition ship`. Never record `fix` over an open gate; follow its route or report it open.

Open the final response with one line stating the page is ready and how to open it (running URL, serve command, or file path), or what remains, then the verdict at scope. Report findings only on shipping files, never working material under `.impeccable/`. <!-- rule:skill-finish-opens-with-the-result -->
