### Purpose

Resolve one stable target, run two independent assessments, synthesize a design critique, persist a snapshot, and offer to fix what it found. The chat reply is the deliverable, written for a person: plain words, every finding, no codes. The snapshot archives it with a reference block of IDs and scores for polish and the next critique.

### Hard Invariants

- Both Assessment A (design review) and Assessment B (detector and browser evidence) are required. Native platforms run A alone (see Assessment Orchestration).
- Whenever a sub-agent tool is exposed, Assessment A and Assessment B MUST run as two isolated sub-agents. Running inline when a sub-agent tool exists is a degraded run and is forbidden unless no sub-agent tool exists (or the user declined on harnesses that require permission).
- Any degraded run MUST open its report with one italic plain-words line: `*Reviewed in one pass instead of two independent reviews, because <reason>.*` A silent degraded critique is a failed critique. Dual-agent and native runs print none.
- The chat reply never shows finding IDs (`F3`), severity codes (`P1`), heuristic names or numbers, "Assessment A/B" or "DEGRADED"; those belong to the archive's **Reference block**.
- Assessment A must complete before detector findings enter synthesis so deterministic findings never anchor design judgment.
- Skipping `impeccable detect` fails the critique unless the platform is native or the detector is missing or crashes after a real attempt.
- Viewable targets require browser inspection when available. Any local server started only for critique must run in the background, record its stop method, and be stopped before reporting unless the user asks to keep it. Never claim a visible overlay exists unless script injection succeeded and the detector ran in the page.
- Write the entire report first and place the closing offer last, with nothing after it, because prose emitted after a structured question is withheld until the user answers. A run that ends with neither the offer nor a literal `Questions skipped: <reason>` line is incomplete.

### Setup

1. **Resolve the target** to a concrete file path or URL, preferring a source path over a dev-server URL when both refer to the same surface because paths stay stable while ports drift. If the request could mean several surfaces, ask which first; the only up-front question.
2. **Confirm the target slugs cleanly**:
   ```bash
   .agents/skills/impeccable/scripts/impeccable critique-storage slug '<resolved-path-or-url>'
   ```
   Pass the resolved target directly to later commands and never hand-write a slug; if this exits non-zero, skip persistence and trend for this run and continue the critique.
3. **Read `.impeccable/critique/ignore.md`** if present and silently drop matching findings. It is the only prior-run input the review and its scores consume.

### Assessment Orchestration

**Native platforms** (`ios` / `android` / `adaptive`): Assessment B does not apply because `impeccable detect` and the browser overlay read only web markup. Run Assessment A alone in this context and skip both sub-agent gates below, the Codex permission question included; this is the complete native method and carries no degraded banner. Do not run `impeccable detect` on native source because its empty output reads as clean.

Delegate Assessment A and Assessment B to separate sub-agents that never see each other's output, and withhold findings from the user until synthesis.

Sub-agent gate (all harnesses):
- Unless overridden below, spawn A and B as two isolated parallel sub-agents whenever a sub-agent tool is exposed.
- Desktop apps (see **Desktop apps** under Assessment B) run sequentially instead of in parallel so both agents do not drive one window at once: seed the window, run A until it restores the window, then run B. Because both remain isolated sub-agents, this is not degraded.
- If and only if no sub-agent tool is exposed (or the user declined), fall back sequentially: read [critique-rubric.md](critique-rubric.md), finish Assessment A, then run Assessment B, synthesize, and open the report with the degraded line. Always record the method in the reference block.

