#!/usr/bin/env node
/**
 * Deterministic single-version release bumper & bookkeeping exporter (REN-5054).
 *
 * Updates the exact tracked version files for an Impeccable release (`4.14.0+`)
 * and exports the verified bookkeeping diff (the version files, Cargo.lock, and
 * GENERATED_PATHS) as a self-contained JSON manifest so the approved `publish`
 * job can commit it atomically to `release/skill-X.Y.Z` without trusting any
 * other path.
 *
 *   node scripts/release-bump.mjs bump --version X.Y.Z [--cargo-lock] [--root <dir>]
 *   node scripts/release-bump.mjs export-bookkeeping --version X.Y.Z --out <file> [--root <dir>]
 */

import { execFileSync } from 'node:child_process';
import fs from 'node:fs';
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

/** Read GENERATED_PATHS from .github/workflows/sync-generated-output.yml. */
export function readGeneratedPaths(root) {
  const text = fs.readFileSync(path.join(root, '.github/workflows/sync-generated-output.yml'), 'utf8');
  const m = text.match(/GENERATED_PATHS:\s*>-\n((?:\s{4,}\S.*\n)+)/);
  if (!m) throw new Error('could not read GENERATED_PATHS from sync-generated-output.yml');
  return m[1].split('\n').map((l) => l.trim()).filter(Boolean);
}

/** True iff `file` is one of the version bump files or under a generated output directory. */
export function isAllowedBookkeepingPath(file, generated) {
  if (!file || file.includes('..') || path.isAbsolute(file) || file.includes('\\')) return false;
  if (BUMP_FILE_SET.has(file)) return true;
  return generated.some((g) => file === g || file.startsWith(`${g}/`));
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
 * Bump all single-version release files in `root` to `version`.
 * Optionally refreshes `Cargo.lock` offline (`cargo update -w --offline`) and
 * verifies `--locked` metadata passes.
 */
export function bumpVersions(root, version, { cargoLock = false, cargo = 'cargo' } = {}) {
  if (!VERSION_RE.test(version ?? '')) throw new Error(`invalid version: ${version}`);
  const updated = [];

  fs.writeFileSync(path.join(root, 'ENGINE_VERSION'), `${version}\n`);
  updated.push('ENGINE_VERSION');

  const skillVerPath = path.join(root, 'skill/scripts/VERSION');
  if (fs.existsSync(skillVerPath)) {
    fs.writeFileSync(skillVerPath, `${version}\n`);
    updated.push('skill/scripts/VERSION');
  }

  const cargoTomlPath = path.join(root, 'Cargo.toml');
  if (fs.existsSync(cargoTomlPath)) {
    const nextToml = bumpCargoToml(fs.readFileSync(cargoTomlPath, 'utf8'), version);
    fs.writeFileSync(cargoTomlPath, nextToml);
    updated.push('Cargo.toml');
  }

  const pkgPath = path.join(root, 'package.json');
  const pkg = JSON.parse(fs.readFileSync(pkgPath, 'utf8'));
  pkg.version = version;
  if (pkg.optionalDependencies && typeof pkg.optionalDependencies === 'object') {
    for (const name of Object.keys(pkg.optionalDependencies)) {
      if (name.startsWith('@impeccable/cli-')) pkg.optionalDependencies[name] = version;
    }
  }
  if (pkg.publishConfig?.tag === 'beta') delete pkg.publishConfig;
  fs.writeFileSync(pkgPath, `${JSON.stringify(pkg, null, 2)}\n`);
  updated.push('package.json');

  const pluginPath = path.join(root, '.claude-plugin/plugin.json');
  const plugin = JSON.parse(fs.readFileSync(pluginPath, 'utf8'));
  plugin.version = version;
  fs.writeFileSync(pluginPath, `${JSON.stringify(plugin, null, 2)}\n`);
  updated.push('.claude-plugin/plugin.json');

  const marketplacePath = path.join(root, '.claude-plugin/marketplace.json');
  const marketplace = JSON.parse(fs.readFileSync(marketplacePath, 'utf8'));
  if (!Array.isArray(marketplace.plugins) || !marketplace.plugins[0]) {
    throw new Error('.claude-plugin/marketplace.json has no plugins[0] entry');
  }
  marketplace.plugins[0].version = version;
  fs.writeFileSync(marketplacePath, `${JSON.stringify(marketplace, null, 2)}\n`);
  updated.push('.claude-plugin/marketplace.json');

  if (cargoLock && fs.existsSync(cargoTomlPath)) {
    execFileSync(cargo, ['update', '-w', '--offline'], { cwd: root, stdio: ['ignore', 'pipe', 'pipe'], encoding: 'utf8' });
    execFileSync(cargo, ['metadata', '--locked', '--format-version', '1'], { cwd: root, stdio: ['ignore', 'ignore', 'pipe'], encoding: 'utf8' });
    updated.push('Cargo.lock');
  }

  return updated;
}

function git(root, args) {
  return execFileSync('git', args, { cwd: root, encoding: 'utf8', stdio: ['ignore', 'pipe', 'pipe'] });
}

/**
 * Collect every modified, added, or deleted file in `root` relative to HEAD,
 * asserting every path is an allowed bookkeeping file (version bump files,
 * Cargo.lock, or GENERATED_PATHS). Fails closed on any unexpected path or symlink.
 */
export function exportBookkeeping(root, { version, generated = readGeneratedPaths(root) } = {}) {
  if (!VERSION_RE.test(version ?? '')) throw new Error(`invalid version: ${version}`);
  const baseSha = git(root, ['rev-parse', 'HEAD']).trim();
  const statusOut = git(root, ['status', '--porcelain=v1', '-z', '-uall']);
  const tokens = statusOut.split('\0').filter((t) => t.length > 0);
  const paths = new Set();
  for (let i = 0; i < tokens.length; i++) {
    const token = tokens[i];
    const code = token.slice(0, 2);
    const file = token.slice(3);
    paths.add(file);
    if (code.includes('R') || code.includes('C')) {
      i += 1; // skip original path token
      if (tokens[i]) paths.add(tokens[i]);
    }
  }
  const sorted = [...paths].sort();
  const disallowed = sorted.filter((file) => !isAllowedBookkeepingPath(file, generated));
  if (disallowed.length) {
    throw new Error(`refusing to export non-bookkeeping changes: ${disallowed.slice(0, 10).join(', ')}`);
  }

  const entries = [];
  for (const file of sorted) {
    const abs = path.join(root, file);
    if (!fs.existsSync(abs)) {
      entries.push({ path: file, deleted: true });
      continue;
    }
    const stat = fs.lstatSync(abs);
    if (stat.isSymbolicLink() || !stat.isFile()) {
      throw new Error(`refusing non-regular file in bookkeeping manifest: ${file}`);
    }
    const mode = (stat.mode & 0o111) !== 0 ? '100755' : '100644';
    entries.push({
      path: file,
      mode,
      contentBase64: fs.readFileSync(abs).toString('base64'),
    });
  }
  return { schema: 1, version, baseSha, entries };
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
  } else {
    throw new Error('usage: release-bump.mjs <bump|export-bookkeeping> --version X.Y.Z …');
  }
}

if (process.argv[1] && path.resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  main(process.argv.slice(2)).catch((error) => {
    console.error(`✗ ${error.message}`);
    process.exit(1);
  });
}
