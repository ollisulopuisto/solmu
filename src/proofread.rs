//! Finnish proofreading in the composer through an installed Punakynä.
//!
//! Solmu never bundles, installs or updates Punakynä; it uses the copy it
//! finds, in the order Postilaatikko's `internal/proofread/manager.go` looks
//! (see [`find`]). The first check starts `punakyna --serve --port 0
//! --token-stdin --exit-with-parent` on a background thread, hands it a
//! one-run token over stdin, reads its port from the first stdout line and
//! keeps stdin open: Punakynä exits when it closes, so it cannot outlive
//! Solmu even after a crash. The thread stops it after [`IDLE_STOP`] without
//! a check, when the setting is turned off, and when the app quits.
//!
//! Checks go to `POST http://127.0.0.1:N/check`; Punakynä listens on
//! loopback only, so the text never leaves the machine. Any failure (no
//! install, no ready line, an HTTP error, a malformed answer) turns checking
//! off for the rest of the session with one log line that names the failure,
//! never the text, and the composer works as before.
//!
//! Punakynä reports `start` and `end` as Python string indices: Unicode code
//! points, which are Rust `char`s and the composer's `CCursor` indices.

use std::ffi::OsString;
use std::io::{BufRead, BufReader, Read, Write};
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// How long typing must pause before the draft is checked.
pub const DEBOUNCE: Duration = Duration::from_millis(700);
/// How long Punakynä may take to print its ready line. It loads libvoikko
/// before it answers; a cold start of the app bundle takes a few seconds.
pub const READY_TIMEOUT: Duration = Duration::from_secs(10);
/// Punakynä stops after this long without a check, as in Postilaatikko.
pub const IDLE_STOP: Duration = Duration::from_secs(5 * 60);
/// How long one check may take.
const REQUEST_TIMEOUT: Duration = Duration::from_secs(20);
/// How long Punakynä gets to leave after its stdin closes before it is killed.
const STOP_GRACE: Duration = Duration::from_secs(2);
/// Drafts longer than this are not checked. A WhatsApp message holds at most
/// 65 536 characters; Punakynä itself refuses more than 200 000.
pub const MAX_CHARS: usize = 65_536;
/// The largest answer read from Punakynä.
const MAX_RESPONSE: u64 = 4 << 20;

/// The command's file name.
const COMMAND: &str = if cfg!(windows) {
    "punakyna.exe"
} else {
    "punakyna"
};
/// The app bundle's name.
const APP_NAME: &str = "Punakynä.app";

/// How serious a suggestion is; it picks the underline's colour.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Severity {
    Error,
    Warning,
    Style,
    Info,
}

impl Severity {
    fn parse(value: &str) -> Self {
        match value {
            "error" => Self::Error,
            "warning" => Self::Warning,
            "style" => Self::Style,
            _ => Self::Info,
        }
    }
}

/// What kind of problem a suggestion is about.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Category {
    Spelling,
    Grammar,
    Style,
    Other,
}

impl Category {
    fn parse(value: &str) -> Self {
        match value {
            "spelling" => Self::Spelling,
            "grammar" => Self::Grammar,
            "style" => Self::Style,
            _ => Self::Other,
        }
    }
}

/// One Punakynä finding. `start` and `end` are Unicode code point offsets
/// into the checked text.
#[derive(Clone, Debug, PartialEq)]
pub struct Suggestion {
    pub rule: String,
    pub category: Category,
    pub severity: Severity,
    pub start: usize,
    pub end: usize,
    pub message: String,
    pub replacements: Vec<String>,
}

/// Why checking stopped for the session. None of these carry message text.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Failure {
    /// No `punakyna` command was found.
    NotInstalled,
    /// The command could not be started.
    Start(std::io::ErrorKind),
    /// Punakynä closed its output, or its first line was not the ready line.
    NoReadyLine,
    /// Punakynä printed nothing within [`READY_TIMEOUT`].
    ReadyTimeout,
    /// The request did not get an answer.
    Request(&'static str),
    /// Punakynä answered with an HTTP error.
    Status(u16),
    /// The answer was not the JSON Punakynä documents.
    BadResponse,
}

