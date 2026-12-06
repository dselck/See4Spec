# syntax=docker/dockerfile:1

FROM node:22-alpine AS viewer-builder
WORKDIR /app
RUN corepack enable
COPY viewer/package.json viewer/pnpm-lock.yaml viewer/pnpm-workspace.yaml ./viewer/
RUN pnpm --dir viewer install --frozen-lockfile
COPY viewer/tsconfig.json ./viewer/
COPY viewer/src ./viewer/src
RUN pnpm --dir viewer run build

FROM rust:1-alpine AS rust-builder
WORKDIR /app
RUN apk add --no-cache musl-dev gcc binutils
COPY Cargo.toml Cargo.lock ./
COPY crates ./crates
COPY --from=viewer-builder /app/viewer/dist ./viewer/dist
ENV CARGO_TARGET_X86_64_UNKNOWN_LINUX_MUSL_RUSTFLAGS="-C target-feature=+crt-static" \
    CARGO_TARGET_AARCH64_UNKNOWN_LINUX_MUSL_RUSTFLAGS="-C target-feature=+crt-static"
RUN TRIPLE="$(rustc -vV | awk '/^host:/ {print $2}')" \
    && cargo build --release --locked --target "$TRIPLE" -p see4spec-cli \
    && cp "target/${TRIPLE}/release/see4spec" target/release/see4spec \
    && strip target/release/see4spec \
    && ! readelf -l target/release/see4spec | grep -q INTERP \
    && ! readelf -d target/release/see4spec 2>/dev/null | grep -q NEEDED

FROM alpine:3.21 AS runtime-git
LABEL org.opencontainers.image.source="https://github.com/dselck/See4Spec" \
      org.opencontainers.image.url="https://dselck.github.io/See4Spec/" \
      org.opencontainers.image.description="See4Spec static binary with git and tar for PR architecture diffs" \
      org.opencontainers.image.licenses="MIT"
RUN apk add --no-cache git tar
COPY --from=rust-builder /app/target/release/see4spec /usr/local/bin/see4spec
WORKDIR /workspace
EXPOSE 4040
ENTRYPOINT ["/usr/local/bin/see4spec"]

# Default zero-dependency static runtime image (no libc/musl/shell)
FROM scratch AS runtime
LABEL org.opencontainers.image.source="https://github.com/dselck/See4Spec" \
      org.opencontainers.image.url="https://dselck.github.io/See4Spec/" \
      org.opencontainers.image.description="See4Spec zero-dependency static C4 architecture and spec compiler" \
      org.opencontainers.image.licenses="MIT"
COPY --from=rust-builder /app/target/release/see4spec /see4spec
WORKDIR /workspace
EXPOSE 4040
ENTRYPOINT ["/see4spec"]
