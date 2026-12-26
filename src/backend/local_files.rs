//! Actions on local files never need a Beeper connection. Decode/copy work
//! and native dialogs run off the UI thread; every failure returns an event.
use std::path::{Path, PathBuf};

use super::{Command, Event, sticker_store};

pub(super) fn handles(command: &Command) -> bool {
    matches!(
        command,
        Command::InspectPicture { .. }
            | Command::ApplyPictureEdit { .. }
            | Command::PrepareSticker { .. }
            | Command::PrepareGif { .. }
            | Command::PrepareClipboardImage(_)
            | Command::SaveAttachmentAs { .. }
            | Command::SaveAttachments { .. }
            | Command::OpenLog(_)
            | Command::PickNotificationSound { .. }
            | Command::PickChatSound(_)
            | Command::PickWallpaperImage
            | Command::RemoveWallpaperImage
            | Command::SaveSticker { .. }
            | Command::ForgetSticker { .. }
    )
}

/// `picture_dir` holds edited pictures; `state` holds the wallpaper's copy and
/// the favorite stickers.
pub(super) fn run(
    command: Command,
    picture_dir: Option<&Path>,
    state: Option<&Path>,
) -> Option<Event> {
    match command {
        Command::InspectPicture { target, path } => {
            let result = std::fs::read(path)
                .map_err(|error| error.to_string())
                .and_then(|bytes| super::picture_edit::inspect(&bytes));
            return Some(Event::PictureInspected { target, result });
        }
        Command::ApplyPictureEdit {
            target,
            source,
            width,
            height,
            crop,
            turns,
        } => {
            let result = picture_dir
                .ok_or_else(|| "Picture edit cache is unavailable".to_owned())
                .and_then(|dir| {
                    super::picture_edit::write_temporary(&source, width, height, crop, turns, dir)
                });
            return Some(Event::PictureEdited { target, result });
        }
        Command::OpenLog(path) => {
            return crate::opener::open_or_reveal(&path).err().map(Event::Error);
        }
        Command::SaveSticker { path } => {
            let dir = state?.join("stickers");
            return Some(Event::FavoriteStickers {
                added: true,
                result: sticker_store::save(&dir, &path).map(|()| sticker_store::files(&dir)),
            });
        }
        Command::ForgetSticker { path } => {
            let dir = state?.join("stickers");
            return Some(Event::FavoriteStickers {
                added: false,
                result: sticker_store::forget(&dir, &path).map(|()| sticker_store::files(&dir)),
            });
        }
        Command::PickNotificationSound { .. }
        | Command::PickChatSound(_)
        | Command::PickWallpaperImage
        | Command::RemoveWallpaperImage => {
            return choose(command, state, |title, (kind, endings)| {
                rfd::FileDialog::new()
                    .set_title(title)
                    .add_filter(kind, endings)
                    .pick_file()
            });
        }
        _ => {}
    }

    if matches!(
        &command,
        Command::PrepareSticker { .. } | Command::PrepareGif { .. }
    ) {
        return super::linked_media::run(command);
    }
    run_with_dialogs(
        command,
        |name| {
            rfd::FileDialog::new()
                .set_title("Save attachment")
                .set_file_name(name)
                .save_file()
        },
        || {
            rfd::FileDialog::new()
                .set_title("Save attachments")
                .pick_folder()
        },
    )
}

