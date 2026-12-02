/**
 * Impeccable design hook for DeepSeek Harness.
 *
 * DeepSeek Harness has no hook manifest: its lifecycle hooks are in-process
 * plugins loaded from a bundle. This package is that bundle. It translates
 * between two DSH seams and the engine's existing stdin/stdout hook protocol:
 *
 *  - `tools/post-execute` runs after a tool call and can append advisory
 *    contexts; the plugin sends a PostToolUse event for every edit-shaped
 *    tool call and forwards the findings as context.
 *  - `agent/turn-stopping` runs as a turn closes; the plugin sends the Stop
 *    event, and when the deep pass finds something the per-edit pass has not
 *    already reported, it steers one more step with the findings.
 *
 * The engine owns detection, UI-file filtering, project config
 * (`.impeccable/`), quiet mode and the dedupe between the two passes. It also
 * owns the wording: the plugin sets `IMPECCABLE_HOOK_HARNESS=dsh` and treats
 * any text the engine returns as worth passing on, so a clean pass stays
 * silent because the engine says nothing, not because a pattern matched.
 * This plugin only moves events and text; it never blocks a tool call and
 * never fails a turn.
 *
 * It resolves the launcher from its own location: the plugin ships inside the
 * Impeccable skill (`<skill>/dsh-plugin`), so `<skill>/scripts/impeccable` is
 * always next to it, whether the skill was installed for a project or for the
 * DSH home (see `docs/HARNESSES.md`).
 */
