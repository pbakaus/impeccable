### Purpose

Resolve one stable target, run two independent assessments, synthesize a design critique, persist a snapshot, and ask the user what to improve next. The chat response is the primary deliverable; the persisted snapshot is its archive.

### Hard Invariants

- Both Assessment A (design review) and Assessment B (detector and browser evidence) are required. Native platforms run A alone (see Assessment Orchestration).
- Whenever a sub-agent tool is exposed, Assessment A and Assessment B MUST run as two isolated sub-agents. Running inline when a sub-agent tool exists is a degraded run and is forbidden unless no sub-agent tool exists (or the user declined on harnesses that require permission).
- Any degraded run MUST open its report with `⚠️ DEGRADED: single-context (<reason>)` on the first line. A silent degraded critique is a failed critique.
- Assessment A must complete before detector findings enter synthesis so deterministic findings never anchor design judgment.
- Skipping `impeccable detect` fails the critique unless the platform is native or the detector is missing or crashes after a real attempt.
- Viewable targets require browser inspection when available. Any local server started only for critique must run in the background, record its stop method, and be stopped before reporting unless the user asks to keep it. Never claim a visible overlay exists unless script injection succeeded and the detector ran in the page.
- Write the entire report first and place the closing questions last, with nothing after them, because prose emitted after a structured question is withheld until the user answers. A run that ends with neither targeted questions nor a literal `Questions skipped: <reason>` line is incomplete.

### Setup

1. **Resolve the target** to a concrete file path or URL, preferring a source path over a dev-server URL when both refer to the same surface because paths stay stable while ports drift.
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
- If and only if no sub-agent tool is exposed (or the user declined), fall back sequentially: read [critique-rubric.md](critique-rubric.md), finish Assessment A, then run Assessment B, synthesize, and emit the degraded banner. Always declare the method in the report header.

Codex sub-agent gate (overrides the default above):
- Asking permission is normal, not degraded. If `spawn_agent` is exposed and the user already permitted sub-agents, spawn A and B immediately (sequentially for desktop apps).
- Otherwise, if `spawn_agent` is exposed, ask once: "Impeccable critique is designed to run two independent sub-agents for an unanchored assessment. May I use sub-agents for this critique?" Stop until the user answers. If declined, run sequentially with `⚠️ DEGRADED: single-context (sub-agents declined by user)`.
- If `spawn_agent` is unavailable, run sequentially with `⚠️ DEGRADED: single-context (spawn_agent unavailable in this session)`. If spawning fails after permission, run sequentially with `⚠️ DEGRADED: single-context (sub-agent spawn failed: <exact error>)`.
- Prefer `fork_context: false` with self-contained prompts (cwd, target, live URL, references, product context, and output contract). When using `fork_context: true`, omit `agent_type`, `model`, and `reasoning_effort`.

**Read-only or delegated run:** Where the run cannot spawn agents, write to the repo, or ask the user (subagent, CI, or headless), keep the native path above if native; otherwise read [critique-rubric.md](critique-rubric.md), run Assessment A inline led by `⚠️ DEGRADED: single-context (delegated read-only run)`, run Assessment B via `detect --json` on source plus `detect --json <url> --viewport <WxH>` at target viewports (390x844 for phone) without live-server or overlay, skip snapshot persistence (noted in Run Notes), and close with `Questions skipped: delegated run`.

When browser automation is available, each assessment opens its own fresh tab rather than reusing an existing tab (except desktop apps).

### Assessment A: Design Review

Read relevant source files and visually inspect the live page when browser automation is available; think like a design director. When the app cannot run and committed visual-regression goldens or screenshot fixtures exist, inspect them and verify their target and freshness against current tokens, CSS, components, or assets.

