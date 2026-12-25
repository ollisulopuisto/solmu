//! Folders and files that other users of the computer cannot open. Windows
//! keeps a user's profile private already, so nothing is changed there.

use std::io::Write;
use std::path::{Path, PathBuf};

/// Makes `dir`, and any missing folder above it, for this user only. A folder
/// that exists keeps its permissions: it may not be ours alone.
pub fn create_folder(dir: &Path) -> std::io::Result<()> {
    let mut builder = std::fs::DirBuilder::new();
    builder.recursive(true);
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
    builder.create(dir)
}

/// Makes `dir`, or closes the one that is there to other users, with the
/// files in it: earlier versions left some of them open.
pub fn own_folder(dir: &Path) -> std::io::Result<()> {
    create_folder(dir)?;
    #[cfg(unix)]
    std::fs::set_permissions(dir, std::os::unix::fs::PermissionsExt::from_mode(0o700))?;
    // Not worth stopping for: nobody else gets past the folder now.
    for entry in std::fs::read_dir(dir)?.flatten() {
        let _ = close_file(&entry.path());
    }
    Ok(())
}

/// Takes a file away from other users. Links are not followed.
pub fn close_file(path: &Path) -> std::io::Result<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let file = path.symlink_metadata()?;
        let mode = file.permissions().mode();
        if file.is_file() && mode & 0o077 != 0 {
            std::fs::set_permissions(path, PermissionsExt::from_mode(mode & 0o700))?;
        }
    }
    #[cfg(not(unix))]
    let _ = path;
    Ok(())
}

/// Opens an empty file at `path` that only this user can read.
pub fn create_file(path: &Path) -> std::io::Result<std::fs::File> {
    // A leftover would keep its own permissions.
    match std::fs::remove_file(path) {
        Err(error) if error.kind() != std::io::ErrorKind::NotFound => return Err(error),
        _ => {}
    }
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    options.open(path)
}

/// Writes a new file in the system's temporary folder, which all users share.
/// The name is `prefix`, some random letters, and `suffix`.
pub fn write_temporary(prefix: &str, suffix: &str, contents: &[u8]) -> std::io::Result<PathBuf> {
    // tempfile makes its files private and never opens an existing one.
    let mut file = tempfile::Builder::new()
        .prefix(prefix)
        .suffix(suffix)
        .tempfile()?;
    file.write_all(contents)?;
    let (_, path) = file.keep()?;
    Ok(path)
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    fn mode(path: &Path) -> u32 {
        std::fs::metadata(path).unwrap().permissions().mode() & 0o777
    }

    #[test]
    fn a_new_folder_is_private_and_an_existing_one_is_left_as_it_is() {
        let root = tempfile::tempdir().unwrap();
        let shared = root.path().join("shared");
        std::fs::create_dir(&shared).unwrap();
        std::fs::set_permissions(&shared, std::fs::Permissions::from_mode(0o755)).unwrap();
        let ours = shared.join("above").join("ours");
        for _ in 0..2 {
            create_folder(&ours).unwrap();
            assert_eq!(mode(&ours), 0o700);
            assert_eq!(mode(ours.parent().unwrap()), 0o700);
            assert_eq!(mode(&shared), 0o755);
        }
    }

    #[test]
    fn a_file_is_private_also_over_one_that_was_not() {
        let root = tempfile::tempdir().unwrap();
        let path = root.path().join("file");
        for _ in 0..2 {
            drop(create_file(&path).unwrap());
            assert_eq!(mode(&path), 0o600);
            std::fs::write(&path, "older contents").unwrap();
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o644)).unwrap();
        }
        let mut file = create_file(&path).unwrap();
        file.write_all(b"new").unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), b"new");
    }

    #[test]
    fn a_temporary_file_is_private_and_never_replaces_another() {
        let write = |contents| write_temporary("solmu-test-", ".txt", contents).unwrap();
        let (first, second) = (write(b"first"), write(b"second"));
        let read = (mode(&first), std::fs::read(&first).unwrap());
        let named = first.file_name().unwrap().to_str().unwrap().to_owned();
        std::fs::remove_file(&first).unwrap();
        let _ = std::fs::remove_file(&second);
        assert_eq!(read, (0o600, b"first".to_vec()));
        assert!(named.starts_with("solmu-test-") && named.ends_with(".txt"));
    }

    #[test]
    fn a_pasted_picture_waits_for_sending_in_a_private_file() {
        let pasted = || crate::backend::beeper::encode_pasted_image(1, 1, &[1, 2, 3, 255]).unwrap();
        let (first, second) = (pasted(), pasted());
        let modes = (mode(&first), mode(&second));
        std::fs::remove_file(&first).unwrap();
        let _ = std::fs::remove_file(&second);
        assert_eq!(modes, (0o600, 0o600));
        assert_ne!(first, second, "two pastes in one second are two pictures");
    }
}
