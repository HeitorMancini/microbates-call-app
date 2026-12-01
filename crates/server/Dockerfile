# syntax=docker/dockerfile:1
# Imagem do server (build a partir da raiz do repositório):
#   docker build -f crates/server/Dockerfile -t sheeshcord-server .
FROM rust:1-slim-bookworm AS build
WORKDIR /src
# aws-lc-sys (rustls, via reqwest) compiles C: needs cmake, make and a C++ compiler.
RUN apt-get update \
    && apt-get install -y --no-install-recommends cmake make g++ \
    && rm -rf /var/lib/apt/lists/*
COPY . .
RUN --mount=type=cache,target=/usr/local/cargo/registry \
    --mount=type=cache,target=/src/target \
    cargo build --release --locked -p server \
    && cp target/release/server /usr/local/bin/server
# Pre-create the avatar dir owned by the distroless "nonroot" uid/gid (65532)
# so Docker seeds a fresh named volume mounted here with the right owner
# instead of root (distroless has no shell/mkdir to fix this at runtime).
RUN mkdir -p /data/avatars

FROM gcr.io/distroless/cc-debian12:nonroot
COPY --from=build /usr/local/bin/server /server
COPY --from=build --chown=65532:65532 /data/avatars /data/avatars
ENV SERVER_BIND=0.0.0.0:7890 \
    AVATAR_DIR=/data/avatars \
    RUST_LOG=info,tower_http=info
EXPOSE 7890
USER nonroot
ENTRYPOINT ["/server"]
