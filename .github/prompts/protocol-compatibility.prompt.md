---
name: Verify sccache WebDAV compatibility
description: Reusable CrateJet engineering prompt.
---


Verify CrateJet against pinned sccache **[VERSION]**. Read `docs/protocol-compatibility.md`. Capture real requests and responses with secrets removed. Determine exact methods, URL encoding, prefix behavior, required headers/statuses, create-directory behavior, retry behavior, and read-only behavior. Add sanitized fixtures and automated tests. Prove one process uploads and a fresh process with empty local cache retrieves the object. Do not assume full WebDAV is required.