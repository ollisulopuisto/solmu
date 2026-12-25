//! Favorite chats, in the order of the favorites bar.
//!
//! Beeper has no favorites of its own, so this list is the only copy. A chat
//! pinned in Beeper joins it as a mirror, which leaves again with the pin.

use super::{Archive, Result, params};

/// `jid` is not read any more, but earlier versions need the column.
pub const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS favorites (
    chat TEXT PRIMARY KEY,
    jid TEXT NOT NULL,
    position INTEGER NOT NULL,
    source TEXT NOT NULL DEFAULT 'manual'
);
";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Favorite {
    pub chat: String,
}

impl Archive {
    /// The favorites in order.
    pub fn favorites(&self) -> Result<Vec<Favorite>> {
        let mut statement = self
            .connection
            .prepare("SELECT chat FROM favorites ORDER BY position, chat")?;
        let rows = statement.query_map([], |row| Ok(Favorite { chat: row.get(0)? }))?;
        rows.collect()
    }

    /// Adds a favorite at the end of the list, or removes one.
    /// Returns whether anything changed.
    pub fn set_favorite(&self, chat: &str, favorite: bool) -> Result<bool> {
        let transaction = self.connection.unchecked_transaction()?;
        let changed = if favorite {
            // A manual mark on a pin-derived row makes it stick: a later
            // unpin in Beeper no longer removes it.
            self.connection.execute(
                "UPDATE favorites SET source = 'manual' WHERE chat = ?1 AND source = 'pin'",
                params![chat],
            )?;
            self.connection.execute(
                "INSERT OR IGNORE INTO favorites (chat, jid, position)
                 VALUES (?1, ?1, (SELECT COALESCE(MAX(position), -1) + 1 FROM favorites))",
                params![chat],
            )?
        } else {
            self.connection
                .execute("DELETE FROM favorites WHERE chat = ?1", params![chat])?
        } > 0;
        transaction.commit()?;
        Ok(changed)
    }

    /// Moves a favorite to `target`, its new zero-based place, and renumbers
    /// the list densely so the bar and Command+1..9 never see a gap. Returns
    /// the list after the move, or `None` when the chat is not a favorite.
    pub fn reorder_favorite(&self, chat: &str, target: usize) -> Result<Option<Vec<Favorite>>> {
        let mut list = self.favorites()?;
        let Some(from) = list.iter().position(|favorite| favorite.chat == chat) else {
            return Ok(None);
        };
        let entry = list.remove(from);
        list.insert(target.min(list.len()), entry);
        let transaction = self.connection.unchecked_transaction()?;
        for (position, favorite) in list.iter().enumerate() {
            self.connection.execute(
                "UPDATE favorites SET position = ?2 WHERE chat = ?1",
                params![favorite.chat, position as i64],
            )?;
        }
        transaction.commit()?;
        Ok(Some(list))
    }

    /// Mirrors a Beeper pin into a favorite, or removes the mirror when the
    /// pin is gone. Only pin-derived rows are touched: a favorite the user
    /// marked here survives an unpin. Returns whether the list changed.
    pub fn mirror_pin(&self, chat: &str, pinned: bool) -> Result<bool> {
        let changed = if pinned {
            self.connection.execute(
                "INSERT OR IGNORE INTO favorites (chat, jid, position, source)
                 VALUES (?1, ?1, (SELECT COALESCE(MAX(position), -1) + 1 FROM favorites), 'pin')",
                params![chat],
            )?
        } else {
            self.connection.execute(
                "DELETE FROM favorites WHERE chat = ?1 AND source = 'pin'",
                params![chat],
            )?
        } > 0;
        Ok(changed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn chats(archive: &Archive) -> Vec<String> {
        archive
            .favorites()
            .unwrap()
            .into_iter()
            .map(|favorite| favorite.chat)
            .collect()
    }

    #[test]
    fn a_reorder_moves_and_renumbers_densely() {
        let archive = Archive::in_memory().unwrap();
        for chat in ["a", "b", "c", "d"] {
            archive.set_favorite(chat, true).unwrap();
        }
        let list = archive.reorder_favorite("d", 1).unwrap().expect("favorite");
        assert_eq!(
            list.iter()
                .map(|favorite| favorite.chat.as_str())
                .collect::<Vec<_>>(),
            ["a", "d", "b", "c"]
        );
        assert_eq!(chats(&archive), ["a", "d", "b", "c"]);
        // The stored numbering is dense after the move.
        let positions: Vec<i64> = archive
            .connection
            .prepare("SELECT position FROM favorites ORDER BY position")
            .unwrap()
            .query_map([], |row| row.get(0))
            .unwrap()
            .collect::<rusqlite::Result<_>>()
            .unwrap();
        assert_eq!(positions, [0, 1, 2, 3]);
    }

    #[test]
    fn a_reorder_past_the_end_lands_last_and_a_stranger_is_ignored() {
        let archive = Archive::in_memory().unwrap();
        for chat in ["a", "b", "c"] {
            archive.set_favorite(chat, true).unwrap();
        }
        let list = archive
            .reorder_favorite("a", 99)
            .unwrap()
            .expect("favorite");
        assert_eq!(
            list.iter()
                .map(|favorite| favorite.chat.as_str())
                .collect::<Vec<_>>(),
            ["b", "c", "a"]
        );
        assert!(archive.reorder_favorite("stranger", 0).unwrap().is_none());
        assert_eq!(chats(&archive), ["b", "c", "a"]);
    }

    #[test]
    fn a_pinned_chat_mirrors_into_a_favorite_and_back() {
        let archive = Archive::in_memory().unwrap();
        archive.mirror_pin("a", true).unwrap();
        assert_eq!(chats(&archive), ["a"]);
        // Mirroring the same pin again changes nothing.
        assert!(!archive.mirror_pin("a", true).unwrap());
        archive.mirror_pin("a", false).unwrap();
        assert!(chats(&archive).is_empty());
    }

    #[test]
    fn a_manual_mark_on_a_mirror_survives_the_unpin() {
        let archive = Archive::in_memory().unwrap();
        archive.mirror_pin("a", true).unwrap();
        archive.set_favorite("a", true).unwrap();
        archive.mirror_pin("a", false).unwrap();
        assert_eq!(chats(&archive), ["a"], "the manual mark sticks");
    }

    #[test]
    fn a_mirror_joins_after_the_manual_favorites() {
        let archive = Archive::in_memory().unwrap();
        archive.set_favorite("manual", true).unwrap();
        archive.mirror_pin("pinned", true).unwrap();
        assert_eq!(chats(&archive), ["manual", "pinned"]);
    }

    #[test]
    fn a_reorder_survives_a_gapped_numbering() {
        let archive = Archive::in_memory().unwrap();
        for chat in ["a", "b", "c"] {
            archive.set_favorite(chat, true).unwrap();
        }
        archive.set_favorite("b", false).unwrap();
        let list = archive.reorder_favorite("c", 0).unwrap().expect("favorite");
        assert_eq!(
            list.iter()
                .map(|favorite| favorite.chat.as_str())
                .collect::<Vec<_>>(),
            ["c", "a"]
        );
    }
}
