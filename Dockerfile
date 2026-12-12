FROM node:24-alpine AS web
WORKDIR /app
COPY package.json package-lock.json ./
RUN npm ci --no-audit --no-fund
COPY vite.config.mjs tsconfig.json ./
COPY web web
RUN npm run build

FROM rust:1.100.1-slim-trixie AS rust_deps
WORKDIR /app
RUN apt-get update && apt-get install -y --no-install-recommends build-essential cmake pkg-config ca-certificates \
    && rm -rf /var/lib/apt/lists/*
COPY Cargo.toml Cargo.lock ./
RUN mkdir src && touch src/lib.rs && cargo fetch --locked
COPY src src
COPY migrations migrations

FROM rust_deps AS verify
RUN rustup component add rustfmt clippy
COPY tests tests
RUN cargo test --locked --no-run
CMD ["sh", "-ec", "cargo fmt --all -- --check; cargo clippy --locked --all-targets -- -D warnings; cargo test --locked -- --include-ignored"]

FROM rust_deps AS release
RUN --mount=type=cache,id=raster-batch-release,target=/app/target \
    cargo build --locked --release --bin raster-batch && cp target/release/raster-batch /usr/local/bin/raster-batch

FROM debian:trixie-slim AS runtime
RUN apt-get update && apt-get install -y --no-install-recommends ca-certificates curl \
    && rm -rf /var/lib/apt/lists/* && useradd --user-group --create-home raster
WORKDIR /app
COPY --from=release /usr/local/bin/raster-batch /usr/local/bin/raster-batch
COPY --from=web /app/web/dist /app/site
USER raster
EXPOSE 8080
CMD ["raster-batch"]
