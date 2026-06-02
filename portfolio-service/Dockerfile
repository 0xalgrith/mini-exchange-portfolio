FROM rust:1.89 AS builder
WORKDIR /app
COPY . .
RUN cargo build --release -p portfolio-service

FROM debian:bookworm-slim
WORKDIR /app
COPY --from=builder /app/target/release/portfolio-service /usr/local/bin/portfolio-service
EXPOSE 3002
CMD ["portfolio-service"]
