#!/usr/bin/env node
/**
 * Production Pro rules gate (fail-closed, read-only).
 *
 * Refuses to publish `impeccable` to npm unless production Pro rules exist in
 * the production Pro bucket for the exact engine version the package ships.
 *
 * Queries the read-only production availability endpoint:
 *   GET https://api.impeccable.style/cli/v1/releases/<engine>
 *
 * Expects HTTP 200 with:
 *   { "engine": "<engine>", "ready": true, "targets": ["darwin-arm64", "darwin-x64", "linux-x64", "linux-arm64", "windows-x64"] }
 *
 * Fails closed with one plain line on 404, missing targets, non-200 status,
 * redirects, malformed JSON, timeouts, or network errors. There is no bypass flag.
 *
 * Usage:
 *   node scripts/check-pro-rules.mjs [--engine X.Y.Z] [--root <dir>] [--json]
 */
import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { ENGINE_TARGETS, readEngineVersion } from './fetch-engine.mjs';

const ROOT = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');
export const DEFAULT_PRO_RULES_BASE = 'https://api.impeccable.style';
const ENGINE_SEMVER = /^(0|[1-9]\d*)\.(0|[1-9]\d*)\.(0|[1-9]\d*)(?:-[0-9A-Za-z-]+(?:\.[0-9A-Za-z-]+)*)?$/;
const TARGET_NAME = /^[a-z0-9]+-[a-z0-9]+$/;

function singleLine(text) {
  return String(text ?? '').replace(/[\r\n]+/g, ' ').replace(/\s+/g, ' ').trim();
}

export function validateEngineVersion(version) {
  const value = String(version ?? '').trim();
  if (!value || value.length > 64 || !ENGINE_SEMVER.test(value)) {
    throw new Error(`Refusing to publish impeccable: invalid engine version ${JSON.stringify(value)}.`);
  }
  return value;
}

/**
 * Resolve the engine version from `--engine` or `ENGINE_VERSION`, and confirm
 * any `@impeccable/cli-*` optionalDependencies in `package.json` agree with it.
 */
export function resolveEngineVersion({ engine, root = ROOT } = {}) {
  let version;
  if (engine !== undefined) {
    version = validateEngineVersion(engine);
  } else {
    try {
      version = validateEngineVersion(readEngineVersion(root));
    } catch (err) {
      if (err.message.startsWith('Refusing to publish impeccable:')) throw err;
      throw new Error(`Refusing to publish impeccable: could not read ENGINE_VERSION (${singleLine(err.message)}).`);
    }
  }

  const pkgPath = path.join(root, 'package.json');
  if (engine === undefined && fs.existsSync(pkgPath)) {
    let pkg;
    try {
      pkg = JSON.parse(fs.readFileSync(pkgPath, 'utf8'));
    } catch (err) {
      throw new Error(`Refusing to publish impeccable: could not read package.json (${singleLine(err.message)}).`);
    }
    const mismatched = [];
    for (const [name, pinned] of Object.entries(pkg.optionalDependencies ?? {})) {
      if (name.startsWith('@impeccable/cli-') && pinned !== version) {
        mismatched.push(`${name}@${pinned}`);
      }
    }
    if (mismatched.length > 0) {
      throw new Error(
        `Refusing to publish impeccable: package.json pins ${mismatched.join(', ')} but ENGINE_VERSION is ${version}.`
      );
    }
  }

  return version;
}

/**
 * Resolve the probe base URL for CLI runs. Production is hardcoded; an env
 * override is accepted only for loopback test servers (`127.0.0.1`/`localhost`).
 */
export function resolveCliBase(env = process.env) {
  const raw = env.IMPECCABLE_PRO_RULES_URL;
  if (!raw) return DEFAULT_PRO_RULES_BASE;
  let parsed;
  try {
    parsed = new URL(raw);
  } catch {
    throw new Error('Refusing to publish impeccable: IMPECCABLE_PRO_RULES_URL is not a valid URL.');
  }
  const loopback = parsed.protocol === 'http:' && (parsed.hostname === '127.0.0.1' || parsed.hostname === 'localhost');
  if (!loopback || parsed.username || parsed.password || parsed.search || parsed.hash) {
    throw new Error('Refusing to publish impeccable: IMPECCABLE_PRO_RULES_URL may only point to a local loopback test server.');
  }
  return parsed.origin;
}

function normalizeBase(base) {
  let parsed;
  try {
    parsed = new URL(base);
  } catch {
    throw new Error('Refusing to publish impeccable: invalid Pro rules check URL.');
  }
  const isLoopback = parsed.protocol === 'http:' && (parsed.hostname === '127.0.0.1' || parsed.hostname === 'localhost');
  if ((parsed.protocol !== 'https:' && !isLoopback) || parsed.username || parsed.password || parsed.search || parsed.hash) {
    throw new Error('Refusing to publish impeccable: Pro rules check URL must use HTTPS.');
  }
  return `${parsed.origin}${parsed.pathname.replace(/\/$/, '')}`;
}

async function readJsonWithSignal(res, signal) {
  if (signal?.aborted) throw signal.reason ?? new Error('request timed out');
  return new Promise((resolve, reject) => {
    const onAbort = () => reject(signal.reason ?? new Error('request timed out'));
    signal?.addEventListener('abort', onAbort, { once: true });
    Promise.resolve()
      .then(() => res.json())
      .then(
        (val) => { signal?.removeEventListener('abort', onAbort); resolve(val); },
        (err) => { signal?.removeEventListener('abort', onAbort); reject(err); },
      );
  });
}

