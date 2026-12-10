# syntax=docker/dockerfile:1
FROM node:24-trixie-slim AS node

FROM rust:1.99-trixie
COPY --from=node /usr/local/ /usr/local/
RUN groupadd --gid 999 openoxide && \
    useradd --uid 999 --gid 999 --create-home --system openoxide && \
    install -d -o openoxide -g openoxide /app/storage /app/target /app/node_modules /app/public && \
    chown -R openoxide:openoxide /usr/local/cargo
WORKDIR /app
COPY public/favicon.ico ./public/
COPY --chmod=755 docker/dev/entrypoint.sh /usr/local/bin/openoxide-dev
ENTRYPOINT ["openoxide-dev"]
