//! Accounts and login sessions, in SQLite.

use std::{path::Path, sync::Mutex};

use anyhow::{Context as _, Result};
use rusqlite::{Connection, OptionalExtension as _, params};
use sha2::{Digest as _, Sha256};

/// Bump when adding a migration below.
const SCHEMA_VERSION: i32 = 2;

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
    // 2: repositories, added by installing the GitHub App on them
    "
    CREATE TABLE installations (
        id          INTEGER PRIMARY KEY,
        account     TEXT NOT NULL,
        created     INTEGER NOT NULL
    );
    CREATE TABLE repos (
        id              INTEGER PRIMARY KEY,
        full_name       TEXT NOT NULL,
        private         INTEGER NOT NULL,
        installation_id INTEGER REFERENCES installations (id) ON DELETE SET NULL,
        requested_by    INTEGER,
        state           TEXT NOT NULL,
        paused          INTEGER NOT NULL DEFAULT 0,
        branch          TEXT,
        created         INTEGER NOT NULL
    );
    CREATE INDEX repos_requested_by ON repos (requested_by);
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

/// Whether LSTR builds a repository. Building runs its owner's Nix code,
/// so an admin approves each one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RepoState {
    Pending,
    Approved,
    Rejected,
}

impl RepoState {
    pub fn as_str(self) -> &'static str {
        match self {
            RepoState::Pending => "pending",
            RepoState::Approved => "approved",
            RepoState::Rejected => "rejected",
        }
    }

    fn parse(s: &str) -> Self {
        match s {
            "approved" => RepoState::Approved,
            "rejected" => RepoState::Rejected,
            _ => RepoState::Pending,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Repo {
    /// GitHub's id, which survives renames
    pub id: i64,
    /// `owner/name`
    pub full_name: String,
    pub private: bool,
    /// `None` once the app is uninstalled from it
    pub installation_id: Option<i64>,
    /// GitHub id of whoever installed the app on it, who can manage it
    pub requested_by: Option<i64>,
    pub state: RepoState,
    pub paused: bool,
    /// Branch whose pushes are built, `None` for the default branch
    pub branch: Option<String>,
    pub created: i64,
}

impl Repo {
    /// Whether webhooks for it start jobs.
    pub fn builds(&self) -> bool {
        self.state == RepoState::Approved
            && !self.paused
            && !self.private
            && self.installation_id.is_some()
    }
}

/// A repository as GitHub describes it in webhooks.
#[derive(Debug, Clone, PartialEq, Eq, serde::Deserialize)]
pub struct RepoInfo {
    pub id: i64,
    pub full_name: String,
    #[serde(default)]
    pub private: bool,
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

    pub fn upsert_installation(&self, id: i64, account: &str, now: i64) -> Result<()> {
        self.conn().execute(
            "INSERT INTO installations (id, account, created) VALUES (?1, ?2, ?3)
             ON CONFLICT (id) DO UPDATE SET account = excluded.account",
            params![id, account, now],
        )?;
        Ok(())
    }

    /// Forgets an installation. Its repositories stay, without one.
    pub fn delete_installation(&self, id: i64) -> Result<()> {
        self.conn()
            .execute("DELETE FROM installations WHERE id = ?1", [id])?;
        Ok(())
    }

    pub fn installation_ids(&self) -> Result<Vec<i64>> {
        let conn = self.conn();
        let mut stmt = conn.prepare("SELECT id FROM installations")?;
        let ids = stmt
            .query_map([], |r| r.get(0))?
            .collect::<Result<_, _>>()?;
        Ok(ids)
    }

    /// Records that the app was installed on a repository. A new one waits
    /// for approval, unless `approve`; a known one keeps its state and
    /// settings, so removing and adding it back doesn't skip the review.
    pub fn add_repo(
        &self,
        info: &RepoInfo,
        installation: i64,
        requested_by: Option<i64>,
        approve: bool,
        now: i64,
    ) -> Result<Repo> {
        let state = if approve {
            RepoState::Approved
        } else {
            RepoState::Pending
        };
        let conn = self.conn();
        conn.execute(
            "INSERT INTO repos (id, full_name, private, installation_id, requested_by, state, created)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
             ON CONFLICT (id) DO UPDATE SET
                full_name = excluded.full_name, private = excluded.private,
                installation_id = excluded.installation_id,
                requested_by = coalesce(repos.requested_by, excluded.requested_by)",
            params![
                info.id,
                info.full_name,
                info.private,
                installation,
                requested_by,
                state.as_str(),
                now
            ],
        )?;
        Ok(conn.query_row(
            &format!("SELECT {REPO_COLUMNS} FROM repos WHERE id = ?1"),
            [info.id],
            row_to_repo,
        )?)
    }

    /// The app was removed from these repositories: they stop building.
    pub fn detach_repos(&self, ids: &[i64]) -> Result<()> {
        let conn = self.conn();
        for id in ids {
            conn.execute(
                "UPDATE repos SET installation_id = NULL WHERE id = ?1",
                [id],
            )?;
        }
        Ok(())
    }

    /// Follows renames and visibility changes seen in webhooks.
    pub fn refresh_repo(&self, info: &RepoInfo) -> Result<()> {
        self.conn().execute(
            "UPDATE repos SET full_name = ?2, private = ?3 WHERE id = ?1",
            params![info.id, info.full_name, info.private],
        )?;
        Ok(())
    }

    pub fn repo(&self, id: i64) -> Result<Option<Repo>> {
        Ok(self
            .conn()
            .query_row(
                &format!("SELECT {REPO_COLUMNS} FROM repos WHERE id = ?1"),
                [id],
                row_to_repo,
            )
            .optional()?)
    }

    /// GitHub names are case-insensitive.
    pub fn repo_by_name(&self, full_name: &str) -> Result<Option<Repo>> {
        Ok(self
            .conn()
            .query_row(
                &format!("SELECT {REPO_COLUMNS} FROM repos WHERE full_name = ?1 COLLATE NOCASE"),
                [full_name],
                row_to_repo,
            )
            .optional()?)
    }

    /// Every repository, by name.
    pub fn repos(&self) -> Result<Vec<Repo>> {
        let conn = self.conn();
        let mut stmt = conn.prepare(&format!(
            "SELECT {REPO_COLUMNS} FROM repos ORDER BY full_name COLLATE NOCASE"
        ))?;
        let repos = stmt.query_map([], row_to_repo)?.collect::<Result<_, _>>()?;
        Ok(repos)
    }

    pub fn set_repo_state(&self, id: i64, state: RepoState) -> Result<()> {
        self.conn().execute(
            "UPDATE repos SET state = ?2 WHERE id = ?1",
            params![id, state.as_str()],
        )?;
        Ok(())
    }

    pub fn set_repo_paused(&self, id: i64, paused: bool) -> Result<()> {
        self.conn().execute(
            "UPDATE repos SET paused = ?2 WHERE id = ?1",
            params![id, paused],
        )?;
        Ok(())
    }

    pub fn set_repo_branch(&self, id: i64, branch: Option<&str>) -> Result<()> {
        self.conn().execute(
            "UPDATE repos SET branch = ?2 WHERE id = ?1",
            params![id, branch],
        )?;
        Ok(())
    }

    pub fn delete_repo(&self, id: i64) -> Result<()> {
        self.conn()
            .execute("DELETE FROM repos WHERE id = ?1", [id])?;
        Ok(())
    }

    pub fn purge_expired_sessions(&self, now: i64) -> Result<usize> {
        Ok(self
            .conn()
            .execute("DELETE FROM sessions WHERE expires <= ?1", [now])?)
    }
}

const REPO_COLUMNS: &str =
    "id, full_name, private, installation_id, requested_by, state, paused, branch, created";

fn row_to_repo(r: &rusqlite::Row) -> rusqlite::Result<Repo> {
    Ok(Repo {
        id: r.get(0)?,
        full_name: r.get(1)?,
        private: r.get(2)?,
        installation_id: r.get(3)?,
        requested_by: r.get(4)?,
        state: RepoState::parse(&r.get::<_, String>(5)?),
        paused: r.get(6)?,
        branch: r.get(7)?,
        created: r.get(8)?,
    })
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

    fn info(id: i64, name: &str) -> RepoInfo {
        RepoInfo {
            id,
            full_name: name.into(),
            private: false,
        }
    }

    #[test]
    fn repos() {
        let db = Db::in_memory().unwrap();
        db.upsert_installation(10, "me", 0).unwrap();

        let r = db
            .add_repo(&info(1, "me/a"), 10, Some(7), false, 0)
            .unwrap();
        assert_eq!(
            (r.state, r.installation_id, r.requested_by),
            (RepoState::Pending, Some(10), Some(7))
        );
        assert!(!r.builds());
        db.set_repo_state(1, RepoState::Approved).unwrap();
        db.set_repo_branch(1, Some("dev")).unwrap();
        assert!(db.repo(1).unwrap().unwrap().builds());

        // Renamed on GitHub; looked up case-insensitively
        db.refresh_repo(&info(1, "me/b")).unwrap();
        assert_eq!(db.repo_by_name("ME/B").unwrap().unwrap().id, 1);

        // Removing the app keeps the repo, adding it back keeps its settings
        db.detach_repos(&[1]).unwrap();
        assert_eq!(db.repo(1).unwrap().unwrap().installation_id, None);
        db.upsert_installation(11, "me", 0).unwrap();
        let back = db
            .add_repo(&info(1, "me/b"), 11, Some(99), false, 0)
            .unwrap();
        assert_eq!(back.state, RepoState::Approved);
        assert_eq!(back.branch.as_deref(), Some("dev"));
        assert_eq!(back.requested_by, Some(7), "first requester stays");

        // Uninstalling detaches through the foreign key
        db.delete_installation(11).unwrap();
        assert_eq!(db.repo(1).unwrap().unwrap().installation_id, None);
        assert_eq!(db.installation_ids().unwrap(), vec![10]);

        // Private repos never build, admins' repos start approved
        let mut private = info(2, "me/secret");
        private.private = true;
        let p = db.add_repo(&private, 10, Some(7), true, 0).unwrap();
        assert_eq!(p.state, RepoState::Approved);
        assert!(!p.builds());

        db.set_repo_paused(1, true).unwrap();
        db.upsert_installation(11, "me", 0).unwrap();
        db.add_repo(&info(1, "me/b"), 11, Some(7), false, 0)
            .unwrap();
        assert!(!db.repo(1).unwrap().unwrap().builds(), "paused");

        assert_eq!(db.repos().unwrap().len(), 2);
        db.delete_repo(1).unwrap();
        assert!(db.repo(1).unwrap().is_none());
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
