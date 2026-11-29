---
name: reliability-testing
description: Design unit, integration, fault-injection, and end-to-end tests for CrateJet.
---

# Reliability and correctness testing


## Test priorities
1. Cache correctness and no false hits.
2. Atomic storage and metadata consistency.
3. Auth/tenant isolation.
4. Real sccache protocol compatibility.
5. Fresh-runner remote hit.
6. Cross-platform Action behavior.
7. Failure and recovery.

## P0 two-runner test
Runner A with empty L1 compiles/uploads; Runner B with empty L1 retrieves from L2. Use same OS, arch, Rust toolchain, target, features, flags, lockfile and checkout path normalization. Assert remote traffic/hit metrics and verify outputs by running tests/binaries.

## Fault injection
Abort PUT at byte N; kill server after blob publication before metadata commit; kill during metadata commit; fill disk; lock SQLite; delete blob behind metadata; corrupt blob; run concurrent PUT/GET/DELETE/GC; shut down server during build.

## Rules
- No test can infer hit solely from build duration.
- Avoid timing-only correctness tests.
- Keep fixtures sanitized.
- Report skipped tests and environmental blockers plainly.
