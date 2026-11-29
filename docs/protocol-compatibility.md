# sccache WebDAV compatibility contract

## Goal

Implement only the WebDAV behavior required by a pinned sccache version. Do not claim full RFC 4918 compliance unless the full test suite is implemented.

The pinned client version and upgrade policy live in
[`sccache-version.md`](sccache-version.md). Current pin: `v0.19.0`.

Upstream references:
- [sccache WebDAV backend](https://github.com/mozilla/sccache/blob/main/docs/Webdav.md)
- [sccache configuration](https://github.com/mozilla/sccache/blob/main/docs/Configuration.md)
- [sccache multi-level caching](https://github.com/mozilla/sccache/blob/main/docs/MultiLevel.md)

## Expected client configuration

```bash
export RUSTC_WRAPPER=sccache
export SCCACHE_MULTILEVEL_CHAIN=disk,webdav
export SCCACHE_MULTILEVEL_WRITE_ERROR_POLICY=l0
export SCCACHE_DIR="$HOME/.cache/cratejet"
export SCCACHE_CACHE_SIZE=5G
export SCCACHE_WEBDAV_ENDPOINT="https://cache.example.com/cache"
export SCCACHE_WEBDAV_TOKEN="$CRATEJET_TOKEN"
export SCCACHE_WEBDAV_KEY_PREFIX="org/repo"
```

For an intentionally read-only cache consumer:

```bash
export SCCACHE_WEBDAV_RW_MODE=READ_ONLY
```

The exact endpoint path, key encoding, directory discovery behavior, HTTP methods, headers, status expectations, and retry behavior must be verified against the pinned client. `SCCACHE_WEBDAV_DISABLE_CREATE_DIR` exists for servers that do not support directory creation/discovery calls; CrateJet should test normal behavior and the compatibility flag rather than relying on the flag to hide protocol gaps.

## Protocol verification matrix

| Behavior | Expected validation |
|---|---|
| Endpoint base path | Prefix is preserved; no path escape |
| Key prefix | Client key maps under tenant-authorized namespace |
| PUT | Exact bytes become visible only after atomic publication |
| GET | Exact bytes returned; genuine miss is not a server error |
| HEAD | Correct existence and length metadata if client uses it |
| PROPFIND | Required response shape for parent/key discovery |
| MKCOL | Idempotent safe directory/collection behavior if client uses it |
| DELETE | Correctly removes mapping if client uses it |
| OPTIONS | Advertise supported methods consistently |
| Authorization | Bearer token is accepted; absent/bad token is rejected |
| Read-only | Reads work; writes are rejected without mutation |
| Retries | Idempotency and interrupted request behavior are defined |

The precise method list is not frozen until captured traffic from the pinned sccache release is in `tests/fixtures/webdav/` and integration tests replay it.

## Key and blob identity

- `client_key`: opaque cache identifier supplied by sccache.
- `blob_digest`: BLAKE3 hash of the stored object bytes.
- These are different namespaces and must never be confused.
- A client key mapping cannot be silently replaced by conflicting bytes. Define conflict response behavior based on observed sccache semantics and test it.

## Client path normalization

sccache documents `SCCACHE_BASEDIRS` for normalizing absolute checkout paths. This is an opt-in cache-hit optimization. CrateJet Action must not set it automatically because it can change key equivalence and should be controlled by the repository owner.

## Observed behavior — sccache v0.19.0 (verified 2026-11-29, macOS x86_64)

sccache v0.19.0 implements WebDAV through **opendal** (`opendal_service_webdav`),
not a bespoke client. Verified against a live CrateJet server:

- Startup probe: `GET /cache/.sccache_check` (404 tolerated), then
  `PUT /cache/.sccache_check` (13 bytes) followed by `PROPFIND` on the same
  path. **PROPFIND responses must include `getlastmodified`** or the write
  check fails with `propfind response missing getlastmodified` and the whole
  remote level is disabled.
- Object keys are content-sharded paths like
  `6/c/a/6ca48d8f…132` (two hex prefix dirs + 64-hex name). Keys nest
  arbitrarily; the server treats them as opaque.
- Directory creation: opendal issues `MKCOL` on parent collections **with a
  trailing slash** (e.g. `/cache/6/c/a/`). The server must accept trailing-slash
  collection paths.
- Writes: `PUT` streams the body; opendal then `PROPFIND`s the written object.
  L1 writes are background/async — stats may lag.
- Reads: `GET` with `range=0-`; conditional reads enabled
  (`If-None-Match`/`ETag` honored).
- Auth: `Authorization: Bearer <token>` accepted.
- Multilevel caching: results are written to L0 (disk) first; L1 (webdav)
  receives writes on cache pressure/backfill (`SCCACHE_CACHE_SIZE` small
  forces observable L1 writes). Remote hits require an L0 miss.
- `CARGO_INCREMENTAL=0` (or `SCCACHE_CACHE_SIZE` defaults) is required for
  cacheable compiles; incremental builds are non-cacheable.

Verified end-to-end on this machine: cold build populated L1 (12 writes, 0
failures), then a build with an empty `SCCACHE_DIR` produced
`L1 (webdav) hits = 3` with correct artifacts.

## Compatibility process

1. Pin an exact sccache release in the action build/release configuration.
2. Run it with request logging against a local protocol test server.
3. Save sanitized request/response fixtures (never tokens).
4. Implement only observed and required semantics.
5. Run compatibility tests against every supported sccache upgrade.
6. Update this file and the pinned version together.
