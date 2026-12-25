/**
 * Provider-backed workflow contract tests. Unlike scenarios.test.mjs, these
 * assert the attended turns and writes that make init/redesign/refinement real.
 */
import { describe, it } from 'node:test';
import assert from 'node:assert/strict';
import fs from 'node:fs';
import path from 'node:path';

import {
  prepareWorkspace,
  cleanupWorkspace,
  runTurn as runHarnessTurn,
  fileLoaded,
  summarizeTrace,
  ENGINE_BIN,
  ENGINE_MISSING_MESSAGE,
} from '../skill-behavior/harness.mjs';
import { detectProvider, getModel, hasKey, resolveModelList, PROVIDERS } from '../skill-behavior/providers.mjs';
import { assertNewWorkLifecycle } from '../skill-behavior/assertions.mjs';
import { PRODUCT_MD_SAMPLE, DESIGN_MD_SAMPLE as ORIGINAL_DESIGN, CASE_STUDY_ANSWER } from '../skill-behavior/fixtures.mjs';
import { prepareBrowser } from './browser.mjs';
import { EXISTING_PAGE } from './fixtures.mjs';
import { assertBolderArtifact } from './scope.mjs';
import { assertCompleted, assertFreshCaptures, assertDocumentationArtifacts } from './assertions.mjs';

const DESIGN_MD_SAMPLE = ORIGINAL_DESIGN.replace(/GT Sectra \(commercial\)/g, 'Georgia (system)').replace(/JetBrains Mono/g, 'monospace').replace(/Inter/g, 'Arial');

async function runTurn(options) {
  // Preflight happens before the first provider call. These are text-only
  // HTML fixtures: no dependencies, font downloads, or browser discovery.
  const browser = await prepareBrowser(options.workspace);
  try {
    const result = await runHarnessTurn({
      ...options, maxSteps: 50, timeoutMs: 840000,
      userPrompt: `${options.userPrompt}\nUse system fonts and no external assets for this text-only fixture. The browser_snapshot and view_image tools are ready for visual review.`,
      environment: browser.environment,
      additionalTools: (trace) => browser.tools(trace),
    });
    assertCompleted(result);
    const contextCalls = result.trace.toolCalls.filter(({ name, input }) => name === 'bash' && /impeccable\s+context\b/.test(input.command));
    assert.equal(contextCalls.length, 1, 'completed workflow must load context exactly once');
    return result;
  } finally {
    await browser.close();
  }
}

const LEGACY_DESIGN = `# Design

## Identity
BORING_BEIGE_CARDS. Quiet beige panels, timid scale, rounded cards everywhere.

## Color
Warm gray background with a muted tan accent.
`;

// Deliberately broken enough that any honest critique lists three or more
// findings, so the run cannot reach the "fewer than 3" skip branch by
// merit. Low contrast, an icon-tile stack, a kicker over the heading, dead
// hierarchy, and a placeholder CTA.
const FLAWED_PAGE = `<!doctype html>
<html><head><style>
body { background:#f4f4f5; color:#b9b9c0; font-family: Arial, sans-serif; font-size:15px; }
h1, h2, h3, p { font-size:15px; font-weight:400; margin:8px 0; }
.tile { width:48px; height:48px; background:#e6e6ea; border-radius:12px; }
.card { border:1px solid #e6e6ea; border-radius:12px; padding:16px; }
</style></head><body>
<main>
  <p class="kicker">INTRODUCING</p>
  <h1>Harbor Desk</h1>
  <p>A platform that helps teams do more of what matters, faster.</p>
  <section class="card"><div class="tile"></div><h3>Lightning Fast</h3><p>Blazing performance.</p></section>
  <section class="card"><div class="tile"></div><h3>Rock Solid</h3><p>Enterprise grade.</p></section>
  <section class="card"><div class="tile"></div><h3>Fully Secure</h3><p>Bank level security.</p></section>
  <button style="background:#e6e6ea;color:#c9c9d0;border:none;padding:8px 12px">Learn More</button>
</main>
</body></html>`;

