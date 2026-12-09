### Element target

Use with critique or audit when the target is one element on a page: a Live pick (`impeccable designer next` hands `{"t":"critique"|"audit","txId",...,"element":{"name","html","css","origin","source"}}`) or the user names one element.

- **Judge only that element**, at the width and state it was picked in. The page around it is context (its tokens, its neighbours, what it sits in), never the subject. A problem outside the element is left out, or listed once under "Outside the element"; never scored or mixed into its findings.
- **Resolve it** to the source file and selector from `element.source`, and open the page at `element.origin` when a browser is available: read the element's computed styles, box size and ARIA there, not only its markup.
- **The report's first line is its scope line,** copied from this template (size: `element.viewport`, else as judged): `Scope: <element name> (<selector>) in <file>, at <width>x<height>, <state>. Nothing else was judged.`
- **Spend on the element** (overrides page-wide steps): the page is served at `element.origin`, so start no server and seek no browser. Measure once each: `{{scripts_path}}/impeccable detect --json <origin> --viewport <w>x<h>`, `{{scripts_path}}/impeccable shot <origin> --viewport <w>x<h>` (`element.viewport`); keep findings inside the element. Assessments A and B in one context, not degraded; one persona at most.
- **Point every finding into the element:** write each Where from the element's own selector (`<selector> h3`, never `h3`), so Live can draw it on the element.
- **Critique:** score the heuristics on the element alone, and mark the ones one element can't show N/A.
- **Audit:** contrast, target size and focus need computed styles and ARIA. Give each its own line, measured or not run, never passed unread: `Contrast: <ratio>:1`, `Target size: <width>x<height>`, `Focus: <its indicator, or none>`, or `<check>: not run`.
- **Save it as an ordinary snapshot** with the element as its target, `<file>#<selector>` (for example `book.html#.reserve`), so its trend stays apart from the page's.
- **A Live pick also wants the findings back:** write them to a file as a JSON array of `{"severity":"P0"|"P1"|"P2"|"P3","what","fix","where"}`, most severe first, at most 12, each value at most 400 characters, then run `{{scripts_path}}/impeccable designer findings <txId> <file>`. Loop shows them on the element. Close with `Questions skipped: Live element run`.
