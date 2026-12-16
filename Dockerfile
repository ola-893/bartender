# syntax=docker/dockerfile:1
FROM rust:1.95-bookworm AS build
ARG TARGETARCH
WORKDIR /src
RUN rustup target add wasm32-unknown-unknown \
    && case "$TARGETARCH" in \
        amd64) archive=wasm-pack-v0.15.0-x86_64-unknown-linux-musl.tar.gz; digest=c09f971ecaed9a2efc80fdcea7a00ef6b53c7fadc8c57d1f61b53a6aa66b668a ;; \
        arm64) archive=wasm-pack-v0.15.0-aarch64-unknown-linux-musl.tar.gz; digest=e17ef0806381c3a0acb9c9ddad643a49facaa5a2ecf657a421d4d8f3357a24b7 ;; \
        *) exit 1 ;; \
    esac \
    && curl -fsSL --retry 3 "https://github.com/wasm-bindgen/wasm-pack/releases/download/v0.15.0/$archive" -o /tmp/wasm-pack.tar.gz \
    && echo "$digest  /tmp/wasm-pack.tar.gz" | sha256sum -c - \
    && tar -xz --strip-components=1 -C /usr/local/bin -f /tmp/wasm-pack.tar.gz "${archive%.tar.gz}/wasm-pack" \
    && rm /tmp/wasm-pack.tar.gz
COPY Cargo.toml Cargo.lock build.rs ./
COPY design design
COPY src src
COPY gno gno
COPY i18n i18n
COPY platforms/web platforms/web
COPY assets assets
RUN cargo build --locked --release --bin bartender \
    && wasm-pack build --release --no-opt --target web --out-dir platforms/web/pkg \
    && gzip -k -9 platforms/web/pkg/bartender_bg.wasm

FROM ollama/ollama:0.40.22@sha256:d7edb5650ebf7affccf385e66c64dd65c73bb4d49b8d56f9d1250f5873ffcc06 AS ollama

FROM ubuntu:24.04 AS runtime
ARG TARGETARCH
RUN apt-get update \
    && apt-get install -y --no-install-recommends ca-certificates curl \
    && rm -rf /var/lib/apt/lists/*
RUN curl -fsSL --retry 3 "https://github.com/gnolang/gno/releases/download/v1.8.1/gnokey_linux_${TARGETARCH}" -o /usr/local/bin/gnokey \
    && case "$TARGETARCH" in \
        amd64) digest=196938766ca6123404c415a40537cce455af0715c8b54f15445866ea95e035f6 ;; \
        arm64) digest=2a763a3a12d835ebccab0ef5a662bb7dce9736526eb9323a5934017c3aa71fbc ;; \
        *) exit 1 ;; \
    esac \
    && echo "$digest  /usr/local/bin/gnokey" | sha256sum -c - \
    && chmod 0755 /usr/local/bin/gnokey

RUN useradd --create-home --system bartender
WORKDIR /app
COPY --from=build /src/target/release/bartender /usr/local/bin/bartender
COPY --from=build /src/platforms/web platforms/web
COPY --from=build /src/assets assets
ENV BARTENDER_BIND=0.0.0.0 \
    BARTENDER_CHAIN=onyx-1 \
    BARTENDER_REALM=gno.land/r/g140slt64r9dwj8v847czzwevp6qnnsulyjscwj2/intent \
    BARTENDER_STAKE_REALM=gno.land/r/g1xmueyddxamdlfkhjhdrjlh3g88lfdk8nk740pc/stake_guard
EXPOSE 8787
HEALTHCHECK CMD curl -fsS --max-time 3 "http://127.0.0.1:${BARTENDER_PORT:-${PORT:-8787}}/healthz" || exit 1
ENTRYPOINT ["bartender"]

FROM runtime AS local
RUN apt-get update \
    && apt-get install -y --no-install-recommends libopenblas0 libstdc++6 \
    && rm -rf /var/lib/apt/lists/*
COPY --from=ollama /usr/bin/ollama /usr/bin/ollama
# Keep the CPU runner and its libraries without CUDA, Vulkan or JetPack payloads.
RUN --mount=type=bind,from=ollama,source=/usr/lib/ollama,target=/tmp/ollama-lib \
    mkdir -p /usr/lib/ollama \
    && find /tmp/ollama-lib -mindepth 1 -maxdepth 1 ! -type d -exec cp -P '{}' /usr/lib/ollama/ ';'
USER bartender
ENV OLLAMA_HOST=127.0.0.1:11434 \
    OLLAMA_MODELS=/home/bartender/models \
    OLLAMA_NO_CLOUD=1 \
    OLLAMA_NUM_PARALLEL=1 \
    OLLAMA_MAX_QUEUE=8 \
    OLLAMA_CONTEXT_LENGTH=4096 \
    BARTENDER_MODEL=qwen2.5:1.5b \
    BARTENDER_MANAGE_OLLAMA=1
RUN set -eu; \
    ollama serve & pid=$!; \
    trap 'kill "$pid" 2>/dev/null || true' EXIT; \
    for attempt in $(seq 1 40); do \
        if curl -fs http://127.0.0.1:11434/api/version >/dev/null; then break; fi; \
        sleep 1; \
    done; \
    ollama pull "$BARTENDER_MODEL"

FROM runtime AS hosted
USER bartender
ENV BARTENDER_CLOUD_MODEL=qwen-plus
