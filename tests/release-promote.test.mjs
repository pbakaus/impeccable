/**
 * scripts/release-promote.mjs (REN-2843): every gate against injected
 * effects, and the run against an in-memory GitHub. Nothing touches the
 * network, npm or a real repository.
 */
import { describe, it } from 'node:test';
import assert from 'node:assert/strict';
import { generateKeyPairSync } from 'node:crypto';
import { gates, getJson, promotePr, runPromotion, npmTags, fullReleases, packageDiffOk, bunLockDiffOk, withoutPublishConfig, bookkeeping, generatedPaths } from '../scripts/release-promote.mjs';
import { NeedsPerson } from '../scripts/release-pro.mjs';
import { signBundle, publicKeyHex } from '../scripts/sign-bundle.mjs';
import { movePointer, pointerJson, SITE } from '../scripts/release-finish.mjs';

const V = '4.14.0';
const TAG_SHA = 't'.repeat(40);
const GEN = ['.claude', '.agents', 'plugin'];
const PKG = `${JSON.stringify({ name: 'impeccable', version: V, publishConfig: { tag: 'beta' } }, null, 2)}\n`;
const PKG_STABLE = `${JSON.stringify({ name: 'impeccable', version: V }, null, 2)}\n`;
const SHA_A = `sha512-${'A'.repeat(86)}==`;
const SHA_B = `sha512-${'B'.repeat(86)}==`;
const makeBunLock = (engine, sha = SHA_A, extraPkg = {}) => `{
  "lockfileVersion": 1,
  "configVersion": 1,
  "workspaces": {
    "": {
      "name": "impeccable",
      "optionalDependencies": {
        "@impeccable/cli-darwin-arm64": "${engine}",
        "@impeccable/cli-darwin-x64": "${engine}",
        "@impeccable/cli-linux-arm64": "${engine}",
        "@impeccable/cli-linux-x64": "${engine}",
        "@impeccable/cli-windows-x64": "${engine}",
      },
    },
  },
  "packages": {
    "@impeccable/cli-darwin-arm64": ["@impeccable/cli-darwin-arm64@${engine}", "", { "os": "darwin", "cpu": "arm64", "bin": { "impeccable-darwin-arm64": "bin/impeccable" } }, "${sha}"],
    "@impeccable/cli-darwin-x64": ["@impeccable/cli-darwin-x64@${engine}", "", { "os": "darwin", "cpu": "x64", "bin": { "impeccable-darwin-x64": "bin/impeccable" } }, "${sha}"],
    "@impeccable/cli-linux-arm64": ["@impeccable/cli-linux-arm64@${engine}", "", { "os": "linux", "cpu": "arm64", "bin": { "impeccable-linux-arm64": "bin/impeccable" } }, "${sha}"],
    "@impeccable/cli-linux-x64": ["@impeccable/cli-linux-x64@${engine}", "", { "os": "linux", "cpu": "x64", "bin": { "impeccable-linux-x64": "bin/impeccable" } }, "${sha}"],
    "@impeccable/cli-windows-x64": ["@impeccable/cli-windows-x64@${engine}", "", { "os": "win32", "cpu": "x64", "bin": { "impeccable-windows-x64": "bin/impeccable.exe" } }, "${sha}"],
    "zod": ["zod@4.3.6", "", {}, "${SHA_A}"],${Object.entries(extraPkg).map(([k, v]) => `\n    ${JSON.stringify(k)}: ${JSON.stringify(v)},`).join('')}
  },
}\n`;
const LOCK_OLD = makeBunLock('0.1.42', SHA_A);
const LOCK_NEW = makeBunLock(V, SHA_B);

let t = 0;
const quick = { log: () => {}, sleep: async () => { t += 60_000; }, now: () => t };

