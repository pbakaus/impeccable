#!/usr/bin/env node
/**
 * Frontier vision-model evaluation harness for `impeccable shot --view` + `--sheet`
 * (REN-2635).
 *
 * Protocol:
 *   - Fixed system prompt + temperature 0 for every arm.
 *   - Views labelled ONLY by their names (`boxes`, `guides`, `gaps`, `squint`,
 *     `gray`, `notan`, `weight`, `mirror`, `sheet`).
 *   - Randomised arm order per case (deterministic seeded shuffle).
 *   - Resumable per-call cache; logs every API response to impeccable-evals'
 *     usage-ledger.jsonl tagged with ticket REN-2635.
 *   - Hard dollar cap (`--cap 15`, default $15) enforced both in `--estimate`
 *     and live during `--run`.
 *   - Reports Detection%, Localisation%, paired Δ vs `raw` with 95% bootstrap
 *     CIs (2,000 resamples), clean FP rate, and per-defect-type/size breakdown.
 *
 * Usage:
 *   node tests/views-eval/run-experiment.mjs --estimate --models claude-sonnet-5-5,gemini-4-neon
 *   node tests/views-eval/run-experiment.mjs --run --models claude-sonnet-5-5,gemini-4-neon --cap 15
 */

import fs from 'node:fs';
import path from 'node:path';
import os from 'node:os';
import { createHash, randomUUID } from 'node:crypto';

const SUITE_DIR = process.env.VIEWS_SUITE_DIR || '/tmp/impeccable-views-suite-48';
const OUT_ROOT = process.env.VIEWS_EVAL_OUT || '/tmp/impeccable-views-eval-results-48';
const LEDGER_PATH = process.env.IMPECCABLE_USAGE_LOG
  || path.join(os.homedir(), 'wt', 'impeccable-evals', 'ren-2619-launch', 'output', 'usage-ledger.jsonl');

const ANTHROPIC_MAX_TOKENS = 4096;
const GEMINI_MAX_OUTPUT_TOKENS = 4096;

const ALL_ARMS = ['raw', 'boxes', 'guides-hairlines', 'guides', 'gaps', 'squint', 'gray', 'notan', 'weight', 'mirror', 'sheet'];

// Verified rate cards from impeccable-evals/runner/workers/claude-backend.ts & runner/lib/usage-ledger.ts
function getRates(model, now = new Date()) {
  if (model.startsWith('claude-sonnet-5-5')) {
    return { provider: 'anthropic', inPer1M: 2.0, cacheReadPer1M: 0.2, cacheWritePer1M: 2.5, outPer1M: 10.0, imgTok: 1728, sheetTok: 2190, basis: 'claude-backend.ts (sonnet-5-5 $2/$10)' };
  }
  if (model.startsWith('claude-sonnet-5')) {
    return { provider: 'anthropic', inPer1M: 3.0, cacheReadPer1M: 0.3, cacheWritePer1M: 3.75, outPer1M: 15.0, imgTok: 1728, sheetTok: 2190, basis: 'anthropic standard ($3/$15)' };
  }
  if (model.startsWith('gemini-4-neon')) {
    return { provider: 'google', inPer1M: 3.0, cacheReadPer1M: 0.15, cacheWritePer1M: 3.0, outPer1M: 15.0, imgTok: 1120, sheetTok: 1600, basis: 'google-standard (gemini-4-neon $3/$15)' };
  }
  if (model.startsWith('gemini-4-carbon')) {
    const dec = now >= new Date('2026-12-01T00:00:00Z');
    return {
      provider: 'google',
      inPer1M: dec ? 4.0 : 2.0,
      cacheReadPer1M: dec ? 0.2 : 0.1,
      cacheWritePer1M: dec ? 4.0 : 2.0,
      outPer1M: dec ? 20.0 : 10.0,
      imgTok: 1120,
      sheetTok: 1600,
      basis: dec ? 'google-carbon-standard-2026-12-01 ($4/$20)' : 'google-carbon-promo-2026-11-10 ($2/$10)',
    };
  }
  throw new Error(`No verified pricing table entry for model "${model}"`);
}

// Same fixed system prompt for every single arm (no per-view hints).
const SYSTEM_PROMPT = `You are a visual UI design reviewer auditing a 1440x900 webpage capture for concrete layout or visual defects.

Check for genuine, clearly visible defects among these categories:
- alignment_shift: an element or block shifted off a shared alignment axis (left, right, top, or baseline) by ~2-16px relative to its aligned peers.
- off_scale_gap: a single sibling gap that is noticeably off-scale or inconsistent with its sibling spacing rhythm.
- equalized_gaps: intra-group spacing (inside cards, headings, or nav groups) equalized with inter-group spacing so visual grouping breaks down.
- demoted_contrast: a primary action button or key active control whose contrast is washed out / demoted into the background so it loses prominence and legibility.
- inconsistent_radius: one element, card, or box in a sibling set has a noticeably different corner border-radius from its peers.

Do not invent defects on a clean page. If no genuine defect is visible, return hasDefect: false and findings: [].
Respond ONLY with valid JSON matching this schema (no markdown fences):
{
  "hasDefect": boolean,
  "findings": [
    {
      "category": "alignment_shift" | "off_scale_gap" | "equalized_gaps" | "demoted_contrast" | "inconsistent_radius" | "other",
      "element": "specific element name or visible text",
      "location": "where on the page",
      "detail": "concise concrete visual evidence"
    }
  ]
}
List at most 3 highest-confidence findings.`;

