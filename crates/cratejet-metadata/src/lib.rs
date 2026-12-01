//! SQLite metadata layer. Object mappings and blob refcounts are updated
//! transactionally; a mapping must never point at a missing blob, and a blob
//! file is only deleted when its refcount reaches zero.

use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

use cratejet_core::BlobDigest;
use sqlx::sqlite::SqliteConnectOptions;
use sqlx::{Row, SqlitePool};

pub const SCHEMA_VERSION: i64 = 1;

const MIGRATIONS: &[&str] = &[
    // version 1
    r#"
    CREATE TABLE tenants (
        tenant_id   TEXT PRIMARY KEY,
        created_at  INTEGER NOT NULL
    );

    CREATE TABLE tokens (
        token_id     TEXT PRIMARY KEY,
        tenant_id    TEXT NOT NULL REFERENCES tenants(tenant_id),
        name         TEXT NOT NULL,
        token_hash   TEXT NOT NULL UNIQUE,
        scopes       TEXT NOT NULL,
        expires_at   INTEGER,
        revoked_at   INTEGER,
        created_at   INTEGER NOT NULL,
        last_used_at INTEGER
    );
    CREATE INDEX idx_tokens_tenant ON tokens(tenant_id);

    CREATE TABLE blobs (
        digest         TEXT PRIMARY KEY,
        size_bytes     INTEGER NOT NULL CHECK (size_bytes >= 0),
        refcount       INTEGER NOT NULL DEFAULT 0 CHECK (refcount >= 0),
        created_at     INTEGER NOT NULL,
        last_access_at INTEGER
    );

    CREATE TABLE cache_objects (
        tenant_id      TEXT NOT NULL,
        namespace      TEXT NOT NULL,
        object_key     TEXT NOT NULL,
        blob_digest    TEXT NOT NULL REFERENCES blobs(digest),
        size_bytes     INTEGER NOT NULL CHECK (size_bytes >= 0),
        created_at     INTEGER NOT NULL,
        last_access_at INTEGER,
        PRIMARY KEY (tenant_id, namespace, object_key)
    );
    CREATE INDEX idx_cache_objects_digest ON cache_objects(blob_digest);
    "#,
];

#[derive(Debug, thiserror::Error)]
pub enum MetadataError {
    #[error("metadata database error: {0}")]
    Database(#[from] sqlx::Error),
    #[error("metadata integrity error: {0}")]
    Integrity(String),
}

fn unix_now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

#[derive(Clone)]
pub struct MetadataStore {
    pool: SqlitePool,
}

/// Outcome of inserting a cache-object mapping.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum PutMapping {
    /// New mapping inserted; blob refcount incremented.
    Inserted,
    /// Mapping already existed pointing at the same digest; no refcount change.
    ExistingSame,
    /// Mapping already existed pointing at a different digest.
    Conflict { existing_digest: BlobDigest },
}

#[derive(Clone, Debug)]
pub struct ObjectRecord {
    pub digest: BlobDigest,
    pub size_bytes: i64,
    /// Unix seconds; `last_access_at` when present, else `created_at`.
    pub modified_at: i64,
}

#[derive(Clone, Debug)]
pub struct TokenRecord {
    pub token_id: String,
    pub tenant_id: String,
    pub name: String,
    pub scopes: String,
    pub expires_at: Option<i64>,
    pub revoked_at: Option<i64>,
}

#[derive(Clone, Debug)]
pub struct OrphanBlob {
    pub digest: BlobDigest,
    pub size_bytes: i64,
}

/// Eviction candidate: an object mapping ordered by effective access time.
#[derive(Clone, Debug)]
pub struct GcCandidate {
    pub namespace: String,
    pub object_key: String,
    pub digest: BlobDigest,
    pub size_bytes: i64,
    /// `COALESCE(last_access_at, created_at)` — the LRU clock.
    pub access_at: i64,
}

impl MetadataStore {
    pub async fn open(path: impl AsRef<Path>) -> Result<Self, MetadataError> {
        let options = SqliteConnectOptions::new()
            .filename(path)
            .create_if_missing(true)
            .journal_mode(sqlx::sqlite::SqliteJournalMode::Wal)
            .foreign_keys(true)
            .busy_timeout(std::time::Duration::from_secs(5));
        let pool = SqlitePool::connect_with(options).await?;
        let store = Self { pool };
        store.migrate().await?;
        Ok(store)
    }

