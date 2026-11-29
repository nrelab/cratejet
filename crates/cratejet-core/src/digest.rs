use std::{fmt, str::FromStr};

use crate::CoreError;

/// BLAKE3 digest of blob bytes. This is not the sccache compiler cache key.
#[derive(Clone, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub struct BlobDigest(String);

impl BlobDigest {
    pub fn of_bytes(bytes: &[u8]) -> Self {
        Self(blake3::hash(bytes).to_hex().to_string())
    }

    /// Finalize a streaming BLAKE3 hasher into a digest.
    pub fn from_hasher(hasher: blake3::Hasher) -> Self {
        Self(hasher.finalize().to_hex().to_string())
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }

    pub fn shard_path(&self) -> (&str, &str) {
        (&self.0[..2], &self.0[2..])
    }
}

impl FromStr for BlobDigest {
    type Err = CoreError;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        if value.len() != 64 || !value.bytes().all(|byte| byte.is_ascii_hexdigit()) {
            return Err(CoreError::InvalidDigest);
        }
        Ok(Self(value.to_ascii_lowercase()))
    }
}

impl fmt::Display for BlobDigest {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn digest_is_stable_and_shardable() {
        let digest = BlobDigest::of_bytes(b"cratejet");
        assert_eq!(digest.as_str().len(), 64);
        assert_eq!(digest.shard_path().0.len(), 2);
    }

    #[test]
    fn rejects_non_digest_input() {
        assert!(BlobDigest::from_str("../../secret").is_err());
    }
}
