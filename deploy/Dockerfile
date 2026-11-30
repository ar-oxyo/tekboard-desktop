# TekConnect Cloud (alpha): the server and the phone's page in one small image.
# Build context: the repository root (`docker compose` in deploy/ sets it).
# Never built or run on the development machine: see DEPLOY.md, « Ce qui n'a pas été testé ».

# 1. The phone's page (PWA). Its build writes shell.json (SHA-256 of every file).
FROM node:24-bookworm-slim AS pwa
WORKDIR /src/mobile
COPY mobile/package.json mobile/package-lock.json ./
RUN npm ci --no-audit --no-fund
COPY mobile/ ./
RUN npm run build

# 2. The server (Rust, SQLite bundled).
FROM rust:1-bookworm AS server
WORKDIR /src/server
COPY server/ ./
RUN cargo build --release --locked && strip target/release/tekconnect-server && mkdir -p /out/data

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
