use std::path::{Path, PathBuf};

use async_trait::async_trait;
use cratejet_core::BlobDigest;
use tokio::fs;
use uuid::Uuid;

use crate::store::{BlobStore, StorageError};

pub struct FilesystemBlobStore {
    root: PathBuf,
}

impl FilesystemBlobStore {
    pub fn new(root: impl Into<PathBuf>) -> Self {
        Self { root: root.into() }
    }

    fn blob_path(&self, digest: &BlobDigest) -> PathBuf {
        let (prefix, suffix) = digest.shard_path();
        self.root.join("blobs").join(prefix).join(suffix)
    }

    async fn ensure_root(&self) -> Result<(), StorageError> {
        fs::create_dir_all(self.root.join("blobs")).await?;
        fs::create_dir_all(self.root.join("tmp")).await?;
        Ok(())
    }

    async fn publish_temp(&self, temp: &Path, destination: &Path) -> Result<(), StorageError> {
        if let Some(parent) = destination.parent() {
            fs::create_dir_all(parent).await?;
        }
        // A digest path is immutable: if another concurrent writer already published it,
        // the bytes are identical by construction. Rename semantics are platform-specific;
        // production implementation must use a no-clobber atomic publication primitive.
        if fs::try_exists(destination).await? {
            fs::remove_file(temp).await?;
            return Ok(());
        }
        fs::rename(temp, destination).await?;
        Ok(())
    }
}

#[async_trait]
impl BlobStore for FilesystemBlobStore {
    async fn put_bytes(&self, bytes: &[u8]) -> Result<BlobDigest, StorageError> {
        self.ensure_root().await?;
        let digest = BlobDigest::of_bytes(bytes);
        let destination = self.blob_path(&digest);
        if fs::try_exists(&destination).await? {
            return Ok(digest);
        }
        let temp = self.root.join("tmp").join(Uuid::new_v4().to_string());
        fs::write(&temp, bytes).await?;
        self.publish_temp(&temp, &destination).await?;
        Ok(digest)
    }

    async fn get_bytes(&self, digest: &BlobDigest) -> Result<Option<Vec<u8>>, StorageError> {
        let path = self.blob_path(digest);
        match fs::read(path).await {
            Ok(bytes) => {
                if BlobDigest::of_bytes(&bytes) != *digest {
                    return Err(StorageError::Integrity);
                }
                Ok(Some(bytes))
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(error) => Err(error.into()),
        }
    }

    async fn delete(&self, digest: &BlobDigest) -> Result<bool, StorageError> {
        match fs::remove_file(self.blob_path(digest)).await {
            Ok(()) => Ok(true),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(false),
            Err(error) => Err(error.into()),
        }
    }
}

#[cfg(test)]
#[allow(clippy::expect_used)]
mod tests {
    use super::*;
    use crate::BlobStore;

    #[tokio::test]
    async fn stores_and_reads_verified_blob() {
        let directory = std::env::temp_dir().join(format!("cratejet-test-{}", Uuid::new_v4()));
        let store = FilesystemBlobStore::new(&directory);
        let digest = store.put_bytes(b"hello cratejet").await.expect("put should succeed");
        assert_eq!(store.get_bytes(&digest).await.expect("get should succeed"), Some(b"hello cratejet".to_vec()));
        assert!(store.delete(&digest).await.expect("delete should succeed"));
        let _ = fs::remove_dir_all(directory).await;
    }
}
