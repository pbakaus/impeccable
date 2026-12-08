// What this build carries, fixed when it is built. Load unpacked reads this file as it is: signing in to an account,
// and the staging and local hosts a developer walks against. The store build (scripts/lib/extension-manifests.js
// `stageStore`) writes it with all off, leaves the account's files out, and walks only from our app's production pages.
// `agent`: the person's own agent may act here, through the local bridge and by starting journeys on sites they always
// allow (REN-2053, REN-3189); the store build holds it until REN-2053's Pro check.
export const BUILD = { account: true, devHosts: true, agent: true };
