//! Checking for updates by hand (owner request, 2026-12-20): the macOS
//! Solmu menu, the command palette and Settings > General each ask now,
//! even with the daily check off.

use super::*;

fn app() -> (tempfile::TempDir, App) {
    let (root, app, _) = with_events();
    (root, app)
}

/// The app and the sender its backend events arrive on.
fn with_events() -> (tempfile::TempDir, App, std::sync::mpsc::Sender<Event>) {
    let root = tempfile::tempdir().unwrap();
    let settings = crate::settings::Settings {
        check_for_updates: false,
        ..Default::default()
    };
    let (app, events) = App::headless(crate::paths::AppDirs::under(root.path()), settings);
    (root, app, events)
}

/// Delivers `event` as the backend would.
fn deliver(app: &mut App, events: &std::sync::mpsc::Sender<Event>, event: Event) {
    events.send(event).unwrap();
    app.handle_events();
}

#[test]
fn the_menu_item_checks_now_even_with_the_daily_check_off() {
    let (_root, mut app) = app();
    assert!(
        crate::ui::keys::MENU_COMMANDS.contains(&"check-for-updates"),
        "the Solmu menu sends check-for-updates"
    );
    let actions =
        crate::ui::keys::menu_actions(&app, &egui::Context::default(), "check-for-updates");
    assert!(!actions.is_empty(), "Check for Updates does something");
    app.actions.extend(actions);
    app.apply_queued_for_test(&egui::Context::default());
    assert!(app.last_update_check.is_some(), "a check was asked for now");
}

#[test]
fn the_palette_offers_check_for_updates() {
    let (_root, app) = app();
    let rows = crate::ui::palette::entries(&app, "update");
    assert!(
        rows.iter().any(|row| row.title == "Check for updates"),
        "{:?}",
        rows.iter().map(|row| &row.title).collect::<Vec<_>>()
    );
}

#[test]
fn a_check_asked_for_says_when_solmu_is_up_to_date_or_the_check_failed() {
    let (_root, mut app, events) = with_events();
    let ctx = egui::Context::default();
    for (answer, message) in [
        (None, "Solmu is up to date."),
        (Some("offline".to_owned()), "Could not check for updates."),
    ] {
        app.toasts.clear();
        app.actions.push(Action::CheckForUpdates);
        app.apply_queued_for_test(&ctx);
        assert!(app.update_check_asked);
        deliver(&mut app, &events, Event::UpdateCheckDone(answer));
        let toasts: Vec<_> = app.toasts.iter().map(|toast| &toast.message).collect();
        assert_eq!(toasts, [message]);
        assert!(!app.update_check_asked);
    }
}

/// Turning trial versions on or off asks again at once, and an offer that
/// belonged to the other choice goes.
#[test]
fn choosing_trial_versions_checks_again() {
    let (_root, mut app, events) = with_events();
    let ctx = egui::Context::default();
    assert!(!app.settings.trial_updates, "nobody gets them unasked");
    for trial in [true, false] {
        app.last_update_check = Some(std::time::Instant::now());
        deliver(
            &mut app,
            &events,
            Event::UpdateAvailable {
                version: "99.1.1".into(),
                url: "https://example.invalid/release".into(),
            },
        );
        app.actions.push(Action::SetTrialUpdates(trial));
        app.apply_queued_for_test(&ctx);
        assert_eq!(app.settings.trial_updates, trial);
        assert!(app.update.is_none() && app.last_update_check.is_none());
    }
    // An update on its way was chosen: the switch does not take it back.
    app.update = Some(crate::updates::Release {
        version: "99.1.1".into(),
        url: String::new(),
    });
    app.update_download = crate::updates::DownloadState::Downloading {
        received: 1,
        total: 2,
    };
    app.actions.push(Action::SetTrialUpdates(true));
    app.apply_queued_for_test(&ctx);
    assert!(app.update.is_some());
}

#[test]
fn the_daily_check_stays_quiet_when_nothing_is_newer() {
    let (_root, mut app, events) = with_events();
    deliver(&mut app, &events, Event::UpdateCheckDone(None));
    deliver(
        &mut app,
        &events,
        Event::UpdateCheckDone(Some("offline".into())),
    );
    assert!(app.toasts.is_empty());
}

#[test]
fn a_check_asked_for_that_finds_a_release_opens_it() {
    let (_root, mut app, events) = with_events();
    let ctx = egui::Context::default();
    app.actions.push(Action::CheckForUpdates);
    app.apply_queued_for_test(&ctx);
    deliver(
        &mut app,
        &events,
        Event::UpdateAvailable {
            version: "99.1.1".into(),
            url: "https://example.invalid/release".into(),
        },
    );
    app.apply_queued_for_test(&ctx);
    assert!(app.show_update, "the update dialog opens");
}
