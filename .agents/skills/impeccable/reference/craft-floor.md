# Craft floor

Load this after direction is settled; build without announcing it. A pinned brief or committed visual world overrides anything here except a ban. When the design hook is active, act on its mechanical findings instead of re-auditing them.

## Verify

Check these together in each batched look at the render (web: `.agents/skills/impeccable/scripts/impeccable shot <page or url>`). When the app cannot run, start with committed visual-regression goldens or screenshot fixtures; verify target and freshness against current tokens, CSS, components, or assets, resolve conflicts, and compare theme/variant captures.

- **Contrast:** body/placeholder ≥4.5:1, large text ≥3:1. On colored surfaces, tint secondary text from that hue or foreground; never gray.
- **Depth:** shadows carry an offset and soft blur; zero-offset colored halos are decoration.
- **Spacing:** tight groups, generous separation, more space above a heading than below it. Check computed values.
- **Type:** body measure 65-75ch, display max 6rem, tracking floor -0.04em, balanced headings, clear scale/weight steps. Test real copy at every breakpoint and fix overflow.
- **Motion:** one authored moment, not scattered effects or identical section fades. Exponential ease-out from a visible default. Reach past transform/opacity: blur, backdrop-filter, clip-path, mask, and shadow belong when smooth.
- **States:** hover, disabled, loading, error, empty, plus real content, working controls, responsive layout, keyboard focus.
- **Browser surfaces:** theme text selection, caret, scrollbars, focus rings, underline offset, and tabular numerals from the palette instead of shipping browser defaults.
- **Copy:** the product's own language; controls name their action; errors name problem and recovery. Ask before replacing factual copy or adding claims.
- **Coverage:** every brief requirement present and findable within seconds.

## Refuse

Category defaults, not bans (except where marked ban): the brief can earn them; unchosen, rewrite the element.

Page scaffolds:

- Same-size icon+heading+text card grids as page structure; nested cards are always wrong.
- Hero-metric template: big number, small label, supporting stats, accent.
- Kicker or eyebrow above a heading (ban: no brief earns it back; delete the label).
- Section numbers (01 / 02 / 03) unless sequence carries needed information.
- Modals for tasks needing neither interruption nor protected focus.

Surface habits:

- Gradient text (use weight or size).
- Glass and blur as decoration rather than a specific effect.
- A bar down one side of a rounded box (one-sided border, inset shadow, or pseudo-element), any color or state. Use a full border, tint, or leading icon/label.
- Hard offset shadows (`box-shadow: 4px 4px 0`) outside a genuinely neobrutalist world.
- Sparklines, progress rings, and soft-shadowed rounded rectangles standing in for content.
- Monospace as a "technical" costume rather than for code, data, or measurement.
- System display faces (Impact, Arial Black, platform sans) as an own-world display voice. Source and self-host a matching face (Google: `.agents/skills/impeccable/scripts/impeccable font-fetch <Family>`); closest installed font is a failure.
- Unicode glyphs or emoji standing in for icons. Draw icons from a real library or authored SVG in one consistent stroke and weight.
- Geometric masks (circle, polygon, radial-gradient cutout) approximating an organic photographic contour; derive an alpha matte or produce a cut-out asset.
- Loaded symbols as ornament (ban): emblems tied to militarism, supremacy, or hate movements (e.g. Rising Sun rays, Confederate battle flag, Nazi-era insignia or stylised variants); reach for neutral forms instead. Factual documentation stays as is.
- Light or dark picked by category instead of the physical use scene (who, where, ambient light).

- Tracking stops at -0.04em (-0.02 to -0.03em usually reads better).
- Declare elevation once: border or shadow (no 1px border under a wide soft shadow). Card radii 12-16px; pills for small controls.
- Real illustration or none. No sketch-style SVG scenes, `loose-sketch`/`doodle` classes, or `feTurbulence` grain. Crisp geometric vector shapes, diagrams, animated linework, and shaders stay allowed; shaded, perspectived, or figure-bearing illustrations are pictures, not geometry.
- Backgrounds are surfaces textured only from the subject's world; `repeating-linear-gradient` stripes and two-axis grids need an actual canvas, map, blueprint, or measuring tool under them.
- Claims and configuration come from supplied truth; label illustrative values honestly. Naming a concept and then ironizing it is not a claim.

The floor holds mechanics, not direction. With every check green, spend the page on the committed world; when torn between refined and committed, commit.
