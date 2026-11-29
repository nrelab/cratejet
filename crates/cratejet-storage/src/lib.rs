//! Blob storage abstraction and the initial filesystem implementation.
//!
//! The byte-oriented methods are a bootstrap scaffold. Before production use, add bounded
//! streaming APIs and ensure the HTTP handler never buffers arbitrary artifact bodies in RAM.

mod filesystem;
mod store;

pub use filesystem::FilesystemBlobStore;
pub use store::{BlobStore, StorageError};
