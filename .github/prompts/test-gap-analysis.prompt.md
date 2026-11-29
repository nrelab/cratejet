---
name: Find test gaps
description: Reusable CrateJet engineering prompt.
---


Compare current implementation and tests against `TODO.md`, `docs/testing-strategy.md`, and relevant skill acceptance criteria. Identify untested behavior and rank gaps P0/P1/P2. For each gap provide the risk, deterministic test design, fixtures/fault injection needed, and command/CI job that should run it. Focus on false hits, crash consistency, tenant isolation, protocol compatibility, and the two-fresh-runner proof.