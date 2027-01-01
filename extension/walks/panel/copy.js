// Every word a person reads from journeys, in one place: the side panel and the badge on the journey's tab. The
// person sees a "workflow" and a "journey"; no internal name appears here. A refusal or an early ending the service
// names by a code says what the terminal and the person's agent say: its words are in walks/journey-lines.js.
//
// Voice: short and plain, a little human where nothing failed, never cute about a failure, said once.

import LINES from '../journey-lines.js';

/** The side panel's line for a refusal or an early ending, from the table every door reads (walks/journey-lines.js). */
const told = (section, code, vars = {}) => LINES[section][code].panel
  .replace(/\{([^}|]+)(?:\|([^}]*))?\}/g, (_, name, fallback) => vars[name] || LINES.facts[name] || fallback || '');

const issues = (n) => (n === 1 ? '1 issue' : `${n} issues`);
const hostOf = (url) => { try { return new URL(url).host; } catch { return ''; } };

/** An element's words, short, for an agent. */
const cut = (text) => (text.length > 60 ? `${text.slice(0, 59).trimEnd()}…` : text);
/** Heat map's scores, 0 to 1: one under the first blends in, one from the second on stands out. */
const BLENDS_IN_UNDER = 0.35;
const STANDS_OUT_FROM = 0.6;
const standing = (t) => (t < BLENDS_IN_UNDER ? 'blends' : t < STANDS_OUT_FROM ? 'middle' : 'stands');

