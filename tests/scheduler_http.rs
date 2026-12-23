//! Real scheduler subprocess and loopback HTTP, synthetic empty queue only.
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

struct Daemon(Child);

impl Drop for Daemon {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn health(address: std::net::SocketAddr, token: &str) -> String {
    health_after(address, token, Duration::ZERO)
}

/// A request that is written `pause` after the connection is made.
fn health_after(address: std::net::SocketAddr, token: &str, pause: Duration) -> String {
    let mut stream = TcpStream::connect_timeout(&address, Duration::from_secs(2)).unwrap();
    stream
        .set_read_timeout(Some(Duration::from_secs(2)))
        .unwrap();
    std::thread::sleep(pause);
    write!(
        stream,
        "GET /v1/health HTTP/1.1\r\nHost: localhost\r\nAuthorization: Bearer {token}\r\nConnection: close\r\n\r\n"
    )
    .unwrap();
    let mut response = String::new();
    stream
        .read_to_string(&mut response)
        .expect("idle scheduler must answer within two seconds, not wait for its delivery tick");
    response
}

#[test]
fn control_http_remains_responsive_between_long_delivery_ticks() {
    let directory = tempfile::tempdir().unwrap();
    let queue = directory.path().join("scheduled.json");
    let reserve = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = reserve.local_addr().unwrap();
    // No upstream accepts requests. An empty queue must not need Beeper.
    let upstream = TcpListener::bind("127.0.0.1:0").unwrap();
    drop(reserve);
    let mut daemon = Daemon(
        Command::new(env!("CARGO_BIN_EXE_solmu-scheduler"))
            .env("SOLMU_LISTEN", address.to_string())
            .env("SOLMU_QUEUE_PATH", &queue)
            .env("SOLMU_TICK_SECS", "60")
            .env("SOLMU_CONTROL_TOKEN", "fixture-control-not-real")
            .env("BEEPER_ACCESS_TOKEN", "fixture-beeper-not-real")
            .env(
                "BEEPER_BASE_URL",
                format!("http://{}", upstream.local_addr().unwrap()),
            )
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap(),
    );
    let start = Instant::now();
    while !queue.exists() {
        assert!(daemon.0.try_wait().unwrap().is_none(), "scheduler exited");
        assert!(start.elapsed() < Duration::from_secs(10), "startup timeout");
        std::thread::sleep(Duration::from_millis(20));
    }
    // Let the first empty tick finish so the request lands between ticks.
    std::thread::sleep(Duration::from_millis(300));
    let before = std::fs::read(&queue).unwrap();
    let response = health(address, "fixture-control-not-real");
    assert!(response.starts_with("HTTP/1.1 200 OK"), "{response}");
    assert!(response.contains(r#"{"ok":true}"#), "{response}");
    // The request may arrive well after its connection, as from a busy app.
    let late = health_after(
        address,
        "fixture-control-not-real",
        Duration::from_millis(400),
    );
    assert!(late.starts_with("HTTP/1.1 200 OK"), "{late}");
    std::thread::sleep(Duration::from_millis(300));
    let denied = health(address, "wrong-fixture-token");
    assert!(denied.starts_with("HTTP/1.1 403 Forbidden"), "{denied}");
    assert_eq!(std::fs::read(queue).unwrap(), before);
}
