# `distill-fix` Labelled Evaluation Corpus

This corpus evaluates `impeccable distill-fix` for deterministic slop removal with **zero false removals**.

## Rule Defaults

- **Enabled by default:** `codex-grid-background`, `extreme-negative-tracking`, `radial-halo`, `radial-spotlight-glow`.
- **Experimental (off by default; opt in via `--rule <id>`):** `dark-glow`, `gradient-text`.
- All other slop rules are left to the model.

## Structure

- `manifest.json` — ground truth for every case: `split` (`tune` or `held-out`), `rules`, `shouldClear` (expected detector finding reductions), and `mustNotTouch` (exact substrings/markers that MUST remain intact in the rewritten file).
- `tune/` — 20 cases (2/3 of the set) spanning HTML, CSS, JSX, TSX, Vue, and Svelte. Used during development and tuning.
- `held-out/` — 10 cases (1/3 of the set) held out from tuning and used strictly for final reporting.

Every targeted rule family includes both **should-rewrite** examples and **must-not-touch** guardrail examples (informational eyebrows, clickable breadcrumbs, gradient brand marks/logos, meaningful borders on blockquotes/callouts/status rows/active tabs/spinners, focus rings, masked textures, canvas/blueprint grids, code/attribution/CJK em-dashes, live-status pulsing dots, and terminal cursors).
