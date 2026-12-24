//! Tests for the Punakynä client. They use fake processes, fake servers and
//! fake file systems, never a real Punakynä.

use super::*;
use std::collections::{HashMap, HashSet};
use std::io::{BufRead, BufReader, Cursor};
use std::net::TcpListener;
use std::sync::atomic::{AtomicUsize, Ordering};

/// Code points: "Hyvää päivää " is 13, the flag 2, the ZWJ family 5 and the
/// "e" with a combining acute 2, so `char` and byte offsets part early.
const TEXT: &str = "Hyvää päivää 🇫🇮 kirjotus 👩\u{200d}👩\u{200d}👧 cafe\u{301} virhe";

fn suggestion(start: usize, end: usize, replacements: &[&str]) -> Suggestion {
    Suggestion {
        rule: "test".into(),
        category: Category::Spelling,
        severity: Severity::Error,
        start,
        end,
        message: "Synthetic message".into(),
        replacements: replacements.iter().map(|r| (*r).to_owned()).collect(),
    }
}

// ---------------------------------------------------------------------------
// Offsets

#[test]
fn code_point_offsets_select_the_same_text_as_python_indices() {
    assert_eq!(TEXT.chars().count(), 42);
    for (start, end, expected) in [
        (0, 5, "Hyvää"),
        (6, 12, "päivää"),
        (13, 15, "🇫🇮"),
        (16, 24, "kirjotus"),
        (25, 30, "👩\u{200d}👩\u{200d}👧"),
        (31, 36, "cafe\u{301}"),
        (35, 36, "\u{301}"),
        (37, 42, "virhe"),
    ] {
        assert_eq!(char_range(TEXT, start, end), Some(start..end), "{expected}");
        let bytes = byte_range(TEXT, start, end).expect(expected);
        assert_eq!(&TEXT[bytes], expected, "{start}..{end}");
    }
}

#[test]
fn offsets_outside_the_text_or_empty_are_refused() {
    assert_eq!(char_range(TEXT, 40, 43), None, "past the end");
    assert_eq!(byte_range(TEXT, 40, 43), None);
    assert_eq!(char_range(TEXT, 5, 5), None, "empty");
    assert_eq!(char_range(TEXT, 6, 5), None, "reversed");
    assert_eq!(char_range("", 0, 1), None);
    assert_eq!(char_range(TEXT, 37, 42), Some(37..42), "ends at the end");
}

#[test]
fn a_replacement_changes_only_its_range() {
    let mut text = TEXT.to_owned();
    let cursor = apply(&mut text, &suggestion(16, 24, &["kirjoitus"]), "kirjoitus");
    assert_eq!(
        text,
        "Hyvää päivää 🇫🇮 kirjoitus 👩\u{200d}👩\u{200d}👧 cafe\u{301} virhe"
    );
    assert_eq!(cursor, Some(25), "the cursor stands after the replacement");

    // After the emoji and the combining mark, at the very end.
    let mut text = TEXT.to_owned();
    let cursor = apply(&mut text, &suggestion(37, 42, &["virheet"]), "virheet");
    assert_eq!(text, TEXT.replace(" virhe", " virheet"));
    assert_eq!(cursor, Some(44));

    // A whole emoji cluster, and a lone combining mark.
    let mut text = TEXT.to_owned();
    assert_eq!(
        apply(&mut text, &suggestion(25, 30, &[]), "perhe"),
        Some(30)
    );
    assert_eq!(text, "Hyvää päivää 🇫🇮 kirjotus perhe cafe\u{301} virhe");
    let mut text = TEXT.to_owned();
    assert_eq!(apply(&mut text, &suggestion(35, 36, &[]), ""), Some(35));
    assert_eq!(
        text,
        "Hyvää päivää 🇫🇮 kirjotus 👩\u{200d}👩\u{200d}👧 cafe virhe"
    );

    // A range that no longer fits changes nothing.
    let mut text = "lyhyt".to_owned();
    assert_eq!(apply(&mut text, &suggestion(16, 24, &[]), "x"), None);
    assert_eq!(text, "lyhyt");
}