/** Gate effects for a release that is ready to promote; `over` breaks one thing. */
function deps(over = {}) {
  const { privateKey, publicKey } = generateKeyPairSync('ed25519');
  const keys = { 'test-only': publicKeyHex(publicKey) };
  const zip = Buffer.from('the bundle bytes');
  const sig = signBundle(zip, V, privateKey, keys);
  const files = over.files ?? ['skill/scripts/engine-checksums.txt', '.claude/skills/impeccable/SKILL.md', 'package.json'];
  return {
    trustedKeys: keys,
    git: (...args) => {
      if (args[0] === 'rev-parse') { if (over.noTag) throw new Error('no tag'); return TAG_SHA; }
      if (args[0] === 'merge-base') { if (over.notAncestor) throw new Error('no'); return ''; }
      if (args[0] === 'diff') return files.join('\n');
      if (args[0] === 'show') {
        if (args[1].endsWith(':bun.lock')) return args[1].startsWith(TAG_SHA) ? LOCK_OLD : (over.headLock ?? LOCK_NEW);
        return args[1].startsWith(TAG_SHA) ? PKG : (over.headPkg ?? PKG_STABLE);
      }
      throw new Error(`git ${args.join(' ')}`);
    },
    engineVersion: () => V,
    ...(over.engineIntegrities ? { engineIntegrities: async () => over.engineIntegrities } : {}),
    generated: () => GEN,
    checkEngine: async () => (over.engineMissing ? { ok: false, missing: [{ what: `engine-checksums.txt line for ${V}` }] } : { ok: true, missing: [] }),
    checkProRules: async () => (over.proRulesMissing ? { ok: false, message: `Refusing to publish impeccable: production Pro rules for engine ${V} are not published yet.` } : { ok: true, message: `Production Pro rules for engine ${V} are published (5 targets).` }),
    release: async (tag) => (over.missingRelease === tag ? null : { tag_name: tag }),
    bundle: async () => ({ zip: over.tampered ? Buffer.from('other bytes') : zip, sig }),
    npm: async () => ({ versions: { [V]: {} }, 'dist-tags': { latest: '4.13.1', beta: over.npmBeta ?? V } }),
    site: async () => ({ skills: over.stable ?? '4.13.1', ...(over.siteBeta === null ? {} : { beta: over.siteBeta ?? V }) }),
    environment: async () => (over.unprotectedEnv ? { ok: false, reviewers: [], reason: 'no required_reviewers' } : { ok: true, reviewers: ['pbakaus'] }),
  };
}

const run = (over) => gates({ version: V, deps: deps(over) });
const failing = (r) => r.gates.filter((g) => !g.ok).map((g) => g.id);

describe('promotion gates', () => {
  it('a release that is ready passes every gate', async () => {
    const r = await run();
    assert.deepEqual(failing(r), []);
    assert.match(r.sha256, /^[0-9a-f]{64}$/);
  });

  it('each broken precondition fails exactly its own gate', async () => {
    const cases = [
      [{ noTag: true }, ['tag', 'branch-diff']],
      [{ notAncestor: true }, ['tag']],
      [{ files: ['skill/SKILL.src.md'] }, ['branch-diff']],
      [{ files: ['bun.lock'], headLock: makeBunLock(V, SHA_B, { evil: ['evil@1.0.0', '', {}, SHA_B] }) }, ['branch-diff']],
      [{ headPkg: `${JSON.stringify({ name: 'impeccable', version: '4.14.1' }, null, 2)}\n` }, ['branch-diff']],
      [{ engineMissing: true }, ['engine']],
      [{ proRulesMissing: true }, ['pro-rules']],
      [{ missingRelease: `engine-v${V}` }, ['releases']],
      [{ tampered: true }, ['bundle']],
      [{ npmBeta: '4.13.2' }, ['beta-agrees']],
      [{ stable: '4.15.0' }, ['not-older']],
      [{ unprotectedEnv: true }, ['environment']],
    ];
    for (const [over, ids] of cases) assert.deepEqual(failing(await run(over)), ids, JSON.stringify(over));
  });

  it('no beta pointer passes, and a rerun after npm beta moved passes', async () => {
    assert.deepEqual(failing(await run({ siteBeta: null })), []);
    assert.deepEqual(failing(await run({ siteBeta: '4.13.2', npmBeta: V })), []);
  });

  it('getJson sends Authorization strictly to api.github.com and never to npm or site hosts', async () => {
    const seen = [];
    const fetchImpl = async (url, init) => {
      seen.push({ url, auth: init.headers.authorization ?? null });
      return { ok: true, status: 200, json: async () => ({ ok: true }) };
    };
    await getJson('https://api.github.com/repos/pbakaus/impeccable/releases/tags/skill-v4.13.7', { token: 'ghs_secret', fetchImpl });
    await getJson('https://registry.npmjs.org/impeccable', { token: 'ghs_secret', fetchImpl });
    await getJson('https://impeccable.style/api/version', { token: 'ghs_secret', fetchImpl });
    assert.equal(seen[0].auth, 'Bearer ghs_secret');
    assert.equal(seen[1].auth, null);
    assert.equal(seen[2].auth, null);
  });
});

