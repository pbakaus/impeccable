import { describe, it } from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { runInNewContext } from 'node:vm';

const ROOT = fileURLToPath(new URL('..', import.meta.url));
const WIPE_SRC = readFileSync(join(ROOT, 'extension/content/wipe-overlay.js'), 'utf-8');
const LASSO_SRC = readFileSync(join(ROOT, 'extension/content/lasso-overlay.js'), 'utf-8');

function makeDomEnv() {
  const listeners = new Map();
  function makeNode(tag) {
    const n = {
      tagName: tag.toUpperCase(),
      nodeType: 1,
      id: '',
      className: '',
      style: {},
      attrs: {},
      children: [],
      childNodes: [],
      parentElement: null,
      hidden: false,
      isConnected: false,
      textContent: '',
      value: '',
      listeners: {},
      shadowMode: null,
      shadowRoot: null,
      append(...kids) {
        for (const k of kids) {
          k.parentElement = this;
          k.isConnected = this.isConnected || this === docEl;
          this.children.push(k);
          this.childNodes.push(k);
        }
      },
      appendChild(k) { this.append(k); return k; },
      remove() {
        this.isConnected = false;
        if (this.parentElement) {
          this.parentElement.children = this.parentElement.children.filter((c) => c !== this);
        }
      },
      setAttribute(k, v) {
        this.attrs[k] = String(v);
        if (k === 'id') this.id = String(v);
        if (k === 'class') this.className = String(v);
      },
      getAttribute(k) { return Object.hasOwn(this.attrs, k) ? this.attrs[k] : null; },
      hasAttribute(k) { return Object.hasOwn(this.attrs, k); },
      removeAttribute(k) { delete this.attrs[k]; },
      addEventListener(type, fn) { this.listeners[type] = fn; },
      focus() { if (this.shadowRoot) this.shadowRoot.activeElement = this; },
      getBoundingClientRect: () => ({ x: 20, y: 40, left: 20, top: 40, width: 200, height: 60, right: 220, bottom: 100 }),
      attachShadow(init) {
        this.shadowMode = init.mode;
        const sr = makeNode('#shadow');
        sr.activeElement = null;
        sr.getElementById = (id) => {
          const stack = [...sr.children];
          while (stack.length) {
            const cur = stack.shift();
            if (cur.id === id) return cur;
            stack.push(...cur.children);
          }
          return null;
        };
        this.shadowRoot = sr;
        return sr;
      },
    };
    return n;
  }

  const docEl = makeNode('html');
  docEl.isConnected = true;
  const body = makeNode('body');
  docEl.append(body);

  const ctx = {
    innerWidth: 1440,
    innerHeight: 900,
    visualViewport: { scale: 1, offsetLeft: 0, offsetTop: 0, addEventListener() {}, removeEventListener() {} },
    addEventListener(type, fn) { listeners.set(type, fn); },
    removeEventListener(type, fn) { if (listeners.get(type) === fn) listeners.delete(type); },
    document: {
      documentElement: docEl,
      body,
      createElement: makeNode,
      querySelectorAll: () => [],
    },
    CSS: { escape: (s) => String(s).replace(/([^a-zA-Z0-9_-])/g, '\\$1') },
    chrome: { runtime: { onMessage: { addListener() {} }, sendMessage: () => Promise.resolve() } },
    listeners,
    makeNode,
  };
  ctx.globalThis = ctx;
  return ctx;
}

