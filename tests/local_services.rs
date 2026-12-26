//! Requests to a service on this computer stay on this computer, whatever
//! proxy the environment names for the internet.

use std::io::{Read, Write};
use std::net::{SocketAddr, TcpListener};
use std::process::Command;
use std::sync::mpsc::{Receiver, channel};
use std::time::Duration;

/// Set for the copy of this program that has a proxy in its environment.
const WITH_PROXY: &str = "SOLMU_TEST_WITH_PROXY";

/// Answers every request with `body`, and tells the first line of each.
fn answering(body: &'static str) -> (SocketAddr, Receiver<String>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap();
    let (heard, lines) = channel();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let mut stream = stream.unwrap();
            let mut request = [0u8; 4096];
            let read = stream.read(&mut request).unwrap_or(0);
            let text = String::from_utf8_lossy(&request[..read]).into_owned();
            let _ = heard.send(text.lines().next().unwrap_or_default().to_owned());
            let _ = write!(
                stream,
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
        }
    });
    (address, lines)
}

/// Runs `check` in a program of its own, a copy of the test called `name`, with
/// a proxy for everything in its environment, and makes sure that the proxy
/// hears nothing.
fn beside_a_proxy(name: &str, check: impl FnOnce()) {
    if std::env::var_os(WITH_PROXY).is_some() {
        check();
        return;
    }
    let (proxy, heard) = answering("[]");
    let mut again = Command::new(std::env::current_exe().unwrap());
    again.args(["--exact", name, "--nocapture"]);
    for name in ["HTTP_PROXY", "http_proxy", "ALL_PROXY", "all_proxy"] {
        again.env(name, format!("http://{proxy}"));
    }
    for name in ["NO_PROXY", "no_proxy"] {
        again.env_remove(name);
    }
    let output = again.env(WITH_PROXY, "1").output().unwrap();
    let said = String::from_utf8_lossy(&output.stdout);
    assert!(
        heard.try_recv().is_err(),
        "the proxy heard of a local request"
    );
    assert!(output.status.success(), "{said}");
    assert!(said.contains("1 passed"), "{name} did not run: {said}");
}

#[test]
fn send_later_requests_do_not_go_through_a_proxy() {
    beside_a_proxy("send_later_requests_do_not_go_through_a_proxy", || {
        let (service, heard) = answering("[]");
        let client = solmu::scheduler_client::SchedulerClient::new(
            &format!("http://{service}"),
            "synthetic",
        )
        .unwrap();
        assert_eq!(client.list().map(|queue| queue.len()), Ok(0));
        let line = heard.recv_timeout(Duration::from_secs(5)).unwrap();
        assert_eq!(line, "GET /v1/scheduled HTTP/1.1");
    });
}

#[test]
fn scheduled_messages_do_not_go_through_a_proxy() {
    beside_a_proxy("scheduled_messages_do_not_go_through_a_proxy", || {
        let (beeper, heard) = answering(r#"{"pendingMessageID":"synthetic"}"#);
        let mut sender =
            solmu::scheduler_api::ServerSender::new(format!("http://{beeper}"), "synthetic")
                .unwrap();
        sender.send_api_text("chat", "Synthetic");
        let line = heard.recv_timeout(Duration::from_secs(5)).unwrap();
        assert_eq!(line, "POST /v1/chats/chat/messages HTTP/1.1");
    });
}
