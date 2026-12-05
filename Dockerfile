# syntax=docker/dockerfile:1
FROM rust:1.100.0-bookworm AS build
WORKDIR /src

RUN rustup target add wasm32-unknown-unknown
RUN --mount=type=cache,target=/usr/local/cargo/registry \
    cargo install wasm-bindgen-cli --version 0.2.130 --locked

ARG CARGO_BUILD_JOBS=1
ENV CARGO_BUILD_JOBS=${CARGO_BUILD_JOBS}

COPY Cargo.toml Cargo.lock rust-toolchain.toml ./
COPY crates ./crates
COPY web ./web
RUN --mount=type=cache,target=/usr/local/cargo/registry \
    --mount=type=cache,target=/usr/local/cargo/git \
    --mount=type=cache,target=/src/target \
    cargo build --locked --release --target wasm32-unknown-unknown -p bsr-web -p bsr-vivify-web \
    && wasm-bindgen --target web --out-dir web/pkg target/wasm32-unknown-unknown/release/bsr_web.wasm \
    && wasm-bindgen --target web --out-dir web/pkg-vivify target/wasm32-unknown-unknown/release/bsr_vivify_web.wasm \
    && cargo run --locked --release -p bsr-classic

FROM node:24-bookworm-slim AS assets
WORKDIR /src
COPY --from=build /src/web ./web
COPY tools/version_modules.mjs ./tools/version_modules.mjs
COPY docker/runtime.js ./web/runtime.js
ARG ASSET_VERSION
RUN revision="${ASSET_VERSION:-$(find web -type f -exec sha256sum {} + | sort | sha256sum | cut -c1-16)}" \
    && node tools/version_modules.mjs web "$revision"

FROM nginx:stable-alpine AS runtime
RUN apk add --no-cache ca-certificates
ENV NGINX_ENTRYPOINT_LOCAL_RESOLVERS=1
COPY docker/nginx.conf /etc/nginx/templates/default.conf.template
COPY --from=assets /src/web /usr/share/nginx/html
# The recorded embedding example uses this genuine replay; game assets stay on BeatLeader's CDN.
COPY tools/fixtures/ta-captured.tarf /usr/share/nginx/html/fixtures/ta-captured.tarf
EXPOSE 8080
HEALTHCHECK --interval=30s --timeout=3s --start-period=5s --retries=3 \
    CMD wget -q -O /dev/null http://127.0.0.1:8080/healthz || exit 1
