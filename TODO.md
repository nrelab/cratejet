# CrateJet implementation backlog

This is the task-level source of truth. `ROADMAP.md` describes phase gates. Do not check a task until its acceptance criteria are evidenced in tests, CI, or documented manual verification.

Legend: **P0** blocks the first end-to-end milestone; **P1** required for v1; **P2** post-v1.

## P0 — First end-to-end remote cache proof

### Specification and tooling
- [x] **CJ-0001** Pin the sccache release and document upgrade policy.
- [x] **CJ-0002** Capture sanitized WebDAV traffic from pinned sccache (GET/PUT/HEAD/PROPFIND/MKCOL/OPTIONS as actually used).
- [x] **CJ-0003** Freeze URL path, key prefix, namespace, and status-code semantics in `docs/protocol-compatibility.md`.
- [x] **CJ-0004** Add Linux/macOS CI matrix and verify stable Rust toolchain builds the workspace.
- [x] **CJ-0005** Generate and commit `Cargo.lock` with the pinned stable toolchain after dependencies are resolved.

### Storage and metadata
- [x] **CJ-0101** Replace bootstrap byte-oriented storage methods with bounded async streaming APIs.
- [x] **CJ-0102** Implement atomic no-clobber blob publication under concurrent identical uploads.
- [x] **CJ-0103** Add complete SQLite migrations, foreign keys, indexes, and schema versioning.
- [x] **CJ-0104** Implement transactional cache-key mapping and blob reference counts.
- [x] **CJ-0105** Add startup reconciliation for temporary files, orphan blobs, and dangling metadata.

### Protocol and server
- [x] **CJ-0201** Implement sccache-required WebDAV methods and response formats.
- [x] **CJ-0202** Add path validation, encoded traversal tests, and cache-key opaque mapping.
- [x] **CJ-0203** Wire PUT to streaming storage + metadata transaction.
- [x] **CJ-0204** Wire GET/HEAD to authorized metadata lookup + streaming blob reads.
- [x] **CJ-0205** Add DELETE/PROPFIND/MKCOL/OPTIONS only as required and prove with fixtures.
- [x] **CJ-0206** Make readiness check actual SQLite and storage dependencies.

### Security
- [x] **CJ-0301** Implement token generation and hash-only persistence.
- [x] **CJ-0302** Implement expiry, revocation, tenant binding, namespace prefix, read/write scopes.
- [x] **CJ-0303** Implement auth middleware and verify authorization before object lookup.
- [x] **CJ-0304** Enforce request size, upload concurrency, timeouts, and tenant quotas.
- [x] **CJ-0305** Add cross-tenant, revoked-token, read-only, and path traversal security tests.

### Integration (milestone)
- [x] **CJ-0401** Add sccache cold-build / warm-build integration test.
- [x] **CJ-0402** Prove Runner A PUT then fresh Runner B remote GET on Linux.
- [x] **CJ-0403** Assert cache hit metrics and verify resulting executable/test output.
- [x] **CJ-0404** Repeat the fresh-runner proof on macOS.
- [x] **CJ-0405** Test server outage, incomplete uploads, disk full, and remote write failure policy.

**P0 exit gate:** CJ-0401 through CJ-0405 pass in automation; protocol and security prerequisites are complete.

## P1 — v1 production readiness

