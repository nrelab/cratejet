//! Blob storage abstraction and the filesystem implementation.
//!
//! Uploads stream through a bounded buffer into a temporary file, hash while
//! streaming, and publish via an atomic no-clobber hard link. Reads stream from
//! disk; production handlers never buffer arbitrary artifact bodies in RAM.

mod filesystem;
mod store;

pub use filesystem::FilesystemBlobStore;
pub use store::{BlobReader, BlobStore, StorageError, StoredBlob};
