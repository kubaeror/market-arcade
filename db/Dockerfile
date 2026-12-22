# VAULT730 database — PostgreSQL 18 with a freshly built gosu and patched
# Alpine packages (see compose.yaml / compose.coolify.yaml `db` service).
# The base postgres:18-alpine image bundles gosu built with an old Go toolchain
# and ships outdated Alpine packages, which trips Coolify's image vulnerability
# scan gate; rebuild gosu with the current Go and upgrade the base packages.

FROM golang:1.27-alpine@sha256:8a75a689dd0c842764e6df05ff6d8a06fd2c2824f3668352f747bef28e6b39fa AS gosu-build
RUN CGO_ENABLED=0 go install github.com/tianon/gosu@v0.0.0-20261201073459-ac5dd1d74ca5

FROM postgres:18-alpine@sha256:8b91ad9fee480dd9c050dd82285299bd6922db2a7cf19afb00fdb936ec561ce5 AS runtime
COPY --from=gosu-build /go/bin/gosu /usr/local/bin/gosu
# Keep the base image's entrypoint, cmd, data dir (/var/lib/postgresql) and
# environment; only patch packages and replace gosu in place.
RUN apk upgrade --no-cache \
    && rm -rf /var/cache/apk/* \
    && chown root:root /usr/local/bin/gosu \
    && chmod 0755 /usr/local/bin/gosu
