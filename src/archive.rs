//! The encrypted SQLite store for what this computer keeps itself: unsent
//! drafts, the favorites bar and the startup view. The keys of the encrypted
//! files and the connection the transcripts use are here too.

use std::path::Path;

use rusqlite::{Connection, OptionalExtension, params};

mod drafts;
pub(crate) mod encryption;
pub use encryption::{archive_key_identity, copy_archive_key, forget_archive_key};
mod favorites;
mod snapshot;

pub struct Archive {
    connection: Connection,
}

pub type Result<T> = std::result::Result<T, rusqlite::Error>;

/// Adds columns introduced after the initial schema when missing.
const MIGRATIONS: &[(&str, &str, &str)] =
    &[("favorites", "source", "TEXT NOT NULL DEFAULT 'manual'")];

/// A separate keyed connection for local derived text. Never opens plaintext.
pub(crate) fn transcript_connection(path: &Path) -> anyhow::Result<Connection> {
    let key = encryption::key_for(path)?;
    transcript_connection_with_key(path, &key)
}

pub(crate) fn transcript_connection_with_key(
    path: &Path,
    key: &[u8; 32],
) -> anyhow::Result<Connection> {
    let connection = encryption::open(path, key)?;
    connection.execute_batch(
        "PRAGMA journal_mode=WAL; PRAGMA synchronous=FULL; PRAGMA secure_delete=ON;",
    )?;
    Ok(connection)
}

impl Archive {
    /// Unlocks the on-disk archive with its OS keyring key, migrating plaintext
    /// archives before their first encrypted use. Never falls back to plaintext.
    pub fn open(path: &Path) -> anyhow::Result<Self> {
        let key = encryption::key_for(path)?;
        Self::open_with_key(path, &key)
    }

    /// Local composer commits must survive a machine restart, not only an app crash.
    pub(crate) fn open_drafts(path: &Path) -> anyhow::Result<Self> {
        let archive = Self::open(path)?;
        archive.enable_draft_durability()?;
        Ok(archive)
    }

    pub(crate) fn enable_draft_durability(&self) -> Result<()> {
        self.connection.execute_batch("PRAGMA synchronous=FULL;")
    }

    fn open_with_key(path: &Path, key: &[u8; 32]) -> anyhow::Result<Self> {
        Ok(Self::prepare(encryption::open(path, key)?)?)
    }

    #[cfg(test)]
    fn in_memory() -> Result<Self> {
        Self::prepare(Connection::open_in_memory()?)
    }

    /// Files from earlier versions also hold tables of a message archive.
    /// They are left as they are; those versions create them again when a
    /// file lacks them.
    fn prepare(connection: Connection) -> Result<Self> {
        connection.execute_batch("PRAGMA journal_mode = WAL; PRAGMA synchronous = NORMAL;")?;
        connection.execute_batch(drafts::SCHEMA)?;
        connection.execute_batch(favorites::SCHEMA)?;
        connection.execute_batch(snapshot::SCHEMA)?;
        for (table, column, definition) in MIGRATIONS {
            let exists = connection
                .prepare(&format!("PRAGMA table_info({table})"))?
                .query_map([], |row| row.get::<_, String>(1))?
                .any(|name| name.as_deref() == Ok(*column));
            if !exists {
                connection.execute_batch(&format!(
                    "ALTER TABLE {table} ADD COLUMN {column} {definition}"
                ))?;
            }
        }
        Ok(Self { connection })
    }
}

// What the window and the backend use for labels, pins, stars and polls.
// This store does not hold any of it.

/// Most labels kept, so the chip row and the chat menu stay short.
pub const LABEL_LIMIT: usize = 20;
/// Longest label name kept, in characters.
pub const NAME_LIMIT: usize = 32;
/// Colour of a new label.
pub const DEFAULT_COLOR: &str = "#3b82f6";

