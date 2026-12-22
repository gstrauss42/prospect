//! SQLite: one connection per thread (opened lazily), WAL, foreign keys, a 5 s busy timeout, and
//! idempotent migrations tracked in `meta.schema_version`. The schema is the data model in
//! docs/ARCHITECTURE.md for the business edition (one account = one business: `business_name`,
//! `website`, `intel_json`, `ai_json`; connector tables) plus indexes; one partial unique index
//! enforces "one active run per account" in the database itself. Secrets (Bedrock keys in
//! `ai_json`, connector credentials, OAuth verifiers) are stored sealed by the vault only.

use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::OnceLock;
use std::time::Duration;

use rusqlite::{Connection, ErrorCode, OptionalExtension, Transaction, TransactionBehavior};

pub use rusqlite::Error;
pub type Result<T> = rusqlite::Result<T>;

static PATH: OnceLock<PathBuf> = OnceLock::new();

thread_local! {
    static CONN: RefCell<Option<Rc<Connection>>> = const { RefCell::new(None) };
}

/// Remember where the database lives, open it and bring the schema up to date.
pub fn init(path: PathBuf) -> Result<()> {
    let _ = PATH.set(path);
    migrate(&*conn()?)
}

/// This thread's connection, opened on first use.
pub fn conn() -> Result<Rc<Connection>> {
    CONN.with(|cell| {
        if let Some(c) = cell.borrow().as_ref() {
            return Ok(Rc::clone(c));
        }
        let c = Rc::new(open()?);
        *cell.borrow_mut() = Some(Rc::clone(&c));
        Ok(c)
    })
}

/// secure_delete overwrites what is deleted: without it the text of a deleted account stays
/// readable in the file until the space is used again.
const SETTINGS: &str = "PRAGMA synchronous=NORMAL; PRAGMA foreign_keys=ON; PRAGMA cache_size=-1024; PRAGMA temp_store=MEMORY; PRAGMA secure_delete=ON;";

fn open() -> Result<Connection> {
    let path = PATH
        .get()
        .ok_or_else(|| Error::InvalidPath("the database path isn't set".into()))?;
    let c = Connection::open(path)?;
    c.busy_timeout(Duration::from_secs(5))?;
    let _mode: String = c.query_row("PRAGMA journal_mode=WAL", [], |r| r.get(0))?;
    // NORMAL is durable enough with WAL (a power cut can lose the last transactions, never
    // corrupt), a small page cache per connection keeps memory low with many threads.
    c.execute_batch(SETTINGS)?;
    Ok(c)
}

/// A write transaction that takes the write lock up front (`BEGIN IMMEDIATE`), so concurrent
/// writers wait for each other (busy timeout) instead of failing with SQLITE_BUSY mid-way.
/// Rolls back when dropped without `commit()`, including on panic.
pub fn write_tx(c: &Connection) -> Result<Transaction<'_>> {
    Transaction::new_unchecked(c, TransactionBehavior::Immediate)
}

/// True for a UNIQUE/CHECK/foreign-key violation.
pub fn is_constraint(e: &Error) -> bool {
    e.sqlite_error_code() == Some(ErrorCode::ConstraintViolation)
}

/// True when the database answers (for /healthz).
pub fn healthy() -> bool {
    conn()
        .and_then(|c| c.query_row("SELECT 1", [], |r| r.get::<_, i64>(0)))
        .is_ok()
}

const SCHEMA_V1: &str = r#"
CREATE TABLE IF NOT EXISTS users(
  id INTEGER PRIMARY KEY,
  email TEXT NOT NULL UNIQUE COLLATE NOCASE,
  password_hash TEXT NOT NULL,
  business_name TEXT NOT NULL,
  website TEXT NOT NULL DEFAULT '',
  created_at INTEGER NOT NULL,
  onboarding TEXT NOT NULL DEFAULT 'researching',
  profile_json TEXT NOT NULL DEFAULT '{}',
  intel_json TEXT,
  theme_json TEXT,
  ai_json TEXT,
  frequency TEXT NOT NULL DEFAULT 'weekly',
  email_digest INTEGER NOT NULL DEFAULT 1,
  next_run_at INTEGER,
  last_run_at INTEGER,
  last_ip TEXT
);
CREATE INDEX IF NOT EXISTS users_due ON users(next_run_at) WHERE next_run_at IS NOT NULL;

