Run systematic **technical** quality checks on a native app (`ios` / `android` / `adaptive`) and generate a comprehensive report. Document issues without fixing them; other commands handle fixes.

This is a code-level audit from source (SwiftUI / UIKit / Compose / React Native / Flutter), not a design critique. Browser tooling and `impeccable detect` do not apply. Score against [ios.md](ios.md) / [android.md](android.md) (both for `adaptive`); read them first if Setup did not already. Keep the report skeleton aligned with [audit.md](audit.md).

## Diagnostic Scan

Check 5 dimensions and score each 0 to 4.

### 1. Accessibility (VoiceOver / TalkBack)

Check: missing accessibility labels/traits/roles/state announcements, illogical reading/focus order or focus lost on navigation, fixed point sizes defeating Dynamic Type (iOS) or px instead of sp (Android) or clipping/overlap at large text, touch targets under 44 pt (iOS) / 48 dp (Android) or cramped spacing, Reduce Motion ignored (parallax/slides lacking crossfade alternatives), and contrast failures in light or dark appearance.

**Score 0-4**: 0=screen reader unusable, 1=major gaps (unlabeled, no scaling), 2=partial, 3=good (minor gaps), 4=labeled, ordered, scales cleanly, honors Reduce Motion.

### 2. Performance

Check: heavy startup work before first frame, unvirtualized long lists (missing FlatList / LazyColumn / List recycling), main-thread jank in scroll/gesture paths dropping frames at 60/120 Hz, wasted re-renders (React Native) or recompositions (Compose) from missing memoization/keys, full-size images decoded for thumbnails without caching, and bloated JS bundles/binaries or unused dependencies.

**Score 0-4**: 0=janky everywhere, 1=major problems, 2=partial, 3=good (minor improvements possible), 4=fast launch, smooth scroll, lean.

### 3. Appearance & Theming

Check: raw hex colors instead of semantic system colors (iOS) / Material color roles (Android) / design tokens, missing dark variants or quick inverts with poor contrast, missing static fallback or ignored Dynamic Color (Android 12+), and hand-rolled materials where system materials or tonal elevation fit.

**Score 0-4**: 0=hard-coded everything, 1=minimal tokens, 2=inconsistent use, 3=mostly semantic (minor hard-coded values), 4=semantic throughout, both appearances first-class.

### 4. Platform Conformance (CRITICAL)

Score against the loaded platform reference(s) and their slop tests. Check: disabled edge-swipe back (iOS) or hijacked predictive Back (Android), content colliding with notch/Dynamic Island/home indicator/status bar/keyboard, custom global nav or overloaded tab bars or cross-platform pattern leaks, HTML-style controls or hover-dependent affordances, mixed icon sets instead of SF Symbols / Material Symbols, and repeated system drift conflicting with the product or platform.

**Score 0-4**: 0=web port (nothing native), 1=heavy violations (3-4 kinds), 2=some (1-2 noticeable), 3=mostly conformant (subtle issues), 4=fully native.

### 5. Adaptivity

Check: scaled-up phone layouts on tablet/iPad ignoring size classes / window size classes, landscape clipping or unjustified orientation locks, inputs hidden behind keyboard/IME without inset adjustment, broken iPad Split View / Android multi-window layouts, and hinge-unaware foldable postures (Android).

**Score 0-4**: 0=one screen size only, 1=major landscape/tablet breakage, 2=partial, 3=good (minor edge cases), 4=adapts cleanly across sizes, orientations, and windowing.

## Generate Report

### Audit Health Score

| # | Dimension | Score | Key Finding |
|---|-----------|-------|-------------|
| 1 | Accessibility | ? | [most critical issue or "--"] |
| 2 | Performance | ? | |
| 3 | Appearance & Theming | ? | |
| 4 | Platform Conformance | ? | |
| 5 | Adaptivity | ? | |
| **Total** | | **??/20** | **[Rating band]** |

**Rating bands**: 18-20 Excellent (minor polish), 14-17 Good (address weak dimensions), 10-13 Acceptable (significant work needed), 6-9 Poor (major overhaul), 0-5 Critical (fundamental issues).

### Platform Conformance Verdict
**Start here.** Pass/fail: does this read as a native app or a ported website? Cite specific violations honestly.

### Executive Summary
Include: Audit Health Score (`??/20`, rating band), issue counts by severity (`P0`/`P1`/`P2`/`P3`), top 3-5 critical issues, and recommended next steps.

### Detailed Findings by Severity

Tag every finding **P0-P3** (**P0 Blocking**: prevents task completion; **P1 Major**: significant difficulty or platform-guideline violation; **P2 Minor**: annoyance with workaround; **P3 Polish**: low impact, keep few). For each finding report: **[P?] Issue name**, **Location** (screen, file, line), **Category** (Accessibility / Performance / Theming / Conformance / Adaptivity), **Impact**, **Guideline** (HIG / Material rule, if applicable), **Recommendation**, and **Suggested command** (from: {{available_commands}}).

### Patterns & Systemic Issues
Group systemic gaps recurring across screens (e.g., hard-coded colors across 15+ screens, touch targets under 44 pt).

### Positive Findings
Note concrete practices working well to preserve.

## Recommended Actions

Order recommended commands from `{{available_commands}}` by priority (P0, then P1, then P2), ending with `{{command_prefix}}impeccable polish` if any fixes were recommended:

1. **[P?] `{{command_prefix}}command-name`**: Specific scope from audit findings

Close with:
> You can ask me to run these one at a time, all at once, or in any order you prefer.
>
> Re-run `{{command_prefix}}impeccable audit` after fixes to see your score improve.

Avoid reporting issues without impact, generic recommendations, skipped positive findings, severity inflation, or unverified false positives.

## Save the Report

After delivering the report in chat, write a copy (score table through Recommended Actions) to a temp file and write the scores JSON to a second temp file using your file-writing tool (with only a shell, use a quoted heredoc `<<'IMPECCABLE_META'`). Run the write command and delete both temp files:

```json
{"target":"<user phrasing, or .>","total_score":<n>,"max_score":20,"p0_count":<n>,"p1_count":<n>,"p2_count":<n>,"p3_count":<n>}
```

```bash
{{scripts_path}}/impeccable audit-storage write "<resolved target, or . for the whole project>" <temp-file> --meta <meta-file>
```

Mention the printed path in one line (`REPORTS OFF:` means opted out; say nothing). Saving never replaces delivering the report in chat first.
