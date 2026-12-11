//! Local performance counters for developers.
//!
//! Off unless the `SOLMU_PERF` environment variable is set to something other
//! than `0`. When on, a short summary goes to stderr every ten seconds:
//! frame times, the time spent applying backend events, how long the
//! Beeper worker spends in each kind of command and timer-driven read
//! (`solmu-perf worker <kind>`), and how long each kind of command waited in
//! the worker's queue before the worker took it up, from the moment the UI
//! sent it (`solmu-perf worker-wait <kind>`). A long wait with a short
//! handler time means the command sat behind slower work.
//! Nothing leaves the machine, and only counts, variant names and durations
//! are recorded, never message text, chat names or payloads.

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

/// Upper bounds, in milliseconds, of the histogram buckets. The last bucket
/// holds everything slower.
pub const BUCKETS_MS: [u64; 5] = [8, 16, 33, 100, u64::MAX];

/// How often the summary is written while the counters are on.
const FLUSH_EVERY: Duration = Duration::from_secs(10);

/// A fixed-bucket duration histogram.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Histogram {
    counts: [u64; 5],
    sum_micros: u64,
    max_micros: u64,
}

impl Histogram {
    pub fn record(&mut self, elapsed: Duration) {
        let micros = u64::try_from(elapsed.as_micros()).unwrap_or(u64::MAX);
        let bucket = BUCKETS_MS
            .iter()
            .position(|limit| micros <= limit.saturating_mul(1000))
            .unwrap_or(BUCKETS_MS.len() - 1);
        self.counts[bucket] += 1;
        self.sum_micros = self.sum_micros.saturating_add(micros);
        self.max_micros = self.max_micros.max(micros);
    }

    pub fn count(&self) -> u64 {
        self.counts.iter().sum()
    }

    pub fn max(&self) -> Duration {
        Duration::from_micros(self.max_micros)
    }

    /// Samples slower than one 60 Hz frame (16 ms).
    pub fn slow(&self) -> u64 {
        self.counts[2..].iter().sum()
    }

    /// The mean, in whole milliseconds.
    pub fn mean(&self) -> Duration {
        match self.count() {
            0 => Duration::ZERO,
            n => Duration::from_millis(self.sum_micros / n / 1000),
        }
    }
}

/// Everything one summary reports.
#[derive(Debug, Default)]
pub struct Stats {
    frames: Histogram,
    events: Histogram,
    events_applied: u64,
    handlers: BTreeMap<String, Histogram>,
    waits: BTreeMap<String, Histogram>,
}

impl Stats {
    pub fn frame(&mut self, elapsed: Duration) {
        self.frames.record(elapsed);
    }

    pub fn events(&mut self, elapsed: Duration, applied: usize) {
        self.events.record(elapsed);
        self.events_applied += applied as u64;
    }

    /// How long a command of this kind waited in the worker's queue.
    pub fn wait(&mut self, kind: &str, elapsed: Duration) {
        self.waits
            .entry(kind.to_owned())
            .or_default()
            .record(elapsed);
    }

    pub fn handler(&mut self, kind: &str, elapsed: Duration) {
        self.handlers
            .entry(kind.to_owned())
            .or_default()
            .record(elapsed);
    }

    /// One line per section, then forgets what it counted.
    pub fn take_summary(&mut self) -> String {
        let stats = std::mem::take(self);
        let mut out = String::new();
        let _ = writeln!(
            out,
            "solmu-perf frames={} slow={} max={}ms mean={}ms",
            stats.frames.count(),
            stats.frames.slow(),
            stats.frames.max().as_millis(),
            stats.frames.mean().as_millis(),
        );
        let _ = writeln!(
            out,
            "solmu-perf events_applied={} batches={} max={}ms mean={}ms",
            stats.events_applied,
            stats.events.count(),
            stats.events.max().as_millis(),
            stats.events.mean().as_millis(),
        );
        for (kind, h) in &stats.handlers {
            let _ = writeln!(
                out,
                "solmu-perf worker {kind} n={} slow={} max={}ms mean={}ms",
                h.count(),
                h.slow(),
                h.max().as_millis(),
                h.mean().as_millis(),
            );
        }
        for (kind, h) in &stats.waits {
            let _ = writeln!(
                out,
                "solmu-perf worker-wait {kind} n={} slow={} max={}ms mean={}ms",
                h.count(),
                h.slow(),
                h.max().as_millis(),
                h.mean().as_millis(),
            );
        }
        out
    }
}

/// Whether the environment value turns the counters on.
pub fn enabled_from(value: Option<&str>) -> bool {
    matches!(value, Some(v) if !v.is_empty() && v != "0")
}

/// A sink that keeps only the first few dozen characters.
struct Prefix(String);

impl std::fmt::Write for Prefix {
    fn write_str(&mut self, s: &str) -> std::fmt::Result {
        const KEEP: usize = 48;
        let room = KEEP.saturating_sub(self.0.chars().count());
        if room == 0 {
            // Stops the formatter, so a large payload is never rendered.
            return Err(std::fmt::Error);
        }
        self.0.extend(s.chars().take(room));
        Ok(())
    }
}

/// The leading identifier of a value's `Debug` output, which for an enum
/// variant is its name. Formatting stops after a few dozen characters, so a
/// large payload is never rendered and its content never reaches a log.
pub fn kind_of(value: &dyn std::fmt::Debug) -> String {
    let mut prefix = Prefix(String::new());
    let _ = write!(prefix, "{value:?}");
    prefix
        .0
        .chars()
        .take_while(|c| c.is_alphanumeric() || *c == '_')
        .collect()
}

/// Whether the counters are on for this process.
pub fn enabled() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| enabled_from(std::env::var("SOLMU_PERF").ok().as_deref()))
}

