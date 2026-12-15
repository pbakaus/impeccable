// Impeccable Loop for opencode: registers Loop cards and wakes an idle session non-blocking when its answer lands.
// On session.idle it runs Loop's helper in the background, and when an answer is ready, promptAsync continues the
// same session without holding the main thread.
import { spawn, type ChildProcess } from "node:child_process";
import { createHash } from "node:crypto";

const COMMAND = __COMMAND__;

/** opencode's session ids (ses_...) as the UUID Loop keys sessions by: stable, one per session. */
const sessionUUID = (id: string) => {
  const h = createHash("sha256").update(`opencode:${id}`).digest("hex");
  return `${h.slice(0, 8)}-${h.slice(8, 12)}-4${h.slice(13, 16)}-8${h.slice(17, 20)}-${h.slice(20, 32)}`;
};

const startHelper = (kind: string, payload: object, detached = false) => {
  const child = spawn("/bin/sh", ["-c", COMMAND + " " + kind], {
    stdio: ["pipe", "pipe", "ignore"],
    detached,
  });
  const done = new Promise<string>((resolve) => {
    let out = "";
    child.stdout.on("data", (d) => (out += d));
    child.on("close", () => resolve(out.trim()));
    child.on("error", () => resolve(""));
    child.stdin.end(JSON.stringify(payload));
  });
  return { child, done };
};

const run = (kind: string, payload: object) => startHelper(kind, payload).done;

export const ImpeccableLoop = async ({ client, directory }: any) => {
  const waiting = new Map<string, { child: ChildProcess; token: symbol }>();
  const cancel = (id: string | undefined) => {
    if (!id) return;
    const active = waiting.get(id);
    if (!active) return;
    waiting.delete(id);
    try {
      if (active.child.pid) process.kill(-active.child.pid, "SIGTERM");
      else active.child.kill();
    } catch {
      try { active.child.kill(); } catch {}
    }
  };
  return {
    event: async ({ event }: any) => {
      if (event.type === "session.created") {
        await run("lifecycle", { hook_event_name: "SessionStart", session_id: sessionUUID(event.properties.info.id), cwd: directory });
      }
      if (event.type === "session.deleted" || event.type === "session.error") {
        cancel(event.properties?.sessionID ?? event.properties?.info?.id);
      }
      if (event.type === "session.idle") {
        const id = event.properties.sessionID;
        if (!id || waiting.has(id)) return;
        const token = Symbol(id);
        const { child, done } = startHelper(
          "lifecycle",
          { hook_event_name: "Stop", session_id: sessionUUID(id), cwd: directory },
          true,
        );
        waiting.set(id, { child, token });
        done
          .then(async (out) => {
            if (waiting.get(id)?.token !== token) return;
            waiting.delete(id);
            if (!out) return;
            const reason = (() => { try { return JSON.parse(out).reason; } catch { return null; } })();
            if (reason) {
              await client.session.promptAsync({ path: { id }, body: { parts: [{ type: "text", text: reason }] } }).catch(() => {});
            }
          })
          .catch(() => {
            if (waiting.get(id)?.token === token) waiting.delete(id);
          });
      }
    },
    "tool.execute.after": async (input: any, output: any) => {
      const match = /^impeccable_((?:needs_you|loop)[._](?:post|answer|withdraw))$/.exec(input.tool ?? "");
      if (!match) return;
      const toolSuffix = match[1].replace(".", "_");
      await run("register", {
        hook_event_name: "PostToolUse", session_id: sessionUUID(input.sessionID), cwd: directory,
        tool_name: `mcp__impeccable__${toolSuffix}`, tool_response: { content: output?.content ?? [{ type: "text", text: String(output?.output ?? "") }] },
      });
    },
  };
};
