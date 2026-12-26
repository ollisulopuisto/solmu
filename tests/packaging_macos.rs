//! The macOS bundle carries the launch agent that starts Solmu in the tray
//! at login, exactly as fastframe-autostart registers it.
use std::fs;
use std::path::PathBuf;

/// A packaging file as committed. A Windows checkout may turn its line
/// endings into CRLF; the bundle is built on macOS, from LF.
fn packaging(file: &str) -> String {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("packaging/macos")
        .join(file);
    fs::read_to_string(&path)
        .unwrap_or_else(|error| panic!("{}: {error}", path.display()))
        .replace("\r\n", "\n")
}

#[test]
fn the_bundle_carries_the_agent_that_starts_in_the_tray() {
    // The identifier from before the rename, which the linked device and the
    // keychain entries still go by.
    let id = "me.paolino.fastsapp";
    assert!(packaging("Info.plist").contains(&format!("<string>{id}</string>")));
    assert_eq!(
        packaging("autostart.plist"),
        fastframe_autostart::macos_agent_plist(id, fastframe_autostart::START_HIDDEN),
        "the committed agent is the one the crate expects"
    );
    let bundle = packaging("bundle.sh");
    assert!(bundle.contains(&format!("identifier={id}\n")));
    assert!(
        bundle.contains(
            r#""$here/autostart.plist" "$app/Contents/Library/LaunchAgents/$identifier.autostart.plist""#
        ),
        "bundle.sh copies it where SMAppService looks: {}",
        fastframe_autostart::macos_agent_plist_name(id)
    );
}

#[test]
fn whatsapp_links_are_registered_and_forwarded_without_a_shell() {
    let plist = packaging("Info.plist");
    assert!(plist.contains("CFBundleURLTypes"));
    assert!(plist.contains("<string>whatsapp</string>"));
    let launcher = packaging("BeeperLauncher.swift");
    assert!(launcher.contains("func application(_ application: NSApplication, open urls: [URL])"));
    assert!(launcher.contains("helper.arguments = [url]"));
    assert!(launcher.contains("forwarder.flushURLs()"));
    assert!(launcher.contains("url.scheme?.lowercased() == \"whatsapp\""));
}

#[cfg(target_os = "macos")]
#[test]
fn the_beeper_url_launcher_typechecks_on_macos() {
    let path =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("packaging/macos/BeeperLauncher.swift");
    // Nix provides a pinned compiler explicitly; ordinary macOS builds keep
    // using the active Xcode toolchain. Missing compilers remain a hard failure.
    let mut command = match std::env::var_os("SOLMU_SWIFTC") {
        Some(compiler) => std::process::Command::new(compiler),
        None => {
            let mut command = std::process::Command::new("xcrun");
            command.arg("swiftc");
            command
        }
    };
    let output = command
        .arg("-typecheck")
        .arg(path)
        .output()
        .expect("Xcode Swift compiler");
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
}

