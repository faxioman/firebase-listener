# Build stage
FROM rust:1.75-alpine AS builder

# Install build dependencies
RUN apk add --no-cache musl-dev

# Create app directory
WORKDIR /app

# Copy manifest files
COPY Cargo.toml Cargo.lock ./

# Copy source code
COPY src ./src

# Build the application
RUN cargo build --release

# Runtime stage
FROM alpine:3.19

# Install CA certificates for TLS/SSL
RUN apk add --no-cache ca-certificates

# Copy the binary from builder
COPY --from=builder /app/target/release/firebase-listener /usr/local/bin/firebase-listener

# Create directory for config files
RUN mkdir -p /config
WORKDIR /config

# Run as non-root user
RUN adduser -D -u 1000 appuser && chown -R appuser:appuser /config
USER appuser

ENTRYPOINT ["/usr/local/bin/firebase-listener"]
