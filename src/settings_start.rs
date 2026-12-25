//! Reads the settings at start. A settings file that cannot be read must not
//! open chats that the app lock was hiding, and one value this version does
//! not know, say after going back from a newer one, must not cost the rest.

use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use serde::de::DeserializeOwned;
use serde_json::Value;

use crate::app_lock;
use crate::i18n::{Locale, gettext};
use crate::paths::AppDirs;
use crate::settings::Settings;

/// What the app lock's own file holds while no password is set.
const OFF: &str = "off";

/// What became of a settings file that could not be read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Unreadable {
    /// It was moved here, and saving starts a new file.
    MovedTo(PathBuf),
    /// It is still here, so nothing may be saved over it.
    LeftAt(PathBuf),
    /// Some of its values were not known. The rest is in use, and the file as
    /// it was is here.
    Partly(PathBuf),
}

impl Unreadable {
    /// What the window says about it.
    pub fn message(&self, locale: Locale) -> String {
        let (text, path) = match self {
            Self::MovedTo(path) => (
                gettext(
                    locale,
                    "Solmu could not read your settings and started with the default ones. Your old settings are in this file: {path}",
                ),
                path,
            ),
            Self::LeftAt(path) => (
                gettext(
                    locale,
                    "Solmu could not read your settings and started with the default ones. Changes to settings are not saved until this file can be read: {path}",
                ),
                path,
            ),
            Self::Partly(path) => (
                gettext(
                    locale,
                    "Solmu did not recognize some of your settings and uses the default ones for them. Your old settings are in this file: {path}",
                ),
                path,
            ),
        };
        text.replace("{path}", &path.display().to_string())
    }
}

/// The parts of `value` that `reads` accepts: whole where it can be, else
/// without the fields and list entries it does not. `None` when nothing is
/// left that it accepts.
fn known(value: Value, reads: &dyn Fn(&Value) -> bool) -> Option<Value> {
    if reads(&value) {
        return Some(value);
    }
    // Each part is tried alone, in the place it has in the whole.
    let rest = match value {
        Value::Object(fields) => Value::Object(
            fields
                .into_iter()
                .filter_map(|(name, field)| {
                    let alone = |field: &Value| {
                        reads(&Value::Object(
                            [(name.clone(), field.clone())].into_iter().collect(),
                        ))
                    };
                    let field = known(field, &alone)?;
                    Some((name, field))
                })
                .collect(),
        ),
        Value::Array(entries) => Value::Array(
            entries
                .into_iter()
                .filter_map(|entry| {
                    known(entry, &|entry| reads(&Value::Array(vec![entry.clone()])))
                })
                .collect(),
        ),
        _ => return None,
    };
    reads(&rest).then_some(rest)
}

/// Settings from the text of their file, and whether every value in it was
/// known. `None` when it is no settings file at all.
pub fn read_known<T: DeserializeOwned>(text: &str) -> Option<(T, bool)> {
    if let Ok(settings) = serde_json::from_str(text) {
        return Some((settings, true));
    }
    let fields: serde_json::Map<String, Value> = serde_json::from_str(text).ok()?;
    let rest = known(Value::Object(fields), &|value| {
        T::deserialize(value).is_ok()
    })?;
    Some((serde_json::from_value(rest).ok()?, false))
}

/// What a file says about the app lock's password.
enum Lock {
    /// No password is set, or the file does not say.
    Off,
    /// The verifier of the password.
    On(String),
    /// A password is set, but its verifier is damaged.
    Lost,
}

/// The settings to start with. When the settings file cannot be read, they
/// are the default ones, with the app lock's password from its own file or
/// from what is left of the settings.
pub fn load(dirs: &AppDirs) -> Settings {
    let path = dirs.settings_file();
    let lock_file = dirs.app_lock_file();
    let error = match Settings::read_known(&path) {
        Ok((mut settings, whole)) => {
            if let Err(error) = keep_lock(&lock_file, settings.app_lock_hash.as_deref()) {
                log::warn!("could not save the app lock's own file: {error}");
            }
            if !whole {
                log::warn!("some settings are not known to this version");
                settings.unreadable = Some(keep_copy(&path, &settings));
            }
            return settings;
        }
        Err(error) => error,
    };
    let damaged = error.kind() == ErrorKind::InvalidData;
    let missing = error.kind() == ErrorKind::NotFound;
    if !missing {
        log::warn!("could not read the settings, using the default ones: {error}");
    }
    let lock = match own_file(&lock_file) {
        Lock::On(verifier) => Lock::On(verifier),
        own if damaged => match left_in(&std::fs::read(&path).unwrap_or_default()) {
            Lock::Off => own,
            left => left,
        },
        own => own,
    };
    let (app_lock_hash, lost) = match lock {
        Lock::Off => (None, false),
        Lock::On(verifier) => (Some(verifier), false),
        Lock::Lost => (Some(app_lock::LOST.to_owned()), true),
    };
    let unreadable = if damaged && !lost {
        // The password is safe in its own file before the settings move.
        match keep_lock(&lock_file, app_lock_hash.as_deref()).and_then(|()| move_aside(&path)) {
            Ok(kept) => Some(Unreadable::MovedTo(kept)),
            Err(error) => {
                log::warn!("could not move the damaged settings: {error}");
                Some(Unreadable::LeftAt(path))
            }
        }
    } else {
        (!missing || lost).then_some(Unreadable::LeftAt(path))
    };
    Settings {
        app_lock_hash,
        unreadable,
        ..Settings::default()
    }
}

