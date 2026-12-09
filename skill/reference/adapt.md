> **Additional context needed**: target platforms/devices and usage contexts.

Adapt an existing design to a different screen size, device, platform, or usage context. Rethink the experience for the target context rather than scaling pixels.

**Web only** (mobile web included). Native platforms (`ios` / `android` / `adaptive`) route to [adapt.native.md](adapt.native.md) instead; switch to it now if the project is native.

## Assess Adaptation Challenge

Identify: (1) **source context** (original device, input/network assumptions, what works well), (2) **target context** (device, input method like touch/mouse/keyboard/gamepad, viewport/orientation, connection speed, on-the-go vs focused desk use, platform conventions), and (3) **what breaks** (overflowing content, hover-only interactions, cramped targets, off-platform patterns).

## Context Strategies

- **Mobile (Desktop -> Mobile)**: Single column, full-width blocks, bottom nav or drawer with sticky context headers and clear Back paths; >= 44x44px touch targets in thumb zones, bottom sheets instead of dropdowns, swipe gestures where natural, no hover-dependent controls; progressive disclosure (`<details>/<summary>`, tabs/accordions), concise copy, >= 16px base text; transform dense tables into stacked cards (`display: block` + `data-label`).
- **Tablet (Hybrid)**: Two-column or master-detail layouts adapting to portrait vs landscape; support both touch (>= 44x44px) and pointer, side drawers, denser grids than phone.
- **Desktop (Mobile -> Desktop)**: Multi-column layouts with sensible max-widths (never stretch edge-to-edge on 4K), persistent side navigation, rich tables/visualizations upfront; add hover cues, keyboard shortcuts, context menus, Shift/Cmd multi-select, and drag-and-drop without removing touch support.
- **Print (Screen -> Print)**: Logical page breaks, strip nav/footer/interactive chrome, black-and-white or minimal ink, binding margins, headers/footers/page numbers/print date, expand hidden content and full URLs, print-safe charts.
- **Email (Web -> Email)**: Max 600px single-column table layout, inline CSS only, obvious button CTAs (no text-link CTAs), zero hover reliance, deep links to the web app for complex flows.

## Verify Adaptations

Check across real devices (at least one iPhone, one low-end Android, tablet/desktop as relevant), portrait and landscape, Safari/Chrome/Firefox/Edge, touch/mouse/keyboard, extreme widths (320px to 4K), and throttled networks. DevTools emulation misses real touch behavior, CPU/memory limits, font rendering, and browser chrome/keyboards.

**Custom controls** (sliders, drag surfaces, scrollable control strips): a control can pass every width check and still fail to drag on iOS, so exercise each one in scope in the same round:
- **Primary gesture**: Tap to confirm response, then drag with the target input method; the drag must complete, not just start.
- **Scroll across it**: A swipe along the page's scroll axis across the control scrolls the page or container without activating it; a drag along the control's axis moves the control, not the page. Test both explicitly.
- **Evidence**: State what produced the evidence (emulated viewport, synthesized touch via browser tool, which engine ran it since Chromium is not Safari, or physical device). Screenshots and resized viewports verify layout, never a gesture. Name what stayed untested and move on; unreachable hardware is a reported gap, not a blocker.

When the adaptation feels native to each context, hand off to `{{command_prefix}}impeccable polish` for the final pass.

## Reference Material

- **Mobile-first & content-driven breakpoints**: Write base styles for narrow viewports and layer with `min-width` queries where the layout actually breaks (typically 3 breakpoints around 640 / 768 / 1024px) plus CSS Grid/Flexbox, Container Queries, and `clamp()` for fluid sizing.
- **Feature-detect input, not screen size**: Use `@media (pointer: fine)` / `(pointer: coarse)` for target sizing and `@media (hover: hover)` / `(hover: none)` for hover effects (on hover-capable cards, lift a child surface while keeping the card hit area stable; never gate functionality on hover).
- **Safe areas**: Add `viewport-fit=cover` to `<meta name="viewport">` and pad edges with `env(safe-area-inset-top/right/bottom/left)` (e.g., `max(1rem, env(safe-area-inset-bottom))` on fixed footers).
- **Content & media**: Avoid hiding heavy DOM with `display: none` (still downloads); use progressive enhancement, lazy loading, responsive `srcset` with `w` descriptors + `sizes`, and `<picture>` for art-directed crops.

Avoid hiding core functionality on mobile, changing information architecture across contexts, desktop-first overrides, device/UA sniffing instead of feature detection, separate mobile/desktop codebases, ignoring landscape/tablet, or assuming desktop means no touch or fast hardware.
