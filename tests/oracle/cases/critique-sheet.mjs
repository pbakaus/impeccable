// critique-sheet: Kinpaku visual critique sheet pairing saved `/impeccable critique`
// snapshots with rendered captures, crops, perception lenses, and jump-offs.
// Full browser coverage lives in crates/cli/src/critique_sheet.rs;
// the oracle pins the routed CLI contract that holds without Chromium.
export default [
  { id: 'critique-sheet-help', verb: 'critique-sheet', args: ['--help'] },
  { id: 'critique-sheet-usage', verb: 'critique-sheet', args: [] },
  { id: 'critique-sheet-bad-flag', verb: 'critique-sheet', args: ['index.html', '--bogus'] },
  { id: 'critique-sheet-missing-page', verb: 'critique-sheet', args: ['missing.html'] },
  { id: 'critique-sheet-missing-after', verb: 'critique-sheet', args: ['https://example.com', '--after', 'missing-after.html'] },
  { id: 'critique-sheet-missing-url', verb: 'critique-sheet', args: ['snapshot.md', '--url'] },
];
