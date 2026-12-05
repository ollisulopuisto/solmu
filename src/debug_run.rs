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
        let _ = self;
        String::new()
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
    let _ = files;
    PreviousRun::None
}

/// The first line of the new log.
pub fn heading(run_id: &str, started: &str) -> String {
    let _ = (run_id, started);
    String::new()
}

/// Rewrites the heartbeat file.
pub fn write_heartbeat(files: &RunFiles, now: &str, run_id: &str, state: &State) {
    let _ = (files, now, run_id, state);
}

/// Writes the clean-exit marker. Called only on a normal exit.
pub fn mark_clean_exit(files: &RunFiles, now: &str) {
    let _ = (files, now);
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