    pub fn pool(&self) -> &SqlitePool {
        &self.pool
    }

    /// Acquire a connection inside an IMMEDIATE transaction. Unlike the
    /// default deferred `BEGIN`, this takes the write lock up front so
    /// `busy_timeout` applies; a deferred read-then-write transaction can
    /// fail instantly with SQLITE_BUSY_SNAPSHOT when a concurrent writer
    /// commits between the read and the write.
    async fn begin_write_tx(
        &self,
    ) -> Result<sqlx::pool::PoolConnection<sqlx::Sqlite>, MetadataError> {
        let mut conn = self.pool.acquire().await?;
        sqlx::query("BEGIN IMMEDIATE").execute(&mut *conn).await?;
        Ok(conn)
    }

    async fn commit_write_tx(
        conn: &mut sqlx::pool::PoolConnection<sqlx::Sqlite>,
    ) -> Result<(), MetadataError> {
        sqlx::query("COMMIT").execute(&mut **conn).await?;
        Ok(())
    }

    async fn rollback_write_tx(conn: &mut sqlx::pool::PoolConnection<sqlx::Sqlite>) {
        let _ = sqlx::query("ROLLBACK").execute(&mut **conn).await;
    }

    async fn migrate(&self) -> Result<(), MetadataError> {
        let mut tx = self.pool.begin().await?;
        sqlx::query(
            "CREATE TABLE IF NOT EXISTS schema_migrations (version INTEGER PRIMARY KEY, applied_at INTEGER NOT NULL)",
        )
        .execute(&mut *tx)
        .await?;
        let current: i64 =
            sqlx::query_scalar("SELECT COALESCE(MAX(version), 0) FROM schema_migrations")
                .fetch_one(&mut *tx)
                .await?;
        for (index, ddl) in MIGRATIONS.iter().enumerate() {
            let version = index as i64 + 1;
            if version <= current {
                continue;
            }
            for statement in ddl.split(';').map(str::trim).filter(|s| !s.is_empty()) {
                sqlx::query(statement).execute(&mut *tx).await?;
            }
            sqlx::query("INSERT INTO schema_migrations(version, applied_at) VALUES (?, ?)")
                .bind(version)
                .bind(unix_now())
                .execute(&mut *tx)
                .await?;
        }
        tx.commit().await?;
        Ok(())
    }

    // ----- tenants -----

    pub async fn ensure_tenant(&self, tenant_id: &str) -> Result<(), MetadataError> {
        sqlx::query("INSERT OR IGNORE INTO tenants(tenant_id, created_at) VALUES (?, ?)")
            .bind(tenant_id)
            .bind(unix_now())
            .execute(&self.pool)
            .await?;
        Ok(())
    }

    // ----- tokens -----