### GitHub Action
- [x] **CJ-0501** Implement Node 24 action inputs, validation, and error messages. `action/index.js` validates exact-version pins, https-only endpoints (http allowed for localhost), and fails closed on unsupported platforms; 10 `node --test` unit tests pass.
- [x] **CJ-0502** Download platform-appropriate sccache release asset and verify trusted SHA-256/signature provenance. Downloads the release tarball plus same-origin `.sha256` sidecar and verifies the digest before extraction (sccache releases are unsigned; sidecar provenance documented in `action/README.md`).
- [x] **CJ-0503** Support Linux x86_64/ARM64 and macOS x86_64/ARM64. `platformAsset` maps linux→musl and darwin→apple-darwin for x64/arm64; local smoke test on macOS arm64 installed v0.19.0 and served 21 L1 writes with 0 failures; `action-smoke` CI job covers ubuntu+macos-15.
- [x] **CJ-0504** Configure RUSTC_WRAPPER, disk/WebDAV multilevel chain, endpoint, prefix, and token. Writes `RUSTC_WRAPPER`, `SCCACHE_DIR`, `SCCACHE_MULTILEVEL_CHAIN=disk,webdav`, `SCCACHE_WEBDAV_ENDPOINT/KEY_PREFIX/TOKEN`, `SCCACHE_IDLE_TIMEOUT=0` to `$GITHUB_ENV`; verified live against a local server.
- [x] **CJ-0505** Implement read-only mode and fork-PR-safe behavior. `read-only: 'true'` sets `SCCACHE_WEBDAV_RW_MODE=READ_ONLY` (native sccache client-side read-only, verified env emitted); fork-PR guidance documented in `action/README.md`.
- [x] **CJ-0506** Add post step for sccache stats without leaking secrets. `action/post.js` runs `sccache --show-stats` (counters only) and appends to `$GITHUB_STEP_SUMMARY`; verified locally.

### Deployment and operations
- [x] **CJ-0601** Build hardened non-root Linux Docker image (AMD64/ARM64). `docker/Dockerfile` (source build, rust:1.93, stripped, bookworm-slim, uid 10001, HEALTHCHECK) + `docker/Dockerfile.prebuilt`; `docker.yml` CI builds and smoke-tests both arches on `ubuntu-24.04`/`ubuntu-24.04-arm` — health/ready, uid check, token issue, 401/207 PROPFIND verified (run 46318840915).
- [x] **CJ-0602** Add native Linux/macOS server release binaries. `.github/workflows/release.yml` builds `cratejet` for `x86_64`/`aarch64` × linux-gnu/macos on tag push `v*`, packages `tar.gz` + `.sha256` + aggregate `SHA256SUMS`, publishes via `gh release create`. Build matrix verified via workflow_dispatch run 46319423720 (all 4 targets); downloaded x86_64-apple-darwin artifact passes `shasum -c` and runs `health`/`serve`. Release-publish job runs only on tags (first exercised at v0.1.0). Linux binaries target the build runner's glibc (ubuntu 24.04); musl/static builds are future work.
- [x] **CJ-0603** Add graceful shutdown and bounded server concurrency. SIGTERM (Unix) + SIGINT trigger axum graceful shutdown with a bounded `shutdown_timeout_secs` (default 30s) drain; `max_concurrent_requests` (default 256, CLI `CRATEJET_MAX_CONCURRENT_REQUESTS`) rejects excess WebDAV requests with 503 via `saturated_server_rejects_with_503` test; live SIGTERM verified (clean exit <1s); fmt/clippy/`cargo test --workspace` clean (41 tests).
- [x] **CJ-0604** Add persistent volume docs, backup/restore, health check, and sample reverse-proxy TLS config. `docs/deployment.md` covers topology, Docker/compose, full env reference, `/health/live` vs `/health/ready` semantics, WAL-safe cold/hot backup and restore procedures, Caddy + nginx TLS samples tuned for large streaming PUTs, and token ops; linked from `docs/runbooks/README.md`.
- [x] **CJ-0605** Add config validation and safe defaults. `ServerConfig::validate()` runs before any resources open: endpoint_prefix must be a clean absolute path (≤256 chars), key_prefix a relative prefix (≤512), all size/concurrency/timeout/quota values positive; wildcard binds log a TLS warning. 4 new unit tests + live CLI rejection verified; fmt/clippy/`cargo test --workspace` clean.

### Storage lifecycle
- [x] **CJ-0701** Implement safe LRU/TTL GC with refcount checks and bounded batches. `run_gc()` evicts LRU-first when a tenant exceeds `tenant_quota_bytes` and/or objects idle past `gc_ttl_secs`; per-object mapping removal + refcount decrement is transactional, blob files reclaimed only via the grace-protected orphan sweep, batches bounded by `gc_batch_size` per tenant per pass, periodic task every `gc_interval_secs` (default 3600, 0=off). Tests: `gc_evicts_lru_objects_under_quota_pressure`, `gc_evicts_ttl_expired_objects`, `gc_respects_batch_bound`; fmt/clippy/workspace tests clean.
- [ ] **CJ-0702** Implement orphan/temp cleanup and periodic integrity scrub.
- [ ] **CJ-0703** Implement per-tenant quota accounting and storage usage metrics.