Evaluate:
- **Design specificity:** Is the composition, interaction, and visual language grounded in this product, or could an unrelated product use it unchanged? Judge this before seeing detector output.
- **Holistic design:** Hierarchy, information architecture, emotional fit, discoverability, composition, typography, color, accessibility, states, copy, and edge cases.
- **Cognitive load:** Consult the Cognitive Load Assessment in [critique-rubric.md](critique-rubric.md) and report checklist failures and decision points with more than four visible options.
- **Emotional journey:** Peak-end rule, emotional valleys, and reassurance at high-stakes moments.
- **Nielsen heuristics:** Consult the Heuristics Scoring Guide in [critique-rubric.md](critique-rubric.md) and score all ten heuristics from 0 to 4, marking any heuristic the mode-applicability rule allows as `n/a` rather than forcing a score.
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

**Desktop apps** (Electron, NW.js, CEF, WebView2): launch with a local-only DevTools port (`--remote-debugging-port=9222`, or `WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS=--remote-debugging-port=9222` on WebView2, bound to 127.0.0.1 with test data), seed the state with the window visible on screen so pixel contrast reads run, scan with `.agents/skills/impeccable/scripts/impeccable detect --cdp 9222 --target '<URL or title fragment>' --json`, and capture screenshots via CDP (`Page.captureScreenshot`) without a live-server overlay. Run A then B in turns and restore the window state after each. Tauri on macOS (WKWebView) and Linux (WebKitGTK) expose no CDP: run Assessment A and the source scan only and note so in Run Notes.

Codex Browser note: Use the Browser skill and skip `file://`. Call `visibility.set(true)` only after mutable injection is confirmed and verify with `get()`. Read results with `tab.dev.logs({ filter: "impeccable" })` and fallback errors with `tab.dev.logs()` unfiltered. Playwright's `evaluate(...)` surface is read-only; do not rely on it for mutation.

Return CLI findings and counts, browser console findings, false positives, and skipped or failed browser steps with concrete reasons. Reuse usable CLI findings from Assessment B instead of rerunning `impeccable detect` in the parent.

Codex failure accounting: Final Run Notes must report target slug, ignore list, assessment independence, CLI detector, browser visibility, overlay injection, live-server cleanup, temp-file cleanup, and any fallback signal. Do not run repo status checks or unrelated verification after assembling the report.

### Generate Combined Critique Report

Synthesize both assessments into one cohesive design-director critique rather than concatenating them, calling out agreement, issues only the detector caught, and detector false positives. Present the full structured report in chat rather than a summary and link.

Codex final-answer note: `$impeccable critique` produces a full report artifact, so the chat response should exceed concise close-out length. Never title it "Critique Summary" unless asked for a summary.

#### Report header provenance

Declare the method on the first line:
- Dual-agent: `Method: dual-agent (A: <agent-id> · B: <agent-id>)`
- Degraded: `⚠️ DEGRADED: single-context (<reason>)`
- Native: `Method: design review only (detector not applicable, native platform)`

#### Design Health Score
> *Use Assessment A's scores and the rating bands under [Scoring the report](#scoring-the-report).*

| # | Heuristic | Score | Key Issue |
|---|-----------|-------|-----------|
| 1 | Visibility of System Status | ? | [specific finding and next point, or "n/a" if solid] |
| 2 | Match System / Real World | ? | |
| 3 | User Control and Freedom | ? | |
| 4 | Consistency and Standards | ? | |
| 5 | Error Prevention | ? | |
| 6 | Recognition Rather Than Recall | ? | |
| 7 | Flexibility and Efficiency | ? | |
| 8 | Aesthetic and Minimalist Design | ? | |
| 9 | Error Recovery | ? | |
| 10 | Help and Documentation | ? | |
| **Total** | | **??/[applicable max]** | **[Rating band]** |

The applicable maximum is 4 times the number of scored heuristics (never print `/40` over a partial set). Score honestly: a 4 means genuinely excellent, and most real interfaces land between 20 and 32 out of 40. On Persuade and Experience surfaces, heuristics 7, 10, or any genuinely inapplicable heuristic may be marked `n/a` with a one-line reason, renormalizing the total and rating band (for example **24/32**) and recording both `max_score` and `na_heuristics` in the snapshot.

