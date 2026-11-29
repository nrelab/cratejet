# Storage design

## v1 backend

Single-node filesystem blob store plus SQLite metadata. No external Redis, PostgreSQL, or object-storage service is required.

## Disk layout

```text
CRATEJET_DATA_DIR/
  blobs/<tenant-id>/<digest-prefix>/<digest-suffix>
  tmp/<random-upload-id>
  metadata/cratejet.sqlite3
  backups/
```

The tenant segment is part of the physical identity in v1 so physical deduplication does not leak equality across tenants. The digest is the BLAKE3 hash of bytes, not the sccache key.

## Metadata tables (target schema)

- `tenants(id, name, created_at)`
- `namespaces(id, tenant_id, name, max_storage_bytes, created_at)`
- `objects(tenant_id, namespace_id, cache_key, blob_digest, size_bytes, created_at, last_accessed_at, expires_at)` with unique `(tenant_id, namespace_id, cache_key)`
- `blobs(tenant_id, digest, size_bytes, ref_count, created_at, last_accessed_at)` with unique `(tenant_id, digest)`
- `tokens(id, tenant_id, token_hash, namespace_prefix, can_read, can_write, expires_at, revoked_at, created_at)`
- `schema_migrations(version, applied_at)`

Add supporting indexes for object lookup, last access, expiration, and token lookup. Enforce foreign keys. Decide whether namespace accounting is logical bytes, unique physical bytes, or both; expose both metrics if useful.

## Upload protocol

- Generate a random temp filename, not one derived from an untrusted key.
- Stream to disk with a bounded buffer and calculate digest while writing.
- Enforce size and quota as bytes arrive.
- Flush/sync according to the documented durability policy.
- Publish immutable digest-addressed blob atomically without overwriting a different file.
- Commit object mapping and refcount in a transaction.
- If commit fails after blob publication, leave an orphan for delayed reconciliation.
- Do not delete a blob immediately after an uncertain metadata outcome.

## Download protocol

- Resolve metadata before opening the blob.
- Validate digest syntax through a typed digest parser.
- Verify integrity at upload; optionally reverify during scrubbing or sampled reads.
- Stream from disk; never buffer arbitrary artifact sizes.
- Treat metadata-to-missing-blob as an integrity incident, not an ordinary cache miss.

## Concurrency and crash safety

- Upload IDs are unique and never user-controlled.
- Blob publication is immutable and race-safe across concurrent identical uploads.
- Metadata mapping/refcount changes share a transaction.
- GC claims work in bounded batches and cannot race a newly created reference.
- Startup recovery scans stale temp files and audits inconsistent references.
- SQLite WAL/busy timeout are starting defaults; tune using measured concurrency and I/O.

## Garbage collection

LRU and TTL are policy inputs, not immediate delete commands. An object mapping can be evicted only under quota/expiry policy; physical blob deletion happens only at zero references plus a grace period. Run bounded batches and expose reclaimed bytes and failures.

## Future object storage

Add S3/R2 only after v1 semantics are stable. The `BlobStore` interface must preserve immutability, integrity checks, tenant isolation, and streaming. Multi-node metadata coordination is a separate architecture project.