    pub async fn create_token(
        &self,
        token_id: &str,
        tenant_id: &str,
        name: &str,
        token_hash: &str,
        scopes: &str,
        expires_at: Option<i64>,
    ) -> Result<(), MetadataError> {
        self.ensure_tenant(tenant_id).await?;
        sqlx::query(
            "INSERT INTO tokens(token_id, tenant_id, name, token_hash, scopes, expires_at, created_at)
             VALUES (?, ?, ?, ?, ?, ?, ?)",
        )
        .bind(token_id)
        .bind(tenant_id)
        .bind(name)
        .bind(token_hash)
        .bind(scopes)
        .bind(expires_at)
        .bind(unix_now())
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    pub async fn find_token_by_hash(
        &self,
        token_hash: &str,
    ) -> Result<Option<TokenRecord>, MetadataError> {
        let row = sqlx::query(
            "SELECT token_id, tenant_id, name, scopes, expires_at, revoked_at
             FROM tokens WHERE token_hash = ?",
        )
        .bind(token_hash)
        .fetch_optional(&self.pool)
        .await?;
        Ok(row.map(|r| TokenRecord {
            token_id: r.get("token_id"),
            tenant_id: r.get("tenant_id"),
            name: r.get("name"),
            scopes: r.get("scopes"),
            expires_at: r.get("expires_at"),
            revoked_at: r.get("revoked_at"),
        }))
    }

    pub async fn revoke_token(&self, token_id: &str) -> Result<bool, MetadataError> {
        let result = sqlx::query(
            "UPDATE tokens SET revoked_at = ? WHERE token_id = ? AND revoked_at IS NULL",
        )
        .bind(unix_now())
        .bind(token_id)
        .execute(&self.pool)
        .await?;
        Ok(result.rows_affected() > 0)
    }

    pub async fn touch_token(&self, token_id: &str) -> Result<(), MetadataError> {
        sqlx::query("UPDATE tokens SET last_used_at = ? WHERE token_id = ?")
            .bind(unix_now())
            .bind(token_id)
            .execute(&self.pool)
            .await?;
        Ok(())
    }

    // ----- cache objects / blobs -----

    /// Transactionally record `key -> digest` for a tenant+namespace and
    /// increment the blob refcount. Conflicting bytes for an existing key are
    /// reported, never silently overwritten.
    pub async fn put_mapping(
        &self,
        tenant_id: &str,
        namespace: &str,
        object_key: &str,
        digest: &BlobDigest,
        size_bytes: i64,
    ) -> Result<PutMapping, MetadataError> {
        let mut conn = self.begin_write_tx().await?;
        let result = self
            .put_mapping_in_tx(
                &mut conn, tenant_id, namespace, object_key, digest, size_bytes,
            )
            .await;
        match result {
            Ok(mapping) => {
                Self::commit_write_tx(&mut conn).await?;
                Ok(mapping)
            }
            Err(e) => {
                Self::rollback_write_tx(&mut conn).await;
                Err(e)
            }
        }
    }

    async fn put_mapping_in_tx(
        &self,
        conn: &mut sqlx::pool::PoolConnection<sqlx::Sqlite>,
        tenant_id: &str,
        namespace: &str,
        object_key: &str,
        digest: &BlobDigest,
        size_bytes: i64,
    ) -> Result<PutMapping, MetadataError> {
        let existing: Option<String> = sqlx::query_scalar(
            "SELECT blob_digest FROM cache_objects
             WHERE tenant_id = ? AND namespace = ? AND object_key = ?",
        )
        .bind(tenant_id)
        .bind(namespace)
        .bind(object_key)
        .fetch_optional(&mut **conn)
        .await?;
        if let Some(existing_digest) = existing {
            if existing_digest == digest.as_str() {
                return Ok(PutMapping::ExistingSame);
            }
            return Ok(PutMapping::Conflict {
                existing_digest: parse_digest(&existing_digest)?,
            });
        }

        // Ensure the blob row exists and its recorded size agrees with the
        // digest-addressed content. A size mismatch means metadata corruption.
        sqlx::query(
            "INSERT INTO blobs(digest, size_bytes, created_at) VALUES (?, ?, ?)
             ON CONFLICT(digest) DO NOTHING",
        )
        .bind(digest.as_str())
        .bind(size_bytes)
        .bind(unix_now())
        .execute(&mut **conn)
        .await?;
        let recorded_size: i64 =
            sqlx::query_scalar("SELECT size_bytes FROM blobs WHERE digest = ?")
                .bind(digest.as_str())
                .fetch_one(&mut **conn)
                .await?;
        if recorded_size != size_bytes {
            return Err(MetadataError::Integrity(format!(
                "blob {} recorded size {recorded_size} but upload reported {size_bytes}",
                digest.as_str()
            )));
        }

        sqlx::query(
            "INSERT INTO cache_objects(tenant_id, namespace, object_key, blob_digest, size_bytes, created_at)
             VALUES (?, ?, ?, ?, ?, ?)",
        )
        .bind(tenant_id)
        .bind(namespace)
        .bind(object_key)
        .bind(digest.as_str())
        .bind(size_bytes)
        .bind(unix_now())
        .execute(&mut **conn)
        .await?;
        sqlx::query(
            "UPDATE blobs SET refcount = refcount + 1, last_access_at = ? WHERE digest = ?",
        )
        .bind(unix_now())
        .bind(digest.as_str())
        .execute(&mut **conn)
        .await?;
        Ok(PutMapping::Inserted)
    }

    pub async fn get_object(
        &self,
        tenant_id: &str,
        namespace: &str,
        object_key: &str,
    ) -> Result<Option<ObjectRecord>, MetadataError> {
        let row = sqlx::query(
            "SELECT blob_digest, size_bytes, COALESCE(last_access_at, created_at) AS modified_at
             FROM cache_objects
             WHERE tenant_id = ? AND namespace = ? AND object_key = ?",
        )
        .bind(tenant_id)
        .bind(namespace)
        .bind(object_key)
        .fetch_optional(&self.pool)
        .await?;
        let Some(row) = row else {
            return Ok(None);
        };
        let digest_str: String = row.get("blob_digest");
        let digest = parse_digest(&digest_str)?;
        // Best-effort access timestamp; failure must not fail the read.
        let _ = sqlx::query(
            "UPDATE cache_objects SET last_access_at = ?
             WHERE tenant_id = ? AND namespace = ? AND object_key = ?",
        )
        .bind(unix_now())
        .bind(tenant_id)
        .bind(namespace)
        .bind(object_key)
        .execute(&self.pool)
        .await;
        Ok(Some(ObjectRecord {
            digest,
            size_bytes: row.get("size_bytes"),
            modified_at: row.get("modified_at"),
        }))
    }

    /// Remove a mapping and decrement the blob refcount in one transaction.
    /// Returns the freed digest when a mapping was removed.
    pub async fn delete_object(
        &self,
        tenant_id: &str,
        namespace: &str,
        object_key: &str,
    ) -> Result<Option<BlobDigest>, MetadataError> {
        let mut conn = self.begin_write_tx().await?;
        let result = self
            .delete_object_in_tx(&mut conn, tenant_id, namespace, object_key)
            .await;
        match result {
            Ok(digest) => {
                Self::commit_write_tx(&mut conn).await?;
                Ok(digest)
            }
            Err(e) => {
                Self::rollback_write_tx(&mut conn).await;
                Err(e)
            }
        }
    }

    async fn delete_object_in_tx(
        &self,
        conn: &mut sqlx::pool::PoolConnection<sqlx::Sqlite>,
        tenant_id: &str,
        namespace: &str,
        object_key: &str,
    ) -> Result<Option<BlobDigest>, MetadataError> {
        let row = sqlx::query(
            "SELECT blob_digest FROM cache_objects
             WHERE tenant_id = ? AND namespace = ? AND object_key = ?",
        )
        .bind(tenant_id)
        .bind(namespace)
        .bind(object_key)
        .fetch_optional(&mut **conn)
        .await?;
        let Some(row) = row else {
            return Ok(None);
        };
        let digest_str: String = row.get("blob_digest");
        sqlx::query(
            "DELETE FROM cache_objects
             WHERE tenant_id = ? AND namespace = ? AND object_key = ?",
        )
        .bind(tenant_id)
        .bind(namespace)
        .bind(object_key)
        .execute(&mut **conn)
        .await?;
        sqlx::query("UPDATE blobs SET refcount = MAX(refcount - 1, 0) WHERE digest = ?")
            .bind(&digest_str)
            .execute(&mut **conn)
            .await?;
        Ok(Some(parse_digest(&digest_str)?))
    }

    pub async fn blob_refcount(&self, digest: &BlobDigest) -> Result<Option<i64>, MetadataError> {
        let count: Option<i64> = sqlx::query_scalar("SELECT refcount FROM blobs WHERE digest = ?")
            .bind(digest.as_str())
            .fetch_optional(&self.pool)
            .await?;
        Ok(count)
    }

    /// Blobs with zero references created before `cutoff_unix`. The grace
    /// period protects blobs published but not yet mapped by an in-flight PUT.
    pub async fn orphan_blob_candidates(
        &self,
        cutoff_unix: i64,
    ) -> Result<Vec<OrphanBlob>, MetadataError> {
        let rows = sqlx::query(
            "SELECT digest, size_bytes FROM blobs
             WHERE refcount = 0 AND created_at < ? ORDER BY created_at LIMIT 1000",
        )
        .bind(cutoff_unix)
        .fetch_all(&self.pool)
        .await?;
        rows.into_iter()
            .map(|r| {
                Ok(OrphanBlob {
                    digest: parse_digest(&r.get::<String, _>("digest"))?,
                    size_bytes: r.get("size_bytes"),
                })
            })
            .collect()
    }

    /// Remove a blob row when its refcount is zero. Returns false if the blob
    /// is still referenced or unknown.
    pub async fn delete_blob_row_if_unreferenced(
        &self,
        digest: &BlobDigest,
    ) -> Result<bool, MetadataError> {
        let result = sqlx::query("DELETE FROM blobs WHERE digest = ? AND refcount = 0")
            .bind(digest.as_str())
            .execute(&self.pool)
            .await?;
        Ok(result.rows_affected() > 0)
    }

    /// Tenant storage usage in bytes (sum of object sizes).
    pub async fn tenant_usage_bytes(&self, tenant_id: &str) -> Result<i64, MetadataError> {
        let total: i64 = sqlx::query_scalar(
            "SELECT COALESCE(SUM(size_bytes), 0) FROM cache_objects WHERE tenant_id = ?",
        )
        .bind(tenant_id)
        .fetch_one(&self.pool)
        .await?;
        Ok(total)
    }

    /// All object mappings for a tenant (bounded by `limit`). Used by startup
    /// reconciliation to detect mappings pointing at missing blob files.
    pub async fn list_objects(
        &self,
        tenant_id: &str,
        limit: i64,
    ) -> Result<Vec<(String, String, ObjectRecord)>, MetadataError> {
        let rows = sqlx::query(
            "SELECT namespace, object_key, blob_digest, size_bytes,
                    COALESCE(last_access_at, created_at) AS modified_at
             FROM cache_objects
             WHERE tenant_id = ? ORDER BY namespace, object_key LIMIT ?",
        )
        .bind(tenant_id)
        .bind(limit)
        .fetch_all(&self.pool)
        .await?;
        rows.into_iter()
            .map(|r| {
                Ok((
                    r.get::<String, _>("namespace"),
                    r.get::<String, _>("object_key"),
                    ObjectRecord {
                        digest: parse_digest(&r.get::<String, _>("blob_digest"))?,
                        size_bytes: r.get("size_bytes"),
                        modified_at: r.get("modified_at"),
                    },
                ))
            })
            .collect()
    }

    /// Object keys under `dir_prefix` (a directory path like `a/b`, or `""`
    /// for the namespace root). Returns `(object_key, size_bytes, modified_at)`
    /// tuples, bounded by `limit`. Used by PROPFIND collection listings.
    pub async fn list_child_keys(
        &self,
        tenant_id: &str,
        namespace: &str,
        dir_prefix: &str,
        limit: i64,
    ) -> Result<Vec<(String, i64, i64)>, MetadataError> {
        let prefix = if dir_prefix.is_empty() {
            String::new()
        } else {
            format!("{dir_prefix}/")
        };
        let rows = sqlx::query(
            "SELECT object_key, size_bytes, COALESCE(last_access_at, created_at) AS modified_at
             FROM cache_objects
             WHERE tenant_id = ? AND namespace = ? AND substr(object_key, 1, ?) = ?
             ORDER BY object_key LIMIT ?",
        )
        .bind(tenant_id)
        .bind(namespace)
        .bind(prefix.len() as i64)
        .bind(&prefix)
        .bind(limit)
        .fetch_all(&self.pool)
        .await?;
        Ok(rows
            .into_iter()
            .map(|r| {
                (
                    r.get::<String, _>("object_key"),
                    r.get("size_bytes"),
                    r.get("modified_at"),
                )
            })
            .collect())
    }

    /// Oldest-accessed object mappings for a tenant with effective access
    /// time older than `cutoff_unix`, LRU-first, bounded by `limit`.
    /// Used by garbage collection for both TTL expiry and quota pressure.
    pub async fn gc_candidates(
        &self,
        tenant_id: &str,
        cutoff_unix: i64,
        limit: i64,
    ) -> Result<Vec<GcCandidate>, MetadataError> {
        let rows = sqlx::query(
            "SELECT namespace, object_key, blob_digest, size_bytes,
                    COALESCE(last_access_at, created_at) AS access_at
             FROM cache_objects
             WHERE tenant_id = ?
               AND COALESCE(last_access_at, created_at) < ?
             ORDER BY access_at ASC LIMIT ?",
        )
        .bind(tenant_id)
        .bind(cutoff_unix)
        .bind(limit)
        .fetch_all(&self.pool)
        .await?;
        rows.into_iter()
            .map(|r| {
                Ok(GcCandidate {
                    namespace: r.get("namespace"),
                    object_key: r.get("object_key"),
                    digest: parse_digest(&r.get::<String, _>("blob_digest"))?,
                    size_bytes: r.get("size_bytes"),
                    access_at: r.get("access_at"),
                })
            })
            .collect()
    }

    /// All tenant IDs, used by startup reconciliation to enumerate tenants
    /// whose object mappings must be checked for dangling blob references.
    pub async fn list_tenant_ids(&self) -> Result<Vec<String>, MetadataError> {
        let rows =
            sqlx::query_scalar::<_, String>("SELECT tenant_id FROM tenants ORDER BY tenant_id")
                .fetch_all(&self.pool)
                .await?;
        Ok(rows)
    }

    pub async fn ping(&self) -> Result<(), MetadataError> {
        sqlx::query("SELECT 1").execute(&self.pool).await?;
        Ok(())
    }
}

fn parse_digest(value: &str) -> Result<BlobDigest, MetadataError> {
    use std::str::FromStr;
    BlobDigest::from_str(value).map_err(|_| {
        MetadataError::Integrity(format!(
            "malformed blob digest stored in metadata: {value:?}"
        ))
    })
}

#[cfg(test)]
#[allow(clippy::expect_used)]
mod tests {
    use super::*;
    use std::str::FromStr;