#[test]
fn nix_darwin_declares_the_swift_compiler_for_launcher_checks() {
    let flake =
        fs::read_to_string(PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("flake.nix")).unwrap();
    assert!(flake.contains("nativeCheckInputs = pkgs.lib.optionals isDarwin [ pkgs.swift ];"));
    assert!(flake.contains(r#"SOLMU_SWIFTC = "${pkgs.swift}/bin/swiftc";"#));
}

/// Runs the launcher's tunnel backoff schedule (issue #640) as Swift: the
/// function is taken from the launcher source and compiled on its own.
#[cfg(target_os = "macos")]
#[test]
fn the_tunnel_backoff_doubles_from_one_second_to_a_thirty_second_cap() {
    let launcher = packaging("BeeperLauncher.swift");
    let start = launcher
        .find("func tunnelRetryDelay(after failures: Int) -> Double {")
        .expect("the launcher has a tunnel backoff function");
    let end = start
        + launcher[start..]
            .find("\n}\n")
            .expect("the backoff function ends at column 0")
        + 3;
    let dir = tempfile::tempdir().unwrap();
    let source = dir.path().join("main.swift");
    fs::write(
        &source,
        format!(
            "{}\nprint((0..<8).map {{ tunnelRetryDelay(after: $0) }}, tunnelRetryDelay(after: 1000), tunnelRetryDelay(after: Int.max), tunnelRetryDelay(after: -1))\n",
            &launcher[start..end]
        ),
    )
    .unwrap();
    let binary = dir.path().join("backoff");
    let mut command = match std::env::var_os("SOLMU_SWIFTC") {
        Some(compiler) => std::process::Command::new(compiler),
        None => {
            let mut command = std::process::Command::new("xcrun");
            command.arg("swiftc");
            command
        }
    };
    let compiled = command
        .arg("-o")
        .arg(&binary)
        .arg(&source)
        .output()
        .expect("Xcode Swift compiler");
    assert!(
        compiled.status.success(),
        "{}",
        String::from_utf8_lossy(&compiled.stderr)
    );
    let run = std::process::Command::new(&binary).output().unwrap();
    assert!(run.status.success());
    assert_eq!(
        String::from_utf8_lossy(&run.stdout).trim(),
        "[1.0, 2.0, 4.0, 8.0, 16.0, 30.0, 30.0, 30.0] 30.0 30.0 1.0"
    );
}

/// The launcher in a made-up app, with a client and an `ssh` that write down
/// what they get. The `ssh` answers once `answers` exists.
#[cfg(target_os = "macos")]
struct MadeUpApp {
    dir: tempfile::TempDir,
    launcher: std::process::Child,
}

#[cfg(target_os = "macos")]
impl MadeUpApp {
    fn open(arguments: &[&str]) -> Self {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let here = dir.path().display().to_string();
        let programs = dir.path().join("Solmu.app/Contents/MacOS");
        fs::create_dir_all(&programs).unwrap();
        let script = |path: PathBuf, text: String| {
            fs::write(&path, text).unwrap();
            fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
        };
        script(
            dir.path().join("ssh"),
            format!(
                r#"#!/bin/sh
[ -f '{here}/answers' ] || exit 255
case "$*" in
*READY*) echo tunnel >> '{here}/order'; printf READY; exec cat >/dev/null ;;
*targets*) echo '{{"data":{{"id":"server","baseURL":"http://127.0.0.1:23374","auth":{{"accessToken":"made-up"}}}}}}' ;;
esac
"#
            ),
        );
        script(
            programs.join("solmu-client"),
            format!(
                r#"#!/bin/sh
echo "$@" > '{here}/arguments'
echo "[$BEEPER_ACCESS_TOKEN]" > '{here}/inherited'
read -r token
echo "$token" >> '{here}/order'
exec sleep 60
"#
            ),
        );
        let source = packaging("BeeperLauncher.swift");
        assert_eq!(source.matches("/usr/bin/ssh").count(), 1);
        fs::write(
            dir.path().join("main.swift"),
            source.replace("/usr/bin/ssh", &format!("{here}/ssh")),
        )
        .unwrap();
        let mut command = match std::env::var_os("SOLMU_SWIFTC") {
            Some(compiler) => std::process::Command::new(compiler),
            None => {
                let mut command = std::process::Command::new("xcrun");
                command.arg("swiftc");
                command
            }
        };
        let compiled = command
            .arg("-o")
            .arg(programs.join("solmu"))
            .arg(dir.path().join("main.swift"))
            .output()
            .expect("Xcode Swift compiler");
        assert!(
            compiled.status.success(),
            "{}",
            String::from_utf8_lossy(&compiled.stderr)
        );
        let home = dir.path().join("home");
        let profile = home.join(".zapfast-beeper-prototype");
        fs::create_dir_all(&profile).unwrap();
        fs::write(
            profile.join("launcher.json"),
            r#"{"host":"made-up-server","user":"nobody","allowWrites":false}"#,
        )
        .unwrap();
        let launcher = std::process::Command::new(programs.join("solmu"))
            .args(arguments)
            .env("HOME", &home)
            .env("CFFIXED_USER_HOME", &home)
            .env("BEEPER_ACCESS_TOKEN", "from the version before")
            .spawn()
            .unwrap();
        Self { dir, launcher }
    }

    /// What `name` holds once it has `lines` lines, or after `seconds`.
    fn written(&self, name: &str, lines: usize, seconds: u64) -> String {
        let mut text = String::new();
        for _ in 0..seconds * 10 {
            text = fs::read_to_string(self.dir.path().join(name)).unwrap_or_default();
            if text.lines().count() >= lines {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(100));
        }
        text.trim().to_owned()
    }
}

#[cfg(target_os = "macos")]
impl Drop for MadeUpApp {
    fn drop(&mut self) {
        let _ = std::process::Command::new("/usr/bin/pkill")
            .args(["-P", &self.launcher.id().to_string()])
            .status();
        let _ = self.launcher.kill();
        let _ = self.launcher.wait();
    }
}

/// Started by the updater while the Server does not answer: the client itself
/// starts and gets the receipt, so the helper keeps the new version.
#[cfg(target_os = "macos")]
#[test]
fn an_updated_launcher_opens_the_client_when_the_server_does_not_answer() {
    let app = MadeUpApp::open(&["--update-receipt", "/made/up/handoff.json"]);
    // The helper waits a minute.
    assert_eq!(
        app.written("arguments", 1, 45),
        "--update-receipt /made/up/handoff.json"
    );
    assert_eq!(
        app.written("inherited", 1, 5),
        "[]",
        "an old token is not used"
    );
}

/// Solmu opens without the Server, stays open, and gets the token by itself
/// once the Server answers and the tunnel is up.
#[cfg(target_os = "macos")]
#[test]
fn the_launcher_opens_offline_and_connects_when_the_server_answers() {
    let mut app = MadeUpApp::open(&["--made-up"]);
    assert_eq!(app.written("arguments", 1, 45), "--made-up");
    std::thread::sleep(std::time::Duration::from_secs(3));
    assert!(
        app.launcher.try_wait().unwrap().is_none(),
        "the launcher keeps trying"
    );
    assert_eq!(app.written("order", 1, 0), "", "nothing to connect to yet");
    fs::write(app.dir.path().join("answers"), "").unwrap();
    assert_eq!(app.written("order", 2, 60), "tunnel\nmade-up");
}
