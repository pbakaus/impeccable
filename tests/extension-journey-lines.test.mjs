// The table of refusals and early endings every door reads (extension/walks/journey-lines.js): the side panel says its
// rows, and the engine and the service, which parse the JSON after `export default`, read what the extension imports.
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { test } from 'node:test';
import LINES from '../extension/walks/journey-lines.js';
import { COPY } from '../extension/walks/panel/copy.js';

const SOURCE = readFileSync(new URL('../extension/walks/journey-lines.js', import.meta.url), 'utf8');
const CASES = JSON.parse(readFileSync(new URL('./fixtures/journey-lines-render.json', import.meta.url), 'utf8'));

/** Where the panel says each row it has a line for, as it calls it. */
const PANEL = {
  'refused.not-pro': () => COPY.why['not-pro'],
  'refused.bad-plan': () => COPY.why.plan,
  'refused.too-many': () => COPY.why['too-many'],
  'refused.not-team': () => COPY.why['not-team'],
  'refused.not-enabled': () => COPY.why['not-enabled'],
  'refused.no-persona': () => COPY.why['no-persona'],
  'refused.not-started': () => COPY.why['not-started'],
  'refused.bad-url': () => COPY.why['bad-url'],
  'refused.no-repo': () => COPY.why['no-repo'],
  'refused.busy': () => COPY.why.busy,
  'refused.no-plan': () => COPY.why['no-plan'],
  'ended.tab-closed': () => COPY.failed['tab-closed'],
  'ended.switched-off': () => COPY.failed['switched-off'],
  'ended.left-site': ({ host }) => COPY.failed['left-site'](host ? `https://${host}/` : ''),
  'ended.unanswered': ({ persona }) => COPY.failed.unanswered('', persona),
  'ended.held-too-long': () => COPY.failed['held-too-long'],
  'ended.walk-paused': () => COPY.failed['walk-paused'],
};

// Catches: a table the engine or the service would read differently from the extension (a comment or a trailing comma
// after `export default`), which would make the three doors drift apart again.
test('the table after export default is the JSON the engine and the service parse', () => {
  const json = SOURCE.split('export default ')[1].trimEnd().replace(/;$/, '');
  assert.deepEqual(JSON.parse(json), LINES);
});

// Catches: a row with a panel line the panel never says, or a panel line that no longer reads its row.
test('the side panel says every panel line of the table, and the shared examples', () => {
  const rows = Object.entries(LINES).filter(([section]) => section !== 'facts')
    .flatMap(([section, codes]) => Object.entries(codes).filter(([, row]) => typeof row.panel === 'string').map(([code]) => `${section}.${code}`));
  assert.deepEqual(rows.sort(), Object.keys(PANEL).sort());
  for (const row of rows) assert.ok(!/[{}]/.test(PANEL[row]({})), `${row}: ${PANEL[row]({})}`);
  for (const c of CASES.filter((c) => c.door === 'panel')) {
    if (c.says === null) assert.equal(LINES[c.section][c.code].panel, null, `${c.section}.${c.code}`);
    else assert.equal(PANEL[`${c.section}.${c.code}`](c.vars), c.says);
  }
});
