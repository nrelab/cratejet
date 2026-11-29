# CrateJet agent and contributor instructions

These instructions apply to the entire repository. Read the relevant skill in `.agents/skills/` before changing a subsystem. For substantial work, use one specialist agent from `.github/agents/` or `.claude/agents/` and ask the reviewer agent to inspect the result.

## Mission

Build a production-quality, self-hosted remote compilation cache for Cargo. V1 uses `sccache` with a WebDAV-compatible server. Do not implement a replacement compiler wrapper as part of v1 unless an approved ADR changes scope.

## Non-negotiable invariants

1. **Cache correctness:** A cache miss is acceptable; returning the wrong artifact is not.
2. **Key ownership:** sccache owns compiler cache-key calculation in v1. CrateJet must not rewrite or reinterpret compiler keys.
3. **Tenant isolation:** All metadata lookups and blob access are tenant-scoped. Never deduplicate across tenants unless a security-reviewed design proves no information leak.
4. **Atomicity:** Incomplete uploads are never visible as committed cache objects. Metadata references must not point to missing blobs.
5. **Streaming:** Production artifact upload/download paths must be bounded-memory streams. Do not collect arbitrary request bodies into `Vec<u8>` in production handlers.
6. **Path safety:** User-controlled paths are opaque keys, not filesystem paths. Never concatenate an untrusted path into a filesystem path.
7. **Secrets:** Never log bearer tokens, authorization headers, raw credentials, or secret-bearing environment values.
8. **Failure semantics:** Cache failures must not be misrepresented as hits. Define and test strict vs best-effort behavior; preserve compilation correctness.
9. **Platform truth:** Docker container actions are Linux-only. Use a Node 24 JavaScript Action for GitHub-hosted Linux and macOS runners. Server Docker images target Linux; native binaries can target Linux and macOS.
10. **Evidence:** Never claim performance, compatibility, security, or test success without a recorded command/result or reproducible test.

## Architecture boundaries

- `cratejet-core`: identifiers, domain types, errors; no HTTP or database dependencies.
- `cratejet-storage`: blob-store abstractions and implementations; no Axum routes.
- `cratejet-metadata`: transactional metadata; no HTTP types.
- `cratejet-auth`: token parsing/verification and authorization policy.
- `cratejet-protocol`: WebDAV compatibility rules and key-path mapping.
- `cratejet-server`: HTTP composition, middleware, request/response mapping.
- `cratejet-cli`: operator-facing commands; no business logic.
- `action/`: JavaScript Action setup and post-build reporting; no server logic.

Keep dependencies flowing inward. Core must not depend on server, metadata, or CLI crates.

## Rust quality rules

- Use the workspace toolchain and shared dependency versions.
- Prefer explicit types and small functions over clever abstractions.
- Avoid `unwrap()`/`expect()` in production paths; explain any invariant-based exception.
- Propagate contextual errors; do not discard I/O or database errors.
- Do not hold a SQLite transaction or mutex across a long network transfer.
- Use bounded concurrency and backpressure.
- Avoid unsafe Rust. Any proposed unsafe block requires an ADR and a focused safety review.
- Run `cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D warnings`, and `cargo test --workspace` before declaring Rust work complete.

## API and storage rules

- Match only the WebDAV subset required by the pinned sccache client; prove it with captured-client integration tests.
- Treat `SCCACHE_WEBDAV_DISABLE_CREATE_DIR` as a compatibility option, not an excuse to skip testing PROPFIND/MKCOL behavior.
- Separate the sccache cache key from the BLAKE3 digest of blob bytes.
- Use temp files + atomic publication for filesystem blobs.
- Update object mapping and refcounts transactionally.
- Reconcile orphan files and dangling metadata on startup or scheduled maintenance.
- Enforce object size, request duration, concurrency, tenant quota, and storage limits.

## Testing requirements

- Unit tests for domain and path validation.
- Storage tests for atomicity, duplicate bytes, corrupt files, restart, and concurrent writes.
- Metadata tests for transaction rollback and referential consistency.
- Protocol tests against the actual pinned sccache binary.
- Integration test: Runner A writes, fresh Runner B reads, with a verified remote hit.
- Security tests for unauthorized access, revoked token, tenant isolation, path traversal, oversized upload, and fork-PR workflow behavior.
- Cross-platform Action tests on Linux x64/arm64 and macOS Intel/Apple Silicon as available.

## Change workflow

1. Read `TODO.md`, `ROADMAP.md`, the relevant ADRs, and the relevant skill.
2. Identify the task ID and its acceptance criteria. If no task exists, add one before implementation.
3. State assumptions and risks in the PR description or task notes.
4. Implement the smallest complete vertical slice.
5. Add tests and update docs.
6. Run the required checks; record any check that could not run and why.
7. Update `TODO.md` and `ROADMAP.md` only when evidence supports the status change.
8. Request an independent review for storage, auth, protocol, and release changes.

## Scope control

Do not introduce Redis, PostgreSQL, Kubernetes, S3/R2, a dashboard, custom binary protocol, or custom rustc wrapper into v1 without an accepted ADR. Prefer a simple single-node Linux server with SQLite and filesystem storage first.
