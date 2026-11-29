use std::path::{Path, PathBuf};

use async_trait::async_trait;
use cratejet_core::BlobDigest;
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWriteExt};
use uuid::Uuid;

use crate::store::{BlobReader, BlobStore, StorageError, StoredBlob};

const COPY_BUF_SIZE: usize = 64 * 1024;

pub struct FilesystemBlobStore {
    root: PathBuf,
}

impl FilesystemBlobStore {
    pub fn new(root: impl Into<PathBuf>) -> Self {
        Self { root: root.into() }
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    fn blobs_dir(&self) -> PathBuf {
        self.root.join("blobs")
    }

    fn tmp_dir(&self) -> PathBuf {
        self.root.join("tmp")
    }

    fn blob_path(&self, digest: &BlobDigest) -> PathBuf {
        let (prefix, suffix) = digest.shard_path();
        self.blobs_dir().join(prefix).join(suffix)
    }

    /// Create the storage directory layout. Called at server startup so
    /// readiness probes and the first upload find a usable root.
    pub async fn prepare(&self) -> Result<(), StorageError> {
        self.ensure_root().await
    }

    async fn ensure_root(&self) -> Result<(), StorageError> {
        tokio::fs::create_dir_all(self.blobs_dir()).await?;
        tokio::fs::create_dir_all(self.tmp_dir()).await?;
        Ok(())
    }

    /// Publish `temp` at `destination` without ever clobbering an existing
    /// blob. `hard_link` is atomic and fails with `AlreadyExists` when the
    /// destination exists; because the destination name is the BLAKE3 digest
    /// of the content, an existing file already holds identical bytes.
    async fn publish_temp(&self, temp: &Path, destination: &Path) -> Result<bool, StorageError> {
        if let Some(parent) = destination.parent() {
            tokio::fs::create_dir_all(parent).await?;
        }
        match tokio::fs::hard_link(temp, destination).await {
            Ok(()) => Ok(true),
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => Ok(false),
            Err(error) => Err(error.into()),
        }
    }

    async fn remove_quietly(path: &Path) {
        let _ = tokio::fs::remove_file(path).await;
    }

    async fn collect_files(dir: &Path, out: &mut Vec<PathBuf>) -> Result<(), StorageError> {
        let mut stack = vec![dir.to_path_buf()];
        while let Some(current) = stack.pop() {
            let mut entries = match tokio::fs::read_dir(&current).await {
                Ok(entries) => entries,
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => continue,
                Err(error) => return Err(error.into()),
            };
            while let Some(entry) = entries.next_entry().await? {
                let path = entry.path();
                let file_type = entry.file_type().await?;
                if file_type.is_dir() {
                    stack.push(path);
                } else if file_type.is_file() {
                    out.push(path);
                }
            }
        }
        Ok(())
    }
}

#[async_trait]
impl BlobStore for FilesystemBlobStore {
    async fn put_stream<R>(&self, mut reader: R, max_size: u64) -> Result<StoredBlob, StorageError>
    where
        R: AsyncRead + Unpin + Send,
    {
        self.ensure_root().await?;
        let temp = self.tmp_dir().join(Uuid::new_v4().to_string());
        let result = self.stream_to_temp(&mut reader, &temp, max_size).await;
        let (size, hasher) = match result {
            Ok(value) => value,
            Err(error) => {
                Self::remove_quietly(&temp).await;
                return Err(error);
            }
        };
        let digest = BlobDigest::from_hasher(hasher);
        let destination = self.blob_path(&digest);
        match self.publish_temp(&temp, &destination).await {
            Ok(created) => {
                Self::remove_quietly(&temp).await;
                Ok(StoredBlob {
                    digest,
                    size,
                    created,
                })
            }
            Err(error) => {
                Self::remove_quietly(&temp).await;
                Err(error)
            }
        }
    }

    async fn open(&self, digest: &BlobDigest) -> Result<Option<BlobReader>, StorageError> {
        let path = self.blob_path(digest);
        match tokio::fs::File::open(&path).await {
            Ok(file) => {
                let size = file.metadata().await?.len();
                Ok(Some(BlobReader { file, size }))
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(error) => Err(error.into()),
        }
    }

    async fn stat(&self, digest: &BlobDigest) -> Result<Option<u64>, StorageError> {
        match tokio::fs::metadata(self.blob_path(digest)).await {
            Ok(metadata) => Ok(Some(metadata.len())),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(error) => Err(error.into()),
        }
    }

    async fn delete(&self, digest: &BlobDigest) -> Result<bool, StorageError> {
        match tokio::fs::remove_file(self.blob_path(digest)).await {
            Ok(()) => Ok(true),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(false),
            Err(error) => Err(error.into()),
        }
    }

    async fn list_blobs(&self) -> Result<Vec<PathBuf>, StorageError> {
        let mut files = Vec::new();
        Self::collect_files(&self.blobs_dir(), &mut files).await?;
        Ok(files)
    }

    async fn list_temp_files(&self) -> Result<Vec<PathBuf>, StorageError> {
        let mut files = Vec::new();
        Self::collect_files(&self.tmp_dir(), &mut files).await?;
        Ok(files)
    }

    async fn remove_temp(&self, path: &Path) -> Result<(), StorageError> {
        if !path.starts_with(self.tmp_dir())
            || path
                .components()
                .any(|c| matches!(c, std::path::Component::ParentDir))
        {
            return Err(StorageError::Io(std::io::Error::new(
                std::io::ErrorKind::InvalidInput,
                "refusing to remove path outside the storage temp directory",
            )));
        }
        match tokio::fs::remove_file(path).await {
            Ok(()) => Ok(()),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(error) => Err(error.into()),
        }
    }
}

impl FilesystemBlobStore {
    /// Copy `reader` into `temp` in bounded chunks, hashing as we go and
    /// enforcing `max_size` before writing each chunk.
    async fn stream_to_temp<R>(
        &self,
        reader: &mut R,
        temp: &Path,
        max_size: u64,
    ) -> Result<(u64, blake3::Hasher), StorageError>
    where
        R: AsyncRead + Unpin + Send,
    {
        let mut file = tokio::fs::File::create(temp).await?;
        let mut hasher = blake3::Hasher::new();
        let mut buffer = vec![0u8; COPY_BUF_SIZE];
        let mut total: u64 = 0;
        loop {
            let read = reader.read(&mut buffer).await?;
            if read == 0 {
                break;
            }
            total = total.saturating_add(read as u64);
            if total > max_size {
                return Err(StorageError::TooLarge { limit: max_size });
            }
            hasher.update(&buffer[..read]);
            file.write_all(&buffer[..read]).await?;
        }
        file.sync_all().await?;
        Ok((total, hasher))
    }
}

#[cfg(test)]
#[allow(clippy::expect_used)]
mod tests {
    use super::*;
    use crate::BlobStore;