CREATE TABLE IF NOT EXISTS sessions(
  token_hash TEXT PRIMARY KEY,
  user_id INTEGER NOT NULL REFERENCES users(id) ON DELETE CASCADE,
  created_at INTEGER NOT NULL,
  expires_at INTEGER NOT NULL,
  last_seen_at INTEGER NOT NULL
);
CREATE INDEX IF NOT EXISTS sessions_user ON sessions(user_id);
CREATE INDEX IF NOT EXISTS sessions_expiry ON sessions(expires_at);

CREATE TABLE IF NOT EXISTS password_resets(
  token_hash TEXT PRIMARY KEY,
  user_id INTEGER NOT NULL REFERENCES users(id) ON DELETE CASCADE,
  expires_at INTEGER NOT NULL,
  used INTEGER NOT NULL DEFAULT 0
);
CREATE INDEX IF NOT EXISTS password_resets_user ON password_resets(user_id);

CREATE TABLE IF NOT EXISTS runs(
  id INTEGER PRIMARY KEY,
  user_id INTEGER NOT NULL REFERENCES users(id) ON DELETE CASCADE,
  kind TEXT NOT NULL,
  status TEXT NOT NULL,
  trigger TEXT NOT NULL,
  attempts INTEGER NOT NULL DEFAULT 0,
  created_at INTEGER NOT NULL,
  started_at INTEGER,
  finished_at INTEGER,
  progress_json TEXT,
  log_json TEXT,
  stats_json TEXT,
  input_json TEXT,
  error TEXT
);
CREATE INDEX IF NOT EXISTS runs_user ON runs(user_id, kind, status);
CREATE INDEX IF NOT EXISTS runs_status ON runs(status);
CREATE INDEX IF NOT EXISTS runs_finished ON runs(finished_at);
CREATE UNIQUE INDEX IF NOT EXISTS runs_one_active ON runs(user_id) WHERE status IN ('queued', 'running');

CREATE TABLE IF NOT EXISTS opportunities(
  id INTEGER PRIMARY KEY,
  user_id INTEGER NOT NULL REFERENCES users(id) ON DELETE CASCADE,
  url_key TEXT NOT NULL,
  data_json TEXT NOT NULL,
  score INTEGER NOT NULL,
  category TEXT NOT NULL,
  deadline TEXT,
  status TEXT NOT NULL DEFAULT 'active',
  vote INTEGER NOT NULL DEFAULT 0,
  first_seen_run INTEGER,
  last_seen_run INTEGER,
  first_seen_at INTEGER NOT NULL,
  last_seen_at INTEGER NOT NULL,
  updated_at INTEGER NOT NULL,
  UNIQUE(user_id, url_key)
);
CREATE INDEX IF NOT EXISTS opportunities_user_status ON opportunities(user_id, status);

CREATE TABLE IF NOT EXISTS steering(
  id INTEGER PRIMARY KEY,
  user_id INTEGER NOT NULL REFERENCES users(id) ON DELETE CASCADE,
  text TEXT NOT NULL,
  created_at INTEGER NOT NULL
);
CREATE INDEX IF NOT EXISTS steering_user ON steering(user_id);

CREATE TABLE IF NOT EXISTS emails(
  id INTEGER PRIMARY KEY,
  user_id INTEGER REFERENCES users(id) ON DELETE CASCADE,
  kind TEXT NOT NULL,
  to_addr TEXT NOT NULL,
  subject TEXT NOT NULL,
  delivery TEXT,
  error TEXT,
  created_at INTEGER NOT NULL
);
CREATE INDEX IF NOT EXISTS emails_user ON emails(user_id);
CREATE INDEX IF NOT EXISTS emails_created ON emails(created_at);

CREATE TABLE IF NOT EXISTS oauth_states(
  state TEXT PRIMARY KEY,
  user_id INTEGER NOT NULL REFERENCES users(id) ON DELETE CASCADE,
  provider TEXT NOT NULL,
  verifier TEXT NOT NULL,
  expires_at INTEGER NOT NULL
);

