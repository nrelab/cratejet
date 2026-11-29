---
name: architecture-guardrails
description: Apply CrateJet boundaries, invariants, and ADR discipline when changing system design.
---

# Architecture guardrails


## Workflow
1. Read `AGENTS.md`, `ROADMAP.md`, and relevant ADRs.
2. Locate the owning crate and identify dependency direction.
3. Preserve sccache as cache-key owner for v1.
4. State data flow, failure semantics, security boundary, and consistency implications.
5. If cache-key semantics, protocol, storage consistency, tenant isolation, or deployment topology changes, write an ADR before implementation.
6. Update architecture docs and TODO acceptance criteria.

## Hard constraints
- Cache misses are acceptable; wrong hits are not.
- Tenant identity comes from validated authentication context, not untrusted request paths.
- The key supplied by sccache is opaque; blob digest is BLAKE3(bytes).
- v1 is single-node SQLite + filesystem.
- Do not add Redis/Postgres/Kubernetes or a native compiler wrapper without an accepted ADR.
- GitHub Action runs as Node 24 on Linux/macOS; Docker container actions are Linux-only.

## Output
Provide: current design, proposed delta, affected crates, failure modes, migration/compatibility impact, tests, docs, and whether an ADR is required.
