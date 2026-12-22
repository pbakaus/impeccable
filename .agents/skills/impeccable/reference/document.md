Generate a root `DESIGN.md` capturing the current visual design system so agents stay on-brand.

DESIGN.md follows the [official DESIGN.md format spec](https://raw.githubusercontent.com/google-labs-code/design.md/main/docs/spec.md): optional YAML frontmatter carrying machine-readable tokens, followed by up to eight markdown sections in canonical order: `## Overview`, `## Colors`, `## Typography`, `## Layout`, `## Elevation & Depth`, `## Shapes`, `## Components`, and `## Do's and Don'ts`. **Tokens in frontmatter are normative; prose explains how and where to apply them.** Omit irrelevant sections rather than inventing rules, keep exact header names for tooling, and preserve unknown sections while putting new guidance in canonical sections.

## The frontmatter: token schema

Keep the YAML frontmatter tight so every entry matches a token the project actually uses:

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

Frontmatter rules:
- **Allowed top-level token groups:** Only `colors`, `typography`, `rounded`, `spacing`, and `components` (no top-level `motion:`, `breakpoints:`, or `shadows:`; those belong in the sidecar's `extensions`).
- **Token references:** Components may reference primitives with `{path.to.token}` (such as `{colors.primary}` or `{rounded.md}`); primitives may not reference each other.
- **Colors:** Use descriptive slugs (`oxblood-deep`, not `blue-800`). Hex is portable, but keep an incumbent `rgb()`, `hsl()`, `oklch()`, or wide-gamut value when it is the project's canonical source, and never contradict frontmatter values in prose.
- **Typography:** Include only real props per role (`fontFamily`, `fontSize`, `fontWeight`, `lineHeight`, `letterSpacing`, `fontFeature`, `fontVariation`).
- **Component sub-tokens:** Limited to 8 props (`backgroundColor`, `textColor`, `typography`, `rounded`, `padding`, `size`, `height`, `width`), with sibling variant keys (`button-primary`, `button-primary-hover`). Carry shadows, motion, focus rings, and `backdrop-filter` in the sidecar instead.
- **Open scale keys:** Keep the project's existing scale names instead of renaming to Material defaults, and omit empty groups.

## When to run

Run when `new-work` found an undocumented incumbent system, when a new world's first build finishes, when `DESIGN.md` has drifted, or before a major redesign.

If `DESIGN.md` already exists, **do not silently overwrite it**. Show the user the existing file first. Ask with Codex's structured user-input/question tool when available, or directly in chat if it is not, and wait for the answer before continuing. Offer refresh, overwrite, or merge. The sole exception is the first build on a seeded world, which refreshes automatically without asking.

A `DESIGN.md` seeded by `impeccable world` carries `world: "<id>"` in frontmatter and `seededFrom` in its sidecar. Preserve both unchanged across refreshes, overwrites, and merges; drop them only when an explicit redesign replaced that world (its direction roll passed `--replace-world`). They are the only provenance keys kept outside the schemas below.

## Two paths

- **Scan mode (default):** Extract tokens, components, and computed styles from existing code, then confirm qualitative language.
- **Seed mode:** For pre-implementation projects; ensure PRODUCT.md exists, run new-work's visual-world workshop, and write a directional seed until code exists.

Scan first (Step 1). Offer seed mode only if no tokens, components, or rendered site exist; never switch silently. `$impeccable document --seed` does not authorize replacing coherent incumbent code: offer scan mode or route an explicit redesign through `new-work`.

## Scan mode

### Step 1: Find the design assets

Search in priority order: (1) CSS custom properties (`--color-`, `--font-`, `--spacing-`, `--radius-`, `--shadow-`, `--ease-`, `--duration-`) with file and value; (2) `tailwind.config.{js,ts,mjs}` `theme.extend`; (3) CSS-in-JS themes (`theme.ts`, `tokens.ts`); (4) token files (`tokens.json`, `design-tokens.json`, Style Dictionary, W3C format); (5) core component library files (buttons, cards, inputs, nav, dialogs); (6) root global stylesheet; (7) live computed styles via browser tools when available to catch values tokens miss.

### Step 2: Auto-extract tokens and stage frontmatter

Draft the YAML frontmatter and section facts from discovered tokens:
- **Colors:** Group by role (Primary, Secondary, Tertiary, Neutral); omit Secondary and Tertiary if only one accent exists.
- **Typography:** Map observed sizes and weights to display, headline, title, body, and label roles with families and scale ratio.
- **Elevation, layout, shapes, and components:** Catalogue shadows (or state explicitly if flat with tonal layering), grid, breakpoints, spacing rhythm, radii, borders, and recurring component anatomy (shape, color, padding, and states). Stop at genuinely reused tokens and real components; never invent unused tokens or missing components.

### Step 3: Ask the user for qualitative language

Ask what cannot be auto-extracted in at most two structured rounds of up to three questions each (respecting lower harness limits), waiting between rounds:
- **Creative North Star:** One named metaphor (such as "The Editorial Sanctuary" or "The Lab Notebook") with 2 to 3 options honoring PRODUCT.md.
- **Overview voice:** Mood adjectives, 2 to 3 sentences of aesthetic philosophy, and confirmed visual anti-references.
- **Color character:** Descriptive names for key colors (suggesting 2 to 3 options per color).
- **Elevation and component philosophy:** Flat, layered, or lifted (ambient versus structural shadows), and component feel in one phrase.

Carry lines from PRODUCT.md only when they are durable visual constraints; keep page-level strategy in surface briefs.

### Step 4: Write DESIGN.md

Start with the staged YAML frontmatter, then write the markdown body using exact canonical headings:

```markdown
# Design System: [Project Title]

## Overview
**Creative North Star: "[Named metaphor]"**
[2-3 paragraphs from the North Star outward, confirmed visual rejections only, ending with a short **Key Characteristics:** bullet list.]

## Colors
[One-sentence palette character.]
### Primary / Secondary (optional) / Tertiary (optional) / Neutral
- **[Descriptive Name]** (#HEX or oklch): [Specific usage context and role.]
### Named Rules (optional)
**The [Rule Name] Rule.** [Memorable visual doctrine, aiming for 1 to 3 per section.]

## Typography
**Display / Body / Label-Mono Fonts:** [Family and fallback], plus 1 to 2 sentences on character.
### Hierarchy
- **Display / Headline / Title / Body / Label** (weight, size, line-height, tracking or measure): [Purpose.]

## Layout
[Grid, container behavior, density, breakpoints, and spacing rhythm with observed values only.]

## Elevation & Depth
[Shadows, tonal layering, or explicit "no shadows", plus **Shadow Vocabulary** (`box-shadow` value and usage) and optional Named Rules.]

## Shapes
[Corner radius strategy, borders, clipping, and recurring form language.]

## Components
Lead each existing component (Buttons, Chips, Cards, Inputs, Navigation, and any Signature Component) with a character line, then shape, color roles, padding, and hover, focus, active, error, and disabled states.

## Do's and Don'ts
Grounded in the incumbent system or confirmed user choices (never task-local rules), under `### Do:` and `### Don't:`, leading each bullet with **Do** or **Don't** and exact established values.
```

### Step 4b: Write `.impeccable/design.json` sidecar (extensions only)

The sidecar extends frontmatter with what Stitch's schema cannot hold: tonal ramps, shadow, motion, and breakpoint tokens, self-contained component HTML and CSS snippets for shadow DOM rendering, and verbatim narrative. Regenerate it whenever you regenerate `DESIGN.md` (or update only the sidecar when the user requests a sidecar-only refresh).

After writing or reviewing `.impeccable/design.json` against the final `DESIGN.md`, stamp its content fingerprint:

```bash
.agents/skills/impeccable/scripts/impeccable design-sidecar stamp
```

Pass the same `--target <path>` used for context when documenting a specific workspace. This engine step writes `designMdFingerprint` (SHA-256 of `DESIGN.md` with CRLF normalized to LF); do not compute or invent the digest yourself, run it after the last `DESIGN.md` edit, and never run it merely to dismiss a stale warning without reviewing the sidecar. Seed mode skips both `.impeccable/design.json` and this command.

```json
{
  "schemaVersion": 2,
  "generatedAt": "ISO-8601 string",
  "title": "Design System: [Project Title]",
  "extensions": {
    "colorMeta": {
      "primary": { "role": "primary", "displayName": "Editorial Magenta", "canonical": "oklch(60% 0.25 350)", "tonalRamp": ["...", "..."] }
    },
    "typographyMeta": {
      "display": { "displayName": "Display", "purpose": "Hero headlines only." }
    },
    "shadows": [{ "name": "ambient-low", "value": "0 4px 24px rgba(0,0,0,0.12)", "purpose": "..." }],
    "motion": [{ "name": "ease-standard", "value": "cubic-bezier(0.4, 0, 0.2, 1)", "purpose": "..." }],
    "breakpoints": [{ "name": "sm", "value": "640px" }]
  },
  "components": [
    {
      "name": "Primary Button",
      "kind": "button | input | nav | chip | card | custom",
      "refersTo": "button-primary",
      "description": "One-line what and when.",
      "html": "<button class=\"ds-btn-primary\">SAVE CHANGES</button>",
      "css": ".ds-btn-primary { background: #191c1d; color: #fff; padding: 16px 48px; border: none; transition: background 0.2s; } .ds-btn-primary:hover { background: oklch(60% 0.25 350); }"
    }
  ],
  "narrative": {
    "northStar": "The Editorial Sanctuary",
    "overview": "Overview philosophy paragraphs verbatim.",
    "keyCharacteristics": ["..."],
    "rules": [{ "name": "The One Voice Rule", "body": "...", "section": "colors|typography|elevation" }],
    "dos": ["Do use ..."],
    "donts": ["Don't use ..."]
  }
}
```

Sidecar rules:
- **Metadata keys:** Key `colorMeta` and `typographyMeta` entries by the exact matching token name in the frontmatter's `colors` and `typography` groups.
- **Component snippets (5 to 10 key components):** Include canonical primitives (each button variant separately, inputs, navigation, chips, cards) plus distinctive signature components; skip plain layout wrappers. If no component library exists yet, synthesize canonical primitives from tokens so the panel renders something on day zero.
- **Shadow DOM self-containment:** Expand all Tailwind utilities to literal CSS, use `var(--token)` when exposed on `:root` (otherwise resolve JS themes to literal values), inline icons as SVG paths (never icon packages or `<img>`), include `:hover`, `:focus-visible`, and `:active` states, omit universal resets, and prefix every class with `ds-`.
- **Tonal ramps:** Give each color an 8-step `tonalRamp` from dark (~15% lightness) to light (~95%) using existing project scales or OKLCH synthesis with reduced chroma at the ends.
- **Verbatim narrative:** Copy `northStar`, `overview`, `keyCharacteristics`, every `**The [Name] Rule.**` (tagged by `section`), `dos`, and `donts` directly from `DESIGN.md` without rewording.

### Step 5: Confirm and refine

Show the full `DESIGN.md`, highlight creative naming and rules, note that `.impeccable/design.json` was written for live panel rendering, and offer to refine any section. Your own write is already the freshest source for this session.

## Seed mode

For projects with no visual system yet, produce a user-chosen directional scaffold rather than fabricated tokens.

1. Ensure `PRODUCT.md` exists (complete [init.md](init.md) first if missing). Load [new-work.md](new-work.md), use the user's named first surface (or ask what they want to build first), and run **Create or replace the visual world** and **Commit the world** (skip asking again if `new-work` already completed the workshop this session; structured simulated users receive the same choice). Stop before implementation.
2. Write minimal frontmatter (`name` and `description` only; skip `.impeccable/design.json`) and lead the body with:
   `<!-- SEED: established with the user before implementation; re-run $impeccable document once there's code to capture the actual tokens and components. -->`
3. Use canonical sections: put the visual world thesis, material character, imagery stance, and motion grammar in **Overview** (keep first-surface composition in its surface brief); mark unresolved colors and fonts `[to be resolved during implementation]`; state **Layout**, **Elevation & Depth**, and **Shapes** as directional invariants; omit **Components**; record confirmed durable guardrails in **Do's and Don'ts**.
4. Show the seed `DESIGN.md`, note it is a seed, and advise rerunning `$impeccable document` once code exists.

## Style guidelines

- Lead with descriptive language and place exact technical values in parentheses ("Gently curved edges (8px radius)" rather than raw class names like `rounded-lg`), explaining where and why each token is used.
- Use **Named Rules** (`**The [Name] Rule.**`) for memorable visual doctrines, hard language for real invariants, softer language for provisional choices, and grounded one-sentence audit tests where evidence is solid.
- Never duplicate `PRODUCT.md` content or redefine frontmatter token values in prose.
