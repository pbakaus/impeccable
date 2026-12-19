import { describe, it } from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { runInNewContext } from 'node:vm';

const ROOT = fileURLToPath(new URL('..', import.meta.url));
const RS_SOURCE = readFileSync(join(ROOT, 'crates/live/src/live_sandbox.rs'), 'utf-8');
const RUNTIME_MATCH = RS_SOURCE.match(/const COMPONENT_MOUNT_RUNTIME_JS: &str = r#"([\s\S]*?)"#;/);
assert.ok(RUNTIME_MATCH, 'COMPONENT_MOUNT_RUNTIME_JS must exist in live_sandbox.rs');
const RUNTIME_JS = RUNTIME_MATCH[1];

function mountComponent(componentName, source, mockProps = {}) {
  const NodeCtor = { ELEMENT_NODE: 1, TEXT_NODE: 3 };
  function makeText(text) {
    return {
      nodeType: 3,
      nodeValue: String(text),
      parentNode: null,
      get textContent() { return this.nodeValue; },
    };
  }
  function makeEl(tag, ns = null) {
    const attrs = {};
    const style = {
      setProperty(k, v) { this[k] = String(v); },
      removeProperty(k) { delete this[k]; },
    };
    const listeners = new Map();
    const el = {
      nodeType: 1,
      tagName: ns ? tag : tag.toUpperCase(),
      localName: tag,
      namespaceURI: ns,
      attrs,
      style,
      childNodes: [],
      parentNode: null,
      hidden: false,
      value: '',
      checked: false,
      type: 'text',
      get lastChild() { return this.childNodes[this.childNodes.length - 1] || null; },
      setAttribute(k, v) {
        attrs[k] = String(v);
        if (k === 'type') this.type = String(v);
        if (k === 'id') this.id = String(v);
      },
      getAttribute(k) { return Object.hasOwn(attrs, k) ? attrs[k] : null; },
      removeAttribute(k) { delete attrs[k]; },
      appendChild(child) {
        child.parentNode = this;
        this.childNodes.push(child);
        return child;
      },
      replaceChild(next, old) {
        const idx = this.childNodes.indexOf(old);
        if (idx >= 0) {
          old.parentNode = null;
          next.parentNode = this;
          this.childNodes[idx] = next;
        }
        return old;
      },
      removeChild(child) {
        const idx = this.childNodes.indexOf(child);
        if (idx >= 0) {
          child.parentNode = null;
          this.childNodes.splice(idx, 1);
        }
        return child;
      },
      addEventListener(type, fn) {
        if (!listeners.has(type)) listeners.set(type, new Set());
        listeners.get(type).add(fn);
      },
      removeEventListener(type, fn) {
        listeners.get(type)?.delete(fn);
      },
      dispatch(type, ev = {}) {
        for (const fn of listeners.get(type) || []) fn(ev);
      },
      get textContent() {
        return this.childNodes.map((c) => c.textContent).join('');
      },
      set textContent(v) {
        this.childNodes = v ? [makeText(v)] : [];
      },
      find(pred) {
        const stack = [...this.childNodes];
        while (stack.length) {
          const cur = stack.shift();
          if (cur.nodeType === 1) {
            if (pred(cur)) return cur;
            stack.push(...cur.childNodes);
          }
        }
        return null;
      },
      findAll(pred) {
        const out = [];
        const walk = (n) => {
          for (const c of n.childNodes) {
            if (c.nodeType === 1) {
              if (pred(c)) out.push(c);
              walk(c);
            }
          }
        };
        walk(this);
        return out;
      },
    };
    return el;
  }

  const mount = makeEl('div');
  const errBox = makeEl('div');
  errBox.hidden = true;
  const propsEl = makeEl('script');
  propsEl.textContent = JSON.stringify(mockProps);
  const srcEl = makeEl('script');
  srcEl.textContent = JSON.stringify({ componentName, source });

  const byId = {
    'sandbox-mount': mount,
    'sandbox-error': errBox,
    'impeccable-mock-props': propsEl,
    'impeccable-component-source': srcEl,
  };

  const microtasks = [];
  const ctx = {
    Node: NodeCtor,
    document: {
      getElementById: (id) => byId[id] || null,
      createElement: (tag) => makeEl(tag),
      createElementNS: (ns, tag) => makeEl(tag, ns),
      createTextNode: makeText,
    },
    queueMicrotask: (fn) => microtasks.push(fn),
    console,
  };
  runInNewContext(RUNTIME_JS, ctx);
  while (microtasks.length) microtasks.shift()();
  return { mount, errBox, flushMicrotasks: () => { while (microtasks.length) microtasks.shift()(); } };
}

describe('live-sandbox inline JSX/TSX mount runtime', () => {
  it('mounts semicolon-less imports, anonymous default TSX, local types, commented generics, useEffect cleanup, numeric CSS px, and preserves input identity across setState', () => {
    const src = `import React from 'react'
import {
  useState,
  useEffect,
  useRef
} from 'react'
import './card.css'

export interface CardProps {
  title: string
  count?: number
}

type Tone = 'warm' | 'cool'

export default function ({ title, count = 2 }: CardProps): JSX.Element {
  type Label = string;
  interface LocalHint {
    text: string;
  }
  const [query, setQuery] = useState<string>('')
  const [initial] = useState<number /* initial */> /* note */ (7)
  const [effects, setEffects] = useState<number>(0)
  const [cleanups, setCleanups] = useState<number>(0)
  const ref = useRef<HTMLInputElement | null>(null)
  const label: Label = 'Filter'
  const hint: LocalHint = { text: 'Works as expected' }
  const tone = 'warm' as Tone

  useEffect(() => {
    setEffects((n: number): number => n + 1)
    return () => { setCleanups((c: number) => c + 1) }
  }, [query])

  return (
    <section data-tone={tone} style={{ width: 240, paddingTop: 16, opacity: 0.85, zIndex: 5 }}>
      <h1>{title}</h1>
      <p className="hint">{hint.text}</p>
      <label htmlFor="q">{label}</label>
      <input id="q" ref={ref} value={query} onChange={(e: any) => setQuery(e.target.value)} />
      <p className="out">{query}|{count}|{initial}|{effects}|{cleanups}</p>
    </section>
  )
}
`;
    const { mount, errBox, flushMicrotasks } = mountComponent('Component', src, { title: 'Vesper', count: 3 });
    assert.equal(errBox.hidden, true, errBox.textContent);
    const sec = mount.find((n) => n.tagName === 'SECTION');
    assert.ok(sec);
    assert.equal(sec.style.width, '240px');
    assert.equal(sec.style.paddingTop, '16px');
    assert.equal(sec.style.opacity, '0.85');
    assert.equal(sec.style.zIndex, '5');
    assert.equal(mount.find((n) => n.tagName === 'H1').textContent, 'Vesper');
    assert.equal(mount.find((n) => n.getAttribute('class') === 'hint').textContent, 'Works as expected');
    assert.equal(mount.find((n) => n.getAttribute('class') === 'out').textContent, '|3|7|1|0');

    // In-place reconciliation keeps the exact <input> DOM node and re-runs effect + cleanup.
    const input = mount.find((n) => n.tagName === 'INPUT');
    input.value = 'ab';
    input.dispatch('input', { target: input });
    flushMicrotasks();
    assert.equal(mount.find((n) => n.tagName === 'INPUT'), input, 'input DOM node must stay identical');
    assert.equal(mount.find((n) => n.getAttribute('class') === 'out').textContent, 'ab|3|7|2|1');
  });

  it('preserves JSX text with semicolons, unmatched parens, and closing tags before parens while rewriting same-line exports', () => {
    const src1 = `const Card = () => <p>Choose (optional</p>; export default Card;`;
    const r1 = mountComponent('Card', src1);
    assert.equal(r1.errBox.hidden, true, r1.errBox.textContent);
    assert.equal(r1.mount.find((n) => n.tagName === 'P').textContent, 'Choose (optional');

    const src2 = `export default function Card() { return <p>Use CSV; import files; done</p>; }`;
    const r2 = mountComponent('Card', src2);
    assert.equal(r2.errBox.hidden, true, r2.errBox.textContent);
    assert.equal(r2.mount.find((n) => n.tagName === 'P').textContent, 'Use CSV; import files; done');

    const src3 = `const Card = () => <div><span>Hello</span>(world)<b>!</b></div>; export default Card;`;
    const r3 = mountComponent('Card', src3);
    assert.equal(r3.errBox.hidden, true, r3.errBox.textContent);
    const div = r3.mount.find((n) => n.tagName === 'DIV');
    assert.equal(div.childNodes.length, 3);
    assert.equal(div.childNodes[0].tagName, 'SPAN');
    assert.equal(div.childNodes[0].textContent, 'Hello');
    assert.equal(div.childNodes[1].textContent, '(world)');
    assert.equal(div.childNodes[2].tagName, 'B');
    assert.equal(div.childNodes[2].textContent, '!');
  });
});
