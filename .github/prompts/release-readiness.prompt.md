---
name: Assess CrateJet release readiness
description: Reusable CrateJet engineering prompt.
---


Evaluate CrateJet against the v1 Definition of Done in `TODO.md`, release roadmap, security model, and release skill. Check cross-platform binaries, Linux Docker images, Node 24 Action, pinned sccache compatibility, two-runner integration, security tests, GC safety, metrics, backups, checksums, SBOM, provenance, docs, and rollback. Return GO/NO-GO with evidence links/commands and blockers. Do not waive missing P0 gates.