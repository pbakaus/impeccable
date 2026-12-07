<script>
  export let dynamicLabel = "Live";
</script>

<section class="hero">
  <span class="brand-mark">SOLARIS</span>
  <span class="kicker">{dynamicLabel}</span>
  <h1 class="headline">Telemetry without friction</h1>
  <div class="card">
    <h3>Zero Overhead</h3>
    <p>Sub-millisecond instrumentation.</p>
  </div>
  <div class="status-error" role="alert">Disk threshold reached</div>
</section>

<style>
.hero {
  background: radial-gradient(circle at 50% 0%, rgba(139, 92, 246, 0.4), transparent 65%), #090d16;
  color: #f8fafc;
  padding: 40px;
}
.brand-mark {
  background: linear-gradient(90deg, #38bdf8, #818cf8);
  -webkit-background-clip: text;
  -webkit-text-fill-color: transparent;
}
.headline {
  font-size: 48px;
  background: linear-gradient(90deg, #60a5fa, #c084fc);
  -webkit-background-clip: text;
  background-clip: text;
  -webkit-text-fill-color: transparent;
}
.card {
  background: #111827;
  border: 1px solid #1f2937;
  border-left: 4px solid #38bdf8;
  border-radius: 12px;
  padding: 20px;
}
.status-error {
  border-left: 4px solid #ef4444;
  border-radius: 8px;
  padding: 12px;
}
</style>