/// Asks for a sound or a wallpaper. Closing the dialog changes nothing.
fn choose(
    command: Command,
    state: Option<&Path>,
    pick: impl FnOnce(&str, (&str, &[&str])) -> Option<PathBuf>,
) -> Option<Event> {
    const SOUNDS: (&str, &[&str]) = ("Audio", &["wav", "mp3", "ogg", "oga"]);
    const IMAGES: (&str, &[&str]) = ("Images", &["jpg", "jpeg", "png", "webp", "gif"]);
    match command {
        Command::PickNotificationSound { mention } => {
            let path = pick("Choose a notification sound", SOUNDS)?;
            Some(Event::NotificationSoundPicked { mention, path })
        }
        Command::PickChatSound(chat) => {
            let path = pick("Choose a notification sound", SOUNDS)?;
            Some(Event::ChatSoundPicked { chat, path })
        }
        Command::PickWallpaperImage => {
            let path = pick("Choose a wallpaper image", IMAGES)?;
            Some(Event::WallpaperImagePicked(
                state
                    .ok_or_else(|| "there is no folder to keep it in".to_owned())
                    .and_then(|state| crate::wallpaper::import(&path, state)),
            ))
        }
        Command::RemoveWallpaperImage => {
            let error = crate::wallpaper::remove(state?).err()?;
            Some(Event::Error(format!(
                "Could not delete the wallpaper image: {error}"
            )))
        }
        _ => None,
    }
}

fn run_with_dialogs(
    command: Command,
    save_file: impl FnOnce(&str) -> Option<PathBuf>,
    pick_folder: impl FnOnce() -> Option<PathBuf>,
) -> Option<Event> {
    match command {
        Command::PrepareClipboardImage(path) => Some(Event::ClipboardImage(decode(&path))),
        Command::SaveAttachmentAs { source, name } => {
            let name = safe_name(&name);
            let destination = save_file(&name)?;
            Some(save_result(copy(&source, &destination)))
        }
        Command::SaveAttachments { files } => {
            let folder = pick_folder()?;
            let result = save_batch(&folder, files);
            Some(save_result(result))
        }
        _ => None,
    }
}

/// Plan every name first: normalization must not merge distinct attachments.
/// Existing files still refuse the batch, and create_new closes overwrite races.
fn save_batch(folder: &Path, files: Vec<(PathBuf, String)>) -> Result<(), String> {
    let names: Vec<String> = files.iter().map(|(_, name)| safe_name(name)).collect();
    let reserved: std::collections::HashSet<String> =
        names.iter().map(|name| name.to_lowercase()).collect();
    let mut used = std::collections::HashSet::new();
    let mut plan = Vec::with_capacity(files.len());
    for ((source, _), name) in files.into_iter().zip(names) {
        let mut chosen = name.clone();
        let mut number = 2;
        if used.contains(&chosen.to_lowercase()) {
            loop {
                let path = Path::new(&name);
                let stem = path
                    .file_stem()
                    .and_then(|part| part.to_str())
                    .unwrap_or(&name);
                let extension = path
                    .extension()
                    .and_then(|part| part.to_str())
                    .map_or(String::new(), |part| format!(".{part}"));
                chosen = format!("{stem} ({number}){extension}");
                number += 1;
                let key = chosen.to_lowercase();
                if !used.contains(&key)
                    && !reserved.contains(&key)
                    && !folder.join(&chosen).exists()
                {
                    break;
                }
            }
        }
        let destination = folder.join(&chosen);
        if destination.exists() {
            return Err(
                "A file with this name already exists; save it individually to choose another name"
                    .into(),
            );
        }
        let source = std::fs::File::open(&source).map_err(|error| error.to_string())?;
        if !source
            .metadata()
            .map_err(|error| error.to_string())?
            .is_file()
        {
            return Err("An attachment source is not a file".into());
        }
        used.insert(chosen.to_lowercase());
        plan.push((source, destination));
    }
    for (mut source, destination) in plan {
        let mut options = std::fs::OpenOptions::new();
        options.write(true).create_new(true);
        // Exported private conversations must not become readable to other
        // local users through the default 0666 masked by a common 022 umask.
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        let mut output = options
            .open(&destination)
            .map_err(|error| error.to_string())?;
        std::io::copy(&mut source, &mut output).map_err(|error| error.to_string())?;
        crate::safety::mark_written(&destination);
    }
    Ok(())
}

