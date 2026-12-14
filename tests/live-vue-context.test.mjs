import { test } from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { dirname } from 'node:path';
import { fileURLToPath } from 'node:url';
import { spawnSync } from 'node:child_process';

const helper = readFileSync(new URL('../crates/live/src/vue_bridge_helper.mjs', import.meta.url), 'utf8');
const appRoot = process.env.IMPECCABLE_TEST_VUE_MODULES
  ? dirname(process.env.IMPECCABLE_TEST_VUE_MODULES)
  : dirname(fileURLToPath(import.meta.url));

for (const [name, markup, expected] of [
  ['named slot with fallback', '<section><slot name="header">fallback</slot></section>', true],
  ['default slot', '<section><slot /></section>', true],
  ['local child component', '<section><AccountCard /></section>', true],
  ['kebab-case child component', '<section><account-card /></section>', true],
  ['dynamic component', '<section><component :is="child" /></section>', true],
  ['plain HTML with bindings', '<section><p>{{ label }}</p></section>', false],
  ['plain model binding', '<section><input v-model="label" /></section>', false],
  ['plain event binding', '<section @click="increment">plain</section>', false],
  ['component names in comments', '<section><!-- <AccountCard /> --><p>plain</p></section>', false],
  ['escaped slot text', '<section>&lt;slot /&gt;</section>', false],
]) {
  test(`Vue compiler identifies preview instance context: ${name}`, {
    skip: process.env.IMPECCABLE_TEST_VUE_MODULES === undefined && 'IMPECCABLE_TEST_VUE_MODULES is unset',
  }, () => {
    const result = spawnSync(process.execPath, ['--input-type=module', '-e', helper, '--', appRoot], {
      input: JSON.stringify({ source: `<template>${markup}</template>`, behaviorOnly: true }),
      encoding: 'utf8',
    });
    assert.equal(result.status, 0, result.stdout + result.stderr);
    const parsed = JSON.parse(result.stdout);
    assert.equal(parsed.ok, true);
    assert.equal(Boolean(parsed.requiresComponentContext), expected, result.stdout);
  });
}
