// What this build carries, fixed when it is built. Load unpacked reads this file as it is: signing in to an account,
// the staging and local hosts a developer walks against, and the person's own agent: through the local bridge
// (walks/agent.js) and by starting journeys on sites they always allow. The store build
// (scripts/lib/extension-manifests.js `stageStore`) keeps the account and the agent (REN-2053, REN-3189: a core
// draw, ruled 8 Dec), held to production: only the developer hosts are off. `walks`: persona journeys
// in this browser; the walks-held store build (extension-no-walks.zip, the fallback if the guard isn't cleared for the
// store in time) has them and the agent off, and asks for none of their permissions.
export const BUILD = { account: true, devHosts: true, agent: true, walks: true };
