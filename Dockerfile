# vrf-share-server: static musl binary on distroless (no shell, no package manager), ~12 MB.
#   docker build -t vrf-share-server .
# Run it with deploy/compose.yaml (Caddy in front for TLS). Data lives in the /data volume.

FROM rust:1-alpine AS build
RUN apk add --no-cache musl-dev
WORKDIR /src
COPY . .
RUN --mount=type=cache,target=/usr/local/cargo/registry \
    --mount=type=cache,target=/src/target \
    CARGO_PROFILE_RELEASE_STRIP=true cargo build --release --locked -p vrf-share-server \
 && cp target/release/vrf-share-server /vrf-share-server \
 && mkdir -p /data-empty

FROM gcr.io/distroless/static-debian12:nonroot
COPY --from=build /vrf-share-server /usr/local/bin/vrf-share-server
COPY --from=build --chown=65532:65532 /data-empty /data
ENV VRF_SHARE_DATA_DIR=/data \
    VRF_SHARE_BIND=0.0.0.0:8080 \
    RUST_LOG=info
VOLUME /data
EXPOSE 8080
USER 65532:65532
HEALTHCHECK --interval=30s --timeout=5s --start-period=5s --retries=3 \
    CMD ["/usr/local/bin/vrf-share-server", "healthcheck"]
ENTRYPOINT ["/usr/local/bin/vrf-share-server"]