impl std::fmt::Display for Failure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NotInstalled => write!(f, "punakyna is not installed"),
            Self::Start(kind) => write!(f, "punakyna did not start: {kind}"),
            Self::NoReadyLine => write!(f, "punakyna printed no ready line"),
            Self::ReadyTimeout => write!(f, "punakyna was not ready in time"),
            Self::Request(what) => write!(f, "punakyna check failed: {what}"),
            Self::Status(status) => write!(f, "punakyna check failed: HTTP {status}"),
            Self::BadResponse => write!(f, "punakyna check failed: malformed answer"),
        }
    }
}

// ---------------------------------------------------------------------------
// Offsets

/// The composer's `char` range for a suggestion's code point offsets, or
/// `None` when the range is empty or runs past the text.
pub fn char_range(text: &str, start: usize, end: usize) -> Option<Range<usize>> {
    (start < end && end <= text.chars().count()).then_some(start..end)
}

/// The byte range for a suggestion's code point offsets.
pub fn byte_range(text: &str, start: usize, end: usize) -> Option<Range<usize>> {
    let range = char_range(text, start, end)?;
    let byte = |at: usize| {
        text.char_indices()
            .nth(at)
            .map_or(text.len(), |(byte, _)| byte)
    };
    Some(byte(range.start)..byte(range.end))
}

/// Replaces exactly the suggestion's range with `replacement`; returns the
/// `char` index just after it, where the cursor goes. `None`, and no change,
/// when the range does not fit the text.
pub fn apply(text: &mut String, suggestion: &Suggestion, replacement: &str) -> Option<usize> {
    let bytes = byte_range(text, suggestion.start, suggestion.end)?;
    text.replace_range(bytes, replacement);
    Some(suggestion.start + replacement.chars().count())
}

// ---------------------------------------------------------------------------
// Wire format

/// The port in Punakynä's ready line, `{"punakyna": "ready", "port": N}`.
pub fn parse_ready(line: &str) -> Option<u16> {
    let value: serde_json::Value = serde_json::from_str(line.trim()).ok()?;
    if value.get("punakyna")?.as_str()? != "ready" {
        return None;
    }
    let port = u16::try_from(value.get("port")?.as_u64()?).ok()?;
    (port > 0).then_some(port)
}

/// The suggestions in an answer from `POST /check`.
pub fn parse_suggestions(body: &[u8]) -> Result<Vec<Suggestion>, Failure> {
    #[derive(serde::Deserialize)]
    struct Body {
        suggestions: Vec<Raw>,
    }
    #[derive(serde::Deserialize)]
    struct Raw {
        #[serde(default)]
        rule: String,
        #[serde(default)]
        category: String,
        #[serde(default)]
        severity: String,
        start: usize,
        end: usize,
        #[serde(default)]
        message: String,
        #[serde(default)]
        replacements: Vec<String>,
    }
    let body: Body = serde_json::from_slice(body).map_err(|_| Failure::BadResponse)?;
    Ok(body
        .suggestions
        .into_iter()
        .map(|raw| Suggestion {
            rule: raw.rule,
            category: Category::parse(&raw.category),
            severity: Severity::parse(&raw.severity),
            start: raw.start,
            end: raw.end,
            message: raw.message,
            replacements: raw.replacements,
        })
        .collect())
}

