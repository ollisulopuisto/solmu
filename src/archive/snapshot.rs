//! The startup snapshot, stored in the encrypted archive.
//!
//! One row per account, replaced whole in one transaction. It holds a bounded
//! copy of the last session's open chats (see `crate::snapshot`), never more.

use super::{Archive, OptionalExtension, Result, params};
use crate::snapshot::{Snapshot, VERSION};

pub const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS startup_snapshot (
    account TEXT PRIMARY KEY,
    saved_at INTEGER NOT NULL,
    version INTEGER NOT NULL,
    payload TEXT NOT NULL
);
";

impl Archive {
    /// Replaces the account's snapshot.
    pub fn save_snapshot(&self, account: &str, snapshot: &Snapshot) -> Result<()> {
        let payload = serde_json::to_string(snapshot)
            .map_err(|error| rusqlite::Error::ToSqlConversionFailure(Box::new(error)))?;
        let tx = self.connection.unchecked_transaction()?;
        tx.execute(
            "INSERT INTO startup_snapshot (account, saved_at, version, payload)
             VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT(account) DO UPDATE SET
                 saved_at = excluded.saved_at,
                 version = excluded.version,
                 payload = excluded.payload",
            params![account, snapshot.saved_at, snapshot.version, payload],
        )?;
        tx.commit()
    }

