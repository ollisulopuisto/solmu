//! Self-update from Solmu's GitHub releases, through fastframe-update.
//!
//! The crate checks `ollisulopuisto/solmu` for a newer release, refuses
//! package-managed copies, downloads and verifies the update against Solmu's
//! publisher signature, and hands it to a helper that installs it and rolls
//! back if it does not start. On macOS only `Solmu.app` with the
//! `fi.sulopuisto.fast-beeper` identity updates itself, from the Apple
//! silicon disk image.

use std::ffi::OsStr;
use std::io::Read;
use std::path::{Path, PathBuf};

pub use fastframe_update::{
    CHECK_INTERVAL, DownloadState, Installation, Kind, Prepared, Release, Source, Updater,
};
use fastframe_update::{
    MacConfig, MacTarget, Request, ReqwestTransport, Response, Transport, UpdateConfig,
};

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

/// An updater on the proxy-aware reqwest client. With `trial` it also takes
/// builds that were signed for people who try versions early.
pub fn updater(trial: bool) -> anyhow::Result<Updater> {
    let builder = crate::proxy::client_builder().map_err(anyhow::Error::msg)?;
    let github = ReqwestTransport::new(builder)?;
    Ok(if trial {
        Updater::new(CONFIG, TrialReleases(github))
    } else {
        Updater::new(CONFIG, github)
    })
}

/// GitHub's releases as somebody who tries versions early sees them.
///
/// The crate reads one latest release and turns prereleases down. This answers
/// its two questions with the newest signed build instead, prerelease or not.
/// It only chooses which build is asked for: the crate still checks the
/// publisher's signature, the checksum and Apple's signature of what it gets.
pub struct TrialReleases<T>(pub T);

const RELEASES: &str = "https://api.github.com/repos/ollisulopuisto/solmu/releases";
/// GitHub lists the newest first; more builds than this are never waiting.
const LISTED: usize = 30;
/// The largest list accepted: every release comes with its notes.
const LIST_LIMIT: u64 = 8 * 1024 * 1024;

impl<T: Transport> Transport for TrialReleases<T> {
    fn get(&self, request: &Request<'_>) -> anyhow::Result<Response> {
        let asked = request.url.strip_prefix(RELEASES);
        if asked == Some("/latest") {
            let list = format!("{RELEASES}?per_page={LISTED}");
            let answer = self.0.get(&Request {
                url: &list,
                ..*request
            })?;
            if answer.status != 200 {
                return Ok(answer);
            }
            return match newest_signed(&json(answer)?) {
                Some(release) => Ok(Response::ok(std::io::Cursor::new(release.to_string()))),
                // Nothing signed among them: what everyone gets.
                None => self.0.get(request),
            };
        }
        let answer = self.0.get(request)?;
        if answer.status != 200 || !asked.is_some_and(|asked| asked.starts_with("/tags/")) {
            return Ok(answer);
        }
        let mut release = json(answer)?;
        if is_signed(&release) {
            release["prerelease"] = false.into();
        }
        Ok(Response::ok(std::io::Cursor::new(release.to_string())))
    }
}

fn json(answer: Response) -> anyhow::Result<serde_json::Value> {
    let mut body = Vec::new();
    answer.body.take(LIST_LIMIT + 1).read_to_end(&mut body)?;
    anyhow::ensure!(
        body.len() as u64 <= LIST_LIMIT,
        "The release list is too large"
    );
    Ok(serde_json::from_slice(&body)?)
}

/// Whether the build was signed for updates. One that was not is only for
/// downloading by hand, and an update to it could not be checked.
fn is_signed(release: &serde_json::Value) -> bool {
    let has = |name: &str| {
        release["assets"]
            .as_array()
            .is_some_and(|assets| assets.iter().any(|asset| asset["name"] == name))
    };
    has("checksums.txt") && has("checksums.txt.sig")
}

/// What the crate needs to know of the newest signed build in `list`.
fn newest_signed(list: &serde_json::Value) -> Option<serde_json::Value> {
    list.as_array()?
        .iter()
        .filter(|release| release["draft"] == false && is_signed(release))
        .filter_map(|release| Some((calver(release["tag_name"].as_str()?)?, release)))
        .max_by_key(|(version, _)| *version)
        .map(|(_, release)| {
            serde_json::json!({
                "tag_name": release["tag_name"],
                "html_url": release["html_url"],
            })
        })
}

