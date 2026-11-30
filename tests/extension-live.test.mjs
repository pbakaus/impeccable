// Live (REN-2536): the fixed code between a model's variant and the page, in a real Chromium. What it guards: model
// output reaching the page with anything that runs or loads, or restyling the page outside its element; the person's own
// element changing when passed through unchanged (an SVG text ring, a gradient, a texture, a chosen form value, page CSS
// by id, a table row); a secret on the page reaching the model; patch edits escaping the element; and the post-check
// letting through the clutter the person named.
import { describe, it, before, after } from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';

const LIVE = ['sanitize', 'edits', 'capture', 'render', 'checks']
  .map((f) => readFileSync(new URL(`../extension/account/live/${f}.js`, import.meta.url), 'utf8')).join('\n');

const TEXTURE = "data:image/svg+xml,%3Csvg xmlns='http://www.w3.org/2000/svg' width='8' height='8'%3E%3Crect width='4' height='4' fill='%23c33'/%3E%3C/svg%3E";
const PAGE = `<!doctype html><html><head><style>
  body { margin: 0; font: 16px/1.4 sans-serif; background: #fff; }
  .hero { width: 480px; padding: 24px; background: #f4e9dc url("${TEXTURE}"); }
  #title { margin: 0 0 12px; color: rgb(200, 0, 0); }
  .card { border: 1px solid #333; padding: 8px; }
  td { padding: 4px 12px; background: #eef; }
  @keyframes fade { from { opacity: 1 } to { opacity: 1 } }
  .note { animation: fade 1s; }
</style></head><body>
  <section class="hero" id="hero">
    <h1 id="title">Made to be <em>opened</em>.</h1>
    <svg width="200" height="120" viewBox="0 0 200 120"><defs><path id="ringPath" d="M20,100 A80,80 0 0 1 180,100"/>
      <linearGradient id="g"><stop offset="0" stop-color="#c33"/><stop offset="1" stop-color="#33c"/></linearGradient></defs>
      <rect width="200" height="12" fill="url(#g)"/>
      <text font-size="14"><textPath href="#ringPath">FOUR SCREWS · FIVE PARTS</textPath></text></svg>
    <select id="month"><option>April</option><option>May</option></select>
    <p class="note">Ships 12 November.</p>
  </section>
  <form id="pay"><input type="hidden" name="csrf" value="tok-123"><input autocomplete="cc-number" value="">
    <input name="city" value=""></form>
  <table><tbody><tr id="row"><td>Pro</td><td>$20</td></tr></tbody></table>
</body></html>`;

let browser;
let page;

before(async () => {
  const playwright = await import('playwright');
  browser = await playwright.chromium.launch({ headless: true });
  page = await browser.newPage({ viewport: { width: 800, height: 600 } });
  await page.setContent(PAGE);
  await page.addScriptTag({ content: LIVE });
});
after(async () => browser?.close());

/** Screenshots an element, then the same element passed through capture and render unchanged. */
async function passThrough(selector) {
  const before = await page.locator(selector).screenshot();
  await page.evaluate((sel) => {
    const el = document.querySelector(sel);
    const pick = ImpeccableLive.capture.capture(el);
    ImpeccableLive.render.show(el, { html: pick.html, css: '' }, 'identity', pick.urls);
  }, selector);
  const after = await page.locator('[data-live-variant="identity"] > *').screenshot();
  await page.evaluate(() => ImpeccableLive.render.restore());
  return before.equals(after);
}