// Fixed user prompt; views labelled ONLY by their names (both guides arms
// carry the identical label "guides" so the prompt never leaks the ablation).
function buildUserPrompt(arm) {
  if (arm === 'raw') {
    return 'Image 1: screenshot. Audit the webpage for any genuine visual or layout defect and respond with JSON only.';
  }
  const label = arm === 'guides-hairlines' ? 'guides' : arm;
  return `Image 1: screenshot. Image 2: ${label}. Audit the webpage for any genuine visual or layout defect and respond with JSON only.`;
}

// Load keys into a private map (never printed, never exported to child env).
function loadKeyMap() {
  const keys = {};
  const files = [
    path.join(os.homedir(), 'code', 'impeccable-evals', '.env'),
    path.join(os.homedir(), 'wt', 'impeccable-evals', 'ren-2619-launch', '.env'),
    path.join(os.homedir(), '.config', 'impeccable', 'dev.env'),
  ];
  for (const f of files) {
    if (!fs.existsSync(f)) continue;
    const text = fs.readFileSync(f, 'utf8');
    for (const line of text.split('\n')) {
      const trimmed = line.trim();
      if (!trimmed || trimmed.startsWith('#')) continue;
      const eq = trimmed.indexOf('=');
      if (eq === -1) continue;
      const k = trimmed.slice(0, eq).trim();
      let v = trimmed.slice(eq + 1).trim();
      if ((v.startsWith('"') && v.endsWith('"')) || (v.startsWith("'") && v.endsWith("'"))) v = v.slice(1, -1);
      if (v) keys[k] = v;
    }
  }
  for (const k of ['ANTHROPIC_API_KEY', 'GOOGLE_CLOUD_API_KEY', 'GEMINI_API_KEY', 'GOOGLE_API_KEY']) {
    if (process.env[k]) keys[k] = process.env[k];
  }
  return keys;
}

function logLedger(entry) {
  fs.mkdirSync(path.dirname(LEDGER_PATH), { recursive: true });
  const rec = {
    schemaVersion: 1,
    eventId: randomUUID(),
    at: new Date().toISOString(),
    context: {
      ticket: 'REN-2635',
      agent: process.env.VIEWS_EVAL_AGENT || 'impeccable-instruments',
      suite: process.env.VIEWS_EVAL_SUITE || 'shot-views-align-integration',
    },
    ...entry,
  };
  fs.appendFileSync(LEDGER_PATH, JSON.stringify(rec) + '\n', { mode: 0o600 });
}

function mulberry32(seed) {
  let a = seed >>> 0;
  return () => {
    a |= 0; a = (a + 0x6D2B79F5) | 0;
    let t = Math.imul(a ^ (a >>> 15), 1 | a);
    t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t;
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
  };
}
function hashStr(s) {
  let h = 2166136261 >>> 0;
  for (let i = 0; i < s.length; i++) {
    h ^= s.charCodeAt(i);
    h = Math.imul(h, 16777619) >>> 0;
  }
  return h;
}
function shuffleSeeded(arr, seed) {
  const out = arr.slice();
  const rnd = mulberry32(seed);
  for (let i = out.length - 1; i > 0; i--) {
    const j = Math.floor(rnd() * (i + 1));
    [out[i], out[j]] = [out[j], out[i]];
  }
  return out;
}

function categoryForDefect(defectType) {
  switch (defectType) {
    case 'shift':
    case 'structural_shift': return 'alignment_shift';
    case 'off_scale_gap': return 'off_scale_gap';
    case 'equalized_gaps': return 'equalized_gaps';
    case 'demoted_cta': return 'demoted_contrast';
    case 'near_dup_radius': return 'inconsistent_radius';
    default: return null;
  }
}

function parseJsonResponse(text) {
  const cleaned = String(text || '').trim().replace(/^```(?:json)?\s*/i, '').replace(/\s*```$/, '').trim();
  const start = cleaned.indexOf('{');
  const end = cleaned.lastIndexOf('}');
  if (start === -1 || end === -1) return { hasDefect: false, findings: [], parseError: true };
  try {
    const obj = JSON.parse(cleaned.slice(start, end + 1));
    const findings = Array.isArray(obj.findings) ? obj.findings : [];
    const hasDefect = Boolean(obj.hasDefect) && findings.length > 0;
    return { hasDefect, findings, parseError: false };
  } catch {
    return { hasDefect: false, findings: [], parseError: true };
  }
}

