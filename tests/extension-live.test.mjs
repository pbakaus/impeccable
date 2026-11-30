// Live (REN-2536): the fixed code between a model's variant and the page, in a real Chromium. What it guards: model
// output reaching the page with anything that runs or loads, the person's own element changing when passed through
// unchanged (an SVG text ring, a texture, a chosen form value), patch edits escaping the element, and the post-check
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
  .hero h1 { margin: 0 0 12px; }
  .ring { fill: none; }
  .card { border: 1px solid #333; padding: 8px; }
</style></head><body>
  <section class="hero" id="hero">
    <h1>Made to be <em>opened</em>.</h1>
    <svg width="200" height="120" viewBox="0 0 200 120"><defs><path id="ringPath" d="M20,100 A80,80 0 0 1 180,100"/>
      <linearGradient id="g"><stop offset="0" stop-color="#c33"/><stop offset="1" stop-color="#33c"/></linearGradient></defs>
      <rect width="200" height="12" fill="url(#g)"/>
      <text font-size="14"><textPath href="#ringPath">FOUR SCREWS · FIVE PARTS</textPath></text></svg>
    <select id="month"><option>April</option><option>May</option></select>
    <p class="note">Ships 12 November.</p>
  </section>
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

describe('Live fixed code', () => {
  it('passes the element through unchanged: SVG references, its own texture and the chosen form value', async () => {
    await page.selectOption('#month', 'May');
    const before = await page.locator('#hero').screenshot();
    await page.evaluate(() => {
      const el = document.getElementById('hero');
      const { html } = ImpeccableLive.capture.capture(el);
      ImpeccableLive.render.show(el, { html, css: '' }, 'identity');
    });
    const after = await page.locator('[data-live-variant="identity"] > *').screenshot();
    await page.evaluate(() => ImpeccableLive.render.restore(document.getElementById('hero')));
    assert.ok(before.equals(after), "the rendered copy differs from the element");
  });

  it('drops everything that runs or loads, keeps what the element already used', async () => {
    const out = await page.evaluate((texture) => {
      const el = document.getElementById('hero');
      const wrapper = ImpeccableLive.render.show(el, {
        html: `<section class="v-root"><img src="https://evil.test/x.png" onerror="alert(1)"><script>alert(2)</script>
          <a href="https://evil.test/">out</a><a href="#ringPath">in</a><a href="javascript:alert(3)">js</a>
          <div style="background:url(https://evil.test/y.png)">s</div><div style="background:url('${texture}')">t</div></section>`,
        css: `.v-root { background: url("https://evil.test/z.png"); color: red }
              .v-root .t { background: url("${texture}") } .v-root .g { fill: url(#g) } body { display: none }`,
      }, 'hostile');
      const css = document.querySelector('[data-live-variant-style="hostile"]').textContent;
      const res = {
        scripts: wrapper.querySelectorAll('script').length,
        handlers: [...wrapper.querySelectorAll('*')].some((n) => [...n.attributes].some((a) => a.name.startsWith('on'))),
        imgSrc: wrapper.querySelector('img').hasAttribute('src'),
        hrefs: [...wrapper.querySelectorAll('a')].map((a) => a.getAttribute('href')),
        styled: [...wrapper.querySelectorAll('div')].map((d) => d.hasAttribute('style')),
        external: css.includes('evil.test'), texture: css.includes(texture), fragment: css.includes('url("#g")'),
        unscoped: /(^|\n)\s*body\b/.test(css),
      };
      ImpeccableLive.render.restore(el);
      return res;
    }, TEXTURE);
    assert.deepEqual(out, {
      scripts: 0, handlers: false, imgSrc: false, hrefs: ['#', '#ringPath', '#'], styled: [false, true],
      external: false, texture: true, fragment: true, unscoped: false,
    });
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
        const v = count(ImpeccableLive.render.show(el, { html, css: '' }, 'check'));
        ImpeccableLive.render.restore(el);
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
