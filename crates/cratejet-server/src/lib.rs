//! HTTP application assembly: health endpoints, the sccache WebDAV subset,
//! authentication, request limits, and startup reconciliation.

use std::collections::HashSet;
use std::net::SocketAddr;
use std::sync::Arc;

use axum::{
    Json, Router,
    body::Body,
    extract::{Request, State},
    http::{HeaderMap, HeaderName, StatusCode, header},
    response::{IntoResponse, Response},
    routing::get,
};
use futures_util::StreamExt;
use serde_json::json;
use tokio::net::TcpListener;
use tokio::sync::Semaphore;
use tokio_util::io::{ReaderStream, StreamReader};

use cratejet_auth::{AuthContext, AuthError, Authenticator};
use cratejet_metadata::{MetadataStore, PutMapping};
use cratejet_protocol::{CachePath, ProtocolError, SUPPORTED_METHODS, parse_request_path};
use cratejet_storage::{BlobStore, FilesystemBlobStore, StorageError};

/// Server configuration. All values are operator-controlled, never client input.
#[derive(Clone, Debug)]
pub struct ServerConfig {
    /// Mount path the cache is exposed under, e.g. `/cache`.
    pub endpoint_prefix: String,
    /// Mirrors `SCCACHE_WEBDAV_KEY_PREFIX`, e.g. `org/repo`.
    pub key_prefix: String,
    /// Maximum accepted PUT body size in bytes.
    pub max_object_size: u64,
    /// Maximum concurrent PUT uploads.
    pub max_concurrent_uploads: usize,
    /// Per-tenant storage quota in bytes; `None` disables quota enforcement.
    pub tenant_quota_bytes: Option<i64>,
    /// Grace period before an unreferenced blob file may be reclaimed.
    pub orphan_grace_secs: i64,
    /// Maximum duration of a single WebDAV request handler, in seconds.
    /// Covers request-body streaming for PUT; response-body streaming for
    /// GET is bounded by the transport, not this timer.
    pub request_timeout_secs: u64,
    /// Maximum number of concurrent WebDAV requests being handled. Requests
    /// beyond the limit are rejected with 503 rather than queued.
    pub max_concurrent_requests: usize,
    /// Maximum time to wait for in-flight requests to finish after a
    /// shutdown signal before aborting remaining connections.
    pub shutdown_timeout_secs: u64,
    /// Seconds between garbage-collection passes; 0 disables periodic GC.
    pub gc_interval_secs: u64,
    /// Maximum object mappings evicted per tenant per GC pass.
    pub gc_batch_size: usize,
    /// Evict objects whose effective access time is older than this many
    /// seconds; 0 disables TTL eviction. LRU eviction under
    /// `tenant_quota_bytes` pressure happens regardless.
    pub gc_ttl_secs: i64,
}

impl ServerConfig {
    /// Reject configurations that cannot work correctly or safely.
    /// Called once at startup before any resources are opened.
    pub fn validate(&self) -> anyhow::Result<()> {
        let prefix = self.endpoint_prefix.trim();
        anyhow::ensure!(
            !prefix.is_empty() && prefix.starts_with('/'),
            "endpoint_prefix must be an absolute path like /cache"
        );
        anyhow::ensure!(
            !prefix.contains("..") && !prefix.chars().any(|c| c.is_control() || c.is_whitespace()),
            "endpoint_prefix contains illegal characters"
        );
        let normalized = prefix.trim_end_matches('/');
        anyhow::ensure!(
            normalized.len() <= 256,
            "endpoint_prefix is too long (max 256 chars)"
        );

        if !self.key_prefix.is_empty() {
            let key = self.key_prefix.trim();
            anyhow::ensure!(
                key.len() <= 512
                    && !key.starts_with('/')
                    && !key.ends_with('/')
                    && !key.contains("..")
                    && !key.chars().any(|c| c.is_control() || c.is_whitespace()),
                "key_prefix must be a relative path prefix like org/repo"
            );
        }

        anyhow::ensure!(self.max_object_size > 0, "max_object_size must be > 0");
        anyhow::ensure!(
            self.max_concurrent_uploads >= 1,
            "max_concurrent_uploads must be >= 1"
        );
        anyhow::ensure!(
            self.max_concurrent_requests >= 1,
            "max_concurrent_requests must be >= 1"
        );
        anyhow::ensure!(
            self.request_timeout_secs >= 1,
            "request_timeout_secs must be >= 1"
        );
        anyhow::ensure!(
            self.shutdown_timeout_secs >= 1,
            "shutdown_timeout_secs must be >= 1"
        );
        anyhow::ensure!(
            self.orphan_grace_secs >= 0,
            "orphan_grace_secs must be >= 0"
        );
        anyhow::ensure!(self.gc_batch_size >= 1, "gc_batch_size must be >= 1");
        anyhow::ensure!(self.gc_ttl_secs >= 0, "gc_ttl_secs must be >= 0");
        if let Some(quota) = self.tenant_quota_bytes {
            anyhow::ensure!(quota > 0, "tenant_quota_bytes must be > 0 when set");
        }
        Ok(())
    }
}

impl Default for ServerConfig {
    fn default() -> Self {
        Self {
            endpoint_prefix: "/cache".to_string(),
            key_prefix: String::new(),
            max_object_size: 2 * 1024 * 1024 * 1024,
            max_concurrent_uploads: 8,
            tenant_quota_bytes: None,
            orphan_grace_secs: 3600,
            request_timeout_secs: 300,
            max_concurrent_requests: 256,
            shutdown_timeout_secs: 30,
            gc_interval_secs: 3600,
            gc_batch_size: 1000,
            gc_ttl_secs: 0,
        }
    }
}

#[derive(Clone)]
pub struct AppState {
    pub storage: Arc<FilesystemBlobStore>,
    pub metadata: MetadataStore,
    pub auth: Authenticator,
    pub config: ServerConfig,
    upload_permits: Arc<Semaphore>,
    request_permits: Arc<Semaphore>,
}

impl AppState {
    pub fn new(
        storage: FilesystemBlobStore,
        metadata: MetadataStore,
        auth: Authenticator,
        config: ServerConfig,
    ) -> Self {
        let upload_permits = Arc::new(Semaphore::new(config.max_concurrent_uploads.max(1)));
        let request_permits = Arc::new(Semaphore::new(config.max_concurrent_requests.max(1)));
        Self {
            storage: Arc::new(storage),
            metadata,
            auth,
            config,
            upload_permits,
            request_permits,
        }
    }
}

pub fn router(state: AppState) -> Router {
    Router::new()
        .route("/health/live", get(live))
        .route("/health/ready", get(ready))
        .fallback(webdav)
        .with_state(state)
}

async fn live() -> Json<serde_json::Value> {
    Json(json!({ "status": "live", "service": "cratejet" }))
}

