//! What a run leaves in the state folder for the next one to read (#641).
//!
//! `solmu.log` holds one run. At startup, before the logger opens it, the
//! last run's log is moved to `solmu.previous.log`, and an existing
//! `panic.log` to `panic.previous.log`: one generation of each, a newer one
//! replacing an older one. So relaunching after Solmu died keeps the log of
//! the run that died (#640).
//!
//! The first line of every log is the logger's start line, which carries the
//! start time and the version. `main` logs [`CLEAN_EXIT`] as its last line on
//! a normal exit. The next start looks for it in the previous log and logs one
//! line saying how the previous run ended: cleanly, after an error, or not at
//! all (killed, crashed or panicked).
//!
//! All of this happens once, at startup and at exit: nothing here wakes the
//! app or writes while it is idle.

use std::path::{Path, PathBuf};

/// The line `main` logs last when the event loop ended normally. Its
/// presence in the previous log is what makes that run a clean exit.
pub const CLEAN_EXIT: &str = "exit: the event loop ended normally";

/// The start of the line `main` logs last when the event loop ended with an
/// error; the error follows.
pub const ERROR_EXIT: &str = "exit: the event loop ended with an error";

/// Where `path`'s previous generation is kept: `solmu.log` becomes
/// `solmu.previous.log`, `panic.log` becomes `panic.previous.log`. The same
/// name the logger uses, so the two never disagree.
pub fn previous(path: &Path) -> PathBuf {
    fastframe_log::previous_log(path)
}

/// Moves `path` to [`previous`], replacing an older previous file. Returns
/// whether there was a file to move.
///
/// # Errors
///
/// When the file is there but cannot be moved.
pub fn rotate(path: &Path) -> std::io::Result<bool> {
    let _ = path;
    Ok(false)
}

/// How a run ended, as its log says.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Ending {
    /// No log of the previous run was found: a first run, or its log could
    /// not be kept.
    Unknown,
    /// The log ends with [`CLEAN_EXIT`].
    Clean,
    /// The event loop ended with an error, and Solmu exited by itself.
    Error,
    /// Neither exit line: the process was killed, crashed or panicked.
    NotClean,
}

/// How the run that wrote `log` ended.
pub fn ending(log: &str) -> Ending {
    let _ = log;
    Ending::Unknown
}

/// Which run a log is: its start time and version, from its first line.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RunName {
    /// When the run started, as the logger wrote it.
    pub started: String,
    /// The version that ran.
    pub version: String,
}

/// The run named by `log`'s first line, the logger's start line.
pub fn run_name(log: &str) -> Option<RunName> {
    let _ = log;
    None
}

/// What the start found out about the previous run.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Previous {
    /// How it ended.
    pub ending: Ending,
    /// Which run it was, when its log names it.
    pub name: Option<RunName>,
    /// Whether it left a panic log (now `panic.previous.log`).
    pub panicked: bool,
}

impl Previous {
    /// Whether the previous run ended by itself without an error. The verdict
    /// is logged as a warning otherwise.
    pub fn clean(&self) -> bool {
        false
    }

    /// The one line the new log says about the previous run.
    pub fn line(&self) -> String {
        String::new()
    }
}

/// The outcome of [`start`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Startup {
    /// How the previous run ended.
    pub previous: Previous,
    /// Files that could not be kept, to log once the logger is up.
    pub problems: Vec<String>,
}

