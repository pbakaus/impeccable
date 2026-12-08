Run systematic **technical** quality checks and generate a comprehensive report. Document issues without fixing them; other commands handle fixes.

This is a code-level audit, not a design critique. Check what is measurable and verifiable in the implementation.

**Web only.** Native platforms (`ios` / `android` / `adaptive`) route to [audit.native.md](audit.native.md) instead; switch to it now if the project is native.

## Diagnostic Scan

Check 5 dimensions and score each 0 to 4. When the app cannot run and committed visual-regression goldens or screenshot fixtures exist, inspect them and verify freshness against current tokens, CSS, components, and assets.

### 1. Accessibility (A11y)

Check:
- **Contrast**: text < 4.5:1 or large text < 3:1 (7:1 for AAA).
- **Motion sensitivity**: `prefers-reduced-motion` must provide an intentional alternative preserving state change and hierarchy; flag global `0.01ms` kills that destroy useful feedback, flashing above threshold, and motion blocking focus, reading, or task completion.
- **ARIA & semantics**: missing roles, labels, or states; improper heading hierarchy, missing landmarks, divs used as buttons, missing alt text.
- **Keyboard & forms**: missing focus indicators, illogical tab order, keyboard traps, unlabeled inputs, unclear errors, missing required indicators.

**Score 0-4**: 0=fails WCAG A, 1=major gaps (few labels, no keyboard nav), 2=partial, 3=WCAG AA mostly met (minor gaps), 4=WCAG AA fully met, approaching AAA.

### 2. Performance

Check: layout thrashing (interleaved layout reads/writes in loops), casual layout-property animation or unbounded blur/filter/shadow effects dropping frames, unoptimized or non-lazy assets, broad/resting `will-change` (targeted hint only, not baseline), unnecessary imports or unused dependencies, and wasted re-renders or missing memoization.

**Score 0-4**: 0=severe (layout thrash, unoptimized), 1=major problems, 2=partial, 3=mostly optimized (minor gaps), 4=fast, lean, well-optimized.

### 3. Theming

Check: hard-coded colors bypassing design tokens, missing or low-contrast dark mode variants, inconsistent token usage, and values that fail to update on theme switch.

**Score 0-4**: 0=hard-coded everything, 1=minimal tokens, 2=inconsistent token use, 3=mostly tokenized (minor hard-coded values), 4=full token system and solid dark mode.

### 4. Responsive Design

Check:
- **Layout & scaling**: fixed widths breaking mobile, horizontal overflow on narrow viewports, layouts breaking at increased text sizes, missing breakpoints.
- **Touch targets**: interactive elements < 44x44px. WCAG AA (SC 2.5.8) requires >= 24x24 CSS px unless an exception applies (spacing, equivalent control, inline text, user-agent styling, essential size); spacing passes when a 24 CSS px circle centered on the target overlaps no other target or undersized target's circle.
- **Broken touch interaction**: custom sliders, drag surfaces, and scrollable control strips whose primary gesture fails under touch, swallows page scroll or loses the drag to it, or stays stuck after an interrupted gesture (tells: mouse-only handlers, missing `touch-action` on pointer drag surfaces, drag state never cleared on cancel, lost capture, or blur). Exercise the gesture when a browser tool can synthesize touch (a rendered viewport proves layout, not the gesture), then state what produced the evidence (emulated viewport, synthesized touch, which engine, physical device) and what stayed untested.

On RTL-declared pages (`dir="rtl"` on `<html>` or `<body>`), treat these as signals to verify in the rendered result and flag only actual visual defects:
- **Physical directional properties**: `margin/padding/border-left/right`, `text-align: left/right`, `float: left/right` where logical equivalents (`-inline-start/end`, `start/end`) fit. A `[dir="rtl"]` override must also clear the conflicting base property (e.g., `margin-left: 0`).
- **Physical positioning**: `left`/`right` instead of `inset-inline-start/end`. Exception: `left:50%; transform:translateX(-50%)` is direction-agnostic; replacing `left` with `inset-inline-start` breaks centering because `translateX` does not mirror.
- **Directional icons/assets**: arrows, chevrons, and nav icons pointing the wrong way (an RTL-only page may ship pre-flipped assets; verify visually instead of assuming missing `scaleX(-1)` is a bug).

`lang` alone never sets direction, but note an RTL-script `lang` (`ar`, `fa`, `ur`, `ps`, `ckb`, `he`, `yi`, `ug`, `sd`, `dv`) missing an explicit `dir`.

