// Spike harness: the extension's path for the design views and align, without CDP measurement.
// Page side: the shipped snapshot.js capture, then instrument_facts.js (both plain page JS, as a content script runs them).
// Pixels: a viewport screenshot (what chrome.tabs.captureVisibleTab returns), decoded through a canvas.
// Rust side: the spike wasm (nodejs target), the same align.rs and shot_views.rs the CLI runs.
// Usage: node harness.mjs <url> <out prefix> [dpr]
import puppeteer from '/Users/paulbakaus/code/pristine/node_modules/puppeteer-core/lib/puppeteer/puppeteer-core.js';
import fs from 'fs';
import { createRequire } from 'module';

const require = createRequire(import.meta.url);
const [url, out, dprArg] = process.argv.slice(2);
const dpr = Number(dprArg || 1);
const SPIKE = '/private/tmp/claude-501/-Users-paulbakaus-code-pristine/50de3e90-8b4c-47fe-9663-6997aebc12cc/scratchpad';
const wasm = require(`${SPIKE}/wasm-node/impeccable.js`);
const SNAPSHOT_JS = fs.readFileSync('/Users/paulbakaus/code/impeccable-extension-main/chrome-staging/detector/snapshot.js', 'utf8');
const FACTS_JS = fs.readFileSync('/Users/paulbakaus/wt/impeccable/ext-align-spike/crates/browser/src/instrument_facts.js', 'utf8');
const exe = '/Users/paulbakaus/Library/Caches/ms-playwright/chromium-1255/chrome-mac-arm64/Google Chrome for Testing.app/Contents/MacOS/Google Chrome for Testing';