    async fn test_store(name: &str) -> MetadataStore {
        let dir =
            std::env::temp_dir().join(format!("cratejet-meta-{name}-{}", uuid::Uuid::new_v4()));
        tokio::fs::create_dir_all(&dir).await.expect("mkdir");
        MetadataStore::open(dir.join("meta.db"))
            .await
            .expect("open")
    }

    #[tokio::test]
    async fn migrations_are_idempotent() {
        let dir = std::env::temp_dir().join(format!("cratejet-meta-mig-{}", uuid::Uuid::new_v4()));
        tokio::fs::create_dir_all(&dir).await.expect("mkdir");
        let path = dir.join("meta.db");
        let store = MetadataStore::open(&path).await.expect("open");
        drop(store);
        let store = MetadataStore::open(&path).await.expect("reopen");
        store.ping().await.expect("ping");
    }

    #[tokio::test]
    async fn put_get_delete_mapping_updates_refcount() {
        let store = test_store("mapping").await;
        let digest = BlobDigest::of_bytes(b"artifact");
        let outcome = store
            .put_mapping("tenant-a", "org/repo", "key1", &digest, 8)
            .await
            .expect("put");
        assert_eq!(outcome, PutMapping::Inserted);
        assert_eq!(
            store.blob_refcount(&digest).await.expect("refcount"),
            Some(1)
        );

        // Same key + same digest is idempotent.
        let again = store
            .put_mapping("tenant-a", "org/repo", "key1", &digest, 8)
            .await
            .expect("re-put");
        assert_eq!(again, PutMapping::ExistingSame);
        assert_eq!(
            store.blob_refcount(&digest).await.expect("refcount"),
            Some(1)
        );

        let record = store
            .get_object("tenant-a", "org/repo", "key1")
            .await
            .expect("get")
            .expect("record");
        assert_eq!(record.digest, digest);
        assert_eq!(record.size_bytes, 8);

        // Same digest under a second key shares the blob and bumps refcount.
        store
            .put_mapping("tenant-a", "org/repo", "key2", &digest, 8)
            .await
            .expect("second key");
        assert_eq!(
            store.blob_refcount(&digest).await.expect("refcount"),
            Some(2)
        );

        let removed = store
            .delete_object("tenant-a", "org/repo", "key1")
            .await
            .expect("delete")
            .expect("removed");
        assert_eq!(removed, digest);
        assert_eq!(
            store.blob_refcount(&digest).await.expect("refcount"),
            Some(1)
        );
    }

