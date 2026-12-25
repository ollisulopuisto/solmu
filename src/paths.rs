//! Where Solmu keeps its files.
//!
//! Configuration, session state, and caches use separate standard platform
//! directories. Clearing a cache does not remove device keys.

use std::path::{Path, PathBuf};

use directories::ProjectDirs;

use crate::model::AccountId;

#[derive(Clone, Debug)]
pub struct AppDirs {
    pub config: PathBuf,
    pub state: PathBuf,
    pub cache: PathBuf,
    /// Per-user directory for the single-instance lock and control socket.
    pub runtime: PathBuf,
}

impl AppDirs {
    pub fn discover() -> Self {
        // Older launchers and scripts exported the pre-rename names; keep
        // honoring them so a mixed old/new setup still finds the profile.
        for var in [
            "SOLMU_PROFILE_ROOT",
            "ZAPFAST_PROFILE_ROOT",
            "FASTSAPP_PROFILE_ROOT",
        ] {
            if let Some(root) = std::env::var_os(var) {
                return Self::under(std::path::Path::new(&root));
            }
        }
        // The data directory keeps its original name: existing chats, settings and
        // credentials live under it, so renaming would orphan them.
        match Self::of("zapfast") {
            Some(dirs) => dirs,
            None => {
                let fallback = std::env::current_dir().unwrap_or_default();
                Self {
                    config: fallback.join("solmu-config"),
                    state: fallback.join("solmu-state"),
                    cache: fallback.join("solmu-cache"),
                    runtime: fallback.join("solmu-run"),
                }
            }
        }
    }

    /// Standard platform directories for the app.
    fn of(name: &str) -> Option<Self> {
        let project = ProjectDirs::from("me", "paolino", name)?;
        let state = project
            .state_dir()
            .map(|path| path.to_path_buf())
            .unwrap_or_else(|| project.data_local_dir().to_path_buf());
        Some(Self {
            config: project.config_dir().to_path_buf(),
            runtime: runtime_dir(&project, &state),
            state,
            cache: project.cache_dir().to_path_buf(),
        })
    }

    /// Adopts earlier names, newest first, without replacing existing data.
    /// Call only after acquiring the instance guard, and never for demo runs.
    pub fn adopt_previous_names(&self) -> std::io::Result<()> {
        for name in ["fastsapp", "fastwhatsapp"] {
            if let Some(old) = Self::of(name) {
                self.adopt(&old)?;
            }
            if let (Some(from), Some(to)) =
                (eframe::storage_dir(name), eframe::storage_dir("solmu"))
            {
                adopt_directory(&from, &to)?;
            }
        }
        Ok(())
    }

    fn adopt(&self, old: &Self) -> std::io::Result<()> {
        for (from, to) in [
            (&old.config, &self.config),
            (&old.state, &self.state),
            (&old.cache, &self.cache),
        ] {
            adopt_directory(from, to)?;
        }
        Ok(())
    }

    /// Places all data under one directory for tests and temporary runs.
    pub fn under(root: &std::path::Path) -> Self {
        Self {
            config: root.join("config"),
            state: root.join("state"),
            cache: root.join("cache"),
            runtime: root.join("run"),
        }
    }

    pub fn settings_file(&self) -> PathBuf {
        self.config.join("settings.json")
    }

    /// The app lock's own copy of its password check, read when the settings
    /// file cannot be. Kept with the state, so losing one folder leaves the
    /// other.
    pub fn app_lock_file(&self) -> PathBuf {
        self.state.join("app-lock")
    }

    /// Ordered list of account ids and the active one.
    pub fn accounts_file(&self) -> PathBuf {
        self.config.join("accounts.json")
    }

    pub fn account(&self, id: &AccountId) -> AccountDirs {
        assert!(
            AccountId::is_safe(id.as_str()),
            "account id is not a safe folder name"
        );
        AccountDirs {
            id: id.clone(),
            state: self.state.join("accounts").join(id.as_str()),
            cache: self.cache.join("accounts").join(id.as_str()),
        }
    }

    /// Session files at the app root, used by tests that have not moved into
    /// `accounts/<id>/`.
    pub fn as_account(&self) -> AccountDirs {
        AccountDirs {
            id: AccountId::first(),
            state: self.state.clone(),
            cache: self.cache.clone(),
        }
    }

