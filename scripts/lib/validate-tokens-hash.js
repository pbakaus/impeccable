/**
 * Guard against hand edits to generated design-token copies.
 *
 * `ui/component-review/vendor/kinpaku-tokens.css` is a generated copy whose
 * first line carries `tokens-hash: <16 hex>` covering the rest of the file.
 * `ui/component-review/vendor/kit-css.ts` embeds that file verbatim for
 * bundlers and Vite hosts. Any hand edit breaks the hash or leaves `kit-css.ts`
 * stale, so `bun run build` fails loudly.
 *
 * Pure filesystem-in, data-out collector for direct unit testing; `scripts/build.js`
 * owns console reporting and the exit code.
 */
import crypto from 'crypto';
import fs from 'fs';
import path from 'path';

export const TOKENS_CSS_REL = 'ui/component-review/vendor/kinpaku-tokens.css';
export const KIT_CSS_TS_REL = 'ui/component-review/vendor/kit-css.ts';

/**
 * Compute the 16-hex-character SHA-256 hash of a generated token file's body
 * (everything after the first newline).
 */
export function hashTokensBody(body) {
  return crypto.createHash('sha256').update(body).digest('hex').slice(0, 16);
}

/**
 * Validate a single token stylesheet's `tokens-hash:` header against its body.
 *
 * @returns {{ hash: string } | { error: string }}
 */
export function checkTokensHashText(text) {
  const normalized = String(text).replace(/\r\n/g, '\n');
  const end = normalized.indexOf('\n');
  if (end < 0) {
    return { error: 'missing tokens-hash header line' };
  }
  const named = /tokens-hash:\s*([0-9a-f]{16})/.exec(normalized.slice(0, end))?.[1];
  const actual = hashTokensBody(normalized.slice(end + 1));
  if (!named) {
    return { error: `missing tokens-hash header (body hashes to ${actual})` };
  }
  if (named !== actual) {
    return {
      error: `was edited by hand (header says ${named}, body hashes to ${actual}); change values at the token source and re-copy`,
    };
  }
  return { hash: actual };
}

/**
 * Collect findings for the vendored design-token stylesheet and its generated
 * TypeScript module wrapper.
 */
export function collectTokensHashFindings(rootDir) {
  const findings = [];
  const cssPath = path.join(rootDir, TOKENS_CSS_REL);
  let cssRaw;
  try {
    cssRaw = fs.readFileSync(cssPath, 'utf-8');
  } catch (err) {
    findings.push({
      relPath: TOKENS_CSS_REL,
      reason: `could not read file (${err.code || err.message})`,
    });
    return { hash: null, findings };
  }

  const checked = checkTokensHashText(cssRaw);
  if ('error' in checked) {
    findings.push({ relPath: TOKENS_CSS_REL, reason: checked.error });
    return { hash: null, findings };
  }

  const tsPath = path.join(rootDir, KIT_CSS_TS_REL);
  if (fs.existsSync(tsPath)) {
    try {
      const tsRaw = fs.readFileSync(tsPath, 'utf-8');
      const expectedLine = `export const tokens = ${JSON.stringify(cssRaw)};`;
      if (!tsRaw.includes(expectedLine)) {
        findings.push({
          relPath: KIT_CSS_TS_REL,
          reason: 'embedded tokens string disagrees with kinpaku-tokens.css; run `node scripts/lib/kit-css-module.mjs`',
        });
      }
    } catch (err) {
      findings.push({
        relPath: KIT_CSS_TS_REL,
        reason: `could not read file (${err.code || err.message})`,
      });
    }
  }

  return { hash: checked.hash, findings };
}
