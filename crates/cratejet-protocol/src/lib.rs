//! sccache WebDAV compatibility boundary: URL path validation and the opaque
//! mapping from request paths to (namespace, object key) pairs.
//!
//! The sccache cache key is opaque. CrateJet never interprets path segments as
//! filesystem paths; storage paths are derived only from the BLAKE3 blob digest.

/// Percent-decode exactly once. Returns `None` on malformed input.
pub fn percent_decode(input: &str) -> Option<String> {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'%' => {
                if i + 2 >= bytes.len() {
                    return None;
                }
                let hi = hex_val(bytes[i + 1])?;
                let lo = hex_val(bytes[i + 2])?;
                out.push((hi << 4) | lo);
                i += 3;
            }
            b'+' => {
                // Path segments are not form data; '+' is literal.
                out.push(b'+');
                i += 1;
            }
            b => {
                out.push(b);
                i += 1;
            }
        }
    }
    String::from_utf8(out).ok()
}

fn hex_val(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

/// A validated request path split into the configured namespace prefix and the
/// opaque object key.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CachePath {
    /// Namespace derived from `SCCACHE_WEBDAV_KEY_PREFIX` (may be empty).
    pub namespace: String,
    /// Opaque sccache cache key; never a filesystem path.
    pub object_key: String,
}

#[derive(Debug, thiserror::Error, Eq, PartialEq)]
pub enum ProtocolError {
    #[error("malformed percent-encoding in path")]
    BadEncoding,
    #[error("path is not valid UTF-8 after decoding")]
    BadUtf8,
    #[error("object key is empty or too long")]
    BadLength,
    #[error("path contains forbidden segment: {0}")]
    ForbiddenSegment(String),
    #[error("path contains control or backslash characters")]
    BadCharacters,
    #[error("path does not start with the configured endpoint prefix")]
    PrefixMismatch,
}

/// Validate a raw (still percent-encoded) request path and split it into
/// namespace + object key.
///
/// `endpoint_prefix` is the mount path the server is exposed under (e.g.
/// `/cache`, no trailing slash). `key_prefix` mirrors
/// `SCCACHE_WEBDAV_KEY_PREFIX` (e.g. `org/repo`, no leading/trailing slash).
/// Both are server configuration, not client input.
pub fn parse_request_path(
    raw_path: &str,
    endpoint_prefix: &str,
    key_prefix: &str,
) -> Result<CachePath, ProtocolError> {
    let decoded = percent_decode(raw_path).ok_or(ProtocolError::BadEncoding)?;
    let path = decoded.trim_start_matches('/');
    let prefix = endpoint_prefix.trim_matches('/');
    let relative = if prefix.is_empty() {
        path.to_string()
    } else {
        let expected = format!("{prefix}/");
        if path == prefix {
            // The collection root itself.
            String::new()
        } else if let Some(rest) = path.strip_prefix(&expected) {
            rest.to_string()
        } else {
            return Err(ProtocolError::PrefixMismatch);
        }
    };

    let key_prefix = key_prefix.trim_matches('/');
    let (namespace, object_key) = if key_prefix.is_empty() {
        (String::new(), relative)
    } else if relative == key_prefix {
        (key_prefix.to_string(), String::new())
    } else if let Some(rest) = relative.strip_prefix(&format!("{key_prefix}/")) {
        (key_prefix.to_string(), rest.to_string())
    } else {
        // Requests outside the configured key prefix are not ours to serve.
        return Err(ProtocolError::PrefixMismatch);
    };

    // A single trailing slash marks a collection (MKCOL/PROPFIND directory
    // operations); strip it so `a/b/` resolves to collection `a/b`. Interior
    // or doubled slashes remain invalid.
    let mut object_key = object_key;
    if object_key.ends_with('/') {
        object_key.pop();
    }
    validate_object_key(&object_key)?;
    Ok(CachePath {
        namespace,
        object_key,
    })
}