    /// Moves a single-account layout (databases at the root of the state
    /// directory) into `accounts/1/`.
    ///
    /// The archive is the only copy of the history, so nothing moves unless
    /// all of it can: a file already waiting at the destination stops the
    /// move before anything changes, and an encrypted archive moves only once
    /// its keyring key has been copied to the new folder's identity and read
    /// back. SQLite's side files move before their database, so an
    /// interrupted move is finished by the next start rather than leaving a
    /// write-ahead log behind.
    pub fn adopt_single_account(&self) -> std::io::Result<()> {
        self.adopt_single_account_with(|from, to| {
            crate::archive::copy_archive_key(from, to)
                .map_err(|error| std::io::Error::other(format!("{error:#}")))
        })
    }

    fn adopt_single_account_with(
        &self,
        copy_key: impl FnOnce(&Path, &Path) -> std::io::Result<()>,
    ) -> std::io::Result<()> {
        // Side files first: a database is only moved after its log.
        const DATABASES: [&str; 8] = [
            "session.db-wal",
            "session.db-shm",
            "session.db-journal",
            "session.db",
            "archive.db-wal",
            "archive.db-shm",
            "archive.db-journal",
            "archive.db",
        ];
        let pending: Vec<&str> = DATABASES
            .into_iter()
            .filter(|name| self.state.join(name).exists())
            .collect();
        let dest = self.account(&AccountId::first());
        if !pending.is_empty() {
            self.adopt_databases(&dest, &pending, copy_key)?;
        }
        // Caches and pictures carry no key; an interrupted move finishes here.
        adopt_directory(&self.state.join("stickers"), &dest.saved_sticker_dir())?;
        adopt_directory(&self.cache.join("media"), &dest.media_cache_dir())?;
        adopt_directory(&self.cache.join("avatars"), &dest.avatar_cache_dir())?;
        adopt_directory(&self.cache.join("stickers"), &dest.sticker_cache_dir())?;
        for extension in ["jpg", "png", "webp", "gif"] {
            move_file(
                &self.state.join(format!("wallpaper.{extension}")),
                &dest.wallpaper_file(extension),
            )?;
        }
        Ok(())
    }

    fn adopt_databases(
        &self,
        dest: &AccountDirs,
        pending: &[&str],
        copy_key: impl FnOnce(&Path, &Path) -> std::io::Result<()>,
    ) -> std::io::Result<()> {
        dest.ensure()?;
        // Refuse to mix two setups. Only an unrelated earlier file can be in
        // the way: a rename leaves nothing behind at its source.
        let mut blocked: Vec<PathBuf> = pending
            .iter()
            .map(|name| dest.state.join(name))
            .filter(|to| to.exists())
            .collect();
        if self.state.join("stickers").is_dir() && dest.saved_sticker_dir().exists() {
            blocked.push(dest.saved_sticker_dir());
        }
        if !blocked.is_empty() {
            return Err(std::io::Error::new(
                std::io::ErrorKind::AlreadyExists,
                format!(
                    "{} holds a single-account setup, but {} already exists. Nothing was moved; move one of them away and start Solmu again",
                    self.state.display(),
                    blocked[0].display()
                ),
            ));
        }
        let legacy_archive = self.state.join("archive.db");
        if legacy_archive.exists() {
            copy_key(&legacy_archive, &dest.archive_db()).map_err(|error| {
                std::io::Error::other(format!(
                    "Could not move the archive's key to the new account folder, so the archive was left where it is: {error}"
                ))
            })?;
        }
        for name in pending {
            std::fs::rename(self.state.join(name), dest.state.join(name))?;
        }
        // Make the renames durable before anything opens the databases.
        #[cfg(unix)]
        for dir in [&self.state, &dest.state] {
            std::fs::File::open(dir)?.sync_all()?;
        }
        Ok(())
    }

    /// whatsapp-rust device identity, Signal sessions, and state keys.
    /// Deleting this database unlinks the computer.
    pub fn session_db(&self) -> PathBuf {
        self.state.join("session.db")
    }

    /// Local message archive.
    pub fn archive_db(&self) -> PathBuf {
        self.state.join("archive.db")
    }

    /// Current-run log. At startup the previous run's is kept as
    /// `solmu.previous.log` (see `run_log`).
    pub fn log_file(&self) -> PathBuf {
        self.state.join("solmu.log")
    }

    /// Panic log written before process exit. At startup an existing one is
    /// kept as `panic.previous.log` (see `run_log`).
    pub fn panic_log(&self) -> PathBuf {
        self.state.join("panic.log")
    }

