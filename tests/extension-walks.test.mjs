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
    ['capabilities', 'worker.js', /const CAN = (.+);/, "['tab', 'ask', 'go', 'upload', 'hold', 'submit-ask', 'helpers', 'hears', 'cover']"],
    ['most other sites a walk may go to', 'guard.js', /const MAX_OTHER_SITES = (.+);/, '8'],
  ]) {
    it(`keeps the ${what}`, () => { assert.equal(source(file).match(pattern)?.[1], expected); });
  }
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
  // through to them. The person's own agent keeps the staging app it may use (REN-2053).
  it('keeps our own app out of the sites a walk may be on, but the staging app for the person’s own agent', () => {
    const own = ['https://app.impeccable.style', 'https://impeccable.reviews', 'https://app.impeccable-staging.style', 'http://api.localhost:8794'];
    assert.deepEqual(admit('http://localhost:3000/', [...own, 'https://shop.example']).allowed, ['http://localhost:3000', 'https://shop.example']);
    assert.deepEqual(admit('http://localhost:3000/', own, true).allowed, ['http://localhost:3000', 'https://app.impeccable-staging.style']);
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

  // A changed element whose class Vite's CSS Modules renamed (`_card_a1b2c_12`), in a real Chrome: its selectors are the
  // browser's to read. Catches one no longer found, a selector widened past its other parts, and a plain match replaced.
  it('finds a changed element by the class name Vite gave it, only where its own selector finds nothing', async () => {
    const { helpers } = await import('../extension/walks/page-helpers.js');
    const { default: puppeteer } = await import('puppeteer');
    const browser = await puppeteer.launch({ headless: true });
    try {
      const page = await browser.newPage();
      const named = (name) => `:is(.${name},[class^="${name}_"],[class*=" ${name}_"])`;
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
      ]) {
        await page.setContent(`<!doctype html><body>${body}</body>`);
        const marker = `&${selector}`;
        assert.deepEqual(await page.evaluate(helpers.locateChange, [marker], 5), top === null ? null : { top, bottom: top + 50, markers: [marker] }, label);
      }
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
  const titles = [];
  globalThis.chrome = {
    runtime: {
      id: 'ext', onMessage: event('message'), onConnect: event('connect'), onInstalled: event('installed'), onStartup: event('startup'),
      getURL: (file) => `chrome-extension://ext/${file}`, async sendMessage() {}, getManifest: () => MANIFEST,
    },
    action: { async setPopup({ popup }) { toolbar.push({ popup }); }, async setBadgeText() {}, async setBadgeBackgroundColor() {}, async setTitle({ title }) { titles.push(title); } },
    debugger: { onEvent: event('debugger-event'), onDetach: event('detach') },
    storage: { session: area(), local: area(), sync: { async get(defaults) { return defaults; } } },
    tabs: { onRemoved: event('removed'), onReplaced: event('replaced'), onCreated: event('created'), onUpdated: event('updated'), async sendMessage() {} },
    sidePanel: { async open() {}, async setPanelBehavior({ openPanelOnActionClick }) { toolbar.push({ openPanelOnActionClick }); } },
    // The walked tab's frames: the top document alone, unless a test gives it more.
    webNavigation: { frames: [{ frameId: 0, parentFrameId: -1 }], async getAllFrames() { return this.frames; }, onCommitted: event('committed') },
    // The extension's own cover, and its blank fields for a sign-in's still, run in the top document (frame 0); nothing else answers.
    scripting: {
      async executeScript({ target, func, args: callArgs }) {
        if (['coverSecrets', 'coverHolds', 'blankFields'].includes(func?.name)) return [{ frameId: 0, result: 0 }];
        const frames = Array.isArray(target?.frameIds)
          ? chrome.webNavigation.frames.filter((f) => target.frameIds.includes(f.frameId))
          : chrome.webNavigation.frames;
        if (func?.name === 'probeFrameBind') {
          for (const f of frames) {
            const cdpId = f.cdpFrameId ?? (f.frameId === 0 ? 'main' : `frame-${f.frameId}`);
            for (const listener of listeners['debugger-event'] ?? []) {
              listener({ tabId: 11 }, 'Runtime.executionContextCreated', {
                context: { id: 100 + f.frameId, origin: 'chrome-extension://ext', auxData: { type: 'isolated', frameId: cdpId } },
              });
            }
          }
          return frames.map((f) => ({ frameId: f.frameId, result: `${callArgs?.[0]}:${f.frameId}` }));
        }
        if (['armClosedRootGuard', 'finishClosedRootGuard'].includes(func?.name)) {
          if (func?.name === 'armClosedRootGuard') {
            for (const f of frames) {
              const cdpId = f.cdpFrameId ?? (f.frameId === 0 ? 'main' : `frame-${f.frameId}`);
              for (const listener of listeners['debugger-event'] ?? []) {
                listener({ tabId: 11 }, 'Runtime.executionContextCreated', {
                  context: { id: 100 + f.frameId, origin: 'chrome-extension://ext', auxData: { type: 'isolated', frameId: cdpId } },
                });
              }
            }
          }
          return frames.map((f) => ({
            frameId: f.frameId,
            documentId: `doc-${f.frameId}`,
            result: { ok: true, token: callArgs?.[0], docToken: `${callArgs?.[0]}:${f.frameId}`, closedTainted: false, hasClosedRoots: false },
          }));
        }
        if (func?.name === 'cancelClosedRootGuard') return [];
        return [];
      },
    },
    // Chrome's session rules (net-hold.js), with the two a walk left before this worker restarted.
    declarativeNetRequest: {
      rules: [{ id: 20541 }, { id: 20542 }],
      async getSessionRules() { return this.rules; },
      async updateSessionRules({ removeRuleIds = [], addRules = [] }) { this.rules = [...this.rules.filter((rule) => !removeRuleIds.includes(rule.id)), ...addRules]; },
    },
  };
  const loaded = import('../extension/walks/worker.js');

  it('clears the network rules a walk left when the worker starts', async () => {
    await loaded;
    await new Promise((resolve) => setImmediate(resolve));
    assert.deepEqual(chrome.declarativeNetRequest.rules, []);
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

  // The server walks the person's Chrome only with a helper that says it holds every write.
  it('says in its hello that it holds the tab’s writes, and which page helpers it carries', async () => {
    await loaded;
    const ws = sockets.at(-1);
    const heard = [];
    Object.assign(ws, { readyState: 1, send: (text) => heard.push(JSON.parse(text)) });
    ws.onopen();
    assert.ok(heard[0].hello.can.includes('hold'));
    assert.equal(heard[0].hello.version, MANIFEST.version);
    // Which page helpers it carries: the hash of the two files as they are, so a server can tell an older set.
    const [helperFile, consentFile] = ['page-helpers.js', 'consent-rules.js'].map((f) => readFileSync(path.join(ROOT, 'extension/walks', f), 'utf8'));
    const hashed = createHash('sha256').update(helperFile.slice(0, helperFile.indexOf('\n/** This file'))).update(consentFile).digest('hex').slice(0, 16);
    assert.equal(heard[0].hello.helpers, hashed);
  });

  it('keeps the toolbar icon on the side panel through a walk and after it, never a popup', async () => {
    await loaded;
    // The server calls the walk off.
    sockets.at(-1).onclose({ reason: 'cancelled' });
    assert.deepEqual(toolbar, [{ openPanelOnActionClick: true }]);
    assert.equal('default_popup' in MANIFEST.action, false);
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
    'Runtime.evaluate': (params) => {
      const expr = String(params?.expression ?? '');
      const tok = expr.match(/\)\("([^"]+)"/)?.[1];
      if (expr.includes('verifyClosedGuardInExtWorld') && tok) {
        const fid = Number.isInteger(params?.contextId) && params.contextId >= 100 ? params.contextId - 100 : 0;
        return { result: { value: { ok: true, docToken: `${tok}:${fid}` } } };
      }
      if (expr.includes('armTreeGuardInWorld') && tok) return { result: { value: { armed: true, token: tok, overflow: false } } };
      if (expr.includes('finishTreeGuardInWorld') && tok) return { result: { value: { status: 'empty', token: tok, checkAll: false, rootTitleSecret: false } } };
      if (expr.includes('sealTreeGuardInWorld') && tok) return { result: { value: { ok: true, token: tok } } };
      if (expr.includes('cancelTreeGuardInWorld')) return { result: { value: undefined } };
      return { result: { value: page.seen } };
    },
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
    const CHROME_DEBUGGER_DOMAINS = new Set(['Accessibility', 'Audits', 'CacheStorage', 'Console', 'CSS', 'Database', 'Debugger', 'DOM', 'DOMDebugger', 'DOMSnapshot', 'Emulation', 'Fetch', 'Input', 'Inspector', 'IO', 'Log', 'Network', 'Overlay', 'Page', 'Performance', 'Profiler', 'Runtime', 'Security', 'ServiceWorker', 'Storage', 'Target', 'Tracing', 'WebAudio', 'WebAuthn']);
    Object.assign(chrome.debugger, {
      async attach() {}, async detach() {},
      async sendCommand(target, method, params) {
        const domain = String(method ?? '').split('.')[0];
        if (!CHROME_DEBUGGER_DOMAINS.has(domain)) throw new Error(`Unsupported chrome.debugger domain: ${method}`);
        if (method === 'Accessibility.getPartialAXTree') throw new Error('Forbidden secret-rereading command: Accessibility.getPartialAXTree');
        sent.push(method);
        args.push(params);
        return (answers[method] ?? (() => ({})))(params, target);
      },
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
    const prevFrames = chrome.webNavigation.frames;
    chrome.webNavigation.frames = [{ frameId: 0, parentFrameId: -1, cdpFrameId: 'main' }, { frameId: 1, parentFrameId: 0, cdpFrameId: 'own' }];
    const frameOwners = { own: 60, away: 70, inside: 80 };
    Object.assign(answers, {
      'Page.getFrameTree': () => ({ frameTree: { frame: { id: 'main', loaderId: 'l1', url: 'http://localhost:3000/' }, childFrames: [{ frame: { id: 'own', url: 'http://localhost:3000/pay' } }, { frame: { id: 'away', url: 'https://cards.example/' } }, { frame: { id: 'inside', url: 'http://localhost:3000/card' } }] } }),
      'Accessibility.getFullAXTree': (params) => ({ nodes: params?.frameId === 'own' ? inner : params?.frameId ? [text('1', 'another site')] : top }),
      'DOM.getFrameOwner': ({ frameId }) => (frameOwners[frameId] ? { backendNodeId: frameOwners[frameId] } : {}),
      'DOM.resolveNode': ({ backendNodeId }) => (elements[backendNodeId] ? { object: { objectId: `node-${backendNodeId}` } } : {}),
      'Runtime.callFunctionOn': ({ objectId, functionDeclaration, arguments: fnArgs }) => {
        const id = Number(String(objectId ?? '').replace('node-', ''));
        const el = elements[id];
        if (!el) return { result: { value: null } };
        if (String(functionDeclaration ?? '').includes('classifyNodeInWorld')) {
          const attrs = el.attributes ?? [];
          const marked = attrs.some((a, i) => i % 2 === 0 && (a === 'data-impeccable-secret-field' || a === 'data-impeccable-secret-maybe'));
          const val = (k) => { for (let i = 0; i + 1 < attrs.length; i += 2) if (attrs[i] === k) return attrs[i + 1]; return ''; };
          const label = String(fnArgs?.[1]?.value ?? '');
          const secret = marked || val('type') === 'password' || /(?:one-time-code|cc-)/.test(val('autocomplete')) || /password|card number/i.test(`${val('placeholder')} ${label}`);
          return { result: { value: { secret, marked } } };
        }
        return { result: { value: false } };
      },
      'Runtime.releaseObject': () => ({}),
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
      // A frame inside the card field goes with it, never read (Codex on #2002).
      assert.deepEqual(args.slice(at).filter((_, i) => sent[at + i] === 'Accessibility.getFullAXTree').map((p) => p?.frameId ?? 'top'), ['top', 'own']);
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
      chrome.webNavigation.frames = prevFrames;
      Object.assign(answers, was);
      for (const key of ['Accessibility.getFullAXTree', 'DOM.describeNode', 'DOM.getFrameOwner', 'DOM.resolveNode', 'Runtime.callFunctionOn', 'Runtime.releaseObject', 'DOM.getBoxModel']) if (!(key in was)) delete answers[key];
    }
  });

  // REN-3303 & REN-3304: marked wrappers/shadow hosts, unmarked card/PIN/code fields, fixed-point value & reference
  // scrubbing, redacted-iframe blocking, frame lifecycle validation, shallow DOM reads, guard cleanup, and VM guard checks.
  it('redacts marked secret wrappers, unmarked card or code fields, derived names, and fails closed on guard errors', async () => {
    const { ops } = await walked();
    page.seen = {};
    const text = (id, name) => ({ nodeId: id, role: { value: 'StaticText' }, name: { value: name }, childIds: [] });
    const tree = [
      { nodeId: '1', role: { value: 'RootWebArea' }, name: { value: 'Checkout' }, childIds: ['2', '4', '6', '7', '8', '9', '10', '11', '12', '13', '15', '16', '17', '18', '19', '21', '22', '23', '24', '25', '26', '27', '28', '29', '30', '31', '32', '33', '34', '35', '36', '37', '38', '39', '40', '41', '42', '43', '44', '45', '46', '47', '48', '49', '50', '51'] },
      // Marked non-field wrapper around card digits (`<div data-impeccable-secret-field><span>4242 ...</span></div>`).
      { nodeId: '2', role: { value: 'generic' }, name: { value: '4242 4242 4242 4242' }, backendDOMNodeId: 200, childIds: ['3'] },
      text('3', '4242 4242 4242 4242'),
      // Marked shadow host wrapping a plain unmarked `<input>`.
      { nodeId: '4', role: { value: 'generic' }, backendDOMNodeId: 201, childIds: ['5'] },
      { nodeId: '5', role: { value: 'textbox' }, name: { value: 'Account' }, value: { value: '5555 5555' }, backendDOMNodeId: 202, childIds: [] },
      // Unmarked verification-code, card-number, CC number, Card verification number, Authenticator code, CVV2, Exp date, Cardholder, Security PIN, standalone PIN, and `cvc_field` across input/textarea/contenteditable/ARIA textbox.
      { nodeId: '6', role: { value: 'textbox' }, name: { value: 'Verification code' }, value: { value: '918273' }, backendDOMNodeId: 203, childIds: [] },
      { nodeId: '7', role: { value: 'textbox' }, name: { value: 'Card number' }, value: { value: '4111 1111' }, backendDOMNodeId: 204, childIds: [] },
      { nodeId: '8', role: { value: 'textbox' }, name: { value: 'CVV2' }, value: { value: '739' }, backendDOMNodeId: 205, childIds: [] },
      { nodeId: '16', role: { value: 'textbox' }, name: { value: 'Exp date' }, value: { value: '09/29' }, backendDOMNodeId: 213, childIds: [] },
      { nodeId: '17', role: { value: 'textbox' }, name: { value: 'Cardholder' }, value: { value: 'ADA LOVELACE' }, backendDOMNodeId: 214, childIds: [] },
      { nodeId: '18', role: { value: 'textbox' }, name: { value: 'Security PIN' }, value: { value: '4821' }, backendDOMNodeId: 215, childIds: [] },
      { nodeId: '22', role: { value: 'textbox' }, name: { value: 'PIN' }, value: { value: '7741' }, backendDOMNodeId: 219, childIds: [] },
      { nodeId: '23', role: { value: 'textbox' }, name: { value: 'Code' }, value: { value: '884' }, backendDOMNodeId: 220, childIds: [] },
      { nodeId: '29', role: { value: 'textbox' }, name: { value: 'CC number' }, value: { value: '4916 1111' }, backendDOMNodeId: 227, childIds: [] },
      { nodeId: '30', role: { value: 'textbox' }, name: { value: 'Card verification number' }, value: { value: '842' }, backendDOMNodeId: 228, childIds: [] },
      { nodeId: '31', role: { value: 'textbox' }, name: { value: 'Authenticator code' }, value: { value: '654321' }, backendDOMNodeId: 229, childIds: [] },
      { nodeId: '33', role: { value: 'textbox' }, name: { value: 'Number' }, value: { value: '5425 2334' }, backendDOMNodeId: 231, childIds: [] },
      { nodeId: '34', role: { value: 'textbox' }, name: { value: 'Number' }, value: { value: '3714 4963' }, backendDOMNodeId: 232, childIds: [] },
      // Round 5 P1-5: "PIN (optional)", "Verification number", bare "Expiry", "MM/YY".
      { nodeId: '35', role: { value: 'textbox' }, name: { value: 'PIN (optional)' }, value: { value: '9301' }, backendDOMNodeId: 233, childIds: [] },
      { nodeId: '36', role: { value: 'textbox' }, name: { value: 'Verification number' }, value: { value: '629104' }, backendDOMNodeId: 234, childIds: [] },
      { nodeId: '37', role: { value: 'textbox' }, name: { value: 'Expiry' }, value: { value: '11/28' }, backendDOMNodeId: 235, childIds: [] },
      { nodeId: '38', role: { value: 'textbox' }, name: { value: 'MM/YY' }, value: { value: '12/30' }, backendDOMNodeId: 236, childIds: [] },
      // Round 5 P1-2: button labelled by hidden unmarked container (backend 237) wrapping a marked/secret descendant.
      { nodeId: '39', role: { value: 'button' }, name: { value: 'Hidden container 7171 8282' }, properties: [{ name: 'labelledby', value: { type: 'idrefList', relatedNodes: [{ backendDOMNodeId: 237 }] } }], backendDOMNodeId: 238, childIds: [] },
      // Ordinary non-secret fields (including `Postcard number`, `Pin note`, `CC email`, `Pin to top`, `Map pin`) that must NOT be redacted.
      { nodeId: '9', role: { value: 'textbox' }, name: { value: 'Postal code' }, value: { value: '94107' }, backendDOMNodeId: 206, childIds: [] },
      { nodeId: '10', role: { value: 'textbox' }, name: { value: 'Promo code' }, value: { value: 'SAVE10' }, backendDOMNodeId: 207, childIds: [] },
      { nodeId: '11', role: { value: 'textbox' }, name: { value: 'Card title' }, value: { value: 'Q4 roadmap' }, backendDOMNodeId: 208, childIds: [] },
      { nodeId: '24', role: { value: 'textbox' }, name: { value: 'Postcard number' }, value: { value: 'PC-88' }, backendDOMNodeId: 221, childIds: [] },
      { nodeId: '25', role: { value: 'textbox' }, name: { value: 'Pin note' }, value: { value: 'Top of list' }, backendDOMNodeId: 222, childIds: [] },
      { nodeId: '32', role: { value: 'textbox' }, name: { value: 'CC email' }, value: { value: 'ada@example.com' }, backendDOMNodeId: 230, childIds: [] },
      { nodeId: '40', role: { value: 'textbox' }, name: { value: 'One-time PIN' }, value: { value: '839201' }, backendDOMNodeId: 240, childIds: [] },
      { nodeId: '41', role: { value: 'textbox' }, name: { value: 'SMS PIN' }, value: { value: '771920' }, backendDOMNodeId: 241, childIds: [] },
      { nodeId: '42', role: { value: 'textbox' }, name: { value: 'Pin to top' }, value: { value: 'Featured' }, backendDOMNodeId: 242, childIds: [] },
      { nodeId: '43', role: { value: 'textbox' }, name: { value: 'Map pin' }, value: { value: 'Pier 39' }, backendDOMNodeId: 243, childIds: [] },
      // Numbered OTP / card identifiers and reversed card-label phrases across input, textarea, contenteditable, and ARIA textbox (Round 9 P1-2).
      { nodeId: '46', role: { value: 'textbox' }, name: { value: 'Digit 1' }, value: { value: '9' }, backendDOMNodeId: 246, childIds: [] },
      { nodeId: '47', role: { value: 'textbox' }, name: { value: 'Digit 2' }, value: { value: '4' }, backendDOMNodeId: 247, childIds: [] },
      { nodeId: '48', role: { value: 'textbox' }, name: { value: 'Part 1' }, value: { value: '4111' }, backendDOMNodeId: 248, childIds: [] },
      { nodeId: '49', role: { value: 'textbox' }, name: { value: 'Number on card' }, value: { value: '5105 1051' }, backendDOMNodeId: 249, childIds: [] },
      { nodeId: '50', role: { value: 'textbox' }, name: { value: 'Name on card' }, value: { value: 'GRACE HOPPER' }, backendDOMNodeId: 250, childIds: [] },
      { nodeId: '51', role: { value: 'textbox' }, name: { value: 'Text on card' }, value: { value: 'Happy birthday' }, backendDOMNodeId: 251, childIds: [] },
      // Superseded `name.sources` carrying secret text from a hidden marked container + unused AX metadata must be stripped and tainted (Round 8 P1-3).
      {
        nodeId: '44',
        role: { value: 'button' },
        chromeRole: { value: 9 },
        ignoredReasons: [{ name: 'hidden', value: { type: 'idrefList', relatedNodes: [{ backendDOMNodeId: 200, text: 'SUP_IGNORED_SECRET' }] } }],
        name: {
          value: 'Continue',
          sources: [
            { type: 'attribute', attribute: 'aria-label', attributeValue: { type: 'string', value: 'Continue' } },
            { type: 'relatedElement', superseded: true, nativeSource: 'label', nativeSourceValue: { type: 'string', value: 'SUP_NATIVE_SECRET_4499', relatedNodes: [{ backendDOMNodeId: 218 }] } },
          ],
        },
        description: { value: 'DESC_SECRET_4499', sources: [{ type: 'attribute', attributeValue: { type: 'string', value: 'DESC_ATTR_SECRET_4499' } }] },
        backendDOMNodeId: 244,
        childIds: [],
      },
      // Unflagged button with diagnostic `name.sources` must still have `sources`, `description`, and `chromeRole` stripped by the explicit output schema (Round 8 P1-3).
      {
        nodeId: '45',
        role: { value: 'button' },
        chromeRole: { value: 9 },
        name: {
          value: 'Help',
          sources: [{ type: 'attribute', superseded: true, attributeValue: { type: 'string', value: 'UNFLAGGED_SUP_SOURCE_5599' } }],
        },
        description: { value: 'UNFLAGGED_DESC_5599' },
        backendDOMNodeId: 245,
        childIds: [],
      },
      // Race case (REN-3304): autocomplete="cc-number" stripped right after getFullAXTree so DOM.describeNode sees plain INPUT.
      { nodeId: '12', role: { value: 'textbox' }, name: { value: '4000 0000 0000 0002' }, value: { value: '4000 0000 0000 0002' }, backendDOMNodeId: 209, childIds: [] },
      // Derived ancestor name (P1-5) + multi-hop reference (Round 2 P1-2): container wraps secret span, button references container.
      { nodeId: '13', role: { value: 'button' }, name: { value: 'Use card 6011 9999' }, backendDOMNodeId: 210, childIds: ['14'] },
      { nodeId: '14', role: { value: 'StaticText' }, name: { value: '6011 9999' }, backendDOMNodeId: 211, childIds: [] },
      { nodeId: '26', role: { value: 'button' }, name: { value: 'Confirm 6011 9999' }, properties: [{ name: 'labelledby', value: { type: 'idrefList', relatedNodes: [{ backendDOMNodeId: 210 }] } }], backendDOMNodeId: 223, childIds: [] },
      // Outside control referencing a secret node via labelledby relatedNodes.
      { nodeId: '15', role: { value: 'button' }, name: { value: 'Pay 4242 4242 4242 4242' }, properties: [{ name: 'labelledby', value: { type: 'idrefList', relatedNodes: [{ backendDOMNodeId: 200 }] } }], backendDOMNodeId: 212, childIds: [] },
      // Contenteditable ancestor textbox containing a marked secret span (Round 2 P1-1): textbox value must be stripped too.
      { nodeId: '19', role: { value: 'textbox' }, name: { value: 'Notes 3782 1111' }, value: { value: 'Prefix 3782 1111' }, properties: [{ name: 'editable', value: { type: 'string', value: 'richtext' } }, { name: 'focusable', value: { type: 'booleanOrUndefined', value: true } }, { name: 'valuetext', value: { type: 'string', value: '3782 1111' } }], backendDOMNodeId: 216, childIds: ['20'] },
      { nodeId: '20', role: { value: 'StaticText' }, name: { value: '3782 1111' }, backendDOMNodeId: 217, childIds: [] },
      // Control referencing a DOM-only flagged backend ID (218) that has NO AX node (Round 2 P1-2).
      { nodeId: '21', role: { value: 'button' }, name: { value: 'Hidden label 9090 1234' }, properties: [{ name: 'labelledby', value: { type: 'idrefList', relatedNodes: [{ backendDOMNodeId: 218 }] } }], backendDOMNodeId: 224, childIds: [] },
      // Marked same-origin iframe (Round 2 P1-6): redacted node must NOT be followed into `frames`.
      { nodeId: '27', role: { value: 'Iframe' }, backendDOMNodeId: 225, childIds: [] },
      // Normal same-origin iframe: still read in `frames`.
      { nodeId: '28', role: { value: 'Iframe' }, backendDOMNodeId: 226, childIds: [] },
    ];
    const elements = {
      200: { nodeName: 'DIV', attributes: ['data-impeccable-secret-field', ''] },
      201: { nodeName: 'CARD-WIDGET', attributes: ['data-impeccable-secret-field', ''] },
      202: { nodeName: 'INPUT', attributes: ['type', 'text'] },
      203: { nodeName: 'INPUT', attributes: ['type', 'text', 'aria-label', 'Verification code'] },
      204: { nodeName: 'INPUT', attributes: ['type', 'text', 'id', 'x'] },
      205: { nodeName: 'DIV', attributes: ['role', 'textbox', 'aria-label', 'CVV2'] },
      206: { nodeName: 'INPUT', attributes: ['type', 'text', 'name', 'postal_code'] },
      207: { nodeName: 'INPUT', attributes: ['type', 'text', 'name', 'promo_code'] },
      208: { nodeName: 'INPUT', attributes: ['type', 'text', 'aria-label', 'Card title'] },
      209: { nodeName: 'INPUT', attributes: ['type', 'text'] },
      210: { nodeName: 'BUTTON', attributes: [] },
      211: { nodeName: 'SPAN', attributes: ['data-impeccable-secret-field', ''] },
      212: { nodeName: 'BUTTON', attributes: [] },
      213: { nodeName: 'INPUT', attributes: ['type', 'text', 'aria-label', 'Exp date'] },
      214: { nodeName: 'INPUT', attributes: ['type', 'text', 'aria-label', 'Cardholder'] },
      215: { nodeName: 'INPUT', attributes: ['type', 'text', 'aria-label', 'Security PIN'] },
      216: { nodeName: 'DIV', attributes: ['contenteditable', 'true'] },
      217: { nodeName: 'SPAN', attributes: ['data-impeccable-secret-field', ''] },
      219: { nodeName: 'INPUT', attributes: ['type', 'text', 'aria-label', 'PIN'] },
      220: { nodeName: 'INPUT', attributes: ['type', 'text', 'name', 'cvc_field'] },
      221: { nodeName: 'INPUT', attributes: ['type', 'text', 'aria-label', 'Postcard number'] },
      222: { nodeName: 'INPUT', attributes: ['type', 'text', 'aria-label', 'Pin note'] },
      223: { nodeName: 'BUTTON', attributes: [] },
      224: { nodeName: 'BUTTON', attributes: [] },
      225: { nodeName: 'IFRAME', attributes: ['data-impeccable-secret-field', ''], frameId: 'secret-frame' },
      226: { nodeName: 'IFRAME', attributes: [], frameId: 'open-frame' },
      227: { nodeName: 'INPUT', attributes: ['type', 'text', 'aria-label', 'CC number'] },
      228: { nodeName: 'TEXTAREA', attributes: ['aria-label', 'Card verification number'] },
      229: { nodeName: 'DIV', attributes: ['contenteditable', 'true', 'role', 'textbox', 'aria-label', 'Authenticator code'] },
      230: { nodeName: 'INPUT', attributes: ['type', 'text', 'aria-label', 'CC email'] },
      231: { nodeName: 'INPUT', attributes: ['type', 'text', 'name', 'CCNumber'] },
      232: { nodeName: 'INPUT', attributes: ['type', 'text', 'name', 'cardnumber'] },
      233: { nodeName: 'INPUT', attributes: ['type', 'text', 'aria-label', 'PIN (optional)'] },
      234: { nodeName: 'INPUT', attributes: ['type', 'text', 'aria-label', 'Verification number'] },
      235: { nodeName: 'INPUT', attributes: ['type', 'text', 'aria-label', 'Expiry'] },
      236: { nodeName: 'INPUT', attributes: ['type', 'text', 'aria-label', 'MM/YY'] },
      238: { nodeName: 'BUTTON', attributes: [] },
      240: { nodeName: 'INPUT', attributes: ['type', 'text', 'aria-label', 'One-time PIN'] },
      241: { nodeName: 'INPUT', attributes: ['type', 'text', 'aria-label', 'SMS PIN'] },
      242: { nodeName: 'INPUT', attributes: ['type', 'text', 'aria-label', 'Pin to top'] },
      243: { nodeName: 'INPUT', attributes: ['type', 'text', 'aria-label', 'Map pin'] },
      244: { nodeName: 'BUTTON', attributes: [] },
      245: { nodeName: 'BUTTON', attributes: [] },
      246: { nodeName: 'INPUT', attributes: ['type', 'text', 'name', 'otp1', 'aria-label', 'Digit 1'] },
      247: { nodeName: 'TEXTAREA', attributes: ['id', 'otp2', 'aria-label', 'Digit 2'] },
      248: { nodeName: 'DIV', attributes: ['contenteditable', 'true', 'id', 'cardNumber1'] },
      249: { nodeName: 'DIV', attributes: ['role', 'textbox', 'aria-label', 'Number on card'] },
      250: { nodeName: 'INPUT', attributes: ['type', 'text', 'aria-label', 'Name on card'] },
      251: { nodeName: 'INPUT', attributes: ['type', 'text', 'aria-label', 'Text on card'] },
    };
    const was = { ...answers };
    const prevFrames = chrome.webNavigation.frames;
    const prevExec = chrome.scripting.executeScript;
    chrome.webNavigation.frames = [{ frameId: 0, parentFrameId: -1, cdpFrameId: 'main' }, { frameId: 1, parentFrameId: 0, cdpFrameId: 'open-frame' }];
    const lifecycleOrder = [];
    const describeParamsSeen = [];
    const cancelledTokens = [];
    const flaggedSet = new Set([200, 209, 211, 217, 218, 225]);
    const containsFlaggedSet = new Set([210, 216, 237]);
    const batchCodes = (objectId, fnArgs, isDirect, isContains) => {
      const oids = [objectId, ...(fnArgs ?? []).slice(1).map((a) => a?.objectId)];
      return oids.map((oid) => {
        const n = Number(String(oid ?? '').replace(/^el-/, ''));
        return isDirect(n) ? 2 : isContains(n) ? 1 : 0;
      });
    };
    let topToken = null;
    // Execute the REAL production `armTreeGuardInWorld` and `classifyNodeInWorld` in a VM sandbox so the test harness never diverges from production (Round 10 P1-1).
    const unrefTimer = (fn, ms) => { const t = setTimeout(fn, ms); t.unref?.(); return t; };
    const prodSandbox = vm.createContext({
      globalThis: null,
      location: { href: 'http://localhost:3000/', origin: 'http://localhost:3000' },
      document: { firstElementChild: null, getElementById: () => null },
      setTimeout: unrefTimer,
      clearTimeout,
      RegExp,
      Map,
      Set,
      Array,
      String,
      Number,
      Boolean,
      Math,
      Date,
    });
    prodSandbox.globalThis = prodSandbox;
    const wrapMockEl = (el) => {
      const attrs = el.attributes ?? [];
      const map = new Map();
      for (let i = 0; i + 1 < attrs.length; i += 2) map.set(String(attrs[i]).toLowerCase(), String(attrs[i + 1]));
      return {
        nodeType: 1,
        tagName: String(el.nodeName ?? '').toUpperCase(),
        hasAttribute: (k) => map.has(String(k).toLowerCase()),
        getAttribute: (k) => (map.has(String(k).toLowerCase()) ? map.get(String(k).toLowerCase()) : null),
        childNodes: [],
        labels: [],
        getRootNode: () => prodSandbox.document,
        parentNode: null,
        assignedSlot: null,
        host: null,
      };
    };
    const classifyProdEl = (id, functionDeclaration, fnArgs) => {
      const el = elements[id];
      if (!el) return null;
      const fn = vm.runInContext(`(${functionDeclaration})`, prodSandbox);
      return fn.apply(wrapMockEl(el), (fnArgs ?? []).map((a) => a?.value));
    };
    const frameOwners = { 'secret-frame': 225, 'open-frame': 226 };
    Object.assign(answers, {
      'Page.getFrameTree': () => ({ frameTree: { frame: { id: 'main', loaderId: 'l1', url: 'http://localhost:3000/' }, childFrames: [{ frame: { id: 'secret-frame', url: 'http://localhost:3000/secret' } }, { frame: { id: 'open-frame', url: 'http://localhost:3000/open' } }] } }),
      'Accessibility.getFullAXTree': (p) => {
        lifecycleOrder.push(`ax:${p?.frameId ?? 'top'}`);
        return { nodes: p?.frameId === 'secret-frame' ? [text('1', 'LEAKED_IFRAME_SECRET')] : p?.frameId === 'open-frame' ? [{ nodeId: '1', role: { value: 'RootWebArea' }, childIds: ['2'] }, text('2', 'Public frame')] : tree };
      },
      'DOM.getFrameOwner': ({ frameId }) => (frameOwners[frameId] ? { backendNodeId: frameOwners[frameId] } : {}),
      'Runtime.evaluate': (params) => {
        const expr = String(params?.expression ?? '');
        const tok = expr.match(/\)\("([^"]+)"/)?.[1];
        if (expr.includes('verifyClosedGuardInExtWorld') && tok) {
          const fid = Number.isInteger(params?.contextId) && params.contextId >= 100 ? params.contextId - 100 : 0;
          return { result: { value: { ok: true, docToken: `${tok}:${fid}` } } };
        }
        if (expr.includes('armTreeGuardInWorld')) {
          const armedVal = vm.runInContext(expr, prodSandbox);
          if (!topToken) topToken = tok;
          lifecycleOrder.push(`arm:${tok === topToken ? 'top' : 'child'}`);
          return { result: { value: armedVal } };
        }
        if (expr.includes('finishTreeGuardInWorld')) {
          lifecycleOrder.push(`fin:${tok === topToken ? 'top' : 'child'}`);
          return { result: { value: { status: tok === topToken ? 'check' : 'empty', token: tok, checkAll: true, rootTitleSecret: false } } };
        }
        if (expr.includes('sealTreeGuardInWorld')) {
          lifecycleOrder.push(`seal:${tok === topToken ? 'top' : 'child'}`);
          return { result: { value: { ok: true, token: tok } } };
        }
        if (expr.includes('cancelTreeGuardInWorld')) {
          cancelledTokens.push(tok);
          return { result: { value: undefined } };
        }
        return { result: { value: page.seen } };
      },
      'Runtime.releaseObjectGroup': () => ({}),
      'DOM.resolveNode': ({ backendNodeId }) => ({ object: { objectId: `el-${backendNodeId}` } }),
      'Runtime.callFunctionOn': ({ objectId, functionDeclaration, arguments: fnArgs }) => {
        const id = Number(String(objectId ?? '').replace('el-', ''));
        if (String(functionDeclaration ?? '').includes('classifyNodeInWorld')) {
          return { result: { value: classifyProdEl(id, functionDeclaration, fnArgs) } };
        }
        if (String(functionDeclaration ?? '').includes('classifyFlaggedBatchInWorld')) {
          return { result: { value: batchCodes(objectId, fnArgs, (n) => flaggedSet.has(n), (n) => containsFlaggedSet.has(n)) } };
        }
        return { result: { value: { direct: flaggedSet.has(id), containsFlagged: flaggedSet.has(id) || containsFlaggedSet.has(id) } } };
      },
      'Runtime.releaseObject': () => ({}),
      'DOM.describeNode': (params) => {
        describeParamsSeen.push(params);
        return { node: elements[params.backendNodeId] };
      },
    });
    try {
      const { value } = await ops.hear({ what: 'tree' });
      // All included frames (top + non-marked same-origin children) are armed BEFORE the first AX snapshot, and every read frame stays armed until unified final seal (Round 5 P2-6, Round 31 P1-2).
      assert.deepEqual(lifecycleOrder, ['arm:top', 'arm:child', 'ax:top', 'fin:top', 'ax:open-frame', 'fin:child', 'seal:top', 'seal:child']);
      const byId = new Map(value.nodes.map((n) => [n.nodeId, n]));
      assert.doesNotMatch(JSON.stringify(value), /4242|5555|918273|4111|4916 1111|842|654321|739|09\/29|ADA LOVELACE|4821|7741|884|4000 0000|6011 9999|3782 1111|9090 1234|5425 2334|3714 4963|9301|629104|11\/28|12\/30|7171 8282|839201|771920|5105 1051|GRACE HOPPER|SUP_IGNORED_SECRET|SUP_NATIVE_SECRET_4499|DESC_SECRET_4499|DESC_ATTR_SECRET_4499|UNFLAGGED_SUP_SOURCE_5599|UNFLAGGED_DESC_5599|LEAKED_IFRAME_SECRET/);
      assert.deepEqual([byId.get('2').secret, byId.has('3'), byId.get('4').secret, byId.has('5')], [true, false, true, false]);
      assert.deepEqual([byId.get('6').secret, byId.get('7').secret, byId.get('8').secret, byId.get('12').secret, byId.get('16').secret, byId.get('17').secret, byId.get('18').secret, byId.get('22').secret, byId.get('23').secret, byId.get('29').secret, byId.get('30').secret, byId.get('31').secret, byId.get('33').secret, byId.get('34').secret, byId.get('35').secret, byId.get('36').secret, byId.get('37').secret, byId.get('38').secret, byId.get('40').secret, byId.get('41').secret, byId.get('46').secret, byId.get('47').secret, byId.get('48').secret, byId.get('49').secret, byId.get('50').secret], [true, true, true, true, true, true, true, true, true, true, true, true, true, true, true, true, true, true, true, true, true, true, true, true, true]);
      // Contenteditable textbox ancestor of a secret span is promoted to secret with value/name/text properties stripped (P1-1).
      assert.deepEqual([byId.get('19').secret, byId.get('19').value, byId.get('19').name, byId.has('20'), byId.get('19').properties.map((p) => p.name)], [true, undefined, undefined, false, ['editable', 'focusable']]);
      // Ancestor button, multi-hop labelledby button, direct labelledby button, DOM-only labelledby button, hidden-container button, and superseded-source button all scrubbed (P1-2, Round 8 P1-3).
      assert.deepEqual([byId.get('13').name, byId.get('15').name, byId.get('21').name, byId.get('26').name, byId.get('39').name, byId.get('44').name, byId.get('44').description, byId.get('44').chromeRole, byId.get('44').ignoredReasons], [undefined, undefined, undefined, undefined, undefined, undefined, undefined, undefined, undefined]);
      // Unflagged button keeps only its effective name value; diagnostic `sources`, `description`, and `chromeRole` are stripped (Round 8 P1-3).
      assert.deepEqual([byId.get('45').name, byId.get('45').description, byId.get('45').chromeRole], [{ value: 'Help' }, undefined, undefined]);
      // Marked iframe is redacted and NOT followed into `frames`; ordinary same-origin iframe IS read (P1-6).
      assert.equal(byId.get('27').secret, true);
      assert.deepEqual(value.frames.map(([el]) => el), [226]);
      // Document root keeps its title and ordinary fields (including Postcard number, Pin note, CC email, Pin to top, Map pin, Text on card) stay intact (P1-3, P1-7, Round 8 P1-4, Round 9 P1-2).
      assert.equal(byId.get('1').name.value, 'Checkout');
      assert.deepEqual([byId.get('9').value.value, byId.get('10').value.value, byId.get('11').value.value, byId.get('24').value.value, byId.get('25').value.value, byId.get('32').value.value, byId.get('42').value.value, byId.get('43').value.value, byId.get('51').value.value], ['94107', 'SAVE10', 'Q4 roadmap', 'PC-88', 'Top of list', 'ada@example.com', 'Featured', 'Pier 39', 'Happy birthday']);
      // Zero DOM.describeNode calls in hearTree: fields, ancestors, and iframe ownership never import raw DOM attribute arrays over CDP (Round 9 P2-4).
      assert.equal(describeParamsSeen.length, 0, 'hearTree never calls DOM.describeNode or imports raw DOM attribute arrays (Round 9 P2-4)');

      // DOM-only flagged backend ID + marked root/title redaction (Round 4 P1-2) + role-mutated input checked even when AX role is button (Round 7 P1-1).
      const domOnlyTree = [
        { nodeId: '1', role: { value: 'RootWebArea' }, name: { value: 'Secret Account 9876' }, childIds: ['2', '3'] },
        { nodeId: '2', role: { value: 'button' }, name: { value: 'DOM-only 1357 2468' }, properties: [{ name: 'labelledby', value: { type: 'idrefList', relatedNodes: [{ backendDOMNodeId: 218 }] } }], backendDOMNodeId: 224, childIds: [] },
        { nodeId: '3', role: { value: 'button' }, name: { value: 'Flipped input 4111 2222' }, backendDOMNodeId: 209, childIds: [] },
      ];
      answers['Accessibility.getFullAXTree'] = () => ({ nodes: domOnlyTree });
      answers['Runtime.evaluate'] = (p) => {
        const expr = String(p?.expression ?? '');
        const tok = expr.match(/\)\("([^"]+)"/)?.[1];
        if (expr.includes('verifyClosedGuardInExtWorld') && tok) {
          const fid = Number.isInteger(p?.contextId) && p.contextId >= 100 ? p.contextId - 100 : 0;
          return { result: { value: { ok: true, docToken: `${tok}:${fid}` } } };
        }
        if (expr.includes('armTreeGuardInWorld') && tok) return { result: { value: { armed: true, token: tok, overflow: false } } };
        if (expr.includes('finishTreeGuardInWorld') && tok) return { result: { value: { status: 'check', token: tok, checkAll: false, rootTitleSecret: true } } };
        if (expr.includes('collectFlaggedNodesInWorld') && tok) return { result: { objectId: 'flagged-arr' } };
        if (expr.includes('sealTreeGuardInWorld') && tok) return { result: { value: { ok: true, token: tok } } };
        if (expr.includes('cancelTreeGuardInWorld')) return { result: { value: undefined } };
        return { result: { value: page.seen } };
      };
      const domOnly = await ops.hear({ what: 'tree' });
      assert.doesNotMatch(JSON.stringify(domOnly.value), /1357 2468|4111 2222|Secret Account 9876/);
      assert.equal(domOnly.value.titleRedacted, true);
      assert.equal(domOnly.value.nodes.find((n) => n.nodeId === '1').name, undefined);
      assert.equal(domOnly.value.nodes.find((n) => n.nodeId === '2').name, undefined);
      assert.equal(domOnly.value.nodes.find((n) => n.nodeId === '3').secret, true, 'input mutated to AX button is still checked and redacted (Round 7 P1-1)');

      // Child frame excluded by closed-root guard CANNOT be read even if another hidden same-origin iframe pads preFrames count (Round 7 P1-2).
      answers['Accessibility.getFullAXTree'] = (p) => ({
        nodes: p?.frameId === 'open-frame' ? [text('1', 'LEAKED_EXCLUDED_CHILD')] : [
          { nodeId: '1', role: { value: 'RootWebArea' }, name: { value: 'Top' }, childIds: ['2'] },
          { nodeId: '2', role: { value: 'Iframe' }, backendDOMNodeId: 226, childIds: [] },
        ],
      });
      chrome.scripting.executeScript = async ({ func, args: callArgs }) => {
        if (['armClosedRootGuard', 'finishClosedRootGuard'].includes(func?.name)) {
          if (func?.name === 'armClosedRootGuard') {
            fire('Runtime.executionContextCreated', { context: { id: 100, origin: 'chrome-extension://ext', auxData: { type: 'isolated', frameId: 'main' } } });
            fire('Runtime.executionContextCreated', { context: { id: 101, origin: 'chrome-extension://ext', auxData: { type: 'isolated', frameId: 'open-frame' } } });
          }
          return [
            { frameId: 0, documentId: 'd0', result: { ok: true, token: callArgs[0], docToken: `${callArgs[0]}:0`, excluded: false, closedTainted: false, hasClosedRoots: false } },
            { frameId: 1, documentId: 'd1', result: { ok: true, token: callArgs[0], docToken: `${callArgs[0]}:1`, excluded: true, closedTainted: false, hasClosedRoots: false } },
            { frameId: 2, documentId: 'd2', result: { ok: true, token: callArgs[0], docToken: `${callArgs[0]}:2`, excluded: false, closedTainted: false, hasClosedRoots: false } },
          ];
        }
        return [];
      };
      answers['Runtime.evaluate'] = (p) => {
        const expr = String(p?.expression ?? '');
        const tok = expr.match(/\)\("([^"]+)"/)?.[1];
        if (expr.includes('verifyClosedGuardInExtWorld') && tok) {
          return { result: { value: p?.contextId === 100 ? { ok: true, docToken: `${tok}:0` } : null } };
        }
        if (expr.includes('armTreeGuardInWorld') && tok) return { result: { value: vm.runInContext(expr, prodSandbox) } };
        if (expr.includes('finishTreeGuardInWorld') && tok) return { result: { value: { status: 'empty', token: tok, checkAll: false, rootTitleSecret: false } } };
        if (expr.includes('sealTreeGuardInWorld') && tok) return { result: { value: { ok: true, token: tok } } };
        if (expr.includes('cancelTreeGuardInWorld')) return { result: { value: undefined } };
        return { result: { value: page.seen } };
      };
      const excludedChild = await ops.hear({ what: 'tree' });
      assert.doesNotMatch(JSON.stringify(excludedChild.value), /LEAKED_EXCLUDED_CHILD/, 'excluded child frame is never read even with extra guarded frame padding count (Round 7 P1-2)');
      assert.deepEqual(excludedChild.value.frames, [[226, []]]);

      // Cross-origin excluded iframe in closed-root guard does NOT suppress the top same-origin tree (Round 3 P2-5).
      answers['Accessibility.getFullAXTree'] = () => ({ nodes: domOnlyTree });
      chrome.scripting.executeScript = async ({ func, args: callArgs }) => {
        if (['armClosedRootGuard', 'finishClosedRootGuard'].includes(func?.name)) {
          if (func?.name === 'armClosedRootGuard') {
            fire('Runtime.executionContextCreated', { context: { id: 100, origin: 'chrome-extension://ext', auxData: { type: 'isolated', frameId: 'main' } } });
          }
          return [
            { frameId: 0, documentId: 'd0', result: { ok: true, token: callArgs[0], docToken: `${callArgs[0]}:0`, excluded: false, closedTainted: false, hasClosedRoots: false } },
            { frameId: 9, documentId: 'd9', result: { ok: true, token: callArgs[0], docToken: `${callArgs[0]}:9`, excluded: true, closedTainted: false, hasClosedRoots: false } },
          ];
        }
        return [];
      };
      const withThirdParty = await ops.hear({ what: 'tree' });
      assert.equal(withThirdParty.value.nodes.length, 3, 'excluded cross-origin iframe does not suppress same-origin tree');

      // Fail-closed checks (P1-1, P1-5, P2-6, P2-9): failed status, exceptionDetails (triggers cancelTreeGuardInWorld),
      // missing state, failed callFunctionOn, failed createIsolatedWorld, missing/replaced frame in closedPost, and missing executeScript.
      answers['Accessibility.getFullAXTree'] = () => ({ nodes: tree });
      let cancelSrc = null;
      const guardEval = (onFinish, onSeal = (tok) => ({ result: { value: { ok: true, token: tok } } })) => (p) => {
        const expr = String(p?.expression ?? '');
        const tok = expr.match(/\)\("([^"]+)"/)?.[1];
        if (expr.includes('verifyClosedGuardInExtWorld') && tok) {
          const fid = Number.isInteger(p?.contextId) && p.contextId >= 100 ? p.contextId - 100 : 0;
          return { result: { value: { ok: true, docToken: `${tok}:${fid}` } } };
        }
        if (expr.includes('armTreeGuardInWorld') && tok) return { result: { value: { armed: true, token: tok, overflow: false } } };
        if (expr.includes('finishTreeGuardInWorld')) return onFinish(tok);
        if (expr.includes('collectFlaggedNodesInWorld') && tok) return { result: { objectId: 'flagged-arr' } };
        if (expr.includes('sealTreeGuardInWorld')) return onSeal(tok);
        if (expr.includes('cancelTreeGuardInWorld') && tok) {
          cancelSrc = expr.slice(1, expr.lastIndexOf(')("'));
          cancelledTokens.push(tok);
          return { result: { value: undefined } };
        }
        return { result: { value: page.seen } };
      };
      const beforeCancels = cancelledTokens.length;
      for (const breakGuard of [
        () => { answers['Runtime.evaluate'] = guardEval((tok) => ({ result: { value: { status: 'failed', token: tok } } })); },
        () => { answers['Runtime.evaluate'] = guardEval(() => ({ exceptionDetails: { text: 'boom' }, result: { value: null } })); },
        () => { answers['Runtime.evaluate'] = guardEval(() => ({ result: { value: null } })); },
        () => { answers['Runtime.evaluate'] = guardEval((tok) => ({ result: { value: { status: 'empty', token: tok, checkAll: false, rootTitleSecret: false } } }), (tok) => ({ result: { value: { ok: false, token: tok } } })); },
        () => {
          answers['Runtime.evaluate'] = guardEval((tok) => ({ result: { value: { status: 'check', token: tok, checkAll: true, rootTitleSecret: false } } }));
          answers['Runtime.callFunctionOn'] = () => ({ exceptionDetails: { text: 'cdp lost' } });
        },
        () => {
          answers['Page.createIsolatedWorld'] = ({ worldName }) => {
            if (worldName === 'impeccable-walk-read') throw new Error('no world');
            return was['Page.createIsolatedWorld']({ worldName });
          };
        },
        () => {
          // Missing top frame in finishClosedRootGuard fails the whole read (P1-5).
          chrome.scripting.executeScript = async ({ target, func, args: callArgs }) => {
            if (func?.name === 'armClosedRootGuard') {
              return (target?.frameIds ?? [0]).map((fid) => ({
                frameId: fid, documentId: `d${fid}`,
                result: { ok: true, token: callArgs[0], docToken: `${callArgs[0]}:${fid}`, excluded: false, closedTainted: false, hasClosedRoots: false },
              }));
            }
            if (func?.name === 'finishClosedRootGuard') return [];
            return [];
          };
        },
        () => {
          // Replaced document (mismatched docToken) in finishClosedRootGuard (P1-5).
          chrome.scripting.executeScript = async ({ target, func, args: callArgs }) => {
            if (func?.name === 'armClosedRootGuard') {
              return [{ frameId: 0, documentId: 'd0', result: { ok: true, token: callArgs[0], docToken: `${callArgs[0]}:a`, excluded: false, closedTainted: false, hasClosedRoots: false } }];
            }
            if (func?.name === 'finishClosedRootGuard') {
              return [{ frameId: 0, documentId: 'd0', result: { ok: true, token: callArgs[0], docToken: `${callArgs[0]}:b`, excluded: false, closedTainted: false, hasClosedRoots: false } }];
            }
            return [];
          };
        },
        () => {
          // Missing chrome.scripting.executeScript fails closed (Round 3 P2-6).
          chrome.scripting.executeScript = undefined;
        },
      ]) {
        chrome.scripting.executeScript = prevExec;
        answers['Page.createIsolatedWorld'] = was['Page.createIsolatedWorld'];
        answers['Runtime.evaluate'] = was['Runtime.evaluate'];
        answers['Runtime.callFunctionOn'] = ({ objectId, functionDeclaration, arguments: fnArgs }) => {
          if (String(functionDeclaration ?? '').includes('classifyFlaggedBatchInWorld')) {
            return { result: { value: batchCodes(objectId, fnArgs, (n) => flaggedSet.has(n), (n) => containsFlaggedSet.has(n)) } };
          }
          return { result: { value: flaggedSet.has(Number(String(objectId ?? '').replace('el-', ''))) } };
        };
        breakGuard();
        const withheld = await ops.hear({ what: 'tree' });
        assert.deepEqual(withheld.value, { nodes: [], frames: [], titleRedacted: true, unavailable: true, retryable: false });
      }
      assert.ok(cancelledTokens.length > beforeCancels, 'failed finish invokes cancelTreeGuardInWorld in finally (P2-9)');

      // Per-frame closed-root containment (Round 8 P2-5): an unread hidden iframe is never armed, and a failing child frame fails ONLY its branch without suppressing the top-level tree.
      const armedClosedFrameIds = [];
      const cancelledClosedFrameIds = [];
      chrome.webNavigation.frames = [
        { frameId: 0, parentFrameId: -1, cdpFrameId: 'main', url: 'http://localhost:3000/' },
        { frameId: 1, parentFrameId: 0, cdpFrameId: 'open-frame', url: 'http://localhost:3000/open' },
        { frameId: 9, parentFrameId: 0, cdpFrameId: 'hidden-payment-frame', url: 'http://localhost:3000/hidden-pay' },
      ];
      chrome.scripting.executeScript = async ({ target, func, args: callArgs }) => {
        if (func?.name === 'armClosedRootGuard') {
          for (const fid of target?.frameIds ?? []) armedClosedFrameIds.push(fid);
          return (target?.frameIds ?? []).map((fid) => ({
            frameId: fid,
            documentId: `d${fid}`,
            result: { ok: true, token: callArgs[0], docToken: `${callArgs[0]}:${fid}`, excluded: false, closedTainted: fid === 9, hasClosedRoots: fid === 9 },
          }));
        }
        if (func?.name === 'finishClosedRootGuard') {
          // Child frame 1 disappears before finish; top frame 0 stays clean.
          return [{ frameId: 0, documentId: 'd0', result: { ok: true, token: callArgs[0], docToken: `${callArgs[0]}:0`, excluded: false, closedTainted: false, hasClosedRoots: false } }];
        }
        if (func?.name === 'cancelClosedRootGuard') {
          for (const fid of target?.frameIds ?? []) cancelledClosedFrameIds.push(fid);
          return [];
        }
        return [];
      };
      answers['Page.createIsolatedWorld'] = was['Page.createIsolatedWorld'];
      answers['Runtime.evaluate'] = (p) => {
        const expr = String(p?.expression ?? '');
        if (expr.includes('armTreeGuardInWorld')) return { result: { value: vm.runInContext(expr, prodSandbox) } };
        return was['Runtime.evaluate'](p);
      };
      answers['Runtime.callFunctionOn'] = ({ objectId, functionDeclaration, arguments: fnArgs }) => {
        const id = Number(String(objectId ?? '').replace('el-', ''));
        if (String(functionDeclaration ?? '').includes('classifyNodeInWorld')) {
          return { result: { value: classifyProdEl(id, functionDeclaration, fnArgs) } };
        }
        return { result: { value: { direct: flaggedSet.has(id), containsFlagged: false } } };
      };
      const contained = await ops.hear({ what: 'tree' });
      assert.equal(armedClosedFrameIds.includes(9), false, 'unread hidden same-origin iframe is never armed or scanned (Round 8 P2-5)');
      assert.ok(contained.value.nodes.length > 0, 'child-frame closed-guard failure does not suppress the top-level tree (Round 8 P2-5)');
      assert.deepEqual(contained.value.frames, [[226, []]], 'missing child frame in finishClosedRootGuard is contained to its own branch (Round 8 P2-5)');
      assert.equal(cancelledClosedFrameIds.includes(1), true, 'unacknowledged child frame from partial closed-guard finalization is explicitly cancelled in finally (Round 34 P3-3)');
      assert.equal(cancelledClosedFrameIds.includes(0), false, 'acknowledged frame 0 does not need duplicate cancellation (Round 34 P3-3)');
      chrome.webNavigation.frames = [{ frameId: 0, parentFrameId: -1, cdpFrameId: 'main' }, { frameId: 1, parentFrameId: 0, cdpFrameId: 'open-frame' }];

      // Real VM execution of tree guard (`isNodeFlaggedInWorld`, `sealTreeGuardInWorld`, marked-label non-read,
      // hashed signatures, and timer cleanup) + closed-root guard (mixed open-inside-closed, about:srcdoc origin, missing chrome.dom).
      chrome.scripting.executeScript = prevExec;
      let armSrc = null;
      let finSrc = null;
      let sealSrc = null;
      let flagSrc = null;
      let closedArmFn = null;
      let closedFinFn = null;
      chrome.scripting.executeScript = async ({ func, args: callArgs }) => {
        if (func?.name === 'armClosedRootGuard') closedArmFn = func;
        if (func?.name === 'finishClosedRootGuard') closedFinFn = func;
        return prevExec({ func, args: callArgs });
      };
      answers['Page.createIsolatedWorld'] = was['Page.createIsolatedWorld'];
      answers['Runtime.callFunctionOn'] = ({ objectId, functionDeclaration, arguments: fnArgs }) => {
        if (String(functionDeclaration ?? '').includes('classifyFlaggedBatchInWorld')) {
          flagSrc = functionDeclaration;
          return { result: { value: batchCodes(objectId, fnArgs, (n) => flaggedSet.has(n), (n) => containsFlaggedSet.has(n)) } };
        }
        if (String(functionDeclaration ?? '').includes('classifyNodeInWorld')) return { result: { value: { secret: false, marked: false } } };
        return { result: { value: false } };
      };
      answers['Runtime.evaluate'] = (p) => {
        const expr = String(p?.expression ?? '');
        const tok = expr.match(/\)\("([^"]+)"/)?.[1];
        if (expr.includes('verifyClosedGuardInExtWorld') && tok) {
          const fid = Number.isInteger(p?.contextId) && p.contextId >= 100 ? p.contextId - 100 : 0;
          return { result: { value: { ok: true, docToken: `${tok}:${fid}` } } };
        }
        if (expr.includes('armTreeGuardInWorld')) { armSrc = expr.slice(1, expr.lastIndexOf(')("')); return { result: { value: { armed: true, token: tok, overflow: false } } }; }
        if (expr.includes('finishTreeGuardInWorld')) { finSrc = expr.slice(1, expr.lastIndexOf(')("')); return { result: { value: { status: 'check', token: tok, checkAll: true, rootTitleSecret: false } } }; }
        if (expr.includes('sealTreeGuardInWorld')) { sealSrc = expr.slice(1, expr.lastIndexOf(')("')); return { result: { value: { ok: true, token: tok } } }; }
        if (expr.includes('cancelTreeGuardInWorld')) { cancelSrc = expr.slice(1, expr.lastIndexOf(')("')); return { result: { value: undefined } }; }
        return { result: { value: page.seen } };
      };
      await ops.hear({ what: 'tree' });
      assert.ok(armSrc && finSrc && sealSrc && flagSrc && cancelSrc && closedArmFn && closedFinFn);
      const makeEl = (tag, attrs = {}, children = []) => {
        const map = new Map(Object.entries(attrs));
        const el = {
          nodeType: 1, tagName: tag.toUpperCase(), isConnected: true, childNodes: [], firstChild: null, nextSibling: null,
          firstElementChild: null, nextElementSibling: null, parentElement: null, parentNode: null, shadowRoot: null, labels: [],
          hasAttribute: (k) => map.has(k), getAttribute: (k) => map.get(k) ?? null,
          setAttribute: (k, v) => map.set(k, String(v)), removeAttribute: (k) => map.delete(k),
          getRootNode: () => doc,
        };
        let prev = null;
        let prevEl = null;
        for (const c of children) {
          c.parentElement = el;
          c.parentNode = el;
          el.childNodes.push(c);
          if (!el.firstChild) el.firstChild = c;
          if (prev) prev.nextSibling = c;
          prev = c;
          if (c.nodeType === 1) {
            if (!el.firstElementChild) el.firstElementChild = c;
            if (prevEl) prevEl.nextElementSibling = c;
            prevEl = c;
          }
        }
        return el;
      };
      const labelTextNode = { nodeType: 3, nodeValue: 'Notes', parentElement: null, parentNode: null, nextSibling: null };
      const labelEl = makeEl('label', { id: 'lbl1' }, [labelTextNode]);
      const inputEl = makeEl('input', { type: 'text', 'aria-labelledby': 'lbl1' });
      let secretTextRead = false;
      const markedDescText = { nodeType: 3, get nodeValue() { secretTextRead = true; return 'SECRET_SUMMARY_999'; }, parentElement: null, parentNode: null, nextSibling: null };
      const markedDescEl = makeEl('span', { id: 'sec-desc', 'data-impeccable-secret-field': '' }, [markedDescText]);
      // Round 5 P1-2 + P1-3: long (>300-char) ordinary intro followed by a marked span inside an unmarked hidden wrapper.
      const longIntroText = { nodeType: 3, nodeValue: 'A'.repeat(450), parentElement: null, parentNode: null, nextSibling: null };
      const trailingMarkedText = { nodeType: 3, get nodeValue() { secretTextRead = true; return 'TRAILING_SECRET_888'; }, parentElement: null, parentNode: null, nextSibling: null };
      const trailingMarkedEl = makeEl('span', { 'data-impeccable-secret-field': '' }, [trailingMarkedText]);
      const hiddenContainerEl = makeEl('div', { id: 'long-desc' }, [longIntroText, trailingMarkedEl]);
      const unmarkedSiblingWrap = makeEl('div', { id: 'unreferenced-marked-wrap' }, [makeEl('span', {}, [{ nodeType: 3, nodeValue: 'Public sibling', parentElement: null, parentNode: null, nextSibling: null }]), makeEl('span', { 'data-impeccable-secret-field': '' }, [])]);
      const describedInput = makeEl('input', { type: 'text', 'aria-describedby': 'sec-desc' });
      const longDescribedInput = makeEl('input', { type: 'text', 'aria-describedby': 'long-desc' });
      const slottedText = { nodeType: 3, get nodeValue() { secretTextRead = true; return '9999 8888'; }, parentElement: null, parentNode: null, nextSibling: null, assignedSlot: null };
      const slotEl = makeEl('slot', {});
      slotEl.assignedNodes = () => [slottedText];
      slottedText.assignedSlot = slotEl;
      // Round 6 P2-3: input inside a marked wrapper must NEVER have its secret aria-label read or hashed.
      let coveredAttrRead = false;
      const coveredInput = makeEl('input', { type: 'text', 'aria-label': '4242 4242 4242 4242' });
      const origCoveredGetAttr = coveredInput.getAttribute;
      coveredInput.getAttribute = (k) => { if (k === 'aria-label' || k === 'placeholder' || k === 'name') coveredAttrRead = true; return origCoveredGetAttr(k); };
      const markedWrap = makeEl('div', { 'data-impeccable-secret-field': '' }, [slotEl, coveredInput]);
      // Round 7 P1-3: >300-char ordinary explanation followed by "Card number" in a native <label>, plus >4096-char fail-closed label.
      const longSecretLbl = makeEl('label', { for: 'long-card' }, [{ nodeType: 3, nodeValue: `${'Explanation text. '.repeat(35)}Card number`, parentElement: null, parentNode: null, nextSibling: null }]);
      const longCardInput = makeEl('input', { id: 'long-card', 'aria-label': '4532 1111' });
      longCardInput.labels = [longSecretLbl];
      const hugeLbl = makeEl('label', { for: 'huge-lbl-in' }, [{ nodeType: 3, nodeValue: 'B'.repeat(4_500), parentElement: null, parentNode: null, nextSibling: null }]);
      const hugeLblInput = makeEl('input', { id: 'huge-lbl-in', 'aria-label': 'Unknown' });
      hugeLblInput.labels = [hugeLbl];
      // Round 7 P1-4: open-shadow <label><slot></slot></label> projecting light-DOM "Verification code" text + mutable slotted label text.
      const slottedLblText = { nodeType: 3, nodeValue: 'Verification code', parentElement: null, parentNode: null, nextSibling: null, assignedSlot: null };
      const slottedLblSlot = makeEl('slot', {});
      slottedLblSlot.assignedNodes = () => [slottedLblText];
      slottedLblText.assignedSlot = slottedLblSlot;
      const shadowLbl = makeEl('label', { for: 'sh-otp' }, [slottedLblSlot]);
      const shadowOtpInput = makeEl('input', { id: 'sh-otp', 'aria-label': '887766' });
      shadowOtpInput.labels = [shadowLbl];
      const slottedDynText = { nodeType: 3, nodeValue: 'Plain', parentElement: null, parentNode: null, nextSibling: null, assignedSlot: null };
      const slottedDynSlot = makeEl('slot', {});
      slottedDynSlot.assignedNodes = () => [slottedDynText];
      slottedDynText.assignedSlot = slottedDynSlot;
      const shadowDynLbl = makeEl('label', { for: 'sh-dyn' }, [slottedDynSlot]);
      const shadowDynInput = makeEl('input', { id: 'sh-dyn', 'aria-label': '334455' });
      shadowDynInput.labels = [shadowDynLbl];
      const transientWrap = makeEl('span', {});
      const hostEl = makeEl('x-host', {});
      const rootEl = makeEl('body', {}, [labelEl, inputEl, markedDescEl, hiddenContainerEl, unmarkedSiblingWrap, describedInput, longDescribedInput, markedWrap, longSecretLbl, longCardInput, hugeLbl, hugeLblInput, shadowLbl, shadowOtpInput, shadowDynLbl, shadowDynInput, transientWrap, hostEl]);
      const docListeners = new Map();
      const doc = {
        firstElementChild: rootEl,
        getElementById: (id) => (id === 'lbl1' ? labelEl : id === 'sec-desc' ? markedDescEl : id === 'long-desc' ? hiddenContainerEl : null),
        addEventListener: (ev, fn) => { docListeners.set(ev, [...(docListeners.get(ev) ?? []), fn]); },
        removeEventListener: (ev, fn) => { docListeners.set(ev, (docListeners.get(ev) ?? []).filter((f) => f !== fn)); },
      };
      const activeObservers = [];
      class FakeMO {
        constructor(cb) { this.cb = cb; this.queue = []; this.disconnected = false; this.opts = null; activeObservers.push(this); }
        observe(_target, opts) { this.opts = opts; }
        takeRecords() { const q = this.queue; this.queue = []; return q; }
        disconnect() { this.disconnected = true; }
      }
      const normFn = (s) => String(s ?? '').replace(/([A-Z]+)([A-Z][a-z])/g, '$1 $2').replace(/([a-z0-9])([A-Z])/g, '$1 $2').replace(/#/g, ' # ').replace(/[^a-zA-Z0-9#]+/g, ' ').trim();
      const guardCtx = vm.createContext({ document: doc, location: { href: 'http://localhost:3000/', origin: 'http://localhost:3000' }, MutationObserver: FakeMO, Map, Set, RegExp, Array, String, Math, Date, globalThis: {} });
      guardCtx.globalThis = guardCtx;
      const armFn = vm.runInContext(`(${armSrc})`, guardCtx);
      const finFn = vm.runInContext(`(${finSrc})`, guardCtx);
      const sealFn = vm.runInContext(`(${sealSrc})`, guardCtx);
      const batchFlaggedFn = vm.runInContext(`(${flagSrc})`, guardCtx);
      const isFlaggedFn = function (tok) {
        const res = batchFlaggedFn.call(this, tok);
        const code = Array.isArray(res) ? res[0] : -1;
        return { direct: code === 2, containsFlagged: code === 1 || code === 2 };
      };
      const cancelFn = vm.runInContext(`(${cancelSrc})`, guardCtx);
      // Concurrent tokens t1, t2, t3 coexist without clobbering.
      assert.equal(armFn('t1', 'http://localhost:3000', 'passw|card|verification\\s+code', normFn, 50_000, 500, 16, 30_000).armed, true);
      // Round 7 P2-5: attributeOldValue is enabled ONLY on id/for observer, never on aria-label/placeholder observer.
      assert.ok(activeObservers.some((mo) => mo.opts?.attributeOldValue === true && mo.opts?.attributeFilter?.every((a) => a === 'id' || a === 'for')), 'oldValue observer restricted to id/for');
      assert.ok(activeObservers.every((mo) => !(mo.opts?.attributeOldValue === true && (mo.opts?.attributeFilter?.includes('aria-label') || mo.opts?.attributeFilter?.includes('placeholder')))), 'aria-label/placeholder never capture attributeOldValue (Round 7 P2-5)');
      const t2ObsStart = activeObservers.length;
      assert.equal(armFn('t2', 'http://localhost:3000', 'passw|card|verification\\s+code', normFn, 50_000, 500, 16, 30_000).armed, true);
      assert.equal(armFn('t3', 'http://localhost:3000', 'passw|card|verification\\s+code', normFn, 50_000, 500, 16, 30_000).armed, true);
      // Label characterData mutation (both ordinary and slotted!) flags dependent field; >300-char trailing "Card number", >4096-char fail-closed label, and slotted "Verification code" label all caught WITHOUT reading secret nodeValue or covered attributes.
      activeObservers[0].queue.push({ type: 'characterData', target: labelTextNode, addedNodes: [], removedNodes: [] });
      activeObservers[0].queue.push({ type: 'characterData', target: slottedDynText, addedNodes: [], removedNodes: [] });
      assert.equal(finFn('t1', 500).status, 'check');
      assert.equal(activeObservers[0].disconnected, false, 'observer stays armed through membership checks until seal (Round 4 P1-1)');
      assert.equal(isFlaggedFn.call(inputEl, 't1').direct, true, 'label characterData mutation flags dependent field');
      assert.equal(isFlaggedFn.call(describedInput, 't1').direct, true, 'aria-describedby into marked subtree taints field without reading text');
      assert.equal(isFlaggedFn.call(longDescribedInput, 't1').direct, true, 'long >300-char intro + trailing marked span still taints field (Round 5 P1-3)');
      assert.equal(isFlaggedFn.call(longCardInput, 't1').direct, true, '>300-char explanation + trailing "Card number" classifies as secret (Round 7 P1-3)');
      assert.equal(isFlaggedFn.call(hugeLblInput, 't1').direct, true, '>4096-char label fails closed as secret (Round 7 P1-3)');
      assert.equal(isFlaggedFn.call(shadowOtpInput, 't1').direct, true, 'slotted "Verification code" label inside open shadow classifies as secret (Round 7 P1-4)');
      assert.equal(isFlaggedFn.call(shadowDynInput, 't1').direct, true, 'characterData on slotted light-DOM label text flags shadow input (Round 7 P1-4)');
      assert.deepEqual({ ...isFlaggedFn.call(unmarkedSiblingWrap, 't1') }, { direct: false, containsFlagged: true }, 'unmarked container wrapping marked span reports containsFlagged without dropping sibling content (Round 5 P1-2)');
      assert.equal(isFlaggedFn.call(hiddenContainerEl, 't1').direct, true, 'aria-describedby source of secret field is directly flagged so its text redacts too (Round 31 P1-3)');
      assert.equal(isFlaggedFn.call(slottedText, 't1').direct, true, 'slotted light-DOM text flagged via assignedSlot');
      assert.equal(isFlaggedFn.call(coveredInput, 't1').direct, true, 'input inside marked wrapper flagged via ancestor');
      assert.equal(secretTextRead, false, 'marked secret text nodeValue is never read (Round 4 P2-5)');
      assert.equal(coveredAttrRead, false, 'marked-wrapper descendant attributes are never read or hashed (Round 6 P2-3)');
      // Reparenting during membership check causes sealTreeGuardInWorld to fail closed (Round 4 P1-1).
      activeObservers[0].queue.push({ type: 'childList', target: rootEl, addedNodes: [slottedText], removedNodes: [] });
      assert.equal(sealFn('t1').ok, false, 'mutation during membership check fails seal');
      assert.equal(activeObservers[0].disconnected, true);
      // Transient wrapper marker toggle invalidates snapshot (P1-3).
      activeObservers[t2ObsStart].queue.push({ type: 'attributes', attributeName: 'data-impeccable-secret-field', oldValue: '', target: transientWrap, addedNodes: [], removedNodes: [] });
      assert.equal(finFn('t2', 500).status, 'failed', 'transient wrapper marker invalidates snapshot');
      // Cancel cleans up t3 observers & listeners idempotently (P2-9).
      cancelFn('t3');
      assert.equal(finFn('t3', 500).status, 'missing');
      // `slotchange` invalidates snapshot (P1-3).
      assert.equal(armFn('t4', 'http://localhost:3000', 'passw|card', normFn, 50_000, 500, 16, 30_000).armed, true);
      for (const fn of docListeners.get('slotchange') ?? []) fn();
      assert.equal(finFn('t4', 500).status, 'failed', 'slotchange invalidates snapshot');
      // Newly attached open shadow root invalidates snapshot.
      assert.equal(armFn('t5', 'http://localhost:3000', 'passw|card', normFn, 50_000, 500, 16, 30_000).armed, true);
      const newSecretInput = makeEl('input', { type: 'text' });
      hostEl.shadowRoot = { firstChild: newSecretInput, firstElementChild: newSecretInput };
      assert.equal(finFn('t5', 500).status, 'failed', 'newly attached open shadow root fails closed');
      hostEl.shadowRoot = null;
      // Any snapshot-window structural mutation (including text-node move or reparenting out of a marked wrapper) invalidates the tree guard (Round 5 P1-1, Round 6 P1-1).
      const beforeT6 = activeObservers.length;
      assert.equal(armFn('t6', 'http://localhost:3000', 'passw|card', normFn, 50_000, 500, 16, 30_000).armed, true);
      const transientOpenHost = makeEl('x-transient-open', {});
      transientOpenHost.shadowRoot = { firstChild: makeEl('span', {}), firstElementChild: makeEl('span', {}) };
      activeObservers[beforeT6].queue.push({ type: 'childList', target: rootEl, addedNodes: [transientOpenHost], removedNodes: [transientOpenHost] });
      assert.equal(finFn('t6', 500).status, 'failed', 'added/removed host with unfamiliar open shadow root fails closed (Round 5 P1-1)');
      const beforeT7 = activeObservers.length;
      assert.equal(armFn('t7', 'http://localhost:3000', 'passw|card', normFn, 50_000, 500, 16, 30_000).armed, true);
      activeObservers[beforeT7].queue.push({ type: 'childList', target: markedWrap, addedNodes: [], removedNodes: [{ nodeType: 3, nodeValue: 'moved' }] });
      assert.equal(finFn('t7', 500).status, 'failed', 'snapshot-window text-node reparenting fails closed (Round 6 P1-1)');
      // Cross-origin document rejected inside armTreeGuardInWorld itself (Round 7 P1-2).
      assert.equal(armFn('t8', 'https://other.example', 'passw|card', normFn, 50_000, 500, 16, 30_000).armed, false, 'cross-origin mismatch fails closed in armTreeGuardInWorld');
      // Native `<label>` containing an open-shadow web component rendering "Card number" with overriding innocuous `aria-label` is flagged by `armTreeGuardInWorld` (Round 8 P1-2).
      const openCompText = { nodeType: 3, nodeValue: 'Card number', parentElement: null, parentNode: null, nextSibling: null };
      const openCompSpan = makeEl('span', {}, [openCompText]);
      const openCompHost = makeEl('x-open-card-lbl', {});
      openCompHost.shadowRoot = { nodeType: 11, host: openCompHost, childNodes: [openCompSpan], firstChild: openCompSpan, firstElementChild: openCompSpan };
      const openCompLbl = makeEl('label', { for: 'open-comp-pay' }, [openCompHost]);
      const openCompInput = makeEl('input', { id: 'open-comp-pay', 'aria-label': 'Payment details' });
      openCompInput.labels = [openCompLbl];
      const prevFirst = rootEl.firstElementChild;
      openCompLbl.nextElementSibling = openCompInput;
      openCompInput.nextElementSibling = prevFirst;
      rootEl.firstElementChild = openCompLbl;
      assert.equal(armFn('t9', 'http://localhost:3000', 'passw|card\\s+number', normFn, 50_000, 500, 16, 30_000).armed, true);
      assert.equal(finFn('t9', 500).status, 'check');
      assert.equal(isFlaggedFn.call(openCompInput, 't9').direct, true, 'open-shadow web component inside <label> flags input despite overriding aria-label (Round 8 P1-2)');
      assert.equal(sealFn('t9').ok, true);
      rootEl.firstElementChild = prevFirst;
      // Long (>300-char) and oversized (>4096-char) aria-label attributes on <label> or <input> fail closed rather than silently truncating (Round 9 P1-1).
      const longAttrLbl = makeEl('label', { for: 'long-attr-pay', 'aria-label': `${'Please verify your statement. '.repeat(20)}Card number` }, []);
      const longAttrInput = makeEl('input', { id: 'long-attr-pay', 'aria-label': 'Payment details' });
      longAttrInput.labels = [longAttrLbl];
      const hugeAttrInput = makeEl('input', { 'aria-label': 'Z'.repeat(4_500) });
      longAttrLbl.nextElementSibling = longAttrInput;
      longAttrInput.nextElementSibling = hugeAttrInput;
      hugeAttrInput.nextElementSibling = prevFirst;
      rootEl.firstElementChild = longAttrLbl;
      assert.equal(armFn('t10', 'http://localhost:3000', 'passw|card\\s+number', normFn, 50_000, 500, 16, 30_000).armed, true);
      assert.equal(finFn('t10', 500).status, 'check');
      assert.equal(isFlaggedFn.call(longAttrInput, 't10').direct, true, '>300-char aria-label on <label> ending in "Card number" flags input (Round 9 P1-1)');
      assert.equal(isFlaggedFn.call(hugeAttrInput, 't10').direct, true, '>4096-char aria-label fails closed (Round 9 P1-1)');
      assert.equal(sealFn('t10').ok, true);
      rootEl.firstElementChild = prevFirst;
      assert.ok(activeObservers.every((mo) => mo.disconnected), 'every tree MutationObserver disconnected');

      // Real VM execution of closed-shadow-root guard:
      // (a) mixed open-inside-closed gets FULL attributes+characterData observation (Round 3 P1-1);
      // (b) short-lived detached closed host taints frame (P1-4);
      // (c) inherited-origin about:srcdoc frame with origin:'null' stays guarded (Round 4 P2-4);
      // (d) true cross-origin frame returns excluded: true without scanning (Round 3 P2-5);
      // (e) missing chrome.dom.openOrClosedShadowRoot fails closed (Round 3 P2-6).
      const closedMap = new WeakMap();
      const closedObservers = [];
      class FakeClosedMO {
        constructor(cb) { this.cb = cb; this.queue = []; this.disconnected = false; this.target = null; this.opts = null; closedObservers.push(this); }
        observe(target, opts) { this.target = target; this.opts = opts; }
        takeRecords() { const q = this.queue; this.queue = []; return q; }
        disconnect() { this.disconnected = true; }
      }
      const nestedOpenInput = makeEl('input', {});
      const nestedOpenRoot = { firstElementChild: nestedOpenInput };
      const nestedOpenHost = makeEl('inner-open', {});
      nestedOpenHost.shadowRoot = nestedOpenRoot;
      const outerClosedHost = makeEl('outer-closed', {});
      closedMap.set(outerClosedHost, { firstElementChild: nestedOpenHost });
      const cleanBody = makeEl('body', {}, [outerClosedHost]);
      const closedDoc = { firstElementChild: cleanBody };
      const closedCtx = vm.createContext({
        document: closedDoc,
        location: { href: 'http://localhost:3000/', origin: 'http://localhost:3000' },
        MutationObserver: FakeClosedMO,
        chrome: { dom: { openOrClosedShadowRoot: (el) => closedMap.get(el) ?? null } },
        Map, Set, RegExp, Array, String, Math, Date, globalThis: {},
      });
      closedCtx.globalThis = closedCtx;
      const runClosedArm = vm.runInContext(`(${closedArmFn})`, closedCtx);
      const runClosedFin = vm.runInContext(`(${closedFinFn})`, closedCtx);
      const preMixed = runClosedArm('c-mixed', 'http://localhost:3000', 'passw|card\\s+number', 50_000, 16, 30_000);
      assert.equal(preMixed.ok, true);
      assert.equal(preMixed.closedTainted, false);
      const nestedObs = closedObservers.find((mo) => mo.target === nestedOpenRoot);
      assert.ok(nestedObs && nestedObs.opts?.attributes === true && nestedObs.opts?.characterData === true, 'open shadow root inside closed root gets full attribute+characterData observation (P1-1)');
      nestedObs.queue.push({ type: 'attributes', target: nestedOpenInput, addedNodes: [], removedNodes: [] });
      const postMixed = runClosedFin('c-mixed', 50_000);
      assert.equal(postMixed.closedTainted, true, 'attribute mutation in open root under closed root taints frame');
      assert.equal(postMixed.docToken, preMixed.docToken);

      // Stable unmarked card input inside a closed root whose >300-char native <label> ends with "Card number" and is overridden by aria-label taints closed guard (Round 6 P1-2, Round 7 P1-3).
      const closedLbl = makeEl('label', { for: 'c-num' }, [{ nodeType: 3, nodeValue: `${'Long explanation text. '.repeat(25)}Card number`, parentElement: null, parentNode: null, nextSibling: null }]);
      const closedCardInput = makeEl('input', { id: 'c-num', 'aria-label': '4111 2222 3333 4444' });
      closedCardInput.labels = [closedLbl];
      const cardClosedHost = makeEl('x-closed-card', {});
      closedMap.set(cardClosedHost, { firstElementChild: closedLbl });
      closedLbl.nextElementSibling = closedCardInput;
      const cardBody = makeEl('body', {}, [cardClosedHost]);
      closedCtx.document = { firstElementChild: cardBody };
      const preClosedCard = runClosedArm('c-card', 'http://localhost:3000', 'passw|card\\s+number', 50_000, 16, 30_000);
      assert.equal(preClosedCard.closedTainted, true, 'long label-overridden card input inside closed root taints closed guard (Round 6 P1-2, Round 7 P1-3)');
      runClosedFin('c-card', 50_000);

      // Slotted light-DOM label mutation during snapshot continuously taints closed guard (Round 8 P1-1).
      closedObservers.length = 0;
      const closedSlottedText = { nodeType: 3, nodeValue: 'Reference', parentElement: null, parentNode: null, nextSibling: null, getRootNode: () => closedSlotDoc };
      const closedSlottedSpan = makeEl('span', {}, [closedSlottedText]);
      closedSlottedText.parentElement = closedSlottedSpan;
      closedSlottedText.parentNode = closedSlottedSpan;
      closedSlottedSpan.getRootNode = () => closedSlotDoc;
      const closedSlotEl = makeEl('slot', {});
      closedSlotEl.assignedNodes = () => [closedSlottedSpan];
      const closedSlotLbl = makeEl('label', {}, [closedSlotEl]);
      const closedSlotInput = makeEl('input', { 'aria-label': 'Payment details' });
      closedSlotInput.labels = [closedSlotLbl];
      const slotClosedHost = makeEl('x-closed-slot', {}, [closedSlottedSpan]);
      const slotClosedRoot = { nodeType: 11, host: slotClosedHost, firstElementChild: closedSlotLbl };
      closedSlotEl.getRootNode = () => slotClosedRoot;
      closedSlotLbl.getRootNode = () => slotClosedRoot;
      closedSlotInput.getRootNode = () => slotClosedRoot;
      closedSlotLbl.nextElementSibling = closedSlotInput;
      closedMap.set(slotClosedHost, slotClosedRoot);
      const slotBody = makeEl('body', {}, [slotClosedHost]);
      const closedSlotDoc = { firstElementChild: slotBody };
      slotClosedHost.getRootNode = () => closedSlotDoc;
      closedCtx.document = closedSlotDoc;
      const preSlotClosed = runClosedArm('c-slot-mut', 'http://localhost:3000', 'passw|card\\s+number', 50_000, 16, 30_000);
      assert.equal(preSlotClosed.closedTainted, false, 'innocuous slotted label starts untainted');
      const docLabelObs = closedObservers.find((mo) => mo.target === closedSlotDoc && mo.opts?.characterData === true);
      assert.ok(docLabelObs, 'closed guard continuously observes light-DOM root supplying slotted label (Round 8 P1-1)');
      docLabelObs.queue.push({ type: 'characterData', target: closedSlottedText, addedNodes: [], removedNodes: [] });
      assert.equal(runClosedFin('c-slot-mut', 50_000).closedTainted, true, 'transient slotted label characterData mutation taints closed guard (Round 8 P1-1)');

      // Light-DOM `<label>` containing a closed-shadow web component rendering "Card number" taints closed guard (Round 8 P1-2).
      const closedCompText = { nodeType: 3, nodeValue: 'Card number', parentElement: null, parentNode: null, nextSibling: null };
      const closedCompSpan = makeEl('span', {}, [closedCompText]);
      const closedCompHost = makeEl('x-card-label', {});
      const closedCompRoot = { nodeType: 11, host: closedCompHost, childNodes: [closedCompSpan], firstElementChild: closedCompSpan };
      closedMap.set(closedCompHost, closedCompRoot);
      const lightCompLbl = makeEl('label', { for: 'light-pay' }, [closedCompHost]);
      const lightPayInput = makeEl('input', { id: 'light-pay', 'aria-label': 'Payment details' });
      lightPayInput.labels = [lightCompLbl];
      const lightCompBody = makeEl('body', {}, [lightCompLbl, lightPayInput]);
      closedCtx.document = { firstElementChild: lightCompBody };
      const preLightComp = runClosedArm('c-comp-lbl', 'http://localhost:3000', 'passw|card\\s+number', 50_000, 16, 30_000);
      assert.equal(preLightComp.closedTainted, true, 'closed shadow root inside light-DOM label rendering "Card number" taints closed guard (Round 8 P1-2)');
      runClosedFin('c-comp-lbl', 50_000);

      // Long (>300-char) and >4096-char aria-label attributes inside closed roots fail closed (Round 9 P1-1).
      const closedLongAttrLbl = makeEl('label', { for: 'c-la', 'aria-label': `${'Please verify your statement. '.repeat(20)}Card number` }, []);
      const closedLongAttrIn = makeEl('input', { id: 'c-la', 'aria-label': 'Payment details' });
      closedLongAttrIn.labels = [closedLongAttrLbl];
      closedLongAttrLbl.nextElementSibling = closedLongAttrIn;
      const closedLaHost = makeEl('x-closed-la', {});
      closedMap.set(closedLaHost, { nodeType: 11, host: closedLaHost, firstElementChild: closedLongAttrLbl });
      closedCtx.document = { firstElementChild: makeEl('body', {}, [closedLaHost]) };
      assert.equal(runClosedArm('c-la', 'http://localhost:3000', 'passw|card\\s+number', 50_000, 16, 30_000).closedTainted, true, '>300-char aria-label on closed-root label fails closed (Round 9 P1-1)');
      runClosedFin('c-la', 50_000);

      // Harmless closed-root badge inside an unreferenced ID-bearing app container (>4096 chars + prose mentioning password) stays UNTAINTED, whereas an aria-labelledby-referenced container DOES taint (Round 9 P2-3).
      const badgeHost = makeEl('x-badge', {});
      closedMap.set(badgeHost, { nodeType: 11, host: badgeHost, childNodes: [{ nodeType: 3, nodeValue: 'Pro' }], firstElementChild: makeEl('span', {}, [{ nodeType: 3, nodeValue: 'Pro' }]) });
      const appProse = { nodeType: 3, nodeValue: `${'Ordinary documentation about password resets. '.repeat(120)}`, parentElement: null, parentNode: null, nextSibling: null };
      const appShell = makeEl('div', { id: 'app-shell' }, [appProse, badgeHost]);
      const unrelatedInput = makeEl('input', { 'aria-label': 'Search' });
      closedCtx.document = { firstElementChild: makeEl('body', {}, [appShell, unrelatedInput]) };
      const preHarmless = runClosedArm('c-harmless', 'http://localhost:3000', 'passw|card\\s+number', 50_000, 16, 30_000);
      assert.equal(preHarmless.closedTainted, false, 'harmless closed-root badge inside unreferenced ID-bearing container does not taint frame (Round 9 P2-3)');
      runClosedFin('c-harmless', 50_000);
      const refCompHost = makeEl('x-ref-card', {});
      closedMap.set(refCompHost, { nodeType: 11, host: refCompHost, childNodes: [makeEl('span', {}, [{ nodeType: 3, nodeValue: 'Card number' }])], firstElementChild: makeEl('span', {}, [{ nodeType: 3, nodeValue: 'Card number' }]) });
      const refDiv = makeEl('div', { id: 'pay-lbl' }, [refCompHost]);
      const refInput = makeEl('input', { 'aria-labelledby': 'pay-lbl', 'aria-label': 'Details' });
      const refDoc = { firstElementChild: makeEl('body', {}, [refDiv, refInput]), getElementById: (id) => (id === 'pay-lbl' ? refDiv : null) };
      refDiv.getRootNode = () => refDoc;
      refInput.getRootNode = () => refDoc;
      closedCtx.document = refDoc;
      assert.equal(runClosedArm('c-ref-lbl', 'http://localhost:3000', 'passw|card\\s+number', 50_000, 16, 30_000).closedTainted, true, 'aria-labelledby-referenced container with closed-root "Card number" taints frame (Round 9 P2-3)');
      runClosedFin('c-ref-lbl', 50_000);
      // Round 18 P1-1: Reflected `ariaLabelledByElements` and indirect `aria-labelledby` chain reaching a node inside a closed shadow root registers closed-root text in `state.labelDeps` so characterData mutations taint the guard!
      const closedLblText = { nodeType: 3, nodeValue: 'Note', parentElement: null, parentNode: null, nextSibling: null };
      const closedLblSpan = makeEl('span', { id: 'inner-lbl' }, [closedLblText]);
      const reflHost = makeEl('x-refl-lbl', {});
      const reflClosedRoot = { nodeType: 11, host: reflHost, childNodes: [closedLblSpan], firstElementChild: closedLblSpan };
      closedLblSpan.parentNode = reflClosedRoot;
      closedLblSpan.getRootNode = () => reflClosedRoot;
      closedLblText.getRootNode = () => reflClosedRoot;
      closedMap.set(reflHost, reflClosedRoot);
      const midSpan = makeEl('span', { id: 'mid-ref' }, []);
      midSpan.ariaLabelledByElements = [closedLblSpan];
      const indirectRefInput = makeEl('input', { 'aria-labelledby': 'mid-ref' });
      const reflDoc = { firstElementChild: makeEl('body', {}, [reflHost, midSpan, indirectRefInput]), getElementById: (id) => (id === 'mid-ref' ? midSpan : null) };
      reflHost.getRootNode = () => reflDoc;
      midSpan.getRootNode = () => reflDoc;
      indirectRefInput.getRootNode = () => reflDoc;
      closedCtx.document = reflDoc;
      const preRefl = runClosedArm('c-refl-lbl', 'http://localhost:3000', 'passw|card\\s+number', 50_000, 16, 30_000);
      assert.equal(preRefl.closedTainted, false, 'ordinary indirect closed-root label starts untainted');
      const reflGuard = closedCtx.__impeccableClosedGuards.get('c-refl-lbl');
      assert.equal(reflGuard.labelDeps.has(closedLblSpan), true, 'closed-root span reached via indirect aria-labelledby + ariaLabelledByElements enters state.labelDeps (Round 18 P1-1)');
      reflGuard.onClosedMutation([{ type: 'characterData', target: closedLblText }]);
      assert.equal(runClosedFin('c-refl-lbl', 50_000).closedTainted, true, 'characterData inside indirectly referenced closed-root label taints guard (Round 18 P1-1)');
      closedCtx.document = closedDoc;

      // Inherited-origin about:srcdoc (origin === 'null') stays guarded rather than excluded (Round 4 P2-4).
      closedCtx.location = { href: 'about:srcdoc', origin: 'null' };
      const srcdocPre = runClosedArm('c-srcdoc', 'http://localhost:3000', 'passw|card\\s+number', 50_000, 16, 30_000);
      assert.equal(srcdocPre.excluded, false);
      assert.equal(runClosedFin('c-srcdoc', 50_000).excluded, false);
      closedCtx.location = { href: 'http://localhost:3000/', origin: 'http://localhost:3000' };

      // Short-lived detached closed host taints frame (P1-4).
      closedObservers.length = 0;
      const preShort = runClosedArm('c-short', 'http://localhost:3000', 'passw|card\\s+number', 50_000, 16, 30_000);
      const ephemeralHost = makeEl('x-card', {});
      closedMap.set(ephemeralHost, { firstElementChild: makeEl('input', { 'data-impeccable-secret-field': '' }) });
      closedObservers[0].queue.push({ type: 'childList', target: cleanBody, addedNodes: [], removedNodes: [ephemeralHost] });
      assert.equal(runClosedFin('c-short', 50_000).closedTainted, true, 'detached short-lived closed-root host taints frame');
      assert.equal(preShort.ok, true);

      // Added/removed host carrying an unfamiliar open shadow root also taints closed-root guard (Round 5 P1-1).
      closedObservers.length = 0;
      const preOpenDetached = runClosedArm('c-open-detached', 'http://localhost:3000', 'passw|card\\s+number', 50_000, 16, 30_000);
      const ephemeralOpenHost = makeEl('x-open-card', {});
      ephemeralOpenHost.shadowRoot = { firstElementChild: makeEl('div', {}) };
      closedObservers[0].queue.push({ type: 'childList', target: cleanBody, addedNodes: [ephemeralOpenHost], removedNodes: [ephemeralOpenHost] });
      assert.equal(preOpenDetached.ok, true);
      assert.equal(runClosedFin('c-open-detached', 50_000).closedTainted, true, 'unfamiliar open shadow root in childList taints closed-root guard (Round 5 P1-1)');

      // Cross-origin frame excluded without walking DOM (Round 3 P2-5).
      const crossPre = runClosedArm('c-xorigin', 'https://other.example', 'passw|card\\s+number', 50_000, 16, 30_000);
      assert.equal(crossPre.excluded, true);
      assert.equal(crossPre.closedTainted, false);
      assert.equal(runClosedFin('c-xorigin', 50_000).excluded, true);

      // Missing chrome.dom.openOrClosedShadowRoot fails closed (Round 3 P2-6).
      closedCtx.chrome = {};
      const noCap = runClosedArm('c-nocap', 'http://localhost:3000', 'passw|card\\s+number', 50_000, 16, 30_000);
      assert.equal(noCap.ok, false);
      assert.equal(noCap.closedTainted, true);
      assert.ok(closedObservers.every((mo) => mo.disconnected), 'every closed-root MutationObserver disconnected');

      // Timed-out DOM.resolveNode releases any late-arriving remote object handle (Round 6 P2-4).
      const releasedLate = [];
      let resolveLateNode = null;
      const realNow = Date.now;
      let fakeNow = realNow();
      Date.now = () => fakeNow;
      try {
        chrome.scripting.executeScript = prevExec;
        answers['Runtime.evaluate'] = (p) => {
          const expr = String(p?.expression ?? '');
          const tok = expr.match(/\)\("([^"]+)"/)?.[1];
          if (expr.includes('verifyClosedGuardInExtWorld') && tok) {
            const fid = Number.isInteger(p?.contextId) && p.contextId >= 100 ? p.contextId - 100 : 0;
            return { result: { value: { ok: true, docToken: `${tok}:${fid}` } } };
          }
          if (expr.includes('armTreeGuardInWorld') && tok) return { result: { value: { armed: true, token: tok, overflow: false } } };
          if (expr.includes('finishTreeGuardInWorld') && tok) return { result: { value: { status: 'empty', token: tok, checkAll: false, rootTitleSecret: false } } };
          if (expr.includes('sealTreeGuardInWorld') && tok) return { result: { value: { ok: true, token: tok } } };
          if (expr.includes('cancelTreeGuardInWorld')) return { result: { value: undefined } };
          return { result: { value: page.seen } };
        };
        answers['Accessibility.getFullAXTree'] = () => ({
          nodes: [{ nodeId: '1', role: { value: 'textbox' }, name: { value: 'Note' }, backendDOMNodeId: 999, childIds: [] }],
        });
        answers['DOM.resolveNode'] = () => {
          fakeNow += 6_000;
          return new Promise((r) => { resolveLateNode = r; });
        };
        answers['Runtime.releaseObject'] = ({ objectId }) => { releasedLate.push(objectId); return {}; };
        const timedOutTree = await ops.hear({ what: 'tree' });
        assert.deepEqual(timedOutTree.value, { nodes: [], frames: [], titleRedacted: true, unavailable: true, retryable: false });
        assert.ok(resolveLateNode, 'DOM.resolveNode was started');
        resolveLateNode({ object: { objectId: 'late-obj-999' } });
        await settle(5);
        assert.deepEqual(releasedLate, ['late-obj-999'], 'late-resolving remote object handle is released after timeout (Round 6 P2-4)');
      } finally {
        Date.now = realNow;
      }

      // Round 10 P1-1, P1-2, P2-3, P2-4, P3-5 regressions against REAL production in-world functions:
      {
        const driverSrc = readFileSync(path.join(ROOT, 'extension/walks/driver.js'), 'utf8');
        const extractFn = (name) => {
          const start = driverSrc.indexOf(`function ${name}(`);
          assert.ok(start >= 0, `found ${name}`);
          let depth = 0, i = driverSrc.indexOf('{', start), inStr = null, esc = false;
          for (; i < driverSrc.length; i++) {
            const ch = driverSrc[i];
            if (inStr) { if (esc) esc = false; else if (ch === '\\') esc = true; else if (ch === inStr) inStr = null; continue; }
            if (ch === '/' && driverSrc[i + 1] === '/') { i = driverSrc.indexOf('\n', i + 2); if (i < 0) break; continue; }
            if (ch === '/' && driverSrc[i + 1] === '*') { i = driverSrc.indexOf('*/', i + 2); if (i < 0) break; i++; continue; }
            if (ch === '\'' || ch === '"' || ch === '`') { inStr = ch; continue; }
            if (ch === '{') depth++;
            else if (ch === '}' && --depth === 0) return driverSrc.slice(start, i + 1);
          }
          throw new Error(`unterminated ${name}`);
        };
        const secretNameMatch = driverSrc.match(/const SECRET_NAME = \/(.+)\/iu?;/);
        assert.ok(secretNameMatch, 'extracted SECRET_NAME');
        const secretPattern = secretNameMatch[1];
        const normSrc = extractFn('normalizeSecretText');
        const armSrc = extractFn('armTreeGuardInWorld');
        const finSrc = extractFn('finishTreeGuardInWorld');
        const sealSrc = extractFn('sealTreeGuardInWorld');
        const batchSrc = extractFn('classifyFlaggedBatchInWorld');
        const classifySrc = extractFn('classifyNodeInWorld');
        const closedArmSrc = extractFn('armClosedRootGuard');
        const closedFinSrc = extractFn('finishClosedRootGuard');

        // Build a lightweight DOM tree with:
        // (1) ARIA fallback-role custom textbox (`role="foo textbox"`, `id="card_number"`, innocuous AX label)
        // (2) Custom element with no raw role attribute (ElementInternals textbox: AX `textLike=true`, `id="cvc_code"`)
        // (3) Fragmented native `<label><span>Credit</span><span>card</span></label>` with overriding `aria-label="Account field"`
        // (4) Implicit `<label>Card number <textarea>4242-SECRET-VALUE</textarea></label>` spying on whether textarea's text node is EVER read!
        // (5) Unrelated status `<span>Status: ready</span>` for testing non-invalidating `characterData` during `checking`
        const makeEl = (tag, attrs = {}, children = []) => {
          const map = new Map(Object.entries(attrs).map(([k, v]) => [k.toLowerCase(), String(v)]));
          const el = {
            nodeType: 1,
            tagName: tag.toUpperCase(),
            namespaceURI: 'http://www.w3.org/1999/xhtml',
            isConnected: true,
            parentNode: null,
            parentElement: null,
            childNodes: [],
            firstElementChild: null,
            nextElementSibling: null,
            labels: [],
            style: {},
            hasAttribute: (k) => map.has(String(k).toLowerCase()),
            getAttribute: (k) => (map.has(String(k).toLowerCase()) ? map.get(String(k).toLowerCase()) : null),
            setAttribute: (k, v) => map.set(String(k).toLowerCase(), String(v)),
            removeAttribute: (k) => map.delete(String(k).toLowerCase()),
            getRootNode: () => doc,
          };
          for (const ch of children) {
            el.childNodes.push(ch);
            ch.parentNode = el;
            ch.parentElement = el;
          }
          const elKids = children.filter((c) => c.nodeType === 1);
          el.firstElementChild = elKids[0] ?? null;
          for (let i = 0; i < elKids.length; i++) elKids[i].nextElementSibling = elKids[i + 1] ?? null;
          return el;
        };
        const makeText = (val, onRead) => {
          const t = { nodeType: 3, isConnected: true, parentNode: null, parentElement: null, getRootNode: () => doc };
          Object.defineProperty(t, 'length', { get() { onRead?.(); return val.length; } });
          Object.defineProperty(t, 'nodeValue', { get() { onRead?.(); return val; } });
          t.substringData = (a, b) => { onRead?.(); return val.slice(a, a + b); };
          return t;
        };

        let textareaValueReads = 0;
        let trailingLabelReads = 0;
        const fallbackRoleBox = makeEl('div', { role: 'foo textbox', id: 'card_number', 'aria-label': 'Entry' });
        const internalsBox = makeEl('x-input', { id: 'cvc_code', 'aria-label': 'Entry' });
        const fragSpan1 = makeEl('span', {}, [makeText('Credit')]);
        const fragSpan2 = makeEl('span', {}, [makeText('card')]);
        const fragLabel = makeEl('label', { for: 'frag-input' }, [fragSpan1, fragSpan2]);
        const fragInput = makeEl('input', { type: 'text', id: 'frag-input', 'aria-label': 'Account field' });
        fragInput.labels = [fragLabel];
        fragLabel.control = fragInput;

        const secretTextareaText = makeText('4242-4242-4242-4242', () => { textareaValueReads++; });
        const wrappedTextarea = makeEl('textarea', { id: 'wrapped-ta' }, [secretTextareaText]);
        const trailingLabelText = makeText(' extra trailing hint', () => { trailingLabelReads++; });
        const implicitLabel = makeEl('label', {}, [makeText('Card number '), wrappedTextarea, trailingLabelText]);
        wrappedTextarea.labels = [implicitLabel];
        implicitLabel.control = wrappedTextarea;

        const statusText = makeText('Status: ready');
        const statusSpan = makeEl('span', { id: 'status' }, [statusText]);

        const body = makeEl('body', {}, [fallbackRoleBox, internalsBox, fragLabel, fragInput, implicitLabel, statusSpan]);
        const htmlEl = makeEl('html', {}, [body]);
        const byIdMap = new Map([
          ['card_number', fallbackRoleBox],
          ['cvc_code', internalsBox],
          ['frag-input', fragInput],
          ['wrapped-ta', wrappedTextarea],
          ['status', statusSpan],
        ]);
        const doc = {
          nodeType: 9,
          firstElementChild: htmlEl,
          getElementById: (id) => byIdMap.get(id) ?? null,
        };
        const observers = [];
        class MockMutationObserver {
          constructor(cb) { this.cb = cb; this.records = []; observers.push(this); }
          observe() {}
          disconnect() {}
          takeRecords() { const r = this.records; this.records = []; return r; }
        }
        const sb = vm.createContext({
          globalThis: null,
          document: doc,
          location: { href: 'http://localhost:3000/', origin: 'http://localhost:3000' },
          MutationObserver: MockMutationObserver,
          setTimeout: unrefTimer,
          clearTimeout,
          RegExp,
          Map,
          Set,
          Array,
          String,
          Number,
          Boolean,
          Math,
          Date,
        });
        sb.globalThis = sb;
        const armed = vm.runInContext(`(${armSrc})("r10", "http://localhost:3000", ${JSON.stringify(secretPattern)}, (${normSrc}), 5000, 1000, 64, 5000)`, sb);
        assert.equal(armed.armed, true);
        const st = sb.__impeccableTreeGuards.get('r10');
        // P1-1: fallback ARIA role detected during initial arm scan AND via classifyNodeInWorld; ElementInternals AX textbox detected via classifyNodeInWorld!
        assert.equal(st.secret.has(fallbackRoleBox), true, 'role="foo textbox" with secret id is flagged during initial arm (Round 10 P1-1)');
        const clsInternals = vm.runInContext(`(${classifySrc})`, sb).call(internalsBox, 'r10', 'Entry', true);
        assert.deepEqual({ ...clsInternals }, { secret: true, marked: false }, 'AX-confirmed textLike control triggers full attribute classification even without raw role attribute (Round 10 P1-1)');
        // P1-2: fragmented native label `<span>Credit</span><span>card</span>` with overriding innocuous `aria-label` is flagged!
        assert.equal(st.secret.has(fragInput), true, 'fragmented <span>Credit</span><span>card</span> label is recognized as Credit card despite overriding aria-label (Round 10 P1-2)');
        // P2-3: implicit `<label>Card number <textarea>4242...</textarea></label>` flags textarea WITHOUT EVER reading textarea value text node or trailing text after match!
        assert.equal(st.secret.has(wrappedTextarea), true, 'wrapped textarea inside implicit Card number label is flagged');
        assert.equal(textareaValueReads, 0, 'label traversal NEVER reads the wrapped subject textarea value text node (Round 10 P2-3)');
        // Whole-label matching (Round 18 P2-5) reads the bounded complete label before evaluating anchored alternatives, while still never reading control values.
        assert.ok(trailingLabelReads > 0, 'bounded complete label is collected before matching whole-label alternatives (Round 18 P2-5)');
        // Also verify armClosedRootGuard does not read wrapped textarea value and recognizes fallback role + fragmented label!
        const closedSb = vm.createContext({
          globalThis: null,
          document: doc,
          location: { href: 'http://localhost:3000/', origin: 'http://localhost:3000' },
          MutationObserver: MockMutationObserver,
          chrome: { dom: { openOrClosedShadowRoot: () => null } },
          setTimeout,
          clearTimeout,
          RegExp,
          Map,
          Set,
          Array,
          String,
          Number,
          Boolean,
          Math,
          Date,
        });
        closedSb.globalThis = closedSb;
        const closedArmed = vm.runInContext(`(${closedArmSrc})("c10", "http://localhost:3000", ${JSON.stringify(secretPattern)}, 5000, 64, 5000)`, closedSb);
        assert.equal(closedArmed.ok, true);
        const closedSt = closedSb.__impeccableClosedGuards.get('c10');
        assert.equal(closedSt.isSecretClosedField(fallbackRoleBox, false), true, 'closed guard recognizes fallback ARIA role (Round 10 P1-1)');
        assert.equal(closedSt.isSecretClosedField(fragInput, false), true, 'closed guard recognizes fragmented label boundary (Round 10 P1-2)');
        assert.equal(closedSt.isSecretClosedField(wrappedTextarea, false), true, 'closed guard flags wrapped textarea');
        assert.equal(textareaValueReads, 0, 'closed guard label traversal NEVER reads wrapped textarea value (Round 10 P2-3)');
        // P2-4: unrelated characterData mutation during `checking` does NOT invalidate the read!
        const fin = vm.runInContext(`(${finSrc})("r10", 1000)`, sb);
        assert.equal(fin.status, 'check');
        st.onMutation([{ type: 'characterData', target: statusText }]);
        const sealed = vm.runInContext(`(${sealSrc})("r10")`, sb);
        assert.equal(sealed.ok, true, 'unrelated characterData during checking does not invalidate snapshot (Round 10 P2-4)');

        // Round 11 P1-2: normalization-aligned secret names (`pass_code`, `passCode`, `passWord`, `pass_word`, `6-digit code`, `4-digit PIN`) vs safe negatives!
        const r11Positives = [
          makeEl('input', { type: 'text', name: 'pass_code', 'aria-label': 'Entry' }),
          makeEl('input', { type: 'text', id: 'passCode', 'aria-label': 'Entry' }),
          makeEl('input', { type: 'text', name: 'passWord', 'aria-label': 'Entry' }),
          makeEl('input', { type: 'text', id: 'pass_word', 'aria-label': 'Entry' }),
          makeEl('input', { type: 'text', 'aria-label': '6-digit code' }),
          makeEl('input', { type: 'text', 'aria-label': '4-digit PIN' }),
          makeEl('div', { role: 'textbox', name: 'pass_code', 'aria-label': 'Entry' }),
        ];
        const r11Negatives = [
          makeEl('input', { type: 'text', 'aria-label': 'Postal code' }),
          makeEl('input', { type: 'text', 'aria-label': 'Promo code' }),
          makeEl('input', { type: 'text', 'aria-label': 'Card title' }),
          makeEl('input', { type: 'text', 'aria-label': '5-digit zip code' }),
          makeEl('input', { type: 'text', 'aria-label': '10-digit phone number' }),
        ];
        // Round 11 P2-3: aria-labelledby pointing directly to a secret <textarea> or ARIA textbox must taint WITHOUT reading their text children!
        let refTextareaReads = 0;
        let refAriaBoxReads = 0;
        const refSecretTa = makeEl('textarea', { id: 'ref-ta', autocomplete: 'one-time-code' }, [makeText('918273', () => { refTextareaReads++; })]);
        const refAriaBox = makeEl('div', { role: 'textbox', id: 'ref-tb', 'aria-label': 'Credit card' }, [makeText('4242-9999', () => { refAriaBoxReads++; })]);
        const refTargetInput1 = makeEl('input', { type: 'text', id: 'ref-in-1', 'aria-labelledby': 'ref-ta' });
        const refTargetInput2 = makeEl('input', { type: 'text', id: 'ref-in-2', 'aria-labelledby': 'ref-tb' });
        const r11Body = makeEl('body', {}, [...r11Positives, ...r11Negatives, refSecretTa, refAriaBox, refTargetInput1, refTargetInput2]);
        const r11Html = makeEl('html', {}, [r11Body]);
        const r11ById = new Map([
          ['ref-ta', refSecretTa],
          ['ref-tb', refAriaBox],
          ['ref-in-1', refTargetInput1],
          ['ref-in-2', refTargetInput2],
        ]);
        const r11Doc = { nodeType: 9, firstElementChild: r11Html, getElementById: (id) => r11ById.get(id) ?? null };
        for (const el of [...r11Positives, ...r11Negatives, refSecretTa, refAriaBox, refTargetInput1, refTargetInput2]) el.getRootNode = () => r11Doc;
        const r11Sb = vm.createContext({
          globalThis: null, document: r11Doc, location: { href: 'http://localhost:3000/', origin: 'http://localhost:3000' },
          MutationObserver: MockMutationObserver, setTimeout: unrefTimer, clearTimeout, RegExp, Map, Set, Array, String, Number, Boolean, Math, Date,
        });
        r11Sb.globalThis = r11Sb;
        assert.equal(vm.runInContext(`(${armSrc})("r11", "http://localhost:3000", ${JSON.stringify(secretPattern)}, (${normSrc}), 5000, 1000, 64, 5000)`, r11Sb).armed, true);
        const r11St = r11Sb.__impeccableTreeGuards.get('r11');
        const r11Cls = vm.runInContext(`(${classifySrc})`, r11Sb);
        for (const pos of r11Positives) {
          assert.equal(r11St.secret.has(pos), true, `positive ${pos.getAttribute('name') || pos.getAttribute('id') || pos.getAttribute('aria-label')} flagged in arm (Round 11 P1-2)`);
          assert.equal(r11Cls.call(pos, 'r11', pos.getAttribute('aria-label') ?? '', true).secret, true, 'positive flagged in classifyNodeInWorld (Round 11 P1-2)');
        }
        for (const neg of r11Negatives) {
          assert.equal(r11St.secret.has(neg), false, `negative ${neg.getAttribute('aria-label')} not false-positived in arm (Round 11 P1-2)`);
          assert.equal(r11Cls.call(neg, 'r11', neg.getAttribute('aria-label') ?? '', true).secret, false, 'negative not false-positived in classifyNodeInWorld (Round 11 P1-2)');
        }
        assert.equal(r11St.secret.has(refTargetInput1), true, 'input referencing secret textarea via aria-labelledby is tainted (Round 11 P2-3)');
        assert.equal(r11St.secret.has(refTargetInput2), true, 'input referencing secret ARIA textbox via aria-labelledby is tainted (Round 11 P2-3)');
        assert.equal(refTextareaReads, 0, 'aria-labelledby traversal NEVER reads referenced textarea text children (Round 11 P2-3)');
        assert.equal(refAriaBoxReads, 0, 'aria-labelledby traversal NEVER reads referenced ARIA textbox text children (Round 11 P2-3)');
        // Verify closed-root guard also excludes referenced textarea & ARIA textbox text children!
        const r11ClosedSb = vm.createContext({
          globalThis: null, document: r11Doc, location: { href: 'http://localhost:3000/', origin: 'http://localhost:3000' },
          MutationObserver: MockMutationObserver, chrome: { dom: { openOrClosedShadowRoot: () => null } },
          setTimeout: unrefTimer, clearTimeout, RegExp, Map, Set, Array, String, Number, Boolean, Math, Date,
        });
        r11ClosedSb.globalThis = r11ClosedSb;
        assert.equal(vm.runInContext(`(${closedArmSrc})("c11", "http://localhost:3000", ${JSON.stringify(secretPattern)}, 5000, 64, 5000)`, r11ClosedSb).ok, true);
        const r11ClosedSt = r11ClosedSb.__impeccableClosedGuards.get('c11');
        assert.equal(r11ClosedSt.isSecretClosedField(refTargetInput1, false), true, 'closed guard taints input referencing secret textarea');
        assert.equal(r11ClosedSt.isSecretClosedField(refTargetInput2, false), true, 'closed guard taints input referencing secret ARIA textbox');
        assert.equal(refTextareaReads, 0, 'closed guard NEVER reads referenced textarea text children (Round 11 P2-3)');
        assert.equal(refAriaBoxReads, 0, 'closed guard NEVER reads referenced ARIA textbox text children (Round 11 P2-3)');

        // Round 11 P1-1: Real observer-to-retry path!
        // (a) Page with a secret field that loses autocomplete while an unrelated status span has a childList update MUST return retryable: false (never discards secret history)!
        const secretCheckoutInput = makeEl('input', { type: 'text', autocomplete: 'cc-number' });
        const unrelatedStatus = makeEl('div', { id: 'live-status' }, [makeText('Ready')]);
        const checkoutDoc = { nodeType: 9, firstElementChild: makeEl('html', {}, [makeEl('body', {}, [secretCheckoutInput, unrelatedStatus])]), getElementById: () => null };
        secretCheckoutInput.getRootNode = () => checkoutDoc;
        unrelatedStatus.getRootNode = () => checkoutDoc;
        const checkoutSb = vm.createContext({
          globalThis: null, document: checkoutDoc, location: { href: 'http://localhost:3000/', origin: 'http://localhost:3000' },
          MutationObserver: MockMutationObserver, setTimeout: unrefTimer, clearTimeout, RegExp, Map, Set, Array, String, Number, Boolean, Math, Date,
        });
        checkoutSb.globalThis = checkoutSb;
        assert.equal(vm.runInContext(`(${armSrc})("r11-sec", "http://localhost:3000", ${JSON.stringify(secretPattern)}, (${normSrc}), 5000, 1000, 64, 5000)`, checkoutSb).armed, true);
        const checkoutSt = checkoutSb.__impeccableTreeGuards.get('r11-sec');
        checkoutSt.onMutation([{ type: 'childList', target: unrelatedStatus, addedNodes: [makeEl('span', {}, [makeText('Updated')])], removedNodes: [] }]);
        const checkoutFin = vm.runInContext(`(${finSrc})("r11-sec", 1000)`, checkoutSb);
        assert.equal(checkoutFin.status, 'failed');
        assert.equal(checkoutFin.invalidated, true);
        assert.equal(checkoutFin.retryable, false, 'attempt that observed a secret field NEVER permits retry after unrelated childList (Round 11 P1-1)');

        // (b) Secret-free page with a benign unrelated childList update returns retryable: true, and hearTree recovers through the real observer-to-retry path!
        const cleanStatus = makeEl('div', { id: 'clean-status' }, [makeText('Idle')]);
        const cleanDoc = { nodeType: 9, firstElementChild: makeEl('html', {}, [makeEl('body', {}, [cleanStatus])]), getElementById: () => null };
        cleanStatus.getRootNode = () => cleanDoc;
        const cleanSb = vm.createContext({
          globalThis: null, document: cleanDoc, location: { href: 'http://localhost:3000/', origin: 'http://localhost:3000' },
          MutationObserver: MockMutationObserver, setTimeout: unrefTimer, clearTimeout, RegExp, Map, Set, Array, String, Number, Boolean, Math, Date,
        });
        cleanSb.globalThis = cleanSb;
        let obsAttempts = 0;
        chrome.webNavigation.frames = [{ frameId: 0, parentFrameId: -1, cdpFrameId: 'main' }];
        chrome.scripting.executeScript = ({ func, args: callArgs }) => {
          if (func?.name === 'armClosedRootGuard') return [{ frameId: 0, documentId: 'd0', result: { ok: true, token: callArgs[0], docToken: `${callArgs[0]}:0`, excluded: false, closedTainted: false, hasClosedRoots: false } }];
          if (func?.name === 'finishClosedRootGuard') return [{ frameId: 0, documentId: 'd0', result: { ok: true, token: callArgs[0], docToken: `${callArgs[0]}:0`, excluded: false, closedTainted: false, hasClosedRoots: false } }];
          return [];
        };
        answers['DOM.resolveNode'] = ({ backendNodeId }) => ({ object: { objectId: `el-${backendNodeId}` } });
        answers['Page.getFrameTree'] = () => ({ frameTree: { frame: { id: 'main', loaderId: 'l1', url: 'http://localhost:3000/' }, childFrames: [] } });
        answers['Page.createIsolatedWorld'] = was['Page.createIsolatedWorld'];
        answers['Accessibility.getFullAXTree'] = () => {
          obsAttempts++;
          if (obsAttempts === 1) {
            // Simulate a benign unrelated childList mutation during attempt 1 on a secret-free page!
            const latestTok = Array.from(cleanSb.__impeccableTreeGuards.keys()).at(-1);
            cleanSb.__impeccableTreeGuards.get(latestTok)?.onMutation([{ type: 'childList', target: cleanStatus, addedNodes: [makeEl('span', {}, [makeText('Tick')])], removedNodes: [] }]);
          }
          return { nodes: [{ nodeId: '1', role: { value: 'RootWebArea' }, name: { value: 'Clean' }, childIds: ['2'] }, text('2', 'Live clean view')] };
        };
        answers['Runtime.evaluate'] = (p) => {
          const expr = String(p?.expression ?? '');
          const tok = expr.match(/\)\("([^"]+)"/)?.[1];
          if (expr.includes('verifyClosedGuardInExtWorld') && tok) return { result: { value: { ok: true, docToken: `${tok}:0` } } };
          if (expr.includes('armTreeGuardInWorld') || expr.includes('rearmTreeGuardInWorld') || expr.includes('finishTreeGuardInWorld') || expr.includes('sealTreeGuardInWorld') || expr.includes('cancelTreeGuardInWorld')) {
            return { result: { value: vm.runInContext(expr, cleanSb) } };
          }
          return { result: { value: page.seen } };
        };
        const realRetryRes = await ops.hear({ what: 'tree' });
        assert.equal(obsAttempts, 2, 'real observer-to-retry path recovers on attempt 2 for benign secret-free childList (Round 11 P1-1)');
        assert.equal(realRetryRes.value.nodes.length, 2);

        // (c) Closed-root post-check failure NEVER retries even if main-world guard marked retryable!
        let closedFailAttempts = 0;
        chrome.scripting.executeScript = ({ func, args: callArgs }) => {
          if (func?.name === 'armClosedRootGuard') {
            closedFailAttempts++;
            return [{ frameId: 0, documentId: 'd0', result: { ok: true, token: callArgs[0], docToken: `${callArgs[0]}:0`, excluded: false, closedTainted: false, hasClosedRoots: true } }];
          }
          if (func?.name === 'finishClosedRootGuard') {
            return [{ frameId: 0, documentId: 'd0', result: { ok: true, token: callArgs[0], docToken: `${callArgs[0]}:0`, excluded: false, closedTainted: true, hasClosedRoots: true } }];
          }
          return [];
        };
        answers['Accessibility.getFullAXTree'] = () => {
          const latestTok = Array.from(cleanSb.__impeccableTreeGuards.keys()).at(-1);
          cleanSb.__impeccableTreeGuards.get(latestTok)?.onMutation([{ type: 'childList', target: cleanStatus, addedNodes: [makeEl('span', {}, [makeText('Tick')])], removedNodes: [] }]);
          return { nodes: [{ nodeId: '1', role: { value: 'RootWebArea' }, name: { value: 'Clean' }, childIds: ['2'] }, text('2', 'Live')] };
        };
        const closedTaintNoRetry = await ops.hear({ what: 'tree' });
        assert.equal(closedFailAttempts, 1, 'closed-root post-check failure prohibits retries (Round 11 P1-1)');
        assert.deepEqual(closedTaintNoRetry.value, { nodes: [], frames: [], titleRedacted: true, unstable: true, retryable: false });

        // Round 12 P1-1: DOM ancestor taint (`containsFlagged: true`) scrubs collapsed native <option>/<button> names and promotes <select> to secret while keeping unrelated siblings!
        chrome.scripting.executeScript = ({ func, args: callArgs }) => {
          if (func?.name === 'armClosedRootGuard') return [{ frameId: 0, documentId: 'd0', result: { ok: true, token: callArgs[0], docToken: `${callArgs[0]}:0`, excluded: false, closedTainted: false, hasClosedRoots: false } }];
          if (func?.name === 'finishClosedRootGuard') return [{ frameId: 0, documentId: 'd0', result: { ok: true, token: callArgs[0], docToken: `${callArgs[0]}:0`, excluded: false, closedTainted: false, hasClosedRoots: false } }];
          return [];
        };
        answers['Accessibility.getFullAXTree'] = () => ({
          nodes: [
            { nodeId: '1', role: { value: 'RootWebArea' }, name: { value: 'Form' }, childIds: ['2', '5', '6'] },
            { nodeId: '2', role: { value: 'combobox' }, name: { value: 'Saved' }, value: { value: 'OPT_SECRET_4242' }, backendDOMNodeId: 601, childIds: ['3', '4'] },
            { nodeId: '3', role: { value: 'option' }, name: { value: 'OPT_SECRET_4242' }, backendDOMNodeId: 602, childIds: [] },
            { nodeId: '4', role: { value: 'option' }, name: { value: 'Plain' }, backendDOMNodeId: 603, childIds: [] },
            { nodeId: '5', role: { value: 'button' }, name: { value: 'BTN_SECRET_918273' }, backendDOMNodeId: 604, childIds: [] },
            { nodeId: '6', role: { value: 'StaticText' }, name: { value: 'Public sibling' }, backendDOMNodeId: 605, childIds: [] },
          ],
        });
        answers['Runtime.evaluate'] = (p) => {
          const expr = String(p?.expression ?? '');
          const tok = expr.match(/\)\("([^"]+)"/)?.[1];
          if (expr.includes('verifyClosedGuardInExtWorld') && tok) return { result: { value: { ok: true, docToken: `${tok}:0` } } };
          if (expr.includes('armTreeGuardInWorld') && tok) return { result: { value: { armed: true, token: tok } } };
          if (expr.includes('finishTreeGuardInWorld') && tok) return { result: { value: { status: 'check', token: tok, checkAll: true, rootTitleSecret: false } } };
          if (expr.includes('collectFlaggedNodesInWorld') && tok) return { result: { objectId: 'collapsed-flagged' } };
          if (expr.includes('sealTreeGuardInWorld') && tok) return { result: { value: { ok: true, token: tok } } };
          if (expr.includes('cancelTreeGuardInWorld')) return { result: { value: undefined } };
          return { result: { value: page.seen } };
        };
        const prevResolve = answers['DOM.resolveNode'];
        const prevCallFn = answers['Runtime.callFunctionOn'];
        answers['DOM.resolveNode'] = ({ backendNodeId }) => ({ object: { objectId: `el-${backendNodeId}` } });
        answers['Runtime.callFunctionOn'] = ({ objectId, functionDeclaration, arguments: fnArgs }) => {
          const id = Number(String(objectId ?? '').replace('el-', ''));
          if (String(functionDeclaration ?? '').includes('classifyNodeInWorld')) return { result: { value: { secret: false, marked: false } } };
          if (String(functionDeclaration ?? '').includes('classifyFlaggedBatchInWorld')) {
            return { result: { value: batchCodes(objectId, fnArgs, () => false, (n) => n === 601 || n === 602 || n === 604) } };
          }
          const hasCollapsedMarked = id === 601 || id === 602 || id === 604;
          return { result: { value: { direct: false, containsFlagged: hasCollapsedMarked } } };
        };
        const collapsedRes = await ops.hear({ what: 'tree' });
        answers['DOM.resolveNode'] = prevResolve;
        answers['Runtime.callFunctionOn'] = prevCallFn;
        const collapsedJson = JSON.stringify(collapsedRes.value);
        assert.doesNotMatch(collapsedJson, /OPT_SECRET_4242|BTN_SECRET_918273/, 'containsFlagged scrubs collapsed option/button names and promotes select to secret (Round 12 P1-1)');
        assert.match(collapsedJson, /Public sibling/, 'unrelated sibling text remains intact');

        // Round 12 P1-2: ElementInternals custom element gets pre-snapshot observation so mutating describedby hint flags it, AND unobserved AX controls fail closed!
        const hintText = makeText('Verification code');
        const hintSpan = makeEl('span', { id: 'ei-hint' }, [hintText]);
        const eiCustom = makeEl('x-code-box', { id: 'ei-box', 'aria-describedby': 'ei-hint', 'aria-label': 'Entry' });
        const unobservedDiv = makeEl('div', { id: 'plain-div', 'aria-label': 'Entry' });
        const eiDoc = {
          nodeType: 9,
          firstElementChild: makeEl('html', {}, [makeEl('body', {}, [hintSpan, eiCustom, unobservedDiv])]),
          getElementById: (id) => (id === 'ei-hint' ? hintSpan : id === 'ei-box' ? eiCustom : id === 'plain-div' ? unobservedDiv : null),
        };
        for (const n of [hintText, hintSpan, eiCustom, unobservedDiv]) n.getRootNode = () => eiDoc;
        const eiSb = vm.createContext({
          globalThis: null, document: eiDoc, location: { href: 'http://localhost:3000/', origin: 'http://localhost:3000' },
          MutationObserver: MockMutationObserver, setTimeout: unrefTimer, clearTimeout, RegExp, Map, Set, Array, String, Number, Boolean, Math, Date,
        });
        eiSb.globalThis = eiSb;
        assert.equal(vm.runInContext(`(${armSrc})("r12-ei", "http://localhost:3000", ${JSON.stringify(secretPattern)}, (${normSrc}), 5000, 1000, 64, 5000)`, eiSb).armed, true);
        const eiSt = eiSb.__impeccableTreeGuards.get('r12-ei');
        assert.equal(eiSt.observedControls.has(eiCustom), true, 'custom element registered in observedControls pre-snapshot (Round 12 P1-2)');
        // Mutate the describedby hint during capture!
        eiSt.onMutation([{ type: 'characterData', target: hintText }]);
        assert.equal(eiSt.mutated.has(eiCustom), true, 'mutating describedby hint flags ElementInternals custom element (Round 12 P1-2)');
        const eiCls = vm.runInContext(`(${classifySrc})`, eiSb);
        // Unobserved non-field element reporting AX textLike=true fails closed!
        assert.equal(eiCls.call(unobservedDiv, 'r12-ei', 'Entry', true, '').secret, true, 'unobserved AX-only control fails closed in classifyNodeInWorld (Round 12 P1-2)');
        // AX description alone triggers secret classification even when name is neutral!
        assert.equal(eiCls.call(eiCustom, 'r12-ei', 'Entry', true, 'Enter your 6-digit code').secret, true, 'AX description classified in classifyNodeInWorld (Round 12 P1-2)');

        // Round 18 P1-2: Sibling class mutation is NON-RETRYABLE when a stylesheet has cross-element CSS selectors (`:has()`, `~`, `+`), and RETRYABLE only when stylesheet analysis excludes cross-element rules!
        const makeStyleRule = (selectorText, props) => {
          const keys = Object.keys(props);
          const style = Object.assign([...keys], { getPropertyValue: (p) => props[p] ?? '' });
          return { selectorText, style };
        };
        const sibBtn = makeEl('div', { id: 'sib' });
        const sibIn = makeEl('input', { id: 'sib-in', 'aria-label': 'Note' });
        const sibDocWithHas = {
          nodeType: 9,
          firstElementChild: makeEl('html', {}, [makeEl('body', {}, [sibBtn, sibIn])]),
          getElementById: () => null,
          styleSheets: [{ cssRules: [makeStyleRule('body:has(#sib.on) #lbl::before', { content: '"Password"' })] }],
        };
        sibBtn.getRootNode = () => sibDocWithHas;
        sibIn.getRootNode = () => sibDocWithHas;
        const sibHasSb = vm.createContext({
          globalThis: null, document: sibDocWithHas, location: { href: 'http://localhost:3000/', origin: 'http://localhost:3000' },
          MutationObserver: MockMutationObserver, setTimeout: unrefTimer, clearTimeout, RegExp, Map, Set, Array, String, Number, Boolean, Math, Date,
        });
        sibHasSb.globalThis = sibHasSb;
        assert.equal(vm.runInContext(`(${armSrc})("r18-has", "http://localhost:3000", ${JSON.stringify(secretPattern)}, (${normSrc}), 5000, 1000, 64, 5000)`, sibHasSb).armed, true);
        sibHasSb.__impeccableTreeGuards.get('r18-has').onMutation([{ type: 'attributes', attributeName: 'class', target: sibBtn }]);
        const sibHasFin = vm.runInContext(`(${finSrc})("r18-has", 1000)`, sibHasSb);
        assert.equal(sibHasFin.status, 'check', 'sibling class mutation with :has() rule withholds controls instead of rejecting entire page (Round 26 P2-3)');
        assert.equal(sibHasSb.__impeccableTreeGuards.get('r18-has').flagged.has(sibIn), true, 'control is withheld when :has() sibling class changes (Round 18 P1-2, Round 26 P2-3)');
        // And after an invalidation, a :has() sibling class mutation still prohibits history-free retry (Round 18 P1-2):
        assert.equal(vm.runInContext(`(${armSrc})("r18-has-retry", "http://localhost:3000", ${JSON.stringify(secretPattern)}, (${normSrc}), 5000, 1000, 64, 5000)`, sibHasSb).armed, true);
        sibHasSb.__impeccableTreeGuards.get('r18-has-retry').onMutation([
          { type: 'childList', target: sibBtn, addedNodes: [], removedNodes: [] },
          { type: 'attributes', attributeName: 'class', target: sibBtn },
        ]);
        const sibHasRetryFin = vm.runInContext(`(${finSrc})("r18-has-retry", 1000)`, sibHasSb);
        assert.equal(sibHasRetryFin.status, 'failed');
        assert.equal(sibHasRetryFin.retryable, false, 'sibling class mutation with :has() stylesheet rule remains non-retryable after invalidation (Round 18 P1-2)');

        const sibDocSafe = {
          nodeType: 9,
          firstElementChild: makeEl('html', {}, [makeEl('body', {}, [sibBtn, sibIn])]),
          getElementById: () => null,
          styleSheets: [{ cssRules: [makeStyleRule('.bar', { width: '50%' })] }],
        };
        sibBtn.getRootNode = () => sibDocSafe;
        sibIn.getRootNode = () => sibDocSafe;
        const sibSafeSb = vm.createContext({
          globalThis: null, document: sibDocSafe, location: { href: 'http://localhost:3000/', origin: 'http://localhost:3000' },
          MutationObserver: MockMutationObserver, setTimeout: unrefTimer, clearTimeout, RegExp, Map, Set, Array, String, Number, Boolean, Math, Date,
        });
        sibSafeSb.globalThis = sibSafeSb;
        assert.equal(vm.runInContext(`(${armSrc})("r18-safe", "http://localhost:3000", ${JSON.stringify(secretPattern)}, (${normSrc}), 5000, 1000, 64, 5000)`, sibSafeSb).armed, true);
        sibSafeSb.__impeccableTreeGuards.get('r18-safe').onMutation([{ type: 'attributes', attributeName: 'style', target: sibBtn }]);
        const sibSafeFin = vm.runInContext(`(${finSrc})("r18-safe", 1000)`, sibSafeSb);
        assert.equal(sibSafeFin.status, 'empty', 'unrelated sibling style mutation with no cross-element CSS rules does not reject or flag controls (Round 18 P1-2, Round 26 P2-3)');

        // Round 18 P1-3 & P2-5: Generated-content-dependent labels (`::after` or `content: var(--missing)` rule) are conservatively redacted, while multi-span ordinary `"Pin" + "to top"` is NOT false-positived by incremental matching!
        const splitPinLbl = makeEl('label', { for: 'pin-top' }, [
          makeEl('span', {}, [makeText('Pin')]),
          makeText(' '),
          makeEl('span', {}, [makeText('to top')]),
        ]);
        const splitPinIn = makeEl('input', { id: 'pin-top', type: 'text' });
        splitPinIn.labels = [splitPinLbl];
        const varLbl = makeEl('label', { id: 'var-lbl', for: 'var-in' }, [makeText('Note')]);
        varLbl.matches = (sel) => sel === '#var-lbl';
        const varIn = makeEl('input', { id: 'var-in', type: 'text' });
        varIn.labels = [varLbl];
        varIn.matches = () => false;
        splitPinLbl.matches = () => false;
        splitPinIn.matches = () => false;
        const r18Doc = {
          nodeType: 9,
          firstElementChild: makeEl('html', {}, [makeEl('body', {}, [splitPinLbl, splitPinIn, varLbl, varIn])]),
          getElementById: () => null,
          styleSheets: [{ cssRules: [makeStyleRule('#var-lbl::before', { content: 'var(--missing)' })] }],
        };
        for (const n of [splitPinLbl, splitPinIn, varLbl, varIn]) n.getRootNode = () => r18Doc;
        const r18Sb = vm.createContext({
          globalThis: null, document: r18Doc, location: { href: 'http://localhost:3000/', origin: 'http://localhost:3000' },
          MutationObserver: MockMutationObserver, setTimeout: unrefTimer, clearTimeout, RegExp, Map, Set, Array, String, Number, Boolean, Math, Date,
        });
        r18Sb.globalThis = r18Sb;
        assert.equal(vm.runInContext(`(${armSrc})("r18-lbl", "http://localhost:3000", ${JSON.stringify(secretPattern)}, (${normSrc}), 5000, 1000, 64, 5000)`, r18Sb).armed, true);
        const r18St = r18Sb.__impeccableTreeGuards.get('r18-lbl');
        assert.equal(r18St.secret.has(splitPinIn), false, 'multi-span "Pin" + "to top" label is NOT false-positived as bare PIN (Round 18 P2-5)');
        assert.equal(r18St.secret.has(varIn), true, 'label matching CSS `content: var(--missing)` rule is conservatively redacted (Round 18 P1-3)');

        // Round 18 P2-4: Failed `CSS.disable` finalization barrier withholds the tree, revokes retryability, and leaves cleanup enabled for `finally`!
        let cssDisableCalls = 0;
        const prevCssDisable = answers['CSS.disable'];
        answers['CSS.disable'] = () => {
          cssDisableCalls++;
          return Promise.reject(new Error('css disable failed'));
        };
        answers['Accessibility.getFullAXTree'] = () => ({
          nodes: [{ nodeId: '1', role: { value: 'RootWebArea' }, name: { value: 'Clean' }, childIds: ['2'] }, text('2', 'Visible')],
        });
        const cssFailRes = await ops.hear({ what: 'tree' });
        answers['CSS.disable'] = prevCssDisable;
        assert.deepEqual(cssFailRes.value, { nodes: [], frames: [], titleRedacted: true, unstable: true, retryable: false }, 'failed CSS.disable barrier withholds tree and revokes retryability (Round 18 P2-4)');
        assert.equal(cssDisableCalls, 2, 'failed CSS.disable keeps cssEnabled set so finally retries cleanup (Round 18 P2-4)');

        // Round 19 P1-1: `aria-owns` mutations invalidate non-retryably even on control-free pages, AND `resolveGuardResult` seeds/expands AX `owns` targets even when the former owner classifies as `0`!
        const r19OwnedSecret = makeEl('span', { 'data-impeccable-secret-field': '' }, [makeText('OWNS_SECRET_99')]);
        const r19OwnedBox = makeEl('div', { id: 'owned-box' }, [r19OwnedSecret]);
        const r19Group = makeEl('div', { role: 'group', 'aria-owns': 'owned-box' }, []);
        const r19OwnsDoc = {
          nodeType: 9,
          firstElementChild: makeEl('html', {}, [makeEl('body', {}, [r19Group, r19OwnedBox])]),
          getElementById: (id) => (id === 'owned-box' ? r19OwnedBox : null),
        };
        for (const n of [r19Group, r19OwnedBox, r19OwnedSecret]) n.getRootNode = () => r19OwnsDoc;
        const r19OwnsSb = vm.createContext({
          globalThis: null, document: r19OwnsDoc, location: { href: 'http://localhost:3000/', origin: 'http://localhost:3000' },
          MutationObserver: MockMutationObserver, setTimeout: unrefTimer, clearTimeout, RegExp, Map, Set, Array, String, Number, Boolean, Math, Date,
        });
        r19OwnsSb.globalThis = r19OwnsSb;
        assert.equal(vm.runInContext(`(${armSrc})("r19-owns", "http://localhost:3000", ${JSON.stringify(secretPattern)}, (${normSrc}), 5000, 1000, 64, 5000)`, r19OwnsSb).armed, true);
        r19OwnsSb.__impeccableTreeGuards.get('r19-owns').onMutation([{ type: 'attributes', attributeName: 'aria-owns', target: r19Group }]);
        const r19OwnsFin = vm.runInContext(`(${finSrc})("r19-owns", 1000)`, r19OwnsSb);
        assert.equal(r19OwnsFin.status, 'failed');
        assert.equal(r19OwnsFin.retryable, false, 'aria-owns mutation on control-free page invalidates non-retryably (Round 19 P1-1)');
        // Also verify resolveGuardResult expands AX `owns` targets even if the former owner classifies as clean (`0`)!
        answers['Accessibility.getFullAXTree'] = () => ({
          nodes: [
            { nodeId: '1', role: { value: 'RootWebArea' }, name: { value: 'Owns' }, childIds: ['2'] },
            { nodeId: '2', role: { value: 'group' }, backendDOMNodeId: 701, properties: [{ name: 'owns', value: { relatedNodes: [{ backendDOMNodeId: 702 }] } }], childIds: ['3'] },
            { nodeId: '3', role: { value: 'generic' }, backendDOMNodeId: 702, childIds: ['4'] },
            { nodeId: '4', role: { value: 'StaticText' }, name: { value: 'OWNED_SECRET_TEXT_703' }, backendDOMNodeId: 703, childIds: [] },
          ],
        });
        const prevResolveR19 = answers['DOM.resolveNode'];
        const prevCallFnR19 = answers['Runtime.callFunctionOn'];
        answers['DOM.resolveNode'] = ({ backendNodeId }) => ({ object: { objectId: `el-${backendNodeId}` } });
        answers['Runtime.callFunctionOn'] = ({ objectId, functionDeclaration, arguments: fnArgs }) => {
          if (String(functionDeclaration ?? '').includes('classifyFlaggedBatchInWorld')) {
            // Former owner 701 reports 0 (clean), owned container 702 reports 1 (containsFlagged), secret text 703 reports 2 (direct)!
            return { result: { value: batchCodes(objectId, fnArgs, (n) => n === 703, (n) => n === 702) } };
          }
          return { result: { value: { secret: false, marked: false } } };
        };
        const r19OwnsTreeRes = await ops.hear({ what: 'tree' });
        answers['DOM.resolveNode'] = prevResolveR19;
        answers['Runtime.callFunctionOn'] = prevCallFnR19;
        assert.doesNotMatch(JSON.stringify(r19OwnsTreeRes.value), /OWNED_SECRET_TEXT_703/, 'resolveGuardResult expands AX owns targets even when former owner classifies as 0 (Round 19 P1-1)');

        // Round 19 P2-2: Actual pseudo-element coverage: static nonsemantic `::after { content: " *"; }` and `content: ""` preserve ordinary fields in BOTH open DOM and closed shadow DOM, while semantic/variable generated content or opaque stylesheets conservatively redact!
        const reqZipLbl = makeEl('label', { for: 'r19-zip' }, [makeText('Postal code')]);
        const reqZipIn = makeEl('input', { id: 'r19-zip', type: 'text' });
        reqZipIn.labels = [reqZipLbl];
        const emptyIconLbl = makeEl('label', { for: 'r19-promo' }, [makeText('Promo code')]);
        const emptyIconIn = makeEl('input', { id: 'r19-promo', type: 'text' });
        emptyIconIn.labels = [emptyIconLbl];
        const semLbl = makeEl('label', { for: 'r19-sem' }, [makeText('Field')]);
        const semIn = makeEl('input', { id: 'r19-sem', type: 'text' });
        semIn.labels = [semLbl];
        const r19DecDoc = {
          nodeType: 9,
          firstElementChild: makeEl('html', {}, [makeEl('body', {}, [reqZipLbl, reqZipIn, emptyIconLbl, emptyIconIn, semLbl, semIn])]),
          getElementById: () => null,
          styleSheets: [{ cssRules: [makeStyleRule('label.req::after', { content: '" *"' }), makeStyleRule('label.icon::before', { content: '""' })] }],
        };
        for (const n of [reqZipLbl, reqZipIn, emptyIconLbl, emptyIconIn, semLbl, semIn]) { n.getRootNode = () => r19DecDoc; n.matches = () => false; }
        const r19DecSb = vm.createContext({
          globalThis: null, document: r19DecDoc, location: { href: 'http://localhost:3000/', origin: 'http://localhost:3000' },
          getComputedStyle: (el, pseudo) => {
            if (el === reqZipLbl && pseudo === '::after') return { content: '" *"' };
            if (el === emptyIconLbl && pseudo === '::before') return { content: '""' };
            if (el === semLbl && pseudo === '::after') return { content: '"Note"' };
            return { content: 'none' };
          },
          MutationObserver: MockMutationObserver, setTimeout: unrefTimer, clearTimeout, RegExp, Map, Set, Array, String, Number, Boolean, Math, Date,
        });
        r19DecSb.globalThis = r19DecSb;
        assert.equal(vm.runInContext(`(${armSrc})("r19-dec", "http://localhost:3000", ${JSON.stringify(secretPattern)}, (${normSrc}), 5000, 1000, 64, 5000)`, r19DecSb).armed, true);
        const r19DecSt = r19DecSb.__impeccableTreeGuards.get('r19-dec');
        assert.equal(r19DecSt.secret.has(reqZipIn), false, 'ordinary "Postal code" with static `::after { content: " *"; }` is preserved (Round 19 P2-2)');
        assert.equal(r19DecSt.secret.has(emptyIconIn), false, 'ordinary "Promo code" with static empty `::before { content: ""; }` is preserved (Round 19 P2-2)');
        assert.equal(r19DecSt.secret.has(semIn), false, 'field with verified static ordinary generated `::after { content: "Note"; }` is preserved (Round 24 P2-5)');
        // Closed shadow root with static `label.req::after { content: " *"; }` stays untainted (does NOT withhold the frame)!
        const closedReqLbl = makeEl('label', { for: 'c-r19-zip' }, [makeText('Postal code')]);
        const closedReqIn = makeEl('input', { id: 'c-r19-zip', type: 'text' });
        closedReqIn.labels = [closedReqLbl];
        closedReqLbl.nextElementSibling = closedReqIn;
        const closedReqHost = makeEl('x-r19-req', {});
        const closedReqRoot = {
          nodeType: 11, host: closedReqHost, firstElementChild: closedReqLbl, childNodes: [closedReqLbl, closedReqIn],
          styleSheets: [{ cssRules: [makeStyleRule('label.req::after', { content: '" *"' })] }],
          getElementById: () => null,
        };
        closedReqLbl.parentNode = closedReqRoot; closedReqLbl.getRootNode = () => closedReqRoot; closedReqLbl.matches = () => false;
        closedReqIn.parentNode = closedReqRoot; closedReqIn.getRootNode = () => closedReqRoot; closedReqIn.matches = () => false;
        const r19ClosedDoc = { nodeType: 9, firstElementChild: makeEl('html', {}, [makeEl('body', {}, [closedReqHost])]), getElementById: () => null, styleSheets: [] };
        closedReqHost.getRootNode = () => r19ClosedDoc;
        const r19ClosedSb = vm.createContext({
          globalThis: null, document: r19ClosedDoc, location: { href: 'http://localhost:3000/', origin: 'http://localhost:3000' },
          getComputedStyle: (el, pseudo) => (el === closedReqLbl && pseudo === '::after' ? { content: '" *"' } : { content: 'none' }),
          chrome: { dom: { openOrClosedShadowRoot: (e) => (e === closedReqHost ? closedReqRoot : null) } },
          MutationObserver: MockMutationObserver, setTimeout: unrefTimer, clearTimeout, RegExp, Map, Set, Array, String, Number, Boolean, Math, Date,
        });
        r19ClosedSb.globalThis = r19ClosedSb;
        assert.equal(vm.runInContext(`(${closedArmSrc})("c19-dec", "http://localhost:3000", ${JSON.stringify(secretPattern)}, 5000, 64, 5000)`, r19ClosedSb).closedTainted, false, 'closed root with static `::after { content: " *"; }` stays untainted (Round 19 P2-2)');

        // Round 19 P2-3: `cancelTreeGuardInWorld` and `cancelClosedRootGuard` remove EVERY registered listener (`slotchange` + all 8 animation/transition events)!
        const cancelOpenSrc = extractFn('cancelTreeGuardInWorld');
        const cancelClosedSrc = extractFn('cancelClosedRootGuard');
        const makeListenerSpy = () => {
          const active = new Set();
          return {
            active,
            addEventListener(type, fn) { active.add(`${type}:${fn.name || 'fn'}`); },
            removeEventListener(type, fn) { active.delete(`${type}:${fn.name || 'fn'}`); },
          };
        };
        const openDocSpy = makeListenerSpy();
        const openWinSpy = makeListenerSpy();
        const cancelDoc = {
          nodeType: 9, firstElementChild: makeEl('html', {}, [makeEl('body', {}, [])]),
          getElementById: () => null,
          addEventListener: openDocSpy.addEventListener,
          removeEventListener: openDocSpy.removeEventListener,
        };
        const cancelOpenSb = vm.createContext({
          globalThis: null, document: cancelDoc, location: { href: 'http://localhost:3000/', origin: 'http://localhost:3000' },
          addEventListener: openWinSpy.addEventListener, removeEventListener: openWinSpy.removeEventListener,
          MutationObserver: MockMutationObserver, setTimeout: unrefTimer, clearTimeout, RegExp, Map, Set, Array, String, Number, Boolean, Math, Date,
        });
        cancelOpenSb.globalThis = cancelOpenSb;
        assert.equal(vm.runInContext(`(${armSrc})("r19-cancel", "http://localhost:3000", ${JSON.stringify(secretPattern)}, (${normSrc}), 5000, 1000, 64, 5000)`, cancelOpenSb).armed, true);
        assert.ok(openDocSpy.active.size >= 9 && openWinSpy.active.size >= 8, 'open guard registered slotchange + animation/transition listeners');
        vm.runInContext(`(${cancelOpenSrc})("r19-cancel")`, cancelOpenSb);
        assert.equal(openDocSpy.active.size, 0, 'cancelTreeGuardInWorld removes every document listener including animation/transition events (Round 19 P2-3)');
        assert.equal(openWinSpy.active.size, 0, 'cancelTreeGuardInWorld removes every window animation/transition listener (Round 19 P2-3)');

        const closedRootSpy = makeListenerSpy();
        const closedCancelHost = makeEl('x-c19-cancel', {});
        const closedCancelRoot = {
          nodeType: 11, host: closedCancelHost, firstElementChild: null, childNodes: [],
          addEventListener: closedRootSpy.addEventListener, removeEventListener: closedRootSpy.removeEventListener,
        };
        const closedCancelDoc = { nodeType: 9, firstElementChild: makeEl('html', {}, [makeEl('body', {}, [closedCancelHost])]), getElementById: () => null };
        closedCancelHost.getRootNode = () => closedCancelDoc;
        const cancelClosedSb = vm.createContext({
          globalThis: null, document: closedCancelDoc, location: { href: 'http://localhost:3000/', origin: 'http://localhost:3000' },
          chrome: { dom: { openOrClosedShadowRoot: (e) => (e === closedCancelHost ? closedCancelRoot : null) } },
          MutationObserver: MockMutationObserver, setTimeout: unrefTimer, clearTimeout, RegExp, Map, Set, Array, String, Number, Boolean, Math, Date,
        });
        cancelClosedSb.globalThis = cancelClosedSb;
        assert.equal(vm.runInContext(`(${closedArmSrc})("c19-cancel", "http://localhost:3000", ${JSON.stringify(secretPattern)}, 5000, 64, 5000)`, cancelClosedSb).ok, true);
        assert.ok(closedRootSpy.active.size >= 9, 'closed guard registered slotchange + animation/transition listeners');
        vm.runInContext(`(${cancelClosedSrc})("c19-cancel")`, cancelClosedSb);
        assert.equal(closedRootSpy.active.size, 0, 'cancelClosedRootGuard removes every closed-root listener including animation/transition events (Round 19 P2-3)');

        // Round 20 P1-1 & P2-3: Common PIN prompts + localized payment/password labels via attributes AND `<label>`s, safe PIN negatives, and ordinary "Postal code" with billing credit-card help text!
        const r20PosSpecs = [
          ['attr', 'Enter the PIN'],
          ['attr', 'PIN entry'],
          ['attr', 'PIN for this card'],
          ['attr', 'Kartennummer'],
          ['attr', 'Número de tarjeta'],
          ['attr', 'Contraseña'],
          ['attr', 'Numéro de carte'],
          ['attr', 'Mot de passe'],
          ['label', 'Enter the PIN'],
          ['label', 'PIN entry'],
          ['label', 'PIN for this card'],
          ['label', 'Kartennummer'],
          ['label', 'Número de tarjeta'],
        ];
        const r20NegSpecs = ['Map pin', 'Pin to top', 'Move the pin', 'Drop a pin'];
        const r20Children = [];
        const r20PosInputs = [];
        const r20NegInputs = [];
        let r20Seq = 0;
        for (const [kind, textLabel] of r20PosSpecs) {
          const id = `r20-p-${++r20Seq}`;
          if (kind === 'attr') {
            const inp = makeEl('input', { id, type: 'text', 'aria-label': textLabel });
            r20PosInputs.push([textLabel, inp]);
            r20Children.push(inp);
          } else {
            const lbl = makeEl('label', { for: id }, [makeText(textLabel)]);
            const inp = makeEl('input', { id, type: 'text' });
            inp.labels = [lbl];
            r20PosInputs.push([textLabel, inp]);
            r20Children.push(lbl, inp);
          }
        }
        for (const textLabel of r20NegSpecs) {
          const id = `r20-n-${++r20Seq}`;
          const lbl = makeEl('label', { for: id }, [makeText(textLabel)]);
          const inp = makeEl('input', { id, type: 'text' });
          inp.labels = [lbl];
          r20NegInputs.push([textLabel, inp]);
          r20Children.push(lbl, inp);
        }
        // Round 20 P2-3: Ordinary "Postal code" with contextual billing credit-card help text stays readable, while generic "Entry" with credit-card help or Postal code with explicit CVV token is redacted!
        const billingZipLbl = makeEl('label', { for: 'r20-zip' }, [makeText('Postal code')]);
        const billingZipHelp = makeEl('span', { id: 'r20-zip-help' }, [makeText('Postal code for the billing address of your credit card')]);
        const billingZipIn = makeEl('input', { id: 'r20-zip', type: 'text', 'aria-describedby': 'r20-zip-help' });
        billingZipIn.labels = [billingZipLbl];
        const genericDescHelp = makeEl('span', { id: 'r20-sec-help' }, [makeText('Enter your credit card number')]);
        const genericDescIn = makeEl('input', { id: 'r20-gen', type: 'text', 'aria-label': 'Entry', 'aria-describedby': 'r20-sec-help' });
        const strongCvvHelp = makeEl('span', { id: 'r20-cvv-help' }, [makeText('Enter your CVV')]);
        const strongCvvZipLbl = makeEl('label', { for: 'r20-zip-cvv' }, [makeText('Postal code')]);
        const strongCvvZipIn = makeEl('input', { id: 'r20-zip-cvv', type: 'text', 'aria-describedby': 'r20-cvv-help' });
        strongCvvZipIn.labels = [strongCvvZipLbl];
        r20Children.push(billingZipLbl, billingZipHelp, billingZipIn, genericDescHelp, genericDescIn, strongCvvHelp, strongCvvZipLbl, strongCvvZipIn);
        const r20ById = new Map([
          ['r20-zip-help', billingZipHelp],
          ['r20-sec-help', genericDescHelp],
          ['r20-cvv-help', strongCvvHelp],
        ]);
        const r20Doc = {
          nodeType: 9,
          firstElementChild: makeEl('html', {}, [makeEl('body', {}, r20Children)]),
          getElementById: (id) => r20ById.get(id) ?? null,
        };
        for (const n of r20Children) n.getRootNode = () => r20Doc;
        const r20Sb = vm.createContext({
          globalThis: null, document: r20Doc, location: { href: 'http://localhost:3000/', origin: 'http://localhost:3000' },
          MutationObserver: MockMutationObserver, setTimeout: unrefTimer, clearTimeout, RegExp, Map, Set, Array, String, Number, Boolean, Math, Date,
        });
        r20Sb.globalThis = r20Sb;
        assert.equal(vm.runInContext(`(${armSrc})("r20", "http://localhost:3000", ${JSON.stringify(secretPattern)}, (${normSrc}), 5000, 1000, 64, 5000)`, r20Sb).armed, true);
        const r20St = r20Sb.__impeccableTreeGuards.get('r20');
        for (const [labelTxt, inp] of r20PosInputs) {
          assert.equal(r20St.secret.has(inp), true, `positive "${labelTxt}" flagged (Round 20 P1-1)`);
        }
        for (const [labelTxt, inp] of r20NegInputs) {
          assert.equal(r20St.secret.has(inp), false, `negative "${labelTxt}" preserved (Round 20 P1-1)`);
        }
        assert.equal(r20St.secret.has(billingZipIn), false, 'ordinary "Postal code" with billing credit-card help text stays unflagged (Round 20 P2-3)');
        assert.equal(r20St.secret.has(genericDescIn), true, 'generic "Entry" with credit-card help text is flagged (Round 20 P2-3)');
        assert.equal(r20St.secret.has(strongCvvZipIn), true, 'explicit CVV token in description still flags field (Round 20 P2-3)');

        // Round 20 P2-2: Already-covered descendants of a flagged secret wrapper are pruned BEFORE field classification and NEVER sent to `classifyNodeInWorld`, and NO raw customer text is sent in `Runtime.callFunctionOn` arguments!
        const classifyCallsR20 = [];
        answers['Accessibility.getFullAXTree'] = () => ({
          nodes: [
            { nodeId: '1', role: { value: 'RootWebArea' }, name: { value: 'Pay' }, childIds: ['2', '4'] },
            { nodeId: '2', role: { value: 'generic' }, backendDOMNodeId: 801, childIds: ['3'] },
            { nodeId: '3', role: { value: 'textbox' }, name: { value: 'COVERED_WRAPPER_LABEL_802' }, description: { value: 'COVERED_DESC_802' }, value: { value: '4242-802' }, backendDOMNodeId: 802, childIds: [] },
            { nodeId: '4', role: { value: 'textbox' }, name: { value: 'Postal code' }, description: { value: 'Postal code for the billing address of your credit card' }, value: { value: '94107' }, backendDOMNodeId: 803, childIds: [] },
          ],
        });
        const prevResolveR20 = answers['DOM.resolveNode'];
        const prevCallFnR20 = answers['Runtime.callFunctionOn'];
        answers['DOM.resolveNode'] = ({ backendNodeId }) => ({ object: { objectId: `el-${backendNodeId}` } });
        answers['Runtime.callFunctionOn'] = ({ objectId, functionDeclaration, arguments: fnArgs }) => {
          if (String(functionDeclaration ?? '').includes('classifyFlaggedBatchInWorld')) {
            // Wrapper 801 is directly flagged (`2`), 803 is clean (`0`).
            return { result: { value: batchCodes(objectId, fnArgs, (n) => n === 801, () => false) } };
          }
          if (String(functionDeclaration ?? '').includes('classifyNodeInWorld')) {
            classifyCallsR20.push({ objectId, args: fnArgs });
            return { result: { value: { secret: false, marked: false } } };
          }
          return { result: { value: { secret: false, marked: false } } };
        };
        const r20PruneRes = await ops.hear({ what: 'tree' });
        answers['DOM.resolveNode'] = prevResolveR20;
        answers['Runtime.callFunctionOn'] = prevCallFnR20;
        assert.equal(classifyCallsR20.some((c) => c.objectId === 'el-802'), false, 'covered descendant field 802 inside flagged wrapper 801 is NEVER classified across CDP (Round 20 P2-2)');
        assert.doesNotMatch(JSON.stringify(classifyCallsR20), /COVERED_WRAPPER_LABEL_802|COVERED_DESC_802|Postal code|billing address/, 'no raw customer label or description text is transmitted in classifyNodeInWorld arguments (Round 20 P2-2)');
        assert.match(JSON.stringify(r20PruneRes.value), /94107/, 'ordinary Postal code with billing credit-card description stays intact in withoutSecrets (Round 20 P2-3)');
        assert.doesNotMatch(JSON.stringify(r20PruneRes.value), /4242-802|COVERED_WRAPPER_LABEL_802/, 'covered wrapper descendant is dropped');

        // Round 21 P1-1: `:defined` custom elements that are text-like controls are conservatively redacted (unobservable ElementInternals), while undefined custom elements stay readable until upgraded (mid-read upgrade fails closed at seal)!
        let r21DefinedUpgrade = false;
        const r21DefinedBox = makeEl('x-ei-defined', { role: 'textbox', title: 'Help' });
        r21DefinedBox.matches = (sel) => sel === ':defined';
        const r21UndefBox = makeEl('x-ei-undef', { role: 'textbox', 'aria-label': 'Postal code' });
        r21UndefBox.matches = (sel) => (sel === ':defined' ? r21DefinedUpgrade : false);
        const r21NativeIn = makeEl('input', { type: 'text', 'aria-label': 'Postal code' });
        const r21WrapHost = makeEl('x-wrap-host', {}, []);
        r21WrapHost.matches = (sel) => sel === ':defined';
        r21WrapHost.shadowRoot = { nodeType: 11, host: r21WrapHost, firstElementChild: r21NativeIn, childNodes: [r21NativeIn], getElementById: () => null };
        r21NativeIn.parentNode = r21WrapHost.shadowRoot;
        const r21JaCard = makeEl('input', { type: 'text', 'aria-label': 'カード番号' });
        const r21JaOtp = makeEl('input', { type: 'text', placeholder: '認証コード' });
        const r21ZhPwd = makeEl('input', { type: 'text', 'aria-label': '密码' });
        const r21KoPwd = makeEl('input', { type: 'text', 'aria-label': '비밀번호' });
        const r21RuPwd = makeEl('input', { type: 'text', 'aria-label': 'Пароль' });
        const r21JaZip = makeEl('input', { type: 'text', id: '郵便番号', 'aria-label': 'Postal code' });
        const r21JaSearch = makeEl('input', { type: 'text', 'aria-label': '検索' });
        const r21ZhZip = makeEl('input', { type: 'text', 'aria-label': '邮政编码' });
        const r21KoZip = makeEl('input', { type: 'text', 'aria-label': '우편번호' });
        const r21RuZip = makeEl('input', { type: 'text', 'aria-label': 'Почтовый индекс' });
        const r21DeOk = makeEl('input', { type: 'text', 'aria-label': 'Überweisung' });
        const r21EsCard = makeEl('input', { type: 'text', 'aria-label': 'Número de tarjeta' });
        const r21ArPwd = makeEl('input', { type: 'text', 'aria-label': 'كلمة المرور' });
        const r21JaCssLbl = makeEl('label', { for: 'r21-ja-css' }, []);
        const r21JaCssIn = makeEl('input', { type: 'text', id: 'r21-ja-css' });
        r21JaCssIn.labels = [r21JaCssLbl];
        // Round 22 P1-2: Enclosing `<label>` around contenteditable span and ARIA textbox (no native `.labels`).
        const r22EditableSpan = makeEl('span', { contenteditable: 'true' }, [makeText('4242-EDIT')]);
        const r22EnclosingLbl1 = makeEl('label', {}, [makeText('Card number '), r22EditableSpan]);
        const r22RoleBox = makeEl('div', { role: 'textbox' }, [makeText('918273-ROLE')]);
        const r22EnclosingLbl2 = makeEl('label', {}, [makeText('Verification code '), r22RoleBox]);
        // Round 22 P1-3 & P2-4: Ordinary field with explicit secret description MUST redact, while attribute-labelled "Postal code" with passive credit-card billing guidance stays intact in BOTH isSecretEl AND sigOf!
        const r22EmailOtp = makeEl('input', { type: 'text', 'aria-label': 'Email', 'aria-description': 'Enter the verification code sent to your email' });
        const r22ZipPin = makeEl('input', { type: 'text', 'aria-label': 'Postal code', 'aria-description': 'Enter your security PIN' });
        const r22ZipCardNum = makeEl('input', { type: 'text', 'aria-label': 'Postal code', 'aria-description': 'Enter your card number' });
        const r22AttrBillingHelp = makeEl('span', { id: 'r22-attr-help' }, [makeText('Postal code for the billing address of your credit card')]);
        const r22AttrZipOk = makeEl('input', { type: 'text', 'aria-label': 'Postal code', 'aria-describedby': 'r22-attr-help' });
        const r22JaBillingHelp = makeEl('span', { id: 'r22-ja-help' }, [makeText('クレジットカードの請求先郵便番号')]);
        const r22JaZipBillingOk = makeEl('input', { type: 'text', 'aria-label': '郵便番号', 'aria-describedby': 'r22-ja-help' });
        const r21Body = makeEl('body', {}, [r21DefinedBox, r21UndefBox, r21WrapHost, r21JaCard, r21JaOtp, r21ZhPwd, r21KoPwd, r21RuPwd, r21ArPwd, r21JaZip, r21JaSearch, r21ZhZip, r21KoZip, r21RuZip, r21DeOk, r21EsCard, r21JaCssLbl, r21JaCssIn, r22EnclosingLbl1, r22EnclosingLbl2, r22EmailOtp, r22ZipPin, r22ZipCardNum, r22AttrBillingHelp, r22AttrZipOk, r22JaBillingHelp, r22JaZipBillingOk]);
        const r21Doc = {
          nodeType: 9,
          firstElementChild: makeEl('html', {}, [r21Body]),
          body: r21Body,
          getElementById: (id) => (id === 'r21-ja-css' ? r21JaCssIn : id === 'r22-attr-help' ? r22AttrBillingHelp : id === 'r22-ja-help' ? r22JaBillingHelp : null),
        };
        for (const n of [r21DefinedBox, r21UndefBox, r21WrapHost, r21JaCard, r21JaOtp, r21ZhPwd, r21KoPwd, r21RuPwd, r21ArPwd, r21JaZip, r21JaSearch, r21ZhZip, r21KoZip, r21RuZip, r21DeOk, r21EsCard, r21JaCssLbl, r21JaCssIn, r22EnclosingLbl1, r22EditableSpan, r22EnclosingLbl2, r22RoleBox, r22EmailOtp, r22ZipPin, r22ZipCardNum, r22AttrBillingHelp, r22AttrZipOk, r22JaBillingHelp, r22JaZipBillingOk]) n.getRootNode = () => r21Doc;
        r21NativeIn.getRootNode = () => r21WrapHost.shadowRoot;
        const r21Sb = vm.createContext({
          globalThis: null, document: r21Doc, location: { href: 'http://localhost:3000/', origin: 'http://localhost:3000' },
          getComputedStyle: (el, pseudo) => (el === r21JaCssLbl && pseudo === '::before' ? { content: '"カード番号"' } : { content: 'none' }),
          MutationObserver: MockMutationObserver, setTimeout: unrefTimer, clearTimeout, RegExp, Map, Set, Array, String, Number, Boolean, Math, Date,
        });
        r21Sb.globalThis = r21Sb;
        assert.equal(vm.runInContext(`(${armSrc})("r21", "http://localhost:3000", ${JSON.stringify(secretPattern)}, (${normSrc}), 5000, 1000, 64, 5000)`, r21Sb).armed, true);
        const r21St = r21Sb.__impeccableTreeGuards.get('r21');
        const r21Cls = vm.runInContext(`(${classifySrc})`, r21Sb);
        assert.equal(r21St.secret.has(r21DefinedBox), true, ':defined custom textbox is conservatively flagged pre-snapshot (Round 21 P1-1)');
        assert.equal(r21Cls.call(r21DefinedBox, 'r21', true, true, true).secret, true, ':defined custom textbox is conservatively redacted in classifyNodeInWorld (Round 21 P1-1)');
        assert.equal(r21St.secret.has(r21UndefBox), false, 'undefined custom textbox with observable DOM label stays unflagged (Round 21 P1-1)');
        assert.equal(r21Cls.call(r21UndefBox, 'r21', true, true, false).secret, false, 'undefined custom textbox stays readable in classifyNodeInWorld (Round 21 P1-1)');
        assert.equal(r21St.secret.has(r21WrapHost), false, ':defined custom wrapper around native input stays unflagged (Round 21 P1-1)');
        assert.equal(r21St.secret.has(r21NativeIn), false, 'native input inside :defined custom shadow root stays unflagged (Round 21 P1-1)');
        // Round 21 P1-2 + Round 22 P2-5: Localized non-Latin secret labels redact while ordinary non-Latin fields & non-Latin IDs stay readable!
        for (const [el, desc] of [[r21JaCard, 'カード番号'], [r21JaOtp, '認証コード'], [r21ZhPwd, '密码'], [r21KoPwd, '비밀번호'], [r21RuPwd, 'Пароль'], [r21ArPwd, 'كلمة المرور'], [r21EsCard, 'Número de tarjeta'], [r21JaCssIn, '::before カード番号']]) {
          assert.equal(r21St.secret.has(el), true, `non-Latin / localized label "${desc}" flagged (Round 21 P1-2)`);
        }
        for (const [el, desc] of [[r21JaZip, 'Postal code w/ Japanese id'], [r21JaSearch, '検索'], [r21ZhZip, '邮政编码'], [r21KoZip, '우편번호'], [r21RuZip, 'Почтовый индекс'], [r21DeOk, 'Überweisung'], [r22AttrZipOk, 'aria-label Postal code w/ billing credit-card help'], [r22JaZipBillingOk, '郵便番号 w/ passive credit-card help']]) {
          assert.equal(r21St.secret.has(el), false, `ordinary localized / attribute-labelled field "${desc}" stays unflagged in BOTH isSecretEl and sigOf (Round 22 P2-4, P2-5)`);
        }
        // Round 22 P1-2: Enclosing `<label>` semantics on custom controls without native `.labels`!
        assert.equal(r21St.secret.has(r22EditableSpan), true, 'contenteditable span inside `<label>Card number</label>` is flagged pre-snapshot (Round 22 P1-2)');
        assert.equal(r21St.secret.has(r22RoleBox), true, 'role="textbox" div inside `<label>Verification code</label>` is flagged pre-snapshot (Round 22 P1-2)');
        assert.ok(r21St.labelDeps.get(r22EnclosingLbl1)?.has(r22EditableSpan), 'enclosing label registered as mutation dependency for contenteditable control (Round 22 P1-2)');
        // Round 22 P1-3: Ordinary primary names do NOT override explicit secret instructions in descriptions!
        assert.equal(r21St.secret.has(r22EmailOtp), true, '"Email" with verification-code description is flagged (Round 22 P1-3)');
        assert.equal(r21St.secret.has(r22ZipPin), true, '"Postal code" with security-PIN description is flagged (Round 22 P1-3)');
        assert.equal(r21St.secret.has(r22ZipCardNum), true, '"Postal code" with card-number description is flagged (Round 22 P1-3)');
        // Simulate mid-read customElements.define() upgrade on r21UndefBox -> sealTreeGuardInWorld must fail closed!
        const r21Fin = vm.runInContext(`(${finSrc})("r21", 1000)`, r21Sb);
        assert.equal(r21Fin.status, 'check');
        r21DefinedUpgrade = true;
        const r21Seal = vm.runInContext(`(${sealSrc})("r21")`, r21Sb);
        assert.equal(r21Seal.ok, false, 'mid-read custom element upgrade invalidates at seal (Round 21 P1-1)');
        assert.equal(r21Seal.retryable, false, 'mid-read custom element upgrade is non-retryable (Round 21 P1-1)');

        // Round 21 P2-3: AX diagnostic `name.sources` repeating "Postal code" must not defeat ORDINARY_FIELD_NAME, while a superseded secret source must still redact!
        answers['Accessibility.getFullAXTree'] = () => ({
          nodes: [
            { nodeId: '1', role: { value: 'RootWebArea' }, name: { value: 'Checkout' }, childIds: ['2', '3'] },
            {
              nodeId: '2',
              role: { value: 'textbox' },
              name: { value: 'Postal code', sources: [{ type: 'attribute', value: { value: 'Postal code' }, attributeValue: { value: 'Postal code' } }] },
              description: { value: 'Billing address for your credit card', sources: [{ type: 'relatedElement', value: { value: 'Billing address for your credit card' } }] },
              value: { value: '94107' },
              backendDOMNodeId: 811,
              childIds: [],
            },
            {
              nodeId: '3',
              role: { value: 'textbox' },
              name: { value: 'Postal code', sources: [{ type: 'attribute', value: { value: 'Postal code' } }, { type: 'relatedElement', superseded: true, nativeSourceValue: { value: 'Credit card number' } }] },
              value: { value: '4242-812' },
              backendDOMNodeId: 812,
              childIds: [],
            },
          ],
        });
        const prevResolveR21 = answers['DOM.resolveNode'];
        const prevCallFnR21 = answers['Runtime.callFunctionOn'];
        answers['DOM.resolveNode'] = ({ backendNodeId }) => ({ object: { objectId: `el-${backendNodeId}` } });
        answers['Runtime.callFunctionOn'] = ({ objectId, functionDeclaration, arguments: fnArgs }) => {
          if (String(functionDeclaration ?? '').includes('classifyFlaggedBatchInWorld')) {
            return { result: { value: batchCodes(objectId, fnArgs, () => false, () => false) } };
          }
          return { result: { value: { secret: false, marked: false } } };
        };
        const r21SourcesRes = await ops.hear({ what: 'tree' });
        answers['DOM.resolveNode'] = prevResolveR21;
        answers['Runtime.callFunctionOn'] = prevCallFnR21;
        assert.match(JSON.stringify(r21SourcesRes.value), /94107/, 'repeated Postal code AX diagnostic sources keep ordinary field intact (Round 21 P2-3)');
        assert.doesNotMatch(JSON.stringify(r21SourcesRes.value), /4242-812/, 'superseded secret AX source still redacts field (Round 21 P2-3)');

        // Round 21 P2-4: Unrelated light-DOM attribute updates (e.g. `<button title="Save">`) must not taint a harmless closed shadow badge, while closed-host ancestor mutations and IDREFs to closed-host ancestors MUST taint!
        const r21BadgeSpan = makeEl('span', {}, [makeText('Pro')]);
        const r21BadgeHost = makeEl('x-closed-badge', {}, []);
        const r21BadgeWrap = makeEl('div', { id: 'badge-wrap-21' }, [r21BadgeHost]);
        const r21ClosedRoot = { nodeType: 11, host: r21BadgeHost, firstElementChild: r21BadgeSpan, childNodes: [r21BadgeSpan], getElementById: () => null };
        r21BadgeSpan.parentNode = r21ClosedRoot;
        const r21UnrelBtn = makeEl('button', { title: 'Save' }, [makeText('Save')]);
        const r21LightIn = makeEl('input', { type: 'text', 'aria-label': 'Note' });
        const r21ClosedBody = makeEl('body', {}, [r21BadgeWrap, r21UnrelBtn, r21LightIn]);
        const r21ClosedDoc = {
          nodeType: 9,
          firstElementChild: makeEl('html', {}, [r21ClosedBody]),
          body: r21ClosedBody,
          getElementById: (id) => (id === 'badge-wrap-21' ? r21BadgeWrap : null),
        };
        for (const n of [r21BadgeWrap, r21BadgeHost, r21UnrelBtn, r21LightIn, r21ClosedBody]) n.getRootNode = () => r21ClosedDoc;
        r21BadgeSpan.getRootNode = () => r21ClosedRoot;
        const r21ClosedMos = [];
        class R21ClosedMO {
          constructor(cb) { this.cb = cb; r21ClosedMos.push(this); }
          observe(target) { this.target = target; }
          takeRecords() { return []; }
          disconnect() {}
        }
        const r21ClosedSb = vm.createContext({
          globalThis: null, document: r21ClosedDoc, location: { href: 'http://localhost:3000/', origin: 'http://localhost:3000' },
          chrome: { dom: { openOrClosedShadowRoot: (el) => (el === r21BadgeHost ? r21ClosedRoot : null) } },
          MutationObserver: R21ClosedMO, setTimeout: unrefTimer, clearTimeout, RegExp, Map, Set, Array, String, Number, Boolean, Math, Date,
        });
        r21ClosedSb.globalThis = r21ClosedSb;
        const r21ArmClosed = vm.runInContext(`(${closedArmSrc})("r21c-ok", "http://localhost:3000", ${JSON.stringify(secretPattern)}, 5000, 64, 5000)`, r21ClosedSb);
        assert.equal(r21ArmClosed.ok, true);
        assert.equal(r21ArmClosed.closedTainted, false);
        const r21LabelMo = r21ClosedMos.find((m) => m.target === r21ClosedDoc && m.cb === r21ClosedSb.__impeccableClosedGuards.get('r21c-ok').onLabelDepMutation);
        assert.ok(r21LabelMo, 'document label observer registered');
        // Unrelated light-DOM button title update must NOT taint!
        r21LabelMo.cb([{ type: 'attributes', target: r21UnrelBtn, attributeName: 'title' }]);
        assert.equal(r21ClosedSb.__impeccableClosedGuards.get('r21c-ok').tainted, false, 'unrelated light-DOM button title update does not taint harmless closed root (Round 21 P2-4)');
        // Unrelated aria-labelledby pointing to non-closed-ancestor ID must NOT taint!
        r21LightIn.setAttribute('aria-labelledby', 'other-id');
        r21LabelMo.cb([{ type: 'attributes', target: r21LightIn, attributeName: 'aria-labelledby' }]);
        assert.equal(r21ClosedSb.__impeccableClosedGuards.get('r21c-ok').tainted, false, 'unrelated aria-labelledby does not taint harmless closed root (Round 21 P2-4)');
        // Pointing aria-labelledby to a closed-host ancestor ID MUST taint!
        r21LightIn.setAttribute('aria-labelledby', 'badge-wrap-21');
        r21LabelMo.cb([{ type: 'attributes', target: r21LightIn, attributeName: 'aria-labelledby' }]);
        assert.equal(r21ClosedSb.__impeccableClosedGuards.get('r21c-ok').tainted, true, 'aria-labelledby referencing closed-host ancestor ID taints closed guard (Round 21 P2-4)');
        // Clean up and verify mutating an attribute on a closed-host ancestor itself MUST taint!
        vm.runInContext(`(${closedFinSrc})("r21c-ok", 5000)`, r21ClosedSb);
        r21ClosedMos.length = 0;
        r21LightIn.removeAttribute('aria-labelledby');
        assert.equal(vm.runInContext(`(${closedArmSrc})("r21c-anc", "http://localhost:3000", ${JSON.stringify(secretPattern)}, 5000, 64, 5000)`, r21ClosedSb).closedTainted, false);
        const r21LabelMo2 = r21ClosedMos.find((m) => m.target === r21ClosedDoc && m.cb === r21ClosedSb.__impeccableClosedGuards.get('r21c-anc').onLabelDepMutation);
        r21LabelMo2.cb([{ type: 'attributes', target: r21BadgeWrap, attributeName: 'data-impeccable-secret-field' }]);
        assert.equal(r21ClosedSb.__impeccableClosedGuards.get('r21c-anc').tainted, true, 'mutating closed-host ancestor taints closed guard (Round 21 P2-4)');
        vm.runInContext(`(${closedFinSrc})("r21c-anc", 5000)`, r21ClosedSb);

        // Round 22 P1-1: Light-DOM marked wrapper stripped between `armClosedRootGuard` and `armTreeGuardInWorld` is caught continuously by `armClosedRootGuard`!
        const r22LightMarkedWrap = makeEl('div', { 'data-impeccable-secret-field': '' }, [makeEl('span', {}, [makeText('4242-LIGHT-STRIP')])]);
        const r22LightBody = makeEl('body', {}, [r22LightMarkedWrap]);
        const r22LightDoc = { nodeType: 9, firstElementChild: makeEl('html', {}, [r22LightBody]), body: r22LightBody, getElementById: () => null };
        r22LightMarkedWrap.getRootNode = () => r22LightDoc;
        r22LightBody.getRootNode = () => r22LightDoc;
        const r22LightMos = [];
        class R22LightMO {
          constructor(cb) { this.cb = cb; r22LightMos.push(this); }
          observe(target, opts) { this.target = target; this.opts = opts; }
          takeRecords() { return []; }
          disconnect() {}
        }
        const r22LightSb = vm.createContext({
          globalThis: null, document: r22LightDoc, location: { href: 'http://localhost:3000/', origin: 'http://localhost:3000' },
          chrome: { dom: { openOrClosedShadowRoot: () => null } },
          MutationObserver: R22LightMO, setTimeout: unrefTimer, clearTimeout, RegExp, Map, Set, Array, String, Number, Boolean, Math, Date,
        });
        r22LightSb.globalThis = r22LightSb;
        // Static light-DOM marked wrapper stays untainted (handled by armTreeGuardInWorld).
        assert.equal(vm.runInContext(`(${closedArmSrc})("r22l-static", "http://localhost:3000", ${JSON.stringify(secretPattern)}, 5000, 64, 5000)`, r22LightSb).closedTainted, false);
        assert.equal(vm.runInContext(`(${closedFinSrc})("r22l-static", 5000)`, r22LightSb).closedTainted, false, 'static light-DOM marked wrapper stays untainted in closed guard (Round 22 P1-1)');
        // Stripping the light-DOM marker right after `armClosedRootGuard` taints even without any closed root!
        r22LightMos.length = 0;
        assert.equal(vm.runInContext(`(${closedArmSrc})("r22l-strip", "http://localhost:3000", ${JSON.stringify(secretPattern)}, 5000, 64, 5000)`, r22LightSb).closedTainted, false);
        const r22MarkMo = r22LightMos.find((m) => m.opts?.attributeFilter?.includes('data-impeccable-secret-field'));
        assert.ok(r22MarkMo, 'light-DOM marker observer armed atomically with first scan (Round 22 P1-1)');
        r22LightMarkedWrap.removeAttribute('data-impeccable-secret-field');
        r22MarkMo.cb([{ type: 'attributes', target: r22LightMarkedWrap, attributeName: 'data-impeccable-secret-field' }]);
        assert.equal(vm.runInContext(`(${closedFinSrc})("r22l-strip", 5000)`, r22LightSb).closedTainted, true, 'stripping light-DOM secret marker after first guard scan taints read (Round 22 P1-1)');

        // Round 23 P1-2, P1-3, P2-4:
        // - Group-labelled split OTP inputs inside `<fieldset><legend>Verification code</legend>` and `<div role="group" aria-label="Verification code">` are flagged pre-snapshot while passive `<fieldset><legend>Credit card</legend>` preserves ordinary "Postal code" AND descendant status text mutation inside `<fieldset>` does NOT false-positive!
        // - IDL-only `ariaLabelledByElements` (without non-empty `aria-labelledby` attribute) is conservatively redacted while normal HTML `aria-labelledby="id"` (with reflected `ariaLabelledByElements`) stays readable!
        // - `finishTreeGuardInWorld` and `sigOf` skip reading/hashing `aria-label` on controls already flagged secret or carrying `type="password"` / `autocomplete="cc-number"`!
        const r23OtpLegend = makeEl('legend', {}, [makeText('Verification code')]);
        const r23OtpDigit1 = makeEl('input', { type: 'text', 'aria-label': 'Digit 1' });
        const r23OtpFieldset = makeEl('fieldset', {}, [r23OtpLegend, r23OtpDigit1]);
        const r23GrpDigit2 = makeEl('input', { type: 'text', 'aria-label': 'Digit 2' });
        const r23OtpGroup = makeEl('div', { role: 'group', 'aria-label': 'Verification code' }, [r23GrpDigit2]);
        const r23CardLegend = makeEl('legend', {}, [makeText('Credit card')]);
        const r23CardZip = makeEl('input', { type: 'text', 'aria-label': 'Postal code' });
        const r23CardStatus = makeEl('span', {}, [makeText('Ready')]);
        const r23CardFieldset = makeEl('fieldset', {}, [r23CardLegend, r23CardZip, r23CardStatus]);
        const r23IdlTarget = makeEl('span', { id: 'r23-ok-lbl' }, [makeText('City')]);
        const r23IdlOnlyIn = makeEl('input', { type: 'text' });
        r23IdlOnlyIn.ariaLabelledByElements = [r23IdlTarget];
        const r23HtmlRefIn = makeEl('input', { type: 'text', 'aria-labelledby': 'r23-ok-lbl' });
        r23HtmlRefIn.ariaLabelledByElements = [r23IdlTarget];
        let r23SecretLabelReads = 0;
        const r23FlipCardIn = makeEl('input', { type: 'text', 'aria-label': 'City' });
        const r23OrigGetAttr = r23FlipCardIn.getAttribute;
        r23FlipCardIn.getAttribute = (k) => {
          if (String(k).toLowerCase() === 'aria-label' && r23OrigGetAttr('autocomplete') === 'cc-number') r23SecretLabelReads++;
          return r23OrigGetAttr(k);
        };
        const r23Body = makeEl('body', {}, [r23OtpFieldset, r23OtpGroup, r23CardFieldset, r23IdlTarget, r23IdlOnlyIn, r23HtmlRefIn, r23FlipCardIn]);
        const r23Doc = {
          nodeType: 9,
          firstElementChild: makeEl('html', {}, [r23Body]),
          body: r23Body,
          getElementById: (id) => (id === 'r23-ok-lbl' ? r23IdlTarget : null),
        };
        for (const n of [r23OtpFieldset, r23OtpLegend, r23OtpDigit1, r23OtpGroup, r23GrpDigit2, r23CardFieldset, r23CardLegend, r23CardZip, r23CardStatus, r23IdlTarget, r23IdlOnlyIn, r23HtmlRefIn, r23FlipCardIn, r23Body]) n.getRootNode = () => r23Doc;
        const r23Sb = vm.createContext({
          globalThis: null, document: r23Doc, location: { href: 'http://localhost:3000/', origin: 'http://localhost:3000' },
          MutationObserver: MockMutationObserver, setTimeout: unrefTimer, clearTimeout, RegExp, Map, Set, Array, String, Number, Boolean, Math, Date,
        });
        r23Sb.globalThis = r23Sb;
        assert.equal(vm.runInContext(`(${armSrc})("r23", "http://localhost:3000", ${JSON.stringify(secretPattern)}, (${normSrc}), 5000, 1000, 64, 5000)`, r23Sb).armed, true);
        const r23St = r23Sb.__impeccableTreeGuards.get('r23');
        assert.equal(r23St.secret.has(r23OtpDigit1), true, 'split OTP digit inside `<fieldset><legend>Verification code</legend>` flagged pre-snapshot (Round 23 P1-3)');
        assert.equal(r23St.secret.has(r23GrpDigit2), true, 'split OTP digit inside `[role="group" aria-label="Verification code"]` flagged pre-snapshot (Round 23 P1-3)');
        assert.equal(r23St.secret.has(r23CardZip), false, 'ordinary "Postal code" inside `<fieldset><legend>Credit card</legend>` stays unflagged (Round 23 P1-3)');
        assert.equal(r23St.secret.has(r23IdlOnlyIn), false, 'ordinary native input labelled "City" via reflected ariaLabelledByElements stays readable (Round 24 P2-4)');
        assert.equal(r23St.secret.has(r23HtmlRefIn), false, 'HTML aria-labelledby="r23-ok-lbl" with reflected ariaLabelledByElements stays readable (Round 23 P1-2)');
        assert.equal(r23St.secret.has(r23FlipCardIn), false);
        // Flip r23FlipCardIn into a card input with a numeric aria-label BEFORE finishTreeGuardInWorld: neither finish nor sigOf may read its aria-label!
        r23FlipCardIn.setAttribute('autocomplete', 'cc-number');
        r23FlipCardIn.setAttribute('aria-label', '4242 4242 4242 4242');
        r23SecretLabelReads = 0;
        const r23Fin = vm.runInContext(`(${finSrc})("r23", 1000)`, r23Sb);
        assert.equal(r23Fin.status, 'check');
        assert.equal(r23St.flagged.has(r23FlipCardIn), true, 'flipped cc-number input flagged in finish');
        assert.equal(r23SecretLabelReads, 0, 'finishTreeGuardInWorld and sigOf never read aria-label of already-secret autocomplete="cc-number" control (Round 23 P2-4)');
        // Mutating unrelated status text inside `<fieldset>` during checking must NOT invalidate!
        r23St.onMutation([{ type: 'characterData', target: r23CardStatus.childNodes[0], addedNodes: [], removedNodes: [] }]);
        assert.equal(r23St.invalidated, false, 'unrelated status text inside `<fieldset>` does not invalidate checking (Round 23 P1-3)');
        vm.runInContext(`(${sealSrc})("r23")`, r23Sb);

        // Round 23 P1-3: `withoutSecrets` AX group ancestor context redacts split OTP digit even without DOM guard flags!
        answers['Accessibility.getFullAXTree'] = () => ({
          nodes: [
            { nodeId: '1', role: { value: 'RootWebArea' }, name: { value: 'Verify' }, childIds: ['2', '4'] },
            { nodeId: '2', role: { value: 'group' }, name: { value: 'Verification code' }, backendDOMNodeId: 821, childIds: ['3'] },
            { nodeId: '3', role: { value: 'textbox' }, name: { value: 'Digit 1' }, value: { value: '9_OTP_GROUP_SECRET' }, backendDOMNodeId: 822, childIds: [] },
            { nodeId: '4', role: { value: 'group' }, name: { value: 'Credit card' }, backendDOMNodeId: 823, childIds: ['5'] },
            { nodeId: '5', role: { value: 'textbox' }, name: { value: 'Postal code' }, value: { value: '94107_GRP_ZIP_OK' }, backendDOMNodeId: 824, childIds: [] },
          ],
        });
        const prevResolveR23 = answers['DOM.resolveNode'];
        const prevCallFnR23 = answers['Runtime.callFunctionOn'];
        answers['DOM.resolveNode'] = ({ backendNodeId }) => ({ object: { objectId: `el-${backendNodeId}` } });
        answers['Runtime.callFunctionOn'] = ({ objectId, functionDeclaration, arguments: fnArgs }) => {
          if (String(functionDeclaration ?? '').includes('classifyFlaggedBatchInWorld')) {
            return { result: { value: batchCodes(objectId, fnArgs, () => false, () => false) } };
          }
          return { result: { value: { secret: false, marked: false } } };
        };
        const r23GrpRes = await ops.hear({ what: 'tree' });
        answers['DOM.resolveNode'] = prevResolveR23;
        answers['Runtime.callFunctionOn'] = prevCallFnR23;
        assert.doesNotMatch(JSON.stringify(r23GrpRes.value), /9_OTP_GROUP_SECRET/, 'split OTP digit inside AX group "Verification code" redacted in withoutSecrets (Round 23 P1-3)');
        assert.match(JSON.stringify(r23GrpRes.value), /94107_GRP_ZIP_OK/, 'ordinary Postal code inside passive "Credit card" AX group stays intact (Round 23 P1-3)');

        // Round 24 P1-1, P1-2, P1-3, P2-4, P2-5, P2-6:
        // - Deeply nested (>12 hops) split OTP input under `<fieldset><legend>Verification code</legend>` is flagged (no fail-open 12-hop cap)!
        // - `:defined` custom group provider without DOM `aria-label` flags descendant inputs; `classifyNodeInWorld(..., checkGroup=true)` catches AX-only `ElementInternals.role='group'` custom providers!
        // - "Code sent by SMS", "Code sent to your phone", "Code sent to your email", "E-mail code" are flagged while ordinary codes stay readable!
        // - `:defined` custom textbox with observable DOM `role` + `aria-label` + `aria-description` stays readable!
        // - Static generated CSS `content: " (required)"` on ordinary "Postal code" label stays readable while `content: "Password"` is flagged!
        // - `hearTree` balances `DOM.enable` with `DOM.disable` on completion!
        const r24DeepDigit = makeEl('input', { type: 'text', 'aria-label': 'Digit 1' });
        let r24Chain = r24DeepDigit;
        for (let d = 0; d < 16; d++) r24Chain = makeEl('div', {}, [r24Chain]);
        const r24DeepFs = makeEl('fieldset', {}, [makeEl('legend', {}, [makeText('Verification code')]), r24Chain]);
        const r24CustomGrpChild = makeEl('input', { type: 'text', 'aria-label': 'Digit 1' });
        const r24CustomGrp = makeEl('x-otp-group', { role: 'group' }, [r24CustomGrpChild]);
        r24CustomGrp.matches = (sel) => sel === ':defined';
        const r24ObsCustomGrpChild = makeEl('input', { type: 'text', 'aria-label': 'City' });
        const r24ObsCustomGrp = makeEl('x-ok-group', { role: 'group', 'aria-label': 'Shipping' }, [r24ObsCustomGrpChild]);
        r24ObsCustomGrp.matches = (sel) => sel === ':defined';
        const r24DefinedObsBox = makeEl('x-postal-obs', { role: 'textbox', 'aria-label': 'Postal code', 'aria-description': 'ZIP' });
        r24DefinedObsBox.matches = (sel) => sel === ':defined';
        const r24SmsCode = makeEl('input', { type: 'text', 'aria-label': 'Code sent by SMS' });
        const r24PhoneCode = makeEl('input', { type: 'text', 'aria-label': 'Code sent to your phone' });
        const r24EmailHyphenCode = makeEl('input', { type: 'text', 'aria-label': 'E-mail code' });
        const r24IdlSecLbl = makeEl('span', {}, [makeText('Card number')]);
        const r24IdlSecIn = makeEl('input', { type: 'text' });
        r24IdlSecIn.ariaLabelledByElements = [r24IdlSecLbl];
        const r24ReqLbl = makeEl('label', { for: 'r24-req-zip' }, [makeText('Postal code')]);
        const r24ReqZip = makeEl('input', { type: 'text', id: 'r24-req-zip' });
        r24ReqZip.labels = [r24ReqLbl];
        const r24SecGenLbl = makeEl('label', { for: 'r24-sec-gen' }, [makeText('Field')]);
        const r24SecGenIn = makeEl('input', { type: 'text', id: 'r24-sec-gen' });
        r24SecGenIn.labels = [r24SecGenLbl];
        const r24Body = makeEl('body', {}, [r24DeepFs, r24CustomGrp, r24ObsCustomGrp, r24DefinedObsBox, r24SmsCode, r24PhoneCode, r24EmailHyphenCode, r24IdlSecLbl, r24IdlSecIn, r24ReqLbl, r24ReqZip, r24SecGenLbl, r24SecGenIn]);
        const r24Doc = {
          nodeType: 9,
          firstElementChild: makeEl('html', {}, [r24Body]),
          body: r24Body,
          getElementById: (id) => (id === 'r24-req-zip' ? r24ReqZip : id === 'r24-sec-gen' ? r24SecGenIn : null),
        };
        const r24WalkSetRoot = (n) => {
          if (!n || typeof n !== 'object') return;
          n.getRootNode = () => r24Doc;
          for (const c of n.childNodes ?? []) r24WalkSetRoot(c);
        };
        r24WalkSetRoot(r24Body);
        const r24Sb = vm.createContext({
          globalThis: null, document: r24Doc, location: { href: 'http://localhost:3000/', origin: 'http://localhost:3000' },
          getComputedStyle: (el, pseudo) => {
            if (el === r24ReqLbl && pseudo === '::after') return { content: '" (required)"' };
            if (el === r24SecGenLbl && pseudo === '::after') return { content: '"Password"' };
            return { content: 'none' };
          },
          MutationObserver: MockMutationObserver, setTimeout: unrefTimer, clearTimeout, RegExp, Map, Set, Array, String, Number, Boolean, Math, Date,
        });
        r24Sb.globalThis = r24Sb;
        assert.equal(vm.runInContext(`(${armSrc})("r24", "http://localhost:3000", ${JSON.stringify(secretPattern)}, (${normSrc}), 5000, 1000, 64, 5000)`, r24Sb).armed, true);
        const r24St = r24Sb.__impeccableTreeGuards.get('r24');
        const r24Cls = vm.runInContext(`(${classifySrc})`, r24Sb);
        assert.equal(r24St.secret.has(r24DeepDigit), true, 'split OTP digit nested >12 levels inside Verification code fieldset is flagged (Round 24 P1-1)');
        assert.equal(r24St.secret.has(r24CustomGrpChild), true, 'input inside :defined custom group without DOM aria-label is flagged (Round 24 P1-2)');
        assert.equal(r24St.secret.has(r24ObsCustomGrpChild), false, 'input inside :defined custom group WITH explicit ordinary DOM aria-label stays readable (Round 24 P1-2)');
        assert.equal(r24Cls.call(r24CustomGrp, 'r24', false, false, false, true).secret, true, 'classifyNodeInWorld(checkGroup=true) flags unobservable custom group provider (Round 24 P1-2)');
        assert.equal(r24Cls.call(r24ObsCustomGrp, 'r24', false, false, false, true).secret, false, 'classifyNodeInWorld(checkGroup=true) accepts observable custom group provider (Round 24 P1-2)');
        assert.equal(r24St.secret.has(r24SmsCode), true, '"Code sent by SMS" flagged (Round 24 P1-3)');
        assert.equal(r24St.secret.has(r24PhoneCode), true, '"Code sent to your phone" flagged (Round 24 P1-3)');
        assert.equal(r24St.secret.has(r24EmailHyphenCode), true, '"E-mail code" flagged (Round 24 P1-3)');
        assert.equal(r24St.secret.has(r24IdlSecIn), true, 'secret IDL ariaLabelledByElements input flagged (Round 24 P2-4)');
        assert.equal(r24St.secret.has(r24DefinedObsBox), false, ':defined custom textbox with observable DOM role + aria-label + aria-description stays readable (Round 24 P2-4)');
        assert.equal(r24Cls.call(r24DefinedObsBox, 'r24', true, true, true).secret, false, 'classifyNodeInWorld preserves observable :defined custom textbox (Round 24 P2-4)');
        assert.equal(r24St.secret.has(r24ReqZip), false, 'static CSS ::after content " (required)" on ordinary Postal code label stays readable (Round 24 P2-5)');
        assert.equal(r24St.secret.has(r24SecGenIn), true, 'static CSS ::after content "Password" is still flagged (Round 24 P2-5)');
        vm.runInContext(`(${sealSrc})("r24")`, r24Sb);

        // Round 24 P2-6: Verify `hearTree` balances `DOM.enable` with `DOM.disable` after `CSS.disable`!
        let domEnCount = 0;
        let domDisCount = 0;
        const prevDomEn24 = answers['DOM.enable'];
        const prevDomDis24 = answers['DOM.disable'];
        answers['DOM.enable'] = () => { domEnCount++; return {}; };
        answers['DOM.disable'] = () => { domDisCount++; return {}; };
        await ops.hear({ what: 'tree' });
        answers['DOM.enable'] = prevDomEn24;
        answers['DOM.disable'] = prevDomDis24;
        assert.equal(domEnCount, 1, 'DOM.enable called once');
        assert.equal(domDisCount, 1, 'DOM.disable balances DOM.enable after CSS teardown (Round 24 P2-6)');

        // Round 25 P1-1, P1-2, P1-3, P2-4:
        // - P1-1: `armClosedRootGuard` installs `pre-reader` observer synchronously at t0 alongside closed-root observers, and `verifyClosedGuardInExtWorld` drains & hands off AFTER `armTreeGuardInWorld` so light-DOM label/marker mutations during [t0, t1] taint!
        // - P1-2: Dangling or empty `aria-labelledby`/`aria-describedby` on `:defined` custom group/control does NOT prove observable override (still redacted), while resolved non-empty target DOES!
        // - P1-3: External `<label for="ce25">Verification code</label><div id="ce25" role="textbox" contenteditable="true">` (lacking native `.labels`) is flagged via tree-scoped `forLabels`!
        // - P2-4: Ordinary `"Postal code"` described by closed-shadow passive credit-card billing guidance stays untainted (`closedTainted: false`), while explicit verification-code description in closed shadow still taints!
        const verifyClosedSrc = extractFn('verifyClosedGuardInExtWorld');
        const r25ForLbl = makeEl('label', { for: 'r25-ce' }, [makeText('Verification code')]);
        const r25CeBox = makeEl('div', { id: 'r25-ce', role: 'textbox', contenteditable: 'true' }, [makeText('918273')]);
        const r25RealLbl = makeEl('span', { id: 'r25-real-lbl' }, [makeText('Shipping')]);
        const r25EmptyLbl = makeEl('span', { id: 'r25-empty-lbl' }, [makeText('   ')]);
        const r25DanglingGrpChild = makeEl('input', { type: 'text', 'aria-label': 'Digit 1' });
        const r25DanglingGrp = makeEl('x-dangling-grp', { role: 'group', 'aria-labelledby': 'missing-id-25' }, [r25DanglingGrpChild]);
        r25DanglingGrp.matches = (sel) => sel === ':defined';
        const r25EmptyGrpChild = makeEl('input', { type: 'text', 'aria-label': 'Digit 2' });
        const r25EmptyGrp = makeEl('x-empty-grp', { role: 'group', 'aria-labelledby': 'r25-empty-lbl' }, [r25EmptyGrpChild]);
        r25EmptyGrp.matches = (sel) => sel === ':defined';
        const r25ResolvedGrpChild = makeEl('input', { type: 'text', 'aria-label': 'City' });
        const r25ResolvedGrp = makeEl('x-resolved-grp', { role: 'group', 'aria-labelledby': 'r25-real-lbl' }, [r25ResolvedGrpChild]);
        r25ResolvedGrp.matches = (sel) => sel === ':defined';
        const r25Body = makeEl('body', {}, [r25ForLbl, r25CeBox, r25RealLbl, r25EmptyLbl, r25DanglingGrp, r25EmptyGrp, r25ResolvedGrp]);
        const r25Doc = {
          nodeType: 9,
          firstElementChild: makeEl('html', {}, [r25Body]),
          body: r25Body,
          getElementById: (id) => (id === 'r25-real-lbl' ? r25RealLbl : id === 'r25-empty-lbl' ? r25EmptyLbl : id === 'r25-ce' ? r25CeBox : null),
        };
        r24WalkSetRoot(r25Body);
        for (const n of [r25ForLbl, r25CeBox, r25RealLbl, r25EmptyLbl, r25DanglingGrp, r25DanglingGrpChild, r25EmptyGrp, r25EmptyGrpChild, r25ResolvedGrp, r25ResolvedGrpChild, r25Body]) n.getRootNode = () => r25Doc;
        const r25Sb = vm.createContext({
          globalThis: null, document: r25Doc, location: { href: 'http://localhost:3000/', origin: 'http://localhost:3000' },
          MutationObserver: MockMutationObserver, setTimeout: unrefTimer, clearTimeout, RegExp, Map, Set, Array, String, Number, Boolean, Math, Date,
        });
        r25Sb.globalThis = r25Sb;
        assert.equal(vm.runInContext(`(${armSrc})("r25", "http://localhost:3000", ${JSON.stringify(secretPattern)}, (${normSrc}), 5000, 1000, 64, 5000)`, r25Sb).armed, true);
        const r25St = r25Sb.__impeccableTreeGuards.get('r25');
        assert.equal(r25St.secret.has(r25CeBox), true, 'external `<label for="r25-ce">Verification code</label>` flags contenteditable/ARIA textbox (Round 25 P1-3)');
        assert.equal(r25St.secret.has(r25DanglingGrpChild), true, 'dangling aria-labelledby on :defined custom group does not bypass ElementInternals guard (Round 25 P1-2)');
        assert.equal(r25St.secret.has(r25EmptyGrpChild), true, 'whitespace-only aria-labelledby target on :defined custom group does not bypass ElementInternals guard (Round 25 P1-2)');
        assert.equal(r25St.secret.has(r25ResolvedGrpChild), false, 'resolved non-empty aria-labelledby target on :defined custom group stays readable (Round 25 P1-2)');
        vm.runInContext(`(${sealSrc})("r25")`, r25Sb);

        // Round 25 P1-1 & P2-4: `armClosedRootGuard` preserves ordinary-field exception for closed-shadow billing descriptions AND catches light-DOM `aria-label` flips during [t0, t1] via `pre-reader` handoff!
        const r25ClosedHelpText = makeText('Use the billing address associated with your credit card');
        const r25ClosedHelpSpan = makeEl('span', {}, [r25ClosedHelpText]);
        const r25ClosedHelpHost = makeEl('div', { id: 'r25-closed-help' }, []);
        const r25ClosedHelpRoot = { nodeType: 11, host: r25ClosedHelpHost, firstElementChild: r25ClosedHelpSpan, childNodes: [r25ClosedHelpSpan], getElementById: () => null };
        r25ClosedHelpSpan.parentNode = r25ClosedHelpRoot;
        const r25ZipWithClosedDesc = makeEl('input', { type: 'text', 'aria-label': 'Postal code', 'aria-describedby': 'r25-closed-help' });
        const r25ClosedBody = makeEl('body', {}, [r25ClosedHelpHost, r25ZipWithClosedDesc]);
        const r25ClosedDoc = {
          nodeType: 9,
          firstElementChild: makeEl('html', {}, [r25ClosedBody]),
          body: r25ClosedBody,
          getElementById: (id) => (id === 'r25-closed-help' ? r25ClosedHelpHost : null),
        };
        for (const n of [r25ClosedHelpHost, r25ZipWithClosedDesc, r25ClosedBody]) n.getRootNode = () => r25ClosedDoc;
        r25ClosedHelpSpan.getRootNode = () => r25ClosedHelpRoot;
        const r25PreMos = [];
        class R25PreMO {
          constructor(cb) { this.cb = cb; this.recs = []; this.disconnected = false; r25PreMos.push(this); }
          observe(target, opts) { this.target = target; this.opts = opts; }
          takeRecords() { const out = this.recs.splice(0); return out; }
          disconnect() { this.disconnected = true; }
        }
        const r25ClosedSb = vm.createContext({
          globalThis: null, document: r25ClosedDoc, location: { href: 'http://localhost:3000/', origin: 'http://localhost:3000' },
          chrome: { dom: { openOrClosedShadowRoot: (el) => (el === r25ClosedHelpHost ? r25ClosedHelpRoot : null) } },
          MutationObserver: R25PreMO, setTimeout: unrefTimer, clearTimeout, RegExp, Map, Set, Array, String, Number, Boolean, Math, Date,
        });
        r25ClosedSb.globalThis = r25ClosedSb;
        const r25ArmOk = vm.runInContext(`(${closedArmSrc})("r25c-ok", "http://localhost:3000", ${JSON.stringify(secretPattern)}, 5000, 64, 5000)`, r25ClosedSb);
        assert.equal(r25ArmOk.closedTainted, false, 'ordinary Postal code with closed-shadow passive credit-card billing help stays untainted (Round 25 P2-4)');
        const r25VerifyOk = vm.runInContext(`(${verifyClosedSrc})("r25c-ok", "http://localhost:3000")`, r25ClosedSb);
        assert.equal(r25VerifyOk?.ok, true, 'verifyClosedGuardInExtWorld succeeds and hands off pre-reader observers when [t0, t1] is clean (Round 25 P1-1)');
        assert.equal(vm.runInContext(`(${closedFinSrc})("r25c-ok", 5000)`, r25ClosedSb).closedTainted, false);
        // Now verify a light-DOM aria-label flip during [t0, t1] is caught by pre-reader drain in verifyClosedGuardInExtWorld!
        r25PreMos.length = 0;
        assert.equal(vm.runInContext(`(${closedArmSrc})("r25c-flip", "http://localhost:3000", ${JSON.stringify(secretPattern)}, 5000, 64, 5000)`, r25ClosedSb).closedTainted, false);
        const r25PreMo = r25PreMos.find((m) => m.opts?.attributes && m.opts?.characterData && m.opts?.childList && !m.opts?.attributeFilter);
        assert.ok(r25PreMo, 'pre-reader observer armed synchronously with closed guard (Round 25 P1-1)');
        r25PreMo.recs.push({ type: 'attributes', target: r25ZipWithClosedDesc, attributeName: 'aria-label' });
        assert.equal(vm.runInContext(`(${verifyClosedSrc})("r25c-flip", "http://localhost:3000")`, r25ClosedSb), null, 'light-DOM aria-label flip during [t0, t1] fails closed in verifyClosedGuardInExtWorld (Round 25 P1-1)');
        vm.runInContext(`(${closedFinSrc})("r25c-flip", 5000)`, r25ClosedSb);

        // Round 26 regressions:
        // - P1-1: `characterData` on an ARIA-referenced `<span>` text node during [t0, t1+] taints `pre-reader` (even with zero closed shadow roots), while unrelated `<span>` text does not!
        // - P2-2: `isOrdinaryOpenField` uses bounded, marker-aware traversal and NEVER calls `.textContent` or reads marked descendants / nested controls!
        // - P2-3: Non-watched visual updates (`style`) on unrelated progress indicators with `cssMayCrossElements = true` withhold only controls without rejecting the whole page (even on repeated ticks during `checking`), and with clean CSS do not flag unrelated controls at all!
        const r26AriaText = makeText('Verification code');
        const r26AriaSpan = makeEl('span', { id: 'r26-aria-lbl' }, [r26AriaText]);
        const r26UnrelText = makeText('12:00:01');
        const r26UnrelSpan = makeEl('span', { id: 'r26-clock' }, [r26UnrelText]);
        const r26OtpIn = makeEl('input', { type: 'text', 'aria-labelledby': 'r26-aria-lbl' });
        const r26PreBody = makeEl('body', {}, [r26AriaSpan, r26UnrelSpan, r26OtpIn]);
        const r26PreDoc = { firstElementChild: r26PreBody, documentElement: r26PreBody, body: r26PreBody, getElementById: (id) => (id === 'r26-aria-lbl' ? r26AriaSpan : id === 'r26-clock' ? r26UnrelSpan : null) };
        for (const n of [r26AriaSpan, r26UnrelSpan, r26OtpIn, r26PreBody]) n.getRootNode = () => r26PreDoc;
        const r26PreMos = [];
        class R26PreMO {
          constructor(cb) { this.cb = cb; this.recs = []; r26PreMos.push(this); }
          observe(target, opts) { this.target = target; this.opts = opts; }
          takeRecords() { return this.recs.splice(0); }
          disconnect() {}
        }
        const r26PreSb = vm.createContext({
          globalThis: null, document: r26PreDoc, location: { href: 'http://localhost:3000/', origin: 'http://localhost:3000' },
          chrome: { dom: { openOrClosedShadowRoot: () => null } },
          MutationObserver: R26PreMO, setTimeout: unrefTimer, clearTimeout, RegExp, Map, Set, Array, String, Number, Boolean, Math, Date,
        });
        r26PreSb.globalThis = r26PreSb;
        // Unrelated span characterData does NOT taint pre-reader:
        r26PreMos.length = 0;
        assert.equal(vm.runInContext(`(${closedArmSrc})("r26-unrel", "http://localhost:3000", ${JSON.stringify(secretPattern)}, 5000, 64, 5000)`, r26PreSb).closedTainted, false);
        const r26MoUnrel = r26PreMos.find((m) => m.opts?.attributes && m.opts?.characterData && m.opts?.childList && !m.opts?.attributeFilter);
        r26MoUnrel.recs.push({ type: 'characterData', target: r26UnrelText });
        assert.equal(vm.runInContext(`(${verifyClosedSrc})("r26-unrel", "http://localhost:3000")`, r26PreSb)?.ok, true, 'unrelated span characterData during [t0, t1+] does not taint pre-reader (Round 26 P1-1)');
        vm.runInContext(`(${closedFinSrc})("r26-unrel", 5000)`, r26PreSb);
        // ARIA-referenced span characterData DOES taint pre-reader:
        r26PreMos.length = 0;
        assert.equal(vm.runInContext(`(${closedArmSrc})("r26-aria", "http://localhost:3000", ${JSON.stringify(secretPattern)}, 5000, 64, 5000)`, r26PreSb).closedTainted, false);
        const r26MoAria = r26PreMos.find((m) => m.opts?.attributes && m.opts?.characterData && m.opts?.childList && !m.opts?.attributeFilter);
        r26MoAria.recs.push({ type: 'characterData', target: r26AriaText });
        assert.equal(vm.runInContext(`(${verifyClosedSrc})("r26-aria", "http://localhost:3000")`, r26PreSb), null, 'ARIA-referenced span characterData during [t0, t1+] fails closed in pre-reader handoff (Round 26 P1-1)');
        vm.runInContext(`(${closedFinSrc})("r26-aria", 5000)`, r26PreSb);

        // P2-2: Unrelated closed shadow widget + open field whose label contains a marked secret descendant and nested textarea MUST NOT call `.textContent` or read marked/control descendants!
        let r26ForbiddenReads = 0;
        const r26MarkedSecretText = makeText('SECRET_INSIDE_MARKED_LABEL', () => { r26ForbiddenReads++; });
        const r26MarkedSpan = makeEl('span', { 'data-impeccable-secret-field': '' }, [r26MarkedSecretText]);
        const r26NestedTaText = makeText('SECRET_NESTED_TEXTAREA', () => { r26ForbiddenReads++; });
        const r26NestedTa = makeEl('textarea', {}, [r26NestedTaText]);
        const r26BadLabel = makeEl('label', { id: 'r26-bad-lbl' }, [makeText('Postal code '), r26MarkedSpan, r26NestedTa]);
        Object.defineProperty(r26BadLabel, 'textContent', { get() { r26ForbiddenReads++; return 'Postal code'; } });
        const r26HelpSpan = makeEl('span', { id: 'r26-help' }, [makeText('Billing note')]);
        const r26OpenIn = makeEl('input', { type: 'text', 'aria-labelledby': 'r26-bad-lbl', 'aria-describedby': 'r26-help' });
        const r26WidgetHost = makeEl('div', { id: 'r26-widget' });
        const r26WidgetSpan = makeEl('span', {}, [makeText('Widget')]);
        const r26WidgetRoot = { nodeType: 11, host: r26WidgetHost, firstElementChild: r26WidgetSpan, childNodes: [r26WidgetSpan] };
        const r26P2Body = makeEl('body', {}, [r26WidgetHost, r26BadLabel, r26HelpSpan, r26OpenIn]);
        const r26P2Doc = { firstElementChild: r26P2Body, documentElement: r26P2Body, body: r26P2Body, getElementById: (id) => (id === 'r26-bad-lbl' ? r26BadLabel : id === 'r26-help' ? r26HelpSpan : null) };
        for (const n of [r26WidgetHost, r26BadLabel, r26MarkedSpan, r26NestedTa, r26HelpSpan, r26OpenIn, r26P2Body]) n.getRootNode = () => r26P2Doc;
        r26WidgetSpan.getRootNode = () => r26WidgetRoot;
        const r26P2Sb = vm.createContext({
          globalThis: null, document: r26P2Doc, location: { href: 'http://localhost:3000/', origin: 'http://localhost:3000' },
          chrome: { dom: { openOrClosedShadowRoot: (el) => (el === r26WidgetHost ? r26WidgetRoot : null) } },
          MutationObserver: R26PreMO, setTimeout: unrefTimer, clearTimeout, RegExp, Map, Set, Array, String, Number, Boolean, Math, Date,
        });
        r26P2Sb.globalThis = r26P2Sb;
        vm.runInContext(`(${closedArmSrc})("r26-p2", "http://localhost:3000", ${JSON.stringify(secretPattern)}, 5000, 64, 5000)`, r26P2Sb);
        assert.equal(r26ForbiddenReads, 0, 'isOrdinaryOpenField never invokes unbounded textContent or reads marked/nested-control text (Round 26 P2-2)');
        vm.runInContext(`(${closedFinSrc})("r26-p2", 5000)`, r26P2Sb);

        // P2-3: Unrelated progress indicator `style` mutation with sibling CSS rule (`cssMayCrossElements = true`) withholds only controls without rejecting the whole read, even across repeated ticks during `checking`!
        const r26DashH1 = makeEl('h1', {}, [makeText('Dashboard')]);
        const r26DashSearch = makeEl('input', { type: 'text', 'aria-label': 'Search' });
        const r26DashBar = makeEl('div', { id: 'r26-bar', style: 'width: 10%' });
        const r26DashBody = makeEl('body', {}, [r26DashH1, r26DashSearch, r26DashBar]);
        const r26DashMos = [];
        class R26DashMO {
          constructor(cb) { this.cb = cb; this.recs = []; r26DashMos.push(this); }
          observe(target, opts) { this.target = target; this.opts = opts; }
          takeRecords() { return this.recs.splice(0); }
          disconnect() {}
        }
        const r26SiblingSheet = { cssRules: [{ selectorText: '.a + .b', style: Object.assign(['display'], { getPropertyValue: () => 'none' }) }] };
        const r26DashDoc = { firstElementChild: r26DashBody, documentElement: r26DashBody, body: r26DashBody, styleSheets: [r26SiblingSheet], getElementById: () => null };
        for (const n of [r26DashH1, r26DashSearch, r26DashBar, r26DashBody]) n.getRootNode = () => r26DashDoc;
        const r26DashSb = vm.createContext({
          globalThis: null, document: r26DashDoc, location: { href: 'http://localhost:3000/', origin: 'http://localhost:3000' },
          MutationObserver: R26DashMO, setTimeout: unrefTimer, clearTimeout, RegExp, Map, Set, Array, String, Number, Boolean, Math, Date,
        });
        r26DashSb.globalThis = r26DashSb;
        assert.equal(vm.runInContext(`(${armSrc})("r26-dash", "http://localhost:3000", ${JSON.stringify(secretPattern)}, (${normSrc}), 5000, 512, 16, 5000)`, r26DashSb).armed, true);
        const r26MainMo = r26DashMos.find((m) => m.opts?.attributes && !m.opts?.attributeFilter);
        r26MainMo.recs.push({ type: 'attributes', target: r26DashBar, attributeName: 'style' });
        const r26Fin = vm.runInContext(`(${finSrc})("r26-dash", 512)`, r26DashSb);
        assert.equal(r26Fin.status, 'check', 'unrelated style update with sibling CSS withholds controls without rejecting entire tree (Round 26 P2-3)');
        const r26St = r26DashSb.__impeccableTreeGuards.get('r26-dash');
        assert.equal(r26St.flagged.has(r26DashSearch), true, 'control is withheld when sibling CSS prevents ruling out cross-element effect (Round 26 P2-3)');
        assert.equal(r26St.flagged.has(r26DashH1), false, 'independent heading stays readable (Round 26 P2-3)');
        // A second style tick during `checking` does not invalidate because all controls are already withheld:
        r26MainMo.recs.push({ type: 'attributes', target: r26DashBar, attributeName: 'style' });
        const r26Seal = vm.runInContext(`(${sealSrc})("r26-dash")`, r26DashSb);
        assert.equal(r26Seal.ok, true, 'repeated progress style ticks during checking keep read alive once controls are withheld (Round 26 P2-3)');
        // And WITHOUT cross-element CSS, unrelated progress style update does not even flag the search input:
        r26DashDoc.styleSheets = [];
        r26DashMos.length = 0;
        assert.equal(vm.runInContext(`(${armSrc})("r26-clean", "http://localhost:3000", ${JSON.stringify(secretPattern)}, (${normSrc}), 5000, 512, 16, 5000)`, r26DashSb).armed, true);
        const r26CleanMo = r26DashMos.find((m) => m.opts?.attributes && !m.opts?.attributeFilter);
        r26CleanMo.recs.push({ type: 'attributes', target: r26DashBar, attributeName: 'style' });
        assert.equal(vm.runInContext(`(${finSrc})("r26-clean", 512)`, r26DashSb).status, 'empty', 'unrelated style update with clean CSS does not flag unrelated controls (Round 26 P2-3)');
        assert.equal(vm.runInContext(`(${sealSrc})("r26-clean")`, r26DashSb).ok, true);

        // Round 27 regressions:
        // - P1-1: Explicit secret-field labels ("Single-use code", "Text message code", "Card owner name") redact in both DOM guard and AX sanitizer while ordinary codes & card titles stay readable.
        // - P2-2: `hasObservableNodeText` skips value-bearing controls (rejecting sensitive nested textareas without reading their text) and rejects oversized text nodes (> 4096 chars) before accessing `nodeValue`, in BOTH open-DOM and closed-root guards.
        // - P2-3: Combined/qualified ordinary labels ("ZIP / Postal code", "Postal code (billing address)") preserve passive credit-card billing help while still redacting explicit secret-entry instructions.
        const r27SingleUse = makeEl('input', { type: 'text', 'aria-label': 'Single-use code' });
        const r27TextMsg = makeEl('input', { type: 'text', 'aria-label': 'Text message code' });
        const r27CardOwner = makeEl('input', { type: 'text', 'aria-label': 'Card owner name' });
        const r27Promo = makeEl('input', { type: 'text', 'aria-label': 'Promo code' });
        const r27CardTitle = makeEl('input', { type: 'text', 'aria-label': 'Card title' });
        const r27ZipSlash = makeEl('input', { type: 'text', 'aria-label': 'ZIP / Postal code', 'aria-describedby': 'r27-passive-help' });
        const r27PostalQual = makeEl('input', { type: 'text', 'aria-label': 'Postal code (billing address)', 'aria-describedby': 'r27-passive-help' });
        const r27ZipSecretHelp = makeEl('input', { type: 'text', 'aria-label': 'ZIP / Postal code', 'aria-describedby': 'r27-secret-help' });
        const r27PassiveHelp = makeEl('span', { id: 'r27-passive-help' }, [makeText('Use the address associated with your credit card')]);
        const r27SecretHelp = makeEl('span', { id: 'r27-secret-help' }, [makeText('Enter the single-use code sent to your phone')]);
        let r27ForbiddenReads = 0;
        const r27TaSecretText = makeText('918273_TA_SECRET', () => { r27ForbiddenReads++; });
        const r27NestedTa = makeEl('textarea', { autocomplete: 'one-time-code' }, [r27TaSecretText]);
        const r27OversizedText = {
          nodeType: 3,
          length: 10_000,
          get nodeValue() { r27ForbiddenReads++; return 'A'.repeat(10_000); },
          substringData() { r27ForbiddenReads++; return 'A'; },
        };
        const r27TaLbl = makeEl('span', { id: 'r27-ta-lbl' }, [r27NestedTa]);
        const r27BigLbl = makeEl('span', { id: 'r27-big-lbl' }, [r27OversizedText]);
        const r27CustomTa = makeEl('x-r27-ta', { role: 'textbox', 'aria-labelledby': 'r27-ta-lbl', 'aria-description': 'Note' });
        const r27CustomBig = makeEl('x-r27-big', { role: 'textbox', 'aria-labelledby': 'r27-big-lbl', 'aria-description': 'Note' });
        r27CustomTa.matches = (s) => s === ':defined';
        r27CustomBig.matches = (s) => s === ':defined';
        const r27Body = makeEl('body', {}, [
          r27SingleUse, r27TextMsg, r27CardOwner, r27Promo, r27CardTitle,
          r27ZipSlash, r27PostalQual, r27ZipSecretHelp, r27PassiveHelp, r27SecretHelp,
          r27TaLbl, r27BigLbl, r27CustomTa, r27CustomBig,
        ]);
        const r27ById = {
          'r27-passive-help': r27PassiveHelp,
          'r27-secret-help': r27SecretHelp,
          'r27-ta-lbl': r27TaLbl,
          'r27-big-lbl': r27BigLbl,
        };
        const r27Doc = { firstElementChild: r27Body, documentElement: r27Body, body: r27Body, getElementById: (id) => r27ById[id] ?? null };
        for (const n of [r27SingleUse, r27TextMsg, r27CardOwner, r27Promo, r27CardTitle, r27ZipSlash, r27PostalQual, r27ZipSecretHelp, r27PassiveHelp, r27SecretHelp, r27TaLbl, r27BigLbl, r27NestedTa, r27CustomTa, r27CustomBig, r27Body]) {
          n.getRootNode = () => r27Doc;
        }
        const r27Sb = vm.createContext({
          globalThis: null, document: r27Doc, location: { href: 'http://localhost:3000/', origin: 'http://localhost:3000' },
          MutationObserver: MockMutationObserver, setTimeout: unrefTimer, clearTimeout, RegExp, Map, Set, Array, String, Number, Boolean, Math, Date,
        });
        r27Sb.globalThis = r27Sb;
        assert.equal(vm.runInContext(`(${armSrc})("r27", "http://localhost:3000", ${JSON.stringify(secretPattern)}, (${normSrc}), 5000, 512, 16, 5000)`, r27Sb).armed, true);
        const r27St = r27Sb.__impeccableTreeGuards.get('r27');
        assert.equal(r27St.secret.has(r27SingleUse), true, 'Single-use code redacts in DOM guard (Round 27 P1-1)');
        assert.equal(r27St.secret.has(r27TextMsg), true, 'Text message code redacts in DOM guard (Round 27 P1-1)');
        assert.equal(r27St.secret.has(r27CardOwner), true, 'Card owner name redacts in DOM guard (Round 27 P1-1)');
        assert.equal(r27St.secret.has(r27Promo), false, 'Promo code stays readable (Round 27 P1-1)');
        assert.equal(r27St.secret.has(r27CardTitle), false, 'Card title stays readable (Round 27 P1-1)');
        assert.equal(r27St.secret.has(r27ZipSlash), false, 'ZIP / Postal code with passive credit-card help stays readable (Round 27 P2-3)');
        assert.equal(r27St.secret.has(r27PostalQual), false, 'Postal code (billing address) with passive credit-card help stays readable (Round 27 P2-3)');
        assert.equal(r27St.secret.has(r27ZipSecretHelp), true, 'ZIP / Postal code with explicit single-use code help still redacts (Round 27 P2-3)');
        assert.equal(r27St.hasObservableCustomSemantics(r27CustomTa), false, 'custom control whose aria-labelledby contains sensitive textarea fails observable override check (Round 27 P2-2)');
        assert.equal(r27St.hasObservableCustomSemantics(r27CustomBig), false, 'custom control whose aria-labelledby contains oversized text node fails observable override check (Round 27 P2-2)');
        assert.equal(r27ForbiddenReads, 0, 'hasObservableNodeText never reads nested textarea content or oversized text nodeValue (Round 27 P2-2)');
        // Verify closed-root guard copy of hasObservableNodeText also never reads nested textarea or oversized text node!
        const r27ClosedHost = makeEl('div', { id: 'r27-ch' });
        const r27ClosedCustom = makeEl('x-r27-cg', { role: 'group', 'aria-labelledby': 'r27-ta-lbl' }, [makeEl('input', { type: 'text', 'aria-label': 'Digit 1' })]);
        r27ClosedCustom.matches = (s) => s === ':defined';
        const r27ClosedRoot = { nodeType: 11, host: r27ClosedHost, firstElementChild: r27ClosedCustom, childNodes: [r27ClosedCustom], getElementById: (id) => r27ById[id] ?? null };
        r27ClosedCustom.getRootNode = () => r27ClosedRoot;
        r27ClosedCustom.firstElementChild.getRootNode = () => r27ClosedRoot;
        const r27ClosedBody = makeEl('body', {}, [r27ClosedHost, r27TaLbl, r27BigLbl]);
        const r27ClosedDoc = { firstElementChild: r27ClosedBody, documentElement: r27ClosedBody, body: r27ClosedBody, getElementById: (id) => r27ById[id] ?? null };
        r27ClosedHost.getRootNode = () => r27ClosedDoc;
        r27ClosedBody.getRootNode = () => r27ClosedDoc;
        const r27ClosedSb = vm.createContext({
          globalThis: null, document: r27ClosedDoc, location: { href: 'http://localhost:3000/', origin: 'http://localhost:3000' },
          chrome: { dom: { openOrClosedShadowRoot: (el) => (el === r27ClosedHost ? r27ClosedRoot : null) } },
          MutationObserver: MockMutationObserver, setTimeout: unrefTimer, clearTimeout, RegExp, Map, Set, Array, String, Number, Boolean, Math, Date,
        });
        r27ClosedSb.globalThis = r27ClosedSb;
        assert.equal(vm.runInContext(`(${closedArmSrc})("r27c", "http://localhost:3000", ${JSON.stringify(secretPattern)}, 5000, 64, 5000)`, r27ClosedSb).closedTainted, true, 'closed-root custom group with sensitive nested textarea label taints fail-closed (Round 27 P2-2)');
        assert.equal(r27ForbiddenReads, 0, 'closed-root hasObservableNodeText never reads nested textarea or oversized text nodeValue (Round 27 P2-2)');
        vm.runInContext(`(${closedFinSrc})("r27c", 5000)`, r27ClosedSb);

        // Round 28 regressions:
        // - P1-1: Paired PIN-setting form ("PIN" + "PIN confirmation" + "Repeat PIN" + "Re-type PIN") redacts every copy while "Map pin" stays readable.
        // - P1-2: Deterministic O(n) ordinary-field recognizer rejects adversarial repeated "street address ..." payloads in < 20ms without regex backtracking, and oversized (> 4096 char) labels fail closed promptly.
        const r28Pin = makeEl('input', { type: 'text', 'aria-label': 'PIN' });
        const r28PinConfirm = makeEl('input', { type: 'text', 'aria-label': 'PIN confirmation' });
        const r28PinRepeat = makeEl('input', { type: 'text', 'aria-label': 'Repeat PIN' });
        const r28PinRetype = makeEl('input', { type: 'text', 'aria-label': 'Re-type PIN' });
        const r28MapPin = makeEl('input', { type: 'text', 'aria-label': 'Map pin' });
        const r28Redos = makeEl('input', { type: 'text', 'aria-label': `${'street address '.repeat(80)}!` });
        const r28Huge = makeEl('input', { type: 'text', 'aria-label': 'a'.repeat(10_000) });
        const r28Body = makeEl('body', {}, [r28Pin, r28PinConfirm, r28PinRepeat, r28PinRetype, r28MapPin, r28Redos, r28Huge]);
        const r28Doc = { firstElementChild: r28Body, documentElement: r28Body, body: r28Body, getElementById: () => null };
        for (const n of [r28Pin, r28PinConfirm, r28PinRepeat, r28PinRetype, r28MapPin, r28Redos, r28Huge, r28Body]) n.getRootNode = () => r28Doc;
        const r28Sb = vm.createContext({
          globalThis: null, document: r28Doc, location: { href: 'http://localhost:3000/', origin: 'http://localhost:3000' },
          MutationObserver: MockMutationObserver, setTimeout: unrefTimer, clearTimeout, RegExp, Map, Set, Array, String, Number, Boolean, Math, Date,
        });
        r28Sb.globalThis = r28Sb;
        const r28Start = Date.now();
        assert.equal(vm.runInContext(`(${armSrc})("r28", "http://localhost:3000", ${JSON.stringify(secretPattern)}, (${normSrc}), 5000, 512, 16, 5000)`, r28Sb).armed, true);
        assert.ok(Date.now() - r28Start < 500, 'deterministic O(n) ordinary-field recognizer completes promptly on repeated ambiguous phrases (Round 28 P1-2)');
        const r28St = r28Sb.__impeccableTreeGuards.get('r28');
        assert.equal(r28St.secret.has(r28Pin), true, 'PIN redacts (Round 28 P1-1)');
        assert.equal(r28St.secret.has(r28PinConfirm), true, 'PIN confirmation redacts (Round 28 P1-1)');
        assert.equal(r28St.secret.has(r28PinRepeat), true, 'Repeat PIN redacts (Round 28 P1-1)');
        assert.equal(r28St.secret.has(r28PinRetype), true, 'Re-type PIN redacts (Round 28 P1-1)');
        assert.equal(r28St.secret.has(r28MapPin), false, 'Map pin stays readable (Round 28 P1-1)');
        assert.equal(r28St.secret.has(r28Huge), true, 'oversized >4096 char label fails closed as secret (Round 28 P1-2)');
        assert.equal(r28St.isOrdinaryText(`${'street address '.repeat(80)}!`), false, 'adversarial repeated street-address string rejected in O(n) (Round 28 P1-2)');
        assert.equal(r28St.isOrdinaryText('ZIP / Postal code'), true, 'ZIP / Postal code recognized by O(n) tokenizer (Round 28 P1-2)');
        assert.equal(r28St.isOrdinaryText('Postal code (billing address)'), true, 'Postal code (billing address) recognized by O(n) tokenizer (Round 28 P1-2)');

        // Round 29 regressions:
        // - P1-1: Direct-control Web Animation (`effect.target === customBox`) is caught in BOTH `arm` and `seal` even when the control has no external `labelDeps`!
        // - P1-2: `<fieldset><legend>Credit card</legend>` redacts `"Full name"` (cardholder name) while preserving `"Postal code"` across open DOM, closed shadow DOM, and AX!
        // - P2-3: Payment-prefixed `name="payment_card_postal_code"` with explicit `"Postal code"` label stays readable, while specific `payment_card_number` and `payment_card_full_name` (`Full name`) still redact!
        const r29AnimCtrl = makeEl('div', { role: 'textbox', 'aria-label': 'Note' });
        const r29PlainCtrl = makeEl('input', { type: 'text', 'aria-label': 'Search' });
        const r29Legend = makeEl('legend', {}, [makeText('Credit card')]);
        const r29CardName = makeEl('input', { type: 'text', 'aria-label': 'Full name' });
        const r29CardZip = makeEl('input', { type: 'text', 'aria-label': 'Postal code' });
        const r29Fs = makeEl('fieldset', {}, [r29Legend, r29CardName, r29CardZip]);
        const r29PrefixZipLbl = makeEl('label', { for: 'r29-pzip' }, [makeText('Postal code')]);
        const r29PrefixZip = makeEl('input', { id: 'r29-pzip', name: 'payment_card_postal_code', type: 'text' });
        r29PrefixZip.labels = [r29PrefixZipLbl];
        const r29PrefixNum = makeEl('input', { name: 'payment_card_number', type: 'text', 'aria-label': 'Postal code' });
        const r29PrefixFullName = makeEl('input', { name: 'payment_card_full_name', type: 'text', 'aria-label': 'Full name' });
        const r29BareCard = makeEl('input', { name: 'payment_card', type: 'text' });
        const r29Body = makeEl('body', {}, [r29AnimCtrl, r29PlainCtrl, r29Fs, r29PrefixZipLbl, r29PrefixZip, r29PrefixNum, r29PrefixFullName, r29BareCard]);
        const r29DirectAnim = { playState: 'running', effect: { target: r29AnimCtrl, pseudoElement: '::after', getKeyframes: () => [{ content: '"Note"' }, { content: '"Verification code"' }] } };
        const r29Doc = {
          firstElementChild: r29Body, documentElement: r29Body, body: r29Body,
          getElementById: () => null,
          getAnimations: () => [r29DirectAnim],
        };
        for (const n of [r29AnimCtrl, r29PlainCtrl, r29Legend, r29CardName, r29CardZip, r29Fs, r29PrefixZipLbl, r29PrefixZip, r29PrefixNum, r29PrefixFullName, r29BareCard, r29Body]) n.getRootNode = () => r29Doc;
        const r29Sb = vm.createContext({
          globalThis: null, document: r29Doc, location: { href: 'http://localhost:3000/', origin: 'http://localhost:3000' },
          MutationObserver: MockMutationObserver, setTimeout: unrefTimer, clearTimeout, RegExp, Map, Set, Array, String, Number, Boolean, Math, Date,
        });
        r29Sb.globalThis = r29Sb;
        assert.equal(vm.runInContext(`(${armSrc})("r29", "http://localhost:3000", ${JSON.stringify(secretPattern)}, (${normSrc}), 5000, 512, 16, 5000)`, r29Sb).armed, true);
        const r29St = r29Sb.__impeccableTreeGuards.get('r29');
        assert.equal(r29St.secret.has(r29AnimCtrl), true, 'direct-control content-affecting animation flags control at arm without needing external labelDeps (Round 29 P1-1)');
        assert.equal(r29St.secret.has(r29PlainCtrl), false, 'unrelated plain control stays readable alongside direct-animated control (Round 29 P1-1)');
        assert.equal(r29St.secret.has(r29CardName), true, 'Full name inside Credit card fieldset redacts as cardholder name (Round 29 P1-2)');
        assert.equal(r29St.secret.has(r29CardZip), false, 'Postal code inside Credit card fieldset stays readable (Round 29 P1-2)');
        assert.equal(r29St.secret.has(r29PrefixZip), false, 'payment_card_postal_code with explicit Postal code label stays readable (Round 29 P2-3)');
        assert.equal(r29St.secret.has(r29PrefixNum), true, 'specific payment_card_number always redacts even with Postal code label (Round 29 P2-3)');
        assert.equal(r29St.secret.has(r29PrefixFullName), true, 'payment_card_full_name with Full name label redacts (Round 29 P2-3)');
        assert.equal(r29St.secret.has(r29BareCard), true, 'bare name=payment_card without ordinary address label redacts (Round 29 P2-3)');
        // Verify closed-root guard also redacts Full name inside Credit card fieldset while preserving Postal code!
        const r29ChHost = makeEl('div', { id: 'r29-ch' });
        const r29ChLegend = makeEl('legend', {}, [makeText('Credit card')]);
        const r29ChName = makeEl('input', { type: 'text', 'aria-label': 'Full name' });
        const r29ChFs = makeEl('fieldset', {}, [r29ChLegend, r29ChName]);
        const r29ChRoot = { nodeType: 11, host: r29ChHost, firstElementChild: r29ChFs, childNodes: [r29ChFs], getElementById: () => null };
        for (const n of [r29ChLegend, r29ChName, r29ChFs]) n.getRootNode = () => r29ChRoot;
        const r29ChBody = makeEl('body', {}, [r29ChHost]);
        const r29ChDoc = { firstElementChild: r29ChBody, documentElement: r29ChBody, body: r29ChBody, getElementById: () => null };
        r29ChHost.getRootNode = () => r29ChDoc;
        r29ChBody.getRootNode = () => r29ChDoc;
        const r29ChSb = vm.createContext({
          globalThis: null, document: r29ChDoc, location: { href: 'http://localhost:3000/', origin: 'http://localhost:3000' },
          chrome: { dom: { openOrClosedShadowRoot: (el) => (el === r29ChHost ? r29ChRoot : null) } },
          MutationObserver: MockMutationObserver, setTimeout: unrefTimer, clearTimeout, RegExp, Map, Set, Array, String, Number, Boolean, Math, Date,
        });
        r29ChSb.globalThis = r29ChSb;
        assert.equal(vm.runInContext(`(${closedArmSrc})("r29c", "http://localhost:3000", ${JSON.stringify(secretPattern)}, 5000, 64, 5000)`, r29ChSb).closedTainted, true, 'closed-root Full name inside Credit card fieldset taints as cardholder (Round 29 P1-2)');
        vm.runInContext(`(${closedFinSrc})("r29c", 5000)`, r29ChSb);

        // Round 30 regressions:
        // - P1-1: "Card account number", "3D Secure code", "SecureCode", "Transaction PIN", "UPI PIN" redact across attribute/native/aria-labelledby labels and input/textarea/contenteditable controls, while ordinary labels stay readable.
        // - P2-2: Oversized single-token `aria-owns` (> 4096 chars) on a generic `<div>` overflows and fails closed in `armTreeGuardInWorld`.
        // - P2-3: Open-DOM `autocomplete="one-time-code"` / `type="password"` fields short-circuit in `isOrdinaryOpenField` BEFORE reading `name`/`id`/`placeholder`/`aria-label` or primary label text when an unrelated closed root exists.
        const r30CardAcct = makeEl('input', { type: 'text', 'aria-label': 'Card account number' });
        const r30ThreeDsLbl = makeEl('label', { for: 'r30-3ds' }, [makeText('3D Secure code')]);
        const r30ThreeDs = makeEl('input', { id: 'r30-3ds', type: 'text' });
        r30ThreeDs.labels = [r30ThreeDsLbl];
        const r30SecCodeSpan = makeEl('span', { id: 'r30-sc-lbl' }, [makeText('SecureCode')]);
        const r30SecCode = makeEl('div', { role: 'textbox', contenteditable: 'true', 'aria-labelledby': 'r30-sc-lbl' });
        const r30TxPin = makeEl('textarea', { 'aria-label': 'Transaction PIN' });
        const r30UpiPin = makeEl('input', { type: 'text', 'aria-label': 'UPI PIN' });
        const r30Postal = makeEl('input', { type: 'text', 'aria-label': 'Postal code' });
        const r30Body = makeEl('body', {}, [r30CardAcct, r30ThreeDsLbl, r30ThreeDs, r30SecCodeSpan, r30SecCode, r30TxPin, r30UpiPin, r30Postal]);
        const r30Doc = { firstElementChild: r30Body, documentElement: r30Body, body: r30Body, getElementById: (id) => (id === 'r30-sc-lbl' ? r30SecCodeSpan : null) };
        for (const n of [r30CardAcct, r30ThreeDsLbl, r30ThreeDs, r30SecCodeSpan, r30SecCode, r30TxPin, r30UpiPin, r30Postal, r30Body]) n.getRootNode = () => r30Doc;
        const r30Sb = vm.createContext({
          globalThis: null, document: r30Doc, location: { href: 'http://localhost:3000/', origin: 'http://localhost:3000' },
          MutationObserver: MockMutationObserver, setTimeout: unrefTimer, clearTimeout, RegExp, Map, Set, Array, String, Number, Boolean, Math, Date,
        });
        r30Sb.globalThis = r30Sb;
        assert.equal(vm.runInContext(`(${armSrc})("r30", "http://localhost:3000", ${JSON.stringify(secretPattern)}, (${normSrc}), 5000, 512, 16, 5000)`, r30Sb).armed, true);
        const r30St = r30Sb.__impeccableTreeGuards.get('r30');
        assert.equal(r30St.secret.has(r30CardAcct), true, 'Card account number redacts (Round 30 P1-1)');
        assert.equal(r30St.secret.has(r30ThreeDs), true, '3D Secure code native label redacts (Round 30 P1-1)');
        assert.equal(r30St.secret.has(r30SecCode), true, 'SecureCode aria-labelledby contenteditable redacts (Round 30 P1-1)');
        assert.equal(r30St.secret.has(r30TxPin), true, 'Transaction PIN textarea redacts (Round 30 P1-1)');
        assert.equal(r30St.secret.has(r30UpiPin), true, 'UPI PIN redacts (Round 30 P1-1)');
        assert.equal(r30St.secret.has(r30Postal), false, 'Postal code stays readable (Round 30 P1-1)');
        // P2-2: Oversized single-token `aria-owns` (> 4096 chars) fails closed with `overflow: true`!
        const r30BigOwns = makeEl('div', { 'aria-owns': 'x'.repeat(6_000) });
        const r30OwnsBody = makeEl('body', {}, [r30BigOwns]);
        const r30OwnsDoc = { firstElementChild: r30OwnsBody, documentElement: r30OwnsBody, body: r30OwnsBody, getElementById: () => null };
        r30BigOwns.getRootNode = () => r30OwnsDoc;
        r30OwnsBody.getRootNode = () => r30OwnsDoc;
        const r30OwnsSb = vm.createContext({
          globalThis: null, document: r30OwnsDoc, location: { href: 'http://localhost:3000/', origin: 'http://localhost:3000' },
          MutationObserver: MockMutationObserver, setTimeout: unrefTimer, clearTimeout, RegExp, Map, Set, Array, String, Number, Boolean, Math, Date,
        });
        r30OwnsSb.globalThis = r30OwnsSb;
        assert.equal(vm.runInContext(`(${armSrc})("r30-owns", "http://localhost:3000", ${JSON.stringify(secretPattern)}, (${normSrc}), 5000, 512, 16, 5000)`, r30OwnsSb).overflow, true, 'oversized single-token aria-owns fails closed on overflow (Round 30 P2-2)');
        // P2-3: Open-DOM `autocomplete="one-time-code"` with `aria-describedby` + unrelated closed-shadow widget NEVER reads `aria-label`/`name`/`placeholder` or primary label text during closed-root preprocessing!
        let r30ExplicitSecretReads = 0;
        const r30OtpLblText = makeText('918273 echoed in label', () => { r30ExplicitSecretReads++; });
        const r30OtpLbl = makeEl('label', { id: 'r30-otp-lbl' }, [r30OtpLblText]);
        const r30OtpHelp = makeEl('span', { id: 'r30-otp-help' }, [makeText('Help text')]);
        const r30OtpIn = makeEl('input', { type: 'text', autocomplete: 'one-time-code', 'aria-labelledby': 'r30-otp-lbl', 'aria-describedby': 'r30-otp-help', 'aria-label': '918273', name: 'otp_echo', placeholder: '918273' });
        const r30RawGetAttr = r30OtpIn.getAttribute.bind(r30OtpIn);
        r30OtpIn.getAttribute = (k) => {
          if (k === 'name' || k === 'placeholder' || k === 'aria-label') r30ExplicitSecretReads++;
          return r30RawGetAttr(k);
        };
        const r30WidgetHost = makeEl('div', { id: 'r30-wh' });
        const r30WidgetSpan = makeEl('span', {}, [makeText('Widget')]);
        const r30WidgetRoot = { nodeType: 11, host: r30WidgetHost, firstElementChild: r30WidgetSpan, childNodes: [r30WidgetSpan], getElementById: () => null };
        r30WidgetSpan.getRootNode = () => r30WidgetRoot;
        const r30ClosedBody = makeEl('body', {}, [r30WidgetHost, r30OtpLbl, r30OtpHelp, r30OtpIn]);
        const r30ClosedDoc = { firstElementChild: r30ClosedBody, documentElement: r30ClosedBody, body: r30ClosedBody, getElementById: (id) => (id === 'r30-otp-lbl' ? r30OtpLbl : id === 'r30-otp-help' ? r30OtpHelp : null) };
        for (const n of [r30WidgetHost, r30OtpLbl, r30OtpHelp, r30OtpIn, r30ClosedBody]) n.getRootNode = () => r30ClosedDoc;
        const r30ClosedSb = vm.createContext({
          globalThis: null, document: r30ClosedDoc, location: { href: 'http://localhost:3000/', origin: 'http://localhost:3000' },
          chrome: { dom: { openOrClosedShadowRoot: (el) => (el === r30WidgetHost ? r30WidgetRoot : null) } },
          MutationObserver: MockMutationObserver, setTimeout: unrefTimer, clearTimeout, RegExp, Map, Set, Array, String, Number, Boolean, Math, Date,
        });
        r30ClosedSb.globalThis = r30ClosedSb;
        assert.equal(vm.runInContext(`(${closedArmSrc})("r30c", "http://localhost:3000", ${JSON.stringify(secretPattern)}, 5000, 64, 5000)`, r30ClosedSb).closedTainted, false);
        assert.equal(r30ExplicitSecretReads, 0, 'isOrdinaryOpenField short-circuits explicit autocomplete=one-time-code before reading names or label text (Round 30 P2-3)');
        vm.runInContext(`(${closedFinSrc})("r30c", 5000)`, r30ClosedSb);

        // Round 31 regressions:
        // - P1-1: "Enter the six-digit code", "Code sent to your inbox", "Two-step verification" redact even on name="code" inputs, while bare Postal/Promo/Referral codes stay readable.
        // - P1-3: Dedicated external label/description elements of secret fields are flagged in `finishTreeGuardInWorld` so their text-bearing subtrees redact too.
        // - P2-4: "Postal code (as on your credit card)" stays readable in both open-DOM and closed-root guards, while "Full name (as on your credit card)", "Credit card", "Postal code (enter your CVV)", and "Postal code (as on your credit card 4242)" still redact.
        const r31SixLbl = makeEl('label', { for: 'r31-six' }, [makeText('Enter the six-digit code: 616161')]);
        const r31Six = makeEl('input', { id: 'r31-six', type: 'text', name: 'code' });
        r31Six.labels = [r31SixLbl];
        const r31InboxDesc = makeEl('p', { id: 'r31-inbox-desc' }, [makeText('Secret code 717171')]);
        const r31Inbox = makeEl('input', { type: 'text', name: 'code', 'aria-label': 'Code sent to your inbox', 'aria-describedby': 'r31-inbox-desc' });
        const r31TwoStep = makeEl('input', { type: 'text', name: 'code', 'aria-label': 'Two-step verification' });
        const r31PostalCardLbl = makeEl('label', { for: 'r31-zip-card' }, [makeText('Postal code (as on your credit card)')]);
        const r31PostalCard = makeEl('input', { id: 'r31-zip-card', type: 'text' });
        r31PostalCard.labels = [r31PostalCardLbl];
        const r31FullNameCard = makeEl('input', { type: 'text', 'aria-label': 'Full name (as on your credit card)' });
        const r31BareCard = makeEl('input', { type: 'text', 'aria-label': 'Credit card' });
        const r31ZipCvv = makeEl('input', { type: 'text', 'aria-label': 'Postal code (enter your CVV)' });
        const r31ZipDigits = makeEl('input', { type: 'text', 'aria-label': 'Postal code (as on your credit card 4242)' });
        const r31Promo = makeEl('input', { type: 'text', 'aria-label': 'Promo code' });
        const r31Referral = makeEl('input', { type: 'text', 'aria-label': 'Referral code' });
        const r31Body = makeEl('body', {}, [r31SixLbl, r31Six, r31InboxDesc, r31Inbox, r31TwoStep, r31PostalCardLbl, r31PostalCard, r31FullNameCard, r31BareCard, r31ZipCvv, r31ZipDigits, r31Promo, r31Referral]);
        const r31Doc = { firstElementChild: r31Body, documentElement: r31Body, body: r31Body, getElementById: (id) => (id === 'r31-inbox-desc' ? r31InboxDesc : null) };
        for (const n of [r31SixLbl, r31Six, r31InboxDesc, r31Inbox, r31TwoStep, r31PostalCardLbl, r31PostalCard, r31FullNameCard, r31BareCard, r31ZipCvv, r31ZipDigits, r31Promo, r31Referral, r31Body]) n.getRootNode = () => r31Doc;
        const r31Sb = vm.createContext({
          globalThis: null, document: r31Doc, location: { href: 'http://localhost:3000/', origin: 'http://localhost:3000' },
          MutationObserver: MockMutationObserver, setTimeout: unrefTimer, clearTimeout, RegExp, Map, Set, Array, String, Number, Boolean, Math, Date,
        });
        r31Sb.globalThis = r31Sb;
        assert.equal(vm.runInContext(`(${armSrc})("r31", "http://localhost:3000", ${JSON.stringify(secretPattern)}, (${normSrc}), 5000, 512, 16, 5000)`, r31Sb).armed, true);
        const r31St = r31Sb.__impeccableTreeGuards.get('r31');
        assert.equal(r31St.secret.has(r31Six), true, 'Enter the six-digit code redacts (Round 31 P1-1)');
        assert.equal(r31St.secret.has(r31Inbox), true, 'Code sent to your inbox redacts (Round 31 P1-1)');
        assert.equal(r31St.secret.has(r31TwoStep), true, 'Two-step verification redacts (Round 31 P1-1)');
        assert.equal(r31St.secret.has(r31PostalCard), false, 'Postal code (as on your credit card) stays readable (Round 31 P2-4)');
        assert.equal(r31St.secret.has(r31FullNameCard), true, 'Full name (as on your credit card) still redacts (Round 31 P2-4)');
        assert.equal(r31St.secret.has(r31BareCard), true, 'Credit card still redacts (Round 31 P2-4)');
        assert.equal(r31St.secret.has(r31ZipCvv), true, 'Postal code (enter your CVV) still redacts (Round 31 P2-4)');
        assert.equal(r31St.secret.has(r31ZipDigits), true, 'Postal code (as on your credit card 4242) still redacts (Round 31 P2-4)');
        assert.equal(r31St.secret.has(r31Promo), false, 'Promo code stays readable (Round 31 P1-1)');
        assert.equal(r31St.secret.has(r31Referral), false, 'Referral code stays readable (Round 31 P1-1)');
        const r31Fin = vm.runInContext(`(${finSrc})("r31", 512)`, r31Sb);
        assert.equal(r31Fin.status, 'check');
        assert.equal(r31St.flagged.has(r31SixLbl), true, 'external label of secret field is flagged in finishTreeGuardInWorld (Round 31 P1-3)');
        assert.equal(r31St.flagged.has(r31InboxDesc), true, 'external aria-describedby source of secret field is flagged in finishTreeGuardInWorld (Round 31 P1-3)');
        assert.equal(r31St.flagged.has(r31PostalCardLbl), false, 'label of ordinary decorated postal field stays unflagged (Round 31 P2-4)');
        vm.runInContext(`(${sealSrc})("r31")`, r31Sb);
        // Closed-root parity for Round 31 P2-4: "Postal code (as on your credit card)" inside closed shadow root does NOT taint, whereas "Full name (as on your credit card)" DOES taint.
        const r31ClosedZipHost = makeEl('div', {});
        const r31ClosedZipIn = makeEl('input', { type: 'text', 'aria-label': 'Postal code (as on your credit card)' });
        const r31ClosedZipRoot = { nodeType: 11, host: r31ClosedZipHost, firstElementChild: r31ClosedZipIn, childNodes: [r31ClosedZipIn], getElementById: () => null };
        r31ClosedZipIn.getRootNode = () => r31ClosedZipRoot;
        const r31ClosedZipBody = makeEl('body', {}, [r31ClosedZipHost]);
        const r31ClosedZipDoc = { firstElementChild: r31ClosedZipBody, documentElement: r31ClosedZipBody, body: r31ClosedZipBody, getElementById: () => null };
        r31ClosedZipHost.getRootNode = () => r31ClosedZipDoc;
        r31ClosedZipBody.getRootNode = () => r31ClosedZipDoc;
        const r31ClosedZipSb = vm.createContext({
          globalThis: null, document: r31ClosedZipDoc, location: { href: 'http://localhost:3000/', origin: 'http://localhost:3000' },
          chrome: { dom: { openOrClosedShadowRoot: (el) => (el === r31ClosedZipHost ? r31ClosedZipRoot : null) } },
          MutationObserver: MockMutationObserver, setTimeout: unrefTimer, clearTimeout, RegExp, Map, Set, Array, String, Number, Boolean, Math, Date,
        });
        r31ClosedZipSb.globalThis = r31ClosedZipSb;
        assert.equal(vm.runInContext(`(${closedArmSrc})("r31cz", "http://localhost:3000", ${JSON.stringify(secretPattern)}, 5000, 64, 5000)`, r31ClosedZipSb).closedTainted, false, 'closed-root Postal code (as on your credit card) stays untainted (Round 31 P2-4)');
        vm.runInContext(`(${closedFinSrc})("r31cz", 5000)`, r31ClosedZipSb);

        // Round 32 regressions:
        // - P1-1: Manual slot assignment (`slotAssignment === 'manual'`) conservatively redacts host + dependent controls in both open and closed guards, while standard `named` slots stay readable.
        // - P2-2: Arm-to-finish closed-root parity for ordinary primary labels decorated with passive card guidance ("Postal code for credit card", "Billing address for credit card").
        // - P2-4: Shared adopted stylesheet caching (500 roots sharing 1,000-rule sheet stays fast & non-opaque) + frame-wide CSS budget enforcement (distinct sheets exceeding 5,000 rules fail closed).
        const r32ManSlot = makeEl('slot', {});
        const r32ManHost = makeEl('x-r32-manual', {}, [makeEl('input', { type: 'text', 'aria-label': 'Notes' })]);
        const r32ManRoot = { nodeType: 11, slotAssignment: 'manual', host: r32ManHost, firstElementChild: r32ManSlot, childNodes: [r32ManSlot], getElementById: () => null };
        r32ManSlot.getRootNode = () => r32ManRoot;
        r32ManHost.shadowRoot = r32ManRoot;
        const r32ExtManIn = makeEl('input', { type: 'text', 'aria-labelledby': 'r32-man-lbl' });
        const r32ManLblHost = makeEl('x-r32-man-lbl', { id: 'r32-man-lbl' });
        const r32ManLblSpan = makeEl('span', {}, [makeText('Notes')]);
        const r32ManLblRoot = { nodeType: 11, slotAssignment: 'manual', host: r32ManLblHost, firstElementChild: r32ManLblSpan, childNodes: [r32ManLblSpan], getElementById: () => null };
        r32ManLblSpan.getRootNode = () => r32ManLblRoot;
        r32ManLblHost.shadowRoot = r32ManLblRoot;
        const r32NamedIn = makeEl('input', { type: 'text', 'aria-label': 'City' });
        const r32NamedHost = makeEl('x-r32-named', {}, [r32NamedIn]);
        const r32NamedSlot = makeEl('slot', {});
        const r32NamedRoot = { nodeType: 11, slotAssignment: 'named', host: r32NamedHost, firstElementChild: r32NamedSlot, childNodes: [r32NamedSlot], getElementById: () => null };
        r32NamedSlot.getRootNode = () => r32NamedRoot;
        r32NamedHost.shadowRoot = r32NamedRoot;
        const r32Body = makeEl('body', {}, [r32ManHost, r32ManLblHost, r32ExtManIn, r32NamedHost]);
        const r32Doc = { firstElementChild: r32Body, documentElement: r32Body, body: r32Body, getElementById: (id) => (id === 'r32-man-lbl' ? r32ManLblHost : null) };
        for (const n of [r32ManHost, r32ManLblHost, r32ExtManIn, r32NamedHost, r32NamedIn, r32Body]) n.getRootNode = () => r32Doc;
        const r32Sb = vm.createContext({
          globalThis: null, document: r32Doc, location: { href: 'http://localhost:3000/', origin: 'http://localhost:3000' },
          MutationObserver: MockMutationObserver, setTimeout: unrefTimer, clearTimeout, RegExp, Map, Set, Array, String, Number, Boolean, Math, Date,
        });
        r32Sb.globalThis = r32Sb;
        assert.equal(vm.runInContext(`(${armSrc})("r32", "http://localhost:3000", ${JSON.stringify(secretPattern)}, (${normSrc}), 5000, 512, 16, 5000)`, r32Sb).armed, true);
        const r32St = r32Sb.__impeccableTreeGuards.get('r32');
        assert.equal(r32St.secret.has(r32ManHost), true, 'open manual-slot shadow host is conservatively flagged (Round 32 P1-1)');
        assert.equal(r32St.secret.has(r32ExtManIn), true, 'control labelled by manual-slot shadow host is conservatively flagged (Round 32 P1-1)');
        assert.equal(r32St.secret.has(r32NamedHost), false, 'standard named-slot shadow host stays unflagged (Round 32 P1-1)');
        assert.equal(r32St.secret.has(r32NamedIn), false, 'input inside standard named-slot host stays readable (Round 32 P1-1)');
        vm.runInContext(`(${finSrc})("r32", 512)`, r32Sb);
        vm.runInContext(`(${sealSrc})("r32")`, r32Sb);
        // P1-1 closed manual-slot shadow root taints immediately.
        const r32ClosedManHost = makeEl('div', {});
        const r32ClosedManRoot = { nodeType: 11, slotAssignment: 'manual', host: r32ClosedManHost, firstElementChild: null, childNodes: [], getElementById: () => null };
        const r32ClosedManBody = makeEl('body', {}, [r32ClosedManHost]);
        const r32ClosedManDoc = { firstElementChild: r32ClosedManBody, documentElement: r32ClosedManBody, body: r32ClosedManBody, getElementById: () => null };
        r32ClosedManHost.getRootNode = () => r32ClosedManDoc;
        r32ClosedManBody.getRootNode = () => r32ClosedManDoc;
        const r32ClosedManSb = vm.createContext({
          globalThis: null, document: r32ClosedManDoc, location: { href: 'http://localhost:3000/', origin: 'http://localhost:3000' },
          chrome: { dom: { openOrClosedShadowRoot: (el) => (el === r32ClosedManHost ? r32ClosedManRoot : null) } },
          MutationObserver: MockMutationObserver, setTimeout: unrefTimer, clearTimeout, RegExp, Map, Set, Array, String, Number, Boolean, Math, Date,
        });
        r32ClosedManSb.globalThis = r32ClosedManSb;
        assert.equal(vm.runInContext(`(${closedArmSrc})("r32cm", "http://localhost:3000", ${JSON.stringify(secretPattern)}, 5000, 64, 5000)`, r32ClosedManSb).closedTainted, true, 'closed manual-slot shadow root taints conservatively (Round 32 P1-1)');
        vm.runInContext(`(${closedFinSrc})("r32cm", 5000)`, r32ClosedManSb);
        // P2-2: Arm AND finish both accept closed-shadow ordinary primary labels ("Postal code for credit card", "Billing address for credit card").
        const r32ClZipHost = makeEl('span', { id: 'r32-cl-zip' });
        const r32ClZipSpan = makeEl('span', {}, [makeText('Postal code for credit card')]);
        const r32ClZipRoot = { nodeType: 11, host: r32ClZipHost, firstElementChild: r32ClZipSpan, childNodes: [r32ClZipSpan], getElementById: () => null };
        r32ClZipSpan.getRootNode = () => r32ClZipRoot;
        const r32ClAddrHost = makeEl('span', { id: 'r32-cl-addr' });
        const r32ClAddrSpan = makeEl('span', {}, [makeText('Billing address for credit card')]);
        const r32ClAddrRoot = { nodeType: 11, host: r32ClAddrHost, firstElementChild: r32ClAddrSpan, childNodes: [r32ClAddrSpan], getElementById: () => null };
        r32ClAddrSpan.getRootNode = () => r32ClAddrRoot;
        const r32ClZipIn = makeEl('input', { type: 'text', 'aria-labelledby': 'r32-cl-zip' });
        const r32ClAddrIn = makeEl('input', { type: 'text', 'aria-labelledby': 'r32-cl-addr' });
        const r32ClBody = makeEl('body', {}, [r32ClZipHost, r32ClZipIn, r32ClAddrHost, r32ClAddrIn]);
        const r32ClDoc = { firstElementChild: r32ClBody, documentElement: r32ClBody, body: r32ClBody, getElementById: (id) => (id === 'r32-cl-zip' ? r32ClZipHost : id === 'r32-cl-addr' ? r32ClAddrHost : null) };
        for (const n of [r32ClZipHost, r32ClZipIn, r32ClAddrHost, r32ClAddrIn, r32ClBody]) n.getRootNode = () => r32ClDoc;
        const r32ClSb = vm.createContext({
          globalThis: null, document: r32ClDoc, location: { href: 'http://localhost:3000/', origin: 'http://localhost:3000' },
          chrome: { dom: { openOrClosedShadowRoot: (el) => (el === r32ClZipHost ? r32ClZipRoot : el === r32ClAddrHost ? r32ClAddrRoot : null) } },
          MutationObserver: MockMutationObserver, setTimeout: unrefTimer, clearTimeout, RegExp, Map, Set, Array, String, Number, Boolean, Math, Date,
        });
        r32ClSb.globalThis = r32ClSb;
        assert.equal(vm.runInContext(`(${closedArmSrc})("r32cl", "http://localhost:3000", ${JSON.stringify(secretPattern)}, 5000, 64, 5000)`, r32ClSb).closedTainted, false, 'arm accepts closed-shadow Postal/Billing address for credit card (Round 32 P2-2)');
        assert.equal(vm.runInContext(`(${closedFinSrc})("r32cl", 5000)`, r32ClSb).closedTainted, false, 'finish uses identical classifier and accepts closed-shadow Postal/Billing address for credit card (Round 32 P2-2)');
        // P2-4: 300 shadow roots adopting ONE shared 1,000-rule stylesheet parse it ONCE (fast, non-opaque), while 60 distinct 100-rule sheets (6,000 > 5,000 frame-wide cap) set cssOpaque=true!
        let r32SharedRuleReads = 0;
        const r32SharedRules = Array.from({ length: 1_000 }, (_, i) => ({
          selectorText: `.c${i}`,
          style: Object.assign(['color'], { getPropertyValue: () => 'black' }),
        }));
        const r32SharedSheet = { get cssRules() { r32SharedRuleReads++; return r32SharedRules; } };
        const r32HostsShared = Array.from({ length: 300 }, () => {
          const h = makeEl('div', {});
          const sr = { nodeType: 11, host: h, firstElementChild: null, childNodes: [], adoptedStyleSheets: [r32SharedSheet], getElementById: () => null };
          h.shadowRoot = sr;
          return h;
        });
        const r32CssInput = makeEl('input', { type: 'text', 'aria-label': 'City' });
        const r32SharedBody = makeEl('body', {}, [...r32HostsShared, r32CssInput]);
        const r32SharedDoc = { firstElementChild: r32SharedBody, documentElement: r32SharedBody, body: r32SharedBody, getElementById: () => null };
        for (const n of [...r32HostsShared, r32CssInput, r32SharedBody]) n.getRootNode = () => r32SharedDoc;
        const r32CssSb = vm.createContext({
          globalThis: null, document: r32SharedDoc, location: { href: 'http://localhost:3000/', origin: 'http://localhost:3000' },
          chrome: { dom: { openOrClosedShadowRoot: () => null } },
          MutationObserver: MockMutationObserver, setTimeout: unrefTimer, clearTimeout, RegExp, Map, Set, Array, String, Number, Boolean, Math, Date,
        });
        r32CssSb.globalThis = r32CssSb;
        assert.equal(vm.runInContext(`(${closedArmSrc})("r32css1", "http://localhost:3000", ${JSON.stringify(secretPattern)}, 50000, 64, 5000)`, r32CssSb).closedTainted, false);
        assert.equal(r32SharedRuleReads, 1, 'shared adopted stylesheet across 300 shadow roots is parsed exactly ONCE (Round 32 P2-4)');
        assert.equal(r32CssSb.__impeccableClosedGuards.get('r32css1').cssOpaque, false, 'cached shared stylesheet stays within frame-wide CSS budget (Round 32 P2-4)');
        vm.runInContext(`(${closedFinSrc})("r32css1", 50000)`, r32CssSb);
        const r32HostsDistinct = Array.from({ length: 60 }, (_, hi) => {
          const h = makeEl('div', {});
          const rules = Array.from({ length: 100 }, (_, ri) => ({ selectorText: `.d${hi}_${ri}`, style: Object.assign(['color'], { getPropertyValue: () => 'red' }) }));
          const sr = { nodeType: 11, host: h, firstElementChild: null, childNodes: [], adoptedStyleSheets: [{ cssRules: rules }], getElementById: () => null };
          h.shadowRoot = sr;
          return h;
        });
        const r32DistBody = makeEl('body', {}, [...r32HostsDistinct, makeEl('input', { type: 'text', 'aria-label': 'City' })]);
        const r32DistDoc = { firstElementChild: r32DistBody, documentElement: r32DistBody, body: r32DistBody, getElementById: () => null };
        for (const n of [...r32HostsDistinct, r32DistBody]) n.getRootNode = () => r32DistDoc;
        const r32DistSb = vm.createContext({
          globalThis: null, document: r32DistDoc, location: { href: 'http://localhost:3000/', origin: 'http://localhost:3000' },
          chrome: { dom: { openOrClosedShadowRoot: () => null } },
          MutationObserver: MockMutationObserver, setTimeout: unrefTimer, clearTimeout, RegExp, Map, Set, Array, String, Number, Boolean, Math, Date,
        });
        r32DistSb.globalThis = r32DistSb;
        vm.runInContext(`(${closedArmSrc})("r32css2", "http://localhost:3000", ${JSON.stringify(secretPattern)}, 50000, 64, 5000)`, r32DistSb);
        assert.equal(r32DistSb.__impeccableClosedGuards.get('r32css2').cssOpaque, true, 'frame-wide CSS rule budget caps total work across distinct shadow-root sheets (Round 32 P2-4)');
        vm.runInContext(`(${closedFinSrc})("r32css2", 50000)`, r32DistSb);

        // Round 33 regressions:
        // - P1-1: "Code for verification", "Code for authentication", "Code de confirmation" redact while Postal/Promo/Referral codes stay readable.
        // - P2-3: Harmless closed-shadow animations (benign transform @keyframes & border-color transition) do NOT taint the frame, while unsafe keyframes / visibility transitions DO taint.
        // - P2-4: "Postal code on your credit card" & "ZIP code on card" stay readable while "Code on card", "Full name on your credit card", and "Postal code on card 4242" still redact.
        const r33Ver = makeEl('input', { type: 'text', name: 'code', 'aria-label': 'Code for verification' });
        const r33Auth = makeEl('input', { type: 'text', name: 'code', 'aria-label': 'Code for authentication' });
        const r33Fr = makeEl('input', { type: 'text', name: 'code', 'aria-label': 'Code de confirmation' });
        const r33PostalOnCard = makeEl('input', { type: 'text', 'aria-label': 'Postal code on your credit card' });
        const r33ZipOnCard = makeEl('input', { type: 'text', 'aria-label': 'ZIP code on card' });
        const r33CodeOnCard = makeEl('input', { type: 'text', 'aria-label': 'Code on card' });
        const r33FullNameOnCard = makeEl('input', { type: 'text', 'aria-label': 'Full name on your credit card' });
        const r33ZipDigitsOnCard = makeEl('input', { type: 'text', 'aria-label': 'Postal code on card 4242' });
        const r33Body = makeEl('body', {}, [r33Ver, r33Auth, r33Fr, r33PostalOnCard, r33ZipOnCard, r33CodeOnCard, r33FullNameOnCard, r33ZipDigitsOnCard]);
        const r33Doc = { firstElementChild: r33Body, documentElement: r33Body, body: r33Body, getElementById: () => null };
        for (const n of [r33Ver, r33Auth, r33Fr, r33PostalOnCard, r33ZipOnCard, r33CodeOnCard, r33FullNameOnCard, r33ZipDigitsOnCard, r33Body]) n.getRootNode = () => r33Doc;
        const r33Sb = vm.createContext({
          globalThis: null, document: r33Doc, location: { href: 'http://localhost:3000/', origin: 'http://localhost:3000' },
          MutationObserver: MockMutationObserver, setTimeout: unrefTimer, clearTimeout, RegExp, Map, Set, Array, String, Number, Boolean, Math, Date,
        });
        r33Sb.globalThis = r33Sb;
        assert.equal(vm.runInContext(`(${armSrc})("r33", "http://localhost:3000", ${JSON.stringify(secretPattern)}, (${normSrc}), 5000, 512, 16, 5000)`, r33Sb).armed, true);
        const r33St = r33Sb.__impeccableTreeGuards.get('r33');
        assert.equal(r33St.secret.has(r33Ver), true, 'Code for verification redacts (Round 33 P1-1)');
        assert.equal(r33St.secret.has(r33Auth), true, 'Code for authentication redacts (Round 33 P1-1)');
        assert.equal(r33St.secret.has(r33Fr), true, 'Code de confirmation redacts (Round 33 P1-1)');
        assert.equal(r33St.secret.has(r33PostalOnCard), false, 'Postal code on your credit card stays readable (Round 33 P2-4)');
        assert.equal(r33St.secret.has(r33ZipOnCard), false, 'ZIP code on card stays readable (Round 33 P2-4)');
        assert.equal(r33St.secret.has(r33CodeOnCard), true, 'Code on card still redacts (Round 33 P2-4)');
        assert.equal(r33St.secret.has(r33FullNameOnCard), true, 'Full name on your credit card still redacts (Round 33 P2-4)');
        assert.equal(r33St.secret.has(r33ZipDigitsOnCard), true, 'Postal code on card 4242 still redacts (Round 33 P2-4)');
        vm.runInContext(`(${finSrc})("r33", 512)`, r33Sb);
        vm.runInContext(`(${sealSrc})("r33")`, r33Sb);
        // P2-3: Benign transform @keyframes & border-color transition inside closed shadow root do NOT taint, whereas unsafe visibility transition DOES taint.
        const r33ClListeners = new Map();
        const r33ClHost = makeEl('div', {});
        const r33ClCity = makeEl('input', { type: 'text', 'aria-label': 'City' });
        const r33ClSpin = makeEl('div', { class: 'spinner' });
        const r33ClSheet = { cssRules: [{ type: 7, name: 'spin33', cssRules: [{ style: ['transform'] }] }] };
        const r33ClRoot = {
          nodeType: 11, host: r33ClHost, firstElementChild: r33ClCity, childNodes: [r33ClCity, r33ClSpin],
          styleSheets: [r33ClSheet], getElementById: () => null,
          addEventListener: (t, fn) => { r33ClListeners.set(t, [...(r33ClListeners.get(t) ?? []), fn]); },
          removeEventListener: () => {},
        };
        r33ClCity.nextElementSibling = r33ClSpin;
        r33ClCity.getRootNode = () => r33ClRoot;
        r33ClSpin.getRootNode = () => r33ClRoot;
        const r33ClBody = makeEl('body', {}, [r33ClHost]);
        const r33ClDoc = { firstElementChild: r33ClBody, documentElement: r33ClBody, body: r33ClBody, getElementById: () => null };
        r33ClHost.getRootNode = () => r33ClDoc;
        r33ClBody.getRootNode = () => r33ClDoc;
        const r33ClSb = vm.createContext({
          globalThis: null, document: r33ClDoc, location: { href: 'http://localhost:3000/', origin: 'http://localhost:3000' },
          chrome: { dom: { openOrClosedShadowRoot: (el) => (el === r33ClHost ? r33ClRoot : null) } },
          MutationObserver: MockMutationObserver, setTimeout: unrefTimer, clearTimeout, RegExp, Map, Set, Array, String, Number, Boolean, Math, Date,
        });
        r33ClSb.globalThis = r33ClSb;
        assert.equal(vm.runInContext(`(${closedArmSrc})("r33anim", "http://localhost:3000", ${JSON.stringify(secretPattern)}, 5000, 64, 5000)`, r33ClSb).closedTainted, false);
        for (const fn of r33ClListeners.get('animationiteration') ?? []) fn({ type: 'animationiteration', animationName: 'spin33', target: r33ClSpin, pseudoElement: '' });
        for (const fn of r33ClListeners.get('transitionend') ?? []) fn({ type: 'transitionend', propertyName: 'border-color', target: r33ClCity, pseudoElement: '' });
        assert.equal(r33ClSb.__impeccableClosedGuards.get('r33anim').tainted, false, 'benign closed-root spinner animation & border-color transition stay untainted (Round 33 P2-3)');
        for (const fn of r33ClListeners.get('transitionend') ?? []) fn({ type: 'transitionend', propertyName: 'visibility', target: r33ClCity, pseudoElement: '' });
        assert.equal(r33ClSb.__impeccableClosedGuards.get('r33anim').tainted, true, 'visibility transition inside closed root still taints (Round 33 P2-3)');
        vm.runInContext(`(${closedFinSrc})("r33anim", 5000)`, r33ClSb);

        // Round 34 regressions:
        // - P1-1: Person-name fields ("Full name") with payment context in `title`, `aria-description`, or `aria-describedby` redact across open DOM and closed shadow roots, while plain "Full name" and "Postal code" with passive card help stay readable.
        // - P2-2: Expanded dynamic-content selector cap (> 64 selectors) sets `dynamicSelsTruncated = true` and wide sibling queue cap (`> maxNodes`) overflows immediately.
        const r34CardDesc = makeEl('p', { id: 'r34-card-desc' }, [makeText('As shown on your credit card')]);
        const r34FnDescribed = makeEl('input', { type: 'text', 'aria-label': 'Full name', 'aria-describedby': 'r34-card-desc' });
        const r34FnTitle = makeEl('input', { type: 'text', 'aria-label': 'Full name', title: 'As shown on your credit card' });
        const r34FnAriaDesc = makeEl('input', { type: 'text', 'aria-label': 'Full name', 'aria-description': 'As shown on your credit card' });
        const r34FnPlain = makeEl('input', { type: 'text', 'aria-label': 'Full name' });
        const r34ZipDescribed = makeEl('input', { type: 'text', 'aria-label': 'Postal code', 'aria-describedby': 'r34-card-desc' });
        const r34Body = makeEl('body', {}, [r34CardDesc, r34FnDescribed, r34FnTitle, r34FnAriaDesc, r34FnPlain, r34ZipDescribed]);
        const r34Doc = { firstElementChild: r34Body, documentElement: r34Body, body: r34Body, getElementById: (id) => (id === 'r34-card-desc' ? r34CardDesc : null) };
        for (const n of [r34CardDesc, r34FnDescribed, r34FnTitle, r34FnAriaDesc, r34FnPlain, r34ZipDescribed, r34Body]) n.getRootNode = () => r34Doc;
        const r34Sb = vm.createContext({
          globalThis: null, document: r34Doc, location: { href: 'http://localhost:3000/', origin: 'http://localhost:3000' },
          MutationObserver: MockMutationObserver, setTimeout: unrefTimer, clearTimeout, RegExp, Map, Set, Array, String, Number, Boolean, Math, Date,
        });
        r34Sb.globalThis = r34Sb;
        assert.equal(vm.runInContext(`(${armSrc})("r34", "http://localhost:3000", ${JSON.stringify(secretPattern)}, (${normSrc}), 5000, 512, 16, 5000)`, r34Sb).armed, true);
        const r34St = r34Sb.__impeccableTreeGuards.get('r34');
        assert.equal(r34St.secret.has(r34FnDescribed), true, 'Full name with credit-card aria-describedby redacts (Round 34 P1-1)');
        assert.equal(r34St.secret.has(r34FnTitle), true, 'Full name with credit-card title redacts (Round 34 P1-1)');
        assert.equal(r34St.secret.has(r34FnAriaDesc), true, 'Full name with credit-card aria-description redacts (Round 34 P1-1)');
        assert.equal(r34St.secret.has(r34FnPlain), false, 'plain Full name without payment context stays readable (Round 34 P1-1)');
        assert.equal(r34St.secret.has(r34ZipDescribed), false, 'Postal code with credit-card aria-describedby stays readable (Round 34 P1-1)');
        vm.runInContext(`(${finSrc})("r34", 512)`, r34Sb);
        vm.runInContext(`(${sealSrc})("r34")`, r34Sb);
        // Closed-root parity for Round 34 P1-1: closed-shadow Full name with credit-card description taints!
        const r34ClHost = makeEl('div', {});
        const r34ClFn = makeEl('input', { type: 'text', 'aria-label': 'Full name', 'aria-description': 'As shown on your credit card' });
        const r34ClRoot = { nodeType: 11, host: r34ClHost, firstElementChild: r34ClFn, childNodes: [r34ClFn], getElementById: () => null };
        r34ClFn.getRootNode = () => r34ClRoot;
        const r34ClBody = makeEl('body', {}, [r34ClHost]);
        const r34ClDoc = { firstElementChild: r34ClBody, documentElement: r34ClBody, body: r34ClBody, getElementById: () => null };
        r34ClHost.getRootNode = () => r34ClDoc;
        r34ClBody.getRootNode = () => r34ClDoc;
        const r34ClSb = vm.createContext({
          globalThis: null, document: r34ClDoc, location: { href: 'http://localhost:3000/', origin: 'http://localhost:3000' },
          chrome: { dom: { openOrClosedShadowRoot: (el) => (el === r34ClHost ? r34ClRoot : null) } },
          MutationObserver: MockMutationObserver, setTimeout: unrefTimer, clearTimeout, RegExp, Map, Set, Array, String, Number, Boolean, Math, Date,
        });
        r34ClSb.globalThis = r34ClSb;
        assert.equal(vm.runInContext(`(${closedArmSrc})("r34cl", "http://localhost:3000", ${JSON.stringify(secretPattern)}, 5000, 64, 5000)`, r34ClSb).closedTainted, true, 'closed-root Full name with credit-card description taints (Round 34 P1-1)');
        vm.runInContext(`(${closedFinSrc})("r34cl", 5000)`, r34ClSb);
        // P2-2: Oversized dynamic selector list (> 64 selectors) sets `dynamicSelsTruncated = true` and wide sibling list overflows cleanly at `maxNodes`.
        const r34HugeSel = Array.from({ length: 80 }, (_, i) => `.s${i}::after`).join(', ');
        const r34DynSheet = { cssRules: [{ selectorText: r34HugeSel, style: Object.assign(['content'], { getPropertyValue: () => 'var(--lbl)' }) }] };
        const r34DynBody = makeEl('body', {}, [makeEl('input', { type: 'text', 'aria-label': 'City' })]);
        const r34DynDoc = { firstElementChild: r34DynBody, documentElement: r34DynBody, body: r34DynBody, styleSheets: [r34DynSheet], getElementById: () => null };
        r34DynBody.getRootNode = () => r34DynDoc;
        r34DynBody.firstElementChild.getRootNode = () => r34DynDoc;
        const r34DynSb = vm.createContext({
          globalThis: null, document: r34DynDoc, location: { href: 'http://localhost:3000/', origin: 'http://localhost:3000' },
          MutationObserver: MockMutationObserver, setTimeout: unrefTimer, clearTimeout, RegExp, Map, Set, Array, String, Number, Boolean, Math, Date,
        });
        r34DynSb.globalThis = r34DynSb;
        vm.runInContext(`(${armSrc})("r34dyn", "http://localhost:3000", ${JSON.stringify(secretPattern)}, (${normSrc}), 5000, 512, 16, 5000)`, r34DynSb);
        assert.equal(r34DynSb.__impeccableTreeGuards.get('r34dyn').dynamicSelsTruncated, true, 'expanded dynamic selector list > 64 sets dynamicSelsTruncated (Round 34 P2-2)');
        vm.runInContext(`(${sealSrc})("r34dyn")`, r34DynSb);
        const r34WideChildren = Array.from({ length: 200 }, () => makeEl('span', {}));
        const r34WideBody = makeEl('body', {}, r34WideChildren);
        const r34WideDoc = { firstElementChild: r34WideBody, documentElement: r34WideBody, body: r34WideBody, getElementById: () => null };
        r34WideBody.getRootNode = () => r34WideDoc;
        const r34WideSb = vm.createContext({
          globalThis: null, document: r34WideDoc, location: { href: 'http://localhost:3000/', origin: 'http://localhost:3000' },
          MutationObserver: MockMutationObserver, setTimeout: unrefTimer, clearTimeout, RegExp, Map, Set, Array, String, Number, Boolean, Math, Date,
        });
        r34WideSb.globalThis = r34WideSb;
        assert.equal(vm.runInContext(`(${armSrc})("r34wide", "http://localhost:3000", ${JSON.stringify(secretPattern)}, (${normSrc}), 50, 512, 16, 5000)`, r34WideSb).overflow, true, 'wide sibling list exceeding maxNodes overflows during enqueue (Round 34 P2-2)');

        // Round 35 regressions:
        // P1-1: State-dependent (`:hover`, `:focus`, `:state(...)`) and conditional (`@media`) CSS generated `content` redacts dependent controls even when currently inactive, while unconditional static `label.req::after { content: " (required)"; }` stays readable.
        const r35HoverLbl = makeEl('label', { class: 'h35', for: 'in-h35' }, [makeText('Code')]);
        const r35HoverIn = makeEl('input', { type: 'text', id: 'in-h35' });
        r35HoverIn.labels = [r35HoverLbl];
        r35HoverLbl.matches = (sel) => sel === '.h35';
        const r35MediaLbl = makeEl('label', { class: 'm35', for: 'in-m35' }, [makeText('Entry')]);
        const r35MediaIn = makeEl('input', { type: 'text', id: 'in-m35' });
        r35MediaIn.labels = [r35MediaLbl];
        r35MediaLbl.matches = (sel) => sel === '.m35';
        const r35StateLbl = makeEl('label', { class: 's35', for: 'in-s35' }, [makeText('Entry')]);
        const r35StateIn = makeEl('input', { type: 'text', id: 'in-s35' });
        r35StateIn.labels = [r35StateLbl];
        r35StateLbl.matches = (sel) => sel === '.s35';
        const r35StaticLbl = makeEl('label', { class: 'req35', for: 'in-req35' }, [makeText('City')]);
        const r35StaticIn = makeEl('input', { type: 'text', id: 'in-req35' });
        r35StaticIn.labels = [r35StaticLbl];
        r35StaticLbl.matches = (sel) => sel === '.req35';
        const r35Sheet = {
          cssRules: [
            { type: 1, selectorText: '.h35:hover::after', style: Object.assign(['content'], { getPropertyValue: () => '"Verification code"' }) },
            { type: 4, cssText: '@media (max-width: 1px) { .m35::after { content: "PIN"; } }', cssRules: [{ type: 1, selectorText: '.m35::after', style: Object.assign(['content'], { getPropertyValue: () => '"PIN"' }) }] },
            { type: 1, selectorText: '.s35:state(secret)::after', style: Object.assign(['content'], { getPropertyValue: () => '"Password"' }) },
            { type: 1, selectorText: 'label.req35::after', style: Object.assign(['content'], { getPropertyValue: () => '" (required)"' }) },
          ],
        };
        const r35Body = makeEl('body', {}, [r35HoverLbl, r35HoverIn, r35MediaLbl, r35MediaIn, r35StateLbl, r35StateIn, r35StaticLbl, r35StaticIn]);
        const r35Doc = {
          firstElementChild: r35Body, documentElement: r35Body, body: r35Body, styleSheets: [r35Sheet],
          getElementById: (id) => ({ 'in-h35': r35HoverIn, 'in-m35': r35MediaIn, 'in-s35': r35StateIn, 'in-req35': r35StaticIn }[id] ?? null),
        };
        for (const n of [r35Body, r35HoverLbl, r35HoverIn, r35MediaLbl, r35MediaIn, r35StateLbl, r35StateIn, r35StaticLbl, r35StaticIn]) n.getRootNode = () => r35Doc;
        const r35Sb = vm.createContext({
          globalThis: null, document: r35Doc, location: { href: 'http://localhost:3000/', origin: 'http://localhost:3000' },
          getComputedStyle: (el, pseudo) => (el === r35StaticLbl && pseudo === '::after' ? { content: '" (required)"' } : { content: 'none' }),
          MutationObserver: MockMutationObserver, setTimeout: unrefTimer, clearTimeout, RegExp, Map, Set, Array, String, Number, Boolean, Math, Date,
        });
        r35Sb.globalThis = r35Sb;
        assert.equal(vm.runInContext(`(${armSrc})("r35css", "http://localhost:3000", ${JSON.stringify(secretPattern)}, (${normSrc}), 5000, 512, 16, 5000)`, r35Sb).armed, true);
        const r35St = r35Sb.__impeccableTreeGuards.get('r35css');
        assert.equal(r35St.secret.has(r35HoverIn), true, ':hover::after generated content redacts control even when not hovered (Round 35 P1-1)');
        assert.equal(r35St.secret.has(r35MediaIn), true, '@media conditional ::after generated content redacts control even when media is inactive (Round 35 P1-1)');
        assert.equal(r35St.secret.has(r35StateIn), true, ':state(...) generated content redacts control even when custom state is inactive (Round 35 P1-1)');
        assert.equal(r35St.secret.has(r35StaticIn), false, 'unconditional static label.req::after stays readable (Round 35 P1-1)');
        vm.runInContext(`(${sealSrc})("r35css")`, r35Sb);

        // P2-2: Each guard phase (`arm`, `finish`, `seal`) resets its own 1.5s deadline so a slow snapshot taking >1.5s wall time on an unchanged page succeeds at seal instead of falsely invalidating!
        let r35Clock = 1_000;
        const FakeDate35 = { now: () => r35Clock };
        const r35SlowIn = makeEl('input', { type: 'text', 'aria-label': 'City' });
        const r35SlowBody = makeEl('body', {}, [r35SlowIn]);
        const r35SlowDoc = { firstElementChild: r35SlowBody, documentElement: r35SlowBody, body: r35SlowBody, styleSheets: [], getElementById: () => null };
        r35SlowBody.getRootNode = () => r35SlowDoc;
        r35SlowIn.getRootNode = () => r35SlowDoc;
        const r35ClockSb = vm.createContext({
          globalThis: null, document: r35SlowDoc, location: { href: 'http://localhost:3000/', origin: 'http://localhost:3000' },
          getComputedStyle: () => ({ content: 'none' }),
          MutationObserver: MockMutationObserver, setTimeout: unrefTimer, clearTimeout, RegExp, Map, Set, Array, String, Number, Boolean, Math, Date: FakeDate35,
        });
        r35ClockSb.globalThis = r35ClockSb;
        assert.equal(vm.runInContext(`(${armSrc})("r35clk", "http://localhost:3000", ${JSON.stringify(secretPattern)}, (${normSrc}), 5000, 512, 16, 5000)`, r35ClockSb).armed, true);
        r35Clock += 100;
        const r35Fin = vm.runInContext(`(${finSrc})("r35clk", 512)`, r35ClockSb);
        assert.equal(r35Fin.status, 'empty', 'finish succeeds cleanly on unchanged page');
        r35Clock += 2_000;
        const r35Seal = vm.runInContext(`(${sealSrc})("r35clk")`, r35ClockSb);
        assert.equal(r35Seal.ok, true, 'seal after >1.5s wall time on unchanged page succeeds with fresh phase deadline (Round 35 P2-2)');

        // P2-3: `withoutSecrets` handles a 500-node reverse-ordered dependency chain in linear time and fails closed immediately on oversized AX snapshots (> 50,000 nodes).
        const r35ChainNodes = [{ nodeId: 'root', role: { value: 'RootWebArea' }, name: { value: 'Chain' }, childIds: [] }];
        for (let i = 1; i <= 500; i++) {
          const nid = `n${i}`;
          r35ChainNodes[0].childIds.push(nid);
          if (i === 500) {
            r35ChainNodes.push({ nodeId: nid, role: { value: 'textbox' }, name: { value: 'Password' }, value: { value: 'CHAIN_SECRET_500' }, backendDOMNodeId: 10_000 + i, childIds: [] });
          } else {
            r35ChainNodes.push({
              nodeId: nid,
              role: { value: 'generic' },
              name: { value: `REF_LEAK_${i}`, sources: [{ relatedNodes: [{ backendDOMNodeId: 10_000 + i + 1 }] }] },
              backendDOMNodeId: 10_000 + i,
              childIds: [],
            });
          }
        }
        const prevAxR35 = answers['Accessibility.getFullAXTree'];
        answers['Accessibility.getFullAXTree'] = () => ({ nodes: r35ChainNodes });
        const t35ChainStart = Date.now();
        const r35ChainRes = await ops.hear({ what: 'tree' });
        const t35ChainMs = Date.now() - t35ChainStart;
        assert.ok(t35ChainMs < 500, `500-node reverse dependency chain completes in linear time (${t35ChainMs}ms, Round 35 P2-3)`);
        const r35ChainJson = JSON.stringify(r35ChainRes.value);
        assert.doesNotMatch(r35ChainJson, /CHAIN_SECRET_500|REF_LEAK_1"|REF_LEAK_250"|REF_LEAK_499"/, 'every transitive node in 500-node reverse chain is scrubbed (Round 35 P2-3)');
        answers['Accessibility.getFullAXTree'] = () => ({ nodes: Array.from({ length: 50_005 }, (_, idx) => ({ nodeId: `b${idx}`, role: { value: 'StaticText' }, name: { value: 'x' }, childIds: [] })) });
        const r35HugeRes = await ops.hear({ what: 'tree' });
        assert.deepEqual(r35HugeRes.value.nodes, [], 'oversized AX snapshot (> 50,000 nodes) fails closed immediately (Round 35 P2-3)');
        answers['Accessibility.getFullAXTree'] = prevAxR35;

        // Round 36 regressions:
        // P1-1: Enclosing `<label>` around custom control inside an intervening `<div role="group">` is recorded in `state.enclosingSources`, returns code `3` in `classifyFlaggedBatchInWorld`, and scrubs sibling text in `withoutSecrets` even without Blink AX `relatedNodes` or `LabelText` role!
        const r36CustomBox = makeEl('div', { role: 'textbox', contenteditable: 'true' }, [makeText('918273-CUSTOM-VAL')]);
        const r36Group = makeEl('div', { role: 'group' }, [r36CustomBox]);
        const r36EncLbl = makeEl('label', {}, [makeText('Verification code: 918273-ENC-TEXT '), r36Group]);
        const r36ActIn = makeEl('input', { type: 'text', name: 'code', 'aria-label': 'Activation code' });
        const r36ValIn = makeEl('input', { type: 'text', name: 'code', 'aria-label': 'Validation code' });
        const r36ChgIn = makeEl('input', { type: 'text', name: 'code', 'aria-label': 'Challenge code' });
        const r36PromoIn = makeEl('input', { type: 'text', name: 'code', 'aria-label': 'Promo code' });
        const r36RefIn = makeEl('input', { type: 'text', name: 'code', 'aria-label': 'Referral code' });
        const r36MediaReqLbl = makeEl('label', { class: 'mreq36', for: 'in-mreq36' }, [makeText('Postal code')]);
        const r36MediaReqIn = makeEl('input', { type: 'text', id: 'in-mreq36' });
        r36MediaReqIn.labels = [r36MediaReqLbl];
        r36MediaReqLbl.matches = (sel) => sel === 'label.mreq36';
        const r36SplitLbl = makeEl('label', { class: 'split36', for: 'in-split36' }, [makeText('Pass')]);
        const r36SplitIn = makeEl('input', { type: 'text', id: 'in-split36' });
        r36SplitIn.labels = [r36SplitLbl];
        r36SplitLbl.matches = (sel) => sel === '.split36';
        const r36Sheet = {
          cssRules: [
            { type: 4, cssText: '@media (min-width: 600px) { label.mreq36::after { content: " (required)"; } }', cssRules: [{ type: 1, selectorText: 'label.mreq36::after', style: Object.assign(['content'], { getPropertyValue: () => '" (required)"' }) }] },
            { type: 1, selectorText: '.split36:hover::after', style: Object.assign(['content'], { getPropertyValue: () => '"word"' }) },
          ],
        };
        const r36Body = makeEl('body', {}, [r36EncLbl, r36ActIn, r36ValIn, r36ChgIn, r36PromoIn, r36RefIn, r36MediaReqLbl, r36MediaReqIn, r36SplitLbl, r36SplitIn]);
        const r36Doc = {
          firstElementChild: r36Body, documentElement: r36Body, body: r36Body, styleSheets: [r36Sheet],
          getElementById: (id) => ({ 'in-mreq36': r36MediaReqIn, 'in-split36': r36SplitIn }[id] ?? null),
        };
        for (const n of [r36Body, r36EncLbl, r36Group, r36CustomBox, r36ActIn, r36ValIn, r36ChgIn, r36PromoIn, r36RefIn, r36MediaReqLbl, r36MediaReqIn, r36SplitLbl, r36SplitIn]) n.getRootNode = () => r36Doc;
        const r36Sb = vm.createContext({
          globalThis: null, document: r36Doc, location: { href: 'http://localhost:3000/', origin: 'http://localhost:3000' },
          getComputedStyle: () => ({ content: 'none' }),
          MutationObserver: MockMutationObserver, setTimeout: unrefTimer, clearTimeout, RegExp, Map, Set, Array, String, Number, Boolean, Math, Date,
        });
        r36Sb.globalThis = r36Sb;
        assert.equal(vm.runInContext(`(${armSrc})("r36", "http://localhost:3000", ${JSON.stringify(secretPattern)}, (${normSrc}), 5000, 512, 16, 5000)`, r36Sb).armed, true);
        const r36St = r36Sb.__impeccableTreeGuards.get('r36');
        assert.equal(r36St.secret.has(r36CustomBox), true, 'custom textbox inside <label><div role="group">...</div></label> flagged (Round 36 P1-1)');
        assert.equal(r36St.secret.has(r36ActIn), true, 'Activation code redacts (Round 36 P1-2)');
        assert.equal(r36St.secret.has(r36ValIn), true, 'Validation code redacts (Round 36 P1-2)');
        assert.equal(r36St.secret.has(r36ChgIn), true, 'Challenge code redacts (Round 36 P1-2)');
        assert.equal(r36St.secret.has(r36PromoIn), false, 'Promo code stays readable (Round 36 P1-2)');
        assert.equal(r36St.secret.has(r36RefIn), false, 'Referral code stays readable (Round 36 P1-2)');
        assert.equal(r36St.secret.has(r36MediaReqIn), false, '@media static "(required)" on Postal code stays readable (Round 36 P2-3)');
        assert.equal(r36St.secret.has(r36SplitIn), true, 'split-word "Pass" + :hover::after "word" still redacts when inactive (Round 36 P2-3)');
        const r36Fin = vm.runInContext(`(${finSrc})("r36", 512)`, r36Sb);
        assert.equal(r36Fin.status, 'check');
        assert.equal(r36St.enclosingSources.has(r36EncLbl), true, 'finishTreeGuardInWorld records enclosing <label> in state.enclosingSources (Round 36 P1-1)');
        const r36BatchFn = vm.runInContext(`(${batchSrc})`, r36Sb);
        assert.deepEqual(Array.from(r36BatchFn.call(r36EncLbl, 'r36', r36Group, r36CustomBox)), [3, 1, 2], 'classifyFlaggedBatchInWorld returns code 3 for enclosing <label>, 1 for group, 2 for custom textbox (Round 36 P1-1)');
        vm.runInContext(`(${sealSrc})("r36")`, r36Sb);

        // Closed-root parity for Round 36 P2-3: `@media { label.req::after { content: " (required)"; } }` on Postal code inside closed root does NOT taint!
        const r36ClLbl = makeEl('label', { class: 'mreq36', for: 'cl-zip36' }, [makeText('Postal code')]);
        const r36ClIn = makeEl('input', { type: 'text', id: 'cl-zip36' });
        r36ClIn.labels = [r36ClLbl];
        r36ClLbl.matches = (sel) => sel === 'label.mreq36';
        const r36ClHost = makeEl('x-cl-r36', {});
        const r36ClRoot = {
          nodeType: 11, host: r36ClHost, firstElementChild: r36ClLbl, childNodes: [r36ClLbl, r36ClIn],
          styleSheets: [{ cssRules: [{ type: 4, cssText: '@media (min-width: 600px) { label.mreq36::after { content: " (required)"; } }', cssRules: [{ type: 1, selectorText: 'label.mreq36::after', style: Object.assign(['content'], { getPropertyValue: () => '" (required)"' }) }] }] }],
          getElementById: (id) => (id === 'cl-zip36' ? r36ClIn : null),
        };
        r36ClLbl.nextElementSibling = r36ClIn;
        r36ClLbl.parentNode = r36ClRoot;
        r36ClIn.parentNode = r36ClRoot;
        r36ClLbl.getRootNode = () => r36ClRoot;
        r36ClIn.getRootNode = () => r36ClRoot;
        const r36ClBody = makeEl('body', {}, [r36ClHost]);
        const r36ClDoc = { firstElementChild: r36ClBody, documentElement: r36ClBody, body: r36ClBody, styleSheets: [], getElementById: () => null };
        r36ClBody.getRootNode = () => r36ClDoc;
        r36ClHost.getRootNode = () => r36ClDoc;
        const r36ClSb = vm.createContext({
          globalThis: null, document: r36ClDoc, location: { href: 'http://localhost:3000/', origin: 'http://localhost:3000' },
          getComputedStyle: () => ({ content: 'none' }),
          chrome: { dom: { openOrClosedShadowRoot: (el) => (el === r36ClHost ? r36ClRoot : null) } },
          MutationObserver: MockMutationObserver, setTimeout: unrefTimer, clearTimeout, RegExp, Map, Set, Array, String, Number, Boolean, Math, Date,
        });
        r36ClSb.globalThis = r36ClSb;
        assert.equal(vm.runInContext(`(${closedArmSrc})("r36cl", "http://localhost:3000", ${JSON.stringify(secretPattern)}, 5000, 64, 5000)`, r36ClSb).closedTainted, false, 'closed-root @media static "(required)" on Postal code stays untainted (Round 36 P2-3)');
        vm.runInContext(`(${closedFinSrc})("r36cl", 5000)`, r36ClSb);

        // P2-4: Single node with >200,000 `relatedNodes` aborts inside `collectAxValueRefs` before `DOM.resolveNode`!
        let r36ResolveCalled = false;
        const prevResolveR36 = answers['DOM.resolveNode'];
        answers['DOM.resolveNode'] = (p) => { r36ResolveCalled = true; return prevResolveR36(p); };
        const hugeRefs = Array.from({ length: 200_005 }, (_, idx) => ({ backendDOMNodeId: idx + 1 }));
        answers['Accessibility.getFullAXTree'] = () => ({
          nodes: [
            { nodeId: '1', role: { value: 'RootWebArea' }, name: { value: 'BigRefs' }, childIds: ['2'] },
            { nodeId: '2', role: { value: 'textbox' }, name: { value: 'Password', relatedNodes: hugeRefs }, backendDOMNodeId: 999, childIds: [] },
          ],
        });
        const r36HugeRefsRes = await ops.hear({ what: 'tree' });
        answers['DOM.resolveNode'] = prevResolveR36;
        answers['Accessibility.getFullAXTree'] = prevAxR35;
        assert.deepEqual(r36HugeRefsRes.value.nodes, [], 'oversized AX reference edges (>200,000) fail closed (Round 36 P2-4)');
        assert.equal(r36ResolveCalled, false, 'oversized AX reference edges abort before DOM.resolveNode preprocessing (Round 36 P2-4)');

        // Round 37 regressions:
        // P1-1: Punctuated & spaced credential acronyms (`C.V.V.`, `C.V.C.`, `C.S.C.`, `C-V-V`, `P.I.N.`, `O.T.P.`, `S.S.N.`) across attribute, native label, and `aria-labelledby` redact while `U.S. Postal code` stays readable.
        // P2-3: Unused `@keyframes` declaration with `visibility` does NOT taint static `label.req::after { content: " *"; }` on Postal code, while an element actually applying an unsafe animation STILL redacts.
        // P2-4: Ordinary fields with routine help text (`Promo code` + `Valid through December 31`, `Postal code` + `Enter the six digit code`, `Card title` + `Expiration date for this task`) stay readable while explicit card-expiry / OTP / verification-code descriptions still redact.
        const r37CvvAttr = makeEl('input', { type: 'text', 'aria-label': 'C.V.V.' });
        const r37CvcLbl = makeEl('label', { for: 'in-r37-cvc' }, [makeText('C.V.C.')]);
        const r37CvcIn = makeEl('input', { type: 'text', id: 'in-r37-cvc' });
        r37CvcIn.labels = [r37CvcLbl];
        const r37CscRef = makeEl('span', { id: 'lbl-r37-csc' }, [makeText('C.S.C.')]);
        const r37CscIn = makeEl('input', { type: 'text', 'aria-labelledby': 'lbl-r37-csc' });
        const r37DashCvv = makeEl('input', { type: 'text', 'aria-label': 'C-V-V' });
        const r37PinDots = makeEl('input', { type: 'text', 'aria-label': 'P.I.N.' });
        const r37OtpDots = makeEl('input', { type: 'text', 'aria-label': 'O.T.P.' });
        const r37UsZip = makeEl('input', { type: 'text', 'aria-label': 'U.S. Postal code' });
        const r37ReqLbl = makeEl('label', { class: 'req37', for: 'in-r37-req' }, [makeText('Postal code')]);
        const r37ReqIn = makeEl('input', { type: 'text', id: 'in-r37-req' });
        r37ReqIn.labels = [r37ReqLbl];
        const r37AnimLbl = makeEl('label', { class: 'anim37', for: 'in-r37-anim' }, [makeText('City')]);
        const r37AnimIn = makeEl('input', { type: 'text', id: 'in-r37-anim' });
        r37AnimIn.labels = [r37AnimLbl];
        const r37PromoValid = makeEl('input', { type: 'text', 'aria-label': 'Promo code', 'aria-description': 'Valid through December 31' });
        const r37ZipSix = makeEl('input', { type: 'text', 'aria-label': 'Postal code', 'aria-description': 'Enter the six digit code' });
        const r37CardTaskExp = makeEl('input', { type: 'text', 'aria-label': 'Card title', 'aria-description': 'Expiration date for this task' });
        const r37ZipCardExp = makeEl('input', { type: 'text', 'aria-label': 'Postal code', 'aria-description': 'Enter your card expiration date' });
        const r37ZipSixOtp = makeEl('input', { type: 'text', 'aria-label': 'Postal code', 'aria-description': 'Enter the six digit OTP' });
        const r37Sheet = {
          cssRules: [
            { type: 7, name: 'unusedFade37', cssRules: [{ style: ['visibility'] }] },
            { type: 7, name: 'swap37', cssRules: [{ style: ['content'] }] },
            { type: 1, selectorText: 'label.req37::after', style: Object.assign(['content'], { getPropertyValue: () => '" *"' }) },
          ],
        };
        const r37Body = makeEl('body', {}, [r37CvvAttr, r37CvcLbl, r37CvcIn, r37CscRef, r37CscIn, r37DashCvv, r37PinDots, r37OtpDots, r37UsZip, r37ReqLbl, r37ReqIn, r37AnimLbl, r37AnimIn, r37PromoValid, r37ZipSix, r37CardTaskExp, r37ZipCardExp, r37ZipSixOtp]);
        const r37Doc = {
          firstElementChild: r37Body, documentElement: r37Body, body: r37Body, styleSheets: [r37Sheet],
          getElementById: (id) => ({ 'in-r37-cvc': r37CvcIn, 'lbl-r37-csc': r37CscRef, 'in-r37-req': r37ReqIn, 'in-r37-anim': r37AnimIn }[id] ?? null),
        };
        for (const n of [r37Body, r37CvvAttr, r37CvcLbl, r37CvcIn, r37CscRef, r37CscIn, r37DashCvv, r37PinDots, r37OtpDots, r37UsZip, r37ReqLbl, r37ReqIn, r37AnimLbl, r37AnimIn, r37PromoValid, r37ZipSix, r37CardTaskExp, r37ZipCardExp, r37ZipSixOtp]) n.getRootNode = () => r37Doc;
        const r37Sb = vm.createContext({
          globalThis: null, document: r37Doc, location: { href: 'http://localhost:3000/', origin: 'http://localhost:3000' },
          getComputedStyle: (el, pseudo) => {
            if (el === r37ReqLbl && pseudo === '::after') return { content: '" *"', animationName: 'none' };
            if (el === r37AnimLbl && pseudo === '::after') return { content: '"Note"', animationName: 'swap37' };
            return { content: 'none', animationName: 'none' };
          },
          MutationObserver: MockMutationObserver, setTimeout: unrefTimer, clearTimeout, RegExp, Map, Set, Array, String, Number, Boolean, Math, Date,
        });
        r37Sb.globalThis = r37Sb;
        assert.equal(vm.runInContext(`(${armSrc})("r37", "http://localhost:3000", ${JSON.stringify(secretPattern)}, (${normSrc}), 5000, 512, 16, 5000)`, r37Sb).armed, true);
        const r37St = r37Sb.__impeccableTreeGuards.get('r37');
        assert.equal(r37St.secret.has(r37CvvAttr), true, 'C.V.V. attribute label redacts (Round 37 P1-1)');
        assert.equal(r37St.secret.has(r37CvcIn), true, 'C.V.C. native label redacts (Round 37 P1-1)');
        assert.equal(r37St.secret.has(r37CscIn), true, 'C.S.C. aria-labelledby redacts (Round 37 P1-1)');
        assert.equal(r37St.secret.has(r37DashCvv), true, 'C-V-V redacts (Round 37 P1-1)');
        assert.equal(r37St.secret.has(r37PinDots), true, 'P.I.N. redacts (Round 37 P1-1)');
        assert.equal(r37St.secret.has(r37OtpDots), true, 'O.T.P. redacts (Round 37 P1-1)');
        assert.equal(r37St.secret.has(r37UsZip), false, 'U.S. Postal code stays readable (Round 37 P1-1)');
        assert.equal(r37St.secret.has(r37ReqIn), false, 'unused @keyframes visibility declaration does not taint Postal code with static * (Round 37 P2-3)');
        assert.equal(r37St.secret.has(r37AnimIn), true, 'label actually applying unsafe @keyframes animation still redacts (Round 37 P2-3)');
        assert.equal(r37St.secret.has(r37PromoValid), false, 'Promo code + Valid through December 31 stays readable (Round 37 P2-4)');
        assert.equal(r37St.secret.has(r37ZipSix), false, 'Postal code + Enter the six digit code stays readable (Round 37 P2-4)');
        assert.equal(r37St.secret.has(r37CardTaskExp), false, 'Card title + Expiration date for this task stays readable (Round 37 P2-4)');
        assert.equal(r37St.secret.has(r37ZipCardExp), true, 'Postal code + card expiration date still redacts (Round 37 P2-4)');
        assert.equal(r37St.secret.has(r37ZipSixOtp), true, 'Postal code + six digit OTP still redacts (Round 37 P2-4)');
        vm.runInContext(`(${sealSrc})("r37")`, r37Sb);

        // P2-2: 100 ordinary inputs + 10 unrelated conditional generated-content rules succeed across arm -> finish -> seal via per-phase caching (distinct work = 1,000, NOT 3,000!).
        let r37MatchCalls = 0;
        const r37ManyInputs = Array.from({ length: 100 }, (_, i) => {
          const inp = makeEl('input', { type: 'text', 'aria-label': `City ${i}` });
          inp.matches = () => { r37MatchCalls++; return false; };
          return inp;
        });
        const r37ManyRules = Array.from({ length: 10 }, (_, i) => ({
          type: 4,
          cssText: `@media (min-width: ${500 + i}px) { .u${i}::after { content: "x"; } }`,
          cssRules: [{ type: 1, selectorText: `.u${i}::after`, style: Object.assign(['content'], { getPropertyValue: () => '"x"' }) }],
        }));
        const r37ManyBody = makeEl('body', {}, r37ManyInputs);
        const r37ManyDoc = { firstElementChild: r37ManyBody, documentElement: r37ManyBody, body: r37ManyBody, styleSheets: [{ cssRules: r37ManyRules }], getElementById: () => null };
        r37ManyBody.getRootNode = () => r37ManyDoc;
        for (const inp of r37ManyInputs) inp.getRootNode = () => r37ManyDoc;
        const r37ManySb = vm.createContext({
          globalThis: null, document: r37ManyDoc, location: { href: 'http://localhost:3000/', origin: 'http://localhost:3000' },
          getComputedStyle: () => ({ content: 'none', animationName: 'none' }),
          MutationObserver: MockMutationObserver, setTimeout: unrefTimer, clearTimeout, RegExp, Map, Set, Array, String, Number, Boolean, Math, Date,
        });
        r37ManySb.globalThis = r37ManySb;
        assert.equal(vm.runInContext(`(${armSrc})("r37many", "http://localhost:3000", ${JSON.stringify(secretPattern)}, (${normSrc}), 5000, 512, 16, 5000)`, r37ManySb).overflow, false, '100 inputs + 10 conditional rules arm without overflow (Round 37 P2-2)');
        assert.equal(r37MatchCalls, 1000, 'per-phase cache eliminates repeated el.matches() calls between isSecretEl and sigOf (Round 37 P2-2)');
        const r37ManyFin = vm.runInContext(`(${finSrc})("r37many", 512)`, r37ManySb);
        assert.equal(r37ManyFin.status, 'empty', '100 inputs + 10 conditional rules finish cleanly with status empty (Round 37 P2-2)');
        const r37ManySeal = vm.runInContext(`(${sealSrc})("r37many")`, r37ManySb);
        assert.equal(r37ManySeal.ok, true, '100 inputs + 10 conditional rules seal cleanly (Round 37 P2-2)');

        // Round 38 regressions:
        // P1-1: "Log-in code", "Log in code", and "Authorization code" redact across attribute, native label, and aria-labelledby.
        // P1-2: `:focus-within` and `:focus-visible` strip completely (not to `-within`/`-visible`) and redact even with an overriding neutral `aria-label`.
        // P2-4: Generated secret label on the control itself does not hit TDZ ReferenceError and redacts only that control.
        // P2-5: Oversized generated content (> 128 chars) is rejected before caching/hashing `hashPart`.
        const r38LogInAttr = makeEl('input', { type: 'text', 'aria-label': 'Log-in code' });
        const r38LogInLbl = makeEl('label', { for: 'in-r38-login' }, [makeText('Log in code')]);
        const r38LogInIn = makeEl('input', { type: 'text', id: 'in-r38-login' });
        r38LogInIn.labels = [r38LogInLbl];
        const r38AuthSpan = makeEl('span', { id: 'lbl-r38-auth' }, [makeText('Authorization code')]);
        const r38AuthIn = makeEl('input', { type: 'text', 'aria-labelledby': 'lbl-r38-auth' });
        const r38FwLbl = makeEl('label', { class: 'fw38', for: 'in-r38-fw' }, [makeText('Entry')]);
        const r38FwIn = makeEl('input', { type: 'text', id: 'in-r38-fw', 'aria-label': 'Entry' });
        r38FwIn.labels = [r38FwLbl];
        r38FwLbl.matches = (sel) => sel === 'label.fw38';
        const r38FvLbl = makeEl('label', { class: 'fv38', for: 'in-r38-fv' }, [makeText('Entry')]);
        const r38FvIn = makeEl('input', { type: 'text', id: 'in-r38-fv', 'aria-label': 'Entry' });
        r38FvIn.labels = [r38FvLbl];
        r38FvLbl.matches = (sel) => sel === 'label.fv38';
        const r38SelfGen = makeEl('div', { role: 'textbox', contenteditable: 'true' });
        const r38BigGenLbl = makeEl('label', { for: 'in-r38-big' }, [makeText('Note')]);
        const r38BigGenIn = makeEl('input', { type: 'text', id: 'in-r38-big' });
        r38BigGenIn.labels = [r38BigGenLbl];
        const r38OkCity = makeEl('input', { type: 'text', 'aria-label': 'City' });
        const r38Sheet = {
          cssRules: [
            { type: 1, selectorText: 'label.fw38:focus-within::after', style: Object.assign(['content'], { getPropertyValue: () => '"Verification code"' }) },
            { type: 1, selectorText: 'label.fv38:focus-visible::after', style: Object.assign(['content'], { getPropertyValue: () => '"PIN"' }) },
          ],
        };
        const r38Body = makeEl('body', {}, [r38LogInAttr, r38LogInLbl, r38LogInIn, r38AuthSpan, r38AuthIn, r38FwLbl, r38FwIn, r38FvLbl, r38FvIn, r38SelfGen, r38BigGenLbl, r38BigGenIn, r38OkCity]);
        const r38Doc = {
          firstElementChild: r38Body, documentElement: r38Body, body: r38Body, styleSheets: [r38Sheet],
          getElementById: (id) => ({ 'in-r38-login': r38LogInIn, 'lbl-r38-auth': r38AuthSpan, 'in-r38-fw': r38FwIn, 'in-r38-fv': r38FvIn, 'in-r38-big': r38BigGenIn }[id] ?? null),
        };
        for (const n of [r38Body, r38LogInAttr, r38LogInLbl, r38LogInIn, r38AuthSpan, r38AuthIn, r38FwLbl, r38FwIn, r38FvLbl, r38FvIn, r38SelfGen, r38BigGenLbl, r38BigGenIn, r38OkCity]) n.getRootNode = () => r38Doc;
        const r38Sb = vm.createContext({
          globalThis: null, document: r38Doc, location: { href: 'http://localhost:3000/', origin: 'http://localhost:3000' },
          getComputedStyle: (el, pseudo) => {
            if (el === r38SelfGen && pseudo === '::after') return { content: '"Password"', animationName: 'none' };
            if (el === r38BigGenLbl && pseudo === '::after') return { content: `"${'X'.repeat(200)}"`, animationName: 'none' };
            return { content: 'none', animationName: 'none' };
          },
          MutationObserver: MockMutationObserver, setTimeout: unrefTimer, clearTimeout, RegExp, Map, Set, Array, String, Number, Boolean, Math, Date,
        });
        r38Sb.globalThis = r38Sb;
        const r38Arm = vm.runInContext(`(${armSrc})("r38", "http://localhost:3000", ${JSON.stringify(secretPattern)}, (${normSrc}), 5000, 512, 16, 5000)`, r38Sb);
        assert.equal(r38Arm.armed, true, 'self-pseudo secret control does not throw TDZ ReferenceError during arm (Round 38 P2-4)');
        assert.equal(r38Arm.overflow, false);
        const r38St = r38Sb.__impeccableTreeGuards.get('r38');
        assert.equal(r38St.secret.has(r38LogInAttr), true, 'Log-in code redacts (Round 38 P1-1)');
        assert.equal(r38St.secret.has(r38LogInIn), true, 'Log in code native label redacts (Round 38 P1-1)');
        assert.equal(r38St.secret.has(r38AuthIn), true, 'Authorization code aria-labelledby redacts (Round 38 P1-1)');
        assert.equal(r38St.secret.has(r38FwIn), true, ':focus-within::after strips cleanly to label.fw38 and redacts even with neutral aria-label (Round 38 P1-2)');
        assert.equal(r38St.secret.has(r38FvIn), true, ':focus-visible::after strips cleanly to label.fv38 and redacts even with neutral aria-label (Round 38 P1-2)');
        assert.equal(r38St.secret.has(r38SelfGen), true, 'control with own ::after Password redacts cleanly (Round 38 P2-4)');
        assert.equal(r38St.secret.has(r38OkCity), false, 'sibling City input stays readable (Round 38 P2-4)');
        assert.equal(r38St.secret.has(r38BigGenIn), true, 'oversized generated label redacts control (Round 38 P2-5)');
        assert.equal(r38St.genContentCache.get(r38BigGenLbl)?.hashPart, '', 'oversized generated content is NOT retained in genContentCache.hashPart (Round 38 P2-5)');
        vm.runInContext(`(${sealSrc})("r38")`, r38Sb);

        // P1-3: Opaque stylesheet (cross-origin SecurityError or >5,000 rules) fails closed on text fields inside that root even when `content` is currently `none`!
        const r38OpIn = makeEl('input', { type: 'text', 'aria-label': 'Entry' });
        const r38OpBody = makeEl('body', {}, [r38OpIn]);
        const r38OpDoc = {
          firstElementChild: r38OpBody, documentElement: r38OpBody, body: r38OpBody,
          styleSheets: [{ get cssRules() { throw new Error('SecurityError'); } }],
          getElementById: () => null,
        };
        r38OpBody.getRootNode = () => r38OpDoc;
        r38OpIn.getRootNode = () => r38OpDoc;
        const r38OpSb = vm.createContext({
          globalThis: null, document: r38OpDoc, location: { href: 'http://localhost:3000/', origin: 'http://localhost:3000' },
          getComputedStyle: () => ({ content: 'none', animationName: 'none' }),
          MutationObserver: MockMutationObserver, setTimeout: unrefTimer, clearTimeout, RegExp, Map, Set, Array, String, Number, Boolean, Math, Date,
        });
        r38OpSb.globalThis = r38OpSb;
        assert.equal(vm.runInContext(`(${armSrc})("r38op", "http://localhost:3000", ${JSON.stringify(secretPattern)}, (${normSrc}), 5000, 512, 16, 5000)`, r38OpSb).armed, true);
        assert.equal(r38OpSb.__impeccableTreeGuards.get('r38op').secret.has(r38OpIn), true, 'opaque root stylesheet withholds text control even when content is currently none (Round 38 P1-3)');
        vm.runInContext(`(${sealSrc})("r38op")`, r38OpSb);

        // Round 39 regressions:
        // P1-1: "Number" inside "Card" / "Card details" fieldset and "Digit 1" inside "Verification" group redact in BOTH DOM guard and full hearTree AX path, while "Postal code", "Promo code", and "Card title" stay readable!
        // P2-2 / Round 41 P1-3: Verified-clean cross-origin `<link>` bound strictly by DOM `ownerNode` identity (`registerCleanSheetOwnersInWorld`) and readable `@import` do NOT redact ordinary fields.
        // P2-4: `CSSLayerBlockRule` detection NEVER reads `rule.cssText` (verified via getter trap!).
        const regOwnersSrc = extractFn('registerCleanSheetOwnersInWorld');
        const r39CardLegend = makeEl('legend', {}, [makeText('Card')]);
        const r39CardNumIn = makeEl('input', { type: 'text', 'aria-label': 'Number' });
        const r39CardZipIn = makeEl('input', { type: 'text', 'aria-label': 'Postal code' });
        const r39CardFs = makeEl('fieldset', {}, [r39CardLegend, r39CardNumIn, r39CardZipIn]);
        const r39DetLegend = makeEl('legend', {}, [makeText('Card details')]);
        const r39DetNumIn = makeEl('input', { type: 'text', 'aria-label': 'Number' });
        const r39DetFs = makeEl('fieldset', {}, [r39DetLegend, r39DetNumIn]);
        const r39VerDigit = makeEl('input', { type: 'text', 'aria-label': 'Digit 1' });
        const r39VerGrp = makeEl('div', { role: 'group', 'aria-label': 'Verification' }, [r39VerDigit]);
        const r39CardTitle = makeEl('input', { type: 'text', 'aria-label': 'Card title' });
        const r39Promo = makeEl('input', { type: 'text', 'aria-label': 'Promo code' });
        const r39Link = makeEl('link', { rel: 'stylesheet', href: 'https://cdn.example.com/fonts.css' });
        let r39CssTextRead = false;
        class CSSLayerBlockRule {
          constructor(cssRules) { this.type = 0; this.cssRules = cssRules; }
          get cssText() { r39CssTextRead = true; throw new Error('must not serialize layer cssText'); }
        }
        const r39ImportedSheet = { cssRules: [{ type: 1, selectorText: '.imp39', style: Object.assign(['color'], { getPropertyValue: () => 'blue' }) }] };
        const r39LayerRule = new CSSLayerBlockRule([{ type: 1, selectorText: 'label.ok39::after', style: Object.assign(['content'], { getPropertyValue: () => '" *"' }) }]);
        const r39SameSheet = { cssRules: [{ type: 3, styleSheet: r39ImportedSheet }, r39LayerRule] };
        const r39CdnSheet = { href: 'https://cdn.example.com/fonts.css', ownerNode: r39Link, get cssRules() { throw new Error('SecurityError'); } };
        r39Link.sheet = r39CdnSheet;
        const r39Body = makeEl('body', {}, [r39Link, r39CardFs, r39DetFs, r39VerGrp, r39CardTitle, r39Promo]);
        const r39Doc = {
          firstElementChild: r39Body, documentElement: r39Body, body: r39Body,
          styleSheets: [r39SameSheet, r39CdnSheet],
          getElementById: () => null,
        };
        r39Link.ownerDocument = r39Doc;
        for (const n of [r39Body, r39Link, r39CardFs, r39CardLegend, r39CardNumIn, r39CardZipIn, r39DetFs, r39DetLegend, r39DetNumIn, r39VerGrp, r39VerDigit, r39CardTitle, r39Promo]) n.getRootNode = () => r39Doc;
        const r39Sb = vm.createContext({
          globalThis: null, document: r39Doc, location: { href: 'http://localhost:3000/', origin: 'http://localhost:3000' },
          CSSLayerBlockRule,
          r39Link,
          getComputedStyle: () => ({ content: 'none', animationName: 'none' }),
          MutationObserver: MockMutationObserver, setTimeout: unrefTimer, clearTimeout, RegExp, Map, Set, Array, String, Number, Boolean, Math, Date,
        });
        r39Sb.globalThis = r39Sb;
        assert.equal(vm.runInContext(`(${regOwnersSrc}).call(r39Link, "r39")`, r39Sb), 1);
        assert.equal(vm.runInContext(`(${armSrc})("r39", "http://localhost:3000", ${JSON.stringify(secretPattern)}, (${normSrc}), 5000, 512, 16, 5000)`, r39Sb).armed, true);
        const r39St = r39Sb.__impeccableTreeGuards.get('r39');
        assert.equal(r39CssTextRead, false, 'CSSLayerBlockRule check never serializes rule.cssText (Round 39 P2-4)');
        assert.equal(r39St.opaqueRoots.has(r39Doc), false, 'verified-clean CDN stylesheet bound by exact ownerNode + readable @import do not mark document opaque (Round 41 P1-3)');
        assert.equal(r39St.cssMayCrossElements, true, 'verified external stylesheet conservatively keeps cssMayCrossElements=true (Round 41 P1-2)');
        assert.equal(r39St.secret.has(r39CardNumIn), true, '"Number" inside "Card" fieldset redacts (Round 39 P1-1)');
        assert.equal(r39St.secret.has(r39DetNumIn), true, '"Number" inside "Card details" fieldset redacts (Round 39 P1-1)');
        assert.equal(r39St.secret.has(r39VerDigit), true, '"Digit 1" inside "Verification" group redacts (Round 39 P1-1)');
        assert.equal(r39St.secret.has(r39CardZipIn), false, '"Postal code" inside "Card" fieldset stays readable (Round 39 P1-1)');
        assert.equal(r39St.secret.has(r39CardTitle), false, '"Card title" stays readable even with verified-clean CDN stylesheet (Round 39 P1-1, P2-2)');
        assert.equal(r39St.secret.has(r39Promo), false, '"Promo code" stays readable even with verified-clean CDN stylesheet (Round 39 P1-1, P2-2)');
        vm.runInContext(`(${sealSrc})("r39")`, r39Sb);

        // Round 41 regressions:
        // P1-1: Embedded value-bearing controls inside labels redact dependent fields in BOTH open and closed guards, while wrapped subject (`cur === el`) and hidden inputs stay readable.
        // P1-3: A second cross-origin `<link>` sharing the exact same URL as a verified `<link>` is NOT exempted (identity is strictly by DOM `ownerNode` + `owner.sheet === sheet`).
        // P2-4: Fragmented label with `> maxNodes` text nodes and `> 64` labels overflow/truncate before allocating oversized stacks.
        // P2-5: Routine format hints ("Postal code (5 digits)", "Promo code (optional, 6 characters)") inside "Card" stay readable, while "Postal code 4242", "6 digits", "Postal code (6-digit code)", and "Verification code (6 digits)" redact.
        const r41EmbOther = makeEl('input', { type: 'text', value: 'verification' });
        const r41EmbLbl = makeEl('label', { for: 'r41-target' }, [makeText('Enter '), r41EmbOther, makeText(' code')]);
        const r41EmbTarget = makeEl('input', { type: 'text', id: 'r41-target' });
        r41EmbTarget.labels = [r41EmbLbl];
        const r41WrapIn = makeEl('input', { type: 'text', id: 'r41-wrap' });
        const r41WrapLbl = makeEl('label', {}, [makeText('Postal code '), r41WrapIn]);
        r41WrapIn.labels = [r41WrapLbl];
        const r41HiddenIn = makeEl('input', { type: 'hidden', name: 'opt', value: '0' });
        const r41ChkIn = makeEl('input', { type: 'checkbox', name: 'opt' });
        const r41ChkLbl = makeEl('label', {}, [r41HiddenIn, r41ChkIn, makeText(' Remember me')]);
        r41ChkIn.labels = [r41ChkLbl];
        const r41CardLeg = makeEl('legend', {}, [makeText('Card')]);
        const r41ZipFmt = makeEl('input', { type: 'text', 'aria-label': 'Postal code (5 digits)' });
        const r41PromoFmt = makeEl('input', { type: 'text', 'aria-label': 'Promo code (optional, 6 characters)' });
        const r41Zip4242 = makeEl('input', { type: 'text', 'aria-label': 'Postal code 4242' });
        const r41SixOnly = makeEl('input', { type: 'text', 'aria-label': '6 digits' });
        const r41SixCode = makeEl('input', { type: 'text', 'aria-label': 'Postal code (6-digit code)' });
        const r41VerFmt = makeEl('input', { type: 'text', 'aria-label': 'Verification code (6 digits)' });
        const r41CardFs = makeEl('fieldset', {}, [r41CardLeg, r41ZipFmt, r41PromoFmt, r41Zip4242, r41SixOnly, r41SixCode, r41VerFmt]);
        const r41ManyLblIn = makeEl('input', { type: 'text', id: 'r41-many' });
        r41ManyLblIn.labels = Array.from({ length: 70 }, () => makeEl('label', {}, [makeText('Postal code')]));
        const r41Body = makeEl('body', {}, [r41EmbLbl, r41EmbTarget, r41WrapLbl, r41ChkLbl, r41CardFs, r41ManyLblIn]);
        const r41Doc = {
          firstElementChild: r41Body, documentElement: r41Body, body: r41Body,
          styleSheets: [],
          getElementById: (id) => (id === 'r41-target' ? r41EmbTarget : null),
        };
        for (const n of [r41Body, r41EmbLbl, r41EmbOther, r41EmbTarget, r41WrapLbl, r41WrapIn, r41ChkLbl, r41HiddenIn, r41ChkIn, r41CardFs, r41CardLeg, r41ZipFmt, r41PromoFmt, r41Zip4242, r41SixOnly, r41SixCode, r41VerFmt, r41ManyLblIn]) {
          n.getRootNode = () => r41Doc;
        }
        const r41Sb = vm.createContext({
          globalThis: null, document: r41Doc, location: { href: 'http://localhost:3000/', origin: 'http://localhost:3000' },
          getComputedStyle: () => ({ content: 'none', animationName: 'none' }),
          MutationObserver: MockMutationObserver, setTimeout: unrefTimer, clearTimeout, RegExp, Map, Set, Array, String, Number, Boolean, Math, Date,
        });
        r41Sb.globalThis = r41Sb;
        assert.equal(vm.runInContext(`(${armSrc})("r41", "http://localhost:3000", ${JSON.stringify(secretPattern)}, (${normSrc}), 5000, 512, 16, 5000)`, r41Sb).armed, true);
        const r41St = r41Sb.__impeccableTreeGuards.get('r41');
        assert.equal(r41St.secret.has(r41EmbTarget), true, 'embedded value-bearing input inside label redacts dependent field (Round 41 P1-1)');
        assert.equal(r41St.secret.has(r41WrapIn), false, 'subject control wrapped inside its own ordinary label stays readable (Round 41 P1-1)');
        assert.equal(r41St.secret.has(r41ChkIn), false, 'hidden input paired with checkbox inside ordinary label stays readable (Round 41 P1-1)');
        assert.equal(r41St.secret.has(r41ZipFmt), false, '"Postal code (5 digits)" inside "Card" stays readable (Round 41 P2-5)');
        assert.equal(r41St.secret.has(r41PromoFmt), false, '"Promo code (optional, 6 characters)" inside "Card" stays readable (Round 41 P2-5)');
        assert.equal(r41St.secret.has(r41Zip4242), true, '"Postal code 4242" inside "Card" redacts (Round 41 P2-5)');
        assert.equal(r41St.secret.has(r41SixOnly), true, '"6 digits" inside "Card" redacts (Round 41 P2-5)');
        assert.equal(r41St.secret.has(r41SixCode), true, '"Postal code (6-digit code)" redacts (Round 41 P2-5)');
        assert.equal(r41St.secret.has(r41VerFmt), true, '"Verification code (6 digits)" redacts (Round 41 P2-5)');
        assert.equal(r41St.secret.has(r41ManyLblIn), true, 'control with >64 native labels truncates & redacts (Round 41 P2-4)');
        vm.runInContext(`(${sealSrc})("r41")`, r41Sb);

        // Round 41 P1-1 in closed-root guard: embedded value-bearing input inside a closed-shadow label taints the guard!
        const r41ClosedHost = makeEl('x-r41-closed', {});
        const r41ClosedEmb = makeEl('input', { type: 'text', value: 'OTP' });
        const r41ClosedLbl = makeEl('label', { for: 'r41-cf' }, [makeText('Enter '), r41ClosedEmb]);
        const r41ClosedTarget = makeEl('input', { type: 'text', id: 'r41-cf' });
        r41ClosedTarget.labels = [r41ClosedLbl];
        const r41ClosedRoot = {
          nodeType: 11, host: r41ClosedHost, firstElementChild: r41ClosedLbl, childNodes: [r41ClosedLbl, r41ClosedTarget],
          getElementById: (id) => (id === 'r41-cf' ? r41ClosedTarget : null),
        };
        r41ClosedLbl.nextElementSibling = r41ClosedTarget;
        for (const n of [r41ClosedLbl, r41ClosedEmb, r41ClosedTarget]) { n.parentNode = r41ClosedRoot; n.getRootNode = () => r41ClosedRoot; }
        const r41ClosedBody = makeEl('body', {}, [r41ClosedHost]);
        const r41ClosedDoc = { nodeType: 9, firstElementChild: r41ClosedBody, documentElement: r41ClosedBody, body: r41ClosedBody, getElementById: () => null };
        r41ClosedBody.getRootNode = () => r41ClosedDoc;
        r41ClosedHost.getRootNode = () => r41ClosedDoc;
        const r41ClosedSb = vm.createContext({
          globalThis: null, document: r41ClosedDoc, location: { href: 'http://localhost:3000/', origin: 'http://localhost:3000' },
          MutationObserver: MockMutationObserver,
          chrome: { dom: { openOrClosedShadowRoot: (el) => (el === r41ClosedHost ? r41ClosedRoot : null) } },
          setTimeout: unrefTimer, clearTimeout, RegExp, Map, Set, Array, String, Number, Boolean, Math, Date,
        });
        r41ClosedSb.globalThis = r41ClosedSb;
        const r41ClosedRes = vm.runInContext(`(${closedArmSrc})("r41c", "http://localhost:3000", ${JSON.stringify(secretPattern)}, 5000, 16, 5000)`, r41ClosedSb);
        assert.equal(r41ClosedRes.closedTainted, true, 'closed-root guard taints when a label embeds another value-bearing control (Round 41 P1-1)');
        vm.runInContext(`(${cancelClosedSrc})("r41c")`, r41ClosedSb);

        // Round 41 P1-3: Same URL on a second unverified `<link>` stays opaque (cannot piggyback on verified link's URL!).
        const r41LinkOk = makeEl('link', { rel: 'stylesheet', href: 'https://cdn.example.com/shared.css' });
        const r41LinkEvil = makeEl('link', { rel: 'stylesheet', href: 'https://cdn.example.com/shared.css' });
        const r41SheetOk = { href: 'https://cdn.example.com/shared.css', ownerNode: r41LinkOk, get cssRules() { throw new Error('SecurityError'); } };
        const r41SheetEvil = { href: 'https://cdn.example.com/shared.css', ownerNode: r41LinkEvil, get cssRules() { throw new Error('SecurityError'); } };
        r41LinkOk.sheet = r41SheetOk;
        r41LinkEvil.sheet = r41SheetEvil;
        const r41IdBody = makeEl('body', {}, [r41LinkOk, r41LinkEvil, makeEl('input', { type: 'text', 'aria-label': 'City' })]);
        const r41IdDoc = { firstElementChild: r41IdBody, documentElement: r41IdBody, body: r41IdBody, styleSheets: [r41SheetOk, r41SheetEvil], getElementById: () => null };
        r41LinkOk.ownerDocument = r41IdDoc;
        r41LinkEvil.ownerDocument = r41IdDoc;
        for (const n of [r41IdBody, r41LinkOk, r41LinkEvil, r41IdBody.childNodes[2]]) n.getRootNode = () => r41IdDoc;
        const r41IdSb = vm.createContext({
          globalThis: null, document: r41IdDoc, location: { href: 'http://localhost:3000/', origin: 'http://localhost:3000' },
          r41LinkOk,
          getComputedStyle: () => ({ content: 'none', animationName: 'none' }),
          MutationObserver: MockMutationObserver, setTimeout: unrefTimer, clearTimeout, RegExp, Map, Set, Array, String, Number, Boolean, Math, Date,
        });
        r41IdSb.globalThis = r41IdSb;
        vm.runInContext(`(${regOwnersSrc}).call(r41LinkOk, "r41id")`, r41IdSb);
        assert.equal(vm.runInContext(`(${armSrc})("r41id", "http://localhost:3000", ${JSON.stringify(secretPattern)}, (${normSrc}), 5000, 512, 16, 5000)`, r41IdSb).armed, true);
        const r41IdSt = r41IdSb.__impeccableTreeGuards.get('r41id');
        assert.equal(r41IdSt.opaqueRoots.has(r41IdDoc), true, 'unverified <link> sharing URL with verified <link> keeps document opaque (Round 41 P1-3)');
        assert.equal(r41IdSt.secret.has(r41IdBody.childNodes[2]), true, 'ordinary field redacts when second same-URL <link> is unverified (Round 41 P1-3)');
        vm.runInContext(`(${sealSrc})("r41id")`, r41IdSb);

        // Round 41 P2-4: Label with >maxNodes fragmented text nodes fails closed via pre-enqueue budget before allocating oversized stack.
        const r41FragTextNodes = Array.from({ length: 120 }, () => makeText('a'));
        const r41FragLbl = makeEl('label', { for: 'r41-frag' }, r41FragTextNodes);
        const r41FragIn = makeEl('input', { type: 'text', id: 'r41-frag' });
        r41FragIn.labels = [r41FragLbl];
        const r41FragBody = makeEl('body', {}, [r41FragLbl, r41FragIn]);
        const r41FragDoc = { firstElementChild: r41FragBody, documentElement: r41FragBody, body: r41FragBody, styleSheets: [], getElementById: () => null };
        for (const n of [r41FragBody, r41FragLbl, r41FragIn]) n.getRootNode = () => r41FragDoc;
        const r41FragSb = vm.createContext({
          globalThis: null, document: r41FragDoc, location: { href: 'http://localhost:3000/', origin: 'http://localhost:3000' },
          getComputedStyle: () => ({ content: 'none', animationName: 'none' }),
          MutationObserver: MockMutationObserver, setTimeout: unrefTimer, clearTimeout, RegExp, Map, Set, Array, String, Number, Boolean, Math, Date,
        });
        r41FragSb.globalThis = r41FragSb;
        const r41FragRes = vm.runInContext(`(${armSrc})("r41frag", "http://localhost:3000", ${JSON.stringify(secretPattern)}, (${normSrc}), 50, 512, 16, 5000)`, r41FragSb);
        assert.equal(r41FragRes.overflow, true, 'fragmented label exceeding maxNodes overflows before enqueueing children (Round 41 P2-4)');

        // Round 41 P1-2 & P1-3 through full `hearTree` CDP verification:
        // Escaped `\63 ontent:`, `@\69 mport`, `hasSourceURL: true`, and duplicate `ownerNode` NEVER pass verification; only clean regular external `<link>` with unique `ownerNode` is resolved!
        const prevCssEnableR41 = answers['CSS.enable'];
        const prevCssTextR41 = answers['CSS.getStyleSheetText'];
        const prevResolveR41 = answers['DOM.resolveNode'];
        const r41ResolvedOwners = [];
        answers['CSS.enable'] = () => {
          fire('CSS.styleSheetAdded', { header: { styleSheetId: 's-esc', frameId: 'main', sourceURL: 'https://cdn.example.com/esc.css', length: 64, origin: 'regular', isInline: false, hasSourceURL: false, ownerNode: 701 } });
          fire('CSS.styleSheetAdded', { header: { styleSheetId: 's-imp', frameId: 'main', sourceURL: 'https://cdn.example.com/imp.css', length: 64, origin: 'regular', isInline: false, hasSourceURL: false, ownerNode: 702 } });
          fire('CSS.styleSheetAdded', { header: { styleSheetId: 's-srcurl', frameId: 'main', sourceURL: 'https://cdn.example.com/clean.css', length: 64, origin: 'regular', isInline: false, hasSourceURL: true, ownerNode: 703 } });
          fire('CSS.styleSheetAdded', { header: { styleSheetId: 's-dup1', frameId: 'main', sourceURL: 'https://cdn.example.com/dup1.css', length: 64, origin: 'regular', isInline: false, hasSourceURL: false, ownerNode: 704 } });
          fire('CSS.styleSheetAdded', { header: { styleSheetId: 's-dup2', frameId: 'main', sourceURL: 'https://cdn.example.com/dup2.css', length: 64, origin: 'regular', isInline: false, hasSourceURL: false, ownerNode: 704 } });
          fire('CSS.styleSheetAdded', { header: { styleSheetId: 's-ok', frameId: 'main', sourceURL: 'https://cdn.example.com/fonts.css', length: 90, origin: 'regular', isInline: false, hasSourceURL: false, ownerNode: 705 } });
          return {};
        };
        answers['CSS.getStyleSheetText'] = ({ styleSheetId }) => {
          if (styleSheetId === 's-esc') return { text: 'label::after { \\63 ontent: "Password"; }' };
          if (styleSheetId === 's-imp') return { text: '@\\69 mport url(https://evil.example/x.css);' };
          if (styleSheetId === 's-srcurl' || styleSheetId === 's-dup1' || styleSheetId === 's-dup2') return { text: 'body { color: #111; }' };
          if (styleSheetId === 's-ok') return { text: '@font-face { font-family: "Inter"; src: url(https://fonts.gstatic.com/i.woff2) format("woff2"); }' };
          return { text: '' };
        };
        answers['DOM.resolveNode'] = (p) => {
          if (typeof p?.objectGroup === 'string' && p.objectGroup.startsWith('impeccable-css-')) r41ResolvedOwners.push(p.backendNodeId);
          return typeof prevResolveR41 === 'function' ? prevResolveR41(p) : { object: { objectId: `o:${p?.backendNodeId}` } };
        };
        await ops.hear({ what: 'tree' });
        answers['CSS.enable'] = prevCssEnableR41;
        answers['CSS.getStyleSheetText'] = prevCssTextR41;
        answers['DOM.resolveNode'] = prevResolveR41;
        assert.deepEqual(r41ResolvedOwners, [705], 'only clean regular external <link> with unique ownerNode and no CSS escapes/hasSourceURL is approved (Round 41 P1-2, P1-3)');

        // Round 42 regressions:
        // P1-1: Cross-boundary `::part(...)` and `::slotted(...)` generated-content rules redact affected controls across tree scopes while unrelated controls stay readable.
        const r42PartHost = makeEl('x-part42', {});
        const r42PartLbl = makeEl('label', { part: 'lbl', for: 'p42' }, [makeText('City')]);
        const r42PartIn = makeEl('input', { type: 'text', id: 'p42' });
        r42PartIn.labels = [r42PartLbl];
        const r42PlainLbl = makeEl('label', { for: 'ok42' }, [makeText('Postal code')]);
        const r42PlainIn = makeEl('input', { type: 'text', id: 'ok42' });
        r42PlainIn.labels = [r42PlainLbl];
        const r42PartSr = {
          nodeType: 11, host: r42PartHost, firstElementChild: r42PartLbl,
          childNodes: [r42PartLbl, r42PartIn, r42PlainLbl, r42PlainIn], styleSheets: [],
          getElementById: (id) => (id === 'p42' ? r42PartIn : id === 'ok42' ? r42PlainIn : null),
        };
        r42PartLbl.nextElementSibling = r42PartIn;
        r42PartIn.nextElementSibling = r42PlainLbl;
        r42PlainLbl.nextElementSibling = r42PlainIn;
        r42PartHost.shadowRoot = r42PartSr;
        for (const n of [r42PartLbl, r42PartIn, r42PlainLbl, r42PlainIn]) { n.parentNode = r42PartSr; n.getRootNode = () => r42PartSr; }
        const r42SlotHost = makeEl('x-slot42', {});
        const r42SlotEl = makeEl('slot', {});
        const r42SlotSr = {
          nodeType: 11, host: r42SlotHost, firstElementChild: r42SlotEl, childNodes: [r42SlotEl],
          styleSheets: [{ cssRules: [{ type: 1, selectorText: ':host(:hover) ::slotted(label)::after', style: Object.assign(['content'], { getPropertyValue: () => '"PIN"' }) }] }],
          getElementById: () => null,
        };
        r42SlotEl.parentNode = r42SlotSr;
        r42SlotEl.getRootNode = () => r42SlotSr;
        r42SlotHost.shadowRoot = r42SlotSr;
        const r42SlottedLbl = makeEl('label', { for: 's42' }, [makeText('City')]);
        r42SlottedLbl.assignedSlot = r42SlotEl;
        const r42SlottedIn = makeEl('input', { type: 'text', id: 's42' });
        r42SlottedIn.labels = [r42SlottedLbl];
        r42SlotHost.childNodes.push(r42SlottedLbl);
        r42SlottedLbl.parentNode = r42SlotHost;
        r42SlotHost.firstElementChild = r42SlottedLbl;
        const r42Body = makeEl('body', {}, [r42PartHost, r42SlotHost, r42SlottedIn]);
        const r42Doc = {
          nodeType: 9, firstElementChild: r42Body, documentElement: r42Body, body: r42Body,
          styleSheets: [{ cssRules: [{ type: 1, selectorText: 'x-part42::part(lbl):hover::after', style: Object.assign(['content'], { getPropertyValue: () => '"PIN"' }) }] }],
          getElementById: (id) => (id === 's42' ? r42SlottedIn : null),
        };
        for (const n of [r42Body, r42PartHost, r42SlotHost, r42SlottedLbl, r42SlottedIn]) n.getRootNode = () => r42Doc;
        const r42Sb = vm.createContext({
          globalThis: null, document: r42Doc, location: { href: 'http://localhost:3000/', origin: 'http://localhost:3000' },
          getComputedStyle: () => ({ content: 'none', animationName: 'none' }),
          MutationObserver: MockMutationObserver, setTimeout: unrefTimer, clearTimeout, RegExp, Map, Set, Array, String, Number, Boolean, Math, Date,
        });
        r42Sb.globalThis = r42Sb;
        assert.equal(vm.runInContext(`(${armSrc})("r42", "http://localhost:3000", ${JSON.stringify(secretPattern)}, (${normSrc}), 5000, 512, 16, 5000)`, r42Sb).armed, true);
        const r42St = r42Sb.__impeccableTreeGuards.get('r42');
        assert.equal(r42St.secret.has(r42PartIn), true, 'shadow control labeled by ::part()-styled label redacts (Round 42 P1-1)');
        assert.equal(r42St.secret.has(r42PlainIn), false, 'ordinary shadow control without part attribute stays readable (Round 42 P1-1)');
        assert.equal(r42St.secret.has(r42SlottedIn), true, 'light-DOM control labeled by ::slotted()-styled label redacts (Round 42 P1-1)');
        vm.runInContext(`(${sealSrc})("r42")`, r42Sb);

        // Round 42 P2-2: External CSS tokenizer approves benign transform-only `@keyframes` while rejecting unsafe/escaped/empty `@keyframes`.
        const prevCssEnableR42 = answers['CSS.enable'];
        const prevCssTextR42 = answers['CSS.getStyleSheetText'];
        const prevResolveR42 = answers['DOM.resolveNode'];
        const r42ResolvedOwners = [];
        answers['CSS.enable'] = () => {
          fire('CSS.styleSheetAdded', { header: { styleSheetId: 's-kf-ok', frameId: 'main', sourceURL: 'https://cdn.example.com/spin.css', length: 100, origin: 'regular', isInline: false, hasSourceURL: false, ownerNode: 801 } });
          fire('CSS.styleSheetAdded', { header: { styleSheetId: 's-kf-bad', frameId: 'main', sourceURL: 'https://cdn.example.com/badkf.css', length: 100, origin: 'regular', isInline: false, hasSourceURL: false, ownerNode: 802 } });
          fire('CSS.styleSheetAdded', { header: { styleSheetId: 's-kf-var', frameId: 'main', sourceURL: 'https://cdn.example.com/varkf.css', length: 100, origin: 'regular', isInline: false, hasSourceURL: false, ownerNode: 803 } });
          fire('CSS.styleSheetAdded', { header: { styleSheetId: 's-kf-empty', frameId: 'main', sourceURL: 'https://cdn.example.com/emptykf.css', length: 100, origin: 'regular', isInline: false, hasSourceURL: false, ownerNode: 804 } });
          return {};
        };
        answers['CSS.getStyleSheetText'] = ({ styleSheetId }) => {
          if (styleSheetId === 's-kf-ok') return { text: '@keyframes spin { from { transform: rotate(0deg); } to { transform: rotate(360deg); } } body { color: #222; }' };
          if (styleSheetId === 's-kf-bad') return { text: '@keyframes hide { from { opacity: 1; } to { \\64 isplay: none; } }' };
          if (styleSheetId === 's-kf-var') return { text: '@keyframes v { to { --lbl: 1; } }' };
          if (styleSheetId === 's-kf-empty') return { text: '@keyframes e { to {} }' };
          return { text: '' };
        };
        answers['DOM.resolveNode'] = (p) => {
          if (typeof p?.objectGroup === 'string' && p.objectGroup.startsWith('impeccable-css-')) r42ResolvedOwners.push(p.backendNodeId);
          return typeof prevResolveR42 === 'function' ? prevResolveR42(p) : { object: { objectId: `o:${p?.backendNodeId}` } };
        };
        await ops.hear({ what: 'tree' });
        answers['CSS.enable'] = prevCssEnableR42;
        answers['CSS.getStyleSheetText'] = prevCssTextR42;
        answers['DOM.resolveNode'] = prevResolveR42;
        assert.deepEqual(r42ResolvedOwners, [801], 'external CSS verifier approves benign transform-only @keyframes and rejects display/var/empty @keyframes (Round 42 P2-2)');

        // Round 42 P2-3 & Round 43 P2-2: Neither `armClosedRootGuard`, `armTreeGuardInWorld`, nor `finishTreeGuardInWorld` reads covered control/label/owns attributes inside an already-marked wrapper, and unrelated controls stay readable through the full arm -> finish -> seal lifecycle!
        let r42CoveredAttrReads = 0;
        const r42CovIn = makeEl('input', { type: 'text', 'aria-labelledby': 'x'.repeat(5000), 'aria-owns': 'z'.repeat(5000) });
        const origCovInGet = r42CovIn.getAttribute.bind(r42CovIn);
        r42CovIn.getAttribute = (k) => { if (k === 'aria-labelledby' || k === 'aria-describedby' || k === 'aria-owns' || k === 'id') r42CoveredAttrReads++; return origCovInGet(k); };
        const r42CovLbl = makeEl('label', { for: 'y'.repeat(5000) }, [makeText('Hidden')]);
        const origCovLblGet = r42CovLbl.getAttribute.bind(r42CovLbl);
        r42CovLbl.getAttribute = (k) => { if (k === 'for' || k === 'aria-owns') r42CoveredAttrReads++; return origCovLblGet(k); };
        const r42MarkedWrap = makeEl('div', { 'data-impeccable-secret-field': '' }, [r42CovLbl, r42CovIn]);
        const r42CityIn = makeEl('input', { type: 'text', 'aria-label': 'City' });
        const r42CovBody = makeEl('body', {}, [r42MarkedWrap, r42CityIn]);
        const r42CovDoc = { nodeType: 9, firstElementChild: r42CovBody, documentElement: r42CovBody, body: r42CovBody, styleSheets: [], getElementById: () => null };
        for (const n of [r42CovBody, r42MarkedWrap, r42CovLbl, r42CovIn, r42CityIn]) n.getRootNode = () => r42CovDoc;
        const r42CovSb = vm.createContext({
          globalThis: null, document: r42CovDoc, location: { href: 'http://localhost:3000/', origin: 'http://localhost:3000' },
          getComputedStyle: () => ({ content: 'none', animationName: 'none' }),
          MutationObserver: MockMutationObserver,
          chrome: { dom: { openOrClosedShadowRoot: () => null } },
          setTimeout: unrefTimer, clearTimeout, RegExp, Map, Set, Array, String, Number, Boolean, Math, Date,
        });
        r42CovSb.globalThis = r42CovSb;
        const r42CovRes = vm.runInContext(`(${closedArmSrc})("r42cov", "http://localhost:3000", ${JSON.stringify(secretPattern)}, 5000, 16, 5000)`, r42CovSb);
        assert.equal(r42CovRes.closedTainted, false, 'oversized reference attrs inside already-marked wrapper do not taint closed-root pre-scan (Round 42 P2-3)');
        const r42CovArm = vm.runInContext(`(${armSrc})("r42cov-open", "http://localhost:3000", ${JSON.stringify(secretPattern)}, (${normSrc}), 5000, 512, 16, 5000)`, r42CovSb);
        assert.equal(r42CovArm.armed, true, 'armTreeGuardInWorld succeeds without reading covered wrapper attrs (Round 43 P2-2)');
        assert.equal(r42CovArm.overflow, false, 'armTreeGuardInWorld does not overflow on covered wrapper attrs (Round 43 P2-2)');
        const r42CovFin = vm.runInContext(`(${finSrc})("r42cov-open", 512)`, r42CovSb);
        assert.equal(r42CovFin.status, 'check', 'finishTreeGuardInWorld completes cleanly without overflowing on covered <label for> / aria-owns (Round 43 P2-2)');
        const r42CovOpenSt = r42CovSb.__impeccableTreeGuards.get('r42cov-open');
        assert.equal(r42CovOpenSt.flagged.has(r42CityIn), false, 'unrelated City input stays unflagged across finishTreeGuardInWorld (Round 43 P2-2)');
        const r42CovSeal = vm.runInContext(`(${sealSrc})("r42cov-open")`, r42CovSb);
        assert.equal(r42CovSeal.ok, true, 'sealTreeGuardInWorld succeeds cleanly (Round 43 P2-2)');
        assert.equal(r42CoveredAttrReads, 0, 'zero covered control/label/owns attribute reads across armClosedRootGuard + armTreeGuardInWorld + finishTreeGuardInWorld (Round 43 P2-2)');
        vm.runInContext(`(${cancelClosedSrc})("r42cov")`, r42CovSb);

        // Round 43 P1-1: Group-label history is discovered & observed across composed shadow boundaries (both slotted control inside shadow `<fieldset>` and shadow control inside light-DOM `<fieldset>`, plus closed-shadow `<fieldset><slot>`).
        const r43SlotHost = makeEl('x-grp43', {});
        let r43SlotCap = 'Verification code';
        const r43SlotLegendText = { nodeType: 3, get nodeValue() { return r43SlotCap; }, get length() { return r43SlotCap.length; }, substringData: (a, b) => r43SlotCap.slice(a, a + b) };
        const r43SlotLegend = makeEl('legend', {}, [r43SlotLegendText]);
        const r43SlotEl = makeEl('slot', {});
        const r43SlotFs = makeEl('fieldset', {}, [r43SlotLegend, r43SlotEl]);
        const r43SlotSr = { nodeType: 11, host: r43SlotHost, firstElementChild: r43SlotFs, childNodes: [r43SlotFs], styleSheets: [], getElementById: () => null };
        r43SlotFs.parentNode = r43SlotSr;
        for (const n of [r43SlotFs, r43SlotLegend, r43SlotLegendText, r43SlotEl]) n.getRootNode = () => r43SlotSr;
        r43SlotHost.shadowRoot = r43SlotSr;
        const r43SlottedDigit = makeEl('input', { type: 'text', 'aria-label': 'Digit 1' });
        r43SlottedDigit.assignedSlot = r43SlotEl;
        r43SlotHost.childNodes.push(r43SlottedDigit);
        r43SlottedDigit.parentNode = r43SlotHost;
        r43SlotHost.firstElementChild = r43SlottedDigit;

        let r43OuterCap = 'Verification code';
        const r43OuterLegendText = { nodeType: 3, get nodeValue() { return r43OuterCap; }, get length() { return r43OuterCap.length; }, substringData: (a, b) => r43OuterCap.slice(a, a + b) };
        const r43OuterLegend = makeEl('legend', {}, [r43OuterLegendText]);
        const r43InnerHost = makeEl('x-in43', {});
        const r43InnerDigit = makeEl('input', { type: 'text', 'aria-label': 'Digit 2' });
        const r43InnerSr = { nodeType: 11, host: r43InnerHost, firstElementChild: r43InnerDigit, childNodes: [r43InnerDigit], styleSheets: [], getElementById: () => null };
        r43InnerDigit.parentNode = r43InnerSr;
        r43InnerDigit.getRootNode = () => r43InnerSr;
        r43InnerHost.shadowRoot = r43InnerSr;
        const r43OuterFs = makeEl('fieldset', {}, [r43OuterLegend, r43InnerHost]);

        const r43Body = makeEl('body', {}, [r43SlotHost, r43OuterFs]);
        const r43Doc = { nodeType: 9, firstElementChild: r43Body, documentElement: r43Body, body: r43Body, styleSheets: [], getElementById: () => null };
        for (const n of [r43Body, r43SlotHost, r43SlottedDigit, r43OuterFs, r43OuterLegend, r43OuterLegendText, r43InnerHost]) n.getRootNode = () => r43Doc;
        const r43Sb = vm.createContext({
          globalThis: null, document: r43Doc, location: { href: 'http://localhost:3000/', origin: 'http://localhost:3000' },
          getComputedStyle: () => ({ content: 'none', animationName: 'none' }),
          MutationObserver: MockMutationObserver, setTimeout: unrefTimer, clearTimeout, RegExp, Map, Set, Array, String, Number, Boolean, Math, Date,
        });
        r43Sb.globalThis = r43Sb;
        assert.equal(vm.runInContext(`(${armSrc})("r43", "http://localhost:3000", ${JSON.stringify(secretPattern)}, (${normSrc}), 5000, 512, 16, 5000)`, r43Sb).armed, true);
        const r43St = r43Sb.__impeccableTreeGuards.get('r43');
        assert.equal(r43St.secret.has(r43SlottedDigit), true, 'slotted control inside shadow <fieldset><legend>Verification code</legend> flags at arm time (Round 43 P1-1)');
        assert.equal(r43St.secret.has(r43InnerDigit), true, 'shadow control inside light-DOM <fieldset><legend>Verification code</legend> flags at arm time (Round 43 P1-1)');
        // Mutate both legends to benign "Notes" before finish: both controls MUST remain flagged!
        r43SlotCap = 'Notes';
        r43OuterCap = 'Notes';
        const r43Fin = vm.runInContext(`(${finSrc})("r43", 512)`, r43Sb);
        assert.equal(r43Fin.status, 'check');
        assert.equal(r43St.flagged.has(r43SlottedDigit), true, 'slotted control stays flagged after shadow legend changes to Notes (Round 43 P1-1)');
        assert.equal(r43St.flagged.has(r43InnerDigit), true, 'shadow control stays flagged after outer legend changes to Notes (Round 43 P1-1)');
        vm.runInContext(`(${sealSrc})("r43")`, r43Sb);

        // Closed shadow root wrapping a slotted light-DOM input inside `<fieldset><legend>Verification code</legend><slot></slot></fieldset>`:
        const r43ClosedHost = makeEl('x-cgrp43', {});
        const r43ClosedDigit = makeEl('input', { type: 'text', 'aria-label': 'Digit 1' });
        const r43ClosedSlot = makeEl('slot', {});
        r43ClosedSlot.assignedNodes = () => [r43ClosedDigit];
        const r43ClosedLeg = makeEl('legend', {}, [makeText('Verification code')]);
        const r43ClosedFs = makeEl('fieldset', {}, [r43ClosedLeg, r43ClosedSlot]);
        const r43ClosedSr = { nodeType: 11, host: r43ClosedHost, firstElementChild: r43ClosedFs, childNodes: [r43ClosedFs], getElementById: () => null };
        r43ClosedFs.parentNode = r43ClosedSr;
        for (const n of [r43ClosedFs, r43ClosedLeg, r43ClosedSlot]) n.getRootNode = () => r43ClosedSr;
        r43ClosedHost.childNodes.push(r43ClosedDigit);
        r43ClosedDigit.parentNode = r43ClosedHost;
        r43ClosedHost.firstElementChild = r43ClosedDigit;
        const r43ClosedBody = makeEl('body', {}, [r43ClosedHost]);
        const r43ClosedDoc = { nodeType: 9, firstElementChild: r43ClosedBody, documentElement: r43ClosedBody, body: r43ClosedBody, getElementById: () => null };
        for (const n of [r43ClosedBody, r43ClosedHost, r43ClosedDigit]) n.getRootNode = () => r43ClosedDoc;
        const r43ClosedSb = vm.createContext({
          globalThis: null, document: r43ClosedDoc, location: { href: 'http://localhost:3000/', origin: 'http://localhost:3000' },
          MutationObserver: MockMutationObserver,
          chrome: { dom: { openOrClosedShadowRoot: (el) => (el === r43ClosedHost ? r43ClosedSr : null) } },
          setTimeout: unrefTimer, clearTimeout, RegExp, Map, Set, Array, String, Number, Boolean, Math, Date,
        });
        r43ClosedSb.globalThis = r43ClosedSb;
        const r43ClosedRes = vm.runInContext(`(${closedArmSrc})("r43c", "http://localhost:3000", ${JSON.stringify(secretPattern)}, 5000, 16, 5000)`, r43ClosedSb);
        assert.equal(r43ClosedRes.closedTainted, true, 'closed shadow <fieldset><legend>Verification code</legend><slot></slot></fieldset> taints when light-DOM control is slotted (Round 43 P1-1)');
        vm.runInContext(`(${cancelClosedSrc})("r43c")`, r43ClosedSb);

        // Full `hearTree` path for Round 39 P1-1 & P2-3 (unrelated frame CSS event does NOT invalidate top document):
        const prevAxR39 = answers['Accessibility.getFullAXTree'];
        answers['Accessibility.getFullAXTree'] = () => {
          // Simulate an unrelated iframe loading a stylesheet mid-read -> must NOT fail top document!
          fire('CSS.styleSheetAdded', { header: { styleSheetId: 's-other', frameId: 'unrelated-child-frame', sourceURL: 'http://localhost:3000/widget.css', length: 50 } });
          return {
            nodes: [
              { nodeId: '1', role: { value: 'RootWebArea' }, name: { value: 'Pay' }, childIds: ['2', '5', '7', '8'] },
              { nodeId: '2', role: { value: 'group' }, name: { value: 'Card' }, backendDOMNodeId: 910, childIds: ['3', '4'] },
              { nodeId: '3', role: { value: 'textbox' }, name: { value: 'Number' }, value: { value: '4242-GRP-CARD' }, backendDOMNodeId: 911, childIds: [] },
              { nodeId: '4', role: { value: 'textbox' }, name: { value: 'Postal code' }, value: { value: '94107-GRP-ZIP' }, backendDOMNodeId: 912, childIds: [] },
              { nodeId: '5', role: { value: 'group' }, name: { value: 'Verification' }, backendDOMNodeId: 913, childIds: ['6'] },
              { nodeId: '6', role: { value: 'textbox' }, name: { value: 'Digit 1' }, value: { value: '7-GRP-VER' }, backendDOMNodeId: 914, childIds: [] },
              { nodeId: '7', role: { value: 'textbox' }, name: { value: 'Card title' }, value: { value: 'TITLE-915-OK' }, backendDOMNodeId: 915, childIds: [] },
              { nodeId: '8', role: { value: 'textbox' }, name: { value: 'Promo code' }, value: { value: 'PROMO-916-OK' }, backendDOMNodeId: 916, childIds: [] },
            ],
          };
        };
        const r39TreeRes = await ops.hear({ what: 'tree' });
        answers['Accessibility.getFullAXTree'] = prevAxR39;
        const r39Json = JSON.stringify(r39TreeRes.value);
        assert.ok(r39TreeRes.value.nodes.length > 0, 'unrelated frame stylesheet addition does not invalidate top document (Round 39 P2-3)');
        assert.doesNotMatch(r39Json, /4242-GRP-CARD|7-GRP-VER/, '"Number" in "Card" group and "Digit 1" in "Verification" group redact in full hearTree (Round 39 P1-1)');
        assert.match(r39Json, /94107-GRP-ZIP/, '"Postal code" in "Card" group stays readable (Round 39 P1-1)');
        assert.match(r39Json, /TITLE-915-OK/, '"Card title" stays readable (Round 39 P1-1)');
        assert.match(r39Json, /PROMO-916-OK/, '"Promo code" stays readable (Round 39 P1-1)');

        // Round 12 P2-3: Shadow-root aria-labelledby does NOT cross shadow boundary to document, and closed-root traversal checks marked ancestors before reading text!
        let docMarkedSecretReads = 0;
        const docDupText = makeText('DOC_MARKED_SECRET', () => { docMarkedSecretReads++; });
        const docDupSpan = makeEl('span', { id: 'dup-lbl' }, [docDupText]);
        const docMarkedWrap = makeEl('div', { 'data-impeccable-secret-field': '' }, [docDupSpan]);
        const shadowHost = makeEl('x-shadow-host', {});
        const closedInput = makeEl('input', { type: 'text', 'aria-labelledby': 'dup-lbl' });
        const closedRoot = {
          nodeType: 11,
          host: shadowHost,
          firstElementChild: closedInput,
          childNodes: [closedInput],
          getElementById: () => null,
        };
        closedInput.parentNode = closedRoot;
        closedInput.getRootNode = () => closedRoot;
        const scopeDoc = {
          nodeType: 9,
          firstElementChild: makeEl('html', {}, [makeEl('body', {}, [docMarkedWrap, shadowHost])]),
          getElementById: (id) => (id === 'dup-lbl' ? docDupSpan : null),
        };
        for (const n of [docDupText, docDupSpan, docMarkedWrap, shadowHost]) n.getRootNode = () => scopeDoc;
        const scopeClosedSb = vm.createContext({
          globalThis: null, document: scopeDoc, location: { href: 'http://localhost:3000/', origin: 'http://localhost:3000' },
          MutationObserver: MockMutationObserver,
          chrome: { dom: { openOrClosedShadowRoot: (el) => (el === shadowHost ? closedRoot : null) } },
          setTimeout: unrefTimer, clearTimeout, RegExp, Map, Set, Array, String, Number, Boolean, Math, Date,
        });
        scopeClosedSb.globalThis = scopeClosedSb;
        const scopeClosedRes = vm.runInContext(`(${closedArmSrc})("c12-scope", "http://localhost:3000", ${JSON.stringify(secretPattern)}, 5000, 64, 5000)`, scopeClosedSb);
        assert.equal(scopeClosedRes.ok, true);
        assert.equal(scopeClosedRes.closedTainted, false, 'unresolved closed-root ID does not cross shadow boundary to document');
        assert.equal(docMarkedSecretReads, 0, 'closed-root label traversal NEVER reads unrelated document marked text (Round 12 P2-3)');
        // Even if a label target IS inside a marked ancestor in the same root, closed-root checks hasMarkedAncestor BEFORE reading its text!
        const scopeClosedSt = scopeClosedSb.__impeccableClosedGuards.get('c12-scope');
        assert.equal(scopeClosedSt.readClosedLabelTargets([docDupSpan], true, false, null), true, 'marked ancestor taints closed-root label target');
        assert.equal(docMarkedSecretReads, 0, 'closed-root checks marked ancestor BEFORE reading text node (Round 12 P2-3)');

        // Round 13 P1-1: benign childList invalidation FIRST, followed by a previously ordinary input gaining autocomplete="cc-number" (or label text changing), MUST set unsafeToRetry and prohibit retries!
        const r13Status = makeEl('div', { id: 'r13-live' }, [makeText('Idle')]);
        const r13Input = makeEl('input', { type: 'text', id: 'r13-plain', 'aria-labelledby': 'r13-lbl' });
        const r13LblText = makeText('Notes');
        const r13Lbl = makeEl('span', { id: 'r13-lbl' }, [r13LblText]);
        const r13TitleInput = makeEl('input', { type: 'text', title: 'Card number' });
        const r13DescInput = makeEl('input', { type: 'text', 'aria-description': 'Verification code' });
        const r13IdlHint = makeEl('span', { id: 'r13-idl-hint' }, [makeText('Security code')]);
        const r13IdlInput = makeEl('input', { type: 'text', 'aria-label': 'Entry' });
        r13IdlInput.ariaDescribedByElements = [r13IdlHint];
        const r13CustomBox = makeEl('x-internals-box', { 'aria-label': 'Entry' });
        const r13CustomCard = makeEl('x-public-card', {});
        const r13Doc = {
          nodeType: 9,
          firstElementChild: makeEl('html', {}, [makeEl('body', {}, [r13Status, r13Lbl, r13Input, r13TitleInput, r13DescInput, r13IdlHint, r13IdlInput, r13CustomBox, r13CustomCard])]),
          getElementById: (id) => (id === 'r13-lbl' ? r13Lbl : id === 'r13-idl-hint' ? r13IdlHint : null),
        };
        for (const n of [r13Status, r13Lbl, r13LblText, r13Input, r13TitleInput, r13DescInput, r13IdlHint, r13IdlInput, r13CustomBox, r13CustomCard]) n.getRootNode = () => r13Doc;
        const r13Sb = vm.createContext({
          globalThis: null, document: r13Doc, location: { href: 'http://localhost:3000/', origin: 'http://localhost:3000' },
          MutationObserver: MockMutationObserver, setTimeout: unrefTimer, clearTimeout, RegExp, Map, Set, Array, String, Number, Boolean, Math, Date,
        });
        r13Sb.globalThis = r13Sb;
        assert.equal(vm.runInContext(`(${armSrc})("r13-p1", "http://localhost:3000", ${JSON.stringify(secretPattern)}, (${normSrc}), 5000, 1000, 64, 5000)`, r13Sb).armed, true);
        const r13St = r13Sb.__impeccableTreeGuards.get('r13-p1');
        // Round 13 P1-3: title and aria-description classified pre-snapshot!
        assert.equal(r13St.secret.has(r13TitleInput), true, 'title="Card number" flagged pre-snapshot (Round 13 P1-3)');
        assert.equal(r13St.secret.has(r13DescInput), true, 'aria-description="Verification code" flagged pre-snapshot (Round 13 P1-3)');
        // Round 13 P1-4: IDL ariaDescribedByElements tracked pre-snapshot; custom text-like element conservatively redacted while non-text custom element stays plain!
        assert.equal(r13St.secret.has(r13IdlInput), true, 'ariaDescribedByElements hint flagged pre-snapshot (Round 13 P1-4)');
        const r13Cls = vm.runInContext(`(${classifySrc})`, r13Sb);
        assert.equal(r13Cls.call(r13CustomBox, 'r13-p1', 'Entry', true, '').secret, true, 'ElementInternals-only custom textbox (no DOM role) conservatively redacted (Round 13 P1-4, Round 14 P2-3)');
        assert.equal(r13Cls.call(r13CustomCard, 'r13-p1', 'Public card', false, '').secret, false, 'non-text custom element stays intact (Round 13 P1-4)');
        // Round 14 P2-3: ordinary custom ARIA textbox with observable DOM attributes is preserved, while ElementInternals-sourced AX description is redacted!
        const r14PostalCustom = makeEl('x-postal-box', { role: 'textbox', 'aria-label': 'Postal code' });
        r14PostalCustom.matches = () => false;
        const r14EiDescCustom = makeEl('x-ei-desc', { role: 'textbox', 'aria-label': 'Entry' });
        r14EiDescCustom.matches = () => false;
        const r14GenLbl = makeEl('label', { for: 'r14-gen-in' }, []);
        const r14GenIn = makeEl('input', { type: 'text', id: 'r14-gen-in', 'aria-label': 'Entry' });
        r14GenIn.labels = [r14GenLbl];
        const r14Doc = {
          nodeType: 9,
          firstElementChild: makeEl('html', {}, [makeEl('body', {}, [r14PostalCustom, r14EiDescCustom, r14GenLbl, r14GenIn])]),
          getElementById: (id) => (id === 'r14-gen-in' ? r14GenIn : null),
        };
        for (const n of [r14PostalCustom, r14EiDescCustom, r14GenLbl, r14GenIn]) n.getRootNode = () => r14Doc;
        const r14Sb = vm.createContext({
          globalThis: null, document: r14Doc, location: { href: 'http://localhost:3000/', origin: 'http://localhost:3000' },
          getComputedStyle: (el, pseudo) => (el === r14GenLbl && pseudo === '::before' ? { content: '"Card number"' } : { content: 'none' }),
          MutationObserver: MockMutationObserver, setTimeout: unrefTimer, clearTimeout, RegExp, Map, Set, Array, String, Number, Boolean, Math, Date,
        });
        r14Sb.globalThis = r14Sb;
        assert.equal(vm.runInContext(`(${armSrc})("r14", "http://localhost:3000", ${JSON.stringify(secretPattern)}, (${normSrc}), 5000, 1000, 64, 5000)`, r14Sb).armed, true);
        const r14St = r14Sb.__impeccableTreeGuards.get('r14');
        const r14Cls = vm.runInContext(`(${classifySrc})`, r14Sb);
        assert.equal(r14Cls.call(r14PostalCustom, 'r14', 'Postal code', true, '').secret, false, 'ordinary custom ARIA textbox with observable DOM attributes is preserved (Round 14 P2-3)');
        assert.equal(r14Cls.call(r14EiDescCustom, 'r14', 'Entry', true, 'Ordinary hint from internals').secret, true, 'custom textbox with unobservable ElementInternals AX description is conservatively redacted (Round 14 P2-3)');
        assert.equal(r14St.secret.has(r14GenIn), true, 'CSS ::before generated native label text flags overridden input pre-snapshot (Round 14 P1-2)');
        // Round 15 P1-2, P1-3, P2-4: Card identification number / Primary account number / CID / PAN, native <input type="date">, and sealTreeGuardInWorld CSSOM ::before revalidation!
        const r15CidIn = makeEl('input', { type: 'text', 'aria-label': 'Card identification number' });
        const r15PanIn = makeEl('input', { type: 'text', 'aria-label': 'Primary account number' });
        const r15ShortCid = makeEl('input', { type: 'text', name: 'cid' });
        const r15ShortPan = makeEl('input', { type: 'text', id: 'pan' });
        const r15PanelIn = makeEl('input', { type: 'text', 'aria-label': 'Panel name' });
        const r15ExpDate = makeEl('input', { type: 'date', 'aria-label': 'Card expiration date' });
        const r15StartDate = makeEl('input', { type: 'date', 'aria-label': 'Start date' });
        const r15CssLbl = makeEl('label', { for: 'r15-css-in' }, [makeText('Note')]);
        const r15CssIn = makeEl('input', { type: 'text', id: 'r15-css-in' });
        r15CssIn.labels = [r15CssLbl];
        const r15Doc = {
          nodeType: 9,
          firstElementChild: makeEl('html', {}, [makeEl('body', {}, [r15CidIn, r15PanIn, r15ShortCid, r15ShortPan, r15PanelIn, r15ExpDate, r15StartDate, r15CssLbl, r15CssIn])]),
          getElementById: (id) => (id === 'r15-css-in' ? r15CssIn : null),
        };
        for (const n of [r15CidIn, r15PanIn, r15ShortCid, r15ShortPan, r15PanelIn, r15ExpDate, r15StartDate, r15CssLbl, r15CssIn]) n.getRootNode = () => r15Doc;
        let r15InjectedBefore = false;
        const r15Sb = vm.createContext({
          globalThis: null, document: r15Doc, location: { href: 'http://localhost:3000/', origin: 'http://localhost:3000' },
          getComputedStyle: (el, pseudo) => (r15InjectedBefore && el === r15CssLbl && pseudo === '::before' ? { content: '"Card number"' } : { content: 'none' }),
          MutationObserver: MockMutationObserver, setTimeout: unrefTimer, clearTimeout, RegExp, Map, Set, Array, String, Number, Boolean, Math, Date,
        });
        r15Sb.globalThis = r15Sb;
        assert.equal(vm.runInContext(`(${armSrc})("r15", "http://localhost:3000", ${JSON.stringify(secretPattern)}, (${normSrc}), 5000, 1000, 64, 5000)`, r15Sb).armed, true);
        const r15St = r15Sb.__impeccableTreeGuards.get('r15');
        assert.equal(r15St.secret.has(r15CidIn), true, 'Card identification number flagged (Round 15 P1-2)');
        assert.equal(r15St.secret.has(r15PanIn), true, 'Primary account number flagged (Round 15 P1-2)');
        assert.equal(r15St.secret.has(r15ShortCid), true, 'CID flagged (Round 15 P1-2)');
        assert.equal(r15St.secret.has(r15ShortPan), true, 'PAN flagged (Round 15 P1-2)');
        assert.equal(r15St.secret.has(r15PanelIn), false, 'Panel name stays ordinary (Round 15 P1-2)');
        assert.equal(r15St.secret.has(r15ExpDate), true, 'native date input labelled Card expiration date flagged (Round 15 P2-4)');
        assert.equal(r15St.secret.has(r15StartDate), false, 'native date input labelled Start date stays ordinary (Round 15 P2-4)');
        assert.equal(r15St.secret.has(r15CssIn), false, 'plain label starts unflagged');
        // Inject CSSOM ::before content AFTER arming and verify sealTreeGuardInWorld catches signature drift with retryable: false!
        r15InjectedBefore = true;
        const r15Seal = vm.runInContext(`(${sealSrc})("r15", false)`, r15Sb);
        assert.equal(r15Seal.ok, false, 'CSSOM generated-label injection before final seal fails closed (Round 15 P1-3)');
        assert.equal(r15Seal.retryable, false, 'CSSOM generated-label drift is non-retryable (Round 15 P1-3)');

        // Round 14 P1-1: continuous observation across retry catches sensitive mutation arriving between benign childList invalidation and rearmTreeGuardInWorld!
        const rearmSrc = extractFn('rearmTreeGuardInWorld');
        assert.equal(vm.runInContext(`(${armSrc})("r14-cont", "http://localhost:3000", ${JSON.stringify(secretPattern)}, (${normSrc}), 5000, 1000, 64, 5000)`, cleanSb).armed, true);
        const contSt = cleanSb.__impeccableTreeGuards.get('r14-cont');
        contSt.onMutation([{ type: 'childList', target: cleanStatus, addedNodes: [makeEl('span', {}, [makeText('Tick')])], removedNodes: [] }]);
        const contFin = vm.runInContext(`(${finSrc})("r14-cont", 1000)`, cleanSb);
        assert.equal(contFin.retryable, true);
        assert.equal(contFin.keptArmed, true, 'retryable invalidation keeps guard armed continuously (Round 14 P1-1)');
        assert.equal(cleanSb.__impeccableTreeGuards.has('r14-cont'), true, 'guard stays live between retry attempts (Round 14 P1-1)');
        // Sensitive mutation arrives during the retry turnaround before rearm!
        contSt.onMutation([{ type: 'attributes', target: cleanStatus, attributeName: 'data-impeccable-secret-field' }]);
        const contRearm = vm.runInContext(`(${rearmSrc})("r14-cont")`, cleanSb);
        assert.equal(contRearm.armed, false, 'sensitive mutation during retry turnaround aborts rearmTreeGuardInWorld (Round 14 P1-1)');
        assert.equal(contRearm.retryable, false);
        // Round 13 P1-1: test on a secret-free doc where benign childList invalidates FIRST, then ordinary input mutates autocomplete="cc-number"!
        const r13CleanDoc = {
          nodeType: 9,
          firstElementChild: makeEl('html', {}, [makeEl('body', {}, [r13Status, r13Lbl, r13Input])]),
          getElementById: (id) => (id === 'r13-lbl' ? r13Lbl : null),
        };
        for (const n of [r13Status, r13Lbl, r13LblText, r13Input]) n.getRootNode = () => r13CleanDoc;
        const r13CleanSb = vm.createContext({
          globalThis: null, document: r13CleanDoc, location: { href: 'http://localhost:3000/', origin: 'http://localhost:3000' },
          MutationObserver: MockMutationObserver, setTimeout: unrefTimer, clearTimeout, RegExp, Map, Set, Array, String, Number, Boolean, Math, Date,
        });
        r13CleanSb.globalThis = r13CleanSb;
        assert.equal(vm.runInContext(`(${armSrc})("r13-seq", "http://localhost:3000", ${JSON.stringify(secretPattern)}, (${normSrc}), 5000, 1000, 64, 5000)`, r13CleanSb).armed, true);
        const r13SeqSt = r13CleanSb.__impeccableTreeGuards.get('r13-seq');
        r13SeqSt.onMutation([
          { type: 'childList', target: r13Status, addedNodes: [makeEl('span', {}, [makeText('Tick')])], removedNodes: [] },
          { type: 'attributes', target: r13Input, attributeName: 'autocomplete' },
        ]);
        const r13SeqFin = vm.runInContext(`(${finSrc})("r13-seq", 1000)`, r13CleanSb);
        assert.equal(r13SeqFin.status, 'failed');
        assert.equal(r13SeqFin.invalidated, true);
        assert.equal(r13SeqFin.retryable, false, 'classification attribute change AFTER benign childList invalidation prohibits retry (Round 13 P1-1)');
        // Same check for label-dependency characterData change AFTER benign childList invalidation!
        assert.equal(vm.runInContext(`(${armSrc})("r13-lblseq", "http://localhost:3000", ${JSON.stringify(secretPattern)}, (${normSrc}), 5000, 1000, 64, 5000)`, r13CleanSb).armed, true);
        const r13LblSeqSt = r13CleanSb.__impeccableTreeGuards.get('r13-lblseq');
        r13LblSeqSt.onMutation([
          { type: 'childList', target: r13Status, addedNodes: [makeEl('span', {}, [makeText('Tick')])], removedNodes: [] },
          { type: 'characterData', target: r13LblText },
        ]);
        const r13LblSeqFin = vm.runInContext(`(${finSrc})("r13-lblseq", 1000)`, r13CleanSb);
        assert.equal(r13LblSeqFin.retryable, false, 'label-dependency text change AFTER benign childList invalidation prohibits retry (Round 13 P1-1)');

        // Round 12 P3-5: timed-out armClosedRootGuard STILL invokes cancelClosedRootGuard in finally AND after late completion!
        const realNowClosed = Date.now;
        let fakeNowClosed = realNowClosed();
        Date.now = () => fakeNowClosed;
        const cancelledClosedTokens = [];
        let resolveLateClosedArm = null;
        let closedTokSeen = null;
        try {
          chrome.scripting.executeScript = ({ func, args: callArgs }) => {
            if (func?.name === 'armClosedRootGuard') {
              closedTokSeen = callArgs[0];
              fakeNowClosed += 6_000;
              return new Promise((r) => { resolveLateClosedArm = r; });
            }
            if (func?.name === 'cancelClosedRootGuard') {
              cancelledClosedTokens.push(callArgs[0]);
              return Promise.resolve([]);
            }
            return Promise.resolve([]);
          };
          const closedTimedOut = await ops.hear({ what: 'tree' });
          assert.deepEqual(closedTimedOut.value, { nodes: [], frames: [], titleRedacted: true, unavailable: true, retryable: false });
          assert.ok(closedTokSeen, 'armClosedRootGuard was started');
          assert.ok(cancelledClosedTokens.includes(closedTokSeen), 'finally cancels attempted closed-root guard token after timeout (Round 12 P3-5)');
          const cancelsBeforeLateClosed = cancelledClosedTokens.length;
          resolveLateClosedArm([{ frameId: 0, documentId: 'd0', result: { ok: true, token: closedTokSeen, docToken: `${closedTokSeen}:0`, excluded: false, closedTainted: false, hasClosedRoots: false } }]);
          await settle(5);
          assert.ok(cancelledClosedTokens.length > cancelsBeforeLateClosed, 'late-resolving armClosedRootGuard triggers follow-up cancellation (Round 12 P3-5)');
        } finally {
          Date.now = realNowClosed;
        }
      }

      // Round 10 P2-4: hearTree retries on transient snapshot invalidation (recovers on attempt 3) and returns `unstable: true` when invalidation persists!
      {
        chrome.webNavigation.frames = [{ frameId: 0, parentFrameId: -1, cdpFrameId: 'main' }];
        chrome.scripting.executeScript = ({ func, args: callArgs }) => {
          if (func?.name === 'armClosedRootGuard') {
            return [{ frameId: 0, documentId: 'd0', result: { ok: true, token: callArgs[0], docToken: `${callArgs[0]}:0`, excluded: false, closedTainted: false, hasClosedRoots: false } }];
          }
          if (func?.name === 'finishClosedRootGuard') {
            return [{ frameId: 0, documentId: 'd0', result: { ok: true, token: callArgs[0], docToken: `${callArgs[0]}:0`, excluded: false, closedTainted: false, hasClosedRoots: false } }];
          }
          return [];
        };
        let finishAttempts = 0;
        let alwaysFailInvalidated = false;
        answers['DOM.resolveNode'] = ({ backendNodeId }) => ({ object: { objectId: `el-${backendNodeId}` } });
        answers['Page.getFrameTree'] = () => ({ frameTree: { frame: { id: 'main', loaderId: 'l1', url: 'http://localhost:3000/' }, childFrames: [] } });
        answers['Page.createIsolatedWorld'] = was['Page.createIsolatedWorld'];
        answers['Accessibility.getFullAXTree'] = () => ({
          nodes: [{ nodeId: '1', role: { value: 'RootWebArea' }, name: { value: 'Dashboard' }, childIds: ['2'] }, text('2', 'Live metrics')],
        });
        answers['Runtime.evaluate'] = (p) => {
          const expr = String(p?.expression ?? '');
          const tok = expr.match(/\)\("([^"]+)"/)?.[1];
          if (expr.includes('verifyClosedGuardInExtWorld') && tok) return { result: { value: { ok: true, docToken: `${tok}:0` } } };
          if (expr.includes('armTreeGuardInWorld') && tok) return { result: { value: { armed: true, token: tok } } };
          if (expr.includes('rearmTreeGuardInWorld') && tok) return { result: { value: { armed: true, token: tok } } };
          if (expr.includes('finishTreeGuardInWorld') && tok) {
            finishAttempts++;
            if (alwaysFailInvalidated || finishAttempts < 3) {
              return { result: { value: { status: 'failed', token: tok, checkAll: false, rootTitleSecret: true, invalidated: true, retryable: true, keptArmed: true } } };
            }
            return { result: { value: { status: 'empty', token: tok, checkAll: false, rootTitleSecret: false } } };
          }
          if (expr.includes('sealTreeGuardInWorld') && tok) {
            if (alwaysFailInvalidated) return { result: { value: { ok: false, token: tok, invalidated: true, retryable: true } } };
            return { result: { value: { ok: true, token: tok } } };
          }
          if (expr.includes('cancelTreeGuardInWorld')) return { result: { value: undefined } };
          return { result: { value: page.seen } };
        };
        const recovered = await ops.hear({ what: 'tree' });
        assert.equal(finishAttempts, 3, 'hearTree retries up to 3 attempts on snapshot invalidation (Round 10 P2-4)');
        assert.equal(recovered.value.nodes.length, 2, 'recovered read returns full AX tree');
        assert.equal(recovered.value.unstable, undefined);

        finishAttempts = 0;
        alwaysFailInvalidated = true;
        const unstableTree = await ops.hear({ what: 'tree' });
        assert.equal(finishAttempts, 3, 'bounded to 3 attempts when retryable invalidation persists');
        assert.deepEqual(unstableTree.value, { nodes: [], frames: [], titleRedacted: true, unstable: true, retryable: true });

        // Non-retryable sensitive invalidation (e.g., reparented secret wrapper) fails closed immediately without retrying!
        finishAttempts = 0;
        const prevEval = answers['Runtime.evaluate'];
        answers['Runtime.evaluate'] = (p) => {
          const expr = String(p?.expression ?? '');
          const tok = expr.match(/\)\("([^"]+)"/)?.[1];
          if (expr.includes('finishTreeGuardInWorld') && tok) {
            finishAttempts++;
            return { result: { value: { status: 'failed', token: tok, checkAll: false, rootTitleSecret: true, invalidated: true, retryable: false } } };
          }
          return prevEval(p);
        };
        const nonRetryableTree = await ops.hear({ what: 'tree' });
        assert.equal(finishAttempts, 1, 'sensitive invalidation never retries');
        assert.deepEqual(nonRetryableTree.value, { nodes: [], frames: [], titleRedacted: true, unstable: true, retryable: false });

        // Round 15 P1-1: earlier benign retryable failure followed by sensitive seal failure MUST return retryable: false (stale lastRetryable never wins)!
        finishAttempts = 0;
        answers['Runtime.evaluate'] = (p) => {
          const expr = String(p?.expression ?? '');
          const tok = expr.match(/\)\("([^"]+)"/)?.[1];
          if (expr.includes('verifyClosedGuardInExtWorld') && tok) return { result: { value: { ok: true, docToken: `${tok}:0` } } };
          if (expr.includes('armTreeGuardInWorld') && tok) return { result: { value: { armed: true, token: tok } } };
          if (expr.includes('rearmTreeGuardInWorld') && tok) return { result: { value: { armed: true, token: tok } } };
          if (expr.includes('finishTreeGuardInWorld') && tok) {
            finishAttempts++;
            if (finishAttempts === 1) return { result: { value: { status: 'failed', token: tok, checkAll: false, rootTitleSecret: true, invalidated: true, retryable: true, keptArmed: true } } };
            return { result: { value: { status: 'empty', token: tok, checkAll: false, rootTitleSecret: false } } };
          }
          if (expr.includes('sealTreeGuardInWorld') && tok) {
            return { result: { value: { ok: false, token: tok, invalidated: true, retryable: false } } };
          }
          if (expr.includes('cancelTreeGuardInWorld')) return { result: { value: undefined } };
          return { result: { value: page.seen } };
        };
        const staleRetryOverride = await ops.hear({ what: 'tree' });
        assert.equal(finishAttempts, 2);
        assert.deepEqual(staleRetryOverride.value, { nodes: [], frames: [], titleRedacted: true, unstable: true, retryable: false });
      }

      // Round 10 P3-5: timed-out armTreeGuardInWorld STILL invokes cancelTreeGuardInWorld in finally AND after late arm completion!
      {
        const realNow = Date.now;
        let fakeNow = realNow();
        Date.now = () => fakeNow;
        const cancelledOnArmTimeout = [];
        let resolveLateArm = null;
        let armedToken = null;
        try {
          answers['Runtime.evaluate'] = (p) => {
            const expr = String(p?.expression ?? '');
            const tok = expr.match(/\)\("([^"]+)"/)?.[1];
            if (expr.includes('verifyClosedGuardInExtWorld') && tok) return { result: { value: { ok: true, docToken: `${tok}:0` } } };
            if (expr.includes('armTreeGuardInWorld') && tok) {
              armedToken = tok;
              fakeNow += 6_000;
              return new Promise((r) => { resolveLateArm = r; });
            }
            if (expr.includes('cancelTreeGuardInWorld') && tok) {
              cancelledOnArmTimeout.push(tok);
              return { result: { value: undefined } };
            }
            return { result: { value: page.seen } };
          };
          const armTimedOutTree = await ops.hear({ what: 'tree' });
          assert.deepEqual(armTimedOutTree.value, { nodes: [], frames: [], titleRedacted: true, unavailable: true, retryable: false });
          assert.ok(armedToken, 'armTreeGuardInWorld was started');
          assert.ok(cancelledOnArmTimeout.includes(armedToken), 'finally cancels attempted guard token even when arm timed out (Round 10 P3-5)');
          const cancelsBeforeLate = cancelledOnArmTimeout.length;
          resolveLateArm({ result: { value: { armed: true, token: armedToken, overflow: false } } });
          await settle(5);
          assert.ok(cancelledOnArmTimeout.length > cancelsBeforeLate, 'late-resolving armTreeGuardInWorld triggers follow-up cancellation (Round 10 P3-5)');
        } finally {
          Date.now = realNow;
        }
      }
      // Round 16/17 regressions:
      // 1. Atomic finalization order (sealTreeGuardInWorld runs BEFORE finishClosedRootGuard and disconnects without cancelTreeGuardInWorld on success) + large 5,000-node nested table pruned in < 30 CDP commands with ZERO getPartialAXTree + verified partial output on budget exhaustion.
      {
        const order16 = [];
        let cancel16 = 0;
        const bigNodes = [
          { nodeId: 'root', role: { value: 'RootWebArea' }, name: { value: 'Big Table' }, childIds: ['form', 'tbl'] },
          { nodeId: 'form', role: { value: 'form' }, backendDOMNodeId: 9000, childIds: ['pw'] },
          { nodeId: 'pw', role: { value: 'textbox' }, name: { value: 'Password' }, value: { value: 'BIG_PW_SECRET' }, backendDOMNodeId: 9001, childIds: [] },
          { nodeId: 'tbl', role: { value: 'table' }, backendDOMNodeId: 9002, childIds: Array.from({ length: 5000 }, (_, i) => `c${i}`) },
          ...Array.from({ length: 5000 }, (_, i) => ({ nodeId: `c${i}`, role: { value: 'StaticText' }, name: { value: `Cell ${i}` }, backendDOMNodeId: 10000 + i, childIds: [] })),
        ];
        chrome.scripting.executeScript = async ({ target, func, args: fnArgs }) => {
          const fname = func?.name ?? '';
          const fids = Array.isArray(target?.frameIds) ? target.frameIds : [0];
          if (fname === 'armClosedRootGuard') {
            order16.push('armClosed');
            return fids.map((fid) => ({ frameId: fid, documentId: `doc-${fid}`, result: { ok: true, token: fnArgs[0], docToken: `${fnArgs[0]}:${fid}`, excluded: false, closedTainted: false, hasClosedRoots: false } }));
          }
          if (fname === 'finishClosedRootGuard') {
            order16.push('finishClosed');
            return fids.map((fid) => ({ frameId: fid, documentId: `doc-${fid}`, result: { ok: true, token: fnArgs[0], docToken: `${fnArgs[0]}:${fid}`, excluded: false, closedTainted: false, hasClosedRoots: false } }));
          }
          return fids.map((fid) => ({ frameId: fid, documentId: `doc-${fid}`, result: undefined }));
        };
        answers['DOM.resolveNode'] = ({ backendNodeId }) => ({ object: { objectId: `el-${backendNodeId}` } });
        answers['Page.getFrameTree'] = () => ({ frameTree: { frame: { id: 'main', loaderId: 'l1', url: 'http://localhost:3000/' }, childFrames: [] } });
        answers['Accessibility.getFullAXTree'] = () => ({ nodes: bigNodes });
        answers['Runtime.evaluate'] = (p) => {
          const expr = String(p?.expression ?? '');
          const tok = expr.match(/\)\("([^"]+)"/)?.[1];
          if (expr.includes('verifyClosedGuardInExtWorld') && tok) return { result: { value: { ok: true, docToken: `${tok}:0` } } };
          if (expr.includes('armTreeGuardInWorld') && tok) return { result: { value: { armed: true, token: tok, overflow: false } } };
          if (expr.includes('finishTreeGuardInWorld') && tok) return { result: { value: { status: 'check', token: tok, checkAll: false, rootTitleSecret: false } } };
          if (expr.includes('sealTreeGuardInWorld') && tok) {
            order16.push('sealOpen');
            return { result: { value: { ok: true, token: tok, keptArmed: false } } };
          }
          if (expr.includes('cancelTreeGuardInWorld')) { cancel16++; return { result: { value: undefined } }; }
          return { result: { value: page.seen } };
        };
        answers['Runtime.callFunctionOn'] = ({ objectId, functionDeclaration, arguments: fnArgs }) => {
          if (String(functionDeclaration ?? '').includes('classifyFlaggedBatchInWorld')) {
            return { result: { value: batchCodes(objectId, fnArgs, (n) => n === 9001, (n) => n === 9000) } };
          }
          return { result: { value: { secret: false, marked: false } } };
        };
        const sentBeforeBig = sent.length;
        const bigRes = await ops.hear({ what: 'tree' });
        const bigCdpCount = sent.length - sentBeforeBig;
        assert.equal(bigRes.value.nodes.length, 5004, 'large 5,000-node table page with 1 password control stays readable via top-down pruning (Round 16 P2-5, Round 17 P2-4)');
        assert.doesNotMatch(JSON.stringify(bigRes.value), /BIG_PW_SECRET/);
        assert.ok(JSON.stringify(bigRes.value).includes('Cell 4999'));
        assert.ok(bigCdpCount < 30, `expected < 30 CDP commands on 5,000-node page, got ${bigCdpCount}`);
        assert.deepEqual(order16, ['armClosed', 'sealOpen', 'finishClosed'], 'open guard seals BEFORE closed guard disconnects (Round 16 P1-1)');
        assert.equal(cancel16, 0, 'success path never leaves guards armed to be silently cancelled (Round 16 P1-1)');

        // 1b. Budget-exceeded flat `containsFlagged` frontier withholds unverified nodes while preserving already-verified clean branches (Round 16 P2-5).
        const flatNodes = [
          { nodeId: 'root', role: { value: 'RootWebArea' }, name: { value: 'Mixed' }, childIds: ['clean-sec', 'huge-sec'] },
          { nodeId: 'clean-sec', role: { value: 'region' }, name: { value: 'Public Section' }, backendDOMNodeId: 20001, childIds: ['clean-txt'] },
          { nodeId: 'clean-txt', role: { value: 'StaticText' }, name: { value: 'PUBLIC_PRESERVED_OK' }, backendDOMNodeId: 20002, childIds: [] },
          { nodeId: 'huge-sec', role: { value: 'region' }, backendDOMNodeId: 20003, childIds: Array.from({ length: 4200 }, (_, i) => `h${i}`) },
          ...Array.from({ length: 4200 }, (_, i) => ({ nodeId: `h${i}`, role: { value: 'StaticText' }, name: { value: i === 4150 ? 'OVER_BUDGET_SECRET_4150' : `Item ${i}` }, backendDOMNodeId: 30000 + i, childIds: [] })),
        ];
        answers['Accessibility.getFullAXTree'] = () => ({ nodes: flatNodes });
        answers['Runtime.callFunctionOn'] = ({ objectId, functionDeclaration, arguments: fnArgs }) => {
          if (String(functionDeclaration ?? '').includes('classifyFlaggedBatchInWorld')) {
            return { result: { value: batchCodes(objectId, fnArgs, (n) => n === 34150, (n) => n === 20003) } };
          }
          return { result: { value: { secret: false, marked: false } } };
        };
        const partialRes = await ops.hear({ what: 'tree' });
        const partialJson = JSON.stringify(partialRes.value);
        assert.ok(partialJson.includes('PUBLIC_PRESERVED_OK'), 'verified clean branch preserved when another branch exceeds resolve budget');
        assert.doesNotMatch(partialJson, /OVER_BUDGET_SECRET_4150/, 'unverified over-budget frontier nodes withheld as secret');

        // 2. CDP CSS.styleSheetChanged fired during read fails closed with unstable: true, retryable: false (Round 16 P1-2).
        answers['Accessibility.getFullAXTree'] = () => {
          fire('CSS.styleSheetChanged', { styleSheetId: 'ss-1' });
          return { nodes: [{ nodeId: 'root', role: { value: 'RootWebArea' }, name: { value: 'CSS Race' }, childIds: ['t1'] }, { nodeId: 't1', role: { value: 'textbox' }, name: { value: 'Ordinary' }, value: { value: 'CSS_RACE_SECRET' }, backendDOMNodeId: 77, childIds: [] }] };
        };
        answers['Runtime.evaluate'] = (p) => {
          const expr = String(p?.expression ?? '');
          const tok = expr.match(/\)\("([^"]+)"/)?.[1];
          if (expr.includes('verifyClosedGuardInExtWorld') && tok) return { result: { value: { ok: true, docToken: `${tok}:0` } } };
          if (expr.includes('armTreeGuardInWorld') && tok) return { result: { value: { armed: true, token: tok, overflow: false } } };
          if (expr.includes('finishTreeGuardInWorld') && tok) return { result: { value: { status: 'empty', token: tok, checkAll: false, rootTitleSecret: false } } };
          if (expr.includes('sealTreeGuardInWorld') && tok) return { result: { value: { ok: true, token: tok, keptArmed: false } } };
          if (expr.includes('cancelTreeGuardInWorld')) return { result: { value: undefined } };
          return { result: { value: page.seen } };
        };
        const cssRaceRes = await ops.hear({ what: 'tree' });
        assert.deepEqual(cssRaceRes.value, { nodes: [], frames: [], titleRedacted: true, unstable: true, retryable: false });

        // 3. New SECRET_NAME terms + ordinary decorated required asterisk (`*`) preserved in both open & closed guards (Round 16 P1-3, P2-4).
        const driverSrc16 = readFileSync(path.join(ROOT, 'extension/walks/driver.js'), 'utf8');
        const reMatch = driverSrc16.match(/const SECRET_NAME = (\/.+\/iu?);/);
        assert.ok(reMatch, 'found SECRET_NAME');
        const normMatch = driverSrc16.match(/function normalizeSecretText\(s\) \{[\s\S]*?\n\}/);
        assert.ok(normMatch, 'found normalizeSecretText');
        const sb16 = vm.createContext({});
        const testSecretName = vm.runInContext(`(() => { ${normMatch[0]}; const re = ${reMatch[1]}; return (t) => re.test(normalizeSecretText(t)); })()`, sb16);
        for (const pos of ['Personal identification number', 'Personal ID number', 'Valid thru', 'Valid through', 'Good thru', 'Expires', 'Expires *', 'Expires (MM/YY)', 'Card expires', 'Passphrase', 'API key', 'Secret key', 'Access token', 'Private key', 'Recovery phrase', 'Social security number', 'SSN']) {
          assert.equal(testSecretName(pos), true, `SECRET_NAME must match "${pos}"`);
        }
        for (const neg of ['Postal code', 'Postal code *', 'Promo code', 'Panel name', 'Card title', 'Start date', 'End date', 'Coupon expires', 'Offer expires', 'Experience', 'Expected delivery', 'Expense report', 'Search keyword', 'Employee ID', 'Account name']) {
          assert.equal(testSecretName(neg), false, `SECRET_NAME must NOT match ordinary "${neg}"`);
        }
      }
    } finally {
      chrome.webNavigation.frames = prevFrames;
      chrome.scripting.executeScript = prevExec;
      Object.assign(answers, was);
      for (const key of ['Accessibility.getFullAXTree', 'DOM.describeNode', 'DOM.getFrameOwner', 'DOM.resolveNode', 'Runtime.callFunctionOn', 'Runtime.releaseObject', 'Runtime.releaseObjectGroup']) if (!(key in was)) delete answers[key];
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
  let blankFields;
  for (const [sign, show, pictured, unblank = false, older = false] of [
    ['a visible password field', () => { fresh('s1'); page.seen = { password: true }; }, true],
    ['a move to a sign-in host', () => { fresh('s2'); fire('Fetch.requestPaused', { requestId: 'r1', resourceType: 'Document', frameId: 'main', request: { url: 'https://accounts.google.com/signin' } }); }, false],
    ['a 401 asking for a password', () => { page.seen = { status: 401 }; fresh('l2'); fire('Network.responseReceived', { type: 'Document', frameId: 'main', loaderId: 'l2', requestId: 'r2', response: { status: 401, headers: { 'WWW-Authenticate': 'Basic realm="x"' } } }); }, false],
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
    ['a visible password field, for a server that never said it takes its picture', () => { fresh('s9'); page.seen = { password: true }; }, false, false, true],
  ]) {
    it(`pauses itself at ${sign}, until the sign-in is gone`, async () => {
      const { ops, command, current, COPY, walk } = await walked();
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
      assert.equal(told.filter((m) => m.event === 'paused').at(-1).why, 'sign-in');
      page.seen = {};
      assert.equal(await command('resume'), true);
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
          assert.equal((await ops.evaluate({ helper, args })).value, null, `${helper} ${JSON.stringify(attrs)}`);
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
    const deleteButton = node('button', 'Delete', { type: 'button' });
    const field = node('x-field', '', {}, post, false);
    const darkMode = node('x-switch', '', { role: 'switch', 'aria-label': 'Dark mode' }, null, false);
    const at = { 13: shadowed(node('button', '', { type: 'button' }), darkMode), 10: shadowed(node('svg', '', {}, null, false), icon), 11: { nodeType: 3, parentElement: deleteButton }, 12: shadowed(node('button', 'Go', { type: 'submit' }), field),
      1: node('button', 'Add to basket', { type: 'button' }), 2: node('button', 'Go', {}, search), 3: node('button', 'Filter', {}, filter), 4: node('a', 'Order history', { href: '/orders' }), 5: node('button', 'Place order', {}, post), 6: node('iframe', '', {}, null, false), 7: node('button', 'Pay now', {}, post), 9: node('app-card', 'Details', {}, null, false) };
    const dom = vm.createContext({ document: { elementFromPoint: (x) => (x === 7 ? node('div', '', {}, null, false) : at[x] ?? null), activeElement: null } });
    const was = answers['Runtime.evaluate'];
    answers['Runtime.evaluate'] = (params) => (/submitsAt/.test(params.expression) ? { result: { value: vm.runInContext(params.expression, dom) } } : was(params));
    // A click is read from the node Chrome hits (`clickedControl`): a hit Chrome can't answer (8) is asked about.
    const kept = { hit: answers['DOM.getNodeForLocation'], resolve: answers['DOM.resolveNode'], call: answers['Runtime.callFunctionOn'] };
    answers['DOM.getNodeForLocation'] = ({ x }) => { if (x === 8) throw new Error('No node found'); return { backendNodeId: x, frameId: 'main' }; };
    answers['DOM.resolveNode'] = ({ backendNodeId }) => ({ object: { objectId: `n${backendNodeId}` } });
    answers['Runtime.callFunctionOn'] = ({ objectId, functionDeclaration }) => {
      dom.hit = at[Number(objectId.slice(1))];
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
    const tried = async (op, req, answer = 'no') => {
      const from = sent.length;
      const heard = told.length;
      const deed = ops[op](req).then(() => true, (err) => err.name);
      await settle(20);
      const asked = current().ask;
      if (asked) await command(answer);
      return { asked: asked ? [asked.kind, asked.what.includes('"')] : null, told: told.slice(heard).filter((m) => m.event === 'asking').map((m) => m.kind), done: await deed, pressed: pressed(from) > 0 };
    };
    const NOT_ASKED = { asked: null, told: [], done: true, pressed: true };
    try {
      await reopen(true);
      assert.deepEqual(await tried('mouse', { action: 'click', x: 1, y: 1 }), { asked: ['send', true], told: ['send'], done: 'Declined', pressed: false }, 'a basket add, No');
      assert.deepEqual(await tried('mouse', { action: 'click', x: 5, y: 1 }, 'yes'), { asked: ['send', true], told: ['send'], done: true, pressed: true }, 'a form post, Yes');
      // The Yes opened the deed's writes; the server closes them as it settles.
      await ops.writes({ open: false });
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
      // A press inside a shadow root is the press of the control around it, crossing to the host (cross-model read).
      assert.deepEqual((await tried('mouse', { action: 'click', x: 10, y: 1 })).asked, ['send', true], 'an icon in a component, in a "Pay now"');
      assert.deepEqual((await tried('mouse', { action: 'click', x: 11, y: 1 })).asked, ['send', true], 'the text of a "Delete"');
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
      Object.assign(answers, { 'DOM.getNodeForLocation': kept.hit, 'DOM.resolveNode': kept.resolve, 'Runtime.callFunctionOn': kept.call });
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
      const click = ops.mouse({ action: 'click', x: 5, y: 5, ask: { kind: 'delete', what: 'Delete “Buy oat milk”' } });
      await turns(20);
      let looked = false;
      const meanwhile = ops.url().then(() => { looked = true; });
      await turns(20);
      assert.deepEqual([current().ask?.kind, clicks(at), looked], ['delete', 0, false], 'it waits, and so does everything after it');
      if (answer === 'timeout') t.mock.timers.tick(120_000); else assert.equal(await command(answer), true);
      if (!failed) await click; else await assert.rejects(click, { name: failed });
      await meanwhile;
      // The socket closing now ends the walk as a lost connection, unless nobody answered: the server ended it then.
      assert.deepEqual([clicks(at), current().ask, reduce(current(), { type: 'fail', reason: 'connection' }).failure.reason], [done, null, ending]);
      // As the server does once the deed settles.
      await ops.writes({ open: false });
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
        const [at, heard] = [sent.length, told.length];
        move(url);
        await settle(5);
        assert.deepEqual([current().ask, fetched(at)], [{ kind: 'go', what: new URL(url).host }, []]);
        await command(answer);
        await settle(5);
        assert.deepEqual(fetched(at), [done]);
        const origin = new URL(url).origin;
        assert.deepEqual(goTold(heard), [{ event: 'asking', kind: 'go', origin }, { event: 'answered', kind: 'go', origin, said: answer }]);
      }
    } finally {
      chrome.debugger.sendCommand = sendCommand;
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
    const [at, heard] = [sent.length, told.length];
    const origin = 'https://shop.example.net';
    move(`${origin}/`);
    await settle(5);
    assert.equal(current().ask?.kind, 'go');
    assert.equal(await command('pause'), true);
    await settle(5);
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
  // it (aria-labelledby) where it has no label of its own (Greptile on #1960). fieldName runs here as the page would run it.
  it('says at its end a field the page helper filled, by the name another element gives it', async () => {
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
      if (/typeInto/.test(params.expression)) return { result: { value: { typed: 'tomorrow' } } };
      return was(params);
    };
    try {
      await ops.evaluate({ helper: 'typeInto', args: ['When', 'tomorrow', false] });
      await command('stop');
      await settle(20);
      assert.deepEqual([current().state, current().left, current().leftMore], ['stopped', ['Delivery date'], false]);
    } finally {
      answers['Runtime.evaluate'] = was;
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
      await command('stop');
      await settle(20);
      assert.deepEqual([current().state, current().left], ['stopped', ['Note', 'Coupon']]);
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
  for (const [label, manifest, account] of [['loaded unpacked', MANIFEST, ['nativeMessaging', 'notifications']], ['the store build', storeManifest(MANIFEST), ['nativeMessaging', 'notifications']]]) {
    it(`asks for no warning 1.4.0 did not but walks': ${label}`, () => {
      assert.deepEqual(warned(manifest), [...warned(PUBLISHED), ...GAINED, ...account].sort());
      // 1.4.0 has every site, so any content script's pages are already in its warning.
      assert.ok(hosts(PUBLISHED).includes('<all_urls>') || hosts(manifest).every((host) => hosts(PUBLISHED).includes(host)));
      assert.deepEqual(manifest.host_permissions, PUBLISHED.host_permissions);
      assert.equal('optional_permissions' in manifest, false);
    });
  }
});

