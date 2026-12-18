# PaSaGo production image: the Rust server plus the production flavour of the web page.
# No demo mode, no simulator (PRD FR-43): the server is built without the `demo` feature
# and only `pnpm build:web` (production flavour) is run. No secrets are baked in; the admin
# password and all paths come from the environment at run time (docs/deployment.md).

# ---- build ----------------------------------------------------------------------------
FROM node:24-bookworm AS build
ENV RUSTUP_HOME=/usr/local/rustup CARGO_HOME=/usr/local/cargo PATH=/usr/local/cargo/bin:$PATH
RUN apt-get update && apt-get install -y --no-install-recommends build-essential curl ca-certificates \
    && rm -rf /var/lib/apt/lists/*
RUN corepack enable
WORKDIR /src

# The pinned Rust toolchain (rust-toolchain.toml) incl. the wasm32 target.
COPY rust-toolchain.toml ./
RUN curl -sSf https://sh.rustup.rs | sh -s -- -y --profile minimal --default-toolchain none \
    && rustup toolchain install
# The wasm-bindgen CLI must match the version in Cargo.lock.
# The prebuilt release binary (seconds) instead of compiling the CLI (minutes) on every cache miss;
# other CPU architectures (no verified release asset) fall back to the compile.
ARG WASM_BINDGEN_VERSION=0.2.130
RUN arch="$(uname -m)" \
    && if [ "$arch" = x86_64 ]; then \
         url="https://github.com/wasm-bindgen/wasm-bindgen/releases/download/${WASM_BINDGEN_VERSION}/wasm-bindgen-${WASM_BINDGEN_VERSION}-${arch}-unknown-linux-musl.tar.gz" \
         && curl -sSfL "$url" | tar -xz -C /tmp \
         && install "/tmp/wasm-bindgen-${WASM_BINDGEN_VERSION}-${arch}-unknown-linux-musl/wasm-bindgen" /usr/local/cargo/bin/wasm-bindgen \
         && rm -rf /tmp/wasm-bindgen-*; \
       else cargo install wasm-bindgen-cli --version "${WASM_BINDGEN_VERSION}" --locked; fi \
    && wasm-bindgen --version | grep -q "${WASM_BINDGEN_VERSION}"

COPY Cargo.toml Cargo.lock ./
COPY crates ./crates
COPY package.json pnpm-lock.yaml pnpm-workspace.yaml ./
COPY web/package.json ./web/
COPY e2e/package.json ./e2e/
RUN pnpm install --frozen-lockfile --filter web
COPY web ./web
# Production flavour only: web/dist (the demo flavour is never built here).
RUN pnpm build:web
RUN cargo build --release -p server

# ---- run ------------------------------------------------------------------------------
FROM debian:bookworm-slim
RUN apt-get update && apt-get install -y --no-install-recommends ca-certificates \
    && rm -rf /var/lib/apt/lists/* \
    && useradd --system --uid 10001 --home-dir /data pasago \
    && mkdir /data && chown pasago /data
COPY --from=build /src/target/release/server /usr/local/bin/pasago-server
COPY --from=build /src/web/dist /app/web
# The fictional demo tiles are a placeholder: mount the real PMTiles file(s) over /app/tiles.
COPY tiles/*.pmtiles /app/tiles/
ENV PASAGO_ADDRESS=0.0.0.0:3000 \
    PASAGO_DB=/data/pasago.sqlite \
    PASAGO_WEB_DIR=/app/web \
    PASAGO_TILES_DIR=/app/tiles
# PASAGO_ADMIN_PASSWORD is deliberately not set: the server refuses to start without it.
VOLUME /data
USER pasago
EXPOSE 3000
ENTRYPOINT ["pasago-server"]