describe('extension wipe-overlay', () => {
  it('validates image data URLs strictly, clamps splits, and cleans up on Escape', () => {
    const ctx = makeDomEnv();
    runInNewContext(WIPE_SRC, ctx);
    const wipe = ctx.__impeccableWipe;
    assert.ok(wipe);

    // Reject unsafe URLs (XSS / external fetches / SVG scripts).
    assert.equal(wipe.show('https://evil.example/a.png').ok, false);
    assert.equal(wipe.show('javascript:alert(1)').ok, false);
    assert.equal(wipe.show('data:image/svg+xml;base64,PHN2Zz4=').ok, false);
    assert.equal(wipe.isActive(), false);

    // Accept PNG data URL and clamp splits.
    const validPng = 'data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mNk+A8AAQUBAScY42YAAAAASUVORK5CYII=';
    const shown = wipe.show(validPng, { initialSplit: 62 });
    assert.equal(shown.ok, true);
    assert.equal(wipe.isActive(), true);
    assert.equal(wipe.getSplit(), 62);

    const host = ctx.document.documentElement.children.find((n) => n.tagName === 'IMPECCABLE-WIPE');
    assert.ok(host);
    assert.equal(host.shadowMode, 'closed');
    assert.match(host.className, /\bimpeccable-overlay\b/);

    assert.equal(wipe.setSplit(-20).split, 0);
    assert.equal(wipe.setSplit(145).split, 100);
    assert.equal(wipe.setSplit(Number.NaN).split, 50);

    // Escape dismisses and removes all window listeners.
    let dismissed = false;
    wipe.show(validPng, { onDismiss: (why) => { dismissed = why; } });
    ctx.listeners.get('keydown')({ key: 'Escape', preventDefault() {}, stopPropagation() {} });
    assert.equal(dismissed, 'escape');
    assert.equal(wipe.isActive(), false);
    assert.equal(ctx.listeners.size, 0);
  });
});

describe('extension lasso-overlay', () => {
  it('excludes secret fields, never reads form values, and scrubs sensitive patterns', () => {
    const ctx = makeDomEnv();
    runInNewContext(LASSO_SRC, ctx);
    const lasso = ctx.__impeccableLasso;
    assert.ok(lasso);

    const pw = ctx.makeNode('input');
    pw.setAttribute('type', 'password');
    pw.setAttribute('aria-label', 'Account password');
    pw.value = 'SuperSecret123!';
    assert.equal(lasso.isSecretField(pw), true);
    assert.equal(lasso.safeLabel(pw), '');
    const pwPacket = lasso.buildPacket(pw, { x: 0, y: 0, width: 100, height: 40 }, 'Make taller');
    assert.equal(pwPacket.secretRedacted, true);
    assert.equal(pwPacket.label, '');
    assert.equal(JSON.stringify(pwPacket).includes('SuperSecret123!'), false);

    const cc = ctx.makeNode('input');
    cc.setAttribute('autocomplete', 'cc-number');
    cc.value = '4111 1111 1111 1111';
    assert.equal(lasso.isSecretField(cc), true);

    const plainInput = ctx.makeNode('input');
    plainInput.setAttribute('type', 'text');
    plainInput.value = 'Private user text typed in field';
    assert.equal(lasso.isSecretField(plainInput), false);
    // Plain inputs with no aria-label still never leak `.value`.
    assert.equal(lasso.safeLabel(plainInput), '');

    const tokInput = ctx.makeNode('input');
    tokInput.setAttribute('id', 'api_token_field');
    tokInput.setAttribute('name', 'api_token');
    assert.equal(lasso.isSecretField(tokInput), true);
    assert.doesNotMatch(lasso.uniqueSelector(tokInput), /api_token_field/);

    const scrubbed = lasso.scrubText('Email me at founder@acme.test with Bearer eyJhbGciOi.abc and 4111-1111-1111-1111');
    assert.equal(scrubbed.includes('founder@acme.test'), false);
    assert.equal(scrubbed.includes('eyJhbGciOi'), false);
    assert.equal(scrubbed.includes('4111-1111-1111-1111'), false);
    assert.match(scrubbed, /\[redacted-email\]/);
    assert.match(scrubbed, /\[redacted\]/);
  });

  it('escapes Tailwind classes and disambiguates sibling elements in uniqueSelector', () => {
    const ctx = makeDomEnv();
    const wrap = ctx.makeNode('section');
    const b1 = ctx.makeNode('button');
    b1.className = 'md:flex w-[120px]';
    const b2 = ctx.makeNode('button');
    b2.className = 'md:flex w-[120px]';
    wrap.append(b1, b2);
    ctx.document.body.append(wrap);
    ctx.document.querySelectorAll = (sel) => (sel.includes(':nth-of-type(2)') ? [b2] : [b1, b2]);

    runInNewContext(LASSO_SRC, ctx);
    const sel2 = ctx.__impeccableLasso.uniqueSelector(b2);
    assert.match(sel2, /md\\:flex/);
    assert.match(sel2, /w-\\\[120px\\\]/);
    assert.match(sel2, /:nth-of-type\(2\)/);
  });
});
