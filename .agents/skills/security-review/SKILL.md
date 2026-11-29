---
name: security-review
description: Threat-model storage, auth, HTTP, CI, and release changes.
---

# CrateJet security review


## Threat model checklist
- What tenant data can this request access?
- Is authorization complete before metadata lookup or blob access?
- Can user-controlled keys influence filesystem paths?
- Are encoded traversal and alternate separators rejected?
- Are request body size, duration, and concurrency bounded?
- Can the token appear in logs, traces, errors, process args, or CI output?
- Can an untrusted fork PR read or write private cache content?
- Can an incomplete upload become visible?
- Can GC delete a blob referenced by a concurrent request?
- Does cross-tenant deduplication leak equality or timing information?

## Required negative tests
Missing/invalid/expired/revoked token; wrong tenant/namespace; read-only write attempt; traversal; oversized/aborted upload; disk full; corrupted blob; fork workflow secret exposure; log redaction.

## Review output
Classify findings as Critical/High/Medium/Low, include file/line, exploit preconditions, impact, and concrete fix. Do not approve with unresolved Critical/High issues.