### Observability
- [ ] **CJ-0801** Add Prometheus counters/histograms/gauges with bounded-cardinality labels.
- [ ] **CJ-0802** Add structured logs, request IDs, and secret redaction.
- [ ] **CJ-0803** Expose accurate live/ready/metrics endpoints.
- [ ] **CJ-0804** Add CLI `stats`, `storage info`, `storage gc`, `token create`, `token revoke`.

### Release quality
- [ ] **CJ-0901** Add dependency audit and license policy checks.
- [ ] **CJ-0902** Add SBOM, checksums, provenance, and release notes.
- [ ] **CJ-0903** Publish reproducible benchmark methodology and measurements.
- [ ] **CJ-0904** Complete threat-model/security review and operational runbook.
- [ ] **CJ-0905** Complete v1 README, configuration reference, compatibility matrix, and upgrade policy.

## P2 — Post-v1 (do not pull into v1 without ADR)

- [ ] **CJ-1001** S3/R2 BlobStore backend.
- [ ] **CJ-1002** Native CrateJet compiler wrapper/custom binary protocol (only if measured benefit is material).
- [ ] **CJ-1003** Admin dashboard.
- [ ] **CJ-1004** Multi-node architecture with shared metadata/coordination.
- [ ] **CJ-1005** Cache warming and prefetch strategies.

## Current state

- Rust workspace builds and tests green locally (macOS, rustc 1.93.1): `cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace` (38 tests) all pass.
- Implemented: streaming blob store with atomic no-clobber publish, SQLite schema v1 with transactional key→blob mapping and refcounts, token auth (hash-only, scopes, expiry, revocation), WebDAV PUT/GET/HEAD/DELETE/PROPFIND/MKCOL/OPTIONS handlers, path-traversal hardening, upload concurrency limit, size limit, tenant quota, request timeout, startup reconciliation (temp files, grace-period orphans, dangling metadata).
- sccache is pinned to `v0.19.0` in `docs/sccache-version.md`.
- Live verification against real sccache v0.19.0 (opendal WebDAV backend): PUT/PROPFIND/MKCOL/GET all work; required fixes were `getlastmodified` in PROPFIND responses and trailing-slash MKCOL paths.
- 356 sanitized request/response fixtures captured in `tests/fixtures/webdav/` (CJ-0002); capture/packaging scripts in `scripts/`.
- Startup reconciliation now covers temp files, grace-period orphans, and dangling metadata (mappings → missing blobs); concurrent `put_mapping` uses `BEGIN IMMEDIATE` after a live `SQLITE_BUSY` failure was found and fixed (27 concurrent L1 writes, 0 failures).
- Request limits enforced: max object size, upload concurrency semaphore, per-tenant quota, and `request_timeout_secs` (default 300s, `CRATEJET_REQUEST_TIMEOUT_SECS`).
- `tests/e2e/sccache_remote_hit.sh` automates the cold/warm proof: **PASS locally on macOS** — Runner A: 32 L1 writes/0 failures; fresh-Runner-B: 3 L1 hits. CI job `sccache-e2e` **passed on ubuntu-latest and macos-15** (run 46271201377): remote write + fresh-runner remote GET proven on Linux and macOS arm64.
- CI green on run 46271492757: Rust checks + sccache-e2e pass on ubuntu-latest and macos-15. GitHub-hosted Intel macOS (macos-13) has no schedulable runner capacity, so the matrix covers Linux + macOS arm64; Intel coverage requires a self-hosted runner (documented in testing-strategy).
- E2E script now runs `cargo test` (real test executables compiled via cache and executed) and adds outage + remote-auth-failure policy phases — full PASS locally. Disk-full covered by `tests/e2e/disk_full.sh` (tmpfs on Linux, APFS image on macOS): oversized PUT returns 507, server stays healthy — PASS locally, wired into CI.
