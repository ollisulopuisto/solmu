//! Attachments download side by side. The made-up Beeper holds a transfer open
//! until the test lets it go on, so no test depends on how fast anything is.

use std::collections::HashSet;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::PathBuf;
use std::sync::mpsc::{Receiver, channel};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

use solmu::backend::beeper::{self, BeeperConfig};
use solmu::backend::{Command, Event, Waker};
use solmu::paths::{AccountDirs, AppDirs};

const MIB: usize = 1024 * 1024;
/// How long to wait for something that must happen.
const PATIENCE: Duration = Duration::from_secs(30);

/// What the made-up Beeper was asked for, and what it holds back.
#[derive(Default)]
struct State {
    /// The files asked for, in order.
    asked: Vec<String>,
    /// Files of which only the first half is sent.
    held: HashSet<String>,
}

#[derive(Clone, Default)]
struct Server(Arc<(Mutex<State>, Condvar)>);

impl Server {
    fn hold(&self, file: &str) {
        self.0.0.lock().unwrap().held.insert(file.into());
    }

    fn release(&self, file: &str) {
        self.0.0.lock().unwrap().held.remove(file);
        self.0.1.notify_all();
    }

    fn asked(&self, file: &str) -> usize {
        let state = self.0.0.lock().unwrap();
        state.asked.iter().filter(|asked| *asked == file).count()
    }

    /// Waits until `count` of the files with this start were asked for.
    fn wait_for(&self, start: &str, count: usize) {
        let begun = Instant::now();
        let mut state = self.0.0.lock().unwrap();
        while state.asked.iter().filter(|a| a.starts_with(start)).count() < count {
            assert!(
                begun.elapsed() < PATIENCE,
                "{count} of {start} were not asked for"
            );
            state = self
                .0
                .1
                .wait_timeout(state, Duration::from_millis(100))
                .unwrap()
                .0;
        }
    }

