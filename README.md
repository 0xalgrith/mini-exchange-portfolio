# Mini Exchange Portfolio System

This project implements a simplified trading backend using Rust and an event-oriented microservice style:

- `market-service` (port `3001`): symbol and price APIs
- `portfolio-service` (port `3002`): portfolio and order APIs with market-order execution logic
- `audit-service` (port `3003`, optional): receives and stores order lifecycle events

## Architecture

### System context diagram

```text
                               HTTP
┌────────────────────┐   ─────────────────►   ┌──────────────────────────────┐
│   Client / Trader  │                        │   portfolio-service :3002    │
└─────────┬──────────┘                        │  - GET /portfolio/{userId}   │
          │                                   │  - POST /orders              │
          │ HTTP                              │  - GET /orders/{orderId}     │
          ├──────────────────────────────────►│                              │
          │                                   │  In-memory runtime state:     │
          │                                   │  - portfolios map             │
          │                                   │  - orders map                 │
          │                                   └───────────┬──────────┬───────┘
          │                                               │          │
          │                                               │          │ best-effort
          │                    GET /prices/{symbol}       │          │ POST /events
          │                                               ▼          ▼
          │                                   ┌────────────────┐  ┌────────────────┐
          ├──────────────────────────────────►│ market-service │  │ audit-service  │
          │ HTTP                              │     :3001      │  │     :3003      │
          │                                   │ - /symbols     │  │ - POST /events │
          └──────────────────────────────────►│ - /prices      │  │ - GET /events  │
                                              │ - /prices/{s}  │  │ - GET /health  │
                                              └────────────────┘  └────────────────┘
```

### Request flow (POST `/orders`)

```text
Client                   portfolio-service                 market-service              audit-service
  |                             |                                |                           |
  | POST /orders                |                                |                           |
  |---------------------------->|                                |                           |
  |                             | ORDER_CREATED (best-effort)    |                           |
  |                             |----------------------------------------------------------->|
  |                             | GET /prices/{symbol}           |                           |
  |                             |------------------------------->|                           |
  |                             |                                |                           |
  |                             |<-------------------------------| price OR error            |
  |                             |                                |                           |
  |  if market failure          |                                |                           |
  |<----------------------------| 503 Service Unavailable        |                           |
  |                             | ORDER_REJECTED (market)        |                           |
  |                             |----------------------------------------------------------->|
  |                             |                                |                           |
  |  if BUY cash insufficient   |                                |                           |
  |<----------------------------| 400 Bad Request                |                           |
  |                             | ORDER_REJECTED (balance)       |                           |
  |                             |----------------------------------------------------------->|
  |                             |                                |                           |
  |  if SELL asset insufficient |                                |                           |
  |<----------------------------| 400 Bad Request                |                           |
  |                             | ORDER_REJECTED (asset)         |                           |
  |                             |----------------------------------------------------------->|
  |                             |                                |                           |
  |  if executable              | mutate portfolio + store order |                           |
  |<----------------------------| 200 OK + order payload         |                           |
  |                             | ORDER_EXECUTED (best-effort)   |                           |
  |                             |----------------------------------------------------------->|
```

### Services and responsibilities

1. **`market-service`**
   - Endpoints: `GET /symbols`, `GET /prices`, `GET /prices/{symbol}`
   - Holds mocked base prices and returns quotes with small random drift.
   - Purpose: isolate market data concerns from order execution.

2. **`portfolio-service`**
   - Endpoints: `GET /portfolio/{userId}`, `POST /orders`, `GET /orders/{orderId}`
   - Owns order execution logic and in-memory state for:
     - user portfolio (`cash`, `assets`)
     - executed orders
   - Uses a `PriceProvider` abstraction:
     - `HttpPriceProvider` in runtime for service-to-service HTTP calls
     - mock provider in tests for deterministic failure/success scenarios
   - Error mapping:
     - `400`: invalid quantity, insufficient balance, insufficient asset
     - `404`: order not found
     - `503`: market dependency unavailable

3. **`audit-service`** (optional, implemented)
   - Endpoints: `POST /events`, `GET /events`, `GET /health`
   - Stores order lifecycle events in-memory:
     - `ORDER_CREATED`
     - `ORDER_EXECUTED`
     - `ORDER_REJECTED`
   - Called in best-effort mode to avoid blocking trade execution.

### Design choices matched to current code

- **Clear service boundaries**: market data, order/wallet logic, and audit trail are separated into independent binaries.
- **Async concurrency model**: all services use `axum` + `tokio`; state is protected with `Arc<RwLock<...>>`.
- **Lock-safe execution path**: portfolio mutation is done under lock; network side effects (audit calls) happen after lock release.
- **Dependency inversion for testability**: `PriceProvider` trait decouples domain logic from HTTP integration.
- **Event-driven behavior**: order lifecycle emits events but does not hard-fail on audit-service issues.

## Setup

### Prerequisites

- Rust stable toolchain
- Docker + Docker compose

### Docker compose run

```bash
docker compose up --build -d
```

### Or local run (without Docker)

From project root:

```bash
cargo run -p market-service
```

```bash
cargo run -p audit-service
```

```bash
MARKET_SERVICE_URL=http://127.0.0.1:3001 AUDIT_SERVICE_URL=http://127.0.0.1:3003 cargo run -p portfolio-service
```

## API examples

### Get symbols

```bash
curl http://127.0.0.1:3001/symbols
```

### Create BUY order

```bash
curl -X POST http://127.0.0.1:3002/orders \
  -H "Content-Type: application/json" \
  -d '{"user_id":"user-1","symbol":"BTCUSD","side":"BUY","quantity":0.5}'
```

### Create SELL order

```bash
curl -X POST http://127.0.0.1:3002/orders \
  -H "Content-Type: application/json" \
  -d '{"user_id":"user-1","symbol":"BTCUSD","side":"SELL","quantity":0.1}'
```

### Fetch portfolio

```bash
curl http://127.0.0.1:3002/portfolio/user-1
```

### Fetch audit events

```bash
curl http://127.0.0.1:3003/events
```

## Testing

Run all tests:

```bash
cargo test
```

Covered scenarios:

- Successful `BUY`
- Successful `SELL`
- Insufficient balance rejection
- Market service failure handling
- Correct portfolio state updates after trades