/// Who pinned a message, for the notice the chat shows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pinner {
    /// Whether this account made the pin.
    pub by_me: bool,
    /// Who made it, when it was someone else.
    pub sender: String,
}

/// One pinned message, as the line under the chat header shows it.
#[derive(Clone, Debug)]
pub struct Pinned {
    pub id: String,
    pub pinned_at: i64,
    pub expires_at: i64,
    /// The message's own words, whole, for the line under the header.
    pub text: String,
    /// Who made the pin, for the notice in the chat.
    pub pinner: Pinner,
}

/// One starred message, as the list shows it.
#[derive(Clone, Debug)]
pub struct Starred {
    /// The message itself, whole. Personal data: never logged.
    pub message: crate::model::Message,
    /// Unix seconds of the moment the star was confirmed.
    pub starred_at: i64,
}

/// One person's vote in a poll.
#[derive(Clone, Debug)]
pub struct PollVote {
    pub chat: String,
    pub poll: String,
    pub voter: String,
    /// Original wire identity, retained for vote decryption across LID migration.
    pub sender: String,
    pub update_id: String,
    pub at: i64,
    pub from_me: bool,
    pub choices: Option<Vec<usize>>,
    pub encrypted: Option<Vec<u8>>,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn favorites(archive: &Archive) -> Vec<String> {
        archive
            .favorites()
            .unwrap()
            .into_iter()
            .map(|favorite| favorite.chat)
            .collect()
    }

    /// A file from a version that also kept a message archive in it, before
    /// favorites had a source: everything in it stays, and it takes changes.
    #[test]
    fn a_file_from_an_earlier_version_keeps_what_it_holds() {
        let root = tempfile::tempdir().unwrap();
        let path = root.path().join("drafts.db");
        let key = [23; 32];
        encryption::open(&path, &key)
            .unwrap()
            .execute_batch(
                "CREATE TABLE messages (chat TEXT NOT NULL, id TEXT NOT NULL, content TEXT NOT NULL,
                     PRIMARY KEY (chat, id));
                 CREATE INDEX messages_calls ON messages (id)
                     WHERE json_extract(content, '$.kind') = 'call';
                 CREATE TABLE polls (chat TEXT NOT NULL, id TEXT NOT NULL);
                 CREATE TRIGGER delete_polls AFTER DELETE ON messages BEGIN
                     DELETE FROM polls WHERE chat = OLD.chat AND id = OLD.id;
                 END;
                 CREATE TABLE favorite_changes (
                     seq INTEGER PRIMARY KEY AUTOINCREMENT, chat TEXT NOT NULL, favorite INTEGER NOT NULL);
                 INSERT INTO favorite_changes (chat, favorite) VALUES ('b', 1), ('a', 1);
                 CREATE TABLE favorites (
                     chat TEXT PRIMARY KEY, jid TEXT NOT NULL, position INTEGER NOT NULL);
                 INSERT INTO favorites VALUES ('b', 'b', 0), ('a', 'a', 1);
                 CREATE TABLE drafts (
                     chat TEXT PRIMARY KEY, text TEXT NOT NULL, updated_at INTEGER NOT NULL DEFAULT 0);
                 INSERT INTO drafts VALUES ('a', 'unsent', 5);",
            )
            .unwrap();
        let unsent = [("a".to_owned(), "unsent".to_owned())];
        {
            let archive = Archive::open_with_key(&path, &key).unwrap();
            assert_eq!(archive.drafts().unwrap(), unsent);
            assert_eq!(favorites(&archive), ["b", "a"]);
            // The favorites it held were marked by the user, so an unpin
            // leaves them alone.
            assert!(!archive.mirror_pin("a", false).unwrap());
            assert!(archive.set_favorite("c", true).unwrap());
        }
        let archive = Archive::open_with_key(&path, &key).unwrap();
        assert_eq!(archive.drafts().unwrap(), unsent);
        assert_eq!(favorites(&archive), ["b", "a", "c"]);
    }
}
