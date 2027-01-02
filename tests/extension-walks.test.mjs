import { after, describe, it } from 'node:test';
import { createHash } from 'node:crypto';
import assert from 'node:assert/strict';
import { existsSync, mkdtempSync, readFileSync, readdirSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { fileURLToPath, pathToFileURL } from 'node:url';
import path from 'node:path';
import vm from 'node:vm';
import zlib from 'node:zlib';

import { readAgentHandoff, readHandoff, readStartedHandoff, resultLink } from '../extension/walks/handoff.js';
import { MAX_OTHER_SITES, MAX_SITE_QUESTIONS, admit, onlyThisTab, verdict } from '../extension/walks/guard.js';
import { isSignInPage, lookInPage } from '../extension/walks/signin.js';
import { listen } from '../extension/walks/panel/voice.js';
import { reduce } from '../extension/walks/view.js';
import { WALK_PERMISSIONS, firefoxManifest, isStoreFile, moduleReferences, stageFirefox, stageStore, storeManifest } from '../scripts/lib/extension-manifests.js';

const ROOT = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');
const MANIFEST = JSON.parse(readFileSync(path.join(ROOT, 'extension/manifest.json'), 'utf8'));
/** The store and Firefox trees, each staged once as scripts/build-extension.js stages it. */
const staged = {};
const stageOnce = (name, make) => () => (staged[name] ??= (() => {
  const root = path.join(mkdtempSync(path.join(tmpdir(), 'impeccable-store-')), 'extension');
  make(path.join(ROOT, 'extension'), root);
  return root;
})());
const STORE = stageOnce('main', stageStore);
const FIREFOX = stageOnce('firefox', stageFirefox);
after(() => { for (const root of Object.values(staged)) rmSync(path.dirname(root), { recursive: true, force: true }); });

const PAGE = 'https://app.impeccable.style/app/acme/outings/o1';
const block = (over = {}) => ({
  v: 1,
  outing: 'o1',
  socket: 'wss://impeccable.reviews/api/outings/o1/socket',
  ticket: 'ticket-0123456789',
  persona: { name: 'Mira', role: '' },
  errand: { name: '', goal: 'Add a to-do, then delete it.', doneWhen: [] },
  url: 'http://localhost:3000/',
  allow: [],
  ...over,
});

// Values the web app holds too. A change here must be made on the web app's side as well: this table fails so the
// author goes and looks.
describe('walk contract with the web app', () => {
  const source = (file) => readFileSync(path.join(ROOT, 'extension/walks', file), 'utf8');
  for (const [what, file, pattern, expected] of [
    ['protocol number', 'worker.js', /const PROTOCOL = (.+);/, '2'],
    ['socket subprotocol', 'worker.js', /const SUBPROTOCOL = (.+);/, "'impeccable-outing'"],
    ['part size', 'worker.js', /const PART_CHARS = (.+);/, '256 * 1024'],
    ['close reasons', 'link.js', /const CLOSED = (.+);/, "{ replaced: 'replaced', over: 'outing over', cancelled: 'cancelled', undriven: 'no driver came', switchedOff: 'switched off' }"],
    ['field limits', 'handoff.js', /const MAX = (.+);/, '{ name: 120, role: 200, errand: 120, goal: 2000, check: 300 }'],
    ['device names', 'handoff.js', /const DEVICES = (.+);/, "['desktop', 'mobile', 'tablet']"],
    ['capabilities', 'worker.js', /const CAN = (.+);/, "['tab', 'ask', 'go', 'upload', 'hold', 'submit-ask', 'helpers', 'hears', 'cover', 'q', 'opened-go']"],
    ['most other sites a walk may go to', 'guard.js', /const MAX_OTHER_SITES = (.+);/, '8'],
  ]) {
    it(`keeps the ${what}`, () => { assert.equal(source(file).match(pattern)?.[1], expected); });
  }

  it('offers the persona options the CLI does', async () => {
    const { default: options } = await import('../extension/walks/persona-options.js');
    assert.deepEqual(options, JSON.parse(source('persona-options.json')));
  });
});

// A journey the person's own agent started, handed over with no page (REN-3189): walked only on sites they always allow.
describe('agent journey hand-off', () => {
  // Codex's read: the gate must exist in the builds themselves, not only in tests that pass `auto` in.
  // The store build carries it too, let in only while signed in with Pro (walks/agent.js `admit`, REN-2053).
  it('lets the person’s agent act in the build loaded unpacked and in the store build', async () => {
    const dev = await import(pathToFileURL(path.join(ROOT, 'extension/shared/build.js')).href);
    const store = await import(pathToFileURL(path.join(STORE(), 'shared/build.js')).href);
    assert.deepEqual([dev.BUILD.agent, store.BUILD.agent], [true, true]);
  });

  const always = ['http://localhost:3000', 'https://shop.example'];
  it('takes a block whose start and every site it may drive are always allowed, its socket on our server', () => {
    const read = readAgentHandoff(JSON.stringify(block({ allow: ['https://shop.example'] })), undefined, always);
    assert.deepEqual([read.ok, read.handoff?.site], [true, 'http://localhost:3000']);
  });
  for (const [label, over, sites, why] of [
    ['a start on a site not always allowed', { url: 'http://localhost:4000/' }, always, 'url'],
    ['a site it may drive that is not always allowed', { allow: ['https://pay.example'] }, always, 'url'],
    ['any start, with nothing always allowed', {}, [], 'url'],
    ['one of our own pages', { url: 'https://app.impeccable.style/app/acme' }, [...always, 'https://app.impeccable.style'], 'url'],
    // Nor our own app as a site it may drive, though the person always allows it (cross-model read).
    ['our own app as a site it may drive', { allow: ['https://app.impeccable-staging.style'] }, [...always, 'https://app.impeccable-staging.style'], 'url'],
    ['a socket on another host', { socket: 'wss://example.com/api/outings/o1/socket' }, always, 'socket'],
  ]) {
    it(`refuses ${label}`, () => {
      assert.deepEqual(readAgentHandoff(JSON.stringify(block(over)), undefined, sites), { ok: false, why });
    });
  }
});

describe('walk hand-off', () => {
  it('takes a block from our walk page, with the socket on its paired host', () => {
    const read = readHandoff(JSON.stringify(block()), PAGE);
    assert.equal(read.ok, true);
    assert.equal(read.handoff.site, 'http://localhost:3000');
    // How the persona sees the page is kept for the sight filter (sight.js).
    assert.equal(readHandoff(JSON.stringify(block({ persona: { name: 'Robert', role: '', sees: 'older-eyes' } })), PAGE).handoff.persona.sees, 'older-eyes');
  });

  // The store build takes a walk from our production pages alone; the build loaded unpacked, from staging too, and
  // from this machine only on the port of the local account server the person chose. A walk the account worker
  // started, on the same socket, follows the same rule.
  const LOCAL = 'http://api.localhost:8794';
  for (const [label, page, socket, server, unpacked] of [
    ['production', PAGE, block().socket, undefined, true],
    ['staging', 'https://app.impeccable-staging.style/app/acme/outings/o1', 'wss://impeccable-staging.style/api/outings/o1/socket', undefined, true],
    ['this machine', 'http://app.localhost:8794/app/acme/outings/o1', 'ws://localhost:8794/api/outings/o1/socket', LOCAL, true],
    ['this machine without the app host', 'http://localhost:8794/app/acme/outings/o1', 'ws://localhost:8794/api/outings/o1/socket', LOCAL, true],
    ['this machine on another port than the chosen server', 'http://localhost:9000/app/acme/outings/o1', 'ws://localhost:9000/api/outings/o1/socket', LOCAL, false],
    ['this machine with no local server chosen', 'http://localhost:8794/app/acme/outings/o1', 'ws://localhost:8794/api/outings/o1/socket', undefined, false],
  ]) {
    it(`${unpacked ? 'takes' : 'refuses'} a hand-off from ${label} in the build loaded unpacked${label === 'production' ? ', and the store build takes it' : ', and the store build refuses it'}`, async () => {
      const store = await import(pathToFileURL(path.join(STORE(), 'walks/handoff.js')).href);
      const text = JSON.stringify(block({ socket }));
      assert.deepEqual([readHandoff(text, page, server).ok, store.readHandoff(text, page, server).ok], [unpacked, label === 'production']);
      assert.deepEqual([readStartedHandoff(text, server).ok, store.readStartedHandoff(text, server).ok], [unpacked, label === 'production']);
    });
  }

  for (const [label, page, over, why] of [
    ['a page that is not ours', 'https://example.com/app/acme/outings/o1', {}, 'origin'],
    ['a socket on another host', PAGE, { socket: 'wss://example.com/api/outings/o1/socket' }, 'socket'],
    ['a socket on the app host instead of its pair', PAGE, { socket: 'wss://app.impeccable.style/api/outings/o1/socket' }, 'socket'],
    ['a socket for another walk', PAGE, { socket: 'wss://impeccable.reviews/api/outings/o2/socket' }, 'socket'],
    ['an unknown field', PAGE, { extra: true }, 'malformed'],
    ['a persona who sees in a way no filter draws', PAGE, { persona: { name: 'Robert', role: '', sees: 'x-ray' } }, 'persona'],
    ['another version', PAGE, { v: 2 }, 'v'],
    ['a start address off this machine and off the allow-list', PAGE, { url: 'https://example.com/' }, 'url'],
    ['an allow-list entry that is not an origin', PAGE, { allow: ['https://example.com/path'] }, 'allow'],
  ]) {
    it(`refuses ${label}`, () => {
      assert.deepEqual(readHandoff(JSON.stringify(block(over)), page), { ok: false, why });
    });
  }
});

describe('walk result link', () => {
  // The result is on the app host of the walk's own server (the web app links a walk's result there).
  for (const [label, link, socket, shown] of [
    ['the app host, production', 'https://app.impeccable.style/app/acme/runs/r1/personas/ines', block().socket, true],
    ['the public host, production', 'https://impeccable.reviews/app/acme/runs/r1/personas/ines', block().socket, true],
    ['the app host, staging', 'https://app.impeccable-staging.style/app/acme/runs/r1', 'wss://impeccable-staging.style/api/outings/o1/socket', true],
    ['the app host on this machine, same port', 'http://app.localhost:8794/app/acme/runs/r1', 'ws://localhost:8794/api/outings/o1/socket', true],
    ['the app host on this machine, another port', 'http://app.localhost:9000/app/acme/runs/r1', 'ws://localhost:8794/api/outings/o1/socket', false],
    ['staging, for a production walk', 'https://app.impeccable-staging.style/app/acme/runs/r1', block().socket, false],
    ['another site', 'https://example.com/app/acme/runs/r1', block().socket, false],
    ['plain http on our host', 'http://app.impeccable.style/app/acme/runs/r1', block().socket, false],
  ]) {
    it(`${shown ? 'opens' : 'neither shows nor opens'} a result on ${label}`, () => {
      assert.equal(resultLink(link, socket), shown ? link : null);
    });
  }
});

// Talk to type, against a stand-in for the browser's speech recognition: what the person says lands in the box after
// what was there, interim words included, and nothing is sent when they stop.
describe('talk to type', () => {
  class Speech {
    static last;
    constructor() { Speech.last = this; this.calls = []; }
    start() { this.calls.push('start'); this.onstart?.(); }
    stop() { this.calls.push('stop'); this.hear(['try signing up'], true); this.onend?.(); }
    abort() { this.calls.push('abort'); }
    hear(parts, final = false) { this.onresult?.({ results: parts.map((transcript) => Object.assign([{ transcript }], { isFinal: final })) }); }
  }
  const run = (base) => {
    const seen = { text: [], ended: [], started: 0 };
    const control = listen(Speech, { base, lang: 'en-GB', onStart: () => { seen.started += 1; }, onText: (text) => seen.text.push(text), onEnd: (why) => seen.ended.push(why) });
    return { seen, control, rec: Speech.last };
  };

  it('listens through pauses with interim words, writes them after the box’s text, and keeps them when stopped', () => {
    const { seen, control, rec } = run('On the pricing page ');
    assert.deepEqual([rec.continuous, rec.interimResults, rec.lang, seen.started], [true, true, 'en-GB', 1]);
    rec.hear(['try sign']);
    control.stop();
    assert.deepEqual(seen.text, ['On the pricing page try sign', 'On the pricing page try signing up']);
    assert.deepEqual(seen.ended, [null]);
  });

  // Chrome ends a session by itself after a pause or about a minute of talk: a new one starts, its words
  // follow the earlier ones once (last interim words kept), and only a long silence ends listening.
  it('starts again when Chrome ends a session, without doubling or losing words', () => {
    const { seen, control, rec: first } = run('');
    first.hear(['open the pricing page'], true);
    first.hear(['open the pricing page', ' and compare']);
    first.onend();
    const second = Speech.last;
    assert.notEqual(second, first);
    second.hear(['then click upgrade']);
    control.stop();
    assert.deepEqual(seen.text.slice(-3), ['open the pricing page and compare', 'open the pricing page and compare then click upgrade', 'open the pricing page and compare try signing up']);
    assert.deepEqual([seen.started, seen.ended], [2, [null]]);
  });

  it('starts a new session when words stop coming mid-talk', (t) => {
    t.mock.timers.enable({ apis: ['setTimeout'] });
    const { seen, rec: first } = run('');
    first.hear(['open the pricing page']);
    t.mock.timers.tick(8000);
    assert.deepEqual([first.calls, seen.started, seen.ended], [['start', 'stop'], 2, []]);
    Speech.last.hear(['then click upgrade']);
    assert.equal(seen.text.at(-1), 'try signing up then click upgrade');
  });

  it('keeps what the person types while listening, and adds only new words after it', () => {
    const { seen, control, rec } = run('');
    rec.hear(['open pricing']);
    control.retype('open pricing and log in');
    rec.hear(['open pricing', ' then upgrade']);
    assert.equal(seen.text.at(-1), 'open pricing and log in then upgrade');
  });

  it('frees the mic when Chrome never answers a stop', (t) => {
    t.mock.timers.enable({ apis: ['setTimeout'] });
    const { seen, control, rec } = run('');
    rec.stop = () => { rec.calls.push('stop'); };
    control.stop();
    assert.deepEqual(seen.ended, []);
    t.mock.timers.tick(2000);
    assert.deepEqual([rec.calls, seen.ended], [['start', 'stop', 'abort'], [null]]);
  });

  it('stops by itself after two silent sessions in a row', () => {
    const { seen, rec: first } = run('');
    first.onerror({ error: 'no-speech' });
    first.onend();
    assert.deepEqual(seen.ended, []);
    Speech.last.onerror({ error: 'no-speech' });
    Speech.last.onend();
    assert.deepEqual([seen.started, seen.ended], [2, [null]]);
  });

  it('starts again when the connection drops, and says so after two failures in a row', () => {
    const { seen, rec: first } = run('');
    first.hear(['open pricing'], true);
    first.onerror({ error: 'network' });
    first.onend();
    Speech.last.onerror({ error: 'network' });
    Speech.last.onend();
    assert.deepEqual(seen.ended, []);
    Speech.last.onerror({ error: 'network' });
    Speech.last.onend();
    assert.deepEqual([seen.started, seen.ended, seen.text.at(-1)], [3, ['network'], 'open pricing']);
  });

  for (const [error, ended] of [['not-allowed', 'not-allowed'], ['audio-capture', 'audio-capture'], ['aborted', null]]) {
    it(`ends once on ${error}, saying ${ended ?? 'nothing'}`, () => {
      const { seen, rec } = run('');
      rec.onerror({ error });
      rec.onend?.();
      assert.deepEqual([seen.started, seen.ended], [1, [ended]]);
    });
  }

  it('drops at once on Send: no more words and no end called back', () => {
    const { seen, control, rec } = run('');
    control.drop();
    rec.onresult?.({ results: [[{ transcript: 'late' }]] });
    rec.onend?.();
    assert.deepEqual([seen.text, seen.ended, rec.calls], [[], [], ['start', 'abort']]);
  });
});

describe('walk guard', () => {
  for (const [url, allow, origin] of [
    ['http://localhost:3000/a', [], 'http://localhost:3000'],
    ['http://127.0.0.1:8080/', [], 'http://127.0.0.1:8080'],
    ['https://app.example.com/start', ['https://app.example.com'], 'https://app.example.com'],
  ]) {
    it(`admits ${url}`, () => { assert.equal(admit(url, allow).origin, origin); });
  }

  for (const [url, allow] of [
    ['https://example.com/', []],
    ['https://example.com/', ['https://other.example.com']],
    ['file:///etc/hosts', []],
    // Our own app, API and sign-in pages, even when allowed or on this machine.
    ['https://impeccable.reviews/app', ['https://impeccable.reviews']],
    ['https://impeccable-staging.style/', ['https://impeccable-staging.style']],
    ['https://app.impeccable.style/app/acme', ['https://app.impeccable.style']],
    ['https://api.impeccable-staging.style/mcp', ['https://api.impeccable-staging.style']],
    ['http://app.localhost:8794/app', []],
    ['http://api.localhost:8794/', []],
    ['http://localhost:8794/app/oauth/authorize?client_id=x', []],
  ]) {
    it(`refuses to walk ${url} with ${allow.length} allowed`, () => { assert.throws(() => admit(url, allow), { name: 'NotAllowed' }); });
  }

  // Our own app's origins never join a walk's sites, though a hand-off lists them (cross-model read): nothing lets a write
  // through to them. The person's own agent keeps the staging app it may use, and app/api.localhost only in unpacked dev builds.
  it('keeps our own app out of the sites a walk may be on, but the staging app (and dev localhost in dev builds) for the person’s own agent', () => {
    const own = ['https://app.impeccable.style', 'https://impeccable.reviews', 'https://app.impeccable-staging.style', 'http://api.localhost:8794'];
    assert.deepEqual(admit('http://localhost:3000/', [...own, 'https://shop.example']).allowed, ['http://localhost:3000', 'https://shop.example']);
    assert.deepEqual(admit('http://localhost:3000/', own, true).allowed, ['http://localhost:3000', 'https://app.impeccable-staging.style', 'http://api.localhost:8794']);
  });

  const allowed = ['http://localhost:3000'];
  for (const [label, paused, answer] of [
    ['the top document off the site', { resourceType: 'Document', frameId: 'main', request: { url: 'https://example.com/' } }, 'block'],
    ['the top document on the site', { resourceType: 'Document', frameId: 'main', request: { url: 'http://localhost:3000/b' } }, 'continue'],
    ['a frame off the site', { resourceType: 'Document', frameId: 'child', request: { url: 'https://example.com/' } }, 'continue'],
    ['the top document on our own sign-in dialog', { resourceType: 'Document', frameId: 'main', request: { url: 'http://localhost:3000/app/oauth/authorize' } }, 'block'],
    // Writes: to the walk's own site, yes; to anywhere else, no, whoever asks; reads go anywhere.
    ['a write to the site', { resourceType: 'XHR', frameId: 'main', request: { method: 'DELETE', url: 'http://localhost:3000/api/todos/1' } }, 'continue'],
    ['a write to another origin', { resourceType: 'Fetch', frameId: 'main', request: { method: 'POST', url: 'https://example.com/collect' } }, 'refuse'],
    ['a frame’s form posted to another origin', { resourceType: 'Document', frameId: 'child', request: { method: 'POST', url: 'https://example.com/form' } }, 'refuse'],
    ['a read from another origin', { resourceType: 'Script', frameId: 'main', request: { method: 'GET', url: 'https://cdn.example.com/a.js' } }, 'continue'],
  ]) {
    it(`lets ${label} ${answer}`, () => { assert.equal(verdict(paused, 'main', allowed), answer); });
  }

  it('refuses an op that names another tab', () => {
    assert.throws(() => onlyThisTab({ tabId: 3 }), { name: 'NotAllowed' });
    assert.doesNotThrow(() => onlyThisTab({ selector: '#go' }));
  });
});

// What the walk reads of the page for itself, on a stand-in document: the signs of a sign-in, and where typing lands.
describe('walk lookout', () => {
  // `autofill`: Chrome filled it, which a script sees only as the `:autofill` state (its value reads empty).
  const field = (attrs = {}, size = 10) => ({ tagName: 'INPUT', type: attrs.type ?? 'text', value: attrs.value ?? '', disabled: attrs.disabled === true, readOnly: attrs.readOnly === true, matches: (sel) => attrs.autofill === true && /autofill/.test(sel), getAttribute: (name) => attrs[name] ?? null, setAttribute: (name, value) => { attrs[name] = value; }, getBoundingClientRect: () => ({ width: size, height: size }), checkVisibility: () => size > 0 });
  // `inputs`: every field of the page (`input`), the passwords among them unless given.
  // A selector of password fields, read as Chrome would: by `type`, by the mark a field seen as one keeps, or by an
  // `autocomplete` token.
  const picks = (sel, f) => sel.split(', ').some((part) => (/type="password"/.test(part) && f.type === 'password') || (part === 'input[data-impeccable-secret-field]' && f.getAttribute('data-impeccable-secret-field') !== null) || [...part.matchAll(/autocomplete~="([\w-]+)"/g)].some(([, token]) => String(f.getAttribute('autocomplete') ?? '').split(/\s+/).includes(token)));
  const doc = ({ passwords = [], inputs = passwords, frames = [], hosts = [], active = null } = {}) => ({ activeElement: active, querySelectorAll: (sel) => (sel === '*' ? [...frames, ...hosts] : sel === 'input' ? inputs.filter((f) => f.tagName === 'INPUT') : sel === '[data-impeccable-secret-form]' ? [...new Set(inputs.map((f) => f.parentElement))].filter((own) => own?.getAttribute('data-impeccable-secret-form') != null) : passwords.filter((f) => picks(sel, f))) });
  // A form of these fields, in this order: each knows it (`field.form`, its `parentElement`), and the page holds them all.
  const form = (...fields) => {
    const attrs = {};
    const own = { tagName: 'FORM', children: fields, getAttribute: (name) => attrs[name] ?? null, setAttribute: (name, value) => { attrs[name] = value; }, removeAttribute: (name) => { delete attrs[name]; }, querySelectorAll: (sel) => (sel === 'input' ? fields.filter((f) => f.tagName === 'INPUT') : fields.filter((f) => f.type === 'password')) };
    for (const f of fields) f.form = f.parentElement = own;
    return fields;
  };
  const page = (...forms) => doc({ inputs: forms.flat(), passwords: forms.flat().filter((f) => f.type === 'password') });
  const host = (root) => ({ tagName: 'DIV', shadowRoot: root });
  const frame = (inner) => ({ tagName: 'IFRAME', contentDocument: inner });
  const seen = (document, status = 200) => JSON.parse(vm.runInNewContext(`JSON.stringify((${lookInPage})())`, { document, performance: { getEntriesByType: () => [{ responseStatus: status }] } }));

  for (const [label, document, expected] of [
    ['a visible password field', doc({ passwords: [field({ type: 'password' })] }), { password: true, focus: null }],
    ['a password field of no size', doc({ passwords: [field({ type: 'password' }, 0)] }), { password: false, focus: null }],
    ['a password field in a frame on its origin', doc({ frames: [frame(doc({ passwords: [field({ type: 'password' })] }))] }), { password: true, focus: null }],
    ['a password field in an open shadow root', doc({ hosts: [host(doc({ passwords: [field({ type: 'password' })] }))] }), { password: true, focus: null }],
    // hr-pilot-vercel's own pages, as read from them (15 Nov): its login, and its settings signed in.
    ['a login: a username and a password', page(form(field({ autocomplete: 'username' }), field({ type: 'password', autocomplete: 'current-password' }))), { password: true, focus: null }],
    ['a sign-up: an email and two passwords', page(form(field({ type: 'email' }), field({ type: 'password' }), field({ type: 'password' }))), { password: true, focus: null }],
    ['settings signed in: a profile with an email, and a change of password', page(form(field({}), field({ type: 'email' })), form(field({ type: 'password', id: 'current-password' }), field({ type: 'password', id: 'new-password' }))), { password: false, focus: null }],
    ['settings signed in, a password already in the change of password', page(form(field({ type: 'password', id: 'current-password', value: 'x' }), field({ type: 'password', id: 'new-password' }))), { password: true, filled: true, focus: null }],
    ['a login with its password filled', page(form(field({ autocomplete: 'username' }), field({ type: 'password', value: 'x' }))), { password: true, filled: true, focus: null }],
    ['a hidden password field holding a password', doc({ passwords: [field({ type: 'password', value: 'x' }, 0)] }), { password: true, filled: true, focus: null }],
    ['settings signed in, Chrome’s autofill in the change of password', page(form(field({ type: 'password', autofill: true }), field({ type: 'password' }))), { password: true, filled: true, focus: null }],
    ['a shown password: a text field for the current password, holding one', doc({ passwords: [field({ autocomplete: 'current-password', value: 'x' })] }), { password: true, filled: true, focus: null }],
    ['a one-time code step', doc({ passwords: [field({ autocomplete: 'one-time-code' })] }), { password: true, focus: null }],
    // Catches a walk started with the password already shown as text: no look saw it as a password field. A text field
    // named for one pauses the walk until Continue, and no longer: it may be a Company or a reset email.
    ['a password shown from the start: a text field named for one, holding one', doc({ passwords: [field({ name: 'user[password]', value: 'x' })] }), { password: true, maybe: true, focus: null }],
    // Catches a field named password let through because its label names an email.
    ['a text field named password whose label names an email, holding one', doc({ passwords: [field({ name: 'password', 'aria-label': 'Password for your email account', value: 'x' })] }), { password: true, maybe: true, focus: null }],
    ['a page signed in with an email field', page(form(field({ type: 'email' }))), { password: false, focus: null }],
    // Catches an ordinary page paused as a sign-in: a number field named for a password (a generator's length).
    ['a number field named for a password, holding a length', doc({ passwords: [field({ type: 'number', name: 'password_length', value: '20' })] }), { password: false, focus: null }],
    // Catches an email field that names a password held past Continue: the walk would never type the email.
    ['an email field to reset a password, holding one', doc({ passwords: [field({ placeholder: 'Email to reset your password', value: 'dana@example.com' })] }), { password: true, maybe: true, focus: null }],
    ['focus on a shown password (a text field marked current-password)', doc({ active: field({ autocomplete: 'current-password' }) }), { password: false, focus: 'password' }],
    ['a disabled placeholder holding dots', page(form(field({ type: 'email' })), form(field({ type: 'password', value: '••••••', disabled: true }))), { password: false, focus: null }],
    ['focus on a password field', doc({ active: field({ type: 'password' }) }), { password: false, focus: 'password' }],
    ['focus on a text field whose placeholder asks for a password, typed into', doc({ active: field({ placeholder: 'Password' }) }), { password: false, focus: null }],
    ['focus on a card number', doc({ active: field({ autocomplete: 'shipping cc-number' }) }), { password: false, focus: 'card' }],
    ['focus on a one-time code', doc({ active: field({ autocomplete: 'one-time-code' }) }), { password: false, focus: 'code' }],
    ['focus in a frame on another origin', doc({ active: frame(null) }), { password: false, focus: 'frame' }],
    ['focus on a password field in a frame on its origin', doc({ active: frame(doc({ active: field({ type: 'password' }) })) }), { password: false, focus: 'password' }],
    ['focus on a plain field', doc({ active: field({ autocomplete: 'email' }) }), { password: false, focus: null }],
  ]) {
    it(`sees ${label}`, () => { assert.deepEqual(seen(document), { filled: false, maybe: expected.filled === true, ...expected, status: 200 }); });
  }

  // Catches a password the person shows with the site's "show password" button, at a sign-in pause, let past by their
  // Continue as a plain text field, and typed into: a field seen as a password stays one.
  it('sees a password field it saw as one once a button shows it as text', () => {
    const shown = field({ type: 'password' });
    const page = doc({ passwords: [shown], active: shown });
    assert.deepEqual(seen(page), { password: true, filled: false, maybe: false, focus: 'password', status: 200 });
    Object.assign(shown, { type: 'text', value: 'x' });
    assert.deepEqual(seen(page), { password: true, filled: true, maybe: true, focus: 'password', status: 200 });
  });

  // Catches a "show password" button that swaps in a new, unmarked text field holding the password, before or after
  // it is typed: the walk went on and pictured it, and a guard that reads only the marks (the page helpers'
  // `clickByText`) read it. It is marked as a field that may hold a secret: covered and unread, and never a stop, so a
  // Company once a password field beside it went (a checkout's account unticked) costs a black box only. And, the other
  // way, a Company typed beside a password it never replaced, or in the next step drawn in the sign-in's form, is plain.
  for (const [label, swap, typed, expected, attrs = {}, kept = {}] of [
    ['a password a button swapped for a new text field', true, true, { filled: false, marked: true }],
    ['a password field a button swapped while empty, then typed into', true, false, { filled: false, marked: true }],
    ['a password a button swapped for a new text field named for one', true, true, { filled: false, maybe: true, marked: false }, { placeholder: 'Password' }],
    ['a sign-up’s company typed beside its password', false, true, { filled: false, marked: false }, { name: 'company' }],
    ['a company typed once the password field beside it went', 'gone', true, { filled: false, marked: true }, { name: 'company' }],
    ['a company typed in the next step, drawn in the sign-in’s form', 'step', true, { filled: false, marked: false }, { name: 'company' }],
    ['a company filled in the next step, drawn in the sign-in’s form with as many fields', 'next', true, { filled: false, marked: false }, { name: 'company' }],
    // Catches a new field that keeps the password field's placeholder, shown before typing, and a Show that also adds a
    // line beside it: each was let go.
    ['a password a button swapped while empty for a field with its placeholder, then typed into', true, false, { filled: false, marked: true }, { placeholder: '••••••••' }, { placeholder: '••••••••' }],
    ['a password a button swapped for a new text field and a line beside it', 'line', true, { filled: false, marked: true }],
    // Catches a filled name beside the password taking the mark at a Show before typing, and a text field named for a
    // password swapped for a bare one: the password typed in the new field was pictured and read. And a checkout whose
    // account section was hidden, not removed: its filled fields went black.
    ['a password a button swapped while empty beside a filled name, then typed into', 'beside', false, { filled: false, marked: true }],
    ['a text field named for a password a button swapped for a bare one', true, true, { filled: false, marked: true }, {}, { type: 'text', name: 'password' }],
    ['a text field named user[password] a button swapped for a bare one', true, true, { filled: false, marked: true }, {}, { type: 'text', name: 'user[password]' }],
    // Catches a swap hidden by an email field named for a password mounted with it (Forgot password?): no fewer fields.
    ['a password a button swapped while a reset email field mounts beside it', 'forgot', true, { filled: false, marked: true }],
    ['a text field named password_reset[password] a button swapped for a bare one', true, true, { filled: false, marked: true }, {}, { type: 'text', name: 'password_reset[password]' }],
    ['a company typed once the password field beside it was hidden', 'hide', true, { filled: false, marked: false }, { name: 'company' }],
  ]) {
    it(`sees ${label}`, () => {
      const fields = form(field({ type: 'email', value: 'dana@example.com' }), field({ type: 'password', ...kept }), ...(swap === 'beside' ? [field({ name: 'fullname', value: 'Dana Ray' })] : []));
      const page = doc({ inputs: fields, passwords: fields });
      seen(page);
      const text = field({ ...attrs, value: typed ? 'x' : '' });
      text.form = text.parentElement = fields[0].form;
      if (swap === 'step') fields.splice(0, 2, text);
      else if (swap === 'next') fields.splice(0, 2, field({ name: 'first-name' }), text);
      else if (swap === 'line') fields.splice(1, 1, text, { tagName: 'SMALL' });
      else if (swap === 'gone') fields.splice(1, 1) && fields.unshift(text);
      else if (swap === 'forgot') (fields[1] = text) && fields.push(Object.assign(field({ type: 'email', placeholder: 'Email to reset your password' }), { form: text.form, parentElement: text.form }));
      else if (swap === 'hide') (fields[1] = Object.assign(field({ type: 'password', 'data-impeccable-secret-field': '' }, 0), { form: text.form })) && fields.push(text);
      else if (swap) fields[1] = text;
      else fields.push(text);
      if (typed) text.value = 'x';
      else { seen(page); text.value = 'x'; }
      const now = seen(page);
      assert.deepEqual({ filled: now.filled, maybe: now.maybe, marked: text.getAttribute('data-impeccable-secret-maybe') !== null }, { maybe: expected.marked, ...expected });
    });
  }

  it('sees a 401 page', () => { assert.equal(seen(doc(), 401).status, 401); });

  for (const [url, expected] of [
    ['https://accounts.google.com/o/oauth2/auth', true],
    ['https://acme.okta.com/login', true],
    ['https://github.com/login/oauth/authorize', true],
    ['https://github.com/acme/web', false],
    ['https://okta.com.example.com/', false],
    ['http://localhost:3000/login', false],
  ]) {
    it(`takes ${url} ${expected ? 'for' : 'not for'} a sign-in page`, () => { assert.equal(isSignInPage(url), expected); });
  }
});

// The generated page helpers as carried: a regenerate that drops one of these fixes fails here.
describe('walk page helpers', () => {
  // Catches what a card code holds hashed into the page signature the server gets, which it could brute-force back.
  for (const [label, attrs, changes] of [
    ['a card security code', { autocomplete: 'cc-csc' }, false],
    ['a search', { placeholder: 'Search' }, true],
  ]) {
    it(`signs the page ${changes ? 'anew' : 'the same'} whatever ${label} field holds`, async () => {
      const { helpers } = await import('../extension/walks/page-helpers.js');
      const field = { tagName: 'INPUT', value: '', getAttribute: (n) => attrs[n] ?? null };
      const signed = (value) => { field.value = value; return vm.runInNewContext(`(${helpers.pageSignature})()`, { location: { href: 'https://shop.example/pay' }, document: { body: { innerText: 'Pay' }, querySelectorAll: () => [field] } }); };
      assert.equal(signed('123') !== signed('456'), changes);
    });
  }

  // A changed element whose class Vite or Turbopack's CSS Modules renamed (`_card_a1b2c_12`, `Card-module__a1b2c3__card`),
  // in a real Chrome: its selectors are the browser's to read. Catches one no longer found, a selector widened past its
  // other parts or module name, digit-leading class names, and a plain match replaced.
  it('finds a changed element by the class name Vite or Turbopack gave it, only where its own selector finds nothing', async () => {
    const { helpers } = await import('../extension/walks/page-helpers.js');
    const { default: puppeteer } = await import('puppeteer');
    const browser = await puppeteer.launch({ headless: true });
    try {
      const page = await browser.newPage();
      const named = (name) => `:is(.${name},[class^="${name}_"],[class*=" ${name}_"])`;
      const namedMod = (mod, name) => `:is(.${name},[class^="${mod}_${name}__"],[class*=" ${mod}_${name}__"])`;
      const box = (top, tag, cls) => `<${tag} class="${cls}" style="position:absolute;top:${top}px;height:50px;width:100px;margin:0"></${tag}>`;
      const CARD = box(100, 'div', '_card_a1b2c_12');
      for (const [label, body, selector, top] of [
        ['renamed by Vite', CARD, named('card'), 100],
        ['after another class', box(100, 'div', 'wide _card_a1b2c_12'), named('card'), 100],
        ['the tag still counts', CARD + box(300, 'section', '_card_a1b2c_12'), `section${named('card')}`, 300],
        ['the second class still counts', CARD + box(300, 'div', '_card_a1b2c_12 _open_a1b2c_20'), named('card') + named('open'), 300],
        ['no element has the other part', CARD, `section${named('card')}`, null],
        ['a longer name is another class', box(100, 'div', '_card_title_a1b2c_12'), named('card'), null],
        ['a plain match stays the one found', CARD + box(300, 'div', 'card'), named('card'), 300],
        ['renamed by Turbopack', box(100, 'div', 'Card-module__a1b2c3__card'), named('card'), 100],
        ['Turbopack module name filters out another module', box(100, 'div', 'Modal-module__a1b2c3__card') + box(300, 'div', 'Card-module__a1b2c3__card'), namedMod('Card', 'card'), 300],
        ['Turbopack another module alone does not match', box(100, 'div', 'Modal-module__a1b2c3__card'), namedMod('Card', 'card'), null],
        ['Turbopack digit-leading module class name', box(100, 'div', '404-module__a1b2c3__card'), namedMod('404', 'card'), 100],
      ]) {
        await page.setContent(`<!doctype html><body>${body}</body>`);
        const marker = `&${selector}`;
        assert.deepEqual(await page.evaluate(helpers.locateChange, [marker], 5), top === null ? null : { top, bottom: top + 50, markers: [marker] }, label);
      }
    } finally { await browser.close(); }
  });

  // A page that scrolls smoothly, in a real Chrome: the point a click is sent to is where the control lies once it is in
  // view. Catches a point read before a smooth scroll has moved anything, which presses whatever scrolls under it.
  it('gives the point of a control where it lies once scrolled into view, on a page that scrolls smoothly', async () => {
    const { helpers } = await import('../extension/walks/page-helpers.js');
    const { default: puppeteer } = await import('puppeteer');
    const browser = await puppeteer.launch({ headless: true });
    try {
      const page = await browser.newPage();
      await page.setViewport({ width: 1200, height: 800 });
      const rows = Array.from({ length: 40 }, (_, i) => `<li style="height:60px"><a href="${i === 20 ? '/reports' : `/items/${i}`}" style="display:block;height:60px">${i === 20 ? 'Reports' : `Item ${i}`}</a></li>`).join('');
      await page.setContent(`<!doctype html><style>html{scroll-behavior:smooth}body{margin:0}ul{margin:0;padding:0;list-style:none}</style><ul>${rows}</ul>`);
      const { point } = await page.evaluate(helpers.clickByText, 'Reports', { locateOnly: true });
      assert.equal(await page.evaluate((x, y) => document.elementFromPoint(x, y)?.closest('a')?.getAttribute('href') ?? null, point.x, point.y), '/reports');
    } finally { await browser.close(); }
  });

  // What an agent finds on a page carries labels only: never a field's value, a textarea's text, a list's choices, an
  // editable region's text or a password, however the field is wrapped.
  it('lists what an agent can use without any field contents', async () => {
    const { helpers } = await import('../extension/walks/page-helpers.js');
    const one = (sel, el) => sel.split(/,\s*/).some((part) => {
      const m = /^([a-z0-9]*)((?:\[[^\]]+\])*)(?::not\(\[(\w+)=(\w+)\]\))?$/.exec(part.trim());
      if (!m) return false;
      const [, tag, attrs, notName, notValue] = m;
      if (tag && el.tagName.toLowerCase() !== tag) return false;
      if (notName && el.attrs[notName] === notValue) return false;
      return [...attrs.matchAll(/\[([\w-]+)(?:=("?)([^\]"]*)\2)?\]/g)].every(([, name, , value]) => name in el.attrs && (value === undefined || el.attrs[name] === value));
    });
    let y = 0;
    const all = [];
    const make = (tag, attrs = {}, kids = [], props = {}) => {
      const el = { nodeType: 1, tagName: tag.toUpperCase(), attrs, parentElement: null, box: { left: 0, top: (y += 40), width: 200, height: 30 }, ...props };
      el.childNodes = kids.map((k) => (typeof k === 'string' ? { nodeType: 3, textContent: k, childNodes: [] } : Object.assign(k, { parentElement: el })));
      Object.defineProperty(el, 'textContent', { get: () => el.childNodes.map((c) => c.textContent).join('') });
      Object.assign(el, {
        getAttribute: (n) => attrs[n] ?? null, hasAttribute: (n) => n in attrs, matches: (sel) => one(sel, el),
        closest: (sel) => { for (let at = el; at; at = at.parentElement) if (one(sel, at)) return at; return null; },
        contains: (o) => { for (let at = o; at; at = at.parentElement) if (at === el) return true; return false; },
        querySelector: () => null, getBoundingClientRect: () => ({ ...el.box, right: el.box.left + el.box.width, bottom: el.box.top + el.box.height }),
      });
      return el;
    };
    const name = make('input', { id: 'n' }, [], { type: 'text', value: 'Dana Lee' });
    const nameLabel = make('label', { for: 'n' }, ['Full name']);
    const password = make('input', { type: 'password' }, [], { type: 'password', value: 'hunter2' });
    const note = make('textarea', {}, ['My prefilled note']);
    const day = make('select', {}, [make('option', {}, ['Saturday secret'])]);
    const labels = [[name, nameLabel], [password, make('label', {}, ['Password ', password])], [note, make('label', {}, ['Note ', note])], [day, make('label', {}, ['Day ', day])]];
    for (const [field, label] of labels) field.labels = [label];
    // A button posing as a list shows its choice; an editor's text, even a part another control names itself by, is typed.
    const inside = make('span', { id: 'inside' }, ['Typed inside'], { isContentEditable: true });
    // A field by its role holds a choice too, even when another control names itself by it; a slide outside its
    // carousel's overflow is out of sight.
    const choice = make('div', { id: 'choice', role: 'combobox' }, ['Private selection']);
    // A fixed overlay inside it shows against the window, its buttons too; a list's choices are its own.
    const overlay = make('div', { fixed: '' }, [make('button', {}, ['Close'], { box: { left: 1000, top: 1000, width: 80, height: 30 } })], { box: { left: 1000, top: 1000, width: 100, height: 40 } });
    const carousel = make('div', { overflow: '' }, [make('button', {}, ['Hidden slide'], { box: { left: 900, top: 900, width: 80, height: 30 } }), overlay], { box: { left: 0, top: 900, width: 200, height: 40 } });
    const body = make('body', {}, [
      make('h2', {}, [make('a', { href: '/x' }, ['Book a viewing'])]), make('p', {}, ['Call Dana on 0400 111 222']), nameLabel, name,
      ...labels.slice(1).map(([, label]) => label), make('div', { contenteditable: 'true', role: 'article' }, ['Typed private text'], { isContentEditable: true }),
      make('button', { role: 'combobox' }, ['Peru chosen']), make('div', { contenteditable: 'plaintext-only' }, ['Plain private words'], { isContentEditable: true }),
      make('button', { 'aria-labelledby': 'choice' }, ['Pick']), choice, make('div', { role: 'listbox', 'aria-label': 'Sizes' }, [make('span', { role: 'option' }, ['Small'])]), carousel,
      make('button', { 'aria-labelledby': 'inside' }, ['Go']), make('div', { contenteditable: 'true' }, [inside], { isContentEditable: true }), make('span', { pointer: '' }, ['10:00']),
    ]);
    const walk = (el) => { for (const c of el.childNodes) if (c.nodeType === 1) { all.push(c); walk(c); } };
    walk(body);
    body.querySelectorAll = () => all;
    const style = (el) => ({ visibility: 'visible', opacity: '1', cursor: el.attrs && 'pointer' in el.attrs ? 'pointer' : 'auto', borderTopLeftRadius: '0px', overflowX: el.attrs && 'overflow' in el.attrs ? 'hidden' : 'visible', overflowY: 'visible', position: el.attrs && 'fixed' in el.attrs ? 'fixed' : 'static' });
    const seen = JSON.parse(JSON.stringify(vm.runInNewContext(`(${helpers.agentSight})()`, { innerWidth: 1280, innerHeight: 4000, document: { body, getElementById: (id) => ({ inside, choice })[id] ?? null }, getComputedStyle: style })));
    assert.doesNotMatch(JSON.stringify(seen), /Dana|0400|hunter2|prefilled|secret|private|Peru|Typed|Private|Hidden slide/);
    assert.deepEqual(seen.items.filter((i) => i.name).map((i) => [i.role, i.name]), [['heading', 'Book a viewing'], ['link', 'Book a viewing'], ['textbox', 'Full name'], ['textbox', 'Password'], ['textbox', 'Note'], ['combobox', 'Day'], ['button', 'Pick'], ['listbox', 'Sizes'], ['option', 'Small'], ['button', 'Close'], ['button', 'Go'], ['generic', '10:00']]);
  });
});

describe('walk mark on our pages', () => {
  it('writes the extension version, which the app takes as current (0.2.0 or later)', () => {
    const root = { dataset: {} };
    let heard;
    const chrome = { runtime: { id: 'ext', getManifest: () => MANIFEST, onMessage: { addListener: (listener) => { heard = listener; } } } };
    vm.runInNewContext(readFileSync(path.join(ROOT, 'extension/walks/present.js'), 'utf8'), { document: { documentElement: root }, chrome });
    assert.equal(root.dataset.impeccableWalks, MANIFEST.version);
    // It tells the worker it is here (so the page is not reloaded mid-hand-off), and tells nobody else anything.
    const answers = [];
    for (const id of ['ext', 'other']) heard({ walks: 'here' }, { id }, (answer) => answers.push([id, answer.here]));
    assert.deepEqual(answers, [['ext', true]]);
    const [major, minor] = MANIFEST.version.split('.').map(Number);
    assert.ok(major > 0 || minor >= 2, MANIFEST.version);
  });
});

// The real Chrome worker (detector, then walks) on a stubbed browser: both halves share one set of listeners.
describe('walk worker', () => {
  const listeners = {};
  const event = (name) => ({ addListener(callback) { (listeners[name] ??= []).push(callback); } });
  const area = () => {
    const kept = {};
    return {
      async get(key) { return typeof key === 'string' ? { [key]: kept[key] } : { ...key }; },
      async set(values) { Object.assign(kept, values); },
      async remove(key) { delete kept[key]; },
    };
  };
  const sockets = [];
  globalThis.WebSocket = class { static OPEN = 1; constructor(url, protocols) { Object.assign(this, { url, protocols }); sockets.push(this); } close() {} };
  const toolbar = [];
  const panelOptions = [];
  const panelOpened = [];
  const panelClosed = [];
  const titles = [];
  const badges = [];
  globalThis.chrome = {
    runtime: {
      id: 'ext', onMessage: event('message'), onConnect: event('connect'), onInstalled: event('installed'), onStartup: event('startup'),
      getURL: (file) => `chrome-extension://ext/${file}`, async sendMessage() {}, getManifest: () => MANIFEST,
    },
    action: {
      onClicked: event('action-clicked'),
      async setPopup({ popup }) { toolbar.push({ popup }); },
      async setBadgeText({ text }) { badges.push({ text }); },
      async setBadgeBackgroundColor({ color }) { badges.push({ color }); },
      async setBadgeTextColor({ color }) { badges.push({ textColor: color }); },
      async setTitle({ title }) { titles.push(title); },
    },
    debugger: { onEvent: event('debugger-event'), onDetach: event('detach') },
    storage: { session: area(), local: area(), sync: { async get(defaults) { return defaults; } } },
    tabs: { onRemoved: event('removed'), onReplaced: event('replaced'), onCreated: event('created'), onUpdated: event('updated'), async sendMessage() {} },
    sidePanel: {
      async open(where) { panelOpened.push(where); },
      async close(where) { panelClosed.push(where); },
      async setOptions(options) { panelOptions.push(options); },
      async setPanelBehavior({ openPanelOnActionClick }) { toolbar.push({ openPanelOnActionClick }); },
    },
    // The walked tab's frames: the top document alone, unless a test gives it more.
    webNavigation: { frames: [{ frameId: 0, parentFrameId: -1 }], async getAllFrames() { return this.frames; }, onCommitted: event('committed') },
    // The extension's own cover, and its blank fields for a sign-in's still, run in the top document (frame 0); nothing else answers.
    scripting: { async executeScript({ func }) { if (func?.name === 'coverEchoes') return [{ frameId: 0, result: { covered: 0, bare: 0, learned: [] } }]; return ['coverSecrets', 'coverHolds', 'blankFields'].includes(func?.name) ? [{ frameId: 0, result: 0 }] : []; } },
    // Chrome's session rules (net-hold.js), with the two a walk left before this worker restarted.
    declarativeNetRequest: {
      rules: [{ id: 20541 }, { id: 20542 }],
      async getSessionRules() { return this.rules; },
      async updateSessionRules({ removeRuleIds = [], addRules = [] }) { this.rules = [...this.rules.filter((rule) => !removeRuleIds.includes(rule.id)), ...addRules]; },
    },
  };
  // The last worker was asking about a site for the person's agent, before any tab: nobody is left to hear the answer.
  void chrome.storage.session.set({ view: { v: 1, state: 'waiting', linked: false, agent: true, ask: { kind: 'site', what: 'linear.app' } } });
  const loaded = import('../extension/walks/worker.js');

  it('clears the network rules a walk left, and a question nobody is left to hear, when the worker starts', async () => {
    await loaded;
    await new Promise((resolve) => setImmediate(resolve));
    const { current } = await import('../extension/walks/store.js');
    assert.deepEqual([chrome.declarativeNetRequest.rules, current().state, current().ask], [[], 'signed-out', null]);
  });

  const handOver = (sender) => new Promise((resolve) => {
    for (const listener of listeners.message) listener({ handoff: JSON.stringify(block()) }, sender, resolve);
  });
  const fromPage = { id: 'ext', frameId: 0, url: PAGE, tab: { id: 4, windowId: 1, url: PAGE } };

  for (const [label, sender] of [
    ['a frame inside our page', { ...fromPage, frameId: 1 }],
    ['another extension', { ...fromPage, id: 'other' }],
  ]) {
    it(`refuses a hand-off from ${label}`, async () => {
      await loaded;
      assert.deepEqual(await handOver(sender), { ok: false, why: 'origin' });
    });
  }

  it('takes a hand-off from our walk page and opens its socket with the ticket', async () => {
    await loaded;
    assert.deepEqual(await handOver(fromPage), { ok: true });
    for (let turn = 0; turn < 50 && sockets.length === 0; turn++) await new Promise((resolve) => setImmediate(resolve));
    const { url, protocols } = sockets.at(-1);
    assert.deepEqual({ url, protocols }, { url: block().socket, protocols: ['impeccable-outing', block().ticket] });
  });

  // The server walks the person's Chrome only with a helper that says it holds every write. It names its questions (`q`)
  // only to one that says it takes an answer from elsewhere for its own question alone.
  it('says in its hello that it holds the tab’s writes, takes answers by their question, and which page helpers it carries', async () => {
    await loaded;
    const ws = sockets.at(-1);
    const heard = [];
    Object.assign(ws, { readyState: 1, send: (text) => heard.push(JSON.parse(text)) });
    ws.onopen();
    assert.ok(['hold', 'q'].every((can) => heard[0].hello.can.includes(can)));
    assert.equal(heard[0].hello.version, MANIFEST.version);
    // Which page helpers it carries: the hash of the two files as they are, so a server can tell an older set.
    const [helperFile, consentFile] = ['page-helpers.js', 'consent-rules.js'].map((f) => readFileSync(path.join(ROOT, 'extension/walks', f), 'utf8'));
    const hashed = createHash('sha256').update(helperFile.slice(0, helperFile.indexOf('\n/** This file'))).update(consentFile).digest('hex').slice(0, 16);
    assert.equal(heard[0].hello.helpers, hashed);
  });

  it('keeps the side panel tab-scoped from the toolbar icon and outing page, never global or a popup', async () => {
    await loaded;
    // The server calls the walk off.
    sockets.at(-1).onclose({ reason: 'cancelled' });
    assert.deepEqual(toolbar, [{ openPanelOnActionClick: false }]);
    assert.deepEqual(panelOptions.filter((option) => !('tabId' in option)), [{ enabled: false }]);
    assert.equal('default_popup' in MANIFEST.action, false);

    // Clicking the toolbar icon enables and opens the side panel for that tab only.
    const [optsBefore, opensBefore, closesBefore] = [panelOptions.length, panelOpened.length, panelClosed.length];
    for (const listener of listeners['action-clicked']) listener({ id: 4, windowId: 1 });
    assert.deepEqual(panelOptions.slice(optsBefore), [{ tabId: 4, path: `${MANIFEST.side_panel.default_path}?tab=4`, enabled: true }]);
    assert.deepEqual(panelOpened.slice(opensBefore), [{ tabId: 4 }]);

    // Once that tab's panel connects, clicking the toolbar icon on that tab toggles it closed and disables it.
    const portListeners = { message: [], disconnect: [] };
    const port = {
      name: 'panel-tab',
      posted: [],
      postMessage(msg) { this.posted.push(msg); },
      onMessage: { addListener: (fn) => portListeners.message.push(fn) },
      onDisconnect: { addListener: (fn) => portListeners.disconnect.push(fn) },
    };
    for (const listener of listeners.connect) listener(port);
    for (const listener of portListeners.message) listener({ tabId: 4 });
    for (const listener of listeners['action-clicked']) listener({ id: 4, windowId: 1 });
    assert.deepEqual(panelOptions.at(-1), { tabId: 4, enabled: false });
    assert.deepEqual(panelClosed.slice(closesBefore), [{ tabId: 4 }]);

    // Closing a tab's panel via Chrome's close button (port disconnect) disables it for that tab so it does not linger.
    for (const listener of listeners['action-clicked']) listener({ id: 9, windowId: 1 });
    assert.deepEqual(panelOpened.at(-1), { tabId: 9 });
    const otherListeners = { message: [], disconnect: [] };
    const otherPort = {
      name: 'panel-tab',
      postMessage() {},
      onMessage: { addListener: (fn) => otherListeners.message.push(fn) },
      onDisconnect: { addListener: (fn) => otherListeners.disconnect.push(fn) },
    };
    for (const listener of listeners.connect) listener(otherPort);
    for (const listener of otherListeners.message) listener({ tabId: 9 });
    const { impeccableLooks } = globalThis;
    const left = [];
    globalThis.impeccableLooks = { ...impeccableLooks, panelClosed: async (tabId) => { left.push(tabId); } };
    for (const listener of otherListeners.disconnect) listener();
    // The icon's close too, whose tab is let go of before its panel is gone.
    for (const listener of portListeners.disconnect) listener();
    globalThis.impeccableLooks = impeccableLooks;
    assert.deepEqual(panelOptions.at(-1), { tabId: 9, enabled: false });
    assert.deepEqual(left, [9, 4], 'what its check drew is let go of with it');

    // An outing page's open request enables and opens the side panel for its own tab only.
    const beforePageOpen = panelOpened.length;
    for (const listener of listeners.message) listener({ panel: 'open' }, fromPage, () => undefined);
    assert.deepEqual(panelOptions.at(-1), { tabId: 4, path: `${MANIFEST.side_panel.default_path}?tab=4`, enabled: true });
    assert.deepEqual(panelOpened.slice(beforePageOpen), [{ tabId: 4 }]);
  });

  it('ends a walk the server switched off as failed, said once in the panel and the toolbar', async () => {
    await loaded;
    const { current } = await import('../extension/walks/store.js');
    const { COPY } = await import('../extension/walks/panel/copy.js');
    const before = sockets.length;
    assert.deepEqual(await handOver(fromPage), { ok: true });
    for (let turn = 0; turn < 50 && sockets.length === before; turn++) await new Promise((resolve) => setImmediate(resolve));
    sockets.at(-1).onclose({ reason: 'switched off' });
    sockets.at(-1).onclose({ reason: 'switched off' });
    await new Promise((resolve) => setImmediate(resolve));
    assert.deepEqual([current().state, current().failure.reason, titles.at(-1)], ['failed', 'switched-off', COPY.failed['switched-off']]);
    assert.equal(titles.filter((title) => title === COPY.failed['switched-off']).length, 1);
  });

  // A journey from the command or an agent comes through our page, with no panel to pick: the card's sight, beside the
  // block (an older build refuses it inside), draws its pictures. One pixel each: red, then white.
  it('draws the pictures of a journey our page hands over as the persona card’s sight sees them', async () => {
    await loaded;
    const { seenAs } = await import('../extension/walks/sight.js');
    const taken = btoa(String.fromCharCode(255, 0, 0, 255, 255, 255, 255, 255));
    const kept = { bitmap: globalThis.createImageBitmap, canvas: globalThis.OffscreenCanvas };
    globalThis.createImageBitmap = async (blob) => ({ width: 2, height: 1, px: new Uint8ClampedArray(await blob.arrayBuffer()), close() {} });
    globalThis.OffscreenCanvas = class {
      getContext() { const canvas = this; return { drawImage(bitmap) { canvas.px = bitmap.px; }, getImageData: () => ({ data: canvas.px }), putImageData({ data }) { canvas.px = data; } }; }
      async convertToBlob() { return new Blob([this.px]); }
    };
    const walk = async (sees) => {
      const before = sockets.length;
      const answer = await new Promise((resolve) => { for (const listener of listeners.message) listener({ handoff: JSON.stringify(block()), ...(sees ? { sees } : {}) }, fromPage, resolve); });
      for (let turn = 0; turn < 50 && sockets.length === before; turn++) await new Promise((resolve) => setImmediate(resolve));
      const seen = await seenAs(taken, 'png');
      sockets.at(-1).onclose({ reason: 'cancelled' });
      return { ok: answer.ok, changed: seen !== taken };
    };
    try {
      assert.deepEqual(await walk('older-eyes'), { ok: true, changed: true });
      assert.deepEqual(await walk('x-ray'), { ok: true, changed: false }, 'a sight no filter draws: the picture as taken');
      assert.deepEqual(await walk(null), { ok: true, changed: false });
    } finally {
      Object.assign(globalThis, { createImageBitmap: kept.bitmap, OffscreenCanvas: kept.canvas });
    }
  });

  // A journey an agent asked for, on a site not always allowed yet, is asked about with the side panel's own site question
  // (account/waiting.js): the browser is free again once it is answered, so the journey can start at once, and our page's
  // hand-off takes the browser from a question nobody answered.
  it('asks about a waiting journey’s site with the panel’s site question, out of the way once answered or a walk is taken on', async () => {
    await loaded;
    const { command, askJourney } = await import('../extension/walks/control.js');
    const { current } = await import('../extension/walks/store.js');
    const { isLive } = await import('../extension/walks/view.js');
    const ask = async () => {
      const asked = askJourney('https://linear.app');
      for (let turn = 0; turn < 50 && current().ask?.kind !== 'site'; turn++) await new Promise((resolve) => setImmediate(resolve));
      assert.deepEqual([current().state, current().agent, current().ask?.what], ['waiting', true, 'linear.app']);
      return { asked };
    };
    for (const answer of ['once', 'always', 'no']) {
      const { asked } = await ask();
      assert.equal(await command(answer), true);
      assert.deepEqual([await asked, isLive(current())], [answer, false]);
    }
    const { asked } = await ask();
    const before = sockets.length;
    assert.deepEqual(await handOver(fromPage), { ok: true });
    assert.equal(await asked, 'void');
    for (let turn = 0; turn < 50 && sockets.length === before; turn++) await new Promise((resolve) => setImmediate(resolve));
    sockets.at(-1).onclose({ reason: 'cancelled' });
  });

  // A reload mid-hand-off loses the walk: added, the extension reloads only the start pages that cannot have handed one over.
  it('reloads, once added, only the start pages its content script is not on and no hand-off came from', async () => {
    await loaded;
    const outing = (id) => ({ id, url: `http://app.localhost:8794/app/acme/outings/o${id}` });
    const reloaded = [];
    const { query, sendMessage, reload } = chrome.tabs;
    await chrome.storage.session.set({ handoff: { tabId: 2 } });
    Object.assign(chrome.tabs, {
      async query() { return [outing(1), outing(2), outing(3), { id: 4, url: 'https://example.com/' }]; },
      async sendMessage(id, message) { if (id === 3 && message.walks === 'here') return { here: true }; throw new Error('Receiving end does not exist'); },
      async reload(id) { reloaded.push(id); },
    });
    try {
      for (const listener of listeners.installed) listener({ reason: 'install' });
      await new Promise((resolve) => setTimeout(resolve, 20));
      assert.deepEqual(reloaded, [1]);
    } finally {
      Object.assign(chrome.tabs, { query, sendMessage, reload });
      await chrome.storage.session.remove('handoff');
    }
  });

  // A walked tab on a stubbed debugger, opened after the tests above: every command the walk sends it, in order,
  // and what the other end is told.
  const sent = [];
  /** Each command's params, beside `sent`. */
  const args = [];
  const told = [];
  const page = { seen: {} };
  const answers = {
    // The walked page is on the walk's own site, as Chrome names a frame's origin (`frameAt` reads it, `rearm` the url).
    'Page.getFrameTree': () => ({ frameTree: { frame: { id: 'main', loaderId: 'l1', url: page.url?.() ?? 'about:blank', securityOrigin: page.origin?.() ?? 'http://localhost:3000' } } }),
    // Chrome's hit test: the page itself, unless a test says otherwise (driver.js `frameAt`).
    'DOM.getNodeForLocation': () => ({ backendNodeId: 1, frameId: 'main' }),
    'DOM.describeNode': () => ({ node: { nodeName: 'BUTTON' } }),
    // A free walk reads a click from the node Chrome hits (driver.js `clickedControl`): nothing to ask, unless a test says.
    'DOM.resolveNode': () => ({ object: { objectId: 'hit' } }),
    'Runtime.callFunctionOn': () => ({ result: { value: null } }),
    // Chrome commits a new document at the address, then loads it.
    'Page.navigate': ({ url }) => {
      const loaderId = `nav-${(navigations += 1)}`;
      setTimeout(() => {
        fire('Page.frameNavigated', { frame: { id: 'main', loaderId, url } });
        fire('Page.lifecycleEvent', { frameId: 'main', name: 'load', loaderId });
      }, 1);
      return { loaderId };
    },
    'Page.getLayoutMetrics': () => ({ cssLayoutViewport: { clientWidth: 100, clientHeight: 80 } }),
    'Page.captureScreenshot': () => new Promise((resolve) => setTimeout(() => resolve({ data: btoa(String(sent.length)) }), 5)),
    // One context a world: the walk's lookout is 9, any other world its own.
    'Page.createIsolatedWorld': ({ worldName }) => ({ executionContextId: worlds[worldName] ??= 9 + Object.keys(worlds).length }),
    'Runtime.evaluate': () => ({ result: { value: page.seen } }),
    // Chrome commits a new document on the same address, then loads it.
    'Page.reload': () => {
      const loaderId = `reload-${(reloads += 1)}`;
      setTimeout(() => {
        fire('Page.frameNavigated', { frame: { id: 'main', loaderId, url: page.url() } });
        fire('Page.lifecycleEvent', { frameId: 'main', name: 'load', loaderId });
      }, 1);
      return {};
    },
    'Page.addScriptToEvaluateOnNewDocument': () => ({ identifier: String((scripts += 1)) }),
  };
  const worlds = {};
  let reloads = 0;
  let navigations = 0;
  let scripts = 0;
  const fireOn = (tabId, method, params) => { for (const listener of listeners['debugger-event']) listener({ tabId }, method, params); };
  const fire = (method, params) => fireOn(11, method, params);
  const since = (at, method) => sent.slice(at).filter((m) => m === method).length;
  const settle = (ms) => new Promise((resolve) => setTimeout(resolve, ms));
  let opened;
  const walked = () => (opened ??= (async () => {
    await loaded;
    Object.assign(chrome.debugger, {
      async attach() {}, async detach() {},
      async sendCommand(target, method, params) { sent.push(method); args.push(params); return (answers[method] ?? (() => ({})))(params, target); },
    });
    Object.assign(chrome.tabs, {
      async create() { return { id: 11, windowId: 1 }; }, async get() { return { id: 11, windowId: 1, width: 800, height: 600, active: true }; },
      async group() { return 5; }, async remove() {}, async update() {},
    });
    chrome.tabGroups = { async update() {}, async get() { return { title: 'Impeccable · Mira' }; } };
    chrome.windows = { async get() { return { focused: true, state: 'normal', width: 800, height: 600 }; } };
    globalThis.createImageBitmap = async () => ({ close() {} });
    globalThis.OffscreenCanvas = class { getContext() { return { drawImage() {} }; } async convertToBlob() { return new Blob([String(sent.length)]); } };
    const driver = await import('../extension/walks/driver.js');
    page.url = () => driver.walk?.url;
    page.origin = () => driver.walk?.origin;
    const control = await import('../extension/walks/control.js');
    const { current, dispatch } = await import('../extension/walks/store.js');
    const { COPY } = await import('../extension/walks/panel/copy.js');
    driver.speak((message) => told.push(message));
    await driver.ops.open({ url: 'http://localhost:3000/', name: 'Mira', signInPage: true });
    return { ...driver, ...control, current, dispatch, COPY };
  })());

  after(async () => { if (opened) await (await opened).ops.close(); });

  // Chrome (a 2x display, the tab at the engine's size) lands a mouse event it takes while a picture is being taken at
  // twice its coordinates: a test app's login links were clicked on nothing while the step was filmed.
  // A native list's menu is Chrome's own, outside every picture, and on a Mac a click or an arrow opens it: Talia never
  // got past a test app's "How did you hear about us?".
  // REN-3192: a frame Chrome runs in a process of its own is handed over waiting, guarded through its own session, and
  // only then run. Its writes go to the walk's own site only, and held; a sign-in page in it pauses the walk.
  it('guards a frame in a process of its own before it runs, and holds its writes to the walk’s site', async () => {
    const { ops, current, command } = await walked();
    const onSession = [];
    const real = chrome.debugger.sendCommand;
    chrome.debugger.sendCommand = async (target, method, params) => { onSession.push([target.sessionId ?? null, method]); return real(target, method, params); };
    const frameFire = (sessionId, method, params) => { for (const listener of listeners['debugger-event']) listener({ tabId: 11, sessionId }, method, params); };
    const settle5 = () => new Promise((r) => setTimeout(r, 5));
    try {
      // Armed on the walk's own tab: frames only, waiting at their start.
      const asked = args[sent.lastIndexOf('Target.setAutoAttach')];
      assert.deepEqual([asked?.autoAttach, asked?.waitForDebuggerOnStart, asked?.flatten, asked?.filter], [true, true, true, [{ type: 'iframe' }, { exclude: true }]]);
      // A frame comes: the guard first, then it runs, all on its own session.
      fire('Target.attachedToTarget', { sessionId: 'f1', targetInfo: { type: 'iframe', targetId: 'T1', url: 'https://ads.example/slot' }, waitingForDebugger: true });
      // A frame it already holds, handed over by its own auto-attach as that is turned on: heard, not dropped.
      frameFire('f1', 'Target.attachedToTarget', { sessionId: 'f1a', targetInfo: { type: 'iframe', targetId: 'T1a', url: 'https://ads.example/inner' }, waitingForDebugger: true });
      await settle5();
      assert.deepEqual(onSession.filter(([sid]) => sid === 'f1').map(([, m]) => m), ['Fetch.enable', 'Page.enable', 'Network.enable', 'Network.setBypassServiceWorker', 'Target.setAutoAttach', 'Runtime.runIfWaitingForDebugger']);
      assert.ok(onSession.some(([sid, m]) => sid === 'f1a' && m === 'Fetch.enable'), 'a frame inside it, handed over early, guarded too');
      // Its host held before it ran: what its workers start is held too (cross-model read).
      const elsewhere = chrome.declarativeNetRequest.rules.filter((rule) => rule.condition.initiatorDomains && rule.condition.excludedTabIds);
      assert.ok(elsewhere.length > 0 && elsewhere.every((rule) => rule.condition.initiatorDomains.includes('ads.example')), 'the frame’s host held');
      // Anything but a frame is left alone.
      fire('Target.attachedToTarget', { sessionId: 'w1', targetInfo: { type: 'worker' }, waitingForDebugger: true });
      await settle5();
      assert.equal(onSession.some(([sid]) => sid === 'w1'), false);
      // Its requests, answered on its own session: a read goes, a write off the site is refused, one to the site held.
      const answer = async (method, url) => {
        const from = onSession.length;
        frameFire('f1', 'Fetch.requestPaused', { requestId: `f-${from}`, resourceType: 'XHR', frameId: 'child', request: { method, url } });
        await settle5();
        return onSession.slice(from).filter(([sid, m]) => sid === 'f1' && m.startsWith('Fetch.')).map(([, m]) => m);
      };
      assert.deepEqual(await answer('GET', 'https://ads.example/pixel'), ['Fetch.continueRequest'], 'a read goes');
      const { walk: counted } = await import('../extension/walks/driver.js');
      const [refusedBefore, heldBefore] = [counted.refusedWrites ?? 0, counted.heldWrites ?? 0];
      assert.deepEqual(await answer('POST', 'https://ads.example/collect'), ['Fetch.failRequest'], 'a write off the site is refused');
      assert.deepEqual(await answer('POST', 'http://localhost:3000/api/x'), ['Fetch.fulfillRequest'], 'a write to the site is held');
      // Counted as the page's are (cross-model read).
      assert.deepEqual([counted.refusedWrites - refusedBefore, counted.heldWrites - heldBefore], [1, 1], 'a frame’s writes counted');
      // A sign-in button in a frame ("Sign in with Google", One Tap) doesn't pause it (floor read on #1950); nor does a
      // frame inside the frame. The frame's own top document has a parent (the walked page), as Chrome sends it.
      frameFire('f1', 'Page.frameNavigated', { frame: { id: 'T1', parentId: 'main', url: 'https://accounts.google.com/gsi/button?client_id=x' } });
      frameFire('f1', 'Page.frameNavigated', { frame: { id: 'inner', parentId: 'T1', url: 'https://accounts.google.com/signin' } });
      await settle5();
      assert.equal(current().state, 'walking', 'a sign-in button is not a sign-in');
      // A sign-in page in the frame pauses the walk, as on the page.
      frameFire('f1', 'Page.frameNavigated', { frame: { id: 'T1', parentId: 'main', url: 'https://accounts.google.com/signin' } });
      await settle5();
      assert.deepEqual([current().state, current().held], ['paused', 'sign-in']);
      await command('resume');
      // A frame the guard can't be put on never runs.
      chrome.debugger.sendCommand = async (target, method, params) => {
        onSession.push([target.sessionId ?? null, method]);
        if (target.sessionId === 'f2' && method === 'Fetch.enable') throw new Error('refused');
        return real(target, method, params);
      };
      fire('Target.attachedToTarget', { sessionId: 'f2', targetInfo: { type: 'iframe', targetId: 'T2' }, waitingForDebugger: true });
      await settle5();
      assert.equal(onSession.some(([sid, m]) => sid === 'f2' && m === 'Runtime.runIfWaitingForDebugger'), false);
      assert.equal(current().state, 'walking', 'a waiting frame left waiting: the walk goes on');
    } finally {
      chrome.debugger.sendCommand = real;
    }
  });

  it('focuses a native list on a click and steps its choice by arrow key, with input and change, never opening its menu', async () => {
    const { ops } = await walked();
    page.seen = {};
    // The page, as the walk's own world reads it: one list of four, the third disabled, and a field beside it.
    class HTMLOptGroupElement {}
    class HTMLSelectElement {
      constructor(labels) {
        this.multiple = false; this.size = 0; this.disabled = false; this.fired = [];
        this.options = labels.map((label, n) => {
          const list = this;
          return { label, disabled: label.startsWith('-'), parentElement: null, get selected() { return list.selectedIndex === n; }, set selected(on) { if (on) list.selectedIndex = n; } };
        });
        this.selectedIndex = 0;
      }
      closest() { return this; }
      focus() { dom.document.activeElement = this; }
      dispatchEvent(event) { this.fired.push(event.type); }
    }
    const list = new HTMLSelectElement(['Choose one', 'Friend or family', '-Poster', 'Search']);
    const field = { closest: () => null };
    const dom = vm.createContext({ HTMLSelectElement, HTMLOptGroupElement, Event: class { constructor(type) { this.type = type; } }, document: { activeElement: field, elementFromPoint: (x) => (x === 5 ? list : field) } });
    const was = answers['Runtime.evaluate'];
    answers['Runtime.evaluate'] = (params) => (/focusListAt|stepList/.test(params.expression) ? { result: { value: vm.runInContext(params.expression, dom) } } : was(params));
    const keys = (from) => sent.slice(from).filter((m) => m === 'Input.dispatchKeyEvent').length;
    try {
      let at = sent.length;
      await ops.mouse({ action: 'click', x: 5, y: 5 });
      assert.deepEqual([dom.document.activeElement === list, since(at, 'Input.dispatchMouseEvent')], [true, 1], 'focused, the pointer only moved there');
      at = sent.length;
      for (const key of ['ArrowDown', 'ArrowDown', 'Enter', 'ArrowUp', 'End']) await ops.keyboard({ action: 'press', key });
      assert.deepEqual([list.selectedIndex, list.fired, keys(at)], [3, ['input', 'change', 'input', 'change', 'input', 'change', 'input', 'change'], 0], 'past the disabled option, and no key reaches Chrome');
      dom.document.activeElement = field;
      at = sent.length;
      await ops.keyboard({ action: 'press', key: 'ArrowDown' });
      assert.equal(keys(at), 2, 'anywhere else a key is pressed');
    } finally {
      answers['Runtime.evaluate'] = was;
    }
  });

  // REN-3192: the persona's hand stays on the walk's own sites. Chrome's own hit test decides what is under the pointer
  // (Greptile on #1948: a closed shadow root, a scaled frame), so nothing the page draws hides a frame on another site.
  // A pause or a take-over while Chrome hit-tests stops the move or wheel it was for; a release refused where the pointer
  // is now lets go where the press was, so no drag stays held (cross-model read).
  it('sends nothing more after a pause during the hit test, and never leaves a refused release held down', async () => {
    const { ops, command, current } = await walked();
    page.seen = {};
    const kept = answers['DOM.getNodeForLocation'];
    const mouse = (from) => args.slice(from).filter((a, i) => sent[from + i] === 'Input.dispatchMouseEvent').map((a) => `${a.type}:${a.button}`);
    try {
      let go;
      answers['DOM.getNodeForLocation'] = () => new Promise((resolve) => { go = () => resolve({ backendNodeId: 1, frameId: 'main' }); });
      let from = sent.length;
      const moving = ops.mouse({ action: 'move', x: 5, y: 5 }).then(() => 'moved', (err) => err.name);
      for (let turn = 0; turn < 50 && !go; turn++) await settle(1);
      await command('pause');
      go();
      await moving;
      assert.deepEqual(mouse(from), [], 'no move after the pause');
      await command('resume');
      assert.equal(current().state, 'walking');
      // Pressed on the page at (7, 7); the pointer then over a frame that can't be named: the release is refused there.
      answers['DOM.getNodeForLocation'] = () => ({ backendNodeId: 1, frameId: 'main' });
      await ops.mouse({ action: 'move', x: 7, y: 7 });
      await ops.mouse({ action: 'down' });
      answers['DOM.getNodeForLocation'] = () => ({ backendNodeId: 2, frameId: 'nowhere' });
      from = sent.length;
      assert.equal(await ops.mouse({ action: 'up' }).then(() => 'up', (err) => err.name), 'NotAllowed');
      assert.deepEqual(mouse(from), ['mouseReleased:none'], 'the press cancelled with no button: nothing clicked');
      // Paused while the release was checked, the press is cancelled the same way: the click never finishes after the pause.
      answers['DOM.getNodeForLocation'] = () => ({ backendNodeId: 1, frameId: 'main' });
      await ops.mouse({ action: 'down' });
      let release;
      answers['DOM.getNodeForLocation'] = () => new Promise((resolve) => { release = () => resolve({ backendNodeId: 1, frameId: 'main' }); });
      from = sent.length;
      const up = ops.mouse({ action: 'up' }).then(() => 'up', (err) => err.name);
      for (let turn = 0; turn < 50 && !release; turn++) await settle(1);
      await command('pause');
      release();
      await up;
      assert.deepEqual(mouse(from), ['mouseReleased:none'], 'a release paused midway clicks nothing');
      await command('resume');
    } finally {
      answers['DOM.getNodeForLocation'] = kept;
    }
  });

  // A site shown inside another site's page (a Claude artifact): the one frame that fills the window is the page the
  // person sees, so the walk looks and presses there. Everything else on another site stays refused, that frame too once
  // it goes elsewhere.
  it('reads and presses in the frame that fills the window, in the page’s own points, and in no other', async () => {
    const { ops } = await walked();
    page.seen = {};
    const names = ['DOM.getNodeForLocation', 'DOM.describeNode', 'Page.getFrameTree', 'DOM.getFrameOwner', 'DOM.getBoxModel', 'Runtime.evaluate', 'Page.getLayoutMetrics', 'Page.createIsolatedWorld', 'Input.dispatchMouseEvent'];
    const kept = Object.fromEntries(names.map((name) => [name, answers[name]]));
    const site = { id: 'site-1', url: 'https://site.example/' };
    let height = 555, top = 45, scrolls = 0, meanwhile = null, linksIn = null, stale = false, over = false, zoom = 1;
    const ran = [], hand = [];
    Object.assign(answers, {
      'Page.getFrameTree': (_params, target) => ({ frameTree: { frame: target?.sessionId === 'st1' ? { ...site, securityOrigin: new URL(site.url).origin } : { id: 'main', loaderId: 'l1', url: 'http://localhost:3000/' } } }),
      'Input.dispatchMouseEvent': ({ type, x, y, button }, target) => { hand.push([target?.sessionId ?? 'tab', type, x, y, button]); return {}; },
      'DOM.getFrameOwner': ({ frameId }) => { if (frameId !== 'site-1') throw new Error('not here'); return { backendNodeId: 70 }; },
      'DOM.getBoxModel': () => ({ model: { content: [0, top, 800, top, 800, top + height, 0, top + height] } }),
      'DOM.describeNode': ({ backendNodeId }) => ({ node: backendNodeId === 70 ? { nodeName: 'IFRAME', frameId: 'site-1', backendNodeId: 70 } : { nodeName: 'BUTTON' } }),
      'DOM.getNodeForLocation': ({ x }, target) => (target?.sessionId ? { backendNodeId: 500, frameId: 'site-1' } : { backendNodeId: over && x === 100 ? 71 : 70, frameId: 'main' }),
      'Page.getLayoutMetrics': (_params, target) => ({ cssLayoutViewport: { clientWidth: 800, clientHeight: target?.sessionId ? height : 600 }, cssVisualViewport: { pageX: 0, pageY: 0, clientWidth: 800, clientHeight: 600 }, visualViewport: { clientWidth: 800 } }),
      'Page.createIsolatedWorld': ({ worldName }, target) => {
        if (target?.sessionId && worldName === 'impeccable-walk-read') { const now = meanwhile; meanwhile = null; now?.(); }
        return { executionContextId: target?.sessionId ? 900 : worldName === 'impeccable-walk-read' ? 2 : 1 };
      },
      'Runtime.evaluate': ({ expression, contextId }, target) => {
        const inside = Boolean(target?.sessionId);
        // What the stage runs asks first where its document is.
        const asks = /^self\.origin !== ("[^"]+") \? ("[^"]+") : /.exec(expression);
        if (asks && JSON.parse(asks[1]) !== new URL(site.url).origin) return { result: { value: JSON.parse(asks[2]) } };
        if (asks) expression = expression.slice(asks[0].length);
        if (!inside && /^\(function pageLinks/.test(expression)) {
          if (stale) { stale = false; throw new Error('Cannot find context with specified id'); }
          linksIn = contextId;
        }
        if (/^\(\{ width: innerWidth/.test(expression)) return { result: { value: { width: 800, height: inside ? height : 600, ...(inside ? {} : { zoom }) } } };
        if (/^\(function clickByText/.test(expression)) { ran.push(inside ? 'stage' : 'page'); if (inside) top -= scrolls; return { result: { value: inside ? { clicked: 'pricing', href: 'https://site.example/pricing', point: { x: 100, y: 20 }, target: { x: 80, y: 10, width: 40, height: 20 }, view: { width: 800, height } } : null } }; }
        if (/^\(function pageLinks/.test(expression)) return { result: { value: inside ? ['https://site.example/pricing'] : ['http://localhost:3000/'] } };
        if (/^\(function (?:arm|read)Press/.test(expression)) return { result: { value: inside ? 'stage' : 'page' } };
        return { result: { value: page.seen } };
      },
    });
    const find = () => ops.evaluate({ helper: 'clickByText', args: ['Pricing', { locateOnly: true }] });
    const click = async () => {
      const from = sent.length;
      const done = await ops.mouse({ action: 'click', x: 100, y: 65 }).then(() => 'pressed', (err) => err.name);
      return [done, args.slice(from).filter((a, i) => sent[from + i] === 'Input.dispatchMouseEvent').length];
    };
    try {
      fire('Target.attachedToTarget', { sessionId: 'st1', targetInfo: { type: 'iframe', targetId: 'site-1', url: site.url }, waitingForDebugger: true });
      await settle(5);
      // Pressed first on the document: its world is not made yet.
      assert.deepEqual(await click(), ['pressed', 3]);
      // Sent to the frame itself, at its own point: Chrome gives what is sent to a tab behind another to the page round it.
      assert.deepEqual(hand.splice(0).map((e) => e.join(' ')), ['st1 mouseMoved 100 20 none', 'st1 mousePressed 100 20 left', 'st1 mouseReleased 100 20 left']);
      // A press the walk was stopped in is let go where it was made.
      await ops.mouse({ action: 'down' });
      await (await import('../extension/walks/driver.js')).releaseMouse();
      assert.deepEqual(hand.map((e) => e.join(' ')), ['st1 mousePressed 100 20 left', 'st1 mouseReleased 100 20 none']);
      // Gone to another site while the button is held: let go there, and nothing more reaches it, whatever is under the pointer.
      await ops.mouse({ action: 'move', x: 100, y: 65 });
      await ops.mouse({ action: 'down' });
      const under = answers['DOM.getNodeForLocation'];
      [hand.length, site.url] = [0, 'https://elsewhere.example/'];
      answers['DOM.getNodeForLocation'] = () => ({ backendNodeId: 12, frameId: 'main' });
      await assert.rejects(ops.mouse({ action: 'move', x: 100, y: 90 }), { name: 'NotAllowed' });
      assert.deepEqual(hand.map((e) => `${e[1]} ${e[4]}`), ['mouseReleased none']);
      [site.url, answers['DOM.getNodeForLocation']] = ['https://site.example/', under];
      // The frame can't be read for a moment: a password on the page round it still keeps scripts off.
      const evaluate = answers['Runtime.evaluate'];
      answers['Runtime.evaluate'] = (params, target) => { if (target?.sessionId && params.expression.includes('function lookInPage')) throw new Error('gone'); return evaluate(params, target); };
      page.seen = { filled: true };
      assert.equal(await (await import('../extension/walks/driver.js')).passwordIn(), true);
      [page.seen, answers['Runtime.evaluate']] = [{}, evaluate];
      // A page drawn at half its size, as one not made for phones is on a phone.
      [zoom, hand.length] = [0.5, 0];
      await click();
      assert.deepEqual(hand[1], ['st1', 'mousePressed', 200, 40, 'left']);
      zoom = 1;
      const { value } = await find();
      assert.deepEqual([value.point, value.target, value.view, value.href], [{ x: 100, y: 65 }, { x: 80, y: 55, width: 40, height: 20 }, { width: 800, height: 600 }, '/pricing']);
      assert.deepEqual((await ops.evaluate({ helper: 'pageLinks', args: [] })).value, ['https://site.example/pricing', 'http://localhost:3000/']);
      // Never in the world that hears the person's own input (1).
      assert.equal(linksIn, 2);
      // The page round the frame changed document under that world: read again in a new one.
      stale = true;
      assert.equal((await ops.evaluate({ helper: 'pageLinks', args: [] })).value.length, 2);
      // The page draws over the control: a press still to come is told so, one already made is not.
      over = true;
      const covered = async (options) => Boolean((await ops.evaluate({ helper: 'clickByText', args: ['Pricing', options] })).value.covered);
      assert.deepEqual([await covered({ locateOnly: true }), await covered({})], [true, false]);
      over = false;
      // Finding it scrolled the page round the frame by 20: the point is where the control is now.
      scrolls = 20;
      assert.deepEqual((await find()).value.point, { x: 100, y: 45 });
      [scrolls, top] = [0, 45];
      const press = (helper) => ops.evaluate({ helper, args: helper === 'armPress' ? [{ x: 100, y: 65 }] : [] }).then((r) => r.value);
      assert.deepEqual([await press('armPress'), await press('readPress')], ['stage', 'stage']);
      height = 300;
      const armed = await press('armPress');
      height = 555;
      assert.deepEqual([armed, await press('readPress')], ['page', 'page']);
      // Paused while the frame gets ready: pressed once, after. Stopped then: never.
      const driver = await import('../extension/walks/driver.js');
      const late = async (happens) => {
        meanwhile = happens;
        ran.length = 0;
        await ops.evaluate({ helper: 'clickByText', args: ['Pricing', {}] }).catch(() => undefined);
        driver.walk.ending = false;
        return ran.length;
      };
      assert.deepEqual([await late(() => driver.fence()), await late(() => { driver.walk.ending = true; })], [1, 0]);
      // Gone to another site just then: never pressed there.
      await late(() => { site.url = 'https://elsewhere.example/'; });
      assert.deepEqual(ran, ['page']);
      site.url = 'https://site.example/';
      // A payment box, a sign-in, an ad: a frame that fills less of the window is out of reach, and never read.
      height = 300;
      ran.length = 0;
      await find();
      assert.deepEqual([ran, await click()], [['page'], ['NotAllowed', 0]]);
      // The same frame gone to another site since.
      height = 555;
      site.url = 'https://elsewhere.example/';
      ran.length = 0;
      await find();
      assert.deepEqual([ran, await click()], [['page'], ['NotAllowed', 0]]);
    } finally {
      fire('Target.detachedFromTarget', { sessionId: 'st1' });
      Object.assign(answers, kept);
    }
  });

  it('never reaches into a frame on another site, as Chrome hit-tests it and where the frame is now', async () => {
    const { ops } = await walked();
    const kept = { at: answers['DOM.getNodeForLocation'], node: answers['DOM.describeNode'], tree: answers['Page.getFrameTree'] };
    const frameFire = (sessionId, method, params) => { for (const listener of listeners['debugger-event']) listener({ tabId: 11, sessionId }, method, params); };
    // The page, a frame of its own site drawn here, a frame on another site drawn here (in a scaled frame, say), and
    // frames in a process of their own (one inside a closed shadow root), known by where their guarded target is now.
    // Each frame in a process of its own answers on its own target: its tree (where it is now, its security origin), and
    // what is under a point inside it (`inside`).
    const own = { s1: ['oopif-1', 'https://tracker.example/w'], s2: ['oopif-2', 'http://localhost:3000/widget'], s5: ['oopif-5', 'https://evil.example/pay'], s6: ['oopif-6', 'http://localhost:3000/wrap', 'null'], s7: ['oopif-7', 'http://localhost:3000/wrap'] };
    const inside = { s2: { nodeName: 'BUTTON' }, s6: { nodeName: 'BUTTON' }, s7: { nodeName: 'IFRAME', frameId: 'oopif-5' } };
    answers['Page.getFrameTree'] = (_params, target) => {
      const mine = own[target?.sessionId];
      if (mine) return { frameTree: { frame: { id: mine[0], url: mine[1], securityOrigin: mine[2] ?? new URL(mine[1]).origin } } };
      return { frameTree: { frame: { id: 'main', loaderId: 'l1', url: 'http://localhost:3000/' }, childFrames: [{ frame: { id: 'own', url: 'http://localhost:3000/pay' } }, { frame: { id: 'away', url: 'https://ads.example/slot' } }] } };
    };
    for (const [sessionId, [targetId, url]] of Object.entries(own)) fire('Target.attachedToTarget', { sessionId, targetInfo: { type: 'iframe', targetId, url }, waitingForDebugger: true });
    await settle(5);
    const points = {
      1: [{ frameId: 'main' }, { nodeName: 'BUTTON' }],
      2: [{ frameId: 'own' }, { nodeName: 'INPUT' }],
      3: [{ frameId: 'away' }, { nodeName: 'BUTTON' }],
      4: [{ frameId: 'main' }, { nodeName: 'IFRAME', frameId: 'oopif-1' }],
      5: [{ frameId: 'main' }, { nodeName: 'IFRAME', frameId: 'oopif-2', attributes: ['src', '/widget'] }],
      6: [{ frameId: 'main' }, { nodeName: 'IFRAME', frameId: 'oopif-unknown', attributes: ['src', '/widget'] }],
      // An XHTML page names its frame in lower case (cross-model read).
      7: [{ frameId: 'main' }, { nodeName: 'iframe', frameId: 'oopif-1' }],
      // A frame on the walk's site, whose target Chrome will swap for one on another site.
      8: [{ frameId: 'main' }, { nodeName: 'IFRAME', frameId: 'oopif-3' }],
      // A frame of the walk's own site at the same address, sandboxed: its origin is opaque (cross-model read).
      9: [{ frameId: 'main' }, { nodeName: 'IFRAME', frameId: 'oopif-6' }],
      // A frame of the walk's own site in a process of its own, holding a frame on another site where the point is.
      10: [{ frameId: 'main' }, { nodeName: 'IFRAME', frameId: 'oopif-7' }],
    };
    let x = 0;
    let swap = null;
    let scrolled = 0;
    let upright = true;
    const asked = [];
    answers['DOM.getNodeForLocation'] = (params, target) => {
      const mine = own[target?.sessionId];
      if (mine) return { backendNodeId: 500, frameId: mine[0], inner: target.sessionId };
      asked.push([params.x, params.y]); x = params.x; const id = swap ? swap() : x; return { backendNodeId: id, ...points[x][0] };
    };
    const metrics = answers['Page.getLayoutMetrics'];
    answers['Page.getLayoutMetrics'] = () => ({ ...metrics(), cssVisualViewport: { pageX: 0, pageY: scrolled } });
    answers['DOM.describeNode'] = (params, target) => ({ node: params.backendNodeId === 500 ? inside[target.sessionId] : points[x][1] });
    // The frame's box, as drawn: its layout viewport's size (Page.getLayoutMetrics), upright, or turned.
    const box = answers['DOM.getBoxModel'];
    answers['DOM.getBoxModel'] = () => ({ model: { content: upright ? [10, 10, 110, 10, 110, 90, 10, 90] : [10, 10, 110, 20, 100, 100, 0, 90] } });
    const input = (from) => args.slice(from).filter((a, i) => sent[from + i] === 'Input.dispatchMouseEvent').map((a) => a.type);
    const click = async (point) => {
      const from = sent.length;
      const done = await ops.mouse({ action: 'click', x: point, y: 1 }).then(() => 'pressed', (err) => err.name);
      return [done, input(from)];
    };
    const ALL = ['mouseMoved', 'mousePressed', 'mouseReleased'];
    try {
      for (const [point, outcome] of [[1, 'pressed'], [2, 'pressed'], [3, 'NotAllowed'], [4, 'NotAllowed'], [5, 'pressed'], [6, 'NotAllowed'], [9, 'NotAllowed'], [10, 'NotAllowed']]) {
        // Refused, nothing at all reaches the frame: not even the move a hover handler would hear.
        assert.deepEqual(await click(point), [outcome, outcome === 'pressed' ? ALL : []], `point ${point}`);
      }
      assert.deepEqual(await click(7), ['NotAllowed', []], 'a frame named in lower case, on another site');
      // A frame on the walk's site drawn turned or scaled: where the point falls inside it can't be known, so it's refused.
      upright = false;
      assert.deepEqual(await click(5), ['NotAllowed', []], 'a frame drawn turned');
      upright = true;
      // A frame on the walk's site; Chrome then moves it to another process on another site, the same frame id with a new
      // target: the old one is forgotten as it detaches, never judged by (cross-model read).
      own.s3 = ['oopif-3', 'http://localhost:3000/pay'];
      inside.s3 = { nodeName: 'BUTTON' };
      fire('Target.attachedToTarget', { sessionId: 's3', targetInfo: { type: 'iframe', targetId: 'oopif-3', url: 'http://localhost:3000/pay' }, waitingForDebugger: true });
      await settle(5);
      assert.deepEqual(await click(8), ['pressed', ALL], 'on the walk’s site');
      fire('Target.detachedFromTarget', { sessionId: 's3' });
      own.s4 = ['oopif-3', 'https://evil.example/'];
      inside.s4 = { nodeName: 'BUTTON' };
      fire('Target.attachedToTarget', { sessionId: 's4', targetInfo: { type: 'iframe', targetId: 'oopif-3', url: 'https://evil.example/' }, waitingForDebugger: true });
      await settle(5);
      assert.deepEqual(await click(8), ['NotAllowed', []], 'the same frame, now on another site');
      // Scrolled: Chrome hit-tests in the document, so the point goes there as the viewport sits (measured on Chrome 158).
      scrolled = 1000;
      asked.length = 0;
      await click(1);
      assert.deepEqual(asked[0], [1, 1001], 'the viewport point, at the page’s scroll');
      scrolled = 0;
      // A frame allowed where it was opened, moved since to another site: judged by where it is now, never its `src`.
      own.s2 = ['oopif-2', 'https://evil.example/'];
      frameFire('s2', 'Page.frameNavigated', { frame: { id: 'oopif-2', parentId: 'main', url: 'https://evil.example/' } });
      assert.deepEqual(await click(5), ['NotAllowed', []], 'a frame that moved off the walk’s site');
      // A wheel or a release over a frame on another site, likewise.
      assert.deepEqual([await ops.mouse({ action: 'wheel', x: 3, y: 1, dy: 40 }).then(() => 'turned', (err) => err.name)], ['NotAllowed']);
      // What the page moved under the pointer between the move and the press is not pressed.
      let calls = 0;
      swap = () => (calls += 1) === 1 ? 100 : 101;
      assert.deepEqual(await click(1), ['NotAllowed', ['mouseMoved']], 'the press checked again, just before');
      swap = null;
      // A hit test Chrome won't answer is refused, never guessed.
      answers['DOM.getNodeForLocation'] = () => { throw new Error('no node'); };
      assert.deepEqual(await click(1), ['NotAllowed', []]);
    } finally {
      Object.assign(answers, { 'DOM.getNodeForLocation': kept.at, 'DOM.describeNode': kept.node, 'Page.getFrameTree': kept.tree, 'Page.getLayoutMetrics': metrics, 'DOM.getBoxModel': box });
    }
  });

  // A screen reader's reads: Chrome's tree of the walked tab and its same-site frames, never a secret field's value or
  // text, never another site's frame, never another tab, and never a protocol method the server names.
  it('hears the walked tab’s accessibility tree and its same-site frames, each secret field by its role only, and nothing else', async () => {
    const { ops } = await walked();
    page.seen = {};
    const text = (id, name, parent) => ({ nodeId: id, role: { value: 'StaticText' }, name: { value: name }, childIds: [], parent });
    const top = [
      { nodeId: '1', role: { value: 'RootWebArea' }, childIds: ['2', '4', '6', '7', '9'] },
      { nodeId: '2', role: { value: 'textbox' }, name: { value: 'Card number' }, description: { value: 'Card 4242' }, value: { value: '4242 4242 4242 4242' }, properties: [{ name: 'focusable', value: { type: 'booleanOrUndefined', value: true } }, { name: 'keyshortcuts', value: { type: 'string', value: '4242' } }, { name: 'valuemax', value: { type: 'number', value: 4242 } }, { name: 'describedby', value: { type: 'idrefList', relatedNodes: [{ backendDOMNodeId: 21, text: '4242' }] } }], backendDOMNodeId: 20, childIds: ['3', '8'] }, text('3', '4242 4242 4242 4242'), { nodeId: '8', role: { value: 'Iframe' }, backendDOMNodeId: 80, childIds: [] },
      { nodeId: '4', role: { value: 'searchbox' }, name: { value: 'Search' }, value: { value: 'milk' }, backendDOMNodeId: 40, childIds: ['5'] }, text('5', 'milk'),
      { nodeId: '6', role: { value: 'Iframe' }, backendDOMNodeId: 60, childIds: [] },
      { nodeId: '7', role: { value: 'Iframe' }, backendDOMNodeId: 70, childIds: [] },
      // A check box that can't be described counts as secret, unread: it keeps its state, never its name.
      { nodeId: '9', role: { value: 'checkbox' }, name: { value: 'Email me' }, properties: [{ name: 'checked', value: { type: 'tristate', value: 'true' } }], backendDOMNodeId: 99, childIds: [] },
    ];
    const inner = [{ nodeId: '1', role: { value: 'RootWebArea' }, childIds: ['2', '3', '4'] }, { nodeId: '2', role: { value: 'textbox' }, name: { value: 'Code' }, value: { value: '123456' }, backendDOMNodeId: 90, childIds: [] }, { nodeId: '3', role: { value: 'textbox' }, name: { value: 'Password' }, value: { value: 'hunter22' }, backendDOMNodeId: 91, childIds: [] }, { nodeId: '4', role: { value: 'textbox' }, name: { value: 'Password' }, value: { value: 'hunter22' }, backendDOMNodeId: 92, childIds: [] }];
    const elements = { 20: { nodeName: 'INPUT', attributes: ['autocomplete', 'cc-number'] }, 40: { nodeName: 'INPUT', attributes: ['type', 'search'] }, 60: { nodeName: 'IFRAME', frameId: 'own' }, 70: { nodeName: 'IFRAME', frameId: 'away' }, 80: { nodeName: 'IFRAME', frameId: 'inside' }, 90: { nodeName: 'INPUT', attributes: ['autocomplete', 'one-time-code'] }, 91: { nodeName: 'INPUT', attributes: ['type', 'text', 'data-impeccable-secret-field', ''] }, 92: { nodeName: 'INPUT', attributes: ['type', 'text', 'placeholder', 'Password'] } };
    const was = { ...answers };
    Object.assign(answers, {
      'Page.getFrameTree': () => ({ frameTree: { frame: { id: 'main', loaderId: 'l1', url: 'http://localhost:3000/' }, childFrames: [{ frame: { id: 'own', url: 'http://localhost:3000/pay' } }, { frame: { id: 'away', url: 'https://cards.example/' } }, { frame: { id: 'inside', url: 'http://localhost:3000/card' } }] } }),
      'Accessibility.getFullAXTree': (params) => ({ nodes: params?.frameId === 'own' ? inner : params?.frameId ? [text('1', 'another site')] : top }),
      'DOM.describeNode': (params) => ({ node: elements[params.backendNodeId] }),
    });
    try {
      const at = sent.length;
      const { value } = await ops.hear({ what: 'tree' });
      const byId = new Map(value.nodes.map((n) => [n.nodeId, n]));
      assert.deepEqual([byId.get('2').value, byId.get('2').name, byId.get('2').secret, byId.has('3'), byId.get('4').name.value, byId.get('4').value.value, byId.has('5')], [undefined, undefined, true, false, 'Search', 'milk', true], 'the card field by its role alone, marked as secret: a page may name it by its number (REN-2935); other fields as they are');
      assert.deepEqual([byId.get('2').description, byId.get('2').properties.map((p) => p.name)], [undefined, ['focusable']], 'its description, and any property that carries text or points at other nodes, go; its states stay');
      assert.doesNotMatch(JSON.stringify(value), /4242|hunter22|123456/);
      assert.deepEqual([byId.get('9').name, byId.get('9').secret, byId.get('9').properties], [undefined, true, [{ name: 'checked', value: { type: 'tristate', value: 'true' } }]], 'a check box counted as secret unread still says it is checked');
      assert.deepEqual(value.frames.map(([el, nodes]) => [el, nodes ? nodes.filter((n) => n.nodeId !== '1').map((n) => n.value ?? 'blank') : null]), [[60, ['blank', 'blank', 'blank']], [70, null]], 'the same site’s frame is read, its code field and its passwords shown as text (marked, or a new field a button swapped in) blank; another site’s is not');
      // A frame inside the card field goes with it, never read; top and same-site frames each take a pre+post read when they hold fields.
      assert.deepEqual([...new Set(args.slice(at).filter((_, i) => sent[at + i] === 'Accessibility.getFullAXTree').map((p) => p?.frameId ?? 'top'))], ['top', 'own']);
      // One node by its number: its box, in view, focused. Nothing for another tab, a node by no number, or a method by name.
      answers['DOM.getBoxModel'] = () => ({ model: { border: [1, 2, 3, 2, 3, 4, 1, 4] } });
      assert.deepEqual(await ops.hear({ what: 'box', node: 40 }), { value: [1, 2, 3, 2, 3, 4, 1, 4] });
      const moved = sent.length;
      await ops.hear({ what: 'focus', node: 40 });
      assert.deepEqual(args.slice(moved).filter((_, i) => sent[moved + i] === 'DOM.focus'), [{ backendNodeId: 40 }]);
      await assert.rejects(async () => ops.hear({ what: 'tree', tabId: 3 }), { name: 'NotAllowed' });
      await assert.rejects(async () => ops.hear({ what: 'focus', node: '#pay' }), { name: 'Error' });
      await assert.rejects(async () => ops.hear({ what: 'Runtime.evaluate', node: 40, params: { expression: '1' } }), { name: 'NotSupported' });
    } finally {
      Object.assign(answers, was);
      for (const key of ['Accessibility.getFullAXTree', 'DOM.describeNode', 'DOM.getBoxModel']) if (!(key in was)) delete answers[key];
    }
  });

  it('keeps ordinary fields readable while hiding computed secret names, marked wrappers, mid-read flips, and unreadable trees', async () => {
    const { ops } = await walked();
    page.seen = {};
    const field = (id, role, name, value) => ({ nodeId: String(id), role: { value: role }, name: { value: name }, ...(value !== undefined ? { value: { value } } : {}), backendDOMNodeId: id, childIds: [], properties: [{ name: 'focusable', value: { value: true } }] });
    const tree = [
      { nodeId: '1', role: { value: 'RootWebArea' }, backendDOMNodeId: 1, childIds: ['2', '3', '4', '5', '6', '7', '8', '9', '10', '11', '12', '13', '14', '15', '16', '17', '18', '19'] },
      { ...field(2, 'textbox', 'Email', 'maya@example.com'), description: { value: "We'll send you a verification code" } },
      { nodeId: '19', role: { value: 'group' }, name: { value: 'Credit card' }, backendDOMNodeId: 19, childIds: ['3'] },
      field(3, 'textbox', 'Postal code', '94107'),
      field(4, 'textbox', 'Promo code', 'SAVE20'),
      field(5, 'textbox', 'Card title', 'Launch checklist'),
      field(6, 'textbox', 'Map pin', 'Golden Gate'),
      field(7, 'checkbox', 'Remember password'),
      field(8, 'radio', 'Pay with credit card'),
      // Toggled Show-password input with plain type="text": caught via computed accessible name.
      field(9, 'textbox', 'Password', 'hunter22'),
      // Unmarked CVV field: caught via computed accessible name.
      field(10, 'textbox', 'CVV', '991'),
      // Fieldset-grouped verification code digit box: caught via enclosing group name.
      { nodeId: '11', role: { value: 'group' }, name: { value: 'Verification code' }, backendDOMNodeId: 11, childIds: ['110'] },
      field(110, 'textbox', 'Digit 1', '7'),
      // Attribute flips from type="password" on pre-check to type="text" on post-check.
      field(12, 'textbox', 'Notes', 'flipped-secret'),
      // Single field whose DOM.describeNode fails: only this field is hidden.
      field(13, 'textbox', 'Unreadable field', 'hidden-value'),
      // Marked wrapper drops its whole subtree.
      { nodeId: '14', role: { value: 'generic' }, backendDOMNodeId: 14, childIds: ['140'] },
      { nodeId: '140', role: { value: 'StaticText' }, name: { value: 'wrapped-secret' }, childIds: [] },
      // Chrome's actual aria-labelledby shape: sources[].attributeValue.relatedNodes.
      { nodeId: '15', role: { value: 'button' }, name: { value: 'hunter22', sources: [{ attributeValue: { relatedNodes: [{ backendDOMNodeId: 9 }] } }] }, backendDOMNodeId: 15, childIds: [] },
      // Substring pwd/passWd attributes stay hidden even with non-English labels.
      field(16, 'textbox', 'Mot de passe', 'secret-newpwd'),
      field(17, 'textbox', 'Passwort', 'secret-passWd'),
      // Marked iframe is never loaded or read.
      { nodeId: '18', role: { value: 'Iframe' }, name: { value: 'Secret frame' }, backendDOMNodeId: 18, childIds: [] },
    ];
    let flipDescribes = 0;
    let secretFrameLoaded = false;
    const dom = {
      2: { nodeName: 'INPUT', attributes: ['type', 'email', 'name', 'email'] },
      3: { nodeName: 'INPUT', attributes: ['type', 'text', 'name', 'postalCode', 'autocomplete', 'postal-code'] },
      4: { nodeName: 'INPUT', attributes: ['type', 'text', 'name', 'promoCode'] },
      5: { nodeName: 'INPUT', attributes: ['type', 'text', 'name', 'cardTitle'] },
      6: { nodeName: 'INPUT', attributes: ['type', 'text', 'name', 'mapPin'] },
      7: { nodeName: 'INPUT', attributes: ['type', 'checkbox', 'name', 'rememberPassword'] },
      8: { nodeName: 'INPUT', attributes: ['type', 'radio', 'name', 'paymentMethod'] },
      9: { nodeName: 'INPUT', attributes: ['type', 'text', 'id', 'f9'] },
      10: { nodeName: 'INPUT', attributes: ['type', 'text', 'id', 'f10'] },
      11: { nodeName: 'FIELDSET', attributes: [] },
      110: { nodeName: 'INPUT', attributes: ['type', 'tel', 'autocomplete', 'tel', 'id', 'd1'] },
      14: { nodeName: 'DIV', attributes: ['data-impeccable-secret-field', ''] },
      16: { nodeName: 'INPUT', attributes: ['type', 'text', 'name', 'newpwd'] },
      17: { nodeName: 'INPUT', attributes: ['type', 'text', 'id', 'passWd'] },
      18: { nodeName: 'IFRAME', frameId: 'secret-frame', attributes: ['data-impeccable-secret-field', ''] },
      19: { nodeName: 'FIELDSET', attributes: [] },
    };
    const was = { ...answers };
    Object.assign(answers, {
      'Page.getFrameTree': () => ({ frameTree: { frame: { id: 'main', loaderId: 'l1', url: 'http://localhost:3000/' }, childFrames: [{ frame: { id: 'secret-frame', url: 'http://localhost:3000/secret' } }] } }),
      'Accessibility.getFullAXTree': (params) => {
        if (params?.frameId === 'secret-frame') { secretFrameLoaded = true; return { nodes: [{ nodeId: '99', role: { value: 'StaticText' }, name: { value: 'leaked-iframe' }, childIds: [] }] }; }
        return { nodes: tree };
      },
      'DOM.describeNode': (params) => {
        if (params.objectId === 'marked-el-14') return { node: { backendNodeId: 14 } };
        if (params.objectId === 'marked-el-18') return { node: { backendNodeId: 18 } };
        if (params.backendNodeId === 12) {
          flipDescribes += 1;
          return { node: { nodeName: 'INPUT', attributes: ['type', flipDescribes === 1 ? 'password' : 'text'] } };
        }
        return { node: dom[params.backendNodeId] };
      },
      'Runtime.evaluate': (params) => (params?.returnByValue === false && String(params?.expression ?? '').includes('data-impeccable-secret-field') ? { result: { objectId: 'marked-arr', subtype: 'array' } } : was['Runtime.evaluate'](params)),
      'Runtime.getProperties': () => ({ result: [{ name: '0', value: { objectId: 'marked-el-14' } }, { name: '1', value: { objectId: 'marked-el-18' } }] }),
      'Runtime.releaseObject': () => ({}),
    });
    try {
      const { value } = await ops.hear({ what: 'tree' });
      const byId = new Map(value.nodes.map((n) => [n.nodeId, n]));
      for (const [id, name] of [['2', 'Email'], ['3', 'Postal code'], ['4', 'Promo code'], ['5', 'Card title'], ['6', 'Map pin'], ['7', 'Remember password'], ['8', 'Pay with credit card']]) {
        assert.equal(byId.get(id)?.name?.value, name, `ordinary field ${name} stays readable`);
        assert.equal(byId.get(id)?.secret, undefined, `ordinary field ${name} is not marked secret`);
      }
      for (const id of ['9', '10', '110', '12', '13', '14', '16', '17', '18']) {
        assert.equal(byId.get(id)?.secret, true, `node ${id} is hidden`);
      }
      assert.equal(secretFrameLoaded, false, 'marked iframe inner document is never loaded');
      assert.equal(byId.has('140'), false, 'marked wrapper subtree is dropped');
      assert.deepEqual([byId.get('15')?.withheld, byId.get('15')?.name], [true, undefined], 'label referencing secret field is withheld');
      assert.doesNotMatch(JSON.stringify(value), /hunter22|991|flipped-secret|hidden-value|wrapped-secret|secret-newpwd|secret-passWd|leaked-iframe/);

      // Unreadable tree reports unavailable: true rather than an empty tree.
      answers['Accessibility.getFullAXTree'] = () => ({ nodes: [] });
      const failed = await ops.hear({ what: 'tree' });
      assert.deepEqual(failed.value, { nodes: [], frames: [], unavailable: true });
    } finally {
      Object.assign(answers, was);
      for (const key of ['Accessibility.getFullAXTree', 'DOM.describeNode', 'Runtime.evaluate', 'Runtime.getProperties', 'Runtime.releaseObject']) if (!(key in was)) delete answers[key];
    }
  });

  // Confirmed typed secret values echoed outside their field (e.g. OTP slot divs, live regions, card-preview buttons,
  // formatted separators, overlapping secrets, and >128-char tokens) are redacted in place while expiry menus and
  // unchecked fields past 200 teach nothing.
  it('redacts confirmed typed secret values echoed outside their field without touching menus or surrounding text', async () => {
    const { ops } = await walked();
    const longToken = `tok_${'a1b2c3d4'.repeat(18)}`;
    const tree = [
      { nodeId: '1', role: { value: 'RootWebArea' }, name: { value: 'Verify' }, backendDOMNodeId: 2001, childIds: ['2', '3', '4', '5', '6', '7', '8', '9', '13', '14', '15', '16', '17', '18', '19', '10', '11', '12'] },
      { nodeId: '2', role: { value: 'StaticText' }, name: { value: 'Enter code' }, childIds: [] },
      { nodeId: '3', role: { value: 'generic' }, childIds: ['31', '32', '33', '34', '35', '36'] },
      { nodeId: '31', role: { value: 'StaticText' }, name: { value: '1' }, childIds: ['310'] },
      { nodeId: '310', role: { value: 'InlineTextBox' }, name: { value: '1' }, childIds: [] },
      { nodeId: '32', role: { value: 'StaticText' }, name: { value: '2' }, childIds: [] },
      { nodeId: '33', role: { value: 'StaticText' }, name: { value: '3' }, childIds: [] },
      { nodeId: '34', role: { value: 'StaticText' }, name: { value: '4' }, childIds: [] },
      { nodeId: '35', role: { value: 'StaticText' }, name: { value: '5' }, childIds: [] },
      { nodeId: '36', role: { value: 'StaticText' }, name: { value: '6' }, childIds: [] },
      { nodeId: '4', role: { value: 'StaticText' }, name: { value: '59s left' }, childIds: [] },
      { nodeId: '5', role: { value: 'textbox' }, name: { value: 'Code' }, value: { value: '123456' }, backendDOMNodeId: 5, childIds: [] },
      { nodeId: '6', role: { value: 'textbox' }, name: { value: 'Password' }, value: { value: 'hunter22' }, backendDOMNodeId: 6, childIds: [] },
      { nodeId: '7', role: { value: 'status' }, childIds: ['71'] },
      { nodeId: '71', role: { value: 'StaticText' }, name: { value: 'Entered: hunter22' }, childIds: [] },
      { nodeId: '8', role: { value: 'textbox' }, name: { value: 'Card number' }, value: { value: '4111111111111111' }, backendDOMNodeId: 8, childIds: [] },
      { nodeId: '9', role: { value: 'button' }, name: { value: 'Use card 4111 - 1111 - 1111 - 1111' }, backendDOMNodeId: 9, childIds: ['91', '92', 'missing-child'] },
      { nodeId: '91', role: { value: 'StaticText' }, name: { value: 'Use card 4111 - 1111' }, childIds: [] },
      { nodeId: '92', role: { value: 'StaticText' }, name: { value: ' - 1111 - 1111' }, childIds: [] },
      { nodeId: '13', role: { value: 'textbox' }, name: { value: 'PIN' }, value: { value: '4111' }, backendDOMNodeId: 13, childIds: [] },
      { nodeId: '14', role: { value: 'StaticText' }, name: { value: 'Card: 4111 1111 1111 1111' }, childIds: [] },
      { nodeId: '15', role: { value: 'paragraph' }, childIds: ['151', '152'] },
      { nodeId: '151', role: { value: 'StaticText' }, name: { value: 'Preview 4111 - 1111' }, childIds: [] },
      { nodeId: '152', role: { value: 'StaticText' }, name: { value: ' - 1111 - 1111' }, childIds: [] },
      { nodeId: '16', role: { value: 'StaticText' }, name: { value: 'All good' }, childIds: [] },
      { nodeId: '17', role: { value: 'textbox' }, name: { value: 'Access token' }, value: { value: longToken }, backendDOMNodeId: 17, childIds: [] },
      { nodeId: '18', role: { value: 'StaticText' }, name: { value: `Copied: ${longToken}` }, childIds: [] },
      { nodeId: '19', role: { value: 'heading' }, name: { value: 'Code 123456 Resend code' }, backendDOMNodeId: 19, childIds: ['191', '192'] },
      { nodeId: '191', role: { value: 'StaticText' }, name: { value: 'Code 123456 ' }, childIds: [] },
      { nodeId: '192', role: { value: 'link' }, name: { value: 'Resend code' }, backendDOMNodeId: 192, childIds: [] },
      { nodeId: '10', role: { value: 'combobox' }, name: { value: 'Expiry month' }, value: { value: 'Month' }, backendDOMNodeId: 10, childIds: [] },
      { nodeId: '11', role: { value: 'combobox' }, name: { value: 'Expiry year' }, value: { value: '2027' }, backendDOMNodeId: 11, childIds: [] },
      { nodeId: '12', role: { value: 'StaticText' }, name: { value: 'Monthly plan billed through 2027' }, childIds: [] },
    ];
    const dom = {
      5: { nodeName: 'INPUT', attributes: ['autocomplete', 'one-time-code'] },
      6: { nodeName: 'INPUT', attributes: ['type', 'password'] },
      8: { nodeName: 'INPUT', attributes: ['autocomplete', 'cc-number'] },
      13: { nodeName: 'INPUT', attributes: ['type', 'text', 'name', 'pin'] },
      17: { nodeName: 'INPUT', attributes: ['type', 'text', 'name', 'accessToken'] },
      10: { nodeName: 'SELECT', attributes: ['autocomplete', 'cc-exp-month'] },
      11: { nodeName: 'SELECT', attributes: ['autocomplete', 'cc-exp-year'] },
    };
    const was = { ...answers };
    Object.assign(answers, {
      'Page.getFrameTree': () => ({ frameTree: { frame: { id: 'main', loaderId: 'l2', url: 'http://localhost:3000/' }, childFrames: [] } }),
      'Accessibility.getFullAXTree': () => ({ nodes: tree }),
      'DOM.describeNode': (params) => ({ node: dom[params.backendNodeId] ?? { nodeName: 'DIV', attributes: [] } }),
      'Runtime.evaluate': (params) => (params?.returnByValue === false && String(params?.expression ?? '').includes('data-impeccable-secret-field') ? { result: { value: null } } : was['Runtime.evaluate'](params)),
    });
    try {
      const { value } = await ops.hear({ what: 'tree' });
      const byId = new Map(value.nodes.map((n) => [n.nodeId, n]));
      const dumped = JSON.stringify(value);
      for (const leaked of ['123456', 'hunter22', '4111', '1111', longToken]) assert.equal(dumped.includes(leaked), false, `must not leak ${leaked}`);
      assert.equal(byId.get('2')?.name?.value, 'Enter code');
      assert.equal(byId.get('31')?.name?.value, '(number hidden)');
      assert.equal(byId.has('310'), false);
      assert.equal(byId.has('32'), false);
      assert.equal(byId.get('4')?.name?.value, '59s left');
      assert.equal(byId.get('71')?.name?.value, 'Entered: (hidden)');
      assert.equal(byId.get('9')?.name?.value, 'Use card (number hidden)');
      assert.equal(byId.get('14')?.name?.value, 'Card: (number hidden)');
      assert.equal(byId.get('151')?.name?.value, 'Preview (number hidden)');
      assert.equal(byId.has('152'), false);
      assert.equal(byId.get('16')?.name?.value, 'All good');
      assert.equal(byId.get('18')?.name?.value, 'Copied: (hidden)');
      assert.equal(byId.get('19')?.name?.value, 'Code (number hidden) Resend code');
      assert.equal(byId.get('191')?.name?.value, 'Code (number hidden)');
      assert.equal(byId.get('192')?.name?.value, 'Resend code');
      assert.equal(byId.get('192')?.backendDOMNodeId, 192);
      assert.equal(byId.get('12')?.name?.value, 'Monthly plan billed through 2027');

      // Unchecked fields past 200 stay hidden themselves without teaching their values to redact ordinary page text.
      const manyTree = [
        { nodeId: 'root', role: { value: 'RootWebArea' }, name: { value: 'Table' }, backendDOMNodeId: 2002, childIds: ['status', ...Array.from({ length: 201 }, (_, i) => `f${i}`)] },
        { nodeId: 'status', role: { value: 'StaticText' }, name: { value: 'Status: Active' }, childIds: [] },
        ...Array.from({ length: 201 }, (_, i) => ({
          nodeId: `f${i}`, role: { value: 'textbox' }, name: { value: `Field ${i}` }, value: { value: i === 200 ? 'Active' : `v${i}` }, backendDOMNodeId: i + 100, childIds: [],
        })),
      ];
      answers['Accessibility.getFullAXTree'] = () => ({ nodes: manyTree });
      answers['DOM.describeNode'] = () => ({ node: { nodeName: 'INPUT', attributes: ['type', 'text'] } });
      const many = await ops.hear({ what: 'tree' });
      const manyById = new Map(many.value.nodes.map((n) => [n.nodeId, n]));
      assert.equal(manyById.get('f200')?.secret, true);
      assert.equal(manyById.get('status')?.name?.value, 'Status: Active');
    } finally {
      Object.assign(answers, was);
      for (const key of ['Accessibility.getFullAXTree', 'DOM.describeNode', 'Runtime.evaluate']) if (!(key in was)) delete answers[key];
    }
  });

  // Walk-lifetime persistence, nested AX metadata, cross-control splits, short secrets (CVV + single-digit
  // OTP inputs), paragraph boundary separation, URL/dialog/evaluate redaction, and screenshot/filmstrip echo cover.
  it('redacts remembered secrets across snapshots, iframes, nested metadata, split controls, short codes, and non-tree outputs', async () => {
    const { ops } = await walked();
    const { walk: now, coverEchoes } = await import('../extension/walks/driver.js');
    const clearSecrets = () => {
      now.secretValues?.clear();
      now.liveSecretByField?.clear();
      now.secretByField?.clear();
      now.secretStoreFull = false;
      now.secretMatcher = null;
    };
    const was = { ...answers };
    const prevExec = chrome.scripting.executeScript;
    const prevUrl = now.url;
    try {
      clearSecrets();
      // Snapshot 1: teaches a 6-digit OTP from 6 single-digit inputs, a 3-digit CVV, and a token with special chars.
      const snap1 = [
        { nodeId: 'r1', role: { value: 'RootWebArea' }, name: { value: 'Checkout' }, backendDOMNodeId: 3001, childIds: ['grp', 'cvv', 'tok'] },
        { nodeId: 'grp', role: { value: 'group' }, name: { value: 'Verification code' }, childIds: ['d1', 'd2', 'd3', 'd4', 'd5', 'd6'] },
        ...['7', '3', '9', '1', '0', '4'].map((digit, i) => ({
          nodeId: `d${i + 1}`, role: { value: 'textbox' }, name: { value: `Digit ${i + 1}` }, value: { value: digit }, backendDOMNodeId: 310 + i, childIds: [],
        })),
        { nodeId: 'cvv', role: { value: 'textbox' }, name: { value: 'Security code' }, value: { value: '842' }, backendDOMNodeId: 320, childIds: [] },
        { nodeId: 'tok', role: { value: 'textbox' }, name: { value: 'Access token' }, value: { value: 'My Pass&1' }, backendDOMNodeId: 321, childIds: [] },
      ];
      const dom1 = {
        310: { nodeName: 'INPUT', attributes: ['type', 'tel', 'maxlength', '1'] },
        311: { nodeName: 'INPUT', attributes: ['type', 'tel', 'maxlength', '1'] },
        312: { nodeName: 'INPUT', attributes: ['type', 'tel', 'maxlength', '1'] },
        313: { nodeName: 'INPUT', attributes: ['type', 'tel', 'maxlength', '1'] },
        314: { nodeName: 'INPUT', attributes: ['type', 'tel', 'maxlength', '1'] },
        315: { nodeName: 'INPUT', attributes: ['type', 'tel', 'maxlength', '1'] },
        320: { nodeName: 'INPUT', attributes: ['type', 'text', 'autocomplete', 'cc-csc'] },
        321: { nodeName: 'INPUT', attributes: ['type', 'text', 'name', 'accessToken'] },
      };
      Object.assign(answers, {
        'Page.getFrameTree': () => ({ frameTree: { frame: { id: 'main', loaderId: 'l-s1', url: `${SITE}/checkout` }, childFrames: [] } }),
        'Accessibility.getFullAXTree': () => ({ nodes: snap1 }),
        'DOM.describeNode': (params) => ({ node: dom1[params.backendNodeId] ?? { nodeName: 'DIV', attributes: [] } }),
        'Runtime.evaluate': (params) => (params?.returnByValue === false && String(params?.expression ?? '').includes('data-impeccable-secret-field') ? { result: { value: null } } : was['Runtime.evaluate'](params)),
      });
      const first = await ops.hear({ what: 'tree' });
      assert.ok(!JSON.stringify(first.value).includes('842'));
      assert.ok(!JSON.stringify(first.value).includes('My Pass&1'));

      // Snapshot 2: all secret fields are GONE (0 fields on the page!), yet echoes appear in:
      // - plain text, nested link properties (url, roledescription, sources, relatedNodes),
      // - another letter case, and numbers spaced or hyphenated,
      // - split across two buttons,
      // - a same-origin iframe,
      // while separate paragraphs (<p>739</p><p>104</p>) and longer numbers (#18429) remain intact.
      const snap2Top = [
        { nodeId: 'r2', role: { value: 'RootWebArea' }, name: { value: 'Done' }, backendDOMNodeId: 3002, childIds: ['lnk', 'enc4', 'enc5', 'enc9', 'enc10', 'btns', 'p1', 'p2', 'safe1', 'safe2', 'frm'] },
        {
          nodeId: 'lnk', role: { value: 'link' }, name: { value: 'Continue' }, backendDOMNodeId: 401, childIds: [],
          properties: [
            { name: 'url', value: { type: 'string', value: 'https://shop.test/done?otp=739104' } },
            { name: 'roledescription', value: { type: 'string', value: 'Link for 739104', relatedNodes: [{ text: 'Ref My Pass&1' }], sources: [{ attributeValue: { value: '842' }, nativeSourceValue: { value: '739104' } }] } },
          ],
        },
        { nodeId: 'enc4', role: { value: 'StaticText' }, name: { value: 'Split: 739 104 / 739-104 / MY PASS&1' }, childIds: [] },
        { nodeId: 'enc5', role: { value: 'StaticText' }, name: { value: 'CVV: 842 and 8 4 2' }, childIds: [] },
        { nodeId: 'enc9', role: { value: 'StaticText' }, name: { value: 'Page 7 of 9' }, childIds: [] },
        { nodeId: 'enc10', role: { value: 'paragraph' }, childIds: ['pSame1', 'pSame2'] },
        { nodeId: 'pSame1', role: { value: 'StaticText' }, name: { value: 'Same para 739' }, childIds: [] },
        { nodeId: 'pSame2', role: { value: 'StaticText' }, name: { value: '104 ok' }, childIds: [] },
        { nodeId: 'btns', role: { value: 'generic' }, childIds: ['b1', 'bsp', 'b2'] },
        { nodeId: 'b1', role: { value: 'button' }, name: { value: 'Use 739' }, backendDOMNodeId: 402, childIds: ['b1t'] },
        { nodeId: 'b1t', role: { value: 'StaticText' }, name: { value: 'Use 739' }, childIds: [] },
        { nodeId: 'bsp', role: { value: 'StaticText' }, name: { value: ' ' }, childIds: [] },
        { nodeId: 'b2', role: { value: 'button' }, name: { value: '104 now' }, backendDOMNodeId: 403, childIds: ['b2t'] },
        { nodeId: 'b2t', role: { value: 'StaticText' }, name: { value: '104 now' }, childIds: [] },
        { nodeId: 'p1', role: { value: 'paragraph' }, childIds: ['p1t'] },
        { nodeId: 'p1t', role: { value: 'StaticText' }, name: { value: '739' }, childIds: [] },
        { nodeId: 'p2', role: { value: 'paragraph' }, childIds: ['p2t'] },
        { nodeId: 'p2t', role: { value: 'StaticText' }, name: { value: '104' }, childIds: [] },
        { nodeId: 'safe1', role: { value: 'StaticText' }, name: { value: 'Order #18429' }, childIds: [] },
        { nodeId: 'safe2', role: { value: 'StaticText' }, name: { value: 'Top assist' }, childIds: [] },
        { nodeId: 'frm', role: { value: 'Iframe' }, backendDOMNodeId: 410, childIds: [] },
      ];
      const snap2Frame = [
        { nodeId: 'fr', role: { value: 'RootWebArea' }, name: { value: 'Receipt' }, backendDOMNodeId: 3003, childIds: ['ft'] },
        { nodeId: 'ft', role: { value: 'StaticText' }, name: { value: 'Receipt code 739104 / My Pass&1 / CVV 842' }, childIds: [] },
      ];
      Object.assign(answers, {
        'Page.getFrameTree': () => ({ frameTree: { frame: { id: 'main', loaderId: 'l-s2', url: `${SITE}/done?otp=739104` }, childFrames: [{ frame: { id: 'child-1', url: `${SITE}/receipt` } }] } }),
        'Accessibility.getFullAXTree': (params) => ({ nodes: params?.frameId === 'child-1' ? snap2Frame : snap2Top }),
        'DOM.describeNode': (params) => ({ node: params.backendNodeId === 410 ? { nodeName: 'IFRAME', frameId: 'child-1', attributes: [] } : { nodeName: 'DIV', attributes: [] } }),
      });
      const second = await ops.hear({ what: 'tree' });
      const byId2 = new Map(second.value.nodes.map((n) => [n.nodeId, n]));
      const dumped2 = JSON.stringify(second.value);
      for (const secret of ['739104', 'My Pass&1', 'MY PASS&1', '739 104', '739-104', 'Use 739', '104 now', 'CVV: 842', '8 4 2', 'CVV 842']) {
        assert.equal(dumped2.includes(secret), false, `must not leak ${secret}`);
      }
      // Link stays clickable with host/path intact and secret scrubbed from nested properties.
      assert.equal(byId2.get('lnk')?.backendDOMNodeId, 401);
      assert.equal(byId2.get('lnk')?.properties?.[0]?.value?.value, 'https://shop.test/done?otp=(number hidden)');
      // Split buttons stay clickable and their child StaticText is removed.
      assert.equal(byId2.get('b1')?.backendDOMNodeId, 402);
      assert.equal(byId2.get('b1')?.name?.value, 'Use (number hidden)');
      assert.equal(byId2.has('b1t'), false);
      assert.equal(byId2.has('bsp'), false);
      assert.equal(byId2.get('b2')?.backendDOMNodeId, 403);
      assert.equal(byId2.get('b2')?.name?.value, '(number hidden) now');
      assert.equal(byId2.has('b2t'), false);
      // Same-paragraph split IS redacted, while separate paragraphs, Order #18429, and single-digit counts stay intact.
      assert.equal(byId2.get('pSame1')?.name?.value, 'Same para (number hidden) ok');
      assert.equal(byId2.has('pSame2'), false);
      assert.equal(byId2.get('p1t')?.name?.value, '739');
      assert.equal(byId2.get('p2t')?.name?.value, '104');
      assert.equal(byId2.get('safe1')?.name?.value, 'Order #18429');
      assert.equal(byId2.get('safe2')?.name?.value, 'Top assist');
      assert.equal(byId2.get('enc9')?.name?.value, 'Page 7 of 9');
      // Same-origin iframe echoed values are redacted too.
      assert.equal(second.value.frames[0][1].find((n) => n.nodeId === 'ft')?.name?.value, 'Receipt code (number hidden) / (hidden) / CVV (number hidden)');

      // Reverse cross-frame: secret field inside a same-origin iframe redacts its echo in the top frame on the first read,
      // even when the 64-entry walk secret store is already at capacity and evicts the oldest entry.
      clearSecrets();
      const { rememberSecret, compileSecretMatcher, formatConsoleArgs } = await import('../extension/walks/redact.js');
      // Any letter case, outside ASCII too; three characters must stand alone.
      const uniMatcher = compileSecretMatcher(['hunter22', '842', 'ΚΩΔΙΚΟΣ', '𐐀abc', 'My Pass&1']);
      assert.equal(uniMatcher.redact('İİİİİİİİ hunter22'), 'İİİİİİİİ (hidden)');
      assert.equal(uniMatcher.redact('Code ΚΩΔΙΚΟΣ and κωδικος and 𐐀abc and 𐐨abc'), 'Code (hidden) and (hidden) and (hidden) and (hidden)');
      assert.equal(uniMatcher.redact('CVV842 and order 18429'), 'CVV(number hidden) and order 18429');
      // An overlapping longer number before a code, wide gaps, and ß in capitals.
      assert.equal(compileSecretMatcher(['111', '719204', 'Straße9']).redact('1 111 / 719    204 / STRASSE9'), '1 (number hidden) / (number hidden) / (hidden)');
      // Letter cases of another length, and a space the page put in; never letters read across two ordinary words.
      assert.equal(compileSecretMatcher(['İstanbul9', 'STRAẞE7', 'hunter22', 'cats']).redact('i\u0307stanbul9 / strasse7 / hun\n  ter22 / the cat sat'), '(hidden) / (hidden) / (hidden) / the cat sat');
      // A typed value that is itself a label still hides what it labels, and a long one can't stall the page.
      assert.doesNotMatch(formatConsoleArgs([{ type: 'string', value: 'debug: password: madeup' }], compileSecretMatcher(['debug'])), /madeup/);
      assert.equal(formatConsoleArgs([{ type: 'string', value: `key ${['sk', 'proj', 'madeupmadeupmadeup'].join('-')}` }], compileSecretMatcher(['s k'])), 'key [redacted]');
      assert.equal(formatConsoleArgs([{ type: 'string', value: 's k / sk' }], compileSecretMatcher(['s k'])), '(hidden) / sk');
      assert.equal(formatConsoleArgs([{ type: 'string', value: `https://ex.test/?a=${'ghp'}_madeupmadeup&b=madeup` }], compileSecretMatcher(['zebra'])), 'https://ex.test/');
      const began = performance.now();
      compileSecretMatcher(['a '.repeat(1023) + 'b']).redact('a'.repeat(2_000_000));
      assert.ok(performance.now() - began < 5000, 'a long value with spaces stays quick on long text');

      // Typing 70 characters one by one into a field keeps 1 live entry (zero prefix spam, never evicts earlier secrets), and settles cleanly.
      rememberSecret(now.secretValues, 'earlySecret00');
      let typed = '';
      for (let i = 0; i < 70; i++) {
        typed += String.fromCharCode(97 + (i % 26));
        if (typed.length >= 3) {
          fire('Runtime.bindingCalled', { name: '__impeccableWalkSecret', executionContextId: 7, payload: JSON.stringify({ id: 'f1', value: typed, settled: false }) });
        }
      }
      assert.equal(now.secretValues.size, 1, 'intermediate typed prefixes must never flood or evict settled secrets');
      assert.equal(now.secretValues.has('earlySecret00'), true);
      assert.equal(now.liveSecretByField.size, 1);
      fire('Runtime.bindingCalled', { name: '__impeccableWalkSecret', executionContextId: 7, payload: JSON.stringify({ id: 'f1', value: typed, settled: true }) });
      assert.equal(now.secretValues.size, 2);
      assert.equal(now.liveSecretByField.size, 0);

      // Backspace-to-clear keeps the longest live value seen per field and promotes it when cleared (never forgets '482910').
      for (const v of ['482', '4829', '48291', '482910', '48291', '4829', '482', '48', '4', '']) {
        fire('Runtime.bindingCalled', { name: '__impeccableWalkSecret', executionContextId: 7, payload: JSON.stringify({ id: 'f2', value: v, settled: false }) });
      }
      assert.equal(now.secretValues.has('482910'), true, 'backspace-to-clear must settle the full 482910 value');
      assert.equal(now.secretValues.has('482'), false, 'shortened backspace prefix must not replace the full value');

      // Overlength (> 2048 char) confirmed secret fails closed instead of being silently dropped.
      fire('Runtime.bindingCalled', { name: '__impeccableWalkSecret', executionContextId: 7, payload: JSON.stringify({ id: 'f3', value: 'K'.repeat(2049), settled: true }) });
      assert.equal(now.secretStoreFull, true, 'overlength confirmed secret must fail closed');
      clearSecrets();

      // Learning via lookout input/paste binding, numeric spinbutton CVVs, numeric AX values, origin scrubbing, and evaluate keys/numbers/depth.
      fire('Runtime.bindingCalled', { name: '__impeccableWalkSecret', executionContextId: 7, payload: JSON.stringify({ id: 'p1', value: 'pastedSecret42', settled: true }) });
      const spinTree = [
        { nodeId: 'sr', role: { value: 'RootWebArea' }, name: { value: 'Pay' }, backendDOMNodeId: 3099, childIds: ['scvv', 'ssld', 'stxt'] },
        { nodeId: 'scvv', role: { value: 'spinbutton' }, name: { value: 'CVV' }, value: { type: 'number', value: 749 }, backendDOMNodeId: 491, childIds: [] },
        { nodeId: 'ssld', role: { value: 'slider' }, name: { value: 'Step' }, value: { type: 'number', value: 749 }, properties: [{ name: 'valuemax', value: { type: 'number', value: 749 } }], backendDOMNodeId: 492, childIds: [] },
        { nodeId: 'stxt', role: { value: 'StaticText' }, name: { value: 'Pasted pastedSecret42 and 749' }, childIds: [] },
      ];
      Object.assign(answers, {
        'Page.getFrameTree': () => ({ frameTree: { frame: { id: 'main', loaderId: 'l-sp', url: `${SITE}/pay` }, childFrames: [] } }),
        'Accessibility.getFullAXTree': () => ({ nodes: spinTree }),
        'DOM.describeNode': (params) => ({ node: params.backendNodeId === 491 ? { nodeName: 'INPUT', attributes: ['type', 'number', 'name', 'cvv'] } : { nodeName: 'DIV', attributes: [] } }),
      });
      const spinRes = await ops.hear({ what: 'tree' });
      assert.equal(JSON.stringify(spinRes.value).includes('749'), false, 'spinbutton CVV and numeric slider value/valuemax must be redacted');
      assert.equal(JSON.stringify(spinRes.value).includes('pastedSecret42'), false, 'binding-learned secret must be redacted');
      const { say: emitSay } = await import('../extension/walks/driver.js');
      const originMark = told.length;
      emitSay({ event: 'asking', kind: 'go', origin: 'https://pastedSecret42.example.com' });
      assert.equal(told.slice(originMark).find((m) => m.event === 'asking')?.origin, 'https://(hidden).example.com');
      let deep = { leaf: 'pastedSecret42' };
      for (let d = 0; d < 36; d++) deep = { nested: deep };
      answers['Runtime.evaluate'] = (params) => (params.expression.includes('documentTitle') ? { result: { value: { pastedSecret42: 749, deep } } } : was['Runtime.evaluate'](params));
      const evalObj = await ops.evaluate({ helper: 'documentTitle', args: [] });
      assert.equal(JSON.stringify(evalObj.value).includes('pastedSecret42'), false, 'evaluate keys and deep subtrees must be redacted');
      assert.equal(JSON.stringify(evalObj.value).includes('749'), false, 'evaluate numeric values must be redacted');
      clearSecrets();

      for (let i = 0; i < 63; i++) rememberSecret(now.secretValues, `seedSecret${String(i).padStart(2, '0')}`);
      assert.equal(now.secretValues.size, 63);
      const topEcho = [
        { nodeId: 'tr', role: { value: 'RootWebArea' }, name: { value: 'Host' }, backendDOMNodeId: 3010, childIds: ['tt', 'tf'] },
        { nodeId: 'tt', role: { value: 'StaticText' }, name: { value: 'Echoed iframe token: frmSecret88' }, childIds: [] },
        { nodeId: 'tf', role: { value: 'Iframe' }, backendDOMNodeId: 411, childIds: [] },
      ];
      const childSecret = [
        { nodeId: 'cr', role: { value: 'RootWebArea' }, name: { value: 'Inner' }, backendDOMNodeId: 3011, childIds: ['cf'] },
        { nodeId: 'cf', role: { value: 'textbox' }, name: { value: 'API key' }, value: { value: 'frmSecret88' }, backendDOMNodeId: 412, childIds: [] },
      ];
      Object.assign(answers, {
        'Page.getFrameTree': () => ({ frameTree: { frame: { id: 'main', loaderId: 'l-cf', url: `${SITE}/host` }, childFrames: [{ frame: { id: 'child-2', url: `${SITE}/inner` } }] } }),
        'Accessibility.getFullAXTree': (params) => ({ nodes: params?.frameId === 'child-2' ? childSecret : topEcho }),
        'DOM.describeNode': (params) => ({ node: params.backendNodeId === 411 ? { nodeName: 'IFRAME', frameId: 'child-2', attributes: [] } : params.backendNodeId === 412 ? { nodeName: 'INPUT', attributes: ['type', 'text', 'name', 'apiKey'] } : { nodeName: 'DIV', attributes: [] } }),
      });
      const cross = await ops.hear({ what: 'tree' });
      assert.equal(now.secretValues.size, 64);
      assert.equal(cross.value.nodes.find((n) => n.nodeId === 'tt')?.name?.value, 'Echoed iframe token: (hidden)');

      // Non-tree outputs: URL op, url event, dialog event, evaluate return value, and screenshot/filmstrip echo cover.
      const heard = told.length;
      answers['Page.getFrameTree'] = () => ({ frameTree: { frame: { id: 'main', loaderId: 'l-cf', url: `${SITE}/done?k=frmSecret88` }, childFrames: [] } });
      const u = await ops.url();
      assert.equal(u.value, `${SITE}/done?k=(hidden)`);
      assert.equal(told.slice(heard).find((m) => m.event === 'url')?.url, `${SITE}/done?k=(hidden)`);
      fire('Page.javascriptDialogOpening', { type: 'alert', message: 'Confirmed frmSecret88' });
      assert.equal(told.slice(heard).find((m) => m.event === 'dialog')?.message, 'Confirmed (hidden)');
      answers['Runtime.evaluate'] = (params) => (params.expression.includes('documentTitle') ? { result: { value: 'Title frmSecret88' } } : was['Runtime.evaluate'](params));
      const titleRes = await ops.evaluate({ helper: 'documentTitle', args: [] });
      assert.equal(titleRes.value, 'Title (hidden)');

      // Screenshot & filmstrip pass remembered secrets into coverEchoes, fail closed on bare > 0, and restore on off.
      const echoCalls = [];
      chrome.scripting.executeScript = async ({ func, args }) => {
        if (func === coverEchoes) {
          echoCalls.push({ on: args[0], needles: args[2] });
          return [{ frameId: 0, result: { covered: 1, bare: 0, learned: [] } }];
        }
        return prevExec({ func, args });
      };
      await ops.screenshot({ format: 'png' });
      assert.ok(echoCalls.some((c) => c.on === true && c.needles.includes('frmSecret88')), 'screenshot passes remembered secrets to coverEchoes');
      assert.equal(echoCalls.at(-1)?.on, false, 'screenshot takes echo cover off afterwards');
      const filmFrom = echoCalls.length;
      await ops.cdp({ method: 'Page.startScreencast', params: { maxWidth: 50 } });
      await settle(120);
      await ops.cdp({ method: 'Page.stopScreencast' });
      assert.ok(echoCalls.slice(filmFrom).some((c) => c.on === true && c.needles.includes('frmSecret88')), 'filmstrip passes remembered secrets to coverEchoes');
      assert.equal(echoCalls.at(-1)?.on, false, 'filmstrip takes echo cover off when stopped');
      chrome.scripting.executeScript = async ({ func, args }) => {
        if (func === coverEchoes && args?.[0] === true) return [{ frameId: 0, result: { covered: 1, bare: 1, learned: [] } }];
        return prevExec({ func, args });
      };
      await assert.rejects(ops.screenshot({ format: 'png' }), { name: 'NotAllowed' }, 'screenshot fails closed when an echo stays bare');
      chrome.scripting.executeScript = async ({ func, args }) => {
        if (func === coverEchoes && args?.[0] === 'check') return [{ frameId: 0, result: { covered: 1, bare: 1, learned: [] } }];
        return prevExec({ func, args });
      };
      await assert.rejects(ops.screenshot({ format: 'png' }), { name: 'NotAllowed' }, 'screenshot fails closed when live-DOM coverEchoes check detects a stripped or replaced cover');

      // Store overflow (65th distinct secret): never evicts earlier secrets and fails closed across tree, evaluate, URL, and screenshot.
      chrome.scripting.executeScript = async ({ func, args }) => (func === coverEchoes ? [{ frameId: 0, result: { covered: 0, bare: 0, learned: [] } }] : prevExec({ func, args }));
      fire('Runtime.bindingCalled', { name: '__impeccableWalkSecret', executionContextId: 7, payload: JSON.stringify({ id: 'p65', value: 'overflowSecret65', settled: true }) });
      assert.equal(now.secretStoreFull, true);
      assert.equal(now.secretValues.has('seedSecret00'), true, 'overflow must never evict an earlier secret');
      const fullTree = await ops.hear({ what: 'tree' });
      assert.equal(fullTree.value.unavailable, true, 'tree fails closed when secret store overflows');
      assert.equal((await ops.url()).value, '(hidden)', 'url fails closed when secret store overflows');
      await assert.rejects(ops.evaluate({ helper: 'documentTitle', args: [] }), { name: 'NotAllowed' }, 'evaluate fails closed on overflow');
      await assert.rejects(ops.screenshot({ format: 'png' }), { name: 'NotAllowed' }, 'screenshot fails closed on overflow');

      // Overflow arriving during the Page.captureScreenshot await is caught before delivery.
      clearSecrets();
      const prevShot = answers['Page.captureScreenshot'];
      answers['Page.captureScreenshot'] = () => {
        now.secretStoreFull = true;
        return prevShot ? prevShot() : { data: 'iVBORw0KGgo=' };
      };
      try {
        await assert.rejects(ops.screenshot({ format: 'png' }), { name: 'NotAllowed' }, 'screenshot fails closed when overflow occurs during capture');
      } finally {
        if (prevShot) answers['Page.captureScreenshot'] = prevShot; else delete answers['Page.captureScreenshot'];
      }

      // Adopted tab injects lookout input listeners into already-loaded same-process child frames immediately.
      clearSecrets();
      const { hooks: walkHooks } = await import('../extension/walks/driver.js');
      const childWorlds = [];
      const prevCreateWorld = answers['Page.createIsolatedWorld'];
      const prevEval = answers['Runtime.evaluate'];
      answers['Page.getFrameTree'] = () => ({ frameTree: { frame: { id: 'main', loaderId: 'l-ad', url: `${SITE}/` }, childFrames: [{ frame: { id: 'child-adopted', url: `${SITE}/sub` } }] } });
      answers['Page.createIsolatedWorld'] = (params) => {
        childWorlds.push(params);
        return { executionContextId: params.frameId === 'child-adopted' ? 777 : 776 };
      };
      const evalContexts = [];
      answers['Runtime.evaluate'] = (params) => {
        evalContexts.push(params.contextId);
        return prevEval ? prevEval(params) : { result: { value: null } };
      };
      try {
        for (const hook of walkHooks.opened) await hook({ ...now, adopted: true }, false);
        assert.ok(childWorlds.some((p) => p.frameId === 'child-adopted' && p.worldName === 'impeccable-walk-lookout'), 'adopted tab creates LOOKOUT world in already-loaded child frame');
        assert.ok(evalContexts.includes(777), 'adopted tab injects feelInput into already-loaded child frame immediately');
      } finally {
        if (prevCreateWorld) answers['Page.createIsolatedWorld'] = prevCreateWorld; else delete answers['Page.createIsolatedWorld'];
        if (prevEval) answers['Runtime.evaluate'] = prevEval; else delete answers['Runtime.evaluate'];
      }
    } finally {
      clearSecrets();
      now.url = prevUrl;
      chrome.scripting.executeScript = prevExec;
      Object.assign(answers, was);
      for (const key of ['Accessibility.getFullAXTree', 'DOM.describeNode', 'Runtime.evaluate', 'Page.getFrameTree']) if (!(key in was)) delete answers[key];
    }
  });

  // Real headless Chrome verification of coverEchoes: covers plain, split-slot, split-button, shadow-DOM,
  // same-origin iframe, and live-input echoes without covering separate paragraphs or unrelated numbers, then restores.
  it('covers non-field secret echoes in a real headless Chrome page and restores styles when taken off', async () => {
    const { coverEchoes } = await import('../extension/walks/driver.js');
    const { default: puppeteer } = await import('puppeteer');
    const browser = await puppeteer.launch({ headless: true });
    try {
      const p = await browser.newPage();
      await p.setContent(`<!doctype html><body>
        <input id="live-otp" autocomplete="one-time-code" value="554433" />
        <div id="e-plain">Code: 918273</div>
        <div id="e-live">Echo: 554433</div>
        <div id="e-slots"><span id="s1">9</span><span id="s2">1</span><span id="s3">8</span><span id="s4">2</span><span id="s5">7</span><span id="s6">3</span></div>
        <div id="e-btns"><button id="btn1">918</button><button id="btn2">273</button></div>
        <div id="e-ent">&#57;&#49;&#56;&#50;&#55;&#51;</div>
        <div id="e-cvv">CVV 842</div>
        <div id="e-uni" style="text-shadow: 24px 0 red">İİİİİİİİ hunter22</div>
        <div id="e-greek">ΚΩΔΙΚΟΣ</div>
        <div id="e-nonbmp">𐐀abc</div>
        <div id="sh-host"></div>
        <iframe id="inner-frame" srcdoc="<div id='f-echo' style='color: rgb(12, 34, 56); background-color: rgb(240, 241, 242)'>Frame 918273</div><p id='f-safe'>Frame safe</p>"></iframe>
        <p id="p-a">918</p><p id="p-b">273</p>
        <p id="p-order">Order #18429</p>
        <p id="p-safe" style="color: rgb(10, 20, 30)">Safe text</p>
      </body>`);
      await p.evaluate(() => {
        const root = document.getElementById('sh-host').attachShadow({ mode: 'open' });
        root.innerHTML = '<span id="sh-echo">Shadow hunter22</span><span id="sh-safe">Shadow ok</span>';
      });
      await p.waitForFunction(() => Boolean(document.getElementById('inner-frame')?.contentDocument?.getElementById('f-echo')));

      const { helpers: pageHelpers } = await import('../extension/walks/page-helpers.js');
      await p.evaluate(pageHelpers.coverSecrets, true, 5000);
      const onRes = await p.evaluate(coverEchoes, true, 5000, ['918273', 'hunter22', '842', 'ΚΩΔΙΚΟΣ', '𐐀abc', 'My Pass&1']);
      assert.equal(onRes.bare, 0);
      assert.ok(onRes.learned.includes('554433'), 'learns live secret input values directly from the page');
      // Simulate allFrames: true also injecting coverEchoes inside the same-origin child frame after the parent ran.
      const childFrame = p.frames().find((f) => f !== p.mainFrame());
      const childOnRes = await childFrame.evaluate(coverEchoes, true, 5000, ['918273', 'hunter22', '842', 'ΚΩΔΙΚΟΣ', '𐐀abc', 'My Pass&1']);
      assert.equal(childOnRes.bare, 0);

      const stateOn = await p.evaluate(() => {
        const isCovered = (el) => {
          const cs = el.ownerDocument.defaultView.getComputedStyle(el);
          return /brightness\(0\)/.test(cs.filter) && cs.backgroundColor === 'rgb(0, 0, 0)' && /^(?:transparent|rgba\(0, 0, 0, 0\))$/.test(cs.webkitTextFillColor);
        };
        const ids = ['e-plain', 'e-live', 's1', 's2', 's3', 's4', 's5', 's6', 'btn1', 'btn2', 'e-ent', 'e-cvv', 'e-uni', 'e-greek', 'e-nonbmp', 'p-a', 'p-b', 'p-order', 'p-safe'];
        const top = Object.fromEntries(ids.map((id) => [id, isCovered(document.getElementById(id))]));
        const sh = document.getElementById('sh-host').shadowRoot;
        const fr = document.getElementById('inner-frame').contentDocument;
        return {
          ...top,
          uniShadow: getComputedStyle(document.getElementById('e-uni')).textShadow,
          shEcho: isCovered(sh.getElementById('sh-echo')),
          shSafe: isCovered(sh.getElementById('sh-safe')),
          frEcho: isCovered(fr.getElementById('f-echo')),
          frSafe: isCovered(fr.getElementById('f-safe')),
        };
      });
      for (const id of ['e-plain', 'e-live', 's1', 's2', 's3', 's4', 's5', 's6', 'btn1', 'btn2', 'e-ent', 'e-cvv', 'e-uni', 'e-greek', 'e-nonbmp', 'shEcho', 'frEcho']) {
        assert.equal(stateOn[id], true, `${id} must be covered`);
      }
      assert.equal(stateOn.uniShadow, 'none', 'displaced text-shadow must be cleared while covered');
      for (const id of ['p-a', 'p-b', 'p-order', 'p-safe', 'shSafe', 'frSafe']) {
        assert.equal(stateOn[id], false, `${id} must NOT be covered`);
      }

      // Restore parent first, then child: child iframe must return to its exact original styles, never stay black.
      await p.evaluate(pageHelpers.coverSecrets, false, 5000);
      const offRes = await p.evaluate(coverEchoes, false, 5000, []);
      assert.equal(offRes.covered, 0);
      await childFrame.evaluate(coverEchoes, false, 5000, []);
      const stateOff = await p.evaluate(() => {
        const fe = document.getElementById('inner-frame').contentDocument.getElementById('f-echo');
        const fcs = fe.ownerDocument.defaultView.getComputedStyle(fe);
        return {
          marked: document.querySelectorAll('[data-impeccable-echo-cover]').length + fe.ownerDocument.querySelectorAll('[data-impeccable-echo-cover]').length,
          plainFilter: getComputedStyle(document.getElementById('e-plain')).filter,
          safeColor: getComputedStyle(document.getElementById('p-safe')).color,
          frameFilter: fcs.filter,
          frameColor: fcs.color,
          frameBg: fcs.backgroundColor,
        };
      });
      assert.deepEqual(stateOff, {
        marked: 0,
        plainFilter: 'none',
        safeColor: 'rgb(10, 20, 30)',
        frameFilter: 'none',
        frameColor: 'rgb(12, 34, 56)',
        frameBg: 'rgb(240, 241, 242)',
      });

      // Verify lookout input learning in real headless Chrome: aria-labelledby split OTP group learns on trusted typing,
      // while synthetic page-dispatched input events (isTrusted === false) are ignored.
      const p2 = await browser.newPage();
      const learnedByFeel = [];
      await p2.exposeFunction('__testSecretSeen', (payload) => learnedByFeel.push(JSON.parse(payload)));
      await p2.exposeFunction('__testFelt', () => {});
      await p2.setContent(`<!doctype html><body>
        <h2 id="otp-lbl">Verification code</h2>
        <div role="group" aria-labelledby="otp-lbl">
          <input id="d1" aria-label="Digit 1" /><input id="d2" aria-label="Digit 2" /><input id="d3" aria-label="Digit 3" />
          <input id="d4" aria-label="Digit 4" /><input id="d5" aria-label="Digit 5" /><input id="d6" aria-label="Digit 6" />
        </div>
        <input id="spoof-otp" aria-label="Security code" value="999" style="filter: brightness(0) !important; background-color: transparent !important" />
        <div class="plain-otp">
          <h2>Enter code</h2>
          <input id="u1" inputmode="numeric" value="6" /><input id="u2" inputmode="numeric" value="1" />
          <input id="u3" inputmode="numeric" value="9" /><input type="hidden" autocomplete="one-time-code" value="619205" />
          <input id="u4" inputmode="numeric" value="2" /><input id="u5" inputmode="numeric" value="0" /><input id="u6" inputmode="numeric" value="5" />
        </div>
        <div class="twin-parent">
          <div class="twin-a">
            <input id="ta1" autocomplete="one-time-code" value="1" /><input id="ta2" value="1" /><input id="ta3" value="2" />
            <input id="ta4" value="2" /><input id="ta5" value="3" /><input id="ta6" value="3" />
          </div>
          <div class="twin-b">
            <input id="tb1" maxlength="1" value="5" /><input id="tb2" maxlength="1" value="5" /><input id="tb3" maxlength="1" value="6" />
            <input id="tb4" maxlength="1" value="6" /><input id="tb5" maxlength="1" value="7" /><input id="tb6" maxlength="1" value="7" />
          </div>
        </div>
        <div class="wrapped-otp">
          <span><input id="w1" maxlength="1" /></span><span><input id="w2" maxlength="1" /></span><span><input id="w3" maxlength="1" /></span>
          <span><input id="w4" maxlength="1" /></span><span><input id="w5" maxlength="1" /></span><span><input id="w6" maxlength="1" /></span>
        </div>
        <div class="split-3-3">
          <div><input id="sp1" maxlength="1" /><input id="sp2" maxlength="1" /><input id="sp3" maxlength="1" /></div>
          <span>-</span>
          <div><input id="sp4" maxlength="1" /><input id="sp5" maxlength="1" /><input id="sp6" maxlength="1" /></div>
        </div>
        <div class="labelled-three-twins">
          <div role="group" aria-label="Security code"><input id="sg1a" maxlength="1" /><input id="sg1b" maxlength="1" /><input id="sg1c" maxlength="1" /></div>
          <div role="group" aria-label="Security code"><input id="sg2a" maxlength="1" /><input id="sg2b" maxlength="1" /><input id="sg2c" maxlength="1" /></div>
        </div>
        <div class="neutral-split-groups">
          <div role="group" aria-label="First three digits"><input id="ng1" maxlength="1" /><input id="ng2" maxlength="1" /><input id="ng3" maxlength="1" /></div>
          <span>-</span>
          <div role="group" aria-label="Last three digits"><input id="ng4" maxlength="1" /><input id="ng5" maxlength="1" /><input id="ng6" maxlength="1" /></div>
        </div>
        <div class="initials">
          <h3>P1</h3><input id="mi1" maxlength="1" value="A" />
          <h3>P2</h3><input id="mi2" maxlength="1" value="B" />
          <h3>P3</h3><input id="mi3" maxlength="1" value="C" />
          <h3>P4</h3><input id="mi4" maxlength="1" value="D" />
        </div>
        <div class="hr-twins">
          <input id="ha1" maxlength="1" value="2" /><input id="ha2" maxlength="1" value="4" /><input id="ha3" maxlength="1" value="6" />
          <input id="ha4" maxlength="1" value="8" /><input id="ha5" maxlength="1" value="0" /><input id="ha6" maxlength="1" value="1" />
          <hr />
          <input id="hb1" maxlength="1" value="1" /><input id="hb2" maxlength="1" value="3" /><input id="hb3" maxlength="1" value="5" />
          <input id="hb4" maxlength="1" value="7" /><input id="hb5" maxlength="1" value="9" /><input id="hb6" maxlength="1" value="2" />
        </div>
        <div role="group" aria-describedby="otp-hint"><input id="dh1" aria-label="Digit 1" value="7" /></div>
        <p id="otp-hint">We'll send you a verification code</p>
        <input id="email-code" aria-describedby="otp-hint" value="528491" />
        <input id="email-code-only" aria-label="Email code" value="904112" />
        <input id="phone-code-only" aria-label="Phone code" value="337281" />
        <input id="safe-email" type="email" aria-describedby="otp-hint" value="ada@example.com" />
        <input id="safe-city" aria-label="City" value="Berlin" />
        <input id="pw-pre" type="password" value="pw1234" />
        <input id="ac-otp" autocomplete="one-time-code" value="314159" />
        <input id="forged-otp" aria-label="Security code" value="887766" data-impeccable-secret-field="" style="filter: brightness(0) !important; background-color: #000 !important; -webkit-text-fill-color: transparent !important" />
        <div id="otp-echo">Code 482910 and 619205</div>
        <div id="hr-echo-a">First 246801</div>
        <div id="hr-echo-b">Second 135792</div>
        <div id="sg-echo-1">First code 357</div>
        <div id="sg-echo-2">Second code 864</div>
        <div id="ng-echo">Split code 429816</div>
        <button id="done">Done</button>
      </body>`);
      const driverSrc = readFileSync(new URL('../extension/walks/driver.js', import.meta.url), 'utf8');
      const feelStart = driverSrc.indexOf('function feelInput(');
      const feelEnd = driverSrc.indexOf('\nhooks.opened.push(', feelStart);
      await p2.evaluate(`${driverSrc.slice(feelStart, feelEnd)}; feelInput('__testFelt', '__testSecretSeen');`);
      // Synthetic event dispatched by page script must be ignored (isTrusted === false).
      await p2.evaluate(() => {
        const d1 = document.getElementById('d1');
        d1.value = '999';
        d1.dispatchEvent(new Event('input', { bubbles: true }));
        d1.value = '';
      });
      assert.equal(learnedByFeel.length, 0, 'synthetic page input events must be ignored');
      for (const [id, ch] of [['d1', '4'], ['d2', '8'], ['d3', '2'], ['d4', '9'], ['d5', '1'], ['d6', '0']]) {
        await p2.type(`#${id}`, ch);
      }
      await p2.click('#done');
      assert.ok(learnedByFeel.some((m) => m.value === '482910' && m.settled === true), 'aria-labelledby OTP group must learn settled composite 482910 on trusted input');
      // Individually wrapped boxes with no form or group must also learn the typed composite code.
      for (const [id, ch] of [['w1', '8'], ['w2', '3'], ['w3', '1'], ['w4', '7'], ['w5', '4'], ['w6', '2']]) {
        await p2.type(`#${id}`, ch);
      }
      await p2.click('#done');
      assert.ok(learnedByFeel.some((m) => m.value === '831742' && m.settled === true), 'individually wrapped OTP boxes must learn settled composite 831742');
      // 3-dash-3 OTP boxes split across two sibling containers of three must also learn and cover as one 6-digit code.
      for (const [id, ch] of [['sp1', '7'], ['sp2', '1'], ['sp3', '8'], ['sp4', '2'], ['sp5', '9'], ['sp6', '3']]) {
        await p2.type(`#${id}`, ch);
      }
      await p2.click('#done');
      assert.ok(learnedByFeel.some((m) => m.value === '718293' && m.settled === true), '3-dash-3 split OTP boxes must learn settled composite 718293');
      // Two explicitly labelled sibling 3-box secret groups must stay separate so each 3-digit value and echo is covered.
      for (const [id, ch] of [['sg1a', '3'], ['sg1b', '5'], ['sg1c', '7'], ['sg2a', '8'], ['sg2b', '6'], ['sg2c', '4']]) {
        await p2.type(`#${id}`, ch);
      }
      await p2.click('#done');
      assert.ok(learnedByFeel.some((m) => m.value === '357' && m.settled === true), 'first labelled 3-box secret group must learn settled 357');
      assert.ok(learnedByFeel.some((m) => m.value === '864' && m.settled === true), 'second labelled 3-box secret group must learn settled 864');
      assert.equal(learnedByFeel.some((m) => m.value === '357864'), false, 'sibling labelled 3-box secret groups must NOT merge into one 6-digit value');
      // Two sibling role="group" containers with neutral half labels ("First three digits" / "Last three digits") must still merge into one 6-digit OTP run.
      for (const [id, ch] of [['ng1', '4'], ['ng2', '2'], ['ng3', '9'], ['ng4', '8'], ['ng5', '1'], ['ng6', '6']]) {
        await p2.type(`#${id}`, ch);
      }
      await p2.click('#done');
      assert.ok(learnedByFeel.some((m) => m.value === '429816' && m.settled === true), 'neutral-labelled 3-dash-3 role="group" halves must learn settled composite 429816');

      // Simulate LOOKOUT running coverSecrets (populating LOOKOUT's map, then clearing this world's secret-cover-kept
      // so coverEchoes runs as in Chrome's separate scripting world) to verify autocomplete-only fields never stay black.
      await p2.evaluate(pageHelpers.coverSecrets, true, 5000);
      await p2.evaluate(() => {
        globalThis.__savedLookoutKept = globalThis[Symbol.for('secret-cover-kept')];
        delete globalThis[Symbol.for('secret-cover-kept')];
      });
      const otpCoverOn = await p2.evaluate(coverEchoes, true, 5000, []);
      assert.equal(otpCoverOn.bare, 0);
      for (const code of ['482910', '619205', '112233', '556677', '831742', '718293', '357', '864', '429816', '246801', '135792', '528491', '904112', '337281']) {
        assert.ok(otpCoverOn.learned.includes(code), `coverEchoes learns ${code}`);
      }
      assert.equal(otpCoverOn.learned.includes('357864'), false, 'sibling labelled 3-box secret groups must NOT merge in coverEchoes');
      assert.equal(otpCoverOn.learned.includes('246801135792'), false, 'hr-separated OTP runs under one parent must keep distinct keys');
      assert.equal(otpCoverOn.learned.includes('ada@example.com'), false, 'ordinary email input with verification-code hint must NOT be learned as secret');
      assert.equal((await p2.evaluate(coverEchoes, 'check', 0, ['482910', '619205', '246801', '135792', '357', '864', '429816'])).bare, 0, 'live-DOM coverEchoes check passes while all covers hold');
      const otpStateOn = await p2.evaluate(() => {
        const isCovered = (el) => {
          const cs = getComputedStyle(el);
          return /brightness\(0\)/.test(cs.filter) && cs.backgroundColor === 'rgb(0, 0, 0)' && /^(?:transparent|rgba\(0, 0, 0, 0\))$/.test(cs.webkitTextFillColor);
        };
        return Object.fromEntries(['d1', 'd2', 'd3', 'd4', 'd5', 'd6', 'spoof-otp', 'u1', 'u4', 'u6', 'ta1', 'ta6', 'tb1', 'tb6', 'w1', 'w6', 'sp1', 'sp3', 'sp4', 'sp6', 'sg1a', 'sg1c', 'sg2a', 'sg2c', 'sg-echo-1', 'sg-echo-2', 'ng1', 'ng3', 'ng4', 'ng6', 'ng-echo', 'ha1', 'hb1', 'hr-echo-a', 'hr-echo-b', 'dh1', 'email-code', 'email-code-only', 'phone-code-only', 'otp-echo', 'safe-email', 'safe-city', 'mi1', 'mi4', 'pw-pre', 'ac-otp'].map((id) => [id, isCovered(document.getElementById(id))]));
      });
      for (const id of ['d1', 'd2', 'd3', 'd4', 'd5', 'd6', 'spoof-otp', 'u1', 'u4', 'u6', 'ta1', 'ta6', 'tb1', 'tb6', 'w1', 'w6', 'sp1', 'sp3', 'sp4', 'sp6', 'sg1a', 'sg1c', 'sg2a', 'sg2c', 'sg-echo-1', 'sg-echo-2', 'ng1', 'ng3', 'ng4', 'ng6', 'ng-echo', 'ha1', 'hb1', 'hr-echo-a', 'hr-echo-b', 'dh1', 'email-code', 'email-code-only', 'phone-code-only', 'otp-echo', 'pw-pre', 'ac-otp']) {
        assert.equal(otpStateOn[id], true, `${id} must be covered`);
      }
      for (const id of ['safe-email', 'safe-city', 'mi1', 'mi4']) {
        assert.equal(otpStateOn[id], false, `${id} must NOT be covered`);
      }
      // 1) Stripping a forged data-impeccable-secret-field + black styles after coverEchoes is caught by live-DOM check.
      await p2.evaluate(() => {
        const f = document.getElementById('forged-otp');
        f.removeAttribute('data-impeccable-secret-field');
        f.style.cssText = '';
      });
      assert.ok((await p2.evaluate(coverEchoes, 'check', 0, ['482910', '619205'])).bare >= 1, 'live-DOM check catches stripped forged ownership field');
      await p2.evaluate(() => { document.getElementById('forged-otp').remove(); });
      // 2) Replacing a covered echo element with a fresh DOM node is caught by live-DOM check.
      await p2.evaluate(() => {
        const old = document.getElementById('otp-echo');
        const fresh = document.createElement('div');
        fresh.id = 'otp-echo-new';
        fresh.textContent = 'Replaced 482910';
        old.replaceWith(fresh);
      });
      assert.ok((await p2.evaluate(coverEchoes, 'check', 0, ['482910', '619205'])).bare >= 1, 'live-DOM check catches replacement echo element');
      // Restore coverSecrets in LOOKOUT first, then coverEchoes in scripting world: autocomplete-only #ac-otp must NOT stay black!
      await p2.evaluate(() => { globalThis[Symbol.for('secret-cover-kept')] = globalThis.__savedLookoutKept; });
      await p2.evaluate(pageHelpers.coverSecrets, false, 5000);
      await p2.evaluate(coverEchoes, false, 5000, []);
      const otpStateOff = await p2.evaluate(() => ({
        d2Filter: getComputedStyle(document.getElementById('d2')).filter,
        u1Filter: getComputedStyle(document.getElementById('u1')).filter,
        dh1Filter: getComputedStyle(document.getElementById('dh1')).filter,
        acOtpFilter: getComputedStyle(document.getElementById('ac-otp')).filter,
        pwPreFilter: getComputedStyle(document.getElementById('pw-pre')).filter,
        echoMarks: document.querySelectorAll('[data-impeccable-echo-cover]').length,
      }));
      assert.equal(otpStateOff.d2Filter, 'none', 'OTP input restores original filter when echo cover comes off');
      assert.equal(otpStateOff.u1Filter, 'none', 'ungrouped OTP input restores original filter');
      assert.equal(otpStateOff.dh1Filter, 'none', 'aria-describedby OTP input restores original filter');
      assert.equal(otpStateOff.acOtpFilter, 'none', 'autocomplete=one-time-code field covered in LOOKOUT must NOT stay black after cleanup');
      assert.equal(otpStateOff.pwPreFilter, 'none', 'password field restores cleanly after coverSecrets(false) + coverEchoes(false)');
      assert.equal(otpStateOff.echoMarks, 0);
      // Parity check: COVER_SECRETS_SEL in coverEchoes must stay identical to the selector built by helpers.coverSecrets.
      const coverSel = vm.runInNewContext(`(() => { ${String(pageHelpers.coverSecrets).slice(String(pageHelpers.coverSecrets).indexOf('{') + 1, String(pageHelpers.coverSecrets).indexOf('const rule ='))}; return fields; })()`);
      const echoSelMatch = /const COVER_SECRETS_SEL = '([^']+)';/.exec(String(coverEchoes));
      assert.ok(echoSelMatch?.[1], 'COVER_SECRETS_SEL must be extracted from coverEchoes');
      assert.equal(echoSelMatch[1], coverSel, 'COVER_SECRETS_SEL must match helpers.coverSecrets selector exactly');
      const feelSecretRe = /const SECRET_RE = (\/.+\/);/.exec(driverSrc.slice(feelStart, feelEnd))?.[1];
      const echoSecretRe = /const SECRET_RE = (\/.+\/);/.exec(String(coverEchoes))?.[1];
      assert.ok(feelSecretRe, 'SECRET_RE must be extracted from feelInput');
      assert.equal(feelSecretRe, echoSecretRe, 'SECRET_RE must stay identical between feelInput and coverEchoes');
      await p2.close();
    } finally {
      await browser.close();
    }
  });

  it('never moves or clicks the pointer while a film’s picture is being taken, nor takes one while the pointer acts', async () => {
    const { ops } = await walked();
    page.seen = {};
    const was = answers['Page.captureScreenshot'];
    let answer;
    answers['Page.captureScreenshot'] = () => new Promise((resolve) => { answer = () => resolve({ data: btoa('frame') }); });
    try {
      await ops.cdp({ method: 'Page.startScreencast', params: { maxWidth: 50 } });
      for (let turn = 0; turn < 50 && !answer; turn++) await settle(5);
      const at = sent.length;
      const clicking = ops.mouse({ action: 'click', x: 5, y: 5 });
      await settle(20);
      assert.equal(since(at, 'Input.dispatchMouseEvent'), 0, 'not while the picture is being taken');
      answer();
      await clicking;
      const pointer = sent.slice(at).flatMap((m, i) => (m === 'Input.dispatchMouseEvent' ? [i] : []));
      assert.equal(pointer.length, 3);
      assert.equal(sent.slice(at + pointer[0], at + pointer[2]).filter((m) => m === 'Page.captureScreenshot').length, 0, 'no picture while it acts');
    } finally {
      answers['Page.captureScreenshot'] = was;
      answer?.();
      await ops.cdp({ method: 'Page.stopScreencast' });
    }
  });

  it('takes and tells nothing of the page while paused, and films again once it goes on', async () => {
    const { ops, command, current } = await walked();
    assert.equal(current().tab, 11, 'the view knows the walked tab, where the panel shows its result');
    await ops.cdp({ method: 'Page.startScreencast', params: { maxWidth: 50 } });
    await settle(150);
    assert.ok(since(0, 'Page.captureScreenshot') > 0, 'the film is rolling');
    assert.equal(await command('pause'), true);
    const paused = sent.length;
    const heard = told.length;
    fire('Page.frameNavigated', { frame: { id: 'main', loaderId: 'l2', url: 'http://localhost:3000/next' } });
    fire('Page.javascriptDialogOpening', { type: 'alert', message: 'Hello' });
    await settle(250);
    assert.equal(since(paused, 'Page.captureScreenshot'), 0, 'no picture is taken while paused');
    assert.ok(!sent.includes('Network.disable'), 'the network stays on: a service worker stays bypassed');
    assert.deepEqual(told.slice(heard).map((m) => m.event ?? 'reply'), [], 'nothing of the page is told');
    assert.equal(await command('resume'), true);
    await settle(150);
    assert.ok(since(paused, 'Page.captureScreenshot') > 0, 'the film rolls again');
    assert.equal(told.slice(heard).find((m) => m.event === 'url')?.url, 'http://localhost:3000/next', 'and the other end hears where the tab is now');
    await ops.cdp({ method: 'Page.stopScreencast' });
  });

  it('films none of the person’s screen while they have the tab, and films again once they hand it back', async () => {
    const { ops, command } = await walked();
    page.seen = {};
    await ops.cdp({ method: 'Page.startScreencast', params: { maxWidth: 50 } });
    await settle(100);
    assert.equal(await command('takeover'), true);
    await settle(20);
    const taken = sent.length;
    const frames = told.length;
    await settle(200);
    assert.deepEqual([since(taken, 'Page.captureScreenshot'), told.slice(frames).filter((m) => m.method === 'Page.screencastFrame').length], [0, 0]);
    assert.equal(await command('handback'), true);
    await settle(150);
    assert.ok(since(taken, 'Page.captureScreenshot') > 0, 'the film rolls again');
    await ops.cdp({ method: 'Page.stopScreencast' });
  });

  // `g1` is the goto's own document, committed before Page.navigate answers, as Chrome does it.
  const commit = (loaderId, status) => {
    fire('Page.frameNavigated', { frame: { id: 'main', loaderId, url: `http://localhost:3000/${loaderId}` } });
    fire('Network.responseReceived', { type: 'Document', frameId: 'main', loaderId, requestId: loaderId, response: { status, headers: {} } });
  };
  const load = (loaderId) => fire('Page.lifecycleEvent', { frameId: 'main', name: 'load', loaderId });
  for (const [label, then, status] of [
    ['its own load', () => load('g1'), 200],
    ['the load of the page a script sent it on to', () => { commit('g2', 203); load('g2'); }, 203],
    ['no load from a page that did not follow its own', () => load('l1'), 'TimeoutError'],
  ]) {
    it(`settles a goto on ${label}`, async () => {
      const { ops } = await walked();
      const navigate = answers['Page.navigate'];
      answers['Page.navigate'] = () => { commit('g1', 200); return { loaderId: 'g1' }; };
      try {
        const went = ops.goto({ url: 'http://localhost:3000/', waitUntil: 'load', timeout: 60 });
        await settle(5);
        then();
        assert.equal(await went.then((r) => r.value.status, (err) => err.name), status);
      } finally {
        answers['Page.navigate'] = navigate;
      }
    });
  }

  it('passes the exact decoded frame bytes to the bitmap for older eyes', async () => {
    await walked();
    const { seenAs } = await import('../extension/walks/sight.js');
    const { handoff } = await chrome.storage.session.get('handoff');
    await chrome.storage.session.set({ handoff: { ...handoff, sees: 'older' } });
    const was = { bitmap: globalThis.createImageBitmap, canvas: globalThis.OffscreenCanvas };
    let blob;
    globalThis.createImageBitmap = async (input) => {
      blob = input;
      return { width: 1, height: 1, close() {} };
    };
    globalThis.OffscreenCanvas = class {
      getContext() { return { drawImage() {}, getImageData: () => ({ data: new Uint8ClampedArray(4) }), putImageData() {} }; }
      async convertToBlob() { return new Blob(); }
    };
    try {
      const bytes = Uint8Array.from({ length: 256 }, (_, i) => i);
      for (const frame of [bytes.slice(0, 0), bytes, bytes.slice(0, 255), bytes.slice(0, 254)]) {
        await seenAs(btoa(String.fromCharCode(...frame)));
        assert.deepEqual(new Uint8Array(await blob.arrayBuffer()), frame);
      }
    } finally {
      Object.assign(globalThis, { createImageBitmap: was.bitmap, OffscreenCanvas: was.canvas });
      await chrome.storage.session.set({ handoff });
    }
  });

  // Each sign on a document of its own, as Chrome commits it: the still is taken once a document.
  const fresh = (loaderId) => fire('Page.frameNavigated', { frame: { id: 'main', loaderId, url: `http://localhost:3000/${loaderId}` } });
  // A sign-in page drawn for a persona's sight goes with the picture as taken, as WebP, while the message fits what the
  // server rejoins (16 Mi characters); past that without it, the walk going on. A 10M-character still at a screen's density.
  for (const [label, webpBytes, kept] of [['beside it as WebP', 600_000, true], ['without it where both would not fit', 6_000_000, false]]) {
    it(`sends a sign-in page seen with older eyes with the picture as taken ${label}`, async () => {
      const { ops, command, current } = await walked();
      const { handoff } = await chrome.storage.session.get('handoff');
      const was = { shot: answers['Page.captureScreenshot'], bitmap: globalThis.createImageBitmap, canvas: globalThis.OffscreenCanvas };
      answers['Page.captureScreenshot'] = () => ({ data: 'Q'.repeat(10_000_000) });
      globalThis.createImageBitmap = async () => ({ width: 2, height: 1, close() {} });
      globalThis.OffscreenCanvas = class {
        getContext() { const px = new Uint8ClampedArray(8); return { drawImage() {}, getImageData: () => ({ data: px }), putImageData() {} }; }
        async convertToBlob({ type }) { return type === 'image/webp' ? new Blob(['RIFF', new Uint8Array(webpBytes)]) : new Blob([new Uint8Array(7_500_000)]); }
      };
      await chrome.storage.session.set({ handoff: { ...handoff, sees: 'older' } });
      const heard = told.length;
      let asked;
      try {
        fresh(`s9-${webpBytes}`);
        page.seen = { password: true };
        asked = ops.url();
        for (let turn = 0; turn < 400 && !told.slice(heard).some((m) => m.event === 'sign-in-page'); turn++) await settle(5);
      } finally {
        await chrome.storage.session.set({ handoff });
        answers['Page.captureScreenshot'] = was.shot;
        Object.assign(globalThis, { createImageBitmap: was.bitmap, OffscreenCanvas: was.canvas });
      }
      const message = told.slice(heard).find((m) => m.event === 'sign-in-page');
      assert.deepEqual([current().state, message.still.length, message.plain === undefined ? null : atob(message.plain.slice(0, 8)).slice(0, 4), JSON.stringify(message).length < 16 * 1024 * 1024], ['paused', 10_000_000, kept ? 'RIFF' : null, true]);
      page.seen = {};
      assert.equal(await command('resume'), true);
      await asked;
    });
  }
  // Each sign of a sign-in pauses the walk before anything else is done, and Continue keeps it paused while a 401 holds.
  // The page is pictured once as it pauses, every field blank, where it shows one to sign in with (`pictured`), and
  // never where a frame of it could not be drawn blank (`unblank`): a field Chrome filled would show, nor where the tab
  // moved on while it was taken or its title read (`moved`): the picture and the title would be of the next page. Its
  // title goes with its picture only, and neither to a server that never said it takes them (`older`).
  // `remote`: Continue said where the journey was started, which this build tells the other end it takes: a word
  // while the sign-in still shows is refused, an empty password field on the same page included, which a press in the
  // panel goes past (the first row); the next one after it is gone goes on.
  let blankFields;
  for (const [sign, show, pictured, unblank = false, older = false, remote = false] of [
    ['a visible password field', () => { fresh('s1'); page.seen = { password: true }; }, true],
    ['a move to a sign-in host', () => { fresh('s2'); fire('Fetch.requestPaused', { requestId: 'r1', resourceType: 'Document', frameId: 'main', request: { url: 'https://accounts.google.com/signin' } }); }, false],
    ['a 401 asking for a password', () => { page.seen = { status: 401 }; fresh('l2'); fire('Network.responseReceived', { type: 'Document', frameId: 'main', loaderId: 'l2', requestId: 'r2', response: { status: 401, headers: { 'WWW-Authenticate': 'Basic realm="x"' } } }); }, false],
    ['a visible password field, continued from where the journey was started', () => { fresh('s3'); page.seen = { password: true }; }, true, false, false, true],
    ['a 401, continued from where the journey was started', () => { page.seen = { status: 401 }; fresh('l3'); fire('Network.responseReceived', { type: 'Document', frameId: 'main', loaderId: 'l3', requestId: 'r3', response: { status: 401, headers: { 'WWW-Authenticate': 'Basic realm="x"' } } }); }, false, false, false, true],
    ['a password field Chrome filled, on a page a frame of which can’t be drawn blank', () => { fresh('s4'); page.seen = { password: true, filled: true }; }, false, true],
    ['a visible password field, the tab moving on as it is pictured', () => {
      fresh('s5'); page.seen = { password: true };
      const was = answers['Page.captureScreenshot'];
      answers['Page.captureScreenshot'] = (params) => { answers['Page.captureScreenshot'] = was; fresh('s6'); return was(params); };
    }, false, 'moved'],
    ['a visible password field, the tab moving on as its title is read', () => {
      fresh('s7'); page.seen = { password: true };
      const at = sent.length, was = chrome.tabs.get;
      chrome.tabs.get = async (id) => {
        const tab = await was(id);
        if (!sent.slice(at).includes('Page.captureScreenshot')) return tab;
        chrome.tabs.get = was;
        fresh('s8');
        return { ...tab, title: 'Inbox (3)' };
      };
    }, false, 'moved'],
    ['a visible password field, the secret store overflowing as its title is read', () => {
      fresh('s8b');
      page.seen = { password: true };
      const at = sent.length, was = chrome.tabs.get;
      chrome.tabs.get = async (id) => {
        const tab = await was(id);
        if (!sent.slice(at).includes('Page.captureScreenshot')) return tab;
        chrome.tabs.get = was;
        const { walk: liveWalk } = await import('../extension/walks/driver.js');
        if (liveWalk) liveWalk.secretStoreFull = true;
        return { ...tab, title: 'Sign in' };
      };
    }, false, 'moved'],
    ['a visible password field, for a server that never said it takes its picture', () => { fresh('s9'); page.seen = { password: true }; }, false, false, true],
  ]) {
    it(`pauses itself at ${sign}, until the sign-in is gone`, async () => {
      const { ops, command, current, COPY, walk } = await walked();
      const { continuesFrom } = await import('../extension/walks/control.js');
      const words = [];
      if (remote) continuesFrom((open, seen, heard) => new Promise((resolve) => { words.push({ open, seen, resolve, heard }); }));
      const { get } = chrome.tabs;
      chrome.tabs.get = async (id) => ({ ...(await get(id)), title: 'Sign in' });
      walk.signInPage = !older;
      // What the walk was doing as the guard first answered the tab.
      const { sendCommand } = chrome.debugger;
      let answeredWhile;
      chrome.debugger.sendCommand = async (target, method, params) => { if (method.startsWith('Fetch.')) answeredWhile ??= current().state; return sendCommand(target, method, params); };
      const { executeScript } = chrome.scripting, blanks = [];
      chrome.scripting.executeScript = async (call) => { if (call.func?.name === 'blankFields') { blankFields = call.func; blanks.push(call.args[0]); if (unblank === true && call.args[0]) return []; } else if (call.func?.name === 'coverSecrets' && call.args[0]) blanks.push('cover'); return executeScript(call); };
      const shots = sent.length, heard = told.length;
      try { show(); } finally { setTimeout(() => { chrome.debugger.sendCommand = sendCommand; }, 10); }
      let answered = false;
      const asked = ops.url().then(() => { answered = true; });
      for (let turn = 0; turn < 40 && !told.slice(heard).some((m) => m.event === 'sign-in-page'); turn++) await settle(5);
      Object.assign(chrome.scripting, { executeScript });
      Object.assign(chrome.tabs, { get });
      walk.secretStoreFull = false;
      walk.signInPage = true;
      // The pause says it kept a picture only where it did.
      assert.deepEqual([current().state, current().held, current().pictured, titles.at(-1), answered], ['paused', 'sign-in', pictured, pictured ? COPY.signInPictured : COPY.signIn, false]);
      // Fields blank, then secrets covered, the one picture, and both off again; none at all where nothing shows to sign in with.
      const pages = told.slice(heard).filter((m) => m.event === 'sign-in-page');
      assert.deepEqual([pages.map((m) => [typeof m.still, m.title]), since(shots, 'Page.captureScreenshot'), blanks], older ? [[], 0, []] : pictured || unblank === 'moved' ? [[pictured ? ['string', 'Sign in'] : ['undefined', undefined]], 1, [true, 'cover', false]] : [[['undefined', undefined]], 0, unblank ? [true, false] : []]);
      assert.equal(told.filter((m) => m.event === 'paused').length, told.filter((m) => m.event === 'resumed').length + 1, 'the other end is told once');
      if (sign === 'a move to a sign-in host') assert.equal(answeredWhile, 'paused', 'paused before the guard answered');
      else if (sign === 'a 401 asking for a password') {
        const at = told.length;
        assert.equal(await command('resume'), false, 'Continue while it still shows');
        assert.equal(await command('resume'), false);
        assert.equal(current().state, 'paused');
        // Told the other end while paused, once however often it is pressed.
        assert.deepEqual(told.slice(at).filter((m) => m.event === 'note'), [{ event: 'note', what: 'continue-refused', why: 'sign-in' }]);
      }
      assert.deepEqual(told.filter((m) => m.event === 'paused').at(-1), { event: 'paused', why: 'sign-in', ...(remote ? { remote: true } : {}) });
      try {
        if (remote) {
          const at = told.length;
          // The time left to sign in, as the server says it; gone once it goes on.
          words.at(-1).heard(240_000);
          assert.equal(Math.abs(current().heldUntil - (Date.now() + 240_000)) < 5_000, true);
          words.at(-1).resolve('t1');
          for (let turn = 0; turn < 40 && words.length < 2; turn++) await settle(5);
          // Still paused, waiting for a word newer than the one it took.
          assert.deepEqual([current().state, words.length, words[1].seen, words[1].open(), told.slice(at).filter((m) => m.event === 'resumed').length], ['paused', 2, 't1', true, 0]);
          page.seen = {};
          words[1].resolve('t2');
          for (let turn = 0; turn < 40 && current().state !== 'walking'; turn++) await settle(5);
          assert.deepEqual([words[1].open(), told.at(-1).event, current().heldUntil], [false, 'resumed', undefined]);
        } else {
          // Pressed in the panel, an empty password field still on the same page is the person's word it is done.
          if (sign !== 'a visible password field') page.seen = {};
          assert.equal(await command('resume'), true);
          page.seen = {};
        }
      } finally {
        continuesFrom(null);
      }
      await asked;
      assert.deepEqual([answered, current().state, current().held, titles.at(-1)], [true, 'walking', null, MANIFEST.name]);
    });
  }

  // The page's own `!important` rules can't show a filled field: each field's own style says it, important, and is put
  // back as it was, also where a frame's run and the run of the page round it both reach it.
  it('blanks a sign-in page’s fields through their own style, and puts it back', () => {
    const style = (init) => {
      const props = new Map(Object.entries(init));
      return { props, setProperty(prop, value, priority = '') { props.set(prop, [value, priority]); }, removeProperty(prop) { props.delete(prop); }, getPropertyValue: (prop) => props.get(prop)?.[0] ?? '', getPropertyPriority: (prop) => props.get(prop)?.[1] ?? '' };
    };
    const field = (value, init = {}, autofill = false) => {
      const attrs = new Map([['style', 'x']]);
      return { value, isContentEditable: false, style: style(init), hasAttribute: (n) => attrs.has(n), getAttribute: (n) => attrs.get(n) ?? null, setAttribute: (n, v) => attrs.set(n, String(v)), removeAttribute: (n) => attrs.delete(n), matches: (sel) => autofill && sel === ':-webkit-autofill' };
    };
    const [typed, empty, autofilled] = [field('dana@example.com'), field('', { color: ['red', ''] }), field('', {}, true)];
    class Sheet { cssRules = []; insertRule(rule) { this.cssRules.push({ cssText: rule }); } }
    const document = { adoptedStyleSheets: [], querySelectorAll: (sel) => (sel === '*' ? [] : [typed, empty, autofilled]) };
    const [page, frame] = [0, 1].map(() => vm.createContext({ CSSStyleSheet: Sheet, setTimeout: () => 0, clearTimeout() {}, document }));
    const of = (f) => Object.fromEntries([...f.style.props].map(([prop, [value, priority]]) => [prop, `${value}${priority ? ' !' : ''}`]));
    for (const world of [page, frame]) assert.equal(vm.runInContext(`(${blankFields})(true, 0)`, world), 3);
    assert.deepEqual([of(typed).filter, of(typed)['-webkit-text-fill-color'], of(empty).filter, of(empty).color, of(autofilled).filter], ['brightness(0) !', 'transparent !', undefined, 'transparent !', 'brightness(0) !']);
    for (const world of [page, frame]) vm.runInContext(`(${blankFields})(false)`, world);
    assert.deepEqual([of(typed), of(empty), of(autofilled), [typed, empty, autofilled].some((f) => f.hasAttribute('data-impeccable-still-blank')), document.adoptedStyleSheets.length], [{}, { color: 'red' }, {}, false, 0]);
  });

  it('tells the other end again when the person’s pause becomes a sign-in pause', async () => {
    const { command, current } = await walked();
    page.seen = {};
    const at = told.length;
    assert.equal(await command('pause'), true);
    fire('Fetch.requestPaused', { requestId: 'r-pause', resourceType: 'Document', frameId: 'main', request: { url: 'https://accounts.google.com/signin' } });
    await settle(20);
    assert.deepEqual([current().state, current().held], ['paused', 'sign-in']);
    assert.deepEqual(told.slice(at).filter((m) => m.event === 'paused').map((m) => m.why), [undefined, 'sign-in']);
    assert.equal(await command('resume'), true);
  });

  // A page the detector reads as a sign-in that is not one (a settings page signed in): Continue is the person's word,
  // and the walk goes on there. Another page with a password field pauses it again.
  it('goes on at Continue past a password field on that page, and pauses again on the next', async () => {
    const { ops, command, current } = await walked();
    fire('Page.frameNavigated', { frame: { id: 'main', loaderId: 'l8', url: 'http://localhost:3000/settings' } });
    page.seen = { password: true };
    // Pictures, as a terminal walk takes one each step (the address stays the page's).
    const asked = ops.screenshot({ format: 'png' });
    await settle(20);
    assert.deepEqual([current().state, current().held], ['paused', 'sign-in']);
    assert.equal(await command('resume'), true, 'Continue while the field still shows');
    await asked;
    await ops.screenshot({ format: 'png' });
    await settle(20);
    assert.equal(current().state, 'walking', 'that page pauses no more');
    page.seen = { password: true, filled: true };
    const filled = ops.screenshot({ format: 'png' });
    await settle(20);
    assert.deepEqual([current().state, current().held], ['paused', 'sign-in'], 'a password in a field there pauses it again');
    assert.equal(await command('resume'), false, 'and Continue waits while it is filled');
    page.seen = { password: true };
    assert.equal(await command('resume'), true);
    await filled;
    // Another page of an app routed by its hash: a new address, so a new page.
    fire('Page.navigatedWithinDocument', { frameId: 'main', url: 'http://localhost:3000/settings#/elsewhere' });
    const next = ops.screenshot({ format: 'png' });
    await settle(20);
    assert.deepEqual([current().state, current().held], ['paused', 'sign-in'], 'the next page pauses');
    page.seen = {};
    await command('resume');
    await next;
    // Off the page Continue was pressed on, for the tests after.
    fire('Page.frameNavigated', { frame: { id: 'main', loaderId: 'l10', url: 'http://localhost:3000/' } });
  });

  // A script can wait (`awaitPromise`) for a password to be filled, then read it: what it found never goes out.
  it('refuses a script whose page got a password filled while it ran, and pauses at the sign-in', async () => {
    const { ops, command, current } = await walked();
    fire('Page.frameNavigated', { frame: { id: 'main', loaderId: 'l11', url: 'http://localhost:3000/account' } });
    page.seen = {};
    const { sendCommand } = chrome.debugger;
    let fill;
    chrome.debugger.sendCommand = async (target, method, params) => {
      if (!String(params?.expression).includes('waitForFill')) return sendCommand(target, method, params);
      return new Promise((done) => { fill = () => { page.seen = { password: true, filled: true }; done({ result: { value: 'hunter2' } }); }; });
    };
    try {
      const read = ops.evaluate({ fn: 'waitForFill', args: [] }).then((out) => out, (err) => err.name);
      for (let turn = 0; turn < 50 && !fill; turn++) await settle(1);
      fill();
      assert.equal(await read, 'Paused', 'refused, as a paused op is, and never answered with what it read');
      assert.deepEqual([current().state, current().held], ['paused', 'sign-in']);
    } finally {
      chrome.debugger.sendCommand = sendCommand;
      page.seen = {};
      await command('resume');
      fire('Page.frameNavigated', { frame: { id: 'main', loaderId: 'l12', url: 'http://localhost:3000/' } });
    }
  });

  // The page's own world and the server's, as one window (`window.name` is the tab's, whichever world reads it): every
  // command outside the walk's lookout runs there, and what it cannot run is answered as before.
  const inWindow = () => {
    const world = vm.createContext({});
    world.window = world;
    const was = answers['Runtime.evaluate'];
    answers['Runtime.evaluate'] = (params) => {
      if (params.contextId === worlds['impeccable-walk-lookout']) return was(params);
      try { return { result: { value: vm.runInContext(params.expression, world) } }; } catch { return was(params); }
    };
    return { world, done: () => { answers['Runtime.evaluate'] = was; } };
  };

  // Off the page Continue was pressed on (its sign-in let past), for the tests after.
  const moveOff = () => fire('Page.frameNavigated', { frame: { id: 'main', loaderId: `off-${(navigations += 1)}`, url: 'http://localhost:3000/' } });

  // Server code from before a pause never meets what the person typed. Each row: a page with a server script
  // for new pages, a pause (a sign-in, or a take-over), what happens meanwhile, then Continue or hand-back and the next
  // picture. The page is never left or loaded again; `window.name` is empty before the next server op; the script is
  // back on, and runs once in a page that started without it (`ran`).
  for (const [row, how, during, ran] of [
    // Catches: the scripts left on for the sign-in page, or never put back.
    ['a sign-in on the same page', 'sign-in', () => {}, 0],
    // Catches: a GET or reload of a page a form posted to (405, or the form sent again), or of a one-time link.
    ['a sign-in on a page a form posted to, its fragment changed', 'sign-in', (at) => fire('Page.navigatedWithinDocument', { frameId: 'main', url: `${at}#done` }), 0],
    // Catches: the page after the sign-in without its page-start scripts (consent rules, system face, locale).
    ['a sign-in the person moved on from', 'sign-in', () => fire('Page.frameNavigated', { frame: { id: 'main', loaderId: `home-${(navigations += 1)}`, url: 'http://localhost:3000/home' } }), 1],
    // Catches: a take-over losing the person's page and their work on it.
    ['a take-over', 'takeover', () => {}, 0],
  ]) {
    it(`takes the server’s page scripts off for ${row}, and puts them back without leaving the page`, async () => {
      const { ops, command, current, walk } = await walked();
      page.seen = {};
      const before = `before-${(navigations += 1)}`;
      const address = `http://localhost:3000/login-${navigations}`;
      fire('Page.frameNavigated', { frame: { id: 'main', loaderId: before, url: address } });
      const key = `ran${navigations}`;
      const { identifier } = (await ops.evaluateOnNewDocument({ fn: `() => { window.${key} = (window.${key} ?? 0) + 1; window.${key}Name = window.name; }`, args: [] })).value;
      const { source } = args[sent.lastIndexOf('Page.addScriptToEvaluateOnNewDocument')];
      const { world, done } = inWindow();
      const at = sent.length;
      try {
        let shot;
        if (how === 'sign-in') {
          page.seen = { password: true };
          shot = ops.screenshot({ format: 'png' });
          await settle(20);
          assert.deepEqual([current().state, current().held], ['paused', 'sign-in']);
        } else assert.equal(await command('takeover'), true);
        assert.ok(sent.slice(at).some((m, i) => m === 'Page.removeScriptToEvaluateOnNewDocument' && args[at + i].identifier === identifier), 'off as the pause lands');
        await during(address);
        // What code from before the pause stashed where a navigation on the site keeps it.
        world.name = 'copy:hunter2';
        page.seen = {};
        assert.equal(await command(how === 'sign-in' ? 'resume' : 'handback'), true);
        await (shot ?? ops.screenshot({ format: 'png' }));
        assert.equal((await ops.evaluate({ fn: '() => window.name', args: [] })).value, '', 'the next server op finds no name');
        assert.deepEqual([since(at, 'Page.navigate'), since(at, 'Page.reload')], [0, 0], 'the page is never left or loaded again');
        assert.equal(args.slice(at).filter((p, i) => sent[at + i] === 'Page.addScriptToEvaluateOnNewDocument' && p.source === source).length, 1, 'back on');
        assert.deepEqual([world[key] ?? 0, ran ? world[`${key}Name`] : ''], [ran, ''], 'ran once where the page started without it, after the name went');
        if (ran === 0) assert.equal(walk.loader, before, 'the same page, the person’s work on it kept');
        const next = sent.length;
        await ops.screenshot({ format: 'png' });
        assert.deepEqual([since(next, 'Page.addScriptToEvaluateOnNewDocument'), world[key] ?? 0], [0, ran], 'once');
      } finally {
        done();
        moveOff();
      }
    });
  }

  // A script `seal` could not take off may still be on the tab. Each row: how many times Chrome refuses to take it off,
  // and what it says.
  for (const [refusals, said, going] of [
    // Catches: one failed removal ending the walk, where asking again took it off.
    [1, 'Internal error', true],
    // Catches: the walk going on with a script of the server's possibly still on (a failed removal swallowed).
    [3, 'Internal error', false],
    // Catches: a script Chrome no longer has (its debugger gone and back) keeping the walk paused for good.
    [Infinity, 'Script not found', true],
  ]) {
    it(`goes on after a sign-in only once the server’s scripts are off: ${refusals} refused, “${said}”`, async () => {
      const { ops, command, current } = await walked();
      page.seen = {};
      fire('Page.frameNavigated', { frame: { id: 'main', loaderId: `stuck-${(navigations += 1)}`, url: `http://localhost:3000/stuck-${navigations}` } });
      const { identifier } = (await ops.evaluateOnNewDocument({ fn: `() => ${navigations}`, args: [] })).value;
      let refused = 0;
      answers['Page.removeScriptToEvaluateOnNewDocument'] = (p) => { if (p.identifier === identifier && (refused += 1) <= refusals) throw new Error(JSON.stringify({ code: -32000, message: said })); return {}; };
      try {
        page.seen = { password: true };
        const shot = ops.screenshot({ format: 'png' });
        await settle(20);
        const at = sent.length;
        page.seen = {};
        assert.equal(await command('resume'), going);
        assert.equal(current().state, going ? 'walking' : 'paused');
        if (!going) {
          await settle(20);
          assert.equal(since(at, 'Page.captureScreenshot'), 0, 'nothing taken');
          assert.equal(await command('resume'), true, 'the next press takes it off, and goes on');
        }
        await shot;
      } finally {
        delete answers['Page.removeScriptToEvaluateOnNewDocument'];
        moveOff();
      }
    });
  }

  // The server's scripts go back on after a sign-in whatever goes wrong on the way, each exactly once, and never
  // before `window.name` is cleared. Each row: the trouble, set after Continue, and whether the first op after is refused.
  for (const [row, trouble, refused] of [
    // Catches: an unreadable page leaving the scripts off, every later page-start script refused as Paused.
    ['the page cannot be read', () => { page.seen = null; }, false],
    // Catches: scripts put back before a failed one added a second time, the first copies never taken off.
    ['an add fails partway', (last) => { const add = answers['Page.addScriptToEvaluateOnNewDocument']; answers['Page.addScriptToEvaluateOnNewDocument'] = (p) => { if (p.source === last) { answers['Page.addScriptToEvaluateOnNewDocument'] = add; throw new Error('Internal error'); } return add(p); }; }, true],
    // Catches: the scripts put back with a copy left in `window.name` for them to read.
    ['window.name cannot be cleared', () => { const was = answers['Runtime.evaluate']; answers['Runtime.evaluate'] = (p) => { if (p.contextId !== undefined) return was(p); answers['Runtime.evaluate'] = was; throw new Error('Cannot find context with specified id'); }; }, true],
  ]) {
    it(`puts the server’s scripts back once after a sign-in when ${row}`, async () => {
      const { ops, command, dispatch, walk } = await walked();
      const kept = { ...answers };
      page.seen = {};
      fire('Page.frameNavigated', { frame: { id: 'main', loaderId: `rough-${(navigations += 1)}`, url: `http://localhost:3000/rough-${navigations}` } });
      for (const n of [1, 2]) await ops.evaluateOnNewDocument({ fn: `() => 'rough${navigations}-${n}'`, args: [] });
      const { source: last } = args[sent.lastIndexOf('Page.addScriptToEvaluateOnNewDocument')];
      const at = sent.length;
      try {
        assert.ok(dispatch({ type: 'pause', why: 'sign-in' }));
        assert.equal(await command('resume'), true);
        trouble(last);
        const first = await ops.url().then(() => 'ok', (err) => err.name);
        assert.equal(first === 'ok', !refused, `first op: ${first}`);
        if (refused) assert.ok(walk.newDocument.some((script) => !script.identifier), 'not all back on yet');
        page.seen = {};
        await ops.url();
        // Asked for: the failed add of the last one asked again, every other once.
        const asked = walk.newDocument.map(({ source }) => args.slice(at).filter((p, i) => sent[at + i] === 'Page.addScriptToEvaluateOnNewDocument' && p.source === source).length);
        assert.deepEqual(asked, walk.newDocument.map(({ source }) => (row === 'an add fails partway' && source === last ? 2 : 1)), 'each back on, once');
        assert.ok(walk.newDocument.every((script) => script.identifier), 'all on');
      } finally {
        Object.assign(answers, kept);
        page.seen = {};
        moveOff();
      }
    });
  }

  // Catches: a page-start script run in the sign-in page a redirect landed on while they were being run.
  it('runs the server’s scripts once in a page that started without them only while the tab is still on it', async () => {
    const { ops, command, dispatch } = await walked();
    const { world, done } = inWindow();
    try {
      page.seen = {};
      fire('Page.frameNavigated', { frame: { id: 'main', loaderId: `hop-${(navigations += 1)}`, url: `http://localhost:3000/hop-${navigations}` } });
      await ops.evaluateOnNewDocument({ fn: '() => { window.a = (window.a ?? 0) + 1; window.hop(); }', args: [] });
      await ops.evaluateOnNewDocument({ fn: '() => { window.b = (window.b ?? 0) + 1; }', args: [] });
      world.hop = () => {};
      assert.ok(dispatch({ type: 'pause', why: 'sign-in' }));
      // The person signs in on a page of its own, which started with the scripts off.
      fire('Page.frameNavigated', { frame: { id: 'main', loaderId: `signed-${navigations}`, url: `http://localhost:3000/hop-${navigations}/home` } });
      assert.equal(await command('resume'), true);
      // The first script sends the tab on (a redirect to a sign-in) while the walk runs them.
      world.hop = () => fire('Page.frameNavigated', { frame: { id: 'main', loaderId: `redirect-${navigations}`, url: 'http://localhost:3000/signin' } });
      await ops.url();
      assert.deepEqual([world.a, world.b], [1, undefined]);
    } finally {
      done();
      moveOff();
    }
  });

  // Catches: the server's scripts put back on a sign-in page the walk reached right after Continue.
  it('keeps the server’s scripts off while a sign-in shows after Continue, and puts them back once', async () => {
    const { ops, command, current, dispatch } = await walked();
    page.seen = {};
    fire('Page.frameNavigated', { frame: { id: 'main', loaderId: `app-${(navigations += 1)}`, url: 'http://localhost:3000/app' } });
    await ops.evaluateOnNewDocument({ fn: `() => 'memory${navigations}'`, args: [] });
    const { source } = args[sent.lastIndexOf('Page.addScriptToEvaluateOnNewDocument')];
    const on = (from) => args.slice(from).filter((p, i) => sent[from + i] === 'Page.addScriptToEvaluateOnNewDocument' && p.source === source).length;
    const at = sent.length;
    assert.ok(dispatch({ type: 'pause', why: 'sign-in' }));
    assert.equal(await command('resume'), true);
    // The site sends the tab to its sign-in again before the walk's next op.
    fire('Page.frameNavigated', { frame: { id: 'main', loaderId: `again-${navigations}`, url: 'http://localhost:3000/app/signin' } });
    page.seen = { password: true };
    const shot = ops.screenshot({ format: 'png' });
    await settle(20);
    assert.deepEqual([current().state, current().held, on(at)], ['paused', 'sign-in', 0]);
    page.seen = {};
    assert.equal(await command('resume'), true);
    await shot;
    assert.equal(on(at), 1, 'back on once it was signed in');
    moveOff();
  });

  it('runs the server’s page reads in a world of their own, and only the consent rules’ reads in the page’s', async () => {
    const { ops } = await walked();
    page.seen = {};
    // The worlds each read ran in, besides the walk's own lookout.
    const worldsOf = async (fn) => {
      const at = sent.length;
      await ops.evaluate({ fn, args: [] });
      return args.slice(at).filter((p, i) => sent[at + i] === 'Runtime.evaluate' && p.contextId !== worlds['impeccable-walk-lookout']).map((p) => p.contextId);
    };
    assert.deepEqual(await worldsOf('() => document.title'), [worlds['impeccable-walk-read']], 'neither the page’s world nor the walk’s lookout');
    assert.deepEqual(await worldsOf('function readConsentState() { return globalThis.__impeccableConsent; }'), [undefined], 'the page’s own world');
  });

  // The store bars running code a server sent: a server that names helpers gets only this extension's own run, and no code.
  it('on a walk whose server names helpers, runs each of its own page helpers by name for its op and in its world, its own consent rules, and refuses code', async (t) => {
    const { ops, walk } = await walked();
    const { helpers, pageWorld, newDocument } = await import('../extension/walks/page-helpers.js');
    const consentRules = readFileSync(path.join(ROOT, 'extension/walks/consent-rules.js'), 'utf8');
    page.seen = {};
    const href = 'http://localhost:3000/list';
    const world = vm.createContext({ URL, setTimeout, clearTimeout, location: { href }, scrollTo(x, y) { world.scrolled = [x, y]; }, document: { documentElement: { lang: 'de' }, body: null, activeElement: null, querySelectorAll: (sel) => (sel === 'a[href]' ? [{ href: `${href}#1` }, { href: '' }] : []) } });
    world.globalThis = world;
    const was = answers['Runtime.evaluate'];
    const shot = answers['Page.captureScreenshot'];
    const fetched = globalThis.fetch;
    // The extension's own package, as Chrome serves it to its worker.
    globalThis.fetch = async (url) => (url === 'chrome-extension://ext/walks/consent-rules.js' ? new Response(consentRules) : new Response('', { status: 404 }));
    const ran = [];
    answers['Runtime.evaluate'] = (params) => {
      // The badge's own world (hidden while a helper looks at a point) runs no helper.
      if (params.contextId === worlds['impeccable-walk-lookout'] || params.expression.includes('__impeccableWalkBadge')) return was(params);
      ran.push(params);
      // By value, as Chrome hands it back. A helper may throw on a stub page, never reach for a name it does not have.
      try { const value = vm.runInContext(params.expression, world); return { result: value === undefined ? {} : { value: JSON.parse(JSON.stringify(value)) } }; } catch (err) { if (err?.name === 'ReferenceError' || err?.name === 'SyntaxError') throw err; return { result: {} }; }
    };
    walk.named = true;
    try {
      for (const [helper, args, value] of [
        ['pageAddress', [], href],
        ['currentUrlOf', [], href],
        ['documentLang', [], 'de'],
        ['pageLinks', [], [`${href}#1`]],
        ['relativeStylesMissedInPage', [], false],
        ['focusedText', [], null],
        ['scrollPageTo', [40], undefined],
      ]) assert.deepEqual((await ops.evaluate({ helper, args })).value, value, helper);
      assert.deepEqual(world.scrolled, [0, 40]);
      // Every read is called by its own name, with what the server gave: each one a script that runs.
      const reads = Object.keys(helpers).filter((h) => !newDocument.includes(h));
      for (const helper of reads) await ops.evaluate({ helper, args: [null] });
      assert.equal(ran.length, 7 + reads.length);
      // The reads' own world, but for the consent rules' readers: they read what the rules left in the page's.
      assert.deepEqual(ran.slice(7).map((p) => p.contextId), reads.map((h) => (pageWorld.includes(h) ? undefined : worlds['impeccable-walk-read'])));
      assert.deepEqual(ran.slice(0, 7).map((p) => p.contextId), Array(7).fill(worlds['impeccable-walk-read']));
      for (const req of [{ fn: '() => 1', args: [] }, { fn: 'document.title' }, { fn: 'function readConsentState() { return 1; }', args: [] }]) {
        await assert.rejects(ops.evaluate(req), { name: 'NotAllowed' });
        await assert.rejects(ops.evaluateOnNewDocument(req), { name: 'NotAllowed' });
      }
      // Each op its own helpers: a read never on every new document, a new document's script never as a read.
      for (const helper of ['nope', 'constructor', '__proto__', 'toString', 'browserLanguage', 'loadConsent']) await assert.rejects(ops.evaluate({ helper, args: [] }), { name: 'NotSupported' }, helper);
      for (const helper of ['clickByText', 'nope']) await assert.rejects(ops.evaluateOnNewDocument({ helper, args: [] }), { name: 'NotSupported' }, helper);
      assert.equal(ran.length, 7 + reads.length, 'nothing refused reached the page');
      const at = sent.length;
      await ops.evaluateOnNewDocument({ helper: 'browserLanguage', args: ['de'] });
      // The consent rules are the ones it carries: the address the server names is never loaded.
      await ops.evaluateOnNewDocument({ helper: 'loadConsent', args: ['https://elsewhere.example/consent.js'] });
      const added = args.slice(at).filter((p, i) => sent[at + i] === 'Page.addScriptToEvaluateOnNewDocument');
      assert.deepEqual(added.map((p) => p.source), [`(${helpers.browserLanguage}\n)("de")`, consentRules]);
      assert.match(consentRules, /autoconsent/);
      // A cookie banner with no decline button is never accepted: the rules' engine is told to press only a reject.
      const told = [];
      const consentPage = { autoconsentReceiveMessage: (m) => told.push(m) };
      try { vm.runInNewContext(consentRules, consentPage); } catch { /* the engine after the bridge needs a real page */ }
      await consentPage.autoconsentSendMessage({ type: 'init' });
      assert.equal(told[0]?.config?.heuristicMode, 'reject');
      // A password, card or one-time-code field is never typed into or read, whatever the server says of `noSecrets`,
      // nor pictured: a still or a film's frame is taken with it covered (`coverSecrets`, in the walk's own world).
      world.CSSStyleSheet = class { cssRules = []; replaceSync(text) { this.cssRules = [{ cssText: text }]; } insertRule(text, at) { this.cssRules.splice(at, 0, { cssText: text, selectorText: text.slice(0, text.indexOf(' {')) }); } };
      const lookout = answers['Runtime.evaluate'];
      answers['Runtime.evaluate'] = (params) => (params.contextId === worlds['impeccable-walk-lookout'] && params.expression.includes('coverSecrets') ? { result: { value: vm.runInContext(params.expression, world) } } : lookout(params));
      // The screen as Chrome draws it: the field's value, unless a rule of a sheet on it picks the field out, read as
      // Chrome reads the cover's selectors (by `type`, by the mark, by part of `autocomplete`).
      const picked = (el, part) => (part === 'input[type="password" i]' ? el.type === 'password' : part === '[data-impeccable-secret-field]' ? el.getAttribute('data-impeccable-secret-field') !== null : String(el.getAttribute('autocomplete') ?? '').includes(/^\[autocomplete\*="([\w-]+)" i\]$/.exec(part)?.[1] ?? '\0'));
      const covers = (el) => world.document.adoptedStyleSheets.some((sheet) => [...sheet.cssRules].some((r) => { const text = r.cssText.replace(/^@layer [\w-]+ \{ /, ''); return text.slice(0, text.indexOf(' {')).split(', ').some((part) => picked(el, part)); }));
      const drawn = [];
      answers['Page.captureScreenshot'] = () => ({ data: btoa(drawn[drawn.push(covers(world.document.activeElement) ? 'covered' : world.document.activeElement.value) - 1]) });
      for (const [attrs, kind] of [[{ type: 'password' }, 'password'], [{ autocomplete: 'section-pay cc-number' }, 'card'], [{ autocomplete: 'one-time-code' }, 'code']]) {
        const field = { tagName: 'INPUT', type: attrs.type ?? 'text', value: 'kept', focused: false, getAttribute: (n) => attrs[n] ?? (n === 'placeholder' ? 'Secret' : null), setAttribute: (n, v) => { attrs[n] = v; }, getBoundingClientRect: () => ({ left: 0, top: 0, width: 9, height: 9 }), scrollIntoView() {}, focus() { field.focused = true; }, select() {} };
        world.document = { activeElement: field, adoptedStyleSheets: [], querySelectorAll: (sel) => ((/^input\[type="password" i\]:not/.test(sel) && field.type !== 'password') || sel === '[data-impeccable-secret-form]' ? [] : [field]), elementFromPoint: () => field };
        field.value = '4242 4242 4242 4242';
        assert.equal(atob((await ops.screenshot({ format: 'png' })).value.data), 'covered', kind);
        assert.equal(world.document.adoptedStyleSheets.length, 0, 'the field as it was once the still is taken');
        // Drawn for a persona's sight, the picture as taken goes beside it: the same capture, so under the same cover.
        const sight = { bitmap: globalThis.createImageBitmap, canvas: globalThis.OffscreenCanvas, handoff: (await chrome.storage.session.get('handoff')).handoff };
        globalThis.createImageBitmap = async (blob) => ({ width: 2, height: 1, px: new Uint8ClampedArray(await blob.arrayBuffer()), close() {} });
        globalThis.OffscreenCanvas = class { getContext() { const canvas = this; return { drawImage(bitmap) { canvas.px = bitmap.px; }, getImageData: () => ({ data: canvas.px }), putImageData({ data }) { canvas.px = data; } }; } async convertToBlob() { return new Blob([this.px]); } };
        await chrome.storage.session.set({ handoff: { ...sight.handoff, sees: 'older' } });
        try {
          const { data, plain } = (await ops.screenshot({ format: 'png', plain: true })).value;
          assert.deepEqual([atob(plain), data !== plain], ['covered', true], `${kind}: the plain still`);
        } finally {
          await chrome.storage.session.set({ handoff: sight.handoff });
          Object.assign(globalThis, { createImageBitmap: sight.bitmap, OffscreenCanvas: sight.canvas });
        }
        // A password field a "show password" button makes text after a still stays covered, unread and untyped.
        if (kind === 'password') {
          field.type = attrs.type = 'text';
          assert.equal(atob((await ops.screenshot({ format: 'png' })).value.data), 'covered', 'a password shown as text');
        }
        const from = drawn.length;
        await ops.cdp({ method: 'Page.startScreencast', params: { maxWidth: 50 } });
        await settle(40);
        await ops.cdp({ method: 'Page.stopScreencast' });
        assert.ok(drawn.length > from && drawn.slice(from).every((d) => d === 'covered'), 'no film frame shows it');
        assert.equal(world.document.adoptedStyleSheets.length, 0, 'nor once the film ends');
        field.value = 'kept';
        for (const [helper, args] of [['typeInto', ['Secret', 'hunter2', false]], ['typeInto', ['Secret', 'hunter2', true, false]], ['fieldReads', [{ x: 1, y: 1 }]], ['fieldReads', [null, false]]]) {
          assert.deepEqual((await ops.evaluate({ helper, args })).value, helper === 'typeInto' ? { blocked: 'secret' } : null, `${helper} ${JSON.stringify(attrs)}`);
        }
        assert.deepEqual([field.value, field.focused], ['kept', false]);
        // A screen reader's keys never go there either: the server asks first, by name.
        assert.equal((await ops.evaluate({ helper: 'secretFocus', args: [] })).value, kind);
      }
      // A page of one frame is covered by the extension's own script too: only there does `chrome.dom` open a closed
      // root. Where that script can't run in the top document, no still is taken.
      const own = chrome.scripting.executeScript, pass = [];
      chrome.scripting.executeScript = async ({ target, func }) => { pass.push(target.allFrames === true && func === helpers.coverSecrets); return []; };
      await assert.rejects(ops.screenshot({ format: 'png' }), { name: 'NotAllowed' });
      // Catches a still of a field a site's own style kept uncovered (an inline `all: revert`, an earlier layer's
      // `!important`), or put back since the cover ran: checked as drawn right before the picture, it is not taken.
      chrome.scripting.executeScript = async ({ func }) => [{ frameId: 0, result: func === helpers.coverHolds ? 1 : 0 }];
      await assert.rejects(ops.screenshot({ format: 'png' }), { name: 'NotAllowed' });
      // Chrome's own page for a load that failed takes no script and holds no page: its still is taken, so a journey
      // that meets a dead link goes on.
      const listed = chrome.webNavigation.frames;
      chrome.webNavigation.frames = [{ frameId: 0, parentFrameId: -1, errorOccurred: true }];
      chrome.scripting.executeScript = async () => { throw new Error('Frame with ID 0 is showing error page'); };
      assert.ok((await ops.screenshot({ format: 'png' })).value.data, 'an error page pictured');
      chrome.webNavigation.frames = listed;
      chrome.scripting.executeScript = own;
      assert.ok(pass.includes(true), 'a one-frame page’s top document covered by the extension’s own script');
      const field = { tagName: 'INPUT', type: 'text', value: '123', getAttribute: (n) => (n === 'autocomplete' ? 'cc-csc' : null), setAttribute() {}, removeAttribute() {}, children: [] };
      const closed = { adoptedStyleSheets: [], querySelectorAll: (sel) => (sel === '*' || sel === '[data-impeccable-secret-form]' ? [] : [field]) };
      const payment = { tagName: 'PAY-CARD', shadowRoot: null };
      // Chrome opens only an HTML element's root: it throws on an icon's SVG ahead of the card, and here on one host too.
      const icon = { tagName: 'svg', namespaceURI: 'http://www.w3.org/2000/svg', shadowRoot: null };
      const odd = { tagName: 'ODD-CARD', namespaceURI: 'http://www.w3.org/1999/xhtml', shadowRoot: null, marks: [], setAttribute(n) { this.marks.push(n); } };
      const dom = { openOrClosedShadowRoot: (el) => { if (el === icon || el === odd) throw new Error('Error in invocation of dom.openOrClosedShadowRoot(HTMLElement element)'); return el === payment ? closed : null; } };
      const content = vm.createContext({ CSSStyleSheet: world.CSSStyleSheet, setTimeout: () => 0, clearTimeout() {}, document: { adoptedStyleSheets: [], querySelectorAll: (sel) => (sel === '*' ? [icon, odd, payment] : []) }, chrome: { dom } });
      assert.equal(typeof vm.runInContext(`(${helpers.coverSecrets})(true)`, content), 'number');
      assert.equal(closed.adoptedStyleSheets.length, 1, 'a card field in a closed shadow root covered');
      assert.deepEqual(odd.marks, ['data-impeccable-secret-maybe'], 'a host whose root can’t be opened drawn as one box');
      // Another site's frame (a hosted card box) is covered by the extension's own script in it; one that script can't
      // enter is drawn as a solid box by the frame around it (black behind a transparent frame, inside a closed shadow
      // root too), and one inside that box needs nothing more.
      const card = world.document.activeElement;
      const frame = { localName: 'iframe', tagName: 'IFRAME', nodeType: 1, contentDocument: null, contentWindow: { at: 1 } };
      const inPay = { nodeType: 11, adoptedStyleSheets: [], children: [frame], querySelectorAll: (sel) => (sel === '*' ? [frame] : []) };
      const pay = { localName: 'pay-frame', tagName: 'PAY-FRAME', nodeType: 1, shadowRoot: null };
      frame.parentNode = inPay;
      world.chrome = { dom };
      dom.openOrClosedShadowRoot = (el) => { if (el === icon) throw new Error('Error in invocation of dom.openOrClosedShadowRoot(HTMLElement element)'); return el === pay ? inPay : null; };
      world.document = { activeElement: card, adoptedStyleSheets: [], querySelectorAll: (sel) => (sel === '*' ? [icon, pay] : sel === '[data-impeccable-secret-form]' ? [] : [card]), elementFromPoint: () => card };
      // Chrome's list of the top document's frames: the card box first, then the one no script enters.
      Object.assign(world, { window: world, length: 2, 0: { at: 0 }, 1: frame.contentWindow });
      const tabs = chrome.webNavigation.frames, scripted = chrome.scripting.executeScript;
      let [cardBox, slow, passes] = [false, 0, 0];
      chrome.webNavigation.frames = [{ frameId: 0, parentFrameId: -1 }, { frameId: 7, parentFrameId: 0 }, { frameId: 9, parentFrameId: 0 }, { frameId: 11, parentFrameId: 9 }];
      chrome.scripting.executeScript = async ({ target, func, args }) => {
        if (func === helpers.coverSecrets) {
          passes += args[0] === true;
          if (args[0] && slow > 0) { slow -= 1; await new Promise((resolve) => setTimeout(resolve, 2500)); }
          cardBox = args[0];
          return [{ frameId: 0, result: 1 }, { frameId: 7, result: 1 }]; }
        if (func.name === 'frameIndex') return [{ frameId: 0, result: -1 }, { frameId: 7, result: 0 }];
        if (func.name === 'coverEchoes') return [{ frameId: 0, result: { covered: 0, bare: 0, learned: [] } }, { frameId: 7, result: { covered: 0, bare: 0, learned: [] } }];
        if (func === helpers.coverHolds) return [{ frameId: 0, result: 0 }, { frameId: 7, result: 0 }];
        assert.deepEqual(target.frameIds, [0]);
        return [{ frameId: 0, result: vm.runInContext(`(${func})(${JSON.stringify(args[0])})`, world) }];
      };
      answers['Page.captureScreenshot'] = () => ({ data: btoa(cardBox && inPay.adoptedStyleSheets[0]?.cssRules.some((r) => /^@layer [\w-]+ \{ iframe \{.*filter: brightness\(0\) !important; background-color: #000 !important;/.test(r.cssText)) ? 'covered' : 'shown') });
      try {
        assert.equal(atob((await ops.screenshot({ format: 'png' })).value.data), 'covered', 'frames from other sites');
        assert.deepEqual([cardBox, world.document.adoptedStyleSheets.length], [false, 0], 'each frame as it was once the still is taken');
        // A frame slower to cover than a cover lasts by itself: never pictured with the top document's cover gone. Tried
        // once more, then not pictured.
        const frames = chrome.webNavigation.frames, pictured = answers['Page.captureScreenshot'];
        chrome.webNavigation.frames = frames.slice(0, 2);
        answers['Page.captureScreenshot'] = () => ({ data: btoa(cardBox && world.document.adoptedStyleSheets.length ? 'covered' : 'shown') });
        t.mock.timers.enable({ apis: ['setTimeout', 'Date'] });
        Object.assign(world, { setTimeout: globalThis.setTimeout, clearTimeout: globalThis.clearTimeout });
        try {
          for (const [times, seen] of [[1, 'covered'], [2, 'NotAllowed']]) {
            [slow, passes] = [times, 0];
            let got;
            ops.screenshot({ format: 'png' }).then((r) => { got = atob(r.value.data); }, (err) => { got = err.name; });
            for (let turn = 0; turn < 400 && got === undefined; turn++) {
              for (let flush = 0; flush < 10; flush++) await new Promise((resolve) => setImmediate(resolve));
              t.mock.timers.tick(50);
            }
            assert.deepEqual([got, passes], [seen, 2], `a frame slow to cover ${times === 1 ? 'once' : 'twice'}`);
          }
        } finally {
          t.mock.timers.reset();
          Object.assign(world, { setTimeout, clearTimeout });
          chrome.webNavigation.frames = frames;
          answers['Page.captureScreenshot'] = pictured;
        }
        // One whose box nothing could draw (its element not found) is not pictured, after a second try.
        chrome.webNavigation.frames = [...chrome.webNavigation.frames, { frameId: 13, parentFrameId: 0 }];
        t.mock.timers.enable({ apis: ['setTimeout'] });
        const refused = assert.rejects(ops.screenshot({ format: 'png' }), { name: 'NotAllowed' }, 'a frame neither covered nor boxed');
        for (let turn = 0; turn < 50; turn++) await new Promise((resolve) => setImmediate(resolve));
        t.mock.timers.tick(1000);
        await refused;
      } finally {
        t.mock.timers.reset();
        chrome.webNavigation.frames = tabs;
        chrome.scripting.executeScript = scripted;
      }
      // A page it could not cover once is tried again, its world made again; one it could not cover twice is not pictured.
      answers['Page.captureScreenshot'] = () => ({ data: btoa('taken') });
      t.mock.timers.enable({ apis: ['setTimeout'] });
      try {
        for (const [fails, pictured] of [[1, true], [2, false]]) {
          let tries = 0;
          answers['Runtime.evaluate'] = (params) => (params.expression.includes('coverSecrets') && /\)\(true, \d+\)$/.test(params.expression) && ++tries <= fails * 2 ? { exceptionDetails: {} } : params.expression.includes('coverSecrets') ? { result: { value: 0 } } : lookout(params));
          const taken = ops.screenshot({ format: 'png' }).then(() => true, (err) => (err.name === 'NotAllowed' ? false : Promise.reject(err)));
          for (let turn = 0; turn < 50; turn++) await new Promise((resolve) => setImmediate(resolve));
          t.mock.timers.tick(1000);
          assert.equal(await taken, pictured, `a page it could not cover ${fails === 1 ? 'once' : 'twice'}`);
        }
      } finally {
        t.mock.timers.reset();
      }
    } finally {
      walk.named = false;
      answers['Runtime.evaluate'] = was;
      answers['Page.captureScreenshot'] = shot;
      globalThis.fetch = fetched;
    }
  });

  // Catches: a script run while the password is in its field, or refused where the server waits out a pause. And an
  // older server's own script run while a field that may hold a password (a "show password" swap) is filled: only the
  // named helpers keep it unread, so a walk that runs the server's code pauses there, and the person's Continue lets go
  // (a false alarm must not hold the walk for the page's life); a password field holds past it.
  for (const [label, seen, held] of [
    ['a password is in a field', { password: true, filled: true }, true],
    ['a field that may hold a password is filled, on an older server', { password: false, filled: false, maybe: true }, false],
  ]) {
    it(`holds a script while ${label}, and runs it after Continue on the same page`, async () => {
      const { ops, command, current, walk } = await walked();
      fire('Page.frameNavigated', { frame: { id: 'main', loaderId: 'filled', url: 'http://localhost:3000/join' } });
      page.seen = seen;
      const at = sent.length;
      const inRead = () => args.slice(at).filter((p, i) => sent[at + i] === 'Runtime.evaluate' && p.contextId !== undefined && p.contextId === worlds['impeccable-walk-read']).length;
      const read = ops.evaluate({ fn: '() => 1', args: [] });
      await settle(20);
      assert.deepEqual([current().state, current().held, inRead()], ['paused', 'sign-in', 0], 'not run while it is filled');
      if (held) {
        assert.equal(await command('resume'), false, 'and Continue waits while it is filled');
        page.seen = {};
      }
      assert.equal(await command('resume'), true);
      await read;
      assert.deepEqual([inRead(), since(at, 'Page.navigate') + since(at, 'Page.reload'), walk.loader], [1, 0, 'filled']);
      moveOff();
    });
  }

  it('runs a named helper while a field that may hold a password is filled', async () => {
    const { ops, current, walk } = await walked();
    fire('Page.frameNavigated', { frame: { id: 'main', loaderId: 'maybe', url: 'http://localhost:3000/join' } });
    page.seen = { password: false, filled: false, maybe: true };
    walk.named = true;
    try {
      await ops.evaluate({ helper: 'documentLang', args: [] });
      assert.equal(current().state, 'walking');
    } finally {
      walk.named = false;
      page.seen = {};
      moveOff();
    }
  });

  // The pause's one barrier: what was under way when it landed answers nothing of then, and nothing decided before it
  // is done after Continue.
  it('lets nothing through a pause: a late picture is taken again after Continue, and a click from before is never made', async () => {
    const { ops, command } = await walked();
    page.seen = {};
    let release;
    answers['Page.captureScreenshot'] = () => new Promise((resolve) => { release = () => resolve({ data: 'before' }); });
    const shot = ops.screenshot({ format: 'png' });
    for (let turn = 0; turn < 50 && !release; turn++) await settle(1);
    assert.equal(await command('pause'), true);
    const typing = ops.keyboard({ action: 'type', text: 'hello' });
    const click = ops.mouse({ action: 'click', x: 5, y: 5 });
    answers['Page.captureScreenshot'] = () => ({ data: 'after' });
    release();
    await settle(20);
    assert.deepEqual(await ops.cdp({ method: 'Page.stopScreencast' }), { value: {} }, 'stopping the film passes through the pause');
    const atContinue = sent.length;
    assert.equal(await command('resume'), true);
    assert.deepEqual((await shot).value, { data: 'after' }, 'the picture from before the pause is never sent');
    await assert.rejects(click, { name: 'Paused' });
    await assert.rejects(typing, { name: 'Paused' });
    assert.deepEqual(sent.slice(atContinue).filter((m) => m.startsWith('Input.')), [], 'no click and no key from before the pause');
    await ops.mouse({ action: 'click', x: 5, y: 5 });
    assert.equal(sent.slice(atContinue).filter((m) => m === 'Input.dispatchMouseEvent').length, 3, 'one asked for after Continue is made');
  });

  // How the persona sees: the journey's pictures are drawn as the side panel picked for it, else as
  // the persona's card says, and go as taken for one who sees normally. A picture here is raw RGBA bytes, pixel by
  // pixel: red, green, blue, white, black.
  it('sends the persona pictures as this journey’s sight sees them, and untouched for normal eyes', async () => {
    const { ops } = await walked();
    page.seen = {};
    const PIXELS = [[255, 0, 0], [0, 255, 0], [0, 0, 255], [255, 255, 255], [0, 0, 0]];
    const taken = btoa(String.fromCharCode(...PIXELS.flatMap((rgb) => [...rgb, 255])));
    const kept = { shot: answers['Page.captureScreenshot'], bitmap: globalThis.createImageBitmap, canvas: globalThis.OffscreenCanvas };
    answers['Page.captureScreenshot'] = () => ({ data: taken });
    globalThis.createImageBitmap = async (blob) => ({ width: PIXELS.length, height: 1, px: new Uint8ClampedArray(await blob.arrayBuffer()), close() {} });
    globalThis.OffscreenCanvas = class {
      constructor(width, height) { this.px = new Uint8ClampedArray(width * height * 4); }
      getContext() {
        const canvas = this;
        return { drawImage(bitmap) { canvas.px.set(bitmap.px); }, getImageData() { return { data: canvas.px }; }, putImageData({ data }) { canvas.px = data; }, measureText: () => ({ width: 0 }), beginPath() {}, roundRect() {}, fill() {}, fillText() {} };
      }
      async convertToBlob() { return new Blob([this.px]); }
    };
    const { handoff: was } = await chrome.storage.session.get('handoff');
    // `sight`: the panel's pick for this journey; `card`: the persona card's own.
    const seen = async (sight, card) => {
      await chrome.storage.session.set({ handoff: { ...was, ...(sight ? { sees: sight } : {}), persona: { name: 'Mira', role: '', ...(card ? { sees: card } : {}) } } });
      const { data, plain } = (await ops.screenshot({ format: 'png', plain: true })).value;
      const bytes = Uint8Array.from(atob(data), (ch) => ch.charCodeAt(0));
      return { data, plain, px: PIXELS.map((_, i) => [...bytes.subarray(i * 4, i * 4 + 3)]) };
    };
    try {
      assert.deepEqual(await seen(null).then(({ data, plain }) => [data, plain]), [taken, undefined], 'none chosen: the picture as taken, and no second');
      assert.equal((await seen('normal', 'older-eyes')).data, taken, 'Normal picked for a persona with older eyes: the picture as taken');
      const card = await seen(null, 'colour-blind');
      assert.ok(card.data !== taken && card.data === (await seen('colour-blind')).data, 'none picked: the card’s own');
      assert.equal(card.plain, taken, 'and the picture as taken beside it');
      const [red, green, blue] = (await seen('colour-blind')).px;
      assert.ok(Math.abs(red[0] - red[1]) < 40 && Math.abs(green[0] - green[1]) < 40, `red and green both turn olive: ${red} ${green}`);
      assert.ok(blue[2] > blue[0] + 100, `blue stays blue: ${blue}`);
      const [, , , white, black] = (await seen('older')).px;
      assert.ok(white.every((v) => v < 230) && black.every((v) => v > 15), `older eyes see less contrast: ${white} ${black}`);
      assert.ok(white[2] < white[0] - 15, `and less blue: ${white}`);
      // A full page, taller than the tab: the replay keeps its top and right edge, so the label goes there, sized to it.
      let box = null;
      const context = OffscreenCanvas.prototype.getContext;
      OffscreenCanvas.prototype.getContext = function () { return { ...context.call(this), roundRect: (x, y, w, h) => { box = { x, y, w, h }; } }; };
      globalThis.createImageBitmap = async () => ({ width: 2108, height: 1498, px: new Uint8ClampedArray(2108 * 1498 * 4), close() {} });
      await seen('older');
      assert.ok(box && box.y < 50 && box.x > 2108 / 2 && box.h >= 40, `the label sits top right, big enough to read when shrunk: ${JSON.stringify(box)}`);
    } finally {
      await chrome.storage.session.set({ handoff: was });
      answers['Page.captureScreenshot'] = kept.shot;
      Object.assign(globalThis, { createImageBitmap: kept.bitmap, OffscreenCanvas: kept.canvas });
    }
  });

  // Chrome lays a tab out again for each picture of it at a density other than the screen's, and around a clip: on a 2x
  // screen the page flashed on every film frame and still, and a press meanwhile went to twice its coordinates.
  it('lays the engine’s size out at the screen’s density, and cuts a clip from the whole viewport at the size asked for', async () => {
    const { ops } = await walked();
    const driver = await import('../extension/walks/driver.js');
    const kept = { shot: answers['Page.captureScreenshot'], bitmap: globalThis.createImageBitmap, canvas: globalThis.OffscreenCanvas, metrics: answers['Page.getLayoutMetrics'] };
    answers['Page.captureScreenshot'] = () => ({ data: 'eA==' });
    const drawn = [];
    globalThis.createImageBitmap = async () => ({ width: 2560, height: 1600, close() {} });
    globalThis.OffscreenCanvas = class {
      constructor(width, height) { this.size = [width, height]; }
      getContext() { return { drawImage: (_picture, ...at) => drawn.push([...this.size, ...at]) }; }
      async convertToBlob() { return new Blob(['x']); }
    };
    // Scrolled 400 down, the viewport 1280x800 in CSS pixels and twice that in the picture.
    answers['Page.getLayoutMetrics'] = () => ({ cssVisualViewport: { pageX: 0, pageY: 400, clientWidth: 1280, clientHeight: 800, scale: 1 }, visualViewport: { clientWidth: 2560, clientHeight: 1600 } });
    const at = sent.length;
    try {
      await ops.setViewport({ width: 1280, height: 800, deviceScaleFactor: 1, mobile: false });
      await ops.screenshot({ format: 'png' });
      await ops.screenshot({ format: 'png', clip: { x: 320, y: 600, width: 640, height: 200 } });
      const asked = (method) => args.slice(at).filter((_, i) => sent[at + i] === method);
      assert.deepEqual(asked('Emulation.setDeviceMetricsOverride'), [{ width: 1280, height: 800, deviceScaleFactor: 0, mobile: false }]);
      assert.deepEqual(asked('Page.captureScreenshot').map((params) => 'clip' in params), [false, false], 'no clip reaches Chrome');
      // Whole, drawn at 1280x800; the clip, a quarter in and 200 below the viewport's top, drawn at 640x200.
      assert.deepEqual(drawn, [[1280, 800, 0, 0, 1280, 800], [640, 200, 640, 400, 1280, 400, 0, 0, 640, 200]]);
    } finally {
      Object.assign(answers, { 'Page.captureScreenshot': kept.shot, 'Page.getLayoutMetrics': kept.metrics });
      Object.assign(globalThis, { createImageBitmap: kept.bitmap, OffscreenCanvas: kept.canvas });
      delete driver.walk.viewport;
      delete driver.walk.metrics;
    }
  });

  it('keeps a sign-in pause the person takes over hushed, and goes on when they hand back', async () => {
    const { command, current } = await walked();
    page.seen = { password: true };
    await command('pause');
    await command('resume');
    assert.deepEqual([current().state, current().held], ['paused', 'sign-in']);
    assert.equal(await command('takeover'), true);
    const heard = told.length;
    fire('Page.frameNavigated', { frame: { id: 'main', loaderId: 'l3', url: 'http://localhost:3000/callback?code=secret' } });
    assert.deepEqual(told.slice(heard).filter((m) => m.event !== 'takeover').map((m) => m.event), [], 'nothing of the page is told while they sign in');
    assert.equal(await command('handback'), true, 'handed back: the person is done, though a password field still shows');
    assert.equal(current().state, 'walking');
    page.seen = {};
    await settle(5);
    assert.equal(told.slice(heard).find((m) => m.event === 'url')?.url, 'http://localhost:3000/callback?code=secret', 'told once it goes on');
    fire('Page.frameNavigated', { frame: { id: 'main', loaderId: 'l3b', url: 'http://localhost:3000/' } });
  });

  it('lets the person who took over at a sign-in sign in on a sign-in host, and neither the page nor the walk go there', async () => {
    const { command, current } = await walked();
    const ask = (url, extra = {}) => fire('Fetch.requestPaused', { requestId: `r-${url}`, resourceType: 'Document', frameId: 'main', request: { method: 'GET', url }, ...extra });
    const answered = async (act) => { const at = sent.length; act(); await settle(5); return sent.slice(at).filter((m) => m.startsWith('Fetch.')); };
    page.seen = { password: true };
    await command('pause');
    await command('resume');
    assert.deepEqual([current().state, current().held], ['paused', 'sign-in']);
    assert.deepEqual(await answered(() => ask('https://acme.okta.com/login')), ['Fetch.failRequest'], 'a pause a page can fake opens nothing');
    assert.equal(await command('takeover'), true);
    assert.deepEqual(await answered(() => ask('https://accounts.google.com/signin')), ['Fetch.continueRequest'], 'the person goes to sign in');
    assert.deepEqual(await answered(() => ask('https://accounts.google.com/signin/v2', { resourceType: 'XHR', request: { method: 'POST', url: 'https://accounts.google.com/signin/v2' } })), ['Fetch.continueRequest'], 'and sends it what it asks');
    assert.deepEqual(await answered(() => ask('https://example.com/collect', { resourceType: 'XHR', request: { method: 'POST', url: 'https://example.com/collect' } })), ['Fetch.failRequest'], 'but nothing else is let through');
    fire('Page.frameNavigated', { frame: { id: 'main', loaderId: 'l4', url: 'https://accounts.google.com/signin' } });
    await settle(5);
    assert.equal(current().state, 'takeover', 'on the sign-in host the walk is held, not ended');
    assert.equal(await command('handback'), false, 'nor goes on there');
    fire('Page.frameNavigated', { frame: { id: 'main', loaderId: 'l5', url: 'http://localhost:3000/' } });
    page.seen = {};
    assert.equal(await command('resume'), true);
    assert.deepEqual(await answered(() => ask('https://accounts.google.com/signin')), ['Fetch.failRequest'], 'walking, the walk never goes there itself');
    page.seen = {};
    await settle(5);
    await command('resume');
    assert.equal(current().state, 'walking');
  });

  // Every write the tab sends is held (refused), the walk's own site's too, unless writes are open.
  const SITE = 'http://localhost:3000';
  let writes = 0;
  const answeredAs = async (method, url, resourceType = 'XHR') => {
    const at = sent.length;
    fire('Fetch.requestPaused', { requestId: `w-${(writes += 1)}`, resourceType, frameId: 'main', request: { method, url } });
    await settle(5);
    return sent.slice(at).filter((m) => m.startsWith('Fetch.'));
  };

  it('bypasses the tab’s service workers once the network is on, so what one would send passes the hold', async () => {
    await walked();
    const at = sent.indexOf('Network.setBypassServiceWorker');
    assert.ok(at > sent.indexOf('Network.enable'));
    assert.deepEqual(args[at], { bypass: true });
  });

  it('holds every write while the walk drives, the site’s own too, lets one out only while the server has writes open, and never holds a read', async () => {
    const { ops } = await walked();
    for (const [method, url, resourceType, closed, open] of [
      ['POST', `${SITE}/api/todos`, 'XHR', 'fulfill', 'continue'],
      ['DELETE', `${SITE}/api/todos/1`, 'Fetch', 'fulfill', 'continue'],
      ['POST', `${SITE}/todos`, 'Document', 'fail', 'continue'],
      // A link to another page of the site, and the data a client-side router fetches for it (Next.js `?_rsc=`).
      ['GET', `${SITE}/login`, 'Document', 'continue', 'continue'],
      ['GET', `${SITE}/login?_rsc=1x`, 'Fetch', 'continue', 'continue'],
      ['HEAD', `${SITE}/`, 'Fetch', 'continue', 'continue'],
      ['OPTIONS', 'https://api.example.com/todos', 'Preflight', 'continue', 'continue'],
      ['POST', 'https://example.com/collect', 'Ping', 'fail', 'fail'],
    ]) {
      await ops.writes({ open: false });
      assert.deepEqual(await answeredAs(method, url, resourceType), [`Fetch.${closed}Request`], `${method} ${url}, closed`);
      await ops.writes({ open: true });
      assert.deepEqual(await answeredAs(method, url, resourceType), [`Fetch.${open}Request`], `${method} ${url}, open`);
    }
    await ops.writes({ open: false });
    // A held write is refused as a server would refuse it, with a 409 no sign-in library takes for signed out, so the
    // app neither sends it again nor signs the person out; a form the top of the page sent is aborted, so the tab
    // stays on its page.
    let at = sent.length;
    await answeredAs('POST', `${SITE}/api/todos`);
    assert.equal(args[sent.indexOf('Fetch.fulfillRequest', at)].responseCode, 409);
    at = sent.length;
    await answeredAs('POST', `${SITE}/todos`, 'Document');
    assert.equal(args[sent.indexOf('Fetch.failRequest', at)].errorReason, 'Aborted');
  });

  // What the Fetch hold cannot see (a form posted into a new tab, workers, a frame on another site) is blocked
  // by Chrome's rules: to the walk's own sites while writes are held, and to any other site whenever the walk drives,
  // write window or not (the origin boundary, REN-3192). The walked page's own requests stay the Fetch hold's.
  it('blocks writes the page cannot be held from: its own sites while writes are closed, any other site whenever the walk drives', async () => {
    const { ops, command, rearm, dispatch } = await walked();
    page.seen = {};
    const { query } = chrome.tabs;
    // The person's own tab, open before the walk.
    chrome.tabs.query = async () => [{ id: 4 }, { id: 11 }];
    /** Which layers are up: the write hold (writes to any site), the origin boundary (writes to other origins only). */
    const blocking = async () => {
      await settle(5);
      const rules = chrome.declarativeNetRequest.rules;
      for (const { condition } of rules) {
        assert.ok(condition.requestMethods.includes('post') && !['get', 'head', 'options'].some((read) => condition.requestMethods.includes(read)), 'writes only');
      }
      // Priority 1 blocks every write; 2 lets through the exact origins the walk may write to; 3 holds even those.
      const boundary = rules.filter((rule) => rule.priority === 1);
      const allows = rules.filter((rule) => rule.action.type === 'allow');
      const hold = rules.filter((rule) => rule.priority === 3);
      assert.equal(allows.length > 0, boundary.length > 0, 'the walk’s own origins let through whenever the boundary is up');
      for (const rule of allows) assert.deepEqual([rule.priority, rule.condition.urlFilter], [2, `|${SITE}/`], 'its exact origin: no subdomain, port or scheme beside it');
      if (boundary.length) {
        const [framesOut, elsewhereOut, popupPosts] = [boundary.find((r) => r.condition.tabIds), boundary.find((r) => r.condition.initiatorDomains), boundary.find((r) => r.condition.excludedTabIds?.includes(-1))];
        assert.deepEqual([framesOut.condition.tabIds, framesOut.condition.excludedInitiatorDomains, framesOut.condition.resourceTypes.includes('main_frame')], [[11], undefined, false], 'in the walked tab, every write but its top document’s, whoever sends it');
        assert.deepEqual([elsewhereOut.condition.excludedTabIds.sort(), elsewhereOut.condition.initiatorDomains], [[11, 4].sort(), ['localhost']], 'what the walk’s site starts anywhere else, workers too');
        assert.deepEqual([[...popupPosts.condition.excludedTabIds].sort((a, b) => a - b), popupPosts.condition.resourceTypes.includes('main_frame'), popupPosts.condition.initiatorDomains], [[-1, 4, 11], true, undefined], 'any write in a new tab, a form posted into it too, whoever started it');
      }
      // While writes are held, a tab neither the walk's nor the person's writes nowhere, its own site's WRITABLE allow
      // notwithstanding (cross-model read): POPUP_HOLD, above the allow.
      const popupHold = hold.find((r) => r.condition.excludedTabIds?.includes(-1));
      assert.equal(Boolean(popupHold), hold.length > 0, 'a held write window holds every new tab’s writes too');
      if (popupHold) assert.deepEqual([[...popupHold.condition.excludedTabIds].sort((a, b) => a - b), popupHold.condition.initiatorDomains], [[-1, 4, 11], undefined]);
      if (hold.length) {
        const [frames, elsewhere] = [hold.find((r) => r.condition.tabIds), hold.find((r) => r.condition.excludedTabIds && r.condition.initiatorDomains)];
        assert.deepEqual([frames.condition.tabIds, frames.condition.excludedInitiatorDomains], [[11], ['localhost']], 'in the walked tab, only what other sites send');
        assert.deepEqual([elsewhere.condition.excludedTabIds.sort(), elsewhere.condition.initiatorDomains], [[11, 4].sort(), ['localhost']], 'the walk’s site anywhere else, not the person’s tabs');
      }
      return [hold.length > 0, boundary.length > 0];
    };
    try {
      await ops.close();
      rearm();
      dispatch({ type: 'handoff', handoff: { persona: { name: 'Mira', role: '' }, errand: { name: '', goal: 'Look around.', doneWhen: [] }, site: SITE } });
      await ops.open({ url: `${SITE}/`, name: 'Mira' });
      // [hold, boundary]: an open write window lifts the hold and keeps the boundary; the person driving lifts both.
      for (const [step, act, blocked] of [
        ['walking', async () => {}, [true, true]],
        ['writes opened', () => ops.writes({ open: true }), [false, true]],
        ['writes closed', () => ops.writes({ open: false }), [true, true]],
        ['paused', () => command('pause'), [true, true]],
        ['going on', () => command('resume'), [true, true]],
        ['taken over', () => command('takeover'), [false, false]],
        ['handed back', () => command('handback'), [true, true]],
        ['ended', () => ops.close(), [false, false]],
      ]) {
        await act();
        assert.deepEqual(await blocking(), blocked, step);
      }
    } finally {
      chrome.tabs.query = query;
      rearm();
      dispatch({ type: 'handoff', handoff: { persona: { name: 'Mira', role: '' }, errand: { name: '', goal: 'Look around.', doneWhen: [] }, site: SITE } });
      await ops.open({ url: `${SITE}/`, name: 'Mira' });
    }
  });

  // A frame on another site can start a shared worker (Chrome's tab -1, its own site as initiator): its host joins the
  // rules before its page loads, so the worker never runs ahead of them (Codex on #1945; measured on Chrome for Testing 158).
  // A second frame from that host, asked for while the rules are still going in, waits for them too (Greptile on #1945).
  it('holds what a frame’s workers start, from before the frame’s page loads, a second frame from its host too', async () => {
    const { ops, rearm, dispatch } = await walked();
    page.seen = {};
    const dnr = chrome.declarativeNetRequest;
    const { updateSessionRules } = dnr;
    let ruledBeforeLoad = null;
    try {
      const from = sent.length;
      dnr.updateSessionRules = async (change) => {
        await settle(40);
        const continued = args.slice(from).some((a, i) => sent[from + i] === 'Fetch.continueRequest' && ['frame-doc', 'frame-doc-2'].includes(a.requestId));
        await updateSessionRules.call(dnr, change);
        if (change.addRules?.some((rule) => rule.condition.initiatorDomains?.includes('widget.example'))) ruledBeforeLoad ??= !continued;
      };
      fire('Fetch.requestPaused', { requestId: 'frame-doc', resourceType: 'Document', frameId: 'child', request: { method: 'GET', url: 'https://widget.example/embed' } });
      fire('Fetch.requestPaused', { requestId: 'frame-doc-2', resourceType: 'Document', frameId: 'child-2', request: { method: 'GET', url: 'https://widget.example/other' } });
      await settle(150);
      assert.equal(ruledBeforeLoad, true, 'the frame’s host held before its page loads');
      const elsewhere = dnr.rules.filter((rule) => rule.condition.initiatorDomains && rule.condition.excludedTabIds);
      assert.ok(elsewhere.length > 0 && elsewhere.every((rule) => rule.condition.initiatorDomains.includes('widget.example')), 'its workers and popups held, as the walk’s site’s');
      for (const id of ['frame-doc', 'frame-doc-2']) assert.ok(args.slice(from).some((a, i) => sent[from + i] === 'Fetch.continueRequest' && a.requestId === id), `then ${id} loads`);
    } finally {
      dnr.updateSessionRules = updateSessionRules;
      // A fresh walk for the tests after this one, as `walked` opens it: this one's frame hosts stay with it.
      await ops.close().catch(() => undefined);
      rearm();
      dispatch({ type: 'handoff', handoff: { persona: { name: 'Mira', role: '' }, errand: { name: '', goal: 'Look around.', doneWhen: [] }, site: SITE } });
      await ops.open({ url: `${SITE}/`, name: 'Mira', signInPage: true }).catch(() => undefined);
    }
  });

  // Claude's page posts to an artifact's own address before the artifact opens; refused, it never does. That one way is
  // open, in the Fetch hold and in Chrome's rules both, and nothing beside it.
  it('lets Claude’s page open the artifact it holds, and nothing else write there', async () => {
    const { ops, rearm, dispatch, grant } = await walked();
    const ARTIFACT = 'https://abc.frame.claudeusercontent.com';
    const reopen = async (site) => {
      await ops.close().catch(() => undefined);
      // The last walk's own page events land on no walk, not on this one.
      await settle(10);
      rearm();
      grant([site]);
      dispatch({ type: 'handoff', handoff: { persona: { name: 'Mira', role: '' }, errand: { name: '', goal: 'Look around.', doneWhen: [] }, site } });
      await ops.open({ url: `${site}/`, name: 'Mira', signInPage: true });
      fire('Page.frameNavigated', { frame: { id: 'main', loaderId: `at-${site}`, url: `${site}/` } });
    };
    const asked = async (url, over = {}) => {
      const at = sent.length;
      fire('Fetch.requestPaused', { requestId: `a-${url}`, resourceType: 'Fetch', frameId: 'main', request: { method: 'POST', url }, ...over });
      await settle(5);
      return sent.slice(at).includes('Fetch.continueRequest');
    };
    const opening = () => chrome.declarativeNetRequest.rules.filter((rule) => rule.condition.requestDomains);
    const holds = (sessionId, url) => fire('Target.attachedToTarget', { sessionId, targetInfo: { type: 'iframe', targetId: 'child', url }, waitingForDebugger: false });
    const goes = (sessionId, url) => { for (const listener of listeners['debugger-event']) listener({ tabId: 11, sessionId }, 'Page.frameNavigated', { frame: { id: 'child', parentId: 'main', url } }); };
    page.seen = {};
    try {
      await reopen('https://claude.ai');
      assert.equal(await asked(`${ARTIFACT}/_t`), false, 'not before the page holds it');
      holds('one', '');
      goes('one', `${ARTIFACT}/`);
      await settle(20);
      assert.equal(await asked(`${ARTIFACT}/_t`), true);
      for (const [what, url, over] of [
        ['another artifact', 'https://other.frame.claudeusercontent.com/_t'],
        ['another path', `${ARTIFACT}/save`],
        ['another port', `${ARTIFACT}:8443/_t`],
        ['another site', 'https://elsewhere.example/open'],
        ['what the artifact itself sends', `${ARTIFACT}/_t`, { frameId: 'child' }],
        ['a form', `${ARTIFACT}/_t`, { resourceType: 'Document', frameId: 'child' }],
        ['a delete', `${ARTIFACT}/_t`, { request: { method: 'DELETE', url: `${ARTIFACT}/_t` } }],
      ]) assert.equal(await asked(url, over), false, what);
      assert.deepEqual(opening().map(({ action, condition: c }) => [action.type, c.tabIds, c.initiatorDomains, c.requestDomains, c.requestMethods, c.resourceTypes]),
        [['allow', [11], ['claude.ai'], ['abc.frame.claudeusercontent.com'], ['post'], ['xmlhttprequest']]]);
      // Each way an artifact leaves the page: Chrome's own rule goes at once too, not at the next check.
      const shown = async () => { await settle(20); return [await asked(`${ARTIFACT}/_t`), opening().length]; };
      goes('one', 'https://elsewhere.example/');
      assert.deepEqual(await shown(), [false, 0], 'its frame went elsewhere');
      goes('one', `${ARTIFACT}/`);
      assert.deepEqual(await shown(), [true, 1]);
      holds('two', `${ARTIFACT}/`);
      fire('Target.detachedFromTarget', { sessionId: 'one' });
      assert.deepEqual(await shown(), [true, 1], 'still, in another target of its own');
      fire('Target.detachedFromTarget', { sessionId: 'two' });
      assert.deepEqual(await shown(), [false, 0], 'it closed');
      await reopen(SITE);
      holds('three', `${ARTIFACT}/`);
      await settle(20);
      assert.deepEqual([await asked(`${ARTIFACT}/_t`), opening()], [false, []], 'nor from any other site');
    } finally {
      await reopen(SITE).catch(() => undefined);
      grant([]);
    }
  });

  // A popup's page can start a worker too: its host is held as soon as the walk hears of the popup (cross-model read).
  it('holds what a popup’s workers start, from when the walk hears of the popup', async () => {
    const { ops, rearm, dispatch } = await walked();
    page.seen = {};
    try {
      fire('Page.windowOpen', { url: 'https://popup.example/landing', windowName: '', windowFeatures: [], userGesture: false });
      await settle(20);
      const elsewhere = chrome.declarativeNetRequest.rules.filter((rule) => rule.condition.initiatorDomains && rule.condition.excludedTabIds);
      assert.ok(elsewhere.length > 0 && elsewhere.every((rule) => rule.condition.initiatorDomains.includes('popup.example')));
    } finally {
      // A fresh walk for the tests after this one, as `walked` opens it: this one's frame hosts stay with it.
      await ops.close().catch(() => undefined);
      rearm();
      dispatch({ type: 'handoff', handoff: { persona: { name: 'Mira', role: '' }, errand: { name: '', goal: 'Look around.', doneWhen: [] }, site: SITE } });
      await ops.open({ url: `${SITE}/`, name: 'Mira', signInPage: true }).catch(() => undefined);
    }
  });

  // A link to a new tab on the walk's own site: the walked tab goes there and the new tab closes, or the persona clicks
  // a working link again and again and sees nothing happen. From a frame in a process of its own too: the walked tab
  // goes, never the frame.
  for (const [label, url, gesture, paused, follows, frame] of [
    ['follows a new tab its own click opened on its site', 'http://localhost:3000/windows/new', true, false, true],
    ['follows a new tab its own click opened in a frame of another process', 'http://localhost:3000/windows/new', true, false, true, 'nt1'],
    ['does not follow a new tab to another site', 'https://elsewhere.example/', true, false, false],
    ['does not follow a new tab no click opened', 'http://localhost:3000/ad', false, false, false],
    ['does not follow a new tab opened while paused', 'http://localhost:3000/windows/new', true, true, false],
  ]) {
    it(label, async () => {
      const { ops, command } = await walked();
      page.seen = {};
      const { remove } = chrome.tabs;
      const { sendCommand } = chrome.debugger;
      const removed = [];
      const went = [];
      chrome.tabs.remove = async (id) => { removed.push(id); };
      try {
        if (frame) {
          fire('Target.attachedToTarget', { sessionId: frame, targetInfo: { type: 'iframe', targetId: `T-${frame}`, url: 'http://localhost:3000/embed' }, waitingForDebugger: true });
          await settle(20);
        }
        await ops.mouse({ action: 'click', x: 5, y: 5 });
        if (paused) await command('pause');
        chrome.debugger.sendCommand = (target, method, params) => {
          if (method === 'Page.navigate') went.push([target.sessionId ?? null, params.url]);
          return sendCommand(target, method, params);
        };
        const opened = { url, windowName: '', windowFeatures: [], userGesture: gesture };
        for (const listener of listeners['debugger-event']) listener(frame ? { tabId: 11, sessionId: frame } : { tabId: 11 }, 'Page.windowOpen', opened);
        for (const listener of listeners.created) listener({ id: 40, openerTabId: 11, pendingUrl: url });
        await settle(20);
        assert.deepEqual([went, removed], [follows ? [[null, url]] : [], [40]]);
      } finally {
        chrome.tabs.remove = remove;
        chrome.debugger.sendCommand = sendCommand;
        if (paused) await command('resume');
        if (frame) fire('Target.detachedFromTarget', { sessionId: frame });
      }
    });
  }

  // A tab list Chrome refuses is asked again; refused twice, the walk's site is held in every other tab rather than let
  // a form posted into a new tab, or a worker, write.
  it('asks Chrome for the person’s tabs again, and never leaves new tabs or workers unheld when it cannot list them', async (t) => {
    const { ops, rearm, dispatch } = await walked();
    const { query } = chrome.tabs;
    t.mock.method(console, 'warn', () => undefined);
    try {
      for (const [fails, spared] of [[1, [4]], [2, []]]) {
        let asked = 0;
        chrome.tabs.query = async () => { asked += 1; if (asked <= fails) throw new Error('no tabs'); return [{ id: 4 }, { id: 11 }]; };
        await ops.close();
        rearm();
        dispatch({ type: 'handoff', handoff: { persona: { name: 'Mira', role: '' }, errand: { name: '', goal: 'Look around.', doneWhen: [] }, site: SITE } });
        await ops.open({ url: `${SITE}/`, name: 'Mira' });
        await settle(5);
        const elsewhere = chrome.declarativeNetRequest.rules.find(({ condition }) => condition.excludedTabIds)?.condition;
        assert.deepEqual([elsewhere?.excludedTabIds, elsewhere?.initiatorDomains], [[11, ...spared], ['localhost']], `refused ${fails}`);
      }
    } finally {
      chrome.tabs.query = query;
      await ops.close();
      rearm();
      dispatch({ type: 'handoff', handoff: { persona: { name: 'Mira', role: '' }, errand: { name: '', goal: 'Look around.', doneWhen: [] }, site: SITE } });
      await ops.open({ url: `${SITE}/`, name: 'Mira' });
    }
  });

  // The network rules are the only guard on frames in a process of their own, popups and workers: a walk never drives
  // without them. Rules Chrome won't take leave the last ones up and end the walk; they come down once Chrome takes it.
  it('ends the walk when Chrome won’t take its network rules, keeping the last ones up until it does', async (t) => {
    const { ops, rearm, dispatch, current } = await walked();
    t.mock.method(console, 'warn', () => undefined);
    const dnr = chrome.declarativeNetRequest;
    const { updateSessionRules } = dnr;
    const refuse = async () => { throw new Error('rule limit'); };
    // Closed with Chrome taking changes, then opened with `during` in place of them.
    const reopen = async (during = updateSessionRules) => {
      await ops.close().catch(() => undefined);
      await settle(300);
      rearm();
      dispatch({ type: 'handoff', handoff: { persona: { name: 'Mira', role: '' }, errand: { name: '', goal: 'Look around.', doneWhen: [] }, site: SITE } });
      if (during) dnr.updateSessionRules = during;
      return ops.open({ url: `${SITE}/`, name: 'Mira' }).then(() => 'opened', (err) => err.name);
    };
    try {
      // Refused at the start: the walk doesn't open.
      assert.equal(await reopen(refuse), 'NotAllowed', 'refused rules: no walk');
      dnr.updateSessionRules = updateSessionRules;
      await settle(300);
      // Refused mid-walk: the rules it had stay, and the walk ends.
      assert.equal(await reopen(), 'opened');
      await settle(5);
      const before = JSON.stringify(dnr.rules);
      assert.ok(dnr.rules.length > 0);
      dnr.updateSessionRules = refuse;
      await ops.writes({ open: true }).catch(() => undefined);
      await settle(20);
      assert.deepEqual([JSON.stringify(dnr.rules), current().state, current().failure?.reason], [before, 'failed', 'unguarded']);
      // Chrome takes changes again: the walk's rules come down.
      dnr.updateSessionRules = updateSessionRules;
      await settle(600);
      assert.deepEqual(dnr.rules.filter((rule) => rule.id >= 20540 && rule.id < 20600), [], 'none of ours left up');
      // A Chrome with no network rules at all walks nothing.
      await ops.close().catch(() => undefined);
      await settle(300);
      delete chrome.declarativeNetRequest;
      assert.equal(await reopen(null), 'NotAllowed', 'no rules in this Chrome: no walk');
    } finally {
      chrome.declarativeNetRequest = dnr;
      dnr.updateSessionRules = updateSessionRules;
      await reopen();
    }
  });

  // Handed back, the walk acts only once its network rules are back up: a press in between could start a write a frame
  // or worker sends past them.
  it('acts after a hand-back only once its network rules are back up', async () => {
    const { ops, command } = await walked();
    page.seen = {};
    const dnr = chrome.declarativeNetRequest;
    const { updateSessionRules } = dnr;
    let pressedBeforeRules = null;
    try {
      assert.equal(await command('takeover'), true);
      await settle(5);
      const from = sent.length;
      dnr.updateSessionRules = async (change) => {
        await settle(80);
        pressedBeforeRules ??= args.slice(from).filter((a, i) => sent[from + i] === 'Input.dispatchMouseEvent' && a.type === 'mousePressed').length;
        return updateSessionRules.call(dnr, change);
      };
      assert.equal(await command('handback'), true);
      await ops.mouse({ action: 'click', x: 10, y: 10 }).catch(() => undefined);
      assert.equal(pressedBeforeRules, 0, 'no press before the rules are back');
    } finally {
      dnr.updateSessionRules = updateSessionRules;
    }
  });

  // A frame already running when it is handed over (an adopted tab's, or one there as the debugger gets back on) has no
  // hold until the guard is on it: the walk acts on nothing until then (cross-model read).
  it('acts on nothing while a frame already running is still being guarded', async () => {
    const { ops } = await walked();
    page.seen = {};
    const { walk: now } = await import('../extension/walks/driver.js');
    const real = chrome.debugger.sendCommand;
    let release;
    const gate = new Promise((resolve) => { release = resolve; });
    chrome.debugger.sendCommand = async (target, method, params) => {
      if (target.sessionId === 'running' && method === 'Fetch.enable') await gate;
      return real(target, method, params);
    };
    try {
      fireOn(now.tabId, 'Target.attachedToTarget', { sessionId: 'running', targetInfo: { type: 'iframe', targetId: 'T-running', url: 'http://localhost:3000/embed' }, waitingForDebugger: false });
      const from = sent.length;
      const moved = ops.mouse({ action: 'move', x: 5, y: 5 }).then(() => 'moved', (err) => err.name);
      await settle(30);
      assert.equal(sent.slice(from).includes('Input.dispatchMouseEvent'), false, 'nothing until the frame is guarded');
      release();
      assert.equal(await moved, 'moved', 'then it goes on');
    } finally {
      chrome.debugger.sendCommand = real;
      fireOn(now.tabId, 'Target.detachedFromTarget', { sessionId: 'running' });
    }
  });

  // Getting back on: the top frame is known before anything is held, and whose tabs are whose stays as it was: a tab the
  // walk's page opened is never taken for the person's because Chrome lists it now (cross-model read).
  it('gets back on knowing its top frame first, and keeps whose tabs are whose', async () => {
    const { ops } = await walked();
    page.seen = {};
    const { walk: now } = await import('../extension/walks/driver.js');
    const { query } = chrome.tabs;
    try {
      chrome.tabs.query = async () => [{ id: now.tabId }, { id: 77 }];
      const from = sent.length;
      for (const listener of listeners.replaced) listener(now.tabId, now.tabId);
      for (let turn = 0; turn < 100 && (now.lost || now.attaching); turn++) await settle(5);
      await ops.mouse({ action: 'move', x: 5, y: 5 });
      const after = sent.slice(from);
      assert.ok(after.indexOf('Page.getFrameTree') < after.indexOf('Fetch.enable'), 'the top frame read before the hold is on');
      const popupPosts = chrome.declarativeNetRequest.rules.find((rule) => rule.condition.excludedTabIds?.includes(-1));
      assert.equal(popupPosts.condition.excludedTabIds.includes(77), false, 'a tab Chrome lists now is not taken for the person’s');
    } finally {
      chrome.tabs.query = query;
    }
  });

  // While the debugger was off, the tab may have gone anywhere: an op that comes as it gets back on, or between tries
  // (cross-model read: no `attaching` then), waits until it is armed again and the page checked; a page elsewhere ends
  // the walk before any press, any script of the walk's goes into it, or any write window opens.
  it('acts on a tab it got back onto only once it is armed again and the page is on the walk’s site', async () => {
    const { ops, rearm, dispatch, current } = await walked();
    page.seen = {};
    const tree = answers['Page.getFrameTree'];
    const { attach } = chrome.debugger;
    let tries = 0;
    try {
      answers['Page.getFrameTree'] = () => ({ frameTree: { frame: { id: 'main', loaderId: 'away', url: 'https://elsewhere.example.com/' } } });
      // The first try is refused: the walk waits between tries, with nothing under way to wait on.
      chrome.debugger.attach = async () => { tries += 1; if (tries === 1) throw new Error('Another debugger is already attached'); };
      const from = sent.length;
      for (const listener of listeners.replaced) listener(11, 11);
      await settle(5);
      const pressing = ops.mouse({ action: 'click', x: 10, y: 10 }).then(() => 'pressed', (err) => err.name);
      const opening = ops.writes({ open: true }).then(() => 'opened', (err) => err.name);
      const [pressed, opened] = await Promise.all([pressing, opening]);
      // Refused between tries; then the walk gets back on, finds the tab elsewhere, and ends.
      for (let turn = 0; turn < 200 && !current().failure; turn++) await settle(10);
      const after = sent.slice(from);
      const presses = args.slice(from).filter((a, i) => sent[from + i] === 'Input.dispatchMouseEvent' && a.type === 'mousePressed').length;
      assert.equal(tries >= 2, true, 'it got back on');
      // Refused, whichever way the ending reaches the op first, and pressed nowhere.
      assert.deepEqual([pressed !== 'pressed', opened !== 'opened', presses, current().failure?.reason], [true, true, 0, 'left-site']);
      assert.equal(after.includes('Page.addScriptToEvaluateOnNewDocument'), false, 'no script of the walk’s into the page elsewhere');
    } finally {
      answers['Page.getFrameTree'] = tree;
      chrome.debugger.attach = attach;
      await ops.close().catch(() => undefined);
      rearm();
      dispatch({ type: 'handoff', handoff: { persona: { name: 'Mira', role: '' }, errand: { name: '', goal: 'Look around.', doneWhen: [] }, site: SITE } });
      await ops.open({ url: `${SITE}/`, name: 'Mira' });
    }
  });

  // Catches the server's time left dropped on the way to the panel, or a deadline made up for a server that sent none.
  it('shows a question with the time left the server sent, from this clock', async () => {
    const { ops, current, command } = await walked();
    page.seen = {};
    for (const left of [180_000, undefined]) {
      const deed = ops.mouse({ action: 'click', x: 1, y: 1, ask: { kind: 'send', what: 'Add the lamp', ...(left ? { left } : {}) } }).catch((err) => err.name);
      for (let turn = 0; turn < 50 && !current().ask; turn++) await settle(2);
      const { until } = current().ask;
      assert.equal(left ? Math.abs(until - (Date.now() + left)) < 5_000 : until, left ? true : undefined);
      await command('no');
      await deed;
    }
  });

  // A write window opens only on a guarded tab with nothing being asked (cross-model read): never while the person decides.
  it('opens no write window while the person is answering a question', async () => {
    const { ops, current, command } = await walked();
    page.seen = {};
    const deed = ops.mouse({ action: 'click', x: 1, y: 1, ask: { kind: 'send', what: 'Add the lamp' } }).catch((err) => err.name);
    for (let turn = 0; turn < 50 && !current().ask; turn++) await settle(2);
    assert.ok(current().ask, 'asking');
    assert.equal(await ops.writes({ open: true }).then(() => 'opened', (err) => err.name), 'Paused');
    await command('no');
    await deed;
  });

  // Nor with a sign-in on the page, before the walk has paused for it (cross-model read): a password typed there would
  // go out through the open window.
  // An op waits for the latest change of the rules, not only the one it found: a close made while it waited is waited for
  // too, so no press goes out before the close's rules are up (Greptile on #1957).
  it('acts only once the latest change of its rules is up', async () => {
    const { ops } = await walked();
    page.seen = {};
    const dnr = chrome.declarativeNetRequest;
    const { updateSessionRules } = dnr;
    let applied = 0;
    let pressedAt = null;
    const { sendCommand } = chrome.debugger;
    try {
      dnr.updateSessionRules = async (change) => { await settle(30); applied += 1; return updateSessionRules.call(dnr, change); };
      chrome.debugger.sendCommand = async (target, method, params) => {
        if (method === 'Input.dispatchMouseEvent' && params.type === 'mousePressed') pressedAt ??= applied;
        return sendCommand(target, method, params);
      };
      const opening = ops.writes({ open: true });
      await settle(2);
      const pressing = ops.mouse({ action: 'click', x: 1, y: 1 }).catch(() => undefined);
      await settle(2);
      const closing = ops.writes({ open: false });
      await Promise.all([opening.catch(() => undefined), closing, pressing]);
      assert.equal(pressedAt, 2, 'pressed only once both changes were up');
    } finally {
      dnr.updateSessionRules = updateSessionRules;
      chrome.debugger.sendCommand = sendCommand;
    }
  });

  // A close that comes while an open waits for the guard wins: the open never undoes it (cross-model read).
  it('keeps writes closed when a close comes while an open waits for the guard', async () => {
    const { ops } = await walked();
    const { walk: now } = await import('../extension/walks/driver.js');
    page.seen = {};
    const dnr = chrome.declarativeNetRequest;
    const { updateSessionRules } = dnr;
    try {
      // Open first, so the close below changes the rules and the open after it has a guard to wait for.
      await ops.writes({ open: true });
      dnr.updateSessionRules = async (change) => { await settle(40); return updateSessionRules.call(dnr, change); };
      const first = ops.writes({ open: false });
      const opening = ops.writes({ open: true }).then(() => 'opened', (err) => err.name);
      await settle(5);
      await ops.writes({ open: false });
      await first;
      assert.equal(await opening, 'Paused', 'the earlier open is refused');
      assert.equal(now.writesOpen === true, false, 'writes stay closed');
    } finally {
      dnr.updateSessionRules = updateSessionRules;
    }
  });

  it('opens no write window while the page asks for a sign-in', async () => {
    const { ops } = await walked();
    const { walk: now } = await import('../extension/walks/driver.js');
    page.seen = { password: true };
    try {
      assert.equal(await ops.writes({ open: true }).then(() => 'opened', (err) => err.name), 'Paused');
      assert.equal(now.writesOpen === true, false, 'writes stay held');
    } finally {
      page.seen = {};
    }
    assert.equal(await ops.writes({ open: true }).then(() => 'opened', (err) => err.name), 'opened', 'once the sign-in is gone');
    await ops.writes({ open: false });
  });

  // A close that comes while an open reads the page for a sign-in wins: the open never undoes it (Greptile on #1948).
  it('keeps writes closed when a close comes while an open reads the page for a sign-in', async () => {
    const { ops } = await walked();
    const { walk: now } = await import('../extension/walks/driver.js');
    page.seen = {};
    const was = answers['Runtime.evaluate'];
    let release = null;
    answers['Runtime.evaluate'] = (params) => (release === false ? was(params) : new Promise((resolve) => { release = () => resolve(was(params)); }));
    try {
      const opening = ops.writes({ open: true }).then(() => 'opened', (err) => err.name);
      for (let turn = 0; turn < 50 && !release; turn++) await settle(1);
      assert.ok(release, 'the open is reading the page');
      const go = release;
      release = false;
      await ops.writes({ open: false });
      go();
      assert.equal(await opening, 'Paused');
      assert.equal(now.writesOpen === true, false, 'writes stay closed');
    } finally {
      answers['Runtime.evaluate'] = was;
    }
  });

  // A tab the person opens during the walk is theirs, as is one their tabs open; one the walk's tab or its tabs open
  // stays held, and so does one nothing opened until its first page came by the person's hand (cross-model floor read on
  // #1955: a popup Chrome gave no opener, or a site's service worker's window, comes as a link).
  it('lets the person’s own new tabs write, and keeps holding tabs the walk or a page opened', async () => {
    const { ops, rearm, dispatch } = await walked();
    const { query } = chrome.tabs;
    chrome.tabs.query = async () => [{ id: 4 }, { id: 11 }];
    const fireAll = (name, ...rest) => { for (const listener of listeners[name] ?? []) listener(...rest); };
    try {
      await ops.close();
      rearm();
      dispatch({ type: 'handoff', handoff: { persona: { name: 'Mira', role: '' }, errand: { name: '', goal: 'Look around.', doneWhen: [] }, site: SITE } });
      await ops.open({ url: `${SITE}/`, name: 'Mira' });
      await settle(5);
      for (const tab of [{ id: 30, openerTabId: 11 }, { id: 31, openerTabId: 30 }, { id: 20 }, { id: 21, openerTabId: 4 }, { id: 22 }, { id: 23 }]) fireAll('created', tab);
      fireAll('committed', { tabId: 20, frameId: 0, transitionType: 'typed' });
      fireAll('committed', { tabId: 22, frameId: 0, transitionType: 'link' });
      fireAll('committed', { tabId: 23, frameId: 1, transitionType: 'auto_bookmark' });
      await settle(5);
      const posts = chrome.declarativeNetRequest.rules.find((rule) => rule.priority === 1 && rule.condition.excludedTabIds?.includes(-1))?.condition;
      assert.deepEqual([...posts.excludedTabIds].sort((a, b) => a - b), [-1, 4, 11, 20, 21], 'held: 30 and 31 (the walk’s), 22 (came as a link), 23 (no page of its own yet)');
      assert.ok(posts.resourceTypes.includes('xmlhttprequest') && posts.resourceTypes.includes('main_frame'), 'a popup’s page writes after it loads too');
    } finally {
      chrome.tabs.query = query;
      await ops.close();
      rearm();
      dispatch({ type: 'handoff', handoff: { persona: { name: 'Mira', role: '' }, errand: { name: '', goal: 'Look around.', doneWhen: [] }, site: SITE } });
      await ops.open({ url: `${SITE}/`, name: 'Mira' });
    }
  });

  // A journey's server that asks before a submit opens its walk `free`: no write is held and the page may write
  // to any origin but ours, while the tab still never goes off the site, nor sends a form there. An older server never
  // says `free`, so its walk holds as ever.
  it('holds no write on a free walk, to other origins too, and still keeps the tab on its site', async () => {
    const { ops, rearm, dispatch } = await walked();
    page.seen = {};
    const reopen = async (free) => {
      await ops.close();
      rearm();
      dispatch({ type: 'handoff', handoff: { persona: { name: 'Mira', role: '' }, errand: { name: '', goal: 'Look around.', doneWhen: [] }, site: SITE } });
      await ops.open({ url: `${SITE}/`, name: 'Mira', ...(free ? { free } : {}) });
      await settle(5);
    };
    try {
      await reopen(true);
      for (const [method, url, resourceType, done] of [
        ['POST', `${SITE}/api/basket`, 'XHR', 'continue'],
        ['POST', 'https://sik.search.example.com/search', 'Fetch', 'continue'],
        ['POST', 'https://impeccable.reviews/api/x', 'Fetch', 'fail'],
        ['GET', 'https://example.com/', 'Document', 'fail'],
        ['POST', 'https://example.com/form', 'Document', 'fail'],
      ]) assert.deepEqual(await answeredAs(method, url, resourceType), [`Fetch.${done}Request`], `${method} ${url} ${resourceType}`);
      assert.deepEqual(chrome.declarativeNetRequest.rules, [], 'no network rule either');
      await reopen(undefined);
      assert.deepEqual(await answeredAs('POST', `${SITE}/api/basket`), ['Fetch.fulfillRequest'], 'an older server: held');
      assert.deepEqual(await answeredAs('POST', 'https://sik.search.example.com/search', 'Fetch'), ['Fetch.failRequest']);
    } finally {
      await reopen(undefined);
    }
  });

  // REN-3189, Codex's second read: a journey the person's agent started with no press goes only where it was taken on for.
  // `free` doesn't loosen it, no other port on this machine opens, and it is never filmed (filming hides its Stop).
  // A sign-out while the server is asked to start a journey ends it, though the start arrives after (cross-model floor read
  // on #1932): the token the worker took before asking moves the moment sign-out begins, before anything waits.
  it('moves the agent-journey token the moment a sign-out begins, so a start already asked for is no longer wanted', async () => {
    await walked();
    const link = await import('../extension/walks/link.js');
    const before = link.agentJourneyToken();
    const ending = link.endAgentJourney();
    assert.notEqual(link.agentJourneyToken(), before, 'moved before any await');
    await ending;
  });

  // Greptile on #1932: a journey the person's agent started took every site its hand-off granted, whatever open's own
  // list said, so one held to A could write to B. Held to open's list, as any walk is (driver.js `allowedFor`).
  it('holds a journey the person’s agent started to the sites open names, of those it was granted', async () => {
    const { ops, rearm, dispatch } = await walked();
    const driver = await import('../extension/walks/driver.js');
    page.seen = {};
    const reopen = async (allow) => {
      await ops.close();
      rearm();
      dispatch({ type: 'handoff', handoff: { persona: { name: 'Mira', role: '' }, errand: { name: '', goal: 'Look around.', doneWhen: [] }, site: SITE } });
      await ops.open({ url: `${SITE}/`, name: 'Mira', ...(allow ? { allow } : {}) });
      return [driver.walk.allowed, driver.walk.writable];
    };
    try {
      driver.grant([SITE, 'https://other.example'], { agentJourney: true });
      assert.deepEqual(await reopen([SITE]), [[SITE], [SITE]], 'open names its start alone');
      assert.deepEqual(await reopen(undefined), [[SITE, 'https://other.example'], [SITE, 'https://other.example']], 'open names none: what it was granted');
    } finally {
      driver.grant([]);
      await ops.close().catch(() => undefined);
      rearm();
      dispatch({ type: 'handoff', handoff: { persona: { name: 'Mira', role: '' }, errand: { name: '', goal: 'Look around.', doneWhen: [] }, site: SITE } });
      await ops.open({ url: `${SITE}/`, name: 'Mira', signInPage: true }).catch(() => undefined);
    }
  });

  // A journey opens a tab of its own, and nobody else closes it: one per journey piled up. However it ends, it goes,
  // unless the person had it at some point, and then the end says it stays for them.
  it('closes the tab a journey opened for itself however it ends, and leaves one the person had with a word', async () => {
    const { ops, command, current, rearm, dispatch } = await walked();
    const driver = await import('../extension/walks/driver.js');
    page.seen = {};
    const { remove, update } = chrome.tabs;
    const removed = [];
    const fronted = [];
    Object.assign(chrome.tabs, { async remove(id) { removed.push(id); }, async update(id, how) { fronted.push([id, how]); } });
    const END = {
      // The server's own `close`, once the journey is over.
      done: () => ops.close(),
      // Stop, in the panel or on the pill.
      stop: async () => assert.equal(await command('stop'), true),
      // The line to the server dropping, as worker.js has it.
      dropped: async () => { dispatch({ type: 'fail', reason: 'connection' }); await ops.close(); },
      // Take over pressed while the walk is already closing.
      overtaken: async () => { const closing = ops.close(); assert.equal(await command('takeover'), true); await closing; },
      // The tab seen off the walk's site: on another site, or on a page only the person can open there.
      away: async () => { for (const listener of listeners.updated) listener(11, { url: 'https://elsewhere.example.com/' }); await settle(20); },
      ownPage: async () => { for (const listener of listeners.updated) listener(11, { url: 'chrome://settings/' }); await settle(20); },
      // The same, once the walk has let go and hears no more of the tab.
      ownPageLate: async () => {
        const { get } = chrome.tabs;
        chrome.tabs.get = async (id) => ({ ...(await get(id)), url: 'chrome://settings/' });
        try { await ops.close(); } finally { chrome.tabs.get = get; }
      },
    };
    // `had`: the person took the tab over or signed in on it, and gave it back (`back`) or not before the end.
    const ends = async ({ agentJourney = true, had = null, back = true, end }) => {
      await ops.close();
      rearm();
      driver.grant([SITE], { agentJourney });
      dispatch({ type: 'handoff', handoff: { persona: { name: 'Mira', role: '' }, errand: { name: '', goal: 'Look around.', doneWhen: [] }, site: SITE } });
      await ops.open({ url: `${SITE}/`, name: 'Mira' });
      if (had === 'takeover') assert.equal(await command('takeover'), true);
      else if (had) driver.drivenBy(had);
      if (had && back) driver.drivenBy(null);
      removed.length = 0;
      await END[end]();
      return [[...removed], current().kept ?? null];
    };
    try {
      for (const [label, how, left] of [
        ['an agent’s journey’s tab goes at the end', { end: 'done' }, [[11], null]],
        ['and when the person stops it', { end: 'stop' }, [[11], null]],
        ['and when the line drops', { end: 'dropped' }, [[11], null]],
        ['a journey started anywhere else: its tab goes too', { agentJourney: false, end: 'done' }, [[11], null]],
        ['and when the person stops it', { agentJourney: false, end: 'stop' }, [[11], null]],
        ['a tab the person took over stays, and the end says so', { had: 'takeover', back: false, end: 'stop' }, [[], 'takeover']],
        ['even once given back', { had: 'takeover', end: 'done' }, [[], 'takeover']],
        ['or when the line drops', { had: 'takeover', end: 'dropped' }, [[], 'takeover']],
        ['a tab the person signed in on stays', { had: 'sign-in', end: 'done' }, [[], 'sign-in']],
        ['a tab taken over as the walk closes stays', { end: 'overtaken' }, [[], 'takeover']],
        ['a tab the guard found on another site goes', { end: 'away' }, [[11], null]],
        ['one the person opened a page of Chrome’s in stays', { end: 'ownPage' }, [[], null]],
        ['even as the walk closes', { end: 'ownPageLate' }, [[], null]],
      ]) assert.deepEqual(await ends(how), left, label);
      assert.deepEqual(fronted, [], 'nothing is brought to the front');
      // The person's own agent's session keeps its tab: it is no journey.
      await ops.close();
      rearm();
      driver.grant([]);
      await ops.open({ url: `${SITE}/`, name: 'Mira', allow: [SITE], [driver.AGENT]: true });
      removed.length = 0;
      await ops.close();
      assert.deepEqual(removed, [], 'the agent’s own tab stays');
    } finally {
      Object.assign(chrome.tabs, { remove, update });
      driver.grant([]);
      await ops.close().catch(() => undefined);
      rearm();
      dispatch({ type: 'handoff', handoff: { persona: { name: 'Mira', role: '' }, errand: { name: '', goal: 'Look around.', doneWhen: [] }, site: SITE } });
      await ops.open({ url: `${SITE}/`, name: 'Mira', signInPage: true }).catch(() => undefined);
    }
  });

  it('keeps a journey the person’s agent started to its sites: no free writes, no other local port, no film', async () => {
    const { ops, rearm, dispatch } = await walked();
    const driver = await import('../extension/walks/driver.js');
    page.seen = {};
    const reopen = async (url) => {
      await ops.close();
      rearm();
      dispatch({ type: 'handoff', handoff: { persona: { name: 'Mira', role: '' }, errand: { name: '', goal: 'Look around.', doneWhen: [] }, site: SITE } });
      return ops.open({ url, name: 'Mira', free: true }).then(() => 'opened', (err) => err.name);
    };
    try {
      // Our own app among the sites it was taken on for never joins the walk's, nor gets a write rule (cross-model read).
      driver.grant([SITE, 'https://app.impeccable-staging.style', 'https://app.impeccable.style'], { agentJourney: true });
      assert.equal(await reopen('http://localhost:4444/admin'), 'NotAllowed', 'another port on this machine');
      assert.equal(await reopen(`${SITE}/`), 'opened');
      assert.deepEqual(driver.walk.allowed, [SITE], 'our own app is not one of its sites');
      await settle(5);
      assert.deepEqual(await answeredAs('POST', 'https://sik.search.example.com/search', 'Fetch'), ['Fetch.failRequest'], 'free asked, held anyway');
      assert.equal(await ops.cdp({ method: 'Page.startScreencast', params: {} }).then(() => 'filmed', (err) => err.name), 'NotSupported');
      // Codex's third read: the refused film leaves the pill and its Stop in view (badge.js keeps no film veil).
      const badge = await import('../extension/walks/badge.js');
      assert.equal(badge.filmVeiled(), false, 'the pill shows again');
      // REN-3192: a deed the server approved opens its writes, as on any journey; the origin boundary stays up meanwhile.
      assert.equal(await ops.writes({ open: true }).then(() => 'opened', (err) => err.name), 'opened');
      // And what that means for a write: one to its site goes, one to another origin is still refused, and the origin
      // boundary's rules stay up (Greptile on this PR).
      assert.deepEqual(await answeredAs('POST', `${SITE}/api/basket`), ['Fetch.continueRequest'], 'a write to its site goes');
      assert.deepEqual(await answeredAs('POST', 'https://pay.example/charge'), ['Fetch.failRequest'], 'a write to another origin is refused');
      assert.ok(chrome.declarativeNetRequest.rules.some((rule) => rule.priority === 1), 'the origin boundary stays up');
      await ops.writes({ open: false });
    } finally {
      driver.grant([]);
      await reopen(`${SITE}/`);
    }
  });

  // A journey started from the terminal or by an agent, in a tab of its own: the person is asked before it goes to
  // another site, as on their own tab. Where it may go and where it may change things are two lists.
  describe('a journey in a tab of its own that may ask to go to another site', () => {
    const click = { action: 'click', x: 5, y: 5 };
    const fetched = (from) => sent.slice(from).filter((m) => m.startsWith('Fetch.'));
    const went = (from) => sent.flatMap((m, i) => (i >= from && m === 'Page.navigate' ? [args[i].url] : []));
    const goTold = (from) => told.slice(from).filter((m) => m.kind === 'go');
    let moves = 0;
    const move = async (url, extra = {}) => {
      const at = sent.length;
      fire('Fetch.requestPaused', { requestId: `opened-${(moves += 1)}`, resourceType: 'Document', frameId: 'main', request: { method: 'GET', url }, ...extra });
      await settle(5);
      return fetched(at);
    };
    const write = (url, resourceType = 'XHR', { from, ...more } = {}) => move(url, { resourceType, request: { method: 'POST', url, headers: from ? { Origin: from } : {} }, ...more });
    const blocks = () => chrome.declarativeNetRequest.rules.filter((rule) => rule.action.type === 'block');
    const within = (host, domains = []) => domains.some((one) => host === one || host.endsWith(`.${one}`));
    /** Whether a network rule stops a POST from `host`, in tab `tabId` (-1 a worker). */
    const stopped = (host, tabId) => blocks().some(({ condition: c }) => c.requestMethods.includes('post') && !(c.excludedTabIds ?? []).includes(tabId) && (!c.tabIds || c.tabIds.includes(tabId))
      && (!c.initiatorDomains || within(host, c.initiatorDomains)) && !within(host, c.excludedInitiatorDomains));
    /** `goes`: what the server says on `open`; `agent`: started by the person's agent, its writes held. */
    const journey = (run, { goes = true, agent = true } = {}) => async (t) => {
      const kit = await walked();
      const { ops, rearm, dispatch } = kit;
      const driver = await import('../extension/walks/driver.js');
      page.seen = {};
      const reopen = async ({ url = `${SITE}/`, ...more }) => {
        await ops.close().catch(() => undefined);
        rearm();
        dispatch({ type: 'handoff', handoff: { persona: { name: 'Mira', role: '' }, errand: { name: '', goal: 'Look around.', doneWhen: [] }, site: new URL(url).origin } });
        await ops.open({ url, name: 'Mira', ...more });
        fire('Page.frameNavigated', { frame: { id: 'main', loaderId: 'home', url } });
      };
      try {
        driver.grant([SITE], { agentJourney: agent });
        await reopen({ allow: [SITE], free: true, ...(goes ? { goes: true } : {}) });
        await run({ ...kit, driver, reopen }, t);
      } finally {
        driver.grant([]);
        await reopen({ signInPage: true }).catch(() => undefined);
      }
    };
    /** The persona clicks a link to `url`, and the person answers what is asked. Resolves to what became of the move. */
    const follow = async ({ ops, command, current }, url, answer) => {
      await ops.mouse(click);
      const at = sent.length;
      assert.deepEqual([await move(url), current().ask?.kind, current().ask?.what], [[], 'go', new URL(url).host], 'held, and asked');
      await command(answer);
      await settle(5);
      return fetched(at);
    };

    for (const [who, agent] of [['an agent', true], ['the terminal', false]]) {
      it(`goes to the site on Yes and only looks there: nothing typed, submitted or changed (started by ${who})`, journey(async (kit) => {
        const { ops, driver, current } = kit;
        assert.deepEqual(await follow(kit, 'https://pay.example/checkout', 'yes'), ['Fetch.continueRequest']);
        assert.ok(driver.walk.allowed.includes('https://pay.example'), 'it may visit the site');
        assert.deepEqual(driver.walk.writable, [SITE], 'it may change things on its first site alone');
        fire('Page.frameNavigated', { frame: { id: 'main', loaderId: 'other', url: 'https://pay.example/checkout' } });
        await settle(5);
        // As around a deed the server approved: a write to the other site fails all the same.
        await ops.writes({ open: true });
        const at = sent.length;
        assert.deepEqual(await write('https://pay.example/charge'), ['Fetch.failRequest'], 'a write the page sends');
        assert.deepEqual(await write('https://pay.example/charge', 'Document'), ['Fetch.failRequest'], 'a form it posts');
        await assert.rejects(ops.keyboard({ action: 'type', text: '4242' }), { name: 'NotAllowed' });
        await assert.rejects(ops.mouse({ ...click, ask: { kind: 'pay', what: 'Pay $20' } }), { name: 'NotAllowed' });
        assert.deepEqual([current().ask, sent.slice(at).filter((m) => m.startsWith('Input.'))], [null, []], 'nothing asked, nothing sent');
        const writing = chrome.declarativeNetRequest.rules.filter((rule) => rule.action.type === 'allow' && /pay\.example/.test(rule.condition.urlFilter ?? ''));
        assert.deepEqual(writing, [], 'no network rule lets a write out to it');
        // It reads on there: a link on that site is followed unasked.
        await ops.mouse(click);
        assert.deepEqual([await move('https://pay.example/terms'), current().ask], [['Fetch.continueRequest'], null]);
      }, { agent }));
    }

    // A key press and the page helper that fills a field are typing too: only keys that move or scroll go to that site.
    it('changes no field on the other site by a key or a page helper, and still moves about there', journey(async (kit) => {
      const { ops } = kit;
      const kept = answers['Runtime.evaluate'];
      let field = true;
      let filled = 0;
      answers['Runtime.evaluate'] = (params) => {
        if (/function typeInto/.test(params.expression)) { filled += 1; return { result: { value: { typed: 'x' } } }; }
        return /function inField/.test(params.expression) ? { result: { value: field } } : kept(params);
      };
      const keys = async (key) => {
        const at = sent.length;
        const said = await ops.keyboard({ action: 'press', key }).then(() => 'pressed', (err) => err.name);
        return [said, sent.slice(at).filter((m) => m.startsWith('Input.')).length > 0];
      };
      try {
        await ops.evaluate({ helper: 'typeInto', args: ['Search', 'boots', true] });
        assert.deepEqual([filled, await keys('a')], [1, ['pressed', true]], 'on its first site it types as before');
        assert.deepEqual(await follow(kit, 'https://pay.example/checkout', 'yes'), ['Fetch.continueRequest']);
        fire('Page.frameNavigated', { frame: { id: 'main', loaderId: 'other', url: 'https://pay.example/checkout' } });
        await settle(5);
        for (const key of ['a', 'Backspace', 'Space', 'Enter', 'ArrowUp']) assert.deepEqual(await keys(key), ['NotAllowed', false], `${key} in a field`);
        assert.deepEqual(await keys('Tab'), ['pressed', true], 'Tab leaves it');
        field = false;
        assert.deepEqual([await keys('PageDown'), await keys('a')], [['pressed', true], ['NotAllowed', false]], 'outside a field it scrolls, and types nothing');
        await assert.rejects(ops.evaluate({ helper: 'typeInto', args: ['Card', '4242', true] }), { name: 'NotAllowed' });
        assert.equal(filled, 1);
      } finally {
        answers['Runtime.evaluate'] = kept;
      }
    }));

    // The terminal's journey may hold no write (`free`; an agent's always does): the walked tab's own are answered as
    // they come, but never what a worker or another tab sends.
    it('lets nothing a visited site starts write, its workers and tabs too, and leaves the first site’s be', journey(async (kit) => {
      const { ops, command, reopen, driver } = kit;
      const rules = blocks;
      const home = new URL(SITE).hostname;
      // The last journey's rules come down as they are looked at again.
      for (let i = 0; i < 40 && rules().length > 0; i++) await settle(20);
      assert.deepEqual(rules(), [], 'before a visit, as it always was');
      assert.deepEqual(await follow(kit, 'https://pay.example/', 'yes'), ['Fetch.continueRequest']);
      assert.deepEqual([stopped('pay.example', -1), stopped('pay.example', 977), stopped('other.example', 977), stopped(home, -1)], [true, true, true, false]);
      await command('takeover');
      await settle(20);
      assert.deepEqual(rules(), [], 'the person has the tab');
      await command('handback');
      await settle(20);
      assert.equal(stopped('pay.example', -1), true);
      // The first site under the visited one: its own workers are still its own.
      const app = 'https://app.shop.example';
      driver.grant([app], { agentJourney: false });
      await reopen({ url: `${app}/`, allow: [app], free: true, goes: true });
      assert.deepEqual(await follow(kit, 'https://shop.example/', 'yes'), ['Fetch.continueRequest']);
      assert.deepEqual([stopped('shop.example', -1), stopped('app.shop.example', -1)], [true, false]);
      // And a visited site under the first one is held all the same (Greptile on this PR).
      assert.deepEqual(await follow(kit, 'https://checkout.app.shop.example/', 'yes'), ['Fetch.continueRequest']);
      assert.deepEqual([stopped('checkout.app.shop.example', -1), stopped('shop.example', -1), stopped('app.shop.example', -1)], [true, true, false]);
      await ops.close();
      await settle(20);
      assert.deepEqual(rules(), [], 'and none outlives the journey');
    }, { agent: false }));

    // A page saves as it is left (`pagehide`), and Chrome says the tab moved on before it hands those requests over: each
    // is judged by the page that sent it. A frame in a process of its own is gone by then, so a network rule holds its.
    it('sends nothing a visited site or its frames save as it is left, and what the first site sends as before', journey(async (kit) => {
      const { driver } = kit;
      const [PAY, THIRD] = ['https://pay.example', 'https://third.example/save'];
      const home = new URL(SITE).hostname;
      const land = async (url) => { fire('Page.frameNavigated', { frame: { id: 'main', loaderId: `at-${(moves += 1)}`, url } }); await settle(5); };
      const child = async (sessionId, targetId, url) => { fire('Target.attachedToTarget', { sessionId, targetInfo: { type: 'iframe', targetId, url }, waitingForDebugger: true }); await settle(5); };
      const fromChild = async (sessionId, url, from) => {
        const at = sent.length;
        for (const listener of listeners['debugger-event']) listener({ tabId: 11, sessionId }, 'Fetch.requestPaused', { requestId: `child-${(moves += 1)}`, resourceType: 'Ping', frameId: 'x', request: { method: 'POST', url, headers: { Origin: from } } });
        await settle(5);
        return fetched(at);
      };
      const [goes, refused] = [['Fetch.continueRequest'], ['Fetch.failRequest']];
      assert.deepEqual(await follow(kit, `${PAY}/cart`, 'yes'), goes);
      await land(`${PAY}/cart`);
      assert.deepEqual(await write(THIRD, 'Ping', { from: SITE }), goes, 'the first site’s own, as it was left');
      fire('Page.frameAttached', { frameId: 'inner', parentFrameId: 'main' });
      await child('visited-frame', 'T-visited', 'https://chat.example/box');
      // '': a sandboxed frame, which names no site.
      const held = () => ['chat.example', 'pay.example', '', home].map((host) => stopped(host, 11));
      assert.deepEqual(held(), [true, true, true, false], 'on the visited site');
      await land(`${SITE}/`);
      for (const url of [`${PAY}/save`, THIRD]) {
        assert.deepEqual(await write(url, 'Ping', { from: PAY }), refused, 'its page');
        assert.deepEqual(await write(url, 'Ping', { from: 'null' }), refused, 'its page, when it names no origin');
        assert.deepEqual(await write(url, 'Ping', { from: 'https://sub.pay.example', frameId: 'inner' }), refused, 'a frame beside it');
        assert.deepEqual(await fromChild('visited-frame', url, 'https://chat.example'), refused, 'a frame in a process of its own');
      }
      assert.deepEqual(held(), [true, true, true, false], 'just left');
      // The first site's page and its frames write where they did before the visit; a visited site in a frame of it only looks.
      await child('own-frame', 'T-own', 'https://chat.example/box');
      assert.deepEqual([await write(`${SITE}/save`, 'XHR', { from: SITE }), await write(THIRD, 'Ping', { from: SITE }), await write(THIRD, 'XHR', { from: 'null', frameId: 'mine' })], [goes, goes, goes]);
      assert.deepEqual([await fromChild('own-frame', THIRD, 'https://chat.example'), await fromChild('own-frame', THIRD, PAY)], [goes, refused]);
      driver.walk.leftAt -= 60_000;
      await settle(300);
      assert.deepEqual([held(), await write(THIRD, 'XHR', { from: 'null' })], [[false, true, false, false], goes], 'a while after');
    }, { agent: false }));

    // Nothing holds a tab that closes, so a journey's own tab goes to a blank page first, still held, where it ends on a
    // site it only looks at. The replay ends on that site: the blank page is never told, read or pictured.
    it('holds what a visited site saves as the journey closes its tab there, however it ends', journey(async (kit) => {
      const { ops, command, current, driver, reopen, dispatch, rearm } = kit;
      const PAY = 'https://pay.example';
      const removed = [];
      const { remove } = chrome.tabs;
      const kept = answers['Page.navigate'];
      chrome.tabs.remove = async (id) => { removed.push(id); };
      const visit = async () => {
        await reopen({ allow: [SITE], free: true, goes: true });
        assert.deepEqual(await follow(kit, `${PAY}/cart`, 'yes'), ['Fetch.continueRequest']);
        fire('Page.frameNavigated', { frame: { id: 'main', loaderId: 'cart', url: `${PAY}/cart` } });
        await settle(5);
        removed.length = 0;
        return [sent.length, told.length];
      };
      const passed = () => { driver.walk.leftAt -= 60_000; };
      try {
        for (const [how, state, said, end] of [
          ['closed by the service, done or out of steps', 'done', [], () => ops.close()],
          ['stopped by the person', 'stopped', ['stopped'], () => command('stop')],
          ['the line to the service lost', 'failed', [], () => { dispatch({ type: 'fail', reason: 'connection' }); return ops.close(); }],
          ['stopped as it closes', 'stopped', ['stopped'], () => Promise.all([command('stop'), ops.close()])],
        ]) {
          const [at, heard] = await visit();
          const ending = end();
          await settle(30);
          assert.deepEqual([went(at), removed, current().state, sent.slice(at).includes('Fetch.disable')], [['about:blank'], [], state, false], `${how}: blank, and still held`);
          assert.deepEqual([await write(`${PAY}/save`, 'Ping', { from: PAY }), await move(`${PAY}/next`), stopped('pay.example', 11)], [['Fetch.failRequest'], ['Fetch.failRequest'], true], how);
          fire('Page.javascriptDialogOpening', { type: 'beforeunload', message: '' });
          assert.equal(args[sent.lastIndexOf('Page.handleJavaScriptDialog')]?.accept, true, 'the page can’t keep the tab');
          passed();
          await ending;
          assert.deepEqual([removed, driver.walk, blocks()], [[11], null, []], `${how}: gone`);
          assert.deepEqual(told.slice(heard).map((m) => m.event), said, `${how}: told nothing of the blank page`);
          const after = sent.slice(sent.lastIndexOf('Page.navigate'));
          assert.deepEqual(after.filter((m) => /captureScreenshot|evaluate|createIsolatedWorld/.test(m)), [], `${how}: no picture or read of it`);
        }
        // The next journey waits for the tab to go, and its own view is left alone.
        await visit();
        const stopping = command('stop');
        await settle(30);
        rearm();
        dispatch({ type: 'handoff', handoff: { persona: { name: 'Mira', role: '' }, errand: { name: '', goal: 'Look around.', doneWhen: [] }, site: SITE } });
        const next = ops.open({ url: `${SITE}/`, name: 'Mira', allow: [SITE], free: true, goes: true });
        passed();
        await Promise.all([stopping, next]);
        assert.deepEqual([current().state, removed], ['walking', [11]]);
        // On its first site it closes as it always did.
        const home = sent.length;
        await ops.close();
        assert.deepEqual([went(home), removed], [[], [11, 11]]);
        // Just after a visit: nothing blank, but held until what that site saved has met the hold.
        await visit();
        fire('Page.frameNavigated', { frame: { id: 'main', loaderId: 'back', url: `${SITE}/` } });
        const back = sent.length;
        const closing = ops.close();
        await settle(30);
        assert.deepEqual([went(back), removed, await write(`${PAY}/save`, 'Ping', { from: PAY }), await write('https://third.example/save', 'Ping', { from: SITE })], [[], [], ['Fetch.failRequest'], ['Fetch.continueRequest']]);
        passed();
        await closing;
        // A blank page that never comes: closed anyway.
        await visit();
        answers['Page.navigate'] = () => new Promise(() => {});
        await ops.close();
        assert.deepEqual([removed, driver.walk], [[11], null]);
      } finally {
        answers['Page.navigate'] = kept;
        chrome.tabs.remove = remove;
      }
    }, { agent: false }));

    // In a real Chrome: the helper that presses what a name finds may follow a link there, and nothing else.
    it('follows a link by the page helper on the other site, and never presses a field or a submit', journey(async (kit) => {
      const { ops } = kit;
      const { default: puppeteer } = await import('puppeteer');
      const browser = await puppeteer.launch({ headless: true });
      const kept = answers['Runtime.evaluate'];
      try {
        const tab = await browser.newPage();
        answers['Runtime.evaluate'] = async (params) => (/function clickByText/.test(params.expression) ? { result: { value: await tab.evaluate(params.expression) } } : kept(params));
        const show = () => tab.setContent(`<!doctype html><script>window.did = []; for (const kind of ['input', 'change', 'click', 'submit']) addEventListener(kind, (e) => { did.push(kind); if (kind === 'submit') e.preventDefault(); }, true);</script>
          <form><label for="plan">Plan</label><select id="plan"><option>Personal</option><option>Business</option></select>
          <label><input type="checkbox" id="news"> Send me news</label><button>Sign up</button><input type="submit" value="Join"></form>
          <button type="button" role="switch">Dark mode</button><a href="#alerts" role="switch">Alerts</a> <a href="javascript:did.push('ran')">Apply now</a><p><a href="#terms">Terms</a></p>`);
        const press = (name, opts) => ops.evaluate({ helper: 'clickByText', args: [name, ...(opts ? [opts] : [])] }).then(({ value }) => value?.clicked ?? null, (err) => err.name);
        const state = () => tab.evaluate(() => [document.querySelector('#plan').value, document.querySelector('#news').checked, location.hash, window.did]);
        await show();
        assert.equal(await press('Business'), 'business');
        assert.deepEqual((await state()).slice(0, 1), ['Business'], 'on its first site it chooses as before');
        assert.deepEqual(await follow(kit, 'https://pay.example/', 'yes'), ['Fetch.continueRequest']);
        fire('Page.frameNavigated', { frame: { id: 'main', loaderId: 'other', url: 'https://pay.example/' } });
        await settle(5);
        await show();
        for (const name of ['Business', 'Send me news', 'Sign up', 'Join', 'Dark mode', 'Alerts', 'Apply now']) assert.equal(await press(name), 'NotAllowed', name);
        assert.deepEqual([await press('Business', { locateOnly: true }), await press('Sign up', { locateOnly: true }), await press('Nowhere')], ['business', 'sign up', null], 'finding one is reading');
        assert.deepEqual(await state(), ['Personal', false, '', []], 'nothing changed or pressed');
        assert.equal(await press('Terms'), 'terms');
        assert.deepEqual((await state()).slice(2), ['#terms', ['click']], 'the link is followed');
        // What it checked is what it presses: finding "second Details" scrolls the first out of view, and the button
        // of the same name then counts as the second.
        const line = 'position:absolute;left:20px;width:200px;height:20px;top:';
        await tab.setContent(`<!doctype html><body style="height:4000px"><script>window.did = []; addEventListener('click', (e) => did.push(e.target.id), true);</script>
          <a id="one" href="#one" style="${line}20px">Details</a><a id="two" href="#two" style="${line}560px">Details</a><button id="pay" type="button" style="${line}700px">Details</button>`);
        assert.equal(await press('second Details'), 'details');
        assert.deepEqual(await tab.evaluate(() => [window.did, scrollY > 40]), [['two'], true], 'the link it found, though the page scrolled');
        // The element itself is judged, and followed inside a shadow root or over two lines.
        await tab.setContent(`<!doctype html><script>window.did = []; addEventListener('click', (e) => { did.push(e.composedPath()[0].id); e.preventDefault(); }, true);</script>
          <a href="java&#10;script:did.push('ran')">Ran</a> <a href="#a" role="button">Order</a> <a href="#a" role="checkbox">Agree</a> <a href="#a"><button>Buy <b>Now</b></button></a> <a href="#a"><span role="button">Subscribe</span></a>
          <p style="width:90px">Read the <a id="wrapped" href="#w">shipping information page</a></p><div id="host"></div><script>host.attachShadow({ mode: 'open' }).innerHTML = '<a id="inner" href="#s">Returns</a>';</script>`);
        for (const name of ['Ran', 'Order', 'Agree', 'Buy Now', 'Subscribe']) assert.equal(await press(name), 'NotAllowed', name);
        assert.deepEqual([await press('shipping information page'), await press('Returns'), await tab.evaluate(() => window.did)], ['shipping information page', 'returns', ['wrapped', 'inner']]);
      } finally {
        answers['Runtime.evaluate'] = kept;
        await browser.close();
      }
    }));

    // A login's page, while the person signs in, posts where it needs to (a captcha, its own API): not a site to only look at.
    it('leaves a sign-in page’s own writes as they were, unless the person let the journey visit that site', async (t) => {
      const LOGIN = 'https://tenant.auth0.com';
      const posts = {};
      for (const goes of [false, true]) {
        await journey(async ({ command, driver }) => {
          await move(`${LOGIN}/login`);
          await command('takeover');
          fire('Page.frameNavigated', { frame: { id: 'main', loaderId: 'login', url: `${LOGIN}/login` } });
          await settle(5);
          const post = async () => [await write(`${LOGIN}/u/login`, 'XHR', { from: LOGIN }), await write('https://captcha.example/check', 'XHR', { from: LOGIN })];
          posts[goes] = await post();
          if (!goes) return;
          driver.walk.allowed.push(LOGIN);
          posts.visited = (await post())[1];
        }, { goes, agent: false })(t);
      }
      assert.deepEqual(posts, { false: [['Fetch.continueRequest'], ['Fetch.continueRequest']], true: posts.false, visited: ['Fetch.failRequest'] });
    });

    // The rules for the new site take a moment after the Yes: the tab may be the person's by then.
    it('goes nowhere on a Yes when the person pauses or takes the tab before it left', journey(async (kit) => {
      const { ops, command, reopen } = kit;
      const dnr = chrome.declarativeNetRequest;
      const { updateSessionRules } = dnr;
      try {
        for (const stop of ['pause', 'takeover']) {
          for (const tab of ['new', 'same']) {
            await reopen({ allow: [SITE], free: true, goes: true });
            await ops.mouse(click);
            const at = sent.length;
            if (tab === 'new') fire('Page.windowOpen', { url: 'https://docs.example/a', windowName: '', windowFeatures: [], userGesture: true });
            else fire('Fetch.requestPaused', { requestId: `late-${stop}`, resourceType: 'Document', frameId: 'main', request: { method: 'GET', url: 'https://docs.example/a' } });
            await settle(5);
            dnr.updateSessionRules = async (change) => { await settle(30); return updateSessionRules.call(dnr, change); };
            void command('yes');
            await settle(5);
            void command(stop);
            await settle(120);
            dnr.updateSessionRules = updateSessionRules;
            assert.deepEqual([went(at), fetched(at)], [[], tab === 'new' ? [] : ['Fetch.failRequest']], `${stop}, ${tab} tab`);
          }
        }
      } finally {
        dnr.updateSessionRules = updateSessionRules;
      }
    }));

    it('stays on No or no answer, and refuses that site unasked from then on', journey(async (kit, t) => {
      const { ops, current } = kit;
      const heard = told.length;
      assert.deepEqual(await follow(kit, 'https://ads.example/', 'no'), ['Fetch.failRequest']);
      await ops.mouse(click);
      assert.deepEqual([await move('https://www.ads.example/'), current().ask], [['Fetch.failRequest'], null]);
      await ops.mouse(click);
      t.mock.timers.enable({ apis: ['setTimeout'] });
      const turns = async (n) => { for (let i = 0; i < n; i++) await new Promise(setImmediate); };
      const at = sent.length;
      fire('Fetch.requestPaused', { requestId: 'opened-late', resourceType: 'Document', frameId: 'main', request: { method: 'GET', url: 'https://late.example/' } });
      await turns(20);
      assert.deepEqual([current().ask?.what, fetched(at)], ['late.example', []]);
      t.mock.timers.tick(5 * 60_000);
      await turns(20);
      assert.deepEqual([current().ask, fetched(at)], [null, ['Fetch.failRequest']]);
      assert.deepEqual(goTold(heard).map((m) => m.said ?? 'asking'), ['asking', 'no', 'asking', 'no']);
    }));

    it('asks again when a site it was let onto sends it on to a third', journey(async (kit) => {
      const { command, current } = kit;
      assert.deepEqual(await follow(kit, 'https://out.example/r', 'yes'), ['Fetch.continueRequest']);
      const at = sent.length;
      assert.deepEqual([await move('https://third.example/'), current().ask?.what], [[], 'third.example']);
      await command('no');
      await settle(5);
      assert.deepEqual(fetched(at), ['Fetch.failRequest']);
    }));

    it('asks about a link that opens another site in a new tab, and goes there in its own tab on Yes alone', journey(async (kit) => {
      const { ops, command, current } = kit;
      for (const [url, answer, gone] of [['https://docs.example/a', 'yes', ['https://docs.example/a']], ['https://ads.example/', 'no', []]]) {
        await ops.mouse(click);
        const at = sent.length;
        fire('Page.windowOpen', { url, windowName: '', windowFeatures: [], userGesture: true });
        await settle(5);
        assert.deepEqual([current().ask?.what, went(at)], [new URL(url).host, []]);
        await command(answer);
        await settle(5);
        assert.deepEqual(went(at), gone);
      }
    }));

    // A site it was let onto can also be a frame of the first site's page (a payment box): it stays out of reach there.
    it('types nothing into a frame of a site it was let onto, back on the first site', journey(async (kit) => {
      const { ops } = kit;
      assert.deepEqual(await follow(kit, 'https://pay.example/', 'yes'), ['Fetch.continueRequest']);
      const kept = { ...answers };
      answers['Runtime.evaluate'] = (params) => (params.returnByValue === false ? { result: { objectId: 'focus-1' } } : kept['Runtime.evaluate'](params));
      answers['DOM.describeNode'] = (params) => (params.objectId ? { node: { nodeName: 'IFRAME', frameId: 'pay' } } : kept['DOM.describeNode'](params));
      answers['Page.getFrameTree'] = () => ({ frameTree: { frame: { id: 'main', loaderId: 'home', url: `${SITE}/` }, childFrames: [{ frame: { id: 'pay', url: 'https://pay.example/card' } }] } });
      try {
        const at = sent.length;
        await assert.rejects(ops.keyboard({ action: 'type', text: '4242' }), { name: 'NotAllowed' });
        assert.deepEqual(sent.slice(at).filter((m) => m.startsWith('Input.')), []);
      } finally {
        Object.assign(answers, kept);
      }
    }));

    it('asks nothing of this machine, or of a site the page goes to by itself', journey(async (kit) => {
      const { ops, current } = kit;
      const here = ['192.168.1.1', 'localhost.', '0.0.0.0', '[::]', '[::ffff:127.0.0.1]', '[::ffff:192.168.1.1]', '100.64.0.1', '100.127.255.254', '[fe80::1]', '[febf::1]', '[fc00::1]', '[fdff::1]', '192.168.1.1.', 'printer.local', 'myapp.test', 'nas.lan', 'wiki.internal', 'wiki.internal.', 'router'];
      for (const [url, clicked] of [...here.map((host) => [`http://${host}:8080/`, true]), ['https://app.impeccable.style/app', true], ['https://timer.example/', false]]) {
        if (clicked) await ops.mouse(click); else kit.driver.walk.lastInputAt = Date.now() - 11_000;
        assert.deepEqual([await move(url), current().ask], [['Fetch.failRequest'], null], url);
      }
      // A public address or name is still one to ask about, whatever it looks like.
      for (const host of ['100.128.0.1', '127.0.0.1.nip.io', 'internal.example', '[2606:4700::1111]']) assert.deepEqual(await follow(kit, `http://${host}/`, 'no'), ['Fetch.failRequest'], host);
    }));

    // An older server never says `goes`: its journey ends at the edge of its site, as it always did.
    it('asks nothing when the server didn’t say it may: another site is refused, in this tab or a new one', journey(async (kit) => {
      const { ops, current } = kit;
      const heard = told.length;
      await ops.mouse(click);
      assert.deepEqual([await move('https://pay.example/'), current().ask], [['Fetch.failRequest'], null]);
      await ops.mouse(click);
      const at = sent.length;
      fire('Page.windowOpen', { url: 'https://pay.example/', windowName: '', windowFeatures: [], userGesture: true });
      await settle(5);
      assert.deepEqual([current().ask, went(at), goTold(heard)], [null, [], []]);
    }, { goes: false }));
  });

  // On a free walk nothing holds a write, so a submit the server did not mark (a click, Enter or Space) is
  // asked here first, and the server told so its clock stops; a search, a GET form and a plain link are not.
  it('asks before a submit the server did not mark on a free walk, never before a search or a GET form', async () => {
    const { ops, rearm, dispatch, command, current } = await walked();
    page.seen = {};
    const node = (tag, text, attrs = {}, parent = null, control = true) => {
      const n = {
        nodeType: 1, tagName: tag.toUpperCase(), localName: tag.toLowerCase(), innerText: text, textContent: text, parentElement: parent,
        getAttribute: (a) => attrs[a] ?? null, getRootNode: () => ({}),
        querySelector: (sel) => (sel === 'input[type="search"]' && attrs.searches ? {} : null),
        closest: (sel) => { for (let e = n; e; e = e.parentElement) if (sel === 'form' ? e.tagName === 'FORM' : e.control) return e; return null; },
        control: control && tag !== 'form',
      };
      return n;
    };
    const post = node('form', '', { method: 'post' });
    const search = node('form', '', { role: 'search' });
    const filter = node('form', '', { method: 'get' });
    // 7: a "Pay now" inside a closed shadow root, which Chrome's hit test reaches and the page's elementFromPoint doesn't;
    // 9: a light-DOM custom element, harmless (cross-model read: no longer asked about for its name alone).
    // Inside a shadow root: its first node's parent is null, its root's host the component (cross-model read).
    const shadowed = (inner, host) => Object.assign(inner, { parentElement: null, getRootNode: () => ({ host }) });
    const payButton = node('button', 'Pay now', {}, post);
    const icon = node('my-icon', '', {}, payButton, false);
    // A list with an Edit and a Delete on every row: Calathea's Delete at 11, Pothos's at 16.
    const actions = (item) => node('div', 'Edit Delete', {}, node('li', `${item}\nEdit Delete`, {}, null, false), false);
    const deleteButton = node('button', 'Delete', { type: 'button' }, actions('Calathea\n$12'));
    const pothosDelete = node('button', 'Delete', { type: 'button' }, actions('Pothos\n$9'));
    const field = node('x-field', '', {}, post, false);
    const darkMode = node('x-switch', '', { role: 'switch', 'aria-label': 'Dark mode' }, null, false);
    const at = { 13: shadowed(node('button', '', { type: 'button' }), darkMode), 10: shadowed(node('svg', '', {}, null, false), icon), 11: { nodeType: 3, parentElement: deleteButton }, 12: shadowed(node('button', 'Go', { type: 'submit' }), field),
      1: node('button', 'Add to basket', { type: 'button' }), 2: node('button', 'Go', {}, search), 3: node('button', 'Filter', {}, filter), 4: node('a', 'Order history', { href: '/orders' }), 5: node('button', 'Place order', {}, post), 6: node('iframe', '', {}, null, false), 7: node('button', 'Pay now', {}, post), 9: node('app-card', 'Details', {}, null, false),
      16: pothosDelete, 14: node('button', 'Pay', { 'aria-label': `pay ${'and confirm '.repeat(40)}` }, post), 15: node('button', 'Place\norder', { title: 'Place\norder\tnow' }, post) };
    const dom = vm.createContext({ document: { elementFromPoint: (x) => (x === 7 ? node('div', '', {}, null, false) : at[x] ?? null), activeElement: null } });
    const was = answers['Runtime.evaluate'];
    // A key is read from the deepest node focus is on (`focusedControl`), each node its own id.
    const focusIds = new Map();
    answers['Runtime.evaluate'] = (params) => {
      if (params.returnByValue !== false || !/document\.activeElement/.test(params.expression)) return was(params);
      const el = vm.runInContext(params.expression, dom);
      if (!el) return { result: { type: 'object', subtype: 'null', value: null } };
      if (!focusIds.has(el)) focusIds.set(el, 1000 + focusIds.size);
      return { result: { objectId: `f${focusIds.get(el)}` } };
    };
    const focused = (objectId) => [...focusIds].find(([, id]) => `f${id}` === objectId)?.[0];
    // A click is read from the node Chrome hits (`clickedControl`): a hit Chrome can't answer (8) is asked about.
    const kept = { hit: answers['DOM.getNodeForLocation'], resolve: answers['DOM.resolveNode'], call: answers['Runtime.callFunctionOn'], describe: answers['DOM.describeNode'] };
    answers['DOM.getNodeForLocation'] = ({ x }) => { if (x === 8) throw new Error('No node found'); return { backendNodeId: x, frameId: 'main' }; };
    answers['DOM.resolveNode'] = ({ backendNodeId }) => ({ object: { objectId: `n${backendNodeId}` } });
    answers['DOM.describeNode'] = ({ objectId }) => ({ node: { nodeName: 'BUTTON', backendNodeId: Number(String(objectId).slice(1)) || undefined } });
    answers['Runtime.callFunctionOn'] = ({ objectId, functionDeclaration }) => {
      dom.hit = objectId.startsWith('f') ? focused(objectId) : at[Number(objectId.slice(1))];
      return { result: { value: vm.runInContext(`(${functionDeclaration}).call(hit)`, dom) } };
    };
    const reopen = async (free) => {
      await ops.close();
      rearm();
      dispatch({ type: 'handoff', handoff: { persona: { name: 'Mira', role: '' }, errand: { name: '', goal: 'Look around.', doneWhen: [] }, site: SITE } });
      await ops.open({ url: `${SITE}/`, name: 'Mira', ...(free ? { free } : {}) });
      await settle(5);
    };
    const pressed = (from) => sent.slice(from).filter((m) => m === 'Input.dispatchMouseEvent' || m === 'Input.dispatchKeyEvent').length;
    /** Does the deed and answers any question it puts with `answer`: what was asked, and whether it was done. */
    let shown = null;
    const tried = async (op, req, answer = 'no') => {
      const from = sent.length;
      const heard = told.length;
      const deed = ops[op](req).then(() => true, (err) => err.name);
      await settle(20);
      const asked = current().ask;
      shown = asked?.what ?? null;
      if (asked) await command(answer);
      return { asked: asked ? [asked.kind, asked.what.includes('"')] : null, told: told.slice(heard).filter((m) => m.event === 'asking').map((m) => [m.kind, m.what === asked?.what, typeof m.q === 'string']), done: await deed, pressed: pressed(from) > 0 };
    };
    const NOT_ASKED = { asked: null, told: [], done: true, pressed: true };
    try {
      await reopen(true);
      assert.deepEqual(await tried('mouse', { action: 'click', x: 1, y: 1 }), { asked: ['send', true], told: [['send', true, true]], done: 'Declined', pressed: false }, 'a basket add, No');
      assert.deepEqual(await tried('mouse', { action: 'click', x: 5, y: 1 }, 'yes'), { asked: ['send', true], told: [['send', true, true]], done: true, pressed: true }, 'a form post, Yes');
      // The Yes opened the deed's writes; the server closes them as it settles.
      await ops.writes({ open: false });
      // A press that opens a native dialog as it is let go (a "Click for JS Confirm"): a confirm is accepted only for the
      // press the person said Yes to, and only as that press is sent (not as the pointer moves to it), never for one
      // opened writes alone let through; a prompt never; an alert has only OK. Each is told. So is a key's, in a form that posts.
      const keptPress = answers['Input.dispatchMouseEvent'];
      const keptKey = answers['Input.dispatchKeyEvent'];
      for (const [label, req, answer, type, accepted, open, on = 'mouseReleased'] of [
        ['a confirm from a press the person said Yes to', { action: 'click', x: 5, y: 1 }, 'yes', 'confirm', true, false],
        ['a confirm as the pointer moves to a press the person said Yes to', { action: 'click', x: 5, y: 1 }, 'yes', 'confirm', false, false, 'mouseMoved'],
        ['a prompt from a press the person said Yes to', { action: 'click', x: 5, y: 1 }, 'yes', 'prompt', false, false],
        ['a confirm from a press nobody was asked about', { action: 'click', x: 4, y: 1 }, 'no', 'confirm', false, false],
        ['a confirm from a press in writes the server opened', { action: 'click', x: 4, y: 1 }, 'no', 'confirm', false, true],
        ['an alert from a press nobody was asked about', { action: 'click', x: 4, y: 1 }, 'no', 'alert', true, false],
        ['a confirm from an Enter the person said Yes to', { action: 'press', key: 'Enter' }, 'yes', 'confirm', true, false, 'keyDown'],
        ['a confirm from a typed newline the person said Yes to', { action: 'type', text: '\n' }, 'yes', 'confirm', true, false, 'keyDown'],
      ]) {
        if (open) await ops.writes({ open: true });
        dom.document.activeElement = node('input', '', { type: 'email', 'aria-label': 'Email' }, post);
        const dialog = (p) => { if (p.type === on) fire('Page.javascriptDialogOpening', { type, message: 'Sure?' }); return {}; };
        answers['Input.dispatchMouseEvent'] = dialog;
        answers['Input.dispatchKeyEvent'] = dialog;
        const from = sent.length;
        const heard = told.length;
        try {
          const { done } = await tried(req.action === 'click' ? 'mouse' : 'keyboard', req, answer);
          const handled = sent.slice(from).flatMap((m, i) => (m === 'Page.handleJavaScriptDialog' ? [args[from + i].accept] : []));
          const said = told.slice(heard).filter((m) => m.event === 'dialog').map((m) => ({ type: m.type, accepted: m.accepted }));
          assert.deepEqual({ done, handled, said }, { done: true, handled: [accepted], said: [{ type, accepted }] }, label);
        } finally {
          answers['Input.dispatchMouseEvent'] = keptPress;
          answers['Input.dispatchKeyEvent'] = keptKey;
          await ops.writes({ open: false });
        }
      }
      for (const [label, op, req] of [['a search', 'mouse', { action: 'click', x: 2, y: 1 }], ['a GET form', 'mouse', { action: 'click', x: 3, y: 1 }], ['a plain link', 'mouse', { action: 'click', x: 4, y: 1 }]]) assert.deepEqual(await tried(op, req), NOT_ASKED, label);
      dom.document.activeElement = node('input', '', { type: 'search', 'aria-label': 'Search' }, search);
      assert.deepEqual(await tried('keyboard', { action: 'press', key: 'Enter' }), NOT_ASKED, 'Enter in a search');
      dom.document.activeElement = node('input', '', { type: 'email', 'aria-label': 'Email' }, post);
      assert.deepEqual((await tried('keyboard', { action: 'press', key: 'Enter' })).asked, ['send', true], 'Enter in a form that posts');
      // A key reaches the control inside a shadow root or a same-site frame, not their host.
      dom.document.activeElement = Object.assign(node('div', 'Settings', {}, null, false), { shadowRoot: { activeElement: node('button', 'Delete account', { type: 'button' }) } });
      assert.deepEqual((await tried('keyboard', { action: 'press', key: 'Space' })).asked, ['send', true], 'Space on a delete in a shadow root');
      dom.document.activeElement = Object.assign(node('iframe', '', {}, null, false), { contentDocument: { activeElement: node('button', 'Pay now', {}, post) } });
      assert.deepEqual((await tried('keyboard', { action: 'press', key: 'Enter' })).asked, ['send', true], 'Enter on a pay in a same-site frame');
      // What it can't read is asked about plainly, never taken for harmless (cross-model floor read on #1948): a frame under
      // the pointer, a custom element whose inside is closed, a page it couldn't look at, focus in another site's frame.
      assert.deepEqual((await tried('mouse', { action: 'click', x: 6, y: 1 })).asked, ['send', false], 'a press on a frame');
      assert.deepEqual((await tried('mouse', { action: 'click', x: 7, y: 1 })).asked, ['send', true], 'a "Pay now" inside a closed shadow root, by name');
      assert.deepEqual((await tried('mouse', { action: 'click', x: 8, y: 1 })).asked, ['send', false], 'a point Chrome couldn’t hit-test');
      assert.deepEqual(await tried('mouse', { action: 'click', x: 9, y: 1 }), NOT_ASKED, 'a light-DOM custom element, harmless');
      // The question the server keeps is one line of at most 300 characters: a long or broken label is cut once, and the
      // panel shows what the server is told.
      for (const [x, label] of [[14, 'a long label'], [15, 'a label with line breaks']]) {
        assert.deepEqual((await tried('mouse', { action: 'click', x, y: 1 })).told, [['send', true, true]], label);
        assert.ok(shown.length <= 300 && !/[\u0000-\u001f\u007f-\u009f\u2028\u2029]/.test(shown), label);
      }
      // A press inside a shadow root is the press of the control around it, crossing to the host (cross-model read).
      assert.deepEqual((await tried('mouse', { action: 'click', x: 10, y: 1 })).asked, ['send', true], 'an icon in a component, in a "Pay now"');
      assert.deepEqual((await tried('mouse', { action: 'click', x: 11, y: 1 })).asked, ['send', true], 'the text of a "Delete"');
      // The item the server says the persona clicked for follows the label, in the panel and in what the server is told;
      // one that says no more than the label, or none, leaves today's question; a long one stays on one line, cut.
      for (const [item, question] of [['Delete next to\nCalathea', 'Submit "delete" (Delete next to Calathea)'], ['DELETE', 'Submit "delete"'], [undefined, 'Submit "delete"']]) {
        assert.deepEqual((await tried('mouse', { action: 'click', x: 11, y: 1, ...(item ? { item } : {}) })).told, [['send', true, true]], question);
        assert.equal(shown, question);
      }
      assert.deepEqual((await tried('mouse', { action: 'click', x: 11, y: 1, item: `Delete\u2028${'the Calathea '.repeat(40)}` })).asked, ['send', true], 'a long item');
      assert.ok(shown.startsWith('Submit "delete" (Delete the Calathea') && shown.endsWith('…)') && shown.length <= 200 && !/[\u0000-\u001f\u2028\u2029]/.test(shown), shown);
      // The item is held up against the row the press lands in: another row's Delete is never asked about, nor pressed.
      assert.deepEqual(await tried('mouse', { action: 'click', x: 16, y: 1, item: 'Delete next to Calathea' }, 'yes'), { asked: null, told: [], done: 'NotAllowed', pressed: false }, 'another row’s Delete');
      assert.deepEqual(await tried('mouse', { action: 'click', x: 11, y: 1, item: 'Delete next to Calathea' }, 'yes'), { asked: ['send', true], told: [['send', true, true]], done: true, pressed: true }, 'its own row, Yes');
      await ops.writes({ open: false });
      // A target with words its row doesn't show is asked about by the button alone; one that only points is too.
      for (const [x, item] of [[11, 'Delete the Calathea plant'], [5, 'Place order at the bottom of the page']]) {
        assert.deepEqual((await tried('mouse', { action: 'click', x, y: 1, item })).told, [['send', true, true]], item);
        assert.equal(shown, x === 11 ? 'Submit "delete"' : 'Submit "place order"', item);
      }
      // Read again right before a Yes presses: a list that moved while the person decided puts another row under the
      // press, which is held, and the writes the Yes opened close with it, so the next submit is asked again.
      // So for a click the server armed.
      for (const [label, req] of [['the extension’s question', { item: 'Delete next to Calathea' }], ['the server’s question', { ask: { kind: 'delete', what: 'Submit "delete"' } }]]) {
        const from = sent.length;
        const deed = ops.mouse({ action: 'click', x: 11, y: 1, ...req }).then(() => true, (err) => err.name);
        await settle(20);
        assert.ok(current().ask, label);
        const calathea = at[11];
        at[11] = pothosDelete;
        try {
          await command('yes');
          assert.deepEqual({ done: await deed, pressed: pressed(from) > 0 }, { done: 'NotAllowed', pressed: false }, label);
        } finally {
          at[11] = calathea;
        }
        assert.deepEqual((await tried('mouse', { action: 'click', x: 1, y: 1 })).asked, ['send', true], `${label}: asked again`);
      }
      // A click the server asks about is held up against its item too, before its question is put: another row's Delete
      // is held, never asked about; its own row is asked and pressed; with no item (an older server) it is asked as
      // before. A pay the server marked is held by its mark, though the button's own words say no pay.
      const marked = (kind) => ({ ask: { kind, what: 'Remove Calathea' } });
      assert.deepEqual(await tried('mouse', { action: 'click', x: 16, y: 1, item: 'Delete next to Calathea', ...marked('delete') }, 'yes'), { asked: null, told: [], done: 'NotAllowed', pressed: false }, 'the server’s question, another row');
      assert.deepEqual(await tried('mouse', { action: 'click', x: 11, y: 1, item: 'Delete next to Calathea', ...marked('delete') }, 'yes'), { asked: ['delete', false], told: [], done: true, pressed: true }, 'the server’s question, its own row');
      await ops.writes({ open: false });
      assert.deepEqual(await tried('mouse', { action: 'click', x: 16, y: 1, ...marked('delete') }), { asked: ['delete', false], told: [], done: 'Declined', pressed: false }, 'the server’s question, no item');
      assert.deepEqual(await tried('mouse', { action: 'click', x: 1, y: 1, item: 'Add the Pothos to basket', ...marked('pay') }, 'yes'), { asked: null, told: [], done: 'NotAllowed', pressed: false }, 'the server’s pay, by its mark');
      // A button named past the 40 characters `submitsAt` reads, in no row that can be told: its own words say what it
      // is, so the server's question is put. Words that are in neither its name nor a row still hold it, and so does a
      // clickable box that is no button, whose words can be many rows'.
      const long = 'Delete all the finished to-dos from our shared family list';
      for (const [label, x, made, item, held] of [
        ['its own long name', 30, node('button', long, { type: 'button' }), long, false],
        ['a long aria-label', 31, node('div', '×', { role: 'button', 'aria-label': long }), long, false],
        ['an icon in it', 34, node('svg', '', { role: 'img' }, node('button', long, { type: 'button' }), false), long, false],
        ['another item than the long name says', 32, node('button', long, { type: 'button' }), 'Delete Calathea', true],
        ['a clickable box, no button', 33, node('div', `Calathea Delete Pothos Delete ${long}`, { onclick: '' }), 'Delete Calathea', true],
      ]) {
        at[x] = made;
        assert.deepEqual(await tried('mouse', { action: 'click', x, y: 1, item, ...marked('delete') }, 'yes'), held ? { asked: null, told: [], done: 'NotAllowed', pressed: false } : { asked: ['delete', false], told: [], done: true, pressed: true }, label);
      }
      await ops.writes({ open: false });
      // So does the extension's own question, for a button whose short label says less than its long text.
      at[35] = node('button', long, { type: 'button', 'aria-label': 'Delete' });
      assert.deepEqual((await tried('mouse', { action: 'click', x: 35, y: 1, item: long })).asked, ['send', true], 'a short label on a long text');
      assert.equal((await tried('mouse', { action: 'click', x: 35, y: 1, item: 'Delete Calathea' })).done, 'NotAllowed', 'a short label on a long text, another item');
      /** Starts the deed, lets `change` move the page once it is asked, says Yes: whether it was done, and pressed. */
      const yesAfter = async (op, req, change) => {
        const from = sent.length;
        const deed = ops[op](req).then(() => true, (err) => err.name);
        await settle(20);
        assert.ok(current().ask, JSON.stringify(req));
        const undo = change();
        try {
          await command('yes');
          return { done: await deed, pressed: pressed(from) > 0 };
        } finally {
          undo?.();
          await ops.writes({ open: false });
        }
      };
      const HELD = { done: 'NotAllowed', pressed: false };
      const DONE = { done: true, pressed: true };
      // Enter or Space reads the row of the control focus is on, as a click reads the one it hits: the item is named, or
      // another row's Delete held; and again right before the Yes presses, so focus moved meanwhile is held.
      dom.document.activeElement = deleteButton;
      assert.deepEqual((await tried('keyboard', { action: 'press', key: 'Space', item: 'Delete next to Calathea' })).told, [['send', true, true]], 'Space, its own row');
      assert.equal(shown, 'Submit "delete" (Delete next to Calathea)');
      assert.deepEqual(await tried('keyboard', { action: 'press', key: 'Enter', item: 'Delete next to Pothos' }, 'yes'), { asked: null, told: [], done: 'NotAllowed', pressed: false }, 'Enter on another row’s Delete');
      for (const [label, req] of [['the extension’s question', { item: 'Delete next to Calathea' }], ['the server’s question', { ask: { kind: 'delete', what: 'Submit "delete"' } }]]) {
        dom.document.activeElement = deleteButton;
        assert.deepEqual(await yesAfter('keyboard', { action: 'press', key: 'Space', ...req }, () => { dom.document.activeElement = pothosDelete; }), HELD, `focus moved to another row: ${label}`);
        dom.document.activeElement = deleteButton;
        assert.deepEqual(await yesAfter('keyboard', { action: 'press', key: 'Space', ...req }, () => undefined), DONE, `focus stayed: ${label}`);
      }
      // Enter in a form that posts, focus moved to a like field in another form: a row that can't be told is held to the node.
      const email = () => node('input', '', { type: 'email', 'aria-label': 'Email' }, post);
      dom.document.activeElement = email();
      assert.deepEqual(await yesAfter('keyboard', { action: 'press', key: 'Enter' }, () => { dom.document.activeElement = email(); }), HELD, 'Enter, focus moved to another form');
      assert.deepEqual(await yesAfter('keyboard', { action: 'type', text: 'a@b.c\n' }, () => undefined), DONE, 'a typed new line, focus stayed');
      // Two like buttons in one box tell no row: a click is held to the very node it was asked about.
      const box = node('div', 'Delete Delete', {}, null, false);
      at[17] = node('button', 'Delete', { type: 'button' }, box);
      at[18] = node('button', 'Delete', { type: 'button' }, box);
      box.querySelectorAll = () => [at[17], at[18]];
      const hits = answers['DOM.getNodeForLocation'];
      const hitAs = (from, to) => () => { answers['DOM.getNodeForLocation'] = (p) => (p.x === from ? { backendNodeId: to, frameId: 'main' } : hits(p)); return () => { answers['DOM.getNodeForLocation'] = hits; }; };
      assert.deepEqual(await yesAfter('mouse', { action: 'click', x: 17, y: 1 }, hitAs(17, 18)), HELD, 'the other like button in a box');
      assert.deepEqual(await yesAfter('mouse', { action: 'click', x: 17, y: 1 }, () => undefined), DONE, 'the same button in a box');
      // A long name in no row, asked by the server: the same node renamed after the Yes is another item.
      const longDelete = { action: 'click', x: 30, y: 1, item: long, ...marked('delete') };
      assert.deepEqual(await yesAfter('mouse', longDelete, () => undefined), DONE, 'the same long name');
      assert.deepEqual(await yesAfter('mouse', longDelete, () => { at[30].innerText = at[30].textContent = 'Delete all the finished to-dos from the list you share with work'; }), HELD, 'another long name');
      // So is one whose short label stays while its long text changes: `said` alone can't tell.
      at[35].innerText = at[35].textContent = long;
      const shortLabel = { action: 'click', x: 35, y: 1, item: long };
      assert.deepEqual(await yesAfter('mouse', shortLabel, () => undefined), DONE, 'the same long text under a short label');
      assert.deepEqual(await yesAfter('mouse', shortLabel, () => { at[35].innerText = at[35].textContent = 'Delete all the finished to-dos from the list you share with work'; }), HELD, 'another long text under the same short label');
      // A row whose relative times and counts move by themselves is the same row on the same node; another node whose row
      // differs only there is another item, and so is the same node whose clock time, duration or bare number changed.
      const fern = (when) => node('li', `Fern\nwatered ${when}\n5 likes\nEdit Delete`, {}, null, false);
      const fernRow = fern('3 min ago');
      at[19] = node('button', 'Delete', { type: 'button' }, node('div', 'Edit Delete', {}, fernRow, false));
      at[20] = node('button', 'Delete', { type: 'button' }, node('div', 'Edit Delete', {}, fern('9 min ago'), false));
      const says = (text) => () => { Object.assign(fernRow, { innerText: text, textContent: text }); };
      const tick = says('Fern\nwatered 4 min ago\n6 likes\nEdit Delete');
      assert.deepEqual(await yesAfter('mouse', { action: 'click', x: 19, y: 1, item: 'Delete next to Fern' }, tick), DONE, 'a time and a count ticked');
      assert.deepEqual(await yesAfter('mouse', { action: 'click', x: 19, y: 1, item: 'Delete next to Fern' }, hitAs(19, 20)), HELD, 'another Fern, its time apart');
      for (const [from, to] of [['watered 4 min ago', 'sold out'], ['10:30', '11:00'], ['3 days', '7 days'], ['report (1).pdf', 'report (2).pdf'], ['today', 'yesterday']]) {
        says(`Fern\n${from}\nEdit Delete`)();
        assert.deepEqual(await yesAfter('mouse', { action: 'click', x: 19, y: 1 }, says(`Fern\n${to}\nEdit Delete`)), HELD, `${from} to ${to}`);
      }
      assert.deepEqual((await tried('mouse', { action: 'click', x: 12, y: 1 })).asked, ['send', true], 'a submit in a component, in a form that posts');
      // A plain button inside a component that is a switch presses the switch (cross-model read).
      assert.deepEqual((await tried('mouse', { action: 'click', x: 13, y: 1 })).asked?.[0], 'send', 'a button inside a switch component');
      dom.document.activeElement = Object.defineProperty(node('iframe', '', {}, null, false), 'contentDocument', { get() { throw new Error('cross-origin'); } });
      assert.deepEqual((await tried('keyboard', { action: 'press', key: 'Enter' })).asked, ['send', false], 'Enter into another site’s frame');
      dom.document.activeElement = Object.assign(node('div', 'Delete account', {}, null, false), { shadowRoot: { activeElement: node('button', 'Show more', { type: 'button' }) } });
      assert.deepEqual(await tried('keyboard', { action: 'press', key: 'Enter' }), NOT_ASKED, 'a harmless button in a shadow root');
      assert.deepEqual(await tried('mouse', { action: 'click', x: 1, y: 1, ask: { kind: 'send', what: 'Add the lamp' } }, 'yes'), { asked: ['send', false], told: [], done: true, pressed: true }, 'the server’s own ask, unannounced');
      await ops.writes({ open: false });
      await ops.writes({ open: true });
      assert.deepEqual(await tried('mouse', { action: 'click', x: 1, y: 1 }), NOT_ASKED, 'a deed the server opened writes for');
      await reopen(undefined);
      assert.deepEqual(await tried('mouse', { action: 'click', x: 1, y: 1 }), NOT_ASKED, 'an older server: held, never asked');
    } finally {
      answers['Runtime.evaluate'] = was;
      Object.assign(answers, { 'DOM.getNodeForLocation': kept.hit, 'DOM.resolveNode': kept.resolve, 'Runtime.callFunctionOn': kept.call, 'DOM.describeNode': kept.describe });
      await reopen(undefined);
    }
  });

  // The badge sits over the page's corner, where a shop's toast put its "Go to shopping bag": the walk found that button
  // covered by the badge, twice, and a press there would have landed on Stop.
  it('hides the badge while it presses or looks at a point, and only then', async () => {
    const { ops, rearm, dispatch } = await walked();
    const badgeIn = async () => { fire('Runtime.executionContextCreated', { context: { id: 77, name: 'impeccable-walk-badge', auxData: { frameId: 'main' } } }); await settle(5); };
    const seenSince = (at) => args.slice(at).flatMap((p, i) => {
      if (sent[at + i] === 'Input.dispatchMouseEvent') return [p.type];
      if (sent[at + i] === 'Runtime.callFunctionOn' && p.functionDeclaration?.includes('submitsAt')) return ['submitsAt'];
      if (sent[at + i] !== 'Runtime.evaluate') return [];
      if (p.contextId === 77) return /veil\((true|false)\)/.test(p.expression) ? [p.expression.includes('veil(true)') ? 'hide' : 'show'] : [];
      if (p.expression.includes('submitsAt')) return ['submitsAt'];
      return p.contextId === worlds['impeccable-walk-read'] ? [p.expression.includes('clickByText') ? 'clickByText' : 'read'] : [];
    });
    await badgeIn();
    let at = sent.length;
    await ops.mouse({ action: 'click', x: 700, y: 560 });
    await ops.evaluate({ helper: 'clickByText', args: ['Go to shopping bag', { locateOnly: true }] });
    await ops.evaluate({ helper: 'pageAddress', args: [] });
    assert.deepEqual(seenSince(at), ['hide', 'mouseMoved', 'mousePressed', 'mouseReleased', 'show', 'hide', 'clickByText', 'show', 'read']);
    // On a free walk the press is first looked at for a submit: there too, or a "Place order" under the badge goes unasked.
    const reopen = async (free) => {
      await ops.close();
      rearm();
      dispatch({ type: 'handoff', handoff: { persona: { name: 'Mira', role: '' }, errand: { name: '', goal: 'Look around.', doneWhen: [] }, site: SITE } });
      await ops.open({ url: `${SITE}/`, name: 'Mira', ...(free ? { free } : {}) });
      await settle(5);
    };
    try {
      await reopen(true);
      await badgeIn();
      at = sent.length;
      await ops.mouse({ action: 'click', x: 700, y: 560 });
      assert.deepEqual(seenSince(at), ['hide', 'submitsAt', 'show', 'hide', 'mouseMoved', 'mousePressed', 'mouseReleased', 'show']);
    } finally {
      await reopen(undefined);
    }
  });

  it('never queues an open: refused while paused, so a close before Continue leaves writes held', async () => {
    const { ops, command } = await walked();
    page.seen = {};
    await ops.writes({ open: false });
    assert.equal(await command('pause'), true);
    await assert.rejects(ops.writes({ open: true }), { name: 'Paused' });
    assert.deepEqual(await ops.writes({ open: false }), {});
    assert.equal(await command('resume'), true);
    assert.deepEqual(await answeredAs('POST', `${SITE}/api/todos`), ['Fetch.fulfillRequest']);
  });

  it('holds writes through a plain pause, lets the person’s out once they take over, and holds them again once handed back', async () => {
    const { ops, command, current } = await walked();
    page.seen = {};
    await ops.writes({ open: true });
    assert.equal(await command('pause'), true);
    assert.deepEqual(await answeredAs('POST', `${SITE}/api/todos`), ['Fetch.fulfillRequest'], 'paused: the server’s writes closed with it');
    assert.equal(await command('resume'), true);
    await ops.writes({ open: true });
    assert.equal(await command('takeover'), true);
    assert.deepEqual(await answeredAs('POST', `${SITE}/api/todos`), ['Fetch.continueRequest'], 'the person’s own');
    await assert.rejects(ops.writes({ open: true }), { name: 'TakenOver' });
    assert.deepEqual(await ops.writes({ open: false }), {}, 'a close is done whoever drives');
    assert.equal(await command('handback'), true);
    assert.equal(current().state, 'walking');
    assert.deepEqual(await answeredAs('POST', `${SITE}/api/todos`), ['Fetch.fulfillRequest'], 'held again');
  });

  it('holds what the tab sends at a sign-in pause the page brought on, and lets out only what follows the person’s own press or key', async (t) => {
    t.mock.timers.enable({ apis: ['Date'], now: Date.now() });
    const { command, current, INPUT_WINDOW_MS } = await walked();
    page.seen = {};
    // The walk's own worlds on the page, run as Chrome would: the one that listens for presses tells its binding.
    const bindings = args.filter((a, n) => sent[n] === 'Runtime.addBinding');
    const heard = [];
    for (const { source, worldName } of args.filter((a, n) => sent[n] === 'Page.addScriptToEvaluateOnNewDocument' && a.worldName)) {
      const world = { addEventListener: (type, listener) => heard.push({ type, listener }) };
      for (const { name } of bindings.filter((b) => b.executionContextName === worldName)) world[name] = (payload) => fire('Runtime.bindingCalled', { name, payload, executionContextId: 1 });
      try { vm.runInContext(source, vm.createContext(world)); } catch { /* another world's script, which wants a whole page */ }
    }
    const input = (type, isTrusted) => { for (const one of heard.filter((h) => h.type === type)) one.listener({ type, isTrusted }); };
    const signIn = () => answeredAs('POST', `${SITE}/login`, 'Document');
    // The page moves itself to a sign-in host and writes at once: the pause is the page's doing, the write is not the person's.
    fire('Fetch.requestPaused', { requestId: 'w-signin', resourceType: 'Document', frameId: 'main', request: { method: 'GET', url: 'https://accounts.google.com/signin' } });
    fire('Fetch.requestPaused', { requestId: 'w-with-it', resourceType: 'XHR', frameId: 'main', request: { method: 'POST', url: `${SITE}/api/todos` } });
    await settle(5);
    assert.deepEqual(args.slice(-2).map((a) => a.responseCode ?? a.errorReason), ['Aborted', 409], 'the move refused, the write held');
    // The write held during the pause tells the panel to say how else to sign in (a passkey, a phone): until Continue.
    assert.deepEqual([current().state, current().held, current().withheld], ['paused', 'sign-in', true]);
    // Chrome's network rules say the same as the Fetch hold, row by row: up while it fails a write, down while it lets one go.
    // The walked tab's own hold follows the Fetch hold; the hold beyond the tab (a popup, a worker) never lifts for the
    // person's press, which is theirs in the tab, not a worker's (cross-model read).
    const ruled = () => chrome.declarativeNetRequest.rules.some((rule) => rule.priority === 3 && rule.condition.tabIds);
    const beyond = () => chrome.declarativeNetRequest.rules.some((rule) => rule.priority === 3 && rule.condition.excludedTabIds);
    for (const [label, act, answer] of [
      ['however long the pause shows', () => t.mock.timers.tick(INPUT_WINDOW_MS * 2), 'fail'],
      ['after a press the page dispatched', () => input('pointerdown', false), 'fail'],
      ['after a key the page dispatched', () => input('keydown', false), 'fail'],
      ['just after the person’s own press', () => input('pointerdown', true), 'continue'],
      ['as long after it as the window', () => t.mock.timers.tick(INPUT_WINDOW_MS), 'continue'],
      ['once the window has passed', () => t.mock.timers.tick(1), 'fail'],
      ['just after the person’s own key', () => input('keydown', true), 'continue'],
    ]) {
      act();
      assert.deepEqual(await signIn(), [`Fetch.${answer}Request`], `the sign-in sent ${label}`);
      assert.equal(ruled(), answer === 'fail', `the network rules ${label}`);
      assert.equal(beyond(), true, `held beyond the tab ${label}`);
      // The origin boundary stays up for the whole pause, a page can bring one on (REN-3192): only what the tab's top
      // document sends is let past it, as a sign-in on another site posts to itself. Its frames and workers stay held.
      const framesOut = chrome.declarativeNetRequest.rules.find((rule) => rule.priority === 1 && rule.condition.tabIds);
      assert.deepEqual(framesOut?.condition.excludedInitiatorDomains, ['localhost'], `the boundary up, but for the top document ${label}`);
    }
    assert.deepEqual(await answeredAs('POST', 'https://example.com/collect'), ['Fetch.failRequest'], 'never another site');
    assert.equal(await command('resume'), true);
    input('pointerdown', true);
    assert.deepEqual(await signIn(), ['Fetch.failRequest'], 'walking again: the press is not the person’s word');
    assert.equal(current().withheld, false, 'Continue ends the pause and what it held; a write held walking is not told');
  });

  it('takes no picture of a page it cannot read', async () => {
    const { ops } = await walked();
    page.seen = null;
    const before = sent.length;
    await assert.rejects(ops.screenshot({ format: 'png' }), { name: 'NotAllowed' });
    assert.equal(since(before, 'Page.captureScreenshot'), 0);
    page.seen = {};
  });

  // Focus behind a closed shadow root, or in a frame on another site now, can't be seen from the page: read through
  // Chrome's own DOM, a key goes there only to leave (cross-model floor read on #1948).
  it('types nothing where focus is hidden: behind a closed shadow root, or in a frame on another site', async () => {
    const { ops } = await walked();
    page.seen = {};
    const kept = { evaluate: answers['Runtime.evaluate'], node: answers['DOM.describeNode'], tree: answers['Page.getFrameTree'] };
    let focused = null;
    answers['Runtime.evaluate'] = (params) => (params.returnByValue === false ? { result: { objectId: 'focus-1' } } : kept.evaluate(params));
    answers['DOM.describeNode'] = (params) => (params.objectId ? { node: focused } : kept.node(params));
    answers['Page.getFrameTree'] = () => ({ frameTree: { frame: { id: 'main', loaderId: 'l1', url: 'http://localhost:3000/', securityOrigin: 'http://localhost:3000' }, childFrames: [{ frame: { id: 'pay', url: 'https://pay.example/card' } }, { frame: { id: 'own', url: 'http://localhost:3000/form' } }] } });
    const keys = async (text) => {
      const from = sent.length;
      const done = await ops.keyboard({ action: 'type', text }).then(() => 'typed', (err) => err.name);
      return [done, sent.slice(from).some((m) => m.startsWith('Input.'))];
    };
    try {
      for (const [label, node, outcome] of [
        ['a closed shadow root', { nodeName: 'CARD-FIELD', shadowRoots: [{ shadowRootType: 'closed' }] }, ['NotAllowed', false]],
        ['a frame on another site', { nodeName: 'IFRAME', frameId: 'pay' }, ['NotAllowed', false]],
        ['an open shadow root', { nodeName: 'SEARCH-BOX', shadowRoots: [{ shadowRootType: 'open' }] }, ['typed', true]],
        ['a frame on the walk’s own site', { nodeName: 'IFRAME', frameId: 'own' }, ['typed', true]],
      ]) {
        focused = node;
        assert.deepEqual(await keys('milk'), outcome, label);
      }
      focused = { nodeName: 'CARD-FIELD', shadowRoots: [{ shadowRootType: 'closed' }] };
      assert.equal(await ops.keyboard({ action: 'press', key: 'Tab' }).then(() => 'moved', (err) => err.name), 'moved', 'Tab only leaves it');
      // Behind a same-origin frame: the page script follows focus into it, to a closed shadow root there (cross-model read).
      const host = { localName: 'div', closed: true };
      // The frame itself is the walk's own (`own`, on its site): stopping there would let the keys through.
      const page = vm.createContext({ document: { activeElement: { localName: 'iframe', frameId: 'own', contentDocument: { activeElement: host } } } });
      const objects = new Map();
      answers['Runtime.evaluate'] = (params) => {
        if (params.returnByValue !== false) return kept.evaluate(params);
        const el = vm.runInContext(params.expression, page);
        objects.set('o1', el);
        return { result: { objectId: 'o1' } };
      };
      answers['DOM.describeNode'] = (params) => {
        if (!params.objectId) return kept.node(params);
        const el = objects.get(params.objectId);
        return { node: { nodeName: String(el?.localName ?? '').toUpperCase(), frameId: el?.frameId, shadowRoots: el?.closed ? [{ shadowRootType: 'closed' }] : [] } };
      };
      assert.deepEqual(await keys('4242'), ['NotAllowed', false], 'a closed shadow root inside a same-origin frame');
      // Through a same-origin <object>'s document too, to a frame on another site inside it (cross-model read).
      page.document.activeElement = { localName: 'object', frameId: 'own', contentDocument: { activeElement: { localName: 'iframe', frameId: 'pay' } } };
      assert.deepEqual(await keys('4242'), ['NotAllowed', false], 'a frame on another site inside a same-origin object');
    } finally {
      Object.assign(answers, { 'Runtime.evaluate': kept.evaluate, 'DOM.describeNode': kept.node, 'Page.getFrameTree': kept.tree });
    }
  });

  for (const focus of ['password', 'card', 'code', 'frame']) {
    it(`types nothing when focus is a ${focus} field`, async () => {
      const { ops } = await walked();
      page.seen = { focus };
      const before = sent.length;
      await assert.rejects(ops.keyboard({ action: 'type', text: 'hunter2' }), { name: 'NotAllowed' });
      await assert.rejects(ops.keyboard({ action: 'press', key: 'Enter' }), { name: 'NotAllowed' });
      assert.equal(sent.slice(before).filter((m) => m.startsWith('Input.')).length, 0);
      // Tab, Shift+Tab and Escape only leave it: a screen reader's way out of another site's frame or a code field.
      for (const key of ['Tab', 'Shift+Tab', 'Escape']) await ops.keyboard({ action: 'press', key });
      const keys = args.slice(before).filter((p) => p?.type === 'rawKeyDown').map((p) => [p.key, p.modifiers ?? 0]);
      assert.deepEqual(keys, [['Tab', 0], ['Tab', 8], ['Escape', 0]]);
      page.seen = {};
      const typed = sent.length;
      await ops.keyboard({ action: 'type', text: 'ok' });
      assert.equal(sent.slice(typed).filter((m) => m === 'Input.dispatchKeyEvent').length, 4);
    });
  }

  it('presses not even Tab where it cannot see the focus', async () => {
    const { ops } = await walked();
    page.seen = null;
    const before = sent.length;
    await assert.rejects(ops.keyboard({ action: 'press', key: 'Tab' }), { name: 'NotAllowed' });
    assert.equal(sent.slice(before).filter((m) => m.startsWith('Input.')).length, 0);
    page.seen = {};
  });

  // The op says where, never what. Whatever else it carries, the page gets the plain picture the driver draws.
  it('attaches only the plain picture drawn in code, whatever file, path or address the op names', async () => {
    const { ops } = await walked();
    page.seen = {};
    const fetched = [];
    const given = [];
    const { fetch } = globalThis;
    const { sendCommand } = chrome.debugger;
    globalThis.fetch = async (url) => { fetched.push(String(url)); throw new Error('no network'); };
    chrome.debugger.sendCommand = async (target, method, params) => {
      if (method !== 'Runtime.evaluate' || !params?.expression?.includes('elementFromPoint')) return sendCommand(target, method, params);
      given.push(params.expression);
      return { result: { value: 'picker' } };
    };
    try {
      const named = { file: '/etc/passwd', path: '/Users/me/secret.png', url: 'https://evil.example/x.png', data: 'ZXZpbA==', name: 'evil.exe', type: 'text/html' };
      assert.deepEqual(await ops.upload({ x: 5, y: 6, ...named }), { value: 'picker' });
      assert.deepEqual(fetched, []);
      const [, data, name, type] = given[0].match(/\)\(5,6,"([^"]+)","([^"]+)","([^"]+)"\)$/);
      assert.deepEqual([name, type], ['photo.png', 'image/png']);
      // A PNG any decoder takes: its signature, a 192 by 192 header, and every chunk's checksum right.
      const png = Buffer.from(data, 'base64');
      assert.deepEqual([png.subarray(0, 8).toString('hex'), png.readUInt32BE(16), png.readUInt32BE(20)], ['89504e470d0a1a0a', 192, 192]);
      const chunks = [];
      for (let at = 8; at < png.length; at += 12 + png.readUInt32BE(at)) {
        const length = png.readUInt32BE(at);
        assert.equal(png.readUInt32BE(at + 8 + length), zlib.crc32(png.subarray(at + 4, at + 8 + length)));
        chunks.push([png.toString('latin1', at + 4, at + 8), png.subarray(at + 8, at + 8 + length)]);
      }
      assert.deepEqual(chunks.map(([kind]) => kind), ['IHDR', 'IDAT', 'IEND']);
      assert.equal(zlib.inflateSync(chunks[1][1]).length, 192 * (1 + 192 * 3));
      for (const value of Object.values(named)) assert.ok(!given[0].includes(value), `${value} never reaches the page`);
    } finally {
      globalThis.fetch = fetch;
      chrome.debugger.sendCommand = sendCommand;
    }
  });

  // Dragover bubbles, so a page that cancels it on the document would make any point read as a drop box.
  // The page script runs against a stand-in page whose events go in and back out through the parents, as Chrome's do.
  for (const [cancels, gives] of [['document', 'NotFound'], ['box', 'drop']]) {
    it(`drops the picture only where the box at the point takes it: cancelled on the ${cancels} gives ${gives}`, async () => {
      const { ops } = await walked();
      page.seen = {};
      const node = (up, element = true) => ({
        up, parentElement: element ? up : null, heard: [], closest: () => null,
        addEventListener(type, fn, capture = false) { this.heard.push({ type, fn, capture }); },
        removeEventListener(type, fn, capture = false) { this.heard = this.heard.filter((l) => !(l.type === type && l.fn === fn && l.capture === capture)); },
        dispatchEvent(e) {
          const path = [];
          for (let at = this; at; at = at.up) path.unshift(at);
          const run = (at, capture) => { for (const l of at.heard.filter((h) => h.type === e.type && h.capture === capture)) l.fn(e); };
          for (const at of path.slice(0, -1)) run(at, true);
          run(this, true);
          run(this, false);
          for (const at of path.slice(0, -1).reverse()) run(at, false);
        },
      });
      const document = node(null, false);
      const html = node(document, false);
      document.body = node(html);
      const box = node(document.body);
      const at = node(box);
      document.elementFromPoint = () => at;
      const dropped = [];
      const cancelling = cancels === 'document' ? document : box;
      for (const type of ['dragenter', 'dragover']) cancelling.addEventListener(type, (e) => e.preventDefault());
      cancelling.addEventListener('drop', (e) => { dropped.push(e.type); e.preventDefault(); });
      const stand = {
        document, File, Uint8Array, atob, Event: class {}, HTMLInputElement: class {},
        DataTransfer: class { constructor() { this.items = { add() {} }; } },
        DragEvent: class { constructor(type) { this.type = type; this.defaultPrevented = false; } preventDefault() { this.defaultPrevented = true; } },
      };
      const { fetch } = globalThis;
      const { sendCommand } = chrome.debugger;
      globalThis.fetch = async (url) => new Response(readFileSync(path.join(ROOT, 'extension', String(url).replace('chrome-extension://ext/', ''))));
      chrome.debugger.sendCommand = async (target, method, params) => (String(params?.expression).includes('elementFromPoint') ? { result: { value: vm.runInNewContext(params.expression, stand) } } : sendCommand(target, method, params));
      try {
        const got = await ops.upload({ x: 5, y: 6 }).then((r) => r.value, (err) => err.name);
        assert.deepEqual([got, dropped], [gives, gives === 'drop' ? ['drop'] : []]);
      } finally {
        globalThis.fetch = fetch;
        chrome.debugger.sendCommand = sendCommand;
      }
    });
  }

  // A pause that lands while the upload's world is being made gives the page no picture.
  it('gives no picture when a pause lands while the upload is under way', async () => {
    const { ops, command } = await walked();
    page.seen = {};
    const { fetch } = globalThis;
    globalThis.fetch = async (url) => new Response(readFileSync(path.join(ROOT, 'extension', String(url).replace('chrome-extension://ext/', ''))));
    let release;
    answers['Page.createIsolatedWorld'] = () => new Promise((resolve) => { release = () => resolve({ executionContextId: 9 }); });
    const given = [];
    const { sendCommand } = chrome.debugger;
    chrome.debugger.sendCommand = async (target, method, params) => { if (String(params?.expression).includes('elementFromPoint')) given.push(method); return sendCommand(target, method, params); };
    try {
      const upload = ops.upload({ x: 5, y: 6 });
      for (let turn = 0; turn < 50 && !release; turn++) await settle(1);
      assert.equal(await command('pause'), true);
      release();
      await assert.rejects(upload, { name: 'Paused' });
      assert.deepEqual(given, [], 'nothing reaches the page');
    } finally {
      chrome.debugger.sendCommand = sendCommand;
      answers['Page.createIsolatedWorld'] = () => ({ executionContextId: 9 });
      globalThis.fetch = fetch;
      await command('resume');
    }
  });

  it('lets nothing a pause held reach the tab once Stop is pressed, even while the walk is still letting go', async () => {
    const { ops, command, hooks } = await walked();
    page.seen = {};
    const reached = [];
    const { sendCommand } = chrome.debugger;
    chrome.debugger.sendCommand = async (target, method, params) => {
      if (String(params?.expression).includes('held')) reached.push(method);
      return sendCommand(target, method, params);
    };
    const tidying = async () => { await settle(20); };
    hooks.closing.push(tidying);
    try {
      assert.equal(await command('pause'), true);
      const looked = ops.evaluate({ fn: '() => "held"', args: [] }).then(() => 'done', (err) => err.name);
      await settle(5);
      // What the tab sent meanwhile goes with the Stop: a write to its site held, one off its site refused.
      const { walk } = await import('../extension/walks/driver.js');
      const before = { held: walk.heldWrites ?? 0, refused: walk.refusedWrites ?? 0 };
      await answeredAs('POST', `${SITE}/api/todos`);
      await answeredAs('POST', 'https://elsewhere.example/api');
      assert.equal(await command('stop'), true);
      assert.deepEqual([await looked, reached], ['Stopped', []]);
      assert.deepEqual(told.findLast((m) => m.event === 'stopped').writes, { held: before.held + 1, refused: before.refused + 1 });
    } finally {
      chrome.debugger.sendCommand = sendCommand;
      hooks.closing.splice(hooks.closing.indexOf(tidying), 1);
    }
  });

  // Signing in while paused: Chrome pushes an extension's debugger off a tab that is still open, as `target_closed`,
  // when another extension puts a frame of its own in the page (1Password's "Save login?" on the page a sign-in lands
  // on), and refuses it back until that frame goes. The journey keeps its tab, or the one Chrome swapped in for it;
  // only a tab that is gone ends it.
  // `refusing`: what Chrome refuses while the frame is there: the debugger's attach, or every command once the frame
  // lands after the debugger got back on.
  for (const [label, kept, push, refusing = 'attach'] of [
    ['another extension’s frame pushes the debugger off the open tab', 11, ({ detach }) => detach(11)],
    ['another extension’s frame lets the debugger back on but refuses it the page', 11, ({ detach }) => detach(11), 'command'],
    ['Chrome swaps the tab for another', 12, ({ detach, replaced }) => { replaced(12, 11); detach(11); }],
    ['the tab is closed', null, ({ detach, removed }) => { detach(11); removed(11); }],
  ]) {
    it(`${kept === null ? 'ends' : 'keeps'} a journey paused at a sign-in when ${label}`, async () => {
      const { ops, command, current, rearm, dispatch } = await walked();
      await ops.close();
      rearm();
      dispatch({ type: 'handoff', handoff: { persona: { name: 'Mira', role: '' }, errand: { name: '', goal: 'Look around.', doneWhen: [] }, site: 'http://localhost:3000' } });
      await ops.open({ url: 'http://localhost:3000/', name: 'Mira' });
      assert.equal(await command('pause'), true);
      fire('Page.frameNavigated', { frame: { id: 'main', loaderId: 's1', url: 'http://localhost:3000/people' } });
      const heard = told.length;
      const { attach, sendCommand } = chrome.debugger;
      const { get } = chrome.tabs;
      const armed = [];
      let refused = refusing === 'attach';
      const refusal = () => new Error('Cannot access a chrome-extension:// URL of different extension');
      chrome.debugger.attach = async () => { if (refused && refusing === 'attach') throw refusal(); };
      chrome.debugger.sendCommand = async (target, method, params) => {
        if (refused && refusing === 'command') throw refusal();
        if (method === 'Fetch.enable') armed.push(target.tabId);
        return sendCommand(target, method, params);
      };
      chrome.tabs.get = async (id) => { if (kept === null) throw new Error(`No tab with id: ${id}.`); return get(id); };
      const fireAll = (name, ...args) => { for (const listener of listeners[name] ?? []) listener(...args); };
      try {
        push({ detach: (tabId) => fireAll('detach', { tabId }, 'target_closed'), replaced: (added, gone) => fireAll('replaced', added, gone), removed: (tabId) => fireAll('removed', tabId, {}) });
        await settle(10);
        refused = true;
        if (kept === null) {
          assert.deepEqual([current().state, current().failure?.reason], ['failed', 'tab-closed']);
          assert.deepEqual(told.slice(heard).filter((m) => m.event === 'detached').map((m) => m.reason), ['target_closed']);
          return;
        }
        assert.equal(await command('resume'), false, 'Continue waits while the debugger cannot get back on');
        assert.equal(current().state, 'paused');
        refused = false;
        assert.equal(await command('resume'), true);
        assert.equal(current().state, 'walking');
        assert.deepEqual([...new Set(armed)], [kept], 'the guard is on the tab again before the walk goes on');
        assert.deepEqual(told.slice(heard).filter((m) => m.event === 'detached'), [], 'the other end never hears the tab went');
      } finally {
        Object.assign(chrome.debugger, { attach, sendCommand });
        chrome.tabs.get = get;
      }
    });
  }

  // Catches a page that stopped answering keeping the walk as it lets go: every later journey was refused its tab.
  for (const [how, end] of [['the server closes it', ({ ops }) => ops.close()], ['the person presses Stop', ({ command }) => command('stop')]]) {
    it(`lets go of a tab whose page stopped answering when ${how}, and the next journey opens`, async () => {
      const walking = await walked();
      const { ops, dispatch, rearm } = walking;
      const { sendCommand, detach } = chrome.debugger;
      const next = async () => {
        rearm();
        dispatch({ type: 'handoff', handoff: { persona: { name: 'Mira', role: '' }, errand: { name: '', goal: 'Look around.', doneWhen: [] }, site: 'http://localhost:3000' } });
        return (await ops.open({ url: 'http://localhost:3000/', name: 'Mira' })).value.tabId;
      };
      await ops.close();
      const stuck = await next();
      const left = [];
      chrome.debugger.detach = async (target) => { left.push(target.tabId); return detach?.(target); };
      chrome.debugger.sendCommand = () => new Promise(() => {});
      try {
        const ended = await Promise.race([end(walking).then(() => 'ended'), new Promise((resolve) => { setTimeout(resolve, 6000, 'still holding the tab').unref(); })]);
        chrome.debugger.sendCommand = sendCommand;
        assert.deepEqual([ended, left], ['ended', [stuck]]);
        assert.ok(await next());
      } finally {
        Object.assign(chrome.debugger, { sendCommand, detach });
        await ops.close();
      }
    });
  }

  // Catches a look held at a pause spinning forever once the socket went, which froze the worker.
  it('refuses a look held at a pause once the socket goes, and the worker goes on', async () => {
    const { ops, command, dispatch, rearm } = await walked();
    await ops.close();
    rearm();
    dispatch({ type: 'handoff', handoff: { persona: { name: 'Mira', role: '' }, errand: { name: '', goal: 'Look around.', doneWhen: [] }, site: 'http://localhost:3000' } });
    await ops.open({ url: 'http://localhost:3000/', name: 'Mira' });
    page.seen = {};
    assert.equal(await command('pause'), true);
    const shot = ops.screenshot({ format: 'png' }).then(() => 'answered', (err) => err.name);
    await settle(5);
    // The socket's close, as worker.js has it: the walk fails, then its tab is let go.
    dispatch({ type: 'fail', reason: 'connection' });
    await ops.close();
    assert.equal(await shot, 'OutingClosed');
  });

  // Last, as it ends the walk: Stop, or the socket going (it closes the walk), while the walk's tab is still being
  // opened ends the walk and closes it.
  for (const [step, by] of [['create', 'stop'], ['attach', 'stop'], ['create', 'close'], ['attach', 'close']]) {
    it(`ends the walk and closes its tab when ${by === 'stop' ? 'Stop' : 'the socket going'} comes as the tab is ${step === 'create' ? 'made' : 'taken'}`, async () => {
      const { ops, command, current, rearm, dispatch } = await walked();
      await ops.close();
      rearm();
      dispatch({ type: 'handoff', handoff: { persona: { name: 'Mira', role: '' }, errand: { name: '', goal: 'Look around.', doneWhen: [] }, site: 'http://localhost:3000' } });
      const removed = [];
      const attached = [];
      const { create, remove } = chrome.tabs;
      const { attach } = chrome.debugger;
      let go;
      const gate = new Promise((resolve) => { go = resolve; });
      chrome.tabs.create = async () => { if (step === 'create') await gate; return { id: 12, windowId: 1 }; };
      chrome.tabs.remove = async (id) => { removed.push(id); };
      chrome.debugger.attach = async ({ tabId }) => { attached.push(tabId); if (step === 'attach') await gate; };
      try {
        const opening = ops.open({ url: 'http://localhost:3000/', name: 'Mira' });
        await settle(5);
        if (by === 'stop') assert.equal(await command('stop'), true);
        else await ops.close();
        go();
        await assert.rejects(opening, { name: 'Stopped' });
        assert.deepEqual(removed, [12]);
        if (by === 'stop') assert.equal(current().state, 'stopped');
        // Ended here, so the walks below can start.
        else dispatch({ type: 'stop' });
        if (step === 'create') assert.deepEqual(attached, [], 'the debugger never reaches it');
      } finally {
        Object.assign(chrome.tabs, { create, remove });
        chrome.debugger.attach = attach;
      }
    });
  }

  // A walk of the person's own tab, handed over by the account worker: after the walks above, as it takes the one walk there is.
  const SHOP = 'https://shop.example.com';
  const started = (over = {}) => JSON.stringify(block({ socket: 'wss://impeccable.reviews/api/outings/o1/socket', url: `${SHOP}/cart`, ...over }));
  const fromMain = async ({ handoff, tabId }) => (await import('../extension/walks/link.js')).adopt(handoff, tabId);
  const tabs = { made: [], removed: [], ungrouped: [], groupId: -1, url: `${SHOP}/cart` };
  // The person's history in the tab: a page of the same site from before the walk, then where it starts.
  const history = { currentIndex: 1, entries: [{ id: 1, url: `${SHOP}/before` }, { id: 2, url: `${SHOP}/cart` }] };
  let own;
  const ownTab = () => (own ??= (async () => {
    const walk = await walked();
    await walk.ops.close();
    answers['Page.getNavigationHistory'] = () => history;
    Object.assign(chrome.tabs, {
      async create(tab) { tabs.made.push(tab); return { id: 30, windowId: 1 }; },
      async remove(id) { tabs.removed.push(id); },
      async get(id) { return { id, windowId: 1, index: 3, url: tabs.url, groupId: tabs.groupId, width: 1280, height: 800, active: true }; },
      async ungroup(id) { tabs.ungrouped.push(id); },
    });
    return walk;
  })());

  for (const [label, handoff, why] of [
    ['a socket on another host', started({ socket: 'wss://example.com/api/outings/o1/socket' }), 'socket'],
    ['our own app as the tab', started({ url: 'https://app.impeccable.style/app/acme' }), 'url'],
    ['a tab that is on another site now', started({ url: 'https://elsewhere.example.com/' }), 'tab'],
    ['sites of its own to allow', started({ allow: ['https://api.shop.example.com'] }), 'allow'],
  ]) {
    it(`refuses a started walk of a tab with ${label}`, async () => {
      await ownTab();
      assert.deepEqual(await fromMain({ walks: 'walk', handoff, tabId: 21 }), { ok: false, why });
    });
  }

  // Two starts never both take the browser: one that comes while a start waits on storage leaves it to that one, and
  // the start, seeing it, takes nothing (cross-model read).
  it('takes no walk when something else took the browser while it waited', async () => {
    const { dispatch } = await ownTab();
    const { set } = chrome.storage.session;
    try {
      chrome.storage.session.set = async (values) => {
        if (values.handoff) dispatch({ type: 'agent', name: 'Your agent', site: SHOP });
        return set.call(chrome.storage.session, values);
      };
      assert.deepEqual(await fromMain({ walks: 'walk', handoff: started(), tabId: 21 }), { ok: false, why: 'busy' });
      assert.equal((await chrome.storage.session.get('handoff')).handoff, undefined, 'the page’s walk left nothing to take it');
    } finally {
      chrome.storage.session.set = set;
      dispatch({ type: 'stop' });
    }
  });

  it('walks the person’s own tab where it is: no tab opened or closed, no move, no resize, no film', async () => {
    const { ops, current } = await ownTab();
    const before = sockets.length;
    assert.equal((await fromMain({ walks: 'walk', handoff: started(), tabId: 21 })).ok, true);
    for (let turn = 0; turn < 50 && sockets.length === before; turn++) await settle(1);
    assert.equal(current().state, 'waiting');
    const at = sent.length;
    const opened = await ops.open({ url: `${SHOP}/`, name: 'Ines' });
    assert.equal(opened.value.tabId, 21);
    assert.equal(current().state, 'walking');
    await ops.setViewport({ width: 390, height: 844, deviceScaleFactor: 3, mobile: true });
    await assert.rejects(ops.cdp({ method: 'Page.startScreencast', params: {} }), { name: 'NotSupported' });
    assert.deepEqual(sent.slice(at).filter((m) => ['Page.navigate', 'Page.reload', 'Emulation.setDeviceMetricsOverride', 'Page.startScreencast'].includes(m)), []);
    assert.deepEqual([tabs.made, tabs.removed], [[], []]);
  });

  // Catches a walk ended for want of an answer being told in the panel as a dropped connection (16 Nov).
  it('asks the person before a deed the server marked: no click before Yes, none on No, and no answer is not a No but its own ending', async (t) => {
    const { ops, command, current } = await ownTab();
    page.seen = {};
    // The question's own clock, ticked by hand; the test waits on turns of the event loop instead.
    t.mock.timers.enable({ apis: ['setTimeout'] });
    const turns = async (n) => { for (let i = 0; i < n; i++) await new Promise(setImmediate); };
    const clicks = (from) => sent.slice(from).filter((m) => m === 'Input.dispatchMouseEvent').length;
    for (const [answer, done, failed, ending = 'connection'] of [['yes', 3], ['no', 0, 'Declined'], ['timeout', 0, 'TimeoutError', 'unanswered']]) {
      const at = sent.length;
      const b0 = badges.length;
      const click = ops.mouse({ action: 'click', x: 5, y: 5, ask: { kind: 'delete', what: 'Delete “Buy oat milk”' } });
      await turns(20);
      let looked = false;
      const meanwhile = ops.url().then(() => { looked = true; });
      await turns(20);
      assert.deepEqual([current().ask?.kind, clicks(at), looked], ['delete', 0, false], 'it waits, and so does everything after it');
      assert.deepEqual(badges.slice(b0), [{ text: '!' }, { color: '#f59e0b' }, { textColor: '#0b0903' }], 'badges the toolbar icon loudly in amber while waiting');
      assert.equal(titles.at(-1), 'Are you sure? Delete “Buy oat milk”');
      // The server's five minutes (its OUTING_ASK_MS): still asking at two, given up only at five.
      if (answer === 'timeout') {
        t.mock.timers.tick(120_000);
        await turns(20);
        assert.equal(current().ask?.kind, 'delete', 'still asking at two minutes');
        t.mock.timers.tick(180_000);
      } else assert.equal(await command(answer), true);
      if (!failed) await click; else await assert.rejects(click, { name: failed });
      await meanwhile;
      assert.deepEqual(badges.at(-1), { text: '' }, 'clears the toolbar badge the instant the ask settles');
      assert.equal(titles.at(-1), MANIFEST.name);
      // The socket closing now ends the walk as a lost connection, unless nobody answered: the server ended it then.
      assert.deepEqual([clicks(at), current().ask, reduce(current(), { type: 'fail', reason: 'connection' }).failure.reason], [done, null, ending]);
      // As the server does once the deed settles.
      await ops.writes({ open: false });
    }
  });

  // Catches a pill that sends the person to the toolbar icon while the panel is open: there, a click closes it.
  it('tells the pill of a waiting question whenever its tab\'s side panel opens or closes', async () => {
    const { ops, command } = await ownTab();
    const { tabId } = (await import('../extension/walks/driver.js')).walk;
    page.seen = {};
    const turns = async (n) => { for (let i = 0; i < n; i++) await new Promise(setImmediate); };
    const was = answers['Runtime.evaluate'];
    const lines = [];
    answers['Runtime.evaluate'] = (params) => {
      const said = /__impeccableWalkBadge\?\.set\((.*)\)$/s.exec(params.expression ?? '');
      if (said) lines.push(JSON.parse(said[1]).inPanel);
      return was(params);
    };
    const panel = (id) => {
      const on = { message: [], disconnect: [] };
      const port = { name: 'panel-tab', postMessage() {}, onMessage: { addListener: (fn) => on.message.push(fn) }, onDisconnect: { addListener: (fn) => on.disconnect.push(fn) } };
      for (const listener of listeners.connect) listener(port);
      for (const listener of on.message) listener({ tabId: id });
      return () => { for (const listener of on.disconnect) listener(); };
    };
    const click = assert.rejects(ops.mouse({ action: 'click', x: 5, y: 5, ask: { kind: 'delete', what: 'Delete “Buy oat milk”' } }), { name: 'Declined' });
    try {
      await turns(20);
      const [closed, open] = ['Click the Impeccable icon to answer', 'Read in panel'];
      assert.equal(lines.at(-1), closed);
      const closeOther = panel(tabId + 1000);
      await turns(20);
      assert.equal(lines.at(-1), closed, 'another tab\'s panel is not this one\'s');
      closeOther();
      const close = panel(tabId);
      await turns(20);
      assert.equal(lines.at(-1), open);
      close();
      await turns(20);
      assert.equal(lines.at(-1), closed);
    } finally {
      answers['Runtime.evaluate'] = was;
      await command('no');
      await click;
      await ops.writes({ open: false });
    }
  });

  // Remote approvals: a Yes or No given where the journey was started settles the question as a press would, and a press
  // in Chrome that comes first wins.
  it('takes a Yes or No given where the journey was started, and a press in Chrome first wins', async () => {
    const { ops, command, current } = await ownTab();
    const { answersFrom } = await import('../extension/walks/control.js');
    page.seen = {};
    const turns = async (n) => { for (let i = 0; i < n; i++) await new Promise(setImmediate); };
    const clicks = (from) => sent.slice(from).filter((m) => m === 'Input.dispatchMouseEvent').length;
    // The server's own question comes with its `q`, which the answer elsewhere is waited on by.
    const ASK = { kind: 'delete', what: 'Delete “Buy oat milk”', q: 'q-delete-0001' };
    try {
      for (const [remote, press, done, failed] of [['yes', null, 3], ['no', null, 0, 'Declined'], ['yes', 'no', 0, 'Declined']]) {
        const asked = [];
        let open;
        let answer;
        answersFrom((ask, isOpen) => { asked.push(ask); open = isOpen; return new Promise((resolve) => { answer = resolve; }); });
        const at = sent.length;
        const click = ops.mouse({ action: 'click', x: 5, y: 5, ask: ASK });
        await turns(20);
        assert.deepEqual([current().ask?.kind, asked, open()], ['delete', [ASK], true]);
        if (press) assert.equal(await command(press), true);
        answer(remote);
        if (!failed) await click; else await assert.rejects(click, { name: failed });
        assert.deepEqual([clicks(at), current().ask, open()], [done, null, false]);
        await ops.writes({ open: false });
      }
    } finally {
      answersFrom(null);
    }
  });

  // The tab asks for a request as a page would: a top-level document unless `extra` says otherwise.
  let moves = 0;
  const move = (url, extra = {}) => fireOn(21, 'Fetch.requestPaused', { requestId: `go-${(moves += 1)}`, resourceType: 'Document', frameId: 'main', request: { method: 'GET', url }, ...extra });
  const fetched = (from) => sent.slice(from).filter((m) => m.startsWith('Fetch.'));
  const goTold = (from) => told.slice(from).filter((m) => m.kind === 'go');
  const click = { action: 'click', x: 5, y: 5 };

  it('asks before another site, once for it and its www and https forms, goes there only on Yes, and keeps a No', async () => {
    const { ops, command, current } = await ownTab();
    const { answersFrom } = await import('../extension/walks/control.js');
    // The question the walk raises names itself (`q`) to the other end, and an answer given elsewhere is waited on for that one.
    const waitedOn = [];
    answersFrom((ask) => { waitedOn.push(ask.q); return new Promise(() => {}); });
    page.seen = {};
    // What the other end had heard when the move was let through.
    let heardAtContinue = null;
    let ruledAtContinue = null;
    const { sendCommand } = chrome.debugger;
    chrome.debugger.sendCommand = async (target, method, params) => {
      if (method === 'Fetch.continueRequest') heardAtContinue ??= goTold(0).map((m) => `${m.event}:${m.said ?? ''}`).slice(-2);
      // And the network rules hold what the new site starts before its page loads (cross-model read).
      if (method === 'Fetch.continueRequest') ruledAtContinue ??= chrome.declarativeNetRequest.rules.some((rule) => rule.condition.initiatorDomains?.includes('news.example.org'));
      return sendCommand(target, method, params);
    };
    try {
      for (const [url, answer, done] of [['http://news.example.org/a', 'yes', 'Fetch.continueRequest'], ['https://ads.example.net/', 'no', 'Fetch.failRequest'], ['http://93.184.216.34/', 'yes', 'Fetch.continueRequest']]) {
        await ops.mouse(click);
        const [at, heard, b0] = [sent.length, told.length, badges.length];
        move(url);
        await settle(5);
        assert.deepEqual([{ ...current().ask, until: undefined }, fetched(at)], [{ kind: 'go', what: new URL(url).host, until: undefined }, []]);
        assert.deepEqual(badges.slice(b0), [{ text: '!' }, { color: '#f59e0b' }, { textColor: '#0b0903' }], 'badges the toolbar icon on go-ask');
        assert.equal(titles.at(-1), `Let ${current().who?.name || 'your persona'} go to ${new URL(url).host}?`);
        await command(answer);
        await settle(5);
        assert.deepEqual(badges.at(-1), { text: '' }, 'clears the toolbar badge after go-ask settles');
        assert.equal(titles.at(-1), MANIFEST.name);
        assert.deepEqual(fetched(at), [done]);
        const origin = new URL(url).origin;
        const { q } = goTold(heard)[0];
        assert.deepEqual(goTold(heard), [{ event: 'asking', kind: 'go', origin, q }, { event: 'answered', kind: 'go', origin, said: answer }]);
        assert.equal(waitedOn.at(-1), q);
      }
      assert.equal(new Set(waitedOn).size, 3, 'each question its own q');
      assert.ok(waitedOn.every((q) => typeof q === 'string' && q.length >= 8));
    } finally {
      chrome.debugger.sendCommand = sendCommand;
      answersFrom(null);
    }
    assert.deepEqual(heardAtContinue, ['asking:', 'answered:yes'], 'told the question and its answer before the move went on');
    assert.equal(ruledAtContinue, true, 'the new site held by the network rules before the move went on');
    await ops.mouse(click);
    for (const [url, done] of [
      ['https://news.example.org/b', 'Fetch.continueRequest'],
      ['https://www.news.example.org/c', 'Fetch.continueRequest'],
      ['https://ads.example.net/again', 'Fetch.failRequest'],
      ['https://www.ads.example.net/', 'Fetch.failRequest'],
      ['http://192.168.1.1/', 'Fetch.failRequest'],
    ]) {
      const [at, heard] = [sent.length, told.length];
      move(url);
      await settle(5);
      assert.deepEqual([current().ask, fetched(at), goTold(heard)], [null, [done], []], `${url} is not asked about`);
      if (done === 'Fetch.failRequest') assert.equal(told.slice(heard).find((m) => m.event === 'blocked')?.url, url);
    }
  });

  it('asks again after a pause cut a question short, and tells the other end so while paused', async () => {
    const { ops, command, current } = await ownTab();
    page.seen = {};
    await ops.mouse(click);
    const [at, heard, b0] = [sent.length, told.length, badges.length];
    const origin = 'https://shop.example.net';
    move(`${origin}/`);
    await settle(5);
    assert.equal(current().ask?.kind, 'go');
    assert.deepEqual(badges.slice(b0), [{ text: '!' }, { color: '#f59e0b' }, { textColor: '#0b0903' }]);
    assert.equal(await command('pause'), true);
    await settle(5);
    assert.deepEqual(badges.at(-1), { text: '' }, 'pausing mid-question clears the toolbar badge');
    assert.deepEqual([goTold(heard).map((m) => m.said ?? m.event), fetched(at)], [['asking', 'void'], ['Fetch.failRequest']]);
    assert.equal(await command('resume'), true);
    await ops.mouse(click);
    move(`${origin}/`);
    await settle(5);
    assert.equal(current().ask?.what, 'shop.example.net', 'asked again');
    await command('no');
    await settle(5);
  });

  it('asks nothing of a move that is not the walk’s own: a goto, one long after its last click, one while going back', async () => {
    const { ops, current } = await ownTab();
    page.seen = {};
    await assert.rejects(ops.goto({ url: 'https://elsewhere.example.com/', waitUntil: 'load', timeout: 1000 }), { name: 'NotAllowed' });
    assert.equal(current().ask, null);
    await ops.mouse(click);
    const { now } = Date;
    Date.now = () => now() + 11_000;
    try {
      const at = sent.length;
      move('https://late.example.com/');
      await settle(5);
      assert.deepEqual([current().ask, fetched(at)], [null, ['Fetch.failRequest']], 'a page’s own timer is refused unasked');
    } finally {
      Date.now = now;
    }
    // Back: never to the person's page from before the walk, nor to a site the walk may not be on.
    for (const entries of [history.entries, [...history.entries, { id: 3, url: 'https://elsewhere.example.com/' }, { id: 4, url: `${SHOP}/cart` }]]) {
      Object.assign(history, { entries, currentIndex: entries.length - 1 });
      const at = sent.length;
      await assert.rejects(ops.goBack({ waitUntil: 'load', timeout: 1000 }), { name: 'NotAllowed' });
      assert.deepEqual([current().ask, sent.slice(at).filter((m) => m === 'Page.navigateToHistoryEntry')], [null, []]);
    }
    Object.assign(history, { entries: [...history.entries.slice(0, 2), { id: 3, url: `${SHOP}/list` }, { id: 4, url: `${SHOP}/cart` }], currentIndex: 3 });
    await ops.mouse(click);
    const back = ops.goBack({ waitUntil: 'load', timeout: 1000 });
    await settle(10);
    const at = sent.length;
    move('https://redirect.example.com/');
    await settle(5);
    assert.deepEqual([current().ask, fetched(at)], [null, ['Fetch.failRequest']], 'nothing is asked while going back');
    fireOn(21, 'Page.navigatedWithinDocument', { frameId: 'main', url: `${SHOP}/list` });
    await back;
    Object.assign(history, { entries: history.entries.slice(0, 2), currentIndex: 1 });
  });

  it('lets a deed’s writes out from the person’s Yes until the server closes them, and none on No', async () => {
    const { ops, command } = await ownTab();
    page.seen = {};
    const write = async () => { const at = sent.length; move(`${SHOP}/api/cart/1`, { resourceType: 'XHR', request: { method: 'DELETE', url: `${SHOP}/api/cart/1` } }); await settle(5); return fetched(at); };
    // `late`: the server closed writes (it gave up on the deed) before the person answered.
    for (const [answer, late, done] of [['yes', false, 'Fetch.continueRequest'], ['no', false, 'Fetch.fulfillRequest'], ['yes', true, 'Fetch.fulfillRequest']]) {
      const deed = ops.mouse({ ...click, ask: { kind: 'delete', what: 'Remove the oat milk' } });
      await settle(20);
      assert.deepEqual(await write(), ['Fetch.fulfillRequest'], 'not before the answer');
      if (late) await ops.writes({ open: false });
      assert.equal(await command(answer), true);
      if (answer === 'yes') await deed; else await assert.rejects(deed, { name: 'Declined' });
      assert.deepEqual(await write(), [done], `${answer}${late ? ' after a close' : ''}`);
      await ops.writes({ open: false });
      assert.deepEqual(await write(), ['Fetch.fulfillRequest'], 'closed by the server');
    }
  });

  // Catches the side panel showing no time left for another site the walk of the person's own tab asks about, or keeping
  // its own guess once the poll for an answer said how long is left: the server says the walk's held time there too, when
  // that runs out first.
  it('says the time left for another site it asks about, its own wait until the poll says otherwise', async (t) => {
    const { ops, command, current } = await ownTab();
    const { answersFrom } = await import('../extension/walks/control.js');
    let heard;
    answersFrom((ask, open, told) => { heard = told; return new Promise(() => {}); });
    page.seen = {};
    t.mock.timers.enable({ apis: ['Date'], now: Date.now() });
    try {
      await ops.mouse(click);
      move('https://later.example.org/');
      for (let turn = 0; turn < 40 && !heard; turn++) await settle(5);
      const own = current().ask.until - Date.now();
      heard(90_000);
      assert.deepEqual([own, current().ask.until - Date.now()], [5 * 60_000, 90_000]);
      await command('no');
      await settle(5);
    } finally {
      answersFrom(null);
    }
  });

  it('only looks on another site: a write there fails, and no typing or asked deed is done there', async () => {
    const { ops, current } = await ownTab();
    page.seen = {};
    // Open, as around a deed the server approved: a write to another site still fails.
    await ops.writes({ open: true });
    fireOn(21, 'Page.frameNavigated', { frame: { id: 'main', loaderId: 'n1', url: 'https://news.example.org/a' } });
    for (const [url, method, done, resourceType] of [
      ['https://news.example.org/vote', 'POST', 'Fetch.failRequest'],
      ['https://news.example.org/subscribe', 'POST', 'Fetch.failRequest', 'Document'],
      ['https://forms.example.com/send', 'POST', 'Fetch.failRequest', 'Document'],
      ['https://news.example.org/more', 'GET', 'Fetch.continueRequest'],
      [`${SHOP}/api/cart`, 'POST', 'Fetch.continueRequest'],
    ].map(([url, method, done, resourceType = 'XHR']) => [url, method, done, resourceType])) {
      await ops.mouse(click);
      const at = sent.length;
      move(url, { resourceType, request: { method, url } });
      await settle(5);
      assert.deepEqual([current().ask, fetched(at)], [null, [done]], `${method} ${url}`);
    }
    const at = sent.length;
    await assert.rejects(ops.keyboard({ action: 'type', text: 'hi' }), { name: 'NotAllowed' });
    await assert.rejects(ops.mouse({ ...click, ask: { kind: 'send', what: 'Send the comment' } }), { name: 'NotAllowed' });
    assert.deepEqual([current().ask, sent.slice(at).filter((m) => m.startsWith('Input.'))], [null, []]);
    await ops.keyboard({ action: 'press', key: 'PageDown' });
    assert.equal(sent.slice(at).filter((m) => m === 'Input.dispatchKeyEvent').length, 2, 'a key that only scrolls is pressed');
    await ops.writes({ open: false });
    fireOn(21, 'Page.frameNavigated', { frame: { id: 'main', loaderId: 'n2', url: `${SHOP}/cart` } });
  });

  it('lets go of the person’s tab at the end and leaves it open, out of the group it was put in', async () => {
    const { ops, current } = await ownTab();
    await ops.writes({ open: true });
    const at = sent.length;
    await ops.close();
    assert.deepEqual([tabs.made, tabs.removed, tabs.ungrouped, current().state], [[], [], [21], 'done']);
    assert.equal(since(at, 'Fetch.disable'), 1, 'the tab’s requests are held no more');
  });

  // A journey at phone or tablet width lays the person's tab out at that size, and gives the tab its own size
  // back before the debugger leaves, however the journey ends. Chrome would keep a leftover override no longer than the
  // debugger stays, but the clear is what a stop or a failure is checked by here.
  for (const [label, device, end] of [
    ['Stop, at phone width', 'phone', ({ command }) => command('stop')],
    ['a guard ending (the tab left its site), at tablet width', 'tablet', () => fireOn(21, 'Page.frameNavigated', { frame: { id: 'main', loaderId: 'x1', url: 'https://elsewhere.example.com/' } })],
    ['an open that failed once the tab was sized', 'phone', null],
    ['Cancel on Chrome’s debugging bar, which takes the touch and the user agent but not the size', 'tablet', () => { for (const listener of listeners.detach) listener({ tabId: 21 }, 'canceled_by_user'); }],
  ]) {
    it(`lays the person’s tab out at the width picked, and clears it before letting go on ${label}`, async () => {
      const walk = await ownTab();
      const { ops, current, dispatch, DEVICES } = walk;
      const log = [];
      let rulesAtReload = null;
      const { sendCommand, detach, attach } = chrome.debugger;
      chrome.debugger.sendCommand = async (target, method, params) => {
        if (method.startsWith('Emulation.') || method === 'Page.reload') log.push([method, params]);
        if (method === 'Page.reload') rulesAtReload ??= chrome.declarativeNetRequest.rules.length;
        if (!end && method === 'Emulation.setTouchEmulationEnabled' && params.enabled) throw new Error('{"message":"no touch here"}');
        if (method === 'Page.captureScreenshot') return { data: 'eA==' };
        return sendCommand(target, method, params);
      };
      chrome.debugger.detach = async () => { log.push(['detach']); };
      chrome.debugger.attach = async () => { log.push(['attach']); };
      try {
        const before = sockets.length;
        assert.equal((await (await import('../extension/walks/link.js')).adopt(started(), 21, device)).ok, true);
        for (let turn = 0; turn < 50 && sockets.length === before; turn++) await settle(1);
        // The page loads again under its new size: its `load` comes as Chrome's would.
        const loaded = setInterval(() => fireOn(21, 'Page.lifecycleEvent', { frameId: 'main', name: 'load', loaderId: 'again' }), 2);
        const opening = ops.open({ url: `${SHOP}/`, name: 'Ines' }).finally(() => clearInterval(loaded));
        if (!end) {
          await assert.rejects(opening, /no touch here/);
          // The server ends a walk whose tab did not open.
          sockets.at(-1).onclose({ reason: 'cancelled' });
        }
        else {
          await opening;
          // Loaded again once, after the size and before anything else; and kept beyond this worker until given back.
          const methods = log.map(([method]) => method);
          assert.equal(methods.indexOf('Page.reload'), methods.indexOf('Emulation.setUserAgentOverride') + 1, methods.join());
          // Guarded before that reload: what it starts (a frame on another site, a worker) meets the network rules.
          assert.ok(rulesAtReload > 0, `network rules up when the sized tab reloads (${rulesAtReload})`);
          assert.deepEqual((await chrome.storage.session.get('sizedTab')).sizedTab, { tabId: 21, device });
          // The engine's own size for the walk does not undo the person's pick.
          await ops.setViewport({ width: 1440, height: 900, deviceScaleFactor: 1, mobile: false });
          // Laid out at the screen's density, a still still comes back at the device's CSS size.
          const kept = { bitmap: globalThis.createImageBitmap, canvas: globalThis.OffscreenCanvas };
          let drawn;
          globalThis.createImageBitmap = async () => ({ close() {} });
          globalThis.OffscreenCanvas = class { constructor(w, h) { drawn = [w, h]; } getContext() { return { drawImage() {} }; } async convertToBlob() { return new Blob(['x']); } };
          try { await ops.screenshot({ format: 'png' }); } finally { Object.assign(globalThis, { createImageBitmap: kept.bitmap, OffscreenCanvas: kept.canvas }); }
          assert.deepEqual(drawn, [DEVICES[device].width, DEVICES[device].height]);
          await end(walk);
          await settle(5);
        }
        const { width, height } = DEVICES[device];
        assert.deepEqual(log.find(([method]) => method === 'Emulation.setDeviceMetricsOverride')[1], { width, height, deviceScaleFactor: 0, mobile: true });
        if (end) assert.match(log.find(([method]) => method === 'Emulation.setUserAgentOverride')[1].userAgent, /Android/);
        assert.equal((await chrome.storage.session.get('sizedTab')).sizedTab, undefined);
        const tail = log.slice(label.startsWith('Cancel') ? -6 : -4).map(([method, params]) => (method === 'Emulation.setDeviceMetricsOverride' ? 'size' : ['attach', 'detach'].includes(method) ? method : `${method}:${JSON.stringify(params ?? {})}`));
        // Cleared before the debugger leaves; after a debugger that left by itself, a moment's one sets the size and clears it.
        assert.deepEqual(tail, label.startsWith('Cancel')
          ? ['attach', 'size', 'Emulation.clearDeviceMetricsOverride:{}', 'Emulation.setTouchEmulationEnabled:{"enabled":false}', 'Emulation.setUserAgentOverride:{"userAgent":""}', 'detach']
          : ['Emulation.clearDeviceMetricsOverride:{}', 'Emulation.setTouchEmulationEnabled:{"enabled":false}', 'Emulation.setUserAgentOverride:{"userAgent":""}', 'detach']);
      } finally {
        Object.assign(chrome.debugger, { sendCommand, detach, attach });
        // Ended here when it did not end itself, so the walks below can start.
        dispatch({ type: 'stop' });
      }
    });
  }

  // A frame the person's tab already has, which the walk never saw load, can start workers too: its host is held from
  // the start (cross-model read).
  it('holds what a frame already on the person’s tab starts, from the start', async () => {
    const { ops } = await ownTab();
    const tree = answers['Page.getFrameTree'];
    answers['Page.getFrameTree'] = () => ({ frameTree: { frame: { id: 'main', loaderId: 'own-1', url: `${SHOP}/` }, childFrames: [{ frame: { id: 'w', url: 'https://widget.example/embed' } }] } });
    try {
      const before = sockets.length;
      assert.equal((await (await import('../extension/walks/link.js')).adopt(started(), 21)).ok, true);
      for (let turn = 0; turn < 50 && sockets.length === before; turn++) await settle(1);
      await ops.open({ url: `${SHOP}/`, name: 'Ines' });
      await settle(10);
      const elsewhere = chrome.declarativeNetRequest.rules.filter((rule) => rule.condition.initiatorDomains && rule.condition.excludedTabIds);
      assert.ok(elsewhere.length > 0 && elsewhere.every((rule) => rule.condition.initiatorDomains.includes('widget.example')), JSON.stringify(elsewhere.map((r) => r.condition.initiatorDomains)));
    } finally {
      answers['Page.getFrameTree'] = tree;
      await ops.close().catch(() => undefined);
      sockets.at(-1)?.onclose?.({ reason: 'cancelled' });
    }
  });


  // The tab may move between the look before the debugger came and the debugger being on: looked at again with the
  // hold on, and a walk of a tab now elsewhere, or on a page of ours, doesn't start (cross-model read).
  for (const [label, url] of [['another site', 'https://bank.example/'], ['a page of ours', 'https://impeccable.reviews/app/acme']]) {
    it(`starts no walk of the person’s tab that moved to ${label} as the debugger came`, async () => {
      const { ops } = await ownTab();
      const tree = answers['Page.getFrameTree'];
      let reads = 0;
      // The first look, as the walk is set up, is on the site; by the look after the hold is on, the tab has moved.
      answers['Page.getFrameTree'] = () => ({ frameTree: { frame: { id: 'main', loaderId: `moved-${reads}`, url: (reads += 1) === 1 ? `${SHOP}/` : url } } });
      try {
        const before = sockets.length;
        assert.equal((await (await import('../extension/walks/link.js')).adopt(started(), 21)).ok, true);
        for (let turn = 0; turn < 50 && sockets.length === before; turn++) await settle(1);
        await assert.rejects(ops.open({ url: `${SHOP}/`, name: 'Ines' }), { name: 'NotAllowed' });
      } finally {
        answers['Page.getFrameTree'] = tree;
        await ops.close().catch(() => undefined);
        sockets.at(-1)?.onclose?.({ reason: 'cancelled' });
      }
    });
  }

  // A frame already running on the person's tab is guarded before the reload a phone size calls for (cross-model read).
  it('reloads the person’s tab at phone size only once a frame already running on it is guarded', async () => {
    const { ops, dispatch } = await ownTab();
    const { sendCommand } = chrome.debugger;
    let release;
    const gate = new Promise((resolve) => { release = resolve; });
    let reloadedEarly = null;
    let fired = false;
    chrome.debugger.sendCommand = async (target, method, params) => {
      if (target.sessionId === 'early' && method === 'Fetch.enable') await gate;
      // As Chrome does: frames already there are handed over before auto-attach answers.
      if (!target.sessionId && method === 'Target.setAutoAttach' && !fired) {
        fired = true;
        fireOn(21, 'Target.attachedToTarget', { sessionId: 'early', targetInfo: { type: 'iframe', targetId: 'T-early', url: 'https://widget.example/embed' }, waitingForDebugger: false });
      }
      if (method === 'Page.reload') reloadedEarly ??= !released;
      if (method === 'Page.captureScreenshot') return { data: 'eA==' };
      return sendCommand(target, method, params);
    };
    let released = false;
    try {
      const before = sockets.length;
      assert.equal((await (await import('../extension/walks/link.js')).adopt(started(), 21, 'phone')).ok, true);
      for (let turn = 0; turn < 50 && sockets.length === before; turn++) await settle(1);
      const loaded = setInterval(() => fireOn(21, 'Page.lifecycleEvent', { frameId: 'main', name: 'load', loaderId: 'again' }), 2);
      const opening = ops.open({ url: `${SHOP}/`, name: 'Ines' }).finally(() => clearInterval(loaded));
      await settle(40);
      released = true;
      release();
      await opening;
      assert.equal(reloadedEarly, false, 'no reload before the frame is guarded');
    } finally {
      chrome.debugger.sendCommand = sendCommand;
      await ops.close().catch(() => undefined);
      sockets.at(-1)?.onclose?.({ reason: 'cancelled' });
      dispatch({ type: 'stop' });
    }
  });

  it('gives back the size of a tab the last worker sized and never let go of, as the next worker starts', async () => {
    await ownTab();
    const log = [];
    const { sendCommand, detach, attach } = chrome.debugger;
    chrome.debugger.sendCommand = async (target, method, params) => { log.push(`${target.tabId} ${method}${method === 'Emulation.setDeviceMetricsOverride' ? '' : JSON.stringify(params ?? {})}`); };
    chrome.debugger.detach = async ({ tabId }) => { log.push(`${tabId} detach`); };
    chrome.debugger.attach = async ({ tabId }) => { log.push(`${tabId} attach`); };
    try {
      await chrome.storage.session.set({ sizedTab: { tabId: 33, device: 'phone' } });
      // Another worker's driver, as Chrome starts one: the same module, loaded afresh.
      await import('../extension/walks/driver.js?restarted');
      await settle(10);
      assert.deepEqual(log, ['33 attach', '33 Emulation.setDeviceMetricsOverride', '33 Emulation.clearDeviceMetricsOverride{}', '33 Emulation.setTouchEmulationEnabled{"enabled":false}', '33 Emulation.setUserAgentOverride{"userAgent":""}', '33 detach']);
      assert.equal((await chrome.storage.session.get('sizedTab')).sizedTab, undefined);
    } finally {
      Object.assign(chrome.debugger, { sendCommand, detach, attach });
    }
  });

  // Each on a walk of its own, after the one above has ended: the counts start at nothing.
  for (const [label, answer, asked] of [[`${MAX_OTHER_SITES} other sites`, 'yes', MAX_OTHER_SITES], [`${MAX_SITE_QUESTIONS} questions`, 'no', MAX_SITE_QUESTIONS]]) {
    it(`asks no more after ${label}: the next site is refused unasked`, async () => {
      const { ops, command, current } = await ownTab();
      const before = sockets.length;
      assert.equal((await fromMain({ walks: 'walk', handoff: started(), tabId: 21 })).ok, true);
      for (let turn = 0; turn < 50 && sockets.length === before; turn++) await settle(1);
      await ops.open({ url: `${SHOP}/`, name: 'Ines' });
      page.seen = {};
      try {
        for (let n = 0; n <= asked; n++) {
          await ops.mouse(click);
          const at = sent.length;
          move(`https://site${n}.example.com/`);
          await settle(5);
          if (n === asked) assert.deepEqual([current().ask, fetched(at)], [null, ['Fetch.failRequest']]);
          else {
            assert.equal(current().ask?.what, `site${n}.example.com`);
            await command(answer);
            await settle(5);
          }
        }
      } finally {
        await ops.close();
      }
    });
  }

  it('drops a reply that settles after its socket is gone, never sending it on the next one', async () => {
    const { ops } = await ownTab();
    const open = (ws) => { ws.readyState = 1; ws.sent = []; ws.send = (text) => ws.sent.push(JSON.parse(text)); return ws; };
    const next = async (sender, ticket) => {
      const before = sockets.length;
      await new Promise((resolve) => { for (const listener of listeners.message) listener({ handoff: JSON.stringify(block({ ticket })) }, sender, resolve); });
      for (let turn = 0; turn < 50 && sockets.length === before; turn++) await settle(1);
      return open(sockets.at(-1));
    };
    const first = await next(fromPage, 'ticket-first-000000');
    let go;
    const { create } = chrome.tabs;
    chrome.tabs.create = async () => { await new Promise((resolve) => { go = resolve; }); return { id: 40, windowId: 1 }; };
    try {
      first.onmessage({ data: JSON.stringify({ op: 'open', id: 7, url: 'http://localhost:3000/', name: 'Mira' }) });
      for (let turn = 0; turn < 50 && !go; turn++) await settle(1);
      const second = await next(fromPage, 'ticket-second-00000');
      go();
      await settle(20);
      assert.deepEqual([first.sent.filter((m) => m.id === 7), second.sent.filter((m) => m.id === 7)], [[], []]);
    } finally {
      chrome.tabs.create = create;
      await ops.close();
    }
  });

  // Worker socket replies redact remembered secrets from `url`, and closing a walk forgets all remembered secrets.
  it('redacts remembered secrets from worker socket reply URLs and forgets them on walk close', async () => {
    const { ops } = await ownTab();
    const before = sockets.length;
    await new Promise((resolve) => { for (const listener of listeners.message) listener({ handoff: JSON.stringify(block({ ticket: 'ticket-redact-00000' })) }, fromPage, resolve); });
    for (let turn = 0; turn < 50 && sockets.length === before; turn++) await settle(1);
    const ws = sockets.at(-1);
    ws.readyState = 1;
    const replySent = [];
    ws.send = (text) => replySent.push(JSON.parse(text));
    const was = { ...answers };
    try {
      await ops.open({ url: `${SITE}/`, name: 'Mira' });
      Object.assign(answers, {
        'Page.getFrameTree': () => ({ frameTree: { frame: { id: 'main', loaderId: 'l-w1', url: `${SITE}/done?tok=sockSecret77` }, childFrames: [] } }),
        'Accessibility.getFullAXTree': () => ({
          nodes: [
            { nodeId: 'wr', role: { value: 'RootWebArea' }, name: { value: 'Auth' }, backendDOMNodeId: 4001, childIds: ['wf'] },
            { nodeId: 'wf', role: { value: 'textbox' }, name: { value: 'Access token' }, value: { value: 'sockSecret77' }, backendDOMNodeId: 4002, childIds: [] },
          ],
        }),
        'DOM.describeNode': (params) => ({ node: params.backendNodeId === 4002 ? { nodeName: 'INPUT', attributes: ['type', 'text', 'name', 'accessToken'] } : { nodeName: 'DIV', attributes: [] } }),
        'Runtime.evaluate': (params) => (params?.returnByValue === false && String(params?.expression ?? '').includes('data-impeccable-secret-field') ? { result: { value: null } } : was['Runtime.evaluate'](params)),
      });
      await ops.hear({ what: 'tree' });
      ws.onmessage({ data: JSON.stringify({ op: 'url', id: 991 }) });
      for (let turn = 0; turn < 50 && !replySent.some((m) => m.id === 991); turn++) await settle(5);
      const reply = replySent.find((m) => m.id === 991);
      assert.equal(reply?.ok, true);
      assert.equal(reply?.url, `${SITE}/done?tok=(hidden)`);
      assert.equal(reply?.value, `${SITE}/done?tok=(hidden)`);

      // Worker socket replies preserve integer Chrome node IDs and fixed keys even when a remembered CVV matches an ID.
      Object.assign(answers, {
        'Accessibility.getFullAXTree': () => ({
          nodes: [
            { nodeId: 'wr', role: { value: 'RootWebArea' }, name: { value: 'Pay' }, backendDOMNodeId: 4001, childIds: ['wcvv', 'wbtn'] },
            { nodeId: 'wcvv', role: { value: 'textbox' }, name: { value: 'CVV' }, value: { value: '842' }, backendDOMNodeId: 4002, childIds: [] },
            { nodeId: 'wbtn', role: { value: 'button' }, name: { value: 'Pay with 842' }, backendDOMNodeId: 842, childIds: [] },
          ],
        }),
        'DOM.describeNode': (params) => ({ node: params.backendNodeId === 4002 ? { nodeName: 'INPUT', attributes: ['type', 'text', 'name', 'cvv'] } : { nodeName: 'BUTTON', attributes: [] } }),
      });
      ws.onmessage({ data: JSON.stringify({ op: 'hear', what: 'tree', id: 992 }) });
      for (let turn = 0; turn < 50 && !replySent.some((m) => m.id === 992); turn++) await settle(5);
      const treeReply = replySent.find((m) => m.id === 992);
      assert.equal(treeReply?.ok, true);
      const btnNode = treeReply?.value?.nodes?.find((n) => n.nodeId === 'wbtn');
      assert.equal(btnNode?.backendDOMNodeId, 842, 'integer backendDOMNodeId must never be mangled by CVV redaction');
      assert.equal(btnNode?.name?.value, 'Pay with (number hidden)', 'echoed CVV text inside button name must still be redacted');

      // Final reply scrub after control.js signInNow() await: a secret learned during that await is still redacted before sending.
      const { walk: sockWalk } = await import('../extension/walks/driver.js');
      let evaluateDone = false;
      answers['Runtime.evaluate'] = (params) => {
        if (String(params?.expression ?? '').includes('documentTitle')) {
          evaluateDone = true;
          return { result: { value: { lateSecret99: 'Echo lateSecret99' } } };
        }
        if (evaluateDone && String(params?.expression ?? '').includes('lookInPage')) {
          evaluateDone = false;
          fireOn(sockWalk.tabId, 'Runtime.bindingCalled', { name: '__impeccableWalkSecret', executionContextId: 1, payload: JSON.stringify({ id: 'late1', value: 'lateSecret99', settled: true }) });
        }
        return was['Runtime.evaluate'](params);
      };
      ws.onmessage({ data: JSON.stringify({ op: 'evaluate', helper: 'documentTitle', args: [], id: 993 }) });
      for (let turn = 0; turn < 50 && !replySent.some((m) => m.id === 993); turn++) await settle(5);
      const lateReply = replySent.find((m) => m.id === 993);
      assert.equal(lateReply?.ok, true);
      assert.equal(sockWalk.secretValues.has('lateSecret99'), true, 'secret must have been learned during signInNow await');
      assert.equal(JSON.stringify(lateReply?.value).includes('lateSecret99'), false, 'secret learned during signInNow await must be scrubbed before sending');

      // Closing the walk clears remembered secrets so the next walk does not carry them over.
      await ops.close();
      await ops.open({ url: `${SITE}/`, name: 'Mira' });
      answers['Accessibility.getFullAXTree'] = () => ({
        nodes: [
          { nodeId: 'wr2', role: { value: 'RootWebArea' }, name: { value: 'Next' }, backendDOMNodeId: 4010, childIds: ['wt2'] },
          { nodeId: 'wt2', role: { value: 'StaticText' }, name: { value: 'sockSecret77' }, childIds: [] },
        ],
      });
      answers['DOM.describeNode'] = () => ({ node: { nodeName: 'DIV', attributes: [] } });
      const nextTree = await ops.hear({ what: 'tree' });
      assert.equal(nextTree.value.nodes.find((n) => n.nodeId === 'wt2')?.name?.value, 'sockSecret77');
    } finally {
      Object.assign(answers, was);
      for (const key of ['Accessibility.getFullAXTree', 'DOM.describeNode', 'Runtime.evaluate', 'Page.getFrameTree']) if (!(key in was)) delete answers[key];
      await ops.close();
    }
  });
  // A Chrome that won't hand frames over walks nothing (cross-model read): frames in a process of their own would be unguarded.
  it('opens no walk when Chrome won’t hand frames over', async () => {
    const { ops, rearm, dispatch } = await walked();
    const kept = answers['Target.setAutoAttach'];
    const reopen = async () => {
      await ops.close().catch(() => undefined);
      rearm();
      dispatch({ type: 'handoff', handoff: { persona: { name: 'Mira', role: '' }, errand: { name: '', goal: 'Look around.', doneWhen: [] }, site: 'http://localhost:3000' } });
      return ops.open({ url: 'http://localhost:3000/', name: 'Mira', signInPage: true }).then(() => 'opened', (err) => err.name);
    };
    try {
      answers['Target.setAutoAttach'] = () => { throw new Error('{"message":"Not allowed"}'); };
      assert.notEqual(await reopen(), 'opened');
    } finally {
      if (kept) answers['Target.setAutoAttach'] = kept; else delete answers['Target.setAutoAttach'];
      await reopen();
    }
  });

  it('clears the ask toolbar badge when a walk stops mid-question and ignores local agent site asks', async () => {
    const { ops, command, current, rearm, dispatch } = await walked();
    // Local agent site asks are badged by agent.js ('?'), never overwritten by toolbar.js.
    const bSite = badges.length;
    assert.equal(dispatch({ type: 'ask', ask: { kind: 'site', what: 'linear.app' } }), true);
    assert.deepEqual(badges.slice(bSite), []);
    assert.equal(dispatch({ type: 'answer' }), true);
    assert.deepEqual(badges.slice(bSite), []);

    // An op held for Yes/No badges '!' in amber and clears immediately if the walk is stopped.
    const bStop = badges.length;
    const held = ops.keyboard({ action: 'press', key: 'Enter', ask: { kind: 'pay', what: 'Pay $29' } });
    await settle(5);
    assert.equal(current().ask?.kind, 'pay');
    assert.deepEqual(badges.slice(bStop), [{ text: '!' }, { color: '#f59e0b' }, { textColor: '#0b0903' }]);
    assert.equal(titles.at(-1), 'Are you sure? Pay $29');
    assert.equal(await command('stop'), true);
    await assert.rejects(held, { name: 'Paused' });
    assert.deepEqual(badges.at(-1), { text: '' });
    assert.equal(titles.at(-1), MANIFEST.name);

    // Reopen the shared walked() tab so later tests in this suite start walking cleanly.
    rearm();
    dispatch({ type: 'handoff', handoff: { persona: { name: 'Mira', role: '' }, errand: { name: '', goal: 'Look around.', doneWhen: [] }, site: 'http://localhost:3000' } });
    await ops.open({ url: 'http://localhost:3000/', name: 'Mira', signInPage: true });
  });

  it('overrides pre-existing tab-specific scan badges during an ask and restores them when answered', async () => {
    const { ops, command } = await walked();
    const prevBridge = globalThis.impeccableBadges;
    const prevAction = { ...chrome.action };
    const prevQuery = chrome.tabs.query;
    const bridgeCalls = [];
    const tabBadges = new Map([
      [101, { text: '5', color: '#ffba00', textColor: '#0b0903' }],
      [102, { text: '', color: '#ffba00', textColor: '#0b0903' }],
    ]);
    let globalText = '';
    globalThis.impeccableBadges = {
      setAsk(badge) { bridgeCalls.push(badge); },
      hasTab() { return false; },
    };
    chrome.tabs.query = async () => [{ id: 101 }, { id: 102 }, { id: 103 }];
    chrome.action.setBadgeText = async ({ text, tabId }) => {
      if (typeof tabId === 'number') tabBadges.set(tabId, { ...(tabBadges.get(tabId) ?? {}), text });
      else globalText = text;
    };
    chrome.action.setBadgeBackgroundColor = async ({ color, tabId }) => {
      if (typeof tabId === 'number') tabBadges.set(tabId, { ...(tabBadges.get(tabId) ?? {}), color });
    };
    chrome.action.setBadgeTextColor = async ({ color, tabId }) => {
      if (typeof tabId === 'number') tabBadges.set(tabId, { ...(tabBadges.get(tabId) ?? {}), textColor: color });
    };
    chrome.action.getBadgeText = async ({ tabId } = {}) => (typeof tabId === 'number' && tabBadges.has(tabId) ? tabBadges.get(tabId).text : globalText);
    chrome.action.getBadgeBackgroundColor = async ({ tabId } = {}) => (typeof tabId === 'number' ? tabBadges.get(tabId)?.color ?? null : null);
    chrome.action.getBadgeTextColor = async ({ tabId } = {}) => (typeof tabId === 'number' ? tabBadges.get(tabId)?.textColor ?? null : null);
    try {
      const click = ops.mouse({ action: 'click', x: 5, y: 5, ask: { kind: 'delete', what: 'Delete item' } });
      await settle(10);
      assert.equal(globalText, '!');
      assert.deepEqual(bridgeCalls, [{ text: '!', color: '#f59e0b', textColor: '#0b0903' }]);
      assert.deepEqual(tabBadges.get(101), { text: '!', color: '#f59e0b', textColor: '#0b0903' }, 'overrides count badge');
      assert.deepEqual(tabBadges.get(102), { text: '!', color: '#f59e0b', textColor: '#0b0903' }, 'overrides empty 0-finding badge');
      assert.equal(tabBadges.has(103), false, 'unscanned tab inherits global badge without creating a per-tab override');

      assert.equal(await command('no'), true);
      await assert.rejects(click, { name: 'Declined' });
      await settle(5);
      assert.equal(globalText, '');
      assert.deepEqual(bridgeCalls.at(-1), null);
      assert.deepEqual(tabBadges.get(101), { text: '5', color: '#ffba00', textColor: '#0b0903' }, 'restores count badge');
      assert.deepEqual(tabBadges.get(102), { text: '', color: '#ffba00', textColor: '#0b0903' }, 'restores clean-scan badge');
    } finally {
      globalThis.impeccableBadges = prevBridge;
      Object.assign(chrome.action, prevAction);
      chrome.tabs.query = prevQuery;
    }
  });

  // Once a walk ends, the tab is the person's (8 Dec ruling): its end says what the persona typed in, by the fields' names
  // (read as typing starts, never their text), as the page may still save it. Nothing is read of the page after Stop.
  it('says at its end what the persona typed in, by the fields’ names only, reading nothing after Stop', async () => {
    const { ops, current, rearm, dispatch, command } = await walked();
    await ops.close().catch(() => undefined);
    rearm();
    dispatch({ type: 'handoff', handoff: { persona: { name: 'Mira', role: '' }, errand: { name: '', goal: 'Look around.', doneWhen: [] }, site: 'http://localhost:3000' } });
    await ops.open({ url: 'http://localhost:3000/', name: 'Mira' });
    page.seen = {};
    const was = answers['Runtime.evaluate'];
    // Each name read: typing reads where it starts and where focus ended up; a key that puts text in or takes it out
    // (Space, Enter, an emoji of two code units, Backspace) reads one; a key that only moves reads none (Greptile on #1960).
    const named = ['Email', 'Email', 'Email', 'Email', 'Note', 'Note', '', 'Code'];
    let asked = 0;
    answers['Runtime.evaluate'] = (params) => (/function fieldName/.test(params.expression) ? { result: { value: named[asked++] } } : was(params));
    try {
      await ops.keyboard({ action: 'type', text: 'mira@example.com' });
      await ops.keyboard({ action: 'press', key: 'Space' });
      await ops.keyboard({ action: 'press', key: 'Enter' });
      await ops.keyboard({ action: 'press', key: 'ArrowLeft' });
      await ops.keyboard({ action: 'press', key: '😀' });
      await ops.keyboard({ action: 'press', key: 'Backspace' });
      await ops.keyboard({ action: 'type', text: 'hello' });
      assert.equal(asked, 8, 'each field’s name read as typing starts and ends, and for each key that edits');
      const from = sent.length;
      await command('stop');
      await settle(20);
      // Focus moved while "hello" went in (from a field with no name to Code): there may be more, and the end says so.
      assert.deepEqual([current().state, current().left, current().leftMore], ['stopped', ['Email', 'Note', '', 'Code'], true]);
      assert.equal(sent.slice(from).includes('Runtime.evaluate'), false, 'nothing of the page read after Stop');
    } finally {
      answers['Runtime.evaluate'] = was;
    }
  });

  // A field the page helper filled (typeInto, through evaluate) is said at the end too, by the name another element gives
  // it (aria-labelledby) where it has no label of its own (Greptile on #1960), and one it refused as a secret is not.
  // fieldName runs here as the page would run it.
  for (const [answer, left, more] of [[{ typed: 'tomorrow' }, ['Delivery date'], false], [{ blocked: 'secret' }, undefined, undefined]]) it(`says at its end a field the page helper ${answer.typed ? 'filled, by the name another element gives it' : 'refused, as none'}`, async () => {
    const { ops, current, rearm, dispatch, command } = await walked();
    await ops.close().catch(() => undefined);
    rearm();
    dispatch({ type: 'handoff', handoff: { persona: { name: 'Mira', role: '' }, errand: { name: '', goal: 'Look around.', doneWhen: [] }, site: 'http://localhost:3000' } });
    await ops.open({ url: 'http://localhost:3000/', name: 'Mira' });
    const { walk: now } = await import('../extension/walks/driver.js');
    now.named = true;
    page.seen = {};
    const was = answers['Runtime.evaluate'];
    const label = { innerText: 'Delivery date' };
    const field = { localName: 'input', shadowRoot: null, labels: [], getAttribute: (name) => (name === 'aria-labelledby' ? 'when' : null), ownerDocument: { getElementById: (id) => (id === 'when' ? label : null) } };
    answers['Runtime.evaluate'] = (params) => {
      if (/function fieldName/.test(params.expression)) return { result: { value: vm.runInNewContext(params.expression, { document: { activeElement: field, body: {} } }) } };
      if (/typeInto/.test(params.expression)) return { result: { value: answer } };
      return was(params);
    };
    try {
      await ops.evaluate({ helper: 'typeInto', args: ['When', 'tomorrow', false] });
      await command('stop');
      await settle(20);
      assert.deepEqual([current().state, current().left, current().leftMore], ['stopped', left, more]);
    } finally {
      answers['Runtime.evaluate'] = was;
    }
  });

  // A rich-text editor keeps its field in a frame (TinyMCE's srcdoc body, whose origin Chrome names `://`): with no field
  // in the top document, the page helper runs in a frame the top document can read, never in one on another origin, a
  // sandboxed one or one drawn scaled, and its boxes come back in the top viewport. The script that types checks its
  // access itself (the frame may have moved to another origin since), and a pause while its world is made types nothing.
  // Catches a type step that finds nothing in a frame, so its keys never go anywhere.
  it('fills a field in a frame the page can read when the top document has none, never one on another origin', async () => {
    const { ops, rearm, dispatch, command } = await walked();
    await ops.close().catch(() => undefined);
    rearm();
    dispatch({ type: 'handoff', handoff: { persona: { name: 'Mira', role: '' }, errand: { name: '', goal: 'Look around.', doneWhen: [] }, site: 'http://localhost:3000' } });
    await ops.open({ url: 'http://localhost:3000/', name: 'Mira' });
    page.seen = {};
    const kept = { tree: answers['Page.getFrameTree'], world: answers['Page.createIsolatedWorld'], evaluate: answers['Runtime.evaluate'], box: answers['DOM.getBoxModel'], resolve: answers['DOM.resolveNode'], call: answers['Runtime.callFunctionOn'] };
    const owners = { ads: 6, sandboxed: 7, editor: 8, scaled: 9 };
    // The editor drawn as laid out (300 by 150); the scaled frame at half that size.
    const boxes = { 8: [20, 300, 320, 300, 320, 450, 20, 450], 9: [20, 500, 170, 500, 170, 575, 20, 575] };
    const tried = [];
    const typedIn = [];
    let held = null;
    Object.assign(answers, {
      'Page.getFrameTree': () => ({ frameTree: { frame: { id: 'main', loaderId: 'l1', url: 'http://localhost:3000/', securityOrigin: 'http://localhost:3000' }, childFrames: [{ frame: { id: 'ads', url: 'https://ads.example/' } }, { frame: { id: 'sandboxed', url: 'about:srcdoc', securityOrigin: '://' } }, { frame: { id: 'scaled', url: 'about:srcdoc', securityOrigin: '://' } }, { frame: { id: 'editor', url: 'about:srcdoc', securityOrigin: '://' } }] } }),
      'Page.createIsolatedWorld': (params) => {
        if (!owners[params.frameId]) return kept.world(params);
        tried.push(params.frameId);
        const world = { executionContextId: 30 + owners[params.frameId] };
        return held ? new Promise((resolve) => { held = () => resolve(world); }) : world;
      },
      'DOM.getFrameOwner': ({ frameId }) => ({ backendNodeId: owners[frameId] }),
      'DOM.resolveNode': ({ backendNodeId }) => ({ object: { objectId: `frame-${backendNodeId}` } }),
      // Only the editor's and the scaled frame's documents are readable from the top: the others are another origin's.
      'Runtime.callFunctionOn': ({ objectId }) => ({ result: { value: [`frame-${owners.editor}`, `frame-${owners.scaled}`].includes(objectId) ? [300, 150] : null } }),
      'DOM.getBoxModel': ({ backendNodeId }) => ({ model: { content: boxes[backendNodeId] ?? [0, 0, 1, 0, 1, 1, 0, 1] } }),
      'Runtime.evaluate': (params) => {
        if (!/function typeInto/.test(params.expression)) return kept.evaluate(params);
        if (params.contextId > 30) typedIn.push(params);
        return { result: { value: params.contextId === 30 + owners.editor ? { typed: 'hello there', target: { x: 8, y: 8, width: 280, height: 100 }, point: { x: 20, y: 58 }, view: { width: 300, height: 150 } } : null } };
      },
    });
    try {
      const filled = await ops.evaluate({ helper: 'typeInto', args: ['editor', 'hello there', true] });
      assert.deepEqual(filled.value, { typed: 'hello there', target: { x: 28, y: 308, width: 280, height: 100 }, point: { x: 40, y: 358 } });
      assert.deepEqual(tried, ['editor'], 'never run in a frame the top document cannot read, nor one drawn scaled');
      // Run as the frame would run it once it is on another origin: nothing of its document is touched.
      let read = 0;
      const moved = { parent: { get document() { throw new Error('Blocked a frame from accessing a cross-origin frame.'); } }, document: { get activeElement() { read += 1; return null; }, querySelectorAll: () => { read += 1; return []; } } };
      assert.equal(vm.runInNewContext(typedIn.at(-1).expression, moved), null);
      assert.equal(read, 0, 'the helper never runs in a frame on another origin');
      // Paused while the editor's world is made: the helper never runs there.
      tried.length = 0;
      typedIn.length = 0;
      held = true;
      const filling = ops.evaluate({ helper: 'typeInto', args: ['editor', 'hello there', true] });
      for (let turn = 0; turn < 50 && held === true; turn++) await settle(1);
      assert.equal(typeof held, 'function', 'the editor\'s world is being made');
      await command('pause');
      held();
      await settle(20);
      assert.deepEqual(typedIn, [], 'nothing typed while paused');
      await command('resume');
      await Promise.race([filling.catch(() => undefined), settle(200)]);
    } finally {
      Object.assign(answers, { 'Page.getFrameTree': kept.tree, 'Page.createIsolatedWorld': kept.world, 'Runtime.evaluate': kept.evaluate, 'DOM.getBoxModel': kept.box, 'DOM.resolveNode': kept.resolve, 'Runtime.callFunctionOn': kept.call });
      delete answers['DOM.getFrameOwner'];
    }
  });

  // Space or Enter on a button or a checkbox puts no text in a field: the end never says it typed in one (Greptile on
  // #1960; a false claim is worse than a miss). fieldName runs here as the page would run it.
  it('says nothing typed for Space or Enter on a button or a checkbox', async () => {
    const { ops, current, rearm, dispatch, command } = await walked();
    await ops.close().catch(() => undefined);
    rearm();
    dispatch({ type: 'handoff', handoff: { persona: { name: 'Mira', role: '' }, errand: { name: '', goal: 'Look around.', doneWhen: [] }, site: 'http://localhost:3000' } });
    await ops.open({ url: 'http://localhost:3000/', name: 'Mira' });
    page.seen = {};
    const was = answers['Runtime.evaluate'];
    const control = (localName, type, label) => ({ localName, type, shadowRoot: null, labels: [], isContentEditable: false, getAttribute: (name) => (name === 'aria-label' ? label : name === 'type' ? type : null) });
    let focused = null;
    answers['Runtime.evaluate'] = (params) => (/function fieldName/.test(params.expression) ? { result: { value: vm.runInNewContext(params.expression, { document: { activeElement: focused, body: {} } }) } } : was(params));
    try {
      focused = control('button', 'submit', 'Submit');
      await ops.keyboard({ action: 'press', key: 'Enter' });
      focused = control('input', 'checkbox', 'Remember me');
      await ops.keyboard({ action: 'press', key: 'Space' });
      focused = control('textarea', undefined, 'Note');
      await ops.keyboard({ action: 'press', key: 'Enter' });
      // A type Chrome doesn't know is a text field to it (el.type 'text'), and is named (Greptile on #1960).
      focused = { ...control('input', 'text', 'Coupon'), getAttribute: (name) => (name === 'aria-label' ? 'Coupon' : name === 'type' ? 'coupon' : null) };
      await ops.keyboard({ action: 'press', key: 'x' });
      // A frame's body: the field where it is editable (a rich-text editor's), nothing where it is not.
      const frameOf = (body) => ({ ...control('iframe', undefined, null), contentDocument: { activeElement: body, body } });
      focused = frameOf({ ...control('body', undefined, 'Story'), isContentEditable: false });
      await ops.keyboard({ action: 'press', key: 'x' });
      focused = frameOf({ ...control('body', undefined, 'Editor'), isContentEditable: true });
      await ops.keyboard({ action: 'press', key: 'x' });
      await command('stop');
      await settle(20);
      assert.deepEqual([current().state, current().left], ['stopped', ['Note', 'Coupon', 'Editor']]);
    } finally {
      answers['Runtime.evaluate'] = was;
    }
  });

  // A pause that comes while the page helper fills a field: its name is never read while the person holds the tab
  // (Greptile on #1960).
  it('reads no field name once a pause comes while the page helper fills a field', async () => {
    const { ops, rearm, dispatch, command } = await walked();
    await ops.close().catch(() => undefined);
    rearm();
    dispatch({ type: 'handoff', handoff: { persona: { name: 'Mira', role: '' }, errand: { name: '', goal: 'Look around.', doneWhen: [] }, site: 'http://localhost:3000' } });
    await ops.open({ url: 'http://localhost:3000/', name: 'Mira' });
    const { walk: now } = await import('../extension/walks/driver.js');
    now.named = true;
    page.seen = {};
    const was = answers['Runtime.evaluate'];
    let release = null;
    let names = 0;
    answers['Runtime.evaluate'] = (params) => {
      if (/function fieldName/.test(params.expression)) { names += 1; return { result: { value: 'When' } }; }
      if (/typeInto/.test(params.expression)) return new Promise((resolve) => { release = () => resolve({ result: { value: { typed: 'tomorrow' } } }); });
      return was(params);
    };
    try {
      const filling = ops.evaluate({ helper: 'typeInto', args: ['When', 'tomorrow', false] });
      for (let turn = 0; turn < 50 && !release; turn++) await settle(1);
      assert.ok(release, 'the helper is filling the field');
      await command('pause');
      release();
      await settle(20);
      assert.equal(names, 0, 'no name read while paused');
      await command('resume');
      await Promise.race([filling.catch(() => undefined), settle(200)]);
    } finally {
      answers['Runtime.evaluate'] = was;
    }
  });

  // Ended by Cancel on Chrome's debugging bar, the end says the same; and a pause while a field's name is read lets no key
  // through (Greptile on this PR).
  it('says what the persona typed after Cancel on Chrome’s bar, and types and keeps nothing when paused while a name is read', async () => {
    const { ops, current, rearm, dispatch, command } = await walked();
    await ops.close().catch(() => undefined);
    rearm();
    dispatch({ type: 'handoff', handoff: { persona: { name: 'Mira', role: '' }, errand: { name: '', goal: 'Look around.', doneWhen: [] }, site: 'http://localhost:3000' } });
    await ops.open({ url: 'http://localhost:3000/', name: 'Mira' });
    page.seen = {};
    const was = answers['Runtime.evaluate'];
    let go = null;
    answers['Runtime.evaluate'] = (params) => {
      if (!/function fieldName/.test(params.expression)) return was(params);
      if (go === false) return { result: { value: 'Message' } };
      // The read a pause cuts short names another field: it was never typed in, so the end never names it (Greptile).
      return new Promise((resolve) => { go = () => resolve({ result: { value: 'Draft' } }); });
    };
    try {
      const from = sent.length;
      const typing = ops.keyboard({ action: 'type', text: 'hi' }).then(() => 'typed', (err) => err.name);
      for (let turn = 0; turn < 50 && !go; turn++) await settle(1);
      await command('pause');
      go();
      await typing;
      assert.equal(sent.slice(from).some((m) => m.startsWith('Input.')), false, 'no key after the pause');
      await command('resume');
      go = false;
      await ops.keyboard({ action: 'type', text: 'hi' });
      const { walk: now } = await import('../extension/walks/driver.js');
      for (const listener of listeners.detach) listener({ tabId: now.tabId }, 'canceled_by_user');
      await settle(20);
      assert.deepEqual(current().left, ['Message']);
    } finally {
      answers['Runtime.evaluate'] = was;
    }
  });

  // Last, as it ends the walk: a frame already running when Chrome hands it over, which the guard can't be put on, ends
  // the walk rather than let it drive beside an unguarded frame (cross-model floor read on #1950).
  it('ends the walk when a frame already running can’t be guarded', async () => {
    const { ops, current, rearm, dispatch } = await walked();
    await ops.close().catch(() => undefined);
    rearm();
    dispatch({ type: 'handoff', handoff: { persona: { name: 'Mira', role: '' }, errand: { name: '', goal: 'Look around.', doneWhen: [] }, site: 'http://localhost:3000' } });
    await ops.open({ url: 'http://localhost:3000/', name: 'Mira' });
    const real = chrome.debugger.sendCommand;
    chrome.debugger.sendCommand = async (target, method, params) => {
      if (target.sessionId === 'late' && method === 'Fetch.enable') throw new Error('refused');
      return real(target, method, params);
    };
    try {
      // On whichever tab the walk has now, this late in the suite.
      const { walk: now } = await import('../extension/walks/driver.js');
      for (const listener of listeners['debugger-event']) listener({ tabId: now.tabId }, 'Target.attachedToTarget', { sessionId: 'late', targetInfo: { type: 'iframe', targetId: 'T-late' }, waitingForDebugger: false });
      await settle(20);
      assert.deepEqual([current().state, current().failure?.reason], ['failed', 'unguarded']);
    } finally {
      chrome.debugger.sendCommand = real;
    }
  });

  // The network rules spare, in the walked tab, what the walk's own host sends: a name, so its other ports and
  // subdomains too. Those frames are left to the Fetch hold, which judges exact origins in the page's process and in a
  // frame's own: the rules' exemption never lets one write anywhere the hold wouldn't.
  it('holds a frame on a host the network rules spare by its exact origin, in the page’s process or its own', async (t) => {
    // A clock of its own, past any press an earlier test's clock left: no press is the person's here.
    t.mock.timers.enable({ apis: ['Date'], now: Date.now() + 3_600_000 });
    const { command, current, ops, rearm, dispatch } = await walked();
    // A walk of its own, and a fresh one left for the tests after: a sign-in the walk already let go of isn't paused at again.
    const fresh = async () => {
      await ops.close().catch(() => undefined);
      rearm();
      dispatch({ type: 'handoff', handoff: { persona: { name: 'Mira', role: '' }, errand: { name: '', goal: 'Look around.', doneWhen: [] }, site: 'http://localhost:3000' } });
      await ops.open({ url: 'http://localhost:3000/', name: 'Mira', signInPage: true }).catch(() => undefined);
    };
    await fresh();
    // On whichever tab the walk has now, this late in the suite.
    const { walk: now } = await import('../extension/walks/driver.js');
    const tab = now.tabId;
    fireOn(tab, 'Page.frameNavigated', { frame: { id: 'main', loaderId: 'spared', url: 'http://localhost:3000/' } });
    await settle(5);
    const onSession = [];
    const real = chrome.debugger.sendCommand;
    chrome.debugger.sendCommand = async (target, method, params) => { onSession.push([target.sessionId ?? null, method]); return real(target, method, params); };
    const frameFire = (sessionId, method, params) => { for (const listener of listeners['debugger-event']) listener({ tabId: tab, sessionId }, method, params); };
    const answer = async (sessionId, url) => {
      const from = onSession.length;
      const params = { requestId: `x-${from}`, resourceType: 'XHR', frameId: 'child', request: { method: 'POST', url } };
      if (sessionId) frameFire(sessionId, 'Fetch.requestPaused', params);
      else fireOn(tab, 'Fetch.requestPaused', params);
      await settle(5);
      return onSession.slice(from).filter(([sid, m]) => sid === sessionId && m.startsWith('Fetch.')).map(([, m]) => m);
    };
    try {
      for (const [moment, exempt, sib] of [['walking', 'FRAMES', 'sib'], ['paused at a sign-in', 'FRAMES_OUT', 'sib2']]) {
        if (moment === 'paused at a sign-in') {
          page.seen = { password: true };
          await command('pause');
          await command('resume');
          assert.deepEqual([current().state, current().held], ['paused', 'sign-in']);
        }
        fireOn(tab, 'Target.attachedToTarget', { sessionId: sib, targetInfo: { type: 'iframe', targetId: `T-${sib}`, url: 'http://app.localhost:3000/widget' }, waitingForDebugger: true });
        await settle(5);
        const rules = chrome.declarativeNetRequest.rules.filter((rule) => rule.condition.tabIds?.includes(tab) && rule.condition.excludedInitiatorDomains);
        assert.ok(rules.some((rule) => rule.condition.excludedInitiatorDomains.includes('localhost')), `${moment}: ${exempt} spares what localhost sends`);
        // localhost:4000 in the page's process, app.localhost:3000 in its own: both under the spared name.
        for (const [sessionId, origin] of [[null, 'http://localhost:4000'], [sib, 'http://app.localhost:3000']]) {
          assert.deepEqual(await answer(sessionId, `${origin}/collect`), ['Fetch.failRequest'], `${moment}: ${origin} writing to itself is refused`);
          assert.deepEqual(await answer(sessionId, 'http://localhost:3000/api/x'), ['Fetch.fulfillRequest'], `${moment}: ${origin} writing to the walk’s site is held`);
        }
      }
    } finally {
      chrome.debugger.sendCommand = real;
      page.seen = {};
      await fresh();
    }
  });

  it('clears a stale per-tab ask badge on restart even when get-state already tracked the tab without refreshing its badge', async () => {
    const prevBridge = globalThis.impeccableBadges;
    const prevAction = { ...chrome.action };
    const prevQuery = chrome.tabs.query;
    const tabBadges = new Map([[201, '!'], [202, '3'], [203, '!']]);
    let globalText = '!';
    const refreshed = new Set([202]);
    // Tab 201 was tracked via get-state (hasTab=false, hasBadgedTab=false); tab 202 was refreshed in this worker;
    // tab 203 gets scanned while getBadgeText is in flight so cleanup must not clobber the fresh count.
    globalThis.impeccableBadges = {
      setAsk() {},
      hasTab(id) { return refreshed.has(id); },
      hasBadgedTab(id) { return refreshed.has(id); },
    };
    chrome.tabs.query = async () => [{ id: 201 }, { id: 202 }, { id: 203 }];
    chrome.action.getBadgeText = async ({ tabId } = {}) => {
      if (tabId === 203) {
        refreshed.add(203);
        tabBadges.set(203, '4');
        return '!';
      }
      return typeof tabId === 'number' ? (tabBadges.get(tabId) ?? '') : globalText;
    };
    chrome.action.setBadgeText = async ({ text, tabId }) => {
      if (typeof tabId === 'number') tabBadges.set(tabId, text);
      else globalText = text;
    };
    try {
      await import('../extension/walks/toolbar.js?stale-cleanup-test=1');
      await settle(15);
      assert.equal(globalText, '', 'clears stale global ask badge');
      assert.equal(tabBadges.get(201), '', 'clears stale per-tab ask badge on get-state-only tab');
      assert.equal(tabBadges.get(202), '3', 'leaves refreshed scan badge intact');
      assert.equal(tabBadges.get(203), '4', 'does not clobber a scan badge written while cleanup was awaiting');
    } finally {
      globalThis.impeccableBadges = prevBridge;
      Object.assign(chrome.action, prevAction);
      chrome.tabs.query = prevQuery;
    }
  });
});

// The badge's own script, on a stand-in page: the glow on a walk of the person's own tab, and when it goes.
describe('walk glow', () => {
  // After the worker's tests have put a stand-in Chrome in place: the badge's module hangs on the driver's.
  const badge = () => import('../extension/walks/badge.js');
  // `observer`: a Chrome with its visibility check (IntersectionObserver v2). `css`: a node's computed style, as the page
  // left it; `cover`: what is under a press other than the badge.
  const page = async ({ observer = true } = {}) => {
    const { badgeInPage } = await badge();
    const clock = { now: 0 };
    const ticks = [];
    const watchers = [];
    const pressed = [];
    const node = (tag) => ({
      tag, style: {}, dataset: {}, isConnected: false, children: [], listeners: {}, css: {},
      append(...kids) { for (const kid of kids) { kid.isConnected = true; kid.parentNode = this; this.children.push(kid); } },
      remove() { this.isConnected = false; }, setAttribute() {}, addEventListener(type, listener) { this.listeners[type] = listener; },
      attachShadow() { this.shadow = node('#shadow'); return this.shadow; },
      getBoundingClientRect() { return { left: parseFloat(this.style.left) || 0, top: parseFloat(this.style.top) || 0, width: 100, height: 30 }; },
    });
    const root = node('html');
    const at = { cover: null };
    const context = {
      document: { createElement: node, documentElement: root, elementFromPoint: () => at.cover ?? host() }, CSSStyleSheet: class { replaceSync() {} },
      Date: { now: () => clock.now }, performance: { now: () => clock.now }, setInterval: (fn) => { ticks.push(fn); return 1; }, clearInterval() {}, innerWidth: 800, innerHeight: 600, addEventListener() {},
      getComputedStyle: (one) => ({ opacity: '1', visibility: 'visible', transform: 'none', filter: 'none', clipPath: 'none', maskImage: 'none', mixBlendMode: 'normal', zoom: '1', pointerEvents: 'auto', ...one.css }),
      bind: (what) => pressed.push(what),
      ...(observer ? {
        IntersectionObserver: class { constructor(report) { this.report = report; watchers.push(this); } observe() {} takeRecords() { return []; } disconnect() {} },
        IntersectionObserverEntry: class { get isVisible() { return true; } },
      } : {}),
    };
    vm.runInNewContext(`(${badgeInPage})('bind', 3000, 1500)`, context);
    const glow = () => root.children.find((child) => child.tag === 'impeccable-walk-glow');
    const host = () => root.children.find((child) => child.tag === 'impeccable-walk');
    const shows = () => Boolean(glow()?.isConnected && glow().style.visibility !== 'hidden');
    // Chrome's word on the badge: wholly on screen, and seen (nothing over it, nothing fading it) or not.
    const see = (visible) => { for (const watcher of watchers) watcher.report([{ isVisible: visible, intersectionRatio: 1 }]); };
    // A person's press on the badge's No, Yes (or Continue) or Stop, at a point on it.
    const press = (button) => {
      const [no, yes, stop] = host().shadow.children[0].children.slice(3);
      ({ no, yes, stop })[button].listeners.click({ isTrusted: true, detail: 1, clientX: 700, clientY: 560 });
    };
    return { api: context.__impeccableWalkBadge, clock, tick: () => ticks.forEach((fn) => fn()), shows, see, press, pressed, host, at };
  };
  const walking = { title: '', sub: '', stop: 'Stop', resume: '', state: 'walking', step: 1, glow: true };

  it('shows while walking, takes no clicks, and is out of every picture', async () => {
    const { api, shows } = await page();
    api.set(walking);
    assert.equal(shows(), true);
    api.veil(true);
    assert.equal(shows(), false, 'hidden for a picture');
    api.veil(false);
    assert.equal(shows(), true);
  });

  for (const [label, end] of [
    ['the person takes over', ({ api }) => api.set({ ...walking, state: 'takeover', glow: false })],
    ['the walk ends', ({ api }) => api.remove()],
    ['the debugger leaves without a word', ({ clock, tick }) => { clock.now += 1600; tick(); }],
  ]) {
    it(`goes when ${label}`, async () => {
      const at = await page();
      at.api.set(walking);
      end(at);
      assert.equal(at.shows(), false);
    });
  }

  const view = (state, extra = {}) => ({ state, who: { name: 'Ines' }, steps: [], ask: null, ...extra });
  for (const [label, shown, adopted, glow] of [
    ['walking the person’s tab', view('walking'), true, true],
    ['asking on it', view('walking', { ask: { kind: 'pay', what: 'Pay $12' } }), true, true],
    ['paused', view('paused'), true, false],
    ['taken over', view('takeover'), true, false],
    ['walking a tab of its own', view('walking'), false, true],
  ]) {
    it(`${glow ? 'glows' : 'does not glow'} ${label}`, async () => { assert.equal((await badge()).badgeState(shown, adopted).glow, glow); });
  }

  // Catches a hostile page fading the badge or sliding it under its own control, so a person's click there says Yes.
  const asking = { title: 'Asking', sub: 'Delete the to-do', stop: 'Stop', resume: 'Yes', go: 'yes', no: 'No', state: 'asking', step: 2, glow: true, fit: { w: 800, h: 600 } };
  for (const [label, spoil, sent, options] of [
    ['seen whole and on top for a moment', () => {}, ['yes']],
    ['pressed before a moment has passed', ({ clock }) => { clock.now = 200; }, []],
    ['a new question, pressed at once', ({ api }) => api.set({ ...asking, sub: 'Pay $12' }), []],
    ['covered or faded, as Chrome sees it', ({ see }) => see(false), []],
    ['faded by the page’s own styles', ({ host }) => { host().css = { opacity: '0.01' }; }, []],
    ['moved from where it was put', ({ host }) => { host().getBoundingClientRect = () => ({ left: 20, top: 20, width: 100, height: 30 }); }, []],
    ['under something else at the press', ({ at }) => { at.cover = {}; }, []],
    ['in a Chrome with no visibility check', () => {}, [], { observer: false }],
  ]) {
    it(`${sent.length ? 'says' : 'says nothing for'} Yes on the badge ${label}`, async () => {
      const at = await page(options);
      at.api.set(asking);
      at.see(true);
      at.clock.now = 1000;
      spoil(at);
      at.press('yes');
      assert.deepEqual(at.pressed, sent);
    });
  }

  it('takes No and Stop on the badge whether or not it can be seen', async () => {
    const at = await page();
    at.api.set(asking);
    at.see(false);
    at.press('no');
    at.press('stop');
    assert.deepEqual(at.pressed, ['no', 'stop']);
  });

  it('names Continue apart at a sign-in pause, pressing the same command', async () => {
    const { badgeState } = await badge();
    const [plain, signIn] = [view('paused'), view('paused', { held: 'sign-in' })].map((one) => badgeState(one));
    assert.notEqual(signIn.resume, plain.resume);
    assert.equal(signIn.go, plain.go);
    assert.equal(signIn.signIn, true);
    assert.equal(plain.signIn, undefined);
    assert.match(signIn.title, /sign-in/i);
    assert.match(signIn.sub, /I’ve signed in/);
    const at = await page();
    at.api.set({ ...signIn, fit: { w: 1200, h: 800 } });
    assert.equal(at.host().dataset.signin, 'yes');
    assert.equal(at.host().style.top, '18px');
  });
});

// Only a real Chrome lays the badge out. Catches a question that runs off a narrow page and takes No, Yes and Stop with it, and
// a Yes taken for a question the person could not read whole.
describe('walk badge on a narrow page', () => {
  it('asks a question whole, wrapped on a phone, and leaves one too long for the screen to the panel', async () => {
    const { badgeInPage, badgeState } = await import('../extension/walks/badge.js');
    const { default: puppeteer } = await import('puppeteer');
    const browser = await puppeteer.launch({ headless: true, pipe: true, args: ['--host-resolver-rules=MAP * ~NOTFOUND'] });
    try {
      const open = async (what, w = 390, h = 844, wider = false) => {
        const page = await browser.newPage();
        await page.setViewport({ width: w, height: h, isMobile: true });
        // A phone's page, and one laid out wider than its screen (a table, a wide image): `innerWidth` is then the layout's,
        // not the screen's.
        await page.setContent(`<!doctype html><meta name="viewport" content="width=device-width, initial-scale=1">${wider ? '<div style="width:700px;height:10px"></div>' : ''}`);
        await page.evaluate((source) => {
          const attach = Element.prototype.attachShadow;
          const roots = [];
          globalThis.pressed = [];
          globalThis.bind = (word) => { globalThis.pressed.push(word); };
          Element.prototype.attachShadow = function (init) { const root = attach.call(this, init); roots.push(root); return root; };
          (0, eval)(`(${source})`)('bind', 60_000, 60_000);
          const pill = () => roots.map((root) => root.querySelector('.pill')).find(Boolean);
          globalThis.says = () => pill().innerText;
          globalThis.where = () => [...pill().querySelectorAll('button')].filter((button) => !button.hidden).map((button) => {
            const { left, right, top, bottom } = button.getBoundingClientRect();
            const box = pill().getBoundingClientRect();
            const inside = left >= box.left && top >= box.top && right <= box.right && bottom <= box.bottom;
            // On screen: what shows, which on a phone can be narrower than the page's layout (`innerWidth`).
            const shows = globalThis.visualViewport ?? { offsetLeft: 0, offsetTop: 0, width: innerWidth, height: innerHeight };
            return { says: button.textContent, left, right, top, bottom, on: inside && left >= shows.offsetLeft && top >= shows.offsetTop && right <= shows.offsetLeft + shows.width && bottom <= shows.offsetTop + shows.height };
          });
          globalThis.pillBox = () => { const { left, right, top, bottom } = pill().getBoundingClientRect(); return { left, right, top, bottom }; };
        }, String(badgeInPage));
        // `fit` is the tab's own size (badge.js push), a desktop window's on a phone journey, never the phone's.
        const ask = (width, question = what, panelOpen = false) => page.evaluate((state) => globalThis.__impeccableWalkBadge.set(state),
          { ...badgeState({ state: 'walking', who: { name: 'Ines' }, steps: [], ask: { kind: 'delete', what: question } }, panelOpen), fit: { w: width, h: 1180 } });
        await ask(w);
        const where = () => page.evaluate(() => globalThis.where());
        const press = async (box) => { await page.mouse.click((box.left + box.right) / 2, (box.top + box.bottom) / 2); return page.evaluate(() => globalThis.pressed); };
        // A Yes counts only once the badge has been in plain sight for a moment: pressed until it does.
        const pressYes = async () => { const yes = (await where()).at(-2); for (const end = Date.now() + 10_000; !(await press(yes)).includes('yes') && Date.now() < end;) await new Promise((resolve) => { setTimeout(resolve, 100); }); return page.evaluate(() => globalThis.pressed); };
        return { page, ask, where, press, pressYes, says: () => page.evaluate(() => globalThis.says()) };
      };

      const whole = await open('Pay $12');
      const at = await whole.where();
      assert.equal(at.length, 3);
      assert.ok(at.every(({ on }) => on));
      // The page can style the badge's host, and insist: nothing it says of its size or its insides moves a button.
      for (const [style, part = ''] of [['content: ""; display: block; height: 10px', '::before'], ['content: ""; float: left; width: 12px; height: 12px', '::before'], ...['display: flex; width: 900px', 'display: grid; width: 40px', 'display: flex; height: 20px', 'display: grid; height: 400px; align-items: center', 'padding: 9px 30px', 'border: 12px solid', 'columns: 2; height: 10px', 'writing-mode: vertical-rl', 'text-indent: 30px'].map((one) => [one])]) {
        for (const insist of ['', ' !important']) {
          await whole.page.evaluate((css, of) => {
            const sheet = document.querySelector('#page-says') ?? document.head.appendChild(Object.assign(document.createElement('style'), { id: 'page-says' }));
            sheet.textContent = `impeccable-walk${of} { ${css} }`;
          }, style.split(';').map((one) => one + insist).join(';'), part);
          assert.deepEqual(await whole.where(), at, `${part} ${style}${insist}`);
        }
      }
      await whole.press(at[0]);
      await whole.pressYes();
      assert.deepEqual(await whole.press(at[2]), ['no', 'yes', 'stop']);
      await whole.page.close();

      // Too wide for one line on a phone: it wraps, the question whole and No, Yes and Stop on screen, and a Yes counts
      // (on a phone journey Yes ran off the right edge, past reach). Down to 320, and on a page laid out wider
      // than the screen.
      for (const [what, w, wider] of [['Delete the to-do “Buy oat milk and bread”', 390], ['Place the order '.repeat(12), 390], ['x'.repeat(200), 390], ['Delete the to-do “Buy oat milk and bread”', 320], ['Delete the to-do “Buy oat milk and bread”', 390, true]]) {
        const long = await open(what, w, 844, wider);
        const on = await long.where();
        assert.deepEqual(on.map(({ says, on: shown }) => [says, shown]), [['No', true], ['Yes', true], ['Stop', true]], `${w}${wider ? ' wider' : ''}: ${what}`);
        assert.ok((await long.says()).replace(/\s+/g, '').includes(what.replace(/\s+/g, '')), 'the question whole');
        assert.deepEqual(await long.pressYes(), ['yes']);
        await long.page.close();
      }

      // A short question puts the badge by the right edge; the next, longer one that fits wrapped is measured from the left
      // edge, never in the narrow width the last one left it, so it keeps its Yes (Greptile on this PR).
      const after = await open('Pay $12', 320);
      await after.ask(1180, 'Delete the to-do “Buy oat milk and bread”');
      // Wrapped, it takes the whole room the screen gives (its width less 32), never the narrower width the last one left it.
      const wrapped = await after.page.evaluate(() => globalThis.pillBox());
      assert.equal(Math.round(wrapped.right - wrapped.left), 320 - 32, 'a wrapped question takes the whole room');
      assert.deepEqual((await after.where()).map(({ says, on: shown }) => [says, shown]), [['No', true], ['Yes', true], ['Stop', true]], 'a longer question after a short one');
      assert.deepEqual(await after.pressYes(), ['yes']);
      await after.page.close();

      // Too long for the screen even wrapped: only Stop, and none of the question, so nothing on it is a Yes.
      const tooLong = 'Delete the to-do “Buy oat milk and bread” '.repeat(40);
      // It says how to reach the panel only while that is closed, and Stop keeps its place beside either line.
      for (const w of [280, 320, 390]) {
        const told = await open(tooLong, w, 480);
        for (const [panelOpen, line] of [[false, 'Click the Impeccable icon to answer'], [true, 'Read in panel']]) {
          await told.ask(w, undefined, panelOpen);
          assert.ok((await told.says()).includes(line), line);
          assert.deepEqual((await told.where()).map(({ says, on }) => [says, on]), [['Stop', true]], `${line} at ${w}`);
        }
        await told.page.close();
      }
      const long = await open(tooLong, 320, 480);
      const [stop, ...others] = await long.where();
      assert.deepEqual([stop.on, others], [true, []], 'only Stop is offered');
      assert.ok(!(await long.says()).includes(tooLong.slice(0, 6)), 'no part of a question it cannot show whole');
      await new Promise((resolve) => { setTimeout(resolve, 800); });
      const box = await long.page.evaluate(() => globalThis.pillBox());
      for (let x = box.left + 4; x < stop.left; x += 12) await long.press({ left: x, right: x, top: box.top, bottom: box.bottom });
      for (const key of ['Tab', 'Enter', 'Space']) await long.page.keyboard.press(key);
      assert.ok(!(await long.page.evaluate(() => globalThis.pressed)).some((word) => word !== 'stop'), 'nothing on it is a Yes');
      await long.page.close();

      // Room for it later: still the panel's. The next question is asked here again.
      const grown = await open(tooLong, 320, 480);
      await grown.page.setViewport({ width: 900, height: 844, isMobile: true });
      await grown.ask(900);
      assert.deepEqual((await grown.where()).map(({ says }) => says), ['Stop']);
      await grown.ask(900, 'Delete the to-do “Water the plants”');
      assert.equal((await grown.where()).length, 3);
      assert.deepEqual(await grown.pressYes(), ['yes']);
      await grown.page.close();

      // A page's own fonts, under every name it might try, change nothing about the badge.
      const fonts = await open('Pay $12');
      const before = await fonts.where();
      const font = readFileSync(path.join(ROOT, 'extension/fonts/jetbrainsmono.ttf')).toString('base64');
      const pageUses = await fonts.page.evaluate(async (data) => {
        const src = `url(data:font/ttf;base64,${data})`;
        const names = ['system-ui', '"system-ui"', 'sans-serif', '"sans-serif"', '"Avenir Next"', '"Segoe UI"', '"Helvetica Neue"', 'Arial'];
        const style = document.createElement('style');
        style.textContent = names.map((name) => `@font-face { font-family: ${name}; src: ${src}; size-adjust: 400%; ascent-override: 300%; font-weight: 100 900; }`).join('');
        const line = document.createElement('span');
        line.style.font = '12px Arial';
        line.textContent = 'Pay $12';
        document.body.append(line);
        const plain = line.getBoundingClientRect().width;
        document.head.append(style);
        await Promise.all([...document.fonts].map((face) => face.load()));
        await new Promise((resolve) => { requestAnimationFrame(() => requestAnimationFrame(resolve)); });
        return line.getBoundingClientRect().width > plain * 2;
      }, font);
      assert.equal(pageUses, true, 'the page itself draws with them');
      assert.deepEqual(await fonts.where(), before);
      assert.ok((await fonts.pressYes()).includes('yes'));
    } finally {
      await browser.close();
    }
  });
});

describe('derived extension manifests', () => {
  const files = (folder) => [folder, ...readdirSync(path.join(ROOT, 'extension', folder), { recursive: true }).map((file) => `${folder}/${file}`)];

  it('leaves walks and the account out of Firefox', () => {
    const firefox = firefoxManifest(MANIFEST);
    assert.deepEqual(firefox.permissions.filter((permission) => [...WALK_PERMISSIONS, 'identity'].includes(permission)), []);
    for (const key of ['side_panel', 'content_scripts', 'externally_connectable', 'key']) assert.equal(key in firefox, false, key);
    assert.deepEqual(readdirSync(FIREFOX(), { recursive: true }).filter((file) => /^(walks|account)\b|^background\/chrome-worker\.js$|popup\/(account|words)\.js$/.test(file)), []);
  });

  it('ships walks in the store build, held to production hosts, with dev hosts off and the agent\'s line on', () => {
    const store = STORE();
    const manifest = JSON.parse(readFileSync(path.join(store, 'manifest.json'), 'utf8'));
    const shipped = readdirSync(store, { recursive: true });
    assert.deepEqual(files('walks').filter((file) => !shipped.includes(file)), [], 'every walk file');
    assert.equal(isStoreFile('outing.json'), false, 'a browser test\'s outing.json');
    assert.deepEqual(moduleReferences(store, manifest.background.service_worker).filter((file) => !existsSync(path.join(store, file))), []);
    const walkMatches = manifest.content_scripts.filter((entry) => entry.js.some((file) => file.startsWith('walks/'))).flatMap((entry) => entry.matches);
    assert.deepEqual(walkMatches.filter((match) => /staging|localhost/.test(match)), []);
    assert.equal('key' in manifest, false);
    assert.match(readFileSync(path.join(store, 'shared/build.js'), 'utf8'), /devHosts: false, agent: true/);
  });

  // Chrome stops the worker after a short quiet time and starts it again for the next message. Some code runs the
  // first time only: a worker that imports JSON never starts again, and nothing in the extension answers from then on.
  it('starts its worker again each time Chrome has stopped it', async () => {
    const { default: puppeteer } = await import('puppeteer');
    const browser = await puppeteer.launch({ headless: true, pipe: true, enableExtensions: [STORE()], args: ['--host-resolver-rules=MAP * ~NOTFOUND'] });
    try {
      const isWorker = (target) => target.type() === 'service_worker' && target.url().endsWith('/background/chrome-worker.js');
      const { host } = new URL((await browser.waitForTarget(isWorker)).url());
      const page = await browser.newPage();
      await page.goto(`chrome-extension://${host}/popup/settings.html`);
      const ask = () => page.evaluate(() => chrome.runtime.sendMessage({ account: 'status' }).then((answer) => typeof answer, (error) => error.message));
      assert.equal(await ask(), 'object');
      for (const time of ['first', 'second']) {
        const running = await browser.waitForTarget(isWorker);
        const gone = new Promise((resolve) => { browser.on('targetdestroyed', (target) => { if (target === running) resolve(); }); });
        await (await running.worker()).close();
        await gone;
        assert.equal(await ask(), 'object', `stopped a ${time} time`);
      }
    } finally {
      await browser.close();
    }
  });
});

// Chrome's permission warnings (developer.chrome.com, "Permissions list" and "Permission warning guidelines"): the
// permissions below show none. Any other permission, and any host, counts as one. An update that adds a warning
// switches the extension off until the person accepts it: walks add the four of driving a tab. The account (in the
// store build since REN-2932) adds two more in the same prompt: the notice when an agent asks for a journey, and the
// line to Loop for Live and to the CLI for the person's own agent (account/live/loop.js, walks/agent.js).
describe('extension install warnings', () => {
  const SILENT = ['activeTab', 'alarms', 'declarativeNetRequestWithHostAccess', 'identity', 'offscreen', 'scripting', 'sidePanel', 'storage'];
  /** As published in 1.4.0, the version people have installed. */
  const PUBLISHED = { permissions: ['activeTab', 'scripting', 'storage', 'webNavigation', 'offscreen'], host_permissions: ['<all_urls>'] };
  const warned = (manifest) => manifest.permissions.filter((permission) => !SILENT.includes(permission)).sort();
  const hosts = (manifest) => [...(manifest.host_permissions ?? []), ...(manifest.content_scripts ?? []).flatMap((entry) => entry.matches)];

  const GAINED = ['debugger', 'downloads', 'tabGroups', 'tabs'];
  for (const [label, manifest, account] of [['loaded unpacked', MANIFEST, ['nativeMessaging']], ['the store build', storeManifest(MANIFEST), ['nativeMessaging']]]) {
    it(`asks for no warning 1.4.0 did not but walks': ${label}`, () => {
      assert.deepEqual(warned(manifest), [...warned(PUBLISHED), ...GAINED, ...account].sort());
      // 1.4.0 has every site, so any content script's pages are already in its warning.
      assert.ok(hosts(PUBLISHED).includes('<all_urls>') || hosts(manifest).every((host) => hosts(PUBLISHED).includes(host)));
      assert.deepEqual(manifest.host_permissions, PUBLISHED.host_permissions);
      assert.equal('optional_permissions' in manifest, false);
    });
  }
});