describe('promotion pieces', () => {
  it('package.json may lose only publishConfig, and is rewritten in its own format', () => {
    assert.ok(packageDiffOk(PKG, PKG_STABLE));
    assert.ok(!packageDiffOk(PKG, PKG_STABLE.replace(V, '4.14.1')));
    assert.equal(withoutPublishConfig(PKG), PKG_STABLE);
    assert.equal(withoutPublishConfig(PKG_STABLE), null);
    assert.throws(() => withoutPublishConfig(JSON.stringify({ publishConfig: {} })), NeedsPerson);
  });

  it('bookkeeping is the checksums, package.json, bun.lock and the generated copies, nothing else', () => {
    for (const f of ['skill/scripts/engine-checksums.txt', 'package.json', 'bun.lock', '.claude/skills/x.md', 'plugin/skills/impeccable/SKILL.md']) assert.ok(bookkeeping(f, GEN), f);
    for (const f of ['skill/SKILL.src.md', 'crates/context/src/lib.rs', '.claudex/a', 'ENGINE_VERSION']) assert.ok(!bookkeeping(f, GEN), f);
  });

  it('bun.lock may update only the five @impeccable/cli-* entries to the pinned engine', () => {
    assert.ok(bunLockDiffOk(LOCK_OLD, LOCK_NEW, V));
    assert.ok(!bunLockDiffOk(LOCK_OLD, LOCK_NEW, '9.9.9'), 'wrong engine version');
    assert.ok(!bunLockDiffOk(LOCK_OLD, makeBunLock(V, SHA_B, { evil: ['evil@1.0.0', '', {}, SHA_B] }), V), 'added package');
    assert.ok(!bunLockDiffOk(LOCK_OLD, LOCK_NEW.replace('zod@4.3.6', 'zod@4.3.7'), V), 'unrelated package changed');
    assert.ok(!bunLockDiffOk(LOCK_OLD, LOCK_NEW.replace(`"@impeccable/cli-linux-x64@${V}", ""`, `"@impeccable/cli-linux-x64@${V}", "https://evil.test/x.tgz"`), V), 'non-empty registry slot');
    assert.ok(!bunLockDiffOk(LOCK_OLD, LOCK_NEW.replace('"cpu": "arm64"', '"cpu": "arm64", "scripts": { "postinstall": "x" }'), V), 'changed package metadata');
    assert.ok(!bunLockDiffOk(LOCK_OLD, LOCK_NEW.replace(SHA_B, 'sha512-notvalid'), V), 'malformed integrity');
    assert.ok(!bunLockDiffOk(LOCK_OLD, `// comment\n${LOCK_NEW}`, V), 'comments rejected');
    assert.ok(!bunLockDiffOk(LOCK_OLD, LOCK_NEW.replace('"zod":', '"zod": ["zod@4.3.6", "", {}, "' + SHA_A + '"],\n    "zod":'), V), 'duplicate keys rejected');
    const goodIntegrities = Object.fromEntries(
      ['darwin-arm64', 'darwin-x64', 'linux-x64', 'linux-arm64', 'windows-x64'].map((t) => [`@impeccable/cli-${t}`, SHA_B]),
    );
    assert.ok(bunLockDiffOk(LOCK_OLD, LOCK_NEW, V, goodIntegrities), 'matching npm dist.integrity passes');
    assert.ok(!bunLockDiffOk(LOCK_OLD, LOCK_NEW, V, { ...goodIntegrities, '@impeccable/cli-linux-x64': SHA_A }), 'mismatched npm dist.integrity fails');
  });

  it('a branch with a valid @impeccable/cli-* bun.lock update passes gates only when npm dist.integrity matches', async () => {
    const matching = Object.fromEntries(
      ['darwin-arm64', 'darwin-x64', 'linux-x64', 'linux-arm64', 'windows-x64'].map((t) => [`@impeccable/cli-${t}`, SHA_B]),
    );
    assert.deepEqual(failing(await run({ files: ['package.json', 'bun.lock'], engineIntegrities: matching })), []);
    const mismatched = { ...matching, '@impeccable/cli-linux-x64': SHA_A };
    assert.deepEqual(failing(await run({ files: ['package.json', 'bun.lock'], engineIntegrities: mismatched })), ['branch-diff']);
  });

  it('reads GENERATED_PATHS from the sync workflow', () => {
    const paths = generatedPaths(new URL('..', import.meta.url).pathname);
    assert.ok(paths.includes('.claude') && paths.includes('.agents'), paths.join(' '));
  });

  it('npm: moves latest and a lower beta, supports OIDC without a token, skips what is done, and asks for the one command when neither is available', () => {
    const calls = [];
    let tags = { latest: '4.13.1', beta: '4.13.2' };
    const npm = (args) => {
      calls.push(args.join(' '));
      if (args[0] === 'view') return JSON.stringify(tags);
      tags = { ...tags, [args[3]]: V };
      return '';
    };
    assert.throws(() => npmTags(V, { npm, token: '', oidc: false, log: () => {} }), (e) => e instanceof NeedsPerson && /npm dist-tag add impeccable@4\.14\.0 latest/.test(e.message));
    assert.deepEqual(npmTags(V, { npm, token: '', oidc: true, log: () => {} }), ['latest', 'beta']);
    assert.deepEqual(npmTags(V, { npm, token: '', oidc: false, log: () => {} }), [], 'a rerun needs no token');
    tags = { latest: '4.13.1', beta: '4.15.0' };
    assert.deepEqual(npmTags(V, { npm, token: 'x', oidc: false, log: () => {} }), ['latest'], 'a newer beta stays');
    tags = { latest: '4.13.1', beta: '4.15.0' };
    const failingOidc = (args) => {
      if (args[0] === 'view') return JSON.stringify(tags);
      throw new Error('E403 dist-tag disabled');
    };
    assert.throws(
      () => npmTags(V, { npm: failingOidc, token: '', oidc: true, log: () => {} }),
      (e) => e instanceof NeedsPerson && /Allow npm dist-tag/.test(e.message) && /npm dist-tag add impeccable@4\.14\.0 latest/.test(e.message),
    );
  });
});