async fn ready(State(state): State<AppState>) -> Response {
    match state.metadata.ping().await {
        Ok(()) => {
            // Verify the storage root is writable by touching a probe file.
            let probe = state
                .storage
                .root()
                .join("tmp")
                .join(format!(".ready-{}", uuid::Uuid::new_v4()));
            match tokio::fs::write(&probe, b"").await {
                Ok(()) => {
                    let _ = tokio::fs::remove_file(&probe).await;
                    Json(json!({ "status": "ready", "service": "cratejet" })).into_response()
                }
                Err(_) => error_response(StatusCode::SERVICE_UNAVAILABLE, "storage unavailable"),
            }
        }
        Err(_) => error_response(StatusCode::SERVICE_UNAVAILABLE, "metadata unavailable"),
    }
}

// ----- WebDAV dispatch -----

async fn webdav(State(state): State<AppState>, request: Request) -> Response {
    // Reject rather than queue when the server is saturated; health
    // endpoints are separate routes and remain reachable.
    let Ok(_permit) = state.request_permits.clone().try_acquire_owned() else {
        return error_response(StatusCode::SERVICE_UNAVAILABLE, "server busy");
    };
    let timeout = std::time::Duration::from_secs(state.config.request_timeout_secs.max(1));
    match tokio::time::timeout(timeout, webdav_dispatch(state, request)).await {
        Ok(response) => response,
        Err(_) => error_response(StatusCode::GATEWAY_TIMEOUT, "request timed out"),
    }
}

async fn webdav_dispatch(state: AppState, request: Request) -> Response {
    let method = request.method().clone();
    let headers = request.headers().clone();

    let auth = match authenticate(&state, &headers).await {
        Ok(auth) => auth,
        Err(response) => return *response,
    };

    // Scope gate before any object lookup. PROPFIND/MKCOL are WebDAV methods
    // without http-crate constants; compare on the method token.
    let needs_write = matches!(method.as_str(), "PUT" | "DELETE" | "MKCOL");
    if needs_write {
        if let Err(e) = auth.require_write() {
            return auth_error_response(&e);
        }
    } else if let Err(e) = auth.require_read() {
        return auth_error_response(&e);
    }

    let cache_path = match parse_request_path(
        request.uri().path(),
        &state.config.endpoint_prefix,
        &state.config.key_prefix,
    ) {
        Ok(path) => path,
        Err(ProtocolError::PrefixMismatch) => {
            return error_response(StatusCode::NOT_FOUND, "not found");
        }
        Err(_) => return error_response(StatusCode::BAD_REQUEST, "invalid path"),
    };

    match method.as_str() {
        "GET" => get_object(&state, &auth, cache_path, request.headers(), false).await,
        "HEAD" => get_object(&state, &auth, cache_path, request.headers(), true).await,
        "PUT" => put_object(&state, &auth, cache_path, request).await,
        "DELETE" => delete_object(&state, &auth, cache_path).await,
        "PROPFIND" => propfind(&state, &auth, cache_path, request.headers()).await,
        "MKCOL" => mkcol(&auth, cache_path).await,
        "OPTIONS" => options().await,
        _ => error_response(StatusCode::METHOD_NOT_ALLOWED, "method not allowed"),
    }
}

fn auth_error_response(error: &AuthError) -> Response {
    let status = match error {
        AuthError::ScopeDenied(_) => StatusCode::FORBIDDEN,
        _ => StatusCode::UNAUTHORIZED,
    };
    let mut response = error_response(status, "unauthorized");
    response.headers_mut().insert(
        header::WWW_AUTHENTICATE,
        "Bearer"
            .parse()
            .unwrap_or_else(|_| header::HeaderValue::from_static("Bearer")),
    );
    response
}

fn error_response(status: StatusCode, message: &str) -> Response {
    (status, message.to_string()).into_response()
}

// ----- authentication -----

async fn authenticate(state: &AppState, headers: &HeaderMap) -> Result<AuthContext, Box<Response>> {
    let secret = extract_secret(headers)
        .ok_or_else(|| Box::new(auth_error_response(&AuthError::InvalidToken)))?;
    state
        .auth
        .authenticate(&secret)
        .await
        .map_err(|e| Box::new(auth_error_response(&e)))
}

/// Extract the bearer secret. Accepts `Authorization: Bearer <token>` and
/// HTTP Basic where the token is the password (sccache-compatible fallback).
fn extract_secret(headers: &HeaderMap) -> Option<String> {
    let value = headers.get(header::AUTHORIZATION)?.to_str().ok()?;
    if let Some(token) = value.strip_prefix("Bearer ") {
        let token = token.trim();
        return (!token.is_empty()).then(|| token.to_string());
    }
    if let Some(encoded) = value.strip_prefix("Basic ") {
        use base64::Engine;
        let decoded = base64::engine::general_purpose::STANDARD
            .decode(encoded.trim())
            .ok()?;
        let text = String::from_utf8(decoded).ok()?;
        // Accept "user:token" or a bare "token".
        let token = text.rsplit(':').next().unwrap_or(&text).trim();
        return (!token.is_empty()).then(|| token.to_string());
    }
    None
}

// ----- handlers -----

fn require_object_key(path: &CachePath) -> Option<Response> {
    if path.object_key.is_empty() {
        Some(error_response(
            StatusCode::BAD_REQUEST,
            "object key required",
        ))
    } else {
        None
    }
}

async fn put_object(
    state: &AppState,
    auth: &AuthContext,
    path: CachePath,
    request: Request,
) -> Response {
    if let Some(response) = require_object_key(&path) {
        return response;
    }

    // Cheap early quota check when the client declares a length.
    if let Some(quota) = state.config.tenant_quota_bytes {
        if let Some(len) = request
            .headers()
            .get(header::CONTENT_LENGTH)
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.parse::<i64>().ok())
        {
            match state.metadata.tenant_usage_bytes(&auth.tenant_id).await {
                Ok(used) if used.saturating_add(len) > quota => {
                    return error_response(
                        StatusCode::INSUFFICIENT_STORAGE,
                        "tenant quota exceeded",
                    );
                }
                Ok(_) => {}
                Err(e) => {
                    tracing::warn!(error = %e, "tenant usage lookup failed");
                    return error_response(StatusCode::INTERNAL_SERVER_ERROR, "metadata error");
                }
            }
        }
    }

    let Ok(_permit) = state.upload_permits.clone().acquire_owned().await else {
        return error_response(StatusCode::SERVICE_UNAVAILABLE, "server shutting down");
    };

    // Stream the request body to storage; never buffer it in memory.
    let body = request.into_body();
    let stream = body
        .into_data_stream()
        .map(|item| item.map_err(std::io::Error::other));
    let reader = StreamReader::new(stream);
    let stored = match state
        .storage
        .put_stream(reader, state.config.max_object_size)
        .await
    {
        Ok(stored) => stored,
        Err(StorageError::TooLarge { .. }) => {
            return error_response(StatusCode::PAYLOAD_TOO_LARGE, "object too large");
        }
        Err(StorageError::Io(e)) if e.kind() == std::io::ErrorKind::StorageFull => {
            return error_response(StatusCode::INSUFFICIENT_STORAGE, "insufficient storage");
        }
        Err(_) => return error_response(StatusCode::INTERNAL_SERVER_ERROR, "storage error"),
    };

    // Post-upload quota check before committing the mapping.
    if let Some(quota) = state.config.tenant_quota_bytes {
        match state.metadata.tenant_usage_bytes(&auth.tenant_id).await {
            Ok(used) if used.saturating_add(stored.size as i64) > quota => {
                return error_response(StatusCode::INSUFFICIENT_STORAGE, "tenant quota exceeded");
            }
            Ok(_) => {}
            Err(e) => {
                tracing::warn!(error = %e, "tenant usage lookup failed");
                return error_response(StatusCode::INTERNAL_SERVER_ERROR, "metadata error");
            }
        }
    }

    let mapping = match state
        .metadata
        .put_mapping(
            &auth.tenant_id,
            &path.namespace,
            &path.object_key,
            &stored.digest,
            stored.size as i64,
        )
        .await
    {
        Ok(mapping) => mapping,
        Err(e) => {
            tracing::warn!(error = %e, "put_mapping failed");
            return error_response(StatusCode::INTERNAL_SERVER_ERROR, "metadata error");
        }
    };

    match mapping {
        PutMapping::Inserted => (StatusCode::CREATED, "").into_response(),
        PutMapping::ExistingSame => {
            if stored.created {
                // Blob was published but the mapping already existed; this is an
                // integrity anomaly worth flagging but the client retry is safe.
                (StatusCode::OK, "").into_response()
            } else {
                (StatusCode::NO_CONTENT, "").into_response()
            }
        }
        PutMapping::Conflict { .. } => {
            error_response(StatusCode::CONFLICT, "conflicting object already stored")
        }
    }
}