CREATE TABLE IF NOT EXISTS connections(
  id INTEGER PRIMARY KEY,
  user_id INTEGER NOT NULL REFERENCES users(id) ON DELETE CASCADE,
  provider TEXT NOT NULL,
  credential TEXT NOT NULL,
  mode TEXT NOT NULL,
  enforcement TEXT NOT NULL,
  account_json TEXT NOT NULL DEFAULT '{}',
  status TEXT NOT NULL DEFAULT 'ok',
  error TEXT,
  connected_at INTEGER NOT NULL,
  last_used_at INTEGER,
  UNIQUE(user_id, provider)
);

CREATE TABLE IF NOT EXISTS audit_events(
  id INTEGER PRIMARY KEY,
  user_id INTEGER NOT NULL REFERENCES users(id) ON DELETE CASCADE,
  provider TEXT NOT NULL,
  action TEXT NOT NULL,
  method TEXT NOT NULL,
  target TEXT NOT NULL,
  status INTEGER NOT NULL,
  bytes INTEGER NOT NULL,
  ms INTEGER NOT NULL,
  at INTEGER NOT NULL,
  note TEXT NOT NULL DEFAULT ''
);
CREATE INDEX IF NOT EXISTS audit_events_user ON audit_events(user_id, id);
"#;

/// Each step runs once, in order; a database at version N skips steps 1..=N.
const MIGRATIONS: &[&str] = &[SCHEMA_V1, INDIVIDUALS_V2];

/// Individuals. Every account from before is a business and keeps every value it had.
const INDIVIDUALS_V2: &str = r#"
ALTER TABLE users ADD COLUMN kind TEXT NOT NULL DEFAULT 'business' CHECK (kind IN ('business', 'individual'));
ALTER TABLE users ADD COLUMN first_name TEXT NOT NULL DEFAULT '';
ALTER TABLE users ADD COLUMN guide_json TEXT;
ALTER TABLE users ADD COLUMN consent_json TEXT;
ALTER TABLE users ADD COLUMN seen_at INTEGER NOT NULL DEFAULT 0;
"#;

pub fn schema_version(c: &Connection) -> Result<i64> {
    let v: Option<String> = c
        .query_row(
            "SELECT value FROM meta WHERE key = 'schema_version'",
            [],
            |r| r.get(0),
        )
        .optional()?;
    Ok(v.and_then(|v| v.parse().ok()).unwrap_or(0))
}

fn migrate(c: &Connection) -> Result<()> {
    c.execute_batch("CREATE TABLE IF NOT EXISTS meta(key TEXT PRIMARY KEY, value TEXT)")?;
    for (i, sql) in MIGRATIONS.iter().enumerate() {
        let version = i as i64 + 1;
        if version <= schema_version(c)? {
            continue;
        }
        let tx = write_tx(c)?;
        // Another process may have taken this step while we waited for the lock.
        if version <= schema_version(&tx)? {
            continue;
        }
        tx.execute_batch(sql)?;
        tx.execute(
            "INSERT INTO meta(key, value) VALUES('schema_version', ?1) ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            [version.to_string()],
        )?;
        tx.commit()?;
    }
    Ok(())
}

/// SQL for the id of a new row of `table` ("users" or "runs"): one that no row had before. Left to
/// itself SQLite gives the id of a deleted last row to the next one, and a run that was still
/// stopping for a deleted account would then write into someone else's.
pub fn next_id(table: &str) -> String {
    format!(
        "(SELECT MAX(COALESCE((SELECT MAX(id) FROM {table}), 0), \
         COALESCE((SELECT CAST(value AS INTEGER) FROM meta WHERE key = 'last_id_{table}'), 0)) + 1)"
    )
}

/// Remember which ids were given out. Call it before deleting an account, whose rows may hold the
/// last ones.
pub fn keep_ids(c: &Connection) -> Result<()> {
    for table in ["users", "runs", "opportunities"] {
        c.execute(
            &format!(
                "INSERT INTO meta(key, value) VALUES('last_id_{table}', {} - 1) ON CONFLICT(key) DO UPDATE SET value = excluded.value",
                next_id(table)
            ),
            [],
        )?;
    }
    Ok(())
}