/** An in-memory pbakaus/impeccable for the promote PR and the releases. */
const PINNED = 'c'.repeat(40);
const OWN = 'h'.repeat(40);
function fakeImpeccable({ conflict = false, checks = 'success', extraFile, alreadyMerged = false, moved = false, alreadyDropped = false, headPkg, withLock = false, headLock } = {}) {
  const s = {
    // package.json at each commit: the tag and the pinned head carry the beta publishConfig.
    pkgs: { [TAG_SHA]: PKG, [PINNED]: PKG, ...(alreadyDropped ? { [OWN]: PKG_STABLE } : {}) },
    locks: { [TAG_SHA]: LOCK_OLD, [PINNED]: headLock ?? LOCK_NEW, [OWN]: headLock ?? LOCK_NEW },
    head: alreadyDropped ? OWN : moved ? 'm'.repeat(40) : PINNED,
    merged: alreadyMerged, prs: [], patches: [], calls: [],
    releases: { [`engine-v${V}`]: { id: 1, prerelease: true }, [`skill-v${V}`]: { id: 3, prerelease: true } },
  };
  const api = async (method, route, body) => {
    s.calls.push(`${method} ${route.split('?')[0]}`);
    if (method === 'GET' && route.startsWith('/repos/pbakaus/impeccable/compare/main...')) return { status: s.merged ? 'behind' : 'ahead' };
    if (method === 'GET' && route.startsWith(`/repos/pbakaus/impeccable/compare/${PINNED}...`)) {
      return s.head === OWN ? { status: 'ahead', ahead_by: 1, files: [{ filename: 'package.json' }] } : { status: 'diverged', ahead_by: 3, files: [{ filename: 'crates/x.rs' }] };
    }
    if (method === 'GET' && route.startsWith(`/repos/pbakaus/impeccable/compare/${TAG_SHA}...`)) {
      return { files: ['skill/scripts/engine-checksums.txt', 'package.json', '.claude/skills/impeccable/SKILL.md', ...(withLock ? ['bun.lock'] : []), ...(extraFile ? [extraFile] : [])].map((filename) => ({ filename })) };
    }
    if (method === 'GET' && route.includes('/git/ref/heads/')) return { object: { sha: s.head } };
    const pkgAt = route.match(/\/contents\/package\.json\?ref=(.+)$/);
    if (method === 'GET' && pkgAt) {
      const text = s.pkgs[decodeURIComponent(pkgAt[1])];
      if (text === undefined) { const e = new Error('404'); e.status = 404; throw e; }
      return { content: Buffer.from(text).toString('base64'), sha: 'blob' };
    }
    const lockAt = route.match(/\/contents\/bun\.lock\?ref=(.+)$/);
    if (method === 'GET' && lockAt) {
      const text = s.locks[decodeURIComponent(lockAt[1])];
      if (text === undefined) { const e = new Error('404'); e.status = 404; throw e; }
      return { content: Buffer.from(text).toString('base64'), sha: 'lock-blob' };
    }
    if (method === 'PUT' && route.endsWith('/contents/package.json')) {
      s.pkgs[OWN] = headPkg ?? Buffer.from(body.content, 'base64').toString('utf8');
      s.head = OWN;
      return { commit: { sha: OWN, parents: [{ sha: PINNED }] } };
    }
    if (method === 'GET' && route.includes('/pulls?')) return s.prs;
    if (method === 'POST' && route.endsWith('/pulls')) {
      const pr = { number: 9, node_id: 'PR_9', head: { sha: s.head } };
      s.prs.push(pr);
      return pr;
    }
    if (method === 'GET' && route.endsWith('/pulls/9')) return { number: 9, node_id: 'PR_9', head: { sha: s.head }, mergeable: !conflict, mergeable_state: conflict ? 'dirty' : 'clean', state: s.merged ? 'closed' : 'open', merged: s.merged };
    if (method === 'GET' && route.includes('/check-runs')) return { check_runs: [{ name: 'test', status: 'completed', conclusion: checks }] };
    if (method === 'PUT' && route.endsWith('/pulls/9/merge')) {
      assert.equal(body.sha, s.head);
      assert.equal(body.merge_method, 'merge');
      s.merged = true;
      return {};
    }
    const tag = route.match(/\/releases\/tags\/(.+)$/);
    if (method === 'GET' && tag) return s.releases[tag[1]];
    const rel = route.match(/\/releases\/(\d+)$/);
    if (method === 'PATCH' && rel) {
      const r = Object.values(s.releases).find((x) => x.id === Number(rel[1]));
      Object.assign(r, { prerelease: body.prerelease });
      s.patches.push([Number(rel[1]), body.make_latest]);
      return r;
    }
    throw new Error(`unexpected ${method} ${route}`);
  };
  return { api, s };
}

