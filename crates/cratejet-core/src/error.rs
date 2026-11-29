#[derive(Debug, thiserror::Error)]
pub enum CoreError {
    #[error("invalid BLAKE3 digest")]
    InvalidDigest,
}
