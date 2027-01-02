#!/usr/bin/env node
/**
 * Deterministic single-version release bumper & bookkeeping exporter.
 *
 * Updates the exact tracked version files for an Impeccable release (`4.14.0+`)
 * purely and deterministically (zero network or Cargo cache required), and
 * exports the verified bookkeeping diff (the version files, Cargo.lock, and
 * GENERATED_PATHS) as a JSON manifest.
 *
 *   node scripts/release-bump.mjs bump --version X.Y.Z [--cargo-lock] [--root <dir>]
 *   node scripts/release-bump.mjs export-bookkeeping --version X.Y.Z --out <file> [--root <dir>]
 */

import { execFileSync } from 'node:child_process';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const VERSION_RE = /^\d+\.\d+\.\d+$/;

export const BUMP_FILES = [
  'ENGINE_VERSION',
  'skill/scripts/VERSION',
  'Cargo.toml',
  'Cargo.lock',
  'package.json',
  '.claude-plugin/plugin.json',
  '.claude-plugin/marketplace.json',
];

const BUMP_FILE_SET = new Set(BUMP_FILES);

/** Read GENERATED_PATHS from .github/workflows/sync-generated-output.yml (CRLF-safe). */
export function readGeneratedPaths(root) {
  const raw = fs.readFileSync(path.join(root, '.github/workflows/sync-generated-output.yml'), 'utf8');
  const text = raw.replace(/\r\n?/g, '\n');
  const m = text.match(/GENERATED_PATHS:\s*>-\n((?:\s{4,}\S.*\n?)+)/);
  if (!m) throw new Error('could not read GENERATED_PATHS from sync-generated-output.yml');
  return m[1].split('\n').map((l) => l.trim()).filter(Boolean);
}

/** True iff `file` is one of the version bump files or under a generated output directory. */
export function isAllowedBookkeepingPath(file, generated) {
  if (!file || file.includes('..') || path.isAbsolute(file) || file.includes('\\')) return false;
  if (BUMP_FILE_SET.has(file)) return true;
  return generated.some((g) => file === g || file.startsWith(`${g}/`));
}

/** Read `[workspace.package].version` from Cargo.toml. */
export function readCargoWorkspaceVersion(toml) {
  const normalized = toml.replace(/\r\n?/g, '\n');
  const sectionRe = /(^\[workspace\.package\]\n[\s\S]*?)(?=^\[|(?![\s\S]))/m;
  const match = normalized.match(sectionRe);
  if (!match) throw new Error('Cargo.toml has no [workspace.package] section');
  const vm = match[1].match(/^version\s*=\s*"([^"]+)"/m);
  if (!vm) throw new Error('Cargo.toml [workspace.package] has no version field');
  return vm[1];
}

