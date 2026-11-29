use async_trait::async_trait;
use cratejet_core::BlobDigest;

#[derive(Debug, thiserror::Error)]
pub enum StorageError {
    #[error("storage I/O error: {0}")]
    Io(#[from] std::io::Error),
    #[error("stored blob failed integrity verification")]
    Integrity,
}

#[async_trait]
pub trait BlobStore: Send + Sync {
    async fn put_bytes(&self, bytes: &[u8]) -> Result<BlobDigest, StorageError>;
    async fn get_bytes(&self, digest: &BlobDigest) -> Result<Option<Vec<u8>>, StorageError>;
    async fn delete(&self, digest: &BlobDigest) -> Result<bool, StorageError>;
}
