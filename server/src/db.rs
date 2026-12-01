//! SQLite in WAL mode with built-in migrations (`PRAGMA user_version`).
//! Migrations are only ever appended, never edited.

use std::path::Path;
use std::sync::{Arc, Mutex};

use rusqlite::Connection;

use crate::error::{ApiError, ApiResult};

pub const MIGRATIONS: &[&str] = &[
    // 1: accounts, devices, sessions, relations, notifications, invitations, pairing, sync.
    r#"
    CREATE TABLE accounts (
        id           TEXT PRIMARY KEY,
        pubkey       BLOB NOT NULL UNIQUE,
        display_name TEXT NOT NULL DEFAULT '',
        created_at   INTEGER NOT NULL
    );
    CREATE TABLE devices (
        id           TEXT PRIMARY KEY,
        account_id   TEXT NOT NULL REFERENCES accounts(id) ON DELETE CASCADE,
        kind         TEXT NOT NULL CHECK (kind IN ('desktop', 'mobile')),
        name         TEXT NOT NULL,
        pubkey       BLOB,
        wrapped_key  BLOB,
        created_at   INTEGER NOT NULL,
        last_seen_at INTEGER,
        revoked_at   INTEGER
    );
    CREATE INDEX devices_account ON devices(account_id);
    CREATE TABLE sessions (
        token_hash  BLOB PRIMARY KEY,
        account_id  TEXT NOT NULL REFERENCES accounts(id) ON DELETE CASCADE,
        device_id   TEXT NOT NULL REFERENCES devices(id) ON DELETE CASCADE,
        scope       TEXT NOT NULL CHECK (scope IN ('full', 'sync_read')),
        created_at  INTEGER NOT NULL,
        expires_at  INTEGER NOT NULL
    );
    CREATE INDEX sessions_device ON sessions(device_id);
    CREATE INDEX sessions_account ON sessions(account_id);
    CREATE TABLE challenges (
        id         TEXT PRIMARY KEY,
        pubkey     BLOB NOT NULL,
        nonce      BLOB NOT NULL,
        expires_at INTEGER NOT NULL
    );
    CREATE TABLE friend_requests (
        id           TEXT PRIMARY KEY,
        from_account TEXT NOT NULL REFERENCES accounts(id) ON DELETE CASCADE,
        to_account   TEXT NOT NULL REFERENCES accounts(id) ON DELETE CASCADE,
        created_at   INTEGER NOT NULL,
        UNIQUE (from_account, to_account)
    );
    CREATE INDEX friend_requests_to ON friend_requests(to_account);
    CREATE TABLE friendships (
        a          TEXT NOT NULL REFERENCES accounts(id) ON DELETE CASCADE,
        b          TEXT NOT NULL REFERENCES accounts(id) ON DELETE CASCADE,
        created_at INTEGER NOT NULL,
        PRIMARY KEY (a, b),
        CHECK (a < b)
    );
    CREATE INDEX friendships_b ON friendships(b);
    CREATE TABLE blocks (
        blocker    TEXT NOT NULL REFERENCES accounts(id) ON DELETE CASCADE,
        blocked    TEXT NOT NULL REFERENCES accounts(id) ON DELETE CASCADE,
        created_at INTEGER NOT NULL,
        PRIMARY KEY (blocker, blocked)
    );
    CREATE INDEX blocks_blocked ON blocks(blocked);
    CREATE TABLE notifications (
        id         TEXT PRIMARY KEY,
        account_id TEXT NOT NULL REFERENCES accounts(id) ON DELETE CASCADE,
        kind       TEXT NOT NULL,
        payload    TEXT NOT NULL,
        created_at INTEGER NOT NULL,
        read_at    INTEGER
    );
    CREATE INDEX notifications_account ON notifications(account_id, created_at);
    CREATE TABLE invites (
        id              TEXT PRIMARY KEY,
        account_id      TEXT NOT NULL REFERENCES accounts(id) ON DELETE CASCADE,
        kind            TEXT NOT NULL CHECK (kind IN ('friend', 'space', 'hub')),
        permissions     TEXT NOT NULL,
        target          TEXT,
        show_name       INTEGER NOT NULL,
        preview_title   TEXT,
        preview_message TEXT,
        max_uses        INTEGER NOT NULL,
        uses            INTEGER NOT NULL DEFAULT 0,
        created_at      INTEGER NOT NULL,
        expires_at      INTEGER NOT NULL,
        revoked_at      INTEGER
    );
    CREATE INDEX invites_account ON invites(account_id);
    CREATE TABLE invite_acceptances (
        invite_id   TEXT NOT NULL REFERENCES invites(id) ON DELETE CASCADE,
        account_id  TEXT NOT NULL REFERENCES accounts(id) ON DELETE CASCADE,
        accepted_at INTEGER NOT NULL,
        PRIMARY KEY (invite_id, account_id)
    );
    CREATE INDEX invite_acceptances_account ON invite_acceptances(account_id);
    CREATE TABLE pairings (
        id           TEXT PRIMARY KEY,
        account_id   TEXT NOT NULL REFERENCES accounts(id) ON DELETE CASCADE,
        created_at   INTEGER NOT NULL,
        expires_at   INTEGER NOT NULL,
        phone_pubkey BLOB,
        mac          BLOB,
        claim_hash   BLOB,
        device_id    TEXT REFERENCES devices(id) ON DELETE CASCADE,
        consumed_at  INTEGER
    );
    CREATE INDEX pairings_account ON pairings(account_id);
    CREATE TABLE sync_blobs (
        account_id TEXT NOT NULL REFERENCES accounts(id) ON DELETE CASCADE,
        category   TEXT NOT NULL,
        data       BLOB NOT NULL,
        size       INTEGER NOT NULL,
        version    INTEGER NOT NULL,
        created_at INTEGER NOT NULL,
        updated_at INTEGER NOT NULL,
        PRIMARY KEY (account_id, category)
    );
    "#,
    // 2 (phase B): recovery key, sliding sessions with an absolute limit, presence as a
    // separate permission of a phone, a second desktop linked through pairing.
    r#"
    ALTER TABLE accounts ADD COLUMN recovery_pubkey BLOB;
    CREATE UNIQUE INDEX accounts_recovery ON accounts(recovery_pubkey) WHERE recovery_pubkey IS NOT NULL;
    ALTER TABLE sessions ADD COLUMN absolute_expires_at INTEGER NOT NULL DEFAULT 0;
    UPDATE sessions SET absolute_expires_at = created_at + 7776000;
    ALTER TABLE devices ADD COLUMN presence_read INTEGER NOT NULL DEFAULT 0;
    CREATE INDEX devices_pubkey ON devices(pubkey);
    ALTER TABLE pairings ADD COLUMN kind TEXT NOT NULL DEFAULT 'mobile' CHECK (kind IN ('mobile', 'desktop'));
    ALTER TABLE pairings ADD COLUMN device_pubkey BLOB;
    "#,
    // 3 (phase B2): the account's device log, append-only (signed by its desktops).
    r#"
    CREATE TABLE device_log (
        account_id TEXT NOT NULL REFERENCES accounts(id) ON DELETE CASCADE,
        seq        INTEGER NOT NULL,
        body       TEXT NOT NULL,
        hash       BLOB NOT NULL,
        created_at INTEGER NOT NULL,
        PRIMARY KEY (account_id, seq)
    );
    CREATE TRIGGER device_log_append_only BEFORE UPDATE ON device_log
    BEGIN SELECT RAISE(ABORT, 'device_log is append-only'); END;
    "#,
    // 4 (Lot 3b): persistent phone sessions. A short access token (a `sessions` row with
    // a family) and a rotating refresh token, one family per phone, bound to a
    // non-extractable ECDSA P-256 key of the phone. Only hashes are stored.
    r#"
    ALTER TABLE accounts ADD COLUMN phone_idle_days INTEGER NOT NULL DEFAULT 90 CHECK (phone_idle_days IN (30, 90, 180));
    ALTER TABLE devices ADD COLUMN proof_pubkey BLOB;
    ALTER TABLE pairings ADD COLUMN proof_pubkey BLOB;
    CREATE TABLE refresh_families (
        id             TEXT PRIMARY KEY,
        account_id     TEXT NOT NULL REFERENCES accounts(id) ON DELETE CASCADE,
        device_id      TEXT NOT NULL UNIQUE REFERENCES devices(id) ON DELETE CASCADE,
        created_at     INTEGER NOT NULL,
        last_used_at   INTEGER NOT NULL,
        rotated_at     INTEGER NOT NULL,
        prev_hash      BLOB,
        revoked_at     INTEGER,
        revoked_reason TEXT CHECK (revoked_reason IN ('reuse', 'idle', 'device', 'logout'))
    );
    CREATE INDEX refresh_families_account ON refresh_families(account_id);
    CREATE TABLE refresh_tokens (
        token_hash BLOB PRIMARY KEY,
        family_id  TEXT NOT NULL REFERENCES refresh_families(id) ON DELETE CASCADE,
        issued_at  INTEGER NOT NULL,
        used_at    INTEGER
    );
    CREATE INDEX refresh_tokens_family ON refresh_tokens(family_id);
    CREATE UNIQUE INDEX refresh_tokens_live ON refresh_tokens(family_id) WHERE used_at IS NULL;
    CREATE TABLE proof_nonces (
        nonce      BLOB PRIMARY KEY,
        expires_at INTEGER NOT NULL
    );
    ALTER TABLE sessions ADD COLUMN family_id TEXT REFERENCES refresh_families(id) ON DELETE CASCADE;
    CREATE INDEX sessions_family ON sessions(family_id);
    "#,
    // 5 (Lot 4): profile (avatar descriptor, status text), message keys of the desktops
    // (TKK1, signed by the device key), the mailbox of sealed messages (TKM1, one row per
    // recipient device) and files shared through the server (encrypted chunks).
    r#"
    ALTER TABLE accounts ADD COLUMN avatar TEXT;
    ALTER TABLE accounts ADD COLUMN status_text TEXT;
    ALTER TABLE accounts ADD COLUMN status_until INTEGER;
    CREATE TABLE msg_keys (
        device_id  TEXT NOT NULL REFERENCES devices(id) ON DELETE CASCADE,
        account_id TEXT NOT NULL REFERENCES accounts(id) ON DELETE CASCADE,
        epoch      INTEGER NOT NULL,
        body       TEXT NOT NULL,
        not_after  INTEGER NOT NULL,
        created_at INTEGER NOT NULL,
        PRIMARY KEY (device_id, epoch)
    );
    CREATE INDEX msg_keys_account ON msg_keys(account_id);
    CREATE TABLE mailbox (
        seq          INTEGER PRIMARY KEY AUTOINCREMENT,
        to_device    TEXT NOT NULL REFERENCES devices(id) ON DELETE CASCADE,
        to_account   TEXT NOT NULL REFERENCES accounts(id) ON DELETE CASCADE,
        from_account TEXT NOT NULL REFERENCES accounts(id) ON DELETE CASCADE,
        from_device  TEXT NOT NULL,
        msg_id       TEXT NOT NULL,
        body         BLOB NOT NULL,
        created_at   INTEGER NOT NULL,
        expires_at   INTEGER NOT NULL,
        UNIQUE (to_device, msg_id)
    );
    CREATE INDEX mailbox_from ON mailbox(from_account, msg_id);
    CREATE INDEX mailbox_pair ON mailbox(to_account, from_account);
    CREATE INDEX mailbox_expires ON mailbox(expires_at);
    CREATE TABLE shares (
        id           TEXT PRIMARY KEY,
        from_account TEXT NOT NULL REFERENCES accounts(id) ON DELETE CASCADE,
        to_account   TEXT NOT NULL REFERENCES accounts(id) ON DELETE CASCADE,
        size         INTEGER NOT NULL,
        chunks       INTEGER NOT NULL,
        state        TEXT NOT NULL CHECK (state IN ('uploading', 'ready')),
        created_at   INTEGER NOT NULL,
        expires_at   INTEGER NOT NULL
    );
    CREATE INDEX shares_from ON shares(from_account);
    CREATE INDEX shares_to ON shares(to_account);
    CREATE TABLE share_chunks (
        share_id TEXT NOT NULL REFERENCES shares(id) ON DELETE CASCADE,
        n        INTEGER NOT NULL,
        data     BLOB NOT NULL,
        PRIMARY KEY (share_id, n)
    );
    "#,
    // 6 (Lot 4, Dev channel): relayed TekSpace rooms. The tables always exist; the routes
    // only answer when `TEKCONNECT_ROOMS=1`.
    r#"
    CREATE TABLE rooms (
        id         TEXT PRIMARY KEY,
        owner      TEXT NOT NULL REFERENCES accounts(id) ON DELETE CASCADE,
        created_at INTEGER NOT NULL,
        active_at  INTEGER NOT NULL
    );
    CREATE INDEX rooms_owner ON rooms(owner);
    CREATE TABLE room_members (
        room_id    TEXT NOT NULL REFERENCES rooms(id) ON DELETE CASCADE,
        account_id TEXT NOT NULL REFERENCES accounts(id) ON DELETE CASCADE,
        added_at   INTEGER NOT NULL,
        PRIMARY KEY (room_id, account_id)
    );
    CREATE INDEX room_members_account ON room_members(account_id);
    "#,
];

