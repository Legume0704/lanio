# syntax=docker/dockerfile:1

# Build stage
# Pin the Debian release to the runtime stage below. `rust:slim` tracks the
# current Debian release (trixie), whose newer glibc the bookworm runtime
# cannot load.
FROM rust:1.93-slim-bookworm AS builder

# Install build dependencies
RUN apt-get update && apt-get install -y --no-install-recommends \
    pkg-config \
    libssl-dev \
    && apt-get clean \
    && rm -rf /var/lib/apt/lists/*

WORKDIR /build

# Copy manifest files
COPY Cargo.toml Cargo.lock askama.toml ./

RUN --mount=type=cache,target=/usr/local/cargo/registry,sharing=locked \
    cargo fetch --locked

# Copy source code
COPY src ./src

# Build release binary
RUN --mount=type=cache,target=/usr/local/cargo/registry,sharing=locked \
    --mount=type=cache,target=/build/target,sharing=locked \
    cargo build --release --locked && \
    cp /build/target/release/lanio /build/lanio

# Runtime stage
FROM debian:bookworm-slim

# Install runtime dependencies
RUN apt-get update && apt-get install -y --no-install-recommends \
    ca-certificates \
    wget \
    && apt-get clean \
    && rm -rf /var/lib/apt/lists/*

# Copy the Rust binary from builder
COPY --from=builder /build/lanio /usr/local/bin/

EXPOSE 8078

HEALTHCHECK --interval=30s --timeout=5s --retries=3 \
    CMD wget -qO- http://localhost:8078/health || exit 1

CMD [ "/usr/local/bin/lanio" ]