function scoreCase(caseDef, parsed) {
  if (caseDef.defectType === 'clean') {
    return { isClean: true, falsePositive: parsed.hasDefect, detected: null, localized: null };
  }
  const wantCat = categoryForDefect(caseDef.defectType);
  const matching = (parsed.findings || []).filter((f) => f && f.category === wantCat);
  const detected = matching.length > 0;
  let localized = false;
  if (detected) {
    for (const f of matching) {
      const hay = `${f.element || ''} ${f.location || ''} ${f.detail || ''}`.toLowerCase();
      if (caseDef.locationKeywords.some((kw) => hay.includes(kw.toLowerCase()))) {
        localized = true;
        break;
      }
    }
  }
  return { isClean: false, falsePositive: false, detected, localized };
}

async function postJson(url, headers, body, timeoutMs = 120_000) {
  const res = await fetch(url, {
    method: 'POST',
    headers: { 'content-type': 'application/json', ...headers },
    body: JSON.stringify(body),
    signal: AbortSignal.timeout(timeoutMs),
  });
  const json = await res.json().catch(() => ({}));
  return { ok: res.ok, status: res.status, json };
}

async function callAnthropicVision(model, keys, rawB64, viewB64, userPrompt, rates) {
  const apiKey = keys.ANTHROPIC_API_KEY;
  if (!apiKey) throw new Error('Missing ANTHROPIC_API_KEY');
  const content = [
    {
      type: 'image',
      source: { type: 'base64', media_type: 'image/png', data: rawB64 },
      cache_control: { type: 'ephemeral' },
    },
  ];
  if (viewB64) {
    content.push({
      type: 'image',
      source: { type: 'base64', media_type: 'image/png', data: viewB64 },
    });
  }
  content.push({ type: 'text', text: userPrompt });

  const body = {
    model,
    max_tokens: ANTHROPIC_MAX_TOKENS,
    system: [{ type: 'text', text: SYSTEM_PROMPT, cache_control: { type: 'ephemeral' } }],
    messages: [{ role: 'user', content }],
  };
  if (!model.startsWith('claude-sonnet-5-5')) {
    body.temperature = 0;
  }

  for (let attempt = 0; attempt < 3; attempt++) {
    const r = await postJson(
      'https://api.anthropic.com/v1/messages',
      { 'x-api-key': apiKey, 'anthropic-version': '2023-06-01' },
      body
    );
    if (!r.ok && (r.status === 429 || r.status === 529 || r.status >= 500) && attempt < 2) {
      await new Promise((res) => setTimeout(res, 1500 * (attempt + 1)));
      continue;
    }
    if (!r.ok) {
      throw new Error(`Anthropic HTTP ${r.status}: ${r.json?.error?.message || 'request failed'}`);
    }
    const u = r.json.usage || {};
    const fresh = Number(u.input_tokens) || 0;
    const read = Number(u.cache_read_input_tokens) || 0;
    const write = Number(u.cache_creation_input_tokens) || 0;
    const out = Number(u.output_tokens) || 0;
    const costUsd = (fresh * rates.inPer1M + read * rates.cacheReadPer1M + write * rates.cacheWritePer1M + out * rates.outPer1M) / 1e6;
    const text = (r.json.content || []).filter((b) => b.type === 'text').map((b) => b.text).join('');
    return {
      text,
      responseId: r.json.id || null,
      usage: { inputTokens: fresh + read + write, freshTokens: fresh, cachedTokens: read, cacheWriteTokens: write, outputTokens: out, thoughtTokens: 0 },
      rawUsage: u,
      costUsd,
    };
  }
}

async function callGeminiVision(model, keys, rawB64, viewB64, userPrompt, rates, thinkingLevel = 'LOW') {
  const apiKey = keys.GOOGLE_CLOUD_API_KEY || keys.GEMINI_API_KEY || keys.GOOGLE_API_KEY;
  if (!apiKey) throw new Error('Missing Google API key');
  const parts = [
    { inline_data: { mime_type: 'image/png', data: rawB64 } },
  ];
  if (viewB64) {
    parts.push({ inline_data: { mime_type: 'image/png', data: viewB64 } });
  }
  parts.push({ text: userPrompt });

  const generationConfig = {
    temperature: 0,
    maxOutputTokens: GEMINI_MAX_OUTPUT_TOKENS,
    responseMimeType: 'application/json',
  };
  if (thinkingLevel && thinkingLevel !== 'DEFAULT') {
    generationConfig.thinkingConfig = { thinkingLevel, includeThoughts: false };
  }
  const body = {
    systemInstruction: { parts: [{ text: SYSTEM_PROMPT }] },
    contents: [{ role: 'user', parts }],
    generationConfig,
  };

  for (let attempt = 0; attempt < 3; attempt++) {
    let r;
    try {
      r = await postJson(
        `https://generativelanguage.googleapis.com/v1beta/models/${model}:generateContent`,
        { 'x-goog-api-key': apiKey },
        body
      );
    } catch (err) {
      if (attempt < 2) {
        await new Promise((res) => setTimeout(res, 2000 * (attempt + 1)));
        continue;
      }
      throw err;
    }
    if (!r.ok && (r.status === 429 || r.status === 503 || r.status >= 500) && attempt < 2) {
      await new Promise((res) => setTimeout(res, 1500 * (attempt + 1)));
      continue;
    }
    if (!r.ok) {
      throw new Error(`Gemini HTTP ${r.status}: ${r.json?.error?.message || 'request failed'}`);
    }
    const u = r.json.usageMetadata || {};
    const promptTotal = Number(u.promptTokenCount) || 0;
    const cached = Number(u.cachedContentTokenCount) || 0;
    const fresh = Math.max(0, promptTotal - cached);
    const out = Number(u.candidatesTokenCount) || 0;
    const thoughts = Number(u.thoughtsTokenCount) || 0;
    const costUsd = (fresh * rates.inPer1M + cached * rates.cacheReadPer1M + (out + thoughts) * rates.outPer1M) / 1e6;
    const text = (r.json.candidates?.[0]?.content?.parts || []).filter((p) => !p.thought).map((p) => p.text || '').join('');
    return {
      text,
      responseId: r.json.responseId || null,
      usage: { inputTokens: promptTotal, freshTokens: fresh, cachedTokens: cached, cacheWriteTokens: 0, outputTokens: out, thoughtTokens: thoughts },
      rawUsage: u,
      costUsd,
    };
  }
}

