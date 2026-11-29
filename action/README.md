# CrateJet GitHub Action

Installs a pinned, checksum-verified sccache binary and configures the
disk+WebDAV multilevel chain against a CrateJet remote cache. Runs as a
GitHub Actions `node24` JavaScript Action, so it works on GitHub-hosted Linux
and macOS runners (x86_64 and arm64) without Docker.

## Usage

```yaml
- uses: nrelab/cratejet@v1
  with:
    endpoint: https://cache.example.com/cache
    token: ${{ secrets.CRATEJET_TOKEN }}
    sccache-version: v0.19.0
    read-only: 'true' # for untrusted/fork workflows: read the shared cache, never write
```

For fork pull requests, issue a read-scoped token and set `read-only: 'true'`
so untrusted code can read but never poison the shared cache.

## Inputs

- `endpoint` (required): CrateJet WebDAV endpoint. Must be `https://`; `http://`
  is accepted only for localhost endpoints (local development).
- `token` (optional): scoped CrateJet bearer token. When omitted the remote
  cache rejects all requests and builds proceed as pure misses.
- `namespace` (optional): cache key prefix, passed through as
  `SCCACHE_WEBDAV_KEY_PREFIX`; must match the server-side key prefix.
- `sccache-version` (required): exact release tag (e.g. `v0.19.0`); no `latest`.
- `local-cache-size` (optional, default `5G`): local disk cache limit
  (`SCCACHE_CACHE_SIZE`).
- `read-only` (optional, default `false`): sets `SCCACHE_WEBDAV_RW_MODE=READ_ONLY`
  so the remote cache is never written.
- `disable-incremental` (optional, default `false`): sets `CARGO_INCREMENTAL=0`.
  Opt-in: incremental compilations are non-cacheable.

## What the Action does

1. Maps the runner platform/architecture to a pinned sccache release asset
   (Linux x86_64/ARM64 musl, macOS Intel/Apple Silicon). Unsupported platforms
   fail closed.
2. Downloads the release tarball and its `.sha256` sidecar, verifies the digest
   **before** extracting, then installs `sccache` and adds it to `PATH`.
3. Exports `RUSTC_WRAPPER`, `SCCACHE_DIR`, `SCCACHE_MULTILEVEL_CHAIN=disk,webdav`,
   `SCCACHE_WEBDAV_ENDPOINT`, `SCCACHE_WEBDAV_TOKEN`,
   `SCCACHE_WEBDAV_KEY_PREFIX` (if `namespace`), `SCCACHE_WEBDAV_RW_MODE`
   (if `read-only`), `SCCACHE_IDLE_TIMEOUT=0`, and optionally
   `CARGO_INCREMENTAL=0` via `$GITHUB_ENV`. The token is only written to the
   environment file — never logged.
4. Post step runs `sccache --show-stats` (contains counters only, no secrets)
   and appends it to the job summary.

`sccache` itself treats remote failures as best-effort misses, so cache
outages never break builds.

## Development

```sh
cd action
npm test   # node --test unit tests
```

CI (`.github/workflows/action-ci.yml`) runs the unit tests plus an
`action-smoke` job on Ubuntu and macOS that executes `index.js` against a real
CrateJet server and asserts remote writes succeed, then runs `post.js`.