/**
 * Check whether production Pro rules exist for `version` across all five targets.
 * Returns `{ ok, version, targets?, missing?, status?, message }`. Never throws on
 * HTTP/network/payload failure; always returns `{ ok: false, message }` with one plain line.
 */
export async function checkProRules({
  version,
  root = ROOT,
  base = DEFAULT_PRO_RULES_BASE,
  fetchImpl = fetch,
  timeoutMs = 15_000,
} = {}) {
  let engine;
  let endpoint;
  try {
    engine = resolveEngineVersion({ engine: version, root });
    endpoint = `${normalizeBase(base)}/cli/v1/releases/${encodeURIComponent(engine)}`;
  } catch (err) {
    return { ok: false, version: String(version ?? ''), message: singleLine(err.message) };
  }

  const controller = new AbortController();
  const timer = setTimeout(() => {
    const err = new Error(`timed out after ${timeoutMs}ms`);
    err.name = 'TimeoutError';
    controller.abort(err);
  }, Math.max(1, timeoutMs));

  try {
    let res;
    try {
      res = await fetchImpl(endpoint, {
        method: 'GET',
        redirect: 'error',
        signal: controller.signal,
        headers: {
          accept: 'application/json',
          'cache-control': 'no-cache',
          'user-agent': 'impeccable-release',
        },
      });
    } catch (err) {
      const reason = err?.name === 'TimeoutError' ? `timed out after ${timeoutMs}ms` : singleLine(err?.message || 'network error');
      return {
        ok: false,
        version: engine,
        message: `Refusing to publish impeccable: could not verify production Pro rules for engine ${engine} (${reason}).`,
      };
    }

    if (res.status === 404) {
      let doc = null;
      try {
        doc = await readJsonWithSignal(res, controller.signal);
      } catch {
        // Non-JSON 404 means the route is absent or the service is not serving it yet.
      }
      if (doc && typeof doc === 'object' && !Array.isArray(doc) && doc.ready === false && doc.engine === engine) {
        const missing = Array.isArray(doc.missing)
          ? doc.missing.filter((t) => typeof t === 'string' && TARGET_NAME.test(t)).slice(0, 10)
          : [];
        const suffix = missing.length > 0 ? ` (missing: ${missing.join(', ')})` : '';
        return {
          ok: false,
          version: engine,
          status: 404,
          missing,
          message: `Refusing to publish impeccable: production Pro rules for engine ${engine} are not published yet${suffix}.`,
        };
      }
      return {
        ok: false,
        version: engine,
        status: 404,
        message: `Refusing to publish impeccable: production Pro rules check endpoint is unavailable for engine ${engine} (HTTP 404).`,
      };
    }

    if (res.status !== 200) {
      await res.body?.cancel?.().catch(() => {});
      return {
        ok: false,
        version: engine,
        status: res.status,
        message: `Refusing to publish impeccable: production Pro rules check for engine ${engine} answered HTTP ${res.status}.`,
      };
    }

    let doc;
    try {
      doc = await readJsonWithSignal(res, controller.signal);
    } catch {
      return {
        ok: false,
        version: engine,
        status: 200,
        message: `Refusing to publish impeccable: production Pro rules check for engine ${engine} returned invalid JSON.`,
      };
    }

    if (!doc || typeof doc !== 'object' || Array.isArray(doc) || doc.ready !== true || doc.engine !== engine || !Array.isArray(doc.targets)) {
      return {
        ok: false,
        version: engine,
        status: 200,
        message: `Refusing to publish impeccable: production Pro rules check for engine ${engine} returned an unexpected response.`,
      };
    }

    const present = new Set(doc.targets.filter((t) => typeof t === 'string'));
    const missing = ENGINE_TARGETS.filter((t) => !present.has(t));
    if (missing.length > 0) {
      return {
        ok: false,
        version: engine,
        status: 200,
        missing,
        message: `Refusing to publish impeccable: production Pro rules for engine ${engine} are incomplete (missing: ${missing.join(', ')}).`,
      };
    }

    return {
      ok: true,
      version: engine,
      targets: [...ENGINE_TARGETS],
      message: `Production Pro rules for engine ${engine} are published (${ENGINE_TARGETS.length} targets).`,
    };
  } finally {
    clearTimeout(timer);
  }
}

async function main(argv) {
  let engine;
  let root = ROOT;
  let json = false;
  for (let i = 0; i < argv.length; i++) {
    const arg = argv[i];
    if (arg === '--engine') {
      engine = argv[++i];
      if (!engine) throw new Error('Refusing to publish impeccable: --engine requires a version.');
    } else if (arg === '--root') {
      root = path.resolve(argv[++i] ?? '');
    } else if (arg === '--json') {
      json = true;
    } else {
      throw new Error(`Refusing to publish impeccable: unknown option ${arg}.`);
    }
  }
  const base = resolveCliBase(process.env);
  const result = await checkProRules({ version: engine, root, base });
  if (json) {
    console.log(JSON.stringify(result, null, 2));
  } else if (result.ok) {
    console.log(`✓ ${result.message}`);
  } else {
    console.error(result.message);
  }
  process.exitCode = result.ok ? 0 : 1;
}

if (process.argv[1] && path.resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  main(process.argv.slice(2)).catch((err) => {
    console.error(singleLine(err.message));
    process.exitCode = 1;
  });
}