    /// The account's snapshot, or `None` when there is none, it cannot be read,
    /// or it is of another version. An unreadable row is removed.
    pub fn load_snapshot(&self, account: &str) -> Result<Option<Snapshot>> {
        let row: Option<(u32, String)> = self
            .connection
            .query_row(
                "SELECT version, payload FROM startup_snapshot WHERE account = ?1",
                params![account],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .optional()?;
        let Some((version, payload)) = row else {
            return Ok(None);
        };
        match serde_json::from_str::<Snapshot>(&payload) {
            Ok(snapshot) if version == VERSION && snapshot.version == VERSION => Ok(Some(snapshot)),
            _ => {
                self.clear_snapshot(account)?;
                Ok(None)
            }
        }
    }

    /// The snapshot to paint at startup: the account's stored one, unless it
    /// is older than the expiry, in which case it is removed and `None` comes
    /// back. The app lock is the caller's to check, because the lock is known
    /// only to the app.
    pub fn startup_snapshot(&self, account: &str, now: i64) -> Result<Option<Snapshot>> {
        let Some(snapshot) = self.load_snapshot(account)? else {
            return Ok(None);
        };
        if crate::snapshot::usable(&snapshot, now, false) {
            Ok(Some(snapshot))
        } else {
            self.clear_snapshot(account)?;
            Ok(None)
        }
    }

    /// Applies a startup-snapshot command for one origin, so one Beeper
    /// account never paints another's chats.
    pub(crate) fn apply_snapshot_command(
        &self,
        origin: &str,
        command: crate::backend::Command,
    ) -> std::result::Result<(), String> {
        match command {
            crate::backend::Command::SaveSnapshot(snapshot) => self
                .save_snapshot(origin, &snapshot)
                .map_err(|_| "The startup view could not be saved".to_owned()),
            crate::backend::Command::ClearSnapshot => self
                .clear_snapshot(origin)
                .map_err(|_| "The saved startup view could not be removed".to_owned()),
            _ => Ok(()),
        }
    }

    /// The saved startup view to paint before live data, if one is stored
    /// and still within its limits.
    pub(crate) fn startup_snapshot_event(
        &self,
        origin: &str,
        now: i64,
    ) -> Option<crate::backend::Event> {
        self.startup_snapshot(origin, now)
            .ok()
            .flatten()
            .map(crate::backend::Event::Snapshot)
    }

    /// Removes the account's snapshot.
    pub fn clear_snapshot(&self, account: &str) -> Result<()> {
        self.connection.execute(
            "DELETE FROM startup_snapshot WHERE account = ?1",
            params![account],
        )?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Content, Delivery, Message};
    use crate::snapshot::{self, Candidate};

    fn snapshot_of(chat: &str, text: &str) -> Snapshot {
        let message = Message {
            id: "m1".into(),
            chat: chat.into(),
            sender: "ada".into(),
            sender_name: Some("Ada".into()),
            from_me: false,
            timestamp: 10,
            history_order: None,
            content: Content::Text {
                text: text.into(),
                preview: None,
            },
            status: Delivery::None,
            delivered_at: None,
            read_at: None,
            quoted: None,
            reactions: Vec::new(),
            edited: false,
            mentions: Vec::new(),
            forwarded: false,
            thumbnail: None,
            refused: false,
        };
        snapshot::build(
            1_800_000_000,
            Some(chat),
            Some("m1"),
            vec![Candidate {
                id: chat.into(),
                name: "Ada".into(),
                group: false,
                source: snapshot::Source {
                    account: Some("signal".into()),
                    origin: Some("http://synthetic.invalid".into()),
                    network: Some("Signal".into()),
                    network_name: Some("Signal".into()),
                },
                last_activity: 10,
                locked: false,
                disappearing: false,
                messages: vec![message],
            }],
        )
    }

    fn rows(archive: &Archive) -> i64 {
        archive
            .connection
            .query_row("SELECT COUNT(*) FROM startup_snapshot", [], |r| r.get(0))
            .unwrap()
    }

    #[test]
    fn a_saved_snapshot_loads_back_whole() {
        let archive = Archive::in_memory().unwrap();
        let saved = snapshot_of("a", "hello");
        archive.save_snapshot("acct", &saved).unwrap();
        assert_eq!(archive.load_snapshot("acct").unwrap(), Some(saved));
        assert!(archive.load_snapshot("other").unwrap().is_none());
    }

    #[test]
    fn saving_again_replaces_and_clearing_touches_only_that_account() {
        let archive = Archive::in_memory().unwrap();
        archive
            .save_snapshot("one", &snapshot_of("a", "first"))
            .unwrap();
        archive
            .save_snapshot("two", &snapshot_of("b", "other"))
            .unwrap();
        let second = snapshot_of("a", "second");
        archive.save_snapshot("one", &second).unwrap();
        assert_eq!(rows(&archive), 2);
        assert_eq!(archive.load_snapshot("one").unwrap(), Some(second));
        archive.clear_snapshot("one").unwrap();
        assert!(archive.load_snapshot("one").unwrap().is_none());
        assert!(archive.load_snapshot("two").unwrap().is_some());
    }

    #[test]
    fn an_unreadable_or_foreign_version_row_is_dropped_not_shown() {
        let archive = Archive::in_memory().unwrap();
        archive
            .save_snapshot("acct", &snapshot_of("a", "hello"))
            .unwrap();
        assert!(archive.load_snapshot("acct").unwrap().is_some(), "control");
        archive
            .connection
            .execute(
                "UPDATE startup_snapshot SET payload = 'not json' WHERE account = 'acct'",
                [],
            )
            .unwrap();
        assert!(archive.load_snapshot("acct").unwrap().is_none());
        assert_eq!(rows(&archive), 0, "the unreadable row is removed");
        archive
            .save_snapshot("acct", &snapshot_of("a", "hello"))
            .unwrap();
        archive
            .connection
            .execute("UPDATE startup_snapshot SET version = version + 1", [])
            .unwrap();
        assert!(archive.load_snapshot("acct").unwrap().is_none());
        assert_eq!(rows(&archive), 0, "the foreign version is removed");
    }

    #[test]
    fn the_snapshot_survives_closing_and_reopening_the_encrypted_file() {
        let root = tempfile::tempdir().unwrap();
        let path = root.path().join("snapshot.db");
        let key = [41; 32];
        let saved = snapshot_of("a", "kept across restarts");
        {
            let archive = Archive::open_with_key(&path, &key).unwrap();
            archive.save_snapshot("acct", &saved).unwrap();
        }
        let archive = Archive::open_with_key(&path, &key).unwrap();
        assert_eq!(archive.load_snapshot("acct").unwrap(), Some(saved));
    }

    #[test]
    fn startup_returns_a_fresh_snapshot_and_nothing_for_another_account() {
        let archive = Archive::in_memory().unwrap();
        let saved = snapshot_of("a", "hello");
        archive.save_snapshot("acct", &saved).unwrap();
        let now = saved.saved_at + 60;
        assert_eq!(archive.startup_snapshot("acct", now).unwrap(), Some(saved));
        assert!(archive.startup_snapshot("other", now).unwrap().is_none());
    }

    #[test]
    fn startup_removes_an_expired_snapshot_instead_of_returning_it() {
        let archive = Archive::in_memory().unwrap();
        let saved = snapshot_of("a", "hello");
        archive.save_snapshot("acct", &saved).unwrap();
        let on_the_last_day = saved.saved_at + crate::snapshot::MAX_AGE_SECS;
        assert!(
            archive
                .startup_snapshot("acct", on_the_last_day)
                .unwrap()
                .is_some(),
            "a snapshot exactly at the limit is still usable"
        );
        let expired = on_the_last_day + 1;
        assert!(archive.startup_snapshot("acct", expired).unwrap().is_none());
        assert_eq!(rows(&archive), 0, "the expired copy is deleted, not kept");
    }

    fn at_startup(archive: &Archive, origin: &str, now: i64) -> Option<Snapshot> {
        match archive.startup_snapshot_event(origin, now) {
            Some(crate::backend::Event::Snapshot(found)) => Some(found),
            Some(_) => panic!("only a snapshot event is offered at startup"),
            None => None,
        }
    }

    #[test]
    fn a_saved_snapshot_comes_back_at_startup_for_its_own_origin_only() {
        let archive = Archive::in_memory().unwrap();
        let saved = snapshot_of("a", "hello");
        archive
            .apply_snapshot_command(
                "origin-1",
                crate::backend::Command::SaveSnapshot(saved.clone()),
            )
            .unwrap();
        let now = saved.saved_at + 60;
        assert_eq!(at_startup(&archive, "origin-1", now), Some(saved));
        assert!(at_startup(&archive, "origin-2", now).is_none());
    }

    #[test]
    fn clearing_removes_only_that_origins_snapshot() {
        let archive = Archive::in_memory().unwrap();
        let saved = snapshot_of("a", "hello");
        let now = saved.saved_at + 60;
        for origin in ["one", "two"] {
            archive
                .apply_snapshot_command(
                    origin,
                    crate::backend::Command::SaveSnapshot(saved.clone()),
                )
                .unwrap();
        }
        archive
            .apply_snapshot_command("one", crate::backend::Command::ClearSnapshot)
            .unwrap();
        assert!(at_startup(&archive, "one", now).is_none());
        assert!(
            at_startup(&archive, "two", now).is_some(),
            "the other origin keeps its copy"
        );
    }

    #[test]
    fn an_expired_snapshot_is_not_offered_at_startup() {
        let archive = Archive::in_memory().unwrap();
        let saved = snapshot_of("a", "hello");
        archive
            .apply_snapshot_command("one", crate::backend::Command::SaveSnapshot(saved.clone()))
            .unwrap();
        assert!(at_startup(&archive, "one", saved.saved_at + 60).is_some());
        let later = saved.saved_at + crate::snapshot::MAX_AGE_SECS + 1;
        assert!(at_startup(&archive, "one", later).is_none());
    }
}
