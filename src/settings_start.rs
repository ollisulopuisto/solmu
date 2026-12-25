//! Reads the settings at start. A settings file that cannot be read must not
//! open chats that the app lock was hiding.

use std::path::PathBuf;

use crate::paths::AppDirs;
use crate::settings::Settings;

/// What became of a settings file that could not be read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Unreadable {
    /// It was moved here, and saving starts a new file.
    MovedTo(PathBuf),
    /// It is still here, so nothing may be saved over it.
    LeftAt(PathBuf),
}

/// The settings to start with.
pub fn load(dirs: &AppDirs) -> Settings {
    Settings::load(&dirs.settings_file())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app_lock;

    const PASSWORD: &str = "open-sesame";

    fn dirs() -> (tempfile::TempDir, AppDirs) {
        let root = tempfile::tempdir().unwrap();
        let dirs = AppDirs::under(root.path());
        dirs.ensure().unwrap();
        (root, dirs)
    }

    /// Saves settings with (or without) an app lock, as an earlier version
    /// left them, and gives back their text.
    fn saved(dirs: &AppDirs, password: Option<&str>) -> String {
        let settings = Settings {
            app_lock_hash: password.map(app_lock::verifier),
            ..Settings::default()
        };
        settings.save(&dirs.settings_file()).unwrap();
        std::fs::read_to_string(dirs.settings_file()).unwrap()
    }

    fn opens_with(settings: &Settings, password: &str) -> bool {
        let hash = settings.app_lock_hash.as_deref().expect("a lock");
        app_lock::verifies(hash, password)
    }

    /// Every file beside the settings, so a kept one is found by its bytes.
    fn holds(dirs: &AppDirs, contents: &[u8]) -> bool {
        std::fs::read_dir(&dirs.config)
            .unwrap()
            .any(|entry| std::fs::read(entry.unwrap().path()).is_ok_and(|found| found == contents))
    }

    #[test]
    fn a_cut_off_settings_file_keeps_the_password_it_still_names() {
        let (_root, dirs) = dirs();
        let text = saved(&dirs, Some(PASSWORD));
        let cut = &text[..text.find("\"app_lock_touch_id\"").unwrap()];
        std::fs::write(dirs.settings_file(), cut).unwrap();
        // Also on the next start, whatever this one did with the file.
        for _ in 0..2 {
            let settings = load(&dirs);
            assert!(settings.app_lock_hash.is_some());
            assert!(opens_with(&settings, PASSWORD));
            assert!(!opens_with(&settings, "another-password"));
        }
        assert!(holds(&dirs, cut.as_bytes()), "the damaged file is kept");
    }

    #[test]
    fn a_value_this_version_does_not_know_keeps_the_password() {
        let (_root, dirs) = dirs();
        let text = saved(&dirs, Some(PASSWORD)).replace(
            "\"check_for_updates\": true",
            "\"check_for_updates\": \"weekly\"",
        );
        assert!(text.contains("weekly"));
        std::fs::write(dirs.settings_file(), &text).unwrap();
        let settings = load(&dirs);
        assert!(settings.app_lock_hash.is_some());
        assert!(opens_with(&settings, PASSWORD));
        assert!(holds(&dirs, text.as_bytes()));
    }

    #[test]
    fn settings_damaged_beyond_reading_keep_the_password_of_the_last_good_start() {
        for damage in [&b""[..], b"\xff\xfe\x00\x00", b"{}}", b"null"] {
            let (_root, dirs) = dirs();
            saved(&dirs, Some(PASSWORD));
            assert!(opens_with(&load(&dirs), PASSWORD));
            std::fs::write(dirs.settings_file(), damage).unwrap();
            for _ in 0..2 {
                let settings = load(&dirs);
                assert!(settings.app_lock_hash.is_some(), "after {damage:?}");
                assert!(opens_with(&settings, PASSWORD));
            }
            assert!(holds(&dirs, damage));
        }
    }

    #[test]
    fn settings_that_cannot_be_opened_keep_the_password_and_stay_in_place() {
        let (_root, dirs) = dirs();
        saved(&dirs, Some(PASSWORD));
        load(&dirs);
        // A folder of that name stands for any file the system will not read.
        std::fs::remove_file(dirs.settings_file()).unwrap();
        std::fs::create_dir(dirs.settings_file()).unwrap();
        let settings = load(&dirs);
        assert!(settings.app_lock_hash.is_some());
        assert!(opens_with(&settings, PASSWORD));
        assert_eq!(
            settings.unreadable,
            Some(Unreadable::LeftAt(dirs.settings_file()))
        );
        assert!(dirs.settings_file().is_dir());
    }

    #[test]
    fn missing_settings_keep_the_password_of_the_last_good_start() {
        let (_root, dirs) = dirs();
        saved(&dirs, Some(PASSWORD));
        load(&dirs);
        std::fs::remove_file(dirs.settings_file()).unwrap();
        let settings = load(&dirs);
        assert!(settings.app_lock_hash.is_some());
        assert!(opens_with(&settings, PASSWORD));
    }

    #[test]
    fn a_damaged_password_check_stays_locked_and_touches_nothing() {
        let (_root, dirs) = dirs();
        let text = saved(&dirs, Some(PASSWORD));
        let hash = text.find("pbkdf2-sha256$").unwrap();
        let cut = text.as_bytes()[..hash + 30].to_vec();
        let mut foreign = text.clone().into_bytes();
        foreign[hash + 30] = 0xff;
        for damaged in [cut, foreign] {
            std::fs::write(dirs.settings_file(), &damaged).unwrap();
            for _ in 0..2 {
                let settings = load(&dirs);
                assert!(settings.app_lock_hash.is_some());
                assert!(!opens_with(&settings, PASSWORD));
                assert_eq!(
                    settings.unreadable,
                    Some(Unreadable::LeftAt(dirs.settings_file()))
                );
                assert_eq!(
                    std::fs::read(dirs.settings_file()).unwrap(),
                    damaged,
                    "repairing the file by hand is the way back"
                );
            }
        }
        // Repaired, it opens with the same password again.
        std::fs::write(dirs.settings_file(), &text).unwrap();
        let settings = load(&dirs);
        assert!(opens_with(&settings, PASSWORD));
        assert_eq!(settings.unreadable, None);
    }

    #[test]
    fn without_a_lock_damaged_settings_open_with_the_defaults_and_are_kept() {
        let (_root, dirs) = dirs();
        let text = saved(&dirs, None);
        let at = text.find("\"app_lock_hash\"").unwrap();
        let mut kept = Vec::new();
        // Cut before the lock is named, inside its name, inside `null`, after.
        for end in [at / 2, at + 5, at + 15, at + 19, at + 30] {
            std::fs::write(dirs.settings_file(), &text[..end]).unwrap();
            let settings = load(&dirs);
            assert_eq!(settings.app_lock_hash, None, "cut at {end}");
            let Some(Unreadable::MovedTo(path)) = settings.unreadable else {
                panic!("the damaged file was not moved: {:?}", settings.unreadable);
            };
            kept.push((path, text[..end].to_owned()));
        }
        for (path, contents) in kept {
            assert_eq!(std::fs::read_to_string(path).unwrap(), contents);
        }
    }

    #[test]
    fn a_first_start_has_no_lock_and_reports_nothing() {
        let (_root, dirs) = dirs();
        assert_eq!(load(&dirs), Settings::default());
        saved(&dirs, None);
        assert_eq!(load(&dirs), Settings::default());
    }
}