fn safe_name(name: &str) -> String {
    let name = crate::safety::visible_file_name(name);
    // Strip both Unix (/) and Windows (\) path separators to prevent cross-platform directory traversal
    let leaf = name.rsplit(['/', '\\']).next().unwrap_or(&name);
    // A colon in any component selects an NTFS alternate data stream, even
    // after a reserved stem is replaced. Normalize it before preserving suffixes.
    let stream_safe = leaf.replace(':', "_");
    // A leading dot would hide the saved file.
    let trimmed = stream_safe
        .trim()
        .trim_start_matches(|character: char| character == '.' || character.is_whitespace());
    let sanitized = trimmed.trim_end_matches([' ', '.']);
    let stem = sanitized.split('.').next().unwrap_or(sanitized);
    if sanitized.is_empty() {
        "attachment".to_owned()
    } else if crate::safety::is_reserved_dos_name(stem) {
        // Windows treats CON.pdf as the CON device whatever the extension, so
        // the stem is replaced; the extension stays so the file keeps opening
        // with its usual application.
        match sanitized.split_once('.') {
            Some((_, extension)) if !extension.is_empty() => format!("attachment.{extension}"),
            _ => "attachment".to_owned(),
        }
    } else {
        sanitized.to_owned()
    }
}

fn decode(path: &Path) -> Result<crate::model::DecodedImage, String> {
    if !crate::decode_guard::picture_file_fits(path) {
        return Err("the picture is broken or too large".into());
    }
    // Guess from the bytes: cached attachments need not have an extension.
    let reader = image::ImageReader::open(path)
        .map_err(|error| error.to_string())?
        .with_guessed_format()
        .map_err(|error| error.to_string())?;
    let image = crate::decode_guard::guarded(|| reader.decode())
        .ok_or("the picture is broken")?
        .map_err(|error| error.to_string())?
        .to_rgba8();
    Ok(crate::model::DecodedImage {
        width: image.width() as usize,
        height: image.height() as usize,
        bytes: image.into_raw(),
    })
}

fn copy(source: &Path, destination: &Path) -> Result<(), String> {
    // Selecting the original file is a successful no-op, not a truncation.
    if source
        .canonicalize()
        .ok()
        .zip(destination.canonicalize().ok())
        .is_some_and(|(source, destination)| source == destination)
    {
        return Ok(());
    }
    std::fs::copy(source, destination).map_err(|error| error.to_string())?;
    crate::safety::mark_written(destination);
    Ok(())
}

