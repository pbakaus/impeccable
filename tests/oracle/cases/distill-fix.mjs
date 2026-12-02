/**
 * `impeccable distill-fix` oracle corpus: hidden verb usage, argument errors,
 * default dry-run (verifying experimental rules stay off by default and disk
 * files stay untouched), `--json` output, `--write` in-place rewrite, and
 * explicit `--rule` opt-in for experimental rules.
 */
import fs from 'node:fs';
import path from 'node:path';

const SAMPLE_HTML = `<!doctype html>
<html>
<head>
<style>
body { background: #0f172a; color: #f8fafc; }
.grid-bg {
  position: absolute;
  inset: 0;
  pointer-events: none;
  background-image: linear-gradient(rgba(255,255,255,0.08) 1px, transparent 1px), linear-gradient(90deg, rgba(255,255,255,0.08) 1px, transparent 1px);
  background-size: 36px 36px;
}
.card {
  background: #1e293b;
  border: 1px solid #334155;
  box-shadow: 0 0 24px rgba(99, 102, 241, 0.55);
}
</style>
</head>
<body>
<header><div class="grid-bg"></div><h1>Hero</h1></header>
<div class="card"><p>Metrics</p></div>
</body>
</html>
`;

function stagePage(ws) {
  fs.writeFileSync(path.join(ws, 'page.html'), SAMPLE_HTML);
}

export default [
  { id: 'distill-fix-help', verb: 'distill-fix', args: ['--help'] },
  { id: 'distill-fix-missing-path', verb: 'distill-fix', args: [] },
  { id: 'distill-fix-unknown-flag', verb: 'distill-fix', args: ['--nope'] },
  {
    id: 'distill-fix-dry-run',
    verb: 'distill-fix',
    setup: stagePage,
    args: ['page.html'],
    files: ['page.html'],
  },
  {
    id: 'distill-fix-json',
    verb: 'distill-fix',
    setup: stagePage,
    args: ['--json', 'page.html'],
    files: ['page.html'],
  },
  {
    id: 'distill-fix-write',
    verb: 'distill-fix',
    setup: stagePage,
    args: ['--write', 'page.html'],
    files: ['page.html'],
  },
  {
    id: 'distill-fix-experimental-rule',
    verb: 'distill-fix',
    setup: stagePage,
    args: ['--rule', 'dark-glow', '--write', 'page.html'],
    files: ['page.html'],
  },
];
