#!/usr/bin/env node
/**
 * Try any branch of this repo, main included, in a project of your choice,
 * without touching your real install, sign-in or keychain.
 *
 *   node scripts/try-branch.mjs <branch> [project] [--providers=claude,codex] [--replace]
 *   node scripts/try-branch.mjs --undo <branch> [--keep-build]
 *   node scripts/try-branch.mjs --list
 *
 * What it does, all under ~/.impeccable-try/<slug>/ (IMPECCABLE_TRY_ROOT moves it):
 *   src/      a detached git worktree at the branch head (origin's, else local)
 *   target/   the engine built from it (`cargo build --release -p impeccable`)
 *   home/     a scratch IMPECCABLE_HOME with the file credential store, so a
 *             sign-in made while trying never reaches your keychain or real home
 *   env.sh    the environment to start your agent with
 *
 * The skill is built from the branch (`bun run build`) and that build's
 * dist/universal output is linked into the project by the branch's own
 * `impeccable link`, never the committed provider copies, which hold the last
 * release. A real (non-link) impeccable skill folder already in the project is
 * left alone unless you pass --replace, which moves it into the scratch dir;
 * --undo puts it back.
 *
 * Rerunning for the same branch updates the worktree to the new head and
 * rebuilds incrementally. --undo removes the links, restores anything
 * --replace moved, removes the worktree and deletes the scratch dir (the build
 * dir alone is 10 to 25 GB).
 */

import { execFileSync, spawnSync } from 'node:child_process';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const REPO = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');
const ROOT = process.env.IMPECCABLE_TRY_ROOT || path.join(os.homedir(), '.impeccable-try');

function die(msg) {
  console.error(`✗ ${msg}`);
  process.exit(1);
}

function step(msg) {
  console.log(`\n→ ${msg}`);
}

function git(args, opts = {}) {
  return execFileSync('git', args, { cwd: REPO, encoding: 'utf8', stdio: ['ignore', 'pipe', 'pipe'], ...opts }).trim();
}

// Long builds stream their output; anything that fails stops the run.
function run(cmd, args, { cwd, env } = {}) {
  console.log(`  $ ${[cmd, ...args].join(' ')}`);
  const r = spawnSync(cmd, args, { cwd, env: env ?? process.env, stdio: 'inherit' });
  if (r.status !== 0) die(`${cmd} ${args[0] ?? ''} failed (exit ${r.status ?? r.signal})`);
}

export function slugFor(branch) {
  const slug = branch.replace(/[^A-Za-z0-9._-]+/g, '-').replace(/^-+|-+$/g, '');
  if (!slug) throw new Error(`cannot make a folder name from branch ${JSON.stringify(branch)}`);
  return slug;
}