async fn get_object(
    state: &AppState,
    auth: &AuthContext,
    path: CachePath,
    headers: &HeaderMap,
    head_only: bool,
) -> Response {
    if let Some(response) = require_object_key(&path) {
        return response;
    }
    let record = match state
        .metadata
        .get_object(&auth.tenant_id, &path.namespace, &path.object_key)
        .await
    {
        Ok(Some(record)) => record,
        Ok(None) => return error_response(StatusCode::NOT_FOUND, "not found"),
        Err(_) => return error_response(StatusCode::INTERNAL_SERVER_ERROR, "metadata error"),
    };
    let reader = match state.storage.open(&record.digest).await {
        Ok(Some(reader)) => reader,
        // A mapping pointing at a missing blob is an integrity incident, not a miss.
        Ok(None) => {
            tracing::error!(digest = %record.digest, "metadata references missing blob");
            return error_response(StatusCode::INTERNAL_SERVER_ERROR, "integrity error");
        }
        Err(_) => return error_response(StatusCode::INTERNAL_SERVER_ERROR, "storage error"),
    };
    if reader.size != record.size_bytes.max(0) as u64 {
        tracing::error!(digest = %record.digest, "blob size disagrees with metadata");
        return error_response(StatusCode::INTERNAL_SERVER_ERROR, "integrity error");
    }

    let mut response = if head_only {
        Response::new(Body::empty())
    } else {
        Response::new(Body::from_stream(ReaderStream::new(reader.file)))
    };
    response.headers_mut().insert(
        header::CONTENT_LENGTH,
        header::HeaderValue::from_str(&reader.size.to_string())
            .unwrap_or_else(|_| header::HeaderValue::from_static("0")),
    );
    response.headers_mut().insert(
        header::HeaderName::from_static("etag"),
        header::HeaderValue::from_str(&format!("\"{}\"", record.digest))
            .unwrap_or_else(|_| header::HeaderValue::from_static("\"\"")),
    );
    // Honor conditional requests minimally: if the client sent If-None-Match
    // matching our ETag, answer 304.
    if let Some(if_none_match) = headers
        .get(header::IF_NONE_MATCH)
        .and_then(|v| v.to_str().ok())
    {
        let etag = format!("\"{}\"", record.digest);
        if if_none_match
            .split(',')
            .any(|candidate| candidate.trim() == etag || candidate.trim() == "*")
        {
            return StatusCode::NOT_MODIFIED.into_response();
        }
    }
    response
}

async fn delete_object(state: &AppState, auth: &AuthContext, path: CachePath) -> Response {
    if let Some(response) = require_object_key(&path) {
        return response;
    }
    match state
        .metadata
        .delete_object(&auth.tenant_id, &path.namespace, &path.object_key)
        .await
    {
        Ok(Some(_digest)) => StatusCode::NO_CONTENT.into_response(),
        Ok(None) => error_response(StatusCode::NOT_FOUND, "not found"),
        Err(_) => error_response(StatusCode::INTERNAL_SERVER_ERROR, "metadata error"),
    }
}

// ----- collections (PROPFIND / MKCOL / OPTIONS) -----

async fn mkcol(_auth: &AuthContext, _path: CachePath) -> Response {
    // Collections are implicit in the flat key space; creation is idempotent.
    StatusCode::CREATED.into_response()
}

async fn options() -> Response {
    let mut response = StatusCode::OK.into_response();
    let headers = response.headers_mut();
    headers.insert(
        header::ALLOW,
        header::HeaderValue::from_str(&SUPPORTED_METHODS.join(", ")).unwrap_or_else(|_| {
            header::HeaderValue::from_static("GET, HEAD, PUT, DELETE, OPTIONS, PROPFIND, MKCOL")
        }),
    );
    headers.insert(
        header::HeaderName::from_static("dav"),
        header::HeaderValue::from_static("1"),
    );
    response
}

fn xml_escape(value: &str) -> String {
    value
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&apos;")
}

/// Build an absolute href path for PROPFIND responses. `object_key` is already
/// decoded; reserved characters are percent-encoded for the href.
fn href_for(endpoint_prefix: &str, key_prefix: &str, object_key: &str) -> String {
    let mut parts: Vec<&str> = Vec::new();
    if !endpoint_prefix.trim().is_empty() {
        parts.push(endpoint_prefix.trim_matches('/'));
    }
    if !key_prefix.trim().is_empty() {
        parts.push(key_prefix.trim_matches('/'));
    }
    if !object_key.is_empty() {
        parts.push(object_key);
    }
    let joined = parts.join("/");
    let mut out = String::from("/");
    for (i, segment) in joined.split('/').enumerate() {
        if i > 0 {
            out.push('/');
        }
        out.push_str(
            &segment
                .replace('%', "%25")
                .replace(' ', "%20")
                .replace('&', "%26")
                .replace('<', "%3C")
                .replace('>', "%3E")
                .replace('"', "%22"),
        );
    }
    out
}

async fn propfind(
    state: &AppState,
    auth: &AuthContext,
    path: CachePath,
    headers: &HeaderMap,
) -> Response {
    let depth = headers
        .get(HeaderName::from_static("depth"))
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.parse::<i64>().ok())
        .unwrap_or(1)
        .clamp(0, 1);

    // An existing object answers a single-resource response at any depth.
    if !path.object_key.is_empty() {
        match state
            .metadata
            .get_object(&auth.tenant_id, &path.namespace, &path.object_key)
            .await
        {
            Ok(Some(record)) => {
                let body = multistatus(&[PropfindEntry {
                    href: href_for(
                        &state.config.endpoint_prefix,
                        &state.config.key_prefix,
                        &path.object_key,
                    ),
                    is_collection: false,
                    size: Some(record.size_bytes.max(0) as u64),
                    modified_at: record.modified_at,
                }]);
                return (StatusCode::MULTI_STATUS, body).into_response();
            }
            Ok(None) => {}
            Err(_) => return error_response(StatusCode::INTERNAL_SERVER_ERROR, "metadata error"),
        }
    }

    // Otherwise treat the path as a collection. Depth-0 reports only the
    // collection itself; depth-1 adds immediate children.
    let body = collection_listing(state, auth, &path, depth).await;
    (StatusCode::MULTI_STATUS, body).into_response()
}

