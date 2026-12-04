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
 *   bin/      the engine wrapper the agent and shell run: the branch build with
 *             the scratch home as HOME, CODEX_HOME and the other agent config roots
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
  const slug = String(branch ?? '').replace(/[^A-Za-z0-9._-]+/g, '-').replace(/^[-.]+|-+$/g, '');
  // A name of only dots would resolve to the try root or its parent, which --undo deletes.
  if (!slug || /^\.+$/.test(slug)) throw new Error(`cannot make a folder name from branch ${JSON.stringify(branch)}`);
  return slug;
}

/** The scratch dir for a branch: always a direct child of ROOT. */
function branchDir(branch) {
  let slug;
  try {
    slug = slugFor(branch);
  } catch (e) {
    die(e.message);
  }
  const dir = path.resolve(ROOT, slug);
  if (path.dirname(dir) !== path.resolve(ROOT)) die(`refusing a scratch dir outside ${ROOT}: ${dir}`);
  return dir;
}

// Harness names `--providers` takes, mapped to the provider folders the build and
// `link` use (crates/skills/src/providers.rs PROVIDER_DISPLAY). Muse is refused: it
// links into ~/workspace, outside the project, so undo could not keep it contained.
export const PROVIDER_DIRS = {
  antigravity: '.agent', codex: '.agents', replit: '.agents', claude: '.claude', cursor: '.cursor', devin: '.devin',
  dsh: '.dsh', gemini: '.gemini', github: '.github', grok: '.grok', hermes: '.hermes', kiro: '.kiro',
  opencode: '.opencode', pi: '.pi', omp: '.omp', qoder: '.qoder', 'rovo-dev': '.rovodev', trae: '.trae',
  'trae-cn': '.trae-cn', vibe: '.vibe',
};

/** The provider folders to link: the ones asked for, else the project's own, else Claude. */
export function selectProviderDirs(value, projectRoot) {
  if (value) {
    const dirs = [];
    for (const raw of value.split(',').map((v) => v.trim()).filter(Boolean)) {
      const key = raw.replace(/^\./, '').toLowerCase();
      if (key === 'muse' || key === 'workspace') throw new Error('try-branch does not link Muse: it reads ~/workspace, outside the project');
      const dir = PROVIDER_DIRS[key] ?? (Object.values(PROVIDER_DIRS).includes(raw) ? raw : null);
      if (!dir) throw new Error(`unknown provider ${raw} (known: ${Object.keys(PROVIDER_DIRS).join(', ')})`);
      if (!dirs.includes(dir)) dirs.push(dir);
    }
    return dirs;
  }
  const present = [...new Set(Object.values(PROVIDER_DIRS))].filter((d) => fs.existsSync(path.join(projectRoot, d)));
  return present.length ? present : ['.claude'];
}

/** The nearest ancestor holding .git, as `link` resolves the project root. */
export function gitRoot(start) {
  let dir = start;
  for (;;) {
    if (fs.existsSync(path.join(dir, '.git'))) return dir;
    const up = path.dirname(dir);
    if (up === dir) return start;
    dir = up;
  }
}

