//! Self-update from Solmu's GitHub releases, through fastframe-update.
//!
//! The crate checks `ollisulopuisto/solmu` for a newer release, refuses
//! package-managed copies, downloads and verifies the update against Solmu's
//! publisher signature, and hands it to a helper that installs it and rolls
//! back if it does not start. On macOS only `Solmu.app` with the
//! `fi.sulopuisto.fast-beeper` identity updates itself, from the Apple
//! silicon disk image.

use std::ffi::OsStr;
use std::path::{Path, PathBuf};

pub use fastframe_update::{
    CHECK_INTERVAL, DownloadState, Installation, Kind, Prepared, Release, Source, Unsupported,
    Updater,
};
use fastframe_update::{MacConfig, MacTarget, ReqwestTransport, UpdateConfig};

/// Solmu's releases and the names its installations have had.
pub const CONFIG: UpdateConfig = UpdateConfig {
    // Command names from before the fork. They accept `zapfast-*` and
    // `fastsapp-*` marker files and `zapfast <version>` answers, so a portable
    // copy unpacked under an earlier name still updates.
    legacy_names: &["zapfast", "fastsapp"],
    macos: MacConfig {
        bundle_ids: &["fi.sulopuisto.fast-beeper"],
        // `solmu` is the launcher named by CFBundleExecutable; the app it
        // starts, and the executable that checks for updates, is
        // `solmu-client`.
        executable_names: &["solmu", "solmu-client"],
        legacy_bundle_names: &[],
    },
    mac_target: MacTarget::Arm64Only,
    publisher_key: Some(include_str!("../assets/update-public-key.hex")),
    additional_publisher_keys: &[],
    ..UpdateConfig::new(
        "ollisulopuisto/solmu",
        "Solmu",
        "solmu",
        env!("CARGO_PKG_VERSION"),
    )
};

/// An updater on the proxy-aware reqwest client.
pub fn updater() -> anyhow::Result<Updater> {
    let mut builder = reqwest::blocking::Client::builder();
    if let Some(proxy) = crate::proxy::reqwest_proxy() {
        builder = builder.proxy(proxy);
    }
    Ok(Updater::new(CONFIG, ReqwestTransport::new(builder)?))
}

/// Tells the helper that this version started, so it keeps the update.
///
/// On a Mac the helper names the bundle's `CFBundleExecutable`, the launcher
/// `solmu`, but the program with the window is `solmu-client` beside it, and
/// the crate only takes the word of the program the job names.
pub fn acknowledge(receipt: &fastframe_update::Receipt) -> anyhow::Result<()> {
    name_client(receipt.path(), &std::env::current_exe()?)?;
    receipt.acknowledge()
}

/// Asks this program only to keep the update of its `--update-receipt`. The
/// Mac's launcher does so when it cannot start the client yet, because the
/// Server does not answer: the previous version would not reach it either.
pub const KEEP_UPDATE_FLAG: &str = "--keep-update";

/// Answers [`KEEP_UPDATE_FLAG`]; `None` when it is not among `arguments`.
pub fn keep_update(
    arguments: &[std::ffi::OsString],
    receipt: Option<&fastframe_update::Receipt>,
) -> Option<anyhow::Result<()>> {
    if !arguments
        .iter()
        .any(|argument| argument == KEEP_UPDATE_FLAG)
    {
        return None;
    }
    Some(match receipt {
        Some(receipt) => acknowledge(receipt),
        None => Err(anyhow::anyhow!("There is no update to keep")),
    })
}

/// The two programs of the Mac app: the launcher opens the connection and
/// starts the client, which has the window.
const LAUNCHER: &str = "solmu";
const CLIENT: &str = "solmu-client";

/// Makes the job name `running` when it names the launcher in the same folder.
/// The helper read the job before it started the app, so it does not notice.
fn name_client(job: &Path, running: &Path) -> anyhow::Result<()> {
    if running.file_name() != Some(OsStr::new(CLIENT)) {
        return Ok(());
    }
    let mut handoff: serde_json::Value = serde_json::from_slice(&std::fs::read(job)?)?;
    let Some(named) = handoff.pointer_mut("/prepared/installation/executable") else {
        return Ok(());
    };
    let launcher = running.with_file_name(LAUNCHER);
    // The same file under two spellings, such as `/tmp` and `/private/tmp`.
    let same = named.as_str().map(Path::new).is_some_and(|named| {
        named == launcher
            || named
                .canonicalize()
                .is_ok_and(|named| launcher.canonicalize().is_ok_and(|own| own == named))
    });
    if same {
        *named = serde_json::to_value(running)?;
        std::fs::write(job, serde_json::to_vec(&handoff)?)?;
    }
    Ok(())
}