struct PropfindEntry {
    href: String,
    is_collection: bool,
    size: Option<u64>,
    /// Unix seconds; rendered as an HTTP-date `getlastmodified` property.
    modified_at: i64,
}

fn http_date(unix_secs: i64) -> String {
    let secs = u64::try_from(unix_secs.max(0)).unwrap_or(0);
    httpdate::fmt_http_date(
        std::time::SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(secs),
    )
}

fn multistatus(entries: &[PropfindEntry]) -> String {
    let mut xml = String::from(
        "<?xml version=\"1.0\" encoding=\"utf-8\"?>\n<D:multistatus xmlns:D=\"DAV:\">\n",
    );
    for entry in entries {
        xml.push_str("  <D:response>\n");
        xml.push_str(&format!(
            "    <D:href>{}</D:href>\n",
            xml_escape(&entry.href)
        ));
        xml.push_str("    <D:propstat>\n      <D:prop>\n");
        if entry.is_collection {
            xml.push_str("        <D:resourcetype><D:collection/></D:resourcetype>\n");
        } else {
            xml.push_str("        <D:resourcetype/>\n");
        }
        if let Some(size) = entry.size {
            xml.push_str(&format!(
                "        <D:getcontentlength>{size}</D:getcontentlength>\n"
            ));
        }
        xml.push_str(&format!(
            "        <D:getlastmodified>{}</D:getlastmodified>\n",
            http_date(entry.modified_at)
        ));
        xml.push_str("      </D:prop>\n      <D:status>HTTP/1.1 200 OK</D:status>\n    </D:propstat>\n  </D:response>\n");
    }
    xml.push_str("</D:multistatus>\n");
    xml
}

const PROPFIND_CHILD_LIMIT: i64 = 10_000;

/// Depth-1 collection listing: the collection itself plus immediate children
/// (files and sub-collections) under `path.object_key`.
async fn collection_listing(
    state: &AppState,
    auth: &AuthContext,
    path: &CachePath,
    depth: i64,
) -> String {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    let mut entries = vec![PropfindEntry {
        href: href_for(
            &state.config.endpoint_prefix,
            &state.config.key_prefix,
            &path.object_key,
        ),
        is_collection: true,
        size: None,
        modified_at: now,
    }];
    if depth == 0 {
        return multistatus(&entries);
    }

    let children = match state
        .metadata
        .list_child_keys(
            &auth.tenant_id,
            &path.namespace,
            &path.object_key,
            PROPFIND_CHILD_LIMIT,
        )
        .await
    {
        Ok(children) => children,
        Err(_) => return multistatus(&entries),
    };

    let prefix = if path.object_key.is_empty() {
        String::new()
    } else {
        format!("{}/", path.object_key)
    };
    let mut seen_collections: HashSet<String> = HashSet::new();
    for (key, size, modified_at) in children {
        let Some(rest) = key.strip_prefix(&prefix) else {
            continue;
        };
        let mut parts = rest.splitn(2, '/');
        let first = parts.next().unwrap_or_default();
        if first.is_empty() {
            continue;
        }
        match parts.next() {
            // Deeper key: `first` is a sub-collection.
            Some(_) => {
                let dir_key = format!("{prefix}{first}/");
                if seen_collections.insert(dir_key.clone()) {
                    entries.push(PropfindEntry {
                        href: href_for(
                            &state.config.endpoint_prefix,
                            &state.config.key_prefix,
                            &dir_key,
                        ),
                        is_collection: true,
                        size: None,
                        modified_at: now,
                    });
                }
            }
            // Immediate file.
            None => entries.push(PropfindEntry {
                href: href_for(
                    &state.config.endpoint_prefix,
                    &state.config.key_prefix,
                    &key,
                ),
                is_collection: false,
                size: Some(size.max(0) as u64),
                modified_at,
            }),
        }
    }
    multistatus(&entries)
}

// ----- startup reconciliation (CJ-0105) -----

/// Remove leftover temp files and reclaim unreferenced blobs past the grace
/// period, and delete metadata mappings that point at missing blob files.
pub async fn reconcile(state: &AppState) -> anyhow::Result<()> {
    // 1. Temp files: any file under tmp/ is an interrupted upload.
    for path in state.storage.list_temp_files().await? {
        if let Err(e) = state.storage.remove_temp(&path).await {
            tracing::warn!(?path, error = %e, "failed to remove temp file");
        } else {
            tracing::info!(?path, "removed interrupted upload temp file");
        }
    }

    // 2. Orphan blobs: refcount 0 and older than the grace period.
    sweep_orphan_blobs(state).await?;

    // 3. Dangling metadata: object mappings whose blob file is missing.
    //    Delete the mapping (decrementing the refcount) so reads return a
    //    clean miss instead of an integrity error. Bounded to 1M objects
    //    per tenant per pass; remaining rows are handled on the next start.
    for tenant_id in state.metadata.list_tenant_ids().await? {
        let objects = state.metadata.list_objects(&tenant_id, 1_000_000).await?;
        for (namespace, object_key, record) in objects {
            match state.storage.stat(&record.digest).await {
                Ok(Some(_)) => {}
                Ok(None) => {
                    match state
                        .metadata
                        .delete_object(&tenant_id, &namespace, &object_key)
                        .await
                    {
                        Ok(Some(digest)) => {
                            let _ = state
                                .metadata
                                .delete_blob_row_if_unreferenced(&digest)
                                .await;
                            tracing::warn!(
                                tenant = %tenant_id,
                                namespace = %namespace,
                                object_key = %object_key,
                                digest = %record.digest,
                                "removed mapping for missing blob"
                            );
                        }
                        Ok(None) => {}
                        Err(e) => {
                            tracing::warn!(error = %e, "failed to remove dangling mapping");
                        }
                    }
                }
                Err(e) => {
                    tracing::warn!(error = %e, digest = %record.digest, "blob stat failed during reconcile");
                }
            }
        }
    }
    Ok(())
}

/// Delete blob files whose refcount is zero and which are older than the
/// configured grace period, then drop their metadata rows. Shared by startup
/// reconciliation and garbage collection.
async fn sweep_orphan_blobs(state: &AppState) -> anyhow::Result<()> {
    let cutoff = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64 - state.config.orphan_grace_secs)
        .unwrap_or(0);
    for orphan in state.metadata.orphan_blob_candidates(cutoff).await? {
        if state.storage.delete(&orphan.digest).await.unwrap_or(false) {
            let _ = state
                .metadata
                .delete_blob_row_if_unreferenced(&orphan.digest)
                .await;
            tracing::info!(digest = %orphan.digest, "reclaimed orphan blob");
        }
    }
    Ok(())
}