Codex sub-agent gate (overrides the default above):
- Asking permission is normal, not degraded. If `spawn_agent` is exposed and the user already permitted sub-agents, spawn A and B immediately (sequentially for desktop apps).
- Otherwise, if `spawn_agent` is exposed, ask once: "Impeccable critique is designed to run two independent sub-agents for an unanchored assessment. May I use sub-agents for this critique?" Stop until the user answers. If declined, run sequentially (reason: "you asked me not to use helper agents").
- If `spawn_agent` is unavailable, run sequentially (reason: "this session can't start helper agents"). If spawning fails after permission, run sequentially (reason: "starting helper agents failed"; exact error in Run Details).
- Prefer `fork_context: false` with self-contained prompts (cwd, target, live URL, references, product context, and output contract). When using `fork_context: true`, omit `agent_type`, `model`, and `reasoning_effort`.

**Read-only or delegated run:** Where the run cannot spawn agents, write to the repo, or ask the user (subagent, CI, or headless), keep the native path above if native; otherwise read [critique-rubric.md](critique-rubric.md), run Assessment A inline under the degraded line (reason: "this delegated run can't start helper agents"), run Assessment B via `detect --json` on source plus `detect --json <url> --viewport <WxH>` at target viewports (390x844 for phone) without live-server or overlay, skip snapshot persistence, and close as **Close with one offer** says for delegated runs.

When browser automation is available, each assessment opens its own fresh tab rather than reusing an existing tab (except desktop apps).

### Assessment A: Design Review

Read relevant source files and visually inspect the live page when browser automation is available; think like a design director. When the app cannot run and committed visual-regression goldens or screenshot fixtures exist, inspect them and verify their target and freshness against current tokens, CSS, components, or assets.

Evaluate:
- **Design specificity:** Is the composition, interaction, and visual language grounded in this product, or could an unrelated product use it unchanged? Judge this before seeing detector output.
- **Holistic design:** Hierarchy, information architecture, emotional fit, discoverability, composition, typography, color, accessibility, states, copy, and edge cases.
- **Cognitive load:** Consult the Cognitive Load Assessment in [critique-rubric.md](critique-rubric.md) and report checklist failures and decision points with more than four visible options.
- **Emotional journey:** Peak-end rule, emotional valleys, and reassurance at high-stakes moments.
- **Nielsen heuristics:** Consult the Heuristics Scoring Guide in [critique-rubric.md](critique-rubric.md) and score all ten heuristics from 0 to 4, marking any heuristic the mode-applicability rule allows as `n/a` rather than forcing a score.
- **Behavior:** Trace each control's failure path in the scripts (copy, submit, toggle); never judge behavior from a screenshot.
- **Persona red flags:** Select personas using the table in [critique-rubric.md](critique-rubric.md), plus 1 to 2 project-specific personas from PRODUCT.md's `## Users` when present, and walk each through the primary action.

Pass the path to [critique-rubric.md](critique-rubric.md) when Assessment A runs in a sub-agent so the parent skips loading it; read it directly when A runs inline or on native targets.

Report every defect as its own finding (`F1`, `F2`, and so on) with P0-P3 severity, heuristic, location, what is wrong, and the fix, without capping or bundling so the next run can verify each one. For every heuristic below 4, name the findings whose fixes earn its next point (`F3, F7 -> 3`), P0 and P1 first. Return the design-specificity verdict, heuristic scores with next points, cognitive load, emotional journey, 2 to 3 strengths, every finding, persona red flags, and provocative questions.

### Assessment B: Detector and Browser Evidence

On web targets, Assessment B is mandatory and must remain isolated from Assessment A until both finish.

CLI scan:
```bash
.agents/skills/impeccable/scripts/impeccable detect --json '[target]'
```
Pass markup files or directories as `[target]` (never CSS-only files); skip the CLI scan for URLs and use browser visualization; narrow scope or ask on trees with 500+ scannable files. Exit 0 means no findings and exit 2 means findings; always report what was scanned (files, URLs, and viewports) rather than calling an empty scan clean, because the detector does not judge layout. If the detector is missing or fails to load, report the deterministic scan unavailable and continue with browser and manual review.

