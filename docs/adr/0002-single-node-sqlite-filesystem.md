# ADR 0002: Single-node SQLite and filesystem storage for v1

- Status: Accepted for initial implementation
- Date: 2026-11-29

## Context

The first useful product needs predictable self-hosted deployment without external infrastructure.

## Decision

Run one server process with SQLite metadata and tenant-scoped BLAKE3-addressed filesystem blobs on a persistent volume.

## Consequences

- Easy Docker deployment and local operations.
- SQLite transactions provide mapping/refcount consistency.
- One node is the explicit scaling boundary.
- Shared SQLite over network filesystems and naive multi-process writers are out of scope.
- S3/R2 and multi-node metadata coordination require separate ADRs.
