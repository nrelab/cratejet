# CrateJet implementation backlog

This is the task-level source of truth. `ROADMAP.md` describes phase gates. Do not check a task until its acceptance criteria are evidenced in tests, CI, or documented manual verification.

Legend: **P0** blocks the first end-to-end milestone; **P1** required for v1; **P2** post-v1.

## P0 — First end-to-end remote cache proof

### Specification and tooling
- [ ] **CJ-0001** Pin the sccache release and document upgrade policy.
- [ ] **CJ-0002** Capture sanitized WebDAV traffic from pinned sccache (GET/PUT/HEAD/PROPFIND/MKCOL/OPTIONS as actually used).
- [ ] **CJ-0003** Freeze URL path, key prefix, namespace, and status-code semantics in `docs/protocol-compatibility.md`.
- [ ] **CJ-0004** Add Linux/macOS CI matrix and verify stable Rust toolchain builds the workspace.
- [ ] **CJ-0005** Generate and commit `Cargo.lock` with the pinned stable toolchain after dependencies are resolved.

### Storage and metadata
- [ ] **CJ-0101** Replace bootstrap byte-oriented storage methods with bounded async streaming APIs.
- [ ] **CJ-0102** Implement atomic no-clobber blob publication under concurrent identical uploads.
- [ ] **CJ-0103** Add complete SQLite migrations, foreign keys, indexes, and schema versioning.
- [ ] **CJ-0104** Implement transactional cache-key mapping and blob reference counts.
- [ ] **CJ-0105** Add startup reconciliation for temporary files, orphan blobs, and dangling metadata.

### Protocol and server
- [ ] **CJ-0201** Implement sccache-required WebDAV methods and response formats.
- [ ] **CJ-0202** Add path validation, encoded traversal tests, and cache-key opaque mapping.
- [ ] **CJ-0203** Wire PUT to streaming storage + metadata transaction.
- [ ] **CJ-0204** Wire GET/HEAD to authorized metadata lookup + streaming blob reads.
- [ ] **CJ-0205** Add DELETE/PROPFIND/MKCOL/OPTIONS only as required and prove with fixtures.
- [ ] **CJ-0206** Make readiness check actual SQLite and storage dependencies.

### Security
- [ ] **CJ-0301** Implement token generation and hash-only persistence.
- [ ] **CJ-0302** Implement expiry, revocation, tenant binding, namespace prefix, read/write scopes.
- [ ] **CJ-0303** Implement auth middleware and verify authorization before object lookup.
- [ ] **CJ-0304** Enforce request size, upload concurrency, timeouts, and tenant quotas.
- [ ] **CJ-0305** Add cross-tenant, revoked-token, read-only, and path traversal security tests.

### Integration (milestone)
- [ ] **CJ-0401** Add sccache cold-build / warm-build integration test.
- [ ] **CJ-0402** Prove Runner A PUT then fresh Runner B remote GET on Linux.
- [ ] **CJ-0403** Assert cache hit metrics and verify resulting executable/test output.
- [ ] **CJ-0404** Repeat the fresh-runner proof on macOS.
- [ ] **CJ-0405** Test server outage, incomplete uploads, disk full, and remote write failure policy.

**P0 exit gate:** CJ-0401 through CJ-0405 pass in automation; protocol and security prerequisites are complete.

## P1 — v1 production readiness

### GitHub Action
- [ ] **CJ-0501** Implement Node 24 action inputs, validation, and error messages.
- [ ] **CJ-0502** Download platform-appropriate sccache release asset and verify trusted SHA-256/signature provenance.
- [ ] **CJ-0503** Support Linux x86_64/ARM64 and macOS x86_64/ARM64.
- [ ] **CJ-0504** Configure RUSTC_WRAPPER, disk/WebDAV multilevel chain, endpoint, prefix, and token.
- [ ] **CJ-0505** Implement read-only mode and fork-PR-safe behavior.
- [ ] **CJ-0506** Add post step for sccache stats without leaking secrets.

### Deployment and operations
- [ ] **CJ-0601** Build hardened non-root Linux Docker image (AMD64/ARM64).
- [ ] **CJ-0602** Add native Linux/macOS server release binaries.
- [ ] **CJ-0603** Add graceful shutdown and bounded server concurrency.
- [ ] **CJ-0604** Add persistent volume docs, backup/restore, health check, and sample reverse-proxy TLS config.
- [ ] **CJ-0605** Add config validation and safe defaults.

### Storage lifecycle
- [ ] **CJ-0701** Implement safe LRU/TTL GC with refcount checks and bounded batches.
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

- Scaffold created; Rust toolchain was not available in the file-generation environment.
- No Rust compile, test, protocol compatibility, or benchmark result is claimed.
- The next task is **CJ-0001** followed by CJ-0002, then the first storage/server vertical slice.
