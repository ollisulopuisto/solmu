//! Which app opens `whatsapp:` links, and the change the person can ask for.
//!
//! macOS keeps the choice, so Settings reads it back rather than keeping a
//! copy. Solmu asks for a change only after a click in Settings. macOS then
//! asks the person itself, and leaving the old app in place is an ordinary
//! answer. The only thing Solmu stores is the app that had the links before,
//! to be able to give them back.

use serde::{Deserialize, Serialize};

/// An app that opens the links.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Handler {
    /// Its bundle identifier.
    pub id: String,
    /// Its name as Finder shows it.
    pub name: String,
}

/// What macOS says about the links now.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Found {
    /// The app that opens them, if any.
    pub current: Option<Handler>,
    /// Whether that app is Solmu.
    pub ours: bool,
    /// Whether the app stored from before the change is still installed.
    pub before_installed: bool,
}

/// What to do about the links.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Wish {
    /// Only read which app opens them.
    Read,
    /// Let Solmu open them.
    Take,
    /// Give them back to the app that had them before Solmu.
    Restore,
}

/// A finished read or change.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Outcome {
    pub wish: Wish,
    /// How it stands afterwards; `None` where Solmu cannot open the links.
    pub found: Option<Found>,
}

/// Remembers the app that has the links before Solmu asks for them.
pub fn remember(_found: Option<&Found>, _before: &mut Option<Handler>) {}

/// Whether the change that was asked for did not happen.
pub fn finish(_outcome: &Outcome, _before: &mut Option<Handler>) -> bool {
    false
}

/// The state of the links.
#[derive(Default)]
pub struct LinkHandler {
    /// What the last read or change found.
    pub found: Option<Found>,
    /// Every read and change asked for, on any system.
    #[cfg(test)]
    pub wishes: Vec<Wish>,
}

#[cfg(all(test, feature = "demo"))]
mod tests {
    use super::*;

    fn other() -> Handler {
        Handler {
            id: "net.example.chat".into(),
            name: "Example Chat".into(),
        }
    }

    fn found(ours: bool) -> Found {
        Found {
            current: Some(if ours {
                Handler {
                    id: "net.example.solmu".into(),
                    name: "Solmu".into(),
                }
            } else {
                other()
            }),
            ours,
            before_installed: true,
        }
    }

    fn outcome(wish: Wish, ours: bool) -> Outcome {
        Outcome {
            wish,
            found: Some(found(ours)),
        }
    }

    #[test]
    fn the_app_that_had_the_links_is_kept_for_as_long_as_solmu_has_them() {
        let mut before = None;
        remember(Some(&found(false)), &mut before);
        assert_eq!(before, Some(other()), "stored before the change");
        assert!(!finish(&outcome(Wish::Take, true), &mut before));
        assert_eq!(before, Some(other()), "still there to give them back to");
        // Asking again while Solmu has them must not store Solmu itself.
        remember(Some(&found(true)), &mut before);
        assert_eq!(before, Some(other()));
        assert!(!finish(&outcome(Wish::Restore, false), &mut before));
        assert_eq!(before, None, "nothing left to give back");
    }

    #[test]
    fn keeping_the_old_app_changes_nothing_and_stores_nothing() {
        let mut before = None;
        remember(Some(&found(false)), &mut before);
        assert!(
            finish(&outcome(Wish::Take, false), &mut before),
            "the links stayed where they were"
        );
        assert_eq!(before, None);
        // Kept in Solmu when asked to give them back: still possible later.
        let mut before = Some(other());
        assert!(finish(&outcome(Wish::Restore, true), &mut before));
        assert_eq!(before, Some(other()));
    }

    #[test]
    fn a_read_forgets_a_stored_app_once_the_links_moved_elsewhere() {
        let mut before = Some(other());
        assert!(!finish(&outcome(Wish::Read, true), &mut before));
        assert_eq!(before, Some(other()));
        assert!(!finish(&outcome(Wish::Read, false), &mut before));
        assert_eq!(before, None);
    }

    #[test]
    fn a_change_that_could_not_be_read_back_claims_nothing() {
        let mut before = Some(other());
        let blind = Outcome {
            wish: Wish::Take,
            found: None,
        };
        assert!(!finish(&blind, &mut before));
        assert_eq!(before, Some(other()));
    }
}