/// `v26.12.14` as numbers; `None` for any other form.
fn calver(tag: &str) -> Option<[u32; 3]> {
    let parts = tag.strip_prefix('v')?.split('.');
    let parts: Vec<u32> = parts.map(|part| part.parse().ok()).collect::<Option<_>>()?;
    parts.try_into().ok()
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
        for trial in [false, true] {
            assert!(updater(trial).unwrap().source().is_github());
        }
    }

    /// Made-up answers by address; anything else is a 404.
    struct GitHub(Vec<(String, u16, serde_json::Value)>);

    impl Transport for GitHub {
        fn get(&self, request: &Request<'_>) -> anyhow::Result<Response> {
            let found = self.0.iter().find(|(url, ..)| url == request.url);
            let (status, body) = found.map_or((404, String::new()), |(_, code, body)| {
                (*code, body.to_string())
            });
            Ok(Response {
                status,
                location: None,
                body: Box::new(std::io::Cursor::new(body)),
            })
        }
    }

    fn release(version: &str, prerelease: bool, assets: &[&str]) -> serde_json::Value {
        let page = "https://github.com/ollisulopuisto/solmu/releases";
        serde_json::json!({
            "tag_name": format!("v{version}"),
            "html_url": format!("{page}/tag/v{version}"),
            "draft": false,
            "prerelease": prerelease,
            "assets": assets.iter().map(|name| serde_json::json!({
                "name": name,
                "size": if *name == "checksums.txt.sig" { 64 } else { 98 },
                "browser_download_url": format!("{page}/download/v{version}/{name}"),
            })).collect::<Vec<_>>(),
        })
    }

    const SIGNED: [&str; 3] = ["solmu.dmg", "checksums.txt", "checksums.txt.sig"];

    fn listed(releases: Vec<serde_json::Value>) -> GitHub {
        let latest = release("9000.1.1", false, &SIGNED);
        GitHub(vec![
            (format!("{RELEASES}/latest"), 200, latest),
            (format!("{RELEASES}?per_page=30"), 200, releases.into()),
        ])
    }

    fn offered(github: GitHub, trial: bool) -> Option<String> {
        let updater = if trial {
            Updater::new(CONFIG, TrialReleases(github))
        } else {
            Updater::new(CONFIG, github)
        };
        updater.check().unwrap().map(|release| release.version)
    }

    #[test]
    fn only_those_who_try_versions_early_are_offered_a_trial_version() {
        let builds = || {
            listed(vec![
                release("9000.1.3", true, &["solmu.dmg"]),
                release("9000.1.2", true, &SIGNED),
                release("9000.1.1", false, &SIGNED),
            ])
        };
        assert_eq!(offered(builds(), false).as_deref(), Some("9000.1.1"));
        // 9000.1.3 is newer, but nobody signed it for updates.
        assert_eq!(offered(builds(), true).as_deref(), Some("9000.1.2"));
    }

    #[test]
    fn a_trial_reader_gets_the_release_for_everyone_once_it_is_the_newest() {
        let builds = listed(vec![
            release("9000.1.9", true, &SIGNED),
            release("9000.1.10", false, &SIGNED),
            release("nightly", true, &SIGNED),
        ]);
        assert_eq!(offered(builds, true).as_deref(), Some("9000.1.10"));
        let unsigned = listed(vec![release("9000.1.9", true, &["solmu.dmg"])]);
        assert_eq!(offered(unsigned, true).as_deref(), Some("9000.1.1"));
        let own = listed(vec![release(env!("CARGO_PKG_VERSION"), true, &SIGNED)]);
        assert_eq!(offered(own, true), None, "this is the newest");
    }

    #[test]
    fn a_draft_is_never_a_trial_version() {
        let mut draft = release("9000.1.4", true, &SIGNED);
        draft["draft"] = true.into();
        let builds = listed(vec![draft, release("9000.1.2", true, &SIGNED)]);
        assert_eq!(offered(builds, true).as_deref(), Some("9000.1.2"));
    }

    #[test]
    fn a_refusal_by_github_is_a_failed_check() {
        let refused = GitHub(vec![(
            format!("{RELEASES}?per_page=30"),
            403,
            serde_json::json!({"message": "rate limit"}),
        )]);
        assert!(
            Updater::new(CONFIG, TrialReleases(refused))
                .check()
                .is_err()
        );
    }

    /// What the crate reads before a download: a signed prerelease passes for
    /// a trial reader, an unsigned one and every other address stay as sent.
    #[test]
    fn a_trial_reader_may_download_a_signed_prerelease_only() {
        let page = format!("{RELEASES}/tags/v9000.1.2");
        let other = "https://github.com/ollisulopuisto/solmu/x".to_owned();
        let read = |url: &str, assets: &[&str]| {
            let sent = release("9000.1.2", true, assets);
            let github = GitHub(vec![
                (page.clone(), 200, sent.clone()),
                (other.clone(), 200, sent),
            ]);
            let answer = TrialReleases(github)
                .get(&Request {
                    url,
                    accept: "",
                    user_agent: "",
                })
                .unwrap();
            json(answer).unwrap()["prerelease"].clone()
        };
        assert_eq!(read(&page, &SIGNED), false);
        assert_eq!(read(&page, &["solmu.dmg", "checksums.txt"]), true);
        assert_eq!(read(&other, &SIGNED), true);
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
