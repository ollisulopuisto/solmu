//! Send Later scheduler calls on their own thread.
//!
//! The scheduler may be reached through a slow SSH tunnel, and each call can
//! take up to the client's 10 s timeout. On the control worker such a call
//! held up opening a chat, so every scheduler call runs here instead, one at
//! a time and in the order the app asked for them: a list asked for after
//! scheduling or cancelling still sees that change.
use super::*;
use crate::scheduler_client::{NOT_CONNECTED, Retried, SchedulerClient};
use std::collections::VecDeque;
use std::sync::mpsc::TryRecvError;

/// Told after a retry that sent nothing. The app translates both.
pub const ALREADY_SENT: &str = "This message had already been sent. It was not sent again.";
pub const SENT_UNCLEAR: &str =
    "Could not tell whether this message was sent. Check the chat before sending it again.";

/// How a failed queue list is reported.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
enum Report {
    /// The list that follows an action: its failure was already shown.
    Silent,
    /// A background refresh: the app asks again later (#701).
    Quiet,
    /// The Scheduled messages dialog: the failure is shown.
    Loud,
}

enum Job {
    List {
        url: String,
        token: String,
        report: Report,
    },
    /// `ScheduledAction` or `ScheduleSend`, run as received.
    Change(Box<Command>),
}

impl From<Command> for Job {
    fn from(command: Command) -> Self {
        match command {
            Command::ListScheduled {
                scheduler_url,
                scheduler_token,
                quiet,
            } => Job::List {
                url: scheduler_url,
                token: scheduler_token,
                report: if quiet { Report::Quiet } else { Report::Loud },
            },
            command => Job::Change(Box::new(command)),
        }
    }
}

