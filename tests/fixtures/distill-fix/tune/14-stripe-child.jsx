export function FeatureSection() {
  return (
    <section className="p-8 bg-slate-950 text-white">
      <a className="logo bg-gradient-to-r from-amber-400 to-rose-400 bg-clip-text text-transparent">KINETIC</a>
      <h2 className="text-4xl bg-gradient-to-r from-blue-400 to-violet-500 bg-clip-text text-transparent">
        Predictable Performance
      </h2>
      <p>Every request completes in milliseconds — without warmup delays — even after cold deploys.</p>
      <p>Storage scales automatically — zero manual sharding — while keeping strict linearizability.</p>
      <p>Audit trails record every mutation — cryptographically signed — for instant compliance export.</p>
      <p>Operators inspect live diffs — side by side — before promoting traffic across regions.</p>
      <p>Rollbacks execute atomically — in one command — with zero dropped connections.</p>
      <code>foo — bar</code>
    </section>
  );
}
