use std::{collections::HashMap, net::SocketAddr, sync::Arc};

use portfolio_service::{AppState, HttpPriceProvider, build_router};
use tokio::sync::RwLock;
use tracing::info;

#[tokio::main]
async fn main() {
    tracing_subscriber::fmt().with_env_filter("info").init();

    let market_url = std::env::var("MARKET_SERVICE_URL")
        .unwrap_or_else(|_| "http://market-service:3001".to_string());
    let audit_url = std::env::var("AUDIT_SERVICE_URL").ok();

    let state = AppState {
        portfolios: Arc::new(RwLock::new(HashMap::new())),
        orders: Arc::new(RwLock::new(HashMap::new())),
        price_provider: Arc::new(HttpPriceProvider::new(market_url)),
        audit_url,
    };

    let app = build_router(state);
    let addr: SocketAddr = "0.0.0.0:3002".parse().expect("valid address");
    info!("portfolio-service listening on {addr}");
    let listener = tokio::net::TcpListener::bind(addr)
        .await
        .expect("bind listener");
    axum::serve(listener, app).await.expect("run server");
}