/// Deleted text stays readable in the write-ahead log until the log is emptied. Best effort: a
/// reader can hold it back, so the scheduler's sweep does it again.
pub fn forget(c: &Connection) {
    let busy = c.query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |r| {
        r.get::<_, i64>(0)
    });
    if busy != Ok(0) {
        debug!("the write-ahead log couldn't be emptied yet");
    }
}

/// An empty database for unit tests.
#[cfg(test)]
pub fn in_memory() -> Connection {
    let c = Connection::open_in_memory().unwrap();
    migrate(&c).unwrap();
    c
}

#[cfg(test)]
mod individuals_v2 {
    use super::*;

    fn v1_with_two_accounts() -> Connection {
        let c = Connection::open_in_memory().unwrap();
        c.execute_batch("CREATE TABLE meta(key TEXT PRIMARY KEY, value TEXT)")
            .unwrap();
        c.execute_batch(SCHEMA_V1).unwrap();
        c.execute_batch(
            "INSERT INTO meta VALUES('schema_version', '1');
             INSERT INTO users(email, password_hash, business_name, website, created_at) VALUES('a@acme.example', 'x', 'Acme', 'https://acme.example', 1);
             INSERT INTO users(email, password_hash, business_name, created_at, onboarding, profile_json, intel_json) VALUES('b@bolt.example', 'y', 'Bolt', 2, 'ready', '{\"headline\":\"Bolts\"}', '{}');",
        )
        .unwrap();
        c
    }

    fn old_columns(c: &Connection) -> Vec<String> {
        c.prepare("SELECT id || '|' || email || '|' || password_hash || '|' || business_name || '|' || website || '|' || created_at || '|' || onboarding || '|' || profile_json || '|' || COALESCE(intel_json, '-') || '|' || frequency || '|' || email_digest FROM users ORDER BY id")
            .unwrap()
            .query_map([], |r| r.get(0))
            .unwrap()
            .collect::<rusqlite::Result<_>>()
            .unwrap()
    }

    #[test]
    fn version_one_accounts_become_businesses_and_keep_everything() {
        let c = v1_with_two_accounts();
        let before = old_columns(&c);
        migrate(&c).unwrap();
        assert_eq!(schema_version(&c).unwrap(), 2);
        assert_eq!(old_columns(&c), before);
        let odd: i64 = c
            .query_row("SELECT COUNT(*) FROM users WHERE kind != 'business' OR first_name != '' OR guide_json IS NOT NULL OR consent_json IS NOT NULL OR seen_at != 0", [], |r| r.get(0))
            .unwrap();
        assert_eq!(odd, 0);
        assert!(c.execute("UPDATE users SET kind = 'robot'", []).is_err());
        migrate(&c).unwrap();
        assert_eq!(old_columns(&c), before, "running it again changes nothing");
    }
}

#[cfg(test)]
mod deletion {
    use super::*;

    #[test]
    fn a_deleted_account_leaves_nothing_in_the_file() {
        let dir = std::env::temp_dir().join(format!("prospect-deletion-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("t.db");
        let c = Connection::open(&path).unwrap();
        c.query_row("PRAGMA journal_mode=WAL", [], |r| r.get::<_, String>(0))
            .unwrap();
        c.execute_batch(SETTINGS).unwrap();
        migrate(&c).unwrap();
        let words = |i: i64| format!("private words {i} zebracorn");
        for i in 0..20 {
            c.execute(
                "INSERT INTO users(email, password_hash, business_name, created_at, profile_json) VALUES(?1, 'x', '', 1, ?2)",
                (format!("p{i}@mail.example"), words(i)),
            )
            .unwrap();
        }
        c.execute("DELETE FROM users WHERE id > 3", []).unwrap();
        c.query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |_| Ok(()))
            .unwrap();
        drop(c);
        let bytes = std::fs::read(&path).unwrap();
        let _ = std::fs::remove_dir_all(&dir);
        let there = |i: i64| {
            let w = words(i);
            bytes.windows(w.len()).any(|x| x == w.as_bytes())
        };
        assert!(there(0), "accounts that stay are still there");
        assert!((3..20).all(|i| !there(i)));
    }
}
