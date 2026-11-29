---
name: rust-workspace-development
description: Implement idiomatic Rust changes inside the CrateJet Cargo workspace.
---

# Rust workspace development


## Workflow
1. Read root `AGENTS.md` and inspect neighboring crate patterns.
2. Confirm the task ID and owning crate.
3. Keep domain types in `cratejet-core`; do not leak Axum/SQLx types into core.
4. Use shared dependency versions from root `Cargo.toml`.
5. Prefer typed errors and explicit resource ownership.
6. Avoid `unwrap`/`expect` in production code; workspace Clippy denies them.
7. Add unit/component tests and update docs/TODO.
8. Run format, Clippy, and workspace tests.

## Performance and correctness
- Avoid unbounded channels and spawned task fan-out.
- Do not hold DB transactions over network transfers.
- Apply backpressure; cap concurrent uploads.
- Never buffer arbitrary artifact bodies into `Vec<u8>` in production paths.
- Avoid unsafe Rust. Propose an ADR and safety review if unavoidable.

## Completion report
List files changed, task ID, tests run with exact outcomes, checks not run, compatibility risks, and follow-up TODOs.
