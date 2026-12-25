# Multi-stage minimal Rust build for synapse-rs
FROM rust:1.85-bookworm AS builder

WORKDIR /build
COPY Cargo.toml Cargo.lock* ./
RUN mkdir -p src && \
    echo 'pub fn placeholder() {}' > src/lib.rs && \
    echo 'fn main() {}' > src/main.rs && \
    cargo build --release && \
    rm -rf src

COPY src ./src
RUN touch src/lib.rs src/main.rs && cargo build --release

# Distroless runtime (~25MB total image vs ~420MB Node 22 + Next.js standalone)
FROM gcr.io/distroless/cc-debian12:nonroot

WORKDIR /app
COPY --from=builder /build/target/release/synapse-rs /app/synapse-rs

USER nonroot:nonroot

ENV RUST_LOG=info
ENV SYNAPSE_DB_PATH=/app/data/synapse.db
ENV SYNAPSE_PORT=3000

EXPOSE 3000

ENTRYPOINT ["/app/synapse-rs", "serve"]
