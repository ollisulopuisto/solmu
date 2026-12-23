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

/// Makes the job name `running` when it names the launcher in the same folder.
fn name_client(_job: &Path, _running: &Path) -> anyhow::Result<()> {
    Ok(())
}

/// The launcher to become when the helper started `running` by itself, after
/// putting the previous version back: only the launcher opens the connection.
///
/// `launcher` is [`LAUNCHER_PID`] from the environment. It is inherited by
/// later helpers too, so it counts only while it names the `parent`.
pub fn missing_launcher(
    _running: &Path,
    _parent: u32,
    _launcher: Option<&OsStr>,
) -> Option<PathBuf> {
    None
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
