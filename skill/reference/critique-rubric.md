# Critique rubric

Assessment A's rubric in [critique.md](critique.md): cognitive load, the heuristic scores, and personas. Score bands and P0 to P3 severity stay in `critique.md`.

### Cognitive Load Assessment

Distinguish **intrinsic load** (task complexity: structure via steps, defaults, scaffolding, progressive disclosure), **extraneous load** (bad design: confusing navigation, unclear labels, visual clutter, inconsistent patterns, extra steps; eliminate ruthlessly), and **germane load** (learning effort: support via consistent patterns, clear feedback, action-based onboarding).

#### Cognitive Load Checklist

Evaluate the interface against these 8 items:

- [ ] **Single focus**: Primary task completes without competing distractions.
- [ ] **Chunking**: Information is grouped into ≤4 items per group.
- [ ] **Grouping**: Related items share visual grouping (proximity, borders, surface).
- [ ] **Visual hierarchy**: Most important screen element is immediately clear.
- [ ] **One thing at a time**: User focuses on a single decision before the next.
- [ ] **Minimal choices**: ≤4 visible options at any decision point.
- [ ] **Working memory**: No recall of earlier screens required to act now.
- [ ] **Progressive disclosure**: Complexity appears only when needed.

**Scoring**: 0–1 failures = low (good); 2–3 = moderate (address soon); 4+ = high (critical).

#### Working Memory & Common Violations

Hold every decision point to **≤4 simultaneous items** (5–7 pushes limits; 8+ overloads):
- **Actions**: 1 primary, 1–2 secondary, overflow in a menu.
- **Navigation**: ≤5 top-level items; group the rest.
- **Long-form articles**: One reading path; gather related links at the end instead of mid-flow.
- **Docs sidebars**: ≤4 visible sibling choices per level before grouping.
- **Portfolio/gallery indexes**: One decision per screen (which item to open), not simultaneous filter, sort, and tag controls.

Watch for these 8 violations: **Wall of Options** (10+ flat choices → group, highlight recommended, disclose progressively), **Memory Bridge** (relying on prior-step info → keep context visible), **Hidden Navigation** (no location cue → breadcrumbs, active states, progress), **Jargon Barrier** (unexplained technical terms → plain language or inline definitions), **Visual Noise Floor** (equal visual weight → 1 primary, 2–3 secondary, mute the rest), **Inconsistent Pattern** (same action behaves differently → standardize), **Multi-Task Demand** (simultaneous reading/deciding/navigating → sequence steps), and **Context Switch** (jumping tabs/modals for one decision → co-locate needed context).

### Heuristics Scoring Guide

Score each of Nielsen's 10 Usability Heuristics from **0 to 4** (honest bar: **4** means genuinely excellent, not "good enough").

