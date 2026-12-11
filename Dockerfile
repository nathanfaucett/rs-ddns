FROM rust:1.100-bookworm AS builder

RUN apt-get update && \
    apt-get install -y --no-install-recommends ca-certificates cmake musl-tools && \
    rm -rf /var/lib/apt/lists/*

ARG TARGETPLATFORM
RUN case "${TARGETPLATFORM}" in \
    linux/amd64) echo x86_64-unknown-linux-musl > /tmp/rust-target ;; \
    linux/arm64) echo aarch64-unknown-linux-musl > /tmp/rust-target ;; \
    linux/arm/v7) echo armv7-unknown-linux-musleabihf > /tmp/rust-target ;; \
    *) echo "Unsupported platform: ${TARGETPLATFORM}" >&2; exit 1 ;; \
    esac
RUN rustup target add "$(cat /tmp/rust-target)"

WORKDIR /
RUN cargo new app && touch /app/src/lib.rs
WORKDIR /app

COPY Cargo.toml Cargo.lock ./
RUN cargo build --locked --target "$(cat /tmp/rust-target)" --release

COPY . .
RUN touch /app/src/lib.rs && touch /app/src/main.rs && \
    cargo build --locked --target "$(cat /tmp/rust-target)" --release && \
    cp "/app/target/$(cat /tmp/rust-target)/release/ddns" /app/ddns

FROM scratch
LABEL org.opencontainers.image.source=https://github.com/aicacia/rs-ddns

WORKDIR /app

COPY --from=builder /etc/ssl/certs/ca-certificates.crt /etc/ssl/certs/ca-certificates.crt
COPY --from=builder /app/ddns /app/ddns

CMD ["/app/ddns", "-c", "/app/config.json", "watch"]
