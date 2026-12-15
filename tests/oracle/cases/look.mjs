// look: batched multi-viewport contact sheet and DOM geometry digest. Full
// browser capture coverage lives in crates/cli/src/look.rs; the oracle pins
// the routed CLI contract that holds without Chromium.
export default [
  { id: 'look-help', verb: 'look', args: ['--help'] },
  { id: 'look-usage', verb: 'look', args: [] },
  { id: 'look-bad-flag', verb: 'look', args: ['index.html', '--bogus'] },
  { id: 'look-missing-page', verb: 'look', args: ['missing.html'] },
  { id: 'look-missing-diff-arg', verb: 'look', args: ['index.html', '--diff'] },
];
