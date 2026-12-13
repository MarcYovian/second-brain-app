# syntax=docker/dockerfile:1

FROM node:22-slim AS node-runtime

# ---- Development target (cargo + node, source mounted by compose) ----
FROM rust:1.100-trixie AS dev

COPY --from=node-runtime /usr/local/bin /usr/local/bin
COPY --from=node-runtime /usr/local/lib/node_modules /usr/local/lib/node_modules

ARG ORT_VERSION=1.32.0

RUN apt-get update && apt-get install -y --no-install-recommends \
    ca-certificates curl git openssh-client pkg-config libssl-dev \
    && rm -rf /var/lib/apt/lists/* \
    && rustup component add rustfmt clippy \
    && curl -fsSL "https://github.com/microsoft/onnxruntime/releases/download/v${ORT_VERSION}/onnxruntime-linux-x64-${ORT_VERSION}.tgz" -o /tmp/onnxruntime.tgz \
    && tar -xzf /tmp/onnxruntime.tgz -C /tmp \
    && cp -a "/tmp/onnxruntime-linux-x64-${ORT_VERSION}/lib"/libonnxruntime*.so* /usr/local/lib/ \
    && rm -rf /tmp/onnxruntime.tgz "/tmp/onnxruntime-linux-x64-${ORT_VERSION}" \
    && ldconfig

ENV ORT_DYLIB_PATH=/usr/local/lib/libonnxruntime.so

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

COPY --from=dev /usr/local/lib/libonnxruntime*.so* /usr/local/lib/
RUN ldconfig

USER appuser

ENV SERVER_HOST=0.0.0.0 \
    SERVER_PORT=8000 \
    ORT_DYLIB_PATH=/usr/local/lib/libonnxruntime.so

EXPOSE 8000
CMD ["/app/second-brain-app"]
