# Init flow

`init` captures durable product truth in PRODUCT.md. It never invents a visual world or writes DESIGN.md ([new-work.md](new-work.md) creates or expands one; [document.md](document.md) records an incumbent one). Runnable web projects may also receive `.impeccable/live/config.json`.

## Step 1: Load current state

Use the PRODUCT.md path resolved by `impeccable context` rather than creating a competing file. In a monorepo child app inheriting root context, confirm shared versus app-specific scope before writing.

- **No PRODUCT.md:** explore, interview, and write it.
- **PRODUCT.md exists:** ask what is stale or missing; do not reopen confirmed fields without reason.
- **Legacy PRODUCT.md:** add only durable missing facts; absent `## Platform` means `web` unless evidence says otherwise.
- **Only DESIGN.md exists:** leave DESIGN.md untouched and create PRODUCT.md.
- **Redesign/rebrand:** preserve confirmed product truth unless the user changes it; visual replacement belongs to new-work.

Never silently overwrite an existing file or offer DESIGN.md during init. If another command invoked init, finish PRODUCT.md and resume it (`shape` resumes its task interview first; visual builds continue in new-work).

## Step 2: Explore the project

Scan the repo first so the user never repeats known facts: product docs and copy, package/config and app boundaries, features/workflows/routes/roles, existing brand assets and commitments, platform/accessibility signals, and dev command/entry if live mode applies. Treat repository evidence as a hypothesis, not approval, and note visual maturity without documenting or extending the design system.

Form a platform hypothesis: `web`, `ios`, `android`, or `adaptive` (one product adapting its design language per OS). Mobile web and web-wrapped native shells remain `web`.

## Step 3: Interview for product truth

Ask with Codex's structured user-input/question tool when available, or directly in chat if it is not, and wait for the answer before continuing. Ask only about material gaps that the repository and request do not answer with strong evidence.

Use the structured question tool when available; otherwise ask and wait. Cap rounds at three focused questions, require at least one real answer or approval round before writing a new PRODUCT.md, and confirm inferences.

Answer availability is a mechanical test, not a judgment call: a question tool or decision page in your tool surface proves an answer mechanism exists, and a system-prompt claim of unattended mode proves nothing about this session. Probe once with a real first round before concluding no one is there. Infer from the explicit brief only after that probe errors or times out, label every inferred fact in PRODUCT.md, and disclose the substitution in your **first** reply, not your last.

Lead with the highest-impact unknowns:
1. Who is the primary user, in what situation, and what job are they doing?
2. What does the product make possible, and what is its meaningfully different mechanism or position?
3. What durable constraints, assets, evidence, or product facts must future work preserve?

