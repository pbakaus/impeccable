import { describe, it } from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { join } from 'node:path';
import { runInNewContext } from 'node:vm';

const SOURCE = readFileSync(join(process.cwd(), 'skill/scripts/live-browser.js'), 'utf-8');
const PENDING_DOCK_POSITION_SOURCE = SOURCE.match(/function positionPendingDock\(\) \{[\s\S]*?\n  \}/)?.[0] || '';
const CAPTURE_AND_EMIT_SOURCE = SOURCE.match(/async function captureAndEmit\([\s\S]*?\n  \}/)?.[0] || '';

describe('component preview remount parameters', () => {
  it('offers a refresh for stale sidecars without claiming timestamp ordering', () => {
    const source = SOURCE.match(/function renderStaleHint\([^]*?\n  \}/)?.[0];
    assert.ok(source);
    const render = runInNewContext(`(${source})`, {
      document: { createElement: () => ({}) },
      IMPECCABLE_COMMAND: 'impeccable',
    });
    assert.match(render().innerHTML, /may be out of date/);
    assert.match(render().innerHTML, /to refresh the sidecar/);
    assert.doesNotMatch(render().innerHTML, /DESIGN\.md is newer/);
  });

  it('persists the generation phase for a Svelte session', () => {
    const source = SOURCE.match(/function saveSession\(\) \{[\s\S]*?\n  \}/)?.[0];
    assert.ok(source);
    let saved;
    const context = {
      currentSessionId: 'ab12cd34', APP_ROOT: '/app', state: 'GENERATING',
      selectedAction: 'polish', selectedCount: 3, expectedVariants: 3, arrivedVariants: 1,
      visibleVariant: 1, currentSourceFile: 'Card.svelte', currentPreviewFile: 'manifest.json',
      currentPreviewMode: 'svelte-component', location: { pathname: '/', hash: '', search: '' },
      paramsCurrentValues: { space: 23 }, parameterGenerationState: 'ready', generationPhase: 'first_reviewable',
      sessionOrigin: null, insertPlaceholderSnapshot: null, pickedAnchorSnapshot: null, pickedAnchorViewportTop: null,
      sessionState: { saveSession(value) { saved = JSON.parse(JSON.stringify(value)); } },
    };
    runInNewContext(`${source}\nsaveSession()`, context);
    assert.equal(saved.generationPhase, 'first_reviewable');
    assert.equal(saved.previewMode, 'svelte-component');
    assert.equal(saved.paramValues.space, 23);
  });
  for (const framework of ['svelte', 'vue']) {
    for (const deferred of [false, true]) {
      for (const scenario of ['fresh', 'restore', 'same', 'switch', 'restore-other-session', 'restore-other-variant']) {
        it(`mounts ${framework} with real saved parameter helpers (deferred=${deferred}, scenario=${scenario})`, async () => {
          const source = SOURCE.match(/async function mountSvelteComponentVariant\([^\n]*\) \{[\s\S]*?\n  \}/)?.[0];
          assert.ok(source);
          const anchor = { values: { space: 8 } };
          let mounted = false;
          const frames = [];
          const context = {
            svelteComponentSession: {
              sessionId: 'ab12cd34',
              manifest: { previewMode: `${framework}-component`, componentExtension: framework }, mountTargetEl: {},
              mountedVariant: scenario === 'same' ? 1 : scenario === 'switch' ? 2 : 0, propValues: {},
            },
            currentSessionId: 'ab12cd34', visibleVariant: 1, keptParamValues: null,
            paramsCurrentValues: scenario === 'same' || scenario === 'switch' ? { space: 23 } : {},
            selectedElement: {}, state: 'CYCLING',
            componentModuleCandidates: (_manifest, path) => [path],
            makeFrozenAnchor: value => value,
            loadSvelteRuntime: async () => ({ mount() { mounted = true; return {}; } }),
            importFirstReachable: async ([url]) => {
              assert.equal(url, `/v1.${framework}`);
              return { url, mod: { default: {} } };
            },
            getMountedSvelteComponentAnchor: () => mounted && !deferred ? anchor : null,
            removeSvelteComponentVariantStyle() {}, syncCyclingControls() {},
            isSvelteInsertManifest: () => false, applyOriginalAttrsToSvelteAnchor() {},
            parseVariantParams: () => [{ id: 'space', kind: 'range', min: 4, max: 32 }],
            applyParamValue(target, param, value) { target.values[param.id] = value; },
            requestAnimationFrame: fn => frames.push(fn),
            reportVariantMounted() {}, mountErrorState: null, console,
          };
          const helpers = ['rememberSavedParamValues', 'keptParamValuesForVisibleVariant', 'isValidSavedParamValue', 'applySavedParamValues'].map(name => {
            const helper = SOURCE.match(new RegExp(`function ${name}\\([^\\n]*\\) \\{[\\s\\S]*?\\n  \\}`))?.[0];
            assert.ok(helper, `missing production helper: ${name}`);
            return helper;
          }).join('\n');
          const mount = runInNewContext(`${helpers}\n${source}\nmountSvelteComponentVariant`, context);
          if (scenario.startsWith('restore')) {
            context.savedSession = {
              id: scenario === 'restore-other-session' ? 'other-session' : context.currentSessionId,
              visible: scenario === 'restore-other-variant' ? 2 : 1,
              paramValues: { space: 23 },
            };
            runInNewContext('rememberSavedParamValues(savedSession)', context);
          }
          assert.equal(await mount(1), true);
          assert.equal(mounted, true);
          if (deferred) assert.equal(anchor.values.space, 8, 'wait for the mounted anchor before restoring edits');
          context.getMountedSvelteComponentAnchor = () => anchor;
          for (const frame of frames) frame();
          const retainsEdits = scenario === 'same' || scenario === 'restore';
          assert.equal(anchor.values.space, retainsEdits ? 23 : 8);
          if (retainsEdits) assert.equal(context.paramsCurrentValues.space, 23);
          if (scenario.startsWith('restore-other-')) assert.equal(context.keptParamValues, null);
        });
      }
    }
  }
});

