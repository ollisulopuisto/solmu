//! `solmu-scheduler --version` prints the crate version and exits at once.
//! An updater uses it to smoke-test a downloaded binary before swapping it in,
//! so it must not need a token, bind a port or touch the queue file.

use std::process::Command;

fn scheduler(home: &std::path::Path) -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_solmu-scheduler"));
    command
        .env_clear()
        .env("HOME", home)
        .env_remove("SOLMU_CONTROL_TOKEN")
        .env_remove("SOLMU_CONTROL_TOKEN_FILE");
    command
}

#[test]
fn version_flags_print_the_crate_version_and_succeed_without_any_setup() {
    let home = tempfile::tempdir().unwrap();
    for flag in ["--version", "-V"] {
        let output = scheduler(home.path()).arg(flag).output().unwrap();
        assert!(
            output.status.success(),
            "{flag} should exit 0, got {:?}: {}",
            output.status.code(),
            String::from_utf8_lossy(&output.stderr)
        );
        assert_eq!(
            String::from_utf8_lossy(&output.stdout).trim(),
            format!("solmu-scheduler {}", env!("CARGO_PKG_VERSION")),
            "{flag} prints the name and the crate version"
        );
    }
    assert_eq!(
        std::fs::read_dir(home.path()).unwrap().count(),
        0,
        "asking for the version creates no queue, token or config files"
    );
}

#[test]
fn without_the_flag_the_scheduler_still_refuses_to_start_without_a_token() {
    // Positive control for the test above: the version flag is what skips
    // startup, not a missing token that happens to let the process exit.
    let home = tempfile::tempdir().unwrap();
    let output = scheduler(home.path()).output().unwrap();
    assert!(!output.status.success());
    assert!(
        String::from_utf8_lossy(&output.stderr).contains("no control token"),
        "the normal path still demands a control token"
    );
}
