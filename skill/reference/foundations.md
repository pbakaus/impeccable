# /impeccable foundations

Walk the user through the foundations every shipped project needs, fixing one at a time. This is a roadmap, not a design task: redesign nothing.

## Without an argument: the roadmap

```bash
{{scripts_path}}/impeccable foundations
```

Pass a path for one monorepo app. It scans project files, runs the design detector, checks root `package.json` against npm, and probes the deployed site for HTTPS, headers, email DNS, and `security.txt` (cached daily). Output prints a count, **Next up** with why it matters, and all items (`✓` passing, `✗` failing, `·` unchecked due to network or missing evidence).

Relay the count and Next up in two or three sentences and offer to fix it now; list remaining `✗` items on one line by name, skipping `·` unless asked. Stop if it prints `Nothing to check yet`. On `secrets-out-of-repo`, the output names file and line: never print, copy, or quote any secret value.

## With an id: fix that one item

`/impeccable foundations <id>` fixes one item. Read its definition below, make the smallest idiomatic change in the project's stack, then run `{{scripts_path}}/impeccable foundations --json --recheck` and verify `items["<id>"]` is `"checked"`. If checked, confirm in one line and name the new Next up; if `"failing"`, fix what remains without stubbing. If `<id>` is absent from `items` (non-npm dependency, unreachable site, or regex-only contrast check), verify the definition manually and report what you checked without claiming the CLI verified it.

Ask before anything needing the user (accounts, keys, legal wording, product decisions); write placeholders only with consent and cite exact lines. Site checks apply once deployed, resolving the first of `package.json` `homepage`, `CNAME`, Astro `site`, Next `metadataBase`, `Sitemap:` in `robots.txt`, or canonical/`og:url` (add `homepage` once the user supplies the URL).

## What "done" means

Web items (`app-icons`, `not-found-page`, `social-previews`, `legal-pages`, `error-tracking`) require a web UI (server frameworks need templates or served pages; API-only servers and Rails `config.api_only = true` skip them).

- **secrets-out-of-repo**: no tracked file contains private keys or known key formats (public Firebase client config is fine). Tracked env files fail on real values under `_`-separated secret segments (`KEY`, `SECRET`, `TOKEN`, `PASSWORD`, `PASSWD`, `PWD`, `CREDENTIAL`, `PRIVATE`) or URLs with passwords (public-prefixed names, variable refs, placeholders, passwordless DSNs/URLs, and example/sample/template env files are exempt). Move secrets to an untracked env file or host secret store, advise rotating exposed keys, and never echo the value.
- **readable-contrast**: zero `low-contrast` findings in `{{scripts_path}}/impeccable detect --json .`; fix at the shared token or style (skips scripted/external-stylesheet pages or oversized repos).
- **no-generic-ai-patterns**: zero generic-AI findings from `{{scripts_path}}/impeccable detect --json .`, fixed in the project's PRODUCT.md / DESIGN.md language.
- **not-found-page**: framework-native 404 linking home in product voice: Next `app/not-found.tsx` or `pages/404`, SvelteKit `src/routes/+error.svelte`, Nuxt `error.vue`, Astro/Gatsby `src/pages/404`, Remix/React Router `ErrorBoundary` in `app/root` or `$.tsx` splat, client SPA catch-all `path="*"`, static/Hugo/Jekyll `404.html`.
- **app-icons**: favicon plus large app icon image files in public folders (`public/icons/`, `static/icons/`, `public/images/`) or local images linked via `rel="icon"`, `rel="apple-touch-icon"`, or a web manifest (components do not count; ask for a logo rather than inventing a brand mark).
- **social-previews**: share image (aim for 1200×630) in `og:image`, `twitter:image`, framework metadata (Nuxt `ogImage`, Next `generateMetadata` `openGraph.images`), or an `opengraph-image` file (`twitter:card` alone and comments do not count).
- **legal-pages**: `privacy` and `terms` (or `tos`) routes/files linked from the footer; draft only if asked, labeled as drafts, never legal advice.
- **readme-runs**: non-notes repos include install and run commands in README code blocks/spans with every named package script present (scaffolding commands do not count).
- **ci-runs-tests**: non-notes repos run tests in CI on push or PR (missing CI, checkout/setup only, or purely install/build/lint/format/typecheck/deploy/echo fails; unclassified commands stay unchecked).
- **design-tokens**: a project color custom property defined and consumed via `var()`, or a recognized tokens/theme file (unused or third-party vars do not count).
- **reduced-motion**: active reduced-motion guard for CSS animations/transitions, Web Animations, Svelte directives, Motion components, or Tailwind `animate-*` (commented guards fail).
- **real-packages**: every direct npm dependency exists under that exact name (fix invented names; declare private registries in `.npmrc`).
- **dependency-scanning**: Dependabot (`.github/dependabot.yml`) or Renovate configured for the project's package managers.
- **error-tracking**: SDK (Sentry, Bugsnag, Rollbar, Honeybadger, Highlight, LogRocket, Datadog RUM) installed and initialized at app entry reading DSN from env.
- **reversible-migrations**: every migration has a runnable down step (knex/Sequelize/TypeORM/umzug export `down`, Rails `def change`/`def down`, Laravel `down()`, golang-migrate paired `.down.sql`, dbmate/goose non-empty down section).
- **no-giant-files**: no hand-written source file exceeds 1,000 lines; split along seams without changing behavior.
- **current-dependencies**: no direct npm dependency range is over one major behind latest (0.x: one minor); upgrade one at a time and test each.
- **infrastructure-as-code**: hosting config lives in the repo (`wrangler.toml`, `vercel.json`, `Dockerfile`, Terraform, etc.; Expo needs `eas.json`; libraries skip when no hosting config exists; notes-only repos skip).
- **https-enforced**: `http://` redirects to `https://` on the same host (or www twin) with `Strict-Transport-Security` `max-age` >= 15552000.
- **certificate-renews**: TLS certificate has >= 14 days remaining.
- **security-headers**: home page sends `X-Content-Type-Options: nosniff`, `Referrer-Policy`, and `X-Frame-Options` or CSP `frame-ancestors`.
- **email-authentication**: domain publishes SPF (`v=spf1`) and DMARC (`_dmarc` `v=DMARC1`); draft DNS records from the user's mail senders (`p=none` first).
- **security-txt**: `/.well-known/security.txt` is plain text with a `Contact:` line (ask which address).