function shellQuote(s) {
  return `'${String(s).replace(/'/g, `'\\''`)}'`;
}

/** The commit to try: origin's branch when it exists there, else a local ref. */
function resolveCommit(branch) {
  try {
    git(['fetch', '--quiet', 'origin', `refs/heads/${branch}`]);
    return { sha: git(['rev-parse', 'FETCH_HEAD']), from: `origin/${branch}` };
  } catch {
    try {
      return { sha: git(['rev-parse', '--verify', `${branch}^{commit}`]), from: `local ${branch}` };
    } catch {
      die(`no branch ${branch} on origin or locally`);
    }
  }
}

/** Skill folders in the build: the relative paths `link` creates in a project. */
export function skillPaths(universal) {
  const out = [];
  const walk = (rel, depth) => {
    const abs = path.join(universal, rel);
    if (fs.existsSync(path.join(abs, 'SKILL.md'))) {
      out.push(rel);
      return;
    }
    if (depth >= 4) return;
    let entries = [];
    try {
      entries = fs.readdirSync(abs, { withFileTypes: true });
    } catch {
      return;
    }
    for (const e of entries) if (e.isDirectory()) walk(path.join(rel, e.name), depth + 1);
  };
  walk('', 0);
  return out.filter(Boolean).sort();
}

function manifestPath(dir) {
  return path.join(dir, 'try.json');
}

function readManifest(dir) {
  try {
    return JSON.parse(fs.readFileSync(manifestPath(dir), 'utf8'));
  } catch {
    return null;
  }
}

function writeEnvFile(dir, bin, home) {
  const file = path.join(dir, 'env.sh');
  const lines = [
    '# Written by scripts/try-branch.mjs. Source it, then start your agent from this shell.',
    `export IMPECCABLE_BIN=${shellQuote(bin)}`,
    `export IMPECCABLE_HOME=${shellQuote(home)}`,
    'export IMPECCABLE_CREDENTIAL_STORE=file',
    // The boot caches live under ~/.impeccable, not IMPECCABLE_HOME; keep this
    // branch's writes out of the real ones.
    `export IMPECCABLE_UPDATE_CACHE=${shellQuote(path.join(home, 'update-check.json'))}`,
    `export IMPECCABLE_STALENESS_CACHE=${shellQuote(path.join(home, 'staleness-check.json'))}`,
    // `impeccable ...` typed in this shell runs the branch, not the npm shim.
    'impeccable() { "$IMPECCABLE_BIN" "$@"; }',
    // Until the engine reads config.json from IMPECCABLE_HOME, say so where it matters.
    'echo "try-branch: settings changed here (telemetry, --channel) still write your real ~/.impeccable/config.json" >&2',
    '',
  ];
  fs.writeFileSync(file, lines.join('\n'));
  return file;
}

function tryBranch(branch, project, { providers, replace }) {
  const slug = slugFor(branch);
  const dir = path.join(ROOT, slug);
  const src = path.join(dir, 'src');
  const target = path.join(dir, 'target');
  const home = path.join(dir, 'home');
  const projectRoot = path.resolve(project);
  if (!fs.existsSync(projectRoot) || !fs.statSync(projectRoot).isDirectory()) die(`project ${projectRoot} is not a folder`);
  if (projectRoot === REPO || projectRoot.startsWith(`${REPO}${path.sep}`)) die('pick a project outside this checkout');
  const previous = readManifest(dir);
  if (previous && previous.project !== projectRoot) {
    die(`${branch} is already being tried in ${previous.project}. Undo it first: node scripts/try-branch.mjs --undo ${branch}`);
  }

  step(`Resolving ${branch}`);
  const { sha, from } = resolveCommit(branch);
  console.log(`  ${from} at ${sha.slice(0, 12)}`);

  step(`Worktree at ${src}`);
  fs.mkdirSync(dir, { recursive: true });
  if (fs.existsSync(path.join(src, '.git'))) {
    run('git', ['-C', src, 'checkout', '--quiet', '--detach', sha]);
  } else {
    run('git', ['-C', REPO, 'worktree', 'add', '--quiet', '--detach', src, sha]);
  }

  // Refuse before minutes of building: the committed harness copies share the
  // build's layout, so they name the skill folders `link` will want.
  if (!replace) {
    const committed = git(['-C', src, 'ls-files', '--', '*SKILL.md'])
      .split('\n')
      .filter((f) => /^(\.[^/]+|workspace)\/.+\/SKILL\.md$/.test(f))
      .map((f) => path.dirname(f));
    const early = committed.filter((rel) => {
      try {
        return !fs.lstatSync(path.join(projectRoot, rel)).isSymbolicLink();
      } catch {
        return false;
      }
    });
    if (early.length) {
      die(`the project already has its own skill folders: ${early.join(', ')}.\n  Rerun with --replace to move them into ${path.join(dir, 'backup')} (--undo restores them).`);
    }
  }

  step('Building the engine (first run takes several minutes)');
  run('cargo', ['build', '--release', '-p', 'impeccable'], { cwd: src, env: { ...process.env, CARGO_TARGET_DIR: target } });
  const bin = path.join(target, 'release', process.platform === 'win32' ? 'impeccable.exe' : 'impeccable');
  const probe = spawnSync(bin, ['engine-probe'], { encoding: 'utf8' });
  if (probe.status !== 0) die(`the built engine did not answer engine-probe: ${probe.stderr}`);
  console.log(`  ${probe.stdout.trim()}`);

  step('Building the skill from the branch');
  run('bun', ['install', '--frozen-lockfile'], { cwd: src });
  run('bun', ['run', 'build'], { cwd: src, env: { ...process.env, IMPECCABLE_BIN: bin } });
  const universal = path.join(src, 'dist', 'universal');
  if (!fs.existsSync(universal)) die(`the build wrote no ${universal}`);

  // Real skill folders `link` would refuse to replace: moved aside only with --replace.
  const backups = previous?.backups ?? [];
  const blocked = [];
  for (const rel of skillPaths(universal)) {
    const dest = path.join(projectRoot, rel);
    let st;
    try {
      st = fs.lstatSync(dest);
    } catch {
      continue;
    }
    if (st.isSymbolicLink()) continue;
    if (!replace) {
      blocked.push(rel);
      continue;
    }
    const saved = path.join(dir, 'backup', rel);
    fs.mkdirSync(path.dirname(saved), { recursive: true });
    fs.renameSync(dest, saved);
    backups.push(rel);
    console.log(`  moved ${rel} aside to ${saved}`);
  }
  if (blocked.length) {
    die(`the project already has its own skill folders: ${blocked.join(', ')}.\n  Rerun with --replace to move them into ${path.join(dir, 'backup')} (--undo restores them).`);
  }

  step(`Linking the branch's build into ${projectRoot}`);
  fs.mkdirSync(home, { recursive: true });
  const linkEnv = { ...process.env, IMPECCABLE_HOME: home, IMPECCABLE_CREDENTIAL_STORE: 'file', IMPECCABLE_BIN: bin };
  run(bin, ['link', `--source=${src}`, '-y', ...(providers ? [`--providers=${providers}`] : [])], { cwd: projectRoot, env: linkEnv });

  // What the link actually made, for --undo.
  const links = skillPaths(universal).filter((rel) => {
    try {
      const dest = path.join(projectRoot, rel);
      return fs.lstatSync(dest).isSymbolicLink() && fs.realpathSync(dest).startsWith(fs.realpathSync(src));
    } catch {
      return false;
    }
  });
  const env = writeEnvFile(dir, bin, home);
  fs.writeFileSync(manifestPath(dir), `${JSON.stringify({ branch, sha, from, project: projectRoot, src, links, backups }, null, 2)}\n`);

  console.log(`\n✓ ${branch} (${sha.slice(0, 12)}) is ready to try in ${projectRoot}`);
  console.log(`  Linked: ${links.join(', ') || '(nothing new)'}`);
  console.log('\nStart your agent from a shell with the branch environment:');
  console.log(`  cd ${shellQuote(projectRoot)} && source ${shellQuote(env)} && claude`);
  console.log('  (or codex, or `impeccable <verb>` in that shell, which runs the branch engine)');
  console.log('\nNotes:');
  console.log('  · Sign-ins made there land in the scratch home with the file store, never your keychain.');
  console.log('  · Settings changed there (telemetry, --channel) still write your real ~/.impeccable/config.json.');
  console.log('  · A user-level impeccable skill (~/.claude/skills, ~/.agents/skills) still loads beside the project copy.');
  console.log('  · Pick up new commits on the branch by running the same command again.');
  console.log(`\nUndo: node scripts/try-branch.mjs --undo ${branch}`);
  console.log(`  removes the links, restores anything --replace moved, removes the worktree and deletes ${dir}`);
}

