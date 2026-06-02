use std::{collections::HashMap, net::SocketAddr, sync::Arc};

use axum::{
    Json, Router,
    extract::{Path, State},
    http::StatusCode,
    response::IntoResponse,
    routing::get,
};
use rand::Rng;
use serde::{Deserialize, Serialize};
use tokio::sync::RwLock;
use tracing::info;

#[derive(Clone)]
struct AppState {
    symbols: Arc<Vec<String>>,
    base_prices: Arc<RwLock<HashMap<String, f64>>>,
}

#[derive(Serialize, Deserialize)]
struct PriceQuote {
    symbol: String,
    price: f64,
}

#[tokio::main]
async fn main() {
    tracing_subscriber::fmt().with_env_filter("info").init();

    let initial_prices = HashMap::from([
        ("BTCUSD".to_string(), 68000.0),
        ("ETHUSD".to_string(), 3600.0),
        ("SOLUSD".to_string(), 170.0),
    ]);
    let symbols = initial_prices.keys().cloned().collect::<Vec<_>>();

    let state = AppState {
        symbols: Arc::new(symbols),
        base_prices: Arc::new(RwLock::new(initial_prices)),
    };

    let app = Router::new()
        .route("/symbols", get(get_symbols))
        .route("/prices", get(get_prices))
        .route("/prices/{symbol}", get(get_price))
        .with_state(state);

    let addr: SocketAddr = "0.0.0.0:3001".parse().expect("valid address");
    info!("market-service listening on {addr}");
    let listener = tokio::net::TcpListener::bind(addr)
        .await
        .expect("bind listener");
    axum::serve(listener, app).await.expect("run server");
}

async fn get_symbols(State(state): State<AppState>) -> Json<Vec<String>> {
    Json(state.symbols.as_ref().clone())
}

async fn get_prices(State(state): State<AppState>) -> Json<Vec<PriceQuote>> {
    let prices = state.base_prices.read().await;
    let mut rng = rand::thread_rng();
    let quotes = prices
        .iter()
        .map(|(symbol, price)| {
            let drift = rng.gen_range(-0.0025..0.0025);
            PriceQuote {
                symbol: symbol.clone(),
                price: round_price(price * (1.0 + drift)),
            }
        })
        .collect::<Vec<_>>();
    Json(quotes)
}

async fn get_price(Path(symbol): Path<String>, State(state): State<AppState>) -> impl IntoResponse {
    let prices = state.base_prices.read().await;
    if let Some(price) = prices.get(&symbol) {
        let mut rng = rand::thread_rng();
        let drift = rng.gen_range(-0.0025..0.0025);
        let quote = PriceQuote {
            symbol,
            price: round_price(price * (1.0 + drift)),
        };
        (StatusCode::OK, Json(quote)).into_response()
    } else {
        (
            StatusCode::NOT_FOUND,
            Json(serde_json::json!({ "error": "symbol not found" })),
        )
            .into_response()
    }
}

fn round_price(price: f64) -> f64 {
    (price * 100.0).round() / 100.0
}
