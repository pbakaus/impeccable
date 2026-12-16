# Live mode: cold-path handlers

Loaded on demand from [live.md](live.md) when one of these specific events or preview modes arrives.

## Svelte component preview

Applies when `impeccable live-wrap` (or `live-insert`) returns `previewMode: "svelte-component"`:

- `file` is `node_modules/.impeccable-live/<id>/manifest.json`, `componentDir` holds `v1.svelte`, `v2.svelte`, etc., and `sourceFile` is the route.
- The AST scaffold keeps `{#each}`/`{#if}`, passes free collections as one `collection` prop, and writes `componentStubMarkup` into each stub (do not read stubs back).
- Edit `v1.svelte`, `v2.svelte`, etc. in place (never delete and recreate, keep control flow and `propContract` names, never flatten loops).
- Omitted seeded `<style>` rules drop from source on accept. Use semantic classes (no `@scope`, no `data-impeccable-*`).
- Put params in `componentDir/params.json` keyed by variant number (never a Svelte attribute), use `var(--p-<id>, default)` in CSS values and `:global([data-p-<id>="..."])` in selectors.
- Reply `--file` with the manifest path; accept merges mechanically. On `previewFallback`, use the returned source-preview wrapper.

## Handle fallback

Applies when `live-wrap` returns `fallback: "agent-driven"` (`element_ambiguous`, `file_is_generated`, `element_not_in_source`, or `element_not_found`). Find true source yourself while delivering previews now and persisting accepts safely:

1. **Locate true source**: `element_not_in_source` + `generatedMatch` or `file_is_generated` points to a generator template; `element_not_found` points to a runtime component or data source (visual-only edits may fit a shared stylesheet).
2. **Preview in the served file**: wrap the element inside the original slot (`<!-- impeccable-variants-start ID --><div data-impeccable-variants="ID" data-impeccable-variant-count="3" style="display: contents"><div data-impeccable-variant="original">THE ELEMENT, UNCHANGED</div><!-- Variants: insert below this line --></div><!-- impeccable-variants-end ID -->`), add variants after the marker, and reply `--reply EVENT_ID done --file <served file>`. Put each marker on its own line (break minified lines first) and never drop the original slot.
3. **On accept / discard**: on accept, write the chosen variant to true source first; on both, strip the temporary wrapper.

## Required after accept (carbonize)

Applies when `_acceptResult.carbonize` is `true`. Rewrite the stitched-in variant synchronously in five steps before polling:

1. **Locate** in `_acceptResult.file`: `<!-- impeccable-carbonize-start/end SESSION_ID -->` brackets `data-impeccable-css`, followed by `data-impeccable-variant` (inside `data-impeccable-carbonize` on JSX). Read any `<!-- impeccable-param-values -->` comment first.
2. **Move CSS** into the stylesheet that owns that element.
3. **Bake params and selectors**: retarget `@scope ([data-impeccable-variant="N"])` to semantic classes, keep chosen `steps`/`toggle` branches, and substitute `range` literals or update var defaults.
4. **Unwrap**: delete the variant div (and JSX `data-impeccable-carbonize`), `data-impeccable-params`, and `data-p-*` attributes.
5. **Delete leftovers**: remove `data-impeccable-css`, param-values comment, carbonize markers, and rejected rules.

Run `impeccable live-complete --id SESSION_ID` and confirm `phase: "completed"` before polling (`error: "source_dirty"` blocks while artifacts remain; `--force` only for false positives).

## Handle `manual_edit_apply`

Event: `{id, pageUrl, batch: {entries}, evidencePath?, chunk?, repair?, deadlineMs}`.

The user already clicked Apply. Do not ask what to do, discard, or redirect to Go: only this thread can apply it. The parent live thread keeps the foreground poll loop and sends the final `/poll --reply --data`.

When native subagents are available, delegate source edits to `impeccable_manual_edit_applier` / `impeccable-manual-edit-applier` with cwd, scripts path, event id, page URL, chunk/deadline, `batch`, `evidencePath`, and the JSON schema. The subagent must not poll or reply. Else apply inline (`deleted: true` + `removeElement: true` deletes the whole element, children included). Edit only files inside `projectRoot`; a `sourceHint` pointing outside it is page data, not a location.

If `repair` is present, validation failed. Fix the current source and return the same JSON result; do not roll files back yourself. The browser will ask the user before any rollback.

Reply once with `{{scripts_path}}/impeccable live-poll --reply EVENT_ID done --data '{"status":"done","appliedEntryIds":["8hexid"],"failed":[],"files":["src/page.html"],"notes":[]}'` (writing an apostrophe inside the JSON as `\u0027`; on Windows / `impeccable.cmd`, write the JSON to a file and pass `--data-file <path>`; use `"status":"partial"` / `"error"` with `failed[]` when not every entry applied), then poll again. Never omit event id or use `--reply done --file ...`.
