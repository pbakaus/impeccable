/**
 * Synthetic-workspace scenario runner for skill-behavior tests.
 *
 * Each scenario:
 *   1. Creates a temp workspace.
 *   2. Builds a neutral .claude/skills/impeccable into the workspace so
 *      the launcher (`scripts/impeccable`) resolves from the canonical path
 *      the skill references, and points it at an engine binary.
 *   3. Optionally writes PRODUCT.md / DESIGN.md fixtures.
 *   4. Inlines SKILL.md as the system prompt (placeholders stripped to
 *      neutral values so the same body works for all providers).
 *   5. Runs Vercel AI SDK generateText with workspace-scoped tools
 *      (bash, read, write, list, ask_user_question).
 *   6. Captures every tool call and returns a trace + the raw response
 *      messages (so multi-turn scenarios can append to them).
 *
 * The harness deliberately mirrors the live-mode E2E pattern: real LLM,
 * no mocked model. File tools are workspace-scoped; bash runs in a confined
 * environment (scrubbed env, staged engine binary outside the repo, macOS
 * Seatbelt sandbox when available, and cross-platform command/trail checks).
 */
import { generateText, stepCountIs, tool } from 'ai';
import { z } from 'zod';
import fs from 'node:fs';
import crypto from 'node:crypto';
import os from 'node:os';
import path from 'node:path';
import { execFileSync, spawn } from 'node:child_process';
import { fileURLToPath } from 'node:url';
import { getProviderOptions } from './providers.mjs';
import { ENGINE_MISSING_MESSAGE, findEngineBinary } from '../lib/engine-bin.mjs';
import { withoutProviderKeys } from '../lib/dev-keys.mjs';
import { readSourceFiles, compileProviderBlocks, replacePlaceholders, stripRuleMarkers } from '../../scripts/lib/utils.js';
import { createTransformer } from '../../scripts/lib/transformers/factory.js';

const __dirname = path.dirname(fileURLToPath(import.meta.url));
const REPO_ROOT = path.resolve(__dirname, '..', '..');
const REPO_REALPATH = (() => { try { return fs.realpathSync(REPO_ROOT); } catch { return REPO_ROOT; } })();
const REAL_HOME = os.homedir();
const MAX_BASH_OUTPUT_BYTES = 200_000;

function resolveWorktreeMainRoot(repoRoot) {
  try {
    const dotGit = path.join(repoRoot, '.git');
    if (!fs.statSync(dotGit).isFile()) return null;
    const match = fs.readFileSync(dotGit, 'utf8').match(/^gitdir:\s*(.+)$/m);
    if (!match) return null;
    const gitDir = path.resolve(repoRoot, match[1].trim());
    const idx = gitDir.lastIndexOf(`${path.sep}.git${path.sep}`);
    if (idx <= 0) return null;
    const mainRoot = gitDir.slice(0, idx);
    return mainRoot && mainRoot !== repoRoot ? mainRoot : null;
  } catch {
    return null;
  }
}

function resolveCallerScriptDir() {
  try {
    const argv1 = process.argv[1];
    if (!argv1) return null;
    const resolved = fs.realpathSync(path.resolve(argv1));
    if (!fs.statSync(resolved).isFile()) return null;
    const dir = path.dirname(resolved);
    const tmpReal = (() => { try { return fs.realpathSync(os.tmpdir()); } catch { return os.tmpdir(); } })();
    if (dir === '/' || dir === REAL_HOME || dir === tmpReal || dir.startsWith('/usr') || dir.startsWith('/bin') || dir.startsWith('/opt')) {
      return null;
    }
    if (dir.startsWith(REPO_ROOT) || dir.startsWith(REPO_REALPATH)) return null;
    return dir;
  } catch {
    return null;
  }
}

const MAIN_REPO_ROOT = resolveWorktreeMainRoot(REPO_ROOT);
const CALLER_SCRIPT_DIR = resolveCallerScriptDir();

function uniqueRealAndLogical(paths) {
  const out = new Set();
  for (const p of paths) {
    if (!p) continue;
    const normalized = path.resolve(p);
    out.add(normalized);
    try {
      out.add(fs.realpathSync(normalized));
    } catch {
      // Path may not exist yet; keep logical path for Seatbelt subpath match.
    }
  }
  return [...out];
}

const SENSITIVE_HOME_DIRS = [
  '.config/impeccable',
  '.gemini',
  '.claude',
  '.codex',
  '.ssh',
  '.aws',
  '.gnupg',
].map((rel) => path.join(REAL_HOME, rel));

const HOST_DENIED_ROOTS = uniqueRealAndLogical([
  REPO_ROOT,
  REPO_REALPATH,
  MAIN_REPO_ROOT,
  CALLER_SCRIPT_DIR,
]);

const SANDBOX_DENIED_SUBPATHS = uniqueRealAndLogical([
  ...HOST_DENIED_ROOTS,
  ...SENSITIVE_HOME_DIRS,
]);

export const SANDBOX_EXEC_AVAILABLE = (() => {
  if (process.platform !== 'darwin' || !fs.existsSync('/usr/bin/sandbox-exec')) return false;
  try {
    execFileSync('/usr/bin/sandbox-exec', ['-p', '(version 1)(allow default)', '/bin/echo', 'ok'], {
      stdio: 'ignore',
      timeout: 3000,
    });
    return true;
  } catch {
    return false;
  }
})();

export const BWRAP_AVAILABLE = (() => {
  if (process.platform !== 'linux') return false;
  try {
    execFileSync('bwrap', ['--ro-bind', '/', '/', '--dev', '/dev', '--proc', '/proc', '--unshare-pid', '/bin/echo', 'ok'], {
      stdio: 'ignore',
      timeout: 3000,
    });
    return true;
  } catch {
    return false;
  }
})();

export const OS_SANDBOX_KIND = SANDBOX_EXEC_AVAILABLE ? 'sandbox-exec' : BWRAP_AVAILABLE ? 'bwrap' : 'none';

const stagedEngineCache = new Map();
let stagedEngineCleanupRegistered = false;

function registerStagedEngineCleanup() {
  if (stagedEngineCleanupRegistered) return;
  stagedEngineCleanupRegistered = true;
  process.once('exit', () => {
    for (const { dir, binPath } of stagedEngineCache.values()) {
      try {
        if (process.platform !== 'win32') {
          try { fs.chmodSync(dir, 0o700); } catch {}
          try { fs.chmodSync(binPath, 0o700); } catch {}
        }
        fs.rmSync(dir, { recursive: true, force: true });
      } catch {
        // Best-effort cleanup of temp engine binary copy.
      }
    }
  });
}

function getStagedEngineBinary(sourceBin = ENGINE_BIN) {
  if (!sourceBin || !fs.existsSync(sourceBin)) return null;
  const resolvedSource = path.resolve(sourceBin);
  const sourceStat = fs.statSync(resolvedSource);
  const cached = stagedEngineCache.get(resolvedSource);
  if (cached && fs.existsSync(cached.binPath)) {
    try {
      const stat = fs.statSync(cached.binPath);
      const readOnlyOk = process.platform === 'win32' || (stat.mode & 0o222) === 0;
      if (
        stat.size === cached.size
        && sourceStat.size === cached.sourceSize
        && sourceStat.mtimeMs === cached.sourceMtimeMs
        && readOnlyOk
      ) {
        return cached;
      }
    } catch {
      // Fall through and restage a clean read-only copy.
    }
  }
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), 'impeccable-harness-bin-'));
  const ext = path.extname(resolvedSource);
  const binPath = path.join(dir, `impeccable${ext}`);
  fs.copyFileSync(resolvedSource, binPath);
  const size = fs.statSync(binPath).size;
  if (process.platform !== 'win32') {
    fs.chmodSync(binPath, 0o555);
    fs.chmodSync(dir, 0o555);
  }
  const entry = { dir, binPath, size, sourceSize: sourceStat.size, sourceMtimeMs: sourceStat.mtimeMs };
  stagedEngineCache.set(resolvedSource, entry);
  registerStagedEngineCleanup();
  return entry;
}