import { spawn } from 'node:child_process';
import { createHash, randomUUID } from 'node:crypto';
import { existsSync } from 'node:fs';
import { homedir } from 'node:os';
import { isAbsolute, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

export const name = 'impeccable-design-hook';
export const inject = [];

/** Tool names that can write a file in the DSH tool set (built-in and aliases). */
const EDIT_TOOLS = new Set([
  'write',
  'edit',
  'multi_edit',
  'str_replace_editor',
  'apply_patch',
  'patch',
  'write_file',
  'create_file',
]);

/** Argument keys that carry the edited path across DSH tool definitions. */
const FILE_KEYS = ['file_path', 'path', 'filePath', 'file', 'target_file', 'filename'];

/**
 * Argument keys that carry a patch instead of a path. `apply_patch` takes one
 * `input` string and nothing else, so the paths live in the patch text; the
 * engine parses `*** Add File:` / `*** Update File:` out of it when the event
 * names the `apply_patch` tool.
 */
const PATCH_KEYS = ['input', 'command', 'patch'];

const EDIT_TIMEOUT_MS = 5000;
const STOP_TIMEOUT_MS = 30000;
const MAX_STOP_STEERS_PER_TURN = 2;
const MAX_SESSIONS = 256;
const MAX_HASHES_PER_SESSION = 200;

export function apply(ctx, config = {}) {
  if (config.enabled === false) return;

  const options = {
    stopPass: config.stopPass !== false,
    editTimeoutMs: positive(config.timeoutMs, EDIT_TIMEOUT_MS),
    stopTimeoutMs: positive(config.stopTimeoutMs, STOP_TIMEOUT_MS),
    maxStopSteersPerTurn: Number.isInteger(config.maxStopSteersPerTurn)
      ? Math.max(0, config.maxStopSteersPerTurn)
      : MAX_STOP_STEERS_PER_TURN,
  };

  /** sessionId -> hashes of finding texts already handed to the model */
  const delivered = new Map();
  /** sessions that ran at least one edit-shaped tool call */
  const touched = new Set();
  /** `${sessionId}:${turn}` -> steering steps already spent */
  const steers = new Map();

  const launcher = resolveLauncher();

  ctx.on('tools/post-execute', async (exec, result, next) => {
    let forwarded = false;
    const pass = () => {
      forwarded = true;
      return next();
    };
    try {
      if (result?.isError === true) return pass();
      if (!EDIT_TOOLS.has(exec.name)) return pass();
      if (exec.signal?.aborted) return pass();

      const agent = exec.agent;
      const sessionId = sessionIdOf(agent);
      if (!sessionId) return pass();

      // `apply_patch` carries no path argument: the paths are inside its patch
      // text, which the engine parses for a `tool_name` of `apply_patch`.
      const patchText = patchTextFrom(exec.name, exec.arguments);
      const rawPath = patchText ? '' : filePathFrom(exec.arguments);
      if (!rawPath && !patchText) return pass();

      const cwd = cwdOf(ctx, agent);
      const absolutePath = rawPath && (isAbsolute(rawPath) ? rawPath : resolve(cwd, rawPath));
      rememberSession(touched, sessionId);

      const toolInput = patchText
        ? { command: patchText, input: patchText }
        : { file_path: absolutePath, filePath: absolutePath, path: absolutePath };
      const text = await runHook(launcher, {
        session_id: sessionId,
        cwd,
        hook_event_name: 'PostToolUse',
        tool_name: exec.name,
        tool_input: toolInput,
        tool_response: patchText ? { success: true } : { filePath: absolutePath, success: true },
      }, { cwd, timeoutMs: options.editTimeoutMs, signal: exec.signal });
      if (!text) return pass();

      // `next()` runs the remaining listeners; the outermost result decides.
      // Resolve it before marking the text delivered, so a blocked call does
      // not burn the dedupe entry for a later one.
      forwarded = true;
      const base = (await next()) ?? { kind: 'accept' };
      if (base.kind !== 'accept') return base;
      if (!rememberHash(delivered, sessionId, hashText(text))) return base;
      return {
        ...base,
        additionalContexts: [...(base.additionalContexts ?? []), modelMessage(text)],
      };
    } catch {
      // A listener later in the chain may have thrown; `next()` is single-shot,
      // so do not call it twice.
      return forwarded ? { kind: 'accept' } : pass();
    }
  });

  if (options.stopPass) {
    ctx.on('agent/turn-stopping', async (payload) => {
      try {
        const agent = payload?.agent;
        const sessionId = sessionIdOf(agent);
        if (!sessionId || !touched.has(sessionId)) return;
        if (payload.signal?.aborted) return;

        const turn = Number.isFinite(payload.turn) ? payload.turn : 0;
        const budget = `${sessionId}:${turn}`;
        if ((steers.get(budget) ?? 0) >= options.maxStopSteersPerTurn) return;

        const cwd = cwdOf(ctx, agent);
        const text = await runHook(launcher, {
          session_id: sessionId,
          cwd,
          hook_event_name: 'Stop',
          stop_hook_active: false,
        }, { cwd, timeoutMs: options.stopTimeoutMs, signal: payload.signal });
        // A clean Stop pass answers with nothing at all: the engine decides
        // what is worth a step, so this only forwards what it sent.
        if (!text || payload.signal?.aborted) return;
        if (!rememberHash(delivered, sessionId, hashText(text))) return;

        steers.set(budget, (steers.get(budget) ?? 0) + 1);
        if (steers.size > MAX_SESSIONS) {
          const oldest = steers.keys().next().value;
          if (oldest !== undefined) steers.delete(oldest);
        }
        agent.steer(modelMessage(text));
      } catch {
        // The turn boundary must never fail the turn.
      }
    });
  }
}

/** The skill's launcher, resolved from this package's own location. */
function resolveLauncher() {
  const pluginDir = fileURLToPath(new URL('.', import.meta.url));
  const candidate = join(pluginDir, '..', 'scripts', launcherName());
  if (existsSync(candidate)) return candidate;
  // A copy installed outside the skill falls back to the DSH home layout.
  const home = process.env.DSH_HOME || join(homedir(), '.dsh');
  const fallback = join(home, 'skills', 'impeccable', 'scripts', launcherName());
  return existsSync(fallback) ? fallback : candidate;
}

function launcherName() {
  return process.platform === 'win32' ? 'impeccable.cmd' : 'impeccable';
}

/**
 * Run `<launcher> hook` with `event` on stdin. Returns the additional-context
 * text, or an empty string for every failure (missing launcher, timeout,
 * aborted signal, non-JSON stdout, non-zero exit).
 */
function runHook(launcher, event, { cwd, timeoutMs, signal }) {
  return new Promise((settle) => {
    let child;
    try {
      child = spawn(process.platform === 'win32' ? `"${launcher}"` : launcher, ['hook'], {
        cwd,
        // The engine decides what a harness gets to see: `dsh` keeps a clean
        // pass silent and answers findings in the advisory shape this plugin
        // forwards, so no text ever has to be recognized by its wording.
        env: { ...process.env, IMPECCABLE_HOOK_HARNESS: 'dsh' },
        stdio: ['pipe', 'pipe', 'ignore'],
        windowsHide: true,
        shell: process.platform === 'win32',
      });
    } catch {
      settle('');
      return;
    }

    let done = false;
    let stdout = '';
    let timer;

    const finish = (text) => {
      if (done) return;
      done = true;
      clearTimeout(timer);
      signal?.removeEventListener('abort', onAbort);
      if (child.exitCode === null && !child.killed) child.kill('SIGTERM');
      settle(text);
    };
    const onAbort = () => finish('');

    timer = setTimeout(() => finish(''), timeoutMs);
    signal?.addEventListener('abort', onAbort, { once: true });

    child.stdout.setEncoding('utf8');
    child.stdout.on('data', (chunk) => {
      stdout += chunk;
    });
    child.on('error', () => finish(''));
    // A launcher that failed after printing must not reach the model: the
    // plugins's whole failure mode is silence, not a half-written answer.
    child.on('close', (code) => finish(code === 0 ? contextFrom(stdout) : ''));
    child.stdin.on('error', () => {});
    child.stdin.end(JSON.stringify(event));
  });
}

function contextFrom(stdout) {
  const trimmed = stdout.trim();
  if (!trimmed) return '';
  let parsed;
  try {
    parsed = JSON.parse(trimmed);
  } catch {
    return '';
  }
  const specific = parsed?.hookSpecificOutput?.additionalContext;
  if (typeof specific === 'string') return specific.trim();
  // A future engine may answer Stop with the blocking shape instead.
  if (parsed?.decision === 'block' && typeof parsed.reason === 'string') return parsed.reason.trim();
  return '';
}

function modelMessage(text) {
  return {
    role: 'user',
    id: randomUUID(),
    source: { kind: `plugin:${name}`, plugin: name, form: 'advisory' },
    content: [{ type: 'text', text }],
  };
}

function filePathFrom(argumentsValue) {
  let args = argumentsValue;
  if (typeof args === 'string') {
    try {
      args = JSON.parse(args);
    } catch {
      return '';
    }
  }
  if (!args || typeof args !== 'object') return '';
  for (const key of FILE_KEYS) {
    const value = args[key];
    if (typeof value === 'string' && value.trim()) return value.trim();
  }
  return '';
}

/**
 * The patch text of an `apply_patch` call, or an empty string. Without this,
 * `apply_patch` looks like an edit tool with no path: the edit is never
 * scanned and the Stop pass has nothing to review.
 */
function patchTextFrom(toolName, argumentsValue) {
  if (!EDIT_TOOLS.has(toolName)) return '';
  let args = argumentsValue;
  if (typeof args === 'string') {
    try {
      args = JSON.parse(args);
    } catch {
      return '';
    }
  }
  if (!args || typeof args !== 'object') return '';
  for (const key of PATCH_KEYS) {
    const value = args[key];
    if (typeof value === 'string' && value.includes('*** ')) return value;
  }
  return '';
}

function sessionIdOf(agent) {
  const id = agent?.session?.id;
  if (id === undefined || id === null) return '';
  return String(id);
}

/**
 * The directory the Session works in. DSH records it on a service, and a
 * Session that moved directories has a header that names the original one, so
 * the service wins when it is mounted. `get(name, false)` reads it without
 * declaring it in `inject`, which keeps this plugin loadable in a profile that
 * mounts no working-directory service.
 */
function cwdOf(ctx, agent) {
  try {
    const service = ctx.get?.('workingDirectory', false);
    const current = service?.get?.(agent?.session);
    if (typeof current === 'string' && current) return current;
  } catch {
    // A service that cannot answer falls through to the header.
  }
  const cwd = agent?.session?.header?.cwd;
  return typeof cwd === 'string' && cwd ? cwd : process.cwd();
}

function positive(value, fallback) {
  return Number.isFinite(value) && value > 0 ? value : fallback;
}

function hashText(text) {
  return createHash('sha1').update(text).digest('hex');
}

/** Track one session id without letting the set grow with the process. */
function rememberSession(sessions, sessionId) {
  if (sessions.has(sessionId)) return;
  sessions.add(sessionId);
  if (sessions.size > MAX_SESSIONS) {
    const oldest = sessions.values().next().value;
    if (oldest !== undefined) sessions.delete(oldest);
  }
}

/** Record one text per session; false when this session already saw it. */
function rememberHash(delivered, sessionId, hash) {
  let hashes = delivered.get(sessionId);
  if (!hashes) {
    hashes = new Set();
    delivered.set(sessionId, hashes);
    if (delivered.size > MAX_SESSIONS) {
      const oldest = delivered.keys().next().value;
      if (oldest !== undefined) delivered.delete(oldest);
    }
  }
  if (hashes.has(hash)) return false;
  if (hashes.size >= MAX_HASHES_PER_SESSION) {
    const oldest = hashes.values().next().value;
    if (oldest !== undefined) hashes.delete(oldest);
  }
  hashes.add(hash);
  return true;
}
