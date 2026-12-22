import { describe, expect, test } from 'bun:test';
import { readFileSync, readdirSync } from 'node:fs';

const directory = new URL('../.github/workflows/', import.meta.url);
const workflows = Object.fromEntries(readdirSync(directory)
  .filter(name => /\.ya?ml$/.test(name))
  .map(name => [name, Bun.YAML.parse(readFileSync(new URL(name, directory), 'utf8'))]));

describe('workflow execution boundaries', () => {
  test('repository actions are pinned to full commit SHAs', () => {
    for (const [name, workflow] of Object.entries(workflows)) {
      for (const [jobName, job] of Object.entries(workflow.jobs)) {
        for (const step of job.steps || []) {
          if (!step.uses || step.uses.startsWith('./')) continue;
          expect(step.uses, `${name}: ${jobName}`).toMatch(/@[a-f0-9]{40}$/);
        }
      }
    }
  });

  test('release engine builds never restore or seed Rust build caches before approval', () => {
    const job = workflows['release.yml'].jobs['build-engine'];
    expect(JSON.stringify(job)).not.toMatch(/secrets\.|"environment"|"permissions"/);
    const cacheSteps = job.steps.filter((step) => (
      step.uses?.startsWith('namespacelabs/nscloud-cache-action@')
      || step.uses?.startsWith('Swatinem/rust-cache@')
      || step.uses?.startsWith('actions/cache@')
    ));
    expect(cacheSteps).toEqual([]);
    const cross = job.steps.find((step) => step.if === 'matrix.cross');
    expect(cross?.run).toBe('cargo install cross --locked');
  });

  test('CI uses a read-only repository token without job-level escalation', () => {
    const ci = workflows['ci.yml'];
    expect(ci.permissions).toEqual({ contents: 'read' });
    for (const job of Object.values(ci.jobs)) {
      expect(job.permissions).toBeUndefined();
    }
  });

  test('generated-output sync and sheriff retain their required write access', () => {
    const sync = workflows['sync-generated-output.yml'];
    expect(sync.permissions).toEqual({ contents: 'write' });
    expect(sync.env.GENERATED_PATHS.split(/\s+/)).toContain('.omp');
    expect(sync.env.GENERATED_PATHS.split(/\s+/)).toContain('.devin');
    expect(workflows['sheriff.yml'].permissions).toEqual({
      actions: 'read', checks: 'read', contents: 'read', issues: 'write', 'pull-requests': 'write',
    });
  });

  // REN-2842: the release workflow can never publish without Paul's approval
  // on the `release` environment, even if secrets are added later.
  test('release.yml publishes only from the release-environment job, and only on an explicit real dispatch', () => {
    const release = workflows['release.yml'];
    expect(release.permissions).toEqual({ actions: 'read', contents: 'read' });
    expect(Object.keys(release.on)).toEqual(['workflow_dispatch']);
    expect(release.on.workflow_dispatch.inputs.dry_run.default).toBe(true);
    const publish = release.jobs.publish;
    expect(publish.environment).toBe('release');
    expect(publish.if).toContain("github.event_name == 'workflow_dispatch'");
    expect(publish.if).toContain('inputs.dry_run == false');
    // Only the approval-gated job may write or mint OIDC tokens, and only these.
    expect(publish.permissions).toEqual({ actions: 'read', contents: 'write', 'id-token': 'write' });
    expect(JSON.stringify(publish.steps[0])).toContain('RELEASE_ENVIRONMENT_PROTECTED');
    // REN-3447: Step 1 also verifies real GitHub required_reviewers via API before checkout/OIDC.
    expect(JSON.stringify(publish.steps[0])).toContain('/environments/release');
    expect(JSON.stringify(publish.steps[0])).toContain('required_reviewers');
    const releaseEnvGate = release.jobs.gates.steps.find((st) => String(st.run ?? '').includes('check-release-environment.mjs'));
    expect(releaseEnvGate).toBeDefined();
    expect(releaseEnvGate.env?.GITHUB_TOKEN).toBe('${{ github.token }}');
    for (const [name, job] of Object.entries(release.jobs)) {
      if (name !== 'publish') expect(job.permissions, name).toBeUndefined();
      const text = JSON.stringify(job);
      // No job outside `publish` may name a secret or ask for an OIDC token.
      if (name !== 'publish') {
        expect(text, name).not.toMatch(/secrets\./);
        expect(job.environment, name).toBeUndefined();
      }
    }
    expect(release.jobs['publish-plan'].if).toContain('inputs.dry_run == false');
    // The 128-cell Loop & fallback matrix runs on the built Linux engine binary and gates publish + publish-plan.
    const matrixJob = release.jobs['loop-fallback-matrix'];
    expect(matrixJob).toBeDefined();
    expect(matrixJob.needs).toEqual(['gates', 'build-engine']);
    expect(matrixJob.permissions).toBeUndefined();
    expect(matrixJob.environment).toBeUndefined();
    const matrixCheckout = matrixJob.steps.find((st) => String(st.uses ?? '').startsWith('actions/checkout@'));
    expect(matrixCheckout?.with?.ref).toBe('${{ github.sha }}');
    const matrixDownload = matrixJob.steps.find((st) => String(st.uses ?? '').startsWith('actions/download-artifact@'));
    expect(matrixDownload?.with?.name).toBe('impeccable-linux-x64');
    const matrixRun = matrixJob.steps.find((st) => String(st.run ?? '').includes('loop-fallback-matrix.mjs'));
    expect(matrixRun).toBeDefined();
    expect(matrixRun?.['continue-on-error']).toBeUndefined();
    expect(publish.needs).toContain('loop-fallback-matrix');
    expect(publish.if).toContain("needs.loop-fallback-matrix.result == 'success'");
    expect(release.jobs['publish-plan'].needs).toContain('loop-fallback-matrix');
    // release-engine.yml also gates both Windows signing and GitHub Release publication on loop-fallback-matrix.
    const engineMatrix = workflows['release-engine.yml'].jobs['loop-fallback-matrix'];
    expect(engineMatrix).toBeDefined();
    expect(engineMatrix.needs).toBe('build');
    expect(engineMatrix.permissions).toBeUndefined();
    expect(engineMatrix.environment).toBeUndefined();
    expect(JSON.stringify(engineMatrix)).not.toMatch(/secrets\./);
    expect(workflows['release-engine.yml'].jobs['sign-windows'].needs).toContain('loop-fallback-matrix');
    expect(workflows['release-engine.yml'].jobs.publish.needs).toContain('loop-fallback-matrix');
    // The tools that hold signing, app and npm credentials come from main at
    // the dispatched commit; the release branch is a separate, pinned,
    // read-only checkout (matching promote.yml).
    expect(publish.if).toContain("github.ref == 'refs/heads/main'");
    expect(JSON.stringify(publish.steps[0])).toContain('refs/heads/main');
    const publishCheckouts = publish.steps.filter((st) => String(st.uses ?? '').startsWith('actions/checkout@'));
    expect(publishCheckouts[0].with.ref).toBe('${{ github.sha }}');
    expect(publishCheckouts[0].with.path).toBeUndefined();
    expect(publishCheckouts[1].with).toMatchObject({ ref: '${{ needs.gates.outputs.sha }}', path: 'release-src' });
    const releaseGatesStep = release.jobs.gates.steps.find((st) => String(st.run ?? '').includes('release-gates.mjs'));
    expect(releaseGatesStep?.run).toContain('--root release-src');
    const checksumStep = publish.steps.find((st) => String(st.run ?? '').includes('release-publish-engine.mjs checksums'));
    expect(checksumStep?.run).toContain('--root release-src');
    // Build jobs hold no credentials and must build the pinned release commit at root.
    for (const buildJob of ['build-engine', 'build-skill']) {
      const checkouts = release.jobs[buildJob].steps.filter((st) => String(st.uses ?? '').startsWith('actions/checkout@'));
      expect(checkouts.length, buildJob).toBe(1);
      expect(checkouts[0].with.ref, buildJob).toBe('${{ needs.gates.outputs.sha }}');
      expect(checkouts[0].with.path, buildJob).toBeUndefined();
    }
    const installStep = release.jobs['build-skill'].steps.find((st) => String(st.run ?? '').includes('bun install'));
    expect(installStep?.run).toContain('--frozen-lockfile');
    // Tarball publish must use a leading ./ so npm does not parse dir/file.tgz as a GitHub repo shorthand,
    // and publish-plan must dry-run that exact path so dry runs catch path regressions.
    const npmShimStep = publish.steps.find((st) => String(st.run ?? '').includes('npm publish'));
    expect(npmShimStep?.run).toContain('"./skill-dist/impeccable-${VERSION}.tgz"');
    const dryRunTarballStep = release.jobs['publish-plan'].steps.find((st) => String(st.run ?? '').includes('npm publish'));
    expect(dryRunTarballStep?.run).toContain('"./skill-dist/impeccable-${VERSION}.tgz"');
    expect(dryRunTarballStep?.run).toContain('--dry-run');
    // Resuming after skill-v<version> is already published must verify and hash the published bundle.
    const verifyPublishedStep = publish.steps.find((st) => st.name === 'Verify the published skill bundle');
    expect(verifyPublishedStep?.if).toContain("steps.skill.outputs.state == 'published'");
    expect(verifyPublishedStep?.run).toContain('release-publish-skill.mjs verify');
    // Engine checksums commit atomically across all tracked copies BEFORE tagging skill-v / cli-v.
    const record = publish.steps.find((st) => st.name === 'Record the engine checksums on the release branch');
    expect(record?.id).toBe('checksums');
    expect(record?.run).toContain('--base "$SHA"');
    const patchIndex = publish.steps.findIndex((st) => st.name === 'Patch the engine checksums into the bundle and the npm package');
    expect(publish.steps.indexOf(record)).toBe(patchIndex + 1);
    for (const prefix of ['Publish skill-v', 'Publish cli-v', 'Verify the published skill bundle', 'Verify the locally signed bundle', 'Stop for local signing']) {
      const step = publish.steps.find((st) => st.name?.startsWith(prefix));
      expect(publish.steps.indexOf(record)).toBeLessThan(publish.steps.indexOf(step));
      expect(step?.env?.TAG_SHA).toBe('${{ steps.checksums.outputs.tag_sha }}');
      expect(step?.run).toContain('[ -n "$TAG_SHA" ]');
      expect(step?.run).not.toMatch(/\$SHA\b|\$\{SHA\}/);
      expect(step?.run).toContain(prefix.startsWith('Verify') ? '[ "$tagged" = "$TAG_SHA" ]' : prefix === 'Stop for local signing' ? '--target ${TAG_SHA}' : '--target "$TAG_SHA"');
    }
    const engineRelease = publish.steps.find((st) => st.name?.startsWith('Publish the engine-v'));
    expect(engineRelease?.run).toContain('--target "$SHA"');
    expect(engineRelease?.run).toContain('POST "repos/${GITHUB_REPOSITORY}/git/refs"');
    const engineReuse = publish.steps.find((st) => st.name?.startsWith('Reuse the published engine-v'));
    expect(engineReuse?.run).toContain('commits/refs/tags/engine-v${ENGINE}');
    const skillPublish = publish.steps.find((st) => st.name?.startsWith('Publish skill-v'));
    expect(skillPublish?.run).toContain('POST "repos/${GITHUB_REPOSITORY}/git/refs"');
    const cliPublish = publish.steps.find((st) => st.name?.startsWith('Publish cli-v'));
    expect(cliPublish?.run).toContain('POST "repos/${GITHUB_REPOSITORY}/git/refs"');
    // Production Pro rules gate runs BEFORE skill/cli prereleases, npm publish, and beta pointer;
    // if missing, it dispatches the Pro engine bump and fails closed before publishing anything.
    const proRulesIdx = publish.steps.findIndex((st) => st.name?.startsWith('Verify production Pro rules exist for engine'));
    const skillPublishIdx = publish.steps.indexOf(skillPublish);
    const cliPublishIdx = publish.steps.indexOf(cliPublish);
    const npmShimIdx = publish.steps.indexOf(npmShimStep);
    const pointerIdx = publish.steps.findIndex((st) => st.name === 'Move the beta pointer');
    expect(proRulesIdx).toBeGreaterThan(publish.steps.indexOf(record));
    expect(proRulesIdx).toBeLessThan(skillPublishIdx);
    expect(skillPublishIdx).toBeLessThan(cliPublishIdx);
    expect(cliPublishIdx).toBeLessThan(npmShimIdx);
    expect(npmShimIdx).toBeLessThan(pointerIdx);
    expect(publish.steps[proRulesIdx]?.['continue-on-error']).toBeUndefined();
    expect(publish.steps[proRulesIdx]?.run).toContain('check-pro-rules.mjs --engine "$ENGINE" --root release-src');
    expect(publish.steps[proRulesIdx]?.run).toContain('are not published yet');
    expect(publish.steps[proRulesIdx]?.run).toContain('release-pro.mjs --dispatch-only');
    expect(publish.steps[proRulesIdx]?.run).toContain('commits/refs/tags/engine-v${ENGINE}');
    expect(publish.steps[proRulesIdx]?.run).toContain('--sha "$engine_sha"');
  });

  // REN-2843: promotion moves stable only through the release environment,
  // shares release.yml's concurrency group, and only the approval-gated job
  // names a secret.
  test('promote.yml promotes only from the release-environment job, and only on an explicit real dispatch', () => {
    const promote = workflows['promote.yml'];
    expect(promote.permissions).toEqual({ actions: 'read', contents: 'read' });
    expect(Object.keys(promote.on)).toEqual(['workflow_dispatch']);
    expect(promote.on.workflow_dispatch.inputs.dry_run.default).toBe(true);
    expect(promote.concurrency.group).toBe(workflows['release.yml'].concurrency.group);
    const job = promote.jobs.promote;
    expect(job.environment).toBe('release');
    expect(job.if).toContain("github.event_name == 'workflow_dispatch'");
    expect(job.if).toContain('inputs.dry_run == false');
    expect(JSON.stringify(job.steps[0])).toContain('RELEASE_ENVIRONMENT_PROTECTED');
    // REN-3447: Step 1 also verifies real GitHub required_reviewers via API before checkout/secrets.
    expect(JSON.stringify(job.steps[0])).toContain('/environments/release');
    expect(JSON.stringify(job.steps[0])).toContain('required_reviewers');
    expect(job.steps[0].env?.GITHUB_TOKEN).toBe('${{ github.token }}');
    const promoteGatesStep = promote.jobs.gates.steps.find((st) => String(st.run ?? '').includes('release-promote.mjs gates'));
    expect(promoteGatesStep?.env?.GITHUB_TOKEN).toBe('${{ github.token }}');
    expect(job.permissions).toEqual({ actions: 'read', contents: 'read', 'id-token': 'write' });
    for (const [name, j] of Object.entries(promote.jobs)) {
      if (name !== 'promote') {
        expect(j.permissions, name).toBeUndefined();
        expect(JSON.stringify(j), name).not.toMatch(/secrets\./);
        expect(j.environment, name).toBeUndefined();
      }
    }
    expect(promote.jobs.plan.if).toContain('inputs.dry_run == false');
    // The tools that hold the secrets come from main at the dispatched commit;
    // the release branch is a separate, pinned, read-only checkout (review).
    expect(job.if).toContain("github.ref == 'refs/heads/main'");
    const checkouts = job.steps.filter((st) => String(st.uses ?? '').startsWith('actions/checkout@'));
    expect(checkouts[0].with.ref).toBe('${{ github.sha }}');
    expect(checkouts[0].with.path).toBeUndefined();
    expect(checkouts[1].with).toMatchObject({ ref: '${{ needs.gates.outputs.sha }}', path: 'release-src' });
    const run = job.steps.find((st) => String(st.run ?? '').includes('release-promote.mjs run'));
    expect(run.run).toContain('--root release-src --sha "$SHA"');
  });
});

