//! The updater's commands, answered for whichever backend runs. Updates come
//! from GitHub, not from the chat service, so they work while Beeper is
//! unreachable. A module of its own so the portable adapter harness, which
//! has no updater, can stub it.

use super::{Command, Event, Waker};

/// Starts `command` on its own thread when it is one of the updater's;
/// any other command is ignored and returns `None`.
pub(crate) fn spawn(
    command: Command,
    events: &std::sync::mpsc::Sender<Event>,
    waker: &Waker,
) -> Option<std::thread::JoinHandle<()>> {
    spawn_with(command, events, waker, crate::updates::updater)
}

/// Answers the updater's commands from a thread of their own, because a
/// release check or a download can take seconds or minutes, and emits the
/// `Update*` events the app waits for. `updater` builds the updater; tests
/// pass one without the network. Any other command is ignored and returns
/// `None`.
fn spawn_with(
    command: Command,
    events: &std::sync::mpsc::Sender<Event>,
    waker: &Waker,
    updater: fn(bool) -> anyhow::Result<crate::updates::Updater>,
) -> Option<std::thread::JoinHandle<()>> {
    let events = events.clone();
    let waker = waker.clone();
    let send = move |event: Event| {
        let _ = events.send(event);
        waker.wake();
    };
    let job: Box<dyn FnOnce() + Send> = match command {
        Command::InspectUpdate => Box::new(move || {
            let result = updater(false)
                .map_err(|error| format!("{error:#}"))
                .and_then(|updater| updater.installation().map_err(|reason| reason.to_string()));
            send(Event::UpdateSupport(result));
        }),
        Command::DownloadUpdate {
            trial,
            release,
            source,
        } => Box::new(move || {
            let result = updater(trial)
                .and_then(|updater| {
                    updater
                        .with_source(source)
                        .download(&release, |received, total| {
                            send(Event::UpdateProgress { received, total });
                        })
                })
                .map(Box::new)
                .map_err(|error| format!("{error:#}"));
            send(Event::UpdateDownloaded(result));
        }),
        Command::InstallUpdate {
            prepared,
            arguments,
        } => Box::new(move || {
            let result = updater(false)
                .and_then(|updater| updater.handoff(*prepared, arguments))
                .map_err(|error| format!("{error:#}"));
            send(Event::UpdateInstalling(result));
        }),
        Command::CheckForUpdates { trial } => {
            Box::new(
                move || match updater(trial).and_then(|updater| updater.check()) {
                    Ok(Some(release)) => send(Event::UpdateAvailable {
                        version: release.version,
                        url: release.url,
                    }),
                    Ok(None) => {
                        log::debug!("this is the newest release");
                        send(Event::UpdateCheckDone(None));
                    }
                    Err(error) => {
                        log::debug!("could not check for a newer release: {error:#}");
                        send(Event::UpdateCheckDone(Some(format!("{error:#}"))));
                    }
                },
            )
        }
        _ => return None,
    };
    Some(std::thread::spawn(job))
}

#[cfg(test)]
mod update_command_tests {
    use super::*;
    use crate::updates::{CONFIG, Release, Source, Updater};
    use fastframe_update::{Request, Response, Transport};

    const LATEST: &str = "https://api.github.com/repos/ollisulopuisto/solmu/releases/latest";