    fn serve(&self, stream: &mut TcpStream) {
        let mut head = Vec::new();
        let mut byte = [0];
        while !head.ends_with(b"\r\n\r\n") && matches!(stream.read(&mut byte), Ok(1)) {
            head.push(byte[0]);
        }
        let head = String::from_utf8_lossy(&head).into_owned();
        let path = head.split(' ').nth(1).unwrap_or_default();
        // A file's name ends with its size in MiB; without one it is small.
        if let Some(file) = path.strip_prefix("/v1/assets/serve?url=mxc%3A%2F%2Fmade.up%2F") {
            {
                self.0.0.lock().unwrap().asked.push(file.into());
                self.0.1.notify_all();
            }
            let size: Option<usize> = file.rsplit('-').next().and_then(|n| n.parse().ok());
            let body = match (file, size) {
                ("face", _) => png(),
                (_, Some(size)) => vec![7u8; size * MIB],
                _ => file.as_bytes().to_vec(),
            };
            let _ = write!(
                stream,
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                body.len()
            );
            let (first, rest) = body.split_at(body.len() / 2);
            let _ = stream.write_all(first);
            let _ = stream.flush();
            let state = self.0.0.lock().unwrap();
            drop(
                self.0
                    .1
                    .wait_while(state, |state| state.held.contains(file))
                    .unwrap(),
            );
            let _ = stream.write_all(rest);
            return;
        }
        let body = if path.starts_with("/v1/accounts") {
            "[]".to_owned()
        } else if let Some((_, file)) = path.split_once("/messages/") {
            let kind = if file.starts_with("video") {
                ("video", "video/mp4")
            } else {
                ("img", "image/png")
            };
            format!(
                r#"{{"id":"{file}","attachments":[{{"type":"{}","id":"mxc://made.up/{file}","mimeType":"{}"}}]}}"#,
                kind.0, kind.1
            )
        } else if path.starts_with("/v1/chats?") {
            r#"{"items":[{"id":"chat","accountID":"a","network":"Signal","title":"Made up","type":"group","imgURL":"mxc://made.up/face","participants":{"items":[]}}],"hasMore":false}"#.to_owned()
        } else {
            r#"{"items":[],"hasMore":false}"#.to_owned()
        };
        let _ = write!(
            stream,
            "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        );
    }
}

fn png() -> Vec<u8> {
    let mut bytes = Vec::new();
    image::DynamicImage::new_rgb8(4, 4)
        .write_to(
            &mut std::io::Cursor::new(&mut bytes),
            image::ImageFormat::Png,
        )
        .unwrap();
    bytes
}

struct Client {
    server: Server,
    commands: tokio::sync::mpsc::UnboundedSender<Command>,
    events: Receiver<Event>,
    worker: std::thread::JoinHandle<()>,
    dirs: AccountDirs,
    _root: tempfile::TempDir,
}

impl Client {
    fn new() -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let config = BeeperConfig {
            base_url: format!("http://{}", listener.local_addr().unwrap()),
            token: "made-up".into(),
        };
        let server = Server::default();
        let serving = server.clone();
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let (server, mut stream) = (serving.clone(), stream.unwrap());
                std::thread::spawn(move || server.serve(&mut stream));
            }
        });
        let root = tempfile::tempdir().unwrap();
        let dirs = AppDirs::under(root.path()).as_account();
        beeper::set_cache_budget(&dirs, 16).unwrap();
        let (event_tx, events) = channel();
        let (commands, command_rx) = tokio::sync::mpsc::unbounded_channel();
        let account = dirs.clone();
        let worker = std::thread::spawn(move || {
            beeper::run(config, account, event_tx, command_rx, Waker::default());
        });
        let client = Self {
            server,
            commands,
            events,
            worker,
            dirs,
            _root: root,
        };
        client.wait("the chat list", |event| {
            matches!(event, Event::Chats(_)).then_some(())
        });
        client
    }

    fn send(&self, command: Command) {
        self.commands.send(command).unwrap();
    }

    fn click(&self, message: &str) {
        self.send(Command::Download {
            manual: true,
            card: None,
            chat: "chat".into(),
            message: message.into(),
        });
    }

    fn wait<T>(&self, what: &str, mut wanted: impl FnMut(Event) -> Option<T>) -> T {
        let begun = Instant::now();
        loop {
            let left = PATIENCE.saturating_sub(begun.elapsed());
            let event = self
                .events
                .recv_timeout(left)
                .unwrap_or_else(|_| panic!("{what} did not come"));
            if let Some(found) = wanted(event) {
                return found;
            }
        }
    }

    /// The next finished download: its message, and its file if it has one.
    fn finished(&self, what: &str) -> (String, Option<PathBuf>) {
        self.wait(what, |event| match event {
            Event::Media {
                message, result, ..
            } => Some((message, result.ok())),
            _ => None,
        })
    }

    fn quit(self) {
        self.commands.send(Command::Shutdown).unwrap();
        self.worker.join().unwrap();
    }
}

#[test]
fn a_picture_does_not_wait_for_a_long_video() {
    let client = Client::new();
    client.server.hold("video-9");
    client.click("video-9");
    client.server.wait_for("video", 1);
    client.click("picture");
    let (first, file) = client.finished("the picture");
    assert_eq!(first, "picture");
    assert_eq!(std::fs::read(file.unwrap()).unwrap(), b"picture");
    client.server.release("video-9");
    let (second, file) = client.finished("the video");
    assert_eq!(second, "video-9");
    assert_eq!(file.unwrap().metadata().unwrap().len(), 9 * MIB as u64);
    client.quit();
}

/// However many long videos were asked for first, a picture still comes.
#[test]
fn many_long_videos_leave_room_for_pictures() {
    let client = Client::new();
    beeper::set_cache_budget(&client.dirs, 256).unwrap();
    for n in 0..8 {
        let video = format!("video-{n}-9");
        client.server.hold(&video);
        client.click(&video);
    }
    client.server.wait_for("video", 1);
    for n in 0..5 {
        let picture = format!("picture-of-{n}x");
        client.click(&picture);
        assert_eq!(client.finished("the picture").0, picture);
    }
    for n in 0..8 {
        client.server.release(&format!("video-{n}-9"));
    }
    let videos: HashSet<String> = (0..8).map(|_| client.finished("a video").0).collect();
    assert_eq!(videos.len(), 8);
    client.quit();
}