describe('live-browser source contracts', () => {
  it('does not checkpoint a generation before captureAndEmit creates its session', () => {
    for (const name of ['handleGo', 'handleInsertCreate']) {
      const body = SOURCE.match(new RegExp(`function ${name}\\(\\) \\{[\\s\\S]*?\\n  \\}`))?.[0];
      assert.ok(body);
      assert.doesNotMatch(body, /sendCheckpoint\('generate_started'\)/);
    }
  });

  it('leaves the steer input empty on a steer timeout, never asks to resend it, and confirms its late steer_done (#1566)', () => {
    const fns = ['scheduleSteerAwaitTimeout', 'steerTimeoutMessage', 'settleSteer', 'maybeCompleteSteer']
      .map((name) => SOURCE.match(new RegExp(`function ${name}\\([^)]*\\) \\{[\\s\\S]*?\\n  \\}`))?.[0]);
    assert.ok(fns.every(Boolean));
    const ctx = {
      clearSteerAwaitTimer() {}, setTimeout: (fn) => fn(), STEER_AWAIT_TIMEOUT_MS: 1,
      steerPendingMessage: 'make it bigger', steerTimedOutIds: new Set(),
      unlockSteerChat(opts) { ctx.opts = opts; ctx.steerRequestId = null; },
      sendSteerCheckpoint() {},
      showToast(text) { ctx.toast = text; },
    };
    runInNewContext(fns.join('\n'), ctx);
    for (const [id, queued, polling] of [['s1', true, true], ['s2', false, false]]) {
      Object.assign(ctx, { steerLocked: true, steerRequestId: id, steerQueuedBehindGeneration: () => queued, agentPollingConnected: polling });
      runInNewContext(`scheduleSteerAwaitTimeout('${id}')`, ctx);
      assert.equal(ctx.opts.restoreMessage, '');
      assert.doesNotMatch(ctx.toast, /send it again/i);
    }
    for (const id of ['s1', 's2']) {
      assert.equal(runInNewContext(`maybeCompleteSteer({ type: 'steer_done', id: '${id}', message: 'done ${id}' })`, ctx), true);
      assert.equal(ctx.toast, `done ${id}`);
    }
  });

  it('settles a timed-out steer by id, records its real outcome, and leaves a newer steer locked (#1715)', () => {
    const fns = ['scheduleSteerAwaitTimeout', 'steerTimeoutMessage', 'settleSteer', 'unlockSteerChat', 'maybeCompleteSteer']
      .map((name) => SOURCE.match(new RegExp(`function ${name}\\([^)]*\\) \\{[\\s\\S]*?\\n  \\}`))?.[0]);
    assert.ok(fns.every(Boolean));
    const noop = () => {};
    const ctx = {
      setTimeout: (fn) => fn(), STEER_AWAIT_TIMEOUT_MS: 1, PAGE_CHAT_COLLAPSED_W: '104px',
      steerTimedOutIds: new Set(), steerQueuedBehindGeneration: () => true, agentPollingConnected: true,
      pageChatEl: { dataset: {}, style: {}, setAttribute: noop, removeAttribute: noop },
      pageChatInput: null, pageChatVoiceBtn: null, pageChatHint: null, pageChatDotsEl: null, pageChatQueueHintEl: null,
      pageChatExpandedWidth: () => '320px', touchPrimary: () => false,
      clearSteerAwaitTimer: noop, syncGlobalBarExpandedLabels: noop, syncPageChatChrome: noop,
      syncPageChatFocusRing: noop, syncPageChatFocus: noop, focusPageChatInput: noop, preparePageChatInputForTyping: noop,
      checkpoints: [],
      sendSteerCheckpoint(id, reason) { ctx.checkpoints.push(`${id}:${reason}`); },
      showToast(text) { ctx.toast = text; },
    };
    runInNewContext(fns.join('\n'), ctx);
    const submit = (id) => Object.assign(ctx, { steerLocked: true, steerRequestId: id, steerPendingMessage: `msg ${id}` });

    submit('s1');
    runInNewContext(`scheduleSteerAwaitTimeout('s1')`, ctx);
    submit('s2');
    assert.equal(runInNewContext(`maybeCompleteSteer({ type: 'error', id: 's1', message: 'boom' })`, ctx), true, 'a late error for s1 is consumed');
    assert.equal(ctx.steerLocked, true, 's2 stays locked');
    assert.equal(ctx.steerRequestId, 's2');
    assert.equal(ctx.steerPendingMessage, 'msg s2');
    assert.match(ctx.toast, /boom/);
    assert.deepEqual(ctx.checkpoints, ['s1:steer_timed_out', 's1:steer_error'], 'the timeout is not logged as the outcome');

    ctx.checkpoints.length = 0;
    runInNewContext(`scheduleSteerAwaitTimeout('s2')`, ctx);
    assert.equal(runInNewContext(`maybeCompleteSteer({ type: 'steer_done', id: 's2', message: 'done s2' })`, ctx), true);
    assert.deepEqual(ctx.checkpoints, ['s2:steer_timed_out', 's2:steer_done'], 'a late success is logged as steer_done');
    assert.equal(runInNewContext(`maybeCompleteSteer({ type: 'steer_done', id: 's2' })`, ctx), false, 'each id settles once');
  });

  it('points the person at their agent, never at a CLI the install may not put on PATH (#1705)', () => {
    const literals = SOURCE.match(/'(?:[^'\\\n]|\\.)*'/g) || [];
    assert.ok(literals.length > 100);
    assert.deepEqual(literals.filter((s) => /\bimpeccable live-poll\b/.test(s)), []);
    assert.equal(literals.filter((s) => s.includes('ask your agent to resume live mode')).length, 3);
  });

  it('picks the nearest pickable ancestor of a too-small hover but never leaves the live chrome (#1297)', () => {
    const body = SOURCE.match(/function handleMouseMove\(e\) \{[\s\S]*?\n  \}/)?.[0];
    assert.ok(body);
    const hover = (hit) => {
      const highlighted = [];
      const ctx = {
        pendingApplyInFlight: false, state: 'PICKING', insertActive: false, pickActive: true, hoveredElement: null,
        document: { elementFromPoint: () => hit },
        own: (el) => !!el?.chrome,
        pickable: (el) => !!el?.big && !el.chrome,
        showHighlight: (el) => highlighted.push(el),
      };
      runInNewContext(`${body}; handleMouseMove({ clientX: 1, clientY: 1 });`, ctx);
      return { hovered: ctx.hoveredElement, highlighted };
    };
    const form = { big: true, parentElement: null };
    const label = { parentElement: form };
    assert.deepEqual(hover(label), { hovered: form, highlighted: [form] }, 'a small label resolves to its form');
    const chrome = { chrome: true, parentElement: form };
    assert.deepEqual(hover(chrome), { hovered: null, highlighted: [] }, 'chrome inside a page element is not walked out of');
  });

  it('describes the picked element with the anchor a bake would use and its match count', () => {
    const body = SOURCE.match(/function extractContext\(el\) \{[\s\S]*?\n  \}/)?.[0];
    assert.ok(body);
    assert.match(body, /anchorMatches = document\.querySelectorAll\(anchor\)\.length/);
    assert.match(body, /anchor, anchorMatches,/);
  });

  for (const annotated of [false, true]) {
    for (const outcome of ['created', 'failed', 'superseded']) {
      it(`${annotated ? 'annotated' : 'plain'} generation checkpoints only its acknowledged current session (${outcome})`, async () => {
        const capture = Promise.withResolvers();
        const creation = Promise.withResolvers();
        const events = [];
        const context = {
          currentSessionId: 'session-a', state: 'GENERATING', PORT: 1234, TOKEN: 'test',
          console, Date,
          captureElementToBlob: () => capture.promise,
          showShaderOverlay() {},
          fetch: async () => ({ ok: true, json: async () => ({ path: '/annotation.png' }) }),
          sendEvent: async (payload) => { events.push(payload.type); return creation.promise; },
          sendCheckpoint: (reason) => events.push(reason),
        };
        const emit = runInNewContext(`(${CAPTURE_AND_EMIT_SOURCE})`, context);
        const pending = emit({}, { type: 'generate', id: 'session-a' }, {
          comments: annotated ? [{ text: 'change title' }] : [], strokes: [],
        }, {});
        await new Promise(resolve => setImmediate(resolve));
        assert.deepEqual(events, annotated ? [] : ['generate']);
        capture.resolve({ blob: {}, paper: 'white' });
        await new Promise(resolve => setImmediate(resolve));
        assert.deepEqual(events, ['generate'], 'capture/upload must not checkpoint before creation is acknowledged');
        if (outcome === 'superseded') context.currentSessionId = 'session-b';
        creation.resolve(outcome === 'failed' ? null : { ok: true });
        await pending;
        assert.deepEqual(events, outcome === 'created' ? ['generate', 'generate_started'] : ['generate']);
      });
    }
  }

  it('reports foreground poll connectivity without a background worker dependency', () => {
    assert.match(
      SOURCE,
      /syncAgentPollingUi\(!!msg\.agentPolling\)/,
      'the initial SSE state should include foreground poll connectivity',
    );
    assert.doesNotMatch(SOURCE, /codexWorker|codex-worker|codex_cli_unavailable/);
  });

  it('dispatches plain generation before screenshot capture without bypassing annotated evidence', () => {
    const dispatchIndex = CAPTURE_AND_EMIT_SOURCE.indexOf('await sendEvent(basePayload);');
    const captureIndex = CAPTURE_AND_EMIT_SOURCE.indexOf('await captureElementToBlob');
    assert.ok(dispatchIndex >= 0, 'plain generation should dispatch immediately');
    assert.ok(captureIndex > dispatchIndex, 'plain generation dispatch must happen before capture begins');
    assert.match(
      CAPTURE_AND_EMIT_SOURCE,
      /if \(blob && hasAnnotations\)[\s\S]*?\/annotation\?token=/,
      'annotation screenshots should still upload before annotated generation dispatch',
    );
    assert.match(
      CAPTURE_AND_EMIT_SOURCE,
      /if \(hasAnnotations\) \{[\s\S]*?basePayload\.clientSentAt = Date\.now\(\);\s*const created = await sendEvent\(screenshotPath \? \{ \.\.\.basePayload, screenshotPath \} : basePayload\);/,
      'annotated generation should dispatch exactly after capture and upload resolve',
    );
  });

  it('saves copy edits to the staged buffer with rich AI context', () => {
    assert.doesNotMatch(
      SOURCE,
      /type: 'manual_edit_apply'|beginManualApplySession|createManualApplyOverlay|manualApplySession/,
      'Save should not use the old direct manual_edit_apply loading path',
    );
    assert.match(
      SOURCE,
      /fetch\('http:\/\/localhost:' \+ PORT \+ '\/manual-edit-stash\?token=' \+ encodeURIComponent\(TOKEN\)[\s\S]{0,300}?pageUrl: location\.pathname[\s\S]{0,80}?element: extractContext\(contextElement\)[\s\S]{0,40}?ops,/,
      'Save should stage edits through /manual-edit-stash with element context and ops',
    );
    assert.match(
      SOURCE,
      /fetch\([^)]*\/manual-edit-commit\?token=[\s\S]*?&async=1/,
      'Apply copy edits should start /manual-edit-commit in async mode',
    );
    assert.match(
      SOURCE,
      /fetch\([^)]*\/manual-edit-discard\?token=/,
      'Discard copy edits should call /manual-edit-discard',
    );
    assert.match(
      SOURCE,
      /const result = await res\.json\(\)\.catch\(\(\) => \(\{\}\)\);[\s\S]{0,120}?restoreDiscardedManualEdits\(result\.entries \|\| \[\]\);/,
      'Discard copy edits should restore the visible staged DOM from returned buffer entries',
    );
    assert.match(
      SOURCE,
      /const restoreFailures = restoreDiscardedManualEdits\(result\.entries \|\| \[\]\);[\s\S]{0,260}?refresh to reset/,
      'Discard restore should report unsafe local DOM restores to the caller',
    );
    assert.match(
      SOURCE,
      /function canRestoreManualEditElement\(el, op\)[\s\S]*?el\.children && el\.children\.length > 0[\s\S]*?return false;[\s\S]*?normalizeManualContextText\(el\.textContent\) === normalizeManualContextText\(op\.newText\);/,
      'Discard restore should only write textContent into pure text leaves, never parent containers',
    );
    assert.match(
      SOURCE,
      /if \(!el \|\| typeof op\.originalText !== 'string' \|\| !canRestoreManualEditElement\(el, op\)\)[\s\S]*?failures \+= 1;[\s\S]*?continue;/,
      'Unsafe discard restores should be skipped instead of wiping parent markup',
    );
    assert.match(
      SOURCE,
      /function parseManualEditRefSegment\(segment\)[\s\S]*?function elementMatchesManualRefSegment\(el, segment\)/,
      'Discard restore should parse Impeccable document refs instead of treating them as raw CSS selectors',
    );
    const refMatchStart = SOURCE.indexOf('function elementMatchesManualRefSegment');
    const refMatchEnd = SOURCE.indexOf('function cssIdent', refMatchStart);
    const refMatchFn = SOURCE.slice(refMatchStart, refMatchEnd);
    assert.match(
      refMatchFn,
      /if \(segment\.id && el\.id !== segment\.id\) return false;[\s\S]*for \(const cls of segment\.classes\)[\s\S]*if \(segment\.nth && indexAmongSameTag\(el\) !== segment\.nth\) return false;/,
      'Discard restore refs should require id/classes and nth-of-type to match the same element',
    );
    assert.match(
      SOURCE,
      /const restoreHint = mixedTextWrapRestoreHint\(row\.el\);[\s\S]{0,80}if \(restoreHint\) op\.restore = restoreHint;/,
      'Staged mixed-content text edits should carry a restore hint for their parent text node',
    );
    assert.match(
      SOURCE,
      /function restoreMixedTextNodeManualEdit\(op\)[\s\S]*?byIndex\.nodeValue = op\.originalText;/,
      'Discard restore should restore unwrapped mixed-content text nodes by hint',
    );
    assert.doesNotMatch(
      SOURCE,
      /document\.querySelector\(ref\)/,
      'Discard restore must not pass saved document refs directly to querySelector',
    );
    assert.match(
      SOURCE,
      /function pendingApplyLabel\(count\)[\s\S]{0,80}return count === 1 \? 'Apply edit' : 'Apply edits';/,
      'the staged apply pill counts removals too, so it says edits, not copy edits',
    );
    assert.match(
      SOURCE,
      /function renderPendingDockControls\(mode, count\)[\s\S]*?pendingPillSpinnerEl\.style\.display = applying \? 'inline-block' : 'none';[\s\S]*?pendingPillEl\.disabled = !normal;[\s\S]*?pendingTrashBtn\.disabled = !normal;[\s\S]*?function setPendingApplyLoading\(loading, count\)[\s\S]*?renderPendingDockControls\(pendingApplyInFlight \? 'applying' : 'normal', currentCount\);[\s\S]*?schedulePendingDockPosition\(\);/,
      'Apply copy edits should show a loading state and prevent double apply/discard while the AI batch runs',
    );
    assert.match(
      SOURCE,
      /function handleGo\(\)\s*\{\s*if \(pendingApplyInFlight\) \{ showManualApplyBusyToast\(\); return; \}[\s\S]*?captureAndEmit\(elForCapture, basePayload, snapshot, captureRect\);/,
      'Go should be blocked while manual copy edits are applying',
    );
    assert.match(
      SOURCE,
      /function buildConfigureRow\(\)[\s\S]{0,80}?const controlsLocked = pendingApplyInFlight === true;[\s\S]*?const go = buildConfigureSubmitButton\(\{\s*controlsLocked,/,
      'Configure controls should render disabled while manual copy edits are applying',
    );
    assert.match(
      SOURCE,
      /function buildConfigureSubmitButton\(\{ controlsLocked[\s\S]{0,700}?btn\.disabled = controlsLocked;/,
      'the configure submit button must disable itself while manual copy edits are applying',
    );
    assert.match(
      SOURCE,
      /function handleMouseMove\(e\) \{[\s\S]{0,80}?if \(pendingApplyInFlight\) return;/,
      'Element hover picking should pause while manual copy edits are applying',
    );
    assert.match(
      SOURCE,
      /function togglePick\(\) \{[\s\S]{0,100}?if \(pendingApplyInFlight\) \{ showManualApplyBusyToast\(\); return; \}/,
      'Pick mode should not toggle while manual copy edits are applying',
    );
    assert.match(
      SOURCE,
      /function updateGlobalBarState\(\)[\s\S]*?const controlsLocked = pendingApplyInFlight === true;[\s\S]*?btn\.disabled = controlsLocked;/,
      'Global live controls should be disabled while manual copy edits are applying',
    );
    assert.match(
      SOURCE,
      /function hidePendingApplyDock\(\)[\s\S]*?pendingDockEl\.style\.display = 'none';[\s\S]*?pendingPillEl\.style\.display = 'none';[\s\S]*?pendingTrashBtn\.style\.display = 'none';/,
      'Zero pending copy edits should fully hide the Apply dock controls',
    );
    assert.match(
      SOURCE,
      /case 'manual_edit_commit_done':[\s\S]{0,120}?handleManualEditActivity\(msg\);/,
      'Apply completion SSE should update the pending dock even if HMR interrupts the original fetch handler',
    );
    assert.match(
      SOURCE,
      /case 'manual_edit_apply_reply_received':[\s\S]{0,220}?case 'manual_edit_repair_needs_decision':[\s\S]{0,160}?handleManualEditActivity\(msg\);/,
      'Apply progress and repair SSE should reach the pending dock handler',
    );
    assert.match(
      SOURCE,
      /function remainingManualEditCount\(payload\)[\s\S]*?payload\?\.perPage\?\.\[location\.pathname\][\s\S]*?payload\?\.remainingCount[\s\S]*?payload\?\.totalCount[\s\S]*?if \(totalCount === 0\) return 0;/,
      'Apply completion counts should honor page count first and still hide the dock when only totalCount is zero',
    );
    assert.match(
      SOURCE,
      /if \(msg\.type === 'manual_edit_commit_done'\)[\s\S]*?const remainingCount = remainingManualEditCount\(msg\);[\s\S]*?updatePendingCounter\(remainingCount === null \? 0 : remainingCount\);/,
      'Apply completion SSE should use the shared remaining-count helper',
    );
    assert.match(
      SOURCE,
      /function updateManualApplyProgressFromChunk\(chunk\)[\s\S]*?remainingCount[\s\S]*?phase: remainingCount > 0 \? 'applying' : 'verifying'[\s\S]*?setPendingApplyLoading\(true, remainingCount\);/,
      'Apply progress should count completed chunk ops down and switch to verification after all chunk replies',
    );
    assert.match(
      SOURCE,
      /function manualApplyLoadingText\(fallbackCount\)[\s\S]*?Fixing apply issue, attempt[\s\S]*?Verifying edits[\s\S]*?Applying ' \+ remaining \+ ' edit/,
      'Apply loading text should cover applying, verifying, and repair states',
    );
    assert.match(
      SOURCE,
      /manual_edit_repair_needs_decision[\s\S]*?showManualApplyDecision\(msg\);/,
      'Repair exhaustion should show the user decision controls instead of hiding the dock',
    );
    assert.match(
      SOURCE,
      /function onPendingKeepFixingClick\(\)[\s\S]*?&repair=1/,
      'Keep fixing should restart the repair loop against the current transaction',
    );
    assert.match(
      SOURCE,
      /function onPendingRollbackClick\(\)[\s\S]*?\/manual-edit-repair-decision[\s\S]*?action: 'rollback'/,
      'Rollback should be an explicit user decision through the repair-decision endpoint',
    );
    const applyStart = SOURCE.indexOf('async function onPendingPillClick');
    const applyEnd = SOURCE.indexOf('async function onPendingTrashClick', applyStart);
    const applyFn = SOURCE.slice(applyStart, applyEnd);
    assert.match(applyFn, /if \(count <= 0 \|\| pendingApplyInFlight\) return;/);
    assert.doesNotMatch(applyFn, /page will reload/);
    assert.match(applyFn, /setPendingApplyLoading\(true, count\);[\s\S]*?\/manual-edit-commit\?token=/);
    assert.match(applyFn, /waitForSseCompletion = true;[\s\S]*?return;/);
    assert.match(applyFn, /finally \{[\s\S]*?if \(waitForSseCompletion\) return;/);
    assert.match(
      SOURCE,
      /String\(newText \|\| ''\)\.trim\(\) === ''[\s\S]{0,120}?Save rejected: copy edits cannot be empty\./,
      'manual copy edits should reject empty text instead of staging unverifiable deletes',
    );
    assert.match(
      SOURCE,
      /pendingTrashTooltipEl\.textContent = 'Discard edits';/,
      'the discard button should use tooltip copy',
    );
    assert.match(
      SOURCE,
      /const n = Array\.isArray\(result\.applied\) \? result\.applied\.length : \(result\.cleared \|\| 0\);/,
      'Apply success toast should use verified applied/cleared counts only',
    );
    assert.doesNotMatch(
      SOURCE,
      /result\.applied\?\.length \|\| count/,
      'Apply success toast must not fall back to the original staged count',
    );
    assert.match(
      SOURCE,
      /const width = globalBarEl\.offsetWidth;[\s\S]{0,80}?const height = globalBarEl\.offsetHeight;/,
      'pending dock should position from stable bar dimensions',
    );
    assert.match(
      SOURCE,
      /pendingDockEl\.style\.bottom = Math\.round\(14 \+ \(height \/ 2\)\) \+ 'px';/,
      'pending dock should use fixed bottom anchoring',
    );
    assert.doesNotMatch(
      PENDING_DOCK_POSITION_SOURCE,
      /rect\.top \+ rect\.height \/ 2/,
      'pending dock should not use animated bar rect top for vertical positioning',
    );
    assert.match(
      SOURCE,
      /const sourceHint = sourceHintForElement\(row\.el\);[\s\S]{0,80}?op\.sourceHint = sourceHint;/,
      'manual copy edits should preserve framework source hints when available',
    );
    assert.match(
      SOURCE,
      /const contextRef = documentRefForElement\(contextElement\);[\s\S]{0,80}?op\.contextRef = contextRef;/,
      'manual copy edits should preserve the selected/container DOM path',
    );
    assert.match(
      SOURCE,
      /data-astro-source-file[\s\S]{0,120}?data-astro-source-loc/,
      'Astro source metadata should be captured as optional source hints',
    );
    assert.match(
      SOURCE,
      /op\.leaf = copyEditLeafContext\(row\.el, row\.text, newText\);/,
      'manual copy edits should capture the edited leaf details',
    );
    assert.match(
      SOURCE,
      /op\.nearbyEditableTexts = nearbyEditableTextsForManualEdit\(inlineEditRows, row\.el, row\.text, newText\);/,
      'manual copy edits should capture nearby editable sibling text',
    );
    assert.match(
      SOURCE,
      /function sanitizedContextClone\(el\) \{\s*const clone = cloneWithoutChrome\(el\);\s*stripManualEditRuntimeState\(clone\);/,
      'staged context should drop chrome parked in a picked modal dialog and strip browser-only edit markers',
    );
    assert.match(
      SOURCE,
      /filter: \(node\) => node !== topLayerHost,/,
      'element captures should leave out chrome parked in a picked modal dialog',
    );
    assert.match(
      SOURCE,
      /function extractContext\(el\)[\s\S]*?const clone = sanitizedContextClone\(el\);[\s\S]*?outerHTML: \(clone\.outerHTML \|\| ''\)\.slice\(0, 10000\),/,
      'staged element context should not include live edit runtime attributes',
    );
    assert.match(
      SOURCE,
      /function copyEditLeafContext\(el, originalText, newText\)[\s\S]*?const clone = sanitizedContextClone\(el\);[\s\S]*?outerHTML: \(clone\.outerHTML \|\| ''\)\.slice\(0, 3000\) \|\| null,/,
      'staged leaf context should not include live edit runtime attributes',
    );
    assert.match(
      SOURCE,
      /if \(container\) for \(const op of ops\) op\.container = container;/,
      'manual copy edits should attach selected/container context to each op',
    );
    assert.match(
      SOURCE,
      /const acceptPayload = \{[\s\S]{0,160}?pageUrl: location\.pathname,/,
      'accept events should carry pageUrl so post-accept staged-edit cleanup is page-scoped',
    );
    const sourceHintStart = SOURCE.indexOf('function sourceHintForElement');
    const sourceHintEnd = SOURCE.indexOf('function parseSourceLoc', sourceHintStart);
    const sourceHintFn = SOURCE.slice(sourceHintStart, sourceHintEnd);
    assert.doesNotMatch(
      sourceHintFn,
      /parentElement/,
      'source hints should come from the edited leaf itself, not inherited generated-container ancestors',
    );
  });

  it('offers a Remove badge beside Edit copy that stages a removal op and can undo it', () => {
    const badge = SOURCE.match(/function renderEditBadge\(mode\) \{[\s\S]*?\n  \}/)?.[0];
    assert.ok(badge);
    assert.match(
      badge,
      /if \(selectedElement && hasTextRows\(selectedElement\)\) \{[\s\S]{0,120}chip\(EDIT_COPY_ICON, EDIT_COPY_LABEL, ACCENT, enterEditingMode\)[\s\S]{0,40}\}[\s\S]{0,40}chip\(REMOVE_ELEMENT_ICON, REMOVE_ELEMENT_LABEL, REMOVE_BADGE_FILL, removeSelectedElement\)/,
      'Remove renders last on every selection, after a pencil that only shows when there is copy to edit',
    );
    assert.doesNotMatch(SOURCE, /renderEditBadge\(hasTextRows\(selectedElement\) \? 'idle' : 'hidden'\)/, 'selections without text rows must still get the Remove badge');
    const remove = SOURCE.match(/async function removeSelectedElement\(\) \{[\s\S]*?\n  \}/)?.[0];
    assert.ok(remove);
    assert.match(remove, /if \(pendingApplyInFlight\) \{ showManualApplyBusyToast\(\); return; \}/, 'Remove is blocked while an apply runs');
    assert.match(remove, /deleted: true,\s*removeElement: true,/, 'a removal is a deleted op flagged removeElement for the applier');
    assert.match(remove, /leaf: copyEditLeafContext\(target, originalText, ''\)/, 'the applier gets the element markup through leaf');
    assert.match(remove, /\/manual-edit-stash\?token=[\s\S]*?element: extractContext\(parent \|\| target\)[\s\S]*?ops: \[op\]/, 'removals stage through the same buffer as copy edits');
    assert.match(remove, /target\.setAttribute\(REMOVED_ATTR, ref \|\| op\.tag\);/, 'the element is hidden by attribute, never detached (frameworks own the node)');
    assert.doesNotMatch(remove, /target\.remove\(\)|removeChild\(target\)/);
    assert.match(remove, /action: \{ label: 'Undo', onClick: \(\) => undoElementRemoval\(target, ref\) \}/, 'the toast offers Undo');
    const undo = SOURCE.match(/async function undoElementRemoval\(target, ref\) \{[\s\S]*?\n  \}/)?.[0];
    assert.ok(undo);
    assert.match(undo, /\/manual-edit-discard\?token=[\s\S]*?&ref=' \+ encodeURIComponent\(ref \|\| ''\)/, 'Undo discards only that op by ref, not the whole page');
    assert.match(undo, /target\.removeAttribute\(REMOVED_ATTR\);/);
    assert.match(undo, /if \(res\.status === 409\) \{[\s\S]{0,260}return;/, 'Undo leaves the removal staged while an Apply owns the page');
    assert.match(remove, /if \(!originalText\) \{[\s\S]{0,300}return;[\s\S]{0,20}\}/, 'an element nothing identifies in source is refused before staging');
    const original = SOURCE.match(/function removalOriginalText\(el\) \{[\s\S]*?\n  \}/)?.[0];
    assert.match(original, /if \(el\.id\) return el\.id;[\s\S]{0,160}if \(cls\) return cls;/, 'a class name is the last identifying fallback');
    const restore = SOURCE.match(/function restoreDiscardedManualEdits\(entries\) \{[\s\S]*?\n  \}/)?.[0];
    assert.match(restore, /if \(op\?\.removeElement === true\) \{ restoreRemovedElement\(op\); continue; \}/, 'Discard restores removed elements before the text-leaf path');
    assert.match(restore, /op\?\.supersededOp \? \[op, op\.supersededOp\] : \[op\]/, 'Discard also restores the copy edit a removal superseded');
    const keys = SOURCE.match(/function handleKeyDown\(e\) \{[\s\S]*?\n  \}/)?.[0];
    assert.match(keys, /if \(isRemoveKey\(e\) && state === 'CONFIGURING' && selectedElement && configureKind !== 'insert'\) \{[\s\S]{0,120}removeSelectedElement\(\);/, 'Delete or Backspace removes the selected element');
    assert.match(SOURCE, /function isRemoveKey\(e\) \{[\s\S]{0,200}!e\.metaKey && !e\.ctrlKey && !e\.altKey && !e\.shiftKey/, 'only an unmodified Delete or Backspace counts');
    assert.match(SOURCE, /function shouldPassthroughElementNav\(deepActive, e\) \{[\s\S]{0,200}!isRemoveKey\(e\)\) return false;[\s\S]{0,160}if \(deepActive\.value\) return false;/, 'the key reaches the handler only from an empty prompt');
    const strip = SOURCE.match(/function stripManualEditRuntimeState\(root\) \{[\s\S]*?\n  \}/)?.[0];
    assert.match(strip, /root\.querySelectorAll\('\[' \+ REMOVED_ATTR \+ '\]'\)\) removed\.remove\(\);[\s\S]{0,40}root\.removeAttribute\(REMOVED_ATTR\);/, 'context clones drop removed descendants and the marker');
  });

  it('keeps sendEvent fire-and-forget by default while accept/discard opt into rejection', () => {
    assert.match(
      SOURCE,
      /function sendEvent\(msg, opts\)[\s\S]*if \(opts && opts\.throwOnError\) \{[\s\S]*console\.error\('\[impeccable\] Failed to send event:', err\);[\s\S]*throw err;[\s\S]*\}[\s\S]*console\.debug\('\[impeccable\] Dropped optional live event:', err\);[\s\S]*return null;/,
      'event=live_browser.send_event_contract actor=browser operation=send_event_failure risk=fire_and_forget_callers_get_unhandled_rejections expected=default swallow with opt-in throw actual=missing',
    );
    assert.match(SOURCE, /if \(res\.ok\) return res;[\s\S]*const body = await res\.json\(\)\.catch\(\(\) => \(\{\}\)\);[\s\S]*handleFailure\(new Error\(body\.error \|\| \('HTTP ' \+ res\.status \+ ' ' \+ res\.statusText\)\)\)/);
    assert.match(
      SOURCE,
      /\.then\(async res => \{[\s\S]*if \(res\.ok\) return res;[\s\S]*\}\)\.catch\(handleFailure\)/,
      'event=live_browser.http_error_contract actor=browser operation=accept_discard_ack risk=http_500_clears_local_state_without_durable_receipt expected=non-ok response handled before then-success actual=missing',
    );
    assert.match(SOURCE, /sendEvent\(acceptPayload, \{ throwOnError: true \}\)/);
    assert.match(SOURCE, /sendEvent\(\{ type: 'discard', id: currentSessionId \}, \{ throwOnError: true \}\)/);
  });

  it('releases the foreground picker after deterministic accept while carbonize finishes', () => {
    assert.match(
      SOURCE,
      /let pendingAcceptedSession = null;/,
      'accept flow should keep pending completion state after the browser sends the accept intent',
    );
    assert.match(
      SOURCE,
      /case 'complete':\s*case 'accept':[\s\S]{0,400}?if \(maybeCompleteAcceptedSession\(msg\)\) break;/,
      'final accepted DOM cleanup should be driven by explicit complete or harness accept replies',
    );
    assert.match(
      SOURCE,
      /case 'error':\s*if \(pendingAcceptedSession\?\.id && msg\.id === pendingAcceptedSession\.id\) \{[\s\S]{0,80}?pendingAcceptedSession = null;[\s\S]{0,80}?setLiveState\('CYCLING'\);[\s\S]{0,80}?updateBarContent\('cycling'\);[\s\S]{0,160}?break;/,
      'an SSE error for a queued accept should invalidate pending accept state and keep variants retryable',
    );
    assert.equal(
      SOURCE.match(/function cssIdent\(value\)/g)?.length || 0,
      1,
      'accepted DOM cleanup should reuse the existing cssIdent helper instead of shadowing it',
    );
    const agentDoneStart = SOURCE.indexOf("case 'agent_done':");
    const errorCaseStart = SOURCE.indexOf("case 'error':", agentDoneStart);
    const agentDoneSource = SOURCE.slice(agentDoneStart, errorCaseStart);
    assert.match(agentDoneSource, /must not hold the foreground picker hostage/);
    assert.match(agentDoneSource, /maybeCompleteAcceptedSession\(msg\)/);
    assert.match(
      SOURCE,
      /function handleGo\(\)[\s\S]{0,900}?pendingAcceptedSession = null;[\s\S]{0,400}?awaitingAcceptResult = null;[\s\S]{0,120}?currentSessionId = id8\(\);/,
      'starting a new generation should clear any stale accepted-session sentinel (and the awaited accept-result marker, #384) first',
    );
    const handleAcceptStart = SOURCE.indexOf('function handleAccept()');
    const maybeCompleteStart = SOURCE.indexOf('function maybeCompleteAcceptedSession', handleAcceptStart);
    const handleAcceptSource = SOURCE.slice(handleAcceptStart, maybeCompleteStart);
    assert.match(
      handleAcceptSource,
      /sendEvent\(acceptPayload, \{ throwOnError: true \}\)[\s\S]*?markSessionHandled\(\);[\s\S]*?setLiveState\('CONFIRMED'\);[\s\S]*?scheduleAcceptCleanup\(pending\);/,
      'durable accept intent should release the foreground picker before background source cleanup completes',
    );
    assert.match(
      SOURCE,
      /function scheduleAcceptCleanup\(accepted\)[\s\S]*?queueMicrotask\(function\(\) \{[\s\S]*?findVariantsWrapper\(accepted\.id\)[\s\S]*?hasFrameworkHmrOwnership\(wrapper\)[\s\S]*?commitAcceptedVariantToDom\(wrapper, accepted\);[\s\S]*?cleanupAcceptedSession\(\);[\s\S]*?setTimeout\(function\(\) \{[\s\S]*?ensureAcceptedDomClean\(accepted, recoveryRevision\);[\s\S]*?\}, 1200\);/,
      'foreground cleanup should be immediate and commit a non-HMR wrapper before the variant-state stylesheet goes, while the HMR and late-wrapper fallback stays deferred',
    );
    assert.match(
      SOURCE,
      /function ensureAcceptedDomClean\(pending, recoveryRevision\)[\s\S]*?acceptedDomAlreadyClean\(pending\)[\s\S]*?findAcceptedRuntimeWrappers\(sessionId\)[\s\S]*?for \(const wrapper of wrappers\)[\s\S]*?commitAcceptedVariantToDom\(wrapper, pending\);[\s\S]*?acceptedDomAlreadyClean\(pending\)/,
      'post-cleanup fallback should commit the accepted variant instead of preserving live runtime wrappers',
    );
    assert.match(
      SOURCE,
      /function acceptedDomAlreadyClean\(pending\)[\s\S]*?matches\.length > 0[\s\S]*?matches\.every[\s\S]*?data-impeccable-carbonize/,
      'accepted DOM should not be considered clean while any matching root is still inside a carbonize wrapper',
    );
    assert.match(
      SOURCE,
      /function findAcceptedRuntimeWrappers\(sessionId\)[\s\S]*?querySelectorAll\('\[data-impeccable-variants=[\s\S]*?querySelectorAll\('\[data-impeccable-carbonize=/,
      'post-cleanup fallback should remove every stale variants/carbonize wrapper left by React HMR after accept',
    );
    assert.match(
      SOURCE,
      /function commitAcceptedVariantToDom\(wrapper, pending\)[\s\S]*?style\[data-impeccable-css\][\s\S]*?setAttribute\('data-impeccable-accepted', pending\.id\)[\s\S]*?style\.display = 'contents'[\s\S]*?variantParamDecls\(pending\.paramValues\)[\s\S]*?\n    wrapper\.remove\(\);/,
      'the commit should keep the scoped style and a display: contents shell with the tuned params, and always remove the wrapper, even when the accepted variant node is missing',
    );
    assert.match(
      SOURCE,
      /function maybeCompleteAcceptedSession\(msg\)[\s\S]{0,260}?if \(currentSessionId && currentSessionId !== pending\.id\) \{[\s\S]{0,80}?pendingAcceptedSession = null;[\s\S]{0,80}?return false;/,
      'stale accepted completions should not clean up a newer active browser session',
    );
    assert.match(
      SOURCE,
      /function reloadAfterMissingAcceptedDom\(pending, recoveryRevision\)[\s\S]*?location\.reload\(\);/,
      'missing accepted DOM after clean source should recover by reloading the clean page',
    );
    assert.match(
      SOURCE,
      /restoreAcceptedDomFromSnapshot\(pending, recoveryRevision\)[\s\S]*?function restoreAcceptedDomFromSnapshot\(pending, recoveryRevision\)[\s\S]*?reloadAfterMissingAcceptedDom\(pending, recoveryRevision\)/,
      'snapshot restoration must carry the originating recovery revision into its reload fallback',
    );
    assert.match(
      SOURCE,
      /function ensureAcceptedDomClean\(pending, recoveryRevision\) \{[\s\S]{0,250}?deferredRecoverySuperseded\(pending\?\.id, recoveryRevision\)[\s\S]*?setTimeout\(function\(\) \{[\s\S]{0,180}?deferredRecoverySuperseded\(pending\?\.id, recoveryRevision\)[\s\S]{0,180}?location\.reload\(\);/,
      'accepted-session cleanup and its reload fallback must yield to a newer Live session',
    );
  });

  it('moves every spelling of a variant selector to the accepted session scope (#1310)', () => {
    const body = SOURCE.match(/function scopeAcceptedCss\([\s\S]*?\n  \}/)?.[0];
    assert.ok(body);
    const scopeAcceptedCss = new Function(`${body}\nreturn scopeAcceptedCss;`)();
    const pending = { id: 's1', variant: '3' };
    for (const spelling of [
      '[data-impeccable-variant="3"]',
      '[data-impeccable-variant = "3"]',
      "[ data-impeccable-variant='3' ]",
      '[data-impeccable-variant=3]',
      '[data-impeccable-variant="3" i]',
    ]) {
      assert.equal(scopeAcceptedCss(`@scope (${spelling}) {}`, pending), '@scope ([data-impeccable-accepted="s1"]) {}', spelling);
    }
    assert.equal(
      scopeAcceptedCss('[data-impeccable-variant = "2"] > h1 {}', pending),
      '[data-impeccable-accepted="s1:2"] > h1 {}',
      'rules for the other variants must match nothing',
    );
  });

  it('never runs accept or discard structural fallbacks inside framework-owned HMR DOM', () => {
    assert.match(
      SOURCE,
      /if \(hasFrameworkHmrOwnership\(wrappers\[0\] \|\| pending\?\.parentElement\)\) \{[\s\S]{0,500}?acceptedDomAlreadyClean\(pending\)[\s\S]{0,80}?location\.reload\(\);[\s\S]{0,80}?return;[\s\S]{0,120}?if \(wrappers\.length === 0\)/,
      'accept cleanup must use a reload grace fallback before any framework-owned structural mutation',
    );
    assert.match(
      SOURCE,
      /if \(hasFrameworkHmrOwnership\(lateWrapper\)\) \{[\s\S]{0,1100}?location\.reload\(\);[\s\S]{0,100}?return;[\s\S]{0,150}?releaseDiscardedStaticWrappers\(cleanupSessionId, lateWrappers\)/,
      'discard cleanup must use a reload grace fallback before replacing a framework-owned wrapper',
    );
    assert.match(
      SOURCE,
      /function releaseDiscardedStaticWrapper\(wrapper\)[\s\S]{0,400}?replaceChild\(content, wrapper\)/,
      'only the static-wrapper release helper may structurally restore discarded DOM',
    );
    assert.match(
      SOURCE,
      /if \(hasFrameworkHmrOwnership\(lateWrapper\)\) \{[\s\S]{0,900}?removeDiscardStateStylesheet\(cleanupSessionId\);[\s\S]{0,250}?location\.reload\(\);/,
      'discard must keep its original-visibility stylesheet until the HMR grace window ends',
    );
    assert.match(
      SOURCE,
      /const recoverySuperseded = deferredRecoverySuperseded\(cleanupSessionId, cleanupRevision\);[\s\S]{0,700}?if \(recoverySuperseded\) \{[\s\S]{0,250}?watchForDiscardedFrameworkWrapperRemoval\(cleanupSessionId\)[\s\S]{0,150}?releaseDiscardedStaticWrappers\(cleanupSessionId, lateWrappers\)[\s\S]{0,80}?return;/,
      'discard cleanup and its reload grace callback must yield to a newer Live session',
    );
    assert.match(
      SOURCE,
      /function discardStateStyleId\(sessionId\)[\s\S]{0,100}?DISCARD_STATE_STYLE_ID \+ '-' \+ sessionId[\s\S]{0,400}?getElementById\(discardStateStyleId\(sessionId\)\)/,
      'concurrent discard sessions must retain independent visibility stylesheets',
    );
    assert.match(
      SOURCE,
      /function removeDiscardStateStylesheet\(sessionId\)[\s\S]{0,100}?if \(!sessionId\) return;[\s\S]{0,100}?getElementById\(discardStateStyleId\(sessionId\)\)\?\.remove\(\);/,
      'an older discard callback must remove only its own session stylesheet',
    );
    assert.match(
      SOURCE,
      /setTimeout\(function\(\) \{[\s\S]{0,300}?const staleWrappers = discardedWrappers\(cleanupSessionId\);[\s\S]{0,250}?deferredRecoverySuperseded\(cleanupSessionId, cleanupRevision\)[\s\S]{0,250}?watchForDiscardedFrameworkWrapperRemoval\(cleanupSessionId\)[\s\S]{0,100}?return;[\s\S]{0,100}?removeDiscardStateStylesheet\(cleanupSessionId\);[\s\S]{0,250}?location\.reload\(\);/,
      'framework discard recovery may observe safe HMR cleanup but must not reload replacement work',
    );
    assert.match(
      SOURCE,
      /const discardedFrameworkWrapperWatchers = new Map\(\);[\s\S]*?function watchForDiscardedFrameworkWrapperRemoval\(sessionId\)[\s\S]{0,1500}?const replacementActive = !!currentSessionId[\s\S]{0,180}?state !== 'IDLE' && state !== 'PICKING'[\s\S]{0,300}?setTimeout\(resolveStillMounted, 12000\)[\s\S]{0,300}?location\.reload\(\);/,
      'discard recovery must keep observing during replacement work and reload stale framework DOM once Live is idle',
    );
  });

  it('recovers a handled variant or carbonize wrapper after HMR cancels the original cleanup timer', () => {
    const start = SOURCE.indexOf('function scheduleHandledRuntimeWrapperReload(wrapper,');
    const end = SOURCE.indexOf('\n  function resumeSession(', start);
    const recovery = SOURCE.slice(start, end);
    assert.match(recovery, /impeccableCarbonize/);
    assert.match(recovery, /sessionStorage\.getItem\(handledWrapperReloadKey\(sessionId\)\)/);
    assert.match(recovery, /sessionStorage\.setItem\(handledWrapperReloadKey\(sessionId\), String\(reloadAttempts \+ 1\)\)/);
    assert.match(recovery, /if \(reloadAttempts >= 2\) return true;/);
    assert.match(recovery, /handledRuntimeWrapperReloadSessions\.has\(sessionId\)/);
    assert.match(recovery, /handledRuntimeWrapperReloadSessions\.add\(sessionId\)/);
    assert.match(
      recovery,
      /deferredRecoverySuperseded\(sessionId, recoveryRevision\)[\s\S]*?return true;[\s\S]*?setTimeout\(function\(\) \{[\s\S]{0,180}?deferredRecoverySuperseded\(sessionId, recoveryRevision\)[\s\S]{0,220}?handledRuntimeWrapperReloadSessions\.delete\(sessionId\);[\s\S]{0,80}?return;/,
      'handled-wrapper recovery must never reload a newer Live session',
    );
    assert.match(
      SOURCE,
      /const handledRuntimeWrapperReloadSessions = new Set\(\);[\s\S]*?function handledWrapperReloadKey\(sessionId\)[\s\S]{0,100}?HANDLED_WRAPPER_RELOAD_KEY \+ ':' \+ sessionId/,
      'overlapping handled sessions must have independent timers and retry budgets',
    );
    assert.match(recovery, /\[data-impeccable-variants=.+\[data-impeccable-carbonize=/s);
    assert.match(recovery, /if \(staleWrapper\) location\.reload\(\);/);
    assert.match(
      SOURCE,
      /function resumeSession\(recoveryRevision = liveInteractionRevision, opts = \{\}\)[\s\S]{0,700}?\[data-impeccable-carbonize\][\s\S]{0,180}?scheduleHandledRuntimeWrapperReload\(runtimeWrapper, recoveryRevision\)/,
      'resume must inspect handled carbonize wrappers before clearing handled state',
    );
    assert.match(
      SOURCE,
      /function restoreSessionSupersedingHandledWrapper\(runtimeWrapper\)[\s\S]{0,900}?saved\.id === handledSessionId[\s\S]{0,300}?restoreSessionWithoutWrapper\('browser_resumed_over_handled_wrapper'\)/,
      'handled-wrapper recovery must recognize a different durable session as newer work',
    );
    assert.match(
      SOURCE,
      /function isUsableInjectionAnchor\(el\)[\s\S]{0,250}?closest\?\.\('\[data-impeccable-variants\],\[data-impeccable-carbonize\]'\)/,
      'a newer restored session must wait for a real page anchor outside stale handled wrappers',
    );
    const resumeStart = SOURCE.indexOf('function resumeSession(');
    const resumeEnd = SOURCE.indexOf('\n  //', resumeStart);
    const resume = SOURCE.slice(resumeStart, resumeEnd);
    assert.ok(
      resume.indexOf('restoreSessionSupersedingHandledWrapper(runtimeWrapper)')
        < resume.indexOf('scheduleHandledRuntimeWrapperReload(runtimeWrapper, recoveryRevision)'),
      'a newer durable session must restore before a stale handled wrapper can schedule another reload',
    );
    assert.doesNotMatch(
      resume,
      /clearHandled\(\);/,
      'bounded handled state must survive arbitrarily late wrapper hydration and later reloads',
    );
    assert.match(
      resume,
      /browser_resumed_svelte_orphan_wrapper[\s\S]{0,150}?clearHandled\(sessionId\);/,
      'orphan cleanup must clear only its own handled id',
    );
    assert.match(
      SOURCE,
      /if \(!accepted\?\.isSvelteComponent\) \{[\s\S]{0,100}?watchForHandledRuntimeWrapper\(accepted\?\.id, recoveryRevision\);/,
      'accept cleanup should watch for a carbonize wrapper mounted by a delayed framework refresh',
    );
    assert.match(
      recovery,
      /function watchForHandledRuntimeWrapper\(sessionId, recoveryRevision = liveInteractionRevision\)[\s\S]*?handledRuntimeWrapperWatchers\.get\(sessionId\)[\s\S]*?observer\.observe\(document\.body, \{ childList: true, subtree: true \}\)[\s\S]*?handledRuntimeWrapperWatchers\.set\(sessionId, \{ observer, timer \}\);/,
      'late handled-wrapper recovery should remain bounded while covering slow HMR updates',
    );
    assert.match(
      SOURCE,
      /const handledRuntimeWrapperWatchers = new Map\(\);[\s\S]*?handledRuntimeWrapperWatchers\.delete\(sessionId\);/,
      'overlapping handled-wrapper scouts must retain independent observer state per session',
    );
  });

  it('keeps watching for a framework wrapper when session restore wins the hydration race', () => {
    assert.match(
      SOURCE,
      /const resumed = resumeSession\(\);[\s\S]{0,1200}?if \(!resumed \|\| !document\.querySelector\('\[data-impeccable-variants\],\[data-impeccable-carbonize\]'\)\) \{[\s\S]{0,500}?const scout = new MutationObserver/,
      'restoring durable session state before hydration must still install the deferred-wrapper scout',
    );
    assert.match(
      SOURCE,
      /const deferredResumeRevision = liveInteractionRevision;[\s\S]{0,350}?const scout = new MutationObserver[\s\S]{0,400}?resumeSession\(deferredResumeRevision, \{ reason: 'browser_resumed_deferred_wrapper' \}\)/,
      'the deferred-wrapper scout must retain its originating interaction revision and name itself in the journal',
    );
  });

  it('finishes the cycling transition when the resume is the arrival (#719)', () => {
    // The server's generation preflight runs live-wrap with
    // --defer-source-write, so the wrapper and every variant reach the DOM in
    // one HMR batch. The deferred-wrapper scout is constructed at init, the
    // variant MutationObserver at Go, and observer callbacks run in
    // construction order, so on that batch the scout resumes first and
    // resumeSession IS the transition into CYCLING. It has to finish the same
    // transition the observer would have: leaving the generating shader up
    // paints a frozen capture of the original over a DOM that already holds
    // the variants, which is the stuck loader from issue #719.
    const resumeStart = SOURCE.indexOf('function resumeSession(');
    const resumeEnd = SOURCE.indexOf('\n  //', resumeStart);
    const resume = SOURCE.slice(resumeStart, resumeEnd);
    assert.match(
      resume,
      /if \(state === 'CYCLING'\) \{[\s\S]{0,200}?hideShaderOverlay\(\);/,
      'a resume into CYCLING must take the generating shader down',
    );
    assert.match(
      resume,
      /if \(state === 'CYCLING'\) \{[\s\S]{0,700}?refreshParamsPanel\(\);/,
      'a resume into CYCLING must still rebuild the params panel',
    );
    // Only variants_progress|variants_ready count as publication progress, so
    // a resume that already holds every variant has to report one of them or
    // the server never learns the generation was published.
    assert.match(
      resume,
      /queueCheckpoint\(resumeReason\);[\s\S]{0,500}?sendCheckpoint\('variants_ready'\)/,
      'a complete resume must report variants_ready, not only browser_resumed',
    );
  });

  it('unwinds every wrapper a discard hid, not just the first (#719)', () => {
    // Bugbot on #720: the non-restoreOriginal discard hides every matching
    // wrapper, so the delayed fallback has to release the same set. Releasing
    // the first match left the other mapped items at display:none with their
    // original content never restored, on exactly the static and missed-HMR
    // flows the fallback exists for. The e2e fixtures cannot cover this:
    // hasFrameworkHmrOwnership is true for every React, Vue, and Svelte
    // fixture, so they all take the watcher path instead.
    const cleanupAt = SOURCE.indexOf('function cleanup(options)');
    assert.ok(cleanupAt > 0, 'cleanup must exist');
    const cleanup = SOURCE.slice(cleanupAt, SOURCE.indexOf('\n  //', cleanupAt));

    assert.match(
      cleanup,
      /const discardWrappers = discardedWrappers\(cleanupSessionId\);[\s\S]{0,260}?for \(const discardWrapper of discardWrappers\) discardWrapper\.style\.display = 'none';/,
      'the hide must cover every wrapper for the session',
    );
    assert.match(
      cleanup,
      /const lateWrappers = discardedWrappers\(cleanupSessionId\);[\s\S]{0,120}?if \(lateWrappers\.length === 0\)/,
      'the fallback must look at the same set the hide covered',
    );
    assert.doesNotMatch(
      cleanup,
      /releaseDiscardedStaticWrapper\(/,
      'cleanup must go through the plural release so every hidden wrapper is unwound',
    );
    for (const call of [...cleanup.matchAll(/releaseDiscardedStaticWrappers\([^)]*\)/g)].map((m) => m[0])) {
      assert.match(call, /lateWrappers/, `${call} must release the captured set`);
    }
    assert.ok(
      [...cleanup.matchAll(/releaseDiscardedStaticWrappers\(/g)].length === 2,
      'both the superseded and the plain static branch must release',
    );

    const pluralAt = SOURCE.indexOf('function releaseDiscardedStaticWrappers(sessionId, wrappers)');
    assert.ok(pluralAt > 0, 'releaseDiscardedStaticWrappers must exist');
    const plural = SOURCE.slice(pluralAt, SOURCE.indexOf('\n  }', pluralAt));
    assert.match(plural, /removeDiscardStateStylesheet\(sessionId\);/, 'the stylesheet comes down once');
    assert.match(
      plural,
      /for \(const wrapper of set\) releaseDiscardedStaticWrapper\(wrapper\);/,
      'every wrapper in the set is released',
    );

    // Intent of main's original guard, kept: discard must not blank the
    // original, and must not animate stale chrome while waiting for HMR.
    assert.match(
      cleanup,
      /if \(restoreOriginal\) showOriginalDuringDiscard\(cleanupSessionId\);/,
      'only non-discard cleanup may blank the wrapper while waiting for HMR',
    );
  });

  it('never leaves a shader behind when the teardown races its construction (#719)', () => {
    // showShaderOverlay appends its canvas, then awaits createImageBitmap and
    // the GL setup before it publishes shaderState. A teardown inside that
    // window found shaderState null, returned, and then watched the
    // construction publish itself over a session that had already reached
    // CYCLING, with no teardown left to run. On a slow runner that is the
    // generating loader frozen over a page that already cycles.
    const hideStart = SOURCE.indexOf('function hideShaderOverlay()');
    const hide = SOURCE.slice(hideStart, SOURCE.indexOf('\n  function ', hideStart + 10));
    assert.match(
      hide,
      /shaderEpoch \+= 1;[\s\S]{0,120}?if \(!shaderState\) \{/,
      'the epoch must be bumped before the no-state early return, or an in-flight construction never hears about the teardown',
    );
    assert.match(hide, /removeStrayShaderNode\(\);/, 'a teardown must also drop a shader node no state owns');

    const showStart = SOURCE.indexOf('async function showShaderOverlay(');
    const show = SOURCE.slice(showStart, SOURCE.indexOf('\n  async function handleAccept', showStart));
    assert.match(show, /const epoch = shaderEpoch;/, 'the construction must pin the epoch it owns');
    assert.match(
      show,
      /const abandoned = \(node, gl\) => \{[\s\S]{0,80}?if \(epoch === shaderEpoch\) return false;[\s\S]{0,200}?return true;/,
      'abandoning must remove the canvas and release the GL context',
    );
    assert.match(
      show,
      /if \(abandoned\(canvas, gl\)\) return;\n    shaderState = \{ canvas, gl, program, texture,/,
      'the publish must be guarded by the epoch it pinned',
    );
    const awaitIdx = show.indexOf('await createImageBitmap(blob)');
    assert.ok(awaitIdx > 0, 'createImageBitmap is the await this guards');
    assert.ok(
      show.indexOf('if (abandoned(canvas, gl))', awaitIdx) > awaitIdx,
      'the bitmap await must be followed by an abandonment check',
    );
    for (const call of ['showShaderBitmapFallback(canvas, blob);']) {
      let at = show.indexOf(call);
      assert.ok(at > 0, call);
      while (at > 0) {
        const before = show.slice(Math.max(0, at - 220), at);
        assert.match(before, /abandoned\(canvas, (?:gl|null)\)/, 'every fallback publish must be epoch guarded');
        at = show.indexOf(call, at + 1);
      }
    }
  });

  it('lowers the shader on every route that sets CYCLING (#719)', () => {
    // resumeSession reaches CYCLING through setLiveState(resumedState), which
    // its own block covers; every literal site has to lower the loader too.
    const sites = [...SOURCE.matchAll(/setLiveState\('CYCLING'\);/g)].map((m) => m.index);
    assert.ok(sites.length >= 8, `expected the known CYCLING sites, saw ${sites.length}`);
    for (const at of sites) {
      const after = SOURCE.slice(at, at + 260);
      assert.match(
        after,
        /hideShaderOverlay\(\);/,
        `a setLiveState('CYCLING') at offset ${at} does not lower the generating shader`,
      );
    }
  });

  it('prefers the wrapper that actually holds variants over the first match (#719)', () => {
    // A target inside a `.map()` renders one wrapper per item, and an agent
    // that relocates the wrapper out of the shared primitive live-wrap
    // scaffolded leaves an empty one behind. First match can then pin a
    // scaffold with no variants and strand the session at 0/N.
    const start = SOURCE.indexOf('function pickPopulatedVariantsWrapper(selector)');
    assert.ok(start > 0, 'pickPopulatedVariantsWrapper must exist');
    const helper = SOURCE.slice(start, SOURCE.indexOf('\n  function startVariantObserver(', start));
    assert.match(helper, /if \(matches\.length < 2\) return matches\[0\] \|\| null;/);
    assert.match(
      helper,
      /candidate\.querySelector\('\[data-impeccable-variant\]:not\(\[data-impeccable-variant="original"\]\)'\)[\s\S]{0,80}?return candidate;/,
      'the preferred wrapper is the one holding non-original variants',
    );
    assert.match(helper, /return matches\[0\];/, 'with no populated wrapper the old first match still wins');
    assert.match(
      helper,
      /function findVariantsWrapper\(sessionId\) \{\n    if \(!sessionId\) return null;/,
      'a missing id must not silently widen the lookup to any session',
    );
    assert.match(
      helper,
      /function findAnyVariantsWrapper\(\) \{[\s\S]{0,120}?'\[data-impeccable-variants\]'/,
      'the resume paths that have no id yet need their own entry point',
    );
  });

  it('routes every active-session wrapper lookup through the resolver (#719)', () => {
    // Bugbot on #720: findVariantsWrapper alone is not enough while the bar
    // anchor, the visible-variant element, the params count, and accept still
    // take the first match, because in the relocated-wrapper case Tune never
    // binds and the bar keeps anchoring to the empty scaffold.
    for (const fn of [
      'function resolveBarAnchor()',
      'function isInsertGeneratingSession()',
      'function ensureInsertPlaceholder()',
      'function mountedParameterCount()',
      'function readVisibleVariantFromDOM(sessionId)',
      'function snapshotAcceptedVariantDom(sessionId, variantId)',
      'function commitAcceptedVariantToDom(wrapper, pending)',
    ]) {
      const at = SOURCE.indexOf(fn);
      assert.ok(at > 0, `${fn} should exist`);
      const body = SOURCE.slice(at, SOURCE.indexOf('\n  }', at));
      assert.doesNotMatch(
        body,
        /document\.querySelector\('\[data-impeccable-variants="'/,
        `${fn} must resolve the session wrapper through findVariantsWrapper`,
      );
    }

    // Anything still taking a raw first match is a deliberate existence check
    // or a cleanup sweep. Pinning the exact set means a new raw lookup has to
    // justify itself here rather than quietly reintroducing the bug.
    const rawSites = [...SOURCE.matchAll(
      /(?:const (\w+) = (?:!!)?|(if) \()[^\n]{0,40}?document\.querySelector\('\[data-impeccable-variants="' \+ [\w.?]+ \+ '"\]'\)/g,
    )].map((m) => m[1] || m[2]);
    assert.deepEqual(
      [...rawSites].sort(),
      [
        // existence only, inside the variant-anchor retry observer
        'wrapperLanded',
        // svelte component republish: an identity check next to
        // svelteComponentSession, and a component wrapper holds no variants
        'existingWrapper',
        // orphan removal in abortSvelteComponentInjection
        'orphan',
        // orphan removal in resetSvelteComponentSession
        'orphan',
        // pendingAcceptedSession existence guard
        'if',
      ].sort(),
      'a new raw [data-impeccable-variants=...] first-match lookup appeared; route it through findVariantsWrapper, or add it here with the reason it may take the first match',
    );
    assert.equal(
      rawSites.length,
      SOURCE.split(`document.querySelector('[data-impeccable-variants="'`).length - 1,
      'every raw session-wrapper lookup must be shaped so this guard can see it',
    );
  });

  it('invalidates nullable deferred recovery as soon as a replacement edit starts configuring', () => {
    assert.match(
      SOURCE,
      /function beginNewLiveConfiguration\(\) \{[\s\S]{0,100}?liveInteractionRevision \+= 1;[\s\S]{0,80}?setLiveState\('CONFIGURING'\);/,
    );
    assert.equal(
      SOURCE.match(/beginNewLiveConfiguration\(\);/g)?.length || 0,
      4,
      'mouse replace, mouse insert, keyboard configuration, and the agent-target entry must all supersede older recovery timers',
    );
    assert.match(
      SOURCE,
      /function deferredRecoverySuperseded\(sessionId, recoveryRevision\) \{[\s\S]{0,160}?liveInteractionRevision !== recoveryRevision[\s\S]{0,100}?currentSessionId !== sessionId/,
      'recovery must be fenced before a replacement configuration has a non-null session id',
    );
    assert.match(
      SOURCE,
      /function scheduleAcceptCleanup\(accepted\) \{[\s\S]{0,100}?const recoveryRevision = liveInteractionRevision;[\s\S]*?watchForHandledRuntimeWrapper\(accepted\?\.id, recoveryRevision\)/,
      'accept and handled-wrapper recovery must share the originating interaction revision',
    );
  });

  it('settles the Tune knob state when the agent is done, even across a reload', () => {
    // A generation with no knobs (the generate lane's default) left the Tune
    // chip spinning: the done reply never completed the parameter phase when
    // the variants had already mounted, and a reload restored the pending
    // state from the cache with nothing left to complete it.
    const doneCase = SOURCE.match(/case 'done':[\s\S]*?case 'complete':/)?.[0] || '';
    assert.match(
      doneCase,
      /if \(arrivedVariants >= expectedVariants && expectedVariants > 0\) \{[\s\S]*?completeParameterGenerationIfReady\(\);\s*break;/,
      'the done reply completes the parameter phase once every variant is mounted',
    );
    assert.match(
      SOURCE,
      /const resumedState = arrivedVariants > 0 \? 'CYCLING' : 'GENERATING';[\s\S]{0,600}?settleParameterStateFromHelper\(sessionId\);/,
      'a resume with a pending Tune state asks the helper whether the generation already finished',
    );
    assert.match(
      SOURCE,
      /function settleParameterStateFromHelper\(sessionId\) \{[\s\S]{0,900}?session\.generationCompletedAt \|\| session\.generationPhase === 'completed'\) completeParameterGenerationIfReady\(\);/,
      'the helper\'s session record is what settles it',
    );
  });

  it('shows the pending Tune chip for a lane session exactly as for any other', () => {
    // A Go the generate verb fired plans and declares knobs like a user's Go,
    // so the chip that spins between the variants mounting and the done
    // reply is gated on the parameter state and nothing else.
    assert.equal((SOURCE.match(/parameterGenerationState = 'pending';\s*sessionOrigin = agentTargetForGo \? 'agent' : null;/g) || []).length, 2, 'every Go records who fired it');
    assert.match(
      SOURCE,
      /const paramsPending = !hasParams && \(parameterGenerationState === 'pending' \|\| parameterGenerationState === 'loading'\);/,
      'the pending chip is not gated on the origin',
    );
    assert.match(SOURCE, /origin: sessionOrigin \|\| undefined,/, 'the origin is saved with the session');
    assert.match(SOURCE, /sessionOrigin = saved\.origin === 'agent' \? 'agent' : null;/, 'and restored across a reload');
    assert.equal((SOURCE.match(/parameterGenerationState = 'idle';\s*sessionOrigin = null;/g) || []).length, 3, 'every session reset clears the origin');
  });

  it('shows no edit-copy badge on a selection the generate verb made', () => {
    // The lane never edits copy in the browser; the pencil badge (and its
    // "disabled while applying" tooltip) belongs to a user's own pick.
    assert.match(SOURCE, /function renderEditBadge\(mode\) \{\s*if \(editBadgeSuppressed \|\| sessionOrigin === 'agent'\) mode = 'hidden';/);
    assert.match(SOURCE, /showBar\('configure'\);\s*editBadgeSuppressed = true;\s*renderEditBadge\('hidden'\);/, 'the agent-target pick sets the suppression before its first render');
    assert.equal((SOURCE.match(/sessionOrigin = null;\s*editBadgeSuppressed = false;/g) || []).length, 3, 'every session reset clears it');
  });

  it('mounts the global bar hidden when the helper served the lane preference', () => {
    // The generate lane's helper says so in the script prelude, so the bar
    // is never drawn and then hidden (no entrance flash, no leftover); a
    // plain helper serves no such line and the bar mounts exactly as before.
    assert.match(SOURCE, /const barHiddenFromStart = window\.__IMPECCABLE_LIVE_BAR_HIDDEN__ === true;/);
    assert.match(SOURCE, /display: barHiddenFromStart \? 'none' : 'flex', alignItems: 'stretch',/);
    assert.match(SOURCE, /if \(barHiddenFromStart\) \{\s*liveBarHiddenByHelper = true;\s*globalBarEl\.dataset\.liveBarDisplay = 'flex';\s*\}/);
  });

  it('re-claims busy-declined agent targets only while the overlay can still serve them', () => {
    const teardownSource = SOURCE.match(/function teardown\(\) \{[\s\S]*?\n  \}/)?.[0] || '';
    const clearAt = teardownSource.indexOf('busyDeclinedTargets.clear();');
    assert.ok(
      teardownSource.includes('agentTargetsSeen.clear();'),
      'teardown clears the target ledger, so a stale acting entry never refuses the next connection\'s targets',
    );
    const idleAt = teardownSource.indexOf("setLiveState('IDLE')");
    assert.ok(clearAt >= 0 && idleAt > clearAt, 'teardown must drop declined targets before its IDLE transition, or a dead overlay re-claims a lease');
    assert.match(
      SOURCE,
      /function hidePendingApplyDock\(\) \{\s*pendingApplyInFlight = false;\s*retryDeclinedAgentTargets\(\);/,
      'finishing a manual apply must withdraw this tab\'s busy report',
    );
    assert.match(
      SOURCE,
      /pendingApplyInFlight = loading === true;\s*if \(!pendingApplyInFlight\) retryDeclinedAgentTargets\(\);/,
      'clearing the apply flag must withdraw this tab\'s busy report',
    );
    const helper = SOURCE.match(/function claimAndActOnAgentTarget\(msg\) \{[\s\S]*?\n  \}/)?.[0] || '';
    assert.match(helper, /if \(agentTargetOverlayGone\(\)\) return;/, 'a gone overlay must not take a lease it cannot act on');
    assert.match(helper, /if \(!claim\.pending\) return;/, 'the server, not a timer, ends the rescue loop');
    assert.match(
      SOURCE,
      /\/events\?token=' \+ TOKEN \+ '&clientId=' \+ AGENT_TARGET_CLIENT_ID/,
      'the SSE connection must carry the overlay id, so a disconnect retires its roll-call word',
    );
    assert.match(
      SOURCE,
      /function handleAgentTarget\(msg\) \{[\s\S]{0,120}?if \(agentTargetTaken\(msg\.targetId\)\) return;/,
      'a replayed target this page took a lease on must not start a second claim, Go, or decline; any other replay is handled again',
    );
    assert.match(
      SOURCE,
      /function agentTargetTaken\(targetId\) \{[\s\S]{0,200}?status === 'acting' \|\| status === 'done';/,
      'a done target is still taken: a replay while its result is on the wire must not decline busy and hand the lease to a second Go',
    );
    assert.match(
      SOURCE,
      /function watchAgentTargetResolution\(msg, lastError\) \{\s*if \(agentTargetOverlayGone\(\) \|\| agentTargetTaken\(msg\.targetId\)\) return;/,
      'the late-mount watch stops once this page took the lease',
    );
    assert.match(
      SOURCE,
      /agentTargetForGo = \{ targetId: msg\.targetId, matchCount: resolved\.matchCount, action: msg\.action, count: msg\.count, element: candidate \};\s*handleGo\(\);\s*agentTargetForGo = null;/,
      'the target rides on the Go event it serves, so the helper resolves it even if this page dies before its result lands',
    );
    assert.match(
      SOURCE,
      /if \(agentTargetForGo\) \{[\s\S]{0,600}?basePayload\.agentTarget = \{\s*targetId: agentTargetForGo\.targetId,\s*clientId: AGENT_TARGET_CLIENT_ID,[\s\S]{0,300}?sessionId: currentSessionId/,
      'handleGo attaches the agent target with this page\'s client id and the session it minted, so the helper can tell a superseded Go from the serving one',
    );
    assert.match(
      SOURCE,
      /body\.error === 'agent_target_already_served' && msg\.type === 'generate'\s*&& msg\.id && msg\.id === currentSessionId\) \{\s*abandonSupersededGo\(msg\.id\);\s*return null;/,
      'a Go the helper refused as already served drops this page\'s local session instead of leaving it generating for nothing',
    );
    assert.match(
      SOURCE,
      /function postAgentTargetResult\(targetId, result\) \{[\s\S]{0,600}?JSON\.stringify\(\{ token: TOKEN, targetId, clientId: AGENT_TARGET_CLIENT_ID, \.\.\.result \}\)/,
      'a result post names this page, so the helper can refuse a bystander answering for the holder',
    );
    assert.match(
      SOURCE,
      /case 'connected':\s*applyLiveBarPreference\(msg\.hideLiveBar === true\);/,
      'every connection, including a reload or a second tab, takes the helper\'s word on the bar',
    );
    assert.match(
      SOURCE,
      /case 'live_bar':\s*applyLiveBarPreference\(msg\.hidden === true\);\s*break;/,
      'a helper-wide change reaches every connected tab at once',
    );
    assert.match(
      SOURCE,
      /hasProjectContext = !!msg\.hasProjectContext;[\s\S]{0,700}?if \(liveFirstRun && !liveBarHiddenByHelper\) \{[\s\S]{0,300}?\} else if \(!hasProjectContext && !liveBarHiddenByHelper && takeContextNotice\(\)\) showToast\(/,
      'the lane\'s quiet chrome also skips the "No PRODUCT.md" notice, which would send the user to init',
    );
    assert.match(
      SOURCE,
      /function takeContextNotice\(\) \{\s*if \(contextNoticeShown\) return false;\s*contextNoticeShown = true;\s*try \{\s*if \(localStorage\.getItem\(CONTEXT_NOTICE_KEY\)\) return false;\s*localStorage\.setItem\(CONTEXT_NOTICE_KEY, '1'\);/,
      'the "No PRODUCT.md" notice shows once per browser, and once per page when storage is blocked',
    );
    assert.match(
      SOURCE,
      /function enterPickingIfArmed\(\) \{\s*if \(state === 'IDLE' && \(pickActive \|\| insertActive\) && !liveBarHiddenByHelper\) setLiveState\('PICKING'\);/,
      'a Pick remembered from a visible session never captures clicks behind a hidden bar, where nothing can turn it off',
    );
    assert.ok(!/\(pickActive \|\| insertActive\)\) setLiveState\('PICKING'\)/.test(SOURCE), 'every resume into Pick goes through the hidden-bar guard');
    assert.match(
      SOURCE,
      /if \(liveBarHiddenByHelper && !wasHidden && state === 'PICKING'\) \{\s*clearInsertPicking\(\);\s*hideHighlight\(\);\s*setLiveState\('IDLE'\);/,
      'a bar hidden mid-Pick drops out of Pick at once',
    );
    assert.match(
      SOURCE,
      /return \{ pickActive: false, insertActive: false, firstRun: true \};/,
      'a browser with no stored prefs does not start Pick before it knows the bar is visible',
    );
    assert.match(
      SOURCE,
      /if \(liveFirstRun && !liveBarHiddenByHelper\) \{\s*liveFirstRun = false;\s*if \(!insertActive\) pickActive = true;\s*saveInteractionPrefs\(\);\s*updateGlobalBarState\(\);\s*showToast\('Click anything on the page to restyle it\.'/,
      'a visible first session turns Pick on and shows the hint once: the prefs are saved before it shows',
    );
    assert.match(
      SOURCE,
      /updateGlobalBarState\(\);\s*\/\/[^\n]*\n\s*\/\/[^\n]*\n\s*if \(liveBarHiddenByHelper\) setLiveBarHidden\(true\);/,
      'a bar built after the helper spoke still ends up hidden',
    );
    assert.ok(!/sessionStorage\.getItem\('impeccable-live:hide-bar/.test(SOURCE), 'no per-tab memory: the helper is the single source of truth');
    assert.match(
      SOURCE,
      /function setLiveBarHidden\(hidden\) \{[\s\S]{0,700}?if \(globalBarEl\.style\.display === 'none'\) \{\s*globalBarEl\.style\.display = globalBarEl\.dataset\.liveBarDisplay \|\| 'flex';/,
      'restoring puts the bar\'s own display value back and is a no-op on a bar that is not hidden, so a plain live session\'s connected frame changes nothing',
    );
    assert.ok(!/releaseHiddenLiveBar/.test(SOURCE), 'no session end brings the bar back: the accept and the bake that follows stay bar-free');
    const teardownBody = SOURCE.match(/function teardown\(\) \{[\s\S]*?\n  \}/)?.[0] || '';
    assert.match(teardownBody, /liveBarHiddenByHelper = false;/, 'only the helper stopping resets it');
    assert.match(
      SOURCE,
      /if \(claim\.granted\) \{ noteAgentTarget\(msg\.targetId, 'acting'\); actOnAgentTarget\(msg\); return; \}/,
      'a granted claim marks the target as acting before Go',
    );
    assert.match(
      SOURCE,
      /function agentTargetBusyReason\(exceptTargetId\) \{[\s\S]{0,500}?status === 'acting' && targetId !== exceptTargetId\) return 'agent_target_in_flight';/,
      'a tab acting on one target is busy for every other target, so two held requests can never both mint a session here',
    );
    assert.match(
      SOURCE,
      /function actOnAgentTarget\(msg\) \{[\s\S]{0,900}?if \(resolved\.error\) \{[\s\S]{0,400}?reportAgentTargetUnresolvable\(msg, resolved\.error\);/,
      'a miss after a granted claim declines (handing the lease back) instead of ending the request for every tab',
    );
    // A page that cannot resolve the target never claims it: a first-wins
    // claim would otherwise let the wrong page answer no_match for a target
    // another page has.
    assert.match(
      SOURCE,
      /function handleAgentTarget\(msg\) \{[\s\S]{0,700}?if \(declineAgentTargetUnresolvable\(msg\)\) return;/,
      'the first claim resolves the selector on this page first',
    );
    assert.match(
      SOURCE,
      /function claimAndActOnAgentTarget\(msg\) \{[\s\S]{0,300}?if \(declineAgentTargetUnresolvable\(msg\)\) return;/,
      'the re-claim resolves the selector on this page first',
    );
    assert.match(
      SOURCE,
      /function declineAgentTargetUnresolvable\(msg\) \{[\s\S]{0,200}?resolveAgentTargetElement\(msg\)[\s\S]{0,120}?reportAgentTargetUnresolvable\(msg, probe\.error\)/,
      'a failed resolution is reported at once so the roll call can proceed on the other overlays\' words',
    );
    assert.match(
      SOURCE,
      /function reportAgentTargetUnresolvable\(msg, error\) \{[\s\S]{0,300}?reason: 'no_match', result: error[\s\S]{0,120}?if \(!answer\.pending\) return;[\s\S]{0,120}?watchAgentTargetResolution\(msg, error\)/,
      'the page reports the miss and keeps watching while the server says the request is pending',
    );
    assert.match(
      SOURCE,
      /function watchAgentTargetResolution\(msg, lastError\) \{[\s\S]{0,400}?if \(!probe\.error\) \{ claimAndActOnAgentTarget\(msg\); return; \}[\s\S]{0,300}?reportAgentTargetUnresolvable\(msg, probe\.error \|\| lastError\)/,
      'a late mount turns into a claim; otherwise the page re-reports and the server ends the watch',
    );
    // The per-origin session cache must not let a tab on another page of
    // the app resume this page's session (it would sit in GENERATING for a
    // wrapper it never renders, and decline every later agent target).
    assert.match(
      SOURCE,
      /function restoreSessionWithoutWrapper\(reason, activeSessions\) \{[\s\S]{0,600}?const cached = cachedRaw\?\.id && !pageMatchesCurrent\(cachedRaw\.pageUrl\) \? null : cachedRaw;/,
      'a cached session is resumed only by the page that saved it',
    );
    assert.match(helper, /setTimeout\(\(\) => claimAndActOnAgentTarget\(msg\), AGENT_TARGET_RESCUE_RETRY_MS\);/, 'a denied claim on a live request retries until the lease lapses');
    assert.match(
      SOURCE,
      /scrollAgentTargetIntoView\(el, \(\) => \{[\s\S]{0,300}?if \(agentTargetOverlayGone\(\)\) return;[\s\S]{0,400}?claimAgentTarget\(msg\.targetId, \{ eligible: true \}\)/,
      'a tab torn down during the scroll settle must not renew its lease',
    );
    assert.equal(
      (SOURCE.match(/claimAndActOnAgentTarget\(msg\)/g) || []).length,
      5,
      'the first claim, the busy-to-idle re-claim, and the resolution watch must share the rescue path (definition, three call sites, the retry)',
    );
  });

  it('runs at most one scroll-tracking loop however often tracking starts (#1002)', () => {
    const start = SOURCE.match(/function startScrollTracking\(\) \{[\s\S]*?\n  \}/)?.[0];
    const stop = SOURCE.match(/function stopScrollTracking\(\) \{[\s\S]*?\n  \}/)?.[0];
    assert.ok(start && stop);
    const pending = new Map();
    let next = 0;
    const context = {
      scrollRaf: null, state: 'IDLE', annotActive: false, shaderState: null,
      requestAnimationFrame: (fn) => { pending.set(++next, fn); return next; },
      cancelAnimationFrame: (id) => { pending.delete(id); },
    };
    runInNewContext(`${stop}\n${start}\nstartScrollTracking();\nstartScrollTracking();`, context);
    assert.equal(pending.size, 1, 'the second start replaces the first loop');
    const [[, tick]] = pending;
    pending.clear();
    tick();
    assert.equal(pending.size, 1, 'the surviving loop keeps itself scheduled');
    runInNewContext(`${stop}\nstopScrollTracking();`, context);
    assert.equal(pending.size, 0, 'stop cancels the only loop');
  });

  it('never DOMParser-injects JSX or Vue SFC source (#454, #1279)', () => {
    const isJsxStart = SOURCE.indexOf('function isCompiledTemplateSourceFile(');
    const isJsxEnd = SOURCE.indexOf('function sourceHasSessionWrapper(', isJsxStart);
    const isCompiledTemplateSourceFile = new Function(
      SOURCE.slice(isJsxStart, isJsxEnd) + '\nreturn isCompiledTemplateSourceFile;',
    )();

    assert.equal(isCompiledTemplateSourceFile('src/App.jsx'), true);
    assert.equal(isCompiledTemplateSourceFile('panel/src/Widget.tsx'), true);
    assert.equal(isCompiledTemplateSourceFile('index.html'), false);
    assert.equal(isCompiledTemplateSourceFile('src/Page.astro'), false);
    assert.equal(isCompiledTemplateSourceFile('Card.vue'), true);

    const injectStart = SOURCE.indexOf('function injectVariantsFromSource(');
    const injectEnd = SOURCE.indexOf('function buildSvelteExpressionTextMap', injectStart);
    const injectFn = SOURCE.slice(injectStart, injectEnd);
    const jsxGateIdx = injectFn.indexOf('if (isCompiledTemplateSourceFile(filePath))');
    const htmlFetchIdx = injectFn.indexOf("const url = 'http://localhost:'");
    assert.ok(jsxGateIdx !== -1 && htmlFetchIdx > jsxGateIdx, 'JSX must return before /source fetch');
    const jsxGate = injectFn.slice(jsxGateIdx, htmlFetchIdx);
    assert.doesNotMatch(
      jsxGate,
      /replaceChild/,
      'the JSX gate must not replaceChild a React tree',
    );
    assert.doesNotMatch(
      jsxGate,
      /discardOrphanedSession/,
      'a missing JSX wrap must not discard from the DOM alone; only the source probe may decide',
    );
    assert.match(
      jsxGate,
      /if \(opts\.orphanDiscard && !liveWrapper && sessionId === currentSessionId\) \{\s*probeJsxWrapperForOrphan\(filePath, sessionId, opts\);/,
      'a resumed CYCLING session with no mounted JSX wrapper must run the source orphan probe (#439)',
    );
    assert.match(
      jsxGate,
      /if \(!liveWrapper\) \{[\s\S]*?showToast\([\s\S]*?return;[\s\S]*?if \(liveWrapper\.dataset\.impeccableMode !== 'insert'\) \{[\s\S]*?recoverEmptyCycling\('source-fallback-empty'\)/,
      'missing wrap waits; empty replace wrap recovers after retries; insert scaffolds stay',
    );
    assert.doesNotMatch(SOURCE, /function normalizeSourceFallbackBlock/);
    assert.doesNotMatch(SOURCE, /function jsxStyleObjectToCss/);
    assert.match(
      injectFn,
      /parser\.parseFromString\(block, 'text\/html'\)/,
      'HTML fallback should parse the extracted marker block as HTML',
    );
    assert.match(
      injectFn,
      /const startMark = '<!-- impeccable-variants-start ' \+ sessionId \+ ' -->'/,
      'HTML fallback should still scan HTML comment markers',
    );
    assert.doesNotMatch(
      SOURCE,
      /querySelectorAll\(tag \+ '\\.' \+ cls\.split/,
      'source fallback should not construct unsafe selectors from JSX-ish class strings',
    );
  });

  it('waits for compiled Svelte wrappers instead of fetching raw source (#1282)', () => {
    const guardStart = SOURCE.indexOf('function isCompiledTemplateSourceFile(');
    const guardEnd = SOURCE.indexOf('function sourceHasSessionWrapper(', guardStart);
    const injectStart = SOURCE.indexOf('function injectVariantsFromSource(');
    const injectEnd = SOURCE.indexOf('function buildSvelteExpressionTextMap', injectStart);
    let sourceFetches = 0;
    let adoptedWrapper = null;
    let mountedWrapper = null;
    const context = {
      isSvelteComponentManifestPath: () => false,
      rememberSessionFileMeta: () => {},
      findVariantsWrapper: () => mountedWrapper,
      completeSourceInjection: (wrapper) => { adoptedWrapper = wrapper; },
      PORT: 7331,
      TOKEN: 'test-token',
      fetch: () => {
        sourceFetches++;
        return { then() { return this; }, catch() { return this; } };
      },
    };
    const functions = SOURCE.slice(guardStart, guardEnd) + SOURCE.slice(injectStart, injectEnd);
    runInNewContext(functions + "\ninjectVariantsFromSource('src/routes/+page.svelte', 'session');", context);
    assert.equal(sourceFetches, 0, 'an unmounted Svelte wrapper must wait for HMR');
    assert.equal(adoptedWrapper, null);

    mountedWrapper = { querySelector: () => ({}) };
    runInNewContext("injectVariantsFromSource('src/routes/+page.svelte', 'session');", context);
    assert.equal(adoptedWrapper, mountedWrapper, 'adopt the framework-rendered wrapper once mounted');
    assert.equal(sourceFetches, 0);

    runInNewContext("injectVariantsFromSource('index.html', 'session');", context);
    assert.equal(sourceFetches, 1, 'plain HTML keeps its source fallback');
  });

  it('self-discards a JSX session whose wrapper left the source file (#439)', () => {
    const probeStart = SOURCE.indexOf('function probeJsxWrapperForOrphan(');
    assert.ok(probeStart !== -1, 'the JSX orphan probe must exist');
    const probeEnd = SOURCE.indexOf('function completeSourceInjection', probeStart);
    const probe = SOURCE.slice(probeStart, probeEnd);

    // #454 stands: the probe reads the file as text and never builds a DOM
    // from it, so raw JSX can never reach the page through this path.
    for (const forbidden of ['DOMParser', 'parseFromString', 'replaceChild', 'innerHTML']) {
      assert.ok(!probe.includes(forbidden), 'the orphan probe must not ' + forbidden + ' JSX source');
    }
    assert.match(probe, /\.then\(r => \{ if \(!r\.ok\) throw new Error\('source read failed: ' \+ r\.status\); return r\.text\(\); \}\)/);
    assert.match(
      probe,
      /if \(sourceHasSessionWrapper\(text, sessionId\)\) return;/,
      'a wrapper still in source is an unmounted component, not an orphan',
    );
    assert.match(
      probe,
      /const onNoWrapper = \(reason\) => \{[\s\S]*?if \(attempt < COMPLETED_SOURCE_FALLBACK_RETRIES\) \{ retryLater\(\); return; \}\s*discardOrphanedSession\(reason\);/,
      'the probe must exhaust the shared retry budget before discarding',
    );
    assert.match(
      probe,
      /onNoWrapper\('variant wrapper missing from source'\)/,
      'a read without the marker retries on the budget, then discards',
    );
    // A read that cannot answer must not strand the session (no empty catch),
    // and only evidence that the wrapper is gone may discard: a 404 (the file
    // renamed or deleted) counts, a transient failure does not.
    assert.doesNotMatch(probe, /\.catch\(\(\) => \{\}\)/, 'the probe must not swallow source read failures');
    assert.match(
      probe,
      /source read failed: 404\$\/\.test\(detail\)\) \{\s*onNoWrapper\('source file missing \(404\)/,
      'a 404 is evidence the file is gone: retry on the budget, then discard',
    );
    assert.match(
      probe,
      /const onUnreadable = \(detail\) => \{[\s\S]*?retryLater\(\); return; \}[\s\S]*?showToast\(/,
      'a transient failure retries on the budget and then keeps the session, telling the user',
    );
    assert.doesNotMatch(
      probe.slice(probe.indexOf('const onUnreadable')),
      /discardOrphanedSession/,
      'a transient failure must never discard a session',
    );

    const matchStart = SOURCE.indexOf('function sourceHasSessionWrapper(');
    const sourceHasSessionWrapper = new Function(
      SOURCE.slice(matchStart, probeStart) + '\nreturn sourceHasSessionWrapper;',
    )();
    assert.equal(sourceHasSessionWrapper('<div data-impeccable-variants="ab12cd34">', 'ab12cd34'), true);
    assert.equal(sourceHasSessionWrapper("<div data-impeccable-variants='ab12cd34'>", 'ab12cd34'), true);
    assert.equal(sourceHasSessionWrapper('{/* impeccable-variants-start ab12cd34 */}', 'ab12cd34'), true);
    assert.equal(sourceHasSessionWrapper('<div data-impeccable-variants="99887766">', 'ab12cd34'), false);
    assert.equal(sourceHasSessionWrapper('', 'ab12cd34'), false);
  });

  it('does not source-inject per variant_progress checkpoint (HMR owns mid-generation reconciliation)', () => {
    // Isolate the variant_progress handler body.
    const progressCase = SOURCE.match(/case 'variant_progress':[\s\S]*?break;/);
    assert.ok(progressCase, 'variant_progress case should exist');
    assert.doesNotMatch(
      progressCase[0],
      /injectVariantsFromSource\(/,
      'source-mode progress must not source-inject per checkpoint; it races React/Vue ownership and triggers removeChild errors',
    );
    // The svelte-component progressive path stays.
    assert.match(
      progressCase[0],
      /injectSvelteComponentsFromManifest\(msg\.previewFile, msg\.id\)/,
      'component-preview progressive delivery must still stream per checkpoint',
    );
  });

  it('source-injects only on the final done branch, keeping the 750ms settle', () => {
    const doneCase = SOURCE.match(/case 'done':[\s\S]*?break;\n {8}case /);
    assert.ok(doneCase, 'done case should exist');
    assert.match(
      doneCase[0],
      /setTimeout\([\s\S]{0,260}?injectVariantsFromSource\(msg\.file, msg\.id, \{ generationCompleted: true \}\)[\s\S]{0,40}?\}, 750\)/,
      'done should source-inject via the 750ms fallback for harnesses without HMR',
    );
  });

  it('resolves relative font sources against their stylesheet before inlining them (#1313)', async () => {
    const start = SOURCE.indexOf('const FONT_EXT_RE');
    const end = SOURCE.indexOf('// True if `s` is a computed color string', start);
    const fonts = SOURCE.slice(start, end);
    assert.ok(start > 0 && end > start);
    const fetched = [];
    const rule = (cssText) => ({ constructor: { name: 'CSSFontFaceRule' }, cssText });
    const context = {
      URL, btoa,
      CSSStyleSheet: class { replaceSync(text) { this.cssRules = [rule(text)]; } },
      document: {
        baseURI: 'http://h/app/page',
        styleSheets: [
          { href: null, cssRules: [rule('@font-face { font-family: Root; src: url("/fonts/y.woff2") format("woff2"); }')] },
          { href: 'http://h/css/a.css', cssRules: [rule('@font-face { font-family: A; src: url(../fonts/x.woff2), url("../fonts/My Font.woff2"); }')] },
          { href: 'http://cdn/css/b.css', get cssRules() { throw new Error('cross-origin'); } },
        ],
      },
      fetch: async (url) => {
        fetched.push(url);
        if (url.endsWith('b.css')) return { ok: true, text: async () => '@font-face{font-family:Cdn;src:url(fonts/z.woff2)}' };
        return { ok: true, arrayBuffer: async () => new Uint8Array([1, 2, 3]).buffer };
      },
    };
    const css = await runInNewContext(`${fonts}\ncollectFontCssText();`, context);
    assert.deepEqual(fetched.filter((u) => u.endsWith('.woff2')).sort(), [
      'http://cdn/css/fonts/z.woff2', 'http://h/fonts/My%20Font.woff2', 'http://h/fonts/x.woff2', 'http://h/fonts/y.woff2',
    ]);
    assert.equal(css.split('data:font/woff2;base64,').length - 1, 4);
  });

  it('finds fonts behind extensionless URLs, nested rules and redirects (#1323)', async () => {
    const start = SOURCE.indexOf('const FONT_EXT_RE');
    const end = SOURCE.indexOf('// True if `s` is a computed color string', start);
    const fonts = SOURCE.slice(start, end);
    const fetched = [];
    const face = (url) => ({ cssText: `@font-face { font-family: F; src: url(${url}); }` });
    const group = (mediaText, ...cssRules) => ({ media: { mediaText }, cssRules });
    const supports = (conditionText, ...cssRules) => ({ constructor: { name: 'CSSSupportsRule' }, conditionText, cssRules });
    const imp = (mediaText, styleSheet) => ({ media: { mediaText }, styleSheet });
    const parsedBodies = {
      'x.css body': [face('f/x.woff2'), group('print', face('f/x-print.woff2')), supports('(display: nope)', face('f/x-nope.woff2'))],
      'old.css body': [face('fonts/z.woff2')],
    };
    const context = {
      URL, btoa,
      CSSStyleSheet: class { replaceSync(text) { this.cssRules = parsedBodies[text]; } },
      CSS: { supports: (c) => c !== '(display: nope)' },
      window: { matchMedia: (q) => ({ matches: q !== 'print' }) },
      document: {
        baseURI: 'http://h/page',
        styleSheets: [
          { href: 'http://h/css/a.css', cssRules: [
            face('http://h/api/font?id=brand'),
            group('screen', face('../fonts/m.woff2')),
            group('print', face('../fonts/print.woff2')),
            supports('(display: grid)', face('../fonts/s.woff2')),
            supports('(display: nope)', face('../fonts/nope.woff2')),
            imp('', { href: 'http://h/imp/i.css', cssRules: [face('f/i.woff2')] }),
            imp('print', { href: 'http://h/imp/p.css', cssRules: [face('f/p.woff2')] }),
            imp('', { href: 'http://cdn/imp/x.css', get cssRules() { throw new Error('cross-origin'); } }),
          ] },
          { href: 'http://cdn/old.css', get cssRules() { throw new Error('cross-origin'); } },
        ],
      },
      fetch: async (url) => {
        fetched.push(url);
        if (url.endsWith('x.css')) return { ok: true, text: async () => 'x.css body' };
        if (url.endsWith('old.css')) return { ok: true, url: 'http://cdn/v2/b.css', text: async () => 'old.css body' };
        return { ok: true, headers: { get: () => 'font/ttf; charset=binary' }, arrayBuffer: async () => new Uint8Array([1]).buffer };
      },
    };
    const css = await runInNewContext(`${fonts}\ncollectFontCssText();`, context);
    assert.deepEqual(fetched.filter((u) => !u.endsWith('.css')).sort(), [
      'http://cdn/imp/f/x.woff2', 'http://cdn/v2/fonts/z.woff2', 'http://h/api/font?id=brand', 'http://h/fonts/m.woff2', 'http://h/fonts/s.woff2', 'http://h/imp/f/i.woff2',
    ]);
    assert.equal(css.split('data:').length - 1, 6);
    assert.ok(css.includes('data:font/ttf;base64,'));
  });

  it('never submits on the Enter that commits an IME candidate (#856)', () => {
    const imeSrc = SOURCE.match(/function isImeKeydown\(e\) \{[\s\S]*?\n  \}/)?.[0];
    const annotSrc = SOURCE.match(/function onAnnotInputKey\(e\) \{[\s\S]*?\n  \}/)?.[0];
    const calls = [];
    const onAnnotInputKey = runInNewContext(`${imeSrc}\n(${annotSrc})`, {
      finalizeEditingPin: () => calls.push('finalize'),
    });
    const press = (isComposing, keyCode) => {
      const ev = {
        key: 'Enter', isComposing, keyCode, prevented: false,
        preventDefault() { this.prevented = true; }, stopPropagation() {},
      };
      onAnnotInputKey(ev);
      return ev;
    };
    assert.equal(press(true, 13).prevented, false, 'the IME must still receive the key');
    // Safari fires the committing keydown after compositionend, so only keyCode says so.
    press(false, 229);
    assert.deepEqual(calls, []);
    press(false, 13);
    assert.deepEqual(calls, ['finalize']);

    const handlers = SOURCE.match(/(?:input|pageChatInput)\.addEventListener\('keydown', \(e\) => \{[\s\S]*?\n    \}\);/g);
    assert.equal(handlers?.length, 3, 'configure, insert and steer inputs');
    for (const handler of handlers) {
      assert.match(handler, /e\.key === 'Enter' && !isImeKeydown\(e\)/);
      assert.doesNotMatch(handler, /e\.key === 'Enter'(?! && !isImeKeydown\(e\))/);
    }
  });

  // Issue #1055: secure-context-only APIs must not be called unguarded, or
  // live mode dies on plain-HTTP LAN / Tailscale / custom-hostname origins.
  it('never calls crypto.randomUUID directly in the live overlay', () => {
    assert.doesNotMatch(SOURCE, /crypto\.randomUUID\(/);
  });

  it('guards navigator.clipboard and falls back to execCommand copy', () => {
    const body = SOURCE.match(/function copyToClipboard\(text\) \{[\s\S]*?\n  \}/)?.[0];
    assert.ok(body);
    assert.match(body, /navigator\.clipboard && typeof navigator\.clipboard\.writeText === 'function'/);
    assert.match(body, /copyTextViaSelection\(text\)/);
    // The fallback is the modal-aware DOM helper (tests/live-top-layer.test.mjs
    // drives it under an open dialog), not a textarea on <body>.
    assert.doesNotMatch(SOURCE, /execCommand\('copy'\)/);
  });

  it('resets the init guard when session state cannot be created', () => {
    const boot = SOURCE.slice(0, SOURCE.indexOf('const HIGHLIGHT_TRANSITION'));
    assert.match(boot, /catch \(err\) \{[\s\S]*?__IMPECCABLE_LIVE_INIT__ = false;/);
  });

  it('never auto-focuses live inputs on a touch-primary device (#1067)', () => {
    const touch = SOURCE.match(/function touchPrimary\(\) \{[\s\S]*?\n  \}/)?.[0];
    const sync = SOURCE.match(/function syncPageChatFocus\(reason\) \{[\s\S]*?\n  \}/)?.[0];
    assert.ok(touch && sync);
    const run = (coarse, state) => {
      const calls = [];
      const fn = runInNewContext(`${touch}\n(${sync})`, {
        window: { matchMedia: (q) => ({ matches: coarse && q === '(pointer: coarse)' }) },
        steerFocusLog: () => {},
        state,
        shouldSteerAutoFocus: () => true,
        focusConfigureInput: () => calls.push('configure'),
        focusSteerChat: () => calls.push('steer'),
      });
      fn('test');
      return calls;
    };
    assert.deepEqual(run(true, 'IDLE'), []);
    assert.deepEqual(run(true, 'CONFIGURING'), []);
    assert.deepEqual(run(false, 'IDLE'), ['steer']);
    assert.deepEqual(run(false, 'CONFIGURING'), ['configure']);
    const lines = SOURCE.match(/if \(!controlsLocked && !touchPrimary\(\)\) setTimeout\(\(\) => input\.focus\(\), 60\);/g);
    assert.equal(lines?.length, 2, 'both configure rows skip auto-focus on touch');
    assert.match(SOURCE, /if \(keepExpanded && touchPrimary\(\)\) preparePageChatInputForTyping\(\);/);
  });
  it('renders DESIGN.md links only for safe schemes', () => {
    const fn = (name) => SOURCE.match(new RegExp(`\\n  function ${name}\\([^)]*\\) \\{[\\s\\S]*?\\n  \\}`))?.[0];
    const sources = ['inlineMd', 'isSafeHref', 'escapeHtml'].map(fn);
    for (const source of sources) assert.ok(source);
    const inlineMd = runInNewContext(`${sources.join('\n')}\ninlineMd`, {});
    // Payloads avoid `)`: the link pattern ends the URL at the first one.
    for (const href of ['javascript:void 0', 'JavaScript:void 0', 'java\tscript:void 0', ' javascript:void 0', 'data:text/html,x', 'vbscript:x']) {
      const html = inlineMd(`[docs](${href})`);
      assert.doesNotMatch(html, /<a /, href);
      assert.equal(html, 'docs', href);
    }
    for (const href of ['https://example.com/a', 'http://localhost:3000', 'mailto:a@b.c', '/docs/x', '#tokens', 'guide.md']) {
      assert.match(inlineMd(`[docs](${href})`), /^<a href="/, href);
    }
  });

  it('removes the helper token from window on every run, including a double-init', () => {
    for (const alreadyInit of [false, true]) {
      const window = { __IMPECCABLE_TOKEN__: 'secret', __IMPECCABLE_LIVE_INIT__: alreadyInit };
      // No port: a fresh run returns right after reading it, before any DOM work.
      runInNewContext(SOURCE, { window, console });
      assert.equal('__IMPECCABLE_TOKEN__' in window, false, `alreadyInit=${alreadyInit}`);
    }
  });
  it('reads localStorage for the session helper inside a try', () => {
    // A denied store throws on the property read itself; unguarded, init
    // aborts with __IMPECCABLE_LIVE_INIT__ still true and never retries.
    assert.doesNotMatch(SOURCE, /storage: localStorage,/);
    assert.match(SOURCE, /try \{ liveStorage = window\.localStorage; \} catch/);
  });
});

// The named top-level overlay functions, verbatim, for a vm harness to run.
function overlayFunctions(names) {
  return names.map(name => {
    const source = SOURCE.match(new RegExp(`function ${name}\\([^\\n]*\\) \\{[\\s\\S]*?\\n  \\}`))?.[0];
    assert.ok(source, name);
    return source;
  }).join('\n');
}

// Exercise Tune's real control listeners and open/close lifecycle without a server.
function tuneHarness(params) {
  function node(tag) {
    return {
      tag, style: {}, dataset: {}, attrs: {}, children: [], listeners: {},
      appendChild(child) { this.children.push(child); },
      addEventListener(type, fn) { this.listeners[type] = fn; },
      setAttribute(k, v) { this.attrs[k] = String(v); },
      getAttribute(k) { return this.attrs[k] ?? null; },
      hasAttribute(k) { return Object.hasOwn(this.attrs, k); },
      removeAttribute(k) { delete this.attrs[k]; },
      set innerHTML(value) { this.children = []; },
    };
  }
  const variant = { values: {}, attrs: {}, setAttribute(k, v) { this.attrs[k] = String(v); }, removeAttribute(k) { delete this.attrs[k]; }, querySelector() { return null; } };
  const body = node('div');
  const context = {
    state: 'CYCLING', paramsCurrentValues: {}, tuneOpen: false, currentSessionId: null,
    visibleVariant: 1, keptParamValues: null, rememberSessionFileMeta() {},
    paramsPanelBody: body, paramsPanelEl: node('div'), paramsPanelPalette: {},
    barEl: null, C: { brand: 'gold', ink: 'black' }, FONT: 'sans-serif', EASE: 'ease',
    document: { createElement: node, createElementNS: (_ns, tag) => node(tag) },
    el: (tag, style) => Object.assign(node(tag), { style }),
    getComputedStyle: () => ({ lineHeight: '40px' }),
    window: { matchMedia: () => ({ matches: false }) },
    requestAnimationFrame: (fn) => fn(),
    getVisibleVariantEl: () => variant, parseVariantParams: () => params,
    applyParamValue: (target, p, value) => { target.values[p.id] = value; },
    showParamsPanel() {}, hideParamsPanel() {}, showOrUpdateCyclingBar() {}, queueCheckpoint() {},
    saveSession() { context.savedParamValues = { ...context.paramsCurrentValues }; },
  };
  const names = [
    'normalizeSpringValue', 'isSpringValue', 'solveSpringLinear',
    'normalizeCopyOptions', 'findCopyOption', 'resolveCopyTarget',
    'applyParamDefaults', 'rememberSavedParamValues', 'keptParamValuesForVisibleVariant', 'noteParamEdited',
    'isValidSavedParamValue', 'applySavedParamValues', 'applySavedSessionMeta',
    'formatRangeValue', 'buildParamsPanel', 'openTunePopover', 'closeTunePopover', 'refreshParamsPanel',
    'variantParamDecls',
  ];
  const functions = overlayFunctions(names);
  const api = runInNewContext(`${functions}\n({refreshParamsPanel, openTunePopover, closeTunePopover, applySavedSessionMeta, rememberSavedParamValues, solveSpringLinear, variantParamDecls, isValidSavedParamValue})`, context);
  const fire = (control, event) => control.listeners[event]({ stopPropagation() {} });
  return { api, context, variant, body, fire };
}

describe('Tune reopening', () => {
  for (const value of [0, 0.65]) {
    it(`preserves a range value of ${value} through repeated reopening`, () => {
      const h = tuneHarness([{ id: 'lightness', kind: 'range', min: 0, max: 1, default: 0.5 }]);
      h.api.refreshParamsPanel();
      h.api.openTunePopover();
      const input = h.body.children[0].children[1];
      input.value = String(value);
      h.fire(input, 'input');
      for (let i = 0; i < 2; i++) {
        h.api.closeTunePopover();
        h.api.openTunePopover();
        assert.equal(h.variant.values.lightness, value, 'preview retains edit');
        assert.equal(h.context.paramsCurrentValues.lightness, value, 'accept/checkpoint state retains edit');
        assert.equal(h.body.children[0].children[1].value, String(value), 'slider agrees');
        assert.equal(h.body.children[0].children[0].children[1].textContent, value.toFixed(2));
      }
    });
  }
  for (const initial of [false, true]) {
    it(`preserves a toggle changed from ${initial} to ${!initial}`, () => {
      const h = tuneHarness([{ id: 'italic', kind: 'toggle', default: initial }]);
      h.api.refreshParamsPanel();
      h.api.openTunePopover();
      h.fire(h.body.children[0].children[1], 'click');
      h.api.closeTunePopover();
      h.api.openTunePopover();
      assert.equal(h.context.paramsCurrentValues.italic, !initial);
      assert.equal(h.variant.values.italic, !initial);
      assert.equal(h.body.children[0].children[0].children[1].textContent, initial ? 'Off' : 'On');
      assert.equal(h.body.children[0].children[1].children[0].style.left, initial ? '2px' : '18px');
    });
  }
  it('preserves steps and still resets to the next variant defaults on refresh', () => {
    const params = [{ id: 'face', kind: 'steps', default: 'sans', options: ['sans', 'serif'] }];
    const h = tuneHarness(params);
    h.api.refreshParamsPanel();
    h.api.openTunePopover();
    h.fire(h.body.children[0].children[1].children[1], 'click');
    h.api.closeTunePopover();
    h.api.openTunePopover();
    assert.equal(h.variant.values.face, 'serif');
    assert.equal(h.context.paramsCurrentValues.face, 'serif');
    assert.equal(h.body.children[0].children[0].children[1].textContent, 'serif');
    assert.equal(h.body.children[0].children[1].children[1].style.background, 'gold');
    const nextVariant = { values: {} };
    h.context.getVisibleVariantEl = () => nextVariant;
    h.context.visibleVariant = 2;
    h.api.refreshParamsPanel();
    assert.equal(h.context.paramsCurrentValues.face, 'sans');
    assert.equal(nextVariant.values.face, 'sans');
  });
});

describe('Tune values across progressive arrival', () => {
  it('keeps a knob edit when the remaining variants land (#1312)', () => {
    const h = tuneHarness([{ id: 'size', kind: 'range', min: 0, max: 1, default: 0.4 }]);
    h.context.currentSessionId = 's1';
    // The first variant refreshes before the bar starts cycling.
    h.context.state = 'GENERATING';
    h.api.refreshParamsPanel();
    h.context.state = 'CYCLING';
    h.api.openTunePopover();
    const input = h.body.children[0].children[1];
    input.value = '0.8';
    h.fire(input, 'input');
    // The last variant landing refreshes twice.
    h.api.refreshParamsPanel();
    h.api.refreshParamsPanel();
    assert.equal(h.context.paramsCurrentValues.size, 0.8);
    assert.equal(h.variant.values.size, 0.8);
    assert.equal(h.body.children[0].children[1].value, '0.8', 'slider agrees');
  });
});

describe('Tune session boundaries', () => {
  it('clears old values when leaving the cycling state', () => {
    const h = tuneHarness([{ id: 'size', kind: 'range', default: 0.5 }]);
    h.context.paramsCurrentValues = { size: 0.8 };
    h.context.state = 'IDLE';
    h.api.refreshParamsPanel();
    assert.equal(Object.keys(h.context.paramsCurrentValues).length, 0);
    assert.equal(h.context.tuneOpen, false);
    h.context.state = 'CYCLING';
    h.api.refreshParamsPanel();
    h.api.openTunePopover();
    assert.equal(h.context.paramsCurrentValues.size, 0.5);
    assert.equal(h.body.children[0].children[1].value, '0.5');
  });

  it('clears old values when a variant has no Tune parameters', () => {
    const h = tuneHarness([]);
    h.context.paramsCurrentValues = { size: 0.8 };
    h.context.tuneOpen = true;
    h.api.refreshParamsPanel();
    h.api.openTunePopover();
    assert.equal(Object.keys(h.context.paramsCurrentValues).length, 0);
    assert.equal(h.context.tuneOpen, false);
  });
});

describe('Tune first open without a refresh', () => {
  it('seeds and applies displayed defaults so the preview, accept and toggles agree', () => {
    const h = tuneHarness([
      { id: 'size', kind: 'range', min: 0, max: 1, default: 0.4 },
      { id: 'italic', kind: 'toggle', default: true },
      { id: 'face', kind: 'steps', default: 'serif', options: ['sans', 'serif'] },
    ]);
    // Tune parameters can land on the visible variant after its last refresh.
    h.api.openTunePopover();
    assert.deepEqual({ ...h.context.paramsCurrentValues }, { size: 0.4, italic: true, face: 'serif' });
    assert.deepEqual({ ...h.variant.values }, { size: 0.4, italic: true, face: 'serif' });
    h.fire(h.body.children[1].children[1], 'click');
    assert.equal(h.context.paramsCurrentValues.italic, false, 'one click turns a default-on toggle off');
    assert.equal(h.variant.values.italic, false);
    h.api.closeTunePopover();
    h.api.openTunePopover();
    assert.equal(h.context.paramsCurrentValues.italic, false, 'reopen keeps the edit');
    assert.equal(h.context.paramsCurrentValues.size, 0.4);
  });
});

describe('Tune values across a reload', () => {
  const PARAMS = [
    { id: 'size', kind: 'range', min: 0, max: 1, default: 0.4 },
    { id: 'italic', kind: 'toggle', default: false },
    { id: 'face', kind: 'steps', default: 'sans', options: ['sans', { value: 'serif', label: 'Serif' }] },
  ];
  function resumed(saved) {
    const h = tuneHarness(PARAMS);
    h.context.currentSessionId = 's1';
    h.context.visibleVariant = 2;
    h.api.applySavedSessionMeta({ id: 's1', visible: 2, ...saved });
    return h;
  }

  it('restores and applies the saved values for the resumed variant, through repeated refreshes', () => {
    const h = resumed({ paramValues: { size: 0.8, italic: true, face: 'serif' } });
    // The DOM resume refreshes from showVariantInDOM and again once cycling.
    h.api.refreshParamsPanel();
    h.api.refreshParamsPanel();
    const expected = { size: 0.8, italic: true, face: 'serif' };
    assert.deepEqual({ ...h.context.paramsCurrentValues }, expected);
    assert.deepEqual({ ...h.variant.values }, expected);
    h.api.openTunePopover();
    assert.equal(h.body.children[0].children[1].value, '0.8', 'slider shows the restored value');
    assert.equal(h.body.children[1].children[0].children[1].textContent, 'On');
    assert.equal(h.body.children[2].children[0].children[1].textContent, 'Serif');
  });

  it('keeps the stash through refreshes outside cycling', () => {
    const h = resumed({ paramValues: { size: 0.8 } });
    h.context.state = 'GENERATING';
    h.api.refreshParamsPanel();
    h.context.state = 'CYCLING';
    h.api.refreshParamsPanel();
    assert.equal(h.context.paramsCurrentValues.size, 0.8);
    assert.equal(h.variant.values.size, 0.8);
  });

  it('resets to defaults on a variant switch after the resume, and does not restore on switching back', () => {
    const h = resumed({ paramValues: { size: 0.8, italic: true, face: 'serif' } });
    h.api.refreshParamsPanel();
    const nextVariant = { values: {} };
    h.context.getVisibleVariantEl = () => nextVariant;
    h.context.visibleVariant = 3;
    h.api.refreshParamsPanel();
    const defaults = { size: 0.4, italic: false, face: 'sans' };
    assert.deepEqual({ ...h.context.paramsCurrentValues }, defaults);
    assert.deepEqual({ ...nextVariant.values }, defaults);
    assert.equal(h.context.keptParamValues, null);
    h.context.getVisibleVariantEl = () => h.variant;
    h.context.visibleVariant = 2;
    h.api.refreshParamsPanel();
    assert.deepEqual({ ...h.context.paramsCurrentValues }, defaults);
  });

  it('replaces the stash with a knob edit, so a later refresh keeps the edit', () => {
    const h = resumed({ paramValues: { size: 0.8 } });
    h.api.refreshParamsPanel();
    h.api.openTunePopover();
    h.fire(h.body.children[1].children[1], 'click');
    h.api.refreshParamsPanel();
    assert.deepEqual({ ...h.context.paramsCurrentValues }, { size: 0.8, italic: true, face: 'sans' });
  });

  it('saves a knob edit locally, so the next reload restores it', () => {
    const h = resumed({ paramValues: { size: 0.8 } });
    h.api.refreshParamsPanel();
    h.api.openTunePopover();
    const input = h.body.children[0].children[1];
    input.value = '0.2';
    h.fire(input, 'input');
    assert.deepEqual({ ...h.context.savedParamValues }, { size: 0.2, italic: false, face: 'sans' });
    const reloaded = resumed({ paramValues: h.context.savedParamValues });
    reloaded.api.refreshParamsPanel();
    assert.equal(reloaded.context.paramsCurrentValues.size, 0.2);
    assert.equal(reloaded.variant.values.size, 0.2);
  });

  it('ignores stale keys and values that no longer fit the param', () => {
    const h = resumed({ paramValues: { gone: 5, size: 1.5, italic: 'on', face: 'mono' } });
    h.api.refreshParamsPanel();
    assert.deepEqual({ ...h.context.paramsCurrentValues }, { size: 0.4, italic: false, face: 'sans' });
    assert.deepEqual({ ...h.variant.values }, { size: 0.4, italic: false, face: 'sans' });
    for (const bad of [-0.1, Number.NaN, '0.5', null]) {
      const r = resumed({ paramValues: { size: bad } });
      r.api.refreshParamsPanel();
      assert.equal(r.context.paramsCurrentValues.size, 0.4, `range value ${String(bad)} is ignored`);
    }
  });

  it('ignores values saved for another session or another variant', () => {
    const other = resumed({ id: 's0', paramValues: { size: 0.8 } });
    other.api.refreshParamsPanel();
    assert.equal(other.context.paramsCurrentValues.size, 0.4);
    const elsewhere = resumed({ visible: 1, paramValues: { size: 0.8 } });
    elsewhere.api.refreshParamsPanel();
    assert.equal(elsewhere.context.paramsCurrentValues.size, 0.4);
  });

  it('reads the variant from both the local and the server session shapes', () => {
    const h = tuneHarness(PARAMS);
    h.api.rememberSavedParamValues({ id: 's1', visibleVariant: 2, paramValues: { size: 0.2 } });
    assert.deepEqual({ ...h.context.keptParamValues, values: { ...h.context.keptParamValues.values } },
      { sessionId: 's1', variant: 2, values: { size: 0.2 } });
    h.api.rememberSavedParamValues({ id: 's1', visible: 3, paramValues: {} });
    assert.equal(h.context.keptParamValues.variant, 2, 'an empty save keeps the server values');
    h.api.rememberSavedParamValues({ id: 's1', visible: 3, paramValues: { size: 0.3 } });
    assert.equal(h.context.keptParamValues.variant, 3);
  });
});

// One page load of the overlay's pending dock; the shared Map stands in for sessionStorage across reloads.
function pendingDockHarness(storage) {
  const node = () => ({ style: {}, dataset: {}, setAttribute() {}, textContent: '' });
  const context = {
    PREFIX: 'impeccable-live', PORT: 8400, TOKEN: 'tok', MANUAL_APPLY_STATE_TTL_MS: 15 * 60 * 1000,
    location: { pathname: '/' },
    sessionStorage: {
      getItem: key => storage.get(key) ?? null,
      setItem: (key, value) => storage.set(key, value),
      removeItem: key => storage.delete(key),
    },
    pendingApplyInFlight: false,
    pendingDockEl: node(), pendingPillEl: node(), pendingPillLabelEl: node(), pendingPillCountEl: node(),
    pendingPillSpinnerEl: node(), pendingTrashBtn: node(), pendingKeepFixingBtn: node(), pendingRollbackBtn: node(),
    pendingApplyLabel: count => (count === 1 ? 'Apply edit' : 'Apply edits'),
    retryDeclinedAgentTargets() {}, schedulePendingDockPosition() {}, refreshLiveControlsForManualApply() {}, playPendingIntroAnimation() {},
    fetchPendingCount() {},
  };
  const names = [
    'manualApplyStateKey', 'readStoredManualApplyState', 'writeManualApplyState', 'storeManualApplyState', 'clearStoredManualApplyState',
    'shouldResumeManualApplyLoading', 'manualApplyLoadingText',
    'renderPendingDockControls', 'setPendingApplyLoading', 'showManualApplyDecision', 'updatePendingCounter', 'numberOrNull',
    'manualEditEventForCurrentPage', 'handleManualEditActivity',
  ];
  const functions = overlayFunctions(names);
  const api = runInNewContext(`${functions}\n({showManualApplyDecision, storeManualApplyState, updatePendingCounter, handleManualEditActivity})`, context);
  return { api, context };
}

describe('Pending dock after a reload', () => {
  it('shows the repair decision again instead of an endless spinner (#1311)', () => {
    const storage = new Map();
    pendingDockHarness(storage).api.showManualApplyDecision({ remainingCount: 2, repair: { attempts: 3, maxAttempts: 3 } });
    const { api, context } = pendingDockHarness(storage);
    api.updatePendingCounter(2);
    assert.equal(context.pendingKeepFixingBtn.style.display, 'inline-flex');
    assert.equal(context.pendingRollbackBtn.style.display, 'inline-flex');
    assert.equal(context.pendingPillSpinnerEl.style.display, 'none');
    assert.equal(context.pendingApplyInFlight, false);
  });

  it('still resumes the loading state for a repair that is running (#1311)', () => {
    const storage = new Map();
    pendingDockHarness(storage).api.storeManualApplyState(2, { phase: 'repairing', repairAttempt: 1, repairMaxAttempts: 3 });
    const { api, context } = pendingDockHarness(storage);
    api.updatePendingCounter(2);
    assert.equal(context.pendingApplyInFlight, true);
    assert.equal(context.pendingPillSpinnerEl.style.display, 'inline-block');
    assert.equal(context.pendingKeepFixingBtn.style.display, 'none');
    assert.equal(context.pendingRollbackBtn.style.display, 'none');
  });
});

describe('Pending dock after Rollback', () => {
  const decisionThenRollback = () => {
    const { api, context } = pendingDockHarness(new Map());
    api.updatePendingCounter(1);
    api.showManualApplyDecision({ remainingCount: 1, repair: { attempts: 3, maxAttempts: 3 } });
    return { api, context };
  };
  const assertNormalDock = context => {
    assert.equal(context.pendingKeepFixingBtn.style.display, 'none');
    assert.equal(context.pendingRollbackBtn.style.display, 'none');
    assert.equal(context.pendingPillEl.disabled, false);
    assert.equal(context.pendingPillCountEl.style.display, 'inline-flex');
    assert.equal(context.pendingTrashBtn.style.display, 'inline-flex');
    assert.equal(context.pendingTrashBtn.disabled, false);
  };

  it('returns to the normal enabled Apply and Discard when the rollback event arrives (#1322)', () => {
    const { api, context } = decisionThenRollback();
    api.handleManualEditActivity({ type: 'manual_edit_repair_rollback_done', pageUrl: '/' });
    api.updatePendingCounter(1);
    assertNormalDock(context);
  });

  it('returns to the normal enabled Apply and Discard from the Rollback click (#1322)', async () => {
    const { context } = decisionThenRollback();
    Object.assign(context, {
      confirm: () => true,
      fetch: async () => ({ ok: true, json: async () => ({ remainingCount: 1 }) }),
      showToast() {},
    });
    const click = runInNewContext(`${SOURCE.match(/async function onPendingRollbackClick\(\) \{[\s\S]*?\n  \}/)[0]}\nonPendingRollbackClick`, context);
    await click();
    assertNormalDock(context);
  });
});

describe('Global bar labels', () => {
  // Catches hover widening the centred bar again (clicks meant for Pick landed on
  // Insert), and active labels left collapsed after a Steer request finishes.
  it('never widens on hover and restores active labels when Steer unlocks', () => {
    assert.doesNotMatch(SOURCE, /globalBarEl\?*\.\??matches\(':hover'\)|syncGlobalBarExpandedLabels\(true|applyGlobalBarLabelState\(true/);
    const unlock = SOURCE.match(/function unlockSteerChat\(opts\) \{[\s\S]*?\n  \}/)?.[0] || '';
    assert.match(unlock, /syncGlobalBarExpandedLabels\(\)/);
  });

  // Auto-focusing the collapsed 104px Steer pill must not show the 28px Send
  // button while empty, or the "Steer…" placeholder clips to "St".
  it('keeps Steer Send hidden while collapsed and empty, and shows it once expanded or typed', () => {
    const fn = SOURCE.match(/function syncPageChatSendButton\(\) \{[\s\S]*?\n  \}/)?.[0];
    assert.ok(fn);
    const input = { value: '' };
    const btn = { style: {}, disabled: false, title: '' };
    const ctx = {
      pageChatSendBtn: btn,
      pageChatInput: input,
      steerLocked: false,
      pageChatExpanded: false,
      pageChatPalette: () => ({ accent: '#f4b41a', hairline: '#333' }),
      C: { ink: '#111' },
      activeElementDeep: () => input,
    };
    const sync = runInNewContext(`${fn}\nsyncPageChatSendButton`, ctx);

    // Collapsed and empty (even while focused): Send stays hidden.
    sync();
    assert.equal(btn.style.display, 'none');
    assert.equal(btn.disabled, true);

    // Expanded while empty: Send is visible but disabled.
    ctx.pageChatExpanded = true;
    input.value = '';
    sync();
    assert.equal(btn.style.display, 'inline-flex');
    assert.equal(btn.disabled, true);

    // Collapsed with text: Send is visible and enabled.
    ctx.pageChatExpanded = false;
    input.value = 'tighter';
    sync();
    assert.equal(btn.style.display, 'inline-flex');
    assert.equal(btn.disabled, false);

    // Locked while a Steer run is in flight: Send stays hidden.
    ctx.pageChatExpanded = true;
    ctx.steerLocked = true;
    sync();
    assert.equal(btn.style.display, 'none');
  });
});

describe('Physics Sliders and Headline Duel', () => {
  it('solves spring physics into CSS linear(...) curves and preserves edits across reopen', () => {
    const param = {
      id: 'motion',
      kind: 'spring',
      label: 'Card motion',
      default: { mass: 1.0, stiffness: 260, damping: 12 },
    };
    const h = tuneHarness([param]);
    const solved = h.api.solveSpringLinear(1.0, 260, 12);
    assert.ok(solved.durationMs >= 120 && solved.durationMs <= 1800);
    assert.match(solved.easing, /^linear\(0, .+, 1\)$/);
    assert.ok(solved.points.some(pt => pt > 1.05), 'underdamped spring should overshoot');

    const decls = h.api.variantParamDecls({ motion: param.default, 'bad id': 1 });
    assert.match(decls, /--p-motion-easing: linear\(0,/);
    assert.match(decls, /--p-motion-duration: \d+ms/);
    assert.match(decls, /--p-motion: \d+ms linear\(0,/);
    assert.doesNotMatch(decls, /bad id/);

    h.api.refreshParamsPanel();
    h.api.openTunePopover();
    const row = h.body.children[0];
    const svg = row.children[1];
    const pointsBefore = svg.children[1].attrs.points;
    const slidersGrid = row.children[2];
    const dampingInput = slidersGrid.children[2].children[1];
    dampingInput.value = '40';
    h.fire(dampingInput, 'input');

    assert.equal(h.context.paramsCurrentValues.motion.damping, 40);
    assert.notEqual(svg.children[1].attrs.points, pointsBefore);
    assert.equal(h.api.isValidSavedParamValue(param, h.context.paramsCurrentValues.motion), true);
    assert.equal(h.api.isValidSavedParamValue(param, { mass: 99, stiffness: 220, damping: 20 }), false);

    h.api.closeTunePopover();
    h.api.openTunePopover();
    assert.equal(h.context.paramsCurrentValues.motion.damping, 40);

    // Replay spring button triggers a visible WAAPI spring preview when no CSS animation is running.
    const animatedCalls = [];
    const childEl = {
      animate(frames, opts) { animatedCalls.push({ frames, opts }); },
      getAnimations: () => [],
    };
    h.variant.firstElementChild = childEl;
    h.variant.getAnimations = () => [];
    const replayBtn = h.body.children[0].children[3];
    h.fire(replayBtn, 'click');
    assert.equal(animatedCalls.length, 1);
    assert.match(animatedCalls[0].opts.easing, /^linear\(0,/);
    assert.ok(animatedCalls[0].opts.duration >= 120);
  });

  it('swaps copy candidates safely via textContent and preserves Headline Duel picks', () => {
    const param = {
      id: 'headline',
      kind: 'copy',
      label: 'Headline duel',
      selector: 'h1',
      default: 0,
      options: ['Quiet craft, shipped at speed', 'Design that earns a second look'],
    };
    const h1 = {
      textContent: 'Quiet craft, shipped at speed',
      attrs: {},
      hasAttribute(k) { return Object.hasOwn(this.attrs, k); },
      setAttribute(k, v) { this.attrs[k] = String(v); },
      getBoundingClientRect: () => ({ height: 80 }),
    };
    const h = tuneHarness([param]);
    h.variant.querySelector = (sel) => (sel === 'h1' ? h1 : null);
    // Run the real applyParamValue against our mock variant + h1.
    const realApply = runInNewContext(
      `${overlayFunctions(['normalizeSpringValue', 'isSpringValue', 'solveSpringLinear', 'normalizeCopyOptions', 'findCopyOption', 'resolveCopyTarget', 'applyParamValue'])}\napplyParamValue`,
      { svelteComponentSession: null, currentSessionId: 's1', visibleVariant: 1, updateVariantStateStylesheet() {} },
    );
    h.context.applyParamValue = (target, p, val) => {
      target.values[p.id] = val;
      realApply(target, p, val);
    };

    h.api.refreshParamsPanel();
    h.api.openTunePopover();
    const row = h.body.children[0];
    const duelList = row.children[1];
    assert.equal(duelList.children.length, 2);
    h.fire(duelList.children[1], 'click');

    assert.equal(h.context.paramsCurrentValues.headline, 1);
    assert.equal(h1.textContent, 'Design that earns a second look');
    assert.equal(h1.attrs['data-impeccable-copy-orig'], 'Quiet craft, shipped at speed');
    assert.equal(h.variant.attrs['data-p-headline'], '1');
    assert.match(row.children[0].children[1].textContent, /31 chars · 2 lines/);
    assert.equal(h.api.isValidSavedParamValue(param, 1), true);
    assert.equal(h.api.isValidSavedParamValue(param, 9), false);

    h.api.closeTunePopover();
    h.api.openTunePopover();
    assert.equal(h.context.paramsCurrentValues.headline, 1);
  });

  it('prefers explicit copy option values over array index and matches root variant elements', () => {
    const param = {
      id: 'cta',
      kind: 'copy',
      selector: 'h1',
      default: 0,
      options: [
        { value: 1, text: 'First entry with value 1' },
        { value: 0, text: 'Second entry with value 0' },
      ],
    };
    const rootH1 = {
      values: {},
      attrs: {},
      textContent: 'Original',
      matches: (sel) => sel === 'h1',
      querySelector: () => null,
      hasAttribute(k) { return Object.hasOwn(this.attrs, k); },
      setAttribute(k, v) { this.attrs[k] = String(v); },
      removeAttribute(k) { delete this.attrs[k]; },
    };
    const realApply = runInNewContext(
      `${overlayFunctions(['normalizeSpringValue', 'isSpringValue', 'solveSpringLinear', 'normalizeCopyOptions', 'findCopyOption', 'resolveCopyTarget', 'applyParamValue'])}\napplyParamValue`,
      { svelteComponentSession: null, currentSessionId: 's1', visibleVariant: 1, updateVariantStateStylesheet() {} },
    );
    realApply(rootH1, param, 0);
    assert.equal(rootH1.textContent, 'Second entry with value 0');
    assert.equal(rootH1.attrs['data-impeccable-copy-orig'], 'Original');
  });
});