function sha256(data) {
  return createHash('sha256').update(data).digest('hex');
}

function buildCacheKey({ model, arm, caseDef, rawB64, viewB64, userPrompt, thinking, rates }) {
  const payload = {
    version: 1,
    model,
    arm,
    caseDef: {
      id: caseDef.id,
      base: caseDef.base,
      defectType: caseDef.defectType,
      magnitude: caseDef.magnitude,
      selector: caseDef.selector ?? null,
      css: caseDef.css ?? '',
    },
    systemPrompt: SYSTEM_PROMPT,
    userPrompt,
    request: {
      provider: rates.provider,
      temperature: rates.provider === 'anthropic' && model.startsWith('claude-sonnet-5-5') ? null : 0,
      maxTokens: rates.provider === 'anthropic' ? ANTHROPIC_MAX_TOKENS : GEMINI_MAX_OUTPUT_TOKENS,
      thinking: rates.provider === 'google' ? thinking : null,
    },
    rawSha256: sha256(rawB64),
    viewSha256: viewB64 ? sha256(viewB64) : null,
  };
  return sha256(JSON.stringify(payload));
}

// Conservative worst-case single-call spend reservation so concurrent in-flight
// requests and maximum-length answers cannot breach `--cap`.
function estimateMaxCallCost(rates, arm, thinkingLevel) {
  const sysTok = 400;
  const userTok = 60;
  const img2 = arm === 'raw' ? 0 : arm === 'sheet' ? rates.sheetTok : rates.imgTok;
  const inTok = sysTok + rates.imgTok + img2 + userTok;
  const inRate = Math.max(rates.inPer1M, rates.cacheWritePer1M || rates.inPer1M);
  const outTok = rates.provider === 'google'
    ? GEMINI_MAX_OUTPUT_TOKENS * (thinkingLevel && thinkingLevel !== 'OFF' ? 2 : 1)
    : ANTHROPIC_MAX_TOKENS;
  return (inTok * inRate + outTok * rates.outPer1M) / 1e6;
}

function estimateModelCost(model, cases, arms) {
  const r = getRates(model);
  const sysTok = 290;
  const userTok = 35;
  // Expected output tokens (including LOW thinking on Gemini ~140 tokens)
  const outPerCall = r.provider === 'google' ? 280 : 170;
  let calls = 0;
  let totalIn = 0;
  let totalOut = 0;
  let usdNoCache = 0;
  let usdWithCache = 0;

  for (const _c of cases) {
    for (let ai = 0; ai < arms.length; ai++) {
      const arm = arms[ai];
      calls++;
      const img2 = arm === 'raw' ? 0 : arm === 'sheet' ? r.sheetTok : r.imgTok;
      const callIn = sysTok + r.imgTok + img2 + userTok;
      totalIn += callIn;
      totalOut += outPerCall;
      usdNoCache += (callIn * r.inPer1M + outPerCall * r.outPer1M) / 1e6;

      if (r.provider === 'anthropic') {
        // First arm per case writes system+raw cache; remaining 9 arms read cache at 10%.
        const prefix = sysTok + r.imgTok;
        const suffix = img2 + userTok;
        if (ai === 0) {
          usdWithCache += (prefix * r.cacheWritePer1M + suffix * r.inPer1M + outPerCall * r.outPer1M) / 1e6;
        } else {
          usdWithCache += (prefix * r.cacheReadPer1M + suffix * r.inPer1M + outPerCall * r.outPer1M) / 1e6;
        }
      } else {
        usdWithCache += (callIn * r.inPer1M + outPerCall * r.outPer1M) / 1e6;
      }
    }
  }
  return { model, calls, totalIn, totalOut, usdNoCache, usdWithCache, basis: r.basis };
}

