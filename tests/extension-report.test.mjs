import { test } from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import vm from 'node:vm';

function formatter() {
  const context = vm.createContext({});
  vm.runInContext(readFileSync(new URL('../extension/shared/findings-report.js', import.meta.url), 'utf8'), context);
  return context.ImpeccableReport;
}

test('shared report takes a page URL and counts individual findings', () => {
  const report = formatter().formatFindingsForCopy([
    { selector: '#card', findings: [
      { category: 'slop', type: 'side-tab', name: 'Side tab', detail: '4px border' },
      { category: 'quality', type: 'low-contrast', name: 'Low contrast', detail: '2:1' },
      { severity: 'advisory', name: 'Hard offset shadow', detail: '8px 8px 0' },
    ] },
    { isPageLevel: true, findings: [
      { category: 'quality', name: 'Heading order', detail: 'Missing h2' },
    ] },
  ], 'https://example.test/page?theme=light#card');
  assert.match(report, /URL: https:\/\/example.test\/page\?theme=light\n/);
  assert.match(report, /Total findings: 4/);
  assert.match(report, /## AI tells \(1\)/);
  assert.match(report, /## Quality issues \(2\)/);
  assert.match(report, /## Advisories \(1\)/);
  // A registry rule names its page on impeccable.style (REN-2889); a finding without a rule id stays plain.
  assert.match(report, /\*\*\[Side tab\]\(https:\/\/impeccable\.style\/slop\/side-tab\/\)\*\* at `#card`: 4px border/);
  assert.match(report, /\*\*Heading order\*\* at _\(page-level\)_: Missing h2/);
});

test('advisory-only reports keep metadata and have no generic polish suggestion', () => {
  const report = formatter().formatFindingsForCopy([{ selector: 'button', findings: [
    { advisory: true, type: 'hard-offset-shadow', name: 'Hard offset shadow', detail: '4px 4px 0' },
  ] }], 'https://example.test/');
  assert.match(report, /## Advisories \(1\)/);
  assert.doesNotMatch(report, /\/polish|Suggested Impeccable/);
});

const shadow = {
  type: 'hard-offset-shadow', category: 'quality', severity: 'advisory', advisory: true,
  name: 'Hard offset shadow', detail: '8px 8px 0px #111',
  description: 'Check whether this fits the intended design direction.',
};
const item = findings => ({ selector: '#card', findings });
const pageUrl = 'https://example.test/';

test('copy-all treats hard shadows as advisories without prescribing a fix', () => {
  const report = formatter().formatFindingsForCopy([item([shadow])], pageUrl);
  assert.match(report, /## Advisories \(1\)/);
  assert.match(report, /Hard offset shadow.*#card.*8px 8px/);
  assert.doesNotMatch(report, /AI tells|Suggested Impeccable skills to fix|\/polish/);
});

test('mixed reports keep each category and the suggestions for the other rules', () => {
  const report = formatter().formatFindingsForCopy([item([
    shadow,
    { type: 'side-tab', category: 'slop', name: 'Side tab', detail: 'border' },
    { type: 'low-contrast', category: 'quality', name: 'Low contrast', detail: '2:1' },
  ])], pageUrl);
  assert.match(report, /## AI tells \(1\)/);
  assert.match(report, /## Quality issues \(1\)/);
  assert.match(report, /## Advisories \(1\)/);
  assert.match(report, /Suggested Impeccable skills to fix: \/distill, \/polish, \/colorize, \/audit/);
});

test('an empty report says so, and an unknown rule falls back to /polish', () => {
  const report = formatter();
  const empty = report.formatFindingsForCopy([], pageUrl);
  assert.match(empty, /URL: https:\/\/example.test\//);
  assert.match(empty, /Total findings: 0/);
  assert.match(empty, /Impeccable found no anti-patterns on this page\./);
  assert.equal(report.fixSkillFor({ type: 'unknown-rule' }), '/polish');
});

test('advisory presentation follows metadata for any rule and registry row', () => {
  const report = formatter();
  for (const advisory of [
    { type: 'future-rule', category: 'quality', severity: 'advisory' },
    { type: 'future-slop-rule', category: 'slop', advisory: true },
    { id: 'future-settings-rule', category: 'quality', severity: 'advisory' },
  ]) {
    assert.equal(report.presentationCategory(advisory), 'advisory');
    assert.equal(report.fixSkillFor(advisory), '');
    const text = report.formatFindingsForCopy([item([{ ...advisory, name: 'Review this choice', detail: 'example' }])], pageUrl);
    assert.match(text, /## Advisories \(1\)/);
    assert.doesNotMatch(text, /Suggested Impeccable skills to fix/);
  }
  assert.equal(report.presentationCategory({ type: 'hard-offset-shadow', category: 'quality' }), 'quality');
  assert.equal(report.fixSkillFor({ type: 'side-tab', advisory: false }), '/distill, /polish');
});

test('the report’s address keeps an app’s own route, not a section', () => {
  const report = formatter();
  for (const [from, to] of [['#/checkout?step=2', '#/checkout?step=2'], ['#!help', '#!help'], ['#pricing', '']]) assert.match(report.formatFindingsForCopy([], `https://example.test/${from}`), new RegExp(`URL: https://example\\.test/${to.replace('?', '\\?')}\n`));
});

test('advisories keep a mapped fix command and drop only the generic fallback', () => {
  const report = formatter();
  assert.equal(report.fixSkillFor({ type: 'bounce-easing', category: 'slop', advisory: true }), '/animate');
  assert.equal(report.fixSkillFor({ type: 'straggler', category: 'quality', severity: 'advisory' }), '/typeset');
  assert.equal(report.fixSkillFor({ type: 'unbalanced-heading', category: 'quality', severity: 'advisory' }), '/typeset');
  assert.equal(report.fixSkillFor(shadow), '');
  const text = report.formatFindingsForCopy([item([{ type: 'bounce-easing', category: 'slop', advisory: true, name: 'Bounce easing', detail: 'cubic-bezier' }])], pageUrl);
  assert.match(text, /## Advisories \(1\)/);
  assert.match(text, /Suggested Impeccable skills to fix: \/animate/);
});