/// The launcher to become when the helper started `running` by itself, after
/// putting the previous version back: only the launcher opens the connection.
///
/// `launcher` is [`LAUNCHER_PID`] from the environment. It is inherited by
/// later helpers too, so it counts only while it names the `parent`.
pub fn missing_launcher(running: &Path, parent: u32, launcher: Option<&OsStr>) -> Option<PathBuf> {
    if running.file_name() != Some(OsStr::new(CLIENT))
        || launcher == Some(OsStr::new(&parent.to_string()))
    {
        return None;
    }
    Some(running.with_file_name(LAUNCHER)).filter(|launcher| launcher.is_file())
}

/// Becomes the launcher when the helper put the previous version back and
/// started its client alone. Returns when there is nothing to become.
#[cfg(target_os = "macos")]
pub fn become_launcher() {
    use std::os::unix::process::CommandExt;
    let Some(launcher) = std::env::current_exe().ok().and_then(|running| {
        missing_launcher(
            &running,
            std::os::unix::process::parent_id(),
            std::env::var_os(LAUNCHER_PID).as_deref(),
        )
    }) else {
        return;
    };
    let error = std::process::Command::new(launcher)
        .args(std::env::args_os().skip(1))
        .env(LAUNCHER_PID, std::process::id().to_string())
        .exec();
    eprintln!("Solmu could not open its connection again: {error}");
}

/// Set for a launcher that a client became: its own process.
pub const LAUNCHER_PID: &str = "SOLMU_LAUNCHER_PID";

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn update_config_is_valid() {
        CONFIG.validate().unwrap();
        assert_eq!(CONFIG.current_version, env!("CARGO_PKG_VERSION"));
        assert_eq!(CONFIG.repository, "ollisulopuisto/solmu");
        assert_eq!(CONFIG.slug, "solmu");
        assert_eq!(CONFIG.mac_target, MacTarget::Arm64Only);
        assert!(CONFIG.additional_publisher_keys.is_empty());
    }

    #[test]
    fn the_updater_starts_on_github() {
        assert!(updater().unwrap().source().is_github());
    }

    /// A job as the helper leaves it for the program it starts.
    fn job(folder: &Path, executable: &Path) -> PathBuf {
        let job = folder.join("handoff.json");
        let staged = serde_json::json!({
            "prepared": {
                "installation": { "executable": executable, "kind": "MacBundle" },
                "directory": folder,
                "payload": folder.join("update.dmg"),
                "sha256": "00",
                "version": "99.0.0",
            },
            "parent": 7,
            "arguments": ["--verbose"],
        });
        std::fs::write(&job, staged.to_string()).unwrap();
        job
    }

    fn read(job: &Path) -> serde_json::Value {
        serde_json::from_slice(&std::fs::read(job).unwrap()).unwrap()
    }

    /// The owner's failed update from 26.12.4 to 26.12.5: the job named the
    /// launcher, so the client's word did not count and the update was undone.
    #[test]
    fn the_client_answers_for_the_launcher_beside_it() {
        let folder = tempfile::tempdir().unwrap();
        let programs = folder.path().join("Solmu.app/Contents/MacOS");
        let client = programs.join("solmu-client");
        let job = job(folder.path(), &programs.join("solmu"));
        let mut expected = read(&job);
        name_client(&job, &client).unwrap();
        expected["prepared"]["installation"]["executable"] = serde_json::json!(client);
        assert_eq!(read(&job), expected, "only the program changes");
    }

    #[test]
    fn the_client_answers_for_no_other_program() {
        let folder = tempfile::tempdir().unwrap();
        let programs = folder.path().join("Solmu.app/Contents/MacOS");
        for (named, running) in [
            (programs.join("solmu-client"), programs.join("solmu-client")),
            (
                folder.path().join("Other.app/Contents/MacOS/solmu"),
                programs.join("solmu-client"),
            ),
            (programs.join("other"), programs.join("solmu-client")),
            (programs.join("solmu"), programs.join("solmu-mcp")),
        ] {
            let job = job(folder.path(), &named);
            let before = read(&job);
            name_client(&job, &running).unwrap();
            assert_eq!(read(&job), before, "{named:?} for {running:?}");
        }
    }

    /// Without the launcher the restored version had no connection.
    #[test]
    fn a_client_started_by_the_helper_finds_its_launcher() {
        let folder = tempfile::tempdir().unwrap();
        let client = folder.path().join("solmu-client");
        let launcher = folder.path().join("solmu");
        assert_eq!(missing_launcher(&client, 7, None), None, "there is none");
        std::fs::write(&launcher, b"").unwrap();
        assert_eq!(
            missing_launcher(&client, 7, None),
            Some(launcher.clone()),
            "started by the helper"
        );
        assert_eq!(
            missing_launcher(&client, 7, Some(OsStr::new("7"))),
            None,
            "started by the launcher it became"
        );
        assert_eq!(
            missing_launcher(&client, 7, Some(OsStr::new("8"))),
            Some(launcher),
            "a value left over from an earlier update"
        );
        assert_eq!(
            missing_launcher(&folder.path().join("other"), 7, None),
            None,
            "another program"
        );
    }
}
