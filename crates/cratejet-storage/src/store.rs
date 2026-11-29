use async_trait::async_trait;
use cratejet_core::BlobDigest;
use tokio::io::AsyncRead;

/// Result of a streaming blob publication.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct StoredBlob {
    pub digest: BlobDigest,
    pub size: u64,
    /// `false` when an identical digest was already published by a concurrent or
    /// earlier writer. The stored bytes are identical by construction.
    pub created: bool,
}

/// A verified-size blob ready for streaming reads.
pub struct BlobReader {
    pub file: tokio::fs::File,
    pub size: u64,
}

#[derive(Debug, thiserror::Error)]
pub enum StorageError {
    #[error("storage I/O error: {0}")]
    Io(#[from] std::io::Error),
    #[error("blob exceeds the configured maximum size of {limit} bytes")]
    TooLarge { limit: u64 },
    #[error("stored blob failed integrity verification")]
    Integrity,
}

#[async_trait]
pub trait BlobStore: Send + Sync {
    /// Stream `reader` into a temporary file while hashing, then atomically
    /// publish the immutable digest path without clobbering existing bytes.
    /// Enforces `max_size` while streaming; never buffers the body in memory.
    async fn put_stream<R>(&self, reader: R, max_size: u64) -> Result<StoredBlob, StorageError>
    where
        R: AsyncRead + Unpin + Send;

    /// Convenience wrapper for in-memory test fixtures.
    async fn put_bytes(&self, bytes: &[u8], max_size: u64) -> Result<StoredBlob, StorageError> {
        self.put_stream(bytes, max_size).await
    }

    /// Open a blob for streaming reads. Returns `None` for a genuine miss.
    /// Callers must resolve authorization before calling this.
    async fn open(&self, digest: &BlobDigest) -> Result<Option<BlobReader>, StorageError>;

    /// Length of a stored blob, if present.
    async fn stat(&self, digest: &BlobDigest) -> Result<Option<u64>, StorageError>;

    /// Delete a blob file. Callers must only delete when metadata refcount
    /// permits; this method does not consult metadata.
    async fn delete(&self, digest: &BlobDigest) -> Result<bool, StorageError>;

    /// List blob file paths for reconciliation. Yields absolute paths of
    /// published blobs only; temporary files are reported separately.
    async fn list_blobs(&self) -> Result<Vec<std::path::PathBuf>, StorageError>;

    /// List leftover temporary upload files for reconciliation.
    async fn list_temp_files(&self) -> Result<Vec<std::path::PathBuf>, StorageError>;

    /// Remove a temporary file. Safe to call on any path under the temp dir.
    async fn remove_temp(&self, path: &std::path::Path) -> Result<(), StorageError>;
}
