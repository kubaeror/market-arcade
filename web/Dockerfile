# VAULT730 web — builds the React SPA, then serves it with Caddy.
# Build context is the repository root (compose.yaml `web` service).
# Caddy is built from source with the current Go toolchain and updated
# dependencies, and the runtime Alpine packages are upgraded, so the image
# carries no fixable CVEs into Coolify's image vulnerability scan gate.

FROM node:26-alpine@sha256:5f34ae846dc28d3666d2929d94301a3cf79ca946c36f467525ee869dfb171e33 AS build
WORKDIR /app
COPY web/package.json web/package-lock.json ./
RUN npm ci
COPY web/ .
RUN npm run build

FROM golang:1.27-alpine@sha256:8a75a689dd0c842764e6df05ff6d8a06fd2c2824f3668352f747bef28e6b39fa AS caddy-build
RUN apk add --no-cache git ca-certificates
WORKDIR /src
RUN git clone --depth 1 --branch v2.11.9 https://github.com/caddyserver/caddy.git . \
    && go get github.com/klauspost/compress@v1.21.0 \
         github.com/go-chi/chi/v5@v5.5.0 \
         golang.org/x/net@v0.65.0 \
         go.opentelemetry.io/otel@v1.48.0 \
         go.opentelemetry.io/otel/sdk@v1.48.0 \
         go.opentelemetry.io/otel/trace@v1.48.0 \
         go.opentelemetry.io/otel/sdk/log@v1.48.0 \
         go.opentelemetry.io/otel/exporters/otlp/otlplog/otlploggrpc@v0.24.0 \
         go.opentelemetry.io/otel/exporters/otlp/otlplog/otlploghttp@v0.24.0 \
         go.opentelemetry.io/otel/exporters/otlp/otlpmetric/otlpmetricgrpc@v1.48.0 \
         go.opentelemetry.io/otel/exporters/otlp/otlpmetric/otlpmetrichttp@v1.48.0 \
         go.opentelemetry.io/otel/exporters/otlp/otlptrace@v1.48.0 \
         go.opentelemetry.io/otel/exporters/otlp/otlptrace/otlptracegrpc@v1.48.0 \
         go.opentelemetry.io/otel/exporters/otlp/otlptrace/otlptracehttp@v1.48.0 \
    && CGO_ENABLED=0 go build -trimpath \
         -ldflags "-s -w -X github.com/caddyserver/caddy/v2.CustomVersion=v2.11.9" \
         -o /usr/bin/caddy ./cmd/caddy

FROM alpine:3.25@sha256:deacde40308b959536d03736c06b3d40e090189155a25fe244ec5c606cf9dc2e
RUN apk upgrade --no-cache \
    && apk add --no-cache ca-certificates \
    && rm -rf /var/cache/apk/*
COPY --from=caddy-build /usr/bin/caddy /usr/bin/caddy
COPY Caddyfile /etc/caddy/Caddyfile
COPY --from=build /app/dist /srv
ENV XDG_CONFIG_HOME=/config \
    XDG_DATA_HOME=/data
EXPOSE 80
CMD ["caddy", "run", "--config", "/etc/caddy/Caddyfile", "--adapter", "caddyfile"]
