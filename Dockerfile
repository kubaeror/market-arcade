# VAULT730 API — Rust multi-stage build (see compose.yaml `api` service).
# Pin `rust` to the same stable line the workspace targets (edition 2024).

FROM rust:1.100.0-slim@sha256:24516ae4487ab804e3db145c93f7240e58e225587ab9b7c62ea31a218727bf67 AS build
WORKDIR /build
RUN apt-get update \
    && apt-get install -y --no-install-recommends pkg-config binutils \
    && rm -rf /var/lib/apt/lists/*
COPY Cargo.toml Cargo.lock ./
COPY crates ./crates
# Build both binaries before copying data so data/catalog/content changes do
# not invalidate the release compilation layer.
RUN cargo build --release -p server -p importer \
    && strip target/release/vault730-server
# Copy data into the build stage so the importer validators can reject a
# corrupted catalog/content pack before it is baked into the runtime image.
COPY data ./data
RUN ./target/release/vault730-importer validate --data-dir data \
    && ./target/release/vault730-importer validate-content --data-dir data \
    && ./target/release/vault730-importer validate-games --data-dir data

FROM debian:trixie-slim@sha256:faa19aad47c2bab02ff384beff2e98af8a452d6a089015a639b502e123d48979 AS runtime
RUN apt-get update \
    && apt-get install -y --no-install-recommends ca-certificates curl \
    && rm -rf /var/lib/apt/lists/* \
    && useradd --system --uid 10001 --create-home --home-dir /app --shell /usr/sbin/nologin vault
COPY --from=build /build/target/release/vault730-server /usr/local/bin/vault730-server
COPY data /data
USER vault
WORKDIR /app
ENV PORT=8080 \
    DATA_DIR=/data
EXPOSE 8080
HEALTHCHECK --interval=15s --timeout=5s --start-period=10s --retries=5 \
    CMD curl -fsS http://127.0.0.1:8080/api/ready || exit 1
ENTRYPOINT ["/usr/local/bin/vault730-server"]
