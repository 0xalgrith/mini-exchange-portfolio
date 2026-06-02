FROM rust:1.89 AS builder
WORKDIR /app
COPY . .
RUN cargo build --release -p audit-service

FROM debian:bookworm-slim
WORKDIR /app
COPY --from=builder /app/target/release/audit-service /usr/local/bin/audit-service
EXPOSE 3003
CMD ["audit-service"]
