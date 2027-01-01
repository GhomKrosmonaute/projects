//! What the application remembers between two launches.

use crate::conversation::Saved;
use crate::handoff::Message;
use anyhow::{Context, Result};
use rusqlite::{Connection, OptionalExtension, params};
use serde::Serialize;
use std::path::{Path, PathBuf};

pub struct Store(Connection);

/// One agent tab of a project.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Entry {
    pub id: String,
    pub project: PathBuf,
    pub worktree: PathBuf,
    /// First request of the user.
    pub title: String,
    /// Agent shown until the conversation runs again.
    pub agent: String,
    /// The user ended it: it is not resumed by itself.
    pub ended: bool,
    /// The other computer it was last used on, through the shared folder.
    pub elsewhere: Option<String>,
}

/// Holds the conversations that belong to no project. Not a path, so never a project.
pub const COMPUTER: &str = ":computer";

impl Store {
    pub fn path() -> Result<PathBuf> {
        Ok(dirs::data_local_dir().context("no data directory")?.join("ghom-projects/state.db"))
    }

    pub fn open(path: &Path) -> Result<Self> {
        std::fs::create_dir_all(path.parent().context("invalid path")?)?;
        let db = Connection::open(path)?;
        db.execute_batch(
            "PRAGMA journal_mode = WAL;
             PRAGMA foreign_keys = ON;
             CREATE TABLE IF NOT EXISTS project(
                 path TEXT PRIMARY KEY,
                 last_opened INTEGER NOT NULL,
                 tab INTEGER -- position, NULL when closed
             );",
        )?;
        let version: i64 = db.query_row("PRAGMA user_version", [], |r| r.get(0))?;
        if version < 1 {
            db.execute_batch(
                "BEGIN;
                 ALTER TABLE project ADD COLUMN trusted INTEGER NOT NULL DEFAULT 0;
                 CREATE TABLE conversation(
                     id TEXT PRIMARY KEY,
                     project TEXT NOT NULL REFERENCES project(path) ON DELETE CASCADE,
                     worktree TEXT NOT NULL,
                     title TEXT NOT NULL DEFAULT '',
                     agent TEXT NOT NULL,
                     ended INTEGER NOT NULL DEFAULT 0,
                     state TEXT NOT NULL
                 );
                 CREATE TABLE message(
                     conversation TEXT NOT NULL REFERENCES conversation(id) ON DELETE CASCADE,
                     n INTEGER NOT NULL,
                     content TEXT NOT NULL,
                     PRIMARY KEY(conversation, n)
                 ) WITHOUT ROWID;
                 PRAGMA user_version = 1;
                 COMMIT;",
            )?;
        }
        if version < 2 {
            db.execute_batch(
                "BEGIN;
                 ALTER TABLE conversation ADD COLUMN updated INTEGER NOT NULL DEFAULT 0;
                 ALTER TABLE conversation ADD COLUMN elsewhere TEXT;
                 PRAGMA user_version = 2;
                 COMMIT;",
            )?;
        }
        Ok(Self(db))
    }

    /// The user accepted that agents work in this project.
    pub fn trusted(&self, project: &Path) -> Result<bool> {
        let sql = "SELECT trusted FROM project WHERE path = ?1";
        Ok(self.0.query_row(sql, [project.to_string_lossy()], |r| r.get(0)).optional()?.unwrap_or(false))
    }

    pub fn trust(&self, project: &Path) -> Result<()> {
        self.0.execute("UPDATE project SET trusted = 1 WHERE path = ?1", [project.to_string_lossy()])?;
        Ok(())
    }

    pub fn add_conversation(&self, e: &Entry, state: &Saved) -> Result<()> {
        self.0.execute(
            "INSERT INTO conversation(id, project, worktree, title, agent, state) VALUES(?1, ?2, ?3, ?4, ?5, ?6)",
            params![
                e.id,
                e.project.to_string_lossy(),
                e.worktree.to_string_lossy(),
                e.title,
                e.agent,
                serde_json::to_string(state)?
            ],
        )?;
        Ok(())
    }