    /// Downloaded attachments keyed by message id.
    pub fn media_cache_dir(&self) -> PathBuf {
        self.cache.join("media")
    }

    /// Profile pictures keyed by chat.
    pub fn avatar_cache_dir(&self) -> PathBuf {
        self.cache.join("avatars")
    }

    /// Recent phone stickers keyed by file hash.
    pub fn sticker_cache_dir(&self) -> PathBuf {
        self.cache.join("stickers")
    }

    /// Saved stickers keyed by content hash. These are user data, not cache.
    pub fn saved_sticker_dir(&self) -> PathBuf {
        self.state.join("stickers")
    }

    /// Solmu's copy of the chosen chat wallpaper image. User data, so it
    /// sits beside saved stickers rather than in the cache.
    pub fn wallpaper_file(&self, extension: &str) -> PathBuf {
        self.state.join(format!("wallpaper.{extension}"))
    }

    /// Cached profile-picture path. `full` selects the info-dialog size.
    pub fn avatar_file(&self, id: &str, full: bool) -> PathBuf {
        let stem: String = id
            .chars()
            .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
            .collect();
        self.avatar_cache_dir()
            .join(format!("{stem}{}.jpg", if full { "-full" } else { "" }))
    }

    pub fn ensure(&self) -> std::io::Result<()> {
        // Protect config, state, caches, and the single-instance runtime directory
        // with private permissions (0o700 on Unix) to prevent local privilege escalation
        // or unauthorized IPC / socket access on multi-user systems.
        for dir in [&self.config, &self.state, &self.cache, &self.runtime] {
            crate::private_files::own_folder(dir)?;
        }
        Ok(())
    }
}

/// Per-account session, archive, stickers, and caches.
#[derive(Clone, Debug)]
pub struct AccountDirs {
    pub id: AccountId,
    pub state: PathBuf,
    pub cache: PathBuf,
}

impl AccountDirs {
    pub fn ensure(&self) -> std::io::Result<()> {
        for dir in [&self.state, &self.cache] {
            crate::private_files::own_folder(dir)?;
        }
        Ok(())
    }

    /// whatsapp-rust device identity. Deleting this database unlinks the account.
    pub fn session_db(&self) -> PathBuf {
        self.state.join("session.db")
    }

    pub fn archive_db(&self) -> PathBuf {
        self.state.join("archive.db")
    }

    pub fn settings_file(&self) -> PathBuf {
        self.state.join("settings.json")
    }

    pub fn media_cache_dir(&self) -> PathBuf {
        self.cache.join("media")
    }

    pub fn avatar_cache_dir(&self) -> PathBuf {
        self.cache.join("avatars")
    }

    pub fn sticker_cache_dir(&self) -> PathBuf {
        self.cache.join("stickers")
    }

    pub fn saved_sticker_dir(&self) -> PathBuf {
        self.state.join("stickers")
    }

    /// Solmu's copy of the chosen chat wallpaper image for this account.
    pub fn wallpaper_file(&self, extension: &str) -> PathBuf {
        self.state.join(format!("wallpaper.{extension}"))
    }

    pub fn avatar_file(&self, id: &str, full: bool) -> PathBuf {
        let stem: String = id
            .chars()
            .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
            .collect();
        self.avatar_cache_dir()
            .join(format!("{stem}{}.jpg", if full { "-full" } else { "" }))
    }
}

fn move_file(from: &Path, to: &Path) -> std::io::Result<()> {
    if from.exists() && !to.try_exists()? {
        if let Some(parent) = to.parent() {
            std::fs::create_dir_all(parent)?;
        }
        std::fs::rename(from, to)?;
    }
    Ok(())
}

/// Private directory for the instance lock and control channel. Uses
/// `$XDG_RUNTIME_DIR` where there is one. Elsewhere the directory sits
/// beside the state directory rather than inside it, because the state
/// directory must not exist before an earlier name's data is adopted.
fn runtime_dir(project: &ProjectDirs, state: &Path) -> PathBuf {
    // Flatpak gives each sandbox a private runtime directory and shares only
    // this one between instances of the app.
    #[cfg(target_os = "linux")]
    if let (Some(runtime), Some(id)) = (
        project.runtime_dir().and_then(Path::parent),
        std::env::var_os("FLATPAK_ID"),
    ) {
        return runtime.join("app").join(id);
    }
    if let Some(runtime) = project.runtime_dir() {
        return runtime.to_path_buf();
    }
    let mut name = state.file_name().unwrap_or_default().to_os_string();
    name.push(".run");
    state.with_file_name(name)
}

