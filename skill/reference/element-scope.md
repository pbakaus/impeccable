### Element target

Use with critique or audit when the target is one element on a page: a Live pick (`impeccable designer next` hands `{"t":"critique"|"audit","txId",...,"element":{"name","html","css","origin","source"}}`) or the user names one element.

- **Judge only that element**, at the width and state it was picked in. The page around it is context (its tokens, its neighbours, what it sits in), never the subject. A problem outside the element is left out, or listed once under "Outside the element"; never scored or mixed into its findings.
- **Resolve it** to the source file and selector from `element.source`, and open the page at `element.origin` when a browser is available: read the element's computed styles, box size and ARIA there, not only its markup.
- **Open the report with its scope line:** `Scope: <element name> (<selector>) in <file>, at <width>x<height>, <state>. Nothing else was judged.`
- **Point every finding into the element:** its Where names a selector or part inside it, so Live can draw it on the element.
- **Critique:** score the heuristics on the element alone, and mark the ones one element can't show N/A.
- **Audit:** contrast, target size and focus need computed styles and ARIA. Any check you couldn't read is listed as not run, never as passed.
- **Save it as an ordinary snapshot** with the element as its target, `<file>#<selector>` (for example `book.html#.reserve`), so its trend stays apart from the page's.
- **A Live pick also wants the findings back:** write them to a file as a JSON array of `{"severity":"P0"|"P1"|"P2"|"P3","what","fix","where"}`, most severe first, at most 12, then run `impeccable designer findings <txId> <file>`. Loop shows them on the element. Close with `Questions skipped: Live element run`.
