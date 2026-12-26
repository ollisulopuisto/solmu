//! A file that is too large to download says so: which limit it is over, and
//! how large both are. The sizes are not taken for an error code.

use std::io::{Read, Write};
use std::net::TcpListener;
use std::sync::mpsc::channel;
use std::time::{Duration, Instant};

use solmu::app::App;
use solmu::backend::beeper::{self, BeeperConfig};
use solmu::backend::{Command, Event, Waker};
use solmu::model::{Chat, Content, Delivery, Media, MediaState, Message};
use solmu::paths::AppDirs;

const MIB: u64 = 1024 * 1024;

/// What the made-up Beeper tells of its one picture.
#[derive(Clone, Copy)]
struct File {
    /// The size its message names; 0 when it names none.
    declared: u64,
    /// The size the download starts with; `None` when it names none and just
    /// keeps coming.
    sent: Option<u64>,
}

fn made_up_beeper(file: File) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let mut stream = stream.unwrap();
            let mut head = Vec::new();
            let mut byte = [0];
            while !head.ends_with(b"\r\n\r\n") && matches!(stream.read(&mut byte), Ok(1)) {
                head.push(byte[0]);
            }
            let head = String::from_utf8_lossy(&head).into_owned();
            if head.starts_with("GET /v1/assets/serve") {
                let length = file
                    .sent
                    .map_or(String::new(), |size| format!("Content-Length: {size}\r\n"));
                let _ = write!(
                    stream,
                    "HTTP/1.1 200 OK\r\n{length}Connection: close\r\n\r\n"
                );
                while file.sent.is_none() && stream.write_all(&[7; 65536]).is_ok() {}
                continue;
            }
            let body = if head.starts_with("GET /v1/accounts") {
                "[]".to_owned()
            } else if head.contains("/messages/picture") {
                format!(
                    r#"{{"id":"picture","attachments":[{{"type":"img","id":"mxc://made.up/picture","mimeType":"image/png","fileSize":{}}}]}}"#,
                    file.declared
                )
            } else {
                r#"{"items":[],"hasMore":false}"#.to_owned()
            };
            let _ = write!(
                stream,
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
        }
    });
    url
}

fn frame(app: &mut App, ctx: &egui::Context, time: f64, events: Vec<egui::Event>) -> Vec<String> {
    fn texts(shape: &egui::Shape, into: &mut Vec<String>) {
        match shape {
            egui::Shape::Text(text) => into.push(text.galley.job.text.clone()),
            egui::Shape::Vec(shapes) => shapes.iter().for_each(|shape| texts(shape, into)),
            _ => {}
        }
    }
    let mut output = ctx.run_ui(
        egui::RawInput {
            time: Some(time),
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(1180.0, 780.0),
            )),
            events,
            ..Default::default()
        },
        |ui| {
            let ctx = ui.ctx().clone();
            app.background_frame(&ctx);
            app.frame_ui(ui);
        },
    );
    output.textures_delta.clear();
    let mut found = Vec::new();
    for shape in &output.shapes {
        texts(&shape.shape, &mut found);
    }
    found
}