    #[tokio::test]
    async fn conflicting_bytes_for_same_key_are_rejected() {
        let store = test_store("conflict").await;
        let first = BlobDigest::of_bytes(b"first");
        let second = BlobDigest::from_str(
            "0000000000000000000000000000000000000000000000000000000000000001",
        )
        .expect("digest");
        store
            .put_mapping("tenant-a", "ns", "key", &first, 5)
            .await
            .expect("first put");
        let outcome = store
            .put_mapping("tenant-a", "ns", "key", &second, 6)
            .await
            .expect("conflict check");
        assert!(matches!(outcome, PutMapping::Conflict { .. }));
        // Original mapping untouched.
        let record = store
            .get_object("tenant-a", "ns", "key")
            .await
            .expect("get")
            .expect("record");
        assert_eq!(record.digest, first);
        assert_eq!(store.blob_refcount(&second).await.expect("refcount"), None);
    }

    #[tokio::test]
    async fn tenant_isolation_of_mappings() {
        let store = test_store("isolation").await;
        let digest = BlobDigest::of_bytes(b"shared-bytes");
        store
            .put_mapping("tenant-a", "ns", "key", &digest, 11)
            .await
            .expect("a");
        store
            .put_mapping("tenant-b", "ns", "key", &digest, 11)
            .await
            .expect("b");
        assert!(
            store
                .get_object("tenant-c", "ns", "key")
                .await
                .expect("get")
                .is_none()
        );
        assert_eq!(
            store.blob_refcount(&digest).await.expect("refcount"),
            Some(2)
        );
    }

