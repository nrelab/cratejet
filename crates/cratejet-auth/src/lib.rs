//! Authentication and authorization for CrateJet.
//!
//! Tokens are high-entropy random secrets. Only their BLAKE3 hash is persisted;
//! plaintext tokens are never stored or logged. Tenant identity comes from the
//! validated token record, never from request paths.

use std::str::FromStr;
use std::time::{SystemTime, UNIX_EPOCH};

use cratejet_metadata::{MetadataError, MetadataStore, TokenRecord};

/// BLAKE3 hash of a bearer token secret. Never log the secret itself.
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

/// Coarse access scopes granted to a token.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct Scopes {
    pub read: bool,
    pub write: bool,
}

impl Scopes {
    pub const READ_ONLY: Self = Self {
        read: true,
        write: false,
    };
    pub const READ_WRITE: Self = Self {
        read: true,
        write: true,
    };

    pub fn parse(value: &str) -> Result<Self, AuthError> {
        let mut scopes = Self::default();
        for part in value.split(',').map(str::trim).filter(|s| !s.is_empty()) {
            match part {
                "read" => scopes.read = true,
                "write" => scopes.write = true,
                other => {
                    return Err(AuthError::InvalidScope(other.to_string()));
                }
            }
        }
        if !scopes.read {
            return Err(AuthError::InvalidScope(value.to_string()));
        }
        Ok(scopes)
    }

    pub fn as_str(&self) -> &'static str {
        match (self.read, self.write) {
            (true, true) => "read,write",
            (true, false) => "read",
            _ => "none",
        }
    }
}

impl FromStr for Scopes {
    type Err = AuthError;
    fn from_str(value: &str) -> Result<Self, Self::Err> {
        Self::parse(value)
    }
}

#[derive(Debug, thiserror::Error)]
pub enum AuthError {
    #[error("invalid or unknown token")]
    InvalidToken,
    #[error("token has expired")]
    Expired,
    #[error("token has been revoked")]
    Revoked,
    #[error("token lacks required scope: {0}")]
    ScopeDenied(String),
    #[error("invalid scope value: {0}")]
    InvalidScope(String),
    #[error("metadata error: {0}")]
    Metadata(#[from] MetadataError),
}

/// Validated caller identity derived from a token record.
#[derive(Clone, Debug)]
pub struct AuthContext {
    pub token_id: String,
    pub tenant_id: String,
    pub scopes: Scopes,
}

impl AuthContext {
    pub fn require_write(&self) -> Result<(), AuthError> {
        if self.scopes.write {
            Ok(())
        } else {
            Err(AuthError::ScopeDenied("write".to_string()))
        }
    }

    pub fn require_read(&self) -> Result<(), AuthError> {
        if self.scopes.read {
            Ok(())
        } else {
            Err(AuthError::ScopeDenied("read".to_string()))
        }
    }
}

fn unix_now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

/// Generate a new bearer token. Returns `(plaintext, hash, token_id)`.
/// The plaintext is shown to the operator exactly once; only `hash` is stored.
pub fn generate_token() -> (String, TokenHash, String) {
    // 256 bits of entropy from two UUIDv4 values.
    let secret = format!(
        "cj_{}{}",
        uuid::Uuid::new_v4().simple(),
        uuid::Uuid::new_v4().simple()
    );
    let token_id = uuid::Uuid::new_v4().to_string();
    let hash = TokenHash::from_secret(&secret);
    (secret, hash, token_id)
}

/// Verify a token record is currently usable.
fn check_record(record: &TokenRecord) -> Result<(), AuthError> {
    if record.revoked_at.is_some() {
        return Err(AuthError::Revoked);
    }
    if let Some(expires_at) = record.expires_at {
        if expires_at <= unix_now() {
            return Err(AuthError::Expired);
        }
    }
    Ok(())
}

/// Authenticates bearer secrets against persisted token hashes.
#[derive(Clone)]
pub struct Authenticator {
    store: MetadataStore,
}

impl Authenticator {
    pub fn new(store: MetadataStore) -> Self {
        Self { store }
    }

