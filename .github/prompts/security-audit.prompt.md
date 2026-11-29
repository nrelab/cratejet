---
name: Audit CrateJet security
description: Reusable CrateJet engineering prompt.
---


Perform an adversarial security review of **[COMPONENT/CHANGE]**. Read `docs/security-model.md`, `AGENTS.md`, and the security skill. Assess identity/auth-before-lookup, tenant/namespace scoping, token lifetime/revocation, timing and equality leaks, encoded path traversal, request-size/time/concurrency limits, upload atomicity, GC races, log/trace redaction, Docker permissions, TLS, GitHub fork PR secrets, and release binary provenance. Produce severity-ranked findings with exploit path and fix. Do not approve unresolved Critical/High issues.