/// Reads the ready line from Punakynä's stdout on its own thread, waiting at
/// most `timeout`. The thread then drains the rest of the output, so a
/// chatty Punakynä never blocks on a full pipe.
pub(crate) fn read_ready(
    stdout: impl Read + Send + 'static,
    timeout: Duration,
) -> Result<u16, Failure> {
    let (tx, rx) = mpsc::channel();
    std::thread::Builder::new()
        .name("punakyna-stdout".into())
        .spawn(move || {
            let mut reader = BufReader::new(stdout);
            let mut line = String::new();
            let port = match reader.read_line(&mut line) {
                Ok(read) if read > 0 => parse_ready(&line),
                _ => None,
            };
            let _ = tx.send(port);
            if port.is_some() {
                let _ = std::io::copy(&mut reader, &mut std::io::sink());
            }
        })
        .map_err(|error| Failure::Start(error.kind()))?;
    match rx.recv_timeout(timeout) {
        Ok(Some(port)) => Ok(port),
        Ok(None) | Err(RecvTimeoutError::Disconnected) => Err(Failure::NoReadyLine),
        Err(RecvTimeoutError::Timeout) => Err(Failure::ReadyTimeout),
    }
}

/// Sends one check to Punakynä on `port`.
pub(crate) fn post(
    client: &reqwest::blocking::Client,
    port: u16,
    token: &str,
    text: &str,
) -> Result<Vec<Suggestion>, Failure> {
    let body = serde_json::to_vec(&serde_json::json!({ "text": text }))
        .map_err(|_| Failure::Request("encoding"))?;
    let response = client
        .post(format!("http://127.0.0.1:{port}/check"))
        .header(reqwest::header::AUTHORIZATION, format!("Bearer {token}"))
        .header(reqwest::header::CONTENT_TYPE, "application/json")
        .body(body)
        .send()
        .map_err(|error| {
            Failure::Request(if error.is_timeout() {
                "timed out"
            } else if error.is_connect() {
                "no connection"
            } else {
                "transport error"
            })
        })?;
    let status = response.status();
    let mut bytes = Vec::new();
    response
        .take(MAX_RESPONSE)
        .read_to_end(&mut bytes)
        .map_err(|_| Failure::Request("reading the answer"))?;
    if !status.is_success() {
        return Err(Failure::Status(status.as_u16()));
    }
    parse_suggestions(&bytes)
}

// ---------------------------------------------------------------------------
// Discovery

/// What discovery reads from the system, so tests can fake it.
pub(crate) struct Probe<'a> {
    /// An environment variable.
    pub var: &'a dyn Fn(&str) -> Option<OsString>,
    /// The home folder.
    pub home: Option<PathBuf>,
    /// Whether a path is a file this user may run.
    pub executable: &'a dyn Fn(&Path) -> bool,
}

/// Finds Punakynä as Postilaatikko does: `PUNAKYNA_BIN`, then
/// `/Applications/Punakynä.app` and `~/Applications/Punakynä.app`, then
/// `punakyna` on `PATH`, then `~/.local/bin`, `/opt/homebrew/bin` and
/// `/usr/local/bin`. Apps started from Finder get a minimal `PATH`, so the
/// usual places are tried explicitly.
pub fn find() -> Option<PathBuf> {
    find_with(&Probe {
        var: &|name| std::env::var_os(name),
        home: directories::BaseDirs::new().map(|dirs| dirs.home_dir().to_owned()),
        executable: &is_executable,
    })
}

pub(crate) fn find_with(probe: &Probe) -> Option<PathBuf> {
    if let Some(bin) = (probe.var)("PUNAKYNA_BIN").filter(|bin| !bin.is_empty()) {
        return Some(bin.into());
    }
    let mut apps = vec![Path::new("/Applications").join(APP_NAME)];
    if let Some(home) = &probe.home {
        apps.push(home.join("Applications").join(APP_NAME));
    }
    for app in apps {
        let launcher = app.join("Contents").join("MacOS").join("punakyna");
        if (probe.executable)(&launcher) {
            return Some(launcher);
        }
    }
    if let Some(path) = (probe.var)("PATH") {
        // A relative entry would run whatever sits in the current folder.
        for dir in std::env::split_paths(&path).filter(|dir| dir.is_absolute()) {
            let candidate = dir.join(COMMAND);
            if (probe.executable)(&candidate) {
                return Some(candidate);
            }
        }
    }
    let mut fallbacks = Vec::new();
    if let Some(home) = &probe.home {
        fallbacks.push(home.join(".local").join("bin").join(COMMAND));
    }
    fallbacks.push(PathBuf::from("/opt/homebrew/bin/punakyna"));
    fallbacks.push(PathBuf::from("/usr/local/bin/punakyna"));
    fallbacks
        .into_iter()
        .find(|candidate| (probe.executable)(candidate))
}

