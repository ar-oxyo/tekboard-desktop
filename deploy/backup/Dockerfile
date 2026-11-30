# Encrypted SQLite backups: `sqlite3 .backup` (consistent with WAL), then `age` to a public
# key whose private half never sits on the server.
FROM alpine:3.21
RUN apk add --no-cache sqlite age tzdata && adduser -D -u 65532 backup
COPY --chmod=0555 deploy/backup/backup.sh /usr/local/bin/backup.sh
USER 65532:65532
ENTRYPOINT ["/usr/local/bin/backup.sh"]
