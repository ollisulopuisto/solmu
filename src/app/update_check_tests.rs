//! Checking for updates by hand (owner request, 2026-12-20): the macOS
//! Solmu menu, the command palette and Settings > General each ask now,
//! even with the daily check off.

use super::*;

fn app() -> (tempfile::TempDir, App) {
    let root = tempfile::tempdir().unwrap();
    let settings = crate::settings::Settings {
        check_for_updates: false,
        ..Default::default()
    };
    let (app, _) = App::headless(crate::paths::AppDirs::under(root.path()), settings);
    (root, app)
}

#[test]
fn the_menu_item_checks_now_even_with_the_daily_check_off() {
    let (_root, mut app) = app();
    assert!(
        crate::ui::keys::MENU_COMMANDS.contains(&"check-for-updates"),
        "the Solmu menu sends check-for-updates"
    );
    let actions = crate::ui::keys::menu_actions(&app, "check-for-updates");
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
