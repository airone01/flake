//! Accounts and login sessions, in SQLite.

use std::{path::Path, sync::Mutex};

use anyhow::{Context as _, Result};
use rusqlite::{Connection, OptionalExtension as _, params};
use sha2::{Digest as _, Sha256};

/// Bump when adding a migration below.
const SCHEMA_VERSION: i32 = 1;

const MIGRATIONS: &[&str] = &[
    // 1: GitHub accounts and sessions
    "
    CREATE TABLE users (
        id          INTEGER PRIMARY KEY,
        github_id   INTEGER NOT NULL UNIQUE,
        login       TEXT NOT NULL,
        name        TEXT,
        avatar_url  TEXT NOT NULL,
        created     INTEGER NOT NULL,
        last_login  INTEGER NOT NULL
    );
    CREATE TABLE sessions (
        token_hash  TEXT PRIMARY KEY,
        user_id     INTEGER NOT NULL REFERENCES users (id) ON DELETE CASCADE,
        csrf        TEXT NOT NULL,
        created     INTEGER NOT NULL,
        expires     INTEGER NOT NULL
    );
    CREATE INDEX sessions_user ON sessions (user_id);
    ",
];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct User {
    pub id: i64,
    pub github_id: i64,
    pub login: String,
    pub name: Option<String>,
    pub avatar_url: String,
    /// Unix seconds
    pub created: i64,
    pub last_login: i64,
}

/// A profile as GitHub returns it.
#[derive(Debug, Clone, serde::Deserialize)]
pub struct GitHubProfile {
    pub id: i64,
    pub login: String,
    pub name: Option<String>,
    pub avatar_url: String,
}

/// A session as given to the browser. Only its hash is stored.
pub struct NewSession {
    pub token: String,
    pub csrf: String,
}

pub struct Db(Mutex<Connection>);

/// 32 random bytes, hex encoded.
pub fn random_token() -> String {
    let mut bytes = [0u8; 32];
    getrandom::fill(&mut bytes).expect("no system randomness");
    hex::encode(bytes)
}

fn hash_token(token: &str) -> String {
    hex::encode(Sha256::digest(token.as_bytes()))
}

impl Db {
    pub fn open(path: &Path) -> Result<Self> {
        let conn = Connection::open(path)
            .with_context(|| format!("Failed to open database '{}'", path.display()))?;
        Self::init(conn)
    }

    #[cfg(test)]
    pub fn in_memory() -> Result<Self> {
        Self::init(Connection::open_in_memory()?)
    }

    fn init(conn: Connection) -> Result<Self> {
        conn.execute_batch("PRAGMA foreign_keys = ON; PRAGMA journal_mode = WAL;")?;
        let version: i32 = conn.query_row("PRAGMA user_version", [], |r| r.get(0))?;
        for (i, migration) in MIGRATIONS.iter().enumerate().skip(version as usize) {
            conn.execute_batch(&format!(
                "BEGIN; {migration} PRAGMA user_version = {}; COMMIT;",
                i + 1
            ))
            .with_context(|| format!("Database migration {} failed", i + 1))?;
        }
        debug_assert_eq!(MIGRATIONS.len(), SCHEMA_VERSION as usize);
        Ok(Self(Mutex::new(conn)))
    }

    fn conn(&self) -> std::sync::MutexGuard<'_, Connection> {
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Creates the account on first login, or refreshes its profile.
    pub fn upsert_github_user(&self, p: &GitHubProfile, now: i64) -> Result<User> {
        let conn = self.conn();
        conn.execute(
            "INSERT INTO users (github_id, login, name, avatar_url, created, last_login)
             VALUES (?1, ?2, ?3, ?4, ?5, ?5)
             ON CONFLICT (github_id) DO UPDATE SET
                login = excluded.login, name = excluded.name,
                avatar_url = excluded.avatar_url, last_login = excluded.last_login",
            params![p.id, p.login, p.name, p.avatar_url, now],
        )?;
        let user = conn.query_row(
            "SELECT id, github_id, login, name, avatar_url, created, last_login
             FROM users WHERE github_id = ?1",
            [p.id],
            row_to_user,
        )?;
        Ok(user)
    }

    pub fn create_session(&self, user_id: i64, now: i64, ttl: i64) -> Result<NewSession> {
        let session = NewSession {
            token: random_token(),
            csrf: random_token(),
        };
        self.conn().execute(
            "INSERT INTO sessions (token_hash, user_id, csrf, created, expires)
             VALUES (?1, ?2, ?3, ?4, ?5)",
            params![
                hash_token(&session.token),
                user_id,
                session.csrf,
                now,
                now + ttl
            ],
        )?;
        Ok(session)
    }

