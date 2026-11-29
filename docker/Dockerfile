# syntax=docker/dockerfile:1
# CrateJet Linux server image, built from source. Multi-arch via buildx
# (`docker buildx build --platform linux/amd64,linux/arm64 .`).
# For CI we use docker/Dockerfile.prebuilt with a natively built binary.
#
# GitHub macOS jobs use the Node Action + native sccache client,
# not a Docker container action.
FROM rust:1.93-bookworm AS builder
WORKDIR /src
COPY Cargo.toml Cargo.lock ./
COPY crates ./crates
RUN cargo build --release --locked -p cratejet-cli \
    && strip target/release/cratejet

FROM debian:bookworm-slim
RUN apt-get update \
    && apt-get install -y --no-install-recommends ca-certificates curl \
    && rm -rf /var/lib/apt/lists/* \
    && groupadd --system --gid 10001 cratejet \
    && useradd --system --uid 10001 --gid cratejet \
        --home-dir /var/lib/cratejet --create-home cratejet \
    && mkdir -p /var/lib/cratejet/storage \
    && chown -R cratejet:cratejet /var/lib/cratejet
COPY --from=builder /src/target/release/cratejet /usr/local/bin/cratejet
USER cratejet
ENV CRATEJET_BIND=0.0.0.0:8080 \
    CRATEJET_DATABASE=/var/lib/cratejet/cratejet.db \
    CRATEJET_STORAGE_ROOT=/var/lib/cratejet/storage \
    RUST_LOG=info
VOLUME /var/lib/cratejet
EXPOSE 8080
HEALTHCHECK --interval=30s --timeout=5s --start-period=10s --retries=3 \
    CMD curl -fsS "http://127.0.0.1:$(echo "$CRATEJET_BIND" | cut -d: -f2)/health/ready" || exit 1
ENTRYPOINT ["/usr/local/bin/cratejet"]
CMD ["serve"]