#### Design Specificity Verdict

**Start here.** State whether the work feels authored for this product or category-interchangeable.
- **LLM assessment:** Unanchored evaluation of coherence, structural sameness, category-interchangeable choices, and missed product character.
- **Deterministic scan:** Summarize detector counts, file locations, newly caught issues, and false positives. On native platforms, write `not applicable (native platform)` instead.
- **Visual overlays:** If injection succeeded, note that overlays are visible in the **[Human]** tab and summarize console output; if injection failed, say no reliable overlay is available and give the fallback signal.

#### Overall Impression
A brief gut reaction covering what works, what fails, and the single biggest opportunity.

#### What's Working
Highlight 2 to 3 specific strengths and why they work.

#### Priority Issues
List the 3 to 5 highest-impact problems ordered by importance, tagged with **P0-P3 severity**:
- **[F? · P?] What:** Name the problem clearly.
- **Why it matters:** How it hurts users or product goals.
- **Fix:** Concrete fix.
- **Suggested command:** From $impeccable adapt, $impeccable animate, $impeccable audit, $impeccable bolder, $impeccable clarify, $impeccable colorize, $impeccable critique, $impeccable delight, $impeccable distill, $impeccable document, $impeccable harden, $impeccable layout, $impeccable onboard, $impeccable optimize, $impeccable overdrive, $impeccable polish, $impeccable quieter, $impeccable shape, $impeccable typeset.

#### Persona Red Flags
> *Use Assessment A's selected personas from [critique-rubric.md](critique-rubric.md) plus 1 to 2 project personas from PRODUCT.md `## Users` and `## Brand Commitments` when PRODUCT.md has a `## Users` section.*

Walk each persona through the primary action and name the exact elements and interactions that fail them rather than generic persona traits.

#### Minor Observations
Brief notes on smaller issues worth fixing.

#### Questions to Consider
Provocative questions that could unlock stronger solutions.

#### All Findings
Give the total count in chat (or the full table when no snapshot is saved). List every surviving finding one per row: `| ID | P | H | Where | What | Fix |`.

#### Run Notes
Final chat only (exclude from persisted snapshot body so stale persistence status is never archived). Compactly report each skipped or failed step with the observed reason and fallback used, plus final snapshot write and trend status.

Be direct, specific, and honest: name exact elements, state user impact, give concrete fixes (never "consider exploring"), prioritize ruthlessly, and never soften criticism.

### Deliver the Report

Deliver the complete report in chat before running any persistence steps, because composing straight into a file without delivering in chat fails the command. Continue after persistence with the trend line and closing questions.

### Since Last Run

Only when an earlier run left a snapshot: open the newest `.impeccable/critique/*.md` whose frontmatter `target_identity` matches this target, unless it says `closed: true`. Open it only after delivering the report, and **never** alter this report's scores or findings. Check each row of its `All Findings` table (or Priority Issues on older snapshots) against current code or what this run's assessments observed, marking each earlier ID `fixed`, `partly fixed`, `still open`, or `unchecked`.

### Persist the Snapshot

Save the report to `.impeccable/critique/` so `$impeccable polish` can inherit its priority issues. Skip if Setup's slug was null and state: `"Not saved: critique one page, component or file to keep its history."`