fn configure(conn: &Connection, wal: bool) -> rusqlite::Result<()> {
    if wal {
        let mode: String = conn.query_row("PRAGMA journal_mode = WAL", [], |r| r.get(0))?;
        if !mode.eq_ignore_ascii_case("wal") {
            return Err(rusqlite::Error::InvalidQuery);
        }
        conn.execute_batch("PRAGMA synchronous = NORMAL;")?;
    }
    // secure_delete: deleted rows are overwritten, so a removed account or sync copy
    // does not linger in free pages.
    conn.execute_batch("PRAGMA foreign_keys = ON; PRAGMA busy_timeout = 5000; PRAGMA secure_delete = ON;")
}

pub fn migrate(conn: &mut Connection) -> rusqlite::Result<()> {
    let current: i64 = conn.query_row("PRAGMA user_version", [], |r| r.get(0))?;
    for (i, sql) in MIGRATIONS.iter().enumerate().skip(current.max(0) as usize) {
        let tx = conn.transaction()?;
        tx.execute_batch(sql)?;
        tx.execute_batch(&format!("PRAGMA user_version = {}", i + 1))?;
        tx.commit()?;
    }
    Ok(())
}

/// Opens (or creates) the database file: folder 0700, file 0600, WAL, migrations.
pub fn open(path: &Path) -> rusqlite::Result<Connection> {
    if let Some(dir) = path.parent().filter(|d| !d.as_os_str().is_empty()) {
        std::fs::create_dir_all(dir).map_err(|_| rusqlite::Error::InvalidPath(dir.to_path_buf()))?;
        restrict(dir, 0o700);
    }
    let mut conn = Connection::open(path)?;
    restrict(path, 0o600);
    configure(&conn, true)?;
    migrate(&mut conn)?;
    Ok(conn)
}