fn stats() -> &'static Mutex<Stats> {
    static STATS: OnceLock<Mutex<Stats>> = OnceLock::new();
    STATS.get_or_init(Default::default)
}

fn with_stats(record: impl FnOnce(&mut Stats)) {
    if enabled() {
        record(&mut stats().lock().unwrap_or_else(|p| p.into_inner()));
    }
}

/// When each command still in a worker's queue was sent, oldest first.
///
/// The UI thread stamps a command as it sends it and the worker takes the
/// oldest stamp as it takes the command up. A queue has one sender and one
/// receiver and keeps its order, so each stamp meets its own command. Only
/// made while the counters are on.
#[derive(Debug, Default)]
pub struct QueueClock {
    sent: Mutex<std::collections::VecDeque<Instant>>,
}

impl QueueClock {
    /// A clock when the counters are on, else `None`.
    pub fn if_enabled() -> Option<std::sync::Arc<Self>> {
        enabled().then(Default::default)
    }

    fn queue(&self) -> std::sync::MutexGuard<'_, std::collections::VecDeque<Instant>> {
        self.sent.lock().unwrap_or_else(|p| p.into_inner())
    }

    /// A command joined the queue at `at`.
    pub fn sent_at(&self, at: Instant) {
        self.queue().push_back(at);
    }

    /// The worker took the oldest command up at `at`: how long it waited,
    /// or `None` when no command was stamped.
    pub fn started_at(&self, at: Instant) -> Option<Duration> {
        let sent = self.queue().pop_front()?;
        Some(at.saturating_duration_since(sent))
    }
}

/// Records how long `command` waited in the queue `clock` stamps, now that
/// the worker takes it up. Nothing without a clock.
pub fn started(clock: Option<&QueueClock>, command: &dyn std::fmt::Debug) {
    if let Some(waited) = clock.and_then(|clock| clock.started_at(Instant::now())) {
        let kind = kind_of(command);
        with_stats(|s| s.wait(&kind, waited));
    }
}

/// Times a worker command or timer-driven read until it is dropped.
pub struct Span {
    kind: String,
    started: Instant,
}

impl Drop for Span {
    fn drop(&mut self) {
        let elapsed = self.started.elapsed();
        with_stats(|s| s.handler(&self.kind, elapsed));
    }
}

/// A span named after the command's variant, or `None` when the counters are off.
pub fn command(command: &dyn std::fmt::Debug) -> Option<Span> {
    enabled().then(|| Span {
        kind: kind_of(command),
        started: Instant::now(),
    })
}

/// A span with a fixed name, or `None` when the counters are off.
pub fn timer(name: &'static str) -> Option<Span> {
    enabled().then(|| Span {
        kind: name.to_owned(),
        started: Instant::now(),
    })
}

/// Times one UI frame until it is dropped.
pub struct FrameSpan(Instant);

impl Drop for FrameSpan {
    fn drop(&mut self) {
        let elapsed = self.0.elapsed();
        with_stats(|s| s.frame(elapsed));
    }
}

/// A frame span, or `None` when the counters are off.
pub fn frame() -> Option<FrameSpan> {
    enabled().then(|| FrameSpan(Instant::now()))
}

/// Records one pass over the backend events.
pub fn events(elapsed: Duration, applied: usize) {
    with_stats(|s| s.events(elapsed, applied));
}

/// Writes the summary to stderr when ten seconds have passed since the last one.
pub fn flush_if_due() {
    if !enabled() {
        return;
    }
    static LAST: OnceLock<Mutex<Instant>> = OnceLock::new();
    let mut last = LAST
        .get_or_init(|| Mutex::new(Instant::now()))
        .lock()
        .unwrap_or_else(|p| p.into_inner());
    if last.elapsed() < FLUSH_EVERY {
        return;
    }
    *last = Instant::now();
    drop(last);
    let summary = stats()
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .take_summary();
    eprint!("{summary}");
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
    fn the_summary_lists_how_long_each_command_kind_waited_in_the_queue() {
        let mut stats = Stats::default();
        stats.wait("LoadChat", ms(300));
        stats.wait("LoadChat", ms(100));
        stats.wait("MarkRead", ms(2));
        stats.handler("LoadChat", ms(40));
        let text = stats.take_summary();
        assert!(
            text.contains("solmu-perf worker-wait LoadChat n=2 slow=2 max=300ms mean=200ms"),
            "{text}"
        );
        assert!(
            text.contains("solmu-perf worker-wait MarkRead n=1 slow=0 max=2ms mean=2ms"),
            "{text}"
        );
        // Handler time stays its own line: waiting is not working.
        assert!(
            text.contains("solmu-perf worker LoadChat n=1 slow=1 max=40ms mean=40ms"),
            "{text}"
        );
        assert!(
            !stats.take_summary().contains("worker-wait"),
            "summary must reset"
        );
    }

    #[test]
    fn the_queue_clock_pairs_each_started_command_with_when_it_was_sent() {
        let clock = QueueClock::default();
        let sent = Instant::now();
        clock.sent_at(sent);
        clock.sent_at(sent + ms(50));
        // First in, first out: the worker takes commands in the order sent.
        assert_eq!(clock.started_at(sent + ms(200)), Some(ms(200)));
        assert_eq!(clock.started_at(sent + ms(210)), Some(ms(160)));
        assert_eq!(
            clock.started_at(sent + ms(300)),
            None,
            "a command nobody stamped has no wait"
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
        assert!(text.len() >= 1_000_000, "the payload must be large");
        let kind = kind_of(&sample);
        assert_eq!(kind, "SendText");
        assert!(!kind.contains("private"));
    }
}
