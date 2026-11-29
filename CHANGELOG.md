# Changelog

All notable changes will be documented here.

## Unreleased

- Initial CrateJet repository scaffold.
- Rust workspace and starter crates.
- Streaming filesystem blob store with atomic no-clobber publication (CJ-0101, CJ-0102).
- SQLite metadata schema v1: tenants, tokens, blobs, cache objects with transactional mappings and refcounts (CJ-0103, CJ-0104).
- Bearer-token auth with hash-only persistence, read/write scopes, expiry, and revocation (CJ-0301–CJ-0303).
- sccache WebDAV subset: PUT/GET/HEAD/DELETE/PROPFIND/MKCOL/OPTIONS with path-traversal hardening, upload limits, and tenant quotas (CJ-0202–CJ-0204, CJ-0206).
- Startup reconciliation for temp files and grace-period orphan blobs (partial CJ-0105).
- sccache pinned to v0.19.0 with upgrade policy (CJ-0001); Cargo.lock committed (CJ-0005).
- Architecture, storage, protocol, security, and testing documentation.
- Agent instructions, specialist agents, reusable skills, and prompts.
- Prioritized TODO and phase-gated roadmap.
- CI and Linux Docker build scaffolding.
