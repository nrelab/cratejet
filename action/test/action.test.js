'use strict';

const test = require('node:test');
const assert = require('node:assert/strict');
const crypto = require('node:crypto');

const action = require('../index.js');

test('platformAsset maps supported runner platforms', () => {
  assert.equal(action.platformAsset('linux', 'x64'), 'x86_64-unknown-linux-musl');
  assert.equal(action.platformAsset('linux', 'arm64'), 'aarch64-unknown-linux-musl');
  assert.equal(action.platformAsset('darwin', 'x64'), 'x86_64-apple-darwin');
  assert.equal(action.platformAsset('darwin', 'arm64'), 'aarch64-apple-darwin');
});

test('platformAsset fails closed on unsupported platforms', () => {
  assert.throws(() => action.platformAsset('win32', 'x64'), /unsupported runner OS/);
  assert.throws(() => action.platformAsset('linux', 'arm'), /unsupported runner architecture/);
});

test('validateVersion accepts exact releases only', () => {
  assert.equal(action.validateVersion('v0.19.0'), 'v0.19.0');
  assert.equal(action.validateVersion('0.19.0'), 'v0.19.0');
  assert.throws(() => action.validateVersion('latest'), /invalid sccache-version/);
  assert.throws(() => action.validateVersion('^0.19'), /invalid sccache-version/);
  assert.throws(() => action.validateVersion(''), /invalid sccache-version/);
});

test('validateEndpoint requires https except localhost', () => {
  assert.equal(action.validateEndpoint('https://cache.example.com/cache'), 'https://cache.example.com/cache');
  assert.equal(action.validateEndpoint('http://127.0.0.1:8080/cache'), 'http://127.0.0.1:8080/cache');
  assert.equal(action.validateEndpoint('http://localhost:8080/cache'), 'http://localhost:8080/cache');
  assert.throws(() => action.validateEndpoint('http://cache.example.com/cache'), /must use https/);
  assert.throws(() => action.validateEndpoint('not-a-url'), /not a URL/);
});

test('escapeEnvValue escapes GITHUB_ENV special characters', () => {
  assert.equal(action.escapeEnvValue('plain'), 'plain');
  assert.equal(action.escapeEnvValue('100%'), '100%25');
  assert.equal(action.escapeEnvValue('a\nb'), 'a%0Ab');
  assert.equal(action.escapeEnvValue('a\rb'), 'a%0Db');
});

test('buildEnvLines configures the multilevel chain', () => {
  const lines = action.buildEnvLines(
    {
      endpoint: 'https://cache.example.com/cache',
      namespace: 'org/repo',
      token: 'cj_secret',
      'local-cache-size': '2G',
      'read-only': 'true',
      'disable-incremental': 'true',
    },
    '/opt/sccache',
    '/tmp/work',
    '/tmp',
  );
  const map = new Map(lines);
  assert.equal(map.get('RUSTC_WRAPPER'), '/opt/sccache');
  assert.equal(map.get('SCCACHE_MULTILEVEL_CHAIN'), 'disk,webdav');
  assert.equal(map.get('SCCACHE_WEBDAV_ENDPOINT'), 'https://cache.example.com/cache');
  assert.equal(map.get('SCCACHE_WEBDAV_KEY_PREFIX'), 'org/repo');
  assert.equal(map.get('SCCACHE_WEBDAV_TOKEN'), 'cj_secret');
  assert.equal(map.get('SCCACHE_WEBDAV_RW_MODE'), 'READ_ONLY');
  assert.equal(map.get('CARGO_INCREMENTAL'), '0');
  assert.equal(map.get('SCCACHE_IDLE_TIMEOUT'), '0');
});

test('buildEnvLines omits optional settings', () => {
  const lines = action.buildEnvLines(
    { endpoint: 'https://cache.example.com/cache' },
    '/opt/sccache',
    '/tmp/work',
    '/tmp',
  );
  const keys = lines.map(([k]) => k);
  assert.ok(!keys.includes('SCCACHE_WEBDAV_TOKEN'));
  assert.ok(!keys.includes('SCCACHE_WEBDAV_RW_MODE'));
  assert.ok(!keys.includes('CARGO_INCREMENTAL'));
  assert.ok(!keys.includes('SCCACHE_WEBDAV_KEY_PREFIX'));
});

test('downloadAndVerify accepts matching checksum and rejects mismatches', async () => {
  const payload = Buffer.from('fake-tarball');
  const digest = crypto.createHash('sha256').update(payload).digest('hex');
  const version = 'v0.19.0';
  const asset = 'x86_64-apple-darwin';
  const base = `https://example.com/${version}/sccache-${version}-${asset}.tar.gz`;

  const goodFetch = async (url) => ({
    ok: true,
    arrayBuffer: async () =>
      url.endsWith('.sha256') ? Buffer.from(`${digest}\n`) : payload,
  });
  const dir = require('node:fs').mkdtempSync('/tmp/cj-action-test-');
  const archivePath = await action.downloadAndVerify(version, asset, dir, goodFetch);
  assert.ok(require('node:fs').existsSync(archivePath));

  const badFetch = async (url) => ({
    ok: true,
    arrayBuffer: async () =>
      url.endsWith('.sha256') ? Buffer.from('deadbeef') : payload,
  });
  await assert.rejects(
    () => action.downloadAndVerify(version, asset, dir, badFetch),
    /checksum mismatch/,
  );
});

test('downloadAndVerify fails on HTTP errors', async () => {
  const failingFetch = async () => ({ ok: false, status: 404 });
  await assert.rejects(
    () => action.downloadAndVerify('v0.19.0', 'x86_64-apple-darwin', '/tmp', failingFetch),
    /HTTP 404/,
  );
});

test('readInputs parses INPUT_* environment variables', () => {
  const saved = {};
  for (const [key, value] of Object.entries({
    INPUT_ENDPOINT: 'https://cache.example.com/cache',
    INPUT_SCCACHE_VERSION: 'v0.19.0',
    INPUT_LOCAL_CACHE_SIZE: '5G',
    INPUT_UNRELATED: 'value',
  })) {
    saved[key] = process.env[key];
    process.env[key] = value;
  }
  try {
    const inputs = action.readInputs();
    assert.equal(inputs.endpoint, 'https://cache.example.com/cache');
    assert.equal(inputs['sccache-version'], 'v0.19.0');
    assert.equal(inputs['local-cache-size'], '5G');
    assert.equal(inputs.unrelated, 'value');
  } finally {
    for (const [key, value] of Object.entries(saved)) {
      if (value === undefined) delete process.env[key];
      else process.env[key] = value;
    }
  }
});
