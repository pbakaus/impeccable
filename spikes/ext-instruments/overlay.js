// Spike: draws an align Measurement on the live page from its marks alone (the overlay contract in
// crates/foundation/src/instruments.rs). Document coordinates, so it scrolls with the page; pointer-events off.
// A content script would run exactly this. Returns the number of marks drawn.
(m) => {
  document.getElementById('imp-align-overlay')?.remove();
  const NS = 'http://www.w3.org/2000/svg';
  const W = document.documentElement.scrollWidth, H = document.documentElement.scrollHeight;
  const svg = document.createElementNS(NS, 'svg');
  svg.id = 'imp-align-overlay';
  svg.setAttribute('width', W); svg.setAttribute('height', H);
  svg.style.cssText = 'position:absolute;left:0;top:0;pointer-events:none;z-index:2147483647;overflow:visible';
  const COLOR = { subject: '#d92d20', anchor: '#2563eb', delta: '#d92d20', guide: '#7c3aed' };
  const add = (tag, attrs) => { const n = document.createElementNS(NS, tag); for (const [k, v] of Object.entries(attrs)) n.setAttribute(k, v); svg.append(n); return n; };
  document.body.append(svg);
  let n = 0;
  for (const f of m.findings) {
    for (const mk of f.marks) {
      const c = COLOR[mk.role] ?? '#d92d20';
      if (mk.type === 'line') add('line', { x1: mk.x1, y1: mk.y1, x2: mk.x2, y2: mk.y2, stroke: c, 'stroke-width': mk.role === 'guide' ? 1 : 1.5, 'stroke-dasharray': mk.role === 'guide' ? '4 3' : '' });
      else if (mk.type === 'box') add('rect', { x: mk.rect.x, y: mk.rect.y, width: mk.rect.w, height: mk.rect.h, fill: mk.role === 'subject' ? 'rgba(217,45,32,.08)' : 'none', stroke: c, 'stroke-width': 1.5 });
      else if (mk.type === 'label') {
        const t = add('text', { x: mk.x, y: mk.y, fill: '#fff', 'font-size': 11, 'font-family': 'ui-monospace, monospace', 'font-weight': 600 });
        t.textContent = mk.text;
        const b = t.getBBox();
        const bg = document.createElementNS(NS, 'rect');
        for (const [k, v] of Object.entries({ x: b.x - 3, y: b.y - 1, width: b.width + 6, height: b.height + 2, rx: 3, fill: c })) bg.setAttribute(k, v);
        svg.insertBefore(bg, t);
      }
      n++;
    }
  }
  return n;
}