// ----- garbage collection (CJ-0701) -----

/// Outcome of one GC pass.
#[derive(Clone, Debug, Default)]
pub struct GcStats {
    /// Object mappings evicted across all tenants.
    pub objects_evicted: u64,
    /// Sum of evicted object sizes (mapping bytes, not necessarily disk bytes
    /// freed — shared blobs survive until their last reference is evicted).
    pub mapping_bytes_evicted: i64,
    /// Tenants examined this pass.
    pub tenants_scanned: u64,
}

/// Evict cache objects that are expired (`gc_ttl_secs`) or needed to bring a
/// tenant back under `tenant_quota_bytes`, LRU-first, in bounded batches.
/// Mapping removal and refcount decrement happen in one transaction per
/// object; blob files are reclaimed by the grace-protected orphan sweep so a
/// concurrent in-flight upload of the same digest cannot lose its file.
pub async fn run_gc(state: &AppState) -> anyhow::Result<GcStats> {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    let grace_cutoff = now - state.config.orphan_grace_secs;
    let ttl_cutoff = if state.config.gc_ttl_secs > 0 {
        now - state.config.gc_ttl_secs
    } else {
        i64::MIN
    };
    // Fetch the union of both eligibility windows (the later cutoff is the
    // more inclusive one); per-candidate checks below apply the exact rule.
    // With TTL disabled this reduces to the freshness grace cutoff.
    let candidate_cutoff = ttl_cutoff.max(grace_cutoff);
    let batch = state.config.gc_batch_size.max(1) as i64;
    let mut stats = GcStats::default();

    for tenant_id in state.metadata.list_tenant_ids().await? {
        stats.tenants_scanned += 1;
        let mut usage = state.metadata.tenant_usage_bytes(&tenant_id).await?;
        let quota = state.config.tenant_quota_bytes;
        let candidates = state
            .metadata
            .gc_candidates(&tenant_id, candidate_cutoff, batch)
            .await?;
        for cand in candidates {
            let ttl_expired = cand.access_at < ttl_cutoff;
            // Quota eviction never touches objects inside the freshness
            // grace window (protects in-flight rewrites).
            let over_quota = cand.access_at < grace_cutoff && quota.is_some_and(|q| usage > q);
            if !ttl_expired && !over_quota {
                break;
            }
            match state
                .metadata
                .delete_object(&tenant_id, &cand.namespace, &cand.object_key)
                .await
            {
                Ok(Some(_)) => {
                    stats.objects_evicted += 1;
                    stats.mapping_bytes_evicted += cand.size_bytes;
                    usage -= cand.size_bytes;
                    if ttl_expired {
                        tracing::info!(
                            tenant = %tenant_id,
                            object_key = %cand.object_key,
                            "gc: evicted ttl-expired object"
                        );
                    } else {
                        tracing::info!(
                            tenant = %tenant_id,
                            object_key = %cand.object_key,
                            "gc: evicted lru object under quota pressure"
                        );
                    }
                }
                Ok(None) => {}
                Err(e) => {
                    tracing::warn!(error = %e, "gc: failed to evict object mapping");
                }
            }
        }
    }

    // Reclaim blob files whose refcount reached zero, honoring the grace
    // period so recently-published blobs are not deleted mid-upload.
    sweep_orphan_blobs(state).await?;
    Ok(stats)
}

// ----- server lifecycle -----

pub struct ServeOptions {
    pub bind: SocketAddr,
    pub storage_root: std::path::PathBuf,
    pub database_path: std::path::PathBuf,
    pub config: ServerConfig,
    /// When set, run startup reconciliation before binding.
    pub reconcile_on_start: bool,
}

pub async fn serve(options: ServeOptions) -> anyhow::Result<()> {
    options.config.validate()?;
    if options.bind.ip().is_unspecified() {
        tracing::warn!(
            bind = %options.bind,
            "server is listening on all interfaces; the CrateJet HTTP API has no TLS — \
             terminate TLS at a reverse proxy or restrict the bind address"
        );
    }
    let metadata = MetadataStore::open(&options.database_path).await?;
    let storage = FilesystemBlobStore::new(&options.storage_root);
    storage.prepare().await?;
    let auth = Authenticator::new(metadata.clone());
    let shutdown_timeout_secs = options.config.shutdown_timeout_secs;
    let state = AppState::new(storage, metadata, auth, options.config);

    if options.reconcile_on_start {
        reconcile(&state).await?;
    }

    if state.config.gc_interval_secs > 0 {
        let gc_state = state.clone();
        let interval_secs = state.config.gc_interval_secs;
        tokio::spawn(async move {
            let mut interval = tokio::time::interval(std::time::Duration::from_secs(interval_secs));
            loop {
                interval.tick().await;
                match run_gc(&gc_state).await {
                    Ok(stats) if stats.objects_evicted > 0 => {
                        tracing::info!(
                            objects = stats.objects_evicted,
                            bytes = stats.mapping_bytes_evicted,
                            tenants = stats.tenants_scanned,
                            "gc pass complete"
                        );
                    }
                    Ok(_) => {}
                    Err(e) => tracing::warn!(error = %e, "gc pass failed"),
                }
            }
        });
        tracing::info!(interval_secs, "periodic garbage collection enabled");
    }

    let listener = TcpListener::bind(options.bind).await?;
    tracing::info!(bind = %options.bind, "CrateJet server listening");
    let server = axum::serve(listener, router(state)).with_graceful_shutdown(shutdown_signal());
    match tokio::time::timeout(
        std::time::Duration::from_secs(shutdown_timeout_secs.max(1)),
        server,
    )
    .await
    {
        Ok(result) => result?,
        Err(_) => {
            tracing::warn!("shutdown drain timed out; aborting remaining connections");
        }
    }
    Ok(())
}

/// Resolves on SIGINT (Ctrl-C) or, on Unix, SIGTERM (Docker/Kubernetes stop).
async fn shutdown_signal() {
    let ctrl_c = async {
        let _ = tokio::signal::ctrl_c().await;
    };
    #[cfg(unix)]
    {
        // If SIGTERM registration fails we still honor SIGINT rather than
        // failing server startup.
        match tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()) {
            Ok(mut term) => {
                tokio::select! {
                    _ = ctrl_c => {}
                    _ = term.recv() => {}
                }
            }
            Err(error) => {
                tracing::error!(%error, "failed to register SIGTERM handler; SIGINT only");
                ctrl_c.await;
            }
        }
    }
    #[cfg(not(unix))]
    ctrl_c.await;
    tracing::info!("shutdown signal received");
}

#[cfg(test)]
#[allow(clippy::expect_used)]
mod tests {
    use super::*;
    use axum::body::Body;
    use axum::http::{Method, Request as HttpRequest};
    use tower::ServiceExt;

    async fn test_state() -> (AppState, std::path::PathBuf) {
        test_state_with_config(ServerConfig {
            endpoint_prefix: "/cache".into(),
            key_prefix: "org/repo".into(),
            ..Default::default()
        })
        .await
    }