/** Command files `link` copies (not links) for a provider: OpenCode's command bridge. */
export function commandFiles(universal, dirs) {
  const out = [];
  for (const d of dirs) {
    const cmds = path.join(universal, d, 'commands');
    if (!fs.existsSync(cmds)) continue;
    for (const f of fs.readdirSync(cmds)) out.push(path.join(d, 'commands', f));
  }
  return out.sort();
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

/**
 * The engine as the agent and this shell reach it: a wrapper that runs the branch
 * build with the scratch home as HOME and every agent's config root. Commands
 * like `login` and `loop connect` write each agent's MCP entry (through the
 * agent CLIs they start) under HOME; with the real one, those entries would
 * point at this scratch dir, which --undo deletes. The agent itself still starts
 * with the real HOME, so its sign-in keeps working.
 */
export function writeTryBin(dir, bin, home) {
  const file = path.join(dir, 'bin', 'impeccable');
  fs.mkdirSync(path.dirname(file), { recursive: true });
  const homes = {
    HOME: home,
    USERPROFILE: home,
    CODEX_HOME: path.join(home, '.codex'),
    CLAUDE_CONFIG_DIR: path.join(home, '.claude'),
    XDG_CONFIG_HOME: path.join(home, '.config'),
  };
  const lines = [
    '#!/bin/sh',
    '# Written by scripts/try-branch.mjs: the branch engine, kept out of your real agent configs.',
    ...Object.entries(homes).map(([k, v]) => `export ${k}=${shellQuote(v)}`),
    `exec ${shellQuote(bin)} "$@"`,
    '',
  ];
  fs.writeFileSync(file, lines.join('\n'), { mode: 0o755 });
  return file;
}

function writeEnvFile(dir, bin, home) {
  const file = path.join(dir, 'env.sh');
  const lines = [
    '# Written by scripts/try-branch.mjs. Source it, then start your agent from this shell.',
    `export IMPECCABLE_BIN=${shellQuote(writeTryBin(dir, bin, home))}`,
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
  const dir = branchDir(branch);
  const src = path.join(dir, 'src');
  const target = path.join(dir, 'target');
  const home = path.join(dir, 'home');
  const asked = path.resolve(project);
  if (!fs.existsSync(asked) || !fs.statSync(asked).isDirectory()) die(`project ${asked} is not a folder`);
  // `link` works at the git root, so every check and record does too.
  const projectRoot = gitRoot(asked);
  if (projectRoot !== asked) console.log(`  using the project's git root, ${projectRoot}`);
  if (projectRoot === REPO || projectRoot.startsWith(`${REPO}${path.sep}`)) die('pick a project outside this checkout');
  let dirs;
  try {
    dirs = selectProviderDirs(providers, projectRoot);
  } catch (e) {
    die(e.message);
  }
  const previous = readManifest(dir);
  if (previous && previous.branch !== branch) {
    die(`${dir} belongs to branch ${previous.branch}. Undo it first: node scripts/try-branch.mjs --undo ${previous.branch}`);
  }
  if (previous && previous.project !== projectRoot) {
    die(`${branch} is already being tried in ${previous.project}. Undo it first: node scripts/try-branch.mjs --undo ${branch}`);
  }
  const inScope = (rel) => dirs.includes(rel.split(path.sep)[0]);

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

  // The manifest exists before anything in the project changes, so an
  // interrupted run can still be undone. Earlier runs' links stay recorded.
  const manifest = {
    branch, sha, from, project: projectRoot, src, providers: dirs,
    links: previous?.links ?? [], backups: previous?.backups ?? [], copies: previous?.copies ?? [],
  };
  const save = () => fs.writeFileSync(manifestPath(dir), `${JSON.stringify(manifest, null, 2)}\n`);
  save();

  const occupied = (rels) => rels.filter(inScope).filter((rel) => {
    try {
      return !fs.lstatSync(path.join(projectRoot, rel)).isSymbolicLink() && !manifest.copies.includes(rel);
    } catch {
      return false;
    }
  });
  const refuse = (rels) => die(`the project already has its own ${rels.join(', ')}.\n  Rerun with --replace to move them into ${path.join(dir, 'backup')} (--undo restores them).`);

  // Refuse before minutes of building: the committed harness copies share the
  // build's layout, so they name what `link` will want.
  if (!replace) {
    const committed = git(['-C', src, 'ls-files', '--', '*SKILL.md', '*/commands/*'])
      .split('\n')
      .filter((f) => /^\.[^/]+\//.test(f))
      .map((f) => (f.endsWith('SKILL.md') ? path.dirname(f) : f));
    const early = occupied(committed);
    if (early.length) refuse(early);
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
  const skills = skillPaths(universal).filter(inScope);
  const commands = commandFiles(universal, dirs);

  // Real folders or files `link` would refuse or overwrite: moved aside only with --replace.
  const blocked = occupied([...skills, ...commands]);
  if (blocked.length && !replace) refuse(blocked);
  for (const rel of blocked) {
    const saved = path.join(dir, 'backup', rel);
    fs.mkdirSync(path.dirname(saved), { recursive: true });
    if (!manifest.backups.includes(rel)) manifest.backups.push(rel);
    save();
    fs.renameSync(path.join(projectRoot, rel), saved);
    console.log(`  moved ${rel} aside to ${saved}`);
  }

  step(`Linking the branch's build into ${projectRoot} (${dirs.join(', ')})`);
  fs.mkdirSync(home, { recursive: true });
  // HOME is the scratch home too, so nothing `link` resolves under the user's
  // home (user-level harness folders) can be touched.
  const linkEnv = { ...process.env, HOME: home, USERPROFILE: home, IMPECCABLE_HOME: home, IMPECCABLE_CREDENTIAL_STORE: 'file', IMPECCABLE_BIN: bin };
  for (const rel of commands) if (!manifest.copies.includes(rel)) manifest.copies.push(rel);
  save();
  run(bin, ['link', `--source=${src}`, '-y', `--providers=${dirs.join(',')}`], { cwd: projectRoot, env: linkEnv });

  // What the link actually made, for --undo, added to what earlier runs made.
  const made = skills.filter((rel) => {
    try {
      const dest = path.join(projectRoot, rel);
      return fs.lstatSync(dest).isSymbolicLink() && fs.realpathSync(dest).startsWith(fs.realpathSync(src));
    } catch {
      return false;
    }
  });
  for (const rel of made) if (!manifest.links.includes(rel)) manifest.links.push(rel);
  save();
  const links = manifest.links;
  const env = writeEnvFile(dir, bin, home);

  console.log(`\n✓ ${branch} (${sha.slice(0, 12)}) is ready to try in ${projectRoot}`);
  console.log(`  Linked: ${links.join(', ') || '(nothing new)'}`);
  console.log('\nStart your agent from a shell with the branch environment:');
  console.log(`  cd ${shellQuote(projectRoot)} && source ${shellQuote(env)} && claude`);
  console.log('  (or codex, or `impeccable <verb>` in that shell, which runs the branch engine)');
  console.log('\nNotes:');
  console.log('  · Sign-ins made there land in the scratch home with the file store, never your keychain.');
  console.log('  · The branch engine runs with the scratch home as HOME, so the MCP entries login and loop connect add stay there, not in your agents\' real configs.');
  console.log('  · Settings changed there (telemetry, --channel) still write your real ~/.impeccable/config.json.');
  console.log('  · A user-level impeccable skill (~/.claude/skills, ~/.agents/skills) still loads beside the project copy.');
  console.log('  · Pick up new commits on the branch by running the same command again.');
  console.log(`\nUndo: node scripts/try-branch.mjs --undo ${branch}`);
  console.log(`  removes the links, restores anything --replace moved, removes the worktree and deletes ${dir}`);
}

/** Removes the now-empty folders above `dest`, up to (not including) `root`. */
function pruneEmptyParents(dest, root) {
  for (let d = path.dirname(dest); d.startsWith(`${root}${path.sep}`); d = path.dirname(d)) {
    try {
      fs.rmdirSync(d); // fails, and stops the walk, on the first non-empty folder
    } catch {
      return;
    }
  }
}

function undo(branch, { keepBuild }) {
  const dir = branchDir(branch);
  const m = readManifest(dir);
  if (!m && !fs.existsSync(dir)) die(`nothing to undo for ${branch} (no ${dir})`);
  if (m) {
    step(`Removing links from ${m.project}`);
    for (const rel of m.links ?? []) {
      const dest = path.join(m.project, rel);
      try {
        if (fs.lstatSync(dest).isSymbolicLink()) {
          fs.unlinkSync(dest);
          pruneEmptyParents(dest, m.project);
          console.log(`  removed ${rel}`);
        }
      } catch {}
    }
    for (const rel of m.copies ?? []) {
      const dest = path.join(m.project, rel);
      if (fs.existsSync(dest) && !fs.lstatSync(dest).isSymbolicLink()) {
        fs.rmSync(dest, { force: true });
        console.log(`  removed ${rel}`);
      }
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