1. Write the full delivered report (including Since Last Run and full All Findings, stopping before Ask the User and excluding Run Notes) to a temp file.
2. Write the metadata JSON below to a second temp file with your file tool (with shell only, use a quoted heredoc; never put page text in a shell command), then run the write command:
   ```
   {"target":"<user phrasing>","title":"<page title, or empty>","url":"<http(s) URL you viewed, or empty>","pr":"<PR number checked out, or empty>","heuristics":[{"n":<1-10>,"score":<0-4>}],"total_score":<n>,"max_score":<n>,"na_heuristics":"<comma-separated numbers, or empty>","p0_count":<n>,"p1_count":<n>,"p2_count":<n>,"p3_count":<n>}
   .agents/skills/impeccable/scripts/impeccable critique-storage write '<resolved target>' <body-file> --meta <meta-file>
   ```
   Use the observed `<title>` or first h1 for `title`, omit N/A heuristics, set `max_score` to the applicable maximum, and count `p*_count` from All Findings. For local files the helper records an exact content fingerprint so polish detects edits. Leave the saved file open on disk (polish closes it). Echo any `Saved to Impeccable: <link>`, `Not saved to Impeccable: <reason>`, or the Pro history line (including detect's `savedTo`) word for word; `REPORTS OFF:` skips trend reading.
3. Delete both temp files regardless of outcome (report `temp-file cleanup failed: <reason>` if deletion fails, without blocking).
4. **Read the trend** for context:
   ```bash
   .agents/skills/impeccable/scripts/impeccable critique-storage trend '<resolved target>' 5
   ```
   Append one human-readable line before the questions (never dump helper JSON):
   > **Trend for `<slug>` (last 5 runs): 24 → 28 → 32 → 29 → 32 (out of 40)**
   > Wrote `.impeccable/critique/<filename>`.
   When entries have different `max_score` values (missing counts as 40), print each denominator (`24/32 → 30/40`) and note the heuristic sets differed. On the first run, say `"First run for this target, no trend yet."` Persistence errors never block closing the run.

### Ask the User

In the same message after the delivered report and trend line, ask 2 to 4 concrete, finding-grounded questions with 2 to 3 options each. Ask with Codex's structured user-input/question tool when available, or directly in chat if it is not, and wait for the answer before continuing. Cover priority direction (top issue categories), design intent (if a tonal mismatch appeared), scope (top 3, critical only, or all issues), and optional off-limits constraints if many areas are affected. Never ask generic audience questions or end with only open-ended prompts.

Skipping is permitted only when the report has **fewer than 3 Priority Issues** or on a read-only or delegated run. Emit either the targeted questions or the literal line `Questions skipped: <reason>` naming the count or delegated run.

### Recommended Actions

After receiving answers, list prioritized commands from $impeccable adapt, $impeccable animate, $impeccable audit, $impeccable bolder, $impeccable clarify, $impeccable colorize, $impeccable critique, $impeccable delight, $impeccable distill, $impeccable document, $impeccable harden, $impeccable layout, $impeccable onboard, $impeccable optimize, $impeccable overdrive, $impeccable polish, $impeccable quieter, $impeccable shape, $impeccable typeset matching the user's priorities, scope, and off-limits constraints, mapping each Priority Issue with specific focus context, skipping zero-issue commands, and ending with `$impeccable polish` if any fixes were recommended. Close with:

> You can ask me to run these one at a time, all at once, or in any order you prefer.
>
> Re-run `$impeccable critique` after fixes to see your score improve.

---

## Reference Material

Assessment A scores against [critique-rubric.md](critique-rubric.md).

### Scoring the report

| Score Range (of 40) | Percentage | Rating | What It Means |
|---|---|---|---|
| 36–40 | 90%+ | Excellent | Minor polish only; ship it |
| 28–35 | 70%+ | Good | Address weak areas, solid foundation |
| 20–27 | 50%+ | Acceptable | Significant improvements needed before users are happy |
| 12–19 | 30%+ | Poor | Major UX overhaul required; core experience broken |
| 0–11 | <30% | Critical | Redesign needed; unusable in current state |

When heuristics were scored `n/a`, read the band from the percentage (for example 24/32 is 75%, which is Good).

#### Issue Severity (P0–P3)

- **P0 (Blocking):** Prevents task completion entirely; fix immediately.
- **P1 (Major):** Causes significant difficulty or confusion; fix before release.
- **P2 (Minor):** Annoyance with a workaround; fix in the next pass.
- **P3 (Polish):** Nice to fix with no real user impact; fix if time permits.

Rule of thumb: if a user would contact support about it, it is at least P1.
