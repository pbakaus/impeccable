One-time live-mode project setup. Loaded from [live.md](live.md) only when boot reports `config_missing` or `config_invalid`, when `configDrift` needs handling, or when the config lacks `cspChecked`.

## Write the config

Create `.impeccable/live/config.json` (or the `path` boot reported):

```json
{
  "files": ["<path-or-glob>", "<path-or-glob>", ...],
  "exclude": ["<optional-glob>", ...],
  "insertBefore": "</body>",
  "commentSyntax": "html",
  "cspChecked": true
}
```

`files` lists literal paths or globs for the HTML files the browser actually loads (tracked or generated; `live-wrap` guards generated files separately). `exclude` (optional) omits matches such as email templates or fixtures. `cspChecked` records that CSP detection ran. Hard-excluded paths (`**/node_modules/**`, `**/.git/**`) cannot be overridden. Glob syntax uses project-root-relative forward slashes (`**` any segments, `*` within a segment, `?` one char).

| Framework | `files` | `insertBefore` | `commentSyntax` |
|-----------|---------|----------------|-----------------|
| SPA with single shell (Vite / React / Plain HTML) | `["index.html"]` | `</body>` | `html` |
| Next.js (App Router) | `["app/layout.tsx"]` | `</body>` | `jsx` |
| Next.js (Pages) | `["pages/_document.tsx"]` | `</body>` | `jsx` |
| Nuxt | `["app.vue"]` | `</body>` | `html` |
| Svelte / SvelteKit | `["src/app.html"]` | `</body>` | `html` |
| TanStack Router (SPA, Vite) | `["index.html"]` | `</body>` | `html` |
| TanStack Start (SSR) | `["src/routes/__root.tsx"]` | `<Scripts` | `jsx` |
| Astro | `[" <root layout .astro>"]` | `</body>` | `html` |
| Multi-page (separate HTML per route) | `["public/**/*.html"]` glob over the served dir | `</body>` | `html` |

Pick an anchor present in every matched file (`</body>` or `insertAfter`). Prefer globs for multi-page sites. For generated pages, re-run `impeccable live` after rebuilds (accept persists to true source via fallback).

**Framework adapters (auto-detected).** Every inject journals into `.impeccable/live/inject-journal.json` so subsequent inject or remove calls heal stale artifacts. For SSR shells (SvelteKit, Nuxt, TanStack Start), `impeccable live-inject` routes automatically to a dev-only adapter (`+layout.svelte` root component, `.client.ts` plugin, or `ImpeccableLiveRoot` in `__root`); `files` stays as a detection and CSP hint. Plain TanStack Router SPAs use the standard Vite path.

## Config drift

Every boot scans common page roots (`public/`, `src/`, `app/`, `pages/`) for uncovered HTML files and reports them in `configDrift.orphans` (`null` when clean). Tell the user once per session and offer to add them or switch `files` to a glob; never auto-edit the config.

## CSP detection (first-time only)

Keep every CSP allowance development-only; never alter a deployed production CSP for localhost (see [live.md](live.md) for production inspection). Skip this section when `config.cspChecked === true`.

```bash
workspace/custom-skills/impeccable/scripts/impeccable detect-csp
```

Output `{ shape, signals }` names the patch mechanism:
- `null`: no CSP; write the config with `cspChecked: true` and stop.
- `append-arrays`: structured directive arrays (monorepo `additionalScriptSrc`/`additionalConnectSrc`, SvelteKit `kit.csp.directives`, Nuxt `nuxt-security`).
- `append-string`: literal CSP string (inline `next.config.*` `headers()`, Nuxt `routeRules`).
- `middleware` / `meta-tag`: not auto-patched; show detected files, ask the user to allow `http://localhost:8400` in `script-src` and `connect-src` manually, then set `cspChecked: true`.

### Consent prompt (use this phrasing)

> **CSP patch needed.** I detected a Content Security Policy in your project that blocks `http://localhost:8400`: the live picker won't load without an allowance. Here's the change I'd make:
>
> ```diff
> [file: <patchTarget>]
> [exact diff, 2-5 lines]
> ```
>
> It's guarded by `NODE_ENV === "development"` so the extra entry only appears in dev and never reaches production. You can remove it any time by reverting this file. Apply? [y/n]

On "no": skip patching, note that live needs a manual allowance, and still write `cspChecked: true`. On "yes": apply the matching patch below, then write `cspChecked: true`. If the first boot later binds a `serverPort` other than 8400, add that port to the same dev allowance before picking.

### append-arrays

Declare near the top of the CSP config file and spread `...__impeccableLiveDev` into `script-src` and `connect-src` (if `__impeccableLiveDev` already exists, just set `cspChecked: true`):

```ts
// Dev-only allowance so impeccable live mode can load. Guarded by NODE_ENV.
const __impeccableLiveDev =
  process.env.NODE_ENV === "development" ? ["http://localhost:8400"] : [];
```

Targets: Next.js monorepo app `next.config.*` (`additionalScriptSrc` / `additionalConnectSrc`, never the shared helper), SvelteKit `svelte.config.js` (`kit.csp.directives['script-src']` / `['connect-src']`), and Nuxt `nuxt.config.*` (`security.headers.contentSecurityPolicy['script-src']` / `['connect-src']`).

### append-string

Declare the dev-only string and interpolate it into both directives (convert literals to template strings):

```ts
// Dev-only allowance so impeccable live mode can load.
const __impeccableLiveDev =
  process.env.NODE_ENV === "development" ? " http://localhost:8400" : "";
```

- `script-src 'self' 'unsafe-inline'` becomes `` `script-src 'self' 'unsafe-inline'${__impeccableLiveDev}` ``
- `connect-src 'self'` becomes `` `connect-src 'self'${__impeccableLiveDev}` ``

Targets: Next.js inline `headers()` in `next.config.*`, and Nuxt `routeRules['/**'].headers['Content-Security-Policy']` in `nuxt.config.*`.

## Troubleshooting

If the user declined the CSP patch and later reports live failing, delete `cspChecked` from `.impeccable/live/config.json` and re-run `impeccable live` to prompt again.

After setup, re-run `impeccable live`.
