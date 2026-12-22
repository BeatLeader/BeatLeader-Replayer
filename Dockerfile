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
# The packages as the deploy workflow's wasm-pack builds them: cargo in each crate's folder (its own features; a small
# package's .cargo/config.toml: opt-level z), the name section stripped (wasm-pack: wasm-opt --strip-debug)
RUN --mount=type=cache,target=/usr/local/cargo/registry \
    --mount=type=cache,target=/usr/local/cargo/git \
    --mount=type=cache,target=/src/target \
    for package in web:app/pkg boot-web:app/pkg-boot vivify-web:app/pkg-vivify reesabers-web:app/pkg-reesabers library-web:app/pkg-library live-web:app/pkg-live hsvedit-web:app/pkg-hsvedit vorbis-web:app/pkg-vorbis tarf-web:app/pkg-tarf mp4-web:app/pkg-mp4 gif-web:app/pkg-gif webp-web:app/pkg-webp editor-web:editor/pkg-editor oggenc-web:editor/pkg-oggenc; do \
        crate="bsr-${package%%:*}"; \
        (cd "crates/$crate" && cargo build --locked --release --target wasm32-unknown-unknown --lib) \
        && wasm-bindgen --target web --remove-name-section --out-dir "site/src/${package#*:}" \
            "target/wasm32-unknown-unknown/release/$(echo "$crate" | tr - _).wasm" \
        || exit 1; \
    done \
    && cargo run --locked --release -p bsr-classic

FROM node:24-bookworm-slim AS assets
WORKDIR /src
COPY site/package.json site/package-lock.json ./site/
RUN --mount=type=cache,target=/root/.npm cd site && npm ci
COPY --from=build /src/web ./web
COPY site ./site
COPY --from=build /src/site/src/app ./site/src/app
COPY --from=build /src/site/src/editor/pkg-editor ./site/src/editor/pkg-editor
COPY --from=build /src/site/src/editor/pkg-oggenc ./site/src/editor/pkg-oggenc
COPY shared ./shared
COPY docker/runtime.ts ./site/src/app/net/runtime.ts
RUN cd site && BSR_STATIC=1 npm run build

FROM nginx:stable-alpine AS runtime
RUN apk add --no-cache ca-certificates
ENV NGINX_ENTRYPOINT_LOCAL_RESOLVERS=1
COPY docker/nginx.conf /etc/nginx/templates/default.conf.template
COPY --from=assets /src/site/build /usr/share/nginx/html
# The recorded embedding example uses this genuine replay; game assets stay on BeatLeader's CDN.
COPY tools/fixtures/ta-captured.tarf /usr/share/nginx/html/fixtures/ta-captured.tarf
EXPOSE 8080
HEALTHCHECK --interval=30s --timeout=3s --start-period=5s --retries=3 \
    CMD wget -q -O /dev/null http://127.0.0.1:8080/healthz || exit 1
