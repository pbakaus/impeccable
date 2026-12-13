#!/usr/bin/env node

/**
 * Build System for Cross-Provider Design Skills
 *
 * Transforms source skills into provider-specific formats:
 * - Cursor: .cursor/skills/
 * - Claude Code: .claude/skills/
 * - Gemini: .gemini/skills/
 * - Codex: dist/codex/ only (OpenAI-metadata bundle; not synced to repo root)
 * - Agents: .agents/skills/ (Codex repo/user installs)
 * - GitHub: .github/skills/ (GitHub Copilot)
 * - Veto: .veto/skills/ (Veto model-routing harness)
 *
 * Also assembles a universal ZIP containing all providers,
 * and builds Tailwind CSS for production deployment.
 */

import { checkTokenBudget } from './lib/token-budget.js';
import path from 'path';
import fs from 'fs';
import { fileURLToPath } from 'url';
import { readSourceFiles, readPatterns, stashPerProjectArtifacts, restorePerProjectArtifacts, findBatchFilesWithBareLf } from './lib/utils.js';
import { syncRootCommands } from './lib/root-commands-sync.mjs';
import { createTransformer, PROVIDERS } from './lib/transformers/index.js';
import { hooksJsonFor, buildClaudePluginHooksManifest } from './lib/transformers/hooks.js';
import { createAllZips, createProviderZip } from './lib/zip.js';
import { collectPluginVersions } from './lib/validate-plugin-versions.js';
import { collectPluginManifestFindings } from './lib/validate-plugin-manifest.js';
import { collectTokensHashFindings } from './lib/validate-tokens-hash.js';
import {
  rewritePluginMarkdownTree,
  rewritePluginAgentMarkdown,
  verifyPluginSkillRewrite,
  verifyPluginAgentRewrite,
} from './lib/plugin-paths.js';
import { stageOpenAIPlugin } from './lib/openai-plugin.js';
import { stageCursorPlugin } from './lib/cursor-plugin.js';
import { stageVSCodeExtension } from './lib/vscode-extension.js';
import { ENGINE_TARGETS, binaryName, main as fetchEngineMain, readEngineVersion } from './fetch-engine.mjs';
// Sub-page generation is now handled by Astro content collections.

/**
 * Generate authoritative counts from source data and write to site/public/js/generated/counts.js.
 * Also validates that key HTML files reference the correct numbers.
 */
function generateCounts(rootDir, skills, buildDir) {
  // Count active commands. After the v3.0 consolidation, commands are sub-commands
  // of /impeccable. Count them from the command router table in SKILL.md.
  const impeccableSkill = skills.find(s => s.name === 'impeccable');
  let commandCount;
  if (impeccableSkill) {
    // Count lines in the command table that start with | `...` | — tolerant
    // of argument hints inside the backticks (e.g. `craft [feature]`) and of
    // multi-word commands (e.g. `pin <command>`).
    const routerMatches = impeccableSkill.body.match(/^\| `[^`]+` \|/gm);
    commandCount = routerMatches ? routerMatches.length : 0;
  } else {
    // Fallback: count user-invocable skills
    const activeCommands = skills.filter(s => {
      if (!s.userInvocable) return false;
      const content = fs.readFileSync(s.filePath, 'utf-8');
      return !content.includes('DEPRECATED');
    });
    commandCount = activeCommands.length;
  }

  // Count detection rules from the rule registry as `cargo xtask bundle`
  // emits it. crates/live/assets/antipatterns.json is tracked, so a fresh
  // checkout has it; extension/detector/antipatterns.json is the gitignored
  // extension copy and only stands in for an older tree. With neither, the
  // detection-count check is skipped rather than guessed.
  const { count: detectionCount, reason: detectionReason } = readDetectionRuleCount(rootDir);

  // Validate counts in key files
  const filesToCheck = [
    'site/pages/index.astro',
    'README.md',
    'README.npm.md',
    'AGENTS.md',
    '.claude-plugin/plugin.json',
    '.claude-plugin/marketplace.json',
  ];

  let errors = 0;
  for (const relPath of filesToCheck) {
    const absPath = path.join(rootDir, relPath);
    if (!fs.existsSync(absPath)) continue;
    const content = fs.readFileSync(absPath, 'utf-8');

    // Check for stale command counts (look for "N commands" or "N skills" patterns)
    // Strip changelog list content to avoid flagging historical counts
    const strippedContent = content.replace(/<ul class="changelog-items">[\s\S]*?<\/ul>/g, '');
    const countPattern = /\b(\d+)\s+(design\s+)?(commands|sub-commands|skills|steering commands)/gi;
    for (const match of strippedContent.matchAll(countPattern)) {
      const num = parseInt(match[1]);
      // Allow 1 (for "1 skill") and the correct count
      if (num !== commandCount && num !== 1) {
        console.error(`  ❌ ${relPath}: found "${match[0]}" but active command count is ${commandCount}`);
        errors++;
      }
    }

    // Check for stale detection counts. Use the changelog-stripped content
    // so historical counts in changelog entries (e.g. "28 rules" from an
    // older release) don't flag against the current detector total.
    // "detector" as an infix ("60 deterministic detector rules") and
    // qualified "issues" both evaded the old pattern, which is how five
    // stale counts shipped while the validator reported clean.
    const detectPattern = /\b(\d+)\s+(deterministic\s+)?(detector\s+)?(checks|patterns|rules|detections|issues)\b/gi;
    for (const match of detectionCount == null ? [] : strippedContent.matchAll(detectPattern)) {
      const num = parseInt(match[1]);
      if (match[4] === 'issues' && !match[2]) continue; // plain "issues" is prose, not a count claim
      if (num !== detectionCount && num > 10) { // ignore small numbers like "3 patterns"
        console.error(`  ❌ ${relPath}: found "${match[0]}" but detection count is ${detectionCount}`);
        errors++;
      }
    }
  }

  if (errors > 0) {
    console.error(`\n❌ ${errors} stale count reference(s) found. Update them to match source of truth.`);
  }

  console.log(`✓ Generated counts: ${commandCount} commands, ${detectionCount == null ? `detection rules unchecked: ${detectionReason}` : `${detectionCount} detection rules`}`);
  return errors;
}

const RULE_REGISTRY_PATHS = [
  ['crates', 'live', 'assets', 'antipatterns.json'],
  ['extension', 'detector', 'antipatterns.json'],
];

/**
 * The number of distinct rule ids in the registry, or `{ count: null, reason }`
 * when no location yields one. The reason names the actual condition and the
 * path it applies to: a registry that is present but unparseable reads very
 * differently from one that was never generated, and "no antipatterns.json"
 * for both sends anyone debugging a count failure to the wrong place.
 */
function readDetectionRuleCount(rootDir) {
  const problems = [];
  for (const parts of RULE_REGISTRY_PATHS) {
    const rel = parts.join('/');
    const registry = path.join(rootDir, ...parts);
    if (!fs.existsSync(registry)) continue;
    let rules;
    try {
      rules = JSON.parse(fs.readFileSync(registry, 'utf-8'));
    } catch (err) {
      problems.push(`${rel} is not readable as JSON (${err.message})`);
      continue;
    }
    // Only string ids count. A shape change (a wrapper object, a row without
    // an id) would otherwise collapse to a Set of one `undefined` and read as
    // a one-rule registry, which validates every count claim as stale.
    const ids = (Array.isArray(rules) ? rules : [])
      .map(rule => rule?.id)
      .filter(id => typeof id === 'string' && id.length > 0);
    if (ids.length === 0) {
      problems.push(`${rel} carries no rule ids`);
      continue;
    }
    return { count: new Set(ids).size };
  }
  const where = RULE_REGISTRY_PATHS.map(parts => parts.join('/')).join(' or ');
  return {
    count: null,
    reason: problems.length > 0 ? problems.join('; ') : `no antipatterns.json at ${where}`,
  };
}

/**
 * Guard against plugin/skill version drift (issue #274). The pure comparison
 * lives in ./lib/validate-plugin-versions.js (so it's unit-tested directly);
 * this wrapper owns the console output and the error count the build gates on.
 */
function validatePluginVersions(rootDir) {
  const { source, mismatches, errors } = collectPluginVersions(rootDir);
  // No root manifest at all → nothing to check (source null with no errors).
  if (source == null && errors.length === 0) return 0;

  for (const { relPath, reason } of errors) {
    console.error(`  ❌ ${relPath}: ${reason}`);
  }
  for (const { relPath, found, expected } of mismatches) {
    console.error(
      `  ❌ ${relPath}: version "${found}" disagrees with .claude-plugin/plugin.json "${expected}"`,
    );
  }

  const total = errors.length + mismatches.length;
  if (total > 0) {
    console.error(
      `\n❌ ${total} plugin/skill version problem(s). Bump every version together and run ` +
      `\`bun run build:release\` to regenerate the ./plugin subtree (issue #274).`,
    );
  } else {
    console.log(`✓ Plugin/skill versions agree: ${source}`);
  }
  return total;
}