const browser = await puppeteer.launch({ executablePath: exe, headless: true, args: ['--no-first-run'] });
const t = {};
const time = async (k, f) => { const s = performance.now(); const r = await f(); t[k] = Math.round(performance.now() - s); return r; };
try {
  const page = await browser.newPage();
  await page.setViewport({ width: Number(process.env.VW || 1280), height: Number(process.env.VH || 900), deviceScaleFactor: dpr });
  await page.goto(url, { waitUntil: 'networkidle0' });
  // A person presses the button mid-page: capture where they are, not at the top.
  await page.evaluate((y) => window.scrollTo(0, y), Number(process.env.SCROLL || 0));
  await page.evaluate(SNAPSHOT_JS);
  const snap = await time('capture', () => page.evaluate(() => {
    const c = window.__impeccableSnapshot.capture({});
    if (c.error) return { error: c.error };
    window.__impCap = c;
    return { json: c.json, w: innerWidth, h: innerHeight, dw: document.documentElement.scrollWidth, dh: document.documentElement.scrollHeight, dpr: devicePixelRatio, sy: scrollY };
  }));
  if (snap.error) throw new Error(snap.error);
  const facts = await time('facts', () => page.evaluate(FACTS_JS.trim()));
  if (facts.error) throw new Error(facts.error);
  const factsJson = JSON.stringify(facts);
  const target = JSON.stringify({ url, viewport: { w: snap.w, h: snap.h }, document: { w: snap.dw, h: snap.dh } });
  const m = JSON.parse(await time('align', () => wasm.measure_align_json(snap.json, factsJson, target)));
  if (m.error) throw new Error(m.error);
  // The CLI test's scoring (crates/browser/tests/measure_align.rs), when the page plants data-expect misses.
  const truth = await page.evaluate(() => {
    const box = (el) => { const r = el.getBoundingClientRect(); return { l: r.left + scrollX, t: r.top + scrollY, r: r.right + scrollX, b: r.bottom + scrollY }; };
    return [...document.querySelectorAll('[data-expect]')].map((el) => {
      const [edge, dir, px] = el.dataset.expect.split(' ');
      return { card: el.closest('.card')?.id, edge, dir, px: parseFloat(px), box: box(el) };
    });
  });
  if (truth.length) {
    const inside = (b, x, y) => x >= b.l - 0.5 && x <= b.r + 0.5 && y >= b.t - 0.5 && y <= b.b + 0.5;
    const matched = new Set();
    const missed = [];
    for (const e of truth) {
      const i = m.findings.findIndex((f) => {
        const r = f.subject.box, x = r.x + r.w / 2, y = r.y + r.h / 2;
        const checkOk = f.check === `align.${e.edge}` || (e.edge === 'left' && f.check === 'align.grid');
        return inside(e.box, x, y) && checkOk && f.fix?.direction === e.dir && Math.abs(f.fix.px - e.px) <= 0.25;
      });
      if (i >= 0) matched.add(i); else missed.push(`${e.card} ${e.edge}`);
    }
    t.recall = `${truth.length - missed.length}/${truth.length}`;
    t.missed = missed;
    t.unexpected = m.findings.filter((_, i) => !matched.has(i)).map((f) => `${f.check} ${f.summary}`);
  }

  // The visible tab's pixels, as captureVisibleTab gives them (a PNG data URL), decoded on a canvas.
  const png = (await page.screenshot({ type: 'png', encoding: 'base64' }));
  const base = await page.evaluate(async (b64) => {
    const img = new Image();
    img.src = `data:image/png;base64,${b64}`;
    await img.decode();
    const c = document.createElement('canvas');
    c.width = img.naturalWidth; c.height = img.naturalHeight;
    const g = c.getContext('2d');
    g.drawImage(img, 0, 0);
    const px = g.getImageData(0, 0, c.width, c.height).data;
    let s = '';
    for (let i = 0; i < px.length; i += 0x8000) s += String.fromCharCode.apply(null, px.subarray(i, i + 0x8000));
    return { w: c.width, h: c.height, b64: btoa(s) };
  }, png);
  base.data = Buffer.from(base.b64, 'base64');
  const scale = base.w / snap.w;
  const views = process.env.NOVIEWS ? [] : ['guides', 'boxes', 'gaps', 'squint', 'gray', 'notan', 'weight', 'mirror'];
  for (const v of views) {
    const rgba = await time(`view:${v}`, () => wasm.render_view_rgba(v, snap.json, factsJson, base.w, base.h, Uint8Array.from(base.data), scale));
    if (!rgba.length) { console.log('VIEW FAILED', v); continue; }
    const dataUrl = await page.evaluate((w, h, b64) => {
      const bin = atob(b64);
      const arr = new Uint8ClampedArray(bin.length);
      for (let i = 0; i < bin.length; i++) arr[i] = bin.charCodeAt(i);
      const c = document.createElement('canvas');
      c.width = w; c.height = h;
      c.getContext('2d').putImageData(new ImageData(arr, w, h), 0, 0);
      return c.toDataURL('image/png');
    }, base.w, base.h, Buffer.from(rgba).toString('base64'));
    fs.writeFileSync(`${out}-${v}.png`, Buffer.from(dataUrl.split(',')[1], 'base64'));
  }
  console.log(JSON.stringify({
    url, dpr, snapshotKB: Math.round(snap.json.length / 1024), factsKB: Math.round(factsJson.length / 1024),
    findings: m.findings.length, checks: m.stats.findingsPerCheck.filter(([, n]) => n), ms: t,
    sample: m.findings.slice(0, 3).map((f) => f.summary),
  }, null, 1));
  fs.writeFileSync(`${out}-align.json`, JSON.stringify(m, null, 1));
  // The smallest useful version: align's marks drawn live on the page (no screenshot needed), shot full-page.
  const OVERLAY_JS = fs.readFileSync(new URL('./overlay.js', import.meta.url), 'utf8');
  const guides = JSON.parse(await time('guides', () => wasm.guide_lines_json(snap.json, factsJson, snap.dw, snap.dh)));
  const marks = await page.evaluate(`(${OVERLAY_JS.trim()})(${JSON.stringify(m)}, ${JSON.stringify(guides)})`);
  console.log('scrollY at capture', snap.sy, 'guide lines', guides.length, 'ms', t.guides);
  await page.screenshot({ path: `${out}-overlay.png`, fullPage: true });
  console.log('overlay marks', marks);
} finally {
  await browser.close();
}
