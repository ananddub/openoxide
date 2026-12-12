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
    tar

CMD ["sleep", "infinity"]
