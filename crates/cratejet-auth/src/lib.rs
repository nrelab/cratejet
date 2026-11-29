//! Authentication domain. Persist only token hashes; never log plaintext tokens.

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct TokenHash(String);

impl TokenHash {
    pub fn from_secret(secret: &str) -> Self {
        Self(blake3::hash(secret.as_bytes()).to_hex().to_string())
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Permission {
    Read,
    Write,
}

// TODO(CJ-SEC-001): implement constant-time verification, token scopes, revocation,
// expiry, tenant binding, and authorization middleware before exposing cache routes.
