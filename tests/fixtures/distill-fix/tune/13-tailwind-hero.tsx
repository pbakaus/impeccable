import React from "react";

export function Hero() {
  return (
    <div className="bg-slate-950 text-slate-100 p-10">
      <header className="mb-8">
        <a href="/" className="brand-logo bg-gradient-to-r from-cyan-400 to-indigo-400 bg-clip-text text-transparent font-bold text-xl">
          ACME
        </a>
      </header>

      <section className="mb-12">
        <span className="inline-block text-xs uppercase tracking-widest rounded-full px-3 py-1 bg-indigo-950 text-indigo-300">
          AI-Powered Platform
        </span>
        <h1 className="text-6xl font-bold bg-gradient-to-r from-indigo-400 via-purple-400 to-cyan-400 bg-clip-text text-transparent">
          Ship faster with confidence
        </h1>
      </section>

      <section className="mb-12">
        <span className="inline-block text-xs uppercase tracking-widest text-slate-400">
          Python 3.12 · Apache-2.0
        </span>
        <h1 className="text-6xl font-bold text-white">Brinepool</h1>
      </section>

      <div className="rounded-xl border border-slate-800 border-l-4 border-l-indigo-500 bg-slate-900 p-6 shadow-[0_0_28px_rgba(99,102,241,0.5)]">
        <h3 className="text-lg font-semibold">Automated Checks</h3>
        <p className="text-slate-300">Zero-config static verification.</p>
      </div>

      <div role="alert" className="rounded-lg border-l-4 border-l-red-500 bg-red-950 p-4 mt-4">
        Cluster degraded
      </div>

      <button className="mt-6 px-4 py-2 rounded bg-blue-600 focus-visible:shadow-[0_0_16px_rgba(59,130,246,0.6)]">
        Deploy
      </button>
    </div>
  );
}