**Score 0-4**: 0=desktop-only, 1=major mobile failures, 2=partial, 3=responsive with minor touch/overflow gaps, 4=fluid across viewports with working touch gestures. Reduce by 1 on RTL-declared pages with pervasive rendered RTL failures.

### 5. Implementation Integrity (CRITICAL)

Run the bundled detector and verify each finding in context. Look for repeated shortcuts, design-system drift, decorative/misleading content, and interchangeable generic structure. Separate deterministic findings from visual judgment and call out false positives.

**Desktop apps** (Electron, NW.js, CEF, WebView2): launch with a loopback DevTools port (`--remote-debugging-port=9222`, or `WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS=--remote-debugging-port=9222` on WebView2; bind 127.0.0.1 only), seed the target state, keep the window visible on screen (hidden windows skip pixel contrast reads), then run:

```bash
{{scripts_path}}/impeccable detect --cdp 9222 --target "<part of URL or title>" --json
```

Capture screenshots via CDP and leave the window as found. Tauri on macOS (WKWebView) and Linux (WebKitGTK) expose no CDP: scan source and note that the rendered check did not run.

**Score 0-4**: 0=systemic drift, 1=major repeated failures, 2=several verified issues, 3=minor isolated issues, 4=coherent and intentional.

## Generate Report

### Audit Health Score

| # | Dimension | Score | Key Finding |
|---|-----------|-------|-------------|
| 1 | Accessibility | ? | [most critical a11y issue or "--"] |
| 2 | Performance | ? | |
| 3 | Theming | ? | |
| 4 | Responsive Design | ? | |
| 5 | Implementation Integrity | ? | |
| **Total** | | **??/20** | **[Rating band]** |

**Rating bands**: 18-20 Excellent (minor polish), 14-17 Good (address weak dimensions), 10-13 Acceptable (significant work needed), 6-9 Poor (major overhaul), 0-5 Critical (fundamental issues).

### Implementation Integrity Verdict
**Start here.** Pass/fail: does the implementation express a coherent product-specific system? Cite verified evidence and detector findings.

### Executive Summary
Include: Audit Health Score (`??/20`, rating band), total issue counts by severity (`P0`/`P1`/`P2`/`P3`), top 3-5 critical issues, and recommended next steps.

### Detailed Findings by Severity

Tag every finding **P0-P3** (**P0 Blocking**: prevents task completion; **P1 Major**: significant difficulty or WCAG AA violation; **P2 Minor**: annoyance with workaround; **P3 Polish**: low impact, keep few so they do not bury critical issues). For each finding report: **[P?] Issue name**, **Location** (component, file, line), **Category** (Accessibility / Performance / Theming / Responsive / Implementation Integrity), **Impact**, **WCAG/Standard** (if applicable), **Recommendation** (specific and actionable), and **Suggested command** (from: {{available_commands}}).

### Patterns & Systemic Issues
Group recurring problems indicating systemic gaps (e.g., hard-coded colors across 15+ components, undersized touch targets throughout mobile).

### Positive Findings
Note concrete practices working well to preserve.

## Recommended Actions

Order recommended commands from `{{available_commands}}` by priority (P0, then P1, then P2), ending with `{{command_prefix}}impeccable polish` if any fixes were recommended:

1. **[P?] `{{command_prefix}}command-name`**: Specific scope from audit findings

Close with:
> You can ask me to run these one at a time, all at once, or in any order you prefer.
>
> Re-run `{{command_prefix}}impeccable audit` after fixes to see your score improve.

Avoid reporting issues without impact, generic advice, skipped positive findings, unprioritized severity inflation, or unverified false positives.

## Save the Report

After delivering the report in chat, write a copy (score table through Recommended Actions) to a temp file and write the scores JSON to a second temp file using your file-writing tool. Never put page text such as the title inside a shell command; with only a shell, use a quoted heredoc (`<<'IMPECCABLE_META'`). Run the write command and delete both temp files:

```json
{"target":"<user phrasing, or .>","title":"<page title, or empty>","total_score":<n>,"max_score":20,"p0_count":<n>,"p1_count":<n>,"p2_count":<n>,"p3_count":<n>}
```

```bash
{{scripts_path}}/impeccable audit-storage write "<resolved target, or . for the whole project>" <temp-file> --meta <meta-file>
```

Use the observed `<title>` or first h1 for `title` (or empty if unknown). Mention the written path in one line, and relay any `Saved to Impeccable: <url>` or `Not saved to Impeccable: <reason>` line verbatim (`REPORTS OFF:` means opted out; say nothing). Saving never replaces delivering the report in chat first.
