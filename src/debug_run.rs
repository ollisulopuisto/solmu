//! DEBUG BUILD ONLY (#640, #641): keeps the evidence of how the previous run
//! ended, so a Mac that "kills Solmu in its sleep" leaves something to read.
//!
//! At startup [`start`] decides how the previous run ended and moves its
//! files aside: `solmu.log` becomes `solmu.previous.log` and `panic.log`
//! becomes `panic.previous.log` (one generation of each, never more). A
//! clean-exit marker is written only on a normal exit, and a heartbeat file
//! is rewritten every few seconds, so the next start can say whether the
//! previous run quit cleanly, panicked, or was killed or crashed, and when it
//! was last alive.

use std::path::{Path, PathBuf};

/// The files a run leaves in the state folder.
#[derive(Debug, Clone)]
pub struct RunFiles {
    pub log: PathBuf,
    pub previous_log: PathBuf,
    pub panic_log: PathBuf,
    pub previous_panic_log: PathBuf,
    pub marker: PathBuf,
    pub heartbeat: PathBuf,
}

impl RunFiles {
    /// The run files in `dir`, the state folder.
    pub fn in_dir(dir: &Path) -> Self {
        Self {
            log: dir.join("solmu.log"),
            previous_log: dir.join("solmu.previous.log"),
            panic_log: dir.join("panic.log"),
            previous_panic_log: dir.join("panic.previous.log"),
            marker: dir.join("clean-exit.marker"),
            heartbeat: dir.join("heartbeat.txt"),
        }
    }
}

/// How the previous run ended.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PreviousRun {
    /// Nothing was left behind: a first run.
    None,
    /// A normal exit wrote the marker.
    Clean { heartbeat: Option<String> },
    /// `panic.log` was present.
    Panicked { heartbeat: Option<String> },
    /// No marker and no panic log: killed or crashed.
    Killed { heartbeat: Option<String> },
}

impl PreviousRun {
    /// The sentence the new log opens with.
    pub fn describe(&self) -> String {
        let seen = |heartbeat: &Option<String>| match heartbeat {
            Some(time) => format!("last heartbeat {time}"),
            None => "no heartbeat found".to_owned(),
        };
        match self {
            Self::None => "previous run: no previous run found".to_owned(),
            Self::Clean { heartbeat } => {
                format!("previous run: exited cleanly ({})", seen(heartbeat))
            }
            Self::Panicked { heartbeat } => format!(
                "previous run: panicked, see panic.previous.log ({})",
                seen(heartbeat)
            ),
            Self::Killed { heartbeat } => format!(
                "previous run: did not exit cleanly and left no panic log, so it was killed or crashed ({})",
                seen(heartbeat)
            ),
        }
    }
}

/// What the heartbeat reports about the app.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct State {
    pub window_shown: bool,
    pub asleep: bool,
}

impl Default for State {
    fn default() -> Self {
        Self {
            window_shown: true,
            asleep: false,
        }
    }
}

/// Classifies the previous run, moves its logs aside and clears its marker.
pub fn start(files: &RunFiles) -> PreviousRun {
    let heartbeat = read_heartbeat_time(&files.heartbeat);
    let previous = if files.panic_log.exists() {
        PreviousRun::Panicked { heartbeat }
    } else if files.marker.exists() {
        PreviousRun::Clean { heartbeat }
    } else if files.log.exists() || files.heartbeat.exists() {
        PreviousRun::Killed { heartbeat }
    } else {
        PreviousRun::None
    };
    // Renaming over the older previous file replaces it: one generation only.
    // A failed rename leaves the old file in place, which is the safe side.
    if files.log.exists() {
        let _ = std::fs::rename(&files.log, &files.previous_log);
    }
    if files.panic_log.exists() {
        let _ = std::fs::rename(&files.panic_log, &files.previous_panic_log);
    }
    let _ = std::fs::remove_file(&files.marker);
    previous
}

fn read_heartbeat_time(path: &Path) -> Option<String> {
    let text = std::fs::read_to_string(path).ok()?;
    text.lines()
        .find_map(|line| line.strip_prefix("time="))
        .map(str::to_owned)
}

/// The first line of the new log.
pub fn heading(run_id: &str, started: &str) -> String {
    format!("DEBUG BUILD run {run_id} started {started}")
}