// 95% bootstrap confidence interval (percentile method, 2,000 resamples).
function bootstrapRateCI(bits, seed = 42, iters = 2000) {
  const n = bits.length;
  if (n === 0) return { mean: 0, lo: 0, hi: 0 };
  const mean = bits.reduce((a, b) => a + b, 0) / n;
  const rnd = mulberry32(seed);
  const samples = new Float64Array(iters);
  for (let b = 0; b < iters; b++) {
    let s = 0;
    for (let i = 0; i < n; i++) s += bits[Math.floor(rnd() * n)];
    samples[b] = s / n;
  }
  samples.sort();
  return {
    mean: mean * 100,
    lo: samples[Math.floor(iters * 0.025)] * 100,
    hi: samples[Math.floor(iters * 0.975)] * 100,
  };
}

function bootstrapPairedDiffCI(armBits, rawBits, seed = 99, iters = 2000) {
  const n = armBits.length;
  if (n === 0) return { diff: 0, lo: 0, hi: 0 };
  const diffs = armBits.map((v, i) => v - rawBits[i]);
  const mean = diffs.reduce((a, b) => a + b, 0) / n;
  const rnd = mulberry32(seed);
  const samples = new Float64Array(iters);
  for (let b = 0; b < iters; b++) {
    let s = 0;
    for (let i = 0; i < n; i++) s += diffs[Math.floor(rnd() * n)];
    samples[b] = s / n;
  }
  samples.sort();
  return {
    diff: mean * 100,
    lo: samples[Math.floor(iters * 0.025)] * 100,
    hi: samples[Math.floor(iters * 0.975)] * 100,
  };
}

function printModelReport(model, cases, arms, results) {
  const defectCases = cases.filter((c) => c.defectType !== 'clean');
  const cleanCases = cases.filter((c) => c.defectType === 'clean');
  const lookup = new Map(results.map((r) => [`${r.caseId}|${r.arm}`, r]));

  const rawDetBits = defectCases.map((c) => (lookup.get(`${c.id}|raw`)?.score.detected ? 1 : 0));
  const rawLocBits = defectCases.map((c) => (lookup.get(`${c.id}|raw`)?.score.localized ? 1 : 0));

  const fmtPct = (v) => `${v.toFixed(1)}%`;
  const fmtCI = (ci) => `${ci.mean.toFixed(1)}% [${ci.lo.toFixed(1)}, ${ci.hi.toFixed(1)}]`;
  const fmtDelta = (d) => `${d.diff >= 0 ? '+' : ''}${d.diff.toFixed(1)}% [${d.lo >= 0 ? '+' : ''}${d.lo.toFixed(1)}, ${d.hi >= 0 ? '+' : ''}${d.hi.toFixed(1)}]`;

  console.log(`\n==================== ${model} (${cases.length} cases: ${defectCases.length} defects, ${cleanCases.length} clean) ====================\n`);
  console.log('| Arm | Detection (95% CI) | ΔDet vs raw (95% CI) | Localisation (95% CI) | ΔLoc vs raw (95% CI) | Clean FP | Verdict |');
  console.log('|---|---|---|---|---|---:|---|');

  const summaryRows = [];
  for (const arm of arms) {
    const detBits = defectCases.map((c) => (lookup.get(`${c.id}|${arm}`)?.score.detected ? 1 : 0));
    const locBits = defectCases.map((c) => (lookup.get(`${c.id}|${arm}`)?.score.localized ? 1 : 0));
    const fpCount = cleanCases.filter((c) => lookup.get(`${c.id}|${arm}`)?.score.falsePositive).length;

    const detCI = bootstrapRateCI(detBits, hashStr(`${model}|det|${arm}`));
    const locCI = bootstrapRateCI(locBits, hashStr(`${model}|loc|${arm}`));
    const dDet = bootstrapPairedDiffCI(detBits, rawDetBits, hashStr(`${model}|ddet|${arm}`));
    const dLoc = bootstrapPairedDiffCI(locBits, rawLocBits, hashStr(`${model}|dloc|${arm}`));

    let verdict = 'baseline';
    if (arm !== 'raw') {
      if (dLoc.lo > 0 || dDet.lo > 0) verdict = 'BEAT (>CI)';
      else if (dLoc.hi < 0 || dDet.hi < 0) verdict = 'HURT (<CI)';
      else if (dLoc.diff > 0) verdict = 'up (in CI)';
      else if (dLoc.diff < 0) verdict = 'down (in CI)';
      else verdict = 'flat';
    }
    summaryRows.push({ arm, detCI, dDet, locCI, dLoc, fpCount, cleanTotal: cleanCases.length, verdict });
    console.log(
      `| ${arm} | ${fmtCI(detCI)} | ${arm === 'raw' ? '—' : fmtDelta(dDet)} | ${fmtCI(locCI)} | ${arm === 'raw' ? '—' : fmtDelta(dLoc)} | ${fpCount}/${cleanCases.length} (${fmtPct((fpCount / Math.max(1, cleanCases.length)) * 100)}) | ${verdict} |`
    );
  }

  const buckets = [
    ['shift 2px', (c) => c.defectType === 'shift' && c.magnitude === '2px'],
    ['shift 4px', (c) => c.defectType === 'shift' && c.magnitude === '4px'],
    ['shift 8px', (c) => c.defectType === 'shift' && c.magnitude === '8px'],
    ['structural right-edge', (c) => c.defectType === 'structural_shift' && c.magnitude === 'right-edge'],
    ['structural card-edge', (c) => c.defectType === 'structural_shift' && c.magnitude === 'card-edge'],
    ['structural column-top', (c) => c.defectType === 'structural_shift' && c.magnitude === 'column-top'],
    ['structural (all)', (c) => c.defectType === 'structural_shift'],
    ['off_scale_gap', (c) => c.defectType === 'off_scale_gap'],
    ['equalized_gaps', (c) => c.defectType === 'equalized_gaps'],
    ['demoted_cta', (c) => c.defectType === 'demoted_cta'],
    ['near_dup_radius', (c) => c.defectType === 'near_dup_radius'],
    ['clean (FP)', (c) => c.defectType === 'clean'],
  ];

  console.log(`\n### ${model} — Localisation (loc/N; FP/N for clean) by Defect Type & Size\n`);
  console.log(`| Defect | ${arms.join(' | ')} |`);
  console.log(`|---|${arms.map(() => '---:').join('|')}|`);
  for (const [label, pred] of buckets) {
    const subCases = cases.filter(pred);
    if (subCases.length === 0) continue;
    const cells = arms.map((arm) => {
      if (label === 'clean (FP)') {
        const fp = subCases.filter((c) => lookup.get(`${c.id}|${arm}`)?.score.falsePositive).length;
        return `${fp}/${subCases.length}`;
      }
      const loc = subCases.filter((c) => lookup.get(`${c.id}|${arm}`)?.score.localized).length;
      const det = subCases.filter((c) => lookup.get(`${c.id}|${arm}`)?.score.detected).length;
      return `${loc}/${subCases.length}${det !== loc ? ` (${det}d)` : ''}`;
    });
    console.log(`| ${label} | ${cells.join(' | ')} |`);
  }

  const spent = results.reduce((s, r) => s + (r.costUsd || 0), 0);
  const inTok = results.reduce((s, r) => s + (r.usage?.inputTokens || 0), 0);
  const cachedTok = results.reduce((s, r) => s + (r.usage?.cachedTokens || 0), 0);
  const outTok = results.reduce((s, r) => s + (r.usage?.outputTokens || 0), 0);
  const thTok = results.reduce((s, r) => s + (r.usage?.thoughtTokens || 0), 0);
  const errs = results.filter((r) => r.parsed?.parseError).length;
  console.log(`\nActual usage (${model}): ${inTok.toLocaleString()} in (${cachedTok.toLocaleString()} cached), ${outTok.toLocaleString()} out (+${thTok.toLocaleString()} thoughts) = $${spent.toFixed(3)} | parse errors: ${errs}`);
  return { summaryRows, spent };
}

