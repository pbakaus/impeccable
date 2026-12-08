import fs from 'node:fs';
import path from 'node:path';

// REN-3206: a Rust CLI repository names what doesn't apply (no web app, no interface files, no migrations,
// nothing to deploy) on one line per reason, instead of a "not checked" row each; `--json` carries the same as
// `notApplicable`, never overlapping `items`. Built in the workspace by setup, so no fixture folder is needed.
const tool = (ws) => {
  fs.mkdirSync(path.join(ws, 'tool/src'), { recursive: true });
  fs.writeFileSync(path.join(ws, 'tool/Cargo.toml'), '[package]\nname = "tool"\nversion = "0.1.0"\n');
  fs.writeFileSync(path.join(ws, 'tool/src/main.rs'), 'fn main() {}\n');
  fs.writeFileSync(path.join(ws, 'tool/README.md'), '```\ncargo run\n```\n');
};

export default [
  { id: 'foundations-library', verb: 'foundations', args: ['tool'], workspace: 'ctx-empty', setup: tool },
  { id: 'foundations-library-json', verb: 'foundations', args: ['--json', 'tool'], workspace: 'ctx-empty', setup: tool },
];
