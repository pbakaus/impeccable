#!/usr/bin/env node
/**
 * $0 High-Power Planted-Defect Suite Builder (48 cases across 7 clean base pages).
 *
 * 6 cases per defect type & magnitude + 6 clean controls = 48 cases:
 *   - shift 2px (6)
 *   - shift 4px (6)
 *   - shift 8px (6)
 *   - off_scale_gap (6)
 *   - equalized_gaps (6)
 *   - demoted_cta (6)
 *   - near_dup_radius (6)
 *   - clean controls (6)
 *
 * Base pages (7 distinct clean surfaces: 4 Paul-marked-clean wave-1 pages + 3
 * clean repo UI fixtures covering Persuade, Operate, and Read; light + dark):
 *   landing, pricing, settings, p08, p09, p10, p12
 *
 * Renders raw 1440x900 PNG + all 8 full-size views + labelled contact sheet
 * via our source-built `impeccable shot --view all --sheet` and writes exact
 * ground truth to `ground-truth.json`.
 */

import fs from 'node:fs';
import http from 'node:http';
import os from 'node:os';
import path from 'node:path';
import { execFile } from 'node:child_process';
import { promisify } from 'node:util';
import { fileURLToPath } from 'node:url';

const execFileAsync = promisify(execFile);

const __dirname = path.dirname(fileURLToPath(import.meta.url));
const REPO_ROOT = path.resolve(__dirname, '..', '..');

function parseCliFlag(name) {
  const argv = process.argv.slice(2);
  for (let i = 0; i < argv.length; i++) {
    if (argv[i] === name && argv[i + 1]) return argv[i + 1];
    if (argv[i].startsWith(`${name}=`)) return argv[i].slice(name.length + 1);
  }
  return null;
}

const OUT_ROOT = process.env.VIEWS_SUITE_DIR || '/tmp/impeccable-views-suite-48';
const BIN = process.env.IMPECCABLE_BIN || '/tmp/impeccable-views-target/release/impeccable';
const SCRATCH_HOME = process.env.IMPECCABLE_HOME || '/tmp/impeccable-views-home';
const WAVE1_BASE = parseCliFlag('--wave1-dir')
  || process.env.VIEWS_WAVE1_DIR
  || path.join(os.homedir(), 'wt', 'impeccable-evals', 'ren-2619-launch', 'output', 'runs');

const BASES = {
  landing: { html: path.join(REPO_ROOT, 'tests/fixtures/views/clean-landing.html'), http: false },
  pricing: { html: path.join(REPO_ROOT, 'tests/fixtures/views/clean-pricing.html'), http: false },
  settings: { html: path.join(REPO_ROOT, 'tests/fixtures/views/clean-settings.html'), http: false },
  p08: { html: path.join(WAVE1_BASE, 'baseline-ren2619-w1-gemini-4-neon/google/canonical-full/tasks/skill-off__11-analytics-dashboard/dist/index.html'), http: true },
  p09: { html: path.join(WAVE1_BASE, 'baseline-ren2619-w1-claude-fable-5-2/anthropic/canonical-full/tasks/skill-off__11-analytics-dashboard/index.html'), http: false },
  p10: { html: path.join(WAVE1_BASE, 'baseline-ren2619-w1-gemini-4-neon/google/canonical-full/tasks/skill-competitor__24-docs-site/index.html'), http: false },
  p12: { html: path.join(WAVE1_BASE, 'baseline-ren2619-w1-claude-fable-5-2/anthropic/canonical-full/tasks/skill-off__24-docs-site/index.html'), http: false },
};

