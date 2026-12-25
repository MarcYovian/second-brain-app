# syntax=docker/dockerfile:1

FROM node:22-slim AS node-runtime

# ---- Development target (cargo + node, source mounted by compose) ----
FROM rust:1.100-trixie AS dev

COPY --from=node-runtime /usr/local/bin /usr/local/bin
COPY --from=node-runtime /usr/local/lib/node_modules /usr/local/lib/node_modules

ARG ORT_VERSION=1.32.0

RUN --mount=type=secret,id=extra_ca_cert,target=/run/secrets/extra_ca_cert,required=false \
    apt-get update && apt-get install -y --no-install-recommends \
    ca-certificates clang curl git lld openssh-client pkg-config libssl-dev \
    && if [ -s /run/secrets/extra_ca_cert ]; then \
        cp /run/secrets/extra_ca_cert /usr/local/share/ca-certificates/extra-host-ca.crt \
        && update-ca-certificates; \
    fi \
    && rm -rf /var/lib/apt/lists/* \
    && rustup component add rustfmt clippy \
    && curl -fsSL "https://github.com/microsoft/onnxruntime/releases/download/v${ORT_VERSION}/onnxruntime-linux-x64-${ORT_VERSION}.tgz" -o /tmp/onnxruntime.tgz \
    && tar -xzf /tmp/onnxruntime.tgz -C /tmp \
    && cp -a "/tmp/onnxruntime-linux-x64-${ORT_VERSION}/lib"/libonnxruntime*.so* /usr/local/lib/ \
    && rm -rf /tmp/onnxruntime.tgz "/tmp/onnxruntime-linux-x64-${ORT_VERSION}" \
    && ldconfig

ENV ORT_DYLIB_PATH=/usr/local/lib/libonnxruntime.so \
    NODE_EXTRA_CA_CERTS=/etc/ssl/certs/ca-certificates.crt \
    SSL_CERT_FILE=/etc/ssl/certs/ca-certificates.crt \
    CARGO_TARGET_X86_64_UNKNOWN_LINUX_GNU_LINKER=clang \
    CARGO_TARGET_X86_64_UNKNOWN_LINUX_GNU_RUSTFLAGS="-C link-arg=-fuse-ld=lld"

WORKDIR /app
EXPOSE 8000

# ---- Frontend production builder ----
FROM node:22-slim AS frontend-builder

WORKDIR /app
COPY package.json package-lock.json ./
RUN npm ci
COPY resources ./resources
COPY public ./public
COPY tsconfig.json vite.config.ts ./
RUN npm run build

# ---- Rust dependency caching via cargo-chef ----
FROM dev AS chef
RUN --mount=type=cache,target=/usr/local/cargo/registry \
    --mount=type=cache,target=/usr/local/cargo/git \
    cargo install cargo-chef --locked

FROM chef AS planner
COPY Cargo.toml Cargo.lock build.rs ./
COPY src ./src
RUN cargo chef prepare --recipe-path recipe.json

FROM chef AS cacher
ARG CARGO_BUILD_JOBS
COPY --from=planner /app/recipe.json recipe.json
RUN mkdir -p database/migrations database/schema
RUN --mount=type=cache,target=/usr/local/cargo/registry \
    --mount=type=cache,target=/usr/local/cargo/git \
    cargo chef cook --release ${CARGO_BUILD_JOBS:+--jobs "$CARGO_BUILD_JOBS"} --recipe-path recipe.json

# ---- Production Rust builder ----
FROM cacher AS builder
ARG CARGO_BUILD_JOBS
COPY Cargo.toml Cargo.lock build.rs ./
COPY src ./src
COPY database ./database
COPY resources/vault-template ./resources/vault-template
RUN --mount=type=cache,target=/usr/local/cargo/registry \
    --mount=type=cache,target=/usr/local/cargo/git \
    cargo build --release --bin second-brain-app ${CARGO_BUILD_JOBS:+--jobs "$CARGO_BUILD_JOBS"}

# ---- Production runtime ----
FROM debian:trixie-slim AS prod

# git is required at runtime: the app commits and syncs the vault repository.
RUN apt-get update && apt-get install -y --no-install-recommends \
    ca-certificates curl git openssh-client libssl3t64 \
    && rm -rf /var/lib/apt/lists/* \
    && useradd --uid 1000 --create-home --shell /bin/bash appuser

WORKDIR /app

COPY --from=builder --chown=appuser:appuser /app/target/release/second-brain-app /app/second-brain-app
COPY --from=frontend-builder --chown=appuser:appuser /app/public /app/public
COPY --chown=appuser:appuser resources /app/resources
RUN mkdir -p /app/storage/app /app/storage/logs /fastembed_cache \
    && chown -R appuser:appuser /app/storage /fastembed_cache

COPY --from=dev /usr/local/lib/libonnxruntime*.so* /usr/local/lib/
RUN ldconfig

USER appuser

ENV SERVER_HOST=0.0.0.0 \
    SERVER_PORT=8000 \
    ORT_DYLIB_PATH=/usr/local/lib/libonnxruntime.so

EXPOSE 8000
CMD ["/app/second-brain-app"]
