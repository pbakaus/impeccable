<template>
  <section class="panel">
    <p class="kicker">Features</p>
    <h2>Instant Previews</h2>
    <p class="kicker">{{ dynamicKicker }}</p>
    <h2>Dynamic Section</h2>
    <div class="feature-card">
      <h3>Preview URLs</h3>
      <p>Every pull request gets an isolated preview.</p>
    </div>
    <div class="alert-banner" role="alert">Maintenance window tonight</div>
  </section>
</template>

<style scoped>
.panel {
  background: #0f172a;
  color: #f8fafc;
  padding: 24px;
}
.kicker {
  font-size: 12px;
  text-transform: uppercase;
  letter-spacing: 0.14em;
  color: #94a3b8;
}
.feature-card {
  background: #1e293b;
  border: 1px solid #334155;
  border-left: 4px solid #6366f1;
  border-radius: 12px;
  padding: 18px;
  box-shadow: 0 0 24px rgba(99, 102, 241, 0.5);
  transition: transform 250ms cubic-bezier(0.34, 1.56, 0.64, 1);
}
.feature-card:focus-visible {
  box-shadow: 0 0 12px rgba(99, 102, 241, 0.6);
}
.alert-banner {
  border-left: 4px solid #f59e0b;
  border-radius: 8px;
  padding: 12px;
}
</style>
