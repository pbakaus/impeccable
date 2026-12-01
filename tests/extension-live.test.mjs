// Live (REN-2536): the fixed code between a model's variant and the page, in a real Chrome. What it guards: model output
// that runs, loads, submits a form or covers the page; the person's own element changing when passed through unchanged
// (an SVG text ring, a gradient, a texture, a chosen value, page CSS by id, a table row) or after a preview (a radio
// choice, an !important display); a secret on the page reaching the model; patch edits escaping the element; and the
// post-check letting through the clutter the person named.
import { describe, it, before, after } from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';

const LIVE = ['sanitize', 'edits', 'capture', 'render', 'checks']
  .map((f) => readFileSync(new URL(`../extension/account/live/${f}.js`, import.meta.url), 'utf8')).join('\n');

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

  it('fails polish that adds a border, in any colour syntax, and any variant that nests a box, but lets bolder add one', async () => {
    const out = await page.evaluate(() => {
      const el = document.getElementById('hero');
      const { count, verdict } = ImpeccableLive.checks;
      const original = count(el);
      const variant = (html) => {
        const v = count(ImpeccableLive.render.show(el, { html, css: '' }, 'check', new Set()));
        ImpeccableLive.render.restore();
        return v;
      };
      const framed = variant('<section class="hero v-root"><div class="card"><h1>Made to be opened.</h1></div></section>');
      const p3 = variant('<section class="hero v-root"><div style="border: 2px solid color(display-p3 1 0 0); padding: 8px"><h1>Made</h1></div></section>');
      const nested = variant('<section class="hero v-root"><div class="card"><div class="card"><h1>Made</h1></div></div></section>');
      return {
        polish: verdict('polish', original, framed), p3: verdict('polish', original, p3), bolder: verdict('bolder', original, framed),
        nested: verdict('bolder', original, nested),
      };
    });
    assert.deepEqual(out, {
      polish: ['polish adds a border or container'], p3: ['polish adds a border or container'], bolder: [],
      nested: ['adds a box inside another box'],
    });
  });
});
