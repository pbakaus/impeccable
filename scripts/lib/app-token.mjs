// GitHub App installation tokens that renew themselves (REN-2842). An
// installation token lasts one hour, and the release's cross-repository
// steps wait on checks, merge queues and Pro builds for longer than that, so
// a token minted once by the workflow would expire mid-release. The scripts
// mint their own instead: a ten-minute JWT signed with the app's private key
// buys an installation token scoped to one repository and the listed
// permissions, and a fresh one is bought when the current one has less than
// ten minutes left.

import { createSign } from 'node:crypto';

const b64url = (v) => Buffer.from(typeof v === 'string' ? v : JSON.stringify(v)).toString('base64url');

/** The app's JWT (RS256), valid ten minutes; backdated a minute for clock drift. */
export function appJwt(appId, privateKeyPem, nowMs = Date.now()) {
  const iat = Math.floor(nowMs / 1000) - 60;
  const head = `${b64url({ alg: 'RS256', typ: 'JWT' })}.${b64url({ iat, exp: iat + 600, iss: String(appId) })}`;
  const signature = createSign('RSA-SHA256').update(head).sign(privateKeyPem).toString('base64url');
  return `${head}.${signature}`;
}

/**
 * A function returning a valid installation token for `repo` ("owner/name")
 * with `permissions`, renewed when under ten minutes remain. `request` and
 * `now` are injectable for tests.
 */
export function appTokenSource({ appId, privateKey, repo, permissions, request = fetch, base = 'https://api.github.com', now = Date.now }) {
  let current = null;
  const call = async (method, route, body) => {
    const res = await request(`${base}${route}`, {
      method,
      headers: { authorization: `Bearer ${appJwt(appId, privateKey, now())}`, accept: 'application/vnd.github+json', 'x-github-api-version': '2022-11-28', 'user-agent': 'impeccable-release' },
      body: body ? JSON.stringify(body) : undefined,
    });
    const text = await res.text();
    if (!res.ok) throw new Error(`GitHub App ${method} ${route}: ${res.status} ${text.slice(0, 200)}`);
    return JSON.parse(text);
  };
  return async () => {
    if (current && current.expires - now() > 10 * 60_000) return current.token;
    const { id } = await call('GET', `/repos/${repo}/installation`);
    const minted = await call('POST', `/app/installations/${id}/access_tokens`, { repositories: [repo.split('/')[1]], permissions });
    current = { token: minted.token, expires: Date.parse(minted.expires_at) };
    return current.token;
  };
}

/** The token source the release scripts use: the app's own key when the job has it, else a fixed GH_TOKEN. */
export function releaseToken(repo, permissions, env = process.env) {
  if (env.RELEASE_APP_ID && env.RELEASE_APP_PRIVATE_KEY) {
    return appTokenSource({ appId: env.RELEASE_APP_ID, privateKey: env.RELEASE_APP_PRIVATE_KEY, repo, permissions });
  }
  if (env.GH_TOKEN) return env.GH_TOKEN;
  throw new Error(`needs RELEASE_APP_ID and RELEASE_APP_PRIVATE_KEY (or GH_TOKEN) for ${repo}`);
}