    async fn test_state_with_config(config: ServerConfig) -> (AppState, std::path::PathBuf) {
        let dir =
            std::env::temp_dir().join(format!("cratejet-server-test-{}", uuid::Uuid::new_v4()));
        tokio::fs::create_dir_all(&dir).await.expect("mkdir");
        let root = dir.join("storage");
        let db = dir.join("meta.db");
        let metadata = MetadataStore::open(&db).await.expect("metadata");
        let storage = FilesystemBlobStore::new(&root);
        let auth = Authenticator::new(metadata.clone());
        (AppState::new(storage, metadata, auth, config), dir)
    }

    async fn issue(auth: &Authenticator, scopes: cratejet_auth::Scopes) -> String {
        auth.issue_token("tenant-a", "test", scopes, None)
            .await
            .expect("issue")
            .0
    }

    fn put_request(token: &str, path: &str, body: &'static [u8]) -> HttpRequest<Body> {
        HttpRequest::builder()
            .method(Method::PUT)
            .uri(path)
            .header(header::AUTHORIZATION, format!("Bearer {token}"))
            .body(Body::from(body))
            .expect("request")
    }

    #[tokio::test]
    async fn put_then_get_roundtrip() {
        let (state, _dir) = test_state().await;
        let app = router(state.clone());
        let token = issue(&state.auth, cratejet_auth::Scopes::READ_WRITE).await;

        let response = app
            .clone()
            .oneshot(put_request(
                &token,
                "/cache/org/repo/key1",
                b"artifact-bytes",
            ))
            .await
            .expect("put");
        assert_eq!(response.status(), StatusCode::CREATED);

        let get = HttpRequest::builder()
            .method(Method::GET)
            .uri("/cache/org/repo/key1")
            .header(header::AUTHORIZATION, format!("Bearer {token}"))
            .body(Body::empty())
            .expect("get");
        let response = app.oneshot(get).await.expect("get");
        assert_eq!(response.status(), StatusCode::OK);
        let bytes = axum::body::to_bytes(response.into_body(), usize::MAX)
            .await
            .expect("body");
        assert_eq!(&bytes[..], b"artifact-bytes");
    }

    #[tokio::test]
    async fn get_miss_is_404_not_error() {
        let (state, _dir) = test_state().await;
        let app = router(state.clone());
        let token = issue(&state.auth, cratejet_auth::Scopes::READ_WRITE).await;
        let get = HttpRequest::builder()
            .method(Method::GET)
            .uri("/cache/org/repo/missing")
            .header(header::AUTHORIZATION, format!("Bearer {token}"))
            .body(Body::empty())
            .expect("get");
        let response = app.oneshot(get).await.expect("get");
        assert_eq!(response.status(), StatusCode::NOT_FOUND);
    }

    #[tokio::test]
    async fn unauthenticated_and_readonly_write_denied() {
        let (state, _dir) = test_state().await;
        let app = router(state.clone());

        let no_auth = app
            .clone()
            .oneshot(put_request("", "/cache/org/repo/key", b"x"))
            .await
            .expect("put");
        assert_eq!(no_auth.status(), StatusCode::UNAUTHORIZED);

        let ro_token = issue(&state.auth, cratejet_auth::Scopes::READ_ONLY).await;
        let denied = app
            .clone()
            .oneshot(put_request(&ro_token, "/cache/org/repo/key", b"x"))
            .await
            .expect("put");
        assert_eq!(denied.status(), StatusCode::FORBIDDEN);

        // Read-only token can still GET (miss => 404 proves auth passed).
        let get = HttpRequest::builder()
            .method(Method::GET)
            .uri("/cache/org/repo/key")
            .header(header::AUTHORIZATION, format!("Bearer {ro_token}"))
            .body(Body::empty())
            .expect("get");
        let response = app.oneshot(get).await.expect("get");
        assert_eq!(response.status(), StatusCode::NOT_FOUND);
    }

    #[tokio::test]
    async fn tenant_isolation_over_http() {
        let (state, _dir) = test_state().await;
        let app = router(state.clone());
        let (secret_a, _) = state
            .auth
            .issue_token("tenant-a", "a", cratejet_auth::Scopes::READ_WRITE, None)
            .await
            .expect("a");
        let (secret_b, _) = state
            .auth
            .issue_token("tenant-b", "b", cratejet_auth::Scopes::READ_WRITE, None)
            .await
            .expect("b");

        app.clone()
            .oneshot(put_request(
                &secret_a,
                "/cache/org/repo/shared",
                b"tenant-a-data",
            ))
            .await
            .expect("put a");

        let get_b = HttpRequest::builder()
            .method(Method::GET)
            .uri("/cache/org/repo/shared")
            .header(header::AUTHORIZATION, format!("Bearer {secret_b}"))
            .body(Body::empty())
            .expect("get b");
        let response = app.oneshot(get_b).await.expect("get b");
        assert_eq!(response.status(), StatusCode::NOT_FOUND);
    }

    #[tokio::test]
    async fn traversal_paths_are_rejected() {
        let (state, _dir) = test_state().await;
        let app = router(state.clone());
        let token = issue(&state.auth, cratejet_auth::Scopes::READ_WRITE).await;
        for bad in [
            "/cache/org/repo/../escape",
            "/cache/org/repo/%2e%2e/escape",
            "/cache/org/repo/a//b",
        ] {
            let response = app
                .clone()
                .oneshot(put_request(&token, bad, b"x"))
                .await
                .expect("put");
            assert!(
                matches!(
                    response.status(),
                    StatusCode::BAD_REQUEST | StatusCode::NOT_FOUND
                ),
                "{bad} -> {}",
                response.status()
            );
        }
    }

    #[tokio::test]
    async fn conflicting_rewrite_is_rejected() {
        let (state, _dir) = test_state().await;
        let app = router(state.clone());
        let token = issue(&state.auth, cratejet_auth::Scopes::READ_WRITE).await;
        app.clone()
            .oneshot(put_request(&token, "/cache/org/repo/key", b"first"))
            .await
            .expect("put1");
        let response = app
            .clone()
            .oneshot(put_request(
                &token,
                "/cache/org/repo/key",
                b"second-different",
            ))
            .await
            .expect("put2");
        assert_eq!(response.status(), StatusCode::CONFLICT);
        // Original bytes still served.
        let get = HttpRequest::builder()
            .method(Method::GET)
            .uri("/cache/org/repo/key")
            .header(header::AUTHORIZATION, format!("Bearer {token}"))
            .body(Body::empty())
            .expect("get");
        let response = app.oneshot(get).await.expect("get");
        let bytes = axum::body::to_bytes(response.into_body(), usize::MAX)
            .await
            .expect("body");
        assert_eq!(&bytes[..], b"first");
    }

    #[tokio::test]
    async fn oversized_put_is_rejected() {
        let (state, _dir) = test_state().await;
        let mut config_state = state.clone();
        // Shrink limit via a fresh state is complex; instead verify TooLarge maps.
        config_state.config.max_object_size = 4;
        let app = router(config_state);
        let token = issue(&state.auth, cratejet_auth::Scopes::READ_WRITE).await;
        let response = app
            .oneshot(put_request(&token, "/cache/org/repo/big", b"way-too-large"))
            .await
            .expect("put");
        assert_eq!(response.status(), StatusCode::PAYLOAD_TOO_LARGE);
    }

