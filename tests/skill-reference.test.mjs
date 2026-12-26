import { describe, it } from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync, readdirSync } from 'node:fs';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';

const ROOT = fileURLToPath(new URL('..', import.meta.url));

const skillMarkdown = (dir = join(ROOT, 'skill')) => readdirSync(dir, { withFileTypes: true }).flatMap((entry) => {
  const path = join(dir, entry.name);
  if (entry.isDirectory()) return entry.name === 'bin' ? [] : skillMarkdown(path);
  return entry.name.endsWith('.md') ? [path] : [];
});

// Command text in a skill file: fenced lines that name `impeccable` (and their continuations), and inline code spans that do or that start with a flag.
const commandText = (text) => {
  const out = [];
  let fenced = false;
  let continued = false;
  for (const line of text.replace(/\r\n?/g, '\n').split('\n')) {
    if (/^\s*```/.test(line)) { fenced = !fenced; continued = false; continue; }
    if (fenced) {
      if (continued || /impeccable(?:\.cmd)? [a-z]/.test(line)) out.push(line);
      continued = /\\\s*$/.test(line);
    }
    else for (const span of line.match(/`[^`]+`/g) ?? []) if (/impeccable(?:\.cmd)? [a-z]|^`--[a-z]/.test(span)) out.push(span);
  }
  return out;
};

const DOUBLE_QUOTED_VALUE = /"<[^"]*>"|"[A-Z_]{3,}"|--(?:text|reason|prompt|element-id|classes) "|error "|steer_done \["/;

// new-work.md plus the branch files it loads on the step that needs them.
const newWorkFlow = () => ['new-work.md', 'new-work-world.md', 'new-work-comp.md']
  .map((f) => readFileSync(join(ROOT, 'skill/reference', f), 'utf-8').replace(/\r\n?/g, '\n'))
  .join('\n');

describe('skill reference authoring contracts', () => {
  it('never puts page text inside a shell command when saving a report (#1715)', () => {
    for (const file of ['audit.md', 'audit.native.md', 'critique.md']) {
      const text = readFileSync(join(ROOT, 'skill/reference', file), 'utf-8');
      assert.doesNotMatch(text, /IMPECCABLE_(CRITIQUE|REPORT)_META=/, file);
      assert.match(text, /--meta /, file);
    }
  });

  it('keeps direction contracts in development-only surface briefs', () => {
    const newWork = readFileSync(join(ROOT, 'skill/reference/new-work.md'), 'utf-8').replace(/\r\n?/g, '\n');
    const recordDecision = newWork.match(/## 5\. Record the decision\n([\s\S]*?)\n## 6\./)?.[1] ?? '';

    assert.match(recordDecision, /development-only contract/);
    assert.match(recordDecision, /under `## Direction contract` in the relevant surface brief/);
    assert.match(recordDecision, /read the brief once more/i);
    assert.match(recordDecision, /all six contract blocks and the seed reference/);
    assert.match(recordDecision, /SEED REFERENCE concept-seed printed .*never the raw seed key/);

    for (const block of ['THESIS', 'OWN-WORLD', 'STORY', 'FIRST VIEWPORT', 'FORM', 'FINISH']) {
      assert.match(recordDecision, new RegExp(`${block}:`));
    }

    for (const browserArtifact of [
      /HTML or framework comments/,
      /hidden DOM/,
      /<template>/,
      /`data-\*` attributes/,
      /serialized props or state/,
      /React Server Component payloads/,
      /client bundles/,
      /metadata or JSON-LD/,
      /accessibility-only text/,
    ]) {
      assert.match(recordDecision, browserArtifact);
    }

    assert.match(recordDecision, /Never copy the direction contract into implementation source or any browser-delivered artifact/);
    assert.doesNotMatch(newWork, /contract in the artifact's opening comment/);
    assert.doesNotMatch(newWork, /survives the production build/);
    assert.doesNotMatch(newWork, /grep the built output/);
    assert.doesNotMatch(newWork, /emitted markup/);
    assert.doesNotMatch(newWork, /first child of the document's body/);
  });

  it('defines the FORM seed value for a direction pinned whole', () => {
    const newWork = newWorkFlow();
    const reviewer = readFileSync(join(ROOT, 'skill/agents/impeccable-finish-reviewer.md'), 'utf-8');

    assert.match(newWork, /pins whole, naming its world and its first-surface experience both in words you can quote/);
    assert.match(newWork, /a pin that leaves a dimension open, a direction you completed from a partial brief/);
    assert.match(newWork, /write `seed: none \(pinned\)` in place of both the list position and the reference, followed by the quoted words that pin it/);
    assert.match(newWork, /`seed: none \(pinned\)` when a direction pinned whole skipped it\) are present/);
    assert.match(newWork, /build-phase start --direction <seed reference, or none when it was unavailable or a direction pinned whole skipped the roll>/);
    assert.match(reviewer, /`seed: none \(pinned\)` stands only when the original request or the confirmed user answers pin both/);
  });

  it('collects the existing-DESIGN.md choice before the documenter writes', () => {
    const newWork = readFileSync(join(ROOT, 'skill/reference/new-work.md'), 'utf-8').replace(/\r\n?/g, '\n');
    const documenter = readFileSync(join(ROOT, 'skill/agents/impeccable-documenter.md'), 'utf-8').replace(/\r\n?/g, '\n');
    const handoff = newWork.match(/After the last correction[\s\S]*?<!-- rule:skill-documenter-records-the-world -->/)?.[0] ?? '';
    const inputContract = documenter.match(/## Input Contract\n([\s\S]*?)\n## Workflow/)?.[1] ?? '';

    assert.match(handoff, /\{\{ask_instruction\}\} Offer refresh, overwrite, or merge/);
    assert.ok(handoff.indexOf('{{ask_instruction}}') < handoff.indexOf('spawn the shipped documenter'), 'the choice is collected before the documenter is spawned');
    assert.match(inputContract, /refresh, overwrite, or merge/);
    assert.doesNotMatch(documenter, /update, not replace/);
    assert.match(documenter, /no choice arrived, write nothing/);
  });

  it('skips the detector and its degraded banner on native critique targets', () => {
    const critique = readFileSync(join(ROOT, 'skill/reference/critique.md'), 'utf-8').replace(/\r\n?/g, '\n');
    const orchestration = critique.match(/### Assessment Orchestration\n([\s\S]*?)\n<codex>/)?.[1] ?? '';

    assert.match(orchestration, /\*\*Native platforms\*\* \(`ios` \/ `android` \/ `adaptive`\): Assessment B does not apply/);
    assert.match(orchestration, /skip both sub-agent gates below, the Codex permission question included/);
    assert.match(critique, /Native platforms run A alone \(see Assessment Orchestration\)/);
    assert.match(critique, /- Native: `Method: design review only \(detector not applicable, native platform\)`/);
    assert.match(critique, /write `not applicable \(native platform\)` instead/);
  });

  it('keeps critique a fresh review that reads the earlier snapshot last', () => {
    const critique = readFileSync(join(ROOT, 'skill/reference/critique.md'), 'utf-8').replace(/\r\n?/g, '\n');
    const assessmentA = critique.match(/### Assessment A: Design Review\n([\s\S]*?)\n### Assessment B/)?.[1] ?? '';
    const sinceLastRun = critique.match(/### Deliver the Report\n[\s\S]*?\n### Since Last Run\n([\s\S]*?)\n### Persist the Snapshot/)?.[1] ?? '';

    assert.match(assessmentA, /every defect as its own finding/);
    assert.doesNotMatch(assessmentA, /snapshot|\.impeccable\/critique/);
    assert.match(critique, /#### All Findings\n/);
    assert.match(sinceLastRun, /`closed: true`/, 'the earlier snapshot is opened after the report is delivered and before this run is saved');
  });

  it('keeps reduced-motion guidance on the animation build path', () => {
    const animate = readFileSync(join(ROOT, 'skill/reference/animate.md'), 'utf-8').replace(/\r\n?/g, '\n');
    const accessibility = animate.match(/## Accessibility and control\n([\s\S]*?)\n## Verify/)?.[1] ?? '';
    const verify = animate.match(/## Verify\n([\s\S]*?)(?:\n## |$)/)?.[1] ?? '';

    assert.match(accessibility, /prefers-reduced-motion/);
    assert.match(accessibility, /intentional alternative/);
    assert.match(accessibility, /not disabling all motion/);
    assert.match(verify, /reduced[- ]motion/i);
  });

  it('uses an exact content fingerprint before inheriting a critique snapshot', () => {
    const critique = readFileSync(join(ROOT, 'skill/reference/critique.md'), 'utf-8').replace(/\r\n?/g, '\n');
    const polish = readFileSync(join(ROOT, 'skill/reference/polish.md'), 'utf-8').replace(/\r\n?/g, '\n');

    assert.match(critique, /records an exact content fingerprint/);
    assert.match(polish, /compares the file's exact current content fingerprint/);
    assert.match(polish, /Unchanged staged, unstaged, or untracked content remains current/);
    assert.match(polish, /any byte change, deletion, or replacement with a non-file closes the backlog/);
    assert.match(polish, /latest '<resolved target>' --json/);
    assert.match(polish, /exact `snapshot_file` identity/);
    assert.match(polish, /close '<resolved target>' '<snapshot_file returned by latest>'/);
    assert.match(polish, /if a newer critique landed meanwhile, its backlog stays live/);
    assert.doesNotMatch(polish, /git status|git log/);
  });

  it('routes visual decision fallback through wait capability and start failure', () => {
    const newWork = newWorkFlow();
    const visualDecisionPage = newWork.match(
      /A harness that can leave a shell blocked[\s\S]*?<!-- rule:skill-visual-decision-page -->/,
    )?.[0] ?? '';

    assert.match(visualDecisionPage, /cannot hold a blocking `--wait`/);
    assert.match(visualDecisionPage, /without starting the page/);
    assert.match(visualDecisionPage, /structured tool/);
    assert.match(visualDecisionPage, /first reply/);
    assert.match(visualDecisionPage, /exit code 2 from starting it/);
    assert.match(visualDecisionPage, /wait check before starting/);
    // Codex's exec_command returns a still-running --wait as a pollable session;
    // that is not a harness that backgrounds the command away (astra/sol, 2026-10-04).
    assert.match(visualDecisionPage, /session you can poll holds the wait/);
    assert.match(visualDecisionPage, /rerun `--wait` only after it exits without an answer/);
    assert.doesNotMatch(
      visualDecisionPage,
      /only exit code 2 from starting it routes the decision to the structured tool; that exit is the fallback/,
    );
  });

  it('lists every card kind the engine accepts in the identity rule', () => {
    const newWork = newWorkFlow();
    const telemetry = readFileSync(join(ROOT, 'crates/context/src/telemetry.rs'), 'utf-8');
    const cardKinds = telemetry.match(/pub const CARD_KINDS: .*? = \[(.*?)\];/)?.[1].match(/[a-z]+/g) ?? [];
    const identityRule = newWork.match(/Every option declares its identity: ([\s\S]*?), and each challenger carries/)?.[1] ?? '';

    assert.ok(cardKinds.includes('dealt'));
    for (const kind of cardKinds) {
      assert.match(identityRule, new RegExp(`\`${kind}\``));
    }
  });

  it('sizes the hand by the verdicts, never by a requested count', () => {
    const newWork = newWorkFlow();
    const handComposition = newWork.match(
      /The decision page shows three cards[\s\S]*?Add one card for your own top-ranked grounded candidate/,
    )?.[0] ?? '';

    assert.match(handComposition, /follows the verdicts, never a number the user named/);
    assert.match(handComposition, /say in one line why it is smaller, and offer a re-roll/);
    assert.match(handComposition, /A declined challenger is never promoted to fill a slot/);
    assert.match(handComposition, /standing exit does not count toward a requested number once the user has seen and rejected it/);
  });

  it('keeps touch-gesture verification in the adapt, audit, and harden references', () => {
    const adapt = readFileSync(join(ROOT, 'skill/reference/adapt.md'), 'utf-8').replace(/\r\n?/g, '\n');
    const audit = readFileSync(join(ROOT, 'skill/reference/audit.md'), 'utf-8').replace(/\r\n?/g, '\n');
    const harden = readFileSync(join(ROOT, 'skill/reference/harden.md'), 'utf-8').replace(/\r\n?/g, '\n');
    const verifyAdaptations = adapt.match(/## Verify Adaptations\n([\s\S]*?)\n## /)?.[1] ?? '';
    const responsive = audit.match(/### 4\. Responsive Design\n([\s\S]*?)\n### 5\./)?.[1] ?? '';
    const edgeCases = harden.match(/### Edge Cases & Boundary Conditions\n([\s\S]*?)\n### /)?.[1] ?? '';
    const verifyHardening = harden.match(/## Verify Hardening\n([\s\S]*?)(?:\n## |$)/)?.[1] ?? '';

    assert.match(verifyAdaptations, /\*\*Primary gesture\*\*/);
    assert.match(verifyAdaptations, /produced the evidence/);
    assert.match(verifyAdaptations, /verify layout, never a gesture/);
    assert.match(verifyAdaptations, /reported gap, not a blocker/);
    assert.match(verifyAdaptations, /\*\*Scroll across it\*\*[\s\S]*without activating it/);
    assert.match(responsive, /\*\*Broken touch interaction\*\*/);
    assert.match(responsive, /what stayed untested/);
    assert.match(responsive, /Exercise the gesture when a browser tool can synthesize touch/);
    assert.match(edgeCases, /\*\*Interrupted gestures\*\*[\s\S]*works without a reload/);
    assert.match(edgeCases, /clear the dragging state and release capture/);
    assert.match(verifyHardening, /\*\*Interrupted gestures\*\*/);
  });

  it('reads project personas from PRODUCT.md, not the retired Design Context section (#985)', () => {
    const critique = readFileSync(join(ROOT, 'skill/reference/critique.md'), 'utf-8');
    assert.doesNotMatch(critique, /Design Context/);
    assert.match(critique, /personas from PRODUCT\.md's `## Users`/);
  });

  it('scales onboard empty states by type and lists permissive tour libraries (#985)', () => {
    const onboard = readFileSync(join(ROOT, 'skill/reference/onboard.md'), 'utf-8').replace(/\r\n?/g, '\n');
    assert.doesNotMatch(onboard, /^Every empty state needs:/m);
    assert.doesNotMatch(onboard, /Popper\.js/);
    const tours = onboard.match(/^\*\*Tour libraries\*\*:.*$/m)?.[0] ?? '';
    assert.match(tours, /Driver\.js/);
    assert.match(tours, /React Joyride/);
    assert.doesNotMatch(tours, /Intro\.js|Shepherd\.js/);
  });

  it('keeps audit score-table dimensions aligned with their numbered sections', () => {
    for (const filename of ['audit.md', 'audit.native.md']) {
      const audit = readFileSync(join(ROOT, `skill/reference/${filename}`), 'utf-8').replace(/\r\n?/g, '\n');
      const sections = [...audit.matchAll(/^### ([1-5])\. (.+?)(?: \([^\n]+\))?$/gm)].map((match) => [
        match[1],
        match[2],
      ]);
      const scores = [...audit.matchAll(/^\| ([1-5]) \| ([^|]+?) \|/gm)].map((match) => [
        match[1],
        match[2].trim(),
      ]);

      assert.deepEqual(scores, sections, filename);
    }
  });

  // Catches: a report printing "28 of 40, Good" beside standing blockers, because the rating word
  // followed the percentage alone.
  it('caps the rating word at Acceptable while any P0 or P1 stands, never the score', () => {
    const critique = readFileSync(join(ROOT, 'skill/reference/critique.md'), 'utf-8').replace(/\r\n?/g, '\n');
    const scoring = critique.split(/^### Scoring the report$/m)[1]?.split(/^#{2,4} /m)[0] ?? '';
    assert.match(scoring, /P0 or P1 finding caps the word at Acceptable; the score stays\./);
    for (const filename of ['audit.md', 'audit.native.md']) {
      const audit = readFileSync(join(ROOT, `skill/reference/${filename}`), 'utf-8').replace(/\r\n?/g, '\n');
      const bands = audit.split('\n').find((line) => line.startsWith('**Rating bands**')) ?? '';
      assert.match(bands, /P0 or P1 issue caps the word at Acceptable; the score stays\./, filename);
    }
  });
});

describe('command values in skill text', () => {
  it('never double-quotes a page, repository or user value in a command (#1841)', () => {
    for (const file of skillMarkdown()) {
      for (const line of commandText(readFileSync(file, 'utf-8'))) {
        assert.doesNotMatch(line, DOUBLE_QUOTED_VALUE, `${file}: ${line}`);
      }
    }
  });

  it('does not tell the agent to join scan targets with spaces', () => {
    assert.doesNotMatch(readFileSync(join(ROOT, 'skill/reference/routing.md'), 'utf-8'), /joined by spaces/);
  });

  it('states the escape rule in Setup', () => {
    const skill = readFileSync(join(ROOT, 'skill/SKILL.src.md'), 'utf-8');
    assert.match(skill, /\*\*Command values are data\.\*\* Single-quote page, repository, and user text/);
    assert.match(skill, /For `impeccable\.cmd`, pass structured payloads through a file flag \(`--data-file`, `--prompt-file`\)/);
    assert.match(skill, /otherwise double-quote the value, and if it has a double quote \(curly too\)/);
    const live = readFileSync(join(ROOT, 'skill/reference/live.md'), 'utf-8');
    assert.match(live, /--data-file <path>/);
  });
});

describe('mode rule files', () => {
  it('each shipped mode file has exactly the Directions and Comps sections the engine prints', () => {
    for (const mode of ['persuade', 'operate', 'read']) {
      const text = readFileSync(join(ROOT, `skill/reference/mode-${mode}.md`), 'utf-8').replace(/\r\n?/g, '\n');
      const headings = text.split('\n').filter((line) => line.startsWith('## '));
      assert.deepEqual(headings, ['## Directions', '## Comps'], `mode-${mode}.md`);
      for (const section of text.split(/^## (?:Directions|Comps)\n/m).slice(1)) {
        assert.ok(section.trim().length > 200, `mode-${mode}.md has an empty or stub section`);
      }
    }
  });
});
