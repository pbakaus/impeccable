Generate `DESIGN.md` at the project root capturing the current visual design system so agents generating new screens stay on-brand.

DESIGN.md follows the [official DESIGN.md spec](https://raw.githubusercontent.com/google-labs-code/design.md/main/docs/spec.md): optional YAML frontmatter carrying normative machine-readable tokens, followed by up to eight canonical markdown sections in fixed order. Omit irrelevant sections; never rename headers (tooling parses exact headings).

## Frontmatter token schema

Machine-readable layer validated by Stitch's linter and rendered by the live panel. Include only tokens the project actually uses; skip empty keys or fabricated tokens.

```yaml
---
name: <project title>
description: <one-line tagline>
colors:
  primary: "#b8422e"
  neutral-bg: "#faf7f2"
typography:
  display:
    fontFamily: "Cormorant Garamond, Georgia, serif"
    fontSize: "4.5rem"
    fontWeight: 300
    lineHeight: 1
    letterSpacing: "0em"
rounded:
  sm: "4px"
  md: "8px"
spacing:
  sm: "8px"
  md: "16px"
components:
  button-primary:
    backgroundColor: "{colors.primary}"
    textColor: "{colors.neutral-bg}"
    rounded: "{rounded.sm}"
    padding: "16px 48px"
  button-primary-hover:
    backgroundColor: "{colors.primary-deep}"
---
```

Schema rules:
- **Only five top-level token groups**: `colors`, `typography`, `rounded`, `spacing`, `components` (never add `motion:`, `breakpoints:`, `shadows:` at top level; those live in sidecar `extensions`).
- **Token refs**: `{path.to.token}` (e.g. `{colors.primary}`); components may reference primitives, primitives may not reference each other.
- **Colors**: descriptive slug keys (`oxblood-deep`, not `blue-800`); preserve the project's canonical CSS color format (hex default, or incumbent `oklch()`/`rgb()`/`hsl()`/wide-gamut). Never redefine a token with a different value in prose; frontmatter is normative.
- **Typography**: one object per role (`display`, `headline`, `title`, `body`, `label`) with only real props (`fontFamily`, `fontSize`, `fontWeight`, `lineHeight`, `letterSpacing`, `fontFeature`, `fontVariation`).
- **Scale keys & variants**: preserve project naming (`sm`/`md`/`lg` or `surface-sm`); variants are sibling keys (`button-primary`, `button-primary-hover`).
- **Component sub-tokens**: strictly 8 props (`backgroundColor`, `textColor`, `typography`, `rounded`, `padding`, `size`, `height`, `width`). Shadows, motion, focus rings, and backdrop-filter belong in the sidecar (Step 4b).

## Canonical markdown sections (fixed order)

1. `## Overview`
2. `## Colors`
3. `## Typography`
4. `## Layout` (includes responsive layout and spacing rhythm)
5. `## Elevation & Depth`
6. `## Shapes`
7. `## Components` (includes motion attached to affected components)
8. `## Do's and Don'ts`

## When to run & overwrite rules

Run when new-work finds an undocumented incumbent system, when a new world's first build finishes, when `DESIGN.md` has drifted, or before a redesign.

If `DESIGN.md` exists, **never silently overwrite it**. Show the user the existing file first. {{ask_instruction}} Offer refresh, overwrite, or merge. Exception: the first build on a seeded world refreshes without asking.

**Seeded worlds:** a `DESIGN.md` from `impeccable world` carries frontmatter `world: "<id>"` and sidecar `seededFrom`. Preserve both unchanged across refreshes/merges/overwrites; drop them ONLY when a direction roll passed `--replace-world` (replacing the seeded world). These are the only keys kept outside the schemas.

## Two paths

- **Scan mode (default):** project has tokens, components, or rendered output. Auto-extract, then confirm qualitative language.
- **Seed mode:** pre-implementation. Requires PRODUCT.md; reuses new-work's world workshop to write a directional seed.

Scan first (Step 1). If no tokens, components, or rendered output exist, offer seed mode without silently switching. `/impeccable document --seed` does not authorize replacing coherent code; offer scan mode or route explicit replacement through new-work.

## Scan mode

### Step 1: Find design assets (in priority order)

1. CSS custom properties (`--color-`, `--font-`, `--spacing-`, `--radius-`, `--shadow-`, `--ease-`, `--duration-`) with file paths.
2. Tailwind config (`tailwind.config.{js,ts,mjs}` `theme.extend`).
3. CSS-in-JS themes (`theme.ts`, `tokens.ts`, vanilla-extract, stitches, emotion, styled-components).
4. Design token files (`tokens.json`, Style Dictionary, W3C tokens).
5. Component library (button, card, input, nav, dialog variants and defaults).
6. Global stylesheet (base typography and color assignments).
7. Rendered output via browser tools (sample computed styles for body, h1, a, button, `.card`).

### Step 2: Auto-extract and stage frontmatter

Extract only reused tokens (skip one-offs) and stage the YAML frontmatter per the schema above:
- **Colors:** group by role (Primary / Secondary / Tertiary / Neutral); omit Secondary/Tertiary if only one accent exists.
- **Typography:** map sizes/weights to display / headline / title / body / label; note font stacks and scale ratio.
- **Elevation:** shadow vocabulary, or explicitly state flat/tonal layering.
- **Components:** shape, color, hover/focus, padding for button, card, input, chip, list item, tooltip, nav.
- **Layout & Shapes:** grid, containers, breakpoints, density, rhythm, radii, borders, clipping.

### Step 3: Ask for qualitative language

Ask in at most two structured rounds (≤3 questions each, waiting between rounds) for what code cannot answer:
- **Creative North Star:** named metaphor ("The Editorial Sanctuary", "The Lab Notebook"); offer 2-3 options fitting PRODUCT.md.
- **Overview voice:** mood adjectives, 2-3 sentence philosophy, confirmed visual anti-references.
- **Color character:** descriptive names ("Deep Muted Teal-Navy"); offer 2-3 per key color.
- **Elevation & component philosophy:** flat/layered/lifted (ambient vs structural shadows) and one-phrase component feel.

Carry PRODUCT.md lines only when they are durable brand commitments constraining visuals; keep surface concepts in surface briefs.

### Step 4: Write DESIGN.md

Write staged YAML frontmatter followed by the canonical body:

```markdown
---
name: [Project Title]
description: [one-line tagline]
colors:
  # ...staged frontmatter from Step 2
---

# Design System: [Project Title]

## Overview

**Creative North Star: "[Named metaphor]"**

[2-3 paragraphs: personality, density, aesthetic philosophy, confirmed visual rejections. End with **Key Characteristics:** bullets.]

## Colors

[One-sentence palette character.]

### Primary
- **[Descriptive Name]** (#HEX / oklch(...)): [Where and why used.]

### Secondary (omit if unused) / ### Tertiary (omit if unused)
- **[Descriptive Name]** (#HEX): [Role.]

### Neutral
- **[Descriptive Name]** (#HEX): [Text / background / border / divider role.]

### Named Rules (optional)
**The [Name] Rule.** [Short doctrine, e.g. "The One Voice Rule. Primary accent stays ≤10% of any screen."]

## Typography

**Display Font:** [Family] ([fallback]) · **Body Font:** [Family] ([fallback]) · **Label/Mono:** [Family, if distinct]
**Character:** [1-2 sentences.]

### Hierarchy
- **Display / Headline / Title / Body / Label** ([weight], [size/clamp], [line-height], [tracking/case]): [Purpose; include body measure e.g. 65-75ch.]

### Named Rules (optional)
**The [Name] Rule.** [Doctrine.]

## Layout

[Grid/spatial model, containers, density, breakpoints, spacing rhythm; observed values only.]

## Elevation & Depth

[Shadows vs tonal layering; state "no shadows" explicitly if flat.]

### Shadow Vocabulary (if applicable)
- **[Role]** (`box-shadow: [value]`): [Usage.]

### Named Rules (optional)
**The [Name] Rule.** [Doctrine.]

## Shapes

[Corner/radius strategy, borders, clipping, recurring geometry.]

## Components

For each present component (Buttons, Chips, Cards/Containers, Inputs/Fields, Navigation, optional Signature Component): character line, shape/radius, color roles, padding, and default/hover/focus/active/error/disabled states.

## Do's and Don'ts

System-wide visual guardrails grounded in code or user decisions (never task-local surface strategy):
### Do:
- **Do** [specific prescription + values/rule].
### Don't:
- **Don't** [confirmed prohibition].
```

### Step 4b: Write `.impeccable/design.json` sidecar (extensions only)

Extends frontmatter without duplicating primitives: holds tonal ramps, canonical OKLCH/display metadata, shadows, motion, breakpoints, self-contained component HTML/CSS snippets (rendered in shadow DOM by the live panel), and narrative. Regenerate alongside root `DESIGN.md`; if asked only to refresh the sidecar, preserve `DESIGN.md`.

```json
{
  "schemaVersion": 2,
  "generatedAt": "ISO-8601 string",
  "title": "Design System: [Project Title]",
  "extensions": {
    "colorMeta": {
      "primary": { "role": "primary", "displayName": "Editorial Magenta", "canonical": "oklch(60% 0.25 350)", "tonalRamp": ["...", "..."] }
    },
    "typographyMeta": { "display": { "displayName": "Display", "purpose": "Hero headlines only." } },
    "shadows": [{ "name": "ambient-low", "value": "0 4px 24px rgba(0,0,0,0.12)", "purpose": "Diffuse hover lift." }],
    "motion": [{ "name": "ease-standard", "value": "cubic-bezier(0.4, 0, 0.2, 1)", "purpose": "Default state transition." }],
    "breakpoints": [{ "name": "sm", "value": "640px" }]
  },
  "components": [
    {
      "name": "Primary Button",
      "kind": "button | input | nav | chip | card | custom",
      "refersTo": "button-primary",
      "description": "One-line what and when.",
      "html": "<button class=\"ds-btn-primary\">SAVE CHANGES</button>",
      "css": ".ds-btn-primary { background: #191c1d; color: #fff; padding: 16px 48px; letter-spacing: 0.05em; text-transform: uppercase; font-weight: 500; border: none; border-radius: 0; transition: background 0.2s, transform 0.2s; } .ds-btn-primary:hover { background: oklch(60% 0.25 350); transform: translateY(-2px); }"
    }
  ],
  "narrative": {
    "northStar": "The Editorial Sanctuary",
    "overview": "Philosophy paragraphs from Overview.",
    "keyCharacteristics": ["..."],
    "rules": [{ "name": "The One Voice Rule", "body": "...", "section": "colors|typography|elevation" }],
    "dos": ["Do use ..."],
    "donts": ["Don't use ..."]
  }
}
```

Key `colorMeta` and `typographyMeta` by frontmatter token names (schemaVersion 2 drops the old `tokens.*[]` arrays).

**Component snippet rules** (drop-in shadow DOM, no framework runtime):
1. **Expand Tailwind** utilities to literal CSS (never reference Tailwind classes).
2. **Tokens:** use `var(--token)` when exposed on `:root`; resolve JS-only theme values to literals.
3. **Icons:** inline SVG paths directly (16-24px; no icon packages, icon fonts, or `<img src>`).
4. **States:** include inline `:hover`, `:focus-visible`, and meaningful `:active`.
5. **No reset bloat:** extract only distinctive styles (skip `box-sizing`, `line-height: inherit`, `-webkit-font-smoothing`).
6. **Scope classes:** prefix every class with `ds-`.

**Coverage (5-10 components):** canonical primitives present (each button variant separately, input, nav, chip, card) + distinctive signature components; skip generic wrappers. If no component library exists yet, synthesize canonical primitives from tokens so day-zero projects render.

**Tonal ramps:** 8 steps per color (dark ~15% to light ~95% lightness, reduced chroma at extremes); reuse project tonal scales if present, else synthesize in OKLCH.

**Narrative mapping (verbatim, no rewording):** `northStar` from Creative North Star line; `overview` from Overview paragraphs; `keyCharacteristics` from Key Characteristics bullets; `rules` from every `**The [Name] Rule.** [body]` tagged with `section`; `dos`/`donts` from Do's and Don'ts bullets.

### Step 5: Confirm and refine

Show the full `DESIGN.md`, highlight non-obvious creative choices, mention `.impeccable/design.json` was written for the live panel, and offer to refine sections. Your write is freshest; no reload needed.

## Seed mode

For projects with no visual system yet (directional scaffold, not fabricated tokens).

1. **Workshop:** requires PRODUCT.md (run [init.md](init.md) first if missing). Load [new-work.md](new-work.md), confirm a concrete first surface, and run **Create or replace the visual world** + **Commit the world** (reuse if already completed this session; simulated users still get the choice). Stop before implementation.
2. **Write seed `DESIGN.md`:** minimal frontmatter (`name` and `description` only; no token groups and no `.impeccable/design.json` sidecar). Lead with:
   ```markdown
   <!-- SEED: established with the user before implementation; re-run /impeccable document once there's code to capture the actual tokens and components. -->
   ```
   Use canonical sections: **Overview** (thesis, layout, material, imagery, motion, signature; keep surface composition in the surface brief); **Colors** / **Typography** (strategy/character, marking unestablished values `[to be resolved during implementation]`); **Layout**, **Elevation & Depth**, **Shapes** (invariants without fake numbers); omit **Components**; **Do's and Don'ts** (durable guardrails only).
3. **Confirm:** show the seed, note it is a seed, and tell the user to re-run `/impeccable document` once code exists.

## Style guidelines & pitfalls

- **Descriptive + exact:** lead with descriptive language and put exact values in parens ("Gently curved edges (8px)", never raw CSS class names). Explain WHERE and WHY, not just WHAT.
- **Named Rules:** aim for 1-3 `**The [Name] Rule.**` doctrines per section; use decisive language for observed invariants and softer language for provisional guidance.
- **Strict boundaries:** never invent absent components or tokens, never duplicate PRODUCT.md content, never rename canonical headers, and never duplicate/contradict frontmatter values in prose.
