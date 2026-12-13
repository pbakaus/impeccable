# /impeccable doctor

Report and repair drift between this project's Impeccable artifacts (PRODUCT.md, DESIGN.md, `.impeccable/design.json`, `.impeccable/config.json`, surface briefs, and the design hook) and what the installed version reads. This is maintenance, not design: redesign nothing, open only files the report names, and run no other command as a side effect.

Keep three kinds of drift separate: **tool version** (`UPDATE_AVAILABLE` at boot; fixed by `npx impeccable update` or the plugin manager, not doctor), **schema drift** (old fields, missing expected fields, retired paths; mostly auto-repaired here), and **truth drift** (code outgrew the docs; hand a specific gap to `document` for DESIGN.md or `init` for PRODUCT.md).

## Step 1: Run the pass

```bash
workspace/custom-skills/impeccable/scripts/impeccable doctor --json
```

Pass `--target <path>` for a named monorepo workspace, file, or route so it does not scan the wrong root. Output carries `findings` (`id`, `artifact`, `path`, `severity`, `summary`, `fix`) and monorepo `workspaces`. If `ruleRegistryAvailable: false`, state that ignored rule ids could not be validated. If `findings` is empty, say so in one line and stop.

## Step 2: Act by severity

Severity prescribes the action, not urgency; report all three groups in one pass (findings are not errors):
- **`auto`**: run `workspace/custom-skills/impeccable/scripts/impeccable doctor --fix` once without asking permission, then report what moved in one line.
- **`mention`**: state each finding in one sentence with its offered fix (no decision needed now).
- **`route`**: name the target command and the exact gap it closes; run it only if asked in this turn (`init` and `document` are interactive, never unattended).

## Step 3: Finding-specific rules

- **Deprecated fields** (`## Register`): binding, not stylistic. Treat the field as absent for all decisions regardless of its value and offer to delete the section.
- **Truth drift (`design-md-dead-path`, `design-md-color-drift`)**: report the exact missing file or unmatched color token. Never rewrite DESIGN.md as a side effect (`document` or code fixes own it); evaluate the rest of DESIGN.md against current code only when asked.
- **Inheritance (`workspace-context-inherited`)**: designed behavior, not a defect; whether one PRODUCT.md covers multiple apps is the user's call.
- **Compaction (`design-md-sprawl`)**: run `workspace/custom-skills/impeccable/scripts/impeccable design-compact` (with Step 1's `--target`) to show the proposed saving, and pass `--write` only after explicit consent (original moves to `.impeccable/design-full.md`).

## Monorepo notes

- `workspace-platform-native-evidence`: a workspace with native build files inheriting a `web` root record never loads [ios.md](ios.md) or [android.md](android.md); fix by creating a child PRODUCT.md in that workspace.
- `config-project-roots-match-nothing`: every `projectRoots` glob missed, silently falling back to repo root; report the patterns and ask which directories they should match.
- `config-invalid-build-path` and `config-build-path-unset`: govern `buildPath` (`comp` or `code`) in `.impeccable/config.json` (or local `.impeccable/config.local.json`, which overrides). `buildPath` controls Persuade/Experience surfaces only (Operate/Read stay code-led). Report exact invalid values (unread values do not invert the default); on unset, offer a choice only when image generation exists in your tool surface.
- Show the `workspaces` table (own context, inherited, or none) before proposing workspace changes.

## Opting out of the boot check

`impeccable context` runs a weekly cheap subset at boot. Silence it via `"stalenessCheck": false` in `.impeccable/config.json` or `IMPECCABLE_NO_STALENESS_CHECK=1` (`doctor` still runs on demand). The launcher uses its bundled or once-downloaded binary with no Node runtime needed.
