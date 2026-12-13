//! Revision-aware local drafts. Unsaved edits and recovery never count as saved.
use std::time::{Duration, Instant};
#[derive(Clone, Debug, Default, serde::Serialize, serde::Deserialize)]
pub struct Parked {
    pub id: u64,
    pub text: String,
    #[serde(default)]
    pub auto: bool,
    #[serde(default)]
    pub seen: bool,
}
#[derive(Default)]
pub struct State {
    pub recovery_min_chars: Option<usize>,
    pub resumed: Option<u64>,
    pub sent_removals: Vec<u64>,
    pub revision: u64,
    pub confirmed: Option<u64>,
    pub pending: Option<u64>,
    pub pending_shelf: Option<Vec<Parked>>,
    pub pending_recovery: Option<String>,
    pub staged_recovery: Option<String>,
    pub failed: bool,
    pub changed: Option<Instant>,
    pub dirty_since: Option<Instant>,
    pub text: String,
    pub shelf: Vec<Parked>,
    pub staged_shelf: Option<Vec<Parked>>,
    pub recovery: Option<String>,
    pub recovery_left: Option<Duration>,
    pub recovery_started: Option<Instant>,
    pub deletion_start: Option<String>,
    pub shelf_open: bool,
    pub deleted_draft: Option<Parked>,
    pub loaded: bool,
    pub clear_after_save: Option<String>,
}
/// Unlocking later cannot turn a failed initial load into permission to replace
/// a shelf we have never read. Restart/reload is required first.
pub fn can_write_shelf(loaded: bool, store_available: bool) -> bool {
    loaded && store_available
}

impl State {
    pub fn visible_shelf(&self) -> &[Parked] {
        self.staged_shelf.as_deref().unwrap_or(&self.shelf)
    }
    /// The number drawn on the Drafts icon: saved drafts only. The autosaved last
    /// one still sits on the shelf, but alone it adds no count.
    pub fn badge_count(&self) -> usize {
        self.visible_shelf().iter().filter(|d| !d.auto).count()
    }
    pub fn auto_draft(&self) -> Option<&Parked> {
        self.visible_shelf().iter().find(|d| d.auto)
    }
    pub fn capture_auto(&mut self, text: &str) {
        if text.trim().is_empty() {
            return;
        }
        let mut shelf = self.visible_shelf().to_vec();
        shelf.retain(|d| !d.auto);
        shelf.insert(
            0,
            Parked {
                id: crate::util::now() as u64 * 1000 + self.revision,
                text: text.into(),
                auto: true,
                seen: false,
            },
        );
        self.staged_shelf = Some(shelf);
        self.touch();
    }
    pub fn pin_auto(&mut self) -> bool {
        if !self.loaded {
            return false;
        }
        let mut shelf = self.visible_shelf().to_vec();
        let Some(auto) = shelf.iter_mut().find(|d| d.auto) else {
            return false;
        };
        auto.auto = false;
        auto.seen = true;
        self.staged_shelf = Some(shelf);
        self.touch();
        true
    }
    pub fn see_auto(&mut self) {
        let mut shelf = self.visible_shelf().to_vec();
        if let Some(auto) = shelf.iter_mut().find(|d| d.auto && !d.seen) {
            auto.seen = true;
            self.staged_shelf = Some(shelf);
            self.touch();
        }
    }
    pub fn delete_draft(&mut self, id: u64) -> bool {
        if !self.loaded {
            return false;
        }
        if self.pending.is_some() || self.deleted_draft.is_some() && self.staged_shelf.is_some() {
            return false;
        }
        let Some(draft) = self.visible_shelf().iter().find(|d| d.id == id).cloned() else {
            return false;
        };
        self.deleted_draft = Some(draft);
        self.staged_shelf = Some(
            self.visible_shelf()
                .iter()
                .filter(|d| d.id != id)
                .cloned()
                .collect(),
        );
        self.touch();
        true
    }
    pub fn undo_delete(&mut self) -> bool {
        if self.pending.is_some() || self.staged_shelf.is_some() {
            return false;
        }
        let Some(draft) = self.deleted_draft.as_ref() else {
            return false;
        };
        if self.sent_removals.contains(&draft.id) {
            return false;
        }
        let mut draft = self.deleted_draft.take().unwrap();
        if draft.auto && self.auto_draft().is_some() {
            draft.auto = false;
            draft.seen = true;
        }
        let mut shelf = self.visible_shelf().to_vec();
        if !shelf.iter().any(|d| d.id == draft.id) {
            shelf.push(draft);
        }
        self.staged_shelf = Some(shelf);
        self.touch();
        true
    }