/// Run once at startup, before the logger opens `log`: keeps the previous
/// run's `log` and `panic_log` as their [`previous`] files and reads how that
/// run ended.
pub fn start(log: &Path, panic_log: &Path) -> Startup {
    let _ = (log, panic_log);
    Startup {
        previous: Previous {
            ending: Ending::Unknown,
            name: None,
            panicked: false,
        },
        problems: Vec::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The logger's first line, as fastframe-log writes it.
    const START: &str = "[2026-12-07T21:04:05.123456Z INFO solmu] Starting solmu 26.12.1-manual.88 on macos (aarch64)";

    struct State {
        dir: tempfile::TempDir,
        log: PathBuf,
        panic: PathBuf,
    }

    fn state() -> State {
        let dir = tempfile::tempdir().unwrap();
        let log = dir.path().join("solmu.log");
        let panic = dir.path().join("panic.log");
        State { dir, log, panic }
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

    fn log_of(lines: &[&str]) -> String {
        let mut text = format!("{START}\n");
        for line in lines {
            text.push_str(&format!(
                "[2026-12-07T22:00:00.000000Z INFO solmu] {line}\n"
            ));
        }
        text
    }

    #[test]
    fn the_previous_files_are_named_after_the_logs() {
        let state = state();
        assert_eq!(
            previous(&state.log),
            state.dir.path().join("solmu.previous.log")
        );
        assert_eq!(
            previous(&state.panic),
            state.dir.path().join("panic.previous.log")
        );
    }

    #[test]
    fn a_start_keeps_exactly_the_previous_runs_log_and_replaces_an_older_one() {
        let state = state();
        std::fs::write(previous(&state.log), "run A, two starts ago\n").unwrap();
        std::fs::write(&state.log, "run B, the one that died\n").unwrap();
        start(&state.log, &state.panic);
        assert_eq!(read(&previous(&state.log)), "run B, the one that died\n");
        assert!(!state.log.exists(), "the new run's log starts afresh");
        assert_eq!(names(state.dir.path()), ["solmu.previous.log"]);

        // The next start replaces it again: one generation only.
        std::fs::write(&state.log, "run C\n").unwrap();
        start(&state.log, &state.panic);
        assert_eq!(read(&previous(&state.log)), "run C\n");
        assert_eq!(names(state.dir.path()), ["solmu.previous.log"]);
    }

    #[test]
    fn rotate_reports_whether_there_was_a_file() {
        let state = state();
        assert!(!rotate(&state.log).unwrap());
        std::fs::write(&state.log, "run A\n").unwrap();
        assert!(rotate(&state.log).unwrap());
        assert_eq!(read(&previous(&state.log)), "run A\n");
    }

    #[test]
    fn the_first_line_names_the_run_by_start_time_and_version() {
        let log = log_of(&[CLEAN_EXIT]);
        assert_eq!(
            run_name(&log),
            Some(RunName {
                started: "2026-12-07T21:04:05.123456Z".to_owned(),
                version: "26.12.1-manual.88".to_owned(),
            })
        );
        assert_eq!(run_name("[t INFO solmu] something else\n"), None);
        assert_eq!(run_name(""), None);

        let state = state();
        std::fs::write(&state.log, &log).unwrap();
        let line = start(&state.log, &state.panic).previous.line();
        assert!(line.contains("2026-12-07T21:04:05.123456Z"), "{line}");
        assert!(line.contains("26.12.1-manual.88"), "{line}");
        assert!(!line.contains('\n'), "{line}");
    }

    #[test]
    fn a_log_that_ends_with_the_clean_exit_line_was_a_clean_exit() {
        // A background thread may still log after main's last line.
        let log = log_of(&[
            "sleep: saving state and acknowledging the suspend",
            "exit: window closing, saving state",
            CLEAN_EXIT,
            "backend: connection closed",
        ]);
        assert_eq!(ending(&log), Ending::Clean);

        let state = state();
        std::fs::write(&state.log, &log).unwrap();
        let previous = start(&state.log, &state.panic).previous;
        assert_eq!(previous.ending, Ending::Clean);
        assert!(previous.clean());
        assert!(!previous.panicked);
        let line = previous.line();
        assert!(line.starts_with("previous run "), "{line}");
        assert!(line.contains("ended cleanly"), "{line}");
    }

    #[test]
    fn a_log_without_an_exit_line_was_not_a_clean_exit() {
        let log = log_of(&[
            "sleep: saving state and acknowledging the suspend",
            "wake: resumed from sleep",
        ]);
        assert_eq!(ending(&log), Ending::NotClean);
        // The words alone, inside another message, do not count.
        assert_eq!(
            ending(&log_of(&[&format!("quoted: {CLEAN_EXIT}")])),
            Ending::NotClean
        );

        let state = state();
        std::fs::write(&state.log, &log).unwrap();
        let previous = start(&state.log, &state.panic).previous;
        assert_eq!(previous.ending, Ending::NotClean);
        assert!(!previous.clean());
        let line = previous.line();
        assert!(line.contains("did not end cleanly"), "{line}");
        assert!(line.contains("killed or crashed"), "{line}");
        assert!(!line.contains("ended cleanly"), "{line}");
    }

    #[test]
    fn an_error_exit_is_neither_clean_nor_a_kill() {
        let log = log_of(&[&format!("{ERROR_EXIT}: the window could not be made")]);
        assert_eq!(ending(&log), Ending::Error);
        let state = state();
        std::fs::write(&state.log, &log).unwrap();
        let previous = start(&state.log, &state.panic).previous;
        assert!(!previous.clean());
        let line = previous.line();
        assert!(line.contains("error"), "{line}");
        assert!(!line.contains("killed"), "{line}");
    }

    #[test]
    fn a_first_run_says_there_is_no_previous_log() {
        let state = state();
        let previous = start(&state.log, &state.panic).previous;
        assert_eq!(previous.ending, Ending::Unknown);
        assert_eq!(previous.name, None);
        let line = previous.line();
        assert!(line.contains("no log"), "{line}");
    }

    #[test]
    fn the_panic_log_is_kept_not_lost() {
        let state = state();
        std::fs::write(previous(&state.panic), "panic of run A\n").unwrap();
        std::fs::write(&state.panic, "panic of run B\n").unwrap();
        std::fs::write(&state.log, log_of(&["backend: syncing"])).unwrap();
        let previous_run = start(&state.log, &state.panic).previous;
        assert_eq!(read(&previous(&state.panic)), "panic of run B\n");
        assert!(!state.panic.exists(), "the new run starts without a panic");
        assert!(previous_run.panicked);
        assert!(!previous_run.clean());
        let line = previous_run.line();
        assert!(line.contains("panicked"), "{line}");
        assert!(line.contains("panic.previous.log"), "{line}");
        assert!(!line.contains("killed"), "{line}");

        // A later run without a panic leaves the kept panic log alone.
        std::fs::write(&state.log, log_of(&[CLEAN_EXIT])).unwrap();
        let next = start(&state.log, &state.panic).previous;
        assert!(!next.panicked);
        assert_eq!(read(&previous(&state.panic)), "panic of run B\n");
    }
}
