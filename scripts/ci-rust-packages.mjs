#!/usr/bin/env node
// Prints cargo package arguments. Run after checkout with fetch-depth: 0 and
// toolchain setup. Unknown events, failed diffs and empty selections safely
// test the whole workspace. No working-tree or untracked paths enter CI's diff.
import fs from 'node:fs';
import path from 'node:path';
import { execFileSync } from 'node:child_process';
import { fileURLToPath } from 'node:url';
import { selectCrates } from './lib/rust-test-selection.mjs';

export function packageArgs({ eventName, changed, packages, searchCrates }) {
  if (eventName !== 'pull_request' || changed === null ||
      changed.includes('.github/workflows/ci.yml') ||
      changed.includes('.config/nextest.toml')) return ['--workspace'];
  const { whole, selected } = selectCrates({ changed, packages, searchCrates });
  if (whole.length || !selected.size) return ['--workspace'];
  return [...selected.keys()].sort().flatMap((name) => {
    // These arguments also cross shell boundaries in the workflow.
    if (!/^[A-Za-z0-9_-]+$/.test(name)) throw new Error(`Invalid crate name: ${name}`);
    return ['-p', name];
  });
}

export function changedPaths({ eventName, baseRef, sha = 'HEAD', git }) {
  if (eventName !== 'pull_request' || !baseRef) return null;
  try {
    return git(['diff', '--name-only', '--no-renames', '-z', `origin/${baseRef}...${sha}`])
      .split('\0').filter(Boolean);
  } catch {
    return null;
  }
}

export function run({ env = process.env, cwd = process.cwd() } = {}) {
  const exec = (command, args) => execFileSync(command, args, {
    cwd, encoding: 'utf8', maxBuffer: 64 * 1024 * 1024,
  });
  const git = (args) => exec('git', args);
  const eventName = env.GITHUB_EVENT_NAME;
  const changed = changedPaths({ eventName, baseRef: env.GITHUB_BASE_REF, sha: env.GITHUB_SHA, git });
  let packages = [];
  if (changed !== null) {
    const metadata = JSON.parse(exec('cargo', ['metadata', '--locked', '--format-version', '1', '--no-deps']));
    packages = metadata.packages.filter((p) => metadata.workspace_members.includes(p.id)).map((p) => ({
      name: p.name,
      dir: path.relative(cwd, path.dirname(p.manifest_path)).split(path.sep).join('/'),
      deps: p.dependencies.filter((d) => d.path).map((d) => d.name),
    }));
  }
  const searchCrates = (terms) => {
    try {
      return git(['grep', '-l', '-z', '-F', ...terms.flatMap((t) => ['-e', t]), '--', 'crates'])
        .split('\0').filter(Boolean);
    } catch (error) {
      if (error.status === 1) return [];
      throw error;
    }
  };
  const args = packageArgs({ eventName, changed, packages, searchCrates }).join(' ');
  console.log(args);
  if (env.GITHUB_OUTPUT) fs.appendFileSync(env.GITHUB_OUTPUT, `rust_packages=${args}\n`);
}

if (process.argv[1] && path.resolve(process.argv[1]) === fileURLToPath(import.meta.url)) run();