Browser visualization is required for viewable targets when browser automation is available (prefer a localhost URL over `file://` unless the browser supports `file://`):
1. Open a fresh tab and navigate, preferring native browser screenshot tools before custom Playwright or Puppeteer scripts.
2. Preflight mutable injection by setting `document.title` and appending a `<script>` tag; read-only evaluate APIs do not count. If mutation is unavailable, skip the live server and injection and report the fallback signal.
3. If mutation works, start `.agents/skills/impeccable/scripts/impeccable live-server --background`, present the browser if supported, label `[Human]`, scroll to the top, inject `http://localhost:PORT/detect.js`, wait 2 to 3 seconds, read `impeccable` console messages, then run `.agents/skills/impeccable/scripts/impeccable live-server stop --keep-inject` (using `--keep-inject` so a read-only critique never edits the project's entry HTML).
4. If no `[impeccable]` line appears, or only `detector core unavailable` appears, inspect unfiltered console logs: on a CSP violation for `detect.js` or WebAssembly, report `overlay blocked by CSP`, suggest serving without that header without proxying or stripping headers yourself, and skip remaining pages; otherwise report the observed error as the fallback signal.
5. On multi-view targets, inject across 3 to 5 representative pages.

**Alignment** (URLs, delegated too): run `.agents/skills/impeccable/scripts/impeccable measure align <url>` and `measure optical` per page and viewport (`--selector` if scoped); stop at 0 hits. Else rerun with `--overlay <tmp>.png` (fine when delegated) and read every crop. Crops of another page or state (a sign-in wall) mean it was unmeasured; say so. Otherwise keep a candidate, crop path in `Where`, only if its crop shows the miss at 1x; others are false positives.

**Desktop apps** (Electron, NW.js, CEF, WebView2): launch with a local-only DevTools port (`--remote-debugging-port=9222`, or `WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS=--remote-debugging-port=9222` on WebView2, bound to 127.0.0.1 with test data), seed the state with the window visible on screen so pixel contrast reads run, scan with `.agents/skills/impeccable/scripts/impeccable detect --cdp 9222 --target '<URL or title fragment>' --json`, and capture screenshots via CDP (`Page.captureScreenshot`) without a live-server overlay. Run A then B in turns and restore the window state after each. Tauri on macOS (WKWebView) and Linux (WebKitGTK) expose no CDP: run Assessment A and the source scan only and note so in the reference block's Run Details.

Codex Browser note: Use the Browser skill and skip `file://`. Call `visibility.set(true)` only after mutable injection is confirmed and verify with `get()`. Read results with `tab.dev.logs({ filter: "impeccable" })` and fallback errors with `tab.dev.logs()` unfiltered. Playwright's `evaluate(...)` surface is read-only; do not rely on it for mutation.

Return CLI findings and counts, browser console findings, false positives, and skipped or failed browser steps with concrete reasons. Reuse usable CLI findings from Assessment B instead of rerunning `impeccable detect` in the parent.

Codex failure accounting: the reference block's run details must report target slug, ignore list, assessment independence, CLI detector, browser visibility, overlay injection, live-server cleanup, and any fallback signal; temp-file cleanup is reported in chat after persistence. Do not run repo status checks or unrelated verification after assembling the report.

### Generate Combined Critique Report

Synthesize both assessments into one design-director critique, not a concatenation. Present the full report in chat, not a summary and link.

Codex final-answer note: `$impeccable critique` produces a full report artifact, so the chat response should exceed concise close-out length. Never title it "Critique Summary" unless asked for a summary.

#### Write it for a person

**Every surviving finding from both assessments appears**, none capped or dropped; one fix in several places is one item naming each place: P0 and P1 under **Fix first**, P2 under **Worth fixing**, P3 under **Polish**, so counts equal `p0_count + p1_count`, `p2_count`, `p3_count`. Say "the design review" and "the automated scan"; name people by role ("someone on a phone who gets interrupted"), never by the rubric's persona names, and findings by headline. Leave out target, viewport, method, slug and steps that went fine; mention a failed step only when it limits trust in a finding. Print this shape:

```markdown
## <Page or product name>: design critique

*<Degraded line, only on a degraded run.>*

### The short version
<What works, what fails, the biggest opportunity: 3 to 5 sentences.>

### Does it feel made for <product>?
<Does it belong to this product, or could another use it unchanged?>

<One paragraph on the automated scan: what it found, where it agreed with the design review, what only it caught, each false positive and why. On native, write `not applicable (native platform)` instead. Mention the overlay only if it worked or its failure matters.>

### What's working
- **<Strength.>** <Why.> (2 to 3)

### Fix first (<count>)
**<Headline: the problem as the visitor meets it.>**
<Why it matters, one or two sentences.>
Fix: <concrete change>.
Where: <file:line, selector, or a tool's crop or measurement>.

### Worth fixing (<count>)
<Same shape.>

### Polish (<count>)
- **<Headline.>** <Fix, and where.>

### How different visitors fare
- **<Role>** <the exact element or interaction that fails them on the primary action>.

### Design health: <total> of <applicable max>, <rating>
| | Score | What would raise it |
|---|---|---|
| <row name> | <0-4 or n/a> | <headlines of findings whose fixes earn the next point> |

### Worth thinking about
- <2 to 4 provocative questions, including any tonal mismatch.>
```

A group with no findings gets no heading. Every problem named anywhere is an item; other sections only point back to items. Visitors: Assessment A's personas. Health rows, heuristics 1 to 10 in order: You can tell what's happening; Speaks the visitor's language; Easy to undo and get out; Consistent; Prevents mistakes; Nothing to remember; Fast for people who come back; Nothing unnecessary; Helps recover from errors; Help when it's needed.

The applicable maximum is 4 per scored heuristic (never `of 40` over a partial set). Score honestly: 4 is excellent; most interfaces land at 20 to 32 of 40. On Persuade and Experience surfaces, heuristics 7, 10 or any genuinely inapplicable one may be `n/a` with a one-line reason, renormalizing total and band (**24 of 32**) and recording `max_score` and `na_heuristics`. The rating is the band word from [Scoring the report](#scoring-the-report), lowercase.

Be direct and specific: exact elements, user impact, concrete fixes (never "consider exploring"), no softened criticism.

#### Reference block

Append to the saved report after the reply, never to chat (except delegated runs), so polish and the next critique match findings:

```markdown
#### All Findings
| ID | P | H | Where | What | Fix |
#### Heuristic Scores
<1: 3, 2: 4, ... with n/a where marked>
#### Run Details
<Method line, then each skipped or failed step with its reason and fallback>
```

All Findings: one row per reply finding, `F1` onward, same headline. The method line is `Method: dual-agent (A: <agent-id> · B: <agent-id>)`, `Method: single-context (<reason>)`, or for native:
- Native: `Method: design review only (detector not applicable, native platform)`

Run Details covers only steps before the report, so stale save status is never archived.

### Deliver the Report

Deliver the complete report in chat before running any persistence steps, because a report written only to a file fails the command. Continue after persistence with the trend line and the closing offer.

### Since Last Run

Only when an earlier run left a snapshot: open the newest `.impeccable/critique/*.md` whose frontmatter `target_identity` matches this target, unless it says `closed: true`. Open it only after the report; **never** alter this report's scores or findings. Check each row of its `All Findings` table (or Priority Issues on older snapshots) against current code or this run's observations, marking each earlier ID `fixed`, `partly fixed`, `still open`, or `unchecked`. In chat, print a `### Since last time` section: one line of counts, then each earlier finding by headline with its status, never by ID. The reference block keeps a `#### Since Last Run` table (`| Earlier ID | Status |`).

### Persist the Snapshot

Save the report to `.impeccable/critique/` so `$impeccable polish` can inherit its priority issues. Skip if Setup's slug was null and state: `"Not saved: critique one page, component or file to keep its history."`

1. Write the full delivered report (including Since last time, stopping before the closing offer) followed by the reference block to a temp file.
2. Write the metadata JSON below to a second temp file with your file tool (with shell only, use a quoted heredoc; never put page text in a shell command), then run the write command:
   ```
   {"target":"<user phrasing>","title":"<page title, or empty>","url":"<http(s) URL you viewed, or empty>","pr":"<PR number checked out, or empty>","heuristics":[{"n":<1-10>,"score":<0-4>}],"total_score":<n>,"max_score":<n>,"na_heuristics":"<comma-separated numbers, or empty>","p0_count":<n>,"p1_count":<n>,"p2_count":<n>,"p3_count":<n>}
   .agents/skills/impeccable/scripts/impeccable critique-storage write '<resolved target>' <body-file> --meta <meta-file>
   ```
   Use the observed `<title>` or first h1 for `title`, omit N/A heuristics, set `max_score` to the applicable maximum, and count `p*_count` from the reference block's All Findings. For local files the helper records an exact content fingerprint so polish detects edits. Leave the saved file open on disk (polish closes it). Echo any `Saved to Impeccable: <link>`, `Not saved to Impeccable: <reason>`, or the Pro history line (including detect's `savedTo`) word for word; `REPORTS OFF:` skips trend reading.
3. Delete both temp files regardless of outcome (report `temp-file cleanup failed: <reason>` if deletion fails, without blocking).
4. **Read the trend** for context:
   ```bash
   .agents/skills/impeccable/scripts/impeccable critique-storage trend '<resolved target>' 5
   ```
   Append one human-readable line before the closing offer (never dump helper JSON):
   > **Score over the last 5 runs: 24 → 28 → 32 → 29 → 32 (out of 40)**
   > Wrote `.impeccable/critique/<filename>`.
   When entries have different `max_score` values (missing counts as 40), print each denominator (`24/32 → 30/40`) and note the heuristic sets differed. On the first run, say `"First run for this target, no trend yet."` Persistence errors never block closing the run.

### Close with one offer

In the same message after the report and trend line, ask one question built from the findings, with 2 to 3 options. Ask with Codex's structured user-input/question tool when available, or directly in chat if it is not, and wait for the answer before continuing. Name the work: "Want me to fix the four Fix first problems now?" with options such as those now, everything listed, or choosing which. Never ask generic audience questions, stack questions, or end on an open-ended prompt.

Skip only when the report has **fewer than 3 findings** or on a read-only or delegated run. Emit the offer or the literal line `Questions skipped: <reason>` naming the count or delegated run. A delegated run has no archive, so it prints the reference block, `#### All Findings` first, directly before its skip line.

### After the answer

Fix what the person chose, Fix first before the rest, through the matching commands from $impeccable adapt, $impeccable animate, $impeccable audit, $impeccable bolder, $impeccable clarify, $impeccable colorize, $impeccable critique, $impeccable delight, $impeccable distill, $impeccable document, $impeccable harden, $impeccable layout, $impeccable onboard, $impeccable optimize, $impeccable overdrive, $impeccable polish, $impeccable quieter, $impeccable shape, $impeccable typeset with each finding as the focus, naming each command as you start it. End with `$impeccable polish` if anything was fixed, then: "Run `$impeccable critique` again after these fixes to see what changed."

---

## Reference Material

Assessment A scores against [critique-rubric.md](critique-rubric.md).

### Scoring the report

Rating bands by share of the applicable maximum: 90%+ Excellent (polish only), 70%+ Good (solid, weak areas), 50%+ Acceptable (significant work), 30%+ Poor (core experience broken), below 30% Critical (redesign). A P0 or P1 finding caps the word at Acceptable; the score stays.

#### Issue Severity (P0–P3)

P0 blocks task completion; P1 causes significant difficulty or confusion (anything a user would contact support about); P2 is an annoyance with a workaround; P3 is polish with no real user impact.
