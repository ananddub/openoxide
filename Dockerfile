# syntax=docker/dockerfile:1
# Production image: panel + queue worker + scheduler + Reverb in one container.
#   docker build -t openoxide .
FROM node:24-trixie-slim AS web
WORKDIR /app
COPY package.json package-lock.json ./
RUN npm ci
COPY tsconfig*.json vite.config.ts ./
COPY resources ./resources
COPY public ./public
RUN npm run build

FROM rust:1.99-trixie AS build
ARG CARGO_BUILD_JOBS=4
ENV CARGO_BUILD_JOBS=${CARGO_BUILD_JOBS}
RUN apt-get update \
    && apt-get install -y --no-install-recommends clang musl-tools pkg-config cmake \
    && rm -rf /var/lib/apt/lists/* \
    && rustup target add x86_64-unknown-linux-musl wasm32-unknown-unknown
WORKDIR /app
COPY . .
COPY --from=web /app/public ./public
RUN --mount=type=cache,target=/usr/local/cargo/registry \
    --mount=type=cache,target=/usr/local/cargo/git \
    --mount=type=cache,target=/app/target \
    cargo build --release --locked \
    && cp target/release/openoxide-laravel /openoxide-laravel \
    && scripts/build-host.sh x86_64 \
    && cp -r storage/app/agent /agent-staged

FROM debian:trixie-slim
RUN apt-get update \
    && apt-get install -y --no-install-recommends ca-certificates curl git openssh-client sqlite3 docker-cli \
    && rm -rf /var/lib/apt/lists/*
WORKDIR /app
COPY --from=build /openoxide-laravel /usr/local/bin/openoxide-laravel
COPY --from=build /agent-staged /opt/openoxide/agent
COPY --from=web /app/public ./public
COPY resources ./resources
COPY database ./database
COPY --chmod=755 docker/prod/entrypoint.sh /usr/local/bin/openoxide-entrypoint

# Few runtime threads and DB connections, and eager allocator purging, keep the single process small; raise them for heavy traffic.
ENV TOKIO_WORKER_THREADS=2 \
    DB_MAX_CONNECTIONS=4 \
    MIMALLOC_PURGE_DELAY=0 \
    APP_ENV=production \
    APP_DEBUG=false \
    SERVER_HOST=0.0.0.0 \
    SERVER_PORT=8000 \
    DB_CONNECTION=sqlite \
    DATABASE_URL=sqlite:///app/storage/database.sqlite

VOLUME ["/app/storage"]
# 8000 panel (also proxies Reverb websockets from the loopback-only 8080), 8001 browser terminal, 7443 host tunnel.
EXPOSE 8000 8001 7443
HEALTHCHECK --interval=15s --timeout=5s --start-period=60s --retries=5 \
    CMD curl -fsS http://127.0.0.1:8000/up || exit 1
ENTRYPOINT ["openoxide-entrypoint"]