/// Caps the database file at about `bytes` (SQLite `max_page_count`): past it, a write that
/// needs a new page fails with `SQLITE_FULL` (507 `storage_full` for the client) instead of
/// filling the disk. A database already larger keeps its size as the cap.
pub fn limit_size(conn: &Connection, bytes: u64) -> rusqlite::Result<u64> {
    let page: u64 = conn.query_row("PRAGMA page_size", [], |r| r.get(0))?;
    let pages = (bytes / page.max(512)).max(1);
    conn.query_row(&format!("PRAGMA max_page_count = {pages}"), [], |r| r.get(0))
}

pub fn open_memory() -> rusqlite::Result<Connection> {
    let mut conn = Connection::open_in_memory()?;
    configure(&conn, false)?;
    migrate(&mut conn)?;
    Ok(conn)
}

#[cfg(unix)]
fn restrict(path: &Path, mode: u32) {
    use std::os::unix::fs::PermissionsExt;
    let _ = std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode));
}

#[cfg(not(unix))]
fn restrict(_path: &Path, _mode: u32) {}

/// One connection behind a lock, used from blocking threads.
#[derive(Clone)]
pub struct Db(Arc<Mutex<Connection>>);

impl Db {
    pub fn new(conn: Connection) -> Self {
        Self(Arc::new(Mutex::new(conn)))
    }

