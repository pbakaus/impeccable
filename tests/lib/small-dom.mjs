// A page just big enough for the extension's scripts that draw on one (content/*.js) and its cards (issue-cards.js): a
// tree, events that bubble, simple selectors, and a box and computed style per element, which a test sets (`box`, `css`).
// No layout and no cascade: what needs those is tried in a browser.
import vm from 'node:vm';

const camel = (name) => name.replace(/-(\w)/g, (_, c) => c.toUpperCase());
const DEFAULT = { display: 'block', visibility: 'visible', opacity: '1', position: 'static', overflowY: 'visible', backgroundColor: 'rgba(0, 0, 0, 0)', backgroundImage: 'none', backgroundClip: 'border-box', color: 'rgb(0, 0, 0)', fontSize: '16px', fontWeight: '400', colorScheme: 'normal' };

function simple(node, part) {
  const bare = part.replace(/:is\(([^()]*)\)/g, '');
  for (const [, any] of part.matchAll(/:is\(([^()]*)\)/g)) if (!any.split(',').some((one) => simple(node, one.trim()))) return false;
  return [...bare.matchAll(/([#.]?)([\w-]+)|\[([\w-]+)(?:=["']?([^"'\]]*)["']?)?\]|:([\w-]+)(?:\(([^)]*)\))?|\*/g)].every(([all, mark, name, attr, value, pseudo, arg]) => {
    if (all === '*') return true;
    if (attr) return node.hasAttribute(attr) && (value === undefined || node.getAttribute(attr) === value);
    if (pseudo === 'nth-of-type') return node.parentElement.children.filter((c) => c.localName === node.localName).indexOf(node) + 1 === Number(arg);
    if (pseudo) return !!node.states?.has(pseudo);
    return mark === '#' ? node.id === name : mark === '.' ? node.classList.contains(name) : node.localName === name;
  });
}
const tokens = (selector) => selector.replace(/\s*>\s*/g, ' > ').trim().split(/\s+(?![^([]*[)\]])/);
const list = (selector) => selector.split(/,(?![^([]*[)\]])/).map((one) => tokens(one));
function matches(node, parts) {
  const rest = [...parts];
  if (!simple(node, rest.pop())) return false;
  if (!rest.length) return true;
  if (rest.at(-1) === '>') return !!node.parentElement && matches(node.parentElement, rest.slice(0, -1));
  for (let up = node.parentElement; up; up = up.parentElement) if (matches(up, rest)) return true;
  return false;
}

export function smallPage({ width = 1000, height = 800, globals = {} } = {}) {
  const heard = new Map();
  const add = (map, type, callback) => map.set(type, [...(map.get(type) ?? []), callback]);
  const drop = (map, type, callback) => map.set(type, (map.get(type) ?? []).filter((each) => each !== callback));
  let document;

  class Element {
    constructor(tag) { Object.assign(this, { localName: tag, childNodes: [], parentNode: null, attributes: new Map(), heard: new Map(), states: new Set(), hidden: false, inert: false, css: {}, box: [0, 0], value: '' }); this.style = { setProperty(name, value) { this[name] = value; } }; }
    get tagName() { return this.localName.toUpperCase(); }
    get nodeType() { return 1; }
    get childElementCount() { return this.children.length; }
    get children() { return this.childNodes.filter((node) => node instanceof Element); }
    get parentElement() { return this.parentNode instanceof Element && !this.parentNode.host ? this.parentNode : null; }
    get firstChild() { return this.childNodes[0] ?? null; }
    get lastChild() { return this.childNodes.at(-1) ?? null; }
    get previousElementSibling() { const all = this.parentNode.children; return all[all.indexOf(this) - 1] ?? null; }
    get isConnected() { const root = this.getRootNode(); return root === document || !!root.host?.isConnected; }
    getRootNode() { let node = this; while (node.parentNode) node = node.parentNode; return node === document?.documentElement ? document : node; }
    setAttribute(name, value) { this.attributes.set(name, String(value)); }
    getAttribute(name) { return this.attributes.get(name) ?? null; }
    hasAttribute(name) { return this.attributes.has(name); }
    get id() { return this.getAttribute('id') ?? ''; }
    get className() { return this.getAttribute('class') ?? ''; }
    set className(value) { this.setAttribute('class', value); }
    get classList() {
      const all = () => this.className.split(/\s+/).filter(Boolean);
      const toggle = (name, on = !all().includes(name)) => { this.className = [...all().filter((each) => each !== name), ...(on ? [name] : [])].join(' '); };
      return { contains: (name) => all().includes(name), toggle, add: (...names) => names.forEach((name) => toggle(name, true)), remove: (...names) => names.forEach((name) => toggle(name, false)), [Symbol.iterator]: () => all()[Symbol.iterator]() };
    }
    get dataset() {
      const name = (key) => `data-${String(key).replace(/[A-Z]/g, (c) => `-${c.toLowerCase()}`)}`;
      return new Proxy({}, { get: (_, key) => this.attributes.get(name(key)), set: (_, key, value) => { this.setAttribute(name(key), value); return true; }, deleteProperty: (_, key) => { this.attributes.delete(name(key)); return true; } });
    }
    get textContent() { return this.childNodes.map((node) => node.data ?? node.textContent).join(''); }
    set textContent(text) { this.replaceChildren(...(text ? [String(text)] : [])); }
    get innerText() { return this.textContent; }
    // Markup is the extension's own drawings: kept as an element that holds it.
    set innerHTML(markup) { const drawn = new Element('svg'); drawn.markup = markup; this.content = { firstChild: drawn }; }
    insertAdjacentHTML() {}
    put(nodes, at) {
      const made = nodes.map((node) => (node instanceof Element ? node : { nodeType: 3, data: String(node), remove() { this.parentNode.childNodes = this.parentNode.childNodes.filter((each) => each !== this); } }));
      for (const node of made) if (node instanceof Element) node.remove();
      for (const node of made) node.parentNode = this;
      this.childNodes.splice(at ?? this.childNodes.length, 0, ...made);
    }
    append(...nodes) { this.put(nodes); }
    insertBefore(node, next) { node.remove(); this.put([node], next ? this.childNodes.indexOf(next) : undefined); }
    after(...nodes) { this.parentNode.put(nodes, this.parentNode.childNodes.indexOf(this) + 1); }
    before(...nodes) { this.parentNode.put(nodes, this.parentNode.childNodes.indexOf(this)); }
    replaceChildren(...nodes) { for (const node of this.childNodes) node.parentNode = null; this.childNodes = []; this.put(nodes); }
    remove() { if (!this.parentNode) return; if (this.contains(document.activeElement)) document.activeElement = document.body; this.parentNode.childNodes = this.parentNode.childNodes.filter((node) => node !== this); this.parentNode = null; }
    contains(node) { for (; node; node = node.parentNode) if (node === this) return true; return false; }
    matches(selector) { return list(selector).some((parts) => matches(this, parts)); }
    closest(selector) { for (let node = this; node; node = node.parentElement) if (node.matches(selector)) return node; return null; }
    querySelectorAll(selector) { const found = []; const walk = (node) => { for (const kid of node.children) { if (kid.matches(selector)) found.push(kid); walk(kid); } }; walk(this); return found; }
    querySelector(selector) { return this.querySelectorAll(selector)[0] ?? null; }
    attachShadow({ mode }) { const root = new Element('#shadow'); root.host = this; this.drawn = root; if (mode === 'open') this.shadowRoot = root; return root; }
    addEventListener(type, callback) { add(this.heard, type, callback); }
    removeEventListener(type, callback) { drop(this.heard, type, callback); }
    focus() { const was = document.activeElement; document.activeElement = this; if (was !== this) fire(this, 'focusin', { relatedTarget: was }); }
    /** `[width, height]`, or `[left, top, width, height]`. */
    getBoundingClientRect() { const [left, top, w, h] = this.box.length === 4 ? this.box : [0, 0, ...this.box]; return { left, top, width: w, height: h, right: left + w, bottom: top + h, x: left, y: top }; }
    get offsetWidth() { return this.getBoundingClientRect().width; }
    get offsetHeight() { return this.getBoundingClientRect().height; }
    get clientWidth() { return width; }
    get scrollWidth() { return (this.scroll ?? this.getBoundingClientRect()).width; }
    get scrollHeight() { return (this.scroll ?? this.getBoundingClientRect()).height; }
    getContext() { return paintOf(this); }
  }
  // Colors alone: what a fill leaves on one pixel, and what was last put there as a picture.
  function paintOf(canvas) {
    let seen = [0, 0, 0];
    const read = (color) => {
      if (color === 'Canvas') return [255, 255, 255, 1];
      if (color[0] === '#') { const hex = color.length === 4 ? [...color.slice(1)].map((c) => c + c).join('') : color.slice(1); return [...hex.match(/../g).map((c) => parseInt(c, 16)), 1]; }
      const [r, g, b, a = 1] = color.match(/[\d.]+/g).map(Number);
      return [r, g, b, a];
    };
    return {
      clearRect() { seen = [0, 0, 0]; },
      fillRect() { const [r, g, b, a] = read(this.fillStyle); seen = [r, g, b].map((v, i) => Math.round(v * a + seen[i] * (1 - a))); },
      getImageData: () => ({ data: Uint8ClampedArray.from([...seen, 255]) }),
      createImageData: (w, h) => ({ data: new Uint8ClampedArray(w * h * 4) }),
      putImageData(image) { canvas.image = image; },
    };
  }

  /** Sends `type` up from `target` (the window last), as the person's own unless `isTrusted` says otherwise. */
  function fire(target, type, more = {}) {
    const path = [];
    for (let node = target; node; node = node.parentNode ?? node.host) path.push(node);
    let stopped = false;
    const event = { type, target, isTrusted: true, detail: 1, defaultPrevented: false, composedPath: () => path, preventDefault() { this.defaultPrevented = true; }, stopImmediatePropagation() { stopped = true; }, stopPropagation() { stopped = true; }, ...more };
    // The window's are the extension's, in the capture phase: first.
    for (const map of [heard, ...path.map((node) => node.heard)]) for (const callback of map?.get(type) ?? []) if (!stopped) callback(event);
    return event;
  }

  const html = new Element('html');
  const body = new Element('body');
  document = { documentElement: html, body, activeElement: body, createElement: (tag) => new Element(tag), createElementNS: (_, tag) => new Element(tag),
    addEventListener: (type, callback) => html.addEventListener(type, callback), removeEventListener: (type, callback) => html.removeEventListener(type, callback), dispatchEvent: ({ type }) => fire(html, type), querySelectorAll: (selector) => html.querySelectorAll(selector), querySelector: (selector) => html.querySelector(selector), elementFromPoint: () => null };
  html.append(body);
  Object.assign(html, { box: [width, height] });
  Object.assign(body, { box: [width, height] });

  const clock = { now: 0, jobs: [], frames: [] };
  const later = (callback, ms = 0, every = false) => { const job = { callback, at: clock.now + ms, every: every ? ms : 0 }; clock.jobs.push(job); return job; };
  const stop = (job) => { clock.jobs = clock.jobs.filter((each) => each !== job); };
  const window = { addEventListener: (type, callback) => add(heard, type, callback), removeEventListener: (type, callback) => drop(heard, type, callback) };
  const context = vm.createContext({
    document, window, ...window, Event, Element, SVGElement: class {}, CSS: { escape: (text) => text }, location: new URL('https://tidy.example/prices'), innerWidth: width, innerHeight: height, scrollX: 0, scrollY: 0,
    getComputedStyle: (node) => ({ ...DEFAULT, ...node.css, ...(node.style.color ? { color: node.style.color } : {}) }),
    performance: { now: () => clock.now }, setTimeout: (callback, ms) => later(callback, ms), clearTimeout: stop, setInterval: (callback, ms) => later(callback, ms, true), clearInterval: stop,
    requestAnimationFrame: (callback) => later(callback, 16), cancelAnimationFrame: stop, atob, focus() {}, scrollBy() {}, ...globals,
  });
  return {
    context, document, html, body, fire,
    heard: (type) => heard.get(type)?.length ?? 0,
    /** An element in the page: `css` its computed style, `box` its place. */
    add(tag, { css = {}, box = [0, 0], text = '', in: parent = body, ...attributes } = {}) {
      const made = new Element(tag);
      Object.assign(made, { css, box });
      for (const [name, value] of Object.entries(attributes)) made.setAttribute(name, value);
      if (text) made.append(text);
      parent.append(made);
      return made;
    },
    run: (source) => vm.runInContext(source, context),
    /** Moves the clock, running what falls due, and lets promises settle between. */
    async wait(ms) {
      const end = clock.now + ms;
      for (;;) {
        await new Promise((r) => setImmediate(r));
        const next = clock.jobs.filter((job) => job.at <= end).sort((a, b) => a.at - b.at)[0];
        if (!next) break;
        clock.now = next.at;
        if (next.every) next.at += next.every; else stop(next);
        next.callback();
      }
      clock.now = end;
    },
  };
}