    fn test_store(name: &str) -> (FilesystemBlobStore, PathBuf) {
        let directory =
            std::env::temp_dir().join(format!("cratejet-test-{name}-{}", Uuid::new_v4()));
        (FilesystemBlobStore::new(&directory), directory)
    }

    #[tokio::test]
    async fn stores_and_reads_verified_blob() {
        let (store, directory) = test_store("basic");
        let stored = store
            .put_bytes(b"hello cratejet", u64::MAX)
            .await
            .expect("put should succeed");
        assert_eq!(stored.size, 14);
        assert!(stored.created);
        let reader = store
            .open(&stored.digest)
            .await
            .expect("open should succeed")
            .expect("blob should exist");
        assert_eq!(reader.size, 14);
        let mut contents = Vec::new();
        let mut file = reader.file;
        file.read_to_end(&mut contents)
            .await
            .expect("read should succeed");
        assert_eq!(contents, b"hello cratejet");
        assert_eq!(store.stat(&stored.digest).await.expect("stat"), Some(14));
        assert!(
            store
                .delete(&stored.digest)
                .await
                .expect("delete should succeed")
        );
        let _ = tokio::fs::remove_dir_all(directory).await;
    }

    #[tokio::test]
    async fn duplicate_upload_is_no_clobber() {
        let (store, directory) = test_store("dup");
        let first = store
            .put_bytes(b"same bytes", u64::MAX)
            .await
            .expect("first put");
        let second = store
            .put_bytes(b"same bytes", u64::MAX)
            .await
            .expect("second put");
        assert_eq!(first.digest, second.digest);
        assert!(first.created);
        assert!(!second.created);
        // Simulate a concurrent writer publishing between temp-write and link:
        // a second store root cannot share paths, so verify idempotent re-put.
        let third = store
            .put_bytes(b"same bytes", u64::MAX)
            .await
            .expect("third put");
        assert!(!third.created);
        let _ = tokio::fs::remove_dir_all(directory).await;
    }

    #[tokio::test]
    async fn oversized_stream_is_rejected_and_temp_removed() {
        let (store, directory) = test_store("oversize");
        let payload = vec![7u8; 2048];
        let error = store
            .put_bytes(&payload, 1024)
            .await
            .expect_err("must reject");
        assert!(matches!(error, StorageError::TooLarge { limit: 1024 }));
        assert!(store.list_temp_files().await.expect("list temp").is_empty());
        let _ = tokio::fs::remove_dir_all(directory).await;
    }

    #[tokio::test]
    async fn distinct_content_gets_distinct_digests() {
        let (store, directory) = test_store("distinct");
        let a = store.put_bytes(b"alpha", u64::MAX).await.expect("put a");
        let b = store.put_bytes(b"beta", u64::MAX).await.expect("put b");
        assert_ne!(a.digest, b.digest);
        assert_eq!(store.list_blobs().await.expect("list").len(), 2);
        let _ = tokio::fs::remove_dir_all(directory).await;
    }

    #[tokio::test]
    async fn remove_temp_refuses_paths_outside_tmp() {
        let (store, directory) = test_store("pathtest");
        let outside = directory.join("blobs").join("escape");
        assert!(store.remove_temp(&outside).await.is_err());
        let inside = directory.join("tmp").join("leftover");
        tokio::fs::create_dir_all(inside.parent().expect("tmp parent"))
            .await
            .expect("mkdir tmp");
        tokio::fs::write(&inside, b"x").await.expect("seed temp");
        store.remove_temp(&inside).await.expect("remove temp");
        let _ = tokio::fs::remove_dir_all(directory).await;
    }

    #[tokio::test]
    async fn concurrent_identical_uploads_publish_once() {
        let (store, directory) = test_store("concurrent");
        let store = std::sync::Arc::new(store);
        let mut handles = Vec::new();
        for _ in 0..8 {
            let store = store.clone();
            handles.push(tokio::spawn(async move {
                store
                    .put_bytes(b"racy payload", u64::MAX)
                    .await
                    .expect("put")
            }));
        }
        let mut created_count = 0;
        for handle in handles {
            if handle.await.expect("join").created {
                created_count += 1;
            }
        }
        assert_eq!(created_count, 1);
        assert_eq!(store.list_blobs().await.expect("list").len(), 1);
        let _ = tokio::fs::remove_dir_all(directory).await;
    }
}
