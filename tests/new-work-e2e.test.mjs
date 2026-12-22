/**
 * Deterministic smoke tests for the new-work interactive flow.
 *
 * Covers the parts a user actually touches: the serve-question decision page
 * (pick, re-roll + steer + re-deal, canon, tab close) driven through a real
 * browser by the scripted user bot, plus the offline fake image generator.
 * No LLM calls; a real Chromium via Playwright supplies full page fidelity
 * (heartbeats, re-roll reload, tab close). Kept OUT of `bun run test` like
 * live-e2e; run it with `bun run test:new-work-e2e`.
 *
 * The concept-seed direction roll (challengers, ASSIGNED INDEX, the no
 * PRODUCT.md gate) is pinned by the oracle corpus (tests/oracle, `seed-*`
 * cases) and is not repeated here.
 *
 * Both verbs (`serve-question`, `generate-image`) run through the engine
 * binary from tests/lib/engine-bin.mjs (IMPECCABLE_BIN or
 * skill/scripts/bin/<os>-<arch>/); the suite fails loudly without one.
 *
 * One-time setup:  npx playwright install chromium
 */

import { describe, it, before, after } from 'node:test';
import assert from 'node:assert/strict';
import { spawn, spawnSync } from 'node:child_process';
import { mkdtempSync, writeFileSync, mkdirSync, readFileSync, existsSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

import { runUserBot } from './new-work-e2e/user-bot.mjs';
import { ENGINE_MISSING_MESSAGE, engineEnv, findEngineBinary } from './lib/engine-bin.mjs';

const ROOT = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');
const ENGINE_BIN = findEngineBinary();
const CATALOG_DIR = path.join(ROOT, 'tests', 'fixtures', 'concept-catalog');

let playwright;
let browser;

before(async () => {
  if (!ENGINE_BIN) throw new Error(ENGINE_MISSING_MESSAGE);
  try {
    playwright = await import('playwright');
  } catch (err) {
    throw new Error(
      `Playwright is required for new-work-e2e tests (${err.message}). Run: npx playwright install chromium`,
    );
  }
  try {
    browser = await playwright.chromium.launch({ headless: true });
  } catch (err) {
    throw new Error(`Failed to launch Chromium (${err.message}). Run: npx playwright install chromium`);
  }
});

after(async () => {
  if (browser) await browser.close();
});

// --------------------------------------------------------------------------
// Workspace + serve-question helpers
// --------------------------------------------------------------------------
function makeWorkspace() {
  const dir = mkdtempSync(path.join(tmpdir(), 'new-work-e2e-'));
  writeFileSync(
    path.join(dir, 'PRODUCT.md'),
    '# Product\n\n## Register\n\nbrand\n\n## Platform\n\nweb\n',
  );
  return dir;
}

// serve-question writes its state under cwd; run everything from the workspace.
function run(args, cwd) {
  return new Promise((resolve) => {
    const child = spawn(ENGINE_BIN, ['serve-question', ...args], {
      cwd,
      env: engineEnv(ENGINE_BIN, { IMPECCABLE_QUESTION_FORCE: '1', IMPECCABLE_CATALOG_DIR: CATALOG_DIR }),
      stdio: ['ignore', 'pipe', 'pipe'],
    });
    let out = '';
    let err = '';
    child.stdout.on('data', (c) => { out += c; });
    child.stderr.on('data', (c) => { err += c; });
    child.on('exit', (code) => resolve({ code, out, err }));
  });
}

// A direction or surface round (a payload carrying buildPath) declares each
// card's kind, or --start refuses it. These fixtures exercise rendering, not
// identity, so a card without one takes the lead's or a dealt structure's.
function withCardKinds(payload) {
  if (!payload.buildPath) return payload;
  return { ...payload, options: payload.options.map((o, i) => (o.kind ? o : { ...o, kind: i === 0 ? 'assigned' : 'dealt' })) };
}

async function startDaemon(cwd, payload, key) {
  const payloadPath = path.join(cwd, `${key}.payload.json`);
  writeFileSync(payloadPath, JSON.stringify(withCardKinds(payload)));
  const started = await run(['--start', '--payload', payloadPath, '--no-open', '--key', key], cwd);
  assert.equal(started.code, 0, `--start failed: ${started.out} ${started.err}`);
  const url = started.out.match(/QUESTION URL: (\S+)/)?.[1];
  assert.ok(url, `no URL from --start: ${started.out}`);
  return { url, payloadPath, out: started.out };
}

// Poll --wait until it settles on a terminal exit code (0 answered, 2 gone,
// 4 page closed); loop while it reports WAITING (3).
async function waitLoop(cwd, key, { poll = 30, max = 20 } = {}) {
  for (let i = 0; i < max; i++) {
    const res = await run(['--wait', '--key', key, '--poll', String(poll)], cwd);
    if (res.code !== 3) return res;
  }
  throw new Error('waitLoop exceeded max iterations');
}

async function stopDaemon(cwd, key) {
  await run(['--stop', '--key', key], cwd).catch(() => {});
}

function makeFakeImage(cwd, prompt, outName) {
  const out = path.join(cwd, outName);
  const res = spawnSyncGen(prompt, out);
  assert.equal(res.status, 0, `generate-image fake failed: ${res.stderr}`);
  return out;
}

function spawnSyncGen(prompt, out, size = null) {
  const args = ['generate-image', '--prompt', prompt, '--out', out];
  if (size) args.push('--size', size);
  return spawnSync(ENGINE_BIN, args, {
    env: engineEnv(ENGINE_BIN, { IMPECCABLE_IMAGE_GEN_FAKE: '1' }),
    encoding: 'buffer',
  });
}

// --------------------------------------------------------------------------
// serve-question interactive cycles
// --------------------------------------------------------------------------
describe('new-work-e2e: serve-question decision page', () => {
  const WIDE = { width: 1440, height: 900 };
  const PHONE = { width: 390, height: 844 };
  const wireframe = (label) => ({ regions: [{ label, x: 0, y: 0, w: 12, h: 10 }] });
  const answerOf = (out) => JSON.parse(out.match(/ANSWER: (\{.*\})/)[1]);
  const text = (page, selector) => page.$eval(selector, (el) => el.textContent);
  // Where everything a card owns sits, plus the row under the cards: a
  // control that moves any of it has reflowed the page.
  const layout = (page) => page.$$eval('.card > .pic, .card h2, .card > .body, #ask', (els) => els.map((el) => {
    const r = el.getBoundingClientRect();
    return [r.x + scrollX, r.y + scrollY, r.width, r.height].map(Math.round).join(' ');
  }));
  const focused = (page) => page.evaluate(() => {
    const el = document.activeElement;
    return (el.closest('.card')?.dataset.id || '') + ' ' + el.className;
  });

  it('renders a system-font page without font or external requests', async () => {
    const cwd = makeWorkspace();
    const key = 'system-fonts';
    const context = await browser.newContext({ colorScheme: 'light' });
    const externalRequests = [];
    const fontResponses = [];
    try {
      const { url } = await startDaemon(cwd, {
        title: 'Choose the visual world',
        options: [{ id: 'assigned', label: 'Local typography' }],
        buildPath: { value: 'code', toggle: true },
      }, key);
      const origin = new URL(url).origin;
      await context.route('**/*', (route) => {
        if (new URL(route.request().url()).origin !== origin) {
          externalRequests.push(route.request().url());
          return route.abort();
        }
        return route.continue();
      });
      const page = await context.newPage();
      page.on('response', (response) => {
        if (response.request().resourceType() === 'font') {
          fontResponses.push({ url: response.url(), status: response.status(), type: response.headers()['content-type'] });
        }
      });
      await page.goto(url);
      const appearance = await page.evaluate(async () => {
        await document.fonts.ready;
        return {
          fonts: document.fonts.size,
          family: getComputedStyle(document.body).fontFamily,
          scheme: getComputedStyle(document.documentElement).colorScheme,
          logoPaths: document.querySelectorAll('.brand-logo path').length,
          logoText: document.querySelectorAll('.brand-logo text').length,
          heading: document.querySelector('h1').textContent,
        };
      });
      assert.equal(appearance.fonts, 0, 'no custom font faces');
      assert.match(appearance.family, /^system-ui,/);
      assert.equal(appearance.scheme, 'light', 'the page keeps its light appearance under a light OS preference');
      assert.ok(appearance.logoPaths > 2, 'the brand mark and wordmark are vector outlines');
      assert.equal(appearance.logoText, 0, 'the logo does not depend on a font');
      assert.equal(appearance.heading, 'Choose the visual world');
      await page.getByRole('img', { name: 'Impeccable', exact: true }).waitFor();
      assert.deepEqual(externalRequests, [], 'the page must not request third-party resources');
      assert.deepEqual(fontResponses, [], 'no bundled or remote font downloads');
    } finally {
      await context.close();
      await stopDaemon(cwd, key);
      rmSync(cwd, { recursive: true, force: true });
    }
  });

  it('(a) Build this one returns the option, hero/board fields, and the CHOSEN CARD directive', async () => {
    const cwd = makeWorkspace();
    const key = 'pick';
    const hero = makeFakeImage(cwd, 'Fillmore handbill hero', 'hero.png');
    const board = makeFakeImage(cwd, 'Fillmore handbill board', 'board.png');
    const payload = {
      title: 'Choose the visual world',
      question: 'The roll assigned Fillmore Handbill.',
      options: [
        { id: 'assigned', label: 'Fillmore Handbill', kicker: 'THE ROLL', hero, board },
        { id: 'challenger-teletext', label: 'Teletext Service', body: 'block-mosaic pages' },
      ],
      reroll: true,
      canon: true,
      steer: true,
    };
    await startDaemon(cwd, payload, key);
    try {
      // Words left in the row's box belong to "three more", not to a build.
      const bot = await runUserBot({
        workspaceDir: cwd, key, browser,
        policy: [{ pick: 'assigned', steer: 'warmer palette' }],
      });
      assert.equal(bot.results[0].action, 'pick');
      const collected = await waitLoop(cwd, key);
      assert.equal(collected.code, 0, collected.out);
      assert.match(collected.out, /ANSWER: /);
      const answer = answerOf(collected.out);
      assert.equal(answer.optionId, 'assigned');
      assert.equal(answer.steer, '', 'a plain build carries no words');
      assert.ok(answer.hero, 'answer carries the chosen hero path');
      assert.ok(answer.board, 'answer carries the chosen board path');
      assert.match(collected.out, /CHOSEN CARD:/);
    } finally {
      await stopDaemon(cwd, key);
      rmSync(cwd, { recursive: true, force: true });
    }
  });

  it('(a2) Change it takes the words in place, moves nothing, and builds that option with them', async () => {
    const cwd = makeWorkspace();
    const key = 'change';
    const payload = {
      options: [
        { id: 'tin', label: 'Tin label', thesis: 'Like the label on a tin of good sardines.', wireframe: wireframe('label') },
        { id: 'zine', label: 'Photocopied zine', thesis: 'Like a homemade zine. Loud, young and a bit messy on purpose.', wireframe: wireframe('cover') },
        { id: 'usual', label: 'The usual', thesis: 'What most magazine shops look like. Clear, and everyone knows how to use it.', wireframe: wireframe('grid') },
      ],
      reroll: true, steer: true,
    };
    const { url } = await startDaemon(cwd, payload, key);
    const context = await browser.newContext({ viewport: WIDE });
    try {
      const page = await context.newPage();
      await page.goto(url, { waitUntil: 'load' });
      assert.equal(await text(page, 'h1'), 'Pick a look', 'a round without a title gets the plain one');
      const zine = '.card[data-id="zine"]';
      const before = await layout(page);
      assert.equal(before.length, 10, 'three cards and the row under them are measured');
      await page.click(`${zine} .change`);
      assert.equal(await focused(page), 'zine field what', 'the text box takes the keyboard');
      assert.equal(await page.getAttribute(`${zine} .what`, 'placeholder'), 'What should change? Like “calmer colors”');
      assert.ok(!(await page.locator(`${zine} .choose`).isVisible()), 'the box stands where the sentence and buttons were');
      assert.ok(await page.locator(`${zine} .send`).isVisible());
      assert.deepEqual(await layout(page), before, 'opening the box moves no card and not the row below');
      // An empty box builds nothing; Escape goes back to where the person was.
      await page.keyboard.press('Enter');
      assert.equal(await focused(page), 'zine field what');
      await page.keyboard.press('Escape');
      assert.equal(await focused(page), 'zine btn bare change', 'Escape hands the keyboard back to Change it');
      assert.ok(await page.locator(`${zine} .choose`).isVisible());
      assert.deepEqual(await layout(page), before, 'going back moves nothing either');
      await page.click(`${zine} .change`);
      await page.click(`${zine} .back`);
      assert.equal(await focused(page), 'zine btn bare change', 'Back does the same');
      await page.click(`${zine} .change`);
      await page.fill(`${zine} .what`, 'calmer colors');
      await page.click(`${zine} .send`);
      await page.waitForSelector('body.picked');
      assert.equal(await text(page, 'h1'), 'Photocopied zine it is.');
      assert.equal(await text(page, '#sub'), 'Your agent is building it now. You can close this tab.');
      assert.equal(await page.evaluate(() => document.activeElement.id), 'title', 'the keyboard lands on what happened');
      assert.deepEqual(await page.$$eval('.card', (cards) => cards.map((c) => c.dataset.id)), ['zine'], 'the chosen picture stands alone');
      assert.ok(await page.locator(`${zine} .pic`).isVisible());
      assert.equal(await page.locator('button:visible, textarea:visible, input:visible').count(), 0, 'nothing is left to press');
      const collected = await waitLoop(cwd, key);
      assert.equal(collected.code, 0, collected.out);
      const answer = answerOf(collected.out);
      assert.equal(answer.optionId, 'zine', 'the change builds the option it was typed on');
      assert.equal(answer.steer, 'calmer colors');
    } finally {
      await context.close();
      await stopDaemon(cwd, key);
      rmSync(cwd, { recursive: true, force: true });
    }
  });

  it('(b) three more with words keeps the server alive; --update draws the next round; the next pick is terminal', async () => {
    const cwd = makeWorkspace();
    const key = 'reroll';
    const payload1 = {
      title: 'Choose the visual world',
      options: [
        { id: 'assigned', label: 'First Hand', kicker: 'THE ROLL' },
        { id: 'challenger-a', label: 'Alt One' },
      ],
      reroll: true, steer: true, canon: true,
    };
    const payload2 = {
      title: 'Choose the visual world',
      options: [
        { id: 'assigned', label: 'Second Hand', kicker: 'THE ROLL' },
        { id: 'challenger-b', label: 'Alt Two' },
      ],
      reroll: true, steer: true,
    };
    await startDaemon(cwd, payload1, key);
    try {
      // Bot drives the whole page: type the words and ask for three more,
      // then, after the page reloads into the next round, pick a card.
      const botPromise = runUserBot({
        workspaceDir: cwd, key, browser,
        policy: [{ reroll: true, steer: 'colder, more restraint' }, { pick: 'assigned' }],
      });

      // First answer: the re-roll. Server must stay alive afterwards.
      const first = await waitLoop(cwd, key);
      assert.equal(first.code, 0, first.out);
      assert.match(first.out, /"optionId":"reroll"/);
      assert.match(first.out, /colder, more restraint/);
      assert.ok(existsSync(path.join(cwd, '.impeccable', 'questions', `${key}.state.json`)),
        'server state file survives a re-roll');

      // Deliver the next round; the live page reloads itself.
      const nextPayloadPath = path.join(cwd, 'next.json');
      writeFileSync(nextPayloadPath, JSON.stringify(payload2));
      const updated = await run(['--update', '--key', key, '--payload', nextPayloadPath], cwd);
      assert.equal(updated.code, 0, updated.out);

      // Second answer: the terminal pick on the next round.
      const second = await waitLoop(cwd, key);
      assert.equal(second.code, 0, second.out);
      assert.match(second.out, /"optionId":"assigned"/);

      const bot = await botPromise;
      assert.equal(bot.results[0].action, 'reroll');
      assert.ok(bot.results[0].reloaded, 'page reloaded into the next round');
      assert.equal(bot.results[1].action, 'pick');

      // Terminal pick cleans the state file up.
      assert.ok(!existsSync(path.join(cwd, '.impeccable', 'questions', `${key}.state.json`)),
        'terminal pick removes the server state file');
    } finally {
      await stopDaemon(cwd, key);
      rmSync(cwd, { recursive: true, force: true });
    }
  });

  it('(c) Build the usual instead returns optionId canon and prints the CANON CHOSEN directive', async () => {
    const cwd = makeWorkspace();
    const key = 'canon';
    const payload = {
      title: 'Choose the visual world',
      options: [{ id: 'assigned', label: 'Fillmore Handbill', kicker: 'THE ROLL' }],
      reroll: true, canon: true, steer: true,
    };
    const { url } = await startDaemon(cwd, payload, key);
    const context = await browser.newContext({ viewport: WIDE });
    try {
      const page = await context.newPage();
      await page.goto(url, { waitUntil: 'load' });
      assert.equal(await text(page, '#canon'), 'Build the usual instead');
      await page.click('#canon');
      await page.waitForSelector('body.picked');
      assert.equal(await text(page, 'h1'), 'The usual it is.');
      const collected = await waitLoop(cwd, key);
      assert.equal(collected.code, 0, collected.out);
      assert.match(collected.out, /"optionId":"canon"/);
      assert.match(collected.out, /CANON CHOSEN:/);
    } finally {
      await context.close();
      await stopDaemon(cwd, key);
      rmSync(cwd, { recursive: true, force: true });
    }
  });

  it('(d) closing the tab makes --wait exit 4 PAGE CLOSED', async () => {
    const cwd = makeWorkspace();
    const key = 'close';
    const payload = {
      title: 'Choose the visual world',
      options: [{ id: 'assigned', label: 'Fillmore Handbill', kicker: 'THE ROLL' }],
      reroll: true, steer: true,
    };
    await startDaemon(cwd, payload, key);
    try {
      const bot = await runUserBot({ workspaceDir: cwd, key, browser, policy: [{ close: true }] });
      assert.equal(bot.results[0].action, 'close');
      assert.ok(bot.results[0].beat > 0, 'a heartbeat landed before the tab closed');
      // --wait must observe the stale heartbeat and report the closed page.
      const res = await run(['--wait', '--key', key, '--poll', '120'], cwd);
      assert.equal(res.code, 4, `expected exit 4, got ${res.code}: ${res.out}`);
      assert.match(res.out, /PAGE CLOSED/);
    } finally {
      await stopDaemon(cwd, key);
      rmSync(cwd, { recursive: true, force: true });
    }
  });

  it('(e) a round written for the older page draws plainly: no declined cards, no spec lines, the usual last', async () => {
    const cwd = makeWorkspace();
    const key = 'oldstyle';
    const hero = makeFakeImage(cwd, 'declined hero', 'declined-hero.png');
    const winnerHero = makeFakeImage(cwd, 'winner hero', 'winner-hero.png');
    const payload = {
      title: 'Choose the visual world',
      question: 'The roll assigned The Seedsman Catalog. Keep it, take an alternate, or re-roll.',
      buildPath: { value: 'code', toggle: true },
      options: [
        {
          id: 'assigned', label: 'The Seedsman Catalog', kicker: 'THE ROLL', lineage: 'Mail-order seed catalogs',
          thesis: 'Every page is a seed packet.', palette: ['#1a3a2e', '#f2ede2'], materials: ['chromolitho'],
          viewport: 'A full-width packet front.', case: 'Growers know packets.', risk: 'Tips into costume.',
          raised: [{ from: 'challenger-deepsea', raise: 'The catalog now owns its whole viewport.' }],
        },
        // Declined dealt before a competitive card on purpose: payload order
        // cannot bring a turned-down option onto the page.
        {
          id: 'challenger-deepsea', label: 'Deep Sea Survey', verdict: 'declined',
          case: 'Fuses poorly.', kept: 'Total environmental commitment.', hero,
          sketch: '.impeccable/sketches/challenger-deepsea.webp',
        },
        { id: 'challenger-waxprint', label: 'Wax Print Market', verdict: 'competitive', body: 'Market cloth, repeated and loud.', hero: winnerHero },
      ],
      reroll: { registers: ['safer', 'bolder'] }, steer: true,
      canon: true,
      canonCard: { label: 'The category standard', thesis: 'What the category ships.' },
    };
    const { url } = await startDaemon(cwd, payload, key);
    const context = await browser.newContext({ viewport: WIDE });
    try {
      const page = await context.newPage();
      await page.goto(url, { waitUntil: 'load' });
      await page.waitForSelector('button.choose');
      const cards = await page.$$eval('article.card', (els) => els.map((c) => ({
        id: c.dataset.id,
        canon: c.classList.contains('canon'),
        name: c.querySelector('h2').textContent,
        says: c.querySelector('p.thesis').textContent,
        build: [...c.querySelectorAll('button.choose')].map((b) => b.dataset.id + ':' + b.textContent),
      })));
      assert.deepEqual(cards, [
        { id: 'assigned', canon: false, name: 'The Seedsman Catalog', says: 'Every page is a seed packet.', build: ['assigned:Build this one'] },
        { id: 'challenger-waxprint', canon: false, name: 'Wax Print Market', says: 'Market cloth, repeated and loud.', build: ['challenger-waxprint:Build this one'] },
        { id: 'canon', canon: true, name: 'The category standard', says: 'What the category ships.', build: ['canon:Build this one'] },
      ], 'contenders, then the usual; the declined option is not drawn');
      const read = await page.evaluate(() => document.body.innerText);
      for (const gone of ['THE ROLL', 'Mail-order', 'chromolitho', 'Risk', 'First viewport', 'The case', 'Improved by', 'Deep Sea', 'Declined', 'Adopt anyway', 'Play it straight', 'Safer', 'Bolder', 'Re-roll', 'Comp first', 'Code first', 'Details', '—']) {
        assert.ok(!read.includes(gone), `still on the page: ${gone}`);
      }
      assert.equal(await text(page, '#sub'), payload.question);
      assert.equal(await page.locator('#build-path, .bp-opt, #reroll-safer, #reroll-bolder, .chip, .kicker, .swatches').count(), 0);
      // Only the build button is filled; everything else stays quiet.
      const filled = await page.$$eval('.card[data-id="assigned"] button, #ask button', (buttons) => buttons
        .filter((b) => b.checkVisibility({ visibilityProperty: true }) && getComputedStyle(b).backgroundColor !== 'rgba(0, 0, 0, 0)' && getComputedStyle(b).color !== getComputedStyle(document.body).color)
        .map((b) => b.textContent.trim()));
      assert.deepEqual(filled, ['Build this one'], 'one filled button per card');
      // Catalog art says what it is under the picture; nothing sits on it.
      const wax = '.card[data-id="challenger-waxprint"]';
      assert.equal(await text(page, `${wax} > .pic + .cap`), 'Inspiration, not your page');
      assert.equal(await page.$$eval(`${wax} > .pic > *`, (els) => els.filter((el) => el.checkVisibility()).map((el) => el.tagName).join()), 'IMG', 'the picture holds the image and nothing over it');
      assert.equal(await page.locator('.card[data-id="canon"] > .pic').count(), 0, 'no picture, none drawn');
      assert.ok(!(await page.locator('.card[data-id="canon"] .larger').count()), 'and nothing to enlarge');
      // Not drawn is not refused: an older page, or an agent's own client,
      // can still answer with a declined option's id.
      await page.evaluate(() => fetch('/answer' + keyQ, { method: 'POST', headers: { 'content-type': 'application/json' }, body: JSON.stringify({ optionId: 'challenger-deepsea', steer: '' }) }));
      const collected = await waitLoop(cwd, key);
      assert.equal(collected.code, 0, collected.out);
      assert.equal(answerOf(collected.out).optionId, 'challenger-deepsea');
      assert.match(collected.out, /CHOSEN CARD:/, 'and it is collected as the card it is');
    } finally {
      await context.close();
      await stopDaemon(cwd, key);
      rmSync(cwd, { recursive: true, force: true });
    }
  });

  it('(e1) a comp that never arrives gives way to its inspiration, said under it, or to no picture', async () => {
    const cwd = makeWorkspace();
    const key = 'missing-comp';
    const board = makeFakeImage(cwd, 'board fallback', 'board-fallback.png');
    const dir = path.join(cwd, '.impeccable', 'mocks', 'decision');
    const payload = {
      title: 'Choose the visual world',
      options: [
        {
          id: 'assigned', label: 'Shotengai Chalkboard', kicker: 'THE ROLL',
          thesis: 'A hand-lettered neighborhood noticeboard.',
          comp: path.join(dir, 'missing.webp'),
        },
        { id: 'board-only', label: 'Board Fallback', board, comp: path.join(dir, 'board-missing.webp') },
      ],
      reroll: true,
      steer: true,
    };
    const { url } = await startDaemon(cwd, payload, key);
    const context = await browser.newContext({ viewport: WIDE });
    try {
      await context.addInitScript(() => {
        const realNow = Date.now.bind(Date);
        let offset = 0;
        Date.now = () => realNow() + offset;
        window.__advanceDecisionClock = (ms) => { offset += ms; };
      });
      const page = await context.newPage();
      // Missing comps intentionally keep polling; load need not settle while
      // these requests are in flight. Assert the rendered UI instead.
      await page.goto(url, { waitUntil: 'domcontentloaded' });
      await page.waitForSelector('.card[data-id="assigned"] > .pic.comp.pending');
      assert.equal(await text(page, '.card[data-id="assigned"] .pic .wait'), 'Drawing…');
      assert.ok(!(await page.locator('.card[data-id="assigned"] .larger').isVisible()), 'nothing to enlarge until it is drawn');
      const motion = await page.$eval('.card[data-id="assigned"] > .pic', (el) => {
        const fade = getComputedStyle(el, '::after');
        return { name: fade.animationName, background: getComputedStyle(el).backgroundImage };
      });
      assert.deepEqual(motion, { name: 'drawing', background: 'none' }, 'the wait is a soft fade, never a travelling sheen');

      await page.evaluate(() => window.__advanceDecisionClock(241000));
      await page.waitForFunction(() => !document.querySelector('.card[data-id="assigned"] > .pic'), null, { timeout: 6000 });
      await page.waitForSelector('.card[data-id="board-only"] > .pic.stand-in');
      assert.equal(await text(page, '.card[data-id="assigned"] p.thesis'), 'A hand-lettered neighborhood noticeboard.', 'the card stands on its words');
      assert.ok(await page.locator('.card[data-id="assigned"] button.choose').isEnabled());
      assert.equal(await text(page, '.card[data-id="board-only"] > .pic + .cap'), 'Inspiration, not your page');
      assert.match(await page.getAttribute('.card[data-id="board-only"] img.comp', 'src'), /^\/img\/\d+$/, 'the stand-in is the board');

      // The real comp still swaps in whenever it lands, and the caption goes.
      mkdirSync(dir, { recursive: true });
      makeFakeImage(dir, 'board comp at last', 'board-missing.webp');
      await page.waitForSelector('.card[data-id="board-only"] > .pic.comp:not(.stand-in):not(.pending)', { timeout: 15000 });
      assert.equal(await page.locator('.card[data-id="board-only"] .cap').count(), 0);
    } finally {
      await context.close();
      await stopDaemon(cwd, key);
      rmSync(cwd, { recursive: true, force: true });
    }
  });

  it('(e2) a comp arrives into its placeholder, shows whole, and stands alone after the pick', async () => {
    const cwd = makeWorkspace();
    const key = 'comp';
    const dir = path.join(cwd, '.impeccable', 'mocks', 'decision');
    const payload = {
      title: 'Choose the visual world',
      options: [
        { id: 'assigned', label: 'The Ledger Spine', thesis: 'An alphabetical spine.', comp: '.impeccable/mocks/decision/assigned.svg', html: '.impeccable/mocks/decision/assigned.html' },
        { id: 'alt', label: 'The Switchboard', comp: '.impeccable/mocks/decision/alt.png' },
      ],
    };
    const { url } = await startDaemon(cwd, payload, key);
    const context = await browser.newContext({ viewport: WIDE });
    try {
      const page = await context.newPage();
      await page.goto(url, { waitUntil: 'domcontentloaded' });
      const pic = '.card[data-id="assigned"] > .pic';
      await page.waitForSelector(`${pic}.comp.pending`);
      assert.equal(await page.locator('.pic.html').count(), 0, 'a comp wins over the sketch');
      mkdirSync(dir, { recursive: true });
      assert.equal(spawnSyncGen('ledger spine comp', path.join(dir, 'assigned.svg'), '600x900').status, 0);
      await page.waitForSelector(`${pic}:not(.pending) img.comp:not([hidden])`, { timeout: 15000 });
      const shape = await page.$eval(`${pic} img.comp`, (img) => {
        const box = img.parentElement.getBoundingClientRect();
        return { natural: img.naturalWidth / img.naturalHeight, drawn: box.width / box.height, portrait: img.parentElement.classList.contains('portrait') };
      });
      assert.ok(Math.abs(shape.natural - shape.drawn) < 0.01, `the picture takes the comp's own shape (${shape.natural} vs ${shape.drawn})`);
      assert.ok(shape.portrait, 'a tall comp stays narrow rather than towering');
      assert.ok(await page.$('.card[data-id="alt"] > .pic.pending'), 'the other option keeps waiting');
      // Larger steps only through what is drawn.
      await page.click(`${pic}`);
      await page.waitForSelector('#big[open]');
      assert.equal(await text(page, '#bigname'), 'The Ledger Spine');
      assert.ok(!(await page.locator('#bignext').isVisible()), 'one picture drawn, nothing to step to');
      assert.match(await page.getAttribute('#stage .bigitem.on img', 'src'), /\/img\/\d+\?t=\d+$/);
      await page.click('#bigbuild');
      await page.waitForSelector('body.picked');
      assert.equal(await text(page, 'h1'), 'The Ledger Spine it is.');
      assert.ok(!(await page.locator('#big').isVisible()));
      assert.ok(await page.locator(`${pic} img.comp`).isVisible(), 'its picture stays');
      const collected = await waitLoop(cwd, key, { poll: 10 });
      assert.equal(collected.code, 0, collected.out);
      assert.equal(answerOf(collected.out).comp, '.impeccable/mocks/decision/assigned.svg');
      assert.match(collected.out, /CHOSEN COMP:/);
    } finally {
      await context.close();
      await stopDaemon(cwd, key);
      rmSync(cwd, { recursive: true, force: true });
    }
  });

  it('(e3) words in the row go out as three more; the register buttons are gone and the server still takes a register', async () => {
    const cwd = makeWorkspace();
    const key = 'registers';
    const payload = {
      title: 'Choose the visual world',
      options: [{ id: 'assigned', label: 'The Seedsman Catalog', kicker: 'THE ROLL' }],
      reroll: { registers: ['safer', 'bolder'] },
      steer: true,
    };
    const { url } = await startDaemon(cwd, payload, key);
    const context = await browser.newContext({ viewport: WIDE });
    try {
      const page = await context.newPage();
      await page.goto(url, { waitUntil: 'load' });
      assert.equal(await page.locator('#reroll-safer, #reroll-bolder').count(), 0, 'calmer and bolder are words in the box now');
      assert.equal(await text(page, '#reroll'), 'Show me three more');
      assert.equal(await page.getAttribute('#steer', 'placeholder'), 'Or describe three different ones, like “calmer” or “bolder”');
      // Send with nothing typed asks for nothing.
      await page.click('#ask .send');
      assert.equal(await page.evaluate(() => document.activeElement.id), 'steer');
      await page.fill('#steer', 'bolder');
      await page.keyboard.press('Enter');
      await page.waitForSelector('.card.skeleton');
      assert.equal(await text(page, 'h1'), 'Drawing three more…');
      assert.equal(await text(page, '#sub'), 'You said: “bolder”');
      assert.equal(await text(page, '.card.skeleton .pic'), 'Drawing…');
      const first = await waitLoop(cwd, key);
      assert.equal(first.code, 0, first.out);
      assert.deepEqual(answerOf(first.out), { optionId: 'reroll', steer: 'bolder' });
      // An older page, or an agent's own client, may still name a register.
      const nextPayloadPath = path.join(cwd, 'next.json');
      writeFileSync(nextPayloadPath, JSON.stringify(payload));
      assert.equal((await run(['--update', '--key', key, '--payload', nextPayloadPath], cwd)).code, 0);
      await page.waitForSelector('button.choose');
      await page.evaluate(() => fetch('/answer' + keyQ, { method: 'POST', headers: { 'content-type': 'application/json' }, body: JSON.stringify({ optionId: 'reroll', steer: '', register: 'bolder' }) }));
      const second = await waitLoop(cwd, key);
      assert.equal(second.code, 0, second.out);
      assert.equal(answerOf(second.out).register, 'bolder', 'the answer names the requested register');
      assert.match(second.out, /REGISTER: .*bolder/, 'the register directive tells the agent to re-run the seed');
    } finally {
      await context.close();
      await stopDaemon(cwd, key);
      rmSync(cwd, { recursive: true, force: true });
    }
  });

  it('(e4) followup keeps the page open: direction pick, then the execution-contract round', async () => {
    const cwd = makeWorkspace();
    const key = 'followup';
    const directionRound = {
      title: 'Choose the visual world',
      options: [{ id: 'assigned', label: 'The Seedsman Catalog', kicker: 'THE ROLL' }],
      reroll: true, steer: true,
      followup: true,
    };
    const buildPathRound = {
      title: 'How should it be built?',
      question: 'Same direction, two execution contracts. Pick where the risk goes.',
      options: [
        { id: 'comp-led', label: 'Comp-led', kicker: 'BOLD', thesis: 'A first-viewport comp leads and the build matches it.', risk: 'Fix rounds expected; motion arrives last.' },
        { id: 'code-led', label: 'Code-led', kicker: 'CRAFTED', thesis: 'Code authors the page; the boards calibrate it.', risk: 'Composition stays closer to convention.' },
      ],
    };
    const { url } = await startDaemon(cwd, directionRound, key);
    const context = await browser.newContext({ viewport: WIDE });
    try {
      const page = await context.newPage();
      await page.goto(url, { waitUntil: 'load' });
      await page.waitForSelector('button.choose');
      await page.click('.card[data-id="assigned"] button.choose');

      // First answer: the direction. Not terminal, and it says so.
      const first = await waitLoop(cwd, key);
      assert.equal(first.code, 0, first.out);
      const firstAnswer = answerOf(first.out);
      assert.equal(firstAnswer.optionId, 'assigned');
      assert.equal(firstAnswer.followup, true, 'the answer marks the page as still open');
      assert.match(first.out, /FOLLOWUP OPEN:/, 'the directive tells the agent to send the next round');
      assert.ok(existsSync(path.join(cwd, '.impeccable', 'questions', `${key}.state.json`)),
        'server state file survives a followup pick');

      // The page waits for the next round instead of saying goodbye.
      await page.waitForSelector('.card.skeleton');
      assert.equal(await text(page, 'h1'), 'The Seedsman Catalog it is.');
      assert.equal(await text(page, '#sub'), 'The next choice is on its way.');

      // Deliver the execution-contract round; the page reloads into it.
      const nextPayloadPath = path.join(cwd, 'build-path.json');
      writeFileSync(nextPayloadPath, JSON.stringify(buildPathRound));
      const updated = await run(['--update', '--key', key, '--payload', nextPayloadPath], cwd);
      assert.equal(updated.code, 0, updated.out);
      await page.waitForSelector('.card[data-id="code-led"]');
      await page.click('.card[data-id="code-led"] button.choose');

      // Second answer: terminal, state cleaned up.
      const second = await waitLoop(cwd, key);
      assert.equal(second.code, 0, second.out);
      const secondAnswer = answerOf(second.out);
      assert.equal(secondAnswer.optionId, 'code-led');
      assert.equal(secondAnswer.followup, undefined, 'the build-path round is terminal');
      assert.ok(!existsSync(path.join(cwd, '.impeccable', 'questions', `${key}.state.json`)),
        'the terminal pick removes the server state file');
    } finally {
      await context.close();
      await stopDaemon(cwd, key);
      rmSync(cwd, { recursive: true, force: true });
    }
  });

  it('(h) the build-path switch is not drawn; the server still takes a flip, surfaces it through --wait, and carries it on the answer', async () => {
    const cwd = makeWorkspace();
    const key = 'bptoggle';
    const payload = {
      title: 'Choose the structure',
      buildPath: { value: 'code', toggle: true },
      steer: true,
      options: [
        {
          id: 'assigned', label: 'The Ledger Spine', kicker: 'THE ROLL',
          comp: '.impeccable/mocks/decision/assigned.webp',
          wireframe: { regions: [{ label: 'rail', x: 0, y: 0, w: 3, h: 10 }, { label: 'rows', x: 3, y: 0, w: 9, h: 10 }] },
        },
      ],
    };
    const { url } = await startDaemon(cwd, payload, key);
    const context = await browser.newContext({ viewport: WIDE });
    try {
      const page = await context.newPage();
      await page.goto(url, { waitUntil: 'load' });
      assert.equal(await page.locator('#build-path, .bp-opt, #bp-confirm').count(), 0, 'nobody choosing a look can answer picture-first or code-first');
      assert.equal(await page.$('.pic.comp'), null, 'a code-led round never waits on its reserve comp');
      assert.ok(await page.$('.pic.wire'), 'it draws the layout');
      assert.equal(await page.locator('#steer').count(), 0, 'words with no three-more to carry them are not asked for');
      await page.evaluate(() => fetch('/build-path' + keyQ, { method: 'POST', headers: { 'content-type': 'application/json' }, body: JSON.stringify({ value: 'comp' }) }));
      const flipped = await waitLoop(cwd, key, { poll: 10 });
      assert.equal(flipped.code, 0, flipped.out);
      assert.match(flipped.out, /BUILD PATH FLIPPED: comp/, 'the flip surfaces through --wait');
      assert.doesNotMatch(flipped.out, /ANSWER:/, 'a flip is not an answer');
      await page.click('.card[data-id="assigned"] button.choose');
      const collected = await waitLoop(cwd, key, { poll: 10 });
      assert.equal(collected.code, 0, collected.out);
      const answer = answerOf(collected.out);
      assert.equal(answer.buildPath, 'comp', 'the answer carries the flipped path');
      assert.equal(answer.buildPathFlipped, true, 'the answer marks the flip');
      assert.match(collected.out, /BUILD PATH: comp \(flipped/, 'the directive states session-only scope');
    } finally {
      await context.close();
      await stopDaemon(cwd, key);
      rmSync(cwd, { recursive: true, force: true });
    }
  });

  // HTML sketches: the code-led picture. The agent writes one first-viewport
  // file per card after serving; the page draws it as a skeleton, shows only
  // files written for this round, shows the file as written in the large
  // view, and the picked sketch rides the answer as the composition to build.
  const sketchHtml = (headline, copy) => `<!doctype html><html><head><meta charset="utf-8"><style>body{margin:0;height:900px;overflow:hidden;font-family:system-ui;background:#10161c;color:#edf1f4}h1{font-size:56px;margin:40px}p{font-size:15px;margin:0 40px}</style></head><body><h1>${headline}</h1><p>${copy}</p></body></html>`;
  const decisionDir = (cwd) => { const d = path.join(cwd, '.impeccable', 'mocks', 'decision'); mkdirSync(d, { recursive: true }); return d; };

  it('(s1) sketches land as skeletons, a stale one waits for its rewrite, Larger shows the file as written, and the pick carries it', async () => {
    const cwd = makeWorkspace();
    const key = 'sketches';
    const dir = decisionDir(cwd);
    // Left by an earlier round at a reused slot: the page must not show it.
    writeFileSync(path.join(dir, 'assigned.html'), sketchHtml('Last round', 'Old copy that must never show.'));
    const payload = {
      title: 'Choose the structure',
      buildPath: { value: 'code', toggle: true },
      options: [
        { id: 'assigned', label: 'Night timetable', kicker: 'THE ROLL', html: '.impeccable/mocks/decision/assigned.html', comp: '.impeccable/mocks/decision/assigned.webp' },
        { id: 'phone', label: 'Pocket ledger', html: '.impeccable/mocks/decision/phone.html', htmlFrame: '390x844' },
      ],
    };
    const { url, out: startOut } = await startDaemon(cwd, payload, key);
    const context = await browser.newContext({ viewport: WIDE });
    try {
      assert.match(startOut, /SKETCH STALE: [^\n]*assigned\.html/, '--start warns immediately about a pre-existing stale sketch');
      assert.doesNotMatch(startOut, /phone\.html/, '--start does not warn about a sketch not yet on disk');
      const page = await context.newPage();
      await page.goto(url, { waitUntil: 'load' });
      assert.equal(await page.$$eval('.pic.html', (els) => els.length), 2, 'both cards carry a sketch');
      assert.ok(await page.$('.card[data-id="phone"] > .pic.html.portrait'), 'a phone frame turns the picture portrait');
      const waiting = await run(['--wait', '--key', key, '--poll', '1'], cwd);
      assert.equal(waiting.code, 3, waiting.out);
      assert.match(waiting.out, /SKETCH STALE: [^\n]*assigned\.html/, 'the stale sketch is named');
      assert.ok(await page.$('.card[data-id="assigned"] > .pic.html.pending'), 'the stale sketch is not shown');
      assert.equal(await text(page, '.card[data-id="assigned"] .pic .wait'), 'Drawing…');
      writeFileSync(path.join(dir, 'assigned.html'), sketchHtml('Fleet overview', 'Body copy that becomes a bar.'));
      writeFileSync(path.join(dir, 'phone.html'), sketchHtml('Ledger', 'Phone copy.'));
      await page.waitForFunction(() => document.querySelectorAll('.pic.html.pending').length === 0, null, { timeout: 20000 });
      const frame = page.frames().find((f) => f.url().endsWith('/sketch/0'));
      assert.ok(frame, 'the sketch loads in its frame');
      const drawn = await frame.evaluate(() => ({ text: document.body.innerText, bars: document.querySelectorAll('span[style*="border-radius"]').length }));
      assert.match(drawn.text, /Fleet overview/, 'display type stays type');
      assert.doesNotMatch(drawn.text, /Body copy/, 'small copy becomes bars');
      assert.ok(drawn.bars > 0, 'the skeleton pass drew bars');
      // The frame is the whole first screen, scaled to the card.
      const fit = await page.$eval('.card[data-id="assigned"] > .pic', (pic) => {
        const f = pic.querySelector('iframe').getBoundingClientRect();
        const p = pic.getBoundingClientRect();
        return [Math.round(f.width - p.width), Math.round(f.height - p.height)];
      });
      assert.deepEqual(fit, [0, 0], 'the scaled frame fills its picture exactly');
      const raw = await context.request.get(new URL('/sketch/0?raw=1', url).href);
      assert.match(await raw.text(), /Body copy that becomes a bar/, 'raw serves the file as written');
      assert.match(raw.headers()['content-security-policy'], /script-src 'none'/, 'raw runs no script');
      await page.click('.card[data-id="assigned"] > .pic');
      await page.waitForSelector('#big[open]');
      assert.match(await page.getAttribute('#stage .bigitem.on iframe', 'src'), /^\/sketch\/0\?raw=1$/, 'the large view loads the file as written');
      assert.equal(await page.getAttribute('#stage .bigitem.on iframe', 'sandbox'), '', 'and runs nothing of it');
      await page.click('#bigclose');
      await page.click('.card[data-id="assigned"] button.choose');
      const collected = await waitLoop(cwd, key, { poll: 10 });
      assert.equal(collected.code, 0, collected.out);
      const answer = answerOf(collected.out);
      assert.equal(answer.html, '.impeccable/mocks/decision/assigned.html', 'the answer carries the picked sketch');
      assert.match(collected.out, /CHOSEN SKETCH:/, 'the sketch is named as the composition to build');
    } finally {
      await context.close();
      await stopDaemon(cwd, key);
      rmSync(cwd, { recursive: true, force: true });
    }
  });

  it('(s2) Larger shows each drawn picture whole with its bar under it; Previous, Next, arrows and Esc work; a phone has no large view', async () => {
    const cwd = makeWorkspace();
    const key = 'larger';
    const dir = decisionDir(cwd);
    const payload = {
      title: 'Pick a look for Cutting Board',
      options: [
        { id: 'tin', label: 'Tin label', thesis: 'Like the label on a tin of good sardines.', wireframe: wireframe('label') },
        { id: 'zine', label: 'Photocopied zine', thesis: 'Like a homemade zine.', html: '.impeccable/mocks/decision/zine.html' },
        { id: 'words', label: 'Words only', thesis: 'No picture for this one.' },
        { id: 'usual', label: 'The usual', thesis: 'What most magazine shops look like.', wireframe: wireframe('grid') },
      ],
      reroll: true, steer: true,
    };
    const { url } = await startDaemon(cwd, payload, key);
    const context = await browser.newContext({ viewport: WIDE });
    try {
      writeFileSync(path.join(dir, 'zine.html'), sketchHtml('Zine', 'Copy.'));
      const page = await context.newPage();
      await page.goto(url, { waitUntil: 'load' });
      await page.waitForSelector('.pic.html:not(.pending)', { timeout: 20000 });
      // Three across; the fourth wraps under the first; names share a line
      // whether or not a card has a picture.
      const at = await page.$$eval('.card', (cards) => cards.map((c) => { const r = c.querySelector('h2').getBoundingClientRect(); return [Math.round(r.x), Math.round(r.y)]; }));
      assert.ok(at[0][1] === at[1][1] && at[1][1] === at[2][1], `the first three names share a line: ${JSON.stringify(at)}`);
      assert.ok(at[0][0] < at[1][0] && at[1][0] < at[2][0]);
      assert.ok(at[3][0] === at[0][0] && at[3][1] > at[0][1], 'the fourth wraps under the first');
      assert.equal(await page.locator('.card[data-id="words"] .larger').count(), 0, 'no picture, no Larger');
      const before = await layout(page);

      await page.click('.card[data-id="tin"] .larger');
      await page.waitForSelector('#big[open]');
      const name = () => text(page, '#bigname');
      assert.equal(await name(), 'Tin label');
      assert.deepEqual(await page.$$eval('#bigbar button', (bs) => bs.map((b) => b.textContent.trim())), ['Previous', 'Next', 'Change it', 'Build this one', 'Close']);
      // Whole, as large as the window allows, with the bar under it.
      const fits = () => page.evaluate(() => {
        const item = document.querySelector('#stage .bigitem.on').getBoundingClientRect();
        const bar = document.getElementById('bigbar').getBoundingClientRect();
        return { inside: item.left >= 0 && item.top >= 0 && item.right <= innerWidth, under: bar.top >= item.bottom, onScreen: bar.bottom <= innerHeight, shape: item.width / item.height, tall: item.height };
      });
      const tin = await fits();
      assert.ok(tin.inside && tin.under && tin.onScreen, JSON.stringify(tin));
      assert.ok(Math.abs(tin.shape - 1.6) < 0.01 && tin.tall > 600, `the layout keeps its shape and uses the window: ${JSON.stringify(tin)}`);
      await page.keyboard.press('ArrowRight');
      assert.equal(await name(), 'Photocopied zine');
      const zine = await fits();
      assert.ok(zine.inside && zine.under && Math.abs(zine.shape - 1.6) < 0.01, JSON.stringify(zine));
      await page.click('#bignext');
      assert.equal(await name(), 'The usual', 'an option with no picture is stepped over');
      await page.click('#bignext');
      assert.equal(await name(), 'Tin label', 'Next comes round to the first');
      await page.click('#bigprev');
      assert.equal(await name(), 'The usual');
      await page.keyboard.press('ArrowLeft');
      assert.equal(await name(), 'Photocopied zine');
      await page.keyboard.press('Escape');
      await page.waitForSelector('#big:not([open])', { state: 'attached' });
      // The dialog's close event lands a task after it shuts.
      const handedBackTo = (id) => page.waitForFunction((want) => document.activeElement.matches('.larger') && document.activeElement.closest('.card').dataset.id === want, id, { timeout: 5000 });
      await handedBackTo('zine'); // Esc hands the keyboard back to the option that was showing
      assert.deepEqual(await layout(page), before, 'the large view moved nothing');

      // Change it from the large view lands in that card's text box.
      await page.click('.card[data-id="usual"] > .pic');
      await page.waitForSelector('#big[open]');
      assert.equal(await name(), 'The usual', 'a click on the picture opens it large');
      await page.click('#bigchange');
      await page.waitForSelector('#big:not([open])', { state: 'attached' });
      assert.equal(await focused(page), 'usual field what');
      await page.click('.card[data-id="usual"] .back');
      await page.click('.card[data-id="usual"] .larger');
      await page.click('#bigclose');
      await handedBackTo('usual'); // Close does what Esc does

      // A phone: one column, the picture already fills the width.
      await page.setViewportSize(PHONE);
      await page.waitForFunction(() => document.documentElement.scrollWidth <= innerWidth);
      const column = await page.$$eval('.card', (cards) => cards.map((c) => Math.round(c.getBoundingClientRect().x)));
      assert.equal(new Set(column).size, 1, 'one column');
      assert.equal(await page.locator('.larger:visible').count(), 0, 'no Larger on a phone');
      await page.click('.card[data-id="tin"] > .pic');
      assert.ok(!(await page.locator('#big').isVisible()), 'a tap on a picture opens nothing');
      const wide = await page.$eval('.card[data-id="tin"] > .pic', (el) => el.getBoundingClientRect().width / innerWidth);
      assert.ok(wide > 0.9, 'the picture fills the width');
      const phoneBefore = await layout(page);
      await page.click('.card[data-id="tin"] .change');
      assert.deepEqual(await layout(page), phoneBefore, 'Change it moves nothing on a phone either');
    } finally {
      await context.close();
      await stopDaemon(cwd, key);
      rmSync(cwd, { recursive: true, force: true });
    }
  });

  it('(g) a wireframe card draws its layout as the picture, with nothing laid over it', async () => {
    const cwd = makeWorkspace();
    const key = 'wire';
    const payload = {
      title: 'Choose the structure',
      options: [
        {
          id: 'assigned', label: 'The Ledger Spine', kicker: 'THE ROLL',
          viewport: 'An alphabetical spine with a sticky category rail.',
          wireframe: { cols: 12, rows: 10, regions: [
            { label: 'category rail', x: 0, y: 0, w: 3, h: 10, accent: true },
            { label: 'ledger rows', x: 3, y: 0, w: 9, h: 10 },
          ] },
        },
        { id: 'alt', label: 'The Switchboard', wireframe: { regions: [{ label: 'board', x: 0, y: 0, w: 12, h: 10 }] } },
      ],
      reroll: true,
      steer: true,
    };
    await startDaemon(cwd, payload, key);
    const state = JSON.parse(readFileSync(path.join(cwd, '.impeccable', 'questions', `${key}.state.json`), 'utf8'));
    const context = await browser.newContext({ viewport: WIDE });
    try {
      const page = await context.newPage();
      await page.goto(state.url, { waitUntil: 'load' });
      const regions = await page.$$eval('.card[data-id="assigned"] .wire-region', (els) => els.map((el) => el.textContent));
      assert.deepEqual(regions, ['category rail', 'ledger rows'], 'both wireframe regions render');
      assert.ok(await page.$('.card[data-id="assigned"] .wire-region.accent'), 'the accent region carries its class');
      assert.equal(await page.$$eval('.card[data-id="assigned"] > .pic > *', (els) => els.map((el) => el.className).join()), 'wire-field', 'no label or badge sits on the layout');
      assert.equal(await text(page, '.card[data-id="assigned"] p.thesis'), '', 'spec lines are not the sentence');
    } finally {
      await context.close();
      await stopDaemon(cwd, key);
      rmSync(cwd, { recursive: true, force: true });
    }
  });

  it('(f) catalog art that never loads leaves with its caption, and the card stays buildable', async () => {
    const cwd = makeWorkspace();
    const key = 'brokenart';
    const payload = {
      title: 'Choose the visual world',
      options: [
        {
          id: 'assigned', label: 'Broken Art Direction',
          thesis: 'The art is gone but the direction is not.',
          palette: ['#1a3a2e', '#f2ede2', '#c8452a'],
          // Port 1 refuses connections everywhere; the load fails offline
          // and deterministically, like a retired catalog URL in the field.
          hero: 'http://127.0.0.1:1/gone-hero.webp',
        },
        { id: 'alt', label: 'Layout Direction', wireframe: wireframe('page') },
      ],
      reroll: true, steer: true,
    };
    const { url } = await startDaemon(cwd, payload, key);
    const context = await browser.newContext({ viewport: WIDE });
    try {
      const page = await context.newPage();
      await page.goto(url, { waitUntil: 'load' });
      await page.waitForFunction(() => !document.querySelector('.card[data-id="assigned"] > .pic'));
      assert.equal(await page.locator('.card[data-id="assigned"] .cap').count(), 0, 'no caption for a picture that is not there');
      assert.ok(!(await page.locator('.card[data-id="assigned"] .larger').isVisible()), 'and nothing to enlarge');
      const names = await page.$$eval('.card h2', (els) => els.map((el) => Math.round(el.getBoundingClientRect().y)));
      assert.equal(names[0], names[1], 'its name still lines up with its neighbor');
      await page.click('.card[data-id="alt"] .larger');
      assert.ok(!(await page.locator('#bignext').isVisible()), 'the large view has only the drawn picture to show');
      await page.click('#bigclose');
      await page.click('.card[data-id="assigned"] button.choose');
      const collected = await waitLoop(cwd, key);
      assert.equal(answerOf(collected.out).optionId, 'assigned');
    } finally {
      await context.close();
      await stopDaemon(cwd, key);
      rmSync(cwd, { recursive: true, force: true });
    }
  });

  it('(g) a server that dies mid-wait stops the poll and names the failure', async () => {
    const cwd = makeWorkspace();
    const key = 'gonemid';
    const payload = {
      title: 'Choose the visual world',
      options: [
        { id: 'assigned', label: 'First Hand', kicker: 'THE ROLL' },
        { id: 'challenger-a', label: 'Alt One' },
      ],
      reroll: true, steer: true,
    };
    const { url } = await startDaemon(cwd, payload, key);
    const context = await browser.newContext();
    try {
      const page = await context.newPage();
      await page.goto(url, { waitUntil: 'load' });
      await page.click('#reroll');
      await page.waitForSelector('.card.skeleton');
      assert.equal(await page.locator('.card.skeleton').count(), 2, 'as many empty frames as there were cards');
      assert.equal(await text(page, '#sub'), '', 'no words were given, so none are quoted');
      // Collect the re-roll answer, then kill the daemon out from under the
      // still-open page: the poll must stop and say the page lost its
      // connection instead of waiting forever.
      const first = await waitLoop(cwd, key);
      assert.match(first.out, /"optionId":"reroll"/);
      await run(['--stop', '--key', key], cwd);
      await page.waitForSelector('.stall', { timeout: 30000 });
      assert.equal(await text(page, 'h1'), 'This page lost its connection.');
      assert.equal(await text(page, '.stall p'), 'Ask your agent to open it again, or tell it what you want in the chat.');
      assert.ok(await page.locator('.stall .reload').isEnabled(), 'a way out is offered');
    } finally {
      await context.close();
      await stopDaemon(cwd, key);
      rmSync(cwd, { recursive: true, force: true });
    }
  });

  it('(h) a round nobody delivers stops the poll at the deadline and says so', async () => {
    const cwd = makeWorkspace();
    const key = 'nodeal';
    const payload = {
      title: 'Choose the visual world',
      options: [{ id: 'assigned', label: 'First Hand', kicker: 'THE ROLL' }],
      reroll: true, steer: true, canon: true,
    };
    const { url } = await startDaemon(cwd, payload, key);
    const context = await browser.newContext();
    try {
      const page = await context.newPage();
      // Fake the page clock so the 10-minute delivery deadline is reachable;
      // the server keeps its real clock, so its own idle grace never fires.
      await page.clock.install();
      let beats = 0;
      page.on('request', (r) => { if (new URL(r.url()).pathname === '/heartbeat') beats += 1; });
      await page.goto(url, { waitUntil: 'load' });
      // Playwright actionability waits on rAF, which the fake clock owns, so
      // dispatch the click directly.
      await page.$eval('#reroll', (el) => el.click());
      // The controls must go quiet at the click itself: the POST round-trip
      // used to leave them live, and a second click posted another re-roll
      // that renewed the delivery deadline.
      assert.ok(await page.$eval('#reroll', (el) => el.disabled), 'three more goes quiet at the click');
      assert.ok(await page.$eval('#canon', (el) => el.disabled), 'the usual goes quiet at the click too');
      assert.ok(await page.$$eval('button.choose', (els) => els.every((el) => el.disabled)), 'and no build button is left live');
      // Walk the fake clock forward past the deadline. page.$ runs over CDP,
      // not in-page timers, so it stays safe to poll.
      let stalled = null;
      for (let i = 0; i < 40 && !stalled; i++) {
        await page.clock.fastForward(20000);
        await new Promise((r) => setTimeout(r, 100));
        stalled = await page.$('.stall');
      }
      assert.ok(stalled, 'the poll stops at the deadline instead of waiting forever');
      assert.equal(await text(page, 'h1'), 'Nothing new arrived.');
      assert.equal(await text(page, '.stall p'), 'Check on your agent, then reload this page.');
      assert.ok(await page.$('.stall .reload'), 'a way out is offered');
      // The usual must go quiet with the rest: --wait already consumed the
      // re-roll, so a pick posted now could never be collected, only close
      // the page under the agent.
      assert.ok(await page.$eval('#canon', (el) => el.disabled), 'the usual is disabled on the stall screen');
      // The stalled page must also stop heartbeating: the beats are what keep
      // the daemon alive, so a stalled tab left open used to hold it past its
      // idle grace forever while --wait spun on WAITING.
      assert.ok(beats > 0, 'the heartbeat counter observes beats before the stall');
      const beatsAtStall = beats;
      await page.clock.fastForward(60000);
      await new Promise((r) => setTimeout(r, 750));
      assert.equal(beats, beatsAtStall, 'no heartbeat fires after the stall, so the idle grace can reclaim the daemon');
      // Reload must not revive the abandoned flow: with no round delivered it
      // stays on the silent stall screen and says so, rather than re-serving
      // the unresolved round with a fresh heartbeat.
      await page.$eval('.stall .reload', (el) => el.click());
      // Poll over CDP, not in-page waiters: the fake clock owns rAF.
      let msg = '';
      for (let i = 0; i < 50 && !/Still nothing new/.test(msg); i++) {
        await new Promise((r) => setTimeout(r, 100));
        msg = await page.$eval('.stall p', (el) => el.textContent);
      }
      assert.equal(msg, 'Still nothing new. Check on your agent, or tell it what you want in the chat.', 'the stall says a reload found nothing');
      await page.clock.fastForward(30000);
      await new Promise((r) => setTimeout(r, 500));
      assert.equal(beats, beatsAtStall, 'a reload attempt with nothing new leaves the page silent');
      // A browser-native refresh bypasses the gated button entirely, so the
      // server serves the page in waiting mode: the refresh re-enters the
      // bounded wait (beating while it waits, like any live wait) rather
      // than resurrecting the answered cards with an unbounded heartbeat --
      // and the deadline silences it all over again.
      await page.reload({ waitUntil: 'load' });
      let waitingAgain = null;
      for (let i = 0; i < 50 && !waitingAgain; i++) {
        await new Promise((r) => setTimeout(r, 100));
        waitingAgain = await page.$('.card.skeleton');
      }
      assert.ok(waitingAgain, 'a native refresh mid re-roll re-enters the wait, not the answered round');
      assert.equal(await text(page, 'h1'), 'More on the way…', 'a refreshed wait does not claim to know what was asked');
      assert.ok(await page.$eval('#canon', (el) => el.disabled), 'the refreshed waiting page serves the usual disabled too');
      let restalled = null;
      for (let i = 0; i < 40 && !restalled; i++) {
        await page.clock.fastForward(20000);
        await new Promise((r) => setTimeout(r, 100));
        restalled = await page.$('.stall');
      }
      assert.ok(restalled, 'the refreshed wait still ends at the deadline');
      const beatsAtSecondStall = beats;
      await page.clock.fastForward(30000);
      await new Promise((r) => setTimeout(r, 500));
      assert.equal(beats, beatsAtSecondStall, 'the refreshed page goes silent again at its own deadline');
      // Once a round actually lands, the stalled page's beat-free watch draws
      // it on its own, no click owed, and the heartbeat legitimately resumes:
      // a live round is not an abandoned flow.
      const nextPayloadPath = path.join(cwd, 'next.json');
      writeFileSync(nextPayloadPath, JSON.stringify({
        title: 'Choose the visual world',
        options: [{ id: 'assigned', label: 'Second Hand', kicker: 'RE-ROLLED' }],
        reroll: true, steer: true, canon: true,
      }));
      const updated = await run(['--update', '--key', key, '--payload', nextPayloadPath], cwd);
      assert.equal(updated.code, 0, updated.out);
      let dealt = null;
      for (let i = 0; i < 50 && !dealt; i++) {
        await page.clock.fastForward(2000);
        await new Promise((r) => setTimeout(r, 100));
        dealt = await page.$('button.choose');
      }
      assert.ok(dealt, 'the stalled page notices the delivered round on its own and draws it');
      assert.equal(await text(page, '.card h2'), 'Second Hand', 'reload with a delivered round serves it');
      assert.ok(beats > beatsAtSecondStall, 'the heartbeat resumes on the new round');
      assert.ok(await page.$eval('#canon', (el) => !el.disabled), 'the new round serves the usual live again');
    } finally {
      await context.close();
      await stopDaemon(cwd, key);
      rmSync(cwd, { recursive: true, force: true });
    }
  });

  it('(i) Build this one against a dead server fails loudly instead of confirming', async () => {
    const cwd = makeWorkspace();
    const key = 'deadpick';
    const payload = {
      title: 'Choose the visual world',
      options: [{ id: 'assigned', label: 'First Hand', kicker: 'THE ROLL' }],
      reroll: true, steer: true,
    };
    const { url } = await startDaemon(cwd, payload, key);
    const context = await browser.newContext();
    try {
      const page = await context.newPage();
      await page.goto(url, { waitUntil: 'load' });
      await page.waitForSelector('button.choose');
      await run(['--stop', '--key', key], cwd);
      await page.click('button.choose');
      await page.waitForSelector('body.lost', { timeout: 15000 });
      assert.equal(await text(page, 'h1'), 'This page lost its connection.');
      assert.equal(await text(page, '#sub'), 'Nothing was saved. Tell your agent what you want in the chat.');
      assert.doesNotMatch(await page.evaluate(() => document.body.innerText), /it is\.|building it now/);
      assert.equal(await page.locator('button:visible').count(), 0, 'no control is left that would post to nobody');
    } finally {
      await context.close();
      await stopDaemon(cwd, key);
      rmSync(cwd, { recursive: true, force: true });
    }
  });
});

// --------------------------------------------------------------------------
// Fake image generation
// --------------------------------------------------------------------------
describe('new-work-e2e: fake image generation', () => {
  it('is deterministic per prompt and encodes the SYNTHETIC marker', () => {
    const cwd = mkdtempSync(path.join(tmpdir(), 'new-work-img-'));
    try {
      const a = path.join(cwd, 'a.png');
      const b = path.join(cwd, 'b.png');
      const r1 = spawnSyncGen('Fillmore psychedelic handbill, warm ink', a);
      const r2 = spawnSyncGen('Fillmore psychedelic handbill, warm ink', b);
      assert.equal(r1.status, 0, r1.stderr?.toString());
      assert.equal(r2.status, 0, r2.stderr?.toString());
      assert.ok(existsSync(a) && existsSync(b), 'both files exist');
      assert.match(r1.stdout.toString(), /\$0\.00/, 'cost line reads $0.00');
      const bytesA = readFileSync(a);
      const bytesB = readFileSync(b);
      assert.ok(bytesA.equals(bytesB), 'same prompt yields identical bytes');
      // Valid PNG signature + the SYNTHETIC marker (in the tEXt chunk).
      assert.equal(bytesA.slice(0, 8).toString('hex'), '89504e470d0a1a0a');
      assert.ok(bytesA.includes(Buffer.from('SYNTHETIC')), 'PNG carries the SYNTHETIC marker');
    } finally {
      rmSync(cwd, { recursive: true, force: true });
    }
  });

  it('renders a different palette for a different prompt', () => {
    const cwd = mkdtempSync(path.join(tmpdir(), 'new-work-img-'));
    try {
      const a = path.join(cwd, 'a.png');
      const c = path.join(cwd, 'c.png');
      spawnSyncGen('Fillmore psychedelic handbill, warm ink', a);
      spawnSyncGen('Teletext broadcast mosaic, cold blue', c);
      const bytesA = readFileSync(a);
      const bytesC = readFileSync(c);
      assert.ok(!bytesA.equals(bytesC), 'different prompts produce different images');
    } finally {
      rmSync(cwd, { recursive: true, force: true });
    }
  });

  it('the SVG variant carries the readable prompt text and SYNTHETIC COMP label', () => {
    const cwd = mkdtempSync(path.join(tmpdir(), 'new-work-img-'));
    try {
      const svg = path.join(cwd, 'comp.svg');
      const res = spawnSyncGen('teletext broadcast mosaic', svg, '800x600');
      assert.equal(res.status, 0, res.stderr?.toString());
      const text = readFileSync(svg, 'utf8');
      assert.match(text, /^<\?xml/, 'is an SVG document');
      assert.match(text, /SYNTHETIC COMP/);
      assert.match(text, /teletext/i, 'the prompt text is rendered');
    } finally {
      rmSync(cwd, { recursive: true, force: true });
    }
  });
});