/// The contents of the app lock's own file for the settings' `verifier`.
pub fn lock_file_contents(verifier: Option<&str>) -> String {
    verifier.unwrap_or(OFF).to_owned()
}

/// Brings the app lock's own file in line with the settings' `verifier`.
fn keep_lock(lock_file: &Path, verifier: Option<&str>) -> std::io::Result<()> {
    let kept = match (own_file(lock_file), verifier) {
        (Lock::Off, None) => true,
        (Lock::On(own), Some(verifier)) => own == verifier,
        _ => false,
    };
    if kept {
        return Ok(());
    }
    fastframe_file::write_private(lock_file, lock_file_contents(verifier))
}

fn own_file(lock_file: &Path) -> Lock {
    match std::fs::read_to_string(lock_file) {
        Err(error) if error.kind() == ErrorKind::NotFound => Lock::Off,
        Ok(text) if text == OFF => Lock::Off,
        Ok(text) if app_lock::is_verifier(&text) => Lock::On(text),
        _ => Lock::Lost,
    }
}

/// What damaged settings still say. Versions before the app lock had its own
/// file kept its password nowhere else.
fn left_in(settings: &[u8]) -> Lock {
    let text = String::from_utf8_lossy(settings);
    let Some(value) = text
        .split_once("\"app_lock_hash\"")
        .and_then(|(_, rest)| rest.trim_start().strip_prefix(':'))
        .and_then(|rest| rest.trim_start().strip_prefix('"'))
    else {
        return Lock::Off;
    };
    match value.split_once('"') {
        Some((verifier, _)) if app_lock::is_verifier(verifier) => Lock::On(verifier.to_owned()),
        _ => Lock::Lost,
    }
}

/// Keeps the file with unknown values under another name and saves what was
/// known in its place, so the next start finds nothing unknown.
fn keep_copy(path: &Path, settings: &Settings) -> Unreadable {
    let copied = std::fs::read(path).and_then(|contents| {
        let copy = free_name(path);
        fastframe_file::write_private(&copy, contents)?;
        settings.save(path)?;
        Ok(copy)
    });
    match copied {
        Ok(copy) => Unreadable::Partly(copy),
        Err(error) => {
            log::warn!("could not keep a copy of the settings: {error}");
            Unreadable::LeftAt(path.to_owned())
        }
    }
}

/// Renames the damaged settings to a name nothing else has.
pub fn move_aside(path: &Path) -> std::io::Result<PathBuf> {
    let kept = free_name(path);
    std::fs::rename(path, &kept)?;
    Ok(kept)
}

/// A name beside the settings that nothing else has.
fn free_name(path: &Path) -> PathBuf {
    let mut kept = path.with_file_name("settings-unreadable.json");
    let mut number = 2;
    while kept.symlink_metadata().is_ok() {
        kept = path.with_file_name(format!("settings-unreadable-{number}.json"));
        number += 1;
    }
    kept
}

#[cfg(test)]
mod tests {
    use super::*;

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
    fn a_value_this_version_does_not_know_costs_only_itself() {
        let (_root, dirs) = dirs();
        let mut settings = Settings {
            app_lock_hash: Some(app_lock::verifier(PASSWORD)),
            enter_sends: false,
            ..Settings::default()
        };
        let beeper = &mut settings.beeper;
        beeper.incognito = true;
        beeper.chat_names.insert("a".into(), "Aino".into());
        for account in ["signal", "telegram"] {
            let account = beeper.accounts.entry(account.into()).or_default();
            account.notifications = false;
        }
        settings.save(&dirs.settings_file()).unwrap();
        // What a newer version may have written: a choice at the top, one
        // inside an account, and one entry of a list.
        let mut newer: serde_json::Value =
            serde_json::from_slice(&std::fs::read(dirs.settings_file()).unwrap()).unwrap();
        newer["theme"] = "aurora".into();
        newer["beeper"]["accounts"]["signal"]["inbox"] = "aurora".into();
        let known =
            serde_json::json!([{"origin": "o", "account": "signal", "chat": "a"}, "People"]);
        let unknown =
            serde_json::json!([{"origin": "o", "account": "signal", "chat": "b"}, "aurora"]);
        newer["beeper"]["category_overrides"] = [known, unknown].into_iter().collect();
        let newer = serde_json::to_vec(&newer).unwrap();
        std::fs::write(dirs.settings_file(), &newer).unwrap();

        // The same on the next start, which reads what this one saved.
        for start in 1..=2 {
            let read = load(&dirs);
            assert!(read.beeper.incognito, "start {start}");
            assert!(!read.enter_sends);
            assert_eq!(read.beeper.chat_names["a"], "Aino");
            assert!(!read.beeper.accounts["signal"].notifications);
            assert!(!read.beeper.accounts["telegram"].notifications);
            assert_eq!(read.beeper.category_overrides.len(), 1);
            assert_eq!(read.theme, Settings::default().theme);
            assert!(opens_with(&read, PASSWORD));
        }
        assert!(holds(&dirs, &newer), "the newer file is kept");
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
