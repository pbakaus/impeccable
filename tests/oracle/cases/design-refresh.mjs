// `design-refresh`: the hidden renewal-only verb a DESIGN.md upload due a token refresh starts. Signed out it renews
// nothing; any argument is refused. It replaced `health-design-refresh`; `health` (design health) is unknown.
const base = {
  workspace: 'ctx-empty',
  env: { IMPECCABLE_HOME: '<WS>/.oracle-home/impeccable' },
};

export default [
  { ...base, id: 'design-refresh-signed-out', verb: 'design-refresh', args: [] },
  { ...base, id: 'design-refresh-invalid', verb: 'design-refresh', args: ['unexpected'] },
  { ...base, id: 'health-removed', verb: 'health', args: ['on'] },
];