describe('Live fixed code', () => {
  it('passes an element through unchanged: SVG references, its texture, page CSS by id, the chosen value, a table row', async () => {
    await page.selectOption('#month', 'May');
    assert.ok(await passThrough('#hero'), 'the hero copy differs');
    assert.ok(await passThrough('#row'), 'the table row copy differs');
  });

  it('keeps secrets on the page out of what goes to the model', async () => {
    await page.fill('#pay input[autocomplete="cc-number"]', '4242424242424242');
    await page.fill('#pay input[name="city"]', 'Lisbon');
    const { html } = await page.evaluate(() => ImpeccableLive.capture.capture(document.getElementById('pay')));
    assert.doesNotMatch(html, /tok-123|4242/);
    assert.match(html, /value="Lisbon"/);
  });

  it('drops everything that runs, loads or reaches outside the element, and keeps what the element already used', async () => {
    const out = await page.evaluate((texture) => {
      const el = document.getElementById('hero');
      const pick = ImpeccableLive.capture.capture(el);
      const wrapper = ImpeccableLive.render.show(el, {
        html: `<section class="v-root"><img src="https://evil.test/x.png" onerror="alert(1)"><script>alert(2)</script>
          <a href="https://evil.test/">out</a><a href="#ringPath">in</a><a href="javascript:alert(3)">js</a>
          <div style="background:url(https://evil.test/y.png)">s</div><div style="background:url('${texture}')">t</div>
          <svg><defs><linearGradient id="g"></linearGradient></defs><rect class="bar"/></svg><p>a</p></section>`,
        css: `.v-root { background: url("https://evil.test/z.png"); color: red }
              .v-root .t { background: url("${texture}") } .v-root .bar { fill: url(#g) } body { display: none }
              .v-root p { animation: fade 1.5s ease-in 2 alternate } @keyframes fade { from { opacity: 0 } }`,
      }, 'hostile', pick.urls);
      const css = document.querySelector('[data-live-variant-style="hostile"]').textContent;
      const res = {
        scripts: wrapper.querySelectorAll('script').length,
        handlers: [...wrapper.querySelectorAll('*')].some((n) => [...n.attributes].some((a) => a.name.startsWith('on'))),
        imgSrc: wrapper.querySelector('img').hasAttribute('src'),
        hrefs: [...wrapper.querySelectorAll('a')].map((a) => a.getAttribute('href')),
        styled: [...wrapper.querySelectorAll('div')].map((d) => d.hasAttribute('style')),
        external: css.includes('evil.test'), texture: css.includes(texture),
        gradient: css.includes('url("#g--hostile")') && Boolean(wrapper.querySelector('#g--hostile')),
        unscoped: /(^|\n)\s*body\b/.test(css),
        keyframes: /@keyframes fade--hostile/.test(css) && !/@keyframes fade\s/.test(css),
        // The shorthand keeps every part once its name is rewritten.
        animation: (({ animationName, animationDuration, animationTimingFunction, animationIterationCount, animationDirection }) =>
          [animationName, animationDuration, animationTimingFunction, animationIterationCount, animationDirection].join(' '))(
          getComputedStyle(wrapper.querySelector('p'))),
      };
      ImpeccableLive.render.restore();
      return res;
    }, TEXTURE);
    assert.deepEqual(out, {
      scripts: 0, handlers: false, imgSrc: false, hrefs: ['#', '#ringPath', '#'], styled: [false, true],
      external: false, texture: true, gradient: true, unscoped: false, keyframes: true,
      animation: 'fade--hostile 1.5s ease-in 2 alternate',
    });
  });

  it('shows the first element again when a variant moves to another', async () => {
    const hidden = await page.evaluate(() => {
      const hero = document.getElementById('hero');
      const row = document.getElementById('row');
      ImpeccableLive.render.show(hero, { html: '<section class="v-root">A</section>', css: '' }, 'a', new Set());
      ImpeccableLive.render.show(row, { html: '<tr class="v-root"><td>B</td></tr>', css: '' }, 'b', new Set());
      const res = [hero.hasAttribute('data-live-hidden'), row.hasAttribute('data-live-hidden')];
      ImpeccableLive.render.restore();
      return [...res, row.hasAttribute('data-live-hidden')];
    });
    assert.deepEqual(hidden, [false, true, false]);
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

  it('fails polish that adds a border, and any variant that nests a box, but lets bolder add one', async () => {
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
      const nested = variant('<section class="hero v-root"><div class="card"><div class="card"><h1>Made</h1></div></div></section>');
      return {
        polish: verdict('polish', original, framed), bolder: verdict('bolder', original, framed), nested: verdict('bolder', original, nested),
      };
    });
    assert.deepEqual(out, {
      polish: ['polish adds a border or container'], bolder: [], nested: ['adds a box inside another box'],
    });
  });
});