    #[tokio::test]
    async fn orphan_candidates_respect_refcount_and_grace() {
        let store = test_store("orphan").await;
        let digest = BlobDigest::of_bytes(b"orphan");
        // Insert a blob row directly with refcount 0 and an old timestamp.
        sqlx::query(
            "INSERT INTO blobs(digest, size_bytes, refcount, created_at) VALUES (?, ?, 0, 1)",
        )
        .bind(digest.as_str())
        .bind(4i64)
        .execute(store.pool())
        .await
        .expect("seed blob");
        let orphans = store
            .orphan_blob_candidates(i64::MAX / 2)
            .await
            .expect("orphans");
        assert_eq!(orphans.len(), 1);
        assert_eq!(orphans[0].digest, digest);
        assert!(
            store
                .delete_blob_row_if_unreferenced(&digest)
                .await
                .expect("delete row")
        );
    }

    #[tokio::test]
    async fn token_lifecycle() {
        let store = test_store("tokens").await;
        store
            .create_token("tok-1", "tenant-a", "ci", "hash-abc", "read,write", None)
            .await
            .expect("create");
        let record = store
            .find_token_by_hash("hash-abc")
            .await
            .expect("find")
            .expect("record");
        assert_eq!(record.tenant_id, "tenant-a");
        assert!(store.revoke_token("tok-1").await.expect("revoke"));
        let revoked = store
            .find_token_by_hash("hash-abc")
            .await
            .expect("find")
            .expect("record");
        assert!(revoked.revoked_at.is_some());
        assert!(!store.revoke_token("tok-1").await.expect("re-revoke"));
    }

    #[tokio::test]
    async fn concurrent_put_mappings_do_not_fail() {
        let store = test_store("concurrent-put").await;
        let mut handles = Vec::new();
        for i in 0..64 {
            let store = store.clone();
            handles.push(tokio::spawn(async move {
                let digest = BlobDigest::of_bytes(format!("blob-{i}").as_bytes());
                store
                    .put_mapping("tenant-a", "ns", &format!("key-{i}"), &digest, 10)
                    .await
            }));
        }
        for handle in handles {
            handle.await.expect("join").expect("put_mapping");
        }
    }
}
