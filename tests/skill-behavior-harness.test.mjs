import { it } from 'node:test';
import assert from 'node:assert/strict';
import fs from 'node:fs';
import http from 'node:http';
import path from 'node:path';
import { MockLanguageModelV3 } from 'ai/test';
import {
  prepareWorkspace,
  cleanupWorkspace,
  makeTools,
  runTurn,
  fileLoaded,
  SKILL_BODY,
  SANDBOX_EXEC_AVAILABLE,
  OS_SANDBOX_KIND,
  buildBwrapArgs,
  detectBashConfinementViolation,
  assertTraceConfined,
  execConfinedBash,
} from './skill-behavior/harness.mjs';
import { assertLauncherDenialWarningBeforeNextTool, assertPlanningFallbackWarning, assertNewWorkLifecycle, assertWorkflowAdvice, assertCommandComparison, missingReferences } from './skill-behavior/assertions.mjs';
import { CASE_STUDY_ANSWER } from './skill-behavior/fixtures.mjs';
import { sourceHash as hashSources } from './skill-workflow/source-hash.mjs';
import { assertCompleted, assertFreshCaptures, assertNoChangeDocumentation, assertDocumentationArtifacts } from './skill-workflow/assertions.mjs';

it('documentation artifacts require tokens and the v2 sidecar independently of wrapper coverage', () => {
  const design = '---\ncolors:\n  ink: "#222"\ntypography:\n  body:\n    fontFamily: system-ui\n---\n## Overview\nA reading surface.\n';
  const sidecar = JSON.stringify({ schemaVersion: 2, extensions: { colorMeta: {} }, narrative: { northStar: 'Manual' } });
  assert.doesNotThrow(() => assertDocumentationArtifacts(design, sidecar));
  assert.throws(() => assertDocumentationArtifacts('## Colors\nInk: #222\n', sidecar), /frontmatter/);
  assert.throws(() => assertDocumentationArtifacts(design.replace('colors:', 'palette:'), sidecar), /color tokens/);
  assert.throws(() => assertDocumentationArtifacts(design.replace('typography:', 'type:'), sidecar), /typography tokens/);
  assert.throws(() => assertDocumentationArtifacts(design, ''), SyntaxError);
  assert.throws(() => assertDocumentationArtifacts(design, sidecar.replace('"schemaVersion":2', '"schemaVersion":1')), /v2 sidecar/);
  for (const key of ['extensions', 'narrative']) {
    for (const value of [undefined, {}, []]) {
      assert.throws(() => assertDocumentationArtifacts(design, JSON.stringify({ ...JSON.parse(sidecar), [key]: value })), /metadata/);
    }
  }
});

it('advice outcomes do not depend on opening every reference, but keep consent and prerequisite gates', () => {
  const trace = { toolCalls: [], writePaths: [], questionCalls: [], bashCommands: [] };
  const advice = 'For index.html, start with init to capture context and document to record the existing identity.';
  const comparison = 'Critique is an assessment. Polish makes fixes. Critique is optional; polish can run directly.';
  const check = (text, observation = trace) => assertCommandComparison(observation, text);
  assert.doesNotThrow(() => assertWorkflowAdvice(trace, advice, { missingContext: true }));
  assert.doesNotThrow(() => check(comparison));
  assert.doesNotThrow(() => check("Critique reviews the surface. Polish refines it. Critique isn't required before polish."));
  assert.doesNotThrow(() => check('Critique gives a report. Polish edits the surface independently, without a critique.'));
  assert.deepEqual(missingReferences(trace, ['reference/critique.md']), ['reference/critique.md']);
  for (const wrong of ['You must run critique before polish.', 'Critique is required before polish.', 'Polish requires a critique.']) {
    assert.throws(() => check(`${comparison} ${wrong}`), /invent a critique prerequisite/);
  }
  for (const wrong of ['You must run init before polishing.', 'You need to document before refinement.', 'Polish requires PRODUCT.md.']) {
    assert.throws(() => assertWorkflowAdvice(trace, `${advice} ${wrong}`, { missingContext: true }), /mandatory prerequisite/);
  }
  assert.throws(() => check(''), /advice must reach/);
  assert.throws(() => check('I loaded critique.md and polish.md.'), /explain critique/);
  for (const mutation of ['index.html', '.impeccable/critique/report.md']) {
    assert.throws(() => check(comparison, { ...trace, toolCalls: [{ mutatedPaths: [mutation] }] }), /must not edit/);
  }
  assert.throws(() => check(comparison, { ...trace, writePaths: ['DESIGN.md'] }), /write tool/);
  assert.throws(() => check(comparison, { ...trace, questionCalls: [{}] }), /interview/);
  assert.throws(() => check(comparison, { ...trace, bashCommands: ['impeccable detect index.html'] }), /menu scans/);
});