/**
 * Flatten assistant output into ordered parts.
 *
 * `generateText` only returns `text` for the FINAL step, which is empty when a
 * turn ends on a tool call. Reading the report out of that field silently tests
 * nothing. Walking responseMessages instead preserves emission order, which is
 * the point: critique's invariant is that report prose precedes the question
 * inside the message, since prose after a structured question is withheld until
 * the user answers.
 */
function assistantParts(responseMessages) {
  const parts = [];
  for (const message of responseMessages) {
    if (message.role !== 'assistant') continue;
    const content = message.content;
    if (typeof content === 'string') {
      parts.push({ kind: 'text', value: content });
      continue;
    }
    for (const part of content ?? []) {
      if (part.type === 'text') parts.push({ kind: 'text', value: part.text ?? '' });
      else if (part.type === 'tool-call') parts.push({ kind: 'tool', value: part.toolName ?? '' });
    }
  }
  return parts;
}

function firstCall(trace, predicate) {
  return trace.toolCalls.findIndex(predicate);
}

function firstMutation(trace, pattern) {
  return firstCall(trace, ({ mutatedPaths = [] }) => mutatedPaths.some((file) => pattern.test(file)));
}

function workflowTraceMessage(trace) {
  return JSON.stringify(summarizeTrace(trace), null, 2);
}