/// Rename whole directories so SQLite databases travel with their WAL files.
/// A failed move stops startup before empty replacement directories are made.
fn adopt_directory(from: &Path, to: &Path) -> std::io::Result<()> {
    if from.is_dir() && !to.try_exists()? {
        if let Some(parent) = to.parent() {
            std::fs::create_dir_all(parent)?;
        }
        std::fs::rename(from, to)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn root(name: &str) -> PathBuf {
        let root = std::env::temp_dir().join(format!("solmu-paths-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        root
    }

    #[cfg(unix)]
    #[test]
    fn ensure_restricts_base_directories() {
        use std::os::unix::fs::PermissionsExt;

        let root = root("permissions");
        let dirs = AppDirs::under(&root);
        dirs.ensure().unwrap();
        for path in [&dirs.config, &dirs.state, &dirs.cache, &dirs.runtime] {
            assert_eq!(
                std::fs::metadata(path).unwrap().permissions().mode() & 0o777,
                0o700
            );
        }
        std::fs::remove_dir_all(root).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn ensure_repairs_existing_directory_permissions_without_changing_data() {
        use std::os::unix::fs::PermissionsExt;

        let root = root("existing-permissions");
        let dirs = AppDirs::under(&root);
        for path in [&dirs.config, &dirs.state, &dirs.cache, &dirs.runtime] {
            std::fs::create_dir_all(path).unwrap();
            std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755)).unwrap();
            std::fs::write(path.join("fixture"), b"preserved").unwrap();
        }
        dirs.ensure().unwrap();
        for path in [&dirs.config, &dirs.state, &dirs.cache, &dirs.runtime] {
            assert_eq!(
                std::fs::metadata(path).unwrap().permissions().mode() & 0o777,
                0o700
            );
            assert_eq!(std::fs::read(path.join("fixture")).unwrap(), b"preserved");
        }
        std::fs::remove_dir_all(root).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn ensure_closes_files_from_earlier_versions_to_other_users() {
        use std::os::unix::fs::PermissionsExt;

        let mode = |path: &Path| std::fs::metadata(path).unwrap().permissions().mode() & 0o777;
        let write = |path: &Path, mode: u32| {
            std::fs::write(path, b"preserved").unwrap();
            std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode)).unwrap();
        };
        let root = root("existing-files");
        let dirs = AppDirs::under(&root);
        let account = dirs.account(&AccountId::first());
        dirs.ensure().unwrap();
        account.ensure().unwrap();
        let files = [
            dirs.settings_file(),
            dirs.accounts_file(),
            dirs.log_file(),
            dirs.panic_log(),
            account.settings_file(),
            account.session_db(),
            account.archive_db(),
            account.wallpaper_file("jpg"),
        ];
        for path in &files {
            write(path, 0o644);
        }
        let program = dirs.state.join("program");
        write(&program, 0o755);
        // A link's target is not Solmu's to change.
        let outside = root.join("outside");
        write(&outside, 0o644);
        std::os::unix::fs::symlink(&outside, dirs.config.join("link")).unwrap();

        dirs.ensure().unwrap();
        account.ensure().unwrap();
        for path in &files {
            assert_eq!(mode(path), 0o600, "{}", path.display());
            assert_eq!(std::fs::read(path).unwrap(), b"preserved");
        }
        assert_eq!(mode(&program), 0o700);
        assert_eq!(mode(&outside), 0o644);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn ensure_stops_when_an_application_directory_cannot_be_created() {
        let root = root("blocked-directory");
        let dirs = AppDirs::under(&root);
        std::fs::write(&dirs.state, b"existing file").unwrap();
        assert!(dirs.ensure().is_err());
        assert!(!dirs.cache.exists());
        assert_eq!(std::fs::read(&dirs.state).unwrap(), b"existing file");
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn rename_preserves_session_archive_settings_and_cached_files() {
        for name in ["fastsapp", "fastwhatsapp"] {
            let root = root(name);
            let old = AppDirs::under(&root.join(name));
            let new = AppDirs::under(&root.join("solmu"));
            old.ensure().unwrap();
            for path in [
                old.settings_file(),
                old.session_db(),
                old.state.join("session.db-wal"),
                old.archive_db(),
                old.state.join("archive.db-wal"),
                old.saved_sticker_dir().join("pack/sticker.webp"),
                old.media_cache_dir().join("photo.jpg"),
            ] {
                std::fs::create_dir_all(path.parent().unwrap()).unwrap();
                std::fs::write(path, b"preserved").unwrap();
            }
            new.adopt(&old).unwrap();
            new.adopt(&old).unwrap(); // A second launch is a no-op.
            for path in [
                new.settings_file(),
                new.session_db(),
                new.state.join("session.db-wal"),
                new.archive_db(),
                new.state.join("archive.db-wal"),
                new.saved_sticker_dir().join("pack/sticker.webp"),
                new.media_cache_dir().join("photo.jpg"),
            ] {
                assert_eq!(std::fs::read(path).unwrap(), b"preserved");
            }
            assert!(!old.config.exists());
            assert!(!old.state.exists());
            assert!(!old.cache.exists());
            std::fs::remove_dir_all(root).unwrap();
        }
    }

    #[test]
    fn newest_data_wins_without_merging_archives() {
        let root = root("precedence");
        let new = AppDirs::under(&root.join("solmu"));
        let recent = AppDirs::under(&root.join("fastsapp"));
        let oldest = AppDirs::under(&root.join("fastwhatsapp"));
        recent.ensure().unwrap();
        oldest.ensure().unwrap();
        std::fs::create_dir_all(&new.config).unwrap();
        std::fs::write(new.settings_file(), b"new settings").unwrap();
        std::fs::write(recent.settings_file(), b"old settings").unwrap();
        std::fs::write(recent.archive_db(), b"recent archive").unwrap();
        std::fs::write(oldest.archive_db(), b"oldest archive").unwrap();
        new.adopt(&recent).unwrap();
        new.adopt(&oldest).unwrap();
        assert_eq!(std::fs::read(new.settings_file()).unwrap(), b"new settings");
        assert_eq!(
            std::fs::read(recent.settings_file()).unwrap(),
            b"old settings"
        );
        assert_eq!(std::fs::read(new.archive_db()).unwrap(), b"recent archive");
        assert_eq!(
            std::fs::read(oldest.archive_db()).unwrap(),
            b"oldest archive"
        );
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn shared_config_and_state_directory_moves_once() {
        let root = root("shared");
        let old = AppDirs {
            config: root.join("old/data"),
            state: root.join("old/data"),
            cache: root.join("old/cache"),
            runtime: root.join("old/run"),
        };
        let new = AppDirs {
            config: root.join("new/data"),
            state: root.join("new/data"),
            cache: root.join("new/cache"),
            runtime: root.join("new/run"),
        };
        old.ensure().unwrap();
        std::fs::write(old.session_db(), b"session").unwrap();
        new.adopt(&old).unwrap();
        assert_eq!(std::fs::read(new.session_db()).unwrap(), b"session");
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn failed_migration_leaves_source_available_for_retry() {
        let root = root("failure");
        let old = AppDirs::under(&root.join("old"));
        let new = AppDirs::under(&root.join("blocked/new"));
        old.ensure().unwrap();
        std::fs::write(old.session_db(), b"session").unwrap();
        std::fs::write(root.join("blocked"), b"not a directory").unwrap();
        assert!(new.adopt(&old).is_err());
        assert_eq!(std::fs::read(old.session_db()).unwrap(), b"session");
        std::fs::remove_file(root.join("blocked")).unwrap();
        new.adopt(&old).unwrap();
        assert_eq!(std::fs::read(new.session_db()).unwrap(), b"session");
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn a_legacy_session_moves_into_the_first_account_folder() {
        let root = root("single-account");
        let dirs = AppDirs::under(&root);
        dirs.ensure().unwrap();
        std::fs::write(dirs.session_db(), b"session").unwrap();
        std::fs::write(dirs.archive_db(), b"SQLite format 3\0").unwrap();
        std::fs::create_dir_all(dirs.media_cache_dir()).unwrap();
        std::fs::write(dirs.media_cache_dir().join("photo.jpg"), b"photo").unwrap();
        std::fs::write(dirs.state.join("wallpaper.png"), b"wall").unwrap();
        dirs.adopt_single_account().unwrap();
        let account = dirs.account(&AccountId::first());
        assert_eq!(std::fs::read(account.session_db()).unwrap(), b"session");
        assert_eq!(
            std::fs::read(account.archive_db()).unwrap(),
            b"SQLite format 3\0"
        );
        assert_eq!(
            std::fs::read(account.media_cache_dir().join("photo.jpg")).unwrap(),
            b"photo"
        );
        assert!(!dirs.session_db().exists());
        assert!(!dirs.archive_db().exists());
        assert_eq!(
            std::fs::read(account.wallpaper_file("png")).unwrap(),
            b"wall"
        );
        assert!(!dirs.state.join("wallpaper.png").exists());
        std::fs::remove_dir_all(root).unwrap();
    }

    /// A single-account setup with an encrypted-looking archive and its log.
    fn legacy(name: &str) -> (PathBuf, AppDirs) {
        let root = root(name);
        let dirs = AppDirs::under(&root);
        dirs.ensure().unwrap();
        std::fs::write(dirs.session_db(), b"session").unwrap();
        std::fs::write(dirs.archive_db(), b"encrypted pages").unwrap();
        std::fs::write(dirs.state.join("archive.db-wal"), b"committed").unwrap();
        (root, dirs)
    }

    #[test]
    fn an_archive_whose_key_cannot_move_stays_where_it_is() {
        let (root, dirs) = legacy("key-refused");
        let error = dirs
            .adopt_single_account_with(|_, _| Err(std::io::Error::other("keyring locked")))
            .unwrap_err();
        assert!(error.to_string().contains("keyring locked"), "{error}");
        assert_eq!(
            std::fs::read(dirs.archive_db()).unwrap(),
            b"encrypted pages"
        );
        assert_eq!(
            std::fs::read(dirs.state.join("archive.db-wal")).unwrap(),
            b"committed"
        );
        assert_eq!(std::fs::read(dirs.session_db()).unwrap(), b"session");
        let account = dirs.account(&AccountId::first());
        assert!(!account.archive_db().exists());
        assert!(!account.session_db().exists());
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn the_key_is_copied_before_the_archive_moves() {
        let (root, dirs) = legacy("key-first");
        let account = dirs.account(&AccountId::first());
        let mut seen = None;
        dirs.adopt_single_account_with(|from, to| {
            // The archive is still at its old place while its key is copied.
            assert!(from.exists() && !to.exists());
            seen = Some((from.to_path_buf(), to.to_path_buf()));
            Ok(())
        })
        .unwrap();
        assert_eq!(seen, Some((dirs.archive_db(), account.archive_db())));
        assert_eq!(
            std::fs::read(account.archive_db()).unwrap(),
            b"encrypted pages"
        );
        assert_eq!(
            std::fs::read(account.state.join("archive.db-wal")).unwrap(),
            b"committed"
        );
        // A second start finds nothing left to move and asks for no key.
        dirs.adopt_single_account_with(|_, _| panic!("nothing to copy"))
            .unwrap();
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn an_interrupted_move_finishes_with_its_log() {
        let (root, dirs) = legacy("interrupted");
        let account = dirs.account(&AccountId::first());
        account.ensure().unwrap();
        // The log went first, then the process stopped.
        std::fs::rename(
            dirs.state.join("archive.db-wal"),
            account.state.join("archive.db-wal"),
        )
        .unwrap();
        dirs.adopt_single_account_with(|_, _| Ok(())).unwrap();
        assert_eq!(
            std::fs::read(account.archive_db()).unwrap(),
            b"encrypted pages"
        );
        assert_eq!(
            std::fs::read(account.state.join("archive.db-wal")).unwrap(),
            b"committed"
        );
        assert!(!dirs.archive_db().exists());
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn an_account_folder_in_the_way_stops_the_move_before_anything_changes() {
        let (root, dirs) = legacy("in-the-way");
        let account = dirs.account(&AccountId::first());
        account.ensure().unwrap();
        std::fs::write(account.archive_db(), b"another history").unwrap();
        let error = dirs
            .adopt_single_account_with(|_, _| panic!("no key is copied"))
            .unwrap_err();
        assert_eq!(error.kind(), std::io::ErrorKind::AlreadyExists);
        assert_eq!(
            std::fs::read(dirs.archive_db()).unwrap(),
            b"encrypted pages"
        );
        assert_eq!(std::fs::read(dirs.session_db()).unwrap(), b"session");
        assert_eq!(
            std::fs::read(account.archive_db()).unwrap(),
            b"another history"
        );
        assert!(!account.session_db().exists());
        std::fs::remove_dir_all(root).unwrap();
    }
}