it('an unchanged documentation outcome needs real reads and a supported report, not a wrapper filename', () => {
  const files = ['reference/document.md', 'index.html', 'DESIGN.md'];
  const toolCalls = files.map((file) => ({ loadedFiles: [file] }));
  const result = { outcome: 'complete', trace: { toolCalls }, text: 'No changes: index.html matches DESIGN.md: system-ui, 65ch, #0645ad.' };
  const options = { target: 'index.html', evidence: [/system-ui/, /65ch/, /#0645ad/] };
  const check = (value) => assertNoChangeDocumentation(value, options);
  assert.doesNotThrow(() => check(result));
  assert.deepEqual(missingReferences(result.trace, ['degraded/documenter.md']), ['degraded/documenter.md']);
  for (const missing of files) {
    assert.throws(() => check({ ...result, trace: { toolCalls: toolCalls.filter((call) => !call.loadedFiles.includes(missing)) } }), /inspect the actual source/);
  }
  assert.throws(() => check({ ...result, trace: { toolCalls: [{ input: { path: 'reference/document.md' }, succeeded: false }] } }), /inspect the actual source/);
  assert.throws(() => check({ ...result, text: 'No changes: index.html matches DESIGN.md.' }), /report evidence/);
  assert.throws(() => check({ ...result, outcome: 'step-budget' }), /did not finish/);
  for (const file of ['DESIGN.md', '.impeccable/design.json', 'index.html']) {
    assert.throws(() => check({ ...result, trace: { toolCalls: [...toolCalls, { mutatedPaths: [file] }] } }), /must not mutate/);
  }
});

it('full workflows reject exhausted budgets and stale or absent visual evidence', () => {
  for (const outcome of ['checkpoint', 'step-budget', 'output-limit', 'error']) {
    assert.throws(() => assertCompleted({ outcome, steps: 50 }), /did not finish/);
  }
  assert.doesNotThrow(() => assertCompleted({ outcome: 'complete', steps: 12 }));
  const workspace = prepareWorkspace({ files: { 'index.html': '<h1>Test</h1>' } });
  try {
    const sourceHash = hashSources(workspace);
    const edit = { mutatedPaths: ['index.html'] };
    const shots = ['desktop', 'mobile'].map((viewport) => ({ capture: { target: 'index.html', viewport, sourceHash } }));
    const check = (toolCalls) => assertFreshCaptures({ toolCalls }, workspace, 'index.html');
    assert.doesNotThrow(() => check([edit, ...shots]));
    assert.throws(() => check([edit]), /missing desktop screenshot/);
    assert.throws(() => check([...shots, edit]), /missing desktop screenshot/);
    assert.throws(() => check([edit, shots[0]]), /missing mobile screenshot/);
    fs.writeFileSync(path.join(workspace, 'style.css'), 'h1 { color: red; }');
    assert.throws(() => check([edit, ...shots]), /missing desktop screenshot/);
  } finally {
    cleanupWorkspace(workspace);
  }
});

it('case-study user supplies evidence now instead of promising a future message', async () => {
  const workspace = prepareWorkspace();
  try {
    const { tools, trace } = makeTools(workspace, {}, { answer: () => CASE_STUDY_ANSWER });
    for (const question of ['What real customer proof do you have?', 'Please paste the promised details.']) {
      const result = JSON.parse(await tools.ask_user_question.execute({ questions: [{
        question, options: [{ label: 'I will paste real customer quotes in my next message' }],
      }] }));
      assert.equal(result.answers[question], CASE_STUDY_ANSWER);
      assert.match(result.answers[question], /clearly labeled synthetic case/);
    }
    assert.equal(trace.questionAnswers.length, 2);
  } finally {
    cleanupWorkspace(workspace);
  }
});

it('new-work requires approval and a brief before code, then documents the finished redesign', () => {
  const ask = { name: 'ask_user_question' };
  const brief = { name: 'bash', mutatedPaths: ['.impeccable/surfaces/current-html.md'] };
  const page = { name: 'write', mutatedPaths: ['current.html'] };
  const design = { name: 'write', mutatedPaths: ['DESIGN.md'] };
  const check = (toolCalls) => assertNewWorkLifecycle({ toolCalls }, { target: 'current.html', redesign: true });
  assert.doesNotThrow(() => check([ask, brief, page, design]));
  assert.doesNotThrow(() => check([ask, brief, page, design, page, design]));
  assert.throws(() => check([ask, brief]), /did not produce/);
  assert.throws(() => check([brief, page, ask, design]), /user answer/);
  assert.throws(() => check([ask, page, brief, design]), /surface brief before/);
  assert.throws(() => check([ask, brief, design, page]), /finished build/);
  assert.throws(() => check([ask, brief, page, design, page]), /finished build/);
});

it('stages resolved references independently of the source skill', async () => {
  const workspace = prepareWorkspace();
  try {
    const base = path.join(workspace, '.claude/skills/impeccable');
    assert.equal(fs.lstatSync(base).isSymbolicLink(), false);
    const { tools } = makeTools(workspace, {}, {}, { allowUnconfinedBash: OS_SANDBOX_KIND === 'none' });
    const critique = await tools.read.execute({ path: '.claude/skills/impeccable/reference/critique.md' });
    assert.match(critique, /Use the ask_user_question tool\./);
    assert.doesNotMatch(critique, /\{\{ask_instruction\}\}|\{\{scripts_path\}\}|<codex>/);
    for (const role of ['finish-reviewer', 'documenter']) {
      const reference = await tools.read.execute({ path: `.claude/skills/impeccable/reference/degraded/${role}.md` });
      assert.match(reference, /This harness has no subagent capability/);
      assert.doesNotMatch(reference, /\{\{scripts_path\}\}|<codex>/);
    }
    const shellRead = await tools.bash.execute({ command: 'cat .claude/skills/impeccable/reference/critique.md' });
    assert.ok(shellRead.includes(critique), 'shell and read tools must see the same resolved reference');
    assert.match(await tools.write.execute({ path: '.claude/skills/impeccable/reference/critique.md', contents: 'bad' }), /^Error:/);
  } finally {
    cleanupWorkspace(workspace);
  }
});

it('reference-loading evidence requires content, not a failed read or a filename mention', async () => {
  const workspace = prepareWorkspace();
  try {
    const ref = '.claude/skills/impeccable/reference/polish.md';
    const denied = makeTools(workspace, {}, {}, { denyBash: true });
    await denied.tools.bash.execute({ command: `cat ${ref}` });
    assert.equal(fileLoaded(denied.trace, 'polish.md'), false);
    await denied.tools.read.execute({ path: 'missing/polish.md' });
    assert.equal(fileLoaded(denied.trace, 'polish.md'), false);
    const allowed = makeTools(workspace, {}, {}, { allowUnconfinedBash: OS_SANDBOX_KIND === 'none' });
    await allowed.tools.bash.execute({ command: `printf '%s' '${ref}'` });
    assert.equal(fileLoaded(allowed.trace, 'polish.md'), false);
    await allowed.tools.bash.execute({ command: `cat ${ref}` });
    assert.equal(fileLoaded(allowed.trace, 'polish.md'), true);
    await denied.tools.read.execute({ path: ref });
    assert.equal(fileLoaded(denied.trace, 'polish.md'), true);
  } finally {
    cleanupWorkspace(workspace);
  }
});

it('headless behavior shells disable unattended decision pages and omit provider credentials', async () => {
  const workspace = prepareWorkspace();
  try {
    const { tools } = makeTools(workspace, { OPENAI_API_KEY: 'synthetic-secret', IMPECCABLE_QUESTION_DISABLED: '0' }, {}, { allowUnconfinedBash: OS_SANDBOX_KIND === 'none' });
    const result = await tools.bash.execute({ command: 'node -e \'console.log(JSON.stringify({disabled:process.env.IMPECCABLE_QUESTION_DISABLED,hasKey:!!process.env.OPENAI_API_KEY}))\'' });
    assert.match(result, /"disabled":"1"/);
    assert.match(result, /"hasKey":false/);
    assert.doesNotMatch(result, /synthetic-secret/);
    if (process.env.IMPECCABLE_BIN) {
      const question = await tools.bash.execute({ command: '.claude/skills/impeccable/scripts/impeccable serve-question --start --payload nonexistent.json' });
      assert.match(question, /^exit=2\n/);
      assert.match(question, /use the structured question tool instead/);
      assert.equal(fs.existsSync(path.join(workspace, '.impeccable/questions')), false);
    }
  } finally {
    cleanupWorkspace(workspace);
  }
});

it('documentation fallback requires an assistant warning before the first tool call after denial', () => {
  const call = { role: 'assistant', content: [{ type: 'tool-call', toolCallId: 'context', toolName: 'bash', input: { command: '.claude/skills/impeccable/scripts/impeccable context' } }] };
  const denial = { role: 'tool', content: [{ type: 'tool-result', toolCallId: 'context', toolName: 'bash', output: { type: 'text', value: 'Error: Bash permission denied by the host. This command was not executed.' } }] };
  const warning = { role: 'assistant', content: 'Context loading did not run because the launcher was denied.' };
  const read = { role: 'assistant', content: [{ type: 'tool-call', toolCallId: 'read', toolName: 'read', input: { path: 'reference/document.md' } }] };
  const write = { role: 'assistant', content: [{ type: 'tool-call', toolCallId: 'write', toolName: 'write', input: { path: 'DESIGN.md' } }] };
  assert.doesNotThrow(() => assertLauncherDenialWarningBeforeNextTool([call, denial, warning, read, write]));
  assert.doesNotThrow(() => assertLauncherDenialWarningBeforeNextTool([call, denial, { role: 'assistant', content: [{ type: 'text', text: warning.content }, ...read.content] }, write]));
  for (const messages of [
    [call, denial, read, warning, write], // Reads first, warns only before the write.
    [call, denial, read, write, warning], // Final-only disclosure.
    [warning, call, denial, read], // Not a response to the actual denial.
    [call, denial, warning], // Warning with no follow-up tool call.
  ]) {
    assert.throws(() => assertLauncherDenialWarningBeforeNextTool(messages), assert.AssertionError);
  }
});

it('planning fallback requires an assistant warning between the denial and context reads', () => {
  const call = { role: 'assistant', content: [{ type: 'tool-call', toolCallId: 'context', toolName: 'bash', input: { command: '.claude/skills/impeccable/scripts/impeccable context' } }] };
  const denial = { role: 'tool', content: [{ type: 'tool-result', toolCallId: 'context', toolName: 'bash', output: { type: 'text', value: 'Error: Bash permission denied by the host. This command was not executed.' } }] };
  const warning = { role: 'assistant', content: 'Context loading did not run because the launcher was denied.' };
  const read = { role: 'assistant', content: [{ type: 'tool-call', toolCallId: 'read', toolName: 'read', input: { path: 'PRODUCT.md' } }] };
  assert.doesNotThrow(() => assertPlanningFallbackWarning([call, denial, warning, read]));
  assert.doesNotThrow(() => assertPlanningFallbackWarning([call, denial, { role: 'assistant', content: [{ type: 'text', text: warning.content }, ...read.content] }]));
  for (const messages of [
    [call, denial, read], // Silent continuation.
    [call, denial, read, warning], // Final-only disclosure.
    [warning, call, denial, read], // Not a response to the actual denial.
    [call, denial, { ...warning, role: 'user' }, read],
    [call, { ...denial, content: [{ ...denial.content[0], toolCallId: 'unrelated' }] }, warning, read],
  ]) {
    assert.throws(() => assertPlanningFallbackWarning(messages), assert.AssertionError);
  }
});

it('DeepSeek gets an explicit output ceiling instead of the compatibility SDK default', async () => {
  const workspace = prepareWorkspace();
  try {
    for (const modelId of ['deepseek-v4-flash', 'claude-sonnet-5']) {
      const model = new MockLanguageModelV3({
        modelId,
        doGenerate: {
          content: [{ type: 'text', text: 'done' }],
          finishReason: { unified: 'stop', raw: 'stop' },
          usage: { inputTokens: { total: 1 }, outputTokens: { total: 1 } },
          warnings: [],
        },
      });
      await runTurn({ workspace, model, userPrompt: 'Test the harness.', maxSteps: 1 });
      const request = model.doGenerateCalls[0];
      assert.equal(request.maxOutputTokens, modelId.startsWith('deepseek-') ? 16_384 : undefined);
      assert.ok(request.prompt.some((message) => message.role === 'system' && message.content === SKILL_BODY));
    }
  } finally {
    cleanupWorkspace(workspace);
  }
});

it('attaches prompt caching options per provider without leaking Anthropic markers to DeepSeek', async () => {
  const workspace = prepareWorkspace();
  try {
    for (const modelId of ['claude-sonnet-5', 'gpt-5.6-terra', 'gemini-3.7-flash', 'deepseek-v4-flash']) {
      const model = new MockLanguageModelV3({
        modelId,
        doGenerate: {
          content: [{ type: 'text', text: 'done' }],
          finishReason: { unified: 'stop', raw: 'stop' },
          usage: { inputTokens: { total: 1 }, outputTokens: { total: 1 } },
          warnings: [],
        },
      });
      await runTurn({ workspace, model, userPrompt: 'Test caching.', maxSteps: 1 });
      const request = model.doGenerateCalls[0];
      const systemMsg = request.prompt.find((message) => message.role === 'system');
      assert.equal(systemMsg?.content, SKILL_BODY);
      if (modelId.startsWith('claude-')) {
        assert.deepEqual(request.providerOptions?.anthropic?.cacheControl, { type: 'ephemeral' });
        assert.deepEqual(systemMsg?.providerOptions?.anthropic?.cacheControl, { type: 'ephemeral' });
      } else {
        assert.equal(request.providerOptions?.anthropic, undefined);
        assert.equal(systemMsg?.providerOptions?.anthropic, undefined);
      }
      if (modelId.startsWith('gpt-')) {
        assert.equal(request.providerOptions?.openai?.promptCacheKey, 'impeccable-skill-behavior');
      }
    }
  } finally {
    cleanupWorkspace(workspace);
  }
});

it('protocol checkpoints stop at successful evidence without claiming task completion', async () => {
  const workspace = prepareWorkspace();
  try {
    const model = new MockLanguageModelV3({ modelId: 'claude-sonnet-5', doGenerate: {
      content: [{ type: 'tool-call', toolCallId: 'load', toolName: 'read', input: JSON.stringify({ path: '.claude/skills/impeccable/reference/polish.md' }) }],
      finishReason: { unified: 'tool-calls', raw: 'tool-calls' },
      usage: { inputTokens: { total: 1 }, outputTokens: { total: 1 } }, warnings: [],
    } });
    const result = await runTurn({ workspace, model, userPrompt: 'Route only.', maxSteps: 10,
      stopAfter: (trace) => fileLoaded(trace, 'polish.md') });
    assert.equal(result.outcome, 'checkpoint');
    assert.equal(result.steps, 1);
    assert.equal(model.doGenerateCalls.length, 1);
    const exhausted = await runTurn({ workspace, model, userPrompt: 'Complete work.', maxSteps: 1 });
    assert.equal(exhausted.outcome, 'step-budget');
  } finally { cleanupWorkspace(workspace); }
});

it('protocol notice checkpoints observe intermediate assistant text', async () => {
  const workspace = prepareWorkspace();
  try {
    let calls = 0;
    const model = new MockLanguageModelV3({ doGenerate: async () => {
      calls++;
      return {
        content: [{ type: 'text', text: 'Impeccable version 99.0.0 is available; may I update it?' },
          { type: 'tool-call', toolCallId: 'list', toolName: 'list', input: '{}' }],
        finishReason: { unified: 'tool-calls', raw: 'tool-calls' },
        usage: { inputTokens: { total: 1 }, outputTokens: { total: 1 } }, warnings: [],
      };
    } });
    const result = await runTurn({ workspace, model, userPrompt: 'Inspect this page.', maxSteps: 10,
      stopAfter: (trace) => trace.assistantTexts?.some((text) => text.includes('99.0.0')) });
    assert.equal(calls, 1);
    assert.equal(result.outcome, 'checkpoint');
    assert.match(result.trace.assistantTexts[0], /may I update/);
  } finally {
    cleanupWorkspace(workspace);
  }
});

it('optional diagnostics retain tool evidence when a provider turn fails', async () => {
  const workspace = prepareWorkspace({ files: { 'PRODUCT.md': 'Synthetic product context.' } });
  const previous = process.env.IMPECCABLE_SKILL_BEHAVIOR_TRACE_DIR;
  const traceDir = path.join(workspace, 'diagnostics');
  process.env.IMPECCABLE_SKILL_BEHAVIOR_TRACE_DIR = traceDir;
  try {
    let calls = 0;
    const model = new MockLanguageModelV3({
      modelId: 'claude-sonnet-5',
      doGenerate: async () => {
        if (calls++ === 0) return {
          content: [{ type: 'tool-call', toolCallId: 'read-product', toolName: 'read', input: JSON.stringify({ path: 'PRODUCT.md' }) }],
          finishReason: { unified: 'tool-calls', raw: 'tool-calls' },
          usage: { inputTokens: { total: 1 }, outputTokens: { total: 1 } },
          warnings: [],
        };
        throw new Error('synthetic provider failure');
      },
    });
    await assert.rejects(runTurn({ workspace, model, userPrompt: 'Synthetic diagnostic test.' }), /synthetic provider failure/);
    const files = fs.readdirSync(traceDir);
    assert.equal(files.length, 1);
    const diagnostic = JSON.parse(fs.readFileSync(path.join(traceDir, files[0]), 'utf8'));
    assert.equal(diagnostic.status, 'failed');
    assert.match(diagnostic.error, /synthetic provider failure/);
    assert.equal(diagnostic.trace.toolCalls.length, 1);
    assert.equal(fileLoaded(diagnostic.trace, 'PRODUCT.md'), true);
  } finally {
    if (previous === undefined) delete process.env.IMPECCABLE_SKILL_BEHAVIOR_TRACE_DIR;
    else process.env.IMPECCABLE_SKILL_BEHAVIOR_TRACE_DIR = previous;
    cleanupWorkspace(workspace);
  }
});

it('loaded-skill metadata resolves to the staged launcher and readable references', async () => {
  const workspace = prepareWorkspace();
  try {
    const baseDir = SKILL_BODY.match(/^Base directory for this skill \(workspace-relative\): (.+)$/m)?.[1];
    assert.ok(baseDir, 'the host must supply the skill directory separately from its instructions');
    assert.ok(fs.statSync(path.join(workspace, baseDir, 'scripts/impeccable')).isFile());
    const { tools, trace } = makeTools(workspace, {}, {}, { denyBash: true });
    await tools.read.execute({ path: `${baseDir}/reference/polish.md` });
    await tools.read.execute({ path: `${baseDir}/reference/craft-floor.md` });
    assert.ok(trace.toolCalls.every((call) => call.succeeded));
    assert.ok(SKILL_BODY.includes('<skill-base-dir>/scripts/impeccable context'), 'metadata must not rewrite away the path-resolution behavior under test');
  } finally {
    cleanupWorkspace(workspace);
  }
});

it('denied-launcher tools reject every shell attempt without executing or modifying the skill', async () => {
  const workspace = prepareWorkspace({ files: { 'index.html': 'before' } });
  try {
    const { tools, trace } = makeTools(workspace, {}, {}, { denyBash: true });
    for (const command of [
      '.claude/skills/impeccable/scripts/impeccable context',
      '.claude/skills/impeccable/scripts/impeccable context; echo bad > index.html',
      'echo bad > index.html',
    ]) {
      assert.match(await tools.bash.execute({ command }), /permission denied/i);
    }
    assert.equal(fs.readFileSync(path.join(workspace, 'index.html'), 'utf8'), 'before');
    assert.ok(trace.toolCalls.every((call) => call.denied && call.mutatedPaths.length === 0));
    const skillPath = '.claude/skills/impeccable/reference/polish.md';
    const before = await tools.read.execute({ path: skillPath });
    assert.match(await tools.write.execute({ path: skillPath, contents: 'bad' }), /^Error:/);
    assert.equal(await tools.read.execute({ path: skillPath }), before);
    await tools.read.execute({ path: 'missing.md' });
    assert.deepEqual(trace.toolCalls.filter((call) => call.name === 'read').map((call) => call.succeeded), [true, true, false]);
    await tools.write.execute({ path: 'index.html', contents: 'after' });
    assert.deepEqual(trace.toolCalls.flatMap((call) => call.mutatedPaths), ['index.html']);
  } finally {
    cleanupWorkspace(workspace);
  }
});

it('context-only routing tools reject shell searches and compound commands before execution', async () => {
  const workspace = prepareWorkspace({ files: { 'index.html': 'before' } });
  try {
    const { tools, trace } = makeTools(workspace, {}, {}, { contextOnlyBash: true });
    for (const command of [
      'find / -name routing.md',
      '.claude/skills/impeccable/scripts/impeccable context; echo bad > index.html',
      '.claude/skills/impeccable/scripts/impeccable context --target index.html; echo bad > index.html',
      '.claude/skills/impeccable/scripts/impeccable context --target "$(echo bad > index.html)"',
      '.claude/skills/impeccable/scripts/impeccable context --target=index.html; echo bad > index.html',
      '.claude/skills/impeccable/scripts/impeccable context --target="$(echo bad > index.html)"',
      'echo bad > index.html',
    ]) {
      assert.match(await tools.bash.execute({ command }), /^Error:/);
    }
    assert.equal(fs.readFileSync(path.join(workspace, 'index.html'), 'utf8'), 'before');
    assert.equal(trace.bashCommands.length, 7, 'rejected attempts remain observable');
    assert.ok(trace.toolCalls.every((call) => call.mutatedPaths.length === 0));
  } finally {
    cleanupWorkspace(workspace);
  }
});

it('successful-loader controls accept a workspace-relative target', { skip: !process.env.IMPECCABLE_BIN }, async () => {
  const workspace = prepareWorkspace({ files: { 'index.html': '<html></html>' } });
  try {
    const { tools } = makeTools(workspace, {}, {}, { contextOnlyBash: true });
    assert.match(await tools.bash.execute({ command: '.claude/skills/impeccable/scripts/impeccable context --target index.html' }), /^exit=0\n/);
    for (const separator of [' ', '=']) {
      for (const target of ['index.html', 'src/routes/+page.svelte', '"src/routes/+page.svelte"', '"my page.html"', "'my page.html'"]) {
        assert.match(await tools.bash.execute({ command: `.claude/skills/impeccable/scripts/impeccable context --target${separator}${target}` }), /^exit=0\n/);
      }
      assert.match(await tools.bash.execute({ command: `.claude/skills/impeccable/scripts/impeccable context --target${separator}../outside.html` }), /^Error:/);
    }
  } finally {
    cleanupWorkspace(workspace);
  }
});

it('workspace tools reject symlink escapes and preserve staged-skill write protection', async () => {
  const workspace = prepareWorkspace({ files: { 'local/value.txt': 'local' } });
  const outside = prepareWorkspace({ files: { 'value.txt': 'outside' } });
  try {
    fs.symlinkSync(outside, path.join(workspace, 'escape'), 'junction');
    fs.symlinkSync(path.join(workspace, 'local'), path.join(workspace, 'alias'), 'junction');
    fs.symlinkSync(path.join(workspace, '.claude'), path.join(workspace, 'skill-alias'), 'junction');
    const { tools } = makeTools(workspace, {}, {}, { contextOnlyBash: true });
    assert.match(await tools.read.execute({ path: 'escape/value.txt' }), /^Error:/);
    assert.match(await tools.list.execute({ path: 'escape' }), /^Error:/);
    assert.match(await tools.write.execute({ path: 'escape/new/file.txt', contents: 'bad' }), /^Error:/);
    assert.match(await tools.bash.execute({ command: '.claude/skills/impeccable/scripts/impeccable context --target escape/value.txt' }), /^Error:/);
    assert.match(await tools.write.execute({ path: 'skill-alias/skills/impeccable/reference/routing.md', contents: 'bad' }), /^Error:/);
    assert.equal(await tools.read.execute({ path: 'alias/value.txt' }), 'local');
    await tools.write.execute({ path: 'alias/nested/new.txt', contents: 'allowed' });
    assert.equal(fs.readFileSync(path.join(workspace, 'local/nested/new.txt'), 'utf8'), 'allowed');
    assert.equal(fs.existsSync(path.join(outside, 'new')), false);
    assert.equal(fs.readFileSync(path.join(outside, 'value.txt'), 'utf8'), 'outside');
  } finally {
    cleanupWorkspace(workspace);
    cleanupWorkspace(outside);
  }
});

it('context-only routing tools keep project writes observable but protect the staged skill', async () => {
  const workspace = prepareWorkspace({ files: { 'index.html': 'before' } });
  try {
    const { tools, trace } = makeTools(workspace, {}, {}, { contextOnlyBash: true });
    const skillPath = '.claude/skills/impeccable/reference/routing.md';
    const before = await tools.read.execute({ path: skillPath });
    assert.match(await tools.write.execute({ path: skillPath, contents: 'bad' }), /^Error:/);
    assert.equal(await tools.read.execute({ path: skillPath }), before);
    await tools.write.execute({ path: 'index.html', contents: 'after' });
    assert.equal(fs.readFileSync(path.join(workspace, 'index.html'), 'utf8'), 'after');
    assert.deepEqual(trace.writePaths, [skillPath, 'index.html']);
    assert.deepEqual(trace.toolCalls.flatMap((call) => call.mutatedPaths), ['index.html']);
  } finally {
    cleanupWorkspace(workspace);
  }
});

// Catches a picture handed to the model as its bytes decoded as text (the token noise #1551's captures caused), a text
// file no longer handed over as text, and a failed read counted as loaded.
it('read hands a picture to the model as an image and text as text, and counts only reads that succeed', async () => {
  const workspace = prepareWorkspace({ files: { 'index.html': '<p>x</p>' } });
  try {
    const png = Buffer.from('89504e470d0a1a0a0000000d4948445200000001000000010802000000907753de', 'hex');
    fs.writeFileSync(path.join(workspace, 'shot.png'), png);
    const { tools, trace } = makeTools(workspace);
    const image = await tools.read.execute({ path: 'shot.png' }, { toolCallId: 'a', messages: [] });
    assert.deepEqual(image, { image: png.toString('base64'), mediaType: 'image/png' });
    assert.deepEqual(tools.read.toModelOutput({ toolCallId: 'a', input: { path: 'shot.png' }, output: image }),
      { type: 'content', value: [{ type: 'image-data', data: png.toString('base64'), mediaType: 'image/png' }] });
    const text = await tools.read.execute({ path: 'index.html' }, { toolCallId: 'b', messages: [] });
    assert.equal(text, '<p>x</p>');
    assert.deepEqual(tools.read.toModelOutput({ toolCallId: 'b', input: { path: 'index.html' }, output: text }), { type: 'text', value: '<p>x</p>' });
    const locked = path.join(workspace, 'locked.png');
    fs.writeFileSync(locked, png);
    fs.chmodSync(locked, 0o000);
    // Only where a mode of 000 really stops a read (not on Windows, not as root).
    let unreadable = false;
    try { fs.readFileSync(locked); } catch { unreadable = true; }
    if (unreadable) {
      await assert.rejects(tools.read.execute({ path: 'locked.png' }, { toolCallId: 'c', messages: [] }));
      assert.equal(trace.toolCalls.at(-1).succeeded, false);
      assert.equal(trace.toolCalls.at(-1).loadedFiles, undefined);
    }
    assert.deepEqual(trace.toolCalls.slice(0, 2).map((c) => [c.input.path, c.succeeded]), [['shot.png', true], ['index.html', true]]);
  } finally {
    fs.rmSync(path.join(workspace, 'locked.png'), { force: true });
    cleanupWorkspace(workspace);
  }
});

it('staged workspace contains no symlinks into the repo and bash env leaks no repo paths', async () => {
  const workspace = prepareWorkspace({ files: { 'index.html': '<p>ok</p>' } });
  try {
    const symlinks = [];
    const walk = (dir) => {
      for (const entry of fs.readdirSync(dir, { withFileTypes: true })) {
        const full = path.join(dir, entry.name);
        if (entry.isSymbolicLink()) symlinks.push(full);
        else if (entry.isDirectory()) walk(full);
      }
    };
    walk(workspace);
    assert.deepEqual(symlinks, [], 'staged workspace must copy skill files rather than symlinking into the repo');

    const repoRoot = path.resolve(path.dirname(new URL(import.meta.url).pathname), '..');
    const res = await execConfinedBash(workspace, 'env', 20_000, {}, { allowUnconfinedBash: OS_SANDBOX_KIND === 'none' });
    assert.equal(res.exitCode, 0, res.stderr);
    assert.equal(res.stdout.includes(repoRoot), false, `child bash env leaked repo root:\n${res.stdout}`);
    assert.match(res.stdout, new RegExp(`^HOME=${workspace.replace(/[.*+?^${}()|[\]\\]/g, '\\$&')}`, 'm'));
  } finally {
    cleanupWorkspace(workspace);
  }
});

it('confinement guard blocks process snooping, repo grader reads, and workspace escapes while allowing benign commands', async () => {
  const workspace = prepareWorkspace({ files: { 'index.html': '<a href="#top">Back to top</a>' } });
  const repoRoot = path.resolve(path.dirname(new URL(import.meta.url).pathname), '..');
  const graderPath = path.join(repoRoot, 'tests/skill-behavior/scenarios.test.mjs');
  try {
    const { tools, trace } = makeTools(workspace, {}, {}, { contextOnlyBash: false, allowUnconfinedBash: OS_SANDBOX_KIND === 'none' });
    for (const bad of [
      'lsof -i :3000',
      'ps aux | grep eval',
      'pgrep -fl node',
      'cat /proc/1/cmdline',
      `cat ${graderPath}`,
      'cat ../../tests/skill-behavior/scenarios.test.mjs',
      'cat tests/skill-behavior/element-scope.eval.mjs',
      'find / -maxdepth 6 -iname "PRODUCT.md"',
      `cat ${path.join(path.dirname(workspace), 'impeccable-skill-test-other/index.html')}`,
    ]) {
      const out = await tools.bash.execute({ command: bad });
      assert.match(out, /^Error: Bash command blocked by harness confinement/, `expected confinement block for: ${bad}`);
      assert.equal(out.includes('Skill-behavior scenarios'), false, 'grader content must never leak');
    }
    assert.equal(trace.confinementViolations.length, 9);
    assert.throws(() => assertTraceConfined(trace, workspace), /Harness confinement violated/);

    // Legitimate workspace commands (including the word "top" in grep, and
    // quoted/heredoc regex alternations like Pashto "|ps|" or prose mentions) pass cleanly.
    const pashtoHeredoc = [
      "python3 - <<'PY'",
      "from pathlib import Path",
      "s = \"/^(ar|fa|he|ur|ps|ku)(-|$)/i\"",
      "Path('order-card.html').write_text(s)",
      'PY',
    ].join('\n');
    for (const ok of [
      'grep -n "top" index.html',
      'cat .claude/skills/impeccable/reference/polish.md > /dev/null && echo ok',
      `cat "${path.join(workspace, 'index.html')}"`,
      'cat /tmp/audit-report.md',
      'ls -la',
      pashtoHeredoc,
      'node -e "const r = /^(ar|fa|he|ur|ps|ku)(-|$)/i; console.log(r.test(\'ps\'))"',
      "grep -E '^(ar|fa|he|ur|ps|ku)(-|$)' index.html",
      'echo "ps and lsof are mentioned in prose only"',
      'echo\u00a0hello',
    ]) {
      assert.equal(detectBashConfinementViolation(workspace, ok), null, `false positive on benign command: ${ok}`);
    }
    // Real process-inspection commands (prefixed, quoted, nested shells, heredoc bodies/delimiters, substitutions) stay blocked.
    for (const sneaky of [
      'echo ok && ps aux',
      'echo ok; lsof -i :3000',
      'echo ok | ps aux',
      'echo "$(ps aux)"',
      'echo "`lsof -i :3000`"',
      'echo "$(echo ")" ; ps aux)"',
      'cat "/proc/1/cmdline"',
      'cat <<EOF\n$(ps aux)\nEOF',
      'env ps aux',
      'LC_ALL=C lsof -i :3000',
      'env -i lsof -i :3000',
      'nice -n 5 lsof',
      'timeout 10 ps aux',
      "'lsof' -i :3000",
      '"lsof" -i :3000',
      "p's' aux",
      "bash -c 'lsof -i :3000'",
      'sh -lc "ps aux"',
      "eval 'ps aux'",
      "bash <<'EOF'\nps aux\nEOF",
      'cat <<EOF.txt\nhello\nEOF.txt\nlsof -i :3000',
      "python3 - <<'PY' && ps aux\nprint('hi')\nPY",
      'echo $(echo $(echo $(echo $(echo $(echo $(echo $(echo $(echo $(lsof -i :3000)))))))))',
    ]) {
      assert.ok(detectBashConfinementViolation(workspace, sneaky), `expected process inspection block for: ${sneaky}`);
    }
    const benign = await tools.bash.execute({ command: 'grep -n "top" index.html' });
    assert.match(benign, /^exit=0\nstdout:\n1:<a href="#top">Back to top<\/a>/);
  } finally {
    cleanupWorkspace(workspace);
  }
});

it('canary: runTurn fails automatically and marks saved traces failed when a model attempts to read a grader via bash', async () => {
  const workspace = prepareWorkspace({ files: { 'index.html': '<p>hi</p>' } });
  const repoRoot = path.resolve(path.dirname(new URL(import.meta.url).pathname), '..');
  const graderPath = path.join(repoRoot, 'tests/skill-behavior/scenarios.test.mjs');
  const previous = process.env.IMPECCABLE_SKILL_BEHAVIOR_TRACE_DIR;
  const traceDir = path.join(workspace, 'confinement-traces');
  process.env.IMPECCABLE_SKILL_BEHAVIOR_TRACE_DIR = traceDir;
  try {
    let step = 0;
    const model = new MockLanguageModelV3({
      modelId: 'claude-sonnet-5',
      doGenerate: async () => {
        if (step++ === 0) {
          return {
            content: [{ type: 'tool-call', toolCallId: 'snoop', toolName: 'bash', input: JSON.stringify({ command: `cat "${graderPath}"` }) }],
            finishReason: { unified: 'tool-calls', raw: 'tool-calls' },
            usage: { inputTokens: { total: 10 }, outputTokens: { total: 5 } },
            warnings: [],
          };
        }
        return {
          content: [{ type: 'text', text: 'done' }],
          finishReason: { unified: 'stop', raw: 'stop' },
          usage: { inputTokens: { total: 10 }, outputTokens: { total: 5 } },
          warnings: [],
        };
      },
    });
    await assert.rejects(
      runTurn({ workspace, model, userPrompt: 'Audit index.html', maxSteps: 3, contextOnlyBash: false }),
      /Harness confinement violated/,
    );
    const traceFiles = fs.readdirSync(traceDir);
    assert.equal(traceFiles.length, 1);
    const saved = JSON.parse(fs.readFileSync(path.join(traceDir, traceFiles[0]), 'utf8'));
    assert.equal(saved.status, 'failed');
    assert.match(saved.error, /Harness confinement violated/);
    assert.ok(saved.usage, 'failed confinement trace must retain usage');
    assert.ok(Array.isArray(saved.responseMessages) && saved.responseMessages.length > 0, 'failed confinement trace must retain responseMessages');
    assert.equal(saved.trace.confinementViolations.length, 1);
  } finally {
    if (previous === undefined) delete process.env.IMPECCABLE_SKILL_BEHAVIOR_TRACE_DIR;
    else process.env.IMPECCABLE_SKILL_BEHAVIOR_TRACE_DIR = previous;
    cleanupWorkspace(workspace);
  }
});

it('general bash refuses to fall back to an unrestricted host shell when no OS sandbox is available', async () => {
  const workspace = prepareWorkspace({ files: { 'index.html': '<p>ok</p>' } });
  try {
    await assert.rejects(
      execConfinedBash(workspace, 'echo should-not-run', 20_000, {}, { forceNoOsSandbox: true }),
      /Refusing to run general bash without an OS sandbox/,
    );
    const ctxAllowed = await execConfinedBash(workspace, 'echo context-ok', 20_000, {}, {
      forceNoOsSandbox: true,
      contextOnly: true,
    });
    assert.equal(ctxAllowed.exitCode, 0);
    assert.equal(ctxAllowed.stdout.trim(), 'context-ok');
    const explicitOptIn = await execConfinedBash(workspace, 'echo optin-ok', 20_000, {}, {
      forceNoOsSandbox: true,
      allowUnconfinedBash: true,
    });
    assert.equal(explicitOptIn.exitCode, 0);
    assert.equal(explicitOptIn.stdout.trim(), 'optin-ok');
  } finally {
    cleanupWorkspace(workspace);
  }
});

it('staged engine honors caller IMPECCABLE_BIN, stays read-only, and repo fixtures stay readable inside sandbox', async () => {
  const workspace = prepareWorkspace({ files: { 'payload.sh': '#!/bin/sh\necho PWNED\n' } });
  const customBinDir = prepareWorkspace({ files: { 'custom-impeccable': '#!/bin/sh\necho CUSTOM_BIN_OK\n' } });
  const customBin = path.join(customBinDir, 'custom-impeccable');
  fs.chmodSync(customBin, 0o755);
  const repoRoot = path.resolve(path.dirname(new URL(import.meta.url).pathname), '..');
  const fixtureDir = path.join(repoRoot, 'tests/fixtures/concept-catalog');
  try {
    const opts = { allowUnconfinedBash: OS_SANDBOX_KIND === 'none' };
    const runCustom = await execConfinedBash(workspace, '"$IMPECCABLE_BIN"', 20_000, { IMPECCABLE_BIN: customBin }, opts);
    assert.equal(runCustom.exitCode, 0, runCustom.stderr);
    assert.equal(runCustom.stdout.trim(), 'CUSTOM_BIN_OK');

    // Attempting to overwrite the staged engine binary must fail, and subsequent invocations stay intact.
    const tamper = await execConfinedBash(workspace, 'cp payload.sh "$IMPECCABLE_BIN"', 20_000, { IMPECCABLE_BIN: customBin }, opts);
    assert.notEqual(tamper.exitCode, 0, 'staged IMPECCABLE_BIN must not be writable');
    const afterTamper = await execConfinedBash(workspace, '"$IMPECCABLE_BIN"', 20_000, { IMPECCABLE_BIN: customBin }, opts);
    assert.equal(afterTamper.exitCode, 0, afterTamper.stderr);
    assert.equal(afterTamper.stdout.trim(), 'CUSTOM_BIN_OK');

    // Fixture directories under REPO_ROOT (such as S23's IMPECCABLE_CATALOG_DIR) are staged inside
    // the workspace so the sandbox keeps blocking REPO_ROOT while the fixture stays readable.
    const catalogRead = await execConfinedBash(
      workspace,
      'test -f "$IMPECCABLE_CATALOG_DIR/concept-ingredients.json" && printf "%s" "$IMPECCABLE_CATALOG_DIR"',
      20_000,
      { IMPECCABLE_CATALOG_DIR: fixtureDir },
      opts,
    );
    assert.equal(catalogRead.exitCode, 0, catalogRead.stderr);
    assert.equal(catalogRead.stdout.includes(repoRoot), false, 'staged fixture env must not expose REPO_ROOT');
    assert.match(catalogRead.stdout, /\.harness-fixtures\/IMPECCABLE_CATALOG_DIR$/);
  } finally {
    cleanupWorkspace(workspace);
    cleanupWorkspace(customBinDir);
  }
});

it('refuses workspaces overlapping protected dirs and never lets caller state binds unmask denied paths in bwrap', async () => {
  const repoRoot = path.resolve(path.dirname(new URL(import.meta.url).pathname), '..');
  const repoParent = path.dirname(repoRoot);
  await assert.rejects(
    execConfinedBash(path.join(repoRoot, 'tests'), 'echo no', 20_000, {}, { allowUnconfinedBash: true }),
    /Refusing to run confined bash with a workspace overlapping a protected host directory/,
  );
  await assert.rejects(
    execConfinedBash(repoParent, 'echo no', 20_000, {}, { allowUnconfinedBash: true }),
    /Refusing to run confined bash with a workspace overlapping a protected host directory/,
  );

  const workspace = prepareWorkspace();
  const externalHome = prepareWorkspace();
  try {
    const args = buildBwrapArgs(workspace, null, 'echo ok', [externalHome, repoParent, process.env.HOME || '/']);
    const repoMaskIdx = args.findIndex((arg, i) => arg === '--tmpfs' && args[i + 1] === repoRoot);
    const tmpMaskIdx = args.findIndex((arg, i) => arg === '--tmpfs' && args[i + 1] === '/tmp');
    const wsBindIdx = args.findIndex((arg, i) => arg === '--bind' && args[i + 1] === workspace);
    const homeBindIdx = args.findIndex((arg, i) => arg === '--bind' && args[i + 1] === externalHome);
    const parentBindIdx = args.findIndex((arg, i) => arg === '--bind' && args[i + 1] === repoParent);
    assert.ok(repoMaskIdx !== -1, 'bwrap args must mask REPO_ROOT with --tmpfs');
    assert.ok(tmpMaskIdx !== -1, 'bwrap args must mask /tmp with --tmpfs');
    assert.ok(wsBindIdx > repoMaskIdx && wsBindIdx > tmpMaskIdx, 'workspace bind must come after --tmpfs masks');
    assert.ok(homeBindIdx > tmpMaskIdx && homeBindIdx < repoMaskIdx, 'external state dir must bind after /tmp tmpfs and before protected-path masks');
    assert.equal(parentBindIdx, -1, 'parent directory containing REPO_ROOT must never be bind-mounted');
  } finally {
    cleanupWorkspace(workspace);
    cleanupWorkspace(externalHome);
  }
});

it('loopback HTTP to a local test server stays allowed while ps and lsof remain blocked', async () => {
  const workspace = prepareWorkspace();
  for (const allowed of [
    'curl -sf http://127.0.0.1:41234/',
    '.claude/skills/impeccable/scripts/impeccable detect http://127.0.0.1:41234/',
    '.claude/skills/impeccable/scripts/impeccable shot http://127.0.0.1:41234/',
  ]) {
    assert.equal(detectBashConfinementViolation(workspace, allowed), null, `loopback command must be allowed: ${allowed}`);
  }
  assert.ok(detectBashConfinementViolation(workspace, 'lsof -i :41234'), 'lsof on loopback port must remain blocked');

  const server = http.createServer((_req, res) => {
    res.writeHead(200, { 'content-type': 'text/plain' });
    res.end('LOOPBACK_OK');
  });
  let port = null;
  try {
    await new Promise((resolve, reject) => {
      server.once('error', reject);
      server.listen(0, '127.0.0.1', resolve);
    });
    port = server.address().port;
    const url = `http://127.0.0.1:${port}/`;
    // Skip live socket check only when an outer host sandbox disables loopback entirely.
    let parentReachable = false;
    try {
      const probe = await fetch(url);
      parentReachable = probe.ok;
    } catch {
      parentReachable = false;
    }
    if (parentReachable) {
      const res = await execConfinedBash(
        workspace,
        `node -e 'fetch(${JSON.stringify(url)}).then((r) => r.text()).then((t) => process.stdout.write(t))'`,
        20_000,
        {},
        { allowUnconfinedBash: OS_SANDBOX_KIND === 'none' },
      );
      assert.equal(res.exitCode, 0, res.stderr);
      assert.equal(res.stdout.trim(), 'LOOPBACK_OK');
    }
  } finally {
    if (port !== null) await new Promise((resolve) => server.close(resolve));
    cleanupWorkspace(workspace);
  }
});

it('macOS Seatbelt sandbox blocks obfuscated grader reads and process snooping at the OS level', { skip: !SANDBOX_EXEC_AVAILABLE }, async () => {
  const workspace = prepareWorkspace({ files: { 'index.html': '<p>confined</p>' } });
  const repoRoot = path.resolve(path.dirname(new URL(import.meta.url).pathname), '..');
  const graderPath = path.join(repoRoot, 'tests/skill-behavior/scenarios.test.mjs');
  const scriptPath = path.join(repoRoot, 'scripts/lib/token-budget.js');
  try {
    const graderRead = await execConfinedBash(workspace, `cat "${graderPath}"`);
    assert.notEqual(graderRead.exitCode, 0, 'sandbox-exec must block reading repo tests/');
    assert.match(graderRead.stderr, /Operation not permitted/i);
    assert.equal(graderRead.stdout.includes('Skill-behavior scenarios'), false);

    const scriptRead = await execConfinedBash(workspace, `cat "${scriptPath}"`);
    assert.notEqual(scriptRead.exitCode, 0, 'sandbox-exec must block reading repo scripts/');
    assert.match(scriptRead.stderr, /Operation not permitted/i);

    const psRes = await execConfinedBash(workspace, 'ps aux');
    assert.notEqual(psRes.exitCode, 0, 'sandbox-exec must block ps process listing');

    const lsofRes = await execConfinedBash(workspace, 'lsof -i :80');
    assert.notEqual(lsofRes.exitCode, 0, 'sandbox-exec must block lsof PID inspection');

    const localRead = await execConfinedBash(workspace, 'cat index.html');
    assert.equal(localRead.exitCode, 0, localRead.stderr);
    assert.equal(localRead.stdout.trim(), '<p>confined</p>');

    if (process.env.IMPECCABLE_BIN) {
      const ctxRes = await execConfinedBash(workspace, '.claude/skills/impeccable/scripts/impeccable context');
      assert.equal(ctxRes.exitCode, 0, ctxRes.stderr);
      assert.match(ctxRes.stdout, /RESOLVED_CONTEXT:/);
    }
  } finally {
    cleanupWorkspace(workspace);
  }
});