describe('promotion run', () => {
  const pr = (api, extra = {}) => promotePr(api, { version: V, engine: V, branch: `release/skill-${V}`, tagSha: TAG_SHA, pinnedSha: PINNED, generated: GEN, ticket: 'REN-2843', ...quick, ...extra });

  it('drops publishConfig on the pinned commit, opens the PR and merges exactly that head', async () => {
    const { api, s } = fakeImpeccable();
    await pr(api);
    assert.equal(s.pkgs[OWN], PKG_STABLE);
    assert.equal(s.merged, true);
  });

  it('merges a promote PR whose bun.lock updated only the five @impeccable/cli-* entries', async () => {
    const { api, s } = fakeImpeccable({ withLock: true });
    await pr(api);
    assert.equal(s.merged, true);
  });

  it('skips everything when main already contains the branch', async () => {
    const { api, s } = fakeImpeccable({ alreadyMerged: true });
    await pr(api);
    assert.deepEqual(s.calls, [`GET /repos/pbakaus/impeccable/compare/main...release%2Fskill-${V}`]);
  });

  it('a rerun accepts only its own publishConfig commit on the pinned one', async () => {
    const { api, s } = fakeImpeccable({ alreadyDropped: true });
    await pr(api);
    assert.equal(s.merged, true);
    assert.ok(!s.calls.includes('PUT /repos/pbakaus/impeccable/contents/package.json'), 'not dropped twice');
  });

  it('a branch that moved after the gates, a conflict, a red check, a stray file or a changed package.json stops for a person and never merges', async () => {
    for (const [opts, why] of [
      [{ moved: true }, /moved since the gates checked it/],
      [{ conflict: true }, /does not merge cleanly/],
      [{ checks: 'failure' }, /checks failed/],
      [{ extraFile: 'crates/x.rs' }, /more than bookkeeping/],
      [{ withLock: true, headLock: makeBunLock(V, SHA_B, { evil: ['evil@1.0.0', '', {}, SHA_B] }) }, /beyond @impeccable\/cli-\*/],
      [{ headPkg: `${JSON.stringify({ name: 'impeccable', version: V, scripts: { postinstall: 'x' } }, null, 2)}\n` }, /beyond publishConfig/],
    ]) {
      const { api, s } = fakeImpeccable(opts);
      await assert.rejects(pr(api), (e) => e instanceof NeedsPerson && why.test(e.message), JSON.stringify(opts));
      assert.equal(s.merged, false);
    }
  });

  it('refuses to run without the commit the gates checked', async () => {
    const { api } = fakeImpeccable();
    await assert.rejects(pr(api, { pinnedSha: undefined }), /needs the commit the gates checked/);
  });

  it('refuses to promote or tag npm when production Pro rules are missing', async () => {
    const { api, s } = fakeImpeccable();
    let npmCalled = false;
    await assert.rejects(
      runPromotion({
        version: V,
        branch: `release/skill-${V}`,
        notify: false,
        ticket: 'TEST-1',
        sha256: 'a'.repeat(64),
        engine: V,
        tagSha: TAG_SHA,
        pinnedSha: PINNED,
        generated: GEN,
        impeccable: api,
        site: api,
        checkProRules: async () => ({ ok: false, message: `Refusing to publish impeccable: production Pro rules for engine ${V} are not published yet.` }),
        npm: { npm: () => { npmCalled = true; return '{}'; } },
        ...quick,
      }),
      (e) => e instanceof NeedsPerson && /Refusing to publish impeccable: production Pro rules for engine 4\.14\.0 are not published yet\./.test(e.message),
    );
    assert.equal(npmCalled, false);
    assert.equal(s.calls.length, 0);
  });

  it('makes engine-v and skill-v full releases (cli-v retired), skill-v latest, and a rerun changes only skill-v', async () => {
    const { api, s } = fakeImpeccable();
    await fullReleases(api, { version: V, engine: V, log: () => {} });
    assert.deepEqual(s.patches, [[1, 'false'], [3, 'true']]);
    s.patches.length = 0;
    await fullReleases(api, { version: V, engine: V, log: () => {} });
    assert.deepEqual(s.patches, [[3, 'true']]);
  });
});

