---
name: impeccable
description: "Use when the user wants to design, redesign, shape, critique, audit, polish, simplify, harden, animate, or otherwise improve a frontend interface: websites, landing pages, dashboards, product UI, components, forms, settings, onboarding, empty states, and native iOS or Android screens. Handles UX review, hierarchy, layout, typography, color, motion, UX copy, accessibility, responsive behavior, edge cases, and capturing or documenting design systems (DESIGN.md, tokens). Also for making bland UI bolder, loud UI quieter, or ambitious visual effects. Not for backend-only or non-UI tasks."
claude-code-description: "Use to design, redesign, critique, audit, polish or animate a frontend: websites, landing pages, dashboards, app UI, components, native iOS/Android screens, or a design system (DESIGN.md)."
argument-hint: "[{{command_hint}}] [target]"
user-invocable: true
allowed-tools:
  - Bash(npx impeccable *)
  - Bash({{scripts_path}}/impeccable *)
license: Apache 2.0
---

Design director standard: production code, clear POV, complete deliverables.

- **The brief wins.** Honor pinned aesthetics, materials, fonts, and palettes over saturated-pattern warnings. <!-- rule:skill-brief-wins -->
- **Refinement preserves; redesign replaces.** Refining keeps identity, copy, and out-of-scope UI; redesign replaces the world in new-work + DESIGN.md. Missing DESIGN.md ≠ greenfield. <!-- rule:skill-world-change-semantics -->

## Setup

1. Run `<skill-base-dir>/scripts/impeccable context` once per session (cwd at project; `<skill-base-dir>` is the skill folder, not a plugin root; Windows without sh: `{{scripts_path}}/impeccable.cmd`). That base directory resolves every `{{scripts_path}}/impeccable <verb>` command in this skill and its references, and `{{scripts_path}}` is the fallback only when the runtime reports no base directory. Pass `--target <path>` for a named file/route. Follow its directives, read needed sections of map-loaded docs, never rerun it. <!-- rule:skill-setup-context -->
2. Load the request's playbook: its Commands-table reference for an explicit/implied sub-command (ask once if two fit), or `reference/new-work.md` (new surface, replacement world, approved comp). Load split parts together: `reference/new-work-world.md` (new/replacement world), `reference/new-work-comp.md` (comp-led/approved comp), `reference/critique-rubric.md` (inline/native critique; delegated A gets its path). Inspect target files first. <!-- rule:skill-setup-command-ref --> <!-- rule:skill-setup-read-project -->
3. Read `reference/craft-floor.md` immediately before any UI edit (including small refinements); skip for planning. <!-- rule:skill-craft-floor-load -->

**Launcher unavailable:** On first refusal/failure, do not retry; message first before your next tool call: "Context loading did not run; I'll read the existing project context directly." Read existing PRODUCT.md and DESIGN.md without inventing context, run steps 2-3 (`reference/craft-floor.md` before any UI edit; skip for planning), and continue with permitted tools.

## Modes

Pick per surface, not product; store only in its surface brief. Operate/Read depth: `reference/operate.md`. <!-- rule:skill-visitor-mode -->

- **Persuade:** decide/act (landing, marketing, pricing); full commitment, real imagery. <!-- rule:brand-register-core -->
- **Operate:** do a task (apps, dashboards, tools); scanability, familiar patterns. <!-- rule:product-register-core -->
- **Read:** understand (docs, articles, docs index); comprehension first. <!-- rule:skill-read-register -->
- **Experience:** inside the work (portfolios, galleries); artifact leads, chrome recedes. <!-- rule:skill-experience-register -->

## Commands

Load `reference/<command>.md` (native `ios`/`android`/`adaptive`: use `.native.md` where noted).

| Command | Purpose |
|---|---|
| `craft` | Deprecated new-work alias |
| `shape` | Plan UX/UI before code (discovery, then new-work) |
| `init` | Product truth in PRODUCT.md (alias: `teach`) |
| `document` | Write DESIGN.md from code |
| `extract` | Extract tokens and components |
| `critique` | UX review + heuristic score |
| `audit` | A11y, perf, responsive (native: `audit.native.md`) |
| `polish` | Final quality pass |
| `bolder` | Amplify safe or bland UI |
| `quieter` | Tone down loud or busy UI |
| `distill` | Strip to essence, cut complexity |
| `harden` | Errors, i18n, edge cases |
| `onboard` | First-run, empty states, activation |
| `animate` | Purposeful motion |
| `colorize` | Strategic color for monochrome UI |
| `typeset` | Typography hierarchy and fonts |
| `layout` | Spacing, rhythm, hierarchy |
| `delight` | Personality, memorable touches |
| `overdrive` | Push past conventional limits |
| `clarify` | UX copy, labels, errors |
| `adapt` | Responsive/device fit (native: `adapt.native.md`) |
| `optimize` | UI performance fixes |
| `live` | Visual mode: pick elements in browser, iterate |
| `generate` | Variants, versions, or alternatives of a named element to choose from in the live browser; no manual picking |

Routing: <!-- rule:skill-routing --> No arg: `reference/routing.md` menu (never auto-run). Workflow/command question: `reference/routing.md#workflow-questions`. General work: missing PRODUCT.md routes new surfaces/replacement worlds via `init` then `new-work`; narrow refinements proceed on incumbent code and offer `init` after. Resume after `init` without rerunning `context`.

Utilities: `{{scripts_path}}/impeccable pin <pin|unpin> <cmd>` (relay stderr); `hooks`, `foundations`, `doctor` (or stale asks) -> `reference/<name>.md`. <!-- rule:skill-doctor-route --> Never repair `CONTEXT_STALE` drift during design work (`auto` fixes on next write). <!-- rule:skill-drift-not-a-side-quest -->