    /// The user and CSRF token of a valid session.
    pub fn session(&self, token: &str, now: i64) -> Result<Option<(User, String)>> {
        Ok(self
            .conn()
            .query_row(
                "SELECT u.id, u.github_id, u.login, u.name, u.avatar_url, u.created, u.last_login, s.csrf
                 FROM sessions s JOIN users u ON u.id = s.user_id
                 WHERE s.token_hash = ?1 AND s.expires > ?2",
                params![hash_token(token), now],
                |r| Ok((row_to_user(r)?, r.get(7)?)),
            )
            .optional()?)
    }

    pub fn delete_session(&self, token: &str) -> Result<()> {
        self.conn().execute(
            "DELETE FROM sessions WHERE token_hash = ?1",
            [hash_token(token)],
        )?;
        Ok(())
    }

    /// Signs a user out everywhere. Returns how many sessions ended.
    pub fn delete_user_sessions(&self, user_id: i64) -> Result<usize> {
        Ok(self
            .conn()
            .execute("DELETE FROM sessions WHERE user_id = ?1", [user_id])?)
    }

    pub fn count_sessions(&self, user_id: i64, now: i64) -> Result<i64> {
        Ok(self.conn().query_row(
            "SELECT count(*) FROM sessions WHERE user_id = ?1 AND expires > ?2",
            params![user_id, now],
            |r| r.get(0),
        )?)
    }

    /// Deletes the account; its sessions go with it.
    pub fn delete_user(&self, user_id: i64) -> Result<()> {
        self.conn()
            .execute("DELETE FROM users WHERE id = ?1", [user_id])?;
        Ok(())
    }

    pub fn purge_expired_sessions(&self, now: i64) -> Result<usize> {
        Ok(self
            .conn()
            .execute("DELETE FROM sessions WHERE expires <= ?1", [now])?)
    }
}

fn row_to_user(r: &rusqlite::Row) -> rusqlite::Result<User> {
    Ok(User {
        id: r.get(0)?,
        github_id: r.get(1)?,
        login: r.get(2)?,
        name: r.get(3)?,
        avatar_url: r.get(4)?,
        created: r.get(5)?,
        last_login: r.get(6)?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn profile(login: &str) -> GitHubProfile {
        GitHubProfile {
            id: 1,
            login: login.into(),
            name: Some("R".into()),
            avatar_url: "https://avatars.githubusercontent.com/u/1".into(),
        }
    }

    #[test]
    fn accounts_and_sessions() {
        let db = Db::in_memory().unwrap();

        let user = db.upsert_github_user(&profile("old"), 100).unwrap();
        // Logging in again updates the profile, keeps the account
        let again = db.upsert_github_user(&profile("renamed"), 200).unwrap();
        assert_eq!(
            (again.id, again.created, again.last_login),
            (user.id, 100, 200)
        );
        assert_eq!(again.login, "renamed");

        let s = db.create_session(user.id, 1000, 60).unwrap();
        let (found, csrf) = db.session(&s.token, 1030).unwrap().unwrap();
        assert_eq!((found.id, csrf), (user.id, s.csrf.clone()));
        assert!(db.session(&s.token, 1061).unwrap().is_none(), "expired");
        assert!(db.session("forged", 1030).unwrap().is_none());

        let other = db.create_session(user.id, 1000, 60).unwrap();
        assert_eq!(db.count_sessions(user.id, 1030).unwrap(), 2);
        db.delete_session(&s.token).unwrap();
        assert!(db.session(&s.token, 1030).unwrap().is_none());
        assert_eq!(db.delete_user_sessions(user.id).unwrap(), 1);
        assert!(db.session(&other.token, 1030).unwrap().is_none());

        // Deleting the account removes its sessions
        let s = db.create_session(user.id, 1000, 60).unwrap();
        db.delete_user(user.id).unwrap();
        assert!(db.session(&s.token, 1030).unwrap().is_none());
        assert_eq!(db.count_sessions(user.id, 1030).unwrap(), 0);
    }

    #[test]
    fn tokens_are_stored_hashed() {
        let db = Db::in_memory().unwrap();
        let user = db.upsert_github_user(&profile("u"), 0).unwrap();
        let s = db.create_session(user.id, 0, 60).unwrap();
        let stored: String = db
            .conn()
            .query_row("SELECT token_hash FROM sessions", [], |r| r.get(0))
            .unwrap();
        assert_ne!(stored, s.token);
        assert_eq!(stored, hash_token(&s.token));
    }

    #[test]
    fn reopening_keeps_data() {
        let dir = tempdir::TempDir::new("lstr-db").unwrap();
        let path = dir.path().join("lstr.db");
        let id = Db::open(&path)
            .unwrap()
            .upsert_github_user(&profile("u"), 0)
            .unwrap()
            .id;
        let db = Db::open(&path).unwrap();
        assert_eq!(db.upsert_github_user(&profile("u"), 1).unwrap().id, id);
    }
}
