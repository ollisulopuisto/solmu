//! An update on a Mac is kept only when the new version says that it started.
//! This runs that step for real: the program is copied into an app bundle as
//! `solmu-client`, beside the launcher `solmu` that the helper's job names,
//! and started with the job the way the launcher passes it on.

#[cfg(not(target_os = "macos"))]
fn main() {}

#[cfg(target_os = "macos")]
fn main() {
    if std::env::args().any(|argument| argument == "--update-receipt") {
        let launch = fastframe_update::intercept(&solmu::updates::CONFIG);
        let receipt = launch.receipt.expect("a receipt on the command line");
        if let Err(error) = solmu::updates::acknowledge(&receipt) {
            eprintln!("{error:#}");
            std::process::exit(1);
        }
        return;
    }
    let root = tempfile::tempdir().unwrap();
    let root = root.path().canonicalize().unwrap();
    let programs = root.join("Solmu.app/Contents/MacOS");
    std::fs::create_dir_all(&programs).unwrap();
    let client = programs.join("solmu-client");
    std::fs::copy(std::env::current_exe().unwrap(), &client).unwrap();
    std::fs::write(programs.join("solmu"), b"launcher").unwrap();
    let staging = root.join(".solmu-update-0123456789abcdef");
    std::fs::create_dir(&staging).unwrap();
    let job = staging.join("handoff.json");
    let handoff = serde_json::json!({
        "prepared": {
            "installation": { "executable": programs.join("solmu"), "kind": "MacBundle" },
            "directory": staging,
            "payload": staging.join("update.dmg"),
            "sha256": "00",
            "version": env!("CARGO_PKG_VERSION"),
        },
        "parent": 1,
        "arguments": [],
    });
    std::fs::write(&job, handoff.to_string()).unwrap();
    let output = std::process::Command::new(&client)
        .arg("--update-receipt")
        .arg(&job)
        .output()
        .unwrap();
    assert!(
        output.status.success() && staging.join("started").is_file(),
        "the update was not kept: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    println!("the update was kept");
}