function undo(branch, { keepBuild }) {
  const dir = path.join(ROOT, slugFor(branch));
  const m = readManifest(dir);
  if (!m && !fs.existsSync(dir)) die(`nothing to undo for ${branch} (no ${dir})`);
  if (m) {
    step(`Removing links from ${m.project}`);
    for (const rel of m.links ?? []) {
      const dest = path.join(m.project, rel);
      try {
        if (fs.lstatSync(dest).isSymbolicLink()) {
          fs.unlinkSync(dest);
          console.log(`  removed ${rel}`);
        }
      } catch {}
    }
    for (const rel of m.backups ?? []) {
      const saved = path.join(dir, 'backup', rel);
      const dest = path.join(m.project, rel);
      if (!fs.existsSync(saved)) continue;
      if (fs.existsSync(dest)) {
        console.error(`  ! ${rel} exists again in the project; left the saved copy at ${saved}`);
        continue;
      }
      fs.mkdirSync(path.dirname(dest), { recursive: true });
      fs.renameSync(saved, dest);
      console.log(`  restored ${rel}`);
    }
  }
  const src = m?.src ?? path.join(dir, 'src');
  if (fs.existsSync(src)) {
    step('Removing the worktree');
    run('git', ['-C', REPO, 'worktree', 'remove', '--force', src]);
  }
  if (keepBuild) {
    console.log(`\n✓ undone; kept the build at ${path.join(dir, 'target')}`);
    fs.rmSync(manifestPath(dir), { force: true });
    return;
  }
  // Only a saved copy that could not go back counts; restoring leaves empty parents behind.
  const left = (m?.backups ?? []).some((rel) => fs.existsSync(path.join(dir, 'backup', rel)));
  if (left) {
    fs.rmSync(path.join(dir, 'target'), { recursive: true, force: true });
    console.log(`\n✓ undone, except saved copies left in ${path.join(dir, 'backup')} (see above)`);
    return;
  }
  fs.rmSync(dir, { recursive: true, force: true });
  console.log(`\n✓ undone; deleted ${dir}`);
}

function list() {
  let names = [];
  try {
    names = fs.readdirSync(ROOT);
  } catch {}
  const rows = names.map((n) => [n, readManifest(path.join(ROOT, n))]).filter(([, m]) => m);
  if (!rows.length) return console.log(`Nothing being tried (${ROOT}).`);
  for (const [, m] of rows) console.log(`${m.branch}  ${m.sha.slice(0, 12)}  ${m.project}`);
}

function main(argv) {
  const flags = argv.filter((a) => a.startsWith('--'));
  const args = argv.filter((a) => !a.startsWith('--'));
  const value = (name) => flags.find((f) => f.startsWith(`${name}=`))?.slice(name.length + 1);
  if (flags.includes('--help') || flags.includes('-h') || (!args.length && !flags.includes('--list'))) {
    console.log('usage: node scripts/try-branch.mjs <branch> [project] [--providers=claude,codex] [--replace]\n       node scripts/try-branch.mjs --undo <branch> [--keep-build]\n       node scripts/try-branch.mjs --list');
    return;
  }
  if (flags.includes('--list')) return list();
  if (flags.includes('--undo')) return undo(args[0], { keepBuild: flags.includes('--keep-build') });
  tryBranch(args[0], args[1] ?? process.cwd(), { providers: value('--providers'), replace: flags.includes('--replace') });
}

if (process.argv[1] && path.resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  main(process.argv.slice(2));
}
