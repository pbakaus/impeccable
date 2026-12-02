// REN-2866 Live bar picks: theme, state and placement shared by all three directions.
// ?theme=dark|light overrides the system; ?state=1 (picked) or 3 (variants); ?mic=listening shows dictation running.
(() => {
  const q = new URLSearchParams(location.search);
  const root = document.documentElement;
  const dark = matchMedia('(prefers-color-scheme: dark)');
  const theme = () => { root.dataset.theme = q.get('theme') ?? (dark.matches ? 'dark' : 'light'); };
  theme();
  dark.addEventListener('change', theme);
  root.dataset.state = q.get('state') ?? '1';
  root.dataset.mic = q.get('mic') ?? 'idle';

  // Icons: small stroked inline SVGs on a 24 grid; the actions' are the skill's (crates/live/src/vocabulary.rs).
  const I = {
    bolder: '<rect x="6" y="12" width="4" height="7" rx="0.5"/><rect x="14" y="5" width="4" height="14" rx="0.5"/>',
    quieter: '<rect x="6" y="5" width="4" height="14" rx="0.5"/><rect x="14" y="12" width="4" height="7" rx="0.5"/>',
    distill: '<path d="M4 5h16l-6 8v7l-4-2v-5z"/>',
    polish: '<path d="M15 3l1 3 3 1-3 1-1 3-1-3-3-1 3-1z"/><path d="M7 13l.6 1.8 1.8.6-1.8.6-.6 1.8-.6-1.8-1.8-.6 1.8-.6z"/>',
    typeset: '<path d="M5 6h14"/><path d="M5 12h9"/><path d="M5 18h5"/>',
    colorize: '<circle cx="9" cy="10" r="5"/><circle cx="15" cy="10" r="5"/><circle cx="12" cy="15" r="5"/>',
    layout: '<rect x="3" y="4" width="8" height="16" rx="0.5"/><rect x="13" y="4" width="8" height="7" rx="0.5"/><rect x="13" y="13" width="8" height="7" rx="0.5"/>',
    delight: '<path d="M12 3l2 6 6 2-6 2-2 6-2-6-6-2 6-2z"/>',
    overdrive: '<path d="M13 3L5 13h5l-1 8 9-12h-6z"/>',
    mic: '<rect x="9" y="3" width="6" height="11" rx="3"/><path d="M5.5 11a6.5 6.5 0 0 0 13 0"/><path d="M12 17.5V21"/>',
    go: '<path d="M5 12h14"/><path d="m13 6 6 6-6 6"/>',
    check: '<path d="M5 12.5l4.5 4.5L19 7.5"/>',
    x: '<path d="M7 7l10 10M17 7 7 17"/>',
    cmp: '<rect x="3.5" y="5" width="17" height="14" rx="2"/><path d="M12 3v18"/>',
  };
  window.ACTIONS = [['bolder', 'Bolder'], ['quieter', 'Quieter'], ['distill', 'Distill'], ['polish', 'Polish'], ['typeset', 'Typeset'],
    ['colorize', 'Colorize'], ['layout', 'Layout'], ['delight', 'Delight'], ['overdrive', 'Overdrive']];
  window.icon = (name) => `<svg viewBox="0 0 24 24" aria-hidden="true">${I[name]}</svg>`;

  addEventListener('DOMContentLoaded', () => {
    if (root.dataset.state === '3') document.querySelector('.hero h1').textContent = 'Month-end, done.';
    for (const el of document.querySelectorAll('[data-i]')) el.innerHTML = icon(el.dataset.i);
    for (const el of document.querySelectorAll('[data-actions]')) {
      el.innerHTML = ACTIONS.map(([a, label]) => el.dataset.actions.replaceAll('$a', a).replaceAll('$label', label).replaceAll('$icon', icon(a))).join('');
    }
    const place = () => {
      const r = document.getElementById('hero').getBoundingClientRect();
      const ring = document.querySelector('.ring'), tag = document.querySelector('.tag'), bar = document.querySelector('.anchor');
      Object.assign(ring.style, { left: `${r.left - 2}px`, top: `${r.top - 2}px`, width: `${r.width + 4}px`, height: `${r.height + 4}px` });
      Object.assign(tag.style, { left: `${r.left - 2}px`, top: `${r.top - 6 - tag.offsetHeight}px` });
      const w = bar.offsetWidth;
      Object.assign(bar.style, { left: `${Math.max(8, Math.min(innerWidth - w - 8, r.left + r.width / 2 - w / 2))}px`, top: `${r.bottom + 8}px` });
    };
    place();
    addEventListener('resize', place);
  });
})();