/// The scheduler thread. Dropping it lets the thread finish what it was
/// given and waits for it, so a message scheduled just before quitting
/// still reaches the scheduler, as it did when the control worker ran it.
pub(super) struct Worker {
    tx: Option<std::sync::mpsc::Sender<Command>>,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl Worker {
    pub(super) fn new(events: std::sync::mpsc::Sender<Event>, waker: Waker) -> Self {
        let (tx, rx) = std::sync::mpsc::channel::<Command>();
        let thread = std::thread::Builder::new()
            .name("beeper-scheduler".into())
            .spawn(move || serve(rx, events, waker))
            .expect("Beeper scheduler worker");
        Self {
            tx: Some(tx),
            thread: Some(thread),
        }
    }

    /// Takes `ListScheduled`, `ScheduledAction` or `ScheduleSend`.
    pub(super) fn submit(&self, command: Command) {
        if let Some(tx) = &self.tx {
            let _ = tx.send(command);
        }
    }
}

impl Drop for Worker {
    fn drop(&mut self) {
        self.tx.take();
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

fn serve(
    rx: std::sync::mpsc::Receiver<Command>,
    events: std::sync::mpsc::Sender<Event>,
    waker: Waker,
) {
    let emit = |event: Event| {
        if events.send(event).is_ok() {
            waker.wake();
        }
    };
    let mut queue = VecDeque::new();
    // Once the control worker has shut down nobody reads a list, but a
    // change it handed over is still made.
    let mut closed = false;
    loop {
        closed |= receive(&rx, &mut queue);
        let job = match queue.pop_front() {
            Some(job) => job,
            None if closed => return,
            None => match rx.recv() {
                Ok(command) => Job::from(command),
                Err(_) => return,
            },
        };
        match job {
            Job::List { url, token, report } => {
                closed |= receive(&rx, &mut queue);
                let report = absorb_lists(&mut queue, &url, &token, report);
                if closed {
                    continue;
                }
                list(&url, &token, report, &emit);
            }
            Job::Change(command) => {
                if let Some(next) = change(*command, &emit) {
                    queue.push_front(next);
                }
            }
        }
    }
}

/// Makes a change on the scheduler. Returns the list that must follow it.
fn change(command: Command, emit: &dyn Fn(Event)) -> Option<Job> {
    match command {
        Command::ScheduledAction {
            scheduler_url,
            scheduler_token,
            id,
            action,
        } => {
            let result =
                SchedulerClient::new(&scheduler_url, &scheduler_token).and_then(|client| {
                    match action.as_str() {
                        "cancel" => client.cancel(&id),
                        "retry" => {
                            match client.retry(&id)? {
                                Retried::Queued => {}
                                Retried::AlreadySent => emit(Event::Info(ALREADY_SENT.into())),
                                Retried::Unclear => emit(Event::Info(SENT_UNCLEAR.into())),
                            }
                            Ok(())
                        }
                        "send-now" => client.send_now(&id),
                        "skip" => client.skip(&id),
                        "pause" => client.pause(&id),
                        "resume" => client.resume(&id),
                        other => Err(format!("unknown scheduled action {other}")),
                    }
                });
            if let Err(e) = result {
                log::warn!("a scheduled message was not changed: {e}");
                emit(Event::Failed(Failure::ScheduledNotChanged));
            }
            // The list always follows, so the dialog reflects the
            // action's real outcome rather than a hoped-for one.
            Some(Job::List {
                url: scheduler_url,
                token: scheduler_token,
                report: Report::Silent,
            })
        }
        Command::ScheduleSend {
            scheduler_url,
            scheduler_token,
            account,
            chat,
            text,
            due_at,
            quoting,
            replaces,
            repeat,
        } => {
            let result =
                SchedulerClient::new(&scheduler_url, &scheduler_token).and_then(|client| {
                    client.add(
                        &account,
                        &chat,
                        &text,
                        quoting.as_deref(),
                        due_at,
                        replaces.as_deref(),
                        repeat.as_ref(),
                    )
                });
            match result {
                Ok(_) => {
                    emit(Event::ScheduledFor(due_at));
                    emit(Event::ScheduledAccepted);
                }
                Err(e) => {
                    log::warn!("a message was not scheduled: {e}");
                    emit(Event::ScheduleFailed(schedule_failure(&e)));
                }
            }
            None
        }
        // Only the three scheduler commands are submitted. Not logged with
        // its fields: a command can carry message text.
        _ => {
            log::warn!("Scheduler worker ignored an unrelated command");
            None
        }
    }
}

/// Whether the message can be scheduled already, from what the client said.
fn schedule_failure(error: &str) -> Failure {
    let sent = !["invalid scheduler token", "http client", NOT_CONNECTED]
        .iter()
        .any(|start| error.starts_with(start));
    // A request that timed out there may have been carried out.
    let refused = error.starts_with("HTTP 4") && !error.starts_with("HTTP 408");
    match (sent, refused) {
        (false, _) => Failure::ScheduleNotConnected,
        (true, true) => Failure::ScheduleRefused,
        (true, false) => Failure::ScheduleUnclear,
    }
}

/// Moves every command already sent into `queue`; true once the control
/// worker has dropped its end.
fn receive(rx: &std::sync::mpsc::Receiver<Command>, queue: &mut VecDeque<Job>) -> bool {
    loop {
        match rx.try_recv() {
            Ok(command) => queue.push_back(Job::from(command)),
            Err(TryRecvError::Empty) => return false,
            Err(TryRecvError::Disconnected) => return true,
        }
    }
}

/// Lists waiting right behind this one for the same scheduler are answered
/// by it: it starts after all of them were asked for, so it is at least as
/// current. Returns the loudest report among them.
fn absorb_lists(queue: &mut VecDeque<Job>, url: &str, token: &str, mut report: Report) -> Report {
    while let Some(Job::List {
        url: next_url,
        token: next_token,
        report: next,
    }) = queue.front()
        && next_url == url
        && next_token == token
    {
        report = report.max(*next);
        queue.pop_front();
    }
    report
}

fn list(url: &str, token: &str, report: Report, emit: &dyn Fn(Event)) {
    match SchedulerClient::new(url, token).and_then(|client| client.list()) {
        Ok(items) => emit(Event::ScheduledList(items)),
        Err(e) => match report {
            Report::Silent => {}
            Report::Quiet => emit(Event::ScheduledListFailed { quiet: true }),
            Report::Loud => {
                log::warn!("the scheduled messages did not load: {e}");
                emit(Event::Failed(Failure::ScheduledNotLoaded));
                emit(Event::ScheduledListFailed { quiet: false });
            }
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn list(url: &str, report: Report) -> Job {
        Job::List {
            url: url.into(),
            token: String::new(),
            report,
        }
    }

    #[test]
    fn only_lists_right_behind_for_the_same_scheduler_are_absorbed() {
        let mut queue = VecDeque::from([
            list("a", Report::Quiet),
            list("a", Report::Loud),
            list("b", Report::Quiet),
            list("a", Report::Quiet),
        ]);
        assert_eq!(
            absorb_lists(&mut queue, "a", "", Report::Silent),
            Report::Loud
        );
        assert_eq!(queue.len(), 2, "a list for another scheduler stops it");
        let mut queue = VecDeque::from([
            Job::Change(Box::new(Command::Shutdown)),
            list("a", Report::Loud),
        ]);
        assert_eq!(
            absorb_lists(&mut queue, "a", "", Report::Quiet),
            Report::Quiet
        );
        assert_eq!(queue.len(), 2, "a change in between keeps its own list");
    }

    /// Presses Retry against a scheduler giving these answers. Returns what
    /// it was asked, path and body, and what the user is told.
    fn retry(answers: &[(u16, &str)]) -> (Vec<String>, Vec<String>) {
        use std::io::{Read, Write};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let (asked, requests) = std::sync::mpsc::channel();
        let answers: Vec<(u16, String)> = answers.iter().map(|(c, b)| (*c, (*b).into())).collect();
        std::thread::spawn(move || {
            for (code, body) in answers {
                let (mut stream, _) = listener.accept().unwrap();
                let mut request = Vec::new();
                let mut buffer = [0u8; 4096];
                // The body can arrive after the headers.
                while !request.ends_with(b"}") {
                    let read = stream.read(&mut buffer).unwrap();
                    assert!(read > 0, "the request ended early");
                    request.extend_from_slice(&buffer[..read]);
                }
                let request = String::from_utf8(request).unwrap();
                let path = request.split(' ').nth(1).unwrap().to_owned();
                let sent = request.split("\r\n\r\n").nth(1).unwrap().to_owned();
                asked.send(format!("{path} {sent}")).unwrap();
                write!(
                    stream,
                    "HTTP/1.1 {code} X\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}",
                    body.len()
                )
                .unwrap();
            }
        });
        let told = std::cell::RefCell::new(Vec::new());
        let next = change(
            Command::ScheduledAction {
                scheduler_url: url,
                scheduler_token: String::new(),
                id: "a".into(),
                action: "retry".into(),
            },
            &|event| {
                if let Event::Info(text) = event {
                    told.borrow_mut().push(text);
                } else if let Event::Failed(failure) = event {
                    told.borrow_mut()
                        .push(failure.text(crate::i18n::Locale::English));
                }
            },
        );
        assert!(matches!(next, Some(Job::List { .. })));
        (requests.try_iter().collect(), told.into_inner())
    }

    const RETRY: &str = "/v1/scheduled/a/retry {}";
    const CHECK: &str = "/v1/scheduled/a/reconcile {}";

    #[test]
    fn retrying_a_message_that_arrived_does_not_send_it_again() {
        let (asked, told) = retry(&[(409, "{}"), (200, r#"{"reconcile":"found"}"#)]);
        assert_eq!(asked, [RETRY, CHECK]);
        assert_eq!(
            told,
            ["This message had already been sent. It was not sent again."]
        );
    }

    #[test]
    fn retrying_a_message_that_never_arrived_sends_it() {
        let (asked, told) = retry(&[
            (409, "{}"),
            (200, r#"{"reconcile":"not_found","by_sender":true}"#),
            (200, "{}"),
        ]);
        let confirmed = r#"/v1/scheduled/a/retry {"confirm_duplicate":true}"#;
        assert_eq!(asked, [RETRY, CHECK, confirmed]);
        assert!(told.is_empty(), "{told:?}");
    }

    /// A service from before the check looked at the sender says "not found"
    /// of delivered messages too.
    #[test]
    fn an_unclear_check_sends_nothing() {
        for answer in [
            r#"{"reconcile":"not_found"}"#,
            r#"{"reconcile":"unknown"}"#,
            "not json",
        ] {
            let (asked, told) = retry(&[(409, "{}"), (200, answer)]);
            assert_eq!(asked, [RETRY, CHECK], "{answer}");
            assert_eq!(
                told,
                [
                    "Could not tell whether this message was sent. Check the chat before sending it again."
                ]
            );
        }
    }

    #[test]
    fn a_message_may_be_scheduled_only_when_the_request_went_out() {
        for (error, failure) in [
            (
                "scheduler not connected: refused",
                Failure::ScheduleNotConnected,
            ),
            (
                "invalid scheduler token characters",
                Failure::ScheduleNotConnected,
            ),
            ("HTTP 409 Conflict: made-up", Failure::ScheduleRefused),
            ("HTTP 408 Request Timeout: ", Failure::ScheduleUnclear),
            ("HTTP 502 Bad Gateway: ", Failure::ScheduleUnclear),
            ("scheduler unreachable: timed out", Failure::ScheduleUnclear),
            ("response without id", Failure::ScheduleUnclear),
        ] {
            assert_eq!(schedule_failure(error), failure, "{error}");
        }
    }

    /// Any other refusal is told of, and nothing is sent.
    #[test]
    fn a_retry_refused_for_another_reason_says_so() {
        let (asked, told) = retry(&[(409, "first"), (409, "second")]);
        assert_eq!(asked, [RETRY, CHECK]);
        assert_eq!(
            told,
            [Failure::ScheduledNotChanged.text(crate::i18n::Locale::English)]
        );
    }
}
