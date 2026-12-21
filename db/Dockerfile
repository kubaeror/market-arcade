# VAULT730 database — PostgreSQL 18 with a freshly built gosu and patched
# Alpine packages (see compose.yaml / compose.coolify.yaml `db` service).
# The base postgres:18-alpine image bundles gosu built with an old Go toolchain
# and ships outdated Alpine packages, which trips Coolify's image vulnerability
# scan gate; rebuild gosu with the current Go and upgrade the base packages.

FROM golang:1.26-alpine AS gosu-build
RUN CGO_ENABLED=0 go install github.com/tianon/gosu@v0.0.0-20261201073459-ac5dd1d74ca5

FROM postgres:18-alpine AS runtime
COPY --from=gosu-build /go/bin/gosu /usr/local/bin/gosu
# Keep the base image's entrypoint, cmd, data dir (/var/lib/postgresql) and
# environment; only patch packages and replace gosu in place.
RUN apk upgrade --no-cache \
    && rm -rf /var/cache/apk/* \
    && chown root:root /usr/local/bin/gosu \
    && chmod 0755 /usr/local/bin/gosu