    #[tokio::test]
    async fn options_and_mkcol() {
        let (state, _dir) = test_state().await;
        let app = router(state.clone());
        let token = issue(&state.auth, cratejet_auth::Scopes::READ_WRITE).await;
        let options = HttpRequest::builder()
            .method(Method::OPTIONS)
            .uri("/cache/org/repo")
            .header(header::AUTHORIZATION, format!("Bearer {token}"))
            .body(Body::empty())
            .expect("options");
        let response = app.clone().oneshot(options).await.expect("options");
        assert_eq!(response.status(), StatusCode::OK);
        assert!(response.headers().contains_key(header::ALLOW));

        let mkcol = HttpRequest::builder()
            .method(Method::from_bytes(b"MKCOL").expect("mkcol method"))
            .uri("/cache/org/repo/sub/dir")
            .header(header::AUTHORIZATION, format!("Bearer {token}"))
            .body(Body::empty())
            .expect("mkcol");
        let response = app.oneshot(mkcol).await.expect("mkcol");
        assert_eq!(response.status(), StatusCode::CREATED);
    }

    #[tokio::test]
    async fn revoked_token_loses_access() {
        let (state, _dir) = test_state().await;
        let app = router(state.clone());
        let (secret, token_id) = state
            .auth
            .issue_token("tenant-a", "rev", cratejet_auth::Scopes::READ_WRITE, None)
            .await
            .expect("issue");
        state.auth.revoke(&token_id).await.expect("revoke");
        let response = app
            .oneshot(put_request(&secret, "/cache/org/repo/key", b"x"))
            .await
            .expect("put");
        assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
    }

    #[tokio::test]
    async fn reconcile_removes_dangling_metadata() {
        let (state, _dir) = test_state().await;
        let app = router(state.clone());
        let token = issue(&state.auth, cratejet_auth::Scopes::READ_WRITE).await;
        app.clone()
            .oneshot(put_request(&token, "/cache/org/repo/dangling", b"bytes"))
            .await
            .expect("put");
        let record = state
            .metadata
            .get_object("tenant-a", "org/repo", "dangling")
            .await
            .expect("get_object")
            .expect("record");

        // Simulate blob loss: delete the file underneath the mapping.
        assert!(state.storage.delete(&record.digest).await.expect("delete"));

        // Before reconcile the read is an integrity error, not a hit.
        let get = || {
            HttpRequest::builder()
                .method(Method::GET)
                .uri("/cache/org/repo/dangling")
                .header(header::AUTHORIZATION, format!("Bearer {token}"))
                .body(Body::empty())
                .expect("get")
        };
        let response = app.clone().oneshot(get()).await.expect("get");
        assert_eq!(response.status(), StatusCode::INTERNAL_SERVER_ERROR);

        reconcile(&state).await.expect("reconcile");

        assert!(
            state
                .metadata
                .get_object("tenant-a", "org/repo", "dangling")
                .await
                .expect("get_object")
                .is_none()
        );
        let response = app.oneshot(get()).await.expect("get");
        assert_eq!(response.status(), StatusCode::NOT_FOUND);
    }

    #[tokio::test]
    async fn delete_removes_object() {
        let (state, _dir) = test_state().await;
        let app = router(state.clone());
        let token = issue(&state.auth, cratejet_auth::Scopes::READ_WRITE).await;
        app.clone()
            .oneshot(put_request(&token, "/cache/org/repo/gone", b"bytes"))
            .await
            .expect("put");

        let delete = HttpRequest::builder()
            .method(Method::DELETE)
            .uri("/cache/org/repo/gone")
            .header(header::AUTHORIZATION, format!("Bearer {token}"))
            .body(Body::empty())
            .expect("delete");
        let response = app.clone().oneshot(delete).await.expect("delete");
        assert_eq!(response.status(), StatusCode::NO_CONTENT);

        let get = HttpRequest::builder()
            .method(Method::GET)
            .uri("/cache/org/repo/gone")
            .header(header::AUTHORIZATION, format!("Bearer {token}"))
            .body(Body::empty())
            .expect("get");
        let response = app.oneshot(get).await.expect("get");
        assert_eq!(response.status(), StatusCode::NOT_FOUND);
    }

    #[tokio::test]
    async fn reconcile_removes_interrupted_upload_temps() {
        let (state, _dir) = test_state().await;
        let tmp = state.storage.root().join("tmp");
        tokio::fs::create_dir_all(&tmp).await.expect("mkdir tmp");
        let leftover = tmp.join("interrupted-upload");
        tokio::fs::write(&leftover, b"partial")
            .await
            .expect("seed temp");

        reconcile(&state).await.expect("reconcile");

        assert!(!leftover.exists());
        assert!(
            state
                .storage
                .list_temp_files()
                .await
                .expect("list")
                .is_empty()
        );
    }

    #[tokio::test]
    async fn stalled_upload_times_out() {
        let (state, _dir) = test_state().await;
        let mut timed_state = state.clone();
        timed_state.config.request_timeout_secs = 1;
        let app = router(timed_state);
        let token = issue(&state.auth, cratejet_auth::Scopes::READ_WRITE).await;

        // A request body that never yields data must not hang forever.
        let stalled = futures_util::stream::pending::<Result<axum::body::Bytes, std::io::Error>>();
        let request = HttpRequest::builder()
            .method(Method::PUT)
            .uri("/cache/org/repo/slow")
            .header(header::AUTHORIZATION, format!("Bearer {token}"))
            .body(Body::from_stream(stalled))
            .expect("request");
        let response = app.oneshot(request).await.expect("put");
        assert_eq!(response.status(), StatusCode::GATEWAY_TIMEOUT);
    }

    #[test]
    fn default_config_validates() {
        ServerConfig::default()
            .validate()
            .expect("default config is valid");
    }

    #[test]
    fn rejects_bad_endpoint_prefix() {
        for bad in ["", "cache", "/../x", "/a b", "/a\tb"] {
            let config = ServerConfig {
                endpoint_prefix: bad.to_string(),
                ..Default::default()
            };
            assert!(config.validate().is_err(), "prefix {bad:?} should fail");
        }
        let config = ServerConfig {
            endpoint_prefix: format!("/{}", "a".repeat(300)),
            ..Default::default()
        };
        assert!(config.validate().is_err(), "overlong prefix should fail");
    }

    #[test]
    fn rejects_bad_key_prefix() {
        for bad in ["/abs", "trailing/", "has space", "a/../b"] {
            let config = ServerConfig {
                key_prefix: bad.to_string(),
                ..Default::default()
            };
            assert!(config.validate().is_err(), "key_prefix {bad:?} should fail");
        }
        let config = ServerConfig {
            key_prefix: "org/repo".to_string(),
            ..Default::default()
        };
        config.validate().expect("relative key_prefix is valid");
    }

