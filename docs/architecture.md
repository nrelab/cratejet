# Architecture

## Product boundary

CrateJet v1 is a single-node remote storage service for sccache. sccache remains responsible for compiler invocation analysis, compiler cache keys, cache hit/miss decisions, and artifact restore semantics. CrateJet authenticates requests and stores opaque cache objects.

## Runtime topology

- **GitHub Actions runner:** Linux or macOS.
- **Action:** Node 24 JavaScript Action; detects OS/architecture, installs a checksum-verified sccache binary, writes environment configuration, and prints post-build stats.
- **Compiler wrapper:** sccache configured as `RUSTC_WRAPPER`.
- **L1:** per-runner local disk cache.
- **L2:** shared CrateJet WebDAV endpoint.
- **Server:** Rust + Tokio + Axum + Tower.
- **Metadata:** SQLite in WAL mode, local persistent volume.
- **Blobs:** BLAKE3 content-addressed filesystem objects, tenant-scoped in v1.
- **Future storage:** S3/R2 via a `BlobStore` implementation after v1.

## Crate boundaries

| Crate | Owns | Must not own |
|---|---|---|
| `cratejet-core` | domain IDs, key types, digest, error types | HTTP, SQL, filesystem |
| `cratejet-storage` | blob abstraction, filesystem blob I/O | cache-key semantics, HTTP auth |
| `cratejet-metadata` | object mappings, token metadata, quota and GC records | blob byte streaming |
| `cratejet-auth` | token hashes, scopes, expiry, authorization decisions | request routing |
| `cratejet-protocol` | sccache WebDAV compatibility and key mapping | persistence implementation |
| `cratejet-server` | Axum routes, middleware, application composition | CLI parsing |
| `cratejet-cli` | serve/admin commands and config entrypoint | domain logic |

Dependencies point inward. Server composes the domain crates; domain crates do not import server types.

## Request path

### PUT

1. Parse a bounded request and validate opaque key syntax.
2. Authenticate bearer token and authorize tenant/namespace/write scope.
3. Stream body into a unique temporary file while calculating BLAKE3.
4. Enforce per-object and tenant quotas while bytes arrive.
5. Flush and atomically publish immutable blob bytes.
6. In one metadata transaction, update object mapping and reference counts.
7. Commit, then return success.
8. Reconcile unreferenced temp files asynchronously.

A blob must not be visible through a cache-key mapping before its bytes are durable. Avoid holding a DB transaction during the network body transfer.

### GET

1. Authenticate and authorize read scope.
2. Resolve tenant + namespace + opaque cache key.
3. Return a genuine not-found response on miss.
4. Open the immutable blob and stream it with bounded buffers.
5. Update last-access metadata without blocking the transfer path unnecessarily.

### DELETE

Delete the cache-key mapping transactionally and decrement a blob reference count. Physical deletion is a GC operation after a verified zero reference count; it must be race-safe with concurrent PUT/GET.

## Namespace model

A cache object is addressed by `(tenant_id, namespace, client_key)`. The namespace may represent organization/repository/branch policy, but the server treats the client key as opaque. Authentication scopes constrain which namespaces a token can access. Never trust a client-supplied tenant ID as authorization.

Do not invent cross-platform key rewriting. sccache's compiler key and platform-specific compiler inputs determine whether reuse is valid.

## Consistency model

- SQLite is the authoritative mapping from cache keys to blobs.
- Blob contents are immutable after publication.
- A committed object mapping must always resolve to a verified blob.
- Blob files without metadata are orphans and may be collected after a grace period.
- Metadata referencing absent blobs is corruption and must be surfaced, not converted to a cache miss silently.
- Reference counting is updated in transactions and repaired by reconciliation.

## Deployment

- Linux Docker image with persistent volume: primary self-hosted deployment.
- Native Linux binary: supported server deployment.
- Native macOS binary: development/testing or small local server deployment.
- GitHub-hosted macOS runner: execute the Node 24 action and native sccache client; connect to a remote HTTPS server.
- Docker Desktop on a Mac may run the Linux server container for local development, but it is not the macOS GitHub Actions execution model.

## Scaling boundary

V1 is one server process with one local SQLite database and one local filesystem root. Do not scale horizontally by mounting the same SQLite database on multiple hosts. Multi-instance operation requires a separately designed shared metadata/locking strategy and is post-v1.
