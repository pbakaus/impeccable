// Shoots proto.html?d=A..D at 1440x900, 2x. Headless.
import puppeteer from '/Users/paulbakaus/code/pristine/node_modules/puppeteer-core/lib/puppeteer/puppeteer-core.js';
const exe = '/Users/paulbakaus/Library/Caches/ms-playwright/chromium-1255/chrome-mac-arm64/Google Chrome for Testing.app/Contents/MacOS/Google Chrome for Testing';
const out = '/private/tmp/claude-501/-Users-paulbakaus-code-pristine/50de3e90-8b4c-47fe-9663-6997aebc12cc/scratchpad/spike/proto';
const browser = await puppeteer.launch({ executablePath: exe, headless: true });
try {
  for (const d of process.argv.slice(2).length ? process.argv.slice(2) : ['A', 'B', 'C', 'D']) {
    const page = await browser.newPage();
    await page.setViewport({ width: 1440, height: 900, deviceScaleFactor: 2 });
    await page.goto(`http://127.0.0.1:47811/proto.html?d=${d}`, { waitUntil: 'networkidle0' });
    await page.waitForSelector('body[data-ready="1"]', { timeout: 15000 });
    await new Promise((r) => setTimeout(r, 400));
    await page.screenshot({ path: `${out}-${d}.png` });
    console.log(d);
    await page.close();
  }
} finally { await browser.close(); }
