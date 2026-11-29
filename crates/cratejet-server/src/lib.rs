//! HTTP application assembly. Cache endpoints are intentionally not exposed until
//! authentication, metadata transactions, and streaming storage are implemented.

use axum::{routing::get, Json, Router};
use serde_json::json;
use std::net::SocketAddr;
use tokio::net::TcpListener;

pub fn router() -> Router {
    Router::new()
        .route("/health/live", get(live))
        .route("/health/ready", get(ready))
}

async fn live() -> Json<serde_json::Value> {
    Json(json!({ "status": "live", "service": "cratejet" }))
}

async fn ready() -> Json<serde_json::Value> {
    // TODO(CJ-SRV-001): check database and storage dependencies before reporting ready.
    Json(json!({ "status": "ready", "service": "cratejet", "dependencies": "not-yet-wired" }))
}

pub async fn serve(address: SocketAddr) -> anyhow::Result<()> {
    let listener = TcpListener::bind(address).await?;
    tracing::info!(%address, "CrateJet server listening");
    axum::serve(listener, router()).await?;
    Ok(())
}
