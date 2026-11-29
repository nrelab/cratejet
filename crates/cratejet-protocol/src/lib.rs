//! sccache WebDAV compatibility boundary.

pub const SUPPORTED_METHODS: &[&str] = &["GET", "HEAD", "PUT", "DELETE", "OPTIONS", "PROPFIND", "MKCOL"];

/// Convert a client key into an opaque storage key after strict validation.
/// Never interpret URL path segments as local filesystem paths.
pub fn validate_cache_key(raw: &str) -> Result<&str, &'static str> {
    if raw.is_empty() || raw.len() > 2048 || raw.contains('\\') || raw.chars().any(char::is_control) {
        return Err("invalid cache key");
    }
    if raw.split('/').any(|segment| segment == ".." || segment == ".") {
        return Err("relative path segments are forbidden");
    }
    Ok(raw)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_traversal_segments() {
        assert!(validate_cache_key("prefix/../secret").is_err());
        assert!(validate_cache_key("prefix/key").is_ok());
    }
}