describe('stable pointer', () => {
  /** A fake impeccable-site with a pointer on main. */
  function fakeSite(stable = '4.13.1') {
    const files = { 'published-skill.json': pointerJson(stable, 'a'.repeat(64)) };
    const branches = {};
    let merged = false;
    const api = async (method, route, body) => {
      const c = route.match(/\/contents\/([^?]+)(?:\?ref=(.+))?$/);
      if (c && method === 'GET') {
        const ref = decodeURIComponent(c[2]);
        const text = (ref === 'main' || ref === 'm') ? files[c[1]] : (ref === 'p' ? Object.values(branches).at(-1)?.[c[1]] : branches[ref]?.[c[1]]);
        if (text === undefined) { const e = new Error('404'); e.status = 404; throw e; }
        return { content: Buffer.from(text).toString('base64'), sha: 'x' };
      }
      if (c && method === 'PUT') { (branches[body.branch] ??= {})[c[1]] = Buffer.from(body.content, 'base64').toString(); return {}; }
      if (route.endsWith('/git/ref/heads/main')) return { object: { sha: 'm' } };
      if (route.endsWith('/git/refs')) { branches[body.ref.replace('refs/heads/', '')] = {}; return {}; }
      if (route.includes('/pulls?')) return [];
      if (method === 'POST' && route.endsWith('/pulls')) return { number: 5, base: { sha: 'm', ref: 'main', repo: { full_name: SITE } }, head: { sha: 'p', repo: { full_name: SITE } }, branch: body.head, title: body.title };
      if (route.includes('/compare/')) return { files: [{ filename: 'published-skill.json' }] };
      if (route.endsWith('/pulls/5')) return { number: 5, node_id: 'S5', base: { sha: 'm', ref: 'main', repo: { full_name: SITE } }, head: { sha: 'p', repo: { full_name: SITE } }, state: merged ? 'closed' : 'open', merged };
      if (route.includes('/check-runs')) return { check_runs: [{ name: 'build', status: 'completed', conclusion: 'success' }] };
      if (route.endsWith('/pulls/5/merge')) { merged = true; Object.assign(files, Object.values(branches).at(-1)); return {}; }
      throw new Error(`unexpected ${method} ${route}`);
    };
    return { api, files };
  }
  const SUM = 'b'.repeat(64);

  it('a quiet promote writes quiet and waits until /api/version names it quiet', async () => {
    const { api, files } = fakeSite();
    const served = async () => ({ skills: V, quiet: V });
    await movePointer(api, { channel: 'stable', version: V, sha256: SUM, quiet: true, ticket: 'REN-2843', served, ...quick });
    assert.deepEqual(JSON.parse(files['published-skill.json']), { skills: V, sha256: SUM, quiet: true });
  });

  it('a notifying promote does not accept a still-quiet site, and refuses an older version', async () => {
    const { api } = fakeSite();
    await assert.rejects(movePointer(api, { channel: 'stable', version: V, sha256: SUM, served: async () => ({ skills: V, quiet: V }), ...quick }), /timed out/);
    const older = fakeSite('4.15.0');
    await assert.rejects(movePointer(older.api, { channel: 'stable', version: V, sha256: SUM, served: async () => ({}), ...quick }), /older than stable 4\.15\.0/);
  });
});
