# AI usage notes

## Tools used

I used my **Cursor** as the primary coding partner for project scaffolding, API handler generation, refactoring passes, and test drafting.

## Key prompts

I used an iterative prompt chain where each prompt had a specific purpose and constraints.

### 1) Prompt for setting scope

> "Design a mini exchange backend in Rust with 2-3 services. Keep service boundaries realistic for trading systems: market data, portfolio/order execution, and optional audit events."

### 2) Prompt for business logic precision

> "Implement market orders only. BUY must fetch market price, validate cash, then deduct cash and add asset. SELL must validate asset quantity, then deduct asset and add cash. No matching engine, no order book."

### 3) Prompt for failure behavior

> "Treat market data as an external dependency. Add a trait-based abstraction for price lookup and return deterministic service errors for insufficient balance, insufficient assets, and market unavailability."

### 4) Prompt for designing test

> "Write tests for successful BUY/SELL, insufficient balance, market service failure, and portfolio state correctness after trades. Prefer fast unit tests over heavy integration setup."

### 5) Prompt for documentation

> "Write README with plain-text architecture diagrams and run instructions. Explain architecture decisions, not just commands. After generating README.md, double check to ensure everything perfectly matches the actual implementation in the codebase."

## Tasks delegated to AI

- Workspace and service scaffolding
- Endpoint skeleton generation
- DTO/model boilerplate
- Initial implementation of order execution and error responses
- Unit test skeletons and Docker packaging files
- First draft of project documentation

## What was accepted vs. modified

### Accepted with minor edits

- Service startup wiring and route setup
- Base structs for `Order`, `Portfolio`, and API payloads
- Basic test structure and Dockerfile templates

### Modified after review

- Reworked lock handling in `portfolio-service` to avoid awaiting network calls while holding write locks
- Tightened error mapping to better reflect API semantics (`400`, `404`, `503`)
- Improved environment-based service configuration for local and compose deployment

## Example of incorrect AI output and how it was handled

**Example 1:** One generated version emitted audit events with `await` while a portfolio write lock was still held. That pattern is risky in async Rust because it can increase lock contention, create hard-to-debug scheduling issues, and in some cases lead to non-`Send` future problems.

How it was handled: I corrected it by splitting the flow: firstly, perform validation and state updates while the lock is held, secondly, store rejection/execution details in local variables, then release the lock, and emit audit events asynchronously.

**Example 2:** The generated `docker-compose.yml` included a `version` field.

How it was handled: I removed the `version` key from `docker-compose.yml` to match current Compose spec behavior.