fn is_executable(path: &Path) -> bool {
    let Ok(metadata) = std::fs::metadata(path) else {
        return false;
    };
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        metadata.is_file() && metadata.permissions().mode() & 0o111 != 0
    }
    #[cfg(not(unix))]
    {
        metadata.is_file()
    }
}

/// Points Punakynä at Homebrew's libvoikko when the caller has not, as
/// Postilaatikko does.
pub(crate) fn voikko_env(
    var: &dyn Fn(&str) -> Option<OsString>,
    exists: &dyn Fn(&Path) -> bool,
) -> Vec<(&'static str, PathBuf)> {
    let unset = |name: &str| var(name).is_none_or(|value| value.is_empty());
    let mut env = Vec::new();
    if unset("PUNAKYNA_LIBVOIKKO_PATH")
        && let Some(dir) = ["/opt/homebrew/lib", "/usr/local/lib"]
            .into_iter()
            .map(PathBuf::from)
            .find(|dir| exists(&dir.join("libvoikko.1.dylib")))
    {
        env.push(("PUNAKYNA_LIBVOIKKO_PATH", dir));
    }
    if unset("PUNAKYNA_VOIKKO_DICTIONARY_PATH")
        && let Some(dir) = ["/opt/homebrew/lib/voikko", "/usr/local/lib/voikko"]
            .into_iter()
            .map(PathBuf::from)
            .find(|dir| exists(dir))
    {
        env.push(("PUNAKYNA_VOIKKO_DICTIONARY_PATH", dir));
    }
    env
}

// ---------------------------------------------------------------------------
// The process

/// Something that checks text: Punakynä, or a fake in tests and the demo.
pub(crate) trait Check: Send {
    fn check(&mut self, text: &str) -> Result<Vec<Suggestion>, Failure>;
}

/// Starts a checker. Called on the worker thread, never the UI thread.
pub(crate) type Launch = Arc<dyn Fn() -> Result<Box<dyn Check>, Failure> + Send + Sync>;

/// A running Punakynä. Dropping it closes its stdin, which asks it to leave,
/// and kills it if it has not within [`STOP_GRACE`].
pub(crate) struct Server {
    child: Child,
    stdin: Option<ChildStdin>,
    port: u16,
    token: String,
    client: reqwest::blocking::Client,
}

impl Server {
    /// Starts Punakynä at `path` and waits for its ready line.
    pub(crate) fn spawn(
        path: &Path,
        env: &[(&str, PathBuf)],
        ready_timeout: Duration,
    ) -> Result<Self, Failure> {
        let token = token()?;
        let mut command = Command::new(path);
        command
            .args([
                "--serve",
                "--port",
                "0",
                "--token-stdin",
                "--exit-with-parent",
            ])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        for (name, value) in env {
            command.env(name, value);
        }
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            // CREATE_NO_WINDOW: no console flashes up beside Solmu.
            command.creation_flags(0x0800_0000);
        }
        let mut child = command
            .spawn()
            .map_err(|error| Failure::Start(error.kind()))?;
        let mut stdin = child.stdin.take();
        let written = stdin
            .as_mut()
            .map(|stdin| {
                stdin
                    .write_all(format!("{token}\n").as_bytes())
                    .and_then(|()| stdin.flush())
            })
            .unwrap_or_else(|| Err(std::io::ErrorKind::BrokenPipe.into()));
        if let Err(error) = written {
            stop(&mut child, stdin);
            return Err(Failure::Start(error.kind()));
        }
        let ready = match child.stdout.take() {
            Some(stdout) => read_ready(stdout, ready_timeout),
            None => Err(Failure::NoReadyLine),
        };
        let port = match ready {
            Ok(port) => port,
            Err(failure) => {
                stop(&mut child, stdin);
                return Err(failure);
            }
        };
        let client = match reqwest::blocking::Client::builder()
            // Punakynä is on loopback: a configured proxy must not see it.
            .no_proxy()
            .timeout(REQUEST_TIMEOUT)
            .build()
        {
            Ok(client) => client,
            Err(_) => {
                stop(&mut child, stdin);
                return Err(Failure::Request("no HTTP client"));
            }
        };
        Ok(Self {
            child,
            stdin,
            port,
            token,
            client,
        })
    }
}