    /// In the order they were started.
    pub fn conversations(&self, project: &Path) -> Result<Vec<Entry>> {
        let sql = "SELECT id, project, worktree, title, agent, ended, elsewhere FROM conversation WHERE project = ?1 ORDER BY rowid";
        let mut query = self.0.prepare(sql)?;
        let rows = query.query_map([project.to_string_lossy()], entry)?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn conversation(&self, id: &str) -> Result<(Entry, Saved, Vec<Message>)> {
        let sql = "SELECT id, project, worktree, title, agent, ended, elsewhere, state FROM conversation WHERE id = ?1";
        let (e, state) = self.0.query_row(sql, [id], |r| Ok((entry(r)?, r.get::<_, String>(7)?)))?;
        let mut query = self.0.prepare("SELECT content FROM message WHERE conversation = ?1 ORDER BY n")?;
        let rows = query.query_map([id], |r| r.get::<_, String>(0))?;
        let messages = rows.map(|r| Ok(serde_json::from_str(&r?)?)).collect::<Result<_>>()?;
        Ok((e, serde_json::from_str(&state)?, messages))
    }

    /// `new`: messages that follow the `known` first ones; the others are dropped.
    pub fn save_conversation(&self, e: &Entry, state: &Saved, known: usize, new: &[Message]) -> Result<()> {
        let tx = self.0.unchecked_transaction()?;
        tx.execute(
            "UPDATE conversation SET title = ?2, agent = ?3, ended = ?4, state = ?5, updated = ?6, elsewhere = NULL
             WHERE id = ?1",
            params![e.id, e.title, e.agent, e.ended, serde_json::to_string(state)?, chrono::Utc::now().timestamp_millis()],
        )?;
        tx.execute("DELETE FROM message WHERE conversation = ?1 AND n >= ?2", params![e.id, known as i64])?;
        for (i, m) in new.iter().enumerate() {
            let row = params![e.id, (known + i) as i64, serde_json::to_string(m)?];
            tx.execute("INSERT INTO message VALUES(?1, ?2, ?3)", row)?;
        }
        Ok(tx.commit()?)
    }

    /// Milliseconds of its last change; none when unknown here.
    pub fn updated(&self, id: &str) -> Result<Option<i64>> {
        Ok(self.0.query_row("SELECT updated FROM conversation WHERE id = ?1", [id], |r| r.get(0)).optional()?)
    }

    /// Takes the version of another computer whole, its project included.
    pub fn import(&self, e: &Entry, state: &Saved, messages: &[Message], updated: i64) -> Result<()> {
        let tx = self.0.unchecked_transaction()?;
        tx.execute("INSERT OR IGNORE INTO project(path, last_opened) VALUES(?1, 0)", [e.project.to_string_lossy()])?;
        tx.execute(
            "INSERT INTO conversation(id, project, worktree, title, agent, ended, state, updated, elsewhere)
             VALUES(?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)
             ON CONFLICT(id) DO UPDATE SET
                 worktree = ?3, title = ?4, agent = ?5, ended = ?6, state = ?7, updated = ?8, elsewhere = ?9",
            params![
                e.id,
                e.project.to_string_lossy(),
                e.worktree.to_string_lossy(),
                e.title,
                e.agent,
                e.ended,
                serde_json::to_string(state)?,
                updated,
                e.elsewhere
            ],
        )?;
        tx.execute("DELETE FROM message WHERE conversation = ?1", [&e.id])?;
        for (n, m) in messages.iter().enumerate() {
            tx.execute("INSERT INTO message VALUES(?1, ?2, ?3)", params![e.id, n as i64, serde_json::to_string(m)?])?;
        }
        Ok(tx.commit()?)
    }

    pub fn delete_conversation(&self, id: &str) -> Result<()> {
        self.0.execute("DELETE FROM conversation WHERE id = ?1", [id])?;
        Ok(())
    }

    pub fn open_tab(&self, path: &Path) -> Result<()> {
        self.0.execute(
            "INSERT INTO project(path, last_opened, tab) VALUES(?1, ?2, (SELECT coalesce(max(tab), 0) + 1 FROM project))
             ON CONFLICT(path) DO UPDATE SET last_opened = ?2, tab = coalesce(tab, excluded.tab)",
            params![path.to_string_lossy(), chrono::Utc::now().timestamp_millis()],
        )?;
        Ok(())
    }

    /// Conversations need an owner, even those outside of any project.
    pub fn add_computer(&self) -> Result<()> {
        self.0.execute("INSERT OR IGNORE INTO project(path, last_opened) VALUES(?1, 0)", [COMPUTER])?;
        Ok(())
    }

    pub fn close_tab(&self, path: &Path) -> Result<()> {
        self.0.execute("UPDATE project SET tab = NULL WHERE path = ?1", [path.to_string_lossy()])?;
        Ok(())
    }

    /// Only the entry is removed, never the files.
    pub fn forget(&self, path: &Path) -> Result<()> {
        self.0.execute("DELETE FROM project WHERE path = ?1", [path.to_string_lossy()])?;
        Ok(())
    }

    pub fn tabs(&self) -> Result<Vec<PathBuf>> {
        self.paths("SELECT path FROM project WHERE tab IS NOT NULL ORDER BY tab")
    }

    /// Every project opened so far, latest first.
    pub fn opened(&self) -> Result<Vec<PathBuf>> {
        let mut list = self.paths("SELECT path FROM project ORDER BY last_opened DESC")?;
        list.retain(|p| p != Path::new(COMPUTER));
        Ok(list)
    }

    fn paths(&self, sql: &str) -> Result<Vec<PathBuf>> {
        let mut query = self.0.prepare(sql)?;
        let rows = query.query_map([], |r| r.get::<_, String>(0))?;
        rows.map(|r| Ok(r?.into())).collect()
    }
}

fn entry(r: &rusqlite::Row) -> rusqlite::Result<Entry> {
    Ok(Entry {
        id: r.get(0)?,
        project: r.get::<_, String>(1)?.into(),
        worktree: r.get::<_, String>(2)?.into(),
        title: r.get(3)?,
        agent: r.get(4)?,
        ended: r.get(5)?,
        elsewhere: r.get(6)?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::handoff::Role;

    #[test]
    fn conversations_survive() {
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("state.db");
        // A database of the first version, which had no conversations.
        Connection::open(&path)
            .unwrap()
            .execute_batch(
                "CREATE TABLE project(path TEXT PRIMARY KEY, last_opened INTEGER NOT NULL, tab INTEGER);
                 INSERT INTO project VALUES('/p', 1, 1);",
            )
            .unwrap();
        let store = Store::open(&path).unwrap();
        let project = Path::new("/p");
        assert!(!store.trusted(project).unwrap());
        store.trust(project).unwrap();
        store.open_tab(project).unwrap();
        let mut e = Entry {
            id: "1".into(),
            project: project.into(),
            worktree: "/p".into(),
            title: String::new(),
            agent: "a".into(),
            ended: false,
            elsewhere: None,
        };
        let state = Saved { slots: vec![], unfinished: true };
        store.add_conversation(&e, &state).unwrap();
        let msg = |t: &str| Message { role: Role::User, agent: "a".into(), text: t.into() };
        store.save_conversation(&e, &state, 0, &[msg("one"), msg("two")]).unwrap();
        e.title = "one".into();
        store.save_conversation(&e, &state, 1, &[msg("three")]).unwrap();

        let store = Store::open(&path).unwrap();
        assert!(store.trusted(project).unwrap());
        assert_eq!(store.conversations(project).unwrap(), [e.clone()]);
        let (found, saved, messages) = store.conversation("1").unwrap();
        assert_eq!((found, &saved), (e.clone(), &state));
        assert_eq!(messages.iter().map(|m| &*m.text).collect::<Vec<_>>(), ["one", "three"]);
        assert!(store.updated("1").unwrap().unwrap() > 0 && store.updated("2").unwrap().is_none());

        // From another computer, into a project this one had not opened yet.
        let other = Entry { id: "2".into(), project: "/q".into(), elsewhere: Some("B".into()), ..e.clone() };
        store.import(&other, &state, &messages[..1], 7).unwrap();
        store.import(&other, &state, &messages, 8).unwrap();
        let (found, _, got) = store.conversation("2").unwrap();
        assert_eq!((found, got.len(), store.updated("2").unwrap()), (other, 2, Some(8)));
        assert!(!store.tabs().unwrap().contains(&"/q".into()), "no tab of its own");
        store.forget(Path::new("/q")).unwrap();
        store.forget(project).unwrap();
        assert!(store.conversation("1").is_err());
        let left: i64 = store.0.query_row("SELECT count(*) FROM message", [], |r| r.get(0)).unwrap();
        assert_eq!(left, 0);
    }

    #[test]
    fn tabs_survive() {
        let tmp = tempfile::tempdir().unwrap();
        let db = tmp.path().join("d/state.db");
        let s = Store::open(&db).unwrap();
        for p in ["/a", "/b", "/a"] {
            s.open_tab(Path::new(p)).unwrap();
            std::thread::sleep(std::time::Duration::from_millis(3));
        }
        drop(s);
        let s = Store::open(&db).unwrap();
        assert_eq!(s.tabs().unwrap(), [Path::new("/a"), Path::new("/b")]);
        s.close_tab(Path::new("/a")).unwrap();
        assert_eq!(s.tabs().unwrap(), [Path::new("/b")]);
        assert_eq!(s.opened().unwrap(), [Path::new("/a"), Path::new("/b")]);
        s.forget(Path::new("/a")).unwrap();
        assert_eq!(s.opened().unwrap().len(), 1);
    }

    #[test]
    fn computer_is_not_a_project() {
        let dir = tempfile::tempdir().unwrap();
        let s = Store::open(&dir.path().join("s.db")).unwrap();
        let computer = Path::new(COMPUTER);
        s.add_computer().unwrap();
        s.trust(computer).unwrap();
        s.add_computer().unwrap();
        assert!(s.trusted(computer).unwrap());
        assert!(s.opened().unwrap().is_empty() && s.tabs().unwrap().is_empty());
        let e = Entry {
            id: "1".into(),
            project: computer.into(),
            worktree: dir.path().into(),
            title: String::new(),
            agent: "a".into(),
            ended: false,
            elsewhere: None,
        };
        s.add_conversation(&e, &Saved::new([("a".to_string(), None)])).unwrap();
        assert_eq!(s.conversations(computer).unwrap(), [e]);
    }
}