/// Rewrites the heartbeat file.
pub fn write_heartbeat(files: &RunFiles, now: &str, run_id: &str, state: &State) {
    let text = format!(
        "time={now}\nrun_id={run_id}\nwindow_shown={}\npower={}\n",
        state.window_shown,
        if state.asleep { "asleep" } else { "awake" },
    );
    // Written beside and renamed over, so a kill mid-write cannot leave half
    // a heartbeat behind.
    let temporary = files.heartbeat.with_extension("tmp");
    if std::fs::write(&temporary, text).is_ok() {
        let _ = std::fs::rename(&temporary, &files.heartbeat);
    }
}

/// Writes the clean-exit marker. Called only on a normal exit.
pub fn mark_clean_exit(files: &RunFiles, now: &str) {
    let _ = std::fs::write(&files.marker, format!("time={now}\n"));
}

// The runtime half: wiring that needs a live process (threads, signals, the
// macOS hooks that call it). The decisions above are what the tests cover.

use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

static RUN: OnceLock<(RunFiles, String)> = OnceLock::new();
static WINDOW_SHOWN: AtomicBool = AtomicBool::new(true);
static ASLEEP: AtomicBool = AtomicBool::new(false);

fn now() -> String {
    jiff::Timestamp::now().to_string()
}

/// Called once at startup, before the logger opens `solmu.log`: classifies
/// the previous run and moves its files aside. The logger would also rotate
/// `solmu.log`, but only after this has looked at it.
pub fn begin(state_dir: &Path) -> PreviousRun {
    let files = RunFiles::in_dir(state_dir);
    let previous = start(&files);
    let run_id = format!(
        "{}-{}",
        std::process::id(),
        jiff::Timestamp::now().as_millisecond()
    );
    let _ = RUN.set((files, run_id));
    previous
}

/// Logs the run's heading and the previous run's verdict. Called right after
/// the logger starts, so these come right after the logger's own "Starting"
/// line.
pub fn announce(previous: &PreviousRun) {
    if let Some((_, run_id)) = RUN.get() {
        log::info!("{}", heading(run_id, &now()));
        log::info!("{}", previous.describe());
    }
}

/// Logs a debug-build event; the logger adds the timestamp.
pub fn event(what: &str) {
    log::info!("debug-build: {what}");
}

/// Whether a Solmu window is shown (for the heartbeat).
pub fn set_window_shown(shown: bool) {
    WINDOW_SHOWN.store(shown, Ordering::Relaxed);
}

/// Whether the machine is between its sleep and wake notifications.
pub fn set_asleep(asleep: bool) {
    ASLEEP.store(asleep, Ordering::Relaxed);
}

fn write_now() {
    if let Some((files, run_id)) = RUN.get() {
        let state = State {
            window_shown: WINDOW_SHOWN.load(Ordering::Relaxed),
            asleep: ASLEEP.load(Ordering::Relaxed),
        };
        write_heartbeat(files, &now(), run_id, &state);
    }
}

/// Writes the heartbeat now and every 5 seconds from a background thread.
pub fn start_heartbeat() {
    write_now();
    let _ = std::thread::Builder::new()
        .name("debug-heartbeat".into())
        .spawn(|| {
            loop {
                std::thread::sleep(Duration::from_secs(5));
                write_now();
            }
        });
}

/// Records a normal exit. Never called on a panic or an error exit.
pub fn clean_exit() {
    if let Some((files, _)) = RUN.get() {
        mark_clean_exit(files, &now());
        event("clean exit marker written");
    }
}

/// Logs SIGTERM, SIGHUP, SIGINT and SIGPIPE when they arrive. The first
/// three then get their default action back and are re-raised, so the
/// process ends as it would have. SIGPIPE stays ignored, as Rust leaves it.
#[cfg(unix)]
pub fn install_signal_handlers() {
    use std::os::fd::IntoRawFd;
    let Some((files, _)) = RUN.get() else {
        return;
    };
    // The handler may only call async-signal-safe functions, so it writes to
    // its own descriptor on the log file, opened in append mode.
    if let Ok(file) = std::fs::OpenOptions::new().append(true).open(&files.log) {
        SIGNAL_FD.store(file.into_raw_fd(), Ordering::Relaxed);
    }
    for signal in [libc::SIGTERM, libc::SIGHUP, libc::SIGINT, libc::SIGPIPE] {
        let handler: extern "C" fn(libc::c_int) = on_signal;
        // SAFETY: `on_signal` only calls async-signal-safe functions.
        unsafe {
            libc::signal(signal, handler as libc::sighandler_t);
        }
    }
}

