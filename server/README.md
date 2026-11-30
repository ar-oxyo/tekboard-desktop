# TekConnect Cloud server (alpha)

The optional server behind TekConnect (account, presence, friends, invitation links) and
Mobile Sync (end-to-end encrypted copies for the phone). TekBoard works fully without it.
It is a separate crate: it is not part of the desktop app's dependency graph.

Install on a VPS: [`INSTALL.md`](INSTALL.md) (French, one page); details in [`docs/server/TECHNICAL.md`](../docs/server/TECHNICAL.md).
Design and limits: [`docs/alpha/TEKCONNECT.md`](../docs/alpha/TEKCONNECT.md).
Threat model: [`docs/alpha/THREAT-MODEL.md`](../docs/alpha/THREAT-MODEL.md).

## Run it locally

```sh
cd server
cargo run --release
# listens on 127.0.0.1:8787, database in ./data/tekconnect.db (folder 0700, file 0600)
curl http://127.0.0.1:8787/healthz
```

Environment variables (none is a secret; there is no server key):

| Variable | Default | Meaning |
|---|---|---|
| `TEKCONNECT_BIND` | `127.0.0.1:8787` | Listen address |
| `TEKCONNECT_DB` | `data/tekconnect.db` | SQLite file (WAL) |
| `TEKCONNECT_PUBLIC_URL` | `http://localhost:<port>` | Public origin: invitation links, and bound into the login signature. `https://` is required outside localhost |
| `TEKCONNECT_TRUST_PROXY` | `0` | `1` only behind our own Caddy: the client address for rate limits comes from `X-Forwarded-For` |

Stop with Ctrl+C or SIGTERM (graceful shutdown). Logs go to stderr, one redacted line per request.

## Test it

```sh
cd server
cargo test
```

- Unit tests (`src/`): crypto helpers, secret patterns, log redaction, rate limiter, presence, migrations (WAL, 0600/0700), dates and HTML escaping.
- `tests/server.rs`: the HTTP API through the real router over an in-memory database and a test clock: unauthorised access, isolation between accounts, phone (read-only) scope, expired/revoked/used-up invitations, revoked device, invalid and expired sessions, logout, pairing (single use, 5 minutes), sync store (encrypted-looking blobs only, size limit, verified deletion), complete account deletion (no row left with the account id or key), no cookie or MY token stored or logged, rate limits, purge.
- `tests/phase_b.rs`: recovery kit (replaces a lost desktop key and nothing else, never a login key), second desktop linked by pairing (`full`), sliding sessions (30 days, 90 at most), `presence_read` separate from `sync_read`, sync versions chosen by the desktop and only going up.
- `tests/ws.rs`: presence over a real WebSocket: first-message authentication, friends only, heartbeat and cut-off, socket closed on logout, pushed notifications.

The WebSocket tests use short timeouts (`Config::for_tests`), so the whole suite runs in a few seconds.