fn validate_object_key(key: &str) -> Result<(), ProtocolError> {
    // The collection root (empty key) is allowed for PROPFIND/MKCOL/OPTIONS.
    if key.is_empty() {
        return Ok(());
    }
    if key.len() > 2048 || key.contains('\\') || key.chars().any(char::is_control) {
        return Err(ProtocolError::BadCharacters);
    }
    for segment in key.split('/') {
        match segment {
            "" | "." | ".." => return Err(ProtocolError::ForbiddenSegment(segment.to_string())),
            _ => {}
        }
    }
    Ok(())
}

/// Validate an opaque cache key supplied without URL context.
pub fn validate_cache_key(raw: &str) -> Result<&str, &'static str> {
    match validate_object_key(raw) {
        Ok(()) if !raw.is_empty() => Ok(raw),
        Ok(()) => Err("cache key must not be empty"),
        Err(ProtocolError::BadLength) => Err("cache key too long"),
        Err(_) => Err("invalid cache key"),
    }
}

pub const SUPPORTED_METHODS: &[&str] = &[
    "GET", "HEAD", "PUT", "DELETE", "OPTIONS", "PROPFIND", "MKCOL",
];

#[cfg(test)]
#[allow(clippy::expect_used)]
mod tests {
    use super::*;

    #[test]
    fn splits_namespace_and_key() {
        let path =
            parse_request_path("/cache/org/repo/ab/cd/key", "/cache", "org/repo").expect("parse");
        assert_eq!(path.namespace, "org/repo");
        assert_eq!(path.object_key, "ab/cd/key");
    }

    #[test]
    fn empty_key_prefix_maps_everything() {
        let path = parse_request_path("/cache/some/key", "/cache", "").expect("parse");
        assert_eq!(path.namespace, "");
        assert_eq!(path.object_key, "some/key");
    }

    #[test]
    fn rejects_encoded_traversal() {
        assert!(parse_request_path("/cache/org/repo/%2e%2e/secret", "/cache", "org/repo").is_err());
        assert!(parse_request_path("/cache/org/repo/..%2fsecret", "/cache", "org/repo").is_err());
        assert!(parse_request_path("/cache/org/repo/a/./b", "/cache", "org/repo").is_err());
        assert!(parse_request_path("/cache/org/repo/a//b", "/cache", "org/repo").is_err());
    }

    #[test]
    fn rejects_backslash_and_controls() {
        assert!(parse_request_path("/cache/org/repo/a\\b", "/cache", "org/repo").is_err());
        assert!(parse_request_path("/cache/org/repo/a%00b", "/cache", "org/repo").is_err());
    }

    #[test]
    fn rejects_paths_outside_prefix() {
        assert!(parse_request_path("/other/org/repo/key", "/cache", "org/repo").is_err());
        assert!(parse_request_path("/cache/other/key", "/cache", "org/repo").is_err());
    }

    #[test]
    fn trailing_slash_marks_collection() {
        let path = parse_request_path("/cache/org/repo/a/b/", "/cache", "org/repo").expect("parse");
        assert_eq!(path.object_key, "a/b");
        // Doubled trailing slash still contains an empty segment.
        assert!(parse_request_path("/cache/org/repo/a//", "/cache", "org/repo").is_err());
    }

    #[test]
    fn collection_root_is_allowed() {
        let path = parse_request_path("/cache/org/repo", "/cache", "org/repo").expect("parse");
        assert_eq!(path.object_key, "");
        let root = parse_request_path("/cache", "/cache", "org/repo");
        assert!(root.is_err());
    }

    #[test]
    fn percent_decode_is_exactly_once() {
        assert_eq!(percent_decode("a%20b").as_deref(), Some("a b"));
        assert_eq!(percent_decode("%2520").as_deref(), Some("%20"));
        assert!(percent_decode("%zz").is_none());
        assert!(percent_decode("%").is_none());
    }
}
