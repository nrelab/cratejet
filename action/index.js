'use strict';
// CrateJet GitHub Action — installs a pinned sccache binary and configures
// the disk+webdav multilevel chain against a CrateJet endpoint.
//
// Dependency-free on purpose: the Action runs from source on node24.

const crypto = require('node:crypto');
const fs = require('node:fs');
const os = require('node:os');
const path = require('node:path');
const { execFileSync } = require('node:child_process');

const SCCACHE_RELEASES = 'https://github.com/mozilla/sccache/releases/download';
const VERSION_RE = /^v?\d+\.\d+\.\d+$/;

// runner platform/arch -> sccache release asset suffix. Fail closed.
function platformAsset(platform, arch) {
  const os = { linux: 'linux', darwin: 'darwin' }[platform];
  if (!os) {
    throw new Error(`unsupported runner OS: ${platform}`);
  }
  const cpu = { x64: 'x86_64', arm64: 'aarch64' }[arch];
  if (!cpu) {
    throw new Error(`unsupported runner architecture: ${arch}`);
  }
  if (os === 'linux') return `${cpu}-unknown-linux-musl`;
  return `${cpu}-apple-darwin`;
}

function validateVersion(version) {
  if (!VERSION_RE.test(version ?? '')) {
    throw new Error(`invalid sccache-version "${version}": expected an exact release like v0.19.0`);
  }
  return version.startsWith('v') ? version : `v${version}`;
}

function validateEndpoint(endpoint) {
  let url;
  try {
    url = new URL(endpoint);
  } catch {
    throw new Error(`invalid endpoint "${endpoint}": not a URL`);
  }
  const local = ['localhost', '127.0.0.1', '::1'].includes(url.hostname);
  if (url.protocol !== 'https:' && !(url.protocol === 'http:' && local)) {
    throw new Error(`invalid endpoint "${endpoint}": must use https (http allowed only for localhost)`);
  }
  return endpoint;
}

function assetName(version, asset) {
  return `sccache-${version}-${asset}.tar.gz`;
}

function downloadUrl(version, asset) {
  return `${SCCACHE_RELEASES}/${version}/${assetName(version, asset)}`;
}

async function fetchBytes(url, fetchImpl = fetch) {
  const response = await fetchImpl(url);
  if (!response.ok) {
    throw new Error(`download failed for ${url}: HTTP ${response.status}`);
  }
  return Buffer.from(await response.arrayBuffer());
}

function sha256Hex(data) {
  return crypto.createHash('sha256').update(data).digest('hex');
}

// The release publishes a per-asset `<name>.sha256` sidecar containing the
// hex digest (same-origin provenance; sccache releases are not signed).
async function downloadAndVerify(version, asset, dir, fetchImpl = fetch) {
  const name = assetName(version, asset);
  const archive = await fetchBytes(downloadUrl(version, asset), fetchImpl);
  const expected = (await fetchBytes(`${downloadUrl(version, asset)}.sha256`, fetchImpl))
    .toString('utf8')
    .trim()
    .split(/\s+/)[0];
  const actual = sha256Hex(archive);
  if (actual !== expected) {
    throw new Error(`checksum mismatch for ${name}: expected ${expected}, got ${actual}`);
  }
  const archivePath = path.join(dir, name);
  fs.writeFileSync(archivePath, archive);
  return archivePath;
}

// GITHUB_ENV file syntax requires escaping these characters in values.
function escapeEnvValue(value) {
  return String(value).replace(/%/g, '%25').replace(/\r/g, '%0D').replace(/\n/g, '%0A');
}

function appendEnvFile(envFile, key, value) {
  fs.appendFileSync(envFile, `${key}=${escapeEnvValue(value)}\n`);
}

function appendPathFile(pathFile, dir) {
  fs.appendFileSync(pathFile, `${dir}\n`);
}

