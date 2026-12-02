### Purpose

Resolve one stable target, run two independent assessments (A: design review, B: detector/browser), synthesize a critique in chat, persist a snapshot, and ask what to improve next. Chat is the deliverable; the snapshot is an archive.

### Hard Invariants

- Web requires both Assessment A and Assessment B as two isolated sub-agents whenever a sub-agent/Task tool is exposed (inline is degraded, allowed only when no sub-agent tool exists or the user declined). Native platforms run A alone (see Assessment Orchestration).
- Any degradation MUST lead the report with `⚠️ DEGRADED: single-context (<reason>)`; silent degradation fails the run.
- Assessment A finishes before detector findings enter synthesis. Skipping the detector fails web runs unless `impeccable detect` is missing/crashes after a real attempt.
- Viewable targets need browser inspection when available. Any temp local server runs in the background and stops before final reporting unless the user asks to keep it. Never claim an overlay exists unless script injection succeeded and the detector ran in-page.
- Emit the full report FIRST, then the closing question LAST (nothing after a structured question; prose after it is withheld). Ending with neither targeted questions nor `Questions skipped: <reason>` is an incomplete run.

### Setup

1. **Resolve the target** to a concrete file path or URL (prefer source path over dev-server URL: ports drift, paths do not).
2. **Confirm slug**: `{{scripts_path}}/impeccable critique-storage slug "<resolved-path-or-url>"`. Later commands accept the resolved target directly; never hand-write slugs. On non-zero exit, skip persistence/trend and continue.
3. **Read `.impeccable/critique/ignore.md`** if present and silently drop matching findings (only prior-run input allowed).

### Assessment Orchestration

**Native platforms** (`ios` / `android` / `adaptive`): Assessment B does not apply (`impeccable detect` and browser overlay are web-only). Run Assessment A alone inline and skip both sub-agent gates below, the Codex permission question included; this is the complete native method (no degraded banner). Never run `impeccable detect` on native source.

On web, delegate A and B to separate isolated sub-agents that never see each other's output; hold findings until synthesis:
- Default gate: spawn A and B in parallel whenever a sub-agent/Task tool is exposed (mandatory; never run inline for speed). Exception: **Desktop apps** share one window, so seed it, run A to completion and restore state, then spawn B (still dual-agent, not degraded).
- "Unavailable" means no sub-agent tool is exposed (or user declined where asked). Only then fall back sequentially: read [critique-rubric.md](critique-rubric.md), finish A, run B, synthesize, and emit the degraded banner. Declare the method in the report header.

<codex>
Codex gate (overrides default; Codex asks before spawning):
- Asking is normal, not degraded. If `spawn_agent` is exposed and user already allowed sub-agents/delegation/parallel work, spawn A and B (sequentially for desktop apps).
- Otherwise ask once: "Impeccable critique is designed to run two independent sub-agents for an unanchored assessment. May I use sub-agents for this critique?" and wait. If allowed, spawn A and B; if declined, run sequentially with `⚠️ DEGRADED: single-context (sub-agents declined by user)`.
- If `spawn_agent` is unavailable, don't ask; run sequentially with `⚠️ DEGRADED: single-context (spawn_agent unavailable in this session)`. If spawn fails, use `⚠️ DEGRADED: single-context (sub-agent spawn failed: <exact error>)`.
- Prefer `fork_context: false` with self-contained prompts (cwd, target, live URL, references, product context, output contract). With `fork_context: true`, omit `agent_type`, `model`, `reasoning_effort`.
</codex>

**Read-only or delegated run** (cannot spawn, write, or ask; native keeps its path above): read [critique-rubric.md](critique-rubric.md), run A inline with `⚠️ DEGRADED: single-context (delegated read-only run)`; run B via `detect --json` on sources plus `detect --json <url> --viewport <WxH>` per viewport (390x844 phone), no live-server/overlay; skip Persist (note in Run Notes); close with `Questions skipped: delegated run`.

With browser automation, each assessment opens its own fresh tab (except single-window desktop apps).

### Assessment A: Design Review

