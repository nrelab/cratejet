---
name: Review a CrateJet change
description: Reusable CrateJet engineering prompt.
---


Review the current diff as an independent senior reviewer. Read `AGENTS.md` and relevant skills. Find correctness bugs, false cache hits, protocol incompatibilities, tenant isolation issues, path traversal, secret leaks, race/crash windows, unbounded resource use, missing tests, and undocumented behavior. Prioritize findings by severity and include exact file/line and concrete remediation. Do not summarize style nits ahead of substantive risks. End with approve/request-changes and list tests not run.