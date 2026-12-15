// live-sandbox: zero-config Instant Live sandbox server for standalone HTML
// and JSX/TSX/JS files. HTTP and security coverage lives in
// crates/live/src/live_sandbox.rs; the oracle pins the routed CLI contract.
export default [
  { id: 'live-sandbox-help', verb: 'live-sandbox', args: ['--help'] },
  { id: 'live-sandbox-usage', verb: 'live-sandbox', args: [] },
  { id: 'live-sandbox-bad-port', verb: 'live-sandbox', args: ['index.html', '--port', 'nope'] },
  { id: 'live-sandbox-missing-file', verb: 'live-sandbox', args: ['missing.html'] },
  { id: 'live-sandbox-token-without-port', verb: 'live-sandbox', args: ['index.html', '--live-token', 'tok'] },
];
