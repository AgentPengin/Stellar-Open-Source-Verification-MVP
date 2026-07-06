FROM rust:1.78-bookworm AS builder

WORKDIR /app
COPY Cargo.toml ./
COPY crates ./crates
COPY migrations ./migrations

RUN cargo build --release -p stellar-rfs-api

FROM debian:bookworm-slim

RUN apt-get update \
    && apt-get install -y --no-install-recommends ca-certificates git docker.io \
    && rm -rf /var/lib/apt/lists/*

WORKDIR /app
COPY --from=builder /app/target/release/stellar-rfs-api /usr/local/bin/stellar-rfs-api
COPY migrations ./migrations

ENV STELLAR_RFS_BIND_ADDR=0.0.0.0:8080

EXPOSE 8080

CMD ["stellar-rfs-api"]