    pub fn resume(&mut self, id: u64) -> Option<String> {
        let text = self
            .visible_shelf()
            .iter()
            .find(|d| d.id == id)?
            .text
            .clone();
        self.resumed = Some(id);
        self.text = text.clone();
        self.touch();
        Some(text)
    }
    pub fn sent(&mut self, id: u64) {
        // A later Undo must never resurrect a draft whose send succeeded,
        // even after the removal acknowledgement clears sent_removals.
        if self
            .deleted_draft
            .as_ref()
            .is_some_and(|draft| draft.id == id)
        {
            self.deleted_draft = None;
        }
        if self.resumed == Some(id) {
            self.resumed = None;
        }
        if !self.sent_removals.contains(&id) {
            self.sent_removals.push(id);
        }
        self.stage_sent_removals();
    }
    fn stage_sent_removals(&mut self) {
        if self.pending.is_some() || self.sent_removals.is_empty() {
            return;
        }
        let mut shelf = self
            .staged_shelf
            .take()
            .unwrap_or_else(|| self.shelf.clone());
        shelf.retain(|d| !self.sent_removals.contains(&d.id));
        self.staged_shelf = Some(shelf);
        self.touch();
    }
    pub fn edit(&mut self, before: &str, after: &str, deleting: bool) {
        if before == after {
            return;
        }
        self.clear_after_save = None;
        if after.trim().is_empty() {
            self.resumed = None;
        }
        if deleting {
            if self.deletion_start.is_none() {
                self.deletion_start = Some(before.into());
            }
            if after.is_empty() {
                let original = self.deletion_start.take().unwrap_or_else(|| before.into());
                if !original.trim().is_empty() {
                    self.capture_auto(&original);
                    self.recovery = Some(original);
                    self.recovery_left = None;
                    self.recovery_started = None;
                }
            }
        } else {
            self.deletion_start = None;
        }
        self.text = after.into();
        self.touch();
    }
    /// TextEdit already restored the composer. Cancel only that deletion's
    /// unpinned automatic copy, never an explicit saved draft.
    pub fn undo_recovery(&mut self, before: &str, after: &str) {
        if !before.is_empty() || self.recovery.as_deref() != Some(after) {
            return;
        }
        self.recovery = None;
        self.recovery_left = None;
        self.recovery_started = None;
        self.deletion_start = None;
        let mut shelf = self.visible_shelf().to_vec();
        shelf.retain(|draft| !draft.auto || draft.text != after);
        self.staged_shelf = Some(shelf);
        self.touch();
    }

