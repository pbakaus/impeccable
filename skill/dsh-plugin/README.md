# Impeccable design hook for DeepSeek Harness

DeepSeek Harness has no hook manifest, so the Impeccable design hook ships as a
DSH plugin bundle inside the Impeccable skill. This package is that bundle.

It gives DSH the same two passes the Claude Code and Codex hooks get:

- **Per edit.** After every file-writing tool call, the plugin sends the engine
  a `PostToolUse` event and adds the findings to the model's context. Only the
  immediate tier fires here: broken images, contrast and legibility failures,
  overflowing content, gradient text, glow, design-system drift.
- **Turn close.** When the turn is about to end, the plugin sends the `Stop`
  event. The engine scans every UI file touched in the session with the full
  rule set and reports only what the per-edit pass has not already reported. If
  anything is left, the plugin steers one more step with the findings; if
  nothing is left, the turn ends silently.

Both passes run the launcher with `IMPECCABLE_HOOK_HARNESS=dsh` and the
working directory from DSH's `workingDirectory` service. The engine, not this
package, decides what is worth saying: it answers a clean pass with no text at
all, and every text it does return is forwarded. `apply_patch` writes files
without naming one, so the plugin reads the paths out of the patch text and
lets the engine scan each of them.

Findings are advisory. The hook never blocks a tool call and never fails a
turn. The engine owns file filtering, the project config in `.impeccable/`,
quiet mode, and the dedupe between the two passes.

## Install

The plugin travels with the skill, at `<skills dir>/impeccable/dsh-plugin`.
Install it into the DSH profile once:

1. Open **Plugins** in DSH.
2. Choose **Add plugin** and select the `dsh-plugin` directory above.

For a global install the path is `~/.dsh/skills/impeccable/dsh-plugin` (or
`$DSH_HOME/skills/impeccable/dsh-plugin`); for a project install it is
`<project>/.dsh/skills/impeccable/dsh-plugin`. DSH links the directory into the
profile, so a skill update that rewrites those files is picked up as-is; a
restart loads a fresh module generation.

The hook stays inert until the bundle is installed and enabled. To turn it off
for one project without uninstalling, set `hook.enabled` to `false` in
`.impeccable/config.json` or set `IMPECCABLE_HOOK_DISABLED=1` in the DSH
process environment.

## Requirements

- The `impeccable` skill must be installed next to this package; the plugin runs
  `<skill>/scripts/impeccable hook`.
- The engine resolves and downloads once on first use, as it does for every
  other harness.

## Why a native plugin and not `dsh-hooks-claude-code`

DSH can run Claude Code command hooks through the `dsh-hooks-claude-code`
bridge, and that bridge is the right answer for a hooks file you already have.
It is the wrong shape here. The bridge reads one config for the whole process,
so the hook would have to be installed as a second plugin and pointed at a
`hooks.json` this skill would have to write and keep in sync. Its Stop turn
force has no per-turn budget or session dedupe, so a file with one unfixed
finding would keep the turn alive. A native plugin holds both passes in one
file, budgets the steering itself, and reads DSH's working-directory service
instead of guessing the directory.

## Limitations

- The detector stays web-only, as it is for every harness: HTML, CSS and the
  component files around them.
- Verified on Linux x64 with the engine built from this branch. Windows is untested: the launcher
  there is `impeccable.cmd`, which DSH cannot spawn without a shell, so treat
  Windows as unsupported for now.
- DSH has no tool-result rewriting, so findings arrive as context before the
  next step rather than inside the tool result (the Hermes plugin's approach).