#[cfg(not(unix))]
pub fn install_signal_handlers() {}

#[cfg(unix)]
static SIGNAL_FD: std::sync::atomic::AtomicI32 = std::sync::atomic::AtomicI32::new(-1);

/// Appends `value` in decimal to `line` at `length`, without allocating.
#[cfg(unix)]
fn put_number(line: &mut [u8], length: &mut usize, value: u64) {
    let mut digits = [0u8; 20];
    let mut count = 0;
    let mut rest = value;
    loop {
        digits[count] = b'0' + (rest % 10) as u8;
        count += 1;
        rest /= 10;
        if rest == 0 {
            break;
        }
    }
    while count > 0 && *length < line.len() {
        count -= 1;
        line[*length] = digits[count];
        *length += 1;
    }
}

#[cfg(unix)]
fn put_text(line: &mut [u8], length: &mut usize, text: &[u8]) {
    for &byte in text {
        if *length < line.len() {
            line[*length] = byte;
            *length += 1;
        }
    }
}

#[cfg(unix)]
extern "C" fn on_signal(signal: libc::c_int) {
    let mut line = [0u8; 112];
    let mut length = 0;
    put_text(&mut line, &mut length, b"debug-build: signal ");
    put_number(&mut line, &mut length, signal.unsigned_abs().into());
    let name: &[u8] = match signal {
        libc::SIGTERM => b" (SIGTERM)",
        libc::SIGHUP => b" (SIGHUP)",
        libc::SIGINT => b" (SIGINT)",
        libc::SIGPIPE => b" (SIGPIPE)",
        _ => b" (other)",
    };
    put_text(&mut line, &mut length, name);
    put_text(&mut line, &mut length, b" received at unix time ");
    // SAFETY: `time`, `write`, `signal` and `raise` are async-signal-safe,
    // and `line` is stack memory.
    unsafe {
        let seconds = libc::time(std::ptr::null_mut());
        put_number(&mut line, &mut length, seconds.unsigned_abs());
        put_text(&mut line, &mut length, b"\n");
        let fd = SIGNAL_FD.load(Ordering::Relaxed);
        if fd >= 0 {
            libc::write(fd, line.as_ptr().cast(), length);
        }
        if signal != libc::SIGPIPE {
            libc::signal(signal, libc::SIG_DFL);
            libc::raise(signal);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn files() -> (tempfile::TempDir, RunFiles) {
        let dir = tempfile::tempdir().unwrap();
        let files = RunFiles::in_dir(dir.path());
        (dir, files)
    }

    fn read(path: &Path) -> String {
        std::fs::read_to_string(path).unwrap_or_else(|_| "<missing>".to_owned())
    }

    fn names(dir: &Path) -> Vec<String> {
        let mut names: Vec<String> = std::fs::read_dir(dir)
            .unwrap()
            .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        names
    }

    #[test]
    fn the_log_of_the_run_that_just_ended_becomes_the_previous_log() {
        let (_dir, files) = files();
        std::fs::write(&files.log, "run A\n").unwrap();
        start(&files);
        assert_eq!(read(&files.previous_log), "run A\n");
        assert!(!files.log.exists());
    }

    #[test]
    fn a_second_start_replaces_the_previous_log_so_only_one_is_kept() {
        let (dir, files) = files();
        std::fs::write(&files.log, "run A\n").unwrap();
        start(&files);
        std::fs::write(&files.log, "run B\n").unwrap();
        start(&files);
        assert_eq!(read(&files.previous_log), "run B\n");
        assert_eq!(names(dir.path()), vec!["solmu.previous.log"]);
    }

    #[test]
    fn the_panic_log_is_kept_as_previous_instead_of_being_appended_to() {
        let (dir, files) = files();
        std::fs::write(&files.previous_panic_log, "older panic\n").unwrap();
        std::fs::write(&files.panic_log, "panic of run A\n").unwrap();
        start(&files);
        assert_eq!(read(&files.previous_panic_log), "panic of run A\n");
        assert!(!files.panic_log.exists());
        assert_eq!(names(dir.path()), vec!["panic.previous.log"]);
    }

    #[test]
    fn an_empty_folder_means_there_was_no_previous_run() {
        let (_dir, files) = files();
        assert_eq!(start(&files), PreviousRun::None);
    }

    #[test]
    fn a_marker_means_the_previous_run_exited_cleanly_and_carries_its_last_heartbeat() {
        let (_dir, files) = files();
        std::fs::write(&files.log, "run A\n").unwrap();
        write_heartbeat(&files, "2026-12-05T01:00:00Z", "run-a", &State::default());
        mark_clean_exit(&files, "2026-12-05T01:00:03Z");
        assert_eq!(
            start(&files),
            PreviousRun::Clean {
                heartbeat: Some("2026-12-05T01:00:00Z".to_owned())
            }
        );
    }

    #[test]
    fn a_panic_log_means_the_previous_run_panicked() {
        let (_dir, files) = files();
        std::fs::write(&files.log, "run A\n").unwrap();
        std::fs::write(&files.panic_log, "boom\n").unwrap();
        write_heartbeat(&files, "2026-12-05T01:00:00Z", "run-a", &State::default());
        assert_eq!(
            start(&files),
            PreviousRun::Panicked {
                heartbeat: Some("2026-12-05T01:00:00Z".to_owned())
            }
        );
    }

    #[test]
    fn neither_marker_nor_panic_log_means_killed_or_crashed() {
        let (_dir, files) = files();
        std::fs::write(&files.log, "run A\n").unwrap();
        write_heartbeat(&files, "2026-12-05T01:00:07Z", "run-a", &State::default());
        assert_eq!(
            start(&files),
            PreviousRun::Killed {
                heartbeat: Some("2026-12-05T01:00:07Z".to_owned())
            }
        );
    }

    #[test]
    fn a_marker_counts_for_one_start_only() {
        let (_dir, files) = files();
        std::fs::write(&files.log, "run A\n").unwrap();
        mark_clean_exit(&files, "2026-12-05T01:00:03Z");
        assert!(matches!(start(&files), PreviousRun::Clean { .. }));
        // The next run was killed: it never wrote a marker of its own.
        std::fs::write(&files.log, "run B\n").unwrap();
        assert!(matches!(start(&files), PreviousRun::Killed { .. }));
    }

    #[test]
    fn the_heartbeat_records_time_run_and_app_state() {
        let (_dir, files) = files();
        let state = State {
            window_shown: false,
            asleep: true,
        };
        write_heartbeat(&files, "2026-12-05T01:02:03Z", "run-x", &state);
        let text = read(&files.heartbeat);
        assert_eq!(text.lines().next(), Some("time=2026-12-05T01:02:03Z"));
        assert!(text.contains("run_id=run-x"));
        assert!(text.contains("window_shown=false"));
        assert!(text.contains("power=asleep"));
    }

    #[test]
    fn the_first_log_line_names_run_start_and_debug_build() {
        let line = heading("run-x", "2026-12-05T01:02:03Z");
        assert!(line.contains("run-x"), "{line}");
        assert!(line.contains("2026-12-05T01:02:03Z"), "{line}");
        assert!(line.contains("DEBUG BUILD"), "{line}");
        assert!(!line.contains('\n'));
    }

    #[test]
    fn the_description_says_plainly_what_happened_to_the_previous_run() {
        let hb = Some("2026-12-05T01:00:07Z".to_owned());
        let clean = PreviousRun::Clean {
            heartbeat: hb.clone(),
        }
        .describe();
        let panicked = PreviousRun::Panicked {
            heartbeat: hb.clone(),
        }
        .describe();
        let killed = PreviousRun::Killed { heartbeat: hb }.describe();
        assert!(clean.contains("exited cleanly"), "{clean}");
        assert!(panicked.contains("panicked"), "{panicked}");
        assert!(killed.contains("did not exit cleanly"), "{killed}");
        assert!(killed.contains("killed or crashed"), "{killed}");
        assert!(killed.contains("2026-12-05T01:00:07Z"), "{killed}");
        assert!(PreviousRun::None.describe().contains("no previous run"));
    }
}