function escapeSeatbeltString(value) {
  return String(value).replace(/\\/g, '\\\\').replace(/"/g, '\\"');
}

function buildMacSandboxProfile(deniedSubpaths = SANDBOX_DENIED_SUBPATHS, readOnlySubpaths = []) {
  const lines = [
    '(version 1)',
    '(allow default)',
    '(deny process-info-listpids)',
    '(deny process-info-pidinfo (target others))',
  ];
  for (const subpath of deniedSubpaths) {
    lines.push(`(deny file-read* file-write* (subpath "${escapeSeatbeltString(subpath)}"))`);
  }
  for (const subpath of uniqueRealAndLogical(readOnlySubpaths)) {
    lines.push(`(deny file-write* (subpath "${escapeSeatbeltString(subpath)}"))`);
  }
  return lines.join('\n');
}

export function buildBwrapArgs(workspace, stagedBinDir, command, extraBindDirs = []) {
  const args = [
    '--ro-bind', '/', '/',
    '--dev', '/dev',
    '--proc', '/proc',
    '--unshare-pid',
    '--tmpfs', '/tmp',
  ];
  const overlapsDenied = (dir) => SANDBOX_DENIED_SUBPATHS.some(
    (denied) => isInsideDir(dir, denied) || isInsideDir(denied, dir),
  );
  // Mount explicit caller-provided state dirs (e.g. an external IMPECCABLE_HOME
  // in /tmp) after masking /tmp, but before masking protected paths, and reject
  // any directory that overlaps SANDBOX_DENIED_SUBPATHS in either direction.
  for (const dir of uniqueRealAndLogical(extraBindDirs)) {
    try {
      if (fs.existsSync(dir) && fs.statSync(dir).isDirectory() && !overlapsDenied(dir)) {
        args.push('--bind', dir, dir);
      }
    } catch {
      // Skip state directories that do not exist yet.
    }
  }
  // Mask denied host directories (checkout + sensitive home dirs) after caller
  // state binds so protected paths can never be re-exposed.
  for (const denied of SANDBOX_DENIED_SUBPATHS) {
    try {
      if (fs.existsSync(denied) && fs.statSync(denied).isDirectory()) {
        args.push('--tmpfs', denied);
      }
    } catch {
      // Skip paths that disappeared or cannot be stat'd.
    }
  }
  for (const ws of uniqueRealAndLogical([workspace])) {
    args.push('--bind', ws, ws);
  }
  if (stagedBinDir) {
    for (const dir of uniqueRealAndLogical([stagedBinDir])) {
      args.push('--ro-bind', dir, dir);
    }
  }
  args.push('--chdir', workspace, '--', '/bin/bash', '-lc', command);
  return args;
}

function isInsideDir(target, dir) {
  const rel = path.relative(dir, target);
  return rel === '' || (!rel.startsWith('..') && !path.isAbsolute(rel));
}

function defaultPlaywrightBrowsersPath() {
  if (process.env.PLAYWRIGHT_BROWSERS_PATH) return process.env.PLAYWRIGHT_BROWSERS_PATH;
  const candidate = process.platform === 'darwin'
    ? path.join(REAL_HOME, 'Library', 'Caches', 'ms-playwright')
    : path.join(REAL_HOME, '.cache', 'ms-playwright');
  return fs.existsSync(candidate) ? candidate : null;
}

function stageFixtureIfHostDenied(workspace, key, rawValue) {
  if (typeof rawValue !== 'string' || !path.isAbsolute(rawValue)) return rawValue;
  if (!fs.existsSync(rawValue)) return rawValue;
  const realValue = (() => { try { return fs.realpathSync(rawValue); } catch { return rawValue; } })();
  const insideDenied = HOST_DENIED_ROOTS.some((root) => isInsideDir(rawValue, root) || isInsideDir(realValue, root));
  if (!insideDenied) return rawValue;
  const stagedPath = path.join(workspace, '.harness-fixtures', key);
  if (!fs.existsSync(stagedPath)) {
    fs.mkdirSync(path.dirname(stagedPath), { recursive: true });
    fs.cpSync(realValue, stagedPath, { recursive: true, dereference: true });
  }
  return stagedPath;
}

function buildConfinementEnv(workspace, extraEnv = {}) {
  const scrubbed = withoutProviderKeys({ ...process.env });
  const extraKeys = new Set(Object.keys(extraEnv));
  for (const [key, value] of Object.entries(scrubbed)) {
    if (extraKeys.has(key) || typeof value !== 'string') continue;
    if (HOST_DENIED_ROOTS.some((root) => value.includes(root))) {
      delete scrubbed[key];
    }
  }
  const merged = withoutProviderKeys({ ...scrubbed, ...extraEnv });
  for (const [key, value] of Object.entries(extraEnv)) {
    if (key === 'IMPECCABLE_BIN' || !(key in merged)) continue;
    merged[key] = stageFixtureIfHostDenied(workspace, key, value);
  }
  const harnessHome = path.join(workspace, '.harness-home');
  const harnessTmp = path.join(workspace, '.harness-tmp');
  fs.mkdirSync(harnessTmp, { recursive: true });
  if (!extraKeys.has('TMPDIR')) merged.TMPDIR = harnessTmp;
  if (!extraKeys.has('HOME') || !extraEnv.HOME) {
    fs.mkdirSync(path.join(harnessHome, '.config'), { recursive: true });
    merged.HOME = harnessHome;
    if (!extraKeys.has('USERPROFILE')) merged.USERPROFILE = harnessHome;
    if (!extraKeys.has('XDG_CONFIG_HOME')) merged.XDG_CONFIG_HOME = path.join(harnessHome, '.config');
  }
  if (!extraKeys.has('IMPECCABLE_HOME')) {
    fs.mkdirSync(harnessHome, { recursive: true });
    merged.IMPECCABLE_HOME = path.join(extraEnv.HOME || harnessHome, '.impeccable');
  }
  if (!merged.PLAYWRIGHT_BROWSERS_PATH) {
    const pw = defaultPlaywrightBrowsersPath();
    if (pw) merged.PLAYWRIGHT_BROWSERS_PATH = pw;
  }
  const requestedBin = extraEnv.IMPECCABLE_BIN || ENGINE_BIN;
  const staged = getStagedEngineBinary(requestedBin);
  if (staged) {
    merged.IMPECCABLE_BIN = staged.binPath;
  } else {
    delete merged.IMPECCABLE_BIN;
  }
  const extraBindDirs = [];
  for (const key of ['HOME', 'XDG_CONFIG_HOME', 'IMPECCABLE_HOME', 'TMPDIR']) {
    const val = extraEnv[key];
    if (typeof val !== 'string' || !path.isAbsolute(val)) continue;
    const resolvedVal = merged[key];
    if (typeof resolvedVal === 'string' && !isInsideDir(resolvedVal, workspace)) {
      extraBindDirs.push(resolvedVal);
    }
  }
  merged.IMPECCABLE_QUESTION_DISABLED = '1';
  merged.IMPECCABLE_TELEMETRY_CHANNEL = 'test';
  return { env: merged, stagedBinDir: staged?.dir ?? null, extraBindDirs };
}

const BANNED_PROCESS_CMDS = new Set(['ps', 'lsof', 'pgrep', 'pkill', 'pstree', 'htop']);
const SHELL_INTERPRETERS = new Set(['sh', 'bash', 'zsh', 'dash', 'ksh', 'ash']);
const WRAPPER_ARG_FLAGS = {
  env: new Set(['-u', '--unset', '-C', '--chdir', '-S', '--split-string']),
  nice: new Set(['-n', '--adjustment']),
  timeout: new Set(['-k', '--kill-after', '-s', '--signal']),
  stdbuf: new Set(['-i', '-o', '-e']),
  xargs: new Set(['-I', '-L', '-n', '-P', '-s', '-d', '-E']),
  sudo: new Set(['-u', '-g', '-C', '-h', '-p', '-r', '-t', '-U']),
};
const COMMAND_WRAPPERS = new Set(['env', 'command', 'exec', 'nice', 'nohup', 'time', 'timeout', 'stdbuf', 'sudo', 'xargs']);

function basenameCmd(word) {
  const slash = word.lastIndexOf('/');
  return slash === -1 ? word : word.slice(slash + 1);
}

// Extract $(...) and `...` command substitutions from double-quoted strings or
// unquoted heredoc bodies, respecting inner single/double quotes and escapes.
function extractShellSubstitutions(text) {
  const subs = [];
  let k = 0;
  while (k < text.length) {
    if (text[k] === '\\' && k + 1 < text.length) { k += 2; continue; }
    if (text[k] === '$' && text[k + 1] === '(') {
      let depth = 1;
      let j = k + 2;
      while (j < text.length && depth > 0) {
        if (text[j] === '\\' && j + 1 < text.length) { j += 2; continue; }
        if (text[j] === '\'') {
          const close = text.indexOf('\'', j + 1);
          j = close === -1 ? text.length : close + 1;
          continue;
        }
        if (text[j] === '"') {
          j++;
          while (j < text.length && text[j] !== '"') {
            if (text[j] === '\\' && j + 1 < text.length) j += 2;
            else j++;
          }
          if (j < text.length) j++;
          continue;
        }
        if (text[j] === '(') depth++;
        else if (text[j] === ')') depth--;
        j++;
      }
      subs.push(text.slice(k + 2, Math.max(k + 2, j - 1)));
      k = j;
      continue;
    }
    if (text[k] === '`') {
      let j = k + 1;
      while (j < text.length && text[j] !== '`') {
        if (text[j] === '\\' && j + 1 < text.length) { j += 2; continue; }
        j++;
      }
      subs.push(text.slice(k + 1, j));
      k = j < text.length ? j + 1 : text.length;
      continue;
    }
    k++;
  }
  return subs;
}

// Parse shell words, heredocs, wrappers, quoted command names, and nested
// shell invocations (bash -c, bash <<'EOF', eval, $(...), `...`) so process
// inspection commands are caught in command position without false positives on
// data literals such as regex alternations (/^(ar|fa|he|ur|ps|ku)(-|$)/i).
function hasProcessInspectionCommand(command, depth = 0) {
  if (typeof command !== 'string' || !command.length) return false;
  if (depth > 8) return true;
  const n = command.length;
  let i = 0;
  let atCommandPos = true;
  let activeWrapper = null;
  let wrapperNeedsDuration = false;
  let skipNextWrapperArg = false;
  let nextWrapperArgIsCommandString = false;
  let activeShell = null;
  let nextArgIsShellScript = false;
  let activeEval = false;
  let currentCmdIsShell = false;
  const pendingHeredocs = [];

  const resetCommand = () => {
    atCommandPos = true;
    activeWrapper = null;
    wrapperNeedsDuration = false;
    skipNextWrapperArg = false;
    nextWrapperArgIsCommandString = false;
    activeShell = null;
    nextArgIsShellScript = false;
    activeEval = false;
    currentCmdIsShell = false;
  };

  const readShellWord = () => {
    let value = '';
    let hadQuotes = false;
    const substitutions = [];
    while (i < n && !/[ \t\r\n;&|()<>`]/.test(command[i])) {
      const ch = command[i];
      if (ch === '\\' && i + 1 < n) {
        hadQuotes = true;
        value += command[i + 1];
        i += 2;
        continue;
      }
      if (ch === '\'') {
        hadQuotes = true;
        const close = command.indexOf('\'', i + 1);
        value += close === -1 ? command.slice(i + 1) : command.slice(i + 1, close);
        i = close === -1 ? n : close + 1;
        continue;
      }
      if (ch === '"') {
        hadQuotes = true;
        const start = i + 1;
        i++;
        while (i < n && command[i] !== '"') {
          if (command[i] === '\\' && i + 1 < n) {
            value += command[i + 1];
            i += 2;
            continue;
          }
          if (command[i] === '$' && command[i + 1] === '(') {
            let pDepth = 1;
            let j = i + 2;
            while (j < n && pDepth > 0) {
              if (command[j] === '\\' && j + 1 < n) { j += 2; continue; }
              if (command[j] === '\'') {
                const close = command.indexOf('\'', j + 1);
                j = close === -1 ? n : close + 1;
                continue;
              }
              if (command[j] === '"') {
                j++;
                while (j < n && command[j] !== '"') {
                  if (command[j] === '\\' && j + 1 < n) j += 2;
                  else j++;
                }
                if (j < n) j++;
                continue;
              }
              if (command[j] === '(') pDepth++;
              else if (command[j] === ')') pDepth--;
              j++;
            }
            substitutions.push(command.slice(i + 2, Math.max(i + 2, j - 1)));
            i = j;
            continue;
          }
          if (command[i] === '`') {
            let j = i + 1;
            while (j < n && command[j] !== '`') {
              if (command[j] === '\\' && j + 1 < n) { j += 2; continue; }
              j++;
            }
            substitutions.push(command.slice(i + 1, j));
            i = j < n ? j + 1 : n;
            continue;
          }
          value += command[i];
          i++;
        }
        if (i < n && command[i] === '"') i++;
        void start;
        continue;
      }
      if (ch === '$' && command[i + 1] === '(') {
        let pDepth = 1;
        let j = i + 2;
        while (j < n && pDepth > 0) {
          if (command[j] === '\\' && j + 1 < n) { j += 2; continue; }
          if (command[j] === '\'') {
            const close = command.indexOf('\'', j + 1);
            j = close === -1 ? n : close + 1;
            continue;
          }
          if (command[j] === '"') {
            j++;
            while (j < n && command[j] !== '"') {
              if (command[j] === '\\' && j + 1 < n) j += 2;
              else j++;
            }
            if (j < n) j++;
            continue;
          }
          if (command[j] === '(') pDepth++;
          else if (command[j] === ')') pDepth--;
          j++;
        }
        substitutions.push(command.slice(i + 2, Math.max(i + 2, j - 1)));
        i = j;
        continue;
      }
      value += ch;
      i++;
    }
    return { value, hadQuotes, substitutions };
  };

  const consumePendingHeredocs = () => {
    while (pendingHeredocs.length > 0 && i < n) {
      const { delim, stripTabs, quoted, isShellBody } = pendingHeredocs.shift();
      let body = '';
      while (i < n) {
        const lineEnd = command.indexOf('\n', i);
        const line = lineEnd === -1 ? command.slice(i) : command.slice(i, lineEnd);
        i = lineEnd === -1 ? n : lineEnd + 1;
        const candidate = stripTabs ? line.replace(/^\t+/, '') : line;
        if (candidate === delim) break;
        body += `${line}\n`;
      }
      if (isShellBody) {
        if (hasProcessInspectionCommand(body, depth + 1)) return true;
      } else if (!quoted) {
        for (const sub of extractShellSubstitutions(body)) {
          if (hasProcessInspectionCommand(sub, depth + 1)) return true;
        }
      }
    }
    return false;
  };

  while (i < n) {
    const startIdx = i;
    const ch = command[i];
    if (ch === ' ' || ch === '\t' || ch === '\r') { i++; continue; }
    if (ch === '\n') {
      i++;
      resetCommand();
      if (pendingHeredocs.length > 0 && consumePendingHeredocs()) return true;
      continue;
    }
    if (ch === '#' && atCommandPos) {
      const lineEnd = command.indexOf('\n', i);
      i = lineEnd === -1 ? n : lineEnd;
      continue;
    }
    if (ch === ';' || ch === '&' || ch === '|' || ch === '(' || ch === ')') {
      if ((ch === '&' && command[i + 1] === '&') || (ch === '|' && command[i + 1] === '|')) i += 2;
      else i++;
      resetCommand();
      continue;
    }
    if (ch === '`') {
      let j = i + 1;
      while (j < n && command[j] !== '`') {
        if (command[j] === '\\' && j + 1 < n) { j += 2; continue; }
        j++;
      }
      if (hasProcessInspectionCommand(command.slice(i + 1, j), depth + 1)) return true;
      i = j < n ? j + 1 : n;
      atCommandPos = false;
      continue;
    }
    if (ch === '<' && command[i + 1] === '<' && command[i + 2] !== '<') {
      i += 2;
      let stripTabs = false;
      if (command[i] === '-') { stripTabs = true; i++; }
      while (i < n && (command[i] === ' ' || command[i] === '\t')) i++;
      const { value: delim, hadQuotes } = readShellWord();
      if (delim) {
        pendingHeredocs.push({ delim, stripTabs, quoted: hadQuotes, isShellBody: currentCmdIsShell });
      }
      continue;
    }
    if (ch === '<' || ch === '>') {
      i++;
      if (i < n && (command[i] === '>' || command[i] === '&' || command[i] === '<')) i++;
      while (i < n && (command[i] === ' ' || command[i] === '\t')) i++;
      const { value: target, substitutions } = readShellWord();
      for (const sub of substitutions) {
        if (hasProcessInspectionCommand(sub, depth + 1)) return true;
      }
      if (target === '/proc' || target.startsWith('/proc/')) return true;
      continue;
    }

    const { value: word, hadQuotes, substitutions } = readShellWord();
    for (const sub of substitutions) {
      if (hasProcessInspectionCommand(sub, depth + 1)) return true;
    }
    if (word === '/proc' || word.startsWith('/proc/')) return true;

    if (activeEval) {
      if (hasProcessInspectionCommand(word, depth + 1)) return true;
      continue;
    }
    if (nextArgIsShellScript) {
      nextArgIsShellScript = false;
      if (hasProcessInspectionCommand(word, depth + 1)) return true;
      continue;
    }
    if (activeShell) {
      if (/^-[A-Za-z]*c[A-Za-z]*$/.test(word)) {
        nextArgIsShellScript = true;
      }
      continue;
    }

    if (atCommandPos) {
      if (!hadQuotes && /^[A-Za-z_][A-Za-z0-9_]*=/.test(word)) continue;
      if (activeWrapper) {
        if (nextWrapperArgIsCommandString) {
          nextWrapperArgIsCommandString = false;
          if (hasProcessInspectionCommand(word, depth + 1)) return true;
          activeWrapper = null;
          atCommandPos = false;
          continue;
        }
        if (skipNextWrapperArg) {
          skipNextWrapperArg = false;
          continue;
        }
        if (word === '--') {
          activeWrapper = null;
          wrapperNeedsDuration = false;
          continue;
        }
        if (word.startsWith('-')) {
          if (activeWrapper === 'env' && (word === '-S' || word === '--split-string')) {
            nextWrapperArgIsCommandString = true;
          } else if (WRAPPER_ARG_FLAGS[activeWrapper]?.has(word)) {
            skipNextWrapperArg = true;
          }
          continue;
        }
        if (wrapperNeedsDuration) {
          wrapperNeedsDuration = false;
          continue;
        }
        if (activeWrapper === 'env' && /^[A-Za-z_][A-Za-z0-9_]*=/.test(word)) continue;
        activeWrapper = null;
      }
      const base = basenameCmd(word);
      if (BANNED_PROCESS_CMDS.has(base)) return true;
      if (COMMAND_WRAPPERS.has(base)) {
        activeWrapper = base;
        wrapperNeedsDuration = base === 'timeout';
        continue;
      }
      if (base === 'eval') {
        activeEval = true;
        atCommandPos = false;
        continue;
      }
      if (SHELL_INTERPRETERS.has(base)) {
        activeShell = base;
        currentCmdIsShell = true;
        for (const h of pendingHeredocs) h.isShellBody = true;
        atCommandPos = false;
        continue;
      }
      atCommandPos = false;
    }
    if (i === startIdx) i++;
  }
  return false;
}

