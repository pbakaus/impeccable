// What this build carries, fixed when it is built. Load unpacked reads this file as it is: signing in to an account,
// the staging and local hosts a developer walks against, and the person's own agent's line to the CLI (walks/agent.js).
// The store build (scripts/lib/extension-manifests.js `stageStore`) keeps the account, held to production, and writes
// the other two off: the agent's line waits for its Pro check (REN-2053).
export const BUILD = { account: true, devHosts: true, agent: true };
