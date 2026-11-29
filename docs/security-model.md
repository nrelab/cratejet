# Security model

## Assets

- Compilation artifacts and their metadata.
- Repository/tenant separation.
- Cache credentials and token scopes.
- Storage integrity and service availability.
- GitHub Actions workflow secrets.

## Trust boundaries

1. GitHub Actions workflow to action process.
2. sccache client to HTTPS endpoint.
3. HTTP request to authenticated tenant/namespace.
4. Server process to SQLite and filesystem.
5. Operator to administrative CLI/configuration.

## Required controls before public deployment

- TLS on every external connection; terminate TLS at a trusted reverse proxy or the server.
- Store only token hashes; generate high-entropy secrets; support scopes, expiry, and revocation.
- Constant-time comparison for secret verification where applicable.
- Authorize tenant + namespace + operation before metadata lookup.
- No cross-tenant blob deduplication in v1.
- Reject path traversal and encoded traversal; opaque client keys never become disk paths.
- Apply max object size, request timeout, concurrency limit, per-token rate limit, tenant quota, and storage cap.
- Stream bodies to disk with bounded buffers.
- Restrict data directory permissions; run Docker as non-root.
- Redact Authorization headers, tokens, and secret-bearing environment values.
- Separate read-only and read/write tokens.
- Protect admin endpoints and CLI operations.
- Log access decisions without logging secrets or artifact contents.

## GitHub Actions threat model

- Forked pull requests are untrusted. Do not expose private write credentials to them.
- Avoid privileged `pull_request_target` workflows that execute untrusted checkout code.
- A cache read token can still disclose artifacts; only make it available to jobs trusted to read them.
- Use read-only credentials for untrusted-but-approved read scenarios, and only if cache contents are safe to expose.
- Pin third-party Actions to full commit SHAs in production workflows.
- Validate downloaded binaries using checksums from a trusted release manifest; do not trust a checksum fetched from the same compromised URL without signature/release provenance controls.

## Incident response

Document token revocation, tenant quarantine, suspicious write investigation, artifact deletion, storage restore, and audit-log retention before v1.0.

## Security review exit gate

No public release until unauthorized access, cross-tenant access, token revocation, path traversal, oversized uploads, incomplete uploads, and fork-PR secret exposure tests pass.