    /// GitHub's latest release of Solmu, tagged `tag`; anything else is a 404.
    struct Latest(&'static str);

    impl Transport for Latest {
        fn get(&self, request: &Request<'_>) -> anyhow::Result<Response> {
            if request.url != LATEST {
                return Ok(Response {
                    status: 404,
                    location: None,
                    body: Box::new(std::io::empty()),
                });
            }
            let listing = serde_json::json!({
                "tag_name": self.0,
                "html_url": format!("https://github.com/ollisulopuisto/solmu/releases/tag/{}", self.0),
            });
            Ok(Response::ok(std::io::Cursor::new(listing.to_string())))
        }
    }

    fn newer(_: bool) -> anyhow::Result<Updater> {
        Ok(Updater::new(CONFIG, Latest("v9999.1.1")))
    }

    fn same(_: bool) -> anyhow::Result<Updater> {
        Ok(Updater::new(
            CONFIG,
            Latest(concat!("v", env!("CARGO_PKG_VERSION"))),
        ))
    }

    fn unavailable(_: bool) -> anyhow::Result<Updater> {
        anyhow::bail!("no HTTP client")
    }

    /// Runs `command` to the end and returns every event it emitted.
    fn answer(
        command: Command,
        updater: fn(bool) -> anyhow::Result<Updater>,
    ) -> (bool, Vec<Event>) {
        let (events, received) = std::sync::mpsc::channel();
        let handled = spawn_with(command, &events, &Waker::default(), updater)
            .map(|job| job.join().unwrap())
            .is_some();
        drop(events);
        (handled, received.iter().collect())
    }

    #[test]
    fn a_check_announces_a_newer_release() {
        let (handled, events) = answer(Command::CheckForUpdates { trial: false }, newer);
        assert!(handled);
        match events.as_slice() {
            [Event::UpdateAvailable { version, url }] => {
                assert_eq!(version, "9999.1.1");
                assert_eq!(
                    url,
                    "https://github.com/ollisulopuisto/solmu/releases/tag/v9999.1.1"
                );
            }
            other => panic!("expected one UpdateAvailable, got {other:?}"),
        }
    }

    /// A check by hand needs an answer when nothing is newer or the check
    /// failed, so the check reports both; the app stays quiet about them
    /// unless the user asked.
    #[test]
    fn a_check_reports_the_newest_release_and_a_failure() {
        for updater in [same as fn(bool) -> _, unavailable] {
            let (handled, events) = answer(Command::CheckForUpdates { trial: false }, updater);
            assert!(handled);
            assert!(
                matches!(events.as_slice(), [Event::UpdateCheckDone(_)]),
                "{events:?}"
            );
        }
    }

    /// The choice reaches the updater of the check and of the download.
    #[test]
    fn a_trial_reader_checks_and_downloads_as_one() {
        fn asked(trial: bool) -> anyhow::Result<Updater> {
            anyhow::bail!("trial: {trial}")
        }
        for trial in [false, true] {
            let said = format!("trial: {trial}");
            let (_, events) = answer(Command::CheckForUpdates { trial }, asked);
            assert!(
                matches!(events.as_slice(), [Event::UpdateCheckDone(Some(error))] if *error == said),
                "{events:?}"
            );
            let download = Command::DownloadUpdate {
                trial,
                release: Release {
                    version: "9999.1.1".into(),
                    url: String::new(),
                },
                source: Source::github(),
            };
            let (_, events) = answer(download, asked);
            assert!(
                matches!(events.as_slice(), [Event::UpdateDownloaded(Err(error))] if *error == said),
                "{events:?}"
            );
        }
    }

    #[test]
    fn inspect_and_download_report_their_failure() {
        let (handled, events) = answer(Command::InspectUpdate, unavailable);
        assert!(handled);
        assert!(
            matches!(events.as_slice(), [Event::UpdateSupport(Err(error))] if error == "no HTTP client"),
            "{events:?}"
        );

        let download = Command::DownloadUpdate {
            trial: false,
            release: Release {
                version: "9999.1.1".into(),
                url: "https://github.com/ollisulopuisto/solmu/releases/tag/v9999.1.1".into(),
            },
            source: Source::github(),
        };
        let (handled, events) = answer(download, unavailable);
        assert!(handled);
        assert!(
            matches!(events.as_slice(), [Event::UpdateDownloaded(Err(error))] if error == "no HTTP client"),
            "{events:?}"
        );
    }

    #[test]
    fn other_commands_are_left_alone() {
        let (handled, events) = answer(Command::Resumed, newer);
        assert!(!handled);
        assert!(events.is_empty());
    }
}
