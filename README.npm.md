# Impeccable CLI

Impeccable is the bar for what you ship when you build with AI agents. This CLI installs the Impeccable skill into your coding agent, and its detector scans HTML, CSS, JSX, TSX, Vue, and Svelte files for 63 deterministic rules, including AI-generated UI tells, accessibility violations, and general design quality problems.

The npm package is a small launcher. It runs the `impeccable` engine binary for your platform, installed alongside it as an optional dependency (`@impeccable/cli-<os>-<arch>`), and falls back to a per-user cache or a one-time download when that package is missing.

## Quick Start

```bash
# Set up: installs skills into your AI harness (Claude, Grok Build, Gemini, etc.). No account needed.
npx impeccable install

# Non-interactive install for a specific scope
npx impeccable install -y --providers=claude,codex --scope=project

# Preview an install without writing files
npx impeccable install --dry-run

# First command to run inside your AI harness
/impeccable init

# Update skills to the latest version
npx impeccable update

# Install or update skills without hook manifests
npx impeccable install --no-hooks

# Link skills from a Git submodule checkout
npx impeccable link --source=.impeccable --providers=claude,cursor

# List all available commands
npx impeccable help

# Scan files or directories for anti-patterns
npx impeccable detect src/

# Scan a live URL (uses an installed Chrome, Chromium, or Edge)
npx impeccable detect https://example.com

# JSON output for CI/tooling
npx impeccable detect --json src/

# GitHub Actions annotations
npx impeccable detect --github src/

# SARIF 2.1.0 for GitHub code scanning, GitLab, or Azure DevOps
npx impeccable detect --sarif src/ > impeccable.sarif

# GitLab Code Quality report (merge request widget)
npx impeccable detect --gitlab src/ > gl-code-quality.json

# Catalog of detector rules (no scan)
npx impeccable detect --list-rules
# Inline ignore comments that no longer waive a finding
npx impeccable detect --report-unused-ignores src/
```

Upload that log with `github/codeql-action/upload-sarif` (`sarif_file: impeccable.sarif`, and `category: impeccable` so it sits beside CodeQL); the job needs `security-events: write`. Write it with `npx impeccable detect --sarif src/ > impeccable.sarif || test $? -eq 2` so findings (exit `2`) still upload while an unscannable target (exit `1`) fails the step; that log also says `executionSuccessful: false`. A clean scan still writes a log with an empty `results` array, which is what closes alerts that were fixed. `partialFingerprints.primaryLocationLineHash` is left unset; the upload action fills it.

GitLab's free tier reads a Code Quality artifact, not SARIF, in the merge request widget. Publish one with `npx impeccable detect --gitlab src/ > gl-code-quality.json || test $? -eq 2` and `artifacts:reports:codequality: gl-code-quality.json`. A clean scan writes `[]`, which resolves findings that were fixed. The fingerprint ignores the line, so a finding that only moved is not reported as new.

`npx impeccable skills <command>` is the legacy namespace and still works.

## What It Detects

**AI Slop Tells**: patterns that scream "AI generated this":
- Side-tab accent borders, gradient text on headings
- Purple/violet gradients and cyan-on-dark palettes
- Dark mode with glowing accents, border + border-radius clashes

**Typography Issues**: overused fonts (Inter, Roboto), flat type hierarchy, single font families

**Color & Contrast**: WCAG AA violations, gray text on colored backgrounds, pure black/white

**Layout & Composition**: nested cards, monotonous spacing, everything-centered layouts

**Motion**: bounce/elastic easing, layout property transitions

**Quality**: tiny body text, cramped padding, long line lengths, small touch targets

63 deterministic detector rules in total. See the full catalog at [impeccable.style/slop](https://impeccable.style/slop).

## Exit Codes

- `0`: scan completed with no primary findings (advisories may still be listed)
- `1`: at least one requested target could not be scanned
- `2`: scan completed with primary findings

Operational failure takes precedence when a multi-target scan is partial. In JSON mode, stdout remains a findings array and diagnostics are written to stderr. With `--github`, stdout is one GitHub Actions annotation per finding; GitHub displays at most 10 annotations of each type per step and 50 per job, and the rest stay in the log. With `--sarif`, stdout is one SARIF 2.1.0 log, including a clean scan. With `--gitlab`, stdout is one GitLab Code Quality report, including a clean scan (`[]`).

## Options

```
impeccable detect [options] [file-or-dir-or-url...]

  --json        Output findings as JSON
  --github      Write GitHub Actions annotations for each finding
  --sarif       Write a SARIF 2.1.0 log for code scanning
  --gitlab      Write a GitLab Code Quality report
  --list-rules  Print the detector rule catalog and exit
  --report-unused-ignores
                Report inline ignore comments that waived no finding
  --scope       Only report rules in a design domain (type, layout)
  --help        Show help
```

## Requirements

- Node.js 18.19+ to run `npx impeccable`. The engine itself is a self-contained binary and needs no runtime; the skill installed into your harness calls it directly.
- For URL scans, an installed Chrome, Chromium, or Edge (set `IMPECCABLE_BROWSER` to point at one).
- Behind a TLS-inspecting proxy, downloads trust your OS certificate store as well as the bundled Mozilla roots. Set `SSL_CERT_FILE` or `SSL_CERT_DIR` to use a specific CA bundle instead.

Binary lookup order: `IMPECCABLE_BIN`, the platform package, `~/.impeccable/bin/<version>/`, then a download of the pinned version into that cache. Set `IMPECCABLE_BIN` to a local build to skip all of that.

## Part of Impeccable

This CLI is part of [Impeccable](https://impeccable.style), a cross-provider design skill pack for AI-powered development tools. The full suite includes 24 commands for Claude, Grok Build, GitHub Copilot, Gemini, Codex, Hermes Agent, Veto, and more.

## License

[Apache 2.0](https://github.com/pbakaus/impeccable/blob/main/LICENSE)
