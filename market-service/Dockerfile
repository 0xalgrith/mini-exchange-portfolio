FROM rust:1.89 AS builder
WORKDIR /app
COPY . .
RUN cargo build --release -p market-service

FROM debian:bookworm-slim
WORKDIR /app
COPY --from=builder /app/target/release/market-service /usr/local/bin/market-service
EXPOSE 3001
CMD ["market-service"]