impl Check for Server {
    fn check(&mut self, text: &str) -> Result<Vec<Suggestion>, Failure> {
        post(&self.client, self.port, &self.token, text)
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        stop(&mut self.child, self.stdin.take());
    }
}

/// Closes Punakynä's stdin (`--exit-with-parent` then leaves), waits a
/// little, and kills it if it is still there.
fn stop(child: &mut Child, stdin: Option<ChildStdin>) {
    drop(stdin);
    let deadline = Instant::now() + STOP_GRACE;
    while Instant::now() < deadline {
        match child.try_wait() {
            Ok(Some(_)) => return,
            Ok(None) => std::thread::sleep(Duration::from_millis(20)),
            Err(_) => break,
        }
    }
    let _ = child.kill();
    let _ = child.wait();
}

/// A one-run token: 32 random bytes as hex.
fn token() -> Result<String, Failure> {
    let mut bytes = [0u8; 32];
    getrandom::fill(&mut bytes).map_err(|_| Failure::Start(std::io::ErrorKind::Other))?;
    Ok(bytes.iter().map(|byte| format!("{byte:02x}")).collect())
}

/// Finds Punakynä and starts it.
fn launch_installed() -> Result<Box<dyn Check>, Failure> {
    let path = find().ok_or(Failure::NotInstalled)?;
    let env = voikko_env(&|name| std::env::var_os(name), &|path| path.exists());
    Ok(Box::new(Server::spawn(&path, &env, READY_TIMEOUT)?))
}

// ---------------------------------------------------------------------------
// The composer's state

/// What the composer should do this frame.
#[derive(Debug, PartialEq, Eq)]
pub enum Step {
    /// Nothing to do.
    Idle,
    /// Look again at this time: the typing pause ends then.
    Wait(Instant),
    /// Check this text now.
    Check(String),
}

/// The debounce and the suggestions for the composer's current text. Pure
/// state: the caller passes the clock in.
#[derive(Default)]
pub struct Composer {
    /// The text as of the last frame.
    text: String,
    /// When it last changed.
    changed: Option<Instant>,
    /// The last text sent for checking.
    asked: Option<String>,
    /// The suggestions and the exact text they belong to.
    shown: Option<(String, Vec<Suggestion>)>,
}

impl Composer {
    /// Looks at the composer's text this frame. `composing` is true while an
    /// input method is composing text, which is not checked.
    pub fn observe(&mut self, text: &str, composing: bool, now: Instant) -> Step {
        if text != self.text {
            text.clone_into(&mut self.text);
            self.changed = Some(now);
        }
        let changed = *self.changed.get_or_insert(now);
        if composing || text.trim().is_empty() || text.chars().count() > MAX_CHARS {
            return Step::Idle;
        }
        if self.shown.as_ref().is_some_and(|(shown, _)| shown == text)
            || self.asked.as_deref() == Some(text)
        {
            return Step::Idle;
        }
        let due = changed + DEBOUNCE;
        if now < due {
            return Step::Wait(due);
        }
        self.asked = Some(text.to_owned());
        Step::Check(text.to_owned())
    }

