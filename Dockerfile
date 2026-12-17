# syntax=docker/dockerfile:1
# Production image: panel + queue worker + scheduler + Reverb in one container.
#   docker build -t openoxide .
FROM node:24-trixie-slim AS web
WORKDIR /app
COPY package.json package-lock.json ./
RUN --mount=type=cache,target=/root/.npm npm ci --prefer-offline
COPY tsconfig*.json vite.config.ts ./
COPY resources ./resources
COPY public ./public
RUN npm run build

FROM rust:1.99-trixie AS build
ARG CARGO_BUILD_JOBS=4
ENV CARGO_BUILD_JOBS=${CARGO_BUILD_JOBS}
# The release tag the panel reports; unset builds report the crate version.
ARG OPENOXIDE_VERSION=
ENV OPENOXIDE_VERSION=${OPENOXIDE_VERSION}
RUN apt-get update \
    && apt-get install -y --no-install-recommends clang musl-tools pkg-config cmake \
    && rm -rf /var/lib/apt/lists/* \
    && rustup target add x86_64-unknown-linux-musl wasm32-unknown-unknown
WORKDIR /app
COPY . .
COPY --from=web /app/public ./public
# .cargo/config.toml sets build-dir under $CARGO_HOME/build, so that path needs its own cache mount.
RUN --mount=type=cache,target=/usr/local/cargo/registry \
    --mount=type=cache,target=/usr/local/cargo/git \
    --mount=type=cache,target=/usr/local/cargo/build \
    --mount=type=cache,target=/app/target \
    CC_x86_64_unknown_linux_musl=musl-gcc cargo build --release --locked --target x86_64-unknown-linux-musl \
    && cp target/x86_64-unknown-linux-musl/release/openoxide-laravel /openoxide-laravel \
    && scripts/build-host.sh x86_64 \
    && cp -r storage/app/agent /agent-staged

# The panel is a static musl binary, but the local-host executor shells out to sh, git, ssh, ssh-agent/ssh-add, tar and docker,
# so the runtime is Alpine rather than `scratch`.
FROM alpine:3.22
# curl and the Compose plugin serve the health check and the dashboard updater; rclone uploads panel backups.
RUN apk add --no-cache ca-certificates curl tzdata git openssh-client-default tar rclone docker-cli docker-cli-compose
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
# 8000 panel (also proxies Reverb and terminal websockets from the loopback-only 8080/8001), 7443 host tunnel.
EXPOSE 8000 7443
HEALTHCHECK --interval=15s --timeout=5s --start-period=60s --retries=5 \
    CMD wget -q -O /dev/null http://127.0.0.1:8000/up || exit 1
ENTRYPOINT ["openoxide-entrypoint"]