**Shared 0–4 scale** (applied to each heuristic's criteria below):
- **0**: Severe failure; core expectation completely absent or broken.
- **1**: Major gaps; isolated attempts, primary paths still fail.
- **2**: Partial; main flows work, notable gaps or inconsistencies remain.
- **3**: Good; mostly solid with minor, non-blocking gaps.
- **4**: Excellent; consistent, intentional execution throughout.

#### Nielsen's 10 Heuristics

1. **Visibility of System Status**: Timely feedback for every state (async loading indicators, save/submit/delete confirmations, multi-step progress, active nav/breadcrumbs, inline validation before submit). (0 = user guessing; 4 = every action confirms and progress stays clear.)
2. **Match Between System and Real World**: Plain user language and natural order (familiar terms without unexplained jargon, domain-appropriate phrasing, recognizable icons/metaphors, logical reading priority). (0 = alien tech jargon; 4 = fluent in the user's language.)
3. **User Control and Freedom**: Clear emergency exits without extended dialogue (undo/redo, modal/form cancel, direct return to safety, easy clearing of filters/search/selections, escape from multi-step flows). (0 = trapped without refresh; 4 = undo, cancel, back, and escape everywhere.)
4. **Consistency and Standards**: Same words and patterns mean the same thing (uniform labels, predictable outcomes, platform conventions, cohesive tokens/components, consistent gesture/interaction behavior). (0 = stitched-together contradictions; 4 = cohesive, predictable system.)
5. **Error Prevention**: Prevent problems before error messages are needed (destructive-action confirmation, constrained inputs like pickers/selects, smart defaults, unambiguous labels, autosave/draft recovery). (0 = no guardrails; 4 = smart constraints prevent common mistakes.)
6. **Recognition Rather Than Recall**: Minimize memory load (visible primary options instead of buried menus, contextual hints/tooltips, recent items/history, autocomplete, text labels on icons). (0 = heavy memorization; 4 = discoverable without memorizing paths.)
7. **Flexibility and Efficiency of Use**: Accelerators that speed up experts without cluttering basics (keyboard shortcuts, customization, recents/favorites, bulk/batch actions, fast repeat paths). (0 = single rigid path; 4 = clean accelerators and batch flows.)
8. **Aesthetic and Minimalist Design**: Every element earns its pixel (only decision-relevant info per step, clear hierarchy, purposeful emphasis, zero decorative clutter). (0 = everything competes equally; 4 = focused, zero visual noise.)
9. **Help Users Recognize, Diagnose, and Recover from Errors**: Plain, constructive error handling (human language without raw codes, exact problem like "Email is missing @" instead of "Invalid input", actionable fix, inline placement near source, non-destructive so forms never wipe). (0 = cryptic/missing errors; 4 = pinpoints cause, suggests fix, preserves input.)
10. **Help and Documentation**: Concise, task-focused, easy to reach in context (searchable help, contextual tooltips/inline hints, organized by user task rather than internal features, accessible without losing place). (0 = no help anywhere; 4 = timely contextual guidance right at the point of need.)

### Persona-Based Design Testing

Select **2–3 personas** most relevant to the interface, walk each through the primary user action, and report specific red flags rather than generic concerns.

1. **Impatient Power User ("Alex")**: Expert who skips onboarding, expects shortcuts, batch actions, and sub-60s task completion; leaves when slowed or patronized.
   - *Red flags*: Forced/unskippable tutorials, missing keyboard navigation or Esc modal dismiss, unskippable slow animations, one-at-a-time workflows where batching fits, redundant confirmations on low-risk actions.
2. **Confused First-Timer ("Jordan")**: First visit; reads labels literally, hesitates on unfamiliar UI, needs the first action obvious within 5 seconds and clear undo/back.
   - *Red flags*: Unlabeled icon-only navigation, unexplained jargon/abbreviations, missing help or contextual guidance, ambiguous next step after acting, no confirmation of success.
3. **Accessibility-Dependent User ("Sam")**: Screen reader (VoiceOver/NVDA), keyboard-only navigation, low vision (up to 200% zoom), motor or cognitive needs; relies on linear Tab order, landmarks/headings, ARIA state announcements, and ≥4.5:1 contrast.
   - *Red flags*: Click/hover-only interactions with no keyboard path, missing/invisible focus indicators, color-only status cues, unlabeled inputs/buttons, unextendable timers, custom widgets breaking screen-reader flow.
4. **Deliberate Stress Tester ("Riley")**: Pushes edges (0 items, 1000 items, long strings, emoji, RTL, Excel paste), refreshes mid-flow, uses Back/multi-tab, and checks whether promises match behavior.
   - *Red flags*: Features that silently fail or return wrong results, errors exposing internals or stranding the UI, dead-end empty states ("No results" with no action), lost user data on refresh/back, inconsistent behavior across parallel controls.
5. **Distracted Mobile User ("Casey")**: One-handed phone use on the go, interrupted frequently, possibly on slow 3G; prefers thumb-zone taps (≥44×44pt), selections over typing, and resilient state.
   - *Red flags*: Primary actions stranded at top of screen, lost progress on tab switch or interruption, heavy typing where pickers/defaults work, unoptimized/eager assets slowing load, tiny or cramped tap targets.

#### Selecting Personas

| Interface Type | Primary Personas | Focus |
|---|---|---|
| Landing page / marketing | Jordan, Riley, Casey | First impressions, trust, mobile |
| Dashboard / admin | Alex, Sam | Power users, accessibility |
| E-commerce / checkout | Casey, Riley, Jordan | Mobile, edge cases, clarity |
| Onboarding flow | Jordan, Casey | Confusion, interruption |
| Data-heavy / analytics | Alex, Sam | Efficiency, keyboard nav |
| Form-heavy / wizard | Jordan, Sam, Casey | Clarity, accessibility, mobile |

#### Project-Specific Personas

When `PRODUCT.md` has a `## Users` section (from `impeccable init`), derive **1–2 additional personas** from `## Users` and `## Brand Commitments` covering real archetypes the 5 predefined personas miss:

```text
##### [Role]: "[Name]"

**Profile**: [2-3 key characteristics derived from PRODUCT.md]

**Behaviors**: [3-4 specific behaviors based on the described audience]

**Red Flags**: [3-4 things that would alienate this specific user type]
```

Never invent audience details; fall back to the 5 predefined personas when `PRODUCT.md` lacks real user context.
