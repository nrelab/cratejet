# ADR 0001: Use sccache and WebDAV for the v1 compiler integration

- Status: Accepted for initial implementation
- Date: 2026-11-29

## Context

A correct Rust compiler wrapper must understand compiler invocations, toolchains, inputs, outputs, and restore semantics. Reimplementing this before proving the remote storage service substantially increases scope and correctness risk.

sccache already provides Cargo integration through `RUSTC_WRAPPER`, WebDAV remote storage, and multi-level caching.

## Decision

Use sccache as the v1 compiler wrapper and implement a focused WebDAV-compatible CrateJet server. Keep a future native CrateJet compiler client as a post-v1 possibility.

## Consequences

- Faster route to an end-to-end cache proof.
- CrateJet focuses on secure storage, protocol compatibility, observability, and deployment.
- Compatibility must be pinned and tested against actual sccache traffic.
- sccache's supported compiler scenarios and caveats remain relevant.
- CrateJet does not own cache-key derivation in v1.