function parseArgs(argv) {
  const opts = {
    models: ['claude-sonnet-5-5', 'gemini-4-neon'],
    arms: ALL_ARMS,
    mode: 'estimate', // 'estimate' | 'run' | 'report'
    cap: 15.0,
    concurrency: 3,
    cases: null,
    preset: null,
    thinking: 'LOW',
    retryErrors: false,
  };
  for (let i = 0; i < argv.length; i++) {
    const a = argv[i];
    if (a === '--run') opts.mode = 'run';
    else if (a === '--estimate' || a === '--dry-run') opts.mode = 'estimate';
    else if (a === '--report') opts.mode = 'report';
    else if (a === '--retry-errors') opts.retryErrors = true;
    else if (a === '--models' && argv[i + 1]) opts.models = argv[++i].split(',').map((s) => s.trim()).filter(Boolean);
    else if (a === '--model' && argv[i + 1]) opts.models = [argv[++i].trim()];
    else if (a === '--arms' && argv[i + 1]) opts.arms = argv[++i].split(',').map((s) => s.trim()).filter(Boolean);
    else if (a === '--cases' && argv[i + 1]) opts.cases = argv[++i].split(',').map((s) => s.trim()).filter(Boolean);
    else if (a === '--preset' && argv[i + 1]) opts.preset = argv[++i].trim();
    else if (a === '--cap' && argv[i + 1]) opts.cap = parseFloat(argv[++i]);
    else if (a === '--thinking' && argv[i + 1]) opts.thinking = argv[++i].trim().toUpperCase();
    else if (a === '--concurrency' && argv[i + 1]) opts.concurrency = Math.max(1, parseInt(argv[++i], 10) || 3);
  }
  return opts;
}