/**
 * Guard against unverified plugin manifest shapes (PR #494). The pure check
 * lives in ./lib/validate-plugin-manifest.js (so it's unit-tested directly);
 * this wrapper owns the console output and the error count the build gates on.
 */
function validatePluginManifestShape(rootDir) {
  // Source-first builds validate the newly emitted agents; tracked plugin output
  // is intentionally refreshed only by release/main-sync builds.
  const findings = collectPluginManifestFindings(rootDir, BUILD_OPTIONS.syncRootOutputs ? {} : {
    agentsDir: path.join(DIST_DIR, 'claude-code', '.claude', 'agents'),
  });
  for (const { relPath, reason } of findings) {
    console.error(`  ❌ ${relPath}: ${reason}`);
  }
  if (findings.length > 0) {
    console.error(
      `\n❌ ${findings.length} plugin manifest shape problem(s). Every manifest key is a ` +
      'claim about the Claude Code loader; see scripts/lib/validate-plugin-manifest.js (PR #494).',
    );
  } else {
    console.log('✓ Plugin manifest shape matches the verified loader contract');
  }
  return findings.length;
}

/**
 * Guard against hand edits to the generated design-token copy. The pure check
 * lives in ./lib/validate-tokens-hash.js (unit-tested directly); this wrapper
 * owns the console output and error count the build gates on.
 */
function validateTokensHash(rootDir) {
  const { hash, findings } = collectTokensHashFindings(rootDir);
  for (const { relPath, reason } of findings) {
    console.error(`  ❌ ${relPath}: ${reason}`);
  }
  if (findings.length > 0) {
    console.error(
      `\n❌ ${findings.length} design-token hash problem(s). Edit values at the token source and re-copy the generated file.`,
    );
  } else {
    console.log(`✓ Design tokens match header hash (${hash})`);
  }
  return findings.length;
}

function validateSkillFrontmatter(skills) {
  let errors = 0;

  for (const skill of skills) {
    if (skill.description && skill.description.length > 1024) {
      console.error(`❌ ${skill.filePath}: invalid description: exceeds maximum length of 1024 characters (${skill.description.length})`);
      errors++;
    }
  }

  return errors;
}

/**
 * Scan user-facing copy for AI-prose anti-patterns:
 *   - em dashes (— or &mdash;)
 *   - double-hyphen substitutes (` -- `)
 *   - denylisted phrases that read as AI tells in marketing copy
 *
 * The denylist is the editorial brief in docs/STYLE.md, enforced. Each rule has a
 * rationale that prints with the failure so the next author understands why.
 *
 * Scope: every surface a reader sees. Not skill/, where
 * LLM-facing reference instructions can use technical phrasings the marketing
 * copy can't.
 *
 * Returns the number of occurrences found. Build fails if > 0.
 */