    /// Takes an answer for `text`. An answer for text that has changed
    /// since is dropped; returns whether it was kept.
    pub fn receive(&mut self, text: String, suggestions: Vec<Suggestion>) -> bool {
        if self.asked.as_ref() == Some(&text) {
            self.asked = None;
        }
        if text != self.text {
            return false;
        }
        let suggestions = suggestions
            .into_iter()
            .filter(|suggestion| char_range(&text, suggestion.start, suggestion.end).is_some())
            .collect();
        self.shown = Some((text, suggestions));
        true
    }

    /// The suggestions for exactly `text`; none once it has changed.
    pub fn suggestions(&self, text: &str) -> &[Suggestion] {
        match &self.shown {
            Some((shown, suggestions)) if shown == text => suggestions,
            _ => &[],
        }
    }

    fn clear(&mut self) {
        self.asked = None;
        self.shown = None;
    }
}

// ---------------------------------------------------------------------------
// The demo's synthetic checker

/// A synthetic Finnish draft for the demo, with a flag emoji before its
/// mistakes so code point and byte offsets differ.
#[cfg(any(test, feature = "demo"))]
pub const SYNTHETIC_DRAFT: &str = "Moikka 🇫🇮 Lainasin eilen sen kirjan jota suosittelit. \
     Se oli tosi hyvä mutta loppu jäi vähän auki. Nähdäänkö huomena kahvilla?";

/// Answers as Punakynä might for [`SYNTHETIC_DRAFT`]: one spelling error,
/// one grammar warning and one style note, wherever they are in `text`.
#[cfg(any(test, feature = "demo"))]
pub fn synthetic(text: &str) -> Vec<Suggestion> {
    let findings: [(&str, Category, Severity, &str, &[&str]); 3] = [
        (
            "huomena",
            Category::Spelling,
            Severity::Error,
            "Tuntematon sana.",
            &["huomenna", "huomen"],
        ),
        (
            "hyvä mutta",
            Category::Grammar,
            Severity::Warning,
            "Pilkku puuttuu ennen sanaa ”mutta”.",
            &["hyvä, mutta"],
        ),
        (
            "tosi",
            Category::Style,
            Severity::Style,
            "Arkinen sana. Kirjakielessä: todella.",
            &["todella"],
        ),
    ];
    let mut suggestions: Vec<Suggestion> = findings
        .into_iter()
        .filter_map(|(needle, category, severity, message, replacements)| {
            let at = text.find(needle)?;
            let start = text[..at].chars().count();
            Some(Suggestion {
                rule: "synthetic".into(),
                category,
                severity,
                start,
                end: start + needle.chars().count(),
                message: message.into(),
                replacements: replacements.iter().map(|r| (*r).to_owned()).collect(),
            })
        })
        .collect();
    suggestions.sort_by_key(|suggestion| suggestion.start);
    suggestions
}

// ---------------------------------------------------------------------------
// The handle the app owns

/// Wakes the UI when an answer arrives.
pub(crate) type Wake = Arc<dyn Fn() + Send + Sync>;

enum Reply {
    Checked {
        text: String,
        suggestions: Vec<Suggestion>,
    },
    Failed(Failure),
}

/// The worker thread, as the UI sees it.
struct Worker {
    jobs: Sender<String>,
    replies: Receiver<Reply>,
    done: Receiver<()>,
}

/// The composer's proofreader. Everything slow runs on its worker thread,
/// which starts with the first check.
pub struct Proofreader {
    launch: Launch,
    wake: Wake,
    idle: Duration,
    worker: Option<Worker>,
    /// Checking failed this session.
    disabled: bool,
    /// Whether the setting was on in the last frame.
    was_enabled: bool,
    /// Whether an IME was composing in the last frame.
    composing: bool,
    /// Whether Punakynä is installed, found off the UI thread.
    installed: Arc<Mutex<Option<bool>>>,
    probing: bool,
    find: Arc<dyn Fn() -> Option<PathBuf> + Send + Sync>,
    composer: Composer,
    popup_requested: bool,
}