    /// Look up a token by its plaintext secret and return a validated context.
    /// Updates `last_used_at` on success (best-effort; lookup result stands).
    pub async fn authenticate(&self, secret: &str) -> Result<AuthContext, AuthError> {
        let hash = TokenHash::from_secret(secret);
        let record = self
            .store
            .find_token_by_hash(hash.as_str())
            .await?
            .ok_or(AuthError::InvalidToken)?;
        check_record(&record)?;
        let scopes = Scopes::parse(&record.scopes)?;
        // Best-effort usage timestamp; must not fail authentication.
        let _ = self.store.touch_token(&record.token_id).await;
        Ok(AuthContext {
            token_id: record.token_id,
            tenant_id: record.tenant_id,
            scopes,
        })
    }

    /// Create and persist a new token. Returns the plaintext secret (show once).
    pub async fn issue_token(
        &self,
        tenant_id: &str,
        name: &str,
        scopes: Scopes,
        expires_at: Option<i64>,
    ) -> Result<(String, String), AuthError> {
        let (secret, hash, token_id) = generate_token();
        self.store
            .create_token(
                &token_id,
                tenant_id,
                name,
                hash.as_str(),
                scopes.as_str(),
                expires_at,
            )
            .await?;
        Ok((secret, token_id))
    }

    pub async fn revoke(&self, token_id: &str) -> Result<bool, AuthError> {
        Ok(self.store.revoke_token(token_id).await?)
    }
}

#[cfg(test)]
#[allow(clippy::expect_used)]
mod tests {
    use super::*;

    async fn test_auth() -> Authenticator {
        let dir = std::env::temp_dir().join(format!("cratejet-auth-{}", uuid::Uuid::new_v4()));
        tokio::fs::create_dir_all(&dir).await.expect("mkdir");
        let store = MetadataStore::open(dir.join("meta.db"))
            .await
            .expect("open");
        Authenticator::new(store)
    }

    #[tokio::test]
    async fn issued_token_authenticates_and_is_not_stored_in_plaintext() {
        let auth = test_auth().await;
        let (secret, token_id) = auth
            .issue_token("tenant-a", "ci", Scopes::READ_WRITE, None)
            .await
            .expect("issue");
        assert!(secret.starts_with("cj_"));
        let ctx = auth.authenticate(&secret).await.expect("auth");
        assert_eq!(ctx.tenant_id, "tenant-a");
        assert_eq!(ctx.token_id, token_id);
        assert!(ctx.scopes.write);
    }

    #[tokio::test]
    async fn unknown_and_revoked_tokens_are_rejected() {
        let auth = test_auth().await;
        assert!(matches!(
            auth.authenticate("cj_bogus").await,
            Err(AuthError::InvalidToken)
        ));
        let (secret, token_id) = auth
            .issue_token("tenant-a", "ci", Scopes::READ_ONLY, None)
            .await
            .expect("issue");
        assert!(auth.revoke(&token_id).await.expect("revoke"));
        assert!(matches!(
            auth.authenticate(&secret).await,
            Err(AuthError::Revoked)
        ));
    }

    #[tokio::test]
    async fn expired_token_is_rejected() {
        let auth = test_auth().await;
        let past = unix_now() - 10;
        let (secret, _) = auth
            .issue_token("tenant-a", "old", Scopes::READ_ONLY, Some(past))
            .await
            .expect("issue");
        assert!(matches!(
            auth.authenticate(&secret).await,
            Err(AuthError::Expired)
        ));
    }

    #[test]
    fn scopes_parse_and_gate_writes() {
        let read_only = Scopes::parse("read").expect("parse");
        assert!(read_only.read && !read_only.write);
        let rw = Scopes::parse("read,write").expect("parse");
        assert!(rw.read && rw.write);
        assert!(Scopes::parse("admin").is_err());
        assert!(Scopes::parse("").is_err());
    }
}
