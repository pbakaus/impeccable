// What Slop check's cards (issue-cards.js) say and draw, by rule id. This file is all a batch of new drawings changes.
//   { now, gain, draw: [svg, svg] }  a finished rule: what visitors meet now, what they get instead, and the two drawings,
//                                    "Instead of this" then "Try this", each inside a 220 by 116 box. Gold (G) is the part
//                                    that matters, W the white of a card, `lines` a few lines of text. An id in a drawing
//                                    is made the card's own, so it only has to be unique within it.
//   { say }                          not drawn yet, and the rule's own description (detector/antipatterns.json) doesn't
//                                    read well in the panel: that description, cut to the panel's words.
// A rule with no entry shows its own description. Drawing a rule replaces its `say`.
// The words are the panel's: what it means for a visitor, the benefit in `gain`, plain, with no em dashes.
globalThis.ImpeccableIssueWords = (() => {
  const G = 'fill="var(--gold)"';
  const W = 'fill="#fff"';
  const lines = (x, y, w, n = 2) => Array.from({ length: n }, (_, i) => `<path d="M${x} ${y + i * 10}h${i === n - 1 ? w * .65 : w}"/>`).join('');
  const blob = 'M58 66c-4-26 18-46 50-46s58 16 56 42-24 36-54 36-48-8-52-32z';
  const readMe = (ink, line) => `<rect x="34" y="20" width="152" height="76" rx="10" ${W}/><text x="50" y="66" stroke="none" fill="${ink}" font-family="Albert Sans" font-size="29" font-weight="600">Read me</text><path d="M50 80h86" stroke="${line}"/>`;

  return {
    'side-tab': {
      now: 'Visitors see a box with a colored bar down one side, like the ones on plenty of other sites.',
      gain: 'Start the box with an icon. People can tell what it’s about before they read it.',
      draw: [
        `<rect x="38" y="28" width="144" height="60" rx="10" ${W}/><path d="M48 28a10 10 0 0 0-10 10v40a10 10 0 0 0 10 10z" ${G}/>${lines(64, 48, 96, 3)}`,
        `<rect x="38" y="28" width="144" height="60" rx="10" ${W}/><circle cx="62" cy="50" r="9" ${G}/>${lines(82, 48, 82, 3)}`,
      ],
    },
    'nested-cards': {
      now: 'Visitors have to look past two frames to get to one message.',
      gain: 'Keep one card and split it with a thin line. Your message gets more room and is quicker to scan.',
      draw: [
        `<rect x="34" y="14" width="152" height="88" rx="10" ${W}/>${lines(48, 28, 60, 1)}<rect x="46" y="38" width="128" height="54" rx="8" ${G}/><rect x="58" y="50" width="104" height="32" rx="6" ${W}/>${lines(70, 62, 70)}`,
        `<rect x="34" y="14" width="152" height="88" rx="10" ${W}/>${lines(50, 32, 90)}<path d="M50 58h120" stroke="var(--gold)" stroke-width="3"/>${lines(50, 76, 110)}`,
      ],
    },
    'organic-clip-path': {
      now: 'Visitors see a wobbly outline drawn in code, and it looks unfinished next to your real images.',
      gain: 'Cut the shape out of a real image. You get natural edges and texture, so it looks like it belongs on your page.',
      draw: [
        `<path d="M62 70c-8-18 6-22 14-30s14-18 30-16 18-6 32 2 8 16 18 22 12 20 0 28-18 4-28 12-26 4-34 2-26 0-32-20z" ${G}/>`,
        `<clipPath id="blob"><path d="${blob}"/></clipPath><path d="${blob}" ${W}/><g clip-path="url(#blob)"><path d="M50 84c16-4 28-30 42-30s18 20 28 20 12-12 20-12 20 10 32 18v30H50z" ${G}/></g><path d="${blob}"/><circle cx="130" cy="42" r="7"/>`,
      ],
    },
    'repeating-stripes-gradient': {
      now: 'Visitors see a striped patch that has nothing to do with what they’re reading.',
      gain: 'Leave the space plain. Without the pattern pulling at them, people go straight to your words.',
      draw: [
        `<clipPath id="box"><rect x="34" y="20" width="152" height="76" rx="10"/></clipPath><rect x="34" y="20" width="152" height="76" rx="10" ${W}/><g clip-path="url(#box)" stroke="var(--gold)" stroke-width="7">${Array.from({ length: 18 }, (_, i) => `<path d="M${i * 16 - 60} 100l84-84"/>`).join('')}</g><rect x="34" y="20" width="152" height="76" rx="10"/><rect x="56" y="42" width="84" height="32" rx="6" ${W}/>${lines(66, 53, 60)}`,
        `<rect x="34" y="20" width="152" height="76" rx="10" ${W}/>${lines(56, 53, 84)}<circle cx="162" cy="58" r="7" ${G}/>`,
      ],
    },
    'low-contrast': {
      now: 'Visitors have to squint at this text, and some will skip it.',
      gain: 'Use a stronger text color. People can read it at a glance, even on a phone in the sun.',
      draw: [readMe('oklch(86% 0 0)', 'oklch(88% 0 0)'), readMe('var(--ink)', 'var(--ink)')],
    },

    // To be drawn.
    'border-accent-on-rounded': { say: 'A thick accent border on a rounded card, where the border clashes with the rounded corners. Remove the border or the border-radius.' },
    'overused-font': { say: 'Inter, Roboto, Fraunces, Geist, Plus Jakarta Sans and Space Grotesk are used on so many sites they no longer feel distinctive. Choose a face that gives your interface personality.' },
    'gradient-text': { say: 'Gradient text is decorative rather than meaningful, especially on headings and metrics. Use solid colors for text.' },
    'ai-color-palette': { say: 'Purple and violet gradients, and cyan on dark, are on a great many sites. Choose a distinctive, intentional palette.' },
    'cream-palette': { say: 'A warm cream or beige page background is the safe choice on a great many sites. Choose a background that comes from a deliberate palette.' },
    'monotonous-spacing': { say: 'The same spacing value is used everywhere. Use tight groupings for related items and generous separations between sections.' },
    'bounce-easing': { say: 'Real objects decelerate smoothly. Use exponential easing (ease-out-quart, quint or expo) instead of bounce and elastic.' },
    'hard-offset-shadow': { say: 'A sharp, unblurred shadow set at least 4px to the side can be part of an intentional style. Check whether it fits the design you have in mind.' },
    'dark-glow': { say: 'A colored glow around an element, or a colored blurred shadow on a dark background. Use neutral elevation shadows and subtle, purposeful lighting instead.' },
    'radial-halo': { say: 'A colored radial gradient, strong at the center and fading out, used as a background glow on a dark page. Ground the surface with a solid or subtly shifted background instead.' },
    'radial-spotlight-glow': { say: 'An accent-colored radial gradient behind a section, bright enough to read as a cloud over the copy. Let the surface stand on its own, or light it with a deliberate material accent.' },
    'icon-tile-stack': { say: 'A small rounded-square icon container above a heading is the feature card most sites use. Try a side-by-side icon and heading, or let the icon sit in flow without its own container.' },
    'italic-serif-display': { say: 'An oversized italic serif as the main headline is on a great many landing pages. Set it roman, or move to a non-serif display face. An editorial page may well want this.' },
    'hero-eyebrow-chip': { say: 'A tiny uppercase label or pill right above an oversized headline. Drop it, work it into the headline, or run it as a navigation breadcrumb instead.' },
    'kicker-above-heading': { say: 'A tiny uppercase label sits in its own block above a heading. Let the heading speak for itself. If the words matter, work them into the heading or the body.' },
    'numbered-section-labels': { say: 'Small numbers sit next to section headings, section after section. Let hierarchy, content and rhythm carry the sequence.' },
    'em-dash-overuse': { say: 'The body text leans on long dashes, at least eight of them close together. Prefer commas, colons, periods or parentheses.' },
    'marketing-buzzword': { say: 'Phrases like streamline, empower and world-class could be about any product. Pick a specific verb and noun that says what yours literally does.' },
    'aphoristic-cadence': { say: 'Three or more sections end on the same kind of short, punchy contrast. Once is fine. Vary the others so each section sounds like you.' },
    'oversized-h1': { say: 'A full-sentence headline at display size takes up the first screen and leaves little room for anything else. Set long headlines smaller, or tighten the copy.' },
    'line-length': { say: 'Text lines wider than about 80 characters are hard to read: the eye loses its place on the way back to the next line. Add a max-width (65ch to 75ch) to text containers.' },
    'cramped-padding': { say: 'Text is too close to the edge of its container. Add at least 8px (ideally 12 to 16px) of space inside bordered, outlined or colored containers.' },
    'body-text-viewport-edge': { say: 'Body text runs right up to the edge of the window. Wrap it in a container with at least 16px (ideally 24 to 32px) of horizontal padding.' },
    'justified-text': { say: 'In a column this narrow, justified text stretches the spaces between words. Use text-align: left, widen the column, or enable hyphens: auto if you want it justified.' },
    'undersized-ui-text': { say: 'Links, buttons, labels and table cells below 11px are hard to read and hard to tap. Set them at 11px or more, in the footer too.' },
    'all-caps-body': { say: 'Long passages in uppercase are hard to read, because we recognize words by their shape. Reserve uppercase for short labels and headings.' },
    'repeated-container-text': { say: 'The same text shows three or more times inside one card or panel. Say it once, in the slot where it matters most.' },
    'gpt-thin-border-wide-shadow': { say: 'Every card in this row has both a hairline border and a wide, soft shadow. Across the row, commit to one: a defined edge or a soft elevation.' },
    'codex-grid-background': { say: 'A grid of thin lines is drawn behind the page as decoration. Keep grids for a canvas, a map or a blueprint, and use product structure or a plain surface elsewhere.' },
    'theater-slop-phrase': { say: 'The copy dismisses something as “theater”. Say plainly what the thing does or does not do.' },
  };
})();
