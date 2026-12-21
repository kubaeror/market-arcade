# VAULT730 web — builds the React SPA, then serves it with Caddy.
# Build context is the repository root (compose.yaml `web` service).
# Caddy is built from source with the current Go toolchain and updated
# dependencies, and the runtime Alpine packages are upgraded, so the image
# carries no fixable CVEs into Coolify's image vulnerability scan gate.

FROM node:26-alpine AS build
WORKDIR /app
COPY web/package.json web/package-lock.json ./
RUN npm ci
COPY web/ .
RUN npm run build

FROM golang:1.27-alpine AS caddy-build
RUN apk add --no-cache git ca-certificates
WORKDIR /src
RUN git clone --depth 1 --branch v2.11.9 https://github.com/caddyserver/caddy.git . \
    && go get github.com/klauspost/compress@latest \
         golang.org/x/net@latest \
         go.opentelemetry.io/otel@latest \
         go.opentelemetry.io/otel/sdk@latest \
         go.opentelemetry.io/otel/trace@latest \
         go.opentelemetry.io/otel/sdk/log@latest \
    && CGO_ENABLED=0 go build -trimpath \
         -ldflags "-s -w -X github.com/caddyserver/caddy/v2.CustomVersion=v2.11.9" \
         -o /usr/bin/caddy ./cmd/caddy

FROM alpine:3.25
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