export const COPY = {
  product: 'Impeccable',

  /** Signed in, and the server says the account has no Impeccable Pro. */
  notPro: { line: 'This account doesn’t have Pro.', getPro: 'Get Pro', other: 'Use another account' },
  /** A copy loaded from the app's download, which Chrome doesn't update: a newer one is out. */
  update: { line: 'A newer Impeccable is out.', get: 'Get it' },
  signedOut: { line: 'You’re signed out.', pro: 'Sign in with Pro', more: 'your agent works in this browser, Live redesigns what you point at, personas try your app, and all of it learns your taste.', failed: 'Sign-in didn’t finish. Try again.', copy: 'This copy of Impeccable can’t sign in. Install Impeccable from the Chrome Web Store.', signingIn: 'Finish in the window Chrome opened.' },
  /** The signed-out home (locked 4 December 2026, build/extension-captures/uiux/COPY-DECISION.md) and its tools' screens. */
  out: {
    headline: 'Before you ship',
    look: 'The look',
    feel: 'The feel',
    slop: ['Slop check', 'See what looks vibe coded'],
    squint: ['Squint test', 'See what stands out'],
    notan: ['Notan test', 'Find your main button'],
    align: ['Align check', 'See what’s off'],
    heat: ['Heat map', 'Where eyes go'],
    journeys: ['Journeys', 'How your users find their way'],
    pro: 'PRO',
    /**
     * The Journeys tile's picture (tiles.js, locked 18 December 2026): Maya walks four pages, her cursor says the one
     * problem she hits on each, and the line under the pages follows her: "Maya is on Pricing", "Maya found 2 issues".
     */
    walk: {
      name: 'Maya',
      pages: ['Home', 'Pricing', 'Sign up', 'Checkout'],
      says: ['Where’s pricing?', 'Which plan is mine?', 'What’s this field for?'],
      buy: 'Buy',
      on: (page) => `is on ${page}`,
      found: (n) => `found ${n} issue${n === 1 ? '' : 's'}`,
    },
    /** The Journeys tile's foot, signed in. */
    start: 'Start a journey',
    /** Under the picture of a page being read, while a check works (panel.js `read`). Squint and Notan test open at once and have none. */
    scanning: { slop: 'Scanning', align: 'Checking edges, icons and corners', heat: 'Finding what stands out' },
    /** The findings' first group: the shared list says "AI tells", and the panel never says AI. A stand-in until picked. */
    slopGroup: 'Vibe coded',
  },
  /**
   * Squint test and Notan test, each its own page (18 December 2026): the look's one question, a Yes that ends there and
   * a No that leads to the `step` (its `stepMarked` part marked), the box that asks for a click on the page and, once
   * there is one, what to ask of the agent. `why`, under them in Did you know? (locked 8 December 2026): the fact, who
   * says it (the link, then the rest of the credit), and what it means for their page, in our words.
   */
  focus: {
    squint: {
      question: 'Can you spot your main message\u00a0at\u00a0a\u00a0glance?', marked: 'main message',
      step: 'Select what people should notice first.', stepMarked: 'notice first',
      next: 'Ask your agent to make this the first thing people notice.',
      request: 'Make this the first thing people notice on the page. Make it bigger or bolder, or tone down what competes with it.',
      proof: 'To check, blur a screenshot of the page: it should be what stands out first.',
      why: {
        fact: 'People get a feel for your page in less than a blink',
        by: 'Google Research', link: 'https://research.google/blog/users-love-simple-and-familiar-designs-why-websites-need-to-make-a-great-first-impression/', role: '',
        ours: 'Give them one clear thing to see.',
      },
    },
    notan: {
      question: 'Can you spot your main button without color?', marked: 'main button',
      step: 'Select your main button.', stepMarked: 'main button',
      next: 'Ask your agent to make this easy to spot, even without color.',
      request: 'This is the main button. Make it easy to spot without relying on color: clearly darker or lighter than what’s around it.',
      proof: 'To check, turn a screenshot of the page gray: the button should still be easy to find.',
      why: {
        fact: 'Light and dark have a powerful effect on attention',
        by: 'Maureen Stone', link: 'https://www.perceptualedge.com/articles/b-eye/choosing_colors.pdf', role: ', color researcher',
        ours: 'Use them to point people to your main button.',
      },
    },
    /** Under the two small pages of each look's picture. */
    stands: 'Stands out',
    lost: 'Gets lost',
    yes: 'Yes',
    good: 'You’re good.',
    no: 'No',
    /** The box, before anything is picked; with the look off, `off` under it. */
    click: 'Click on your page.',
    off: 'Turn the check back on to pick something.',
    know: 'Did you know?',
    hide: 'Show original page',
    show: 'Turn check back on',
    clear: 'Clear',
    copy: 'Copy for your agent',
    copied: 'Copied',
    paste: 'Now paste it into your agent.',
    uncopied: 'Couldn’t copy it. Try again.',
    /** What is copied: the element as the page has it (content/focus-overlay.js `describe`), and what to do with it. */
    forAgent: (url, kind, { kind: what, text, selector, now }) => [
      `Page: ${url}`, `Element: ${selector} (${what}${text ? ` “${cut(text)}”` : ''})`, `Now: ${now}`, '',
      COPY.focus[kind].request, 'Keep the wording and the rest of the design as they are.', COPY.focus[kind].proof,
    ].join('\n'),
  },
  /** Heat map, signed out: what stands out on screen, in colors over the page. Its picked box is the looks', and their words for copying. */
  heat: {
    question: 'Does your best part stand\u00a0out?', marked: 'stand\u00a0out',
    step: 'Select what people should notice.', stepMarked: 'notice',
    from: 'Blends in',
    to: 'Stands out',
    bar: 'Colors from blends in to stands out',
    how: 'How we calculate it',
    howSpoken: 'How we calculate it, opens in a new tab',
    page: 'https://impeccable.style/heat-map',
    why: {
      fact: 'People notice what looks different from what’s around it',
      by: 'Jeremy Wolfe', link: 'https://search.bwh.harvard.edu/new/pubs/FiveFactors_Wolfe-Horowitz_2017.pdf', role: ', vision researcher',
      ours: 'Let only your best part look different.',
    },
    off: 'Turn the heat map back on to pick something.',
    hide: 'Show original page',
    show: 'Turn heat map back on',
    next: ({ t }) => ({
      blends: 'It blends in right now. Ask your agent to help it stand out.',
      middle: 'It’s in the middle. Ask your agent to help it stand out more.',
      stands: 'It already stands out. Ask your agent to keep the rest calmer.',
    })[standing(t)],
    failed: 'Couldn’t make a heat map of this page',
    failedHow: 'Give it a moment to finish loading, then try again.',
    again: 'Try again',
    forAgent: (url, { kind, text, selector, t }) => [
      `Page: ${url}`, `Element: ${selector} (${kind}${text ? ` “${cut(text)}”` : ''})`, `How much it stands out on this screen: ${Math.round(t * 100)} of 100`, '',
      standing(t) === 'stands' ? 'This is the most important thing here, and it already stands out. Keep it as it is, and calm what competes with it.'
        : 'This matters most on this screen. Make it stand out: more contrast with the background, or a stronger color. Calm what competes with it.',
      'Keep the wording and the rest of the design as they are.', 'To check, make the heat map again: this should be one of the strongest spots.',
    ].join('\n'),
  },
  top: { walking: 'On', noSite: 'Open a web page to start a journey.', back: 'Back' },
  /** Align check, when it couldn't run. */
  check: {
    /** Couldn't check at all: why, when it's one a person can act on. */
    failed: (why) => (/chrome:|chrome-extension:|webstore|Cannot access|cannot be scripted/i.test(why ?? '') ? 'Chrome doesn’t let extensions check this page.'
      : why === 'timeout' ? 'This page took too long to check. Check again once it has loaded.'
        : /too big/i.test(why ?? '') ? 'This page is too big to check. Try a smaller page.' : 'Couldn’t check this page.'),
    again: 'Check again',
  },
  /** A finding taken off a check's list, from its card's menu (issue-cards.js). */
  removed: {
    ask: 'Did we get this wrong?',
    one: 'Remove it from the list',
    all: (n) => `Remove all ${n} from the list`,
    list: 'Removed',
    back: 'Put back',
  },
  /** Align check, signed out. Its failures are Check's. `miss` is what is off, in the page's own words (content/align-overlay.js `missOf`). */
  alignCheck: {
    question: ['Do your edges, icons', 'and corners ', 'line up?'],
    found: (n) => (n === 1 ? '1 small thing to fix' : `${n} small things to fix`),
    how: (n) => (n === 1 ? 'See it in the list below.' : 'One message covers all of them.'),
    copy: (n) => (n === 1 ? 'Copy for your agent' : `Copy all ${n} for your agent`),
    copied: 'Copied',
    paste: 'Now paste it into your agent.',
    uncopied: 'Couldn’t copy it. Try again.',
    again: 'Check again',
    /** The two groups, by the part of the check each is from. `clean`: that part ran and found nothing; `checked` when it ran alone. */
    groups: {
      alignment: { name: 'Edges', clean: 'Your edges line up', checked: 'We checked your edges.' },
      optical: { name: 'Icons and corners', clean: 'Your icons and corners look right', checked: 'We checked your icons and corners.' },
    },
    clean: 'Everything lines up',
    /** Every one it found was removed from the list. */
    left: 'Nothing left to fix',
    checked: 'We checked your edges, icons and corners.',
    heads: ['Now', 'Better'],
    where: 'On your page',
    pick: 'Point at one to see it up close.',
    cards: {
      side: { part: 'alignment', name: 'A little too far left or right', now: 'Starts just past the line.', gain: 'Starts on the same line.' },
      up: { part: 'alignment', name: 'A little too high or low', now: 'One sits off the row.', gain: 'All sit on one row.' },
      icon: { part: 'optical', name: 'Icons a little high or low', now: 'The icon sinks below the word.', gain: 'The icon is level with the word.' },
      corner: { part: 'optical', name: 'Corners too round for their box', now: 'The gap is wider at the corner.', gain: 'The gap is the same all the way round.' },
    },
    place: ({ name, say }) => `${say}: ${name}`,
    /** What the agent gets: the page, then each fix in page order, in the instrument's own words too. */
    forAgent: (url, rows) => [`Page: ${url}`, '', 'Small fixes to make things line up:', ...rows.map(({ miss, detail }, i) => `${i + 1}. ${miss.name} (${miss.say}). ${detail.replace('optical text centre', 'visual text center')}`), '',
      'Keep the wording and the rest of the design as they are.'].join('\n'),
  },
  /** Squint test or Notan test, when it couldn’t open. */
  views: { failed: 'Couldn’t draw this page.' },
  /**
   * The cog's popover: who is signed in, Report an issue, and Sign out. `noAccount` is the cog's name where there is no
   * account (a server not yet offering sign-in), `settings` on Slop check, whose settings it holds.
   */
  account: { title: 'Account', noAccount: 'Help', settings: 'Settings', signedIn: 'Signed in as', sites: 'Sites your agent may use', help: 'Report an issue', signOut: 'Sign out' },
  /** Your personas, from the cog: the person's own, each with Remove (asking `ask.title` first), and the six everyone has. */
  yours: {
    title: 'Your personas',
    remove: 'Remove',
    removeOne: (name) => `Remove ${name}`,
    /** The two groups: their own, and the six everyone has. */
    mine: 'Made by you',
    default: 'Default',
    unremoved: (name) => `Couldn’t remove ${name}. Try again.`,
  },
  /** Just signed in: a moment, then the panel goes on. */
  connected: { line: 'You’re connected', who: 'Signed in as' },

  home: {
    ask: (name) => `What should ${name} try?`,
    /** The question over the home in three parts, the middle one marked (kept apart so a name such as Dmitry can't move
     *  the mark), and an example task under it, drawn as something typed. */
    goal: (name) => [`What should ${name} `, 'try', ' on your site?'],
    example: 'For example',
    exampleTask: 'Find a pair of wireless headphones and check its return policy.',
    /** Over the picked persona's two lines and the faces; See more opens the rest of their profile. */
    pick: 'Pick a persona',
    more: 'See more',
    less: 'See less',
    who: 'Personas',
    send: 'Start',
    failed: 'Couldn’t load your personas.',
    retry: 'Try again',
    signIn: 'Sign in again',
    make: 'Create a persona',
    /** The width a journey runs at: the group, and each choice. */
    width: 'Screen',
    widths: { desktop: 'Desktop', tablet: 'Tablet', phone: 'Phone' },
    /** How the persona sees the page on this journey (../sight.js): the group, each choice, and what it means (the plan's line). */
    sight: 'Sees',
    sights: { normal: 'Normal eyes', older: 'Blurry, low-contrast vision', 'colour-blind': 'Color-blind' },
    sees: { normal: 'Normal eyes: the page as it is', older: 'Blurry, low-contrast vision', 'colour-blind': 'Color-blind: red and green look alike' },
    /**
     * Under each choice's name on hover: how common it is (panel.js `COMMON`). `share` reads "About 5 in 10"; `who` is
     * the persona's name when its card gives an age, else nothing and the figure is a general one. Colour-blind takes
     * `men` and `women`, each as 1 in so many.
     */
    common: {
      normal: (share, who) => `${share} ${who ? `people in the US ${who}’s age` : 'adults in the US'} wear glasses or contacts.`,
      older: (share, who) => `${share} ${who ? `people in the US ${who}’s age` : 'people in the US over 40'} have a cataract.`,
      'colour-blind': (men, women) => `About 1 in ${men} men and 1 in ${women} women of Northern European descent have red-green color blindness.`,
    },
    share: { about: (n, of) => `About ${n} in ${of}`, fewer: (of) => `Fewer than 1 in ${of}` },
  },
  /** Create a persona's intro: these lines play above the box, one after another, and it stays on the last. */
  intro: ['Imagine you’re the persona.', 'How do you use the web each day?', 'What drives you mad in apps?', 'And what makes you smile?', 'Now tell us who you are.'],
  /** Make a persona: one description makes one (account/worker.js `create`). A refusal keys on the worker's reason. */
  make: {
    describe: 'Who are you, and what do you love or hate in apps?',
    action: 'Create',
    /** The persona's own device (`home.widths` names each), and one disability: each choice and its line, one for each in ../persona-options.json. */
    device: 'Preferred device',
    disability: 'Disability',
    disabilities: {
      none: ['None', ''],
      'low-vision': ['Low vision', 'blurry, low contrast'],
      blind: ['Blind', 'uses a screen reader'],
      'colour-blind': ['Color-blind', 'red and green look alike'],
      motor: ['Unsteady hands', 'slow and imprecise with a mouse or touch'],
      hearing: ['Hard of hearing', 'needs captions'],
      cognitive: ['Focus and memory', 'needs one step at a time'],
      dyslexia: ['Dyslexia', 'skims, reads slowly'],
    },
    /** On the + once the person has as many of their own as the server allows. */
    full: (max) => `You can make up to ${max || 3} personas for now`,
    making: 'Making your persona…',
    confirm: 'Confirm',
    /** Personas an app already has, instead of a new one: a modal. */
    fromApp: 'Use a persona from your app',
    pickApp: 'Pick an app',
    useThese: 'Use these personas',
    cancel: 'Cancel',
    close: 'Close',
    appNone: 'That app has no personas yet.',
    appFailed: 'Couldn’t load that app’s personas.',
    short: 'Say a bit more about them.',
    scope: 'Sign out and in again to make personas.',
    limit: (max) => `You can make up to ${max || 3} of your own.`,
    later: 'Couldn’t make it right now. Try again later.',
  },
  /** Talk to type: the mic in the ask box. A failure keys on the browser's error code; typing always still works. */
  voice: {
    talk: 'Talk to type',
    stop: 'Stop listening',
    listening: 'Listening…',
    'not-allowed': 'The microphone is blocked. You can still type.',
    'audio-capture': 'No microphone found. You can still type.',
    network: 'Talking needs an internet connection. You can still type.',
    failed: 'Couldn’t hear that. Try again, or type.',
    full: 'That’s all the box holds. Edit it, then go on.',
  },
  /** The page that asks for the microphone, once, in a tab of its own (walks/mic). */
  mic: {
    title: 'Talk to type',
    asking: 'Chrome is asking for your microphone.',
    why: 'It’s used only while the mic in the side panel is on. Chrome turns your voice into text with Google’s speech service; Impeccable never gets the audio.',
    on: 'Microphone on. Talk in the side panel.',
    blocked: 'The microphone is blocked. You can still type.',
    how: 'To talk later, allow the microphone for Impeccable in Chrome’s settings.',
    settings: 'Open settings',
    dismissed: 'Chrome didn’t get an answer.',
    again: 'Ask again',
    none: 'No microphone found. You can still type.',
  },
  why: {
    tab: 'A journey can’t start on this tab. Open a web page first.',
    unavailable: 'Journeys from the extension aren’t available yet.',
    scope: 'Sign in again to start journeys.',
    'not-pro': told('refused', 'not-pro'),
    plan: told('refused', 'bad-plan'),
    'too-many': told('refused', 'too-many'),
    'no-plan': told('refused', 'no-plan'),
    'not-team': told('refused', 'not-team'),
    'not-enabled': told('refused', 'not-enabled'),
    'no-persona': told('refused', 'no-persona'),
    busy: told('refused', 'busy'),
    'not-started': told('refused', 'not-started'),
    'bad-url': told('refused', 'bad-url'),
    'no-repo': told('refused', 'no-repo'),
    failed: 'Couldn’t do that. Try again.',
  },
  plan: {
    reading: (name) => `${name} is reading the task…`,
    title: (name) => `${name}’s plan`,
    risky: 'Some steps can’t be undone. Go ahead?',
    /** What a step that can't be undone does (delete, pay, send), said the same on the plan and when asked mid-journey. */
    undone: (kind) => `Can’t be undone${{ delete: ': it deletes something', pay: ': it pays', send: ': it sends something' }[kind] ?? ''}`,
    edit: 'Edit the task',
    start: 'Start journey',
    at: { tablet: 'At tablet width, 820 × 1180', phone: 'At phone width, 390 × 844' },
    /** The width picked, when the server could not be asked whether it takes one: the walk runs as the tab is. */
    atDesktop: 'At desktop width. Other widths aren’t available right now.',
  },

  walking: {
    line: (name) => `${name || 'Your persona'} is on the way`,
    first: (name) => `${name || 'Your persona'} is taking a first look.`,
    stuck: (name) => `${name || 'Your persona'} looks stuck`,
    /** On a step that was tried and did nothing. */
    missed: 'Didn’t work',
  },
  /** `signedIn`: Continue at a sign-in pause. */
  controls: { resume: 'Continue', signedIn: 'I’ve signed in', handback: 'Hand back', stop: 'Stop' },

  paused: { line: (name) => `Paused. ${name || 'Your persona'} waits right here.` },
  /**
   * A journey that paused itself at a sign-in: the side panel says it, and so does the toolbar icon's hover text, which
   * Chrome draws and no page can fake. Exactly three facts: sign in yourself, then press I’ve signed in; we do not
   * look while it is paused; no screenshots are taken while it is paused.
   */
  signIn: 'Sign in yourself, then press I’ve signed in. While it’s paused, we don’t look at the page and take no screenshots.',
  /** The same, once the sign-in page was pictured, every field blank, as the walk paused (control.js `stillAtSignIn`): that one picture said first. */
  signInPictured: 'We kept one picture of the sign-in page, every field blank. Sign in yourself, then press I’ve signed in. While you do, we don’t look or take pictures.',
  /** At that sign-in, once the tab sent something the pause held back: a sign-in with no press or key in the tab (a passkey, a phone, another site's frame). */
  signInHeld: 'Signing in another way? Press Stop, sign in, then start the journey again.',
  /** Continue or Hand back refused (control.js `attempt`), by why; `go` is the button's own name. */
  refused: {
    'sign-in': (go) => `Still on the sign-in page. Finish signing in, then press ${go}.`,
    script: (go) => `Not quite ready. Press ${go} again.`,
    tab: (go) => `DevTools or another extension may be using that tab. Close it, then press ${go} again.`,
    closed: () => 'That tab closed. Press Stop to end the journey.',
  },
  /** Before a deed the server marked (delete, pay, send), or before another site, on a journey with no plan: nothing is done until Yes. */
  ask: {
    title: 'Are you sure?',
    go: (name, host) => `Let ${name || 'your persona'} go to ${host}?`,
    yes: 'Yes',
    no: 'No',
    /** The time left to answer, in ms, from the deadline the server sent with the question; nothing without one. */
    left: (ms) => (ms < 60_000 ? 'Less than a minute left' : `About ${Math.round(ms / 60_000)} min left`),
    /** The person's own agent asks for a site (agent.js). */
    site: (name, host) => `Let ${name || 'your agent'} use ${host}?`,
    once: 'Allow once',
    always: 'Always allow',
    notNow: 'Not now',
  },
  /** The person's own agent driving their browser (agent.js): its line, and each step in the live log. */
  yourAgent: {
    line: (name) => `${name || 'Your agent'} is using your browser`,
    wants: (name) => `${name || 'Your agent'} wants to use your browser`,
    first: (name) => `${name || 'Your agent'} is looking at the page.`,
    opened: (where) => `Opened ${where}`,
    back: 'Went back',
    viewport: (width, height) => `Set the page to ${width} × ${height}`,
    clicked: (what) => `Clicked “${what}”`,
    clickedAt: (x, y) => `Clicked at ${x}, ${y}`,
    hovered: (what) => `Hovered “${what}”`,
    hoveredAt: (x, y) => `Hovered at ${x}, ${y}`,
    dragged: (what, to) => `Dragged ${what ? `“${what}”` : 'element'} to ${to ? `“${to}”` : 'target'}`,
    typed: (what, into) => `Typed “${what}”${into ? ` into “${into}”` : ''}`,
    pressed: (key) => `Pressed ${key}`,
    scrolled: 'Scrolled',
  },
  takeover: { line: (name) => `Your turn. ${name || 'Your persona'} picks up where you leave off.` },

  end: {
    done: (name) => `${name || 'Your persona'}’s done.`,
    // The web's outcome words (src/app-rpc/walk-outcome.ts), REN-2331.
    through: (name) => `${name || 'Your persona'} got through.`,
    friction: (name) => `${name || 'Your persona'} got through, with friction.`,
    partway: (name) => `${name || 'Your persona'} got partway.`,
    stuck: (name) => `${name || 'Your persona'} got stuck.`,
    outOfTime: (name) => `${name || 'Your persona'} ran out of time.`,
    stopped: (name) => `You stopped ${name || 'the journey'}.`,
    failed: 'The journey ended.',
    found: (name, n) => `${name || 'Your persona'} found ${issues(n)}`,
    beforeStop: 'before you stopped the journey',
    saidNo: (name, n) => `You said No at step ${n}, so ${name || 'your persona'} got partway.`,
    /** What the persona typed in, said when it ended: it's the person's tab now, and the page may still save that text. */
    /** `more`: it may have typed in other fields too, so the list is never said as if it were whole. */
    leftTyped: (name, fields, more = false) => {
      const named = fields.map((field, i) => (field ? `“${field}”` : i ? 'another field' : 'a field'));
      const list = more ? `${named.join(', ')} and maybe other fields` : named.length > 1 ? `${named.slice(0, -1).join(', ')} and ${named.at(-1)}` : named[0];
      return `${name || 'Your persona'} typed in ${list}. The page may still save that text.`;
    },
    /** The journey's own tab, left open because the person had it: every other tab it opened closes as it ends. */
    kept: {
      takeover: (name) => `You took over ${name ? `${name}’s` : 'the'} tab, so it stays open for you.`,
      'sign-in': (name) => `${name ? `${name}’s` : 'The'} tab paused for your sign-in, so it stays open for you.`,
    },
    home: 'Done',
    again: 'Try again',
    write: 'Write to us',
    /** The list of what a persona ran into, shown in the panel where the account has no app page to open (the store reviewer). */
    issues: (name) => `What ${name || 'your persona'} ran into`,
    see: (name) => `See ${name ? `${name}’s` : 'the'} journey`,
  },

  /** Every journey started from the extension, newest first: the button beside the cog, and the screen it opens. */
  history: {
    open: 'History',
    title: 'Your journeys',
    none: 'No journeys yet',
    noneHow: 'Yours will show up here.',
    recent: 'Last 24 hours',
    earlier: 'Earlier',
    failed: 'Couldn’t load your journeys.',
    /** Its review didn't finish, so its count is the walk's own: as the terminal and agents say it. */
    reviewIncomplete: 'Review didn’t finish',
    /** How a journey ended, as its end screen says it. */
    ended: {
      issues: (name, n) => `${name} found ${issues(n)}`,
      done: (name) => `${name}’s done`,
      stopped: (name) => `You stopped ${name}`,
      failed: (name) => `${name} didn’t finish`,
      running: (name) => `${name} is on the way`,
    },
    /** How a journey ended by the server's one list (`ending`), when it sends one: in the end screen's words. */
    ending: {
      through: (name) => `${name} got through`,
      friction: (name, n) => (n ? `${name} got through, with ${issues(n)}` : `${name} got through, with friction`),
      partway: (name) => `${name} got partway`,
      stuck: (name) => `${name} got stuck`,
      'out-of-time': (name) => `${name} ran out of time`,
      'said-no': (name) => `You said No, so ${name} got partway`,
      stopped: (name) => `${name}’s journey stopped`,
      'not-started': (name) => `${name} didn’t start`,
      failed: (name) => `${name} stopped early`,
    },
    when: (at, now = Date.now()) => {
      const minutes = Math.floor((now - at) / 60_000);
      if (minutes < 1) return 'Just now';
      if (minutes < 60) return `${minutes} min ago`;
      const hours = Math.floor(minutes / 60);
      if (hours < 24) return `${hours} h ago`;
      const days = Math.floor(hours / 24);
      if (days === 1) return 'Yesterday';
      if (days < 7) return `${days} days ago`;
      return new Date(at).toLocaleDateString('en-GB', { day: 'numeric', month: 'short' });
    },
  },

  failed: {
    'tab-closed': told('ended', 'tab-closed'),
    connection: 'The connection dropped. Try again.',
    'switched-off': told('ended', 'switched-off'),
    'left-site': (site) => told('ended', 'left-site', { host: hostOf(site) }),
    unguarded: 'The journey couldn’t run its safety checks on this page, so it stopped. Try again.',
    unanswered: (site, name) => told('ended', 'unanswered', { persona: name }),
    'held-too-long': told('ended', 'held-too-long'),
    'walk-paused': told('ended', 'walk-paused'),
  },

  badge: {
    here: (name) => `${name || 'Your persona'} is here`,
    paused: (name) => `${name || 'Your persona'} is paused`,
    signIn: (name) => `${name || 'Your persona'} paused for sign-in`,
    signInSub: 'Sign in on this page, then click I’ve signed in',
    yours: 'Your turn',
    step: (n) => (n > 0 ? `Step ${n}` : 'Starting'),
    inPanel: 'Read in panel',
    openPanel: 'Click the Impeccable icon to answer',
    stop: 'Stop',
  },

  tabGroup: (name) => `Impeccable · ${name}`,

  /** The corner of every picture on a journey whose persona sees differently (../sight.js). */
  seenAs: { older: 'As seen with blurry, low-contrast vision', 'colour-blind': 'As seen with color blindness' },

  /** The first time the panel is signed in: two screens, then the home. `points`: [icon, the fact, the fine print, a link after it: [words, url]]. */
  firstRun: {
    before: {
      title: 'Before you start',
      points: [
        ['cursor', 'It acts in your browser, signed in as you.', 'What it clicks and types counts as you.'],
        ['camera', 'It records the pages it visits.', 'Screenshots, video and steps go to Impeccable and its AI provider, and are kept for the replay. Keep it off private sites, like banking or health.', ['Privacy policy', 'https://app.impeccable.style/privacy']],
        ['warn', 'Pages can hide instructions.', 'Text you can’t see can try to steer it somewhere you didn’t ask.'],
        ['shield', 'You approve the plan first.', 'Steps that can’t be undone are marked !. Anything risky that isn’t on the plan is skipped.'],
      ],
      next: 'Got it',
    },
    tabGroup: {
      title: 'Journeys get their own tab group',
      line: 'Each journey opens in its own tab group, named after the persona. They see the pages in that group, and none of your other tabs.',
      /** The picture's two tabs, and its persona while none is loaded. */
      site: 'Tidy',
      other: 'Your email',
      example: 'Mira',
      next: 'Let’s go',
    },
  },
};
