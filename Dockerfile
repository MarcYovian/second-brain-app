# syntax=docker/dockerfile:1

FROM node:22-slim AS node-runtime

# ---- Development target (cargo + node, source mounted by compose) ----
FROM rust:1.100-trixie AS dev

COPY --from=node-runtime /usr/local/bin /usr/local/bin
COPY --from=node-runtime /usr/local/lib/node_modules /usr/local/lib/node_modules

RUN apt-get update && apt-get install -y --no-install-recommends \
    ca-certificates curl git openssh-client pkg-config libssl-dev \
    && rm -rf /var/lib/apt/lists/* \
    && rustup component add rustfmt clippy

WORKDIR /app
EXPOSE 8000

# ---- Production builder ----
FROM dev AS builder

COPY package.json package-lock.json ./
RUN npm ci

COPY . .
ENV CARGO_BUILD_JOBS=2
RUN npm run build && cargo build --release

# ---- Production runtime ----
FROM debian:trixie-slim AS prod

# git is required at runtime: the app commits and syncs the vault repository.
RUN apt-get update && apt-get install -y --no-install-recommends \
    ca-certificates curl git openssh-client libssl3t64 \
    && rm -rf /var/lib/apt/lists/* \
    && useradd --uid 1000 --create-home --shell /bin/bash appuser

WORKDIR /app

COPY --from=builder --chown=appuser:appuser /app/target/release/second-brain-app /app/second-brain-app
COPY --from=builder --chown=appuser:appuser /app/public /app/public
COPY --from=builder --chown=appuser:appuser /app/resources /app/resources
RUN mkdir -p /app/storage/app /app/storage/logs /fastembed_cache \
    && chown -R appuser:appuser /app/storage /fastembed_cache

USER appuser

ENV SERVER_HOST=0.0.0.0 \
    SERVER_PORT=8000

EXPOSE 8000
CMD ["/app/second-brain-app"]
