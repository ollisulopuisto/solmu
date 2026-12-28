//! What the Send Later service answers and remembers when something is wrong:
//! an upstream fault, an unusable request, a refusal.
use solmu::scheduler::{Queue, Reconcile, ScheduledMessage, Send, SendError, State};
use solmu::scheduler_api::{ServerSender, control};
use std::io::{Read, Write};
use std::net::TcpListener;

fn item(id: &str) -> ScheduledMessage {
    ScheduledMessage::new(
        id.into(),
        "account".into(),
        "chat".into(),
        "Synthetic".into(),
        None,
        1_000,
        0,
    )
}

/// What a send leads to when Beeper gives `answer`.
fn sent_against(answer: &str) -> Result<String, SendError> {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let answer = answer.to_owned();
    let server = std::thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        let mut seen = Vec::new();
        let mut chunk = [0u8; 4096];
        while !String::from_utf8_lossy(&seen).contains("Synthetic") {
            let n = stream.read(&mut chunk).unwrap();
            assert!(n > 0, "the request ended early");
            seen.extend_from_slice(&chunk[..n]);
        }
        stream.write_all(answer.as_bytes()).unwrap();
    });
    let result = ServerSender::new(url, "fixture-not-real")
        .unwrap()
        .send(&item("a"));
    server.join().unwrap();
    result
}

fn answer(status: &str) -> String {
    format!("HTTP/1.1 {status}\r\ncontent-length: 2\r\nconnection: close\r\n\r\n{{}}")
}

fn ask(queue: &mut Queue, path: &str, body: &str) -> (u16, String, bool) {
    control(
        queue,
        "POST",
        path,
        body,
        500,
        &|| "new".to_owned(),
        &mut |_, _| Ok(()),
        &mut |_| Reconcile::Unknown,
    )
}

/// A message marked as failed is sent again without a check, so a fault that
/// may have come after the message went out must not be taken for a refusal.
#[test]
fn a_fault_at_beeper_does_not_prove_that_nothing_was_sent() {
    for status in ["400 Bad Request", "404 Not Found", "429 Too Many Requests"] {
        let result = sent_against(&answer(status));
        assert!(
            matches!(result, Err(SendError::Rejected(_))),
            "{status}: {result:?}"
        );
    }
    for status in [
        "408 Request Timeout",
        "500 Internal Server Error",
        "502 Bad Gateway",
        "504 Gateway Timeout",
    ] {
        let result = sent_against(&answer(status));
        assert!(
            matches!(result, Err(SendError::Unknown(_))),
            "{status}: {result:?}"
        );
    }
}

#[test]
fn a_refusal_whose_explanation_is_cut_short_is_still_a_refusal() {
    let result = sent_against(
        "HTTP/1.1 403 Forbidden\r\ncontent-length: 500\r\nconnection: close\r\n\r\nno",
    );
    assert!(matches!(result, Err(SendError::Rejected(_))), "{result:?}");
}

#[test]
fn every_refusal_is_readable_json() {
    let mut queue = Queue::default();
    let mut sent = item("sent");
    sent.state = State::Sent;
    queue.add(sent).unwrap();
    let repeat = r#"{"account_id":"account","chat_id":"chat","text":"Synthetic","due_at":900,"repeat":{"unit":"Year"}}"#;
    for (path, body, expected) in [
        ("/v1/scheduled", "{", 400),
        ("/v1/scheduled", repeat, 400),
        ("/v1/scheduled/missing/cancel", "{}", 409),
        ("/v1/scheduled/missing/reconcile", "{}", 409),
        ("/v1/scheduled/sent/cancel", "{}", 409),
        ("/v1/scheduled/sent/reconcile", "{}", 409),
    ] {
        let (status, answer, changed) = ask(&mut queue, path, body);
        assert_eq!((status, changed), (expected, false), "{path}: {answer}");
        let parsed: Result<serde_json::Value, _> = serde_json::from_str(&answer);
        assert!(
            parsed.is_ok_and(|value| value["error"].is_string()),
            "{path}: {answer}"
        );
    }
}

/// An edit puts a missed message back in the queue, so one that says nothing
/// must not.
#[test]
fn an_edit_that_cannot_be_read_changes_nothing() {
    for body in ["", "{", "{}", r#"{"due_at":"soon"}"#, r#"{"text":7}"#] {
        let mut queue = Queue::default();
        let mut missed = item("a");
        missed.state = State::Missed;
        queue.add(missed).unwrap();
        let (status, answer, changed) = ask(&mut queue, "/v1/scheduled/a/edit", body);
        assert_eq!((status, changed), (400, false), "{body}: {answer}");
        assert_eq!(queue.get("a").unwrap().state, State::Missed, "{body}");
    }
}

#[test]
fn a_message_without_words_or_a_real_time_is_not_queued() {
    let add = |text: &str, due: i64| {
        let mut queue = Queue::default();
        let body = serde_json::json!({
            "account_id": "account", "chat_id": "chat", "text": text, "due_at": due,
        });
        let (status, _, _) = ask(&mut queue, "/v1/scheduled", &body.to_string());
        (status, queue.items.len())
    };
    assert_eq!(add("Synthetic", 900), (200, 1), "positive control");
    assert_eq!(add(" \n", 900), (400, 0), "no words");
    assert_eq!(add("Synthetic", i64::MAX), (400, 0), "no such time");
    let mut queue = Queue::default();
    queue.add(item("a")).unwrap();
    for change in [
        serde_json::json!({"text": " "}),
        serde_json::json!({"due_at": i64::MAX}),
    ] {
        let (status, _, _) = ask(&mut queue, "/v1/scheduled/a/edit", &change.to_string());
        assert_eq!(status, 400, "{change}");
    }
    let kept = queue.get("a").unwrap();
    assert_eq!((kept.text.as_str(), kept.due_at), ("Synthetic", 1_000));
}
