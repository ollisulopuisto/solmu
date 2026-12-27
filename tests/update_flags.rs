//! The update flags reach fastframe-update before anything else in `main`.
//!
//! The previous release's helper runs the installed executable as
//! `solmu --apply-update <job>` and relaunches the new one with
//! `--update-receipt <job>` or `--update-error <message>`. Those must be
//! handled before the command line is parsed, before the single-instance
//! lock, and before any directory, log or setting is touched.

use std::path::Path;
use std::process::{Command, Output};

/// Runs the built executable with every per-user location inside `home`.
fn solmu(home: &Path, arguments: &[&str]) -> Output {
    let mut command = Command::new(env!("CARGO_BIN_EXE_solmu"));
    command.args(arguments).env_remove("RUST_LOG");
    for variable in [
        "HOME",
        "USERPROFILE",
        "APPDATA",
        "LOCALAPPDATA",
        "XDG_CONFIG_HOME",
        "XDG_DATA_HOME",
        "XDG_STATE_HOME",
        "XDG_CACHE_HOME",
        "XDG_RUNTIME_DIR",
    ] {
        command.env(variable, home);
    }
    command.output().expect("the solmu executable runs")
}

fn entries(directory: &Path) -> Vec<String> {
    std::fs::read_dir(directory)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .collect()
}

#[test]
fn apply_update_runs_the_helper_before_anything_else() {
    let home = tempfile::tempdir().unwrap();
    let job = home.path().join("missing").join("handoff.json");
    let output = solmu(home.path(), &["--apply-update", job.to_str().unwrap()]);
    let stderr = String::from_utf8_lossy(&output.stderr);
    // The helper reports a job it cannot read and exits with 1; clap would
    // have rejected the unknown flag with 2 and its usage text.
    assert_eq!(output.status.code(), Some(1), "stderr: {stderr}");
    assert!(!stderr.contains("Usage"), "stderr: {stderr}");
    assert!(!stderr.is_empty());
    // No directory, lock, log or setting was created on the way.
    assert_eq!(entries(home.path()), Vec::<String>::new());
}

#[test]
fn update_receipt_and_error_are_taken_off_the_command_line() {
    let home = tempfile::tempdir().unwrap();
    let job = home.path().join("handoff.json");
    let output = solmu(
        home.path(),
        &[
            "--update-receipt",
            job.to_str().unwrap(),
            "--update-error",
            "The update could not start. The previous version has been restored.",
            "--version",
        ],
    );
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    // The helper of every earlier release checks this exact answer.
    assert!(output.status.success(), "stderr: {stderr}");
    assert_eq!(
        stdout.trim(),
        format!("solmu {}", env!("CARGO_PKG_VERSION")),
        "stderr: {stderr}"
    );
    assert_eq!(entries(home.path()), Vec::<String>::new());
}

/// The Mac's launcher asks the new version to keep the update while it is
/// still trying to reach the Server: the helper would otherwise put the
/// previous version back after a minute, for a fault that is not the
/// update's. Only the receipt is answered; no window, lock or profile.
#[test]
fn keep_update_answers_the_helper_without_starting_the_app() {
    let home = tempfile::tempdir().unwrap();
    // Linked, not copied: a program another test starts at the same moment
    // would hold a freshly written copy open, and it could not be run.
    let built = std::path::Path::new(env!("CARGO_BIN_EXE_solmu"));
    let folder = tempfile::tempdir_in(built.parent().unwrap()).unwrap();
    let installed = folder
        .path()
        .join(format!("solmu{}", std::env::consts::EXE_SUFFIX));
    std::fs::hard_link(built, &installed).unwrap();
    let staging = folder.path().join(".solmu-update-0123456789abcdef");
    std::fs::create_dir(&staging).unwrap();
    let job = staging.join("handoff.json");
    let handoff = serde_json::json!({
        "prepared": {
            "installation": { "executable": installed, "kind": "Portable" },
            "directory": staging,
            "payload": staging.join("solmu"),
            "sha256": "00",
            "version": env!("CARGO_PKG_VERSION"),
        },
        "parent": 7,
        "arguments": [],
    });
    std::fs::write(&job, handoff.to_string()).unwrap();
    let output = Command::new(&installed)
        .args(["--update-receipt", job.to_str().unwrap(), "--keep-update"])
        .env("HOME", home.path())
        .env("XDG_RUNTIME_DIR", home.path())
        .env("SOLMU_PROFILE_ROOT", home.path())
        .output()
        .unwrap();
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert_eq!(
        std::fs::read_to_string(staging.join("started")).ok(),
        Some(env!("CARGO_PKG_VERSION").to_owned()),
        "the helper is answered; stderr: {stderr}"
    );
    assert!(output.status.success(), "stderr: {stderr}");
    assert_eq!(entries(home.path()), Vec::<String>::new());
}
