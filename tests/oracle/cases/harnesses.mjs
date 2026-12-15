// harnesses: the catalog joining the engine's four harness declarations (REN-3043), which Pristine mirrors, and
// the verb's usage.
export default [
  {
    id: 'harnesses-catalog', verb: 'harnesses', args: ['--catalog'],
    normalize: [['("engine":")[^"]+', 'g', '$1<ENGINE_VERSION>']],
  },
  { id: 'harnesses-usage', verb: 'harnesses', args: [] },
];