    pub async fn call<F, R>(&self, f: F) -> ApiResult<R>
    where
        F: FnOnce(&mut Connection) -> ApiResult<R> + Send + 'static,
        R: Send + 'static,
    {
        let db = self.0.clone();
        tokio::task::spawn_blocking(move || {
            let mut conn = db.lock().unwrap_or_else(|p| p.into_inner());
            f(&mut conn)
        })
        .await
        .map_err(|_| ApiError::Internal("database task failed".into()))?
    }

    /// Direct access for tests and maintenance.
    pub fn with<R>(&self, f: impl FnOnce(&mut Connection) -> R) -> R {
        let mut conn = self.0.lock().unwrap_or_else(|p| p.into_inner());
        f(&mut conn)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A database created by phase A (migration 1 only) keeps its rows, and its live
    /// sessions get the 90-day absolute limit counted from their creation.
    #[test]
    fn migration_2_upgrades_a_phase_a_database() {
        let mut c = Connection::open_in_memory().unwrap();
        configure(&c, false).unwrap();
        c.execute_batch(MIGRATIONS[0]).unwrap();
        c.execute_batch("PRAGMA user_version = 1").unwrap();
        c.execute_batch(
            "INSERT INTO accounts (id, pubkey, created_at) VALUES ('a', x'01', 10);
             INSERT INTO devices (id, account_id, kind, name, pubkey, created_at) VALUES ('d', 'a', 'desktop', 'P', x'01', 10);
             INSERT INTO sessions (token_hash, account_id, device_id, scope, created_at, expires_at) VALUES (x'02', 'a', 'd', 'full', 100, 200);",
        )
        .unwrap();
        migrate(&mut c).unwrap();
        let v: i64 = c.query_row("PRAGMA user_version", [], |r| r.get(0)).unwrap();
        assert_eq!(v as usize, MIGRATIONS.len());
        let abs: i64 = c.query_row("SELECT absolute_expires_at FROM sessions", [], |r| r.get(0)).unwrap();
        assert_eq!(abs, 100 + 90 * 24 * 3600);
        let presence: i64 = c.query_row("SELECT presence_read FROM devices", [], |r| r.get(0)).unwrap();
        assert_eq!(presence, 0, "presence stays off until the user turns it on");
        let rec: Option<Vec<u8>> = c.query_row("SELECT recovery_pubkey FROM accounts", [], |r| r.get(0)).unwrap();
        assert!(rec.is_none());
    }

    /// A phase B2 database (migrations 1 to 3) keeps its devices and live sessions: they
    /// become legacy sessions (no family), phones without a proof key, 90 idle days.
    #[test]
    fn migration_4_upgrades_a_phase_b2_database() {
        let mut c = Connection::open_in_memory().unwrap();
        configure(&c, false).unwrap();
        for m in &MIGRATIONS[..3] {
            c.execute_batch(m).unwrap();
        }
        c.execute_batch("PRAGMA user_version = 3").unwrap();
        c.execute_batch(
            "INSERT INTO accounts (id, pubkey, created_at) VALUES ('a', x'01', 10);
             INSERT INTO devices (id, account_id, kind, name, pubkey, created_at) VALUES ('d', 'a', 'desktop', 'P', x'01', 10);
             INSERT INTO devices (id, account_id, kind, name, pubkey, created_at) VALUES ('m', 'a', 'mobile', 'T', x'04', 10);
             INSERT INTO sessions (token_hash, account_id, device_id, scope, created_at, expires_at, absolute_expires_at)
               VALUES (x'02', 'a', 'm', 'sync_read', 100, 200, 300);
             INSERT INTO pairings (id, account_id, created_at, expires_at) VALUES ('p', 'a', 10, 20);",
        )
        .unwrap();
        migrate(&mut c).unwrap();
        let v: i64 = c.query_row("PRAGMA user_version", [], |r| r.get(0)).unwrap();
        assert_eq!(v as usize, MIGRATIONS.len());
        let idle: i64 = c.query_row("SELECT phone_idle_days FROM accounts", [], |r| r.get(0)).unwrap();
        assert_eq!(idle, 90);
        let (proof, family, n): (Option<Vec<u8>>, Option<String>, i64) = c
            .query_row(
                "SELECT d.proof_pubkey, s.family_id, (SELECT COUNT(*) FROM devices) FROM devices d JOIN sessions s ON s.device_id = d.id",
                [],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .unwrap();
        assert!(proof.is_none() && family.is_none());
        assert_eq!(n, 2);
        // The new constraints hold.
        assert!(c.execute("UPDATE accounts SET phone_idle_days = 45", []).is_err());
        c.execute_batch(
            "INSERT INTO refresh_families (id, account_id, device_id, created_at, last_used_at, rotated_at) VALUES ('f', 'a', 'm', 1, 1, 1);
             INSERT INTO refresh_tokens (token_hash, family_id, issued_at) VALUES (x'10', 'f', 1);",
        )
        .unwrap();
        assert!(c.execute("INSERT INTO refresh_tokens (token_hash, family_id, issued_at) VALUES (x'11', 'f', 2)", []).is_err(), "one live token");
        assert!(
            c.execute("INSERT INTO refresh_families (id, account_id, device_id, created_at, last_used_at, rotated_at) VALUES ('g', 'a', 'm', 1, 1, 1)", [])
                .is_err(),
            "one family per phone"
        );
        // The phone's removal takes its family and tokens with it.
        c.execute("DELETE FROM devices WHERE id = 'm'", []).unwrap();
        let left: i64 = c.query_row("SELECT (SELECT COUNT(*) FROM refresh_families) + (SELECT COUNT(*) FROM refresh_tokens)", [], |r| r.get(0)).unwrap();
        assert_eq!(left, 0);
    }

    /// A Lot 3b database (migrations 1 to 4) keeps its accounts and devices; the profile
    /// starts empty and the new tables follow the account and the device (cascade).
    #[test]
    fn migration_5_upgrades_a_lot_3b_database() {
        let mut c = Connection::open_in_memory().unwrap();
        configure(&c, false).unwrap();
        for m in &MIGRATIONS[..4] {
            c.execute_batch(m).unwrap();
        }
        c.execute_batch("PRAGMA user_version = 4").unwrap();
        c.execute_batch(
            "INSERT INTO accounts (id, pubkey, display_name, created_at) VALUES ('a', x'01', 'Alice', 10), ('b', x'02', 'Bob', 10);
             INSERT INTO devices (id, account_id, kind, name, pubkey, created_at) VALUES ('d', 'a', 'desktop', 'P', x'01', 10);
             INSERT INTO devices (id, account_id, kind, name, pubkey, created_at) VALUES ('e', 'b', 'desktop', 'Q', x'02', 10);",
        )
        .unwrap();
        migrate(&mut c).unwrap();
        let v: i64 = c.query_row("PRAGMA user_version", [], |r| r.get(0)).unwrap();
        assert_eq!(v as usize, MIGRATIONS.len());
        let (name, avatar, text, until): (String, Option<String>, Option<String>, Option<i64>) = c
            .query_row("SELECT display_name, avatar, status_text, status_until FROM accounts WHERE id = 'a'", [], |r| {
                Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?))
            })
            .unwrap();
        assert_eq!(name, "Alice");
        assert!(avatar.is_none() && text.is_none() && until.is_none());
        c.execute_batch(
            "INSERT INTO msg_keys (device_id, account_id, epoch, body, not_after, created_at) VALUES ('d', 'a', 1, '{}', 99, 1);
             INSERT INTO mailbox (to_device, to_account, from_account, from_device, msg_id, body, created_at, expires_at)
               VALUES ('d', 'a', 'b', 'e', 'm1', x'00', 1, 2);
             INSERT INTO shares (id, from_account, to_account, size, chunks, state, created_at, expires_at)
               VALUES ('s', 'b', 'a', 1, 1, 'uploading', 1, 2);
             INSERT INTO share_chunks (share_id, n, data) VALUES ('s', 0, x'00');",
        )
        .unwrap();
        // One message id per recipient device; a share state is one of two.
        assert!(c
            .execute("INSERT INTO mailbox (to_device, to_account, from_account, from_device, msg_id, body, created_at, expires_at) VALUES ('d', 'a', 'b', 'e', 'm1', x'00', 1, 2)", [])
            .is_err());
        assert!(c.execute("UPDATE shares SET state = 'open'", []).is_err());
        // The device's removal takes its keys and its mailbox; the account's takes the rest.
        c.execute("DELETE FROM devices WHERE id = 'd'", []).unwrap();
        let left: i64 = c.query_row("SELECT (SELECT COUNT(*) FROM msg_keys) + (SELECT COUNT(*) FROM mailbox)", [], |r| r.get(0)).unwrap();
        assert_eq!(left, 0);
        c.execute("DELETE FROM accounts WHERE id = 'b'", []).unwrap();
        let left: i64 = c.query_row("SELECT (SELECT COUNT(*) FROM shares) + (SELECT COUNT(*) FROM share_chunks)", [], |r| r.get(0)).unwrap();
        assert_eq!(left, 0);
    }

