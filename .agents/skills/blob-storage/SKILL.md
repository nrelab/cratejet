---
name: blob-storage
description: Implement safe, immutable, tenant-scoped content-addressed storage.
---

# Blob storage engineering


## Model
- Client cache key: opaque sccache key.
- Blob digest: BLAKE3 hash of uploaded bytes.
- Mapping: tenant + namespace + client key -> tenant-scoped blob digest.

## Upload invariants
1. Random server-generated temp path.
2. Stream with bounded buffers while hashing.
3. Enforce object-size and quota limits while streaming.
4. Flush according to durability policy.
5. Atomically publish immutable digest path without clobbering.
6. Transactionally update mapping/refcount.
7. Leave uncertain outcomes for reconciliation; do not eagerly delete possibly referenced blobs.

## Download invariants
- Resolve authorized metadata before file access.
- Validate digest through a typed parser.
- Stream bytes; no unbounded memory allocation.
- A mapping to a missing/corrupt blob is an integrity incident, not a normal miss.

## GC invariants
- Evict mappings under TTL/LRU policy.
- Delete physical blobs only when reference count is zero plus grace period.
- Use bounded batches and safe claims/locking.
- Test concurrent upload/GET/GC and crash recovery.

## Required tests
Duplicate uploads, concurrent same-digest uploads, atomic publication, aborted upload, digest mismatch, disk full, restart, orphan reconciliation, refcount correctness, and no cross-tenant dedup leak.