function extractSccache(archivePath, destDir) {
  fs.mkdirSync(destDir, { recursive: true });
  execFileSync('tar', ['-xzf', archivePath, '-C', destDir], {
    stdio: ['ignore', 'ignore', 'pipe'],
  });
  // Release archives contain a single top-level <name>/ directory.
  const entries = fs.readdirSync(destDir);
  const binary = path.join(destDir, entries[0], 'sccache');
  if (entries.length !== 1 || !fs.existsSync(binary)) {
    throw new Error(`sccache binary not found in ${path.basename(archivePath)}`);
  }
  fs.chmodSync(binary, 0o755);
  return binary;
}

function buildEnvLines(inputs, binaryPath, workDir, runnerTemp) {
  const lines = [
    ['RUSTC_WRAPPER', binaryPath],
    ['SCCACHE_DIR', path.join(workDir, 'sccache-cache')],
    ['SCCACHE_CACHE_SIZE', inputs['local-cache-size'] ?? '5G'],
    ['SCCACHE_MULTILEVEL_CHAIN', 'disk,webdav'],
    ['SCCACHE_WEBDAV_ENDPOINT', inputs.endpoint],
    // Keep the sccache server alive so the post step can read stats.
    ['SCCACHE_IDLE_TIMEOUT', '0'],
  ];
  if (inputs.namespace) lines.push(['SCCACHE_WEBDAV_KEY_PREFIX', inputs.namespace]);
  if (inputs.token) lines.push(['SCCACHE_WEBDAV_TOKEN', inputs.token]);
  if (inputs['read-only'] === 'true') {
    lines.push(['SCCACHE_WEBDAV_RW_MODE', 'READ_ONLY']);
  }
  if (inputs['disable-incremental'] === 'true') {
    lines.push(['CARGO_INCREMENTAL', '0']);
  }
  void runnerTemp;
  return lines;
}

async function run(inputs, io = {}) {
  const env = io.env ?? process.env;
  const fetchImpl = io.fetch ?? fetch;
  const exec = io.execFileSync ?? execFileSync;
  const log = io.log ?? console.log;
  const warn = io.warn ?? console.warn;

  const version = validateVersion(inputs['sccache-version']);
  const endpoint = validateEndpoint(inputs.endpoint);
  const asset = platformAsset(io.platform ?? process.platform, io.arch ?? process.arch);
  log(`Installing sccache ${version} (${asset})`);

  const workDir = env.RUNNER_TEMP
    ? path.join(env.RUNNER_TEMP, 'cratejet-action')
    : fs.mkdtempSync(path.join(os.tmpdir(), 'cratejet-action-'));
  fs.mkdirSync(workDir, { recursive: true });

  const archivePath = await downloadAndVerify(version, asset, workDir, fetchImpl);
  const binary = extractSccache(archivePath, path.join(workDir, 'bin'));
  exec('chmod', ['+x', binary]);

  const envFile = env.GITHUB_ENV;
  const pathFile = env.GITHUB_PATH;
  if (envFile) {
    for (const [key, value] of buildEnvLines({ ...inputs, endpoint }, binary, workDir, env.RUNNER_TEMP)) {
      appendEnvFile(envFile, key, value);
    }
  }
  if (pathFile) {
    appendPathFile(pathFile, path.dirname(binary));
  }

  if (!inputs.token) {
    warn('::warning::No token input provided; the remote cache will reject all requests (builds still succeed as cache misses).');
  }
  log(`CrateJet configured: endpoint=${endpoint} sccache=${binary}`);
}

function readInputs() {
  const inputs = {};
  for (const [key, value] of Object.entries(process.env)) {
    if (key.startsWith('INPUT_')) {
      inputs[key.slice('INPUT_'.length).toLowerCase().replaceAll('_', '-')] = value;
    }
  }
  return inputs;
}

async function main() {
  await run(readInputs());
}

if (require.main === module) {
  main().catch((error) => {
    console.error(`::error::${error.message}`);
    process.exit(1);
  });
}

module.exports = {
  platformAsset,
  validateVersion,
  validateEndpoint,
  assetName,
  downloadUrl,
  sha256Hex,
  escapeEnvValue,
  buildEnvLines,
  downloadAndVerify,
  extractSccache,
  readInputs,
  run,
};
