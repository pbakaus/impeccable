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
  // Real words; a row of words as bars, each [x, width]; the white card most drawings are on.
  const type = (x, y, size, words, more = '') => `<text x="${x}" y="${y}" stroke="none" fill="var(--ink)" font-family="Albert Sans" font-size="${size}" font-weight="600" ${more}>${words}</text>`;
  const bars = (y, ...words) => `<path d="${words.map(([x, w]) => `M${x} ${y}h${w}`).join('')}" stroke-width="5"/>`;
  const page = `<rect x="34" y="14" width="152" height="88" rx="10" ${W}/>`;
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
    'straggler': {
      now: 'Visitors see one word left by itself under the paragraph.',
      gain: 'Bring a second word down beside it. Your paragraph ends in a tidy shape that’s easy on the eye.',
      draw: [
        `${page}${bars(34, [52, 26], [88, 40], [138, 30])}${bars(50, [52, 42], [104, 22], [136, 32])}${bars(66, [52, 20], [82, 34], [126, 42])}<rect x="46" y="75" width="32" height="18" rx="5" stroke="none" ${G}/>${bars(84, [52, 20])}`,
        `${page}${bars(34, [52, 26], [88, 40], [138, 30])}${bars(50, [52, 42], [104, 22], [136, 32])}${bars(66, [52, 20], [82, 34])}<rect x="46" y="75" width="84" height="18" rx="5" stroke="none" ${G}/>${bars(84, [52, 42], [104, 20])}`,
      ],
    },
    'unbalanced-heading': {
      now: 'Visitors read nearly all of the heading, then drop to a new line for the little that’s left.',
      gain: 'Split the heading into even lines. People take it in as one thought.',
      draw: [
        `${page}<rect x="44" y="48" width="35" height="21" rx="5" stroke="none" ${G}/>${type(48, 41, 15, 'Warm bread every')}${type(48, 63, 15, 'day')}${lines(48, 82, 100)}`,
        `${page}<rect x="44" y="48" width="77" height="21" rx="5" stroke="none" ${G}/>${type(48, 41, 15, 'Warm bread')}${type(48, 63, 15, 'every day')}${lines(48, 82, 100)}`,
      ],
    },
    'line-length': {
      now: 'Visitors have to look so far back for the next line that it’s easy to lose their place.',
      gain: 'Make the column narrower. People find the next line right away and keep reading.',
      draw: [
        `<rect x="14" y="14" width="192" height="88" rx="10" ${W}/><path d="M28 32h164M28 42h164M28 74h164M28 84h108"/><path d="M190 48L32 67M43 60l-11 7 12.5 5" stroke="var(--gold)" stroke-width="4"/>`,
        `<rect x="14" y="14" width="192" height="88" rx="10" ${W}/><path d="M76 32h68M76 42h68M76 74h68M76 84h44"/><path d="M142 48L80 67M89 58l-9 9 12 3" stroke="var(--gold)" stroke-width="4"/>`,
      ],
    },
    'tight-leading': {
      now: 'Visitors get lines packed so close together that they blur into one block.',
      gain: 'Add space between the lines. People can follow each one with ease, even in a long paragraph.',
      draw: [
        `${page}${type(48, 48, 17, 'Come by for')}${type(48, 63, 17, 'coffee, cake')}${type(48, 78, 17, 'and a chat')}<path d="M168 36v43M163 36h10M163 79h10" stroke="var(--gold)" stroke-width="3"/>`,
        `${page}${type(48, 38, 17, 'Come by for')}${type(48, 63, 17, 'coffee, cake')}${type(48, 88, 17, 'and a chat')}<path d="M168 25v66M163 25h10M163 91h10" stroke="var(--gold)" stroke-width="3"/>`,
      ],
    },
    'overused-font': {
      now: 'Visitors see a font they know from plenty of other sites.',
      gain: 'Pick a font with its own character. People start to recognize your site by its look.',
      draw: [
        [16, 82, 148].map((x) => `<rect x="${x}" y="24" width="56" height="68" rx="9" ${x === 82 ? G : W}/>${type(x + 28, 62, 28, 'Aa', 'text-anchor="middle"')}${lines(x + 14, 76, 28, 1)}`).join(''),
        [16, 82, 148].map((x) => `<rect x="${x}" y="24" width="56" height="68" rx="9" ${x === 82 ? G : W}/>${x === 82 ? `<text x="110" y="67" stroke="none" fill="var(--ink)" font-family="Alumni Sans" font-size="50" font-weight="800" text-anchor="middle">Aa</text>` : type(x + 28, 62, 28, 'Aa', 'text-anchor="middle"')}${lines(x + 14, 76, 28, 1)}`).join(''),
      ],
    },
    'skipped-heading': {
      now: 'Visitors who listen to the page hear the headings jump a level, and can wonder what they missed.',
      gain: 'Use the heading levels in order. People with a screen reader can go straight to the part they want.',
      draw: [
        `${page}${type(48, 40, 16, 'H1')}${bars(35, [76, 92])}<rect x="62" y="47" width="108" height="20" rx="5" stroke="var(--gold)" stroke-width="2.5" stroke-dasharray="5 5"/>${type(80, 90, 16, 'H3')}${bars(85, [108, 60])}`,
        `${page}${type(48, 40, 16, 'H1')}${bars(35, [76, 92])}<rect x="58" y="46" width="116" height="22" rx="5" stroke="none" ${G}/>${type(64, 63, 16, 'H2')}${bars(58, [92, 76])}${type(80, 90, 16, 'H3')}${bars(85, [108, 60])}`,
      ],
    },
    'tiny-text': {
      now: 'Visitors have to lean in or zoom to read this text.',
      gain: 'Make it 14px or bigger. People can read it comfortably, wherever they’re sitting.',
      draw: [
        `${page}<path d="M50 34h44M50 39h40M50 44h44M50 49h30" stroke-width="1"/><path d="M144 76l20 20" stroke-width="5"/><circle cx="126" cy="58" r="26" ${G}/><path d="M111 51h30M111 58h30M111 65h18" stroke-width="3"/>`,
        `${page}<rect x="46" y="24" width="94" height="68" rx="6" stroke="none" ${G}/>${type(54, 43, 17, 'Easy to')}${type(54, 63, 17, 'read from')}${type(54, 83, 17, 'right here')}`,
      ],
    },
    'undersized-ui-text': {
      now: 'Visitors have to look closely to make out a small label or button.',
      gain: 'Make the words bigger. People can tell what to press at a glance.',
      draw: [
        `${page}${lines(52, 34, 116)}<rect x="52" y="60" width="116" height="30" rx="8" ${G}/>${type(110, 77, 6, 'Book a table', 'text-anchor="middle"')}`,
        `${page}${lines(52, 34, 116)}<rect x="52" y="60" width="116" height="30" rx="8" ${G}/>${type(110, 80, 14.5, 'Book a table', 'text-anchor="middle"')}`,
      ],
    },
    'cramped-padding': {
      now: 'Visitors see words pressed up against the edge of their box.',
      gain: 'Give the words room on every side. People see them first, and the box looks finished.',
      draw: [
        `<rect x="60" y="37" width="100" height="42" rx="6" ${G}/>${type(61.5, 54, 20, 'Open until')}${type(61.5, 75, 20, 'midnight')}`,
        `<rect x="34" y="14" width="152" height="88" rx="10" ${G}/>${type(58, 54, 20, 'Open until')}${type(58, 77, 20, 'midnight')}`,
      ],
    },
    'kicker-above-heading': {
      now: 'Visitors read a small label before they get to the heading.',
      gain: 'Work those words into the heading, or leave them out. People get your point in one read.',
      draw: [
        `${page}<rect x="44" y="23" width="104" height="16" rx="4" stroke="none" ${G}/>${type(48, 34.5, 9, 'FROM OUR OVEN', 'letter-spacing="1.6"')}${type(48, 62, 17, 'Warm bread')}${lines(48, 80, 110)}`,
        `${page}<rect x="44" y="46" width="118" height="23" rx="5" stroke="none" ${G}/>${type(48, 40, 17, 'Warm bread')}${type(48, 63, 17, 'from our oven')}${lines(48, 82, 110)}`,
      ],
    },
    'gradient-text': {
      now: 'Visitors see letters that change color partway, so some stand out less than others.',
      gain: 'Use one solid color. Every letter is just as clear, so people catch your words right away.',
      draw: [
        `<linearGradient id="fade"><stop offset=".05" stop-color="var(--ink)"/><stop offset=".5" stop-color="var(--gold)"/><stop offset="1" stop-color="var(--gold-wash)"/></linearGradient>${page}<text x="48" y="62" stroke="none" fill="url(#fade)" font-family="Albert Sans" font-size="29" font-weight="800">Say hello</text>${lines(48, 80, 110, 1)}`,
        `${page}<text x="48" y="62" stroke="none" fill="var(--ink)" font-family="Albert Sans" font-size="29" font-weight="800">Say hello</text><path d="M48 80h71" stroke="var(--gold)" stroke-width="4"/>`,
      ],
    },
    'marquee': {
      now: 'Visitors have to wait for things to slide past, and some are gone before they’ve had a look.',
      gain: 'Let everything stay still. People can look at all of it for as long as they like.',
      draw: [
        `<clipPath id="strip"><rect x="20" y="22" width="180" height="72" rx="10"/></clipPath><rect x="20" y="22" width="180" height="72" rx="10" ${W}/><g clip-path="url(#strip)"><circle cx="24" cy="48" r="15" ${W}/><rect x="58" y="34" width="28" height="28" rx="5" ${W}/><path d="M122 33l17 29h-34z" ${W}/><circle cx="170" cy="48" r="15" ${W}/><rect x="192" y="34" width="28" height="28" rx="5" ${W}/></g><rect x="20" y="22" width="180" height="72" rx="10"/><path d="M152 79H68M78 71l-10 8 10 8" stroke="var(--gold)" stroke-width="4"/>`,
        `<rect x="20" y="14" width="180" height="88" rx="10" ${W}/><circle cx="62" cy="37" r="13" ${G}/><rect x="98" y="25" width="24" height="24" rx="5" ${G}/><path d="M158 24l15 25h-30z" ${G}/><path d="M62 65l14 13-14 13-14-13z" ${G}/><rect x="94" y="69" width="32" height="18" rx="9" ${G}/><path d="M150 66h16l8 12-8 12h-16l-8-12z" ${G}/>`,
      ],
    },

    // To be drawn.
    'border-accent-on-rounded': { say: 'A thick accent border on a rounded card, where the border clashes with the rounded corners. Remove the border or the border-radius.' },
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
    'numbered-section-labels': { say: 'Small numbers sit next to section headings, section after section. Let hierarchy, content and rhythm carry the sequence.' },
    'em-dash-overuse': { say: 'The body text leans on long dashes, at least eight of them close together. Prefer commas, colons, periods or parentheses.' },
    'marketing-buzzword': { say: 'Phrases like streamline, empower and world-class could be about any product. Pick a specific verb and noun that says what yours literally does.' },
    'aphoristic-cadence': { say: 'Three or more sections end on the same kind of short, punchy contrast. Once is fine. Vary the others so each section sounds like you.' },
    'oversized-h1': { say: 'A full-sentence headline at display size takes up the first screen and leaves little room for anything else. Set long headlines smaller, or tighten the copy.' },
    'body-text-viewport-edge': { say: 'Body text runs right up to the edge of the window. Wrap it in a container with at least 16px (ideally 24 to 32px) of horizontal padding.' },
    'justified-text': { say: 'In a column this narrow, justified text stretches the spaces between words. Use text-align: left, widen the column, or enable hyphens: auto if you want it justified.' },
    'all-caps-body': { say: 'Long passages in uppercase are hard to read, because we recognize words by their shape. Reserve uppercase for short labels and headings.' },
    'repeated-container-text': { say: 'The same text shows three or more times inside one card or panel. Say it once, in the slot where it matters most.' },
    'gpt-thin-border-wide-shadow': { say: 'Every card in this row has both a hairline border and a wide, soft shadow. Across the row, commit to one: a defined edge or a soft elevation.' },
    'codex-grid-background': { say: 'A grid of thin lines is drawn behind the page as decoration. Keep grids for a canvas, a map or a blueprint, and use product structure or a plain surface elsewhere.' },
    'theater-slop-phrase': { say: 'The copy dismisses something as “theater”. Say plainly what the thing does or does not do.' },
  };
})();
