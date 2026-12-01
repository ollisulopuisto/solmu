//! Local performance counters for developers.
//!
//! Off unless the `SOLMU_PERF` environment variable is set to something other
//! than `0`. When on, a one-line summary goes to stderr every ten seconds:
//! frame times, the time spent applying backend events, and how long the
//! Beeper worker spends in each kind of command and timer-driven read.
//! Nothing leaves the machine, and only counts, variant names and durations
//! are recorded, never message text, chat names or payloads.

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::time::Duration;

/// Upper bounds, in milliseconds, of the histogram buckets. The last bucket
/// holds everything slower.
pub const BUCKETS_MS: [u64; 5] = [8, 16, 33, 100, u64::MAX];

/// A fixed-bucket duration histogram.
#[allow(dead_code)] // skeleton; removed in the implementation commit
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Histogram {
    counts: [u64; 5],
    sum_micros: u64,
    max_micros: u64,
}

impl Histogram {
    pub fn record(&mut self, _elapsed: Duration) {}

    pub fn count(&self) -> u64 {
        0
    }

    pub fn max(&self) -> Duration {
        Duration::ZERO
    }

    /// Samples slower than one 60 Hz frame (16 ms).
    pub fn slow(&self) -> u64 {
        0
    }

    pub fn mean(&self) -> Duration {
        Duration::ZERO
    }
}

/// Everything one summary line reports.
#[allow(dead_code)] // skeleton; removed in the implementation commit
#[derive(Debug, Default)]
pub struct Stats {
    frames: Histogram,
    events: Histogram,
    events_applied: u64,
    handlers: BTreeMap<String, Histogram>,
}

impl Stats {
    pub fn frame(&mut self, _elapsed: Duration) {}

    pub fn events(&mut self, _elapsed: Duration, _applied: usize) {}

    pub fn handler(&mut self, _kind: &str, _elapsed: Duration) {}

    /// One line per section, then forgets what it counted.
    pub fn take_summary(&mut self) -> String {
        let mut out = String::new();
        let _ = write!(out, "");
        out
    }
}

/// Whether the environment value turns the counters on.
pub fn enabled_from(_value: Option<&str>) -> bool {
    false
}

/// The leading identifier of a value's `Debug` output, which for an enum
/// variant is its name. Formatting stops after a few dozen characters, so a
/// large payload is never rendered and its content never reaches a log.
pub fn kind_of(_value: &dyn std::fmt::Debug) -> String {
    String::new()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ms(n: u64) -> Duration {
        Duration::from_millis(n)
    }

    #[test]
    fn a_histogram_counts_samples_and_keeps_the_slowest() {
        let mut h = Histogram::default();
        for n in [1, 5, 12, 20, 50, 400] {
            h.record(ms(n));
        }
        assert_eq!(h.count(), 6);
        assert_eq!(h.max(), ms(400));
        assert_eq!(h.mean(), ms(81));
    }

    #[test]
    fn only_samples_slower_than_a_frame_are_slow() {
        let mut h = Histogram::default();
        for n in [2, 16, 17, 40, 900] {
            h.record(ms(n));
        }
        assert_eq!(h.slow(), 3, "16 ms still fits a 60 Hz frame");
    }

    #[test]
    fn the_summary_lists_frames_events_and_each_handler_then_resets() {
        let mut stats = Stats::default();
        stats.frame(ms(30));
        stats.frame(ms(4));
        stats.events(ms(9), 120);
        stats.handler("SendText", ms(250));
        stats.handler("SendText", ms(10));
        stats.handler("LoadChat", ms(40));
        let text = stats.take_summary();
        assert!(text.contains("frames=2"), "{text}");
        assert!(text.contains("slow=1"), "{text}");
        assert!(text.contains("events_applied=120"), "{text}");
        assert!(text.contains("SendText n=2"), "{text}");
        assert!(text.contains("LoadChat n=1"), "{text}");
        assert!(text.contains("max=250ms"), "{text}");
        assert!(
            stats.take_summary().contains("frames=0"),
            "summary must reset"
        );
    }

    #[test]
    fn only_a_non_zero_environment_value_turns_the_counters_on() {
        assert!(!enabled_from(None));
        assert!(!enabled_from(Some("")));
        assert!(!enabled_from(Some("0")));
        assert!(enabled_from(Some("1")));
        assert!(enabled_from(Some("yes")));
    }

    #[test]
    fn a_kind_is_the_variant_name_and_never_the_payload() {
        #[derive(Debug)]
        enum Sample {
            SendText { text: String },
            Shutdown,
        }
        assert_eq!(kind_of(&Sample::Shutdown), "Shutdown");
        let sample = Sample::SendText {
            text: "private message text".repeat(50_000),
        };
        let Sample::SendText { text } = &sample else {
            unreachable!("built as SendText above")
        };
        assert!(text.len() > 1_000_000, "the payload must be large");
        let kind = kind_of(&sample);
        assert_eq!(kind, "SendText");
        assert!(!kind.contains("private"));
    }
}
