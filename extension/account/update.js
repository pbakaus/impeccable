// A newer version for a copy Chrome won't update: the store build loaded unpacked from the app's download, the fallback
// if the store listing isn't live. The account server says what's latest (`/extension/v1/latest`: `{ version, url,
// page? }`); this decides whether to say so, and where to send the person: the page with the steps, else the download,
// and only ever on our own app or account server.

/** Whether dotted version `a` is later than `b` (Chrome's versions: up to four numbers). */
export function later(a, b) {
  const [x, y] = [a, b].map((v) => String(v).split('.').map((n) => Number.parseInt(n, 10) || 0));
  for (let i = 0; i < Math.max(x.length, y.length); i++) if ((x[i] ?? 0) !== (y[i] ?? 0)) return (x[i] ?? 0) > (y[i] ?? 0);
  return false;
}

/**
 * `{ version, link }` when `latest` is later than `version` and links somewhere of ours: the website `site`, the account
 * server `issuer`, or the app beside it (its `api.` host as `app.`, where the server puts the steps and the download);
 * else null.
 */
export function newerFrom(latest, version, site, issuer) {
  const app = new URL(issuer);
  app.hostname = app.hostname.replace(/^api\./, 'app.');
  const ours = (url) => {
    if (typeof url !== 'string') return null;
    try {
      const at = new URL(url, site);
      return at.protocol === 'https:' || /(^|\.)localhost$/.test(at.hostname) ? ([new URL(site).origin, new URL(issuer).origin, app.origin].includes(at.origin) ? at.href : null) : null;
    } catch { return null; }
  };
  const link = ours(latest?.page) ?? ours(latest?.url);
  return typeof latest?.version === 'string' && /^\d+(\.\d+){0,3}$/.test(latest.version) && link && later(latest.version, version) ? { version: latest.version, link } : null;
}

/**
 * What a kept answer of `issuer`'s (`{ issuer, at, latest }`) says now, for the version installed now: the notice or
 * null, weighed afresh so a copy updated in place since is told nothing about the version it already is (Greptile on
 * #1961). `undefined` when there's nothing to go on: another server's answer, or one older than `every`.
 */
export function keptNewer(kept, { issuer, now, every, version, site }) {
  if (kept?.issuer !== issuer || !(now - kept.at < every)) return undefined;
  return newerFrom(kept.latest, version, site, issuer);
}