/// Asks for the picture with a click, and returns the window that was told of
/// the failure and what it says.
fn refused(file: File, cache_mib: u64) -> (tempfile::TempDir, App, egui::Context, String) {
    let root = tempfile::tempdir().unwrap();
    let dirs = AppDirs::under(root.path());
    beeper::set_cache_budget(&dirs.as_account(), cache_mib).unwrap();
    let config = BeeperConfig {
        base_url: made_up_beeper(file),
        token: "made-up".into(),
    };
    let (event_tx, events) = channel();
    let (commands, command_rx) = tokio::sync::mpsc::unbounded_channel();
    let account = dirs.as_account();
    let worker = std::thread::spawn(move || {
        beeper::run(config, account, event_tx, command_rx, Waker::default());
    });
    commands
        .send(Command::Download {
            manual: true,
            card: None,
            chat: "chat".into(),
            message: "picture".into(),
        })
        .unwrap();
    let start = Instant::now();
    let failure = loop {
        match events.recv_timeout(Duration::from_secs(1)) {
            Ok(event @ Event::Media { .. }) => break event,
            _ => assert!(start.elapsed() < Duration::from_secs(60), "no answer"),
        }
    };
    commands.send(Command::Shutdown).unwrap();
    worker.join().unwrap();

    let (mut app, window) = App::headless(dirs, Default::default());
    app.chats = vec![Chat::new("chat".into(), "Synthetic chat".into())];
    let conversation = app.conversations.entry("chat".into()).or_default();
    conversation.messages = vec![Message {
        id: "picture".into(),
        chat: "chat".into(),
        sender: "sender".into(),
        sender_name: None,
        from_me: false,
        timestamp: 1_700_000_000,
        history_order: None,
        content: Content::Image {
            caption: None,
            media: Media {
                mime: "image/png".into(),
                size: file.declared,
                width: Some(400),
                height: Some(300),
                album: None,
                path: None,
                state: MediaState::Downloading,
            },
            motion: None,
        },
        status: Delivery::None,
        delivered_at: None,
        read_at: None,
        quoted: None,
        reactions: Vec::new(),
        edited: false,
        mentions: Vec::new(),
        forwarded: false,
        thumbnail: None,
        refused: false,
    }];
    conversation.complete = true;
    conversation.requested = true;
    app.open_chat = Some("chat".into());
    let ctx = egui::Context::default();
    app.attach(&ctx);
    window.send(failure).unwrap();
    for n in 0..8 {
        frame(&mut app, &ctx, f64::from(n), Vec::new());
    }
    let told = match &app.conversations["chat"].messages[0].content {
        Content::Image { media, .. } => match &media.state {
            MediaState::Failed(told) => told.clone(),
            other => panic!("the picture did not fail: {other:?}"),
        },
        _ => unreachable!(),
    };
    (root, app, ctx, told)
}

#[test]
fn a_file_over_the_cache_limit_names_that_setting_and_both_sizes() {
    let known = File {
        declared: 20 * MIB,
        sent: Some(20 * MIB),
    };
    assert_eq!(
        refused(known, 16).3,
        "This file is 20 MiB, more than “Cache limit” in Settings allows (16 MiB)"
    );
    // The size happens to hold the number of an error that means "gone".
    let unlucky = File {
        declared: 403 * MIB + 1,
        sent: Some(403 * MIB + 1),
    };
    assert_eq!(
        refused(unlucky, 16).3,
        "This file is 403.1 MiB, more than “Cache limit” in Settings allows (16 MiB)"
    );
    let unknown = File {
        declared: 0,
        sent: None,
    };
    assert_eq!(
        refused(unknown, 16).3,
        "This file is larger than “Cache limit” in Settings allows (16 MiB)"
    );
}

#[test]
fn a_file_over_the_limit_of_solmu_itself_names_that_one() {
    let file = File {
        declared: 0,
        sent: Some(501 * MIB),
    };
    assert_eq!(
        refused(file, 4096).3,
        "This file is larger than 500 MiB, the most that Solmu downloads"
    );
}

#[test]
fn a_picture_that_did_not_download_says_why_under_the_pointer() {
    let file = File {
        declared: 20 * MIB,
        sent: Some(20 * MIB),
    };
    let (_root, mut app, ctx, told) = refused(file, 16);
    let bubble = ctx
        .data(|data| {
            data.get_temp::<egui::Rect>(
                solmu::ui::conversation::bubble_id("chat", "picture").with("rect"),
            )
        })
        .expect("the picture is on screen");
    let mut seen = Vec::new();
    for n in 0..6 {
        let at = bubble.center() + egui::vec2(f32::from(n == 0), 0.0);
        let moved = if n < 2 {
            vec![egui::Event::PointerMoved(at)]
        } else {
            Vec::new()
        };
        seen = frame(&mut app, &ctx, 10.0 + f64::from(n), moved);
    }
    assert!(
        seen.iter().any(|text| text.contains(&told)),
        "no tooltip says “{told}”: {seen:?}"
    );
}