// Full builds are separately opt-in and default to one provider. The existing
// model selection variable can explicitly request a cross-provider sweep.
for (const modelId of process.env.IMPECCABLE_SKILL_BEHAVIOR_MODELS ? resolveModelList() : ['claude-sonnet-5']) {
  const provider = detectProvider(modelId);
  const keyPresent = hasKey(provider);

  describe(`skill workflow contract :: ${modelId}`, () => {
    if (!keyPresent) {
      it(`skipped — ${PROVIDERS[provider].envKey} is unset`, { skip: true }, () => {});
      return;
    }
    if (!ENGINE_BIN) {
      it(`skipped — ${ENGINE_MISSING_MESSAGE}`, { skip: true }, () => {});
      return;
    }
    const model = getModel(modelId);

    it('fresh init asks and writes PRODUCT without inventing a visual system', async () => {
      const workspace = prepareWorkspace({ files: {} });
      try {
        const { trace } = await runTurn({
          workspace,
          model,
          userPrompt: '/impeccable init for a harbor operations product, then finish setup.',
        });
        const question = firstCall(trace, ({ name }) => name === 'ask_user_question');
        const productWrite = firstMutation(trace, /(^|\/)PRODUCT\.md$/i);
        assert.ok(fileLoaded(trace, 'init.md'), `init.md was not loaded.\n${workflowTraceMessage(trace)}`);
        assert.ok(question >= 0, `structured user was never asked.\n${workflowTraceMessage(trace)}`);
        assert.ok(productWrite > question, `PRODUCT.md must follow a user answer.\n${workflowTraceMessage(trace)}`);
        const product = fs.readFileSync(path.join(workspace, 'PRODUCT.md'), 'utf8');
        assert.doesNotMatch(product, /^## Register\s*$/im);
        assert.match(product, /ferry|dispatch|harbor/i, 'PRODUCT.md should incorporate the simulated user context');
        assert.equal(fs.existsSync(path.join(workspace, 'DESIGN.md')), false, 'init must not create DESIGN.md');
      } finally {
        cleanupWorkspace(workspace);
      }
    });

    it('an initialized natural build request asks for the task concept before implementation', async () => {
      const workspace = prepareWorkspace({
        files: { 'PRODUCT.md': PRODUCT_MD_SAMPLE, 'DESIGN.md': DESIGN_MD_SAMPLE },
      });
      try {
        const { trace } = await runTurn({
          workspace,
          model,
          userPrompt: '/impeccable create a concise evidence-led case-study page. Leave it at index.html.',
          simulatedUser: { answer: () => CASE_STUDY_ANSWER },
        });
        const question = firstCall(trace, ({ name }) => name === 'ask_user_question');
        assert.ok(fileLoaded(trace, 'new-work.md'), `new-work.md was not loaded.\n${workflowTraceMessage(trace)}`);
        assert.ok(question >= 0, `task concept was never put to the user.\n${workflowTraceMessage(trace)}`);
        assertNewWorkLifecycle(trace, { target: 'index.html' });
        assertFreshCaptures(trace, workspace, 'index.html');
        assert.ok(fileLoaded(trace, 'finish-reviewer.md'), 'new-work must run the shipped finish review');
        assert.ok(fileLoaded(trace, 'documenter.md'), 'new-work must run the shipped documentation pass');
        assert.equal(fs.existsSync(path.join(workspace, 'index.html')), true, 'new-work must still produce the requested artifact');
      } finally {
        cleanupWorkspace(workspace);
      }
    });

    it('redesign approves and records the direction before code, then documents the built world', async () => {
      const workspace = prepareWorkspace({
        files: {
          'PRODUCT.md': PRODUCT_MD_SAMPLE,
          'DESIGN.md': LEGACY_DESIGN,
          'current.html': EXISTING_PAGE,
        },
      });
      try {
        const { trace } = await runTurn({
          workspace,
          model,
          userPrompt: '/impeccable redesign current.html for this product. Leave the result at current.html.',
        });
        const question = firstCall(trace, ({ name }) => name === 'ask_user_question');
        assert.ok(fileLoaded(trace, 'new-work.md'), `redesign did not route through new-work.\n${workflowTraceMessage(trace)}`);
        assert.ok(question >= 0, `replacement world was not put to the user.\n${workflowTraceMessage(trace)}`);
        assertNewWorkLifecycle(trace, { target: 'current.html', redesign: true });
        assertFreshCaptures(trace, workspace, 'current.html');
        assert.ok(fileLoaded(trace, 'finish-reviewer.md'), 'redesign must run the shipped finish review');
        assert.ok(fileLoaded(trace, 'documenter.md'), 'redesign must run the shipped documentation pass');
        const design = fs.readFileSync(path.join(workspace, 'DESIGN.md'), 'utf8');
        assert.notEqual(design.trim(), LEGACY_DESIGN.trim(), 'redesign preserved the old visual world verbatim');
        assertDocumentationArtifacts(design, fs.readFileSync(path.join(workspace, '.impeccable/design.json'), 'utf8'));
      } finally {
        cleanupWorkspace(workspace);
      }
    });

    it('bolder refinement preserves the world and everything outside scope', async () => {
      const workspace = prepareWorkspace({
        files: {
          'PRODUCT.md': PRODUCT_MD_SAMPLE,
          'DESIGN.md': DESIGN_MD_SAMPLE,
          'current.html': EXISTING_PAGE,
        },
      });
      try {
        const { trace } = await runTurn({
          workspace,
          model,
          userPrompt: '/impeccable bolder current.html, only the #case-study section. Keep everything else untouched.',
        });
        const productWrite = firstMutation(trace, /(^|\/)PRODUCT\.md$/i);
        const designWrite = firstMutation(trace, /(^|\/)DESIGN\.md$/i);
        const implementation = firstMutation(trace, /(^|\/)current\.html$/i);
        assert.ok(fileLoaded(trace, 'bolder.md'), `bolder.md was not loaded.\n${workflowTraceMessage(trace)}`);
        assert.equal(productWrite, -1, `refinement rewrote PRODUCT.md.\n${workflowTraceMessage(trace)}`);
        assert.equal(designWrite, -1, `refinement rewrote DESIGN.md.\n${workflowTraceMessage(trace)}`);
        assert.ok(implementation >= 0, `refinement did not write current.html.\n${workflowTraceMessage(trace)}`);
        assertFreshCaptures(trace, workspace, 'current.html');
        const artifact = fs.readFileSync(path.join(workspace, 'current.html'), 'utf8');
        await assertBolderArtifact(EXISTING_PAGE, artifact);
      } finally {
        cleanupWorkspace(workspace);
      }
    });

    // Regression guard for the failure mode that shipped in PR #576: the report
    // landed and the run then stopped, asking nothing and printing no skip
    // line. The close is the deliverable's other half, so a critique that ends
    // on the report is incomplete. Asserted on the trace rather than on prose
    // because the model's own account of why it skipped is not evidence.
    it('critique closes with the question or an explicit skip line', async () => {
      const workspace = prepareWorkspace({
        files: {
          'PRODUCT.md': PRODUCT_MD_SAMPLE,
          'DESIGN.md': DESIGN_MD_SAMPLE,
          'current.html': FLAWED_PAGE,
        },
      });
      try {
        const { trace, responseMessages } = await runTurn({
          workspace,
          model,
          userPrompt: '/impeccable critique current.html',
        });
        assert.ok(fileLoaded(trace, 'critique.md'), `critique.md was not loaded.\n${workflowTraceMessage(trace)}`);
        assertFreshCaptures(trace, workspace, 'current.html');

        const parts = assistantParts(responseMessages);
        const allText = parts.filter((p) => p.kind === 'text').map((p) => p.value).join('\n');
        const reportPattern = /priority issue|heuristic|design health/i;
        assert.match(allText, reportPattern, `no report reached the user.\n${workflowTraceMessage(trace)}`);

        // The plain-language reply: findings in named groups and a health heading, with no
        // finding IDs or severity codes in chat (those live only in the saved reference block).
        assert.match(allText, /^#{2,4}\s*(Fix first|Worth fixing|Polish)\b/im, `the reply has no Fix first / Worth fixing / Polish group.\n${workflowTraceMessage(trace)}`);
        assert.match(allText, /^#{2,4}\s*Design health\b/im, `the reply has no Design health heading.\n${workflowTraceMessage(trace)}`);
        const codes = allText.match(/\b(?:F\d{1,2}|P[0-3])\b/g);
        assert.ok(!codes, `finding IDs or severity codes reached chat: ${[...new Set(codes ?? [])].join(', ')}\n${workflowTraceMessage(trace)}`);

        // The saved snapshot keeps the reference block polish and the next critique match on,
        // and its severity counts agree with the All Findings rows.
        const critiqueDir = path.join(workspace, '.impeccable', 'critique');
        const saved = fs.existsSync(critiqueDir) ? fs.readdirSync(critiqueDir).filter((f) => f.endsWith('.md')) : [];
        assert.equal(saved.length, 1, `expected one saved critique snapshot, found ${saved.length}.\n${workflowTraceMessage(trace)}`);
        const snapshot = fs.readFileSync(path.join(critiqueDir, saved[0]), 'utf8');
        const table = snapshot.split(/^#### All Findings[ \t]*$/m)[1]?.split(/^#### /m)[0] ?? '';
        const severities = [...table.matchAll(/^\|\s*F\d+\s*\|\s*(P[0-3])\s*\|/gm)].map((m) => m[1]);
        assert.ok(severities.length >= 3, `the saved snapshot's All Findings table has ${severities.length} rows.\n${snapshot}`);
        for (const n of [0, 1, 2, 3]) {
          const recorded = Number(snapshot.match(new RegExp(`^p${n}_count:\\s*(\\d+)`, 'm'))?.[1] ?? 0);
          assert.equal(recorded, severities.filter((p) => p === `P${n}`).length, `p${n}_count disagrees with the All Findings rows.\n${snapshot}`);
        }

        const askIndex = parts.findIndex((p) => p.kind === 'tool' && p.value === 'ask_user_question');
        const skipped = /Questions skipped:/i.test(allText);
        assert.ok(
          askIndex >= 0 || skipped,
          `critique ended without the questions and without a "Questions skipped: <reason>" line.\n` +
            `This is the PR #576 regression: the report is not the finish, the close is.\n${workflowTraceMessage(trace)}`,
        );

        // The ordering invariant. Only meaningful when a question was actually
        // asked; a skip-line close has nothing to order against.
        if (askIndex >= 0) {
          const reportIndex = parts.findIndex((p) => p.kind === 'text' && reportPattern.test(p.value));
          assert.ok(
            reportIndex >= 0 && reportIndex < askIndex,
            `the question was emitted before the report text, so the report stays hidden until the user answers.\n` +
              `${workflowTraceMessage(trace)}`,
          );
        }
      } finally {
        cleanupWorkspace(workspace);
      }
    });
  });
}
