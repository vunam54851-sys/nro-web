FROM node:24-bookworm-slim AS frontend-check
WORKDIR /frontend
COPY frontend ./
RUN node --check app.mjs && node --test model.test.mjs app.test.mjs

FROM rust:1.100-bookworm AS builder
RUN apt-get update && apt-get install -y --no-install-recommends pkg-config libssl-dev && rm -rf /var/lib/apt/lists/*
WORKDIR /src
COPY Cargo.toml Cargo.lock ./
COPY crates ./crates
COPY backend ./backend
COPY --from=frontend-check /frontend ./frontend
RUN cargo test --locked --workspace && cargo build --locked --release -p nro-web

FROM debian:bookworm-slim
RUN apt-get update && apt-get install -y --no-install-recommends ca-certificates libssl3 && rm -rf /var/lib/apt/lists/* \
    && useradd --uid 10001 --create-home nro && mkdir -p /app/data /app/secrets && chown -R nro:nro /app
WORKDIR /app
COPY --from=builder /src/target/release/nro-web /usr/local/bin/nro-web
ENV PORT=8080 NRO_DATA_DIR=/app/data NRO_KEY_FILE=/app/data/vault.key
USER nro
EXPOSE 8080
HEALTHCHECK --interval=30s --timeout=5s --start-period=10s CMD ["nro-web", "healthcheck"]
ENTRYPOINT ["nro-web"]