impl Proofreader {
    /// The proofreader for the installed Punakynä. Nothing starts yet.
    pub fn new(wake: impl Fn() + Send + Sync + 'static) -> Self {
        Self::with_launcher(Arc::new(launch_installed), Arc::new(wake), IDLE_STOP)
    }

    pub(crate) fn with_launcher(launch: Launch, wake: Wake, idle: Duration) -> Self {
        Self {
            launch,
            wake,
            idle,
            worker: None,
            disabled: false,
            was_enabled: false,
            composing: false,
            installed: Arc::default(),
            probing: false,
            find: Arc::new(find),
            composer: Composer::default(),
            popup_requested: false,
        }
    }

    /// A proofreader that answers from `check` instead of Punakynä: the
    /// demo's synthetic checker, and the tests'.
    #[cfg(any(test, feature = "demo"))]
    pub fn fake<F>(check: F, wake: impl Fn() + Send + Sync + 'static) -> Self
    where
        F: Fn(&str) -> Vec<Suggestion> + Send + Sync + 'static,
    {
        struct Fake<F>(Arc<F>);
        impl<F: Fn(&str) -> Vec<Suggestion> + Send + Sync> Check for Fake<F> {
            fn check(&mut self, text: &str) -> Result<Vec<Suggestion>, Failure> {
                Ok((self.0)(text))
            }
        }
        let check = Arc::new(check);
        let mut proofreader = Self::with_launcher(
            Arc::new(move || Ok(Box::new(Fake(Arc::clone(&check))) as Box<dyn Check>)),
            Arc::new(wake),
            IDLE_STOP,
        );
        proofreader.installed = Arc::new(Mutex::new(Some(true)));
        proofreader.probing = true;
        proofreader
    }

    /// One frame of the composer: takes answers, and starts a check once
    /// typing has paused. Returns when the UI should look again.
    pub fn frame(
        &mut self,
        enabled: bool,
        text: &str,
        composing: bool,
        now: Instant,
    ) -> Option<Instant> {
        if enabled && !self.was_enabled {
            // Turning the setting on tries again after a failure.
            self.disabled = false;
        }
        self.was_enabled = enabled;
        self.composing = composing;
        if enabled && !self.disabled {
            self.receive();
        }
        if !enabled || self.disabled {
            self.worker = None;
            self.composer.clear();
            return None;
        }
        match self.composer.observe(text, composing, now) {
            Step::Idle => None,
            Step::Wait(at) => Some(at),
            Step::Check(text) => {
                self.send(text);
                None
            }
        }
    }

    /// The suggestions to underline in `text`.
    pub fn suggestions(&self, text: &str) -> &[Suggestion] {
        if self.disabled || self.composing || !self.was_enabled {
            return &[];
        }
        self.composer.suggestions(text)
    }

    /// Whether checking failed this session.
    #[cfg(test)]
    pub fn disabled(&self) -> bool {
        self.disabled
    }

    /// Opens the first suggestion's popup once there is one, as a click on
    /// it would: for the demo's screenshot.
    pub fn request_popup(&mut self) {
        self.popup_requested = true;
    }

    /// Whether [`Self::request_popup`] asked for a popup; asks only once.
    pub(crate) fn take_popup_request(&mut self) -> bool {
        std::mem::take(&mut self.popup_requested)
    }

    /// Looks for Punakynä off the UI thread, once a session, for
    /// [`Self::installed`].
    pub fn probe_installed(&mut self) {
        if !self.probing {
            self.probing = true;
            let installed = Arc::clone(&self.installed);
            let find = Arc::clone(&self.find);
            let wake = Arc::clone(&self.wake);
            let _ = std::thread::Builder::new()
                .name("punakyna-find".into())
                .spawn(move || {
                    let found = find().is_some();
                    *installed.lock().unwrap_or_else(|p| p.into_inner()) = Some(found);
                    wake();
                });
        }
    }

    /// Whether Punakynä is installed: `None` until
    /// [`Self::probe_installed`] has an answer.
    pub fn installed(&self) -> Option<bool> {
        *self.installed.lock().unwrap_or_else(|p| p.into_inner())
    }

    /// Stops Punakynä and waits up to `wait` for it to go: the app is
    /// quitting. Closing stdin makes it leave on its own in any case.
    pub fn shutdown(&mut self, wait: Duration) {
        if let Some(worker) = self.worker.take() {
            drop(worker.jobs);
            let _ = worker.done.recv_timeout(wait);
        }
    }

    /// Shows `suggestions` for `text` as if Punakynä had answered.
    #[cfg(test)]
    pub(crate) fn show(&mut self, text: &str, suggestions: Vec<Suggestion>) {
        self.was_enabled = true;
        text.clone_into(&mut self.composer.text);
        self.composer.receive(text.to_owned(), suggestions);
    }

    fn receive(&mut self) {
        let Some(worker) = &self.worker else {
            return;
        };
        while let Ok(reply) = worker.replies.try_recv() {
            match reply {
                Reply::Checked { text, suggestions } => {
                    self.composer.receive(text, suggestions);
                }
                Reply::Failed(failure) => {
                    log::info!("proofreading: off for this session: {failure}");
                    self.disabled = true;
                    self.worker = None;
                    return;
                }
            }
        }
    }

    fn send(&mut self, text: String) {
        if self.worker.is_none() {
            self.worker = self.spawn();
        }
        let sent = self
            .worker
            .as_ref()
            .is_some_and(|worker| worker.jobs.send(text).is_ok());
        if !sent {
            log::info!("proofreading: off for this session: no worker");
            self.disabled = true;
            self.worker = None;
        }
    }

    fn spawn(&self) -> Option<Worker> {
        let (jobs, job_rx) = mpsc::channel();
        let (reply_tx, replies) = mpsc::channel();
        let (done_tx, done) = mpsc::channel();
        let launch = Arc::clone(&self.launch);
        let wake = Arc::clone(&self.wake);
        let idle = self.idle;
        std::thread::Builder::new()
            .name("punakyna".into())
            .spawn(move || {
                work(&launch, &job_rx, &reply_tx, &wake, idle);
                let _ = done_tx.send(());
            })
            .ok()?;
        Some(Worker {
            jobs,
            replies,
            done,
        })
    }
}

/// The worker thread: starts the checker with the first job, checks the
/// newest text waiting, and stops the checker after `idle` without a job.
/// It ends, stopping the checker, when the UI drops its sender or a check
/// fails.
fn work(
    launch: &Launch,
    jobs: &Receiver<String>,
    replies: &Sender<Reply>,
    wake: &Wake,
    idle: Duration,
) {
    let mut checker: Option<Box<dyn Check>> = None;
    loop {
        let job = if checker.is_some() {
            match jobs.recv_timeout(idle) {
                Ok(job) => job,
                Err(RecvTimeoutError::Timeout) => {
                    checker = None;
                    continue;
                }
                Err(RecvTimeoutError::Disconnected) => break,
            }
        } else {
            match jobs.recv() {
                Ok(job) => job,
                Err(_) => break,
            }
        };
        // Only the newest text matters; older ones are already stale.
        let text = jobs.try_iter().last().unwrap_or(job);
        if checker.is_none() {
            match launch() {
                Ok(started) => checker = Some(started),
                Err(failure) => {
                    let _ = replies.send(Reply::Failed(failure));
                    wake();
                    break;
                }
            }
        }
        let Some(running) = checker.as_mut() else {
            break;
        };
        match running.check(&text) {
            Ok(suggestions) => {
                let _ = replies.send(Reply::Checked { text, suggestions });
                wake();
            }
            Err(failure) => {
                let _ = replies.send(Reply::Failed(failure));
                wake();
                break;
            }
        }
    }
}

#[cfg(test)]
mod tests;