Read source files and visually inspect the live page when browser automation is available. Pass [critique-rubric.md](critique-rubric.md)'s path to a sub-agent (parent does not load it); read it inline when A runs here.

Evaluate:
- **Design specificity** (before detector output): grounded in this product or category-interchangeable?
- **Holistic design**: hierarchy, IA, emotional fit, discoverability, composition, typography, color, accessibility, states, copy, edge cases.
- **Cognitive load** ([critique-rubric.md](critique-rubric.md)): checklist failures and decision points with >4 visible options.
- **Emotional journey**: peak-end rule, valleys, reassurance at high-stakes moments.
- **Nielsen heuristics** ([critique-rubric.md](critique-rubric.md)): score all 10 (0-4), using `n/a` where mode applicability permits.
- **Persona red flags** ([critique-rubric.md](critique-rubric.md) selection table + 1-2 project personas from PRODUCT.md's `## Users` if present): walk each through the primary action.

Report every defect as its own finding (`F1`, `F2`, ...) with P0-P3 severity, heuristic, location, what is wrong, and the fix (never cap or bundle). For each heuristic below 4, name the findings earning its next point (`F3, F7 -> 3`, P0/P1 first). Return: specificity verdict, heuristic scores + next points, cognitive load, emotional journey, 2-3 strengths, all findings, persona red flags, and provocative questions.

### Assessment B: Detector + Browser Evidence

Mandatory on web, isolated from A until both finish.

CLI scan: `{{scripts_path}}/impeccable detect --json [target]`
- Pass markup files/dirs, not CSS-only files. Skip CLI scan for URLs (use browser visualization). For 500+ scannable files, narrow scope or ask.
- Exit 0 = no findings; 2 = findings. Report empty results with what was scanned (files, URLs, viewports), never as "clean". If detector fails/missing, report unavailable and continue with browser/manual review.

Browser visualization (required for viewable targets when browser automation exists; use localhost URL, avoid `file://` unless supported):
1. Open fresh tab and navigate; prefer native browser/canvas screenshots over custom Playwright/Puppeteer scripts.
2. Preflight mutable injection by setting `document.title` and appending `<script>` (read-only evaluate doesn't count). If unavailable, skip live server/overlay and report fallback signal.
3. If mutable: start `{{scripts_path}}/impeccable live-server --background`, present browser if supported, label `[Human]`, scroll top, inject `http://localhost:PORT/detect.js`, wait 2-3s, read `impeccable` console logs, then stop with `{{scripts_path}}/impeccable live-server stop --keep-inject` (bare `stop` strips HTML scripts, which a read-only critique must not edit).
4. No `[impeccable]` line, or only `detector core unavailable`, after the wait means the detector did not run; read the console unfiltered for the reason. For a **CSP violation** (`detect.js` or WebAssembly), report `overlay blocked by CSP` as the fallback signal, suggest serving the app without that header, and skip remaining pages (leave app headers as sent: stripping CSP reviews a page the user never ships). For any other error, report it as the fallback signal.
5. Multi-view: inject on 3-5 representative pages.

**Desktop apps** (Electron, NW.js, CEF, WebView2): launch with `--remote-debugging-port=9222` (WebView2: `WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS=--remote-debugging-port=9222`) on 127.0.0.1 using test profile/data; seed visible (non-minimized) window state; run `{{scripts_path}}/impeccable detect --cdp 9222 --target <URL/title substring> --json`; capture via CDP `Page.captureScreenshot`; skip live-server overlay. Assessments run sequentially in the single window and restore route/scroll/theme/panel after. Tauri (WKWebView/WebKitGTK) lacks CDP: run A + source scan only and note in Run Notes.

<codex>
Codex Browser: use Browser skill, no `file://`, call `visibility.set(true)` only after mutable injection is confirmed (verify with `get()`), read logs via `tab.dev.logs({ filter: "impeccable" })`, and `tab.dev.logs()` unfiltered for step 4's reason (Playwright `evaluate` is read-only).
</codex>

Return CLI findings JSON/counts, browser console findings, false positives, and skipped/failed steps with concrete reasons. Parent reuses usable B output without rerunning `detect`.

<codex>
Codex failure accounting: Run Notes cover target slug, ignore list, independence, CLI detector, browser visibility, overlay injection, live-server cleanup, temp cleanup, and fallback signal. No late repo status checks or API spelunking after report assembly.
</codex>

### Generate Combined Critique Report

Weave A and B into one report (agreements, detector-only catches, false positives). Present the full report in chat (primary deliverable). Be direct, specific ("the submit button"), explain user impact, give concrete fixes (no "consider exploring"), prioritize ruthlessly, and never soften criticism.

<codex>
Codex final-answer note: emit the full report in chat (do not shorten to a summary or title it "Critique Summary" unless asked).
</codex>

#### Report header provenance

First line MUST declare the method:
- Dual-agent: `Method: dual-agent (A: <agent-id> · B: <agent-id>)`
- Degraded: `⚠️ DEGRADED: single-context (<reason>)`
- Native: `Method: design review only (detector not applicable, native platform)`

#### Design Health Score

Use Assessment A's scores (bands under [Scoring the report](#scoring-the-report)):

| # | Heuristic | Score | Key Issue |
|---|-----------|-------|-----------|
| 1 | Visibility of System Status | ? | [finding + next point, or "n/a"] |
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

Applicable max = `4 × scored heuristics` (`/40` for all 10, `/32` if 2 are `n/a`; never print `/40` over a partial set). Most real UIs score 20-32/40; 4 is genuinely excellent. **Mode applicability**: H7 and H10 (plus any genuinely inapplicable heuristic) may be `n/a` on Persuade/Experience surfaces with a one-line reason; renormalize total and record `max_score` + `na_heuristics` in snapshot.

#### Design Specificity Verdict

- **LLM assessment**: unanchored coherence, structural sameness, category-interchangeable choices, missed product character.
- **Deterministic scan**: counts, locations, extra catches, false positives (on native: write `not applicable (native platform)` instead).
- **Visual overlays** (if injected): note overlays live in `[Human]` tab + console summary; if failed, state no overlay and report fallback signal.

#### Overall Impression
Gut reaction: what works, what doesn't, single biggest opportunity.

#### What's Working
2-3 specific strengths and why they work.

#### Priority Issues
Top 3-5 issues ordered by impact, tagged `[F? · P?]` ([Issue Severity](#issue-severity-p0p3)):
- **[F? · P?] What** / **Why it matters** / **Fix** (concrete) / **Suggested command** (from {{available_commands}}).

#### Persona Red Flags
From Assessment A (2-3 rubric personas + 1-2 project personas when PRODUCT.md has a `## Users` section, plus `## Brand Commitments`). Name exact elements and interactions that break per persona, not generic descriptions.

#### Minor Observations
Brief notes on smaller issues.

#### Questions to Consider
2-3 provocative questions tied to the surface.

#### All Findings
In chat: count in one line (or full table if no snapshot is saved). Every surviving finding: `| ID | P | H | Where | What | Fix |`.

<codex>
#### Run Notes (final-chat only; exclude from persisted snapshot)
Compact status for target slug, ignore list, independence, CLI detector, browser visibility, overlay, live-server cleanup, temp cleanup, snapshot write, and trend read (with concrete reasons/fallbacks for skipped/failed steps).
</codex>

### Deliver the Report

Output the full report in chat FIRST, before persistence. Never compose it only into the persistence temp file. After persistence, append the trend line and close.

### Since Last Run

Select the newest `.impeccable/critique/*.md` matching `target_identity`; skip this comparison if none exists or it says `closed: true`. Open it ONLY after delivering the report (never alters scores/findings). Check each earlier `All Findings` row (or Priority Issues for legacy snapshots) against current code or rendered state; list each ID as `fixed`, `partly fixed`, `still open`, or `unchecked`.

### Persist the Snapshot

Persist so `{{command_prefix}}impeccable polish` can inherit Priority Issues. Skip if Setup slug failed, noting: "Not saved: critique one page, component or file to keep its history."

1. **Write body temp file**: full delivered report + Since Last Run + full All Findings table (exclude Ask the User, Recommended Actions, and Codex Run Notes).
2. **Write metadata JSON to a second temp file** via file tool (shell: quoted heredoc; never inline page text in shell args) and run write:
   ```
   {"target":"<user phrasing>","title":"<page title or h1, or empty>","url":"<http(s) URL, or empty>","pr":"<PR #, or empty>","heuristics":[{"n":<1-10>,"score":<0-4>}],"total_score":<n>,"max_score":<n>,"na_heuristics":"<comma-separated or empty>","p0_count":<n>,"p1_count":<n>,"p2_count":<n>,"p3_count":<n>}
   {{scripts_path}}/impeccable critique-storage write "<resolved target>" <body-file> --meta <meta-file>
   ```
   Omit N/A heuristics; `p*_count` counts All Findings rows. For local files, the helper records an exact content fingerprint so polish detects edits. Relay any `Saved to Impeccable: <url>` / `Not saved to Impeccable: <reason>` / `Keep this critique's history: impeccable login` line (including detect's `savedTo`) verbatim in the close. Leave the file on disk (polish closes it). `REPORTS OFF:` skips trend and continues.
3. **Delete both temp files** regardless of write outcome (mention failure briefly; never block).
4. **Read trend**: `{{scripts_path}}/impeccable critique-storage trend "<resolved target>" 5`.
5. **Append trend line** after report and before questions (hide raw JSON; failures never block):
   > **Trend for `<slug>` (last 5 runs): 24 → 28 → 32 → 29 → 32 (out of 40)**
   > Wrote `.impeccable/critique/<filename>`.
   If `max_score` varies across entries (missing = 40), print each denominator (`24/32 → 30/40`) and note non-like-for-like sets. First run: "First run for this target, no trend yet."
6. **Close the run** with Ask the User (or `Questions skipped: <reason>`).

### Ask the User

In the same message (report first, question last), ask 2-4 targeted questions referencing specific findings with 2-3 concrete options each. {{ask_instruction}} Cover as relevant: **priority direction** (top 2-3 issue categories), **design intent** (if tonal mismatch), **scope** (e.g. Top 3 / Critical only / All), and **off-limits constraints** (optional). Never ask generic questions or open-ended-only prompts.

**Skip rule & gate**: skipping is allowed ONLY when the report has **fewer than 3 Priority Issues** (counted, not judged by feel) or on a read-only/delegated run. The response MUST end with either the targeted questions or literal `Questions skipped: <reason>`.

### Recommended Actions

After the user answers, present an **Action Summary** mapping Priority Issues to commands from {{available_commands}} (ordered by user priority then impact; include specific finding context; skip zero-issue commands; honor scope and off-limits areas; end with `{{command_prefix}}impeccable polish` if any fixes were recommended). Close with:
> You can ask me to run these one at a time, all at once, or in any order you prefer. Re-run `{{command_prefix}}impeccable critique` after fixes to see your score improve.

## Reference Material

Assessment A loads [critique-rubric.md](critique-rubric.md).

### Scoring the report

#### Score Summary (40 max; for partial sets use %: 90%+ Excellent, 70%+ Good, 50%+ Acceptable, 30%+ Poor, <30% Critical)

| Score | Rating | Meaning |
|---|---|---|
| 36–40 | Excellent | Minor polish only; ship |
| 28–35 | Good | Solid foundation; fix weak areas |
| 20–27 | Acceptable | Significant improvements needed |
| 12–19 | Poor | Major UX overhaul required |
| 0–11 | Critical | Redesign needed; unusable |

#### Issue Severity (P0–P3)

| P | Name | Meaning / Action |
|---|---|---|
| **P0** | Blocking | Prevents task completion; fix immediately |
| **P1** | Major | Significant difficulty/confusion (would trigger support); fix before release |
| **P2** | Minor | Annoyance with workaround; fix next pass |
| **P3** | Polish | Nice-to-fix; if time permits |
