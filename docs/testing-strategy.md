# Testing strategy

## Test pyramid

1. Unit tests for domain types, digests, path validation, token scope decisions, quota arithmetic.
2. Component tests for filesystem atomicity and metadata transactions.
3. Protocol tests that replay captured sanitized sccache WebDAV requests.
4. End-to-end tests with a real pinned sccache binary and a representative Rust workspace.
5. Cross-platform Action smoke tests on Linux and macOS.
6. Load/reliability tests for concurrency, slow networks, restarts, and GC.

## P0 integration proof

**Runner A → CrateJet → fresh Runner B**

- Same OS, CPU architecture, Rust toolchain, target, features, compiler flags, and build inputs.
- Runner A starts without a local cache and compiles/uploads.
- Runner B starts with an empty local cache and compiles the same workload.
- Assert remote reads occurred and the expected compiler work was avoided.
- Compare build/test outputs; run the test executable.
- Verify the server hit/miss/bytes metrics.
- Repeat with a compatible macOS pair after Linux.

## Negative tests

- Missing/invalid/expired/revoked token.
- Token scoped to another tenant/namespace.
- Read-only token attempts PUT/DELETE.
- URL-encoded traversal, dot segments, backslashes, invalid digest.
- Oversized, truncated, aborted, and slow uploads.
- Duplicate simultaneous uploads of identical bytes.
- Conflicting writes to one cache key.
- DB unavailable, disk full, read-only filesystem, blob missing, blob corruption.
- Restart during upload and during GC.
- Remote cache unavailable while a build runs.
- Fork pull request receives no private write secret.

## Cross-platform matrix

| Host | Action runtime | Server deployment |
|---|---|---|
| Ubuntu x86_64 | Node 24 | Docker/native Linux |
| Ubuntu ARM64 | Node 24 | Docker/native Linux |
| macOS Intel | Node 24 | Native server for test/dev |
| macOS Apple Silicon | Node 24 | Native server for test/dev |

GitHub-hosted macOS workflow runs the JavaScript action and native sccache binary. Do not use a Docker container action for macOS jobs.

## Required pre-merge checks

```bash
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

Add `cargo audit` / `cargo deny` and Node tests once those toolchains/configs are present. Tests unavailable in the current environment must be reported as not run, never assumed passed.
