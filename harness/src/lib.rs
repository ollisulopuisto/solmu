//! Test harness crate: solmu sources (staged from current src/ by check-source.sh) + minimal stubs for
//! leaf modules outside the Beeper adapter's reach. See Cargo.toml.
pub mod account;
pub mod decode_guard;
pub mod draft_state;
pub mod app;
pub mod app_lock;
pub mod archive;
pub mod backend;
pub mod composed_forward;
pub mod forward_results;
pub mod categories;
pub mod group_admin;
pub mod i18n;
pub mod markup;
pub mod mentions;
pub mod model;
pub mod new_group;
pub mod paths;
pub mod perf;
pub mod pending_media;
pub mod private_files;
pub mod recurrence;
pub mod read_sync;
pub mod run_widths;
pub mod safety;
pub mod saved;
pub mod scheduler;
pub mod scheduler_client;
pub mod snapshot;
pub mod settings;
pub mod text_replace;
pub mod ui;
pub mod updates;
pub mod util;

pub mod merged;
pub mod suggest;

// Credential access is outside this portable adapter harness; source sign-in harness tests it separately.
pub mod beeper_signin { pub fn stored(_: &str) -> Result<String, String> { Ok(String::new()) } }

// Opus encoding needs libopus, which this portable adapter harness does not build.
// The full tree tests the real encoder; here a voice send reports it is unavailable.
pub mod voice {
    pub const RATE: u32 = 48_000;
    pub fn normalize(_: &mut [f32]) {}
    pub fn encode(_: &[f32]) -> Result<Vec<u8>, String> { Err("Opus encoder is not part of the adapter harness".into()) }
}

// Opening files needs a desktop, which this portable adapter harness has not.
pub mod opener { pub fn open_or_reveal(_: &std::path::Path) -> Result<(), String> { Ok(()) } }

// The wallpaper belongs to the window, which is outside this harness.
pub mod wallpaper {
    use std::path::{Path, PathBuf};
    pub fn import(source: &Path, _: &Path) -> Result<PathBuf, String> { Ok(source.to_owned()) }
    pub fn remove(_: &Path) -> std::io::Result<()> { Ok(()) }
}

pub mod rich_edit;

pub mod audience_queue;

pub mod flat_groups;

pub mod literal_hints;

pub mod target;

// The proxy from Settings belongs to the app; the full tree tests it.
pub mod proxy {
    pub fn client_builder() -> Result<reqwest::blocking::ClientBuilder, String> {
        Ok(reqwest::blocking::Client::builder())
    }
}