function validateProse(rootDir) {
  const targets = [
    'README.md',
    'README.npm.md',
  ];
  const extensions = new Set(['.html', '.md', '.js', '.mjs', '.css', '.astro']);
  // The slop catalog documents every antipattern by example, so it must
  // contain em dashes, buzzwords, and the rest as specimens. Exempt it from
  // the prose gate: its job is to show the slop, not to avoid it.
  const excludedPrefixes = [];
  const emDashPatterns = [/—/g, /&mdash;/gi, /&#8212;/gi, /&#x2014;/gi];
  // Phrase rules: { re, rationale }. Add to docs/STYLE.md when adding here.
  const phraseRules = [
    { re: /\bload-bearing\b/i, rationale: 'AI tell. Stolen-engineer diction; almost always vague. Name what the thing actually does.' },
    { re: /\bhighest-leverage\b/i, rationale: 'AI tell. Vague claim of impact. Say what specifically pays off.' },
    { re: /\bbiggest unlock\b/i, rationale: 'AI tell. Marketing-speak. Describe the actual change.' },
    { re: /\breflex defaults?\b/i, rationale: 'Internal jargon leaking into user-facing copy. Say "instincts" or "first guesses".' },
    { re: /\bcollapses? into monoculture\b/i, rationale: 'Internal eval-speak. Describe what actually went wrong.' },
    { re: /\bdata-driven\b/i, rationale: 'Empty marketing adjective. Cite the data instead.' },
    { re: /\bseamless(?:ly)?\b/i, rationale: 'Hollow positive. Say what specifically works without friction.' },
    { re: /\brobust(?:ness)?\b/i, rationale: 'Hollow positive. Cite the failure mode it handles.' },
    { re: /\bdelves?\b|\bdelved\b|\bdelving\b/i, rationale: 'Top AI tell. Use "explore", "look at", or just delete.' },
    { re: /\belevate(?:s|d)?\b/i, rationale: 'Marketing verb. Use the specific verb (improve, raise, sharpen).' },
    { re: /\bempower(?:s|ed|ing)?\b/i, rationale: 'Marketing verb. Use "let you" or "make possible".' },
    { re: /\bunderscore(?:s|d)?\b/i, rationale: 'AI tell. Use "show" or "make clear".' },
    { re: /\bpivotal\b/i, rationale: 'Hollow positive. Use "central", "key", or describe the role.' },
    { re: /\bin today's\b/i, rationale: 'Throat-clearing opener. Cut the clause; start at the point.' },
    { re: /\bgone are the days\b/i, rationale: 'Throat-clearing. Make the point directly.' },
    { re: /\bwhether you're\b/i, rationale: 'Audience-pandering. Pick one reader; write to them.' },
    { re: /\blet's dive in\b/i, rationale: 'Throat-clearing. Just start.' },
    { re: /\bin summary\b|\bin conclusion\b/i, rationale: 'Summarizing closer. End on the strongest sentence; trust the reader.' },
    { re: /\bmoreover\b|\bfurthermore\b/i, rationale: 'Transition crutch on a metronome. Drop, or use "also".' },
    { re: /\btapestry\b/i, rationale: 'AI scenery noun. Cut.' },
  ];
  let errors = 0;

  const checkLine = (line, rel, lineNum) => {
    for (const re of emDashPatterns) {
      if (re.test(line)) {
        console.error(`  ❌ ${rel}:${lineNum}: em dash → ${line.trim().slice(0, 120)}`);
        console.error(`        Use commas, colons, semicolons, periods, or parentheses.`);
        errors++;
        re.lastIndex = 0;
        break;
      }
      re.lastIndex = 0;
    }
    if (/ -- /.test(line)) {
      console.error(`  ❌ ${rel}:${lineNum}: \` -- \` em-dash substitute → ${line.trim().slice(0, 120)}`);
      console.error(`        Worse than the em dash. Pick real punctuation.`);
      errors++;
    }
    for (const rule of phraseRules) {
      if (rule.re.test(line)) {
        const matched = line.match(rule.re)?.[0] ?? '';
        console.error(`  ❌ ${rel}:${lineNum}: "${matched}" → ${line.trim().slice(0, 120)}`);
        console.error(`        ${rule.rationale}`);
        errors++;
      }
    }
  };

  const scan = (absPath, rel) => {
    // Normalize to POSIX separators so the forward-slash excludedPrefixes match
    // on Windows, where path.join() produces backslash-separated rel paths.
    const relPosix = rel.split(path.sep).join('/');
    if (excludedPrefixes.some(p => relPosix === p || relPosix.startsWith(p + '/'))) return;
    const stat = fs.statSync(absPath);
    if (stat.isDirectory()) {
      for (const entry of fs.readdirSync(absPath)) {
        scan(path.join(absPath, entry), path.join(rel, entry));
      }
      return;
    }
    if (!extensions.has(path.extname(absPath))) return;
    const src = fs.readFileSync(absPath, 'utf-8');
    const lines = src.split('\n');
    lines.forEach((line, i) => checkLine(line, rel, i + 1));
  };

  for (const target of targets) {
    const full = path.join(rootDir, target);
    if (fs.existsSync(full)) scan(full, target);
  }

  if (errors === 0) {
    console.log(`✓ Prose validator: no AI tells in user-facing copy`);
  } else {
    console.error(`\n❌ ${errors} prose issue(s) in user-facing copy. See docs/STYLE.md for the rules.`);
  }
  return errors;
}

/**
 * Narrow prose check for the impeccable skill source.
 *
 * The full validateProse rules don't fit LLM-facing reference instructions:
 * the hardening repetition and triadic checklists those files use exist on
 * purpose, and the structural-prose rules in docs/STYLE.md require human judgment.
 * This validator only enforces the mechanical wins: em dashes (which are
 * pure punctuation laziness regardless of audience) and the small handful
 * of denylisted phrases that have no technical reading. Em-dash creep is the
 * only thing likely to come back at scale once humans stop watching.
 *
 * Returns the number of occurrences found. Build fails if > 0.
 */
function validateSkillProse(rootDir) {
  const target = 'skill';
  const extensions = new Set(['.md']);
  const emDashPatterns = [/—/g, /&mdash;/gi, /&#8212;/gi, /&#x2014;/gi];
  // Tighter than validateProse: only the rules that have no technical reading.
  // Skipping `data-driven` here would be a mistake (it slipped through twice
  // in live.md before this pass); but `seamless`, `robust`, etc. have
  // legitimate technical uses elsewhere we may want to allow.
  const phraseRules = [
    { re: /\bload-bearing\b/i, rationale: 'AI tell. Name what the thing actually does.' },
    { re: /\bhighest-leverage\b/i, rationale: 'AI tell. Say what specifically pays off.' },
    { re: /\bbiggest unlock\b/i, rationale: 'Marketing-speak. Describe the actual change.' },
    { re: /\breflex defaults?\b/i, rationale: 'Internal jargon. Say "instincts" or "first guesses".' },
    { re: /\bcollapses? into monoculture\b/i, rationale: 'Eval-speak. Describe what actually went wrong.' },
    { re: /\bdata-driven\b/i, rationale: 'Empty marketing adjective. Cite the data instead.' },
    { re: /\bdelves?\b|\bdelved\b|\bdelving\b/i, rationale: 'Top AI tell. Use "explore" or "look at".' },
    { re: /\btapestry\b/i, rationale: 'AI scenery noun. Cut.' },
    { re: /\bin today's\b/i, rationale: 'Throat-clearing opener. Start at the point.' },
    { re: /\bgone are the days\b/i, rationale: 'Throat-clearing. Make the point directly.' },
    { re: /\blet's dive in\b/i, rationale: 'Throat-clearing. Just start.' },
    { re: /\bin summary\b|\bin conclusion\b/i, rationale: 'Summarizing closer. End on the strongest sentence.' },
  ];
  let errors = 0;

  const checkLine = (line, rel, lineNum) => {
    for (const re of emDashPatterns) {
      if (re.test(line)) {
        console.error(`  ❌ ${rel}:${lineNum}: em dash → ${line.trim().slice(0, 120)}`);
        console.error(`        Use commas, colons, semicolons, periods, or parentheses.`);
        errors++;
        re.lastIndex = 0;
        break;
      }
      re.lastIndex = 0;
    }
    if (/ -- /.test(line)) {
      console.error(`  ❌ ${rel}:${lineNum}: \` -- \` em-dash substitute → ${line.trim().slice(0, 120)}`);
      console.error(`        Worse than the em dash. Pick real punctuation.`);
      errors++;
    }
    for (const rule of phraseRules) {
      if (rule.re.test(line)) {
        const matched = line.match(rule.re)?.[0] ?? '';
        console.error(`  ❌ ${rel}:${lineNum}: "${matched}" → ${line.trim().slice(0, 120)}`);
        console.error(`        ${rule.rationale}`);
        errors++;
      }
    }
  };

  const scan = (absPath, rel) => {
    const stat = fs.statSync(absPath);
    if (stat.isDirectory()) {
      for (const entry of fs.readdirSync(absPath)) {
        scan(path.join(absPath, entry), path.join(rel, entry));
      }
      return;
    }
    if (!extensions.has(path.extname(absPath))) return;
    const src = fs.readFileSync(absPath, 'utf-8');
    const lines = src.split('\n');
    lines.forEach((line, i) => checkLine(line, rel, i + 1));
  };

  const full = path.join(rootDir, target);
  if (fs.existsSync(full)) scan(full, target);

  if (errors === 0) {
    console.log(`✓ Skill prose validator: skill/ is clean`);
  } else {
    console.error(`\n❌ ${errors} prose issue(s) in skill/. See docs/STYLE.md.`);
  }
  return errors;
}

/**
 * Validate that every `{{ask_instruction}}` interpolation starts a sentence.
 *
 * The placeholder's per-provider values are complete capitalized sentences
 * ("Ask with the AskUserQuestion tool and wait for the answer before continuing."), so a call site that
 * splices it mid-sentence ships malformed guidance to every provider at once:
 * `stop and Ask with the AskUserQuestion tool and wait for the answer before
 * continuing. before expanding it`. Four reference files shipped exactly that before this gate existed, and
 * a comment in PROVIDER_PLACEHOLDERS asking authors to keep the contract is
 * what failed to prevent it.
 *
 * Returns the number of validation errors. Build fails if > 0.
 */
function validateAskInstructionSites(rootDir) {
  const dir = path.join(rootDir, 'skill', 'reference');
  const token = '{{ask_instruction}}';
  let errors = 0;
  let sites = 0;

  if (!fs.existsSync(dir)) return 0;

  for (const file of fs.readdirSync(dir)) {
    if (path.extname(file) !== '.md') continue;
    const rel = path.join('skill/reference', file);
    fs.readFileSync(path.join(dir, file), 'utf-8')
      .split('\n')
      .forEach((line, i) => {
        let idx = line.indexOf(token);
        while (idx !== -1) {
          sites++;
          // Bold/italic markers may sit between the punctuation and the token.
          const before = line.slice(0, idx).replace(/[*_`]+\s*$/, '').trimEnd();
          if (before !== '' && !/[.!?:]$/.test(before)) {
            console.error(`  ❌ ${rel}:${i + 1}: ${token} is spliced mid-sentence`);
            console.error(`        ...${before.slice(-60)} ${token}`);
            console.error(`        Provider values are full sentences. Start a new one.`);
            errors++;
          }
          idx = line.indexOf(token, idx + 1);
        }
      });
  }

  if (errors === 0) {
    console.log(`✓ ask_instruction call sites: ${sites} sentence-initial`);
  } else {
    console.error(`\n❌ ${errors} of ${sites} {{ask_instruction}} site(s) spliced mid-sentence.`);
  }
  return errors;
}

/**
 * Validate that Claude Code's description still fits its skill-listing budget.
 *
 * Claude Code lists a non-bundled skill by its bare name when the listing is
 * over budget (1% of the context window in characters: 6,000 on a 200k model)
 * and the description doesn't fit in what the bundled skills leave. Measured on
 * Claude Code 2.1.281: about 220 characters survives beside its default bundled
 * skills, 225 does not (tests/skill-behavior/README.md). The cap keeps headroom
 * under that, so a longer draft fails here rather than vanishing for users.
 *
 * Returns the number of validation errors. Build fails if > 0.
 */
const CLAUDE_CODE_DESCRIPTION_MAX = 200;
/**
 * Token budget: every LLM-facing skill file and each common use's up-front
 * load stay under the caps in scripts/token-budget.json.
 *
 * Returns the number of validation errors. Build fails if > 0.
 */
function validateTokenBudget(rootDir) {
  const { errors, rows } = checkTokenBudget(rootDir);
  for (const e of errors) console.error(`  ❌ ${e}`);
  if (!errors.length) console.log(`✓ Token budget: ${rows.join('; ')}`);
  return errors.length;
}

function validateClaudeCodeDescription(rootDir) {
  const src = fs.readFileSync(path.join(rootDir, 'skill', 'SKILL.src.md'), 'utf-8');
  const m = src.match(/^claude-code-description:\s*"(.*)"\s*$/m);
  if (!m) {
    console.error('  ❌ skill/SKILL.src.md has no claude-code-description; Claude Code would list the shared description, which is over its budget');
    return 1;
  }
  if (m[1].length > CLAUDE_CODE_DESCRIPTION_MAX) {
    console.error(`  ❌ claude-code-description is ${m[1].length} characters; Claude Code's skill listing drops it above about 220, and the cap is ${CLAUDE_CODE_DESCRIPTION_MAX}`);
    return 1;
  }
  console.log(`✓ claude-code-description: ${m[1].length} of ${CLAUDE_CODE_DESCRIPTION_MAX} characters`);
  return 0;
}

/**
 * Validate that every hand-authored HTML page carries the shared site header.
 * The partial is stamped with `<!-- site-header v1 -->` so drift is loud.
 *
 * Returns the number of validation errors. Build fails if > 0.
 */
/**
 * Every shipped `impeccable.cmd` must have CRLF line endings: cmd.exe cannot
 * find `call :label` targets in an LF-only batch file (#1098). The build
 * writes CRLF itself (readSkillScripts), so a failure here means that
 * guarantee regressed. Checks dist/ (the release zips are packed from it)
 * and, on a release build, the tracked harness dirs and plugin subtrees.
 *
 * Returns the number of validation errors. Build fails if > 0.
 */
function validateBatchLineEndings(rootDir, distDir, { syncRootOutputs }) {
  const dirs = [distDir];
  if (syncRootOutputs) {
    for (const { configDir, skillsDirName = 'skills' } of Object.values(PROVIDERS)) {
      dirs.push(path.join(rootDir, configDir, skillsDirName, 'impeccable'));
    }
    dirs.push(path.join(rootDir, 'plugin'), path.join(rootDir, 'cursor-plugin'));
  }
  const bad = findBatchFilesWithBareLf([...new Set(dirs)]);
  for (const file of bad) {
    console.error(`❌ ${path.relative(rootDir, file)} has LF line endings; cmd.exe needs CRLF in a batch file (#1098).`);
  }
  if (bad.length === 0) console.log('✓ Batch launchers ship with CRLF line endings');
  return bad.length;
}

function copyDirSync(src, dest) {
  fs.mkdirSync(dest, { recursive: true });
  const entries = fs.readdirSync(src, { withFileTypes: true });
  for (const entry of entries) {
    const srcPath = path.join(src, entry.name);
    const destPath = path.join(dest, entry.name);
    if (entry.isDirectory()) {
      copyDirSync(srcPath, destPath);
    } else {
      fs.copyFileSync(srcPath, destPath);
    }
  }
}

/**
 * Make an existing directory match a generated source without removing the
 * destination root. Provider skill roots can be watched by the running agent;
 * replacing that root fails on some platforms and can invalidate the live
 * skill path mid-session.
 */
function mirrorDirContentsSync(src, dest) {
  fs.mkdirSync(dest, { recursive: true });
  const sourceEntries = new Map(
    fs.readdirSync(src, { withFileTypes: true }).map(entry => [entry.name, entry]),
  );

  for (const destEntry of fs.readdirSync(dest, { withFileTypes: true })) {
    if (!sourceEntries.has(destEntry.name)) {
      fs.rmSync(path.join(dest, destEntry.name), { recursive: true, force: true });
    }
  }

  for (const entry of sourceEntries.values()) {
    const srcPath = path.join(src, entry.name);
    const destPath = path.join(dest, entry.name);
    const destStat = fs.existsSync(destPath) ? fs.lstatSync(destPath) : null;
    if (entry.isDirectory()) {
      if (destStat && !destStat.isDirectory()) fs.rmSync(destPath, { recursive: true, force: true });
      mirrorDirContentsSync(srcPath, destPath);
    } else {
      if (destStat?.isDirectory()) fs.rmSync(destPath, { recursive: true, force: true });
      fs.copyFileSync(srcPath, destPath);
    }
  }
}

function syncRootHookManifests(rootDir) {
  const synced = [];
  for (const config of Object.values(PROVIDERS)) {
    if (!config.emitHooks) continue;
    const manifest = hooksJsonFor(config.emitHooks, { configDir: config.configDir });
    if (!manifest) continue;
    const rel = config.hooksManifestRel || path.join('hooks', 'hooks.json');
    const dir = config.hooksManifestDir || config.configDir;
    const dest = path.join(rootDir, dir, rel);
    fs.mkdirSync(path.dirname(dest), { recursive: true });
    fs.writeFileSync(dest, JSON.stringify(manifest, null, 2) + '\n');
    synced.push(path.join(dir, rel).split(path.sep).join('/'));
  }
  return synced;
}

function syncRootPluginPayloads(distDir, rootDir) {
  const synced = [];
  for (const config of Object.values(PROVIDERS)) {
    if (!config.pluginPayload) continue;
    const src = path.join(distDir, config.provider, config.configDir, config.pluginPayload.dest);
    if (!fs.existsSync(src)) continue;
    mirrorDirContentsSync(src, path.join(rootDir, config.configDir, config.pluginPayload.dest));
    synced.push(path.join(config.configDir, config.pluginPayload.dest).split(path.sep).join('/'));
  }
  return synced;
}

/**
 * Every skill copy in dist gets the engine binaries the launcher looks for
 * (`scripts/bin/<os>-<arch>/impeccable[.exe]`), so the release zips are
 * self-contained for installs without egress. Opt-in only
 * (IMPECCABLE_BUNDLE_ENGINE=1 on a release build), and only after the root
 * harness dirs and ./plugin have been synced from dist: those are
 * git-delivered and must stay launcher-only (the binaries are gitignored and
 * the launcher downloads them on first run).
 *
 * Source: skill/scripts/bin/, filled by scripts/fetch-engine.mjs --all. A
 * target that could not be fetched is reported and left out; the launcher
 * covers it at run time.
 */
async function stageEngineBinaries(rootDir, distDir) {
  await fetchEngineMain(['--all', '--lenient']);
  const binRoot = path.join(rootDir, 'skill', 'scripts', 'bin');
  const present = ENGINE_TARGETS.filter(t => fs.existsSync(path.join(binRoot, t, binaryName(t))));
  const missing = ENGINE_TARGETS.filter(t => !present.includes(t));
  if (present.length === 0) {
    console.warn(`⚠️  No engine binaries for v${readEngineVersion(rootDir)}; zips ship launcher-only (the launcher downloads on first run).`);
    return;
  }
  let copies = 0;
  for (const { provider, configDir, skillsDirName = 'skills' } of Object.values(PROVIDERS)) {
    const scriptsDir = path.join(distDir, provider, configDir, skillsDirName, 'impeccable', 'scripts');
    if (!fs.existsSync(scriptsDir)) continue;
    for (const target of present) {
      const src = path.join(binRoot, target, binaryName(target));
      const dest = path.join(scriptsDir, 'bin', target, binaryName(target));
      fs.mkdirSync(path.dirname(dest), { recursive: true });
      fs.copyFileSync(src, dest);
      fs.chmodSync(dest, 0o755);
      copies++;
    }
  }
  console.log(`✓ Staged engine v${readEngineVersion(rootDir)} binaries into dist (${present.join(', ')}; ${copies} copies)${missing.length ? `; missing: ${missing.join(', ')}` : ''}`);
}

function syncEngineVersionFile(rootDir) {
  const version = readEngineVersion(rootDir);
  if (!/^\d+\.\d+\.\d+(?:[-+][0-9A-Za-z.-]+)?$/.test(version)) {
    throw new Error(`ENGINE_VERSION must be a semver string, got "${version}"`);
  }
  const dest = path.join(rootDir, 'skill', 'scripts', 'VERSION');
  const current = fs.existsSync(dest) ? fs.readFileSync(dest, 'utf-8') : null;
  if (current !== `${version}\n`) fs.writeFileSync(dest, `${version}\n`);
  console.log(`✓ Engine pinned at v${version} (skill/scripts/VERSION)`);
}

const __filename = fileURLToPath(import.meta.url);
const __dirname = path.dirname(__filename);
const ROOT_DIR = path.resolve(__dirname, '..');
const DIST_DIR = path.join(ROOT_DIR, 'dist');

function parseBuildOptions(argv = process.argv.slice(2)) {
  const skipRootSync = argv.includes('--skip-root-sync') || argv.includes('--no-root-sync');
  return {
    syncRootOutputs: !skipRootSync,
  };
}

const BUILD_OPTIONS = parseBuildOptions();

// buildStaticSite (Bun HTML bundler) removed — now handled by Astro.

/**
 * Assemble universal directory from all provider outputs
 */
function assembleUniversal(distDir) {
  const universalDir = path.join(distDir, 'universal');

  // Clean and recreate
  if (fs.existsSync(universalDir)) {
    fs.rmSync(universalDir, { recursive: true, force: true });
  }

  const providerConfigs = Object.values(PROVIDERS);

  for (const { provider, configDir } of providerConfigs) {
    const src = path.join(distDir, provider, configDir);
    const dest = path.join(universalDir, configDir);
    if (fs.existsSync(src)) {
      copyDirSync(src, dest);
    }
  }

  // A hook manifest the harness reads from outside its configDir
  // (Antigravity: `.agents/hooks.json`) is copied on its own, after every
  // provider dir, so it lands where the harness looks.
  for (const { provider, hooksManifestDir, hooksManifestRel } of providerConfigs) {
    if (!hooksManifestDir || !hooksManifestRel) continue;
    const src = path.join(distDir, provider, hooksManifestDir, hooksManifestRel);
    if (!fs.existsSync(src)) continue;
    const dest = path.join(universalDir, hooksManifestDir, hooksManifestRel);
    fs.mkdirSync(path.dirname(dest), { recursive: true });
    fs.copyFileSync(src, dest);
  }

  // Add a visible README so macOS users don't see an empty folder
  // (all provider dirs are dotfiles, hidden by default in Finder)
  fs.writeFileSync(path.join(universalDir, 'README.txt'),
`Impeccable. Design fluency for AI harnesses.
https://impeccable.style

This folder contains skills for all supported tools:

  .cursor/    -> Grok Build
  .claude/    -> Claude Code
  .devin/     -> Devin
  .dsh/       -> DeepSeek Harness
  .gemini/    -> Gemini CLI
  .codex/     -> Codex custom agents (Codex skills use .agents/)
  .agents/    -> Codex CLI (and hooks.json, the Antigravity design hook)
  .agent/     -> Antigravity
  .github/    -> GitHub Copilot
  .hermes/    -> Hermes Agent
  .kiro/      -> Kiro
  .opencode/  -> OpenCode
  .pi/        -> Pi
  .omp/       -> Oh My Pi
  .trae-cn/   -> Trae China
  .trae/      -> Trae International
  .rovodev/   -> Rovo Dev
  .vibe/      -> Mistral Vibe
  .veto/      -> Veto model-routing harness
  .qoder/     -> Qoder
  workspace/custom-skills/ -> Muse (copy workspace/ into your Muse home)

To install, copy the relevant folder(s) into your project root.
For Codex, repo and user skill installs come from .agents/skills.
These are hidden folders (dotfiles). Press Cmd+Shift+. in Finder to see them.
`);

  console.log(`✓ Assembled universal directory (${providerConfigs.length} providers)`);
}

/**
 * Copy dist files to build output for Cloudflare Pages Functions access.
 * Download functions use env.ASSETS.fetch() to read these files.
 */
function copyDistToBuild(distDir, buildDir) {
  const destDir = path.join(buildDir, '_data', 'dist');
  copyDirSync(distDir, destDir);
  console.log('✓ Copied dist files to build output');
}

/**
 * Generate Cloudflare Pages config files (_headers, _redirects)
 */
async function build() {
  console.log('🔨 Building cross-provider design skills...\n');

  // Sub-page generation, HTML bundling, and static-asset copying are now
  // handled by Astro (bun run build:site). This script focuses on skills,
  // API data, and Cloudflare config.

  const buildDir = path.join(ROOT_DIR, 'build');

  // The launcher reads scripts/VERSION to know which engine release to run
  // or download; the root ENGINE_VERSION file is the source of truth for it.
  syncEngineVersionFile(ROOT_DIR);

  // Read source files (unified skills architecture)
  const { skills } = readSourceFiles(ROOT_DIR);
  const patterns = readPatterns(ROOT_DIR);
  const userInvocableCount = skills.filter(s => s.userInvocable).length;
  console.log(`📖 Read ${skills.length} skills (${userInvocableCount} user-invocable) and ${patterns.patterns.length + patterns.antipatterns.length} pattern categories\n`);

  const frontmatterErrors = validateSkillFrontmatter(skills);
  if (frontmatterErrors > 0) {
    process.exit(1);
  }

  // Read skills version from plugin.json
  const pluginJson = JSON.parse(fs.readFileSync(path.join(ROOT_DIR, '.claude-plugin/plugin.json'), 'utf-8'));
  const skillsVersion = pluginJson.version;

  // Transform for each provider
  for (const config of Object.values(PROVIDERS)) {
    const transform = createTransformer(config);
    transform(skills, DIST_DIR, { skillsVersion });
  }

  if (BUILD_OPTIONS.syncRootOutputs) {
    // Copy all provider outputs to project root for direct GitHub installs and
    // submodule users. `.codex/` is intentionally excluded: Codex no longer
    // consumes that layout; keep generated Codex bundles under dist/ only.
    const syncConfigs = Object.values(PROVIDERS).filter(({ configDir }) => configDir !== '.codex');

    for (const { provider, configDir, skillsDirName = 'skills' } of syncConfigs) {
      const skillsSrc = path.join(DIST_DIR, provider, configDir, skillsDirName);
      const skillsDest = path.join(ROOT_DIR, configDir, skillsDirName);

      if (fs.existsSync(skillsSrc)) {
        // Preserve legacy per-project script artifacts (e.g. live-mode config.json)
        // while replacing only skills generated by this build. Removing the
        // whole provider skills directory can erase unrelated repo-local skills,
        // and watched directories such as `.agents/skills` may reject the parent
        // removal while Codex is using them.
        const stashed = stashPerProjectArtifacts(skillsDest);
        fs.mkdirSync(skillsDest, { recursive: true });
        for (const entry of fs.readdirSync(skillsSrc, { withFileTypes: true })) {
          const generatedDest = path.join(skillsDest, entry.name);
          if (entry.isDirectory()) mirrorDirContentsSync(path.join(skillsSrc, entry.name), generatedDest);
          else fs.copyFileSync(path.join(skillsSrc, entry.name), generatedDest);
        }
        restorePerProjectArtifacts(skillsDest, stashed);
      }
    }

    for (const { provider, configDir, agentFormat } of Object.values(PROVIDERS)) {
      if (!agentFormat) continue;

      const agentsSrc = path.join(DIST_DIR, provider, configDir, 'agents');
      const agentsDest = path.join(ROOT_DIR, configDir, 'agents');

      if (fs.existsSync(agentsDest)) fs.rmSync(agentsDest, { recursive: true, force: true });
      if (fs.existsSync(agentsSrc)) {
        copyDirSync(agentsSrc, agentsDest);
      }
    }

    const syncedCommands = syncRootCommands(DIST_DIR, ROOT_DIR, syncConfigs);
    if (syncedCommands.length > 0) {
      console.log(`📟 Synced provider commands to: ${syncedCommands.join(', ')}`);
    }

    const syncedHooks = syncRootHookManifests(ROOT_DIR);
    if (syncedHooks.length > 0) {
      console.log(`🪝 Synced hook manifests to: ${syncedHooks.join(', ')}`);
    }

    const syncedPlugins = syncRootPluginPayloads(DIST_DIR, ROOT_DIR);
    if (syncedPlugins.length > 0) {
      console.log(`🪝 Synced provider plugins to: ${syncedPlugins.join(', ')}`);
    }

    // Remove deprecated skill stubs from local harness dirs. They exist
    // in dist/ so the cleanup script can redirect users, but they should
    // not clutter the repo's own skill directories.
    const deprecatedLocalSkills = [
      'frontend-design', 'teach-impeccable',
      'arrange', 'normalize', 'onboard', 'extract',
      // v3.0 consolidation: standalone skills -> /impeccable sub-commands
      'adapt', 'animate', 'audit', 'bolder', 'clarify', 'colorize',
      'critique', 'delight', 'distill', 'harden', 'layout', 'optimize',
      'overdrive', 'polish', 'quieter', 'shape', 'typeset',
    ];
    for (const { configDir, skillsDirName = 'skills' } of syncConfigs) {
      for (const name of deprecatedLocalSkills) {
        const p = path.join(ROOT_DIR, configDir, skillsDirName, name);
        if (fs.existsSync(p)) fs.rmSync(p, { recursive: true, force: true });
      }
    }

    // Remove retired generated Impeccable files from retired root harness directories
    // without touching any custom developer files, pruning parent dirs only when empty.
    const removeIfEmptyDir = (dirPath) => {
      try {
        if (fs.lstatSync(dirPath).isDirectory() && fs.readdirSync(dirPath).length === 0) {
          fs.rmdirSync(dirPath);
        }
      } catch {}
    };
    const isRealDir = (dirPath) => {
      try {
        const st = fs.lstatSync(dirPath);
        return st.isDirectory() && !st.isSymbolicLink();
      } catch {
        return false;
      }
    };
    for (const retiredDir of ['.grok']) {
      const retiredPath = path.join(ROOT_DIR, retiredDir);
      if (!isRealDir(retiredPath)) continue;
      const skillsDir = path.join(retiredPath, 'skills');
      if (isRealDir(skillsDir)) {
        for (const name of ['impeccable', ...deprecatedLocalSkills]) {
          const skillPath = path.join(skillsDir, name);
          try {
            const st = fs.lstatSync(skillPath);
            if (st.isSymbolicLink()) fs.unlinkSync(skillPath);
            else if (st.isDirectory()) fs.rmSync(skillPath, { recursive: true, force: true });
          } catch {}
        }
        for (const entry of fs.readdirSync(skillsDir, { withFileTypes: true })) {
          if (!entry.isDirectory() || entry.isSymbolicLink()) continue;
          const skillMd = path.join(skillsDir, entry.name, 'SKILL.md');
          try {
            const st = fs.lstatSync(skillMd);
            if (st.isFile() && !st.isSymbolicLink() && fs.readFileSync(skillMd, 'utf8').includes('<!-- impeccable-pinned-skill -->')) {
              fs.rmSync(path.join(skillsDir, entry.name), { recursive: true, force: true });
            }
          } catch {}
        }
        removeIfEmptyDir(skillsDir);
      }
      const agentsDir = path.join(retiredPath, 'agents');
      if (isRealDir(agentsDir)) {
        for (const entry of fs.readdirSync(agentsDir, { withFileTypes: true })) {
          if (entry.isFile() && !entry.isSymbolicLink() && entry.name.startsWith('impeccable-') && entry.name.endsWith('.md')) {
            fs.rmSync(path.join(agentsDir, entry.name), { force: true });
          }
        }
        removeIfEmptyDir(agentsDir);
      }
      const hooksDir = path.join(retiredPath, 'hooks');
      if (isRealDir(hooksDir)) {
        const hookFile = path.join(hooksDir, 'impeccable.json');
        try {
          const st = fs.lstatSync(hookFile);
          if (st.isFile() && !st.isSymbolicLink()) fs.rmSync(hookFile, { force: true });
        } catch {}
        removeIfEmptyDir(hooksDir);
      }
      removeIfEmptyDir(retiredPath);
    }

    console.log(`📋 Synced skills to: ${syncConfigs.map(p => p.configDir).join(', ')}`);

    // Build the shared plugin subtree at ./plugin/.
    // Claude Code marketplace is configured with `source: "./plugin"`, so the
    // plugin cache only copies this slim directory (~0.3 MB) instead of the
    // entire monorepo. The harness dirs above stay where they are because
    // `npx skills add pbakaus/impeccable` reads them from the GitHub repo.
    const pluginRoot = path.join(ROOT_DIR, 'plugin');
    const pluginManifestDir = path.join(pluginRoot, '.claude-plugin');
    const pluginSkillsDir = path.join(pluginRoot, 'skills');
    const pluginAgentsDir = path.join(pluginRoot, 'agents');
    const pluginHooksDir = path.join(pluginRoot, 'hooks');
    if (fs.existsSync(pluginManifestDir)) fs.rmSync(pluginManifestDir, { recursive: true });
    if (fs.existsSync(pluginSkillsDir)) fs.rmSync(pluginSkillsDir, { recursive: true });
    if (fs.existsSync(pluginAgentsDir)) fs.rmSync(pluginAgentsDir, { recursive: true });
    if (fs.existsSync(pluginHooksDir)) fs.rmSync(pluginHooksDir, { recursive: true });
    // Clean up retired plugin subtrees (early OpenAI preview, retired Grok Build TUI).
    for (const staleRel of ['.codex-plugin', '.grok-plugin', 'assets']) {
      const stalePath = path.join(pluginRoot, staleRel);
      if (fs.existsSync(stalePath)) fs.rmSync(stalePath, { recursive: true });
    }

    const rootManifest = JSON.parse(fs.readFileSync(path.join(ROOT_DIR, '.claude-plugin/plugin.json'), 'utf-8'));
    const claudeAgentsSrc = path.join(DIST_DIR, 'claude-code', '.claude', 'agents');
    // Trailing slash on the skills path matches the documented schema in
    // code.claude.com/docs/en/plugins-reference. Issue #86 has 3 reporters
    // converging on "add trailing slash to fix slash commands not registering";
    // the docs schema example consistently uses `"./custom/skills/"` form.
    const pluginManifest = { ...rootManifest, skills: './skills/' };
    // No `agents` key: Claude Code discovers agents/*.md by itself, and the
    // identifier it uses is the file name. Declaring the key as an array of
    // file paths makes it load ZERO agents, so the four shipped subagents were
    // never reachable. The other plausible shapes are worse: a string, or an
    // array containing a directory, and the whole plugin fails to load.
    // Omitting the key is the only shape that works.
    delete pluginManifest.agents;
    fs.mkdirSync(pluginManifestDir, { recursive: true });
    fs.writeFileSync(
      path.join(pluginManifestDir, 'plugin.json'),
      JSON.stringify(pluginManifest, null, 2) + '\n',
    );

    const claudeSkillsSrc = path.join(DIST_DIR, 'claude-code', '.claude', 'skills', 'impeccable');
    if (fs.existsSync(claudeSkillsSrc)) {
      fs.mkdirSync(pluginSkillsDir, { recursive: true });
      copyDirSync(claudeSkillsSrc, path.join(pluginSkillsDir, 'impeccable'));
    }

    if (fs.existsSync(claudeAgentsSrc)) {
      copyDirSync(claudeAgentsSrc, pluginAgentsDir);
    }

    // The claude-code output resolves {{scripts_path}} to a project-relative
    // path. Inside the plugin cache that path points into the user's project,
    // so a dual install silently runs the project's older skill copy (issue
    // #523). Rewrite the copied markdown to the skill-base-dir form.
    rewritePluginMarkdownTree(pluginSkillsDir);
    // Agents get the plugin-root variable, not the skill-base-dir token:
    // a spawned agent never loads SKILL.md, so the token is undefined there.
    rewritePluginMarkdownTree(pluginAgentsDir, rewritePluginAgentMarkdown);
    verifyPluginSkillRewrite(path.join(pluginSkillsDir, 'impeccable', 'SKILL.md'));
    if (fs.existsSync(pluginAgentsDir)) {
      for (const agentFile of fs.readdirSync(pluginAgentsDir)) {
        if (agentFile.endsWith('.md')) verifyPluginAgentRewrite(path.join(pluginAgentsDir, agentFile));
      }
    }

    // Ship the design detector as a plugin-packaged hook. Claude Code
    // auto-discovers `hooks/hooks.json` at the plugin root, so marketplace /
    // plugin-install users get PostToolUse + Stop without merging into project
    // settings (that path remains the CLI's job for project-scoped installs).
    fs.mkdirSync(pluginHooksDir, { recursive: true });
    fs.writeFileSync(
      path.join(pluginHooksDir, 'hooks.json'),
      JSON.stringify(buildClaudePluginHooksManifest(), null, 2) + '\n',
    );

    console.log('📦 Built Claude Code plugin subtree at ./plugin/');
  } else {
    console.log('📋 Skipped root harness and plugin sync (--skip-root-sync)');
  }

  // The public OpenAI plugin is a Codex artifact, not a copy of the tracked
  // Claude marketplace subtree. Build it on every source-first build so the
  // upload ZIP and local preview directory cannot drift behind provider output.
  const impeccableSkill = skills.find(s => s.name === 'impeccable');
  const routerMatches = impeccableSkill?.body?.match(/^\| `[^`]+` \|/gm);
  const commandCount = routerMatches ? routerMatches.length : undefined;
  const openAiPluginRoot = stageOpenAIPlugin(ROOT_DIR, DIST_DIR, { commandCount });
  await createProviderZip(openAiPluginRoot, DIST_DIR, 'openai-plugin');

  const cursorPluginRoot = stageCursorPlugin(ROOT_DIR, DIST_DIR);
  if (BUILD_OPTIONS.syncRootOutputs) {
    const destination = path.join(ROOT_DIR, 'cursor-plugin');
    fs.rmSync(destination, { recursive: true, force: true });
    fs.cpSync(cursorPluginRoot, destination, { recursive: true });
  }

  // Declarative Marketplace skill bundle: no editor runtime or project hooks.
  // Staged before optional engine bundling to keep the VSIX launcher-only.
  stageVSCodeExtension(ROOT_DIR, DIST_DIR);

  // Release zips ship launcher-only by default: the launcher downloads the
  // pinned engine on first run. IMPECCABLE_BUNDLE_ENGINE=1 opts in to staging
  // every fetched target into every dist skill copy for offline installs.
  // That was the default once and put universal.zip at ~340 MB (five targets
  // times every provider copy), past the 25 MB Cloudflare Pages file cap that
  // `impeccable install` downloads through. Staging runs after the root
  // harness dirs, ./plugin, and the OpenAI plugin were staged from dist, so
  // git-delivered trees stay launcher-only either way.
  if (BUILD_OPTIONS.syncRootOutputs && process.env.IMPECCABLE_BUNDLE_ENGINE === '1') {
    await stageEngineBinaries(ROOT_DIR, DIST_DIR);
  }

  // Assemble universal directory
  assembleUniversal(DIST_DIR);

  // Create ZIP bundles (universal)
  await createAllZips(DIST_DIR);

  // Generate authoritative counts and validate references
  const countErrors = generateCounts(ROOT_DIR, skills, buildDir);

  // Guard plugin/skill version drift: marketplace + ./plugin subtree must
  // match root plugin.json so marketplace installs never ship a stale version.
  const versionErrors = validatePluginVersions(ROOT_DIR);

  // Guard the generated plugin manifest's shape: a key the Claude Code loader
  // does not honor (like the agents array, PR #494) ships silently broken.
  const manifestShapeErrors = validatePluginManifestShape(ROOT_DIR);

  // Scan user-facing copy for AI tells (em dashes, marketing fluff, denylisted phrases)
  const proseErrors = validateProse(ROOT_DIR);

  // Narrow scan of LLM-facing skill instructions: em dashes + a tighter denylist
  // that has no technical reading. Hardening repetition is intentionally allowed.
  const skillProseErrors = validateSkillProse(ROOT_DIR);

  // Placeholder values are full sentences; a mid-sentence splice ships broken
  // guidance to every provider at once.
  const askSiteErrors = validateAskInstructionSites(ROOT_DIR);

  // Claude Code drops a description that outgrows its skill-listing budget.
  const claudeDescriptionErrors = validateClaudeCodeDescription(ROOT_DIR);

  // cmd.exe misparses an LF-only batch file, so every emitted .cmd is CRLF.
  const batchEolErrors = validateBatchLineEndings(ROOT_DIR, DIST_DIR, BUILD_OPTIONS);

  // What the skill loads into an agent's context stays under its byte caps.
  const tokenBudgetErrors = validateTokenBudget(ROOT_DIR);

  // Generated design-token copy must match its own header hash (catches hand edits).
  const tokensHashErrors = validateTokensHash(ROOT_DIR);

  if (countErrors > 0 || versionErrors > 0 || manifestShapeErrors > 0 || proseErrors > 0 || skillProseErrors > 0 || askSiteErrors > 0 || claudeDescriptionErrors > 0 || batchEolErrors > 0 || tokenBudgetErrors > 0 || tokensHashErrors > 0) {
    process.exit(1);
  }

  console.log('\n✨ Build complete!');
}

// Run the build. A rejection here (e.g. the release zip failing to build) must
// exit non-zero so a broken artifact never deploys silently.
build().catch((err) => {
  console.error(`\n❌ Build failed: ${err.message}`);
  process.exit(1);
});
