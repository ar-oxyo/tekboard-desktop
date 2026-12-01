# TekConnect Cloud (alpha): the server and the phone's page in one small image.
# Build context: the repository root (`docker compose` in deploy/ sets it).
# Never built or run on the development machine: see DEPLOY.md, « Ce qui n'a pas été testé ».

# Global argument (it selects the stage below): build or prebuilt.
ARG SERVER_SOURCE=build

# 1. The phone's page (PWA). Its build writes shell.json (SHA-256 of every file).
FROM node:24-bookworm-slim AS pwa
WORKDIR /src/mobile
COPY mobile/package.json mobile/package-lock.json ./
RUN npm ci --no-audit --no-fund
COPY mobile/ ./
RUN npm run build

# 2. The server (Rust, SQLite bundled): compiled here (SERVER_SOURCE=build, default) or taken
# from deploy/.prebuilt/tekconnect-server (SERVER_SOURCE=prebuilt, `install.sh --prebuilt`),
# because a small VPS may lack the RAM to compile Rust. The binary must be linux/glibc,
# built for this machine's CPU. BuildKit only runs the selected stage.
FROM rust:1-bookworm AS server-build
WORKDIR /src/server
COPY server/ ./
RUN cargo build --release --locked && strip target/release/tekconnect-server && mkdir -p /out/data

FROM debian:bookworm-slim AS server-prebuilt
COPY deploy/.prebuilt/tekconnect-server /src/server/target/release/tekconnect-server
RUN chmod 0755 /src/server/target/release/tekconnect-server && mkdir -p /out/data

FROM server-${SERVER_SOURCE} AS server

# 3. Runtime: distroless, no shell, no package manager, non-root (uid 65532).
FROM gcr.io/distroless/cc-debian12:nonroot
COPY --from=server /src/server/target/release/tekconnect-server /usr/local/bin/tekconnect-server
COPY --from=pwa /src/mobile/dist /srv/m
# The volume mounted on /data starts empty with this owner (the database goes there, 0600).
COPY --from=server --chown=65532:65532 /out/data /data
ENV TEKCONNECT_BIND=0.0.0.0:8787 \
    TEKCONNECT_DB=/data/tekconnect.db \
    TEKCONNECT_SHELL_DIR=/srv/m \
    TEKCONNECT_TRUST_PROXY=1
USER 65532:65532
EXPOSE 8787
HEALTHCHECK --interval=30s --timeout=5s --start-period=10s --retries=3 CMD ["/usr/local/bin/tekconnect-server", "healthcheck"]
ENTRYPOINT ["/usr/local/bin/tekconnect-server"]