    pub fn pause_recovery(&mut self, now: Instant) {
        if let (Some(left), Some(start)) = (self.recovery_left, self.recovery_started.take()) {
            self.recovery_left = Some(left.saturating_sub(now.saturating_duration_since(start)));
        }
    }
    pub fn recovery_fraction(&mut self, now: Instant) -> Option<f32> {
        if self.recovery.is_none() {
            self.recovery_left = None;
            self.recovery_started = None;
            return None;
        }
        if self.auto_draft().is_some() {
            return None;
        }
        let left = self.recovery_left?;
        let start = *self.recovery_started.get_or_insert(now);
        let remaining = left.saturating_sub(now.saturating_duration_since(start));
        if remaining.is_zero() {
            self.recovery = None;
            self.recovery_left = None;
            self.recovery_started = None;
            None
        } else {
            Some(remaining.as_secs_f32() / 10.0)
        }
    }
    /// Stages `text` as a saved draft. A write still in flight (the composer's
    /// autosave) does not refuse it: `ack` keeps this newer staged shelf, and
    /// the next write carries it.
    pub fn keep_text(&mut self, text: &str, clear_composer: bool) -> bool {
        if !self.loaded || self.clear_after_save.is_some() || text.trim().is_empty() {
            return false;
        }
        self.resumed = None;
        let mut shelf = self.visible_shelf().to_vec();
        shelf.push(Parked {
            id: crate::util::now() as u64 * 1000 + self.revision,
            text: text.into(),
            auto: false,
            seen: true,
        });
        if clear_composer {
            self.text = text.into();
            self.clear_after_save = Some(text.into());
        } else {
            self.staged_recovery = Some(text.into());
            // An explicit save must not lose its retry copy to the expiry timer.
            self.recovery_left = None;
            self.recovery_started = None;
        }
        self.staged_shelf = Some(shelf);
        self.touch();
        true
    }
    pub fn touch(&mut self) {
        self.revision = self.revision.wrapping_add(1);
        self.failed = false;
        let now = Instant::now();
        self.changed = Some(now);
        self.dirty_since.get_or_insert(now);
    }
    pub fn due(&self) -> bool {
        self.changed
            .is_some_and(|t| t.elapsed() >= Duration::from_millis(650))
            || self
                .dirty_since
                .is_some_and(|t| t.elapsed() >= Duration::from_secs(2))
    }
    pub fn submitted(&mut self) {
        self.dirty_since = None;
    }
    pub fn ready(&self) -> bool {
        self.loaded && self.due() && self.pending.is_none() && !self.failed
    }
    pub fn ack(&mut self, revision: u64, ok: bool) {
        if self.pending != Some(revision) {
            return;
        }
        self.pending = None;
        if ok {
            if let Some(shelf) = self.pending_shelf.take() {
                self.shelf = shelf;
                if revision == self.revision {
                    self.staged_shelf = None;
                }
                if self.pending_recovery.is_some() && self.recovery == self.pending_recovery {
                    self.recovery = None;
                }
                self.pending_recovery = None;
                self.staged_recovery = None;
            }
        } else {
            self.pending_shelf = None;
            self.failed = true;
        }
        if revision != self.revision {
            self.stage_sent_removals();
            return;
        }
        self.failed = !ok;
        if ok {
            self.confirmed = Some(revision);
            self.changed = None;
            self.dirty_since = None;
            if let Some(shelf) = self.staged_shelf.take() {
                self.shelf = shelf;
                if self.pending_recovery.is_some() && self.recovery == self.pending_recovery {
                    self.recovery = None;
                }
                self.pending_recovery = None;
                self.staged_recovery = None;
            }
        }
        if ok
            && self
                .shelf
                .iter()
                .any(|d| self.sent_removals.contains(&d.id))
        {
            self.stage_sent_removals();
        } else if ok {
            self.sent_removals.clear();
        }
    }
    pub fn status(&self) -> &'static str {
        if !self.loaded {
            "Not saved here until restart"
        } else if self.failed {
            "Not saved"
        } else if self.confirmed == Some(self.revision) && self.changed.is_none() {
            "Saved locally"
        } else {
            "Saving"
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn badge_ignores_the_autosaved_draft() {
        let mut s = State::default();
        assert_eq!(s.badge_count(), 0);
        s.capture_auto("only the autosave");
        assert_eq!(s.visible_shelf().len(), 1);
        assert_eq!(s.badge_count(), 0, "autosave alone draws no count");
        s.loaded = true;
        assert!(s.pin_auto());
        assert_eq!(s.badge_count(), 1, "a pinned draft counts");
        s.capture_auto("newer autosave");
        assert_eq!(s.visible_shelf().len(), 2);
        assert_eq!(s.badge_count(), 1, "autosave never adds to the count");
    }
    #[test]
    fn composer_undo_cancels_recovery_and_automatic_draft_even_during_save() {
        let mut state = State {
            loaded: true,
            ..Default::default()
        };
        state.edit("deleted text", "", true);
        state.pending = Some(state.revision);
        state.pending_shelf = state.staged_shelf.clone();
        let old_revision = state.revision;
        state.edit("", "deleted text", false);
        state.undo_recovery("", "deleted text");
        assert!(state.recovery.is_none());
        assert!(state.recovery_left.is_none());
        assert!(state.recovery_started.is_none());
        assert!(state.auto_draft().is_none());
        state.ack(old_revision, true);
        assert!(
            state.auto_draft().is_none(),
            "late save cannot resurrect undo copy"
        );
        assert_eq!(state.text, "deleted text");
    }

    #[test]
    fn composer_undo_preserves_pinned_and_unrelated_drafts() {
        let mut state = State {
            loaded: true,
            ..Default::default()
        };
        state.edit("deleted text", "", true);
        assert!(state.pin_auto());
        state.edit("", "deleted text", false);
        state.undo_recovery("", "deleted text");
        assert!(state.recovery.is_none());
        assert_eq!(state.visible_shelf().len(), 1);
        assert!(!state.visible_shelf()[0].auto);
    }

    #[test]
    fn latest_deleted_text_replaces_only_auto_slot_and_pin_keeps_it() {
        let mut s = State {
            loaded: true,
            ..Default::default()
        };
        s.edit("hi", "", true);
        assert_eq!(s.auto_draft().unwrap().text, "hi");
        s.edit("new text", "", true);
        assert_eq!(s.auto_draft().unwrap().text, "new text");
        assert_eq!(s.visible_shelf().len(), 1);
        assert!(s.pin_auto());
        s.edit("third", "", true);
        assert_eq!(s.auto_draft().unwrap().text, "third");
        assert_eq!(s.visible_shelf().iter().filter(|d| !d.auto).count(), 1);
        assert!(
            s.visible_shelf()
                .iter()
                .any(|d| !d.auto && d.text == "new text")
        );
    }

    #[test]
    fn pending_auto_ack_keeps_newer_replacement_and_pin() {
        let mut s = State {
            loaded: true,
            ..Default::default()
        };
        s.capture_auto("first");
        let old = s.revision;
        s.pending = Some(old);
        s.pending_shelf = s.staged_shelf.clone();
        s.capture_auto("second");
        assert!(s.pin_auto());
        s.ack(old, true);
        assert!(
            s.visible_shelf()
                .iter()
                .any(|d| d.text == "second" && !d.auto)
        );
        assert!(s.staged_shelf.is_some());
        assert_ne!(s.confirmed, Some(s.revision));
    }
    #[test]
    fn partial_delete_and_whitespace_never_replace_auto_slot() {
        let mut s = State {
            loaded: true,
            ..Default::default()
        };
        s.capture_auto("keep");
        s.edit("new text", "new", true);
        assert_eq!(s.auto_draft().unwrap().text, "keep");
        s.edit("new", "newer", false);
        s.edit("  ", "", true);
        assert_eq!(s.auto_draft().unwrap().text, "keep");
    }
    #[test]
    fn preload_auto_cannot_be_pinned_or_deleted_before_loaded_merge() {
        let mut s = State::default();
        s.capture_auto("captured early");
        let id = s.auto_draft().unwrap().id;
        assert!(!s.pin_auto());
        assert!(!s.delete_draft(id));
        assert!(s.auto_draft().is_some());
    }

    #[test]
    fn undo_old_auto_preserves_new_auto_as_the_only_replaceable_slot() {
        let mut s = State {
            loaded: true,
            ..Default::default()
        };
        s.capture_auto("old");
        let id = s.auto_draft().unwrap().id;
        assert!(s.delete_draft(id));
        s.pending = Some(s.revision);
        s.ack(s.revision, true);
        s.capture_auto("new");
        s.pending = Some(s.revision);
        s.ack(s.revision, true);
        assert!(s.undo_delete());
        assert_eq!(s.visible_shelf().iter().filter(|d| d.auto).count(), 1);
        assert_eq!(s.auto_draft().unwrap().text, "new");
        assert!(s.visible_shelf().iter().any(|d| !d.auto && d.text == "old"));
    }

    #[test]
    fn keeping_current_text_does_not_discard_staged_auto_slot() {
        let mut s = State {
            loaded: true,
            ..Default::default()
        };
        s.capture_auto("deleted");
        assert!(s.keep_text("current composer", true));
        assert_eq!(s.auto_draft().unwrap().text, "deleted");
        assert!(
            s.visible_shelf()
                .iter()
                .any(|d| !d.auto && d.text == "current composer")
        );
        assert!(!s.keep_text("duplicate", true));
    }

    #[test]
    fn serde_legacy_and_auto_shelf_roundtrip() {
        let old: Vec<Parked> = serde_json::from_str(r#"[{"id":7,"text":"legacy"}]"#).unwrap();
        assert!(!old[0].auto);
        let mut s = State {
            loaded: true,
            shelf: old,
            ..Default::default()
        };
        s.capture_auto("latest deletion");
        let bytes = serde_json::to_vec(s.visible_shelf()).unwrap();
        let loaded: Vec<Parked> = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(loaded.iter().filter(|d| d.auto).count(), 1);
        assert_eq!(
            loaded.iter().find(|d| d.auto).unwrap().text,
            "latest deletion"
        );
        assert!(!loaded.iter().find(|d| d.auto).unwrap().seen);
        assert!(loaded.iter().any(|d| !d.auto && d.text == "legacy"));
    }

    #[test]
    fn continuous_edits_cannot_postpone_autosave_forever() {
        let mut s = State {
            loaded: true,
            ..Default::default()
        };
        s.touch();
        s.dirty_since = Some(Instant::now() - Duration::from_secs(3));
        s.touch();
        assert!(s.ready());
        s.submitted();
        assert!(!s.ready());
        s.pending = Some(s.revision);
        s.touch();
        s.dirty_since = Some(Instant::now() - Duration::from_secs(3));
        assert!(!s.ready(), "only one in-flight transaction");
        s.ack(s.pending.unwrap(), true);
        assert!(s.ready(), "newer edits remain due after stale ack");
    }
    #[test]
    fn explicit_recovery_save_keeps_failure_retry_without_a_new_expiry() {
        let mut state = State {
            loaded: true,
            text: "new composer".into(),
            recovery: Some("deleted original".into()),
            recovery_left: Some(Duration::from_secs(4)),
            recovery_started: Some(Instant::now()),
            ..Default::default()
        };
        assert!(state.keep_text("deleted original", false));
        state.pending = Some(state.revision);
        state.ack(state.revision, false);
        state.edit("new composer", "new composer continues", false);
        assert!(state.recovery_left.is_none());
        assert!(
            state
                .recovery_fraction(Instant::now() + Duration::from_secs(30))
                .is_none()
        );
        assert_eq!(state.recovery.as_deref(), Some("deleted original"));
        assert_eq!(state.staged_recovery.as_deref(), Some("deleted original"));
        assert_eq!(state.staged_shelf.as_ref().unwrap().len(), 1);
    }

    #[test]
    fn new_text_does_not_expire_auto_draft() {
        let mut s = State {
            loaded: true,
            ..Default::default()
        };
        s.edit("previous text", "", true);
        s.edit("", "new", false);
        assert!(
            s.recovery_fraction(Instant::now() + Duration::from_secs(600))
                .is_none()
        );
        assert_eq!(s.auto_draft().unwrap().text, "previous text");
    }
    #[test]
    fn keep_text_stages_without_claiming_saved_before_ack() {
        let mut s = State {
            loaded: true,
            ..Default::default()
        };
        assert!(s.keep_text("draft", true));
        assert_eq!(s.clear_after_save.as_deref(), Some("draft"));
        assert_eq!(s.text, "draft", "WriteDraftState reads the current text");
        assert_ne!(s.status(), "Saved locally");
        assert!(s.shelf.is_empty());
        assert!(!s.keep_text("duplicate", true));
    }
    /// An explicit save made while an earlier write is unacknowledged is
    /// staged, survives that write's acknowledgement and goes out next.
    #[test]
    fn keep_text_during_an_unacknowledged_write_goes_out_next() {
        for ok in [true, false] {
            let mut s = State {
                loaded: true,
                ..Default::default()
            };
            s.edit("", "draft", false);
            let earlier = s.revision;
            s.pending = Some(earlier);
            s.pending_shelf = Some(s.visible_shelf().to_vec());
            assert!(s.keep_text("draft", true), "the save is not dropped");
            assert_eq!(s.clear_after_save.as_deref(), Some("draft"));
            s.ack(earlier, ok);
            assert!(
                s.visible_shelf()
                    .iter()
                    .any(|d| !d.auto && d.text == "draft"),
                "ok {ok}: the saved draft outlives the earlier write"
            );
            assert_eq!(s.clear_after_save.as_deref(), Some("draft"));
            assert_ne!(s.status(), "Saved locally", "ok {ok}: not saved yet");
            if ok {
                s.changed = Some(Instant::now() - Duration::from_secs(1));
                assert!(s.ready(), "the saved draft is written next");
            }
        }
    }
    fn resumed_pair() -> State {
        State {
            loaded: true,
            shelf: vec![
                Parked {
                    id: 1,
                    text: "same".into(),
                    auto: false,
                    seen: true,
                },
                Parked {
                    id: 2,
                    text: "same".into(),
                    auto: false,
                    seen: true,
                },
            ],
            ..Default::default()
        }
    }
    #[test]
    fn successful_send_removes_only_captured_identity_after_a_new_resume() {
        let mut s = resumed_pair();
        assert_eq!(s.resume(1).as_deref(), Some("same"));
        let sent = s.resumed.unwrap();
        s.resume(2);
        s.sent(sent);
        assert_eq!(s.resumed, Some(2));
        assert_eq!(
            s.staged_shelf
                .as_ref()
                .unwrap()
                .iter()
                .map(|d| d.id)
                .collect::<Vec<_>>(),
            vec![2]
        );
        assert_eq!(s.shelf.len(), 2, "not persisted until write ack");
        s.pending = Some(s.revision);
        s.pending_shelf = s.staged_shelf.clone();
        s.ack(s.revision, true);
        assert_eq!(s.shelf.iter().map(|d| d.id).collect::<Vec<_>>(), vec![2]);
    }
    #[test]
    fn no_confirmation_retains_resumed_draft_and_failed_write_retains_retry() {
        let mut s = resumed_pair();
        s.resume(1);
        assert_eq!(s.shelf.len(), 2);
        assert!(s.staged_shelf.is_none());
        s.sent(1);
        s.pending = Some(s.revision);
        s.pending_shelf = s.staged_shelf.clone();
        s.ack(s.revision, false);
        assert!(s.failed);
        assert_eq!(s.shelf.len(), 2);
        assert_eq!(s.staged_shelf.as_ref().unwrap().len(), 1);
    }
    #[test]
    fn earlier_write_ack_cannot_resurrect_sent_item() {
        let mut s = resumed_pair();
        s.pending = Some(0);
        s.pending_shelf = Some(s.shelf.clone());
        s.sent(1);
        s.ack(0, true);
        assert_eq!(
            s.staged_shelf
                .as_ref()
                .unwrap()
                .iter()
                .map(|d| d.id)
                .collect::<Vec<_>>(),
            vec![2]
        );
    }
    #[test]
    fn clearing_resumed_text_detaches_identity() {
        let mut s = resumed_pair();
        s.resume(1);
        s.edit("same", "", true);
        s.edit("", "new message", false);
        assert_eq!(s.resumed, None);
        assert_eq!(s.shelf.len(), 2);
    }
    #[test]
    fn auto_capture_accepts_any_nonblank_text_ignoring_old_threshold() {
        for (text, recover) in [
            ("x".repeat(29), true),
            ("ä".repeat(30), true),
            ("x".repeat(31), true),
            ("a\nb".into(), true),
            (" ".repeat(40), false),
        ] {
            let mut s = State::default();
            s.edit(&text, "", true);
            assert_eq!(s.recovery.is_some(), recover, "{text:?}");
        }
        let mut s = State {
            recovery_min_chars: Some(50),
            ..Default::default()
        };
        s.edit(&"x".repeat(30), "", true);
        assert!(s.recovery.is_some());
        s.edit("two\nlines", "", true);
        assert!(
            s.recovery.is_some(),
            "newline rule is independent of preference"
        );
    }
    #[test]
    fn incremental_delete_uses_original_length_and_programmatic_clear_does_not_offer() {
        let original = "x".repeat(30);
        let mut s = State::default();
        s.edit(&original, "x", true);
        s.edit("x", "", true);
        assert_eq!(s.recovery.as_deref(), Some(original.as_str()));
        let mut s = State::default();
        s.edit(&original, "", false);
        assert!(s.recovery.is_none());
    }
    #[test]
    fn shelf_not_loaded_blocks_writes_and_success_commits_count() {
        let mut s = State {
            loaded: true,
            ..Default::default()
        };
        s.loaded = false;
        s.changed = Some(Instant::now() - Duration::from_secs(1));
        assert!(!s.ready());
        s.loaded = true;
        assert!(s.ready());
        s.staged_shelf = Some(vec![Parked {
            id: 1,
            text: "kept".into(),
            auto: false,
            seen: true,
        }]);
        s.pending = Some(s.revision);
        s.ack(s.revision, true);
        assert_eq!(s.shelf.len(), 1);
        assert_eq!(s.status(), "Saved locally");
    }
    #[test]
    fn old_keep_ack_does_not_clear_new_recovery() {
        let mut s = State {
            loaded: true,
            ..Default::default()
        };
        s.pending = Some(1);
        s.revision = 2;
        s.recovery = Some("newer text".into());
        s.pending_recovery = Some("old text".into());
        s.pending_shelf = Some(vec![Parked {
            id: 1,
            text: "old text".into(),
            auto: false,
            seen: true,
        }]);
        s.ack(1, true);
        assert_eq!(s.recovery.as_deref(), Some("newer text"));
        assert_eq!(s.shelf.len(), 1);
    }
    #[test]
    fn top_keep_does_not_consume_recovery_and_unavailable_is_honest() {
        let mut s = State::default();
        assert_eq!(s.status(), "Not saved here until restart");
        s.edit("old", "new", false);
        assert_eq!(s.status(), "Not saved here until restart");
        s.loaded = true;
        s.recovery = Some("unrelated".into());
        s.pending = Some(s.revision);
        s.pending_shelf = Some(vec![Parked {
            id: 2,
            text: "composer text".into(),
            auto: false,
            seen: true,
        }]);
        s.ack(s.revision, true);
        assert_eq!(s.recovery.as_deref(), Some("unrelated"));
    }
    #[test]
    fn unavailable_then_unlocked_still_refuses_destructive_write() {
        assert!(!can_write_shelf(false, false));
        assert!(!can_write_shelf(false, true));
        assert!(can_write_shelf(true, true));
    }
    #[test]
    fn stale_ack_never_claims_new_text_saved() {
        let mut s = State {
            loaded: true,
            ..Default::default()
        };
        s.edit("", "first", false);
        s.pending = Some(s.revision);
        let old = s.revision;
        s.edit("first", "second", false);
        s.ack(old, true);
        assert_eq!(s.status(), "Saving");
        assert_ne!(s.confirmed, Some(s.revision));
    }
    #[test]
    fn failed_keep_preserves_recovery_and_count() {
        let mut s = State {
            loaded: true,
            ..Default::default()
        };
        s.recovery = Some("text".into());
        s.staged_shelf = Some(vec![Parked {
            id: 1,
            text: "text".into(),
            auto: false,
            seen: true,
        }]);
        s.touch();
        s.pending = Some(s.revision);
        s.ack(s.revision, false);
        assert!(s.shelf.is_empty());
        assert!(s.recovery.is_some());
        assert_eq!(s.status(), "Not saved");
    }
    #[test]
    fn gradual_delete_keeps_original_not_last_character() {
        let mut s = State {
            loaded: true,
            ..Default::default()
        };
        let original = "x".repeat(85);
        s.edit(&original, "x", true);
        s.edit("x", "", true);
        assert_eq!(s.recovery, Some(original));
        s.edit("a", "", true);
        assert!(s.deletion_start.is_none());
    }
}

#[cfg(test)]
mod shelf_tests {
    use super::*;
    #[test]
    fn successful_send_invalidates_delete_undo_even_after_ack() {
        let mut state = State {
            loaded: true,
            shelf: vec![Parked {
                id: 1,
                text: "sent".into(),
                auto: false,
                seen: true,
            }],
            ..Default::default()
        };
        assert!(state.delete_draft(1));
        state.sent(1);
        let revision = state.revision;
        state.pending = Some(revision);
        state.pending_shelf = state.staged_shelf.clone();
        state.ack(revision, true);
        assert!(state.sent_removals.is_empty());
        assert!(
            !state.undo_delete(),
            "cannot resurrect a successfully sent draft"
        );
        assert!(state.shelf.is_empty());
    }
    #[test]
    fn deletion_waits_for_ack_and_undo_restores_only_its_identity() {
        let mut state = State {
            loaded: true,
            shelf: vec![
                Parked {
                    id: 1,
                    text: "same".into(),
                    auto: false,
                    seen: true,
                },
                Parked {
                    id: 2,
                    text: "same".into(),
                    auto: false,
                    seen: true,
                },
            ],
            ..Default::default()
        };
        assert!(state.delete_draft(1));
        assert_eq!(state.shelf.len(), 2, "unsaved delete is not confirmed");
        assert_eq!(state.staged_shelf.as_ref().unwrap()[0].id, 2);
        assert!(!state.delete_draft(2), "cannot overwrite staged deletion");
        assert!(!state.undo_delete(), "a staged write cannot be replaced");
        assert_eq!(state.deleted_draft.as_ref().unwrap().id, 1);
        let revision = state.revision;
        state.pending = Some(revision);
        state.pending_shelf = state.staged_shelf.clone();
        state.ack(revision, true);
        assert_eq!(state.shelf.len(), 1);
        assert!(state.undo_delete());
        let restored = state.staged_shelf.as_ref().unwrap();
        assert_eq!(restored.len(), 2);
        assert_eq!(restored.iter().filter(|d| d.id == 1).count(), 1);
        assert!(restored.iter().any(|d| d.id == 2));
    }
}
