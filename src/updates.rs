//! Self-update from Solmu's GitHub releases, through fastframe-update.
//!
//! The crate checks `ollisulopuisto/solmu` for a newer release, refuses
//! package-managed copies, downloads and verifies the update against Solmu's
//! publisher signature, and hands it to a helper that installs it and rolls
//! back if it does not start. On macOS only `Solmu.app` with the
//! `fi.sulopuisto.fast-beeper` identity updates itself, from the Apple
//! silicon disk image.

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
}
