// Setup control output is local and independent of sign-in or service availability.
export default [
  { id: 'setup-status-default', verb: 'setup', env: { IMPECCABLE_HOME: '<WS>/.impeccable' } },
  { id: 'setup-unknown-verb', verb: 'setup', args: ['bogus'], env: { IMPECCABLE_HOME: '<WS>/.impeccable' } },
  // Signed out (REN-2886): one line on what signing in brings, only while the cached offer says sign-in is open.
  { id: 'status-signed-out-offered', verb: 'status', workspace: 'setup-sign-in-offered-on', env: { IMPECCABLE_HOME: '<WS>/.impeccable', IMPECCABLE_NO_SIGN_IN_OFFER: null } },
  // --json signed out prints no answer, so it keeps failing for scripts.
  { id: 'status-signed-out-json', verb: 'status', args: ['--json'], workspace: 'setup-sign-in-offered-off', env: { IMPECCABLE_HOME: '<WS>/.impeccable', IMPECCABLE_NO_SIGN_IN_OFFER: null } },
  { id: 'status-signed-out-closed', verb: 'status', workspace: 'setup-sign-in-offered-off', env: { IMPECCABLE_HOME: '<WS>/.impeccable', IMPECCABLE_NO_SIGN_IN_OFFER: null } },
];
