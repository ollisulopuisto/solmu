//! Bounded metadata-only history for the shared-items panel.
use super::*;

fn collect(
    chat: &str,
    mut fetch: impl FnMut(Option<&str>) -> Result<Page<BeeperMessage>, String>,
) -> Result<crate::model::ChatMedia, String> {
    let mut cursor = None;
    let mut seen = HashSet::new();
    let mut ids = HashSet::new();
    let mut rows = Vec::new();
    let mut incomplete = true;
    for _ in 0..10 {
        let page = fetch(cursor.as_deref())?;
        let next = history_cursor(
            page.oldest_cursor.as_deref(),
            cursor.as_deref(),
            page.has_more,
        )?;
        if page.has_more && next.as_ref().is_some_and(|c| !seen.insert(c.clone())) {
            return Err("Shared-items history cursor repeated".into());
        }
        let mut row_cap_hit = false;
        for wire in page.items {
            if !wire.chat_id.is_empty() && wire.chat_id != chat {
                return Err("Shared-items history did not match the requested chat".into());
            }
            // Newest occurrence wins, including a deleted/hidden tombstone.
            if !ids.insert(wire.id.clone()) || wire.is_hidden || wire.is_deleted {
                continue;
            }
            rows.extend(map_messages(&wire, chat));
            if rows.len() >= 20_000 {
                row_cap_hit = true;
                break;
            }
        }
        incomplete = page.has_more || row_cap_hit;
        cursor = next;
        if !incomplete || rows.len() >= 20_000 {
            break;
        }
    }
    let mut listing =
        crate::model::ChatMedia::collect(chat.into(), rows, crate::model::MEDIA_LIST_LIMIT);
    listing.history_incomplete = incomplete;
    Ok(listing)
}

pub(super) fn worker(
    api: Api,
    events: std::sync::mpsc::Sender<Event>,
    waker: Waker,
) -> std::sync::mpsc::SyncSender<(ChatId, u64)> {
    let (tx, rx) = std::sync::mpsc::sync_channel::<(ChatId, u64)>(1);
    std::thread::Builder::new()
        .name("beeper-shared-items".into())
        .spawn(move || {
            while let Ok((chat, request)) = rx.recv() {
                let result = collect(&chat, |cursor| {
                    api.list_messages(&chat, cursor, cursor.map(|_| "before"))
                });
                if events.send(Event::ChatShared { request, result }).is_err() {
                    break;
                }
                waker.wake();
            }
        })
        .expect("Beeper shared-items worker");
    tx
}

#[cfg(test)]
mod tests {
    use super::*;
    fn page(
        chat: &str,
        id: &str,
        kind: &str,
        cursor: Option<&str>,
        more: bool,
    ) -> Page<BeeperMessage> {
        serde_json::from_value(serde_json::json!({
            "items": [{ "id": id, "chatID": chat, "timestamp": "2026-11-11T10:00:00Z",
                "attachments": [{ "id": id, "type": kind, "mimeType": if kind == "audio" { "audio/ogg" } else { "image/png" }, "srcURL":"mxc://example/test" }],
                "type": if kind == "audio" { "AUDIO" } else { "IMAGE" } }],
            "hasMore": more, "oldestCursor": cursor
        })).unwrap()
    }
    #[test]
    fn lists_audio_and_images_and_returns_completion_without_downloading() {
        let mut pages = vec![
            page("c", "photo", "img", Some("older"), true),
            page("c", "voice", "audio", None, false),
        ]
        .into_iter();
        let result = collect("c", |_| Ok(pages.next().unwrap())).unwrap();
        assert_eq!(result.media.len(), 1);
        assert_eq!(result.voice.len(), 1);
        assert!(!result.history_incomplete);
        assert!(result.voice[0].content.media().unwrap().path.is_none());
    }
    #[test]
    fn a_received_document_lists_its_name_without_invisible_characters() {
        let page: Page<BeeperMessage> = serde_json::from_value(serde_json::json!({
            "items": [{ "id": "m", "chatID": "c", "timestamp": "2026-11-11T10:00:00Z", "type": "FILE",
                "attachments": [{ "id": "mxc://example/file", "type": "unknown",
                    "fileName": "invoice\u{202e}fdp.zip" }] }],
            "hasMore": false
        }))
        .unwrap();
        let mut page = Some(page);
        let result = collect("c", |_| Ok(page.take().unwrap())).unwrap();
        assert!(matches!(
            &result.docs[0].content,
            Content::Document { file_name, .. } if file_name == "invoicefdp.zip"
        ));
    }
    #[test]
    fn a_downloaded_attachment_is_marked_as_coming_from_outside() {
        use std::io::{Read, Write};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let base_url = format!("http://{}", listener.local_addr().unwrap());
        let server = std::thread::spawn(move || {
            for body in [
                r#"{"id":"m","attachments":[{"type":"file","id":"mxc://example/file","fileName":"notes.pdf"}]}"#,
                "fixture",
            ] {
                let (mut stream, _) = listener.accept().unwrap();
                let _ = stream.read(&mut [0u8; 4096]).unwrap();
                write!(
                    stream,
                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                )
                .unwrap();
            }
        });
        let api = Api::new(&BeeperConfig {
            base_url,
            token: "test".into(),
        })
        .unwrap();
        let root = tempfile::tempdir().unwrap();
        let dirs = crate::paths::AppDirs::under(root.path()).as_account();
        crate::safety::MARKED.with_borrow_mut(Vec::clear);
        let path = api.download_media("c", "m", &dirs, true).unwrap();
        server.join().unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), b"fixture");
        assert_eq!(crate::safety::MARKED.with_borrow(Vec::len), 1);
    }
    #[test]
    fn bounded_scan_reports_partial_history_and_rejects_bad_scope_or_cursor() {
        let mut calls = 0;
        let result = collect("c", |_| {
            calls += 1;
            Ok(page(
                "c",
                &format!("m{calls}"),
                "img",
                Some(&calls.to_string()),
                true,
            ))
        })
        .unwrap();
        assert_eq!(calls, 10);
        assert!(result.history_incomplete);
        assert!(collect("c", |_| Ok(page("elsewhere", "x", "img", None, false))).is_err());
        assert!(collect("c", |_| Ok(page("c", "x", "img", Some("same"), true))).is_err());
        assert!(collect("c", |_| Err("offline".into())).is_err());
    }
}
