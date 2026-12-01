# Deployment guide

CrateJet is a single-node server: one process, SQLite metadata (WAL mode),
filesystem blob storage. It is **not** safe to run multiple replicas against
the same volume — SQLite and the blob store are single-writer.

## Topology

```text
sccache clients ──HTTPS──▶ reverse proxy (TLS) ──HTTP──▶ cratejet :8080
                              │                            │
                              │                            ├─ /var/lib/cratejet/cratejet.db* (SQLite WAL)
                              │                            └─ /var/lib/cratejet/storage/ (blobs + tmp)
                              └── only the proxy can reach the server
```

The server has **no TLS support**; terminate TLS at a reverse proxy and keep
port 8080 on a private network/localhost.

## Docker (recommended)

```sh
docker build -t cratejet:latest .
docker run -d --name cratejet \
  -p 127.0.0.1:8080:8080 \
  -v cratejet-data:/var/lib/cratejet \
  -e CRATEJET_KEY_PREFIX=org/myrepo \
  -e RUST_LOG=info \
  --restart unless-stopped \
  cratejet:latest
```

Or `docker compose -f docker/compose.yaml up -d`. Prebuilt multi-arch images
are published with each `v*` release (linux/amd64 + linux/arm64).

### Environment reference

| Variable | Default | Purpose |
| --- | --- | --- |
| `CRATEJET_BIND` | `0.0.0.0:8080` | Listen address |
| `CRATEJET_DATABASE` | `/var/lib/cratejet/cratejet.db` | SQLite path |
| `CRATEJET_STORAGE_ROOT` | `/var/lib/cratejet/storage` | Blob root |
| `CRATEJET_ENDPOINT_PREFIX` | `/cache` | WebDAV mount prefix |
| `CRATEJET_KEY_PREFIX` | *(empty)* | Server-side key prefix |
| `CRATEJET_MAX_OBJECT_SIZE` | 2 GiB | Per-object cap |
| `CRATEJET_MAX_CONCURRENT_UPLOADS` | 8 | Concurrent PUT streams |
| `CRATEJET_MAX_CONCURRENT_REQUESTS` | 256 | In-flight WebDAV cap (503 beyond) |
| `CRATEJET_TENANT_QUOTA_BYTES` | *(unlimited)* | Per-tenant quota |
| `CRATEJET_ORPHAN_GRACE_SECS` | 3600 | Orphan/temp grace period |
| `CRATEJET_REQUEST_TIMEOUT_SECS` | 300 | Per-request handler timeout |
| `CRATEJET_SHUTDOWN_TIMEOUT_SECS` | 30 | Graceful drain bound |
| `CRATEJET_GC_INTERVAL_SECS` | 3600 | Seconds between GC passes; 0 disables |
| `CRATEJET_GC_BATCH_SIZE` | 1000 | Max mappings evicted per tenant per pass |
| `CRATEJET_GC_TTL_SECS` | 0 | Evict objects idle longer than this; 0 disables |
| `RUST_LOG` | `info` | tracing filter |

All flags also exist as `cratejet serve --flags`.

### Garbage collection

Every `CRATEJET_GC_INTERVAL_SECS` (default 1h, 0 disables) the server runs a
bounded GC pass per tenant:

- **Quota pressure**: if a tenant's mapped bytes exceed
  `CRATEJET_TENANT_QUOTA_BYTES`, the least-recently-used objects are evicted
  until usage fits again. Objects touched within `CRATEJET_ORPHAN_GRACE_SECS`
  are never evicted, protecting in-flight uploads.
- **TTL**: with `CRATEJET_GC_TTL_SECS` > 0, objects idle longer than that are
  evicted even without quota pressure.

Eviction removes the object mapping and decrements the blob refcount in one
transaction; the blob file is deleted only when its refcount reaches zero and
it is older than the orphan grace period, so a cache miss — never a wrong
artifact — is the worst outcome.

## Health checks

| Endpoint | Meaning |
| --- | --- |
| `GET /health/live` | Process is up (no dependencies checked) |
| `GET /health/ready` | SQLite ping **and** storage-root write probe succeed |

The image has a built-in `HEALTHCHECK` on `/health/ready`. For orchestrators:

- **Docker/K8s liveness**: `/health/live`
- **Docker/K8s readiness**: `/health/ready`
- **Prometheus-style uptime checks**: either; prefer `/health/ready` for alerting

## Persistent volume

Mount a volume at `/var/lib/cratejet`. It contains:

```text
cratejet.db, cratejet.db-wal, cratejet.db-shm   # SQLite (WAL mode)
storage/blobs/...                              # committed objects
storage/tmp/...                                # in-flight uploads
```

Requirements:

- **Durable disk.** Blob loss is a cache miss (safe); database loss orphans
  blobs and loses all issued tokens.
- **Single node.** Do not share the volume between replicas.
- Back up **both** the database and `storage/` together — they reference
  each other.

## Backup and restore

SQLite runs in WAL mode, so copying `cratejet.db` while the server runs can
capture an inconsistent state. Always quiesce first.

### Backup (cold, recommended)

```sh
docker stop cratejet
docker run --rm -v cratejet-data:/data -v "$PWD":/backup alpine \
  tar czf /backup/cratejet-backup-$(date +%F).tar.gz -C /data .
docker start cratejet
```

### Backup (hot, sqlite3 on host)

If you run the binary natively and have `sqlite3`:

```sh
sqlite3 /var/lib/cratejet/cratejet.db ".backup '/backup/cratejet.db'"
tar czf cratejet-blobs-$(date +%F).tar.gz -C /var/lib/cratejet storage
```

Take the blob archive immediately after — objects written between the two
steps are simply absent from the backup (a safe cache miss on restore).

### Restore

```sh
docker stop cratejet
# replace volume contents with the backup
docker run --rm -v cratejet-data:/data -v "$PWD":/backup alpine \
  sh -c 'rm -rf /data/* && tar xzf /backup/cratejet-backup-*.tar.gz -C /data'
docker start cratejet
```

On startup, `reconcile()` removes interrupted-upload temp files and dangling
metadata, so a slightly stale backup degrades gracefully. Issued tokens keep
working — only token *hashes* are stored, and the backup preserves them.

## TLS reverse proxy

### Caddy (simplest)

```caddyfile
cache.example.com {
    reverse_proxy cratejet:8080
}
```

### nginx

CrateJet streams large PUT bodies; disable request buffering and raise the
body limit and timeouts:

```nginx
server {
    listen 443 ssl;
    server_name cache.example.com;

    ssl_certificate     /etc/letsencrypt/live/cache.example.com/fullchain.pem;
    ssl_certificate_key /etc/letsencrypt/live/cache.example.com/privkey.pem;

    client_max_body_size 0;              # artifacts can be up to 2 GiB
    proxy_request_buffering off;         # stream uploads through
    proxy_read_timeout 300s;
    proxy_send_timeout 300s;

    location / {
        proxy_pass http://cratejet:8080;
        proxy_set_header Host $host;
        proxy_set_header X-Forwarded-Proto https;
        # Do NOT add auth headers here; clients send their own bearer token.
    }
}
```

Point clients at `https://cache.example.com/cache` (the `/cache` prefix is
`CRATEJET_ENDPOINT_PREFIX`).

## Token operations

```sh
# inside the container or on the host with the same database path
docker exec cratejet cratejet token create \
  --tenant my-org --name ci --scopes read,write --expires-in-days 90

docker exec cratejet cratejet token revoke <token-id>
```

The secret is printed **once**; store it in your CI secret manager immediately.
Use `--scopes read` for untrusted/fork-PR consumers.
