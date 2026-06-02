use std::{net::SocketAddr, sync::Arc};

use axum::{
    Json, Router,
    extract::State,
    routing::{get, post},
};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use tokio::sync::RwLock;
use tracing::info;

#[derive(Clone)]
struct AppState {
    events: Arc<RwLock<Vec<AuditEvent>>>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct AuditEvent {
    event_type: String,
    entity_id: String,
    detail: String,
    timestamp: DateTime<Utc>,
}

#[tokio::main]
async fn main() {
    tracing_subscriber::fmt().with_env_filter("info").init();
    let state = AppState {
        events: Arc::new(RwLock::new(Vec::new())),
    };

    let app = Router::new()
        .route("/events", post(add_event).get(list_events))
        .route("/health", get(health))
        .with_state(state);

    let addr: SocketAddr = "0.0.0.0:3003".parse().expect("valid address");
    info!("audit-service listening on {addr}");
    let listener = tokio::net::TcpListener::bind(addr)
        .await
        .expect("bind listener");
    axum::serve(listener, app).await.expect("run server");
}

async fn add_event(
    State(state): State<AppState>,
    Json(event): Json<AuditEvent>,
) -> Json<AuditEvent> {
    let mut events = state.events.write().await;
    events.push(event.clone());
    Json(event)
}

async fn list_events(State(state): State<AppState>) -> Json<Vec<AuditEvent>> {
    let events = state.events.read().await;
    Json(events.clone())
}

async fn health() -> Json<serde_json::Value> {
    Json(serde_json::json!({ "status": "ok" }))
}
