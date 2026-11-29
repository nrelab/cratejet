# Linux server image. GitHub macOS jobs use the Node Action + native sccache client,
# not a Docker container action.
FROM rust:1.85-bookworm AS builder
WORKDIR /src
COPY . .
RUN cargo build --release -p cratejet-cli

FROM debian:bookworm-slim AS runtime
RUN apt-get update \
    && apt-get install -y --no-install-recommends ca-certificates \
    && rm -rf /var/lib/apt/lists/* \
    && useradd --system --uid 10001 --create-home cratejet \
    && mkdir -p /var/lib/cratejet \
    && chown -R cratejet:cratejet /var/lib/cratejet
COPY --from=builder /src/target/release/cratejet /usr/local/bin/cratejet
USER cratejet
ENV CRATEJET_BIND=0.0.0.0:8080
ENV CRATEJET_DATA_DIR=/var/lib/cratejet
EXPOSE 8080
ENTRYPOINT ["/usr/local/bin/cratejet"]
CMD ["serve"]