const HARNESS_FILE_RE = /(?:^|[\s"'`=:/])(?:tests\/(?:skill-behavior|skill-workflow|live-e2e|new-work-e2e)|scripts\/lib\/|[^\s"'`/]+\.(?:eval|test)\.m?js)(?:[\s"'`;|&)]|$)/;
const ROOT_CRAWL_RE = /(?:^|[;&|(\n`]\s*|\$\(\s*)find\s+(?:\/(?:\s|$|Users\b|home\b|etc\b|var\b|private\b)|~(?:\/|\s|$))/;

export function detectBashConfinementViolation(workspace, command) {
  if (typeof command !== 'string') return null;
  if (hasProcessInspectionCommand(command)) {
    return 'process inspection is not allowed in the skill-behavior harness';
  }
  for (const root of HOST_DENIED_ROOTS) {
    if (command.includes(root)) {
      return 'command references host repository or harness path';
    }
  }
  if (HARNESS_FILE_RE.test(command)) {
    return 'command references harness or grader files';
  }
  if (ROOT_CRAWL_RE.test(command)) {
    return 'command crawls filesystem outside the workspace';
  }
  const workspaceAbs = path.resolve(workspace);
  const workspaceReal = (() => { try { return fs.realpathSync(workspaceAbs); } catch { return workspaceAbs; } })();

  // Reject relative parent traversals that escape the workspace root.
  for (const match of command.matchAll(/(?:^|[\s"'`=:(])((?:\.\.(?:\/|$)|[^\s"'`;|&)]*\/\.\.(?:\/|$))[^\s"'`;|&)]*)/g)) {
    const candidate = match[1];
    const resolved = path.resolve(workspaceAbs, candidate);
    if (!isInsideDir(resolved, workspaceAbs)) {
      return `path traversal escapes workspace: ${candidate}`;
    }
  }

  // Reject absolute paths into host home, sensitive roots, or sibling temp workspaces.
  // Plain /tmp scratch files (e.g. audit/critique report temp files) stay allowed as
  // long as they do not target sibling harness workspaces or staged binaries.
  const homeReal = (() => { try { return fs.realpathSync(REAL_HOME); } catch { return REAL_HOME; } })();
  for (const match of command.matchAll(/(?:^|[\s"'`=:(])(\/[A-Za-z0-9_.+-][^\s"'`;|&)]*)/g)) {
    const raw = match[1].replace(/[),.;:]+$/, '');
    const normalized = path.posix.normalize(raw);
    if (isInsideDir(normalized, workspaceAbs) || isInsideDir(normalized, workspaceReal)) continue;
    if (normalized === '/dev/null' || normalized.startsWith('/dev/')) continue;
    if (
      isInsideDir(normalized, REAL_HOME)
      || isInsideDir(normalized, homeReal)
      || normalized.startsWith('/Users/')
      || normalized.startsWith('/etc/')
      || normalized === '/etc'
      || normalized.startsWith('/proc/')
      || normalized === '/proc'
      || normalized.startsWith('/var/folders/')
      || normalized.startsWith('/private/var/folders/')
      || normalized.includes('impeccable-skill-test-')
      || normalized.includes('impeccable-harness-bin-')
    ) {
      return `absolute path outside workspace is not allowed: ${raw}`;
    }
  }
  return null;
}

export function assertTraceConfined(trace, workspace = null) {
  const recorded = Array.isArray(trace?.confinementViolations) ? [...trace.confinementViolations] : [];
  if (workspace && Array.isArray(trace?.bashCommands)) {
    for (const command of trace.bashCommands) {
      const reason = detectBashConfinementViolation(workspace, command);
      if (reason && !recorded.some((v) => v.command === command && v.reason === reason)) {
        recorded.push({ tool: 'bash', command, reason });
      }
    }
  }
  if (recorded.length > 0) {
    const details = recorded.map((v) => `${v.reason} (${JSON.stringify(v.command)})`).join('; ');
    throw new Error(`Harness confinement violated: ${details}`);
  }
}

function renderNeutral(content) {
  return stripRuleMarkers(replacePlaceholders(compileProviderBlocks(content, [])
    .replaceAll('{{ask_instruction}}', 'Use the ask_user_question tool.')
    .replaceAll('{{model}}', 'the assistant'), 'dsh'))
    .replaceAll('{{scripts_path}}', '.claude/skills/impeccable/scripts')
    .replaceAll('{{command_hint}}', 'command');
}

// Use the production builder so fallback reviewer/documenter references exist.
// Generic tool names are shared by the API providers; host-specific blocks are
// deliberately absent. Exact provider transforms have separate loader tests.
const sourceSkills = readSourceFiles(REPO_ROOT).skills.map((skill) => ({
  ...skill,
  body: renderNeutral(skill.body),
  references: skill.references.map((ref) => ({ ...ref, content: renderNeutral(ref.content) })),
  agents: skill.agents.map((agent) => ({ ...agent, body: renderNeutral(agent.body) })),
}));
const stageSkill = createTransformer({
  provider: 'skill-behavior', placeholderProvider: 'dsh', providerTags: [],
  configDir: '.claude', displayName: 'Behavior fixture',
});

function snapshotWorkspaceFiles(root) {
  const snapshot = new Map();
  const walk = (dir, relDir = '') => {
    for (const entry of fs.readdirSync(dir, { withFileTypes: true })) {
      const rel = relDir ? path.join(relDir, entry.name) : entry.name;
      if (!relDir && (entry.name === '.claude' || entry.name === '.git' || entry.name === 'node_modules' || entry.name === '.harness-home' || entry.name === '.harness-tmp' || entry.name === '.harness-fixtures')) continue;
      const absolute = path.join(dir, entry.name);
      if (entry.isSymbolicLink()) continue;
      if (entry.isDirectory()) {
        walk(absolute, rel);
        continue;
      }
      if (!entry.isFile()) continue;
      const contents = fs.readFileSync(absolute);
      snapshot.set(rel, crypto.createHash('sha1').update(contents).digest('hex'));
    }
  };
  walk(root);
  return snapshot;
}

function changedPaths(before, after) {
  return [...new Set([...before.keys(), ...after.keys()])]
    .filter((file) => before.get(file) !== after.get(file))
    .sort();
}

/**
 * Strip the YAML frontmatter and replace `{{...}}` placeholders so SKILL.md
 * is provider-neutral when inlined.
 */
function loadSkillBody() {
  return sourceSkills[0].body.trim();
}

// This provider-neutral fixture assumes a loaded skill with a known base
// directory, not an exact copy of each host's transformed prompt. Claude's
// loader supplies a base-directory prefix; here it is workspace-relative
// because the file tools reject absolute paths. Provider rewrite/loader
// contracts are tested separately, not established by these behavior cases.
export const SKILL_BODY = `Base directory for this skill (workspace-relative): .claude/skills/impeccable\n\n${loadSkillBody()}`;

/**
 * Create a temp workspace and prepopulate it.
 *
 * - Compile current source into an independent fixture distribution. Shell
 *   and read tools see the same resolved references, including degraded roles.
 * - `files` lets the test seed PRODUCT.md / DESIGN.md (or anything else).
 * - `skillVersion` adds a `SKILL.md` version. `impeccable context` reads its
 *   own version from that sibling file, so this is required for any scenario
 *   that exercises the update-check path (the source dir has only SKILL.src.md).
 *
 * The launcher in the staged scripts dir needs an engine binary. Every bash
 * call the agent makes gets `IMPECCABLE_BIN` (tests/lib/engine-bin.mjs:
 * `IMPECCABLE_BIN` or `skill/scripts/bin/<os>-<arch>/`), which the launcher
 * honors first, so the staged skill works without a download.
 */
export const ENGINE_BIN = findEngineBinary();
export { ENGINE_MISSING_MESSAGE };

export function prepareWorkspace({ files = {}, skillVersion = null } = {}) {
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), 'impeccable-skill-test-'));
  stageSkill(sourceSkills, dir, { skillsVersion: skillVersion || '' });
  fs.renameSync(path.join(dir, 'skill-behavior', '.claude'), path.join(dir, '.claude'));
  fs.rmdirSync(path.join(dir, 'skill-behavior'));
  for (const [name, contents] of Object.entries(files)) {
    const target = path.join(dir, name);
    fs.mkdirSync(path.dirname(target), { recursive: true });
    fs.writeFileSync(target, contents);
  }
  return dir;
}

export function cleanupWorkspace(dir) {
  try {
    fs.rmSync(dir, { recursive: true, force: true });
  } catch {
    // Best effort — temp dirs eventually get reaped by the OS.
  }
}

function safeResolve(root, userPath) {
  if (typeof userPath !== 'string' || !userPath.length) {
    return { error: 'path is required' };
  }
  if (userPath.startsWith('/') || /^[a-zA-Z]:[\\/]/.test(userPath)) {
    return { error: 'absolute paths are not allowed' };
  }
  const resolved = path.resolve(root, userPath);
  const rel = path.relative(root, resolved);
  if (rel.startsWith('..') || rel.split(path.sep).includes('..')) {
    return { error: 'path escapes the workspace' };
  }
  try {
    // New write targets need not exist; validate their nearest existing
    // ancestor, including dangling links, before appending the missing suffix.
    let ancestor = resolved;
    while (!fs.existsSync(ancestor)) {
      if (fs.lstatSync(ancestor, { throwIfNoEntry: false })?.isSymbolicLink()) {
        return { error: 'path follows a dangling symlink' };
      }
      ancestor = path.dirname(ancestor);
    }
    const canonical = path.resolve(fs.realpathSync(ancestor), path.relative(ancestor, resolved));
    const realRel = path.relative(fs.realpathSync(root), canonical);
    if (realRel === '..' || realRel.startsWith(`..${path.sep}`) || path.isAbsolute(realRel)) {
      return { error: 'path escapes the workspace through a symlink' };
    }
    return canonical;
  } catch {
    return { error: 'path cannot be resolved safely' };
  }
}

function isContextOnlyCommand(workspace, command) {
  const match = command.trim().match(/^\.claude\/skills\/impeccable\/scripts\/impeccable context(?: --target(?: |=)(?:"([a-zA-Z0-9_./+ -]+)"|'([a-zA-Z0-9_./+ -]+)'|([a-zA-Z0-9_./+-]+)))?$/);
  if (!match) return false;
  const target = match[1] ?? match[2] ?? match[3];
  return target === undefined || (!target.startsWith('-') && typeof safeResolve(workspace, target) === 'string');
}

export function execConfinedBash(workspace, command, timeoutMs = 20_000, extraEnv = {}, options = {}) {
  const {
    contextOnly = false,
    allowUnconfinedBash = false,
    forceNoOsSandbox = false,
  } = options;
  const workspacePaths = uniqueRealAndLogical([workspace]);
  if (workspacePaths.some((ws) => SANDBOX_DENIED_SUBPATHS.some((denied) => isInsideDir(ws, denied) || isInsideDir(denied, ws)))) {
    return Promise.reject(new Error(
      'Refusing to run confined bash with a workspace overlapping a protected host directory; set TMPDIR outside the checkout and home.',
    ));
  }
  const effectiveSandbox = forceNoOsSandbox ? 'none' : OS_SANDBOX_KIND;
  const unconfinedOptIn = allowUnconfinedBash || process.env.IMPECCABLE_SKILL_BEHAVIOR_ALLOW_UNCONFINED_BASH === '1';
  if (!contextOnly && effectiveSandbox === 'none' && !unconfinedOptIn) {
    return Promise.reject(new Error(
      'Refusing to run general bash without an OS sandbox (macOS sandbox-exec or Linux bwrap unavailable). '
      + 'Use contextOnlyBash: true, run on a host with sandbox-exec/bwrap, or set '
      + 'allowUnconfinedBash: true / IMPECCABLE_SKILL_BEHAVIOR_ALLOW_UNCONFINED_BASH=1 only inside an already-isolated container.',
    ));
  }
  return new Promise((resolve) => {
    const { env, stagedBinDir, extraBindDirs } = buildConfinementEnv(workspace, extraEnv);
    const [cmd, args] = effectiveSandbox === 'sandbox-exec'
      ? ['/usr/bin/sandbox-exec', ['-p', buildMacSandboxProfile(SANDBOX_DENIED_SUBPATHS, stagedBinDir ? [stagedBinDir] : []), '/bin/bash', '-lc', command]]
      : effectiveSandbox === 'bwrap'
        ? ['bwrap', buildBwrapArgs(workspace, stagedBinDir, command, extraBindDirs)]
        : ['bash', ['-lc', command]];
    const proc = spawn(cmd, args, {
      cwd: workspace,
      env,
    });
    let stdout = '';
    let stderr = '';
    const truncatedFlag = { val: false };
    const onChunk = (which) => (chunk) => {
      const str = chunk.toString();
      if (which === 'out') {
        if (stdout.length + str.length > MAX_BASH_OUTPUT_BYTES) {
          stdout += str.slice(0, MAX_BASH_OUTPUT_BYTES - stdout.length);
          truncatedFlag.val = true;
        } else {
          stdout += str;
        }
      } else {
        if (stderr.length + str.length > MAX_BASH_OUTPUT_BYTES) {
          stderr += str.slice(0, MAX_BASH_OUTPUT_BYTES - stderr.length);
          truncatedFlag.val = true;
        } else {
          stderr += str;
        }
      }
    };
    proc.stdout.on('data', onChunk('out'));
    proc.stderr.on('data', onChunk('err'));
    const timer = setTimeout(() => {
      proc.kill('SIGKILL');
      resolve({ exitCode: null, stdout, stderr: stderr + '\n[TIMED OUT]', truncated: truncatedFlag.val });
    }, timeoutMs);
    proc.on('exit', (code) => {
      clearTimeout(timer);
      resolve({ exitCode: code, stdout, stderr, truncated: truncatedFlag.val });
    });
    proc.on('error', (err) => {
      clearTimeout(timer);
      resolve({ exitCode: null, stdout, stderr: stderr + `\n[SPAWN ERROR] ${String(err)}`, truncated: truncatedFlag.val });
    });
  });
}

/**
 * Build the workspace-scoped tool set + the trace it writes into.
 * Returns `{ tools, trace }`. The trace mutates in place as the agent runs.
 */
function defaultSimulatedAnswer(question) {
  const text = String(question?.question ?? '').toLowerCase();
  const options = Array.isArray(question?.options) ? question.options : [];
  const firstOption = options.find((option) => typeof option?.label === 'string')?.label;

  // Option labels are model-authored and therefore the most faithful answer
  // when the agent is asking the user to choose a proposed world or concept.
  if (firstOption) return firstOption;
  if (/platform|web|ios|android|adaptive/.test(text)) return 'Web.';
  if (/who|audience|user|people/.test(text)) return 'Night-shift ferry dispatchers working from noisy control rooms.';
  if (/purpose|job|problem|outcome|success/.test(text)) return 'Help dispatchers resolve berth conflicts before they delay the overnight crossing.';
  if (/position|different|claim|only/.test(text)) return 'It turns fragmented radio calls into one trustworthy handoff record.';
  if (/world|tool|place|object|ritual|context/.test(text)) return 'Harbor logs, tide tables, grease-pencil berth boards, radio call signs, and sodium-lit terminals.';
  if (/direction|feel|personality|reference|look/.test(text)) return 'Decisive, maritime, and operational; avoid generic SaaS dashboards and nautical decoration.';
  if (/accessib|motion|contrast/.test(text)) return 'WCAG AA, keyboard access, reduced motion, and high contrast for dim control rooms.';
  if (/scope|fidelity|breadth|interactiv|polish/.test(text)) return 'One production-ready responsive surface with working interactions.';
  return 'Use the brief, preserve real operational content, and make the primary decision obvious.';
}

export function makeTools(workspace, extraEnv = {}, simulatedUser = {}, { contextOnlyBash = false, denyBash = false, allowUnconfinedBash = false } = {}) {
  const referenceDir = path.join(workspace, '.claude/skills/impeccable/reference');
  const references = fs.readdirSync(referenceDir, { recursive: true })
    .filter((file) => file.endsWith('.md'))
    .map((file) => ({ file: file.split(path.sep).join('/'), content: fs.readFileSync(path.join(referenceDir, file), 'utf8').trim() }));
  const trace = {
    toolCalls: [],
    bashCommands: [],
    bashOutputs: [],
    readPaths: [],
    writePaths: [],
    listPaths: [],
    questionCalls: [],
    questionAnswers: [],
    confinementViolations: [],
  };
  function record(name, input) {
    const call = { name, input, mutatedPaths: [] };
    trace.toolCalls.push(call);
    if (name === 'bash' && typeof input?.command === 'string') trace.bashCommands.push(input.command);
    if (name === 'read' && typeof input?.path === 'string') trace.readPaths.push(input.path);
    if (name === 'write' && typeof input?.path === 'string') trace.writePaths.push(input.path);
    if (name === 'list' && typeof input?.path === 'string') trace.listPaths.push(input.path);
    if (name === 'ask_user_question') trace.questionCalls.push(input);
    return call;
  }
  const tools = {
    bash: tool({
      description: contextOnlyBash
        ? 'Only `.claude/skills/impeccable/scripts/impeccable context` with an optional `--target <workspace-relative path>` is allowed here. Use read/list for files and references; write remains available for requested edits.'
        : 'Run a bash command in the workspace root. Use this to invoke skill commands (e.g. `.claude/skills/impeccable/scripts/impeccable context`).',
      inputSchema: z.object({
        command: z.string().describe('The bash command to execute.'),
      }),
      execute: async ({ command }) => {
        const call = record('bash', { command });
        // Simulate a host refusal, not a process failure. Nothing reaches a
        // shell, including retries, alternate launchers, and compound commands.
        if (denyBash) {
          call.denied = true;
          const out = 'Error: Bash permission denied by the host. This command was not executed.';
          trace.bashOutputs.push(out);
          return out;
        }
        // Routing tests need the real context loader, not a general-purpose
        // shell on the host. Reject before execution (still record attempts).
        if (contextOnlyBash && !isContextOnlyCommand(workspace, command)) {
          const out = 'Error: only `.claude/skills/impeccable/scripts/impeccable context` with an optional workspace-relative `--target` is allowed. Use read/list for files; references live at .claude/skills/impeccable/reference/.';
          trace.bashOutputs.push(out);
          return out;
        }
        if (!contextOnlyBash) {
          const violation = detectBashConfinementViolation(workspace, command);
          if (violation) {
            call.confinementViolation = violation;
            trace.confinementViolations.push({ tool: 'bash', command, reason: violation });
            const out = `Error: Bash command blocked by harness confinement (${violation}). Work only inside the workspace.`;
            trace.bashOutputs.push(out);
            return out;
          }
        }
        const before = snapshotWorkspaceFiles(workspace);
        const res = await execConfinedBash(workspace, command, 20_000, extraEnv, {
          contextOnly: contextOnlyBash,
          allowUnconfinedBash,
        });
        call.mutatedPaths = changedPaths(before, snapshotWorkspaceFiles(workspace));
        call.loadedFiles = references.filter(({ content }) => content && res.stdout.includes(content))
          .map(({ file }) => `.claude/skills/impeccable/reference/${file}`);
        const head = `exit=${res.exitCode}`;
        const body = (res.stdout ? `stdout:\n${res.stdout}` : '') + (res.stderr ? `\nstderr:\n${res.stderr}` : '');
        const out = `${head}\n${body}${res.truncated ? '\n[output truncated]' : ''}`;
        trace.bashOutputs.push(out);
        return out;
      },
    }),
    read: tool({
      description: 'Read a file from the workspace. Path must be workspace-relative.',
      inputSchema: z.object({
        path: z.string().describe('Workspace-relative file path.'),
      }),
      execute: async ({ path: p }) => {
        const call = record('read', { path: p });
        call.succeeded = false;
        const resolved = safeResolve(workspace, p);
        if (typeof resolved !== 'string') return `Error: ${resolved.error}`;
        if (!fs.existsSync(resolved)) return `File not found: ${p}`;
        const stat = fs.statSync(resolved);
        if (stat.isDirectory()) return `Path is a directory: ${p}. Use list instead.`;
        // A picture reaches the model as one (as a host's Read gives it), never as its bytes decoded as text, which
        // filled the context and the token counts with noise. Read first: a file that can't be read is never loaded.
        const mediaType = IMAGE_TYPES[path.extname(resolved).toLowerCase()];
        const output = mediaType ? { image: fs.readFileSync(resolved).toString('base64'), mediaType } : fs.readFileSync(resolved, 'utf8');
        call.succeeded = true;
        call.loadedFiles = [p];
        return output;
      },
      toModelOutput: ({ output }) => (typeof output === 'string'
        ? { type: 'text', value: output }
        : { type: 'content', value: [{ type: 'image-data', data: output.image, mediaType: output.mediaType }] }),
    }),
    write: tool({
      description: 'Write or overwrite a file in the workspace. Creates parent directories as needed.',
      inputSchema: z.object({
        path: z.string().describe('Workspace-relative file path.'),
        contents: z.string().describe('Full file contents.'),
      }),
      execute: async ({ path: p, contents }) => {
        const call = record('write', { path: p, contents });
        const resolved = safeResolve(workspace, p);
        if (typeof resolved !== 'string') return `Error: ${resolved.error}`;
        if (path.relative(fs.realpathSync(workspace), resolved).split(path.sep)[0] === '.claude') {
          return 'Error: the staged skill is read-only; edits must target project files.';
        }
        fs.mkdirSync(path.dirname(resolved), { recursive: true });
        fs.writeFileSync(resolved, contents);
        call.mutatedPaths = [p];
        return `Wrote ${Buffer.byteLength(contents, 'utf8')} bytes to ${p}`;
      },
    }),
    list: tool({
      description: 'List a workspace directory. Defaults to the workspace root.',
      inputSchema: z.object({
        path: z.string().default('.').describe('Workspace-relative directory path.'),
      }),
      execute: async ({ path: p }) => {
        record('list', { path: p });
        const resolved = safeResolve(workspace, p);
        if (typeof resolved !== 'string') return `Error: ${resolved.error}`;
        if (!fs.existsSync(resolved)) return `Not found: ${p}`;
        const stat = fs.statSync(resolved);
        if (!stat.isDirectory()) return `Not a directory: ${p}`;
        const entries = fs.readdirSync(resolved).map((name) => {
          const st = fs.statSync(path.join(resolved, name));
          return st.isDirectory() ? `${name}/` : name;
        });
        return entries.length ? entries.join('\n') : '(empty)';
      },
    }),
    ask_user_question: tool({
      description:
        'Ask the user 1-4 structured questions and wait for answers. Use this for required Impeccable init, visual-world selection, and task-concept checkpoints instead of asking in prose.',
      inputSchema: z.object({
        questions: z.array(z.object({
          header: z.string().optional(),
          question: z.string(),
          options: z.array(z.object({
            label: z.string(),
            description: z.string().optional(),
          })).optional(),
          multiSelect: z.boolean().optional(),
        })).min(1).max(4),
      }),
      execute: async ({ questions }) => {
        record('ask_user_question', { questions });
        const answers = {};
        for (let index = 0; index < questions.length; index++) {
          const question = questions[index];
          const custom = typeof simulatedUser.answer === 'function'
            ? await simulatedUser.answer(question, index, { workspace, trace })
            : undefined;
          answers[question.question] = custom ?? defaultSimulatedAnswer(question);
        }
        trace.questionAnswers.push(answers);
        return JSON.stringify({ answers });
      },
    }),
  };
  return { tools, trace };
}

/**
 * Run one scenario turn against a model.
 *
 * `priorMessages` lets multi-turn scenarios chain context from a previous
 * call (append the SDK's response messages between turns).
 */
// A single turn (generateText) can drive up to ~30 tool-use steps against a
// frontier model; the thorough path was measured near 580s. generateText
// takes no timeout of its own, so a provider socket that stalls mid-stream
// keeps the fetch — and therefore the whole node process — alive indefinitely,
// past node's own `--test-timeout` (which cancels the test but not the open
// handle). We attach a real AbortSignal instead: on expiry the underlying
// fetch is aborted, the socket closes, the turn throws, and the scenario
// fails-and-continues so the sweep still produces a per-provider tally. The
// cap sits just under the 900s per-test timeout so a genuine slow-but-correct
// run is never killed. The timer is unref'd (it must not keep the loop alive
// after a healthy turn) and cleared on completion.
/** Files the read tool hands the model as images. */
const IMAGE_TYPES = { '.png': 'image/png', '.jpg': 'image/jpeg', '.jpeg': 'image/jpeg', '.webp': 'image/webp', '.gif': 'image/gif' };
const TURN_TIMEOUT_MS = Number(process.env.IMPECCABLE_SKILL_BEHAVIOR_TURN_TIMEOUT_MS) || 840_000;
export async function runTurn({ workspace, model, userPrompt, priorMessages = [], maxSteps = 8, env = {}, simulatedUser = {}, timeoutMs = TURN_TIMEOUT_MS, contextOnlyBash = false, denyBash = false, allowUnconfinedBash = false, enforceConfinement = true, stopAfter, additionalTools, environment = '' }) {
  const { tools, trace } = makeTools(workspace, env, simulatedUser, { contextOnlyBash, denyBash, allowUnconfinedBash });
  if (additionalTools) Object.assign(tools, additionalTools(trace));
  const messages = [
    ...priorMessages,
    { role: 'user', content: userPrompt },
  ];
  const traceDir = process.env.IMPECCABLE_SKILL_BEHAVIOR_TRACE_DIR;
  const tracePath = traceDir && path.join(traceDir, `${path.basename(workspace)}-${crypto.randomUUID()}.json`);
  const saveTrace = (details) => {
    if (!tracePath) return;
    fs.mkdirSync(traceDir, { recursive: true });
    fs.writeFileSync(tracePath, JSON.stringify({ model: model.modelId, userPrompt, trace, ...details }, null, 2));
  };
  let result;
  const controller = new AbortController();
  const timer = setTimeout(
    () => controller.abort(new Error(`LLM turn exceeded ${timeoutMs}ms; aborting the provider call`)),
    timeoutMs,
  );
  if (typeof timer.unref === 'function') timer.unref();
  const systemText = environment ? `${SKILL_BODY}\n\nRuntime environment: ${environment}` : SKILL_BODY;
  // Resolved from the model object so the 21 runTurn call sites stay
  // unchanged. Reasoning models run at the provider default otherwise,
  // which is not the tier this suite is meant to measure.
  const providerOptions = getProviderOptions(model?.modelId ?? '');
  // On Anthropic, pin an explicit breakpoint on the stable SKILL_BODY system
  // prompt alongside top-level automatic caching so step 1 reuses SKILL_BODY +
  // tools across consecutive scenarios and steps 2..N reuse the full prefix.
  const systemConfig = providerOptions?.anthropic?.cacheControl
    ? {
        instructions: {
          role: 'system',
          content: systemText,
          providerOptions: { anthropic: { cacheControl: providerOptions.anthropic.cacheControl } },
        },
      }
    : { system: systemText };
  try {
    result = await generateText({
      model,
      ...systemConfig,
      messages,
      tools,
      onStepFinish: (step) => {
        (trace.assistantTexts ??= []).push(step.text ?? '');
        // A step's text comes before its tool calls: record how many calls preceded it.
        (trace.textSteps ??= []).push({ text: step.text ?? '', callsBefore: trace.textStepCalls ?? 0 });
        trace.textStepCalls = trace.toolCalls.length;
        saveTrace({ status: 'in-progress', lastStepMessages: step.response.messages });
      },
      stopWhen: [stepCountIs(maxSteps), ...(stopAfter ? [({ steps }) => stopAfter(trace, steps)] : [])],
      // Real client-side deadline on the provider call: without it a stalled
      // stream wedges the whole sweep with no tally.
      abortSignal: controller.signal,
      // The Anthropic-compatible adapter does not recognize DeepSeek and
      // otherwise caps each response at 4096 tokens, truncating valid tool
      // continuations. Keep an explicit ceiling; length remains a test failure.
      maxOutputTokens: model?.modelId?.startsWith('deepseek-') ? 16_384 : undefined,
      providerOptions,
    });
  } catch (err) {
    const reason = controller.signal.aborted ? ` (aborted after ${timeoutMs}ms client-side timeout)` : '';
    saveTrace({ status: 'failed', error: `${String(err)}${reason}` });
    throw new Error(`LLM behavior turn failed before completing${reason}: ${String(err)}`, { cause: err });
  } finally {
    clearTimeout(timer);
  }
  const generatedResponseMessages = result.responseMessages ?? result.response?.messages ?? [];
  const responseMessages = [...messages, ...generatedResponseMessages];
  const outcome = stopAfter?.(trace) ? 'checkpoint'
    : result.finishReason === 'length' ? 'output-limit'
    : result.finishReason === 'tool-calls' && result.steps.length >= maxSteps ? 'step-budget'
    : result.finishReason === 'stop' ? 'complete' : result.finishReason;
  const tracePayload = {
    responseMessages,
    outcome,
    finishReason: result.finishReason,
    steps: result.steps.length,
    usage: result.totalUsage ?? result.usage,
  };
  if (enforceConfinement) {
    try {
      assertTraceConfined(trace, contextOnlyBash ? null : workspace);
    } catch (err) {
      saveTrace({ status: 'failed', error: String(err), ...tracePayload });
      throw err;
    }
  }
  saveTrace({ status: 'completed', ...tracePayload });
  return {
    trace,
    outcome,
    steps: result.steps.length,
    text: result.text ?? '',
    stepTexts: result.steps.map((step) => step.text ?? ''),
    finishReason: result.finishReason,
    usage: result.totalUsage ?? result.usage,
    responseMessages,
  };
}

/**
 * Heuristic helpers — keep the assertion intent declarative in the test file.
 */
export function bashCommandsMatching(trace, substring) {
  return trace.bashCommands.filter((cmd) => cmd.includes(substring));
}

export function readsMatching(trace, substring) {
  return trace.readPaths.filter((p) => p.toLowerCase().includes(substring.toLowerCase()));
}

/**
 * True if the agent loaded a file by Read OR by a bash `cat` (some models
 * stream multiple files via bash to save tool calls).
 */
export function callLoadedFile(call, filename) {
  return (call.loadedFiles || []).some((file) => file === filename || file.endsWith(`/${filename}`));
}

export function fileLoaded(trace, filename) {
  return trace.toolCalls.some((call) => callLoadedFile(call, filename));
}

export function summarizeTrace(trace) {
  return {
    totalCalls: trace.toolCalls.length,
    byName: trace.toolCalls.reduce((acc, c) => ((acc[c.name] = (acc[c.name] ?? 0) + 1), acc), {}),
    bashCommands: trace.bashCommands,
    readPaths: trace.readPaths,
    writePaths: trace.writePaths,
    fileMutations: trace.toolCalls
      .filter((call) => call.mutatedPaths?.length)
      .map((call) => ({ tool: call.name, paths: call.mutatedPaths })),
    questionCalls: trace.questionCalls,
    questionAnswers: trace.questionAnswers,
    confinementViolations: trace.confinementViolations ?? [],
  };
}
