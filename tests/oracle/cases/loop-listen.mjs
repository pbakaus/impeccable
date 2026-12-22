/** `impeccable loop listen`: usage and argument validation with no network. */
export default [
  { id: 'loop-listen-help', verb: 'loop', args: ['listen', '--help'] },
  { id: 'loop-listen-once-wait-one', verb: 'loop', args: ['listen', '--once', '--wait-one'] },
  { id: 'loop-listen-bad-timeout', verb: 'loop', args: ['listen', '--timeout', '0'] },
  { id: 'loop-listen-bad-item', verb: 'loop', args: ['listen', '--item', 'bad id'] },
  { id: 'loop-listen-wake-codex-missing-thread', verb: 'loop', args: ['listen', '--wake-codex'], env: { CODEX_THREAD_ID: null } },
  { id: 'loop-listen-bad-codex-thread', verb: 'loop', args: ['listen', '--codex-thread', '--remote'] },
];