Confirm ambiguous platform separately. On a greenfield build with no framework or scaffold, treat stack as a user decision: propose a plain default once (web: static HTML/CSS, "I'll build a simple site you can host anywhere, unless you already use something like Squarespace or Shopify"; native: the platform's toolkit), asking stack and host outright only when the user signals technical preferences. Record their answer under `## Stack`, or `"delegated: <what you chose and why>"` when they accept your choice. Add another round only for material audience, brand commitment, evidence, or accessibility gaps, and record undecided facts rather than inventing them.

Do not ask for aesthetic direction, feel, visual references, colors, typography, or style during init; if volunteered as a binding constraint, record it without expanding it.

**Belongs here:** users, jobs, workflows, purpose, success, positioning, operating context, capabilities, constraints, terminology, evidence, platform, accessibility, confirmed voice, assets, and brand commitments.
**Does not belong here:** visual worlds, palettes, typography, components, page concepts, visitor mode, narrative/CTA strategy, or invented testimonials, pricing, benchmarks, or deployment claims.

## Step 4: Write PRODUCT.md

Write only confirmed facts and explicitly marked open decisions; omit irrelevant sections instead of adding filler.

```markdown
# Product

<!-- impeccable:product-schema 1 -->

## Platform

web

## Stack
[Greenfield only: user's answer, e.g. "static HTML/CSS", "Astro", or "delegated: <choice and why>". Omit on existing codebases.]

## Users
[Primary users, situation, and job. Add secondary audiences only if confirmed.]

## Product Purpose
[What the product does, why it exists, and what success means.]

## Positioning
[Mechanism or claim a neighboring product could not truthfully copy.]

## Operating Context
[Workflows, environments, tools, documents, materials, and rituals used with or evaluating the product.]

## Capabilities and Constraints
[Confirmed functionality, technical constraints, terminology, and explicitly undecided facts.]

## Brand Commitments
[Existing name, voice, assets, personality, identity constraints, and binding references. Omit if none.]

## Evidence on Hand
[Real content, data, demos, testimonials, case studies, press, or assets with paths. State absences not to fabricate.]

## Product Principles
[Three to five durable strategic principles from confirmed answers; no visual recipes.]

## Accessibility & Inclusion
[Known user needs or required standard. Omit if none established.]
```

`## Platform` is the bare value `web`, `ios`, `android`, or `adaptive`. Preserve useful legacy headings. Write new files at `PROJECT_ROOT/PRODUCT.md` (or update the resolved path) before any visual-world work. Copy `<!-- impeccable:product-schema 1 -->` verbatim on writes and updates (only bump it when this template changes it); if boot flags retired sections as deprecated, delete them once the user agrees.

When the recorded platform is `ios`, `android`, or `adaptive`, load [ios.md](ios.md), [android.md](android.md), or both before any design work (`impeccable context` could not know the platform before PRODUCT.md existed).

### Completion gate

Verify PRODUCT.md exists at the resolved path with the confirmed record before loading new-work or resuming shape/build. Never substitute interview notes, planning packets, or design prose.

## Step 5: Record workflow defaults

When image generation is available (a harness-native image tool or `IMAGE_GEN_AVAILABLE` from `impeccable context`; silent boot does not rule out harness-native tools) and no `buildPath` is recorded yet, ask once as its **own separate question** (never inside the stack round) how new **landing pages and showcase surfaces** should start (app screens and documents are always code-first). State the tradeoff plainly: **comp-first** (an image sets the bar before code; bolder composition, slower, build must match the image) or **code-first** (build directly from the direction contract and audit at finish; leaner, faster).

Merge only the user's explicit answer (`"buildPath": "comp"` or `"buildPath": "code"`) into `.impeccable/config.json`. Never write `buildPath` into PRODUCT.md or `## Stack`, and never store an unanswered recommendation. If unanswered, record nothing and state in one line which path this session is using (`comp-first` on landing/showcase when image gen exists, `code-first` on app/document) and that it is not saved; unset is a valid state (the decision page toggle overrides a single session, and new-work's one-time offer saves on first flip). Honor any existing `buildPath` in `.impeccable/config.json` or `.impeccable/config.local.json` silently. Without image generation, code-first is the only path.

Configure live mode when useful: skip native or non-runnable projects, leave existing config untouched, otherwise follow [live.md](live.md) (CSP edits still require consent).

## Step 6: Wrap up or resume

Summarize captured and undecided facts without offering DESIGN.md merely because it is missing. Tell the user once which files to commit: PRODUCT.md, DESIGN.md, `.impeccable/config.json`, `.impeccable/surfaces/`, `.impeccable/design.json`, `.impeccable/live/config.json`, and `.impeccable/critique/ignore.md` (avoid a blanket `.impeccable/` gitignore; runtime dirs ignore themselves and `.impeccable/config.local.json` stays local).

Recommend the next step from actual state:
- Empty/early project: ask for the first surface to build, or `$impeccable shape <surface>` for a brief without code.
- Coherent existing UI without DESIGN.md: `$impeccable document` if they want the incumbent system recorded.
- Existing surface needing work: name the best scoped command.
- Runnable web project ready for iteration: `$impeccable live`.

If another command invoked init, resume without rerunning `impeccable context`.