// ---------------------------------------------------------------------------
// Wire format

#[test]
fn the_ready_line_gives_the_port() {
    assert_eq!(
        parse_ready(r#"{"punakyna": "ready", "port": 49152}"#),
        Some(49152)
    );
    assert_eq!(
        parse_ready("{\"punakyna\":\"ready\",\"port\":8377}\r\n"),
        Some(8377)
    );
    assert_eq!(
        parse_ready(r#"{"port": 8377, "punakyna": "ready", "x": 1}"#),
        Some(8377)
    );
    for bad in [
        "",
        "Punakynä kuuntelee osoitteessa http://127.0.0.1:8377",
        r#"{"punakyna": "starting", "port": 8377}"#,
        r#"{"punakyna": "ready"}"#,
        r#"{"punakyna": "ready", "port": 0}"#,
        r#"{"punakyna": "ready", "port": 70000}"#,
        r#"{"punakyna": "ready", "port": "8377"}"#,
        r#"["ready", 8377]"#,
    ] {
        assert_eq!(parse_ready(bad), None, "{bad}");
    }
}

#[test]
fn the_ready_line_is_read_with_a_timeout() {
    let line = b"{\"punakyna\": \"ready\", \"port\": 4242}\nmore output\n".to_vec();
    assert_eq!(
        read_ready(Cursor::new(line), Duration::from_secs(2)),
        Ok(4242)
    );
    assert_eq!(
        read_ready(Cursor::new(b"hello\n".to_vec()), Duration::from_secs(2)),
        Err(Failure::NoReadyLine),
        "a malformed line"
    );
    assert_eq!(
        read_ready(Cursor::new(Vec::new()), Duration::from_secs(2)),
        Err(Failure::NoReadyLine),
        "output closed at once"
    );
    // A pipe nobody writes to: the wait ends at the timeout.
    let (reader, writer) = std::io::pipe().unwrap();
    let started = Instant::now();
    assert_eq!(
        read_ready(reader, Duration::from_millis(200)),
        Err(Failure::ReadyTimeout)
    );
    assert!(started.elapsed() < Duration::from_secs(2));
    drop(writer);
}

#[test]
fn suggestions_parse_from_punakynas_json() {
    let body = r#"{"suggestions":[
        {"rule":"voikko","category":"spelling","severity":"error","start":16,"end":24,
         "message":"Tuntematon sana","replacements":["kirjoitus","kirjotus-"]},
        {"rule":"comma","category":"grammar","severity":"warning","start":0,"end":5,
         "message":"Pilkku puuttuu","replacements":[],"extra":true},
        {"rule":"long","category":"style","severity":"style","start":6,"end":12,
         "message":"Pitkä lause"},
        {"rule":"new","category":"tone","severity":"hint","start":37,"end":42,"message":""}
    ]}"#;
    let parsed = parse_suggestions(body.as_bytes());
    assert_eq!(parsed.as_ref().map(Vec::len), Ok(4), "{parsed:?}");
    let parsed = parsed.unwrap();
    assert_eq!(
        parsed[0],
        Suggestion {
            rule: "voikko".into(),
            category: Category::Spelling,
            severity: Severity::Error,
            start: 16,
            end: 24,
            message: "Tuntematon sana".into(),
            replacements: vec!["kirjoitus".into(), "kirjotus-".into()],
        }
    );
    assert_eq!(
        (parsed[1].category, parsed[1].severity),
        (Category::Grammar, Severity::Warning)
    );
    assert_eq!(
        (parsed[2].category, parsed[2].severity),
        (Category::Style, Severity::Style)
    );
    assert!(parsed[2].replacements.is_empty());
    assert_eq!(
        (parsed[3].category, parsed[3].severity),
        (Category::Other, Severity::Info),
        "unknown kinds are kept as information"
    );
    assert_eq!(parse_suggestions(br#"{"suggestions":[]}"#), Ok(Vec::new()));
}

#[test]
fn malformed_answers_are_failures() {
    for bad in [
        &b""[..],
        b"not json",
        br#"{"error": "tunnus puuttuu tai on virheellinen"}"#,
        br#"{"suggestions": {"start": 0}}"#,
        br#"{"suggestions": [{"start": 0}]}"#,
        br#"{"suggestions": [{"start": -1, "end": 2}]}"#,
    ] {
        assert_eq!(
            parse_suggestions(bad),
            Err(Failure::BadResponse),
            "{}",
            String::from_utf8_lossy(bad)
        );
    }
}

// ---------------------------------------------------------------------------
// Discovery

struct Fs {
    vars: HashMap<&'static str, OsString>,
    files: HashSet<PathBuf>,
}

impl Fs {
    fn find(&self) -> Option<PathBuf> {
        find_with(&Probe {
            var: &|name| self.vars.get(name).cloned(),
            home: Some(PathBuf::from("/home/u")),
            executable: &|path| self.files.contains(path),
        })
    }
}

#[cfg(unix)]
#[test]
fn discovery_follows_postilaatikkos_order() {
    let order = [
        "/Applications/Punakynä.app/Contents/MacOS/punakyna",
        "/home/u/Applications/Punakynä.app/Contents/MacOS/punakyna",
        "/path/a/punakyna",
        "/home/u/.local/bin/punakyna",
        "/opt/homebrew/bin/punakyna",
        "/usr/local/bin/punakyna",
    ];
    let mut fs = Fs {
        vars: HashMap::from([
            ("PUNAKYNA_BIN", OsString::from("/custom/punakyna")),
            ("PATH", OsString::from("relative:/path/empty:/path/a")),
        ]),
        files: order.iter().map(PathBuf::from).collect(),
    };
    fs.files.insert(PathBuf::from("relative/punakyna"));
    assert_eq!(
        fs.find(),
        Some(PathBuf::from("/custom/punakyna")),
        "PUNAKYNA_BIN wins, as given"
    );
    fs.vars.insert("PUNAKYNA_BIN", OsString::new());
    for expected in order {
        assert_eq!(fs.find(), Some(PathBuf::from(expected)));
        fs.files.remove(Path::new(expected));
    }
    assert_eq!(fs.find(), None, "a relative PATH entry is never used");
    fs.vars.clear();
    fs.files.clear();
    assert_eq!(fs.find(), None, "not installed");
}

#[test]
fn homebrews_libvoikko_is_used_only_when_not_set() {
    let present: HashSet<PathBuf> = [
        "/usr/local/lib/libvoikko.1.dylib",
        "/opt/homebrew/lib/voikko",
        "/usr/local/lib/voikko",
    ]
    .iter()
    .map(PathBuf::from)
    .collect();
    let exists = |path: &Path| present.contains(path);
    assert_eq!(
        voikko_env(&|_| None, &exists),
        vec![
            ("PUNAKYNA_LIBVOIKKO_PATH", PathBuf::from("/usr/local/lib")),
            (
                "PUNAKYNA_VOIKKO_DICTIONARY_PATH",
                PathBuf::from("/opt/homebrew/lib/voikko")
            ),
        ]
    );
    let set = |name: &str| (name == "PUNAKYNA_LIBVOIKKO_PATH").then(|| OsString::from("/mine"));
    assert_eq!(
        voikko_env(&set, &exists),
        vec![(
            "PUNAKYNA_VOIKKO_DICTIONARY_PATH",
            PathBuf::from("/opt/homebrew/lib/voikko")
        )]
    );
    assert!(voikko_env(&|_| None, &|_| false).is_empty());
}

// ---------------------------------------------------------------------------
// Debounce and stale answers

#[test]
fn a_check_waits_for_a_pause_in_typing() {
    let mut composer = Composer::default();
    let t0 = Instant::now();
    assert_eq!(
        composer.observe("", false, t0),
        Step::Idle,
        "nothing to check"
    );
    assert_eq!(
        composer.observe("Hyvä", false, t0),
        Step::Wait(t0 + DEBOUNCE)
    );
    let t1 = t0 + Duration::from_millis(400);
    assert_eq!(
        composer.observe("Hyvää", false, t1),
        Step::Wait(t1 + DEBOUNCE),
        "typing restarts the pause"
    );
    assert_eq!(
        composer.observe("Hyvää", false, t1 + DEBOUNCE - Duration::from_millis(1)),
        Step::Wait(t1 + DEBOUNCE)
    );
    assert_eq!(
        composer.observe("Hyvää", false, t1 + DEBOUNCE),
        Step::Check("Hyvää".into())
    );
    assert_eq!(
        composer.observe("Hyvää", false, t1 + DEBOUNCE * 3),
        Step::Idle,
        "asked once"
    );
    assert!(composer.receive("Hyvää".into(), vec![suggestion(0, 5, &[])]));
    assert_eq!(
        composer.observe("Hyvää", false, t1 + DEBOUNCE * 4),
        Step::Idle,
        "answered"
    );
    assert_eq!(
        composer.observe("   \n", false, t1 + DEBOUNCE * 5),
        Step::Idle
    );
    assert_eq!(
        composer.observe("   \n", false, t1 + DEBOUNCE * 9),
        Step::Idle,
        "blank text is never checked"
    );
    let long = "a".repeat(MAX_CHARS + 1);
    composer.observe(&long, false, t0);
    assert_eq!(
        composer.observe(&long, false, t0 + DEBOUNCE * 2),
        Step::Idle
    );
}

#[test]
fn nothing_is_checked_while_an_input_method_composes() {
    let mut composer = Composer::default();
    let t0 = Instant::now();
    assert_eq!(composer.observe("にほ", true, t0), Step::Idle);
    assert_eq!(
        composer.observe("にほん", true, t0 + DEBOUNCE * 5),
        Step::Idle
    );
    let t1 = t0 + DEBOUNCE * 6;
    assert_eq!(
        composer.observe("日本", false, t1),
        Step::Wait(t1 + DEBOUNCE)
    );
    assert_eq!(
        composer.observe("日本", false, t1 + DEBOUNCE),
        Step::Check("日本".into())
    );
}

#[test]
fn an_answer_for_older_text_is_dropped() {
    let mut composer = Composer::default();
    let t0 = Instant::now();
    composer.observe("kirjotus", false, t0);
    assert_eq!(
        composer.observe("kirjotus", false, t0 + DEBOUNCE),
        Step::Check("kirjotus".into())
    );
    composer.observe("kirjotus on", false, t0 + DEBOUNCE * 2);
    assert!(
        !composer.receive("kirjotus".into(), vec![suggestion(0, 8, &["kirjoitus"])]),
        "the text changed while it was checked"
    );
    assert!(composer.suggestions("kirjotus on").is_empty());
    assert!(composer.suggestions("kirjotus").is_empty());
    assert_eq!(
        composer.observe("kirjotus on", false, t0 + DEBOUNCE * 3),
        Step::Check("kirjotus on".into())
    );
    assert!(composer.receive("kirjotus on".into(), vec![suggestion(0, 8, &["kirjoitus"])]));
    assert_eq!(composer.suggestions("kirjotus on").len(), 1);
    // An edit hides them at once, before any new answer.
    composer.observe("kirjotus onn", false, t0 + DEBOUNCE * 4);
    assert!(composer.suggestions("kirjotus onn").is_empty());
}

#[test]
fn suggestions_outside_the_text_are_not_kept() {
    let mut composer = Composer::default();
    let t0 = Instant::now();
    composer.observe("virhe", false, t0);
    composer.observe("virhe", false, t0 + DEBOUNCE);
    composer.receive(
        "virhe".into(),
        vec![
            suggestion(0, 5, &[]),
            suggestion(3, 9, &[]),
            suggestion(2, 2, &[]),
        ],
    );
    assert_eq!(composer.suggestions("virhe"), &[suggestion(0, 5, &[])]);
}

// ---------------------------------------------------------------------------
// The proofreader's thread, with a fake checker

struct Counted;

impl Check for Counted {
    fn check(&mut self, text: &str) -> Result<Vec<Suggestion>, Failure> {
        Ok(text
            .find("kirjotus")
            .map(|at| {
                let start = text[..at].chars().count();
                vec![suggestion(start, start + 8, &["kirjoitus"])]
            })
            .unwrap_or_default())
    }
}

fn counted(starts: &Arc<AtomicUsize>, fail: bool) -> Launch {
    let starts = Arc::clone(starts);
    Arc::new(move || {
        starts.fetch_add(1, Ordering::SeqCst);
        if fail {
            Err(Failure::NotInstalled)
        } else {
            Ok(Box::new(Counted) as Box<dyn Check>)
        }
    })
}

/// Runs frames until `done` holds or five seconds pass.
fn frames_until(
    proofreader: &mut Proofreader,
    text: &str,
    now: Instant,
    done: impl Fn(&Proofreader) -> bool,
) -> bool {
    let deadline = Instant::now() + Duration::from_secs(5);
    while Instant::now() < deadline {
        proofreader.frame(true, text, false, now);
        if done(proofreader) {
            return true;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    false
}

#[test]
fn the_checker_starts_lazily_and_answers_off_the_ui_thread() {
    let starts = Arc::new(AtomicUsize::new(0));
    let woken = Arc::new(AtomicUsize::new(0));
    let wake = {
        let woken = Arc::clone(&woken);
        Arc::new(move || {
            woken.fetch_add(1, Ordering::SeqCst);
        })
    };
    let mut proofreader = Proofreader::with_launcher(counted(&starts, false), wake, IDLE_STOP);
    let t0 = Instant::now();
    let text = "Tämä on kirjotus";
    assert_eq!(
        proofreader.frame(true, text, false, t0),
        Some(t0 + DEBOUNCE),
        "the UI is asked to look again when the pause ends"
    );
    assert_eq!(
        proofreader.frame(false, text, false, t0 + DEBOUNCE * 2),
        None
    );
    std::thread::sleep(Duration::from_millis(50));
    assert_eq!(starts.load(Ordering::SeqCst), 0, "off, nothing starts");
    proofreader.frame(true, text, false, t0);
    std::thread::sleep(Duration::from_millis(50));
    assert_eq!(
        starts.load(Ordering::SeqCst),
        0,
        "nothing starts before the pause"
    );
    assert!(frames_until(&mut proofreader, text, t0 + DEBOUNCE, |p| {
        !p.suggestions(text).is_empty()
    }));
    assert_eq!(
        proofreader.suggestions(text),
        &[suggestion(8, 16, &["kirjoitus"])]
    );
    assert_eq!(starts.load(Ordering::SeqCst), 1);
    assert!(woken.load(Ordering::SeqCst) >= 1, "the answer wakes the UI");
    assert!(
        proofreader.suggestions("Tämä on kirjotus!").is_empty(),
        "only for the text checked"
    );
    // A second check reuses the running checker.
    let next = "Toinen kirjotus";
    proofreader.frame(true, next, false, t0 + DEBOUNCE * 2);
    assert!(frames_until(
        &mut proofreader,
        next,
        t0 + DEBOUNCE * 3,
        |p| { !p.suggestions(next).is_empty() }
    ));
    assert_eq!(starts.load(Ordering::SeqCst), 1);
    proofreader.shutdown(Duration::from_secs(2));
}

#[test]
fn a_failure_turns_checking_off_quietly_for_the_session() {
    let starts = Arc::new(AtomicUsize::new(0));
    let mut proofreader =
        Proofreader::with_launcher(counted(&starts, true), Arc::new(|| {}), IDLE_STOP);
    let t0 = Instant::now();
    proofreader.frame(true, "kirjotus", false, t0);
    assert!(frames_until(
        &mut proofreader,
        "kirjotus",
        t0 + DEBOUNCE,
        |p| { p.disabled() }
    ));
    for (at, text) in ["kirjotus on", "kirjotus on taas"].into_iter().enumerate() {
        let now = t0 + DEBOUNCE * (3 + 2 * at as u32);
        assert_eq!(proofreader.frame(true, text, false, now), None);
        assert_eq!(proofreader.frame(true, text, false, now + DEBOUNCE), None);
        assert!(proofreader.suggestions(text).is_empty());
    }
    std::thread::sleep(Duration::from_millis(50));
    assert_eq!(starts.load(Ordering::SeqCst), 1, "it is not started again");
    // Turning the setting off and on is the user asking to try again.
    proofreader.frame(false, "kirjotus", false, t0 + DEBOUNCE * 10);
    proofreader.frame(true, "kirjotus", false, t0 + DEBOUNCE * 11);
    assert!(!proofreader.disabled());
    assert!(frames_until(
        &mut proofreader,
        "kirjotus",
        t0 + DEBOUNCE * 12,
        |p| { p.disabled() }
    ));
    assert_eq!(starts.load(Ordering::SeqCst), 2);
}

// ---------------------------------------------------------------------------
// HTTP, against a fake server

struct Request {
    head: String,
    body: Vec<u8>,
}

impl Request {
    fn header(&self, name: &str) -> Option<&str> {
        self.head.lines().skip(1).find_map(|line| {
            let (key, value) = line.split_once(':')?;
            key.trim()
                .eq_ignore_ascii_case(name)
                .then_some(value.trim())
        })
    }
}

/// A server on loopback that answers each connection with the next
/// `(status, body)` and reports what it was sent.
fn fake_server(answers: Vec<(u16, String)>) -> (u16, Receiver<Request>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        for (status, body) in answers {
            let Ok((mut stream, _)) = listener.accept() else {
                return;
            };
            let mut reader = BufReader::new(stream.try_clone().unwrap());
            let mut head = String::new();
            loop {
                let mut line = String::new();
                if reader.read_line(&mut line).unwrap_or(0) == 0 || line == "\r\n" {
                    break;
                }
                head.push_str(&line);
            }
            let length = head
                .lines()
                .find_map(|line| {
                    let (key, value) = line.split_once(':')?;
                    key.eq_ignore_ascii_case("content-length")
                        .then(|| value.trim().parse::<usize>().ok())?
                })
                .unwrap_or(0);
            let mut request_body = vec![0; length];
            reader.read_exact(&mut request_body).unwrap();
            let _ = tx.send(Request {
                head,
                body: request_body,
            });
            let answer = format!(
                "HTTP/1.1 {status} X\r\nContent-Type: application/json; charset=utf-8\r\n\
                 Content-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
            let _ = stream.write_all(answer.as_bytes());
        }
    });
    (port, rx)
}

const ANSWER: &str = r#"{"suggestions":[{"rule":"voikko","category":"spelling","severity":"error","start":8,"end":16,"message":"Tuntematon sana","replacements":["kirjoitus"]}]}"#;

fn client() -> reqwest::blocking::Client {
    reqwest::blocking::Client::builder()
        .no_proxy()
        .timeout(Duration::from_secs(5))
        .build()
        .unwrap()
}

#[test]
fn a_check_posts_json_with_the_token() {
    let (port, requests) = fake_server(vec![(200, ANSWER.into())]);
    let suggestions = post(&client(), port, "abc123", "Tämä on kirjotus");
    assert_eq!(
        suggestions,
        Ok(vec![Suggestion {
            rule: "voikko".into(),
            category: Category::Spelling,
            severity: Severity::Error,
            start: 8,
            end: 16,
            message: "Tuntematon sana".into(),
            replacements: vec!["kirjoitus".into()],
        }])
    );
    let request = requests.recv_timeout(Duration::from_secs(5)).unwrap();
    assert!(
        request.head.starts_with("POST /check HTTP/1.1\r\n"),
        "{}",
        request.head
    );
    assert_eq!(request.header("authorization"), Some("Bearer abc123"));
    assert_eq!(request.header("content-type"), Some("application/json"));
    assert_eq!(
        request.header("content-length"),
        Some(request.body.len().to_string().as_str())
    );
    assert_eq!(
        request.header("host"),
        Some(format!("127.0.0.1:{port}").as_str())
    );
    assert_eq!(
        request.header("origin"),
        None,
        "Punakynä refuses unknown origins"
    );
    let body: serde_json::Value = serde_json::from_slice(&request.body).unwrap();
    assert_eq!(body, serde_json::json!({ "text": "Tämä on kirjotus" }));
}

#[test]
fn http_errors_and_bad_answers_are_failures() {
    let (port, _requests) = fake_server(vec![
        (401, r#"{"error": "tunnus puuttuu"}"#.into()),
        (500, r#"{"error": "tarkistus epäonnistui"}"#.into()),
        (200, "<html>".into()),
    ]);
    let client = client();
    assert_eq!(post(&client, port, "t", "x"), Err(Failure::Status(401)));
    assert_eq!(post(&client, port, "t", "x"), Err(Failure::Status(500)));
    assert_eq!(post(&client, port, "t", "x"), Err(Failure::BadResponse));
    // Nobody listens any more.
    assert!(matches!(
        post(&client, port, "t", "x"),
        Err(Failure::Request(_))
    ));
}

// ---------------------------------------------------------------------------
// The process, with a fake `punakyna` script

#[cfg(unix)]
fn script(dir: &Path, body: &str) -> PathBuf {
    let path = dir.join("punakyna");
    crate::media_tools::write_test_script(&path, body);
    path
}

/// Records its arguments and token, prints the ready line for `FAKE_PORT`,
/// and leaves when its stdin closes, as `--exit-with-parent` does.
#[cfg(unix)]
const FAKE: &str = r#"#!/bin/sh
printf '%s\n' "$*" > "$OUT/args"
echo start >> "$OUT/starts"
IFS= read -r token
printf '%s' "$token" > "$OUT/token"
printf '{"punakyna": "ready", "port": %s}\n' "$FAKE_PORT"
cat > /dev/null
echo stdin >> "$OUT/exits"
"#;

#[cfg(unix)]
fn wait_for(what: impl Fn() -> bool) -> bool {
    let deadline = Instant::now() + Duration::from_secs(5);
    while Instant::now() < deadline {
        if what() {
            return true;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    false
}

#[cfg(unix)]
#[test]
fn punakyna_gets_a_one_run_token_over_stdin_and_leaves_when_it_closes() {
    let dir = tempfile::tempdir().unwrap();
    let (port, requests) = fake_server(vec![(200, ANSWER.into())]);
    let path = script(dir.path(), FAKE);
    let env = [
        ("OUT", dir.path().to_owned()),
        ("FAKE_PORT", PathBuf::from(port.to_string())),
    ];
    let spawned = Server::spawn(&path, &env, Duration::from_secs(5));
    assert!(
        spawned.is_ok(),
        "the fake starts: {:?}",
        spawned.as_ref().err()
    );
    let mut server = spawned.unwrap();
    assert_eq!(
        std::fs::read_to_string(dir.path().join("args")).unwrap(),
        "--serve --port 0 --token-stdin --exit-with-parent\n"
    );
    assert_eq!(
        server.check("Tämä on kirjotus").map(|found| found.len()),
        Ok(1)
    );
    let token = std::fs::read_to_string(dir.path().join("token")).unwrap();
    assert_eq!(token.len(), 64, "32 random bytes");
    assert!(token.chars().all(|c| c.is_ascii_hexdigit()));
    let request = requests.recv_timeout(Duration::from_secs(5)).unwrap();
    assert_eq!(
        request.header("authorization"),
        Some(format!("Bearer {token}").as_str())
    );
    assert!(!dir.path().join("exits").exists(), "stdin stays open");
    drop(server);
    assert_eq!(
        std::fs::read_to_string(dir.path().join("exits")).unwrap(),
        "stdin\n",
        "it left because its stdin closed, not because it was killed"
    );
    // Another start makes another token.
    let (port, _requests) = fake_server(vec![(200, ANSWER.into())]);
    let env = [
        ("OUT", dir.path().to_owned()),
        ("FAKE_PORT", PathBuf::from(port.to_string())),
    ];
    drop(Server::spawn(&path, &env, Duration::from_secs(5)).unwrap());
    let second = std::fs::read_to_string(dir.path().join("token")).unwrap();
    assert_ne!(second, token);
}

#[cfg(unix)]
#[test]
fn punakyna_stops_after_an_idle_period_and_starts_again_when_needed() {
    let dir = tempfile::tempdir().unwrap();
    let (port, _requests) = fake_server(vec![(200, ANSWER.into()), (200, ANSWER.into())]);
    let path = script(dir.path(), FAKE);
    let env = vec![
        ("OUT", dir.path().to_owned()),
        ("FAKE_PORT", PathBuf::from(port.to_string())),
    ];
    let launch: Launch = Arc::new(move || {
        Ok(Box::new(Server::spawn(&path, &env, Duration::from_secs(5))?) as Box<dyn Check>)
    });
    let mut proofreader =
        Proofreader::with_launcher(launch, Arc::new(|| {}), Duration::from_millis(300));
    let lines = |name: &str| {
        std::fs::read_to_string(dir.path().join(name))
            .map(|text| text.lines().count())
            .unwrap_or(0)
    };
    let t0 = Instant::now();
    let text = "Tämä on kirjotus";
    proofreader.frame(true, text, false, t0);
    assert!(frames_until(&mut proofreader, text, t0 + DEBOUNCE, |p| {
        !p.suggestions(text).is_empty()
    }));
    assert_eq!(lines("starts"), 1);
    assert!(wait_for(|| lines("exits") == 1), "stopped when idle");
    let next = "Toinen kirjotus";
    proofreader.frame(true, next, false, t0 + DEBOUNCE * 2);
    assert!(frames_until(
        &mut proofreader,
        next,
        t0 + DEBOUNCE * 3,
        |p| { !p.disabled() && lines("starts") == 2 }
    ));
    // Turning the setting off stops it at once.
    proofreader.frame(false, next, false, t0 + DEBOUNCE * 4);
    assert!(wait_for(|| lines("exits") == 2), "stopped when turned off");
}

#[cfg(unix)]
#[test]
fn a_silent_or_chatty_punakyna_is_given_up_on() {
    let dir = tempfile::tempdir().unwrap();
    let silent = script(dir.path(), "#!/bin/sh\nIFS= read -r token\nexec sleep 30\n");
    let started = Instant::now();
    assert_eq!(
        Server::spawn(&silent, &[], Duration::from_millis(300)).err(),
        Some(Failure::ReadyTimeout)
    );
    assert!(
        started.elapsed() < Duration::from_secs(5),
        "and it is killed"
    );

    let chatty = script(
        dir.path(),
        "#!/bin/sh\necho 'Punakynä kuuntelee'\ncat >/dev/null\n",
    );
    assert_eq!(
        Server::spawn(&chatty, &[], Duration::from_secs(5)).err(),
        Some(Failure::NoReadyLine)
    );
    assert!(matches!(
        Server::spawn(&dir.path().join("missing"), &[], Duration::from_secs(5)).err(),
        Some(Failure::Start(std::io::ErrorKind::NotFound))
    ));
}

/// A file that is there but may not be run is not the program.
#[cfg(unix)]
#[test]
fn only_a_file_this_user_may_run_counts() {
    use std::os::unix::fs::PermissionsExt;
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("punakyna");
    assert!(!is_executable(&file), "missing");
    std::fs::write(&file, "").unwrap();
    for (mode, runs) in [(0o644, false), (0o755, true)] {
        std::fs::set_permissions(&file, std::fs::Permissions::from_mode(mode)).unwrap();
        assert_eq!(is_executable(&file), runs, "{mode:o}");
    }
    assert!(!is_executable(dir.path()), "a folder");
}