fn save_result(result: Result<(), String>) -> Event {
    match result {
        Ok(()) => Event::Info("Attachment saved".into()),
        Err(error) => Event::Error(format!("Could not save attachment: {error}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn run(command: Command, destination: Option<PathBuf>) -> Option<Event> {
        run_with_dialogs(command, |_| destination.clone(), || destination.clone())
    }

    /// The copy that stays is shown again at the next start.
    #[test]
    fn a_wallpaper_that_cannot_be_deleted_is_told() {
        let state = tempfile::tempdir().unwrap();
        let remove = || {
            choose(Command::RemoveWallpaperImage, Some(state.path()), |_, _| {
                None
            })
        };
        assert!(remove().is_none(), "nothing to delete");
        // A folder in its place cannot be deleted as a file; the other copy can.
        std::fs::create_dir(state.path().join("wallpaper.png")).unwrap();
        let other = state.path().join("wallpaper.gif");
        std::fs::write(&other, "a made-up picture").unwrap();
        assert!(matches!(remove(), Some(Event::Error(text)) if text.contains("wallpaper")));
        assert!(!other.exists(), "the other copy goes all the same");
    }

    #[test]
    fn a_chosen_sound_goes_where_it_was_asked_for() {
        let sound = PathBuf::from("made-up.wav");
        let pick = |command, answer: Option<&PathBuf>| {
            choose(command, None, |_, (_, endings)| {
                assert!(endings.contains(&"wav"));
                answer.cloned()
            })
        };
        assert!(matches!(
            pick(Command::PickNotificationSound { mention: true }, Some(&sound)),
            Some(Event::NotificationSoundPicked { mention: true, path }) if path == sound
        ));
        assert!(matches!(
            pick(Command::PickChatSound("a".into()), Some(&sound)),
            Some(Event::ChatSoundPicked { chat, path }) if chat == "a" && path == sound
        ));
        assert!(
            pick(Command::PickChatSound("a".into()), None).is_none(),
            "closing the dialog changes nothing"
        );
    }

    #[test]
    fn copy_decodes_extensionless_cached_image_and_reports_missing_or_corrupt_files() {
        let root = tempfile::tempdir().unwrap();
        let path = root.path().join("cached-media");
        let pixels = vec![255, 0, 0, 255, 0, 255, 0, 128];
        image::save_buffer_with_format(
            &path,
            &pixels,
            2,
            1,
            image::ColorType::Rgba8,
            image::ImageFormat::Png,
        )
        .unwrap();
        let command = Command::PrepareClipboardImage(path.clone());
        assert!(handles(&command));
        match run(command, None) {
            Some(Event::ClipboardImage(Ok(image))) => {
                assert_eq!((image.width, image.height), (2, 1));
                assert_eq!(image.bytes, pixels);
            }
            _ => panic!("copy must return decoded pixels to the UI clipboard writer"),
        }
        std::fs::write(&path, "not an image").unwrap();
        assert!(matches!(
            run(Command::PrepareClipboardImage(path.clone()), None),
            Some(Event::ClipboardImage(Err(_)))
        ));
        std::fs::remove_file(&path).unwrap();
        assert!(matches!(
            run(Command::PrepareClipboardImage(path), None),
            Some(Event::ClipboardImage(Err(_)))
        ));
    }

    #[test]
    fn save_copies_exact_bytes_cancel_is_quiet_and_errors_are_visible() {
        let root = tempfile::tempdir().unwrap();
        let source = root.path().join("source");
        let destination = root.path().join("saved.png");
        std::fs::write(&source, b"original image bytes").unwrap();
        let command = || Command::SaveAttachmentAs {
            source: source.clone(),
            name: "image.png".into(),
        };
        assert!(handles(&command()));
        assert!(run(command(), None).is_none());
        assert!(!destination.exists());
        assert!(matches!(
            run(command(), Some(destination.clone())),
            Some(Event::Info(_))
        ));
        assert_eq!(
            std::fs::read(&destination).unwrap(),
            b"original image bytes"
        );
        assert!(matches!(
            run(command(), Some(source.clone())),
            Some(Event::Info(_))
        ));
        assert_eq!(std::fs::read(&source).unwrap(), b"original image bytes");
        assert!(matches!(
            run(command(), Some(root.path().join("absent/fail"))),
            Some(Event::Error(_))
        ));
        std::fs::remove_file(&source).unwrap();
        assert!(matches!(
            run(command(), Some(destination)),
            Some(Event::Error(_))
        ));
    }

    #[cfg(unix)]
    #[test]
    fn batch_exports_are_owner_only_even_when_the_source_is_public() {
        use std::os::unix::fs::PermissionsExt;
        let root = tempfile::tempdir().unwrap();
        let folder = root.path().join("shared");
        std::fs::create_dir(&folder).unwrap();
        let source = root.path().join("source");
        std::fs::write(&source, b"private attachment").unwrap();
        std::fs::set_permissions(&source, std::fs::Permissions::from_mode(0o644)).unwrap();
        save_batch(&folder, vec![(source, "private.txt".into())]).unwrap();
        let output = folder.join("private.txt");
        assert_eq!(
            std::fs::metadata(&output).unwrap().permissions().mode() & 0o077,
            0
        );
        assert_eq!(std::fs::read(&output).unwrap(), b"private attachment");
    }

    #[test]
    fn normalized_batch_names_are_unique_and_keep_each_documents_bytes() {
        let root = tempfile::tempdir().unwrap();
        let folder = root.path().join("chosen");
        std::fs::create_dir(&folder).unwrap();
        let files: Vec<_> = [
            "notes.pdf",
            " notes.pdf",
            "notes (2).pdf",
            r"..\notes.pdf",
            "NOTES.pdf",
        ]
        .into_iter()
        .enumerate()
        .map(|(index, name)| {
            let source = root.path().join(format!("source{index}"));
            std::fs::write(&source, format!("document{index}")).unwrap();
            (source, name.to_owned())
        })
        .collect();
        save_batch(&folder, files).unwrap();
        for (name, index) in [
            ("notes.pdf", 0),
            ("notes (3).pdf", 1),
            ("notes (2).pdf", 2),
            ("notes (4).pdf", 3),
            ("NOTES (5).pdf", 4),
        ] {
            assert_eq!(
                std::fs::read_to_string(folder.join(name)).unwrap(),
                format!("document{index}")
            );
        }
        assert_eq!(std::fs::read_dir(&folder).unwrap().count(), 5);
    }

    #[test]
    fn batch_preflight_refuses_existing_files_or_missing_sources_without_partial_saves() {
        let root = tempfile::tempdir().unwrap();
        let folder = root.path().join("chosen");
        std::fs::create_dir(&folder).unwrap();
        let source = root.path().join("source");
        std::fs::write(&source, b"new").unwrap();
        std::fs::write(folder.join("existing.pdf"), b"keep").unwrap();
        assert!(
            save_batch(
                &folder,
                vec![
                    (source.clone(), "first.pdf".into()),
                    (source.clone(), "existing.pdf".into())
                ]
            )
            .is_err()
        );
        assert!(!folder.join("first.pdf").exists());
        assert_eq!(std::fs::read(folder.join("existing.pdf")).unwrap(), b"keep");
        assert!(
            save_batch(
                &folder,
                vec![
                    (source, "first.pdf".into()),
                    (root.path().join("missing"), "last.pdf".into())
                ]
            )
            .is_err()
        );
        assert!(!folder.join("first.pdf").exists());
    }

    #[test]
    fn batch_save_stays_inside_the_chosen_folder_and_reports_failures() {
        let root = tempfile::tempdir().unwrap();
        let source = root.path().join("source");
        let folder = root.path().join("chosen");
        std::fs::create_dir(&folder).unwrap();
        std::fs::write(&source, b"bytes").unwrap();
        let command = || Command::SaveAttachments {
            files: vec![
                (source.clone(), "../photo.png".into()),
                (source.clone(), r"..\..\traversal.png".into()),
                (source.clone(), r"subfolder\picture.png".into()),
                (source.clone(), "   ".into()),
            ],
        };
        assert!(handles(&command()));
        assert!(matches!(
            run(command(), Some(folder.clone())),
            Some(Event::Info(_))
        ));
        assert_eq!(std::fs::read(folder.join("photo.png")).unwrap(), b"bytes");
        assert_eq!(
            std::fs::read(folder.join("traversal.png")).unwrap(),
            b"bytes"
        );
        assert_eq!(std::fs::read(folder.join("picture.png")).unwrap(), b"bytes");
        assert_eq!(std::fs::read(folder.join("attachment")).unwrap(), b"bytes");
        assert!(!root.path().join("photo.png").exists());
        assert!(!root.path().join("traversal.png").exists());
        std::fs::remove_file(&source).unwrap();
        assert!(matches!(
            run(command(), Some(folder)),
            Some(Event::Error(_))
        ));
        assert!(!handles(&Command::Shutdown));
    }

    #[test]
    fn saved_names_show_their_real_ending() {
        for (name, expected) in [
            ("invoice\u{202e}fdp.zip", "invoicefdp.zip"),
            ("\u{2067}report\u{2069}.pdf", "report.pdf"),
            ("report.pdf\u{200e}", "report.pdf"),
            ("report.pdf.\u{200f}", "report.pdf"),
            ("two\nlines.pdf", "twolines.pdf"),
            ("CON\u{200e}.txt", "attachment.txt"),
            ("\u{202e}\u{202c}", "attachment"),
        ] {
            assert_eq!(safe_name(name), expected, "{name:?}");
        }
        let mut offered = None;
        run_with_dialogs(
            Command::SaveAttachmentAs {
                source: PathBuf::from("unused"),
                name: "invoice\u{202e}fdp.zip".into(),
            },
            |name| {
                offered = Some(name.to_owned());
                None
            },
            || None,
        );
        assert_eq!(offered.as_deref(), Some("invoicefdp.zip"));
    }

    /// A hidden file in the chosen folder would look like a save that did
    /// nothing, and in a home folder it could be read as a settings file.
    #[test]
    fn saved_files_are_never_hidden() {
        for (name, expected) in [
            (".settings", "settings"),
            ("folder/.settings.txt", "settings.txt"),
            (".. .settings", "settings"),
            ("\u{200e}.settings", "settings"),
            (".._.._.settings", "_.._.settings"),
            (".CON.txt", "attachment.txt"),
            ("v1.2 notes.txt", "v1.2 notes.txt"),
        ] {
            assert_eq!(safe_name(name), expected, "{name:?}");
        }
    }

    #[test]
    fn saved_files_are_marked_as_coming_from_outside() {
        let marked = || crate::safety::MARKED.with_borrow_mut(std::mem::take);
        let root = tempfile::tempdir().unwrap();
        let folder = root.path().join("chosen");
        std::fs::create_dir(&folder).unwrap();
        let source = root.path().join("source");
        std::fs::write(&source, b"bytes").unwrap();
        let save = || Command::SaveAttachmentAs {
            source: source.clone(),
            name: "one.pdf".into(),
        };
        marked();

        let saved = folder.join("one.pdf");
        assert!(matches!(
            run(save(), Some(saved.clone())),
            Some(Event::Info(_))
        ));
        assert_eq!(marked(), std::slice::from_ref(&saved));
        assert_eq!(std::fs::read(&saved).unwrap(), b"bytes");

        save_batch(
            &folder,
            vec![
                (source.clone(), "two.pdf".into()),
                (source.clone(), "three.pdf".into()),
            ],
        )
        .unwrap();
        assert_eq!(marked(), [folder.join("two.pdf"), folder.join("three.pdf")]);
        assert_eq!(std::fs::read(folder.join("two.pdf")).unwrap(), b"bytes");

        // Nothing is written when the file is saved over itself.
        assert!(matches!(
            run(save(), Some(source.clone())),
            Some(Event::Info(_))
        ));
        assert!(marked().is_empty());
    }

    #[test]
    fn safe_name_neutralizes_dos_devices_and_trailing_characters() {
        for (name, expected) in [
            ("CON", "attachment"),
            ("con.txt", "attachment.txt"),
            ("PRN.pdf", "attachment.pdf"),
            ("aux.png", "attachment.png"),
            ("NUL.docx", "attachment.docx"),
            ("com1.jpg", "attachment.jpg"),
            ("COM9.csv", "attachment.csv"),
            ("lpt1.txt", "attachment.txt"),
            ("LPT9.log", "attachment.log"),
            ("CON.tar.gz", "attachment.tar.gz"),
            ("CONIN$.txt", "attachment.txt"),
            ("conout$.png", "attachment.png"),
            ("COM0.txt", "attachment.txt"),
            ("LPT0.csv", "attachment.csv"),
            ("CLOCK$.txt", "attachment.txt"),
            ("clock$.log", "attachment.log"),
            (r"folder\CON.txt", "attachment.txt"),
            ("../PRN.png", "attachment.png"),
            ("CON.pdf.", "attachment.pdf"),
            ("CON.pdf:payload", "attachment.pdf_payload"),
            ("report.txt:payload", "report.txt_payload"),
            ("CON:payload", "CON_payload"),
            ("report.txt::$DATA", "report.txt__$DATA"),
            ("...", "attachment"),
            ("   ", "attachment"),
            ("photo.png.", "photo.png"),
            ("photo.png   ", "photo.png"),
        ] {
            assert_eq!(safe_name(name), expected, "{name}");
        }
        assert_eq!(safe_name("normal_document.pdf"), "normal_document.pdf");
    }
}