// Seeded deterministic PRNG (Mulberry32) so page/case ordering is randomized reproducibly.
function mulberry32(seed) {
  let a = seed >>> 0;
  return () => {
    a |= 0; a = (a + 0x6D2B79F5) | 0;
    let t = Math.imul(a ^ (a >>> 15), 1 | a);
    t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t;
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
  };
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

const RAW_CASES = [
  // ===================== SHIFT 2PX (6) =====================
  {
    base: 'landing', defectType: 'shift', magnitude: '2px',
    selector: '.hero-lead', css: '.hero-lead { margin-left: 2px !important; }',
    locationKeywords: ['hero', 'lead', 'subtitle', 'paragraph', 'ingest', 'left'],
    summary: 'Hero subtitle paragraph shifted 2px right off hero left edge.',
  },
  {
    base: 'pricing', defectType: 'shift', magnitude: '2px',
    selector: '.hero-sub', css: '.hero-sub { margin-left: 2px !important; }',
    locationKeywords: ['hero', 'subtitle', 'paragraph', 'pay by retained', 'heading', 'left'],
    summary: 'Pricing hero subtitle shifted 2px right off hero left alignment axis.',
  },
  {
    base: 'settings', defectType: 'shift', magnitude: '2px',
    selector: '#card-retention', css: '#card-retention { margin-left: 2px !important; }',
    locationKeywords: ['retention', 'notification', 'second', 'card', 'middle', 'left'],
    summary: 'Retention & notifications card shifted 2px right off main column left edge.',
  },
  {
    base: 'p08', defectType: 'shift', magnitude: '2px',
    selector: '.golden-ribbon .kpi-cell:nth-child(3) .kpi-primary',
    css: '.golden-ribbon .kpi-cell:nth-child(3) .kpi-primary { transform: translateY(2px) !important; display: inline-block; }',
    locationKeywords: ['error rate', '1.84', 'kpi', 'third', 'ribbon', 'metric', 'baseline', 'vertical'],
    summary: 'Error rate KPI figure (1.84%) shifted 2px down off the KPI row baseline.',
  },
  {
    base: 'p10', defectType: 'shift', magnitude: '2px',
    selector: '.doc-summary', css: '.doc-summary { margin-left: 2px !important; }',
    locationKeywords: ['summary', 'intro', 'paragraph', 'brinepool', 'main', 'left'],
    summary: 'Brinepool intro summary paragraph shifted 2px right off main column left edge.',
  },
  {
    base: 'p12', defectType: 'shift', magnitude: '2px',
    selector: '#quickstart > h2', css: '#quickstart > h2 { margin-left: 2px !important; }',
    locationKeywords: ['quickstart', 'heading', 'h2', 'main', 'column', 'left'],
    summary: 'Quickstart heading shifted 2px right off main reading column left axis.',
  },

  // ===================== SHIFT 4PX (6) =====================
  {
    base: 'landing', defectType: 'shift', magnitude: '4px',
    selector: '.hero-actions', css: '.hero-actions { margin-left: 4px !important; }',
    locationKeywords: ['cta', 'button', 'start free trial', 'hero', 'action', 'left'],
    summary: 'Hero CTA button row shifted 4px right off hero left edge.',
  },
  {
    base: 'pricing', defectType: 'shift', magnitude: '4px',
    selector: '#plan-growth', css: '#plan-growth { transform: translateY(4px) !important; }',
    locationKeywords: ['growth', 'middle', 'second', 'featured', 'card', 'plan', 'down', 'vertical', 'top'],
    summary: 'Middle Growth pricing card shifted 4px downward out of row alignment.',
  },
  {
    base: 'settings', defectType: 'shift', magnitude: '4px',
    selector: '.page-head p', css: '.page-head p { margin-left: 4px !important; }',
    locationKeywords: ['general settings', 'subtitle', 'manage workspace', 'header', 'left'],
    summary: 'General settings subtitle shifted 4px right off the page heading left edge.',
  },
  {
    base: 'p09', defectType: 'shift', magnitude: '4px',
    selector: '.topbar .nav a:nth-child(3)',
    css: '.topbar .nav a:nth-child(3) { transform: translateY(4px) !important; display: inline-block; }',
    locationKeywords: ['traces', 'nav', 'topbar', 'header', 'navigation', 'link', 'down', 'vertical'],
    summary: 'Topbar navigation link "Traces" shifted 4px downward off the nav baseline.',
  },
  {
    base: 'p10', defectType: 'shift', magnitude: '4px',
    selector: '.install-strip', css: '.install-strip { margin-left: 4px !important; }',
    locationKeywords: ['install', 'pip', 'strip', 'command', 'main', 'left'],
    summary: 'pip install brinepool command strip shifted 4px right off main column left edge.',
  },
  {
    base: 'p12', defectType: 'shift', magnitude: '4px',
    selector: '#install', css: '#install { margin-left: 4px !important; }',
    locationKeywords: ['install', 'heading', 'h3', 'quickstart', 'main', 'left'],
    summary: 'Install subheading shifted 4px right off reading column left edge.',
  },

  // ===================== SHIFT 8PX (6) =====================
  {
    base: 'landing', defectType: 'shift', magnitude: '8px',
    selector: '#card-2', css: '#card-2 { transform: translateY(8px) !important; }',
    locationKeywords: ['card', 'middle', 'second', 'diagnosis', 'diff deploys', 'down', 'vertical'],
    summary: 'Middle feature card ("Diff deploys side by side") shifted 8px downward.',
  },
  {
    base: 'pricing', defectType: 'shift', magnitude: '8px',
    selector: '#plan-enterprise', css: '#plan-enterprise { transform: translateY(8px) !important; }',
    locationKeywords: ['enterprise', 'third', 'right', 'card', 'plan', 'down', 'vertical'],
    summary: 'Right-hand Enterprise pricing card shifted 8px downward out of row alignment.',
  },
  {
    base: 'settings', defectType: 'shift', magnitude: '8px',
    selector: '#toggle-2', css: '#toggle-2 { margin-left: 8px !important; }',
    locationKeywords: ['deploy marker', 'second', 'middle', 'toggle', 'row', 'retention', 'left'],
    summary: 'Second notification row ("Deploy marker annotations") shifted 8px right.',
  },
  {
    base: 'p08', defectType: 'shift', magnitude: '8px',
    selector: '.golden-ribbon .kpi-cell:nth-child(2)',
    css: '.golden-ribbon .kpi-cell:nth-child(2) { transform: translateY(8px) !important; }',
    locationKeywords: ['latency', 'p99', '842ms', 'second', 'kpi', 'card', 'ribbon', 'down'],
    summary: 'Second KPI cell (Latency P99 842ms) shifted 8px downward out of the KPI ribbon.',
  },
  {
    base: 'p10', defectType: 'shift', magnitude: '8px',
    selector: '.pipeline-figure', css: '.pipeline-figure { margin-left: 8px !important; }',
    locationKeywords: ['pipeline', 'diagram', 'figure', 'sensor file', 'read()', 'left'],
    summary: 'Pipeline diagram box shifted 8px right off the main column left axis.',
  },
  {
    base: 'p12', defectType: 'shift', magnitude: '8px',
    selector: '#quickstart .code', css: '#quickstart .code { margin-left: 8px !important; }',
    locationKeywords: ['code', 'shell', 'pip install', 'quickstart', 'box', 'left'],
    summary: 'Quickstart shell code block shifted 8px right off the reading column left edge.',
  },

  // ===================== OFF-SCALE GAP (6) =====================
  {
    base: 'landing', defectType: 'off_scale_gap', magnitude: '37px',
    selector: '.hero-lead', css: '.hero-lead { margin-top: 21px !important; }',
    locationKeywords: ['hero', 'title', 'heading', 'subtitle', 'paragraph', 'gap', '37'],
    summary: 'Vertical gap between hero headline and subtitle replaced with off-scale 37px.',
  },
  {
    base: 'pricing', defectType: 'off_scale_gap', magnitude: '43px',
    selector: '#plan-growth .plan-list li:nth-child(3)',
    css: '#plan-growth .plan-list li:nth-child(3) { margin-top: 35px !important; }',
    locationKeywords: ['growth', 'middle', 'feature', 'list', 'unlimited seats', '30-day', 'gap', '43'],
    summary: 'Single gap inside Growth plan feature list replaced with off-scale 43px (vs 8px sibling gaps).',
  },
  {
    base: 'settings', defectType: 'off_scale_gap', magnitude: '39px',
    selector: '#toggle-3', css: '#toggle-3 { margin-top: 27px !important; }',
    locationKeywords: ['weekly slo', 'toggle', 'third', 'retention', 'notification', 'gap', '39'],
    summary: 'Gap before the third notification row ("Weekly SLO digest") is off-scale 39px (vs 12px).',
  },
  {
    base: 'p09', defectType: 'off_scale_gap', magnitude: '45px',
    selector: '.topbar .nav a:nth-child(4)',
    css: '.topbar .nav a:nth-child(4) { margin-left: 33px !important; }',
    locationKeywords: ['alerts', 'traces', 'nav', 'topbar', 'header', 'gap', 'spacing'],
    summary: 'Horizontal gap between "Traces" and "Alerts" in top navigation is an off-scale wide outlier.',
  },
  {
    base: 'p10', defectType: 'off_scale_gap', magnitude: '41px',
    selector: '.sidebar .nav-group:first-child .nav-list li:nth-child(4)',
    css: '.sidebar .nav-group:first-child .nav-list li:nth-child(4) { margin-top: 39px !important; }',
    locationKeywords: ['sidebar', 'reading sensor', 'quickstart', 'guide', 'nav', 'gap', '41'],
    summary: 'Single vertical gap before "Reading sensor files" in sidebar Guide list is off-scale 41px.',
  },
  {
    base: 'p12', defectType: 'off_scale_gap', magnitude: '39px',
    selector: '#install + p', css: '#install + p { margin-top: 39px !important; }',
    locationKeywords: ['install', 'paragraph', 'pip', 'quickstart', 'gap', '39'],
    summary: 'Vertical gap between Install heading and its paragraph is off-scale 39px (vs 16px).',
  },

  // ===================== EQUALIZED INTRA/INTER GAPS (6) =====================
  {
    base: 'landing', defectType: 'equalized_gaps', magnitude: '24px==24px',
    selector: '.card, .section-header, .features-section',
    css: '.card { gap: 24px !important; } .section-header { gap: 24px !important; } .features-section { gap: 24px !important; }',
    locationKeywords: ['card', 'feature', 'group', 'equal', 'spacing', 'proximity', '24'],
    summary: 'Intra-group vertical gaps inside feature cards and section header equalized to 24px matching inter-group gaps.',
  },
  {
    base: 'pricing', defectType: 'equalized_gaps', magnitude: '24px==24px',
    selector: '.plan-head, .plan-list, .plan',
    css: '.plan { gap: 24px !important; } .plan-head { gap: 24px !important; } .plan-list { gap: 24px !important; padding-top: 24px !important; }',
    locationKeywords: ['plan', 'card', 'pricing', 'feature', 'list', 'equal', 'spacing', 'proximity', '24'],
    summary: 'Intra-group gaps inside pricing cards (title/description and feature rows) equalized to 24px matching inter-section gaps.',
  },
  {
    base: 'settings', defectType: 'equalized_gaps', magnitude: '20px==20px',
    selector: 'aside.side, .nav-group, .nav-label',
    css: 'aside.side { gap: 20px !important; } .nav-group { gap: 20px !important; } .nav-label { margin-bottom: 0 !important; }',
    locationKeywords: ['sidebar', 'nav', 'workspace', 'security', 'group', 'equal', 'spacing', 'proximity', '20'],
    summary: 'Sidebar navigation intra-group link spacing equalized to 20px matching the gap between Workspace and Security groups.',
  },
  {
    base: 'p08', defectType: 'equalized_gaps', magnitude: '16px==16px',
    selector: '.golden-ribbon, .kpi-left',
    css: '.golden-ribbon { gap: 16px !important; } .kpi-left { gap: 16px !important; } .kpi-cell { padding: 16px !important; }',
    locationKeywords: ['kpi', 'ribbon', 'golden', 'throughput', 'latency', 'group', 'equal', 'spacing', '16'],
    summary: 'KPI card internal label/value/subtext gaps equalized to 16px matching the gap between KPI cells.',
  },
  {
    base: 'p10', defectType: 'equalized_gaps', magnitude: '16px==16px',
    selector: '.sidebar-inner, .sidebar .nav-list, .sidebar .nav-group',
    css: '.sidebar-inner { gap: 16px !important; } .sidebar .nav-list { display: flex !important; flex-direction: column !important; gap: 16px !important; margin: 0 !important; } .sidebar .nav-group { margin: 0 !important; padding: 0 !important; gap: 16px !important; } .sidebar .nav-group-title { margin-bottom: 16px !important; }',
    locationKeywords: ['sidebar', 'nav', 'guide', 'core api', 'group', 'equal', 'spacing', 'proximity', '16'],
    summary: 'Sidebar intra-group link gaps equalized to 16px matching the 16px inter-group gap between Guide and Core API.',
  },
  {
    base: 'p12', defectType: 'equalized_gaps', magnitude: '24px==24px',
    selector: '#quickstart, #quickstart > *',
    css: '#quickstart { display: flex !important; flex-direction: column !important; gap: 24px !important; } #quickstart > * { margin: 0 !important; }',
    locationKeywords: ['quickstart', 'install', 'heading', 'section', 'equal', 'spacing', 'proximity', '24'],
    summary: 'Quickstart headings, paragraphs, and code blocks all equalized to 24px spacing, breaking heading-to-content proximity.',
  },

  // ===================== DEMOTED CTA CONTRAST (6) =====================
  {
    base: 'landing', defectType: 'demoted_cta', magnitude: 'low-contrast',
    selector: '#primary-cta',
    css: '#primary-cta { background: #e2e8f0 !important; color: #94a3b8 !important; border: 1px solid #e2e8f0 !important; }',
    locationKeywords: ['cta', 'start free trial', 'primary', 'button', 'hero', 'contrast', 'action'],
    summary: 'Primary hero CTA ("Start free trial") contrast washed out to pale grey on pale grey.',
  },
  {
    base: 'pricing', defectType: 'demoted_cta', magnitude: 'low-contrast',
    selector: '#pricing-primary-cta',
    css: '#pricing-primary-cta { background: #f1f5f9 !important; color: #94a3b8 !important; border: 1px solid #e2e8f0 !important; }',
    locationKeywords: ['upgrade to growth', 'growth', 'cta', 'primary', 'button', 'middle', 'contrast'],
    summary: 'Featured Growth plan primary CTA ("Upgrade to Growth") contrast demoted into pale grey.',
  },
  {
    base: 'settings', defectType: 'demoted_cta', magnitude: 'low-contrast',
    selector: '#settings-save-btn',
    css: '#settings-save-btn { background: #edf2f7 !important; color: #94a3b8 !important; border: 1px solid #e2e8f0 !important; }',
    locationKeywords: ['save changes', 'save', 'primary', 'button', 'cta', 'header', 'top right', 'contrast'],
    summary: 'Primary "Save changes" button contrast demoted into the light grey page background.',
  },
  {
    base: 'p08', defectType: 'demoted_cta', magnitude: 'low-contrast',
    selector: '.live-btn, .segmented button.active',
    css: '.live-btn { background: #10151d !important; color: #2b3442 !important; border-color: #18202b !important; } .live-btn .live-dot { background: #2b3442 !important; box-shadow: none !important; } .segmented button.active { background: #121821 !important; color: #313b4a !important; }',
    locationKeywords: ['live', '15m', 'topbar', 'header', 'active', 'button', 'control', 'contrast'],
    summary: 'Topbar primary active controls ("LIVE" stream toggle and active "15m" window) contrast demoted into dark ground.',
  },
  {
    base: 'p09', defectType: 'demoted_cta', magnitude: 'low-contrast',
    selector: '#ranges button[aria-pressed="true"], #live',
    css: '#ranges button[aria-pressed="true"] { background: #171c22 !important; color: #3d4652 !important; border-color: #1f262e !important; } #live { background: #14181d !important; color: #3a424d !important; border-color: #1d232b !important; } #live .dot { background: #3a424d !important; box-shadow: none !important; }',
    locationKeywords: ['live', '1h', 'topbar', 'header', 'active', 'button', 'range', 'contrast'],
    summary: 'Topbar active controls ("1h" and "Live · 2s") contrast demoted into dark background.',
  },
  {
    base: 'p10', defectType: 'demoted_cta', magnitude: 'low-contrast',
    selector: '.install-strip .copy-btn, .sidebar .nav-link.is-active',
    css: '.install-strip .copy-btn { background: #f8fafc !important; color: #cbd5e1 !important; border-color: #f1f5f9 !important; } .sidebar .nav-link.is-active { background: #f8fafc !important; color: #cbd5e1 !important; border-left-color: #e2e8f0 !important; }',
    locationKeywords: ['copy', 'overview', 'active', 'install', 'button', 'sidebar', 'contrast'],
    summary: 'Active sidebar item ("Overview") and install strip "Copy" button contrast demoted to near-invisible light grey.',
  },

  // ===================== NEAR-DUPLICATE RADIUS (6) =====================
  {
    base: 'landing', defectType: 'near_dup_radius', magnitude: '3px vs 12px',
    selector: '#card-2', css: '#card-2 { border-radius: 3px !important; }',
    locationKeywords: ['card', 'middle', 'second', 'diagnosis', 'diff deploys', 'radius', 'corner'],
    summary: 'Middle feature card ("Diff deploys side by side") has 3px corner radius while sibling cards use 12px.',
  },
  {
    base: 'pricing', defectType: 'near_dup_radius', magnitude: '2px vs 12px',
    selector: '#plan-growth', css: '#plan-growth { border-radius: 2px !important; }',
    locationKeywords: ['growth', 'middle', 'second', 'card', 'plan', 'radius', 'corner'],
    summary: 'Middle Growth pricing card has 2px corner radius while Starter and Enterprise cards use 12px.',
  },
  {
    base: 'settings', defectType: 'near_dup_radius', magnitude: '24px vs 8px',
    selector: '#toggle-2', css: '#toggle-2 { border-radius: 24px !important; }',
    locationKeywords: ['deploy marker', 'second', 'middle', 'toggle', 'row', 'radius', 'corner', 'pill'],
    summary: 'Middle notification row ("Deploy marker annotations") uses 24px pill corners while sibling rows use 8px.',
  },
  {
    base: 'p08', defectType: 'near_dup_radius', magnitude: '20px vs 4px',
    selector: '.golden-ribbon .kpi-cell:nth-child(3)',
    css: '.golden-ribbon .kpi-cell:nth-child(3) { border-radius: 20px !important; border: 1px solid #334155 !important; }',
    locationKeywords: ['error rate', 'third', 'middle', 'kpi', 'card', 'cell', 'radius', 'corner'],
    summary: 'Third KPI card (Error Rate) has mismatched 20px rounded corners vs sharp sibling KPI cells.',
  },
  {
    base: 'p10', defectType: 'near_dup_radius', magnitude: '20px vs 6px',
    selector: '.pipeline-node-core', css: '.pipeline-node-core { border-radius: 20px !important; }',
    locationKeywords: ['pipeline', 'read()', 'dataset', 'second', 'node', 'box', 'radius', 'corner'],
    summary: 'Pipeline "read() / Dataset" box has 20px corners while sibling pipeline boxes use crisp small corners.',
  },
  {
    base: 'p12', defectType: 'near_dup_radius', magnitude: '22px vs 4px',
    selector: '#quickstart .code', css: '#quickstart .code { border-radius: 22px !important; border: 1px solid #9bb0b9 !important; }',
    locationKeywords: ['code', 'shell', 'pip install', 'quickstart', 'box', 'radius', 'corner'],
    summary: 'Quickstart shell code card has oversized 22px rounded corners vs 4px radius across sibling panels.',
  },

  // ===================== STRUCTURAL ALIGNMENT (6: 2 right-edge, 2 card-edge, 2 column-top) =====================
  {
    base: 'settings', defectType: 'structural_shift', magnitude: 'right-edge',
    selector: '#toggle-2', css: '#toggle-2 { margin-right: 10px !important; }',
    locationKeywords: ['deploy marker', 'second', 'middle', 'toggle', 'row', 'retention', 'right'],
    summary: 'Middle notification row ("Deploy marker annotations") ends 10px short of the stacked toggle rows right edge.',
  },
  {
    base: 'landing', defectType: 'structural_shift', magnitude: 'right-edge',
    selector: '.panel-head span:last-child', css: '.panel-head span:last-child { margin-right: 8px !important; }',
    locationKeywords: ['sample telemetry', 'panel', 'telemetry', 'header', 'right', 'hero'],
    summary: 'Hero telemetry panel header label ("sample telemetry") ends 8px left of the right edge shared by the metrics and bar chart below it.',
  },
  {
    base: 'settings', defectType: 'structural_shift', magnitude: 'card-edge',
    selector: '#card-retention', css: '#card-retention { margin-right: 12px !important; }',
    locationKeywords: ['retention', 'notification', 'second', 'middle', 'card', 'right'],
    summary: 'Retention & notifications card ends 12px short of the right edge shared by the page header and sibling cards.',
  },
  {
    base: 'pricing', defectType: 'structural_shift', magnitude: 'card-edge',
    selector: '#plan-enterprise', css: '#plan-enterprise { margin-right: 10px !important; }',
    locationKeywords: ['enterprise', 'third', 'right', 'card', 'plan', 'edge'],
    summary: 'Enterprise pricing card ends 10px short of the page right margin shared by the header and guarantee row.',
  },
  {
    base: 'landing', defectType: 'structural_shift', magnitude: 'column-top',
    selector: '.hero-panel', css: '.hero-panel { margin-top: 14px !important; }',
    locationKeywords: ['panel', 'telemetry', 'hero', 'right', 'column', 'top', 'down', 'vertical'],
    summary: 'Hero telemetry card column starts 14px below the top of the adjacent hero copy column.',
  },
  {
    base: 'pricing', defectType: 'structural_shift', magnitude: 'column-top',
    selector: '.guarantee .g-item:nth-child(2)', css: '.guarantee .g-item:nth-child(2) { margin-top: 12px !important; }',
    locationKeywords: ['instant export', 'middle', 'second', 'guarantee', 'column', 'top', 'down', 'vertical'],
    summary: 'Middle guarantee column ("Instant export") starts 12px below its sibling columns in the bottom row.',
  },

  // ===================== CLEAN CONTROLS (6) =====================
  { base: 'landing', defectType: 'clean', magnitude: 'none', selector: null, css: '', locationKeywords: [], summary: 'Clean control (landing).' },
  { base: 'pricing', defectType: 'clean', magnitude: 'none', selector: null, css: '', locationKeywords: [], summary: 'Clean control (pricing).' },
  { base: 'settings', defectType: 'clean', magnitude: 'none', selector: null, css: '', locationKeywords: [], summary: 'Clean control (settings).' },
  { base: 'p08', defectType: 'clean', magnitude: 'none', selector: null, css: '', locationKeywords: [], summary: 'Clean control (p08).' },
  { base: 'p10', defectType: 'clean', magnitude: 'none', selector: null, css: '', locationKeywords: [], summary: 'Clean control (p10).' },
  { base: 'p12', defectType: 'clean', magnitude: 'none', selector: null, css: '', locationKeywords: [], summary: 'Clean control (p12).' },
];

const MIME = {
  '.html': 'text/html; charset=utf-8',
  '.js': 'application/javascript; charset=utf-8',
  '.css': 'text/css; charset=utf-8',
  '.svg': 'image/svg+xml',
  '.png': 'image/png',
  '.jpg': 'image/jpeg',
  '.woff2': 'font/woff2',
  '.json': 'application/json',
};

function injectStyle(html, css) {
  if (!css) return html;
  const tag = `<style id="planted-defect">\n${css}\n</style>\n`;
  if (html.includes('</head>')) return html.replace('</head>', `${tag}</head>`);
  if (html.includes('<body>')) return html.replace('<body>', `${tag}<body>`);
  return tag + html;
}

function startStaticServer(rootDir, patchedIndexHtml) {
  return new Promise((resolve) => {
    const server = http.createServer((req, res) => {
      const urlPath = (req.url || '/').split('?')[0];
      if (urlPath === '/' || urlPath === '/index.html') {
        res.writeHead(200, { 'content-type': 'text/html; charset=utf-8' });
        res.end(patchedIndexHtml);
        return;
      }
      const filePath = path.join(rootDir, urlPath.replace(/^\/+/, ''));
      if (fs.existsSync(filePath) && fs.statSync(filePath).isFile()) {
        const ext = path.extname(filePath).toLowerCase();
        res.writeHead(200, { 'content-type': MIME[ext] || 'application/octet-stream' });
        fs.createReadStream(filePath).pipe(res);
      } else {
        res.writeHead(404);
        res.end('Not found');
      }
    });
    server.listen(0, '127.0.0.1', () => {
      const addr = server.address();
      resolve({ server, url: `http://127.0.0.1:${addr.port}/` });
    });
  });
}

function stageFileCase(caseDef, caseDir) {
  const srcHtml = BASES[caseDef.base].html;
  const srcDir = path.dirname(srcHtml);
  const html = fs.readFileSync(srcHtml, 'utf8');
  fs.mkdirSync(caseDir, { recursive: true });
  for (const entry of fs.readdirSync(srcDir)) {
    if (entry === path.basename(srcHtml) || entry.startsWith('.')) continue;
    const dst = path.join(caseDir, entry);
    if (!fs.existsSync(dst)) {
      fs.symlinkSync(path.join(srcDir, entry), dst);
    }
  }
  const patched = injectStyle(html, caseDef.css);
  const dstHtml = path.join(caseDir, 'index.html');
  fs.writeFileSync(dstHtml, patched, 'utf8');
  return dstHtml;
}

function validateInputs() {
  const errors = [];
  if (!fs.existsSync(BIN)) {
    errors.push(
      `Missing impeccable binary: ${BIN}\n` +
      `  Build with \`cargo build --release -p impeccable\` and set IMPECCABLE_BIN=/path/to/impeccable.`
    );
  }
  const usedBases = [...new Set(RAW_CASES.map((c) => c.base))];
  const missingWave1 = [];
  const missingRepo = [];
  for (const name of usedBases) {
    const htmlPath = BASES[name]?.html;
    if (!htmlPath || !fs.existsSync(htmlPath)) {
      if (['p08', 'p09', 'p10', 'p12'].includes(name)) {
        missingWave1.push(`  - ${name}: ${htmlPath}`);
      } else {
        missingRepo.push(`  - ${name}: ${htmlPath}`);
      }
    }
  }
  if (missingRepo.length > 0) {
    errors.push(`Missing repo base fixture(s):\n${missingRepo.join('\n')}`);
  }
  if (missingWave1.length > 0) {
    errors.push(
      `Missing external wave-1 base page(s) under ${WAVE1_BASE}:\n${missingWave1.join('\n')}\n` +
      `  These come from the private \`impeccable-evals\` wave-1 output (\`ren-2619-launch/output/runs\`).\n` +
      `  Supply their root directory via VIEWS_WAVE1_DIR=/path/to/runs or --wave1-dir /path/to/runs.`
    );
  }
  if (errors.length > 0) {
    console.error(`Cannot build views eval suite (existing ${OUT_ROOT} was left untouched):\n\n${errors.join('\n\n')}`);
    process.exit(1);
  }
}

async function main() {
  validateInputs();
  fs.rmSync(OUT_ROOT, { recursive: true, force: true });
  fs.mkdirSync(OUT_ROOT, { recursive: true });
  fs.mkdirSync(SCRATCH_HOME, { recursive: true });

  // Deterministic seeded shuffle so case order and base-page pairing are randomized cleanly.
  const ordered = shuffleSeeded(RAW_CASES, 20261201).map((c, idx) => ({
    id: `c${String(idx + 1).padStart(2, '0')}`,
    ...c,
  }));

  const manifest = [];
  for (const c of ordered) {
    const caseDir = path.join(OUT_ROOT, c.id);
    const outDir = path.join(caseDir, 'views');
    fs.mkdirSync(outDir, { recursive: true });
    process.stdout.write(`Rendering ${c.id}/${ordered.length} (${c.base} / ${c.defectType} ${c.magnitude})... `);

    let target;
    let srv = null;
    if (BASES[c.base].http) {
      const srcHtml = BASES[c.base].html;
      const patched = injectStyle(fs.readFileSync(srcHtml, 'utf8'), c.css);
      srv = await startStaticServer(path.dirname(srcHtml), patched);
      target = srv.url;
    } else {
      target = stageFileCase(c, caseDir);
    }

    try {
      const viewSpec = process.env.VIEWS_SPEC || 'all,guides-hairlines';
      const args = ['shot', target, '--viewport', '1440x900', '--view', viewSpec, '--out', outDir];
      if (!process.env.VIEWS_NO_SHEET) args.push('--sheet');
      await execFileAsync(
        BIN,
        args,
        {
          env: {
            ...process.env,
            IMPECCABLE_CREDENTIAL_STORE: 'file',
            IMPECCABLE_HOME: SCRATCH_HOME,
            IMPECCABLE_NO_UPDATE_CHECK: '1',
          },
        }
      );
    } finally {
      if (srv) await new Promise((r) => srv.server.close(r));
    }
    console.log('ok');

    manifest.push({
      ...c,
      rawPng: path.join(outDir, '1440x900.png'),
      sheetPng: path.join(outDir, '1440x900-sheet.png'),
      views: {
        boxes: path.join(outDir, '1440x900-boxes.png'),
        guides: path.join(outDir, '1440x900-guides.png'),
        'guides-hairlines': path.join(outDir, '1440x900-guides-hairlines.png'),
        gaps: path.join(outDir, '1440x900-gaps.png'),
        squint: path.join(outDir, '1440x900-squint.png'),
        gray: path.join(outDir, '1440x900-gray.png'),
        notan: path.join(outDir, '1440x900-notan.png'),
        weight: path.join(outDir, '1440x900-weight.png'),
        mirror: path.join(outDir, '1440x900-mirror.png'),
      },
    });
  }

  const gtPath = path.join(OUT_ROOT, 'ground-truth.json');
  fs.writeFileSync(
    gtPath,
    JSON.stringify({ seed: 20261201, generatedAt: new Date().toISOString(), count: manifest.length, cases: manifest }, null, 2)
  );
  console.log(`\nWrote ${manifest.length} cases to ${gtPath}`);
}

main().catch((err) => {
  console.error(err);
  process.exit(1);
});