    /// A database at migration 5 gets the room tables, which follow their owner and members.
    #[test]
    fn migration_6_adds_rooms_to_a_lot_4_database() {
        let mut c = Connection::open_in_memory().unwrap();
        configure(&c, false).unwrap();
        for m in &MIGRATIONS[..5] {
            c.execute_batch(m).unwrap();
        }
        c.execute_batch("PRAGMA user_version = 5").unwrap();
        c.execute_batch(
            "INSERT INTO accounts (id, pubkey, created_at, avatar) VALUES ('a', x'01', 10, 's1h2'), ('b', x'02', 10, NULL);",
        )
        .unwrap();
        migrate(&mut c).unwrap();
        let v: i64 = c.query_row("PRAGMA user_version", [], |r| r.get(0)).unwrap();
        assert_eq!(v as usize, MIGRATIONS.len());
        let avatar: String = c.query_row("SELECT avatar FROM accounts WHERE id = 'a'", [], |r| r.get(0)).unwrap();
        assert_eq!(avatar, "s1h2");
        c.execute_batch(
            "INSERT INTO rooms (id, owner, created_at, active_at) VALUES ('r', 'a', 1, 1);
             INSERT INTO room_members (room_id, account_id, added_at) VALUES ('r', 'b', 1);",
        )
        .unwrap();
        assert!(c.execute("INSERT INTO room_members (room_id, account_id, added_at) VALUES ('r', 'b', 2)", []).is_err());
        c.execute("DELETE FROM accounts WHERE id = 'b'", []).unwrap();
        let n: i64 = c.query_row("SELECT COUNT(*) FROM room_members", [], |r| r.get(0)).unwrap();
        assert_eq!(n, 0, "a member's deletion leaves the room");
        c.execute("INSERT INTO accounts (id, pubkey, created_at) VALUES ('b', x'02', 10)", []).unwrap();
        c.execute("INSERT INTO room_members (room_id, account_id, added_at) VALUES ('r', 'b', 3)", []).unwrap();
        c.execute("DELETE FROM accounts WHERE id = 'a'", []).unwrap();
        let n: i64 = c.query_row("SELECT (SELECT COUNT(*) FROM rooms) + (SELECT COUNT(*) FROM room_members)", [], |r| r.get(0)).unwrap();
        assert_eq!(n, 0, "the owner's deletion takes the room and its members");
    }

    #[test]
    fn migrations_apply_once_and_wal_is_on() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("sub/t.db");
        {
            let conn = open(&path).unwrap();
            let v: i64 = conn.query_row("PRAGMA user_version", [], |r| r.get(0)).unwrap();
            assert_eq!(v as usize, MIGRATIONS.len());
            let mode: String = conn.query_row("PRAGMA journal_mode", [], |r| r.get(0)).unwrap();
            assert_eq!(mode, "wal");
            let fk: i64 = conn.query_row("PRAGMA foreign_keys", [], |r| r.get(0)).unwrap();
            assert_eq!(fk, 1);
        }
        // Reopening does not re-run anything.
        let conn = open(&path).unwrap();
        let v: i64 = conn.query_row("PRAGMA user_version", [], |r| r.get(0)).unwrap();
        assert_eq!(v as usize, MIGRATIONS.len());
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(&path).unwrap().permissions().mode() & 0o777;
            assert_eq!(mode, 0o600);
            let dmode = std::fs::metadata(path.parent().unwrap()).unwrap().permissions().mode() & 0o777;
            assert_eq!(dmode, 0o700);
        }
    }
}