/** Rewrite only the `[workspace.package]` version field in Cargo.toml. */
export function bumpCargoToml(toml, version) {
  if (!VERSION_RE.test(version ?? '')) throw new Error(`invalid version: ${version}`);
  const sectionRe = /(^\[workspace\.package\][\r\n]+[\s\S]*?)(?=^\[|(?![\s\S]))/m;
  const match = toml.match(sectionRe);
  if (!match) throw new Error('Cargo.toml has no [workspace.package] section');
  const versionRe = /^(version\s*=\s*")([^"]+)(")/m;
  if (!versionRe.test(match[1])) throw new Error('Cargo.toml [workspace.package] has no version field');
  const updatedSection = match[1].replace(versionRe, `$1${version}$3`);
  return toml.slice(0, match.index) + updatedSection + toml.slice(match.index + match[1].length);
}

/**
 * Pure deterministic Cargo.lock workspace version updater (zero network or
 * Cargo registry cache required). Updates ONLY `[[package]]` entries that have
 * no `source = ` field (workspace crates) whose version equals `oldVersion`.
 */
export function bumpCargoLock(lockText, oldVersion, newVersion) {
  if (!VERSION_RE.test(oldVersion ?? '')) throw new Error(`invalid old Cargo.lock version: ${oldVersion}`);
  if (!VERSION_RE.test(newVersion ?? '')) throw new Error(`invalid new Cargo.lock version: ${newVersion}`);
  const eol = lockText.includes('\r\n') ? '\r\n' : '\n';
  const normalized = lockText.replace(/\r\n/g, '\n');
  const marker = '\n[[package]]\n';
  const parts = normalized.split(marker);
  if (parts.length < 2) throw new Error('Cargo.lock has no [[package]] entries');

  let updatedCount = 0;
  for (let i = 1; i < parts.length; i++) {
    const block = parts[i];
    // External registry/git crates always declare a `source = ...` field;
    // workspace crates never do.
    if (/^source\s*=/m.test(block)) continue;
    const versionRe = /^(version\s*=\s*")([^"]+)(")/m;
    const m = block.match(versionRe);
    if (m && m[2] === oldVersion) {
      parts[i] = block.replace(versionRe, `$1${newVersion}$3`);
      updatedCount += 1;
    }
  }
  if (updatedCount === 0) {
    throw new Error(`Cargo.lock had no workspace [[package]] entries at version ${oldVersion}`);
  }
  const joined = parts.join(marker);
  return eol === '\r\n' ? joined.replace(/\n/g, '\r\n') : joined;
}

/** Deterministic version-only update for package.json. */
export function bumpPackageJson(text, version) {
  if (!VERSION_RE.test(version ?? '')) throw new Error(`invalid version: ${version}`);
  const pkg = JSON.parse(text);
  pkg.version = version;
  if (pkg.optionalDependencies && typeof pkg.optionalDependencies === 'object') {
    for (const name of Object.keys(pkg.optionalDependencies)) {
      if (name.startsWith('@impeccable/cli-')) pkg.optionalDependencies[name] = version;
    }
  }
  if (pkg.publishConfig?.tag === 'beta') delete pkg.publishConfig;
  return `${JSON.stringify(pkg, null, 2)}\n`;
}

/** Deterministic version-only update for .claude-plugin/plugin.json. */
export function bumpPluginJson(text, version) {
  if (!VERSION_RE.test(version ?? '')) throw new Error(`invalid version: ${version}`);
  const plugin = JSON.parse(text);
  plugin.version = version;
  return `${JSON.stringify(plugin, null, 2)}\n`;
}

/** Deterministic version-only update for .claude-plugin/marketplace.json. */
export function bumpMarketplaceJson(text, version) {
  if (!VERSION_RE.test(version ?? '')) throw new Error(`invalid version: ${version}`);
  const marketplace = JSON.parse(text);
  if (!Array.isArray(marketplace.plugins) || !marketplace.plugins[0]) {
    throw new Error('.claude-plugin/marketplace.json has no plugins[0] entry');
  }
  marketplace.plugins[0].version = version;
  return `${JSON.stringify(marketplace, null, 2)}\n`;
}

/**
 * Compute the exact expected post-bump contents for every BUMP_FILES entry
 * present in `baseTexts` (read from the trusted base commit). Used both to
 * bump cleanly and to independently verify bookkeeping manifests before any
 * App-authored commit.
 */
export function computeExpectedBumpFiles(baseTexts, version) {
  if (!VERSION_RE.test(version ?? '')) throw new Error(`invalid version: ${version}`);
  const out = {};
  if (typeof baseTexts.ENGINE_VERSION === 'string') {
    out.ENGINE_VERSION = `${version}\n`;
  }
  if (typeof baseTexts['skill/scripts/VERSION'] === 'string') {
    out['skill/scripts/VERSION'] = `${version}\n`;
  }
  let oldCargoVersion = null;
  if (typeof baseTexts['Cargo.toml'] === 'string') {
    oldCargoVersion = readCargoWorkspaceVersion(baseTexts['Cargo.toml']);
    out['Cargo.toml'] = bumpCargoToml(baseTexts['Cargo.toml'], version);
  }
  if (typeof baseTexts['Cargo.lock'] === 'string') {
    const oldVer = oldCargoVersion ?? baseTexts.ENGINE_VERSION?.trim();
    out['Cargo.lock'] = bumpCargoLock(baseTexts['Cargo.lock'], oldVer, version);
  }
  if (typeof baseTexts['package.json'] === 'string') {
    out['package.json'] = bumpPackageJson(baseTexts['package.json'], version);
  }
  if (typeof baseTexts['.claude-plugin/plugin.json'] === 'string') {
    out['.claude-plugin/plugin.json'] = bumpPluginJson(baseTexts['.claude-plugin/plugin.json'], version);
  }
  if (typeof baseTexts['.claude-plugin/marketplace.json'] === 'string') {
    out['.claude-plugin/marketplace.json'] = bumpMarketplaceJson(baseTexts['.claude-plugin/marketplace.json'], version);
  }
  return out;
}

/**
 * Bump all single-version release files in `root` to `version`.
 * Updates `Cargo.lock` purely (no Cargo cache or network needed) when
 * `cargoLock` is true (or whenever `Cargo.lock` exists and `cargoLock !== false`).
 */
export function bumpVersions(root, version, { cargoLock = false } = {}) {
  if (!VERSION_RE.test(version ?? '')) throw new Error(`invalid version: ${version}`);
  const baseTexts = {};
  for (const file of BUMP_FILES) {
    if (file === 'Cargo.lock' && !cargoLock) continue;
    const abs = path.join(root, file);
    if (fs.existsSync(abs)) baseTexts[file] = fs.readFileSync(abs, 'utf8');
  }
  const expected = computeExpectedBumpFiles(baseTexts, version);
  const updated = [];
  for (const file of BUMP_FILES) {
    if (!Object.hasOwn(expected, file)) continue;
    fs.writeFileSync(path.join(root, file), expected[file]);
    updated.push(file);
  }
  return updated;
}

function git(root, args, { env, encoding = 'utf8' } = {}) {
  return execFileSync('git', args, {
    cwd: root,
    encoding,
    env: env ? { ...process.env, ...env } : process.env,
    stdio: ['ignore', 'pipe', 'pipe'],
  });
}

/** Collect `100755` paths and executable `skill/scripts/*` basenames from git HEAD. */
function readExecutableHints(root) {
  const execPaths = new Set();
  const execScriptNames = new Set();
  const out = git(root, ['ls-tree', '-r', 'HEAD']);
  for (const line of out.split(/\r?\n/)) {
    if (!line.startsWith('100755 ')) continue;
    const tab = line.indexOf('\t');
    if (tab === -1) continue;
    const p = line.slice(tab + 1);
    execPaths.add(p);
    if (p.startsWith('skill/scripts/')) execScriptNames.add(p.slice('skill/scripts/'.length));
  }
  return { execPaths, execScriptNames };
}

/**
 * Collect every modified, added, or deleted file in `root` relative to HEAD,
 * asserting every path is an allowed bookkeeping file (version bump files,
 * Cargo.lock, or GENERATED_PATHS). Fails closed on any unexpected path or symlink.
 * Preserves POSIX `100755` executable modes even when run on Windows.
 */
export function exportBookkeeping(root, { version, generated = readGeneratedPaths(root) } = {}) {
  if (!VERSION_RE.test(version ?? '')) throw new Error(`invalid version: ${version}`);
  const baseSha = git(root, ['rev-parse', 'HEAD']).trim();
  const { execPaths, execScriptNames } = readExecutableHints(root);
  const statusOut = git(root, ['status', '--porcelain=v1', '-z', '-uall']);
  const tokens = statusOut.split('\0').filter((t) => t.length > 0);
  const paths = new Set();
  for (let i = 0; i < tokens.length; i++) {
    const token = tokens[i];
    const code = token.slice(0, 2);
    const file = token.slice(3).replace(/\\/g, '/');
    paths.add(file);
    if (code.includes('R') || code.includes('C')) {
      i += 1; // skip original path token
      if (tokens[i]) paths.add(tokens[i].replace(/\\/g, '/'));
    }
  }
  const sorted = [...paths].sort();
  const disallowed = sorted.filter((file) => !isAllowedBookkeepingPath(file, generated));
  if (disallowed.length) {
    throw new Error(`refusing to export non-bookkeeping changes: ${disallowed.slice(0, 10).join(', ')}`);
  }

  const entries = [];
  if (sorted.length === 0) {
    return { schema: 1, version, baseSha, entries };
  }
  // Reject symlinks or non-regular files up front before staging.
  for (const file of sorted) {
    const abs = path.join(root, file);
    if (!fs.existsSync(abs)) continue;
    const stat = fs.lstatSync(abs);
    if (stat.isSymbolicLink() || !stat.isFile()) {
      throw new Error(`refusing non-regular file in bookkeeping manifest: ${file}`);
    }
  }
  // Stage allowed paths into an isolated temporary Git index so Git applies
  // .gitattributes clean filters (e.g. normalizing *.cmd CRLF working-tree
  // files to canonical LF blobs in Git) and omits no-op working-tree noise.
  const tmpDir = fs.mkdtempSync(path.join(os.tmpdir(), 'impeccable-bookkeeping-idx-'));
  const indexFile = path.join(tmpDir, 'index');
  const idxEnv = { GIT_INDEX_FILE: indexFile };
  try {
    git(root, ['read-tree', 'HEAD'], { env: idxEnv });
    git(root, ['add', '-A', '--', ...sorted], { env: idxEnv });
    const diffOut = git(root, ['diff-index', '--cached', '--raw', '-z', '--no-renames', 'HEAD'], { env: idxEnv });
    const parts = diffOut.split('\0').filter((s) => s.length > 0);
    for (let i = 0; i + 1 < parts.length; i += 2) {
      const meta = parts[i].replace(/^:/, '').split(' ');
      const file = parts[i + 1].replace(/\\/g, '/');
      const [, newMode, , newOid, status] = meta;
      if (!isAllowedBookkeepingPath(file, generated)) {
        throw new Error(`refusing to export non-bookkeeping changes: ${file}`);
      }
      if (status === 'D') {
        entries.push({ path: file, deleted: true });
        continue;
      }
      const isExecHint = execPaths.has(file) || [...execScriptNames].some((name) => file.endsWith(`/scripts/${name}`));
      const mode = process.platform === 'win32'
        ? (isExecHint ? '100755' : '100644')
        : (newMode === '100755' ? '100755' : '100644');
      const blob = git(root, ['cat-file', 'blob', newOid], { env: idxEnv, encoding: null });
      entries.push({
        path: file,
        mode,
        contentBase64: blob.toString('base64'),
      });
    }
  } finally {
    fs.rmSync(tmpDir, { recursive: true, force: true });
  }
  entries.sort((a, b) => a.path.localeCompare(b.path));
  return { schema: 1, version, baseSha, entries };
}

const RESUME_CHECKSUM_COPY_RE = /^(?:skill|[^/]+(?:\/[^/]+)*\/impeccable)\/scripts\/engine-checksums\.txt$/;

/**
 * Resolves the target checkout for an auto-bump run when `resume=true` and no
 * explicit `branch` was passed. If `origin/<branch>` does not exist yet, the
 * run proceeds as a fresh auto-bump from `mainSha`. If it exists, verifies it
 * is unmerged, has 1–3 commits ahead of its merge-base with `mainSha`, and
 * changed only release bookkeeping files, then returns it for resume so
 * `tagsGate`, build jobs, and `publish` verify its existing release lineage.
 */
export function resolveAutoBumpResume(root, { branch, mainSha, remote = 'origin' } = {}) {
  const refuse = (detail) => ({ ok: false, detail });
  if (!branch || !/^release\/[A-Za-z0-9._-]+$/.test(branch)) {
    return refuse(`invalid release branch: ${branch ?? '(missing)'}`);
  }
  if (!/^[0-9a-f]{40}$/.test(mainSha ?? '')) {
    return refuse(`invalid main SHA: ${mainSha ?? '(missing)'}`);
  }
  let branchSha;
  try {
    branchSha = git(root, ['rev-parse', '-q', '--verify', `refs/remotes/${remote}/${branch}^{commit}`]).trim();
  } catch {
    return {
      ok: true,
      resumed: false,
      autoBump: true,
      targetRef: mainSha,
      expectedSha: mainSha,
      baseSha: mainSha,
      detail: `${remote}/${branch} does not exist yet; starting fresh auto-bump from ${mainSha.slice(0, 9)}`,
    };
  }
  let merged = false;
  try {
    git(root, ['merge-base', '--is-ancestor', branchSha, mainSha]);
    merged = true;
  } catch {}
  if (merged) {
    return refuse(`${remote}/${branch} (${branchSha.slice(0, 9)}) is already merged into ${mainSha.slice(0, 9)}; rerun the failed publish job instead of dispatching a new resume run`);
  }
  let base;
  try {
    base = git(root, ['merge-base', mainSha, branchSha]).trim();
  } catch {
    return refuse(`${remote}/${branch} (${branchSha.slice(0, 9)}) shares no common ancestor with ${mainSha.slice(0, 9)}`);
  }
  const count = Number(git(root, ['rev-list', '--count', `${base}..${branchSha}`]).trim());
  if (!Number.isInteger(count) || count < 1 || count > 3) {
    return refuse(`${remote}/${branch} (${branchSha.slice(0, 9)}) has ${count} commit(s) ahead of ${base.slice(0, 9)} (expected 1–3 release commits); inspect and pass branch explicitly`);
  }
  const changed = git(root, ['diff', '--name-only', '--no-renames', `${base}..${branchSha}`]).trim();
  const files = changed ? changed.split('\n').filter(Boolean) : [];
  const generated = readGeneratedPaths(root);
  const allowed = (file) => (
    isAllowedBookkeepingPath(file, generated)
    || RESUME_CHECKSUM_COPY_RE.test(file)
    || file === 'bun.lock'
  );
  const unexpected = files.filter((f) => !allowed(f));
  if (unexpected.length) {
    return refuse(`${remote}/${branch} changed non-bookkeeping file(s) since ${base.slice(0, 9)}: ${unexpected.join(', ')}`);
  }
  return {
    ok: true,
    resumed: true,
    autoBump: false,
    targetRef: branch,
    expectedSha: branchSha,
    baseSha: base,
    detail: `resuming ${remote}/${branch} at ${branchSha.slice(0, 9)} (${count} bookkeeping commit(s) ahead of ${base.slice(0, 9)})`,
  };
}

async function main(argv) {
  const [command, ...rest] = argv;
  const value = (name) => {
    const i = rest.indexOf(name);
    return i === -1 ? undefined : rest[i + 1];
  };
  const need = (name) => {
    const v = value(name);
    if (!v) throw new Error(`${command} needs ${name}`);
    return v;
  };
  const root = value('--root') ? path.resolve(value('--root')) : process.cwd();
  if (command === 'bump') {
    const version = need('--version');
    const updated = bumpVersions(root, version, { cargoLock: rest.includes('--cargo-lock') });
    console.log(`✓ bumped ${updated.length} file(s) to ${version}: ${updated.join(', ')}`);
  } else if (command === 'export-bookkeeping') {
    const version = need('--version');
    const out = path.resolve(need('--out'));
    const manifest = exportBookkeeping(root, { version });
    fs.mkdirSync(path.dirname(out), { recursive: true });
    fs.writeFileSync(out, `${JSON.stringify(manifest)}\n`);
    console.log(`✓ exported ${manifest.entries.length} bookkeeping file(s) for ${version} (${manifest.baseSha.slice(0, 7)})`);
  } else if (command === 'resolve-resume') {
    const branch = need('--branch');
    const mainSha = value('--main-sha') || git(root, ['rev-parse', 'HEAD']).trim();
    const resolved = resolveAutoBumpResume(root, { branch, mainSha });
    if (rest.includes('--json')) {
      console.log(JSON.stringify(resolved, null, 2));
    } else {
      console.log(`${resolved.ok ? '✓' : '✗'} resume: ${resolved.detail}`);
    }
    if (!resolved.ok) process.exit(1);
  } else {
    throw new Error('usage: release-bump.mjs <bump|export-bookkeeping|resolve-resume> …');
  }
}

if (process.argv[1] && path.resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  main(process.argv.slice(2)).catch((error) => {
    console.error(`✗ ${error.message}`);
    process.exit(1);
  });
}
