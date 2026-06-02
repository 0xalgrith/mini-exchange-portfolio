use std::{collections::HashMap, sync::Arc};

use async_trait::async_trait;
use axum::{
    Json, Router,
    extract::{Path, State},
    http::StatusCode,
    response::IntoResponse,
    routing::{get, post},
};
use chrono::{DateTime, Utc};
use reqwest::Client;
use serde::{Deserialize, Serialize};
use thiserror::Error;
use tokio::sync::RwLock;
use uuid::Uuid;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "UPPERCASE")]
pub enum OrderSide {
    Buy,
    Sell,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CreateOrderRequest {
    pub user_id: String,
    pub symbol: String,
    pub side: OrderSide,
    pub quantity: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Order {
    pub order_id: Uuid,
    pub user_id: String,
    pub symbol: String,
    pub side: OrderSide,
    pub quantity: f64,
    pub price: f64,
    pub total: f64,
    pub status: String,
    pub reason: Option<String>,
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Portfolio {
    pub user_id: String,
    pub cash: f64,
    pub assets: HashMap<String, f64>,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct PriceResponse {
    pub symbol: String,
    pub price: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AuditEvent {
    pub event_type: String,
    pub entity_id: String,
    pub detail: String,
    pub timestamp: DateTime<Utc>,
}

#[async_trait]
pub trait PriceProvider: Send + Sync {
    async fn get_price(&self, symbol: &str) -> Result<f64, ServiceError>;
}

#[derive(Clone)]
pub struct HttpPriceProvider {
    client: Client,
    base_url: String,
}

impl HttpPriceProvider {
    pub fn new(base_url: String) -> Self {
        Self {
            client: Client::new(),
            base_url,
        }
    }
}

#[async_trait]
impl PriceProvider for HttpPriceProvider {
    async fn get_price(&self, symbol: &str) -> Result<f64, ServiceError> {
        let url = format!("{}/prices/{}", self.base_url, symbol);
        let response = self
            .client
            .get(url)
            .timeout(std::time::Duration::from_secs(2))
            .send()
            .await
            .map_err(|_| ServiceError::MarketUnavailable)?;

        if !response.status().is_success() {
            return Err(ServiceError::MarketUnavailable);
        }

        let quote = response
            .json::<PriceResponse>()
            .await
            .map_err(|_| ServiceError::MarketUnavailable)?;
        Ok(quote.price)
    }
}

#[derive(Clone)]
pub struct AppState {
    pub portfolios: Arc<RwLock<HashMap<String, Portfolio>>>,
    pub orders: Arc<RwLock<HashMap<Uuid, Order>>>,
    pub price_provider: Arc<dyn PriceProvider>,
    pub audit_url: Option<String>,
}

#[derive(Debug, Error, Clone)]
pub enum ServiceError {
    #[error("market service unavailable")]
    MarketUnavailable,
    #[error("insufficient balance")]
    InsufficientBalance,
    #[error("insufficient asset quantity")]
    InsufficientAsset,
    #[error("invalid quantity")]
    InvalidQuantity,
    #[error("order not found")]
    OrderNotFound,
}

impl IntoResponse for ServiceError {
    fn into_response(self) -> axum::response::Response {
        let status = match self {
            ServiceError::MarketUnavailable => StatusCode::SERVICE_UNAVAILABLE,
            ServiceError::InsufficientBalance
            | ServiceError::InsufficientAsset
            | ServiceError::InvalidQuantity => StatusCode::BAD_REQUEST,
            ServiceError::OrderNotFound => StatusCode::NOT_FOUND,
        };

        let body = Json(serde_json::json!({ "error": self.to_string() }));
        (status, body).into_response()
    }
}

pub fn build_router(state: AppState) -> Router {
    Router::new()
        .route("/portfolio/{user_id}", get(get_portfolio))
        .route("/orders", post(create_order))
        .route("/orders/{order_id}", get(get_order))
        .with_state(state)
}

pub async fn get_portfolio(
    Path(user_id): Path<String>,
    State(state): State<AppState>,
) -> Result<Json<Portfolio>, ServiceError> {
    let mut portfolios = state.portfolios.write().await;
    let portfolio = portfolios
        .entry(user_id.clone())
        .or_insert_with(|| default_portfolio(user_id))
        .clone();
    Ok(Json(portfolio))
}

pub async fn get_order(
    Path(order_id): Path<Uuid>,
    State(state): State<AppState>,
) -> Result<Json<Order>, ServiceError> {
    let orders = state.orders.read().await;
    let order = orders
        .get(&order_id)
        .cloned()
        .ok_or(ServiceError::OrderNotFound)?;
    Ok(Json(order))
}

pub async fn create_order(
    State(state): State<AppState>,
    Json(request): Json<CreateOrderRequest>,
) -> Result<Json<Order>, ServiceError> {
    let order = execute_order(&state, request).await?;
    Ok(Json(order))
}

pub async fn execute_order(
    state: &AppState,
    request: CreateOrderRequest,
) -> Result<Order, ServiceError> {
    if request.quantity <= 0.0 {
        return Err(ServiceError::InvalidQuantity);
    }

    emit_audit_event(
        state,
        AuditEvent {
            event_type: "ORDER_CREATED".to_string(),
            entity_id: "pending".to_string(),
            detail: format!(
                "user={} side={:?} symbol={} qty={}",
                request.user_id, request.side, request.symbol, request.quantity
            ),
            timestamp: Utc::now(),
        },
    )
    .await;

    let price = match state.price_provider.get_price(&request.symbol).await {
        Ok(price) => price,
        Err(error) => {
            emit_audit_event(
                state,
                AuditEvent {
                    event_type: "ORDER_REJECTED".to_string(),
                    entity_id: "pending".to_string(),
                    detail: format!("market fetch failed for symbol={}", request.symbol),
                    timestamp: Utc::now(),
                },
            )
            .await;
            return Err(error);
        }
    };

    let total = round_money(price * request.quantity);
    let order_id = Uuid::new_v4();
    let created_at = Utc::now();

    let mut rejection_event: Option<AuditEvent> = None;
    {
        let mut portfolios = state.portfolios.write().await;
        let portfolio = portfolios
            .entry(request.user_id.clone())
            .or_insert_with(|| default_portfolio(request.user_id.clone()));

        match request.side {
            OrderSide::Buy => {
                if portfolio.cash < total {
                    rejection_event = Some(AuditEvent {
                        event_type: "ORDER_REJECTED".to_string(),
                        entity_id: order_id.to_string(),
                        detail: format!(
                            "insufficient balance user={} required={} cash={}",
                            request.user_id, total, portfolio.cash
                        ),
                        timestamp: Utc::now(),
                    });
                } else {
                    portfolio.cash = round_money(portfolio.cash - total);
                    *portfolio
                        .assets
                        .entry(request.symbol.clone())
                        .or_insert(0.0) += request.quantity;
                }
            }
            OrderSide::Sell => {
                let current_qty = *portfolio.assets.get(&request.symbol).unwrap_or(&0.0);
                if current_qty < request.quantity {
                    rejection_event = Some(AuditEvent {
                        event_type: "ORDER_REJECTED".to_string(),
                        entity_id: order_id.to_string(),
                        detail: format!(
                            "insufficient asset user={} symbol={} requested={} current={}",
                            request.user_id, request.symbol, request.quantity, current_qty
                        ),
                        timestamp: Utc::now(),
                    });
                } else {
                    portfolio
                        .assets
                        .insert(request.symbol.clone(), current_qty - request.quantity);
                    portfolio.cash = round_money(portfolio.cash + total);
                }
            }
        }
    }

    if let Some(event) = rejection_event {
        let err = if matches!(request.side, OrderSide::Buy) {
            ServiceError::InsufficientBalance
        } else {
            ServiceError::InsufficientAsset
        };
        emit_audit_event(state, event).await;
        return Err(err);
    }

    let order = Order {
        order_id,
        user_id: request.user_id.clone(),
        symbol: request.symbol,
        side: request.side,
        quantity: request.quantity,
        price,
        total,
        status: "EXECUTED".to_string(),
        reason: None,
        created_at,
    };

    let mut orders = state.orders.write().await;
    orders.insert(order.order_id, order.clone());
    drop(orders);

    emit_audit_event(
        state,
        AuditEvent {
            event_type: "ORDER_EXECUTED".to_string(),
            entity_id: order.order_id.to_string(),
            detail: format!(
                "user={} side={:?} symbol={} qty={} total={}",
                order.user_id, order.side, order.symbol, order.quantity, order.total
            ),
            timestamp: Utc::now(),
        },
    )
    .await;

    Ok(order)
}

async fn emit_audit_event(state: &AppState, event: AuditEvent) {
    let Some(url) = &state.audit_url else {
        return;
    };
    let endpoint = format!("{}/events", url);
    let _ = Client::new().post(endpoint).json(&event).send().await;
}

fn default_portfolio(user_id: String) -> Portfolio {
    Portfolio {
        user_id,
        cash: 100_000.0,
        assets: HashMap::new(),
    }
}

fn round_money(value: f64) -> f64 {
    (value * 100.0).round() / 100.0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Clone)]
    struct MockPriceProvider {
        value: Result<f64, ServiceError>,
    }

    #[async_trait]
    impl PriceProvider for MockPriceProvider {
        async fn get_price(&self, _symbol: &str) -> Result<f64, ServiceError> {
            self.value.clone()
        }
    }

    fn test_state(value: Result<f64, ServiceError>) -> AppState {
        AppState {
            portfolios: Arc::new(RwLock::new(HashMap::new())),
            orders: Arc::new(RwLock::new(HashMap::new())),
            price_provider: Arc::new(MockPriceProvider { value }),
            audit_url: None,
        }
    }

    #[tokio::test]
    async fn buy_order_updates_portfolio() {
        let state = test_state(Ok(100.0));
        let request = CreateOrderRequest {
            user_id: "u1".to_string(),
            symbol: "BTCUSD".to_string(),
            side: OrderSide::Buy,
            quantity: 10.0,
        };
        execute_order(&state, request).await.expect("buy succeeds");
        let portfolio = state
            .portfolios
            .read()
            .await
            .get("u1")
            .cloned()
            .expect("portfolio exists");

        assert_eq!(portfolio.cash, 99_000.0);
        assert_eq!(portfolio.assets.get("BTCUSD"), Some(&10.0));
    }

    #[tokio::test]
    async fn sell_order_updates_portfolio() {
        let state = test_state(Ok(100.0));
        {
            let mut portfolios = state.portfolios.write().await;
            portfolios.insert(
                "u1".to_string(),
                Portfolio {
                    user_id: "u1".to_string(),
                    cash: 50_000.0,
                    assets: HashMap::from([("BTCUSD".to_string(), 3.0)]),
                },
            );
        }

        let request = CreateOrderRequest {
            user_id: "u1".to_string(),
            symbol: "BTCUSD".to_string(),
            side: OrderSide::Sell,
            quantity: 2.0,
        };
        execute_order(&state, request).await.expect("sell succeeds");
        let portfolio = state
            .portfolios
            .read()
            .await
            .get("u1")
            .cloned()
            .expect("portfolio exists");

        assert_eq!(portfolio.cash, 50_200.0);
        assert_eq!(portfolio.assets.get("BTCUSD"), Some(&1.0));
    }

    #[tokio::test]
    async fn buy_rejects_when_balance_is_insufficient() {
        let state = test_state(Ok(200_000.0));
        let request = CreateOrderRequest {
            user_id: "u1".to_string(),
            symbol: "BTCUSD".to_string(),
            side: OrderSide::Buy,
            quantity: 1.0,
        };
        let result = execute_order(&state, request).await;
        assert!(matches!(result, Err(ServiceError::InsufficientBalance)));
    }

    #[tokio::test]
    async fn returns_market_failure_if_price_lookup_fails() {
        let state = test_state(Err(ServiceError::MarketUnavailable));
        let request = CreateOrderRequest {
            user_id: "u1".to_string(),
            symbol: "BTCUSD".to_string(),
            side: OrderSide::Buy,
            quantity: 1.0,
        };
        let result = execute_order(&state, request).await;
        assert!(matches!(result, Err(ServiceError::MarketUnavailable)));
    }
}