    #[test]
    fn rejects_nonpositive_limits() {
        let cases = [
            ServerConfig {
                max_object_size: 0,
                ..Default::default()
            },
            ServerConfig {
                max_concurrent_uploads: 0,
                ..Default::default()
            },
            ServerConfig {
                max_concurrent_requests: 0,
                ..Default::default()
            },
            ServerConfig {
                request_timeout_secs: 0,
                ..Default::default()
            },
            ServerConfig {
                shutdown_timeout_secs: 0,
                ..Default::default()
            },
            ServerConfig {
                orphan_grace_secs: -1,
                ..Default::default()
            },
            ServerConfig {
                tenant_quota_bytes: Some(0),
                ..Default::default()
            },
            ServerConfig {
                tenant_quota_bytes: Some(-5),
                ..Default::default()
            },
        ];
        for (i, config) in cases.iter().enumerate() {
            assert!(config.validate().is_err(), "case {i} should fail");
        }
    }

    async fn seed_object(
        state: &AppState,
        tenant: &str,
        namespace: &str,
        key: &str,
        fill: u8,
    ) -> cratejet_core::BlobDigest {
        let content = vec![fill; 50];
        let stored = state
            .storage
            .put_bytes(&content, 1 << 20)
            .await
            .expect("put_bytes");
        state
            .metadata
            .put_mapping(tenant, namespace, key, &stored.digest, stored.size as i64)
            .await
            .expect("put_mapping");
        stored.digest
    }

    #[tokio::test]
    async fn gc_evicts_lru_objects_under_quota_pressure() {
        let (state, _dir) = test_state_with_config(ServerConfig {
            endpoint_prefix: "/cache".into(),
            key_prefix: "org/repo".into(),
            tenant_quota_bytes: Some(130),
            // grace=0 plus a sleep makes every seeded object eligible;
            // validate() is not invoked on this path.
            orphan_grace_secs: 0,
            ..Default::default()
        })
        .await;
        let _token = issue(&state.auth, cratejet_auth::Scopes::READ_WRITE).await;

        // Three 50-byte objects = 150 bytes > 130 quota. Space their
        // created_at one second apart so LRU order is deterministic.
        seed_object(&state, "tenant-a", "ns", "k1", 1).await;
        tokio::time::sleep(std::time::Duration::from_millis(1100)).await;
        seed_object(&state, "tenant-a", "ns", "k2", 2).await;
        tokio::time::sleep(std::time::Duration::from_millis(1100)).await;
        seed_object(&state, "tenant-a", "ns", "k3", 3).await;
        tokio::time::sleep(std::time::Duration::from_millis(1100)).await;

        let stats = run_gc(&state).await.expect("run_gc");
        assert_eq!(
            stats.objects_evicted, 1,
            "only enough LRU objects to fit quota"
        );
        assert_eq!(stats.mapping_bytes_evicted, 50);

        assert!(
            state
                .metadata
                .get_object("tenant-a", "ns", "k1")
                .await
                .expect("get")
                .is_none(),
            "oldest object evicted"
        );
        for key in ["k2", "k3"] {
            assert!(
                state
                    .metadata
                    .get_object("tenant-a", "ns", key)
                    .await
                    .expect("get")
                    .is_some(),
                "{key} retained"
            );
        }

        // Second pass is a no-op: usage is now under quota.
        let stats = run_gc(&state).await.expect("run_gc");
        assert_eq!(stats.objects_evicted, 0);
    }

    #[tokio::test]
    async fn gc_evicts_ttl_expired_objects() {
        let (state, _dir) = test_state_with_config(ServerConfig {
            endpoint_prefix: "/cache".into(),
            key_prefix: "org/repo".into(),
            orphan_grace_secs: 0,
            gc_ttl_secs: 1,
            ..Default::default()
        })
        .await;
        let _token = issue(&state.auth, cratejet_auth::Scopes::READ_WRITE).await;

        seed_object(&state, "tenant-a", "ns", "old1", 1).await;
        seed_object(&state, "tenant-a", "ns", "old2", 2).await;
        tokio::time::sleep(std::time::Duration::from_millis(2200)).await;
        seed_object(&state, "tenant-a", "ns", "fresh", 3).await;

        let stats = run_gc(&state).await.expect("run_gc");
        assert_eq!(stats.objects_evicted, 2, "both idle objects expired");
        for key in ["old1", "old2"] {
            assert!(
                state
                    .metadata
                    .get_object("tenant-a", "ns", key)
                    .await
                    .expect("get")
                    .is_none()
            );
        }
        assert!(
            state
                .metadata
                .get_object("tenant-a", "ns", "fresh")
                .await
                .expect("get")
                .is_some(),
            "fresh object retained"
        );
    }

    #[tokio::test]
    async fn gc_respects_batch_bound() {
        let (state, _dir) = test_state_with_config(ServerConfig {
            endpoint_prefix: "/cache".into(),
            key_prefix: "org/repo".into(),
            orphan_grace_secs: 0,
            gc_ttl_secs: 1,
            gc_batch_size: 1,
            ..Default::default()
        })
        .await;
        let _token = issue(&state.auth, cratejet_auth::Scopes::READ_WRITE).await;

        for (i, key) in ["a", "b", "c"].iter().enumerate() {
            seed_object(&state, "tenant-a", "ns", key, i as u8 + 1).await;
        }
        tokio::time::sleep(std::time::Duration::from_millis(2200)).await;

        let stats = run_gc(&state).await.expect("run_gc");
        assert_eq!(
            stats.objects_evicted, 1,
            "batch bound caps evictions per pass"
        );
    }

    #[tokio::test]
    async fn saturated_server_rejects_with_503() {
        let (state, _dir) = test_state_with_config(ServerConfig {
            endpoint_prefix: "/cache".into(),
            key_prefix: "org/repo".into(),
            max_concurrent_requests: 1,
            request_timeout_secs: 2,
            ..Default::default()
        })
        .await;
        let app = router(state.clone());
        let token = issue(&state.auth, cratejet_auth::Scopes::READ_WRITE).await;

        // A stalled PUT holds the only request permit until its timeout.
        let stalled = futures_util::stream::pending::<Result<axum::body::Bytes, std::io::Error>>();
        let slow_put = HttpRequest::builder()
            .method(Method::PUT)
            .uri("/cache/org/repo/slow")
            .header(header::AUTHORIZATION, format!("Bearer {token}"))
            .body(Body::from_stream(stalled))
            .expect("request");
        let slow_app = app.clone();
        let slow_task = tokio::spawn(async move { slow_app.oneshot(slow_put).await });
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;

        let probe = HttpRequest::builder()
            .method(Method::from_bytes(b"PROPFIND").expect("method"))
            .uri("/cache/org/repo/")
            .header(header::AUTHORIZATION, format!("Bearer {token}"))
            .body(Body::empty())
            .expect("request");
        let response = app.clone().oneshot(probe).await.expect("propfind");
        assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);

        // Once the stalled request times out, permits are available again.
        let _ = slow_task.await;
        let probe = HttpRequest::builder()
            .method(Method::from_bytes(b"PROPFIND").expect("method"))
            .uri("/cache/org/repo/")
            .header(header::AUTHORIZATION, format!("Bearer {token}"))
            .body(Body::empty())
            .expect("request");
        let response = app.oneshot(probe).await.expect("propfind");
        assert_eq!(response.status(), StatusCode::MULTI_STATUS);
    }
}
