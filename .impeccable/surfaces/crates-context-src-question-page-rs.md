---
version: 1
slug: "crates-context-src-question-page-rs"
primary_target: "crates/context/src/question_page.rs"
related_targets: ["crates/context/src/question_page.html", "crates/context/src/serve_question.rs"]
---

## Scope

Operate mode: the local page `serve-question` serves, where someone who is not
a designer picks a look. Per option: a whole picture, a plain name, one
sentence, "Build this one", and quiet "Change it" and "Larger". Under the
cards: "Show me three more" and a box for describing different ones. Preserve
payloads, answers, endpoints, waiting, loading and error handling.

## Direction contract

THESIS: Three pictures and one obvious button each; the page explains nothing.
OWN-WORLD: Inherit impeccable-site's paper-and-instruments proposal: neutral paper,
ink type, one gold mark in the logo. Use system fonts and the existing outlined
SVG logo; no font files or external font requests.
STORY: Look at the options, build one, change one in a few words, or ask for more.
FIRST VIEWPORT: Small brand at top; the heading; three pictures side by side
with name, sentence and buttons; the three-more row under a rule.
FORM: The picked prototype, `docs/picks/REN-3035-world-builder/a2` in the
service repo; no concept roll required.
FINISH: unreviewed and undocumented is unfinished; this build ends with the finish review, the verdict, DESIGN.md, and every shipping raster carrying its provenance

## Authority

The decider picked the "Three pictures" prototype and said "Build this" on its
polished version (REN-3035, 4 Dec 2026). It replaces the card deck, whose
words a first-time user could not read. Cut on purpose: the build-path switch,
the safer and bolder buttons, declined options, each card's spec lines and
its back, and the large view on a phone.

impeccable-site #34 (head eb5348e48fcd94d0d74895488b985988a401a2e2) stays the
light-theme authority, with system fonts. Issue #873 approves following
`prefers-color-scheme` for the page's chrome. Pictures and their backgrounds
keep their own colors in either theme. No new raster assets.

## Built surface

Recorded from `crates/context/src/question_page.html` and the desktop, laptop
and phone captures of a served round.

- **Paper and ink:** light chrome uses neutral paper (`oklch(97.8% 0 0)`),
  raised paper (`oklch(99.5% 0 0)`), ink headings (`oklch(13% 0 0)`), body text
  (`oklch(22% 0 0)`) and muted ink (`oklch(46% 0 0)`) for captions and
  placeholders. Rules use ink at 12% opacity, control borders 45%. Gold appears
  only in the logo. Dark values come from `ui/component-review/theme.css`.
- **Type:** everything is `system-ui, -apple-system, BlinkMacSystemFont,
  "Segoe UI", sans-serif` at 16px/1.5; the heading is 2rem at weight 600
  (1.625rem on a phone); option names are 1.25rem at weight 600. Monospace
  appears only inside a drawn layout's boxes. The wordmark is inline SVG path
  outlines, 30px tall. No font files are required.
- **Layout:** a 1312px maximum content width. Three options across, more wrap
  under them; one column at 1000px and below. Every card shares its row's
  lines (picture, caption, name, words), so names and buttons align whatever
  each picture's shape. A card's sentence and its "Change it" form share one
  cell, so opening the form moves nothing.
- **Pictures:** shown whole at their own shape, 1440 × 900 by default, with a
  hairline and a soft shadow and nothing laid over them. Catalog art carries
  the caption "Inspiration, not your page" under it. A picture not drawn yet is
  a gray field with the word "Drawing…" and a slow opacity fade, off under
  reduced motion.
- **Controls:** 46px tall with 8px corners. Only "Build this one" and "Build
  with this change" are filled (ink on paper, inverted in dark). "Show me
  three more", "Send", Previous and Next are outlined. "Larger", "Change it",
  "Back" and "Close" are an icon and a word with a hover tint. Keyboard focus
  is a 2px ink outline. A posted answer disables every control.
- **Large view:** a full-window dialog on wide screens only: the picture as
  large as the window allows, never cropped, and under it a bar with the name,
  Previous, Next, Change it, Build this one and Close. A sketch shows as
  written there; the card shows it with small copy drawn as bars.
- **After:** a choice leaves that option's picture alone under "<name> it
  is."; asking for more leaves empty frames under "Drawing three more…"; a
  lost server or a round that never arrives says so in the heading with one
  action.

These are facts of this one page, not a replacement global design system. The
user-authorized system fonts are an intentional local override. No raster
assets were created or added.