#[test]
fn a_profile_picture_does_not_wait_for_a_long_video() {
    let client = Client::new();
    client.server.hold("video-9");
    client.click("video-9");
    client.server.wait_for("video", 1);
    client.send(Command::FetchAvatar {
        id: "chat".into(),
        full: false,
    });
    let path = client.wait("the profile picture", |event| match event {
        Event::Avatar { path, .. } => Some(path),
        _ => None,
    });
    assert!(path.unwrap().is_file());
    client.server.release("video-9");
    client.quit();
}

#[test]
fn a_file_that_is_there_is_not_asked_for_again() {
    let client = Client::new();
    client.click("picture");
    let first = client.finished("the picture").1.unwrap();
    client.click("picture");
    let second = client.finished("the picture again").1.unwrap();
    assert_eq!(first, second);
    assert_eq!(client.server.asked("picture"), 1);
    client.quit();
}

/// "Clear…" in Settings does not wait for a download, and does not take the
/// file away from under it.
#[test]
fn clearing_the_cache_spares_the_file_on_its_way() {
    let client = Client::new();
    client.click("picture");
    let picture = client.finished("the picture").1.unwrap();
    client.server.hold("video-9");
    client.click("video-9");
    client.server.wait_for("video", 1);
    client.send(Command::ClearMediaCache { token: 1 });
    let cleared = client.wait("the cleared cache", |event| match event {
        Event::StorageStats { cleared, .. } => Some(cleared),
        _ => None,
    });
    assert!(cleared);
    assert!(!picture.exists());
    client.server.release("video-9");
    let video = client.finished("the video").1.expect("the video is whole");
    assert_eq!(video.metadata().unwrap().len(), 9 * MIB as u64);
    client.quit();
}

/// Two files that fit in the cache one at a time both come, one after the
/// other, and the cache never holds more than its limit.
#[test]
fn files_that_do_not_fit_together_take_turns() {
    let client = Client::new();
    client.click("video-a-10");
    client.click("video-b-10");
    let mut came: Vec<String> = Vec::new();
    for _ in 0..2 {
        let (message, file) = client.finished("a video");
        assert!(file.is_some(), "{message} came");
        came.push(message);
        let held: u64 = std::fs::read_dir(client.dirs.media_cache_dir())
            .unwrap()
            .filter_map(|entry| entry.unwrap().metadata().ok())
            .map(|meta| meta.len())
            .sum();
        assert!(held <= 16 * MIB as u64, "{held} bytes in the cache");
    }
    came.sort();
    assert_eq!(came, ["video-a-10", "video-b-10"]);
    client.quit();
}

/// A click while the same file is on its way takes that file. It is small
/// enough for every worker, so none passes it on and asks twice.
#[test]
fn a_file_asked_for_twice_is_fetched_once() {
    let client = Client::new();
    client.server.hold("video-7");
    client.click("video-7");
    client.server.wait_for("video", 1);
    client.click("video-7");
    client.click("picture");
    client.server.release("video-7");
    let mut files = Vec::new();
    for _ in 0..3 {
        let (message, file) = client.finished("a file");
        if message == "video-7" {
            files.push(file.expect("both get the file"));
        }
    }
    assert_eq!(files.len(), 2);
    assert_eq!(files[0], files[1]);
    assert_eq!(client.server.asked("video-7"), 1);
    client.quit();
}

#[test]
fn quitting_does_not_wait_for_a_download() {
    let client = Client::new();
    client.server.hold("video-7");
    client.click("video-9");
    client.server.wait_for("video", 1);
    let server = client.server.clone();
    client.quit();
    server.release("video-9");
}
