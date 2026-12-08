// What this build carries, fixed when it is built. Load unpacked reads this file as it is: signing in to an account,
// the staging and local hosts a developer walks against, and the person's own agent's line to the CLI (walks/agent.js).
// The store build (scripts/lib/extension-manifests.js `stageStore`) keeps the account and the agent's line (REN-2053,
// REN-3189: a core draw, ruled 8 Dec), held to production: only the developer hosts are off.
export const BUILD = { account: true, devHosts: true, agent: true };
