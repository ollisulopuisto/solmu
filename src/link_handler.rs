//! Which app opens `whatsapp:` links, and the change the person can ask for.
//!
//! macOS keeps the choice, so Settings reads it back rather than keeping a
//! copy. Solmu asks for a change only after a click in Settings. macOS then
//! asks the person itself, and leaving the old app in place is an ordinary
//! answer. The only thing Solmu stores is the app that had the links before,
//! to be able to give them back.

use std::sync::mpsc::{Receiver, TryRecvError};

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
pub fn remember(found: Option<&Found>, before: &mut Option<Handler>) {
    if let Some(found) = found
        && !found.ours
    {
        before.clone_from(&found.current);
    }
}

/// Whether the change that was asked for did not happen: the person kept the
/// app they had, or macOS refused. Forgets the stored app once Solmu no
/// longer has the links, so that it can never go stale.
pub fn finish(outcome: &Outcome, before: &mut Option<Handler>) -> bool {
    let Some(found) = &outcome.found else {
        return false;
    };
    if !found.ours {
        *before = None;
    }
    match outcome.wish {
        Wish::Read => false,
        Wish::Take => !found.ours,
        Wish::Restore => found.ours,
    }
}

/// The state of the links and the one read or change in flight.
#[derive(Default)]
pub struct LinkHandler {
    /// What the last read or change found.
    pub found: Option<Found>,
    /// Whether the last frame showed Settings: each opening reads again.
    pub shown: bool,
    asked: bool,
    /// Every read and change asked for, on any system.
    #[cfg(test)]
    pub wishes: Vec<Wish>,
    job: Option<Receiver<Outcome>>,
}

impl LinkHandler {
    /// Whether a change waits for the person's answer to macOS.
    pub fn asking(&self) -> bool {
        self.asked && self.job.is_some()
    }

    /// Starts a read or change on a thread of its own: Launch Services may
    /// block, and a change waits for the person.
    pub fn start(&mut self, wish: Wish, before: Option<Handler>, wake: impl Fn() + Send + 'static) {
        if self.asking() {
            return;
        }
        #[cfg(test)]
        self.wishes.push(wish);
        if !cfg!(target_os = "macos") {
            return;
        }
        let (sender, receiver) = std::sync::mpsc::channel();
        let spawned = std::thread::Builder::new()
            .name("link-handler".into())
            .spawn(move || {
                let _ = sender.send(Outcome {
                    wish,
                    found: act(wish, before.as_ref()),
                });
                wake();
            });
        match spawned {
            Ok(_) => {
                self.asked = wish != Wish::Read;
                self.job = Some(receiver);
            }
            Err(error) => log::warn!("could not read which app opens the links: {error}"),
        }
    }

    /// The finished read or change, if there is one.
    pub fn poll(&mut self) -> Option<Outcome> {
        let result = self.job.as_ref()?.try_recv();
        if matches!(result, Err(TryRecvError::Empty)) {
            return None;
        }
        self.job = None;
        result.ok()
    }
}

#[cfg(not(target_os = "macos"))]
fn act(_wish: Wish, _before: Option<&Handler>) -> Option<Found> {
    None
}

#[cfg(target_os = "macos")]
fn act(wish: Wish, before: Option<&Handler>) -> Option<Found> {
    macos::act(wish, before)
}

#[cfg(target_os = "macos")]
mod macos {
    use std::time::Duration;

    use block2::RcBlock;
    use objc2::rc::{Retained, autoreleasepool};
    use objc2::runtime::NSObjectProtocol;
    use objc2_app_kit::NSWorkspace;
    use objc2_foundation::{NSBundle, NSError, NSFileManager, NSString, NSURL};

    use super::{Found, Handler, Wish};

    /// How long the person has to answer macOS before Settings shows the
    /// state again. A later answer still counts, and the next read finds it.
    const ANSWER: Duration = Duration::from_secs(120);

    pub fn act(wish: Wish, before: Option<&Handler>) -> Option<Found> {
        autoreleasepool(|_| {
            // Only an installed bundle can be the app for a kind of link.
            let bundle = NSBundle::mainBundle();
            let own = bundle.bundleIdentifier()?.to_string();
            let workspace = NSWorkspace::sharedWorkspace();
            // Asking for a change needs macOS 12.
            if !workspace.respondsToSelector(objc2::sel!(
                setDefaultApplicationAtURL:toOpenURLsWithScheme:completionHandler:
            )) {
                return None;
            }
            let target = match wish {
                Wish::Read => None,
                Wish::Take => Some(bundle.bundleURL()),
                Wish::Restore => before.and_then(|before| installed(&workspace, before)),
            };
            let taken = target.is_some_and(|app| set(&workspace, &app));
            let mut found = read(&workspace, &own, before)?;
            // Launch Services may answer a moment late after a change.
            for _ in 0..10 {
                if !taken || found.ours == (wish == Wish::Take) {
                    break;
                }
                std::thread::sleep(Duration::from_millis(200));
                found = read(&workspace, &own, before)?;
            }
            Some(found)
        })
    }

    fn installed(workspace: &NSWorkspace, app: &Handler) -> Option<Retained<NSURL>> {
        workspace.URLForApplicationWithBundleIdentifier(&NSString::from_str(&app.id))
    }

    fn read(workspace: &NSWorkspace, own: &str, before: Option<&Handler>) -> Option<Found> {
        let link = NSURL::URLWithString(&NSString::from_str("whatsapp://send"))?;
        let current = workspace
            .URLForApplicationToOpenURL(&link)
            .and_then(|url| describe(&url));
        Some(Found {
            ours: current.as_ref().is_some_and(|app| app.id == own),
            current,
            before_installed: before.is_some_and(|app| installed(workspace, app).is_some()),
        })
    }

    fn describe(url: &NSURL) -> Option<Handler> {
        let id = NSBundle::bundleWithURL(url)?.bundleIdentifier()?;
        let path = url.path()?;
        let name = NSFileManager::defaultManager().displayNameAtPath(&path);
        let name = name.to_string();
        Some(Handler {
            id: id.to_string(),
            name: name.strip_suffix(".app").unwrap_or(&name).to_owned(),
        })
    }

    /// Asks macOS to let `app` open the links and waits for the answer.
    fn set(workspace: &NSWorkspace, app: &NSURL) -> bool {
        let (sender, receiver) = std::sync::mpsc::channel();
        let done = RcBlock::new(move |error: *mut NSError| {
            // SAFETY: AppKit passes nil or an error that lives for the call.
            let error = unsafe { error.as_ref() };
            if let Some(error) = error {
                log::info!("the app for the links stayed: {}", error.code());
            }
            let _ = sender.send(error.is_none());
        });
        workspace.setDefaultApplicationAtURL_toOpenURLsWithScheme_completionHandler(
            app,
            &NSString::from_str("whatsapp"),
            Some(&done),
        );
        receiver.recv_timeout(ANSWER).unwrap_or(false)
    }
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
