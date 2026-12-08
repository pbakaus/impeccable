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
  // Gold behind the part that matters, with no outline; a browser window, its content from y 28 down.
  const mark = (x, y, w, h, r = 5) => `<rect x="${x}" y="${y}" width="${w}" height="${h}" rx="${r}" stroke="none" ${G}/>`;
  const screen = `<rect x="24" y="10" width="172" height="96" rx="10" ${W}/><path d="M24 25h172"/><path d="M34 17.5h.01M41 17.5h.01M48 17.5h.01" stroke-width="2.5"/>`;
  // Where a moving box was a moment ago; a picture's hills and sun, 152 by 88 like `page`; a white row on a gold page, so
  // the space between rows is the gold.
  const ghost = (x, y, ink) => `<rect x="${x}" y="${y}" width="28" height="28" rx="7" ${W} stroke="oklch(${ink}% 0 0)"/>`;
  const scene = (sun) => `<path d="M34.75 88l36-34 26 24 24-20 64.5 34"/><circle cx="146" cy="38" r="10" ${sun}/>`;
  const row = (y, inside) => `<rect x="44" y="${y}" width="132" height="15" rx="3" stroke="none" ${W}/>${inside}`;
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
    'flat-type-hierarchy': {
      now: 'Visitors get headings and text at nearly the same size, so it’s hard to tell where to look first.',
      gain: 'Make your headings clearly bigger. People spot the main point, then find the part they came for.',
      draw: [
        `${page}${mark(44, 22, 88, 20)}${type(48, 37, 14, 'Lunch menu')}${type(48, 60, 13, 'Soup of the day')}${type(48, 83, 12.5, 'With warm bread')}`,
        `${page}${mark(44, 22, 128, 28)}${type(48, 43, 21, 'Lunch menu')}${type(48, 69, 14, 'Soup of the day')}${type(48, 88, 10, 'With warm bread')}`,
      ],
    },
    'heading-rhythm': {
      now: 'The heading sits too close to the text above, so visitors can connect it to the wrong part.',
      gain: 'Leave more space above the heading than below it. People see right away which text it goes with.',
      draw: [
        `${page}${lines(50, 28, 116)}${mark(46, 43, 60, 13)}${bars(49.5, [52, 48])}${lines(50, 80, 116)}`,
        `${page}${lines(50, 28, 116)}${mark(46, 60, 60, 13)}${bars(66.5, [52, 48])}${lines(50, 82, 116)}`,
      ],
    },
    'monotonous-spacing': {
      now: 'Most gaps are the same size, so visitors have to work out what goes with what.',
      gain: 'Keep related things close and leave more space between groups. People see how the page is laid out at a glance.',
      draw: [
        `<rect x="34" y="10" width="152" height="96" rx="10" ${G}/>${row(17, bars(24.5, [53, 62]))}${row(39.5, '<path d="M51 47h110"/>')}${row(61.5, bars(69, [53, 62]))}${row(84, '<path d="M51 91.5h110"/>')}`,
        `<rect x="34" y="10" width="152" height="96" rx="10" ${G}/>${row(17, bars(24.5, [53, 62]))}${row(30, '<path d="M51 37h110"/>')}${row(71, bars(78.5, [53, 62]))}${row(84, '<path d="M51 91h110"/>')}`,
      ],
    },
    'oversized-h1': {
      now: 'A long headline takes over the first screen and leaves little room for what visitors came for.',
      gain: 'Make it smaller, or cut it to a few words. People can see what you offer and where to press.',
      draw: [
        `<clipPath id="win"><rect x="24.75" y="10.75" width="170.5" height="94.5" rx="9"/></clipPath>${screen}${type(34, 47, 19.5, 'Warm bread')}${type(34, 69, 19.5, 'and cakes, made')}${type(34, 91, 19.5, 'here every day')}<g clip-path="url(#win)"><rect x="34" y="99" width="60" height="20" rx="6" ${G}/></g>`,
        `${screen}${type(34, 43, 13, 'Warm bread and cakes,')}${type(34, 58, 13, 'made here every day')}${lines(34, 69, 170, 1)}<rect x="34" y="78" width="60" height="19" rx="6" ${G}/><path d="M48 87.5h32"/>`,
      ],
    },
    'extreme-negative-tracking': {
      now: 'Visitors see letters squeezed so tight that they run into each other.',
      gain: 'Give the letters more room. People recognize each word right away.',
      draw: [
        `${page}${mark(44, 29, 92, 58)}${type(50, 53, 25, 'Summer', 'letter-spacing="-3.4"')}${type(50, 78, 25, 'evenings', 'letter-spacing="-3.4"')}`,
        `${page}${mark(44, 29, 122, 58)}${type(50, 53, 25, 'Summer')}${type(50, 78, 25, 'evenings')}`,
      ],
    },
    'wide-tracking': {
      now: 'Letters are spread so far apart that visitors have to piece the words together.',
      gain: 'Bring the letters back to normal spacing. People read whole words at a time.',
      draw: [
        `${page}${mark(44, 49, 134, 21)}${type(48, 42, 14, 'We bake it', 'letter-spacing="4.6"')}${type(48, 64, 14, 'fresh every', 'letter-spacing="4.6"')}${type(48, 86, 14, 'morning', 'letter-spacing="4.6"')}`,
        `${page}${mark(44, 49, 84, 21)}${type(48, 42, 14, 'We bake it')}${type(48, 64, 14, 'fresh every')}${type(48, 86, 14, 'morning')}`,
      ],
    },
    'all-caps-body': {
      now: 'Visitors get a long passage in capitals, where every word is the same blocky shape.',
      gain: 'Use normal upper and lower case. People know words by their shape, so reading takes less effort.',
      draw: [
        `${page}${mark(44, 24, 130, 20)}${mark(44, 48, 130, 20)}${mark(44, 72, 130, 20)}${type(49, 39, 14, 'WE BAKE IT ALL')}${type(49, 63, 14, 'BY HAND EARLY')}${type(49, 87, 14, 'EACH MORNING')}`,
        `${page}${mark(44, 24, 130, 20)}${mark(44, 48, 130, 20)}${mark(44, 72, 130, 20)}${type(49, 39, 14, 'We bake it all')}${type(49, 63, 14, 'by hand early')}${type(49, 87, 14, 'each morning')}`,
      ],
    },
    'justified-text': {
      now: 'Each line is stretched to fill a narrow column, and visitors get uneven gaps between the words.',
      gain: 'Line the text up on the left. The words stay evenly spaced, so people can read along smoothly.',
      draw: [
        `${page}${mark(82, 27, 46, 14, 3)}${mark(74, 43, 18, 14, 3)}${mark(124, 43, 18, 14, 3)}${mark(100, 59, 38, 14, 3)}${mark(95.5, 75, 5, 14, 2)}${bars(34, [52, 26], [132, 36])}${bars(50, [52, 18], [96, 24], [146, 22])}${bars(66, [52, 44], [142, 26])}${bars(82, [52, 40], [104, 20])}`,
        `${page}${[[81.5, 27], [73.5, 43], [109.5, 43], [99.5, 59], [95.5, 75]].map(([x, y]) => mark(x, y, 5, 14, 2)).join('')}${bars(34, [52, 26], [90, 36])}${bars(50, [52, 18], [82, 24], [118, 22])}${bars(66, [52, 44], [108, 26])}${bars(82, [52, 40], [104, 20])}`,
      ],
    },
    'gray-on-color': {
      now: 'Gray words look washed out on a colored background, and visitors can pass right over them.',
      gain: 'Use near-black on a light color, or white on a dark one. People notice your words and can read them easily.',
      draw: ['oklch(62% 0 0)', 'var(--ink)'].map((ink) => `<rect x="34" y="20" width="152" height="76" rx="10" ${G}/><text x="50" y="66" stroke="none" fill="${ink}" font-family="Albert Sans" font-size="29" font-weight="600">Read me</text><path d="M50 80h86" stroke="${ink}"/>`),
    },
    'body-text-viewport-edge': {
      now: 'Text runs right up to the edge of the screen, or past it, and visitors can lose the start of a line.',
      gain: 'Keep the text inside the screen with space on both sides. People can easily find where each line starts.',
      draw: [
        `${screen}${bars(42, [28, 40], [76, 56], [140, 52])}${bars(58, [28, 60], [96, 34], [138, 54])}${bars(74, [28, 30], [66, 62], [136, 56])}${bars(90, [28, 52], [88, 40])}`,
        `${screen}<path d="M24.75 25.75h24v79.5H34a9.25 9.25 0 0 1-9.25-9.25zM195.25 25.75h-24v79.5H186a9.25 9.25 0 0 0 9.25-9.25z" stroke="none" ${G}/>${bars(42, [60, 30], [98, 62])}${bars(58, [60, 52], [120, 38])}${bars(74, [60, 22], [90, 70])}${bars(90, [60, 44], [112, 22])}`,
      ],
    },
    'text-overflow': {
      now: 'Words spill out of their box, and visitors see them cut off or running into something else.',
      gain: 'Let the words wrap onto a new line. People can read all of them, on any size of screen.',
      draw: [
        `<rect x="13" y="26" width="92" height="64" rx="9" ${G}/><rect x="115" y="26" width="92" height="64" rx="9" ${W}/>${type(21, 52, 14, 'Fresh sandwiches')}${type(125, 52, 14, 'Hot soup')}${lines(21, 68, 58)}${lines(125, 68, 58)}`,
        `<rect x="13" y="26" width="92" height="64" rx="9" ${G}/><rect x="115" y="26" width="92" height="64" rx="9" ${W}/>${type(21, 46, 14, 'Fresh')}${type(21, 62, 14, 'sandwiches')}${type(125, 46, 14, 'Hot soup')}${lines(21, 76, 58, 1)}${lines(125, 62, 58)}`,
      ],
    },
    'text-occlusion': {
      now: 'Something sits on top of the words, so visitors can only read part of them.',
      gain: 'Give each one its own space. People get the whole message.',
      draw: [
        `${page}${type(48, 46, 18, 'Open until')}${type(48, 70, 18, 'midnight')}<rect x="76" y="26" width="36" height="54" rx="7" ${G}/>`,
        `${page}${type(46, 50, 16, 'Open until')}${type(46, 72, 16, 'midnight')}<rect x="136" y="31" width="36" height="54" rx="7" ${G}/>`,
      ],
    },
    'edge-flush-cards': {
      now: 'A card is pushed up against the edge of its row, and visitors see it as if it’s been cut off.',
      gain: 'Leave the same space at both ends of the row. People see the whole card, corners and all.',
      draw: [
        `<clipPath id="row"><rect x="20.75" y="20.75" width="178.5" height="74.5" rx="9"/></clipPath><rect x="20" y="20" width="180" height="76" rx="10" ${W}/><g clip-path="url(#row)">${[36, 94, 152].map((x) => `<rect x="${x}" y="34" width="50" height="48" rx="8" ${x === 152 ? G : W}/>${lines(x + 10, 52, 28)}`).join('')}</g>`,
        `<rect x="20" y="20" width="180" height="76" rx="10" ${W}/>${[36, 87, 138].map((x) => `<rect x="${x}" y="34" width="46" height="48" rx="8" ${x === 138 ? G : W}/>${lines(x + 10, 52, 26)}`).join('')}`,
      ],
    },
    'first-viewport-column-overflow': {
      now: 'Visitors scroll down one long column with empty space beside it.',
      gain: 'Keep the two columns close in length and move the rest below. People take in your opening on one screen.',
      draw: [
        `<rect x="40" y="6" width="140" height="104" rx="10" ${W}/>${bars(22, [52, 46])}${lines(52, 34, 46)}<rect x="112" y="16" width="56" height="84" rx="6" ${G}/>${[28, 40, 52, 64, 76, 88].map((y) => `<path d="M122 ${y}h36"/>`).join('')}`,
        `<rect x="40" y="6" width="140" height="104" rx="10" ${W}/>${bars(22, [52, 46])}${lines(52, 34, 46)}<rect x="112" y="16" width="56" height="34" rx="6" ${G}/><path d="M122 28h36M122 38h24"/><rect x="52" y="62" width="116" height="36" rx="6" ${W}/><path d="M62 74h96M62 86h60"/>`,
      ],
    },
    'em-dash-overuse': {
      now: 'Long dashes keep breaking up the text, so visitors stop and start as they read.',
      gain: 'Use commas and periods for most of them. People can follow each sentence from start to finish.',
      draw: [
        `${page}${[[87, 28], [150, 28], [85, 51], [83, 74]].map(([x, y]) => `${mark(x, y, 19, 17, 3)}<path d="M${x + 3} ${y + 9}h13" stroke-width="2" stroke-linecap="butt"/>`).join('')}${type(50, 42, 15, 'Soup')}${type(108.5, 42, 15, 'bread')}${type(50, 65, 15, 'cake')}${type(106.5, 65, 15, 'all made')}${type(50, 88, 15, 'here')}${type(104.5, 88, 15, 'by hand')}`,
        `${page}${mark(83, 28, 10, 20, 3)}${mark(80.5, 51, 10, 17, 3)}${mark(137.5, 74, 10, 17, 3)}${type(50, 42, 15, 'Soup,')}${type(97, 42, 15, 'bread and')}${type(50, 65, 15, 'cake.')}${type(95, 65, 15, 'All made')}${type(50, 88, 15, 'here by hand.')}`,
      ],
    },
    'theater-slop-phrase': {
      now: 'Calling something “theater” tells visitors what you think of it, but leaves out what you do.',
      gain: 'Say what you do in plain words. People can see what they get from you.',
      draw: [
        `${page}${mark(43, 60, 136, 25)}${type(48, 50, 17, 'No more')}${type(48, 78, 17, 'hygiene theater')}`,
        `${page}${mark(43, 32, 114, 53)}${type(48, 50, 17, 'We clean the')}${type(48, 78, 17, 'kitchen daily')}`,
      ],
    },
    'repeated-container-text': {
      now: 'Visitors read the same words three times or more in one box.',
      gain: 'Say it once, where it helps most. The space you free up can tell people something new.',
      draw: [
        `${page}${[[22, 'Open today'], [47, 'Open today'], [72, 'Open today']].map(([y, words]) => `${mark(44, y, 88, 21)}${type(50, y + 15.5, 14, words)}`).join('')}`,
        `${page}${mark(44, 22, 88, 21)}${type(50, 37.5, 14, 'Open today')}${type(50, 62.5, 14, 'Warm bread')}${type(50, 87.5, 14, 'and hot soup')}`,
      ],
    },
    'bounce-easing': {
      now: 'Things bounce or wobble into place, and visitors wait for them to settle.',
      gain: 'Let them slow down gently and stop. People can start reading sooner.',
      draw: [
        `<path d="M18 92h184"/><path d="M34 22q22 8 30 56q20-76 48 0q16-48 34 0q10-24 24 0" stroke-dasharray="4 5"/>${ghost(20, 8, 76)}${ghost(74, 26, 66)}${ghost(115, 40, 54)}<rect x="158" y="64" width="28" height="28" rx="7" ${G}/>`,
        `<path d="M18 92h184"/>${ghost(20, 64, 76)}${ghost(82, 64, 66)}${ghost(124, 64, 54)}<rect x="158" y="64" width="28" height="28" rx="7" ${G}/><path d="M34 46h134m-8-7 8 7-8 7"/>`,
      ],
    },
    'pulsing-dot': {
      now: 'A small dot keeps pulsing, and it pulls visitors’ eyes away from what they’re reading.',
      gain: 'Keep the dot still, and save the pulse for things that change live. People can read in peace.',
      draw: [
        `<rect x="26" y="34" width="168" height="48" rx="24" ${W}/><circle cx="56" cy="58" r="28" opacity=".35"/><circle cx="56" cy="58" r="20" opacity=".6"/><circle cx="56" cy="58" r="13"/><circle cx="56" cy="58" r="6.5" ${G}/>${type(92, 63.5, 16, 'Open today')}`,
        `<rect x="35" y="34" width="150" height="48" rx="24" ${W}/><circle cx="61" cy="58" r="6.5" ${G}/>${type(78, 63.5, 16, 'Open today')}`,
      ],
    },
    'blinking-cursor': {
      now: 'A typing cursor blinks where nothing can be typed, so visitors may wait for more words or try to type.',
      gain: 'Keep the cursor for boxes people can type in. They know your words are all there and where to write.',
      draw: [
        `${page}${type(48, 47, 19, 'Warm bread')}<rect x="161" y="30" width="7" height="21" rx="1" ${G}/><path d="M164.5 25v-5M173 27l3-4M156 27l-3-4"/><rect x="48" y="64" width="124" height="25" rx="7" ${W}/>`,
        `${page}${type(48, 47, 19, 'Warm bread')}<rect x="48" y="64" width="124" height="25" rx="7" ${W}/><rect x="57" y="68" width="6" height="17" rx="1" ${G}/>`,
      ],
    },
    'clipped-overflow-container': {
      now: 'A menu or tip opens and gets cut off by the box around it, so visitors miss some of it.',
      gain: 'Let it open past the edge of the box. People can see every choice and pick the one they want.',
      draw: [
        `<clipPath id="box"><rect x="30.75" y="10.75" width="158.5" height="54.5" rx="9"/></clipPath><rect x="30" y="10" width="160" height="56" rx="10" ${W}/>${bars(26, [44, 30])}<path d="M104 24l5 5 5-5"/>${lines(44, 42, 36)}<g clip-path="url(#box)"><rect x="100" y="38" width="76" height="68" rx="8" ${G}/><path d="M112 53h44M112 72h52M112 91h36"/></g>`,
        `<rect x="30" y="10" width="160" height="56" rx="10" ${W}/>${bars(26, [44, 30])}<path d="M104 24l5 5 5-5"/>${lines(44, 42, 36)}<rect x="100" y="38" width="76" height="68" rx="8" ${G}/><path d="M112 53h44M112 72h52M112 91h36"/>`,
      ],
    },
    'buried-raster': {
      now: 'There’s a picture here, but it’s so faint or covered up that visitors can’t see it.',
      gain: 'Let the picture show, or take it out. People either get to enjoy it or have less to load.',
      draw: [
        `<rect x="34" y="14" width="152" height="88" rx="10" ${G}/><g opacity=".16">${scene('')}</g>`,
        `${page}${scene(G)}`,
      ],
    },

    // To be drawn.
    'border-accent-on-rounded': { say: 'A thick accent border on a rounded card, where the border clashes with the rounded corners. Remove the border or the border-radius.' },
    'ai-color-palette': { say: 'Purple and violet gradients, and cyan on dark, are on a great many sites. Choose a distinctive, intentional palette.' },
    'cream-palette': { say: 'A warm cream or beige page background is the safe choice on a great many sites. Choose a background that comes from a deliberate palette.' },
    'hard-offset-shadow': { say: 'A sharp, unblurred shadow set at least 4px to the side can be part of an intentional style. Check whether it fits the design you have in mind.' },
    'dark-glow': { say: 'A colored glow around an element, or a colored blurred shadow on a dark background. Use neutral elevation shadows and subtle, purposeful lighting instead.' },
    'radial-halo': { say: 'A colored radial gradient, strong at the center and fading out, used as a background glow on a dark page. Ground the surface with a solid or subtly shifted background instead.' },
    'radial-spotlight-glow': { say: 'An accent-colored radial gradient behind a section, bright enough to read as a cloud over the copy. Let the surface stand on its own, or light it with a deliberate material accent.' },
    'icon-tile-stack': { say: 'A small rounded-square icon container above a heading is the feature card most sites use. Try a side-by-side icon and heading, or let the icon sit in flow without its own container.' },
    'italic-serif-display': { say: 'An oversized italic serif as the main headline is on a great many landing pages. Set it roman, or move to a non-serif display face. An editorial page may well want this.' },
    'hero-eyebrow-chip': { say: 'A tiny uppercase label or pill right above an oversized headline. Drop it, work it into the headline, or run it as a navigation breadcrumb instead.' },
    'numbered-section-labels': { say: 'Small numbers sit next to section headings, section after section. Let hierarchy, content and rhythm carry the sequence.' },
    'marketing-buzzword': { say: 'Phrases like streamline, empower and world-class could be about any product. Pick a specific verb and noun that says what yours literally does.' },
    'aphoristic-cadence': { say: 'Three or more sections end on the same kind of short, punchy contrast. Once is fine. Vary the others so each section sounds like you.' },
    'gpt-thin-border-wide-shadow': { say: 'Every card in this row has both a hairline border and a wide, soft shadow. Across the row, commit to one: a defined edge or a soft elevation.' },
    'codex-grid-background': { say: 'A grid of thin lines is drawn behind the page as decoration. Keep grids for a canvas, a map or a blueprint, and use product structure or a plain surface elsewhere.' },
  };
})();
