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

Design director bar: production code, clear POV, complete deliverables.

- **Brief wins.** Honor pinned aesthetics, materials, fonts, palettes over saturated-pattern warnings. <!-- rule:skill-brief-wins -->
- **Refinement preserves; redesign replaces.** Refine keeps identity/copy/out-of-scope UI; redesign replaces the world in new-work + DESIGN.md. Missing DESIGN.md ≠ greenfield. <!-- rule:skill-world-change-semantics -->

## Setup

1. Run `<skill-base-dir>/scripts/impeccable context` once per session (cwd = project; `<skill-base-dir>` is the skill folder, not a plugin root; Windows: `{{scripts_path}}/impeccable.cmd`). That base directory resolves every `{{scripts_path}}/impeccable <verb>` command in this skill and its references, and `{{scripts_path}}` is the fallback only when the runtime reports no base directory. Pass `--target <path>` for a named file/route. Follow directives; read needed map sections; never rerun. <!-- rule:skill-setup-context -->
2. Load the request's playbook: its Commands-table reference for an explicit/implied sub-command (ask once if two fit), or `reference/new-work.md` (new surface/world/comp). Load split parts together: `reference/new-work-world.md` (new/replacement world), `reference/new-work-comp.md` (comp-led/approved comp), `reference/critique-rubric.md` (inline/native critique; delegated A gets path). Inspect target files first. <!-- rule:skill-setup-command-ref --> <!-- rule:skill-setup-read-project -->
3. Read `reference/craft-floor.md` before any UI edit (incl. small refinements); skip for planning. <!-- rule:skill-craft-floor-load -->

**Launcher unavailable:** On first refusal/failure, do not retry; message first before next tool call: "Context loading did not run; I'll read the existing project context directly." Read PRODUCT.md/DESIGN.md directly, run steps 2-3 (`reference/craft-floor.md` before UI edits; skip planning), and continue with permitted tools.

## Modes

Per surface (not product); store in surface brief. Depth: `reference/operate.md`. <!-- rule:skill-visitor-mode -->

- **Persuade:** decide/act (landing, marketing, pricing); bold commitment, real imagery. <!-- rule:brand-register-core -->
- **Operate:** task (apps, dashboards, tools); scanability, familiar patterns. <!-- rule:product-register-core -->
- **Read:** understand (docs, articles, docs index); comprehension first. <!-- rule:skill-read-register -->
- **Experience:** inside the work (portfolios, galleries); artifact leads, chrome recedes. <!-- rule:skill-experience-register -->

## Commands

| Cmd | Playbook (native `ios`/`android`/`adaptive`: native link) |
|---|---|
| `craft` | [Deprecated new-work alias](reference/craft.md) |
| `shape` | [Plan UX/UI -> new-work](reference/shape.md) |
| `init` | [PRODUCT.md (alias: teach)](reference/init.md) |
| `document` | [DESIGN.md from code](reference/document.md) |
| `extract` | [Tokens/components](reference/extract.md) |
| `critique` | [UX review + score](reference/critique.md) |
| `audit` | [A11y/perf/responsive](reference/audit.md) ([native](reference/audit.native.md)) |
| `polish` | [Final polish](reference/polish.md) |
| `bolder` | [Amplify bland UI](reference/bolder.md) |
| `quieter` | [Calm loud UI](reference/quieter.md) |
| `distill` | [Strip complexity](reference/distill.md) |
| `harden` | [Errors/i18n/edges](reference/harden.md) |
| `onboard` | [First-run/empty](reference/onboard.md) |
| `animate` | [Motion](reference/animate.md) |
| `colorize` | [Add color](reference/colorize.md) |
| `typeset` | [Typography](reference/typeset.md) |
| `layout` | [Spacing/hierarchy](reference/layout.md) |
| `delight` | [Memorable touches](reference/delight.md) |
| `overdrive` | [Push limits](reference/overdrive.md) |
| `clarify` | [UX copy/errors](reference/clarify.md) |
| `adapt` | [Responsive/device](reference/adapt.md) ([native](reference/adapt.native.md)) |
| `optimize` | [UI perf](reference/optimize.md) |
| `live` | [Visual mode: pick elements in browser](reference/live.md) |
| `generate` | [Variants/versions of a named element to choose from in live browser; no manual picking](reference/generate.md) |

Routing: <!-- rule:skill-routing --> No arg: `reference/routing.md` menu (never auto-run). Workflow Q: `reference/routing.md#workflow-questions`. General: missing PRODUCT.md routes new surfaces/worlds via `init` then `new-work`; narrow refinements run on incumbent code, offer `init` after. Resume after `init` without rerunning `context`.

Utilities: `{{scripts_path}}/impeccable pin <pin|unpin> <cmd>` (relay stderr); `hooks`, `foundations`, `doctor` (or stale asks) -> `reference/<name>.md`. <!-- rule:skill-doctor-route --> Never fix `CONTEXT_STALE` drift during design work (`auto` fixes on write). <!-- rule:skill-drift-not-a-side-quest -->
