use std::net::SocketAddr;
use std::path::PathBuf;

use clap::{Parser, Subcommand};
use cratejet_auth::{Authenticator, Scopes};
use cratejet_metadata::MetadataStore;
use cratejet_server::{ServeOptions, ServerConfig, serve};

#[derive(Debug, Parser)]
#[command(
    name = "cratejet",
    version,
    about = "CrateJet remote Cargo cache server"
)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Debug, Subcommand)]
enum Command {
    /// Start the HTTP server.
    Serve {
        #[arg(long, env = "CRATEJET_BIND", default_value = "127.0.0.1:8080")]
        bind: SocketAddr,
        #[arg(long, env = "CRATEJET_DATABASE", default_value = "cratejet.db")]
        database: PathBuf,
        #[arg(long, env = "CRATEJET_STORAGE_ROOT", default_value = "./storage")]
        storage_root: PathBuf,
        #[arg(long, env = "CRATEJET_ENDPOINT_PREFIX", default_value = "/cache")]
        endpoint_prefix: String,
        #[arg(long, env = "CRATEJET_KEY_PREFIX", default_value = "")]
        key_prefix: String,
        #[arg(long, env = "CRATEJET_MAX_OBJECT_SIZE", default_value_t = 2 * 1024 * 1024 * 1024)]
        max_object_size: u64,
        #[arg(long, env = "CRATEJET_MAX_CONCURRENT_UPLOADS", default_value_t = 8)]
        max_concurrent_uploads: usize,
        #[arg(long, env = "CRATEJET_TENANT_QUOTA_BYTES")]
        tenant_quota_bytes: Option<i64>,
        #[arg(long, env = "CRATEJET_ORPHAN_GRACE_SECS", default_value_t = 3600)]
        orphan_grace_secs: i64,
        /// Skip startup reconciliation of temp files and orphan blobs.
        #[arg(long)]
        no_reconcile: bool,
        #[arg(long, env = "CRATEJET_REQUEST_TIMEOUT_SECS", default_value_t = 300)]
        request_timeout_secs: u64,
        #[arg(long, env = "CRATEJET_MAX_CONCURRENT_REQUESTS", default_value_t = 256)]
        max_concurrent_requests: usize,
        #[arg(long, env = "CRATEJET_SHUTDOWN_TIMEOUT_SECS", default_value_t = 30)]
        shutdown_timeout_secs: u64,
        #[arg(long, env = "CRATEJET_GC_INTERVAL_SECS", default_value_t = 3600)]
        gc_interval_secs: u64,
        #[arg(long, env = "CRATEJET_GC_BATCH_SIZE", default_value_t = 1000)]
        gc_batch_size: usize,
        #[arg(long, env = "CRATEJET_GC_TTL_SECS", default_value_t = 0)]
        gc_ttl_secs: i64,
    },
    /// Manage bearer tokens.
    Token {
        #[command(subcommand)]
        command: TokenCommand,
        #[arg(long, env = "CRATEJET_DATABASE", default_value = "cratejet.db")]
        database: PathBuf,
    },
    /// Print basic local CLI health information.
    Health,
}

#[derive(Debug, Subcommand)]
enum TokenCommand {
    /// Create a token. The secret is printed exactly once.
    Create {
        #[arg(long, default_value = "default")]
        tenant: String,
        #[arg(long, default_value = "cli")]
        name: String,
        /// Comma-separated scopes: read,write (default: read,write).
        #[arg(long, default_value = "read,write")]
        scopes: String,
        /// Optional lifetime in days.
        #[arg(long)]
        expires_in_days: Option<i64>,
    },
    /// Revoke a token by ID.
    Revoke { token_id: String },
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(tracing_subscriber::EnvFilter::from_default_env())
        .init();
    match Cli::parse().command {
        Command::Serve {
            bind,
            database,
            storage_root,
            endpoint_prefix,
            key_prefix,
            max_object_size,
            max_concurrent_uploads,
            tenant_quota_bytes,
            orphan_grace_secs,
            no_reconcile,
            request_timeout_secs,
            max_concurrent_requests,
            shutdown_timeout_secs,
            gc_interval_secs,
            gc_batch_size,
            gc_ttl_secs,
        } => {
            serve(ServeOptions {
                bind,
                storage_root,
                database_path: database,
                config: ServerConfig {
                    endpoint_prefix,
                    key_prefix,
                    max_object_size,
                    max_concurrent_uploads,
                    tenant_quota_bytes,
                    orphan_grace_secs,
                    request_timeout_secs,
                    max_concurrent_requests,
                    shutdown_timeout_secs,
                    gc_interval_secs,
                    gc_batch_size,
                    gc_ttl_secs,
                },
                reconcile_on_start: !no_reconcile,
            })
            .await
        }
        Command::Token { command, database } => {
            let store = MetadataStore::open(&database).await?;
            let auth = Authenticator::new(store);
            match command {
                TokenCommand::Create {
                    tenant,
                    name,
                    scopes,
                    expires_in_days,
                } => {
                    let scopes = Scopes::parse(&scopes)?;
                    let expires_at = expires_in_days.map(|days| {
                        std::time::SystemTime::now()
                            .duration_since(std::time::UNIX_EPOCH)
                            .map(|d| d.as_secs() as i64 + days * 86_400)
                            .unwrap_or(0)
                    });
                    let (secret, token_id) =
                        auth.issue_token(&tenant, &name, scopes, expires_at).await?;
                    println!("token_id: {token_id}");
                    println!("token:     {secret}");
                    eprintln!(
                        "Store this token now; it is shown only once and never persisted in plaintext."
                    );
                    Ok(())
                }
                TokenCommand::Revoke { token_id } => {
                    if auth.revoke(&token_id).await? {
                        println!("revoked {token_id}");
                    } else {
                        println!("no active token with id {token_id}");
                    }
                    Ok(())
                }
            }
        }
        Command::Health => {
            println!("CrateJet CLI is installed; run `cratejet serve` to start the server.");
            Ok(())
        }
    }
}
