// Account-service scenarios use the Rust fake service in crates/cli/tests/account.rs:
// the oracle executes children synchronously and has no account-service fixture.
export default [
  { id: 'agent-lines-signed-out', verb: 'agent-lines' },
  { id: 'agent-lines-signed-out-json', verb: 'agent-lines', args: ['--json'] },
  {
    id: 'agent-lines-session-signed-out', verb: 'hook', workspace: 'hook-project',
    env: { IMPECCABLE_HOOK_HARNESS: 'claude' },
    stdin: { hook_event_name: 'SessionStart', cwd: '<WS>', session_id: 'guidance' },
  },
];
