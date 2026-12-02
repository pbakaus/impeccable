> **Additional context needed**: quality bar and shipping constraints.

Polish is refinement, never concealed redesign: preserve incumbent visual world, content, behavior, and everything outside scope. If the concept itself is wrong, recommend redesign or `bolder` instead. A detector result is defect evidence, not proof of quality; inspect the rendered experience and real interaction path.

## 1. Establish the system

Read DESIGN.md and representative tokens, components, patterns, and neighboring flows (or project conventions). Classify drift before fixing: **missing token** (needs reusable value), **one-off** (replace with shared component/pattern), **conceptual mismatch** (flow/IA/hierarchy diverges from sibling areas), or **local defect** (incomplete/inconsistent). Fix at the narrowest right level; ask when a binding principle cannot be inferred.

## 2. Gather evidence

Use the feature at shipped sizes: desktop + mobile on web (`{{scripts_path}}/impeccable shot <page or url>`); shipped device classes on native per the platform reference. Check completeness, quality bar, constraints, and real states, content lengths, roles, and inputs.

When `impeccable context` printed `INSTRUMENTS`, run `{{scripts_path}}/impeccable measure align <target>` and `{{scripts_path}}/impeccable shot <target> --view guides`, inspect the guides view, fix real findings at their shared CSS/layout root, and re-run `measure align` to verify they clear.

Check for a prior critique snapshot:
```bash
{{scripts_path}}/impeccable critique-storage latest "<resolved target>" --json
```
Exit 0 returns `body` and an exact `snapshot_file` identity (retain until pass end). For local files, the helper compares the file's exact current content fingerprint against the critique's: Unchanged staged, unstaged, or untracked content remains current; any byte change, deletion, or replacement with a non-file closes the backlog while keeping trend history and exits 2. URL targets stay current until closed. Fold in relevant P0/P1 findings from `body` and name the snapshot; exit 2 means none or target changed. Always run an independent pass either way.

## 3. Triage

Fix in order, holding the whole path to one bar:
1. Broken/blocked tasks, data loss, misleading state, inaccessible paths.
2. Missing loading, empty, error, success, disabled, permission states.
3. Flow, hierarchy, responsive, and design-system drift.
4. Visual and motion inconsistencies.
5. Code and asset cleanup.

## 4. Polish the whole path

- **Flow & hierarchy:** match sibling mental models, terminology, disclosure, routing, and save patterns; make primary task and state clear; connect arrival, transition, empty, and recovery paths.
- **Layout & type:** align optically and mathematically to grid/spacing scale; tight groups, generous separation; consistent type across measure, wrapping, localization expansion, zoom, font loading, and every viewport.
- **Color, imagery & icons:** semantic tokens, stable theme meanings; verified text/control/focus contrast in every state; coherent icon family/stroke/weight/alignment; prevent image CLS with aspect ratios, responsive sources, and alt text.
- **Interaction & state:** default/hover/focus/active/disabled/loading/error/success per control; visible keyboard focus, tab order, labels, platform touch targets; coherent, interruptible, performant motion (never animate just to show polish); test long, missing, localized, offline, slow, and permission-limited content.
- **Content & code:** consistent terminology, casing, punctuation, factual copy (ask before changing claims); strip debug logs, dead code, unused imports, obsolete styles, duplication; swap one-offs for shared components; promote genuinely reusable values to tokens.

## 5. Verify and finish

Walk the full path with mouse, keyboard, and touch across all shipped viewports/orientations, supported browsers/OS versions, states, zoom, contrast, focus, semantics, screen-reader names, console errors, CLS, latency, image loading, DESIGN.md, and scope.

Follow context/hook guidance and relevant QA (context requests a manual scan only when no hook is active; never add a second detector pass). Fix real defects; document only narrow intentional exceptions. Finish with a source diff removing churn, orphaned code, and temp artifacts.

When every inherited Priority Issue is cleared, close the retained snapshot:
```bash
{{scripts_path}}/impeccable critique-storage close "<resolved target>" "<snapshot_file returned by latest>"
```
Closes only the processed snapshot; if a newer critique landed meanwhile, its backlog stays live. Skip closing if no snapshot was read, `snapshot_file` wasn't retained, or Priority Issues remain.
