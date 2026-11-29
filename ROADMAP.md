# CrateJet roadmap

**Status:** Pre-alpha scaffold. Dates are intentionally omitted; phase gates are based on evidence, not calendar promises.

## North-star release test

> Two fresh compatible runners successfully share compiled Rust artifacts through CrateJet, and the second build produces correct outputs.

This is P0 and blocks the first usable release.

## Phase 0 — Architecture and contracts

**Deliverables:** architecture, storage invariants, auth model, WebDAV compatibility matrix, pinned sccache plan, platform matrix, ADRs.

**Gate:** design reviewed; unknown client protocol behavior has an explicit capture/test plan.

## Phase 1 — Workspace foundation

**Deliverables:** Rust workspace, formatting/lint/test CI, crate boundaries, config conventions, agent and skill workflow.

**Gate:** workspace builds on Linux and macOS; required checks run in CI.

## Phase 2 — Storage and metadata

**Deliverables:** filesystem blob store, BLAKE3 digest type, SQLite schema/migrations, transactional object mapping, quota accounting.

**Gate:** atomic upload/read/delete, concurrent duplicate writes, restart recovery, integrity checks pass.

## Phase 3 — WebDAV-compatible Axum server

**Deliverables:** observed sccache methods, endpoint/key mapping, streaming handlers, correct miss/status semantics, client compatibility suite.

**Gate:** pinned sccache can read/write against the server; sanitized protocol fixtures are checked in.

## Phase 4 — Authentication and tenant isolation

**Deliverables:** token creation/hash storage/scopes/expiry/revocation, read-only mode, request limits, TLS deployment guide, security tests.

**Gate:** all security-model negative tests pass; no cross-tenant read/write possible.

## Phase 5 — sccache end-to-end integration (P0)

**Deliverables:** local L1 + remote L2 configuration, warm/cold builds, reliable hit/miss stats, failure-mode behavior.

**Gate:** two fresh Linux runners share a verified artifact; repeat on macOS; outputs and tests match.

## Phase 6 — GitHub Action

**Deliverables:** Node 24 Action, sccache installer with trusted checksum verification, environment configuration, read-only support, post-build statistics.

**Gate:** Action smoke tests pass on Linux and macOS; fork PRs receive no private write credentials.

## Phase 7 — Packaging and deployment

**Deliverables:** Linux AMD64/ARM64 Docker images, native Linux/macOS server binaries, persistent volume, non-root runtime, graceful shutdown.

**Gate:** clean deploy, restart, backup/restore smoke test, checksums and SBOM published.

## Phase 8 — Garbage collection

**Deliverables:** LRU/TTL policy, refcount-safe GC, orphan reconciliation, bounded batches, quotas.

**Gate:** GC cannot delete referenced blobs; crash/restart and concurrent upload tests pass.

## Phase 9 — Observability

**Deliverables:** Prometheus metrics, structured logs, health/readiness, request IDs, operator CLI stats.

**Gate:** operator can identify health, traffic, hit/miss, storage pressure, latency and errors.

## Phase 10 — v1.0 reliability and release

**Deliverables:** benchmark report, security review, compatibility matrix, operational docs, release automation, versioning and changelog.

**Gate:** all v1 Definition-of-Done items in `TODO.md` are checked with recorded evidence.

## Post-v1

- S3/R2 blob backend.
- Native CrateJet compiler wrapper/custom protocol if benchmarks justify it.
- Admin UI.
- Multi-node architecture with shared metadata coordination.
- Cache warm-up/prefetch.

Post-v1 items must not delay the v1 remote-cache proof.
