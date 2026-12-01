import React from "react";

export function OverviewPanel() {
  return (
    <div className="bg-slate-950 text-white p-8">
      <a href="/" className="navbar-brand bg-gradient-to-r from-emerald-400 to-cyan-400 bg-clip-text text-transparent font-bold">
        HELIOS
      </a>
      <h1 className="text-5xl font-bold bg-gradient-to-r from-sky-400 to-violet-400 bg-clip-text text-transparent mt-6">
        Real-time Pipelines
      </h1>
      <div className="mt-6 rounded-xl border border-slate-800 border-l-4 border-l-sky-500 bg-slate-900 p-6 shadow-[0_0_24px_rgba(56,189,248,0.45)]">
        <h3>Stream Processor</h3>
        <p>Exactly-once delivery across partitions.</p>
      </div>
      <div role="alert" className="mt-4 rounded-lg border-l-4 border-l-amber-500 bg-amber-950 p-4">
        Backpressure elevated on shard 3
      </div>
      <button className="mt-4 px-4 py-2 rounded bg-sky-600 focus-visible:shadow-[0_0_14px_rgba(56,189,248,0.6)]">
        Inspect
      </button>
    </div>
  );
}
