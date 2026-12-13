# Tools `openoxide-host` runs in toolbox mode:
#   docker build -t openoxide-toolbox docker/toolbox
FROM alpine:3.22

RUN apk add --no-cache \
    bash \
    ca-certificates \
    curl \
    docker-cli \
    docker-cli-buildx \
    docker-cli-compose \
    git \
    openssh-client \
    openssl \
    rclone \
    tar \
    unzip

ARG NIXPACKS_VERSION=1.41.0
ARG RAILPACK_VERSION=0.46.1
ARG PACK_VERSION=0.41.0

RUN set -eu; \
    arch="$(uname -m)"; \
    case "$arch" in \
        x86_64|amd64) \
            nixpacks_arch="x86_64-unknown-linux-musl"; \
            railpack_arch="x86_64-unknown-linux-musl"; \
            pack_suffix=""; \
            ;; \
        aarch64|arm64) \
            nixpacks_arch="aarch64-unknown-linux-musl"; \
            railpack_arch="arm64-unknown-linux-musl"; \
            pack_suffix="-arm64"; \
            ;; \
        *) echo "unsupported arch: $arch" >&2; exit 1 ;; \
    esac; \
    curl -fsSL "https://github.com/railwayapp/nixpacks/releases/download/v${NIXPACKS_VERSION}/nixpacks-v${NIXPACKS_VERSION}-${nixpacks_arch}.tar.gz" \
        | tar -xzf - -C /usr/local/bin nixpacks; \
    curl -fsSL "https://github.com/railwayapp/railpack/releases/download/v${RAILPACK_VERSION}/railpack-v${RAILPACK_VERSION}-${railpack_arch}.tar.gz" \
        | tar -xzf - -C /usr/local/bin railpack; \
    curl -fsSL "https://github.com/buildpacks/pack/releases/download/v${PACK_VERSION}/pack-v${PACK_VERSION}-linux${pack_suffix}.tgz" \
        | tar -xzf - -C /usr/local/bin pack; \
    chmod 0755 /usr/local/bin/nixpacks /usr/local/bin/railpack /usr/local/bin/pack

CMD ["sleep", "infinity"]
