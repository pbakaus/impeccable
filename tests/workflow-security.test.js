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

  test('retired release workflows stay deleted (one unified release.yml)', () => {
    expect(workflows['promote.yml']).toBeUndefined();
    expect(workflows['release-engine.yml']).toBeUndefined();
    expect(workflows['release.yml']).toBeDefined();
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
    const probe = job.steps.find((step) => step.name === 'The binary reports the engine version');
    expect(probe?.if).toBe('${{ !matrix.cross }}');
    expect(probe?.run).toContain('engine-probe');
    expect(probe?.run).toContain('impeccable-engine $WANT');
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

  // The unified release workflow can never publish without reviewer approval
  // on the `release` environment, triggers ONLY via workflow_dispatch from
  // `refs/heads/main` (never a pushed tag that could swap the workflow YAML),
  // and derives bookkeeping directly inside `publish` from verified `main`.
  test('release.yml publishes and promotes only from the release-environment job, with main-only tools', () => {
    const release = workflows['release.yml'];
    expect(release.permissions).toEqual({ actions: 'read', contents: 'read' });
    expect(Object.keys(release.on)).toEqual(['workflow_dispatch']);
    expect(release.on.workflow_dispatch.inputs.dry_run.default).toBe(true);
    expect(release.on.workflow_dispatch.inputs.beta_only.default).toBe(false);
    expect(release.on.workflow_dispatch.inputs.notify.default).toBe(true);

    const publish = release.jobs.publish;
    expect(publish.environment).toBe('release');
    expect(publish.if).toContain("github.event_name == 'workflow_dispatch' && inputs.dry_run == false && github.ref == 'refs/heads/main'");
    expect(publish.if).not.toContain("github.event_name == 'push'");
    // Only the approval-gated job may write or mint OIDC tokens, and only these.
    expect(publish.permissions).toEqual({ actions: 'read', contents: 'write', 'id-token': 'write' });
    expect(JSON.stringify(publish.steps[0])).toContain('RELEASE_ENVIRONMENT_PROTECTED');
    expect(JSON.stringify(publish.steps[0])).toContain('core.autocrlf false');
    expect(JSON.stringify(publish.steps[0])).toContain('/environments/release');
    expect(JSON.stringify(publish.steps[0])).toContain('required_reviewers');
    expect(JSON.stringify(publish.steps[0])).toContain('refs/heads/main');

    const releaseEnvGate = release.jobs.gates.steps.find((st) => String(st.run ?? '').includes('check-release-environment.mjs'));
    expect(releaseEnvGate).toBeDefined();
    expect(releaseEnvGate.env?.GITHUB_TOKEN).toBe('${{ github.token }}');

    for (const [name, job] of Object.entries(release.jobs)) {
      if (name !== 'publish') {
        expect(job.permissions, name).toBeUndefined();
        expect(JSON.stringify(job), name).not.toMatch(/secrets\./);
        expect(job.environment, name).toBeUndefined();
      }
    }
    expect(release.jobs['publish-plan'].if).toContain('inputs.dry_run == false');
    expect(release.jobs['publish-plan'].if).toContain("github.ref == 'refs/heads/main'");

    // Every upload-artifact step inside publish must set overwrite: true so job reruns never collide.
    const publishUploads = publish.steps.filter((st) => String(st.uses ?? '').startsWith('actions/upload-artifact@'));
    expect(publishUploads.length).toBeGreaterThanOrEqual(2);
    for (const up of publishUploads) {
      expect(up.with?.overwrite, up.with?.name).toBe(true);
    }

    // Bookkeeping is never downloaded from an untrusted pre-approval artifact.
    const publishDownloads = publish.steps.filter((st) => String(st.uses ?? '').startsWith('actions/download-artifact@'));
    for (const dl of publishDownloads) {
      expect(dl.with?.name).not.toBe('release-bookkeeping');
    }

    // Beta smoke check inspects the pinned release checkout, never the pre-bump tools checkout.
    const smokeStep = publish.steps.find((st) => String(st.run ?? '').includes('release-publish-skill.mjs'));
    expect(publish.steps.some((st) => String(st.run ?? '').includes('smoke --version "$VERSION" --root release-src'))).toBe(true);
    expect(smokeStep).toBeDefined();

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

    // Trusted tools checkout comes from github.sha (verified on main); release-src is checked out separately at bump_sha.
    const publishCheckouts = publish.steps.filter((st) => String(st.uses ?? '').startsWith('actions/checkout@'));
    expect(publishCheckouts[0].with.ref).toBe('${{ github.sha }}');
    expect(publishCheckouts[0].with.path).toBeUndefined();
    expect(publishCheckouts[1].with).toMatchObject({ ref: '${{ steps.bump.outputs.bump_sha }}', path: 'release-src' });
    const releaseGatesStep = release.jobs.gates.steps.find((st) => String(st.run ?? '').includes('release-gates.mjs'));
    expect(releaseGatesStep?.run).toContain('--root release-src');
    const checksumStep = publish.steps.find((st) => String(st.run ?? '').includes('release-publish-engine.mjs checksums'));
    expect(checksumStep?.run).toContain('--root release-src');

    // Build jobs hold no credentials and must build the pinned commit at root.
    for (const buildJob of ['build-engine', 'build-skill']) {
      const checkouts = release.jobs[buildJob].steps.filter((st) => String(st.uses ?? '').startsWith('actions/checkout@'));
      expect(checkouts.length, buildJob).toBe(1);
      expect(checkouts[0].with.ref, buildJob).toBe('${{ needs.gates.outputs.sha }}');
      expect(checkouts[0].with.path, buildJob).toBeUndefined();
    }
    const installStep = release.jobs['build-skill'].steps.find((st) => String(st.run ?? '').includes('bun install'));
    expect(installStep?.run).toContain('--frozen-lockfile');
    expect(installStep?.run).toContain('--ignore-scripts');

    // Windows signing uses Azure Trusted Signing OIDC with timestamping and verifies publisher before layout/publish.
    const signingStep = publish.steps.find((st) => String(st.uses ?? '').startsWith('azure/artifact-signing-action@'));
    expect(signingStep?.with?.['signing-account-name']).toBe('impeccable-signing');
    expect(signingStep?.with?.['certificate-profile-name']).toBe('impeccable-windows');
    expect(signingStep?.with?.['file-digest']).toBe('SHA256');
    expect(signingStep?.with?.['timestamp-digest']).toBe('SHA256');
    expect(signingStep?.with?.['exclude-environment-credential']).toBe(true);
    expect(signingStep?.with?.['cache-dependencies']).toBe(false);
    const verifyWinStep = publish.steps.find((st) => st.name === 'Verify the Windows signature');
    expect(publish.steps.indexOf(verifyWinStep)).toBeGreaterThan(publish.steps.indexOf(signingStep));
    expect(verifyWinStep?.run).toContain("$signature.Status -ne 'Valid'");
    expect(verifyWinStep?.run).toContain("$publisher -cne 'Renaissance Geek, Inc.'");
    expect(verifyWinStep?.run).toContain('$null -eq $signature.TimeStamperCertificate');

    // Tarball publish uses a leading ./ and publish-plan dry-runs that exact path.
    const npmShimStep = publish.steps.find((st) => String(st.run ?? '').includes('npm publish'));
    expect(npmShimStep?.run).toContain('"./skill-dist/impeccable-${VERSION}.tgz"');
    const dryRunTarballStep = release.jobs['publish-plan'].steps.find((st) => String(st.run ?? '').includes('npm publish'));
    expect(dryRunTarballStep?.run).toContain('"./skill-dist/impeccable-${VERSION}.tgz"');
    expect(dryRunTarballStep?.run).toContain('--dry-run');

    // cli-v is retired; zero steps publish cli-v.
    expect(publish.steps.some((st) => String(st.name ?? '').includes('cli-v') || String(st.run ?? '').includes('cli-v'))).toBe(false);

    // Resuming after skill-v<version> is already published verifies and hashes the published bundle.
    const verifyPublishedStep = publish.steps.find((st) => st.name === 'Verify the published skill bundle');
    expect(verifyPublishedStep?.if).toContain("steps.skill.outputs.state == 'published'");
    expect(verifyPublishedStep?.run).toContain('release-publish-skill.mjs verify');

    // Engine checksums commit atomically across all tracked copies BEFORE tagging skill-v.
    const record = publish.steps.find((st) => st.name === 'Record the engine checksums on the release branch');
    expect(record?.id).toBe('checksums');
    expect(record?.run).toContain('--base "$BUMP_SHA"');
    const patchIndex = publish.steps.findIndex((st) => st.name === 'Patch the engine checksums into the bundle and the npm package');
    expect(publish.steps.indexOf(record)).toBe(patchIndex + 1);
    for (const prefix of ['Publish skill-v', 'Verify the published skill bundle', 'Verify the locally signed bundle', 'Stop for local signing']) {
      const step = publish.steps.find((st) => st.name?.startsWith(prefix));
      expect(publish.steps.indexOf(record)).toBeLessThan(publish.steps.indexOf(step));
      expect(step?.env?.TAG_SHA).toBe('${{ steps.checksums.outputs.tag_sha }}');
      expect(step?.run).toContain('[ -n "$TAG_SHA" ]');
      expect(step?.run).not.toMatch(/\$SHA\b|\$\{SHA\}/);
      expect(step?.run).toContain(prefix.startsWith('Verify') ? '[ "$tagged" = "$TAG_SHA" ]' : prefix === 'Stop for local signing' ? '--target ${TAG_SHA}' : '--target "$TAG_SHA"');
    }

    const engineRelease = publish.steps.find((st) => st.name?.startsWith('Publish the engine-v'));
    expect(engineRelease?.run).toContain('--target "$BUMP_SHA"');
    expect(engineRelease?.run).toContain('POST "repos/${GITHUB_REPOSITORY}/git/refs"');
    expect(engineRelease?.run).toMatch(/gh release create[\s\S]*\bout\/\*/);
    const engineReuse = publish.steps.find((st) => st.name?.startsWith('Reuse the published engine-v'));
    expect(engineReuse?.run).toContain('commits/refs/tags/engine-v${VERSION}');
    const skillPublish = publish.steps.find((st) => st.name?.startsWith('Publish skill-v'));
    expect(skillPublish?.run).toContain('POST "repos/${GITHUB_REPOSITORY}/git/refs"');

    // Ordering: checksums -> Pro rules gate -> skill-v -> npm beta -> beta pointer -> beta smoke -> auto-promote.
    const proRulesIdx = publish.steps.findIndex((st) => st.name?.startsWith('Verify production Pro rules exist for engine'));
    const skillPublishIdx = publish.steps.indexOf(skillPublish);
    const npmShimIdx = publish.steps.indexOf(npmShimStep);
    const pointerIdx = publish.steps.findIndex((st) => st.name === 'Move the beta pointer');
    const smokeIdx = publish.steps.findIndex((st) => st.name === 'Automated beta smoke check');
    const promoteIdx = publish.steps.findIndex((st) => st.name?.startsWith('Auto-promote to stable'));
    expect(proRulesIdx).toBeGreaterThan(publish.steps.indexOf(record));
    expect(proRulesIdx).toBeLessThan(skillPublishIdx);
    expect(skillPublishIdx).toBeLessThan(npmShimIdx);
    expect(npmShimIdx).toBeLessThan(pointerIdx);
    expect(pointerIdx).toBeLessThan(smokeIdx);
    expect(smokeIdx).toBeLessThan(promoteIdx);
    expect(publish.steps[proRulesIdx]?.['continue-on-error']).toBeUndefined();
    expect(publish.steps[proRulesIdx]?.run).toContain('check-pro-rules.mjs --engine "$VERSION" --root release-src');
    expect(publish.steps[proRulesIdx]?.run).toContain('are not published yet');
    expect(publish.steps[proRulesIdx]?.run).toContain('release-pro.mjs');
    expect(publish.steps[proRulesIdx]?.run).toContain('--dispatch-only');
    expect(publish.steps[smokeIdx]?.run).toContain('release-publish-skill.mjs');
    expect(publish.steps[promoteIdx]?.if).toBe("needs.gates.outputs.beta_only != 'true'");
    expect(publish.steps[promoteIdx]?.run).toContain('release-promote.mjs');
    expect(publish.steps[promoteIdx]?.run).toContain('--sha "$TAG_SHA"');

    // publish must never install or execute third-party npm/bun packages (pure Node stdlib bookkeeping).
    const publishText = JSON.stringify(publish);
    expect(publishText).not.toContain('setup-bun');
    expect(publishText).not.toContain('bun install');
    const genBookkeepingStep = publish.steps.find((st) => st.name === 'Generate release bookkeeping from main');
    expect(genBookkeepingStep?.run).toContain('--no-zips');
    expect(genBookkeepingStep?.env?.RELEASE_APP_PRIVATE_KEY).toBeUndefined();

    // publish verifies npm >= 11.21.0 (OIDC dist-tag) before publishing, using a SHA-512-pinned offline tarball if needed.
    const npmStep = publish.steps.find((st) => st.name?.includes('OIDC dist-tag (>= 11.21.0)'));
    expect(npmStep).toBeDefined();
    expect(npmStep?.run).toContain('b>=21');
    expect(npmStep?.run).toContain('sha512sum --check -');
    expect(npmStep?.run).toContain('--ignore-scripts --offline');
    expect(publish.steps.indexOf(npmStep)).toBeLessThan(publish.steps.indexOf(engineRelease));

    // gates resolves an existing auto-bump branch on resume=true and verifies checked-out SHA matches expected_sha.
    const resolveStep = release.jobs.gates.steps.find((st) => st.name === 'Resolve auto-bump resume branch');
    expect(resolveStep?.run).toContain('release-bump.mjs resolve-resume');
    const pinStep = release.jobs.gates.steps.find((st) => st.name === 'Pin the release commit');
    expect(pinStep?.env?.EXPECTED_SHA).toBe('${{ steps.resolve.outputs.expected_sha }}');
    expect(pinStep?.run).toContain('$EXPECTED_SHA');

    // Artifact downloads stay on the same-run runtime-token path (never github-token / run-id).
    for (const [jobName, job] of Object.entries(release.jobs)) {
      for (const st of job.steps ?? []) {
        if (String(st.uses ?? '').startsWith('actions/download-artifact@')) {
          for (const input of ['github-token', 'repository', 'run-id']) {
            expect(st.with?.[input], `${jobName}: ${st.name}`).toBeUndefined();
          }
        }
      }
    }
  });
});