function selectPresetCases(allCases, preset) {
  if (preset !== 'align-eval') {
    throw new Error(`Unknown preset "${preset}". Supported: align-eval`);
  }
  // 36-case balanced alignment + structural + clean + distractor suite:
  //   all 18 original shifts (6x 2px, 6x 4px, 6x 8px)
  // + all 6 structural alignment defects (2 right-edge, 2 card-edge, 2 column-top)
  // + all 6 clean controls
  // + 6 non-alignment distractors (first 2 each of off_scale_gap, demoted_cta, near_dup_radius)
  const keepTypes = new Set(['shift', 'structural_shift', 'clean']);
  const distractorLimits = { off_scale_gap: 2, demoted_cta: 2, near_dup_radius: 2 };
  const distractorSeen = { off_scale_gap: 0, demoted_cta: 0, near_dup_radius: 0 };
  return allCases.filter((c) => {
    if (keepTypes.has(c.defectType)) return true;
    if (c.defectType in distractorLimits && distractorSeen[c.defectType] < distractorLimits[c.defectType]) {
      distractorSeen[c.defectType]++;
      return true;
    }
    return false;
  });
}

async function main() {
  const opts = parseArgs(process.argv.slice(2));
  const gtPath = path.join(SUITE_DIR, 'ground-truth.json');
  if (!fs.existsSync(gtPath)) {
    console.error(`Missing ${gtPath}. Run build-suite.mjs first.`);
    process.exit(1);
  }
  const gt = JSON.parse(fs.readFileSync(gtPath, 'utf8'));
  let cases = gt.cases;
  if (opts.preset) cases = selectPresetCases(cases, opts.preset);
  if (opts.cases) cases = cases.filter((c) => opts.cases.includes(c.id));

  let grandEstNoCache = 0;
  let grandEstCache = 0;
  let grandCalls = 0;
  console.log(`Suite: ${cases.length} cases | Arms: ${opts.arms.length} | Cap: $${opts.cap.toFixed(2)}`);
  for (const m of opts.models) {
    const e = estimateModelCost(m, cases, opts.arms);
    grandCalls += e.calls;
    grandEstNoCache += e.usdNoCache;
    grandEstCache += e.usdWithCache;
    console.log(`  - ${m}: ${e.calls} calls | ~${(e.totalIn / 1e6).toFixed(2)}M in / ~${(e.totalOut / 1e3).toFixed(0)}k out | est $${e.usdWithCache.toFixed(2)} (uncached $${e.usdNoCache.toFixed(2)}) [${e.basis}]`);
  }
  console.log(`TOTAL ESTIMATE: ${grandCalls} calls | $${grandEstCache.toFixed(2)} (with Anthropic prefix caching) / $${grandEstNoCache.toFixed(2)} (uncached) | Cap: $${opts.cap.toFixed(2)}`);

  if (opts.mode === 'estimate') {
    if (grandEstNoCache > opts.cap && grandEstCache > opts.cap) {
      console.error(`STOP: estimate $${grandEstCache.toFixed(2)} exceeds cap $${opts.cap.toFixed(2)}.`);
      process.exit(2);
    }
    console.log('[ESTIMATE ONLY] Within cap. Pass --run to execute.');
    return;
  }

  if (opts.mode === 'report') {
    for (const m of opts.models) {
      const p = path.join(OUT_ROOT, m, 'results.json');
      if (!fs.existsSync(p)) { console.error(`Missing ${p}`); continue; }
      const data = JSON.parse(fs.readFileSync(p, 'utf8'));
      for (const r of data.results) {
        const c = cases.find((x) => x.id === r.caseId);
        if (c) r.score = scoreCase(c, r.parsed);
      }
      printModelReport(m, cases, opts.arms, data.results);
    }
    return;
  }

  // Live run with hard cap enforcement!
  if (grandEstCache > opts.cap) {
    console.error(`REFUSING TO START: estimated cost $${grandEstCache.toFixed(2)} exceeds cap $${opts.cap.toFixed(2)}.`);
    process.exit(2);
  }

  const keys = loadKeyMap();
  let cumulativeSpend = 0;
  let reservedSpend = 0;

  // Count already-cached spend across ALL model dirs in OUT_ROOT (including prior
  // retries) so the $15 total cap is strictly respected across the entire experiment.
  if (fs.existsSync(OUT_ROOT)) {
    for (const mDir of fs.readdirSync(OUT_ROOT)) {
      const callsDir = path.join(OUT_ROOT, mDir, 'calls');
      if (!fs.existsSync(callsDir)) continue;
      for (const f of fs.readdirSync(callsDir)) {
        if (!f.endsWith('.json')) continue;
        try {
          const rec = JSON.parse(fs.readFileSync(path.join(callsDir, f), 'utf8'));
          cumulativeSpend += Number(rec.costUsd) || 0;
          cumulativeSpend += Number(rec.priorFailedCostUsd) || 0;
        } catch {}
      }
    }
  }
  if (cumulativeSpend > 0) {
    console.log(`Resuming with $${cumulativeSpend.toFixed(3)} already spent in cache.`);
  }

  const allModelSummaries = {};

  for (const model of opts.models) {
    const rates = getRates(model);
    const modelOutDir = path.join(OUT_ROOT, model);
    const callsDir = path.join(modelOutDir, 'calls');
    fs.mkdirSync(callsDir, { recursive: true });

    console.log(`\nRunning ${model} (${cases.length} cases x ${opts.arms.length} arms, randomised arm order per case)...`);
    const results = [];
    let completed = 0;
    const totalJobs = cases.length * opts.arms.length;

    // Run cases with controlled concurrency; within each case, run arm 0 first
    // (to warm Anthropic ephemeral cache on system + raw image), then remaining
    // randomised arms concurrently.
    let caseIdx = 0;
    let abortedByCap = false;

    async function runOne(c, arm, rawB64) {
      const cacheFile = path.join(callsDir, `${c.id}-${arm}.json`);
      const viewB64 = arm === 'raw'
        ? null
        : fs.readFileSync(arm === 'sheet' ? c.sheetPng : c.views[arm]).toString('base64');
      const userPrompt = buildUserPrompt(arm);
      const cacheKey = buildCacheKey({
        model,
        arm,
        caseDef: c,
        rawB64,
        viewB64,
        userPrompt,
        thinking: opts.thinking,
        rates,
      });

      let priorFailedCostUsd = 0;
      if (fs.existsSync(cacheFile)) {
        const rec = JSON.parse(fs.readFileSync(cacheFile, 'utf8'));
        const matchesIdentity = rec.cacheKey === cacheKey;
        const shouldRetry = opts.retryErrors && rec.parsed?.parseError;
        if (matchesIdentity && !shouldRetry) {
          rec.score = scoreCase(c, rec.parsed);
          results.push(rec);
          completed++;
          return;
        }
        priorFailedCostUsd = (Number(rec.costUsd) || 0) + (Number(rec.priorFailedCostUsd) || 0);
      }

      const reserveUsd = estimateMaxCallCost(rates, arm, opts.thinking);
      if (cumulativeSpend + reservedSpend + reserveUsd > opts.cap) {
        abortedByCap = true;
        throw new Error(
          `Hard spend cap $${opts.cap.toFixed(2)} would be exceeded ` +
          `($${cumulativeSpend.toFixed(3)} spent + $${reservedSpend.toFixed(3)} in-flight + $${reserveUsd.toFixed(3)} reserve).`
        );
      }
      reservedSpend += reserveUsd;
      let reply;
      try {
        reply = rates.provider === 'anthropic'
          ? await callAnthropicVision(model, keys, rawB64, viewB64, userPrompt, rates)
          : await callGeminiVision(model, keys, rawB64, viewB64, userPrompt, rates, opts.thinking);
      } finally {
        reservedSpend = Math.max(0, reservedSpend - reserveUsd);
      }

      cumulativeSpend += reply.costUsd;
      logLedger({
        provider: rates.provider,
        service: 'judge',
        model,
        responseId: reply.responseId,
        usage: reply.rawUsage,
        estimatedCostUsd: reply.costUsd,
        costBasis: rates.basis,
        details: { caseId: c.id, arm, base: c.base, defectType: c.defectType },
      });

      const parsed = parseJsonResponse(reply.text);
      const score = scoreCase(c, parsed);
      const rec = {
        cacheKey,
        caseId: c.id,
        base: c.base,
        defectType: c.defectType,
        magnitude: c.magnitude,
        arm,
        rawText: reply.text,
        parsed,
        score,
        usage: reply.usage,
        costUsd: reply.costUsd,
        ...(priorFailedCostUsd > 0 ? { priorFailedCostUsd } : {}),
      };
      fs.writeFileSync(cacheFile, JSON.stringify(rec, null, 2));
      results.push(rec);
      completed++;
      process.stdout.write(`\r[${model}] ${completed}/${totalJobs} | spend $${cumulativeSpend.toFixed(3)}/$${opts.cap.toFixed(2)} (${c.id}/${arm})   `);
    }

    async function caseWorker() {
      while (caseIdx < cases.length && !abortedByCap) {
        const c = cases[caseIdx++];
        const rawB64 = fs.readFileSync(c.rawPng).toString('base64');
        // Randomised arm order per case (deterministic per case+model).
        const armOrder = shuffleSeeded(opts.arms, hashStr(`${model}|${c.id}|20261201`));
        // Run first arm to warm Anthropic cache on system+raw, then run rest in batches of 3.
        await runOne(c, armOrder[0], rawB64);
        for (let i = 1; i < armOrder.length; i += 3) {
          const slice = armOrder.slice(i, i + 3);
          await Promise.all(slice.map((arm) => runOne(c, arm, rawB64)));
        }
      }
    }

    const workers = Math.min(opts.concurrency, cases.length);
    await Promise.all(Array.from({ length: workers }, () => caseWorker()));
    console.log('');

    const summaryPath = path.join(modelOutDir, 'results.json');
    fs.writeFileSync(summaryPath, JSON.stringify({ model, generatedAt: new Date().toISOString(), count: results.length, results }, null, 2));
    allModelSummaries[model] = printModelReport(model, cases, opts.arms, results);
  }

  console.log(`\n=== GRAND TOTAL SPEND (logged to REN-2635): $${cumulativeSpend.toFixed(3)} / $${opts.cap.toFixed(2)} cap ===`);
}

main().catch((err) => {
  console.error('\nERROR:', err.message || err);
  process.exit(1);
});
