---
name: sccache-webdav-compat
description: Verify and implement the WebDAV behavior required by the pinned sccache client.
---

# sccache WebDAV compatibility


## First steps
1. Read `docs/protocol-compatibility.md`.
2. Pin exact sccache version.
3. Capture sanitized method/path/header/status/body fixtures against a test server.
4. Never store authorization headers or token-bearing URLs in fixtures.

## Configuration baseline
Use `SCCACHE_MULTILEVEL_CHAIN=disk,webdav`, `SCCACHE_DIR`, `SCCACHE_WEBDAV_ENDPOINT`, `SCCACHE_WEBDAV_KEY_PREFIX`, and `SCCACHE_WEBDAV_TOKEN`. Read-only mode uses `SCCACHE_WEBDAV_RW_MODE=READ_ONLY`. Verify these against the exact pinned release.

## Implementation rules
- Implement observed client behavior, not assumed full WebDAV.
- Preserve endpoint base paths.
- Decode/validate path segments exactly once.
- Reject dot segments and encoded traversal.
- Return a real miss response for missing keys.
- Make PUT atomic and idempotent for identical bytes.
- Define conflicting key writes and retry behavior.
- Support PROPFIND/MKCOL if required; test `SCCACHE_WEBDAV_DISABLE_CREATE_DIR` as a separate compatibility mode.

## Gate
A real pinned sccache binary must upload from one process and retrieve from another with an empty local cache. Unit tests alone are insufficient.
