// Harness stub: the portable harness has no updater. Real: solmu
// src/backend/update_commands.rs.
use super::{Command, Event, Waker};

pub(crate) fn spawn(
    _command: Command,
    _events: &std::sync::mpsc::Sender<Event>,
    _waker: &Waker,
) -> Option<std::thread::JoinHandle<()>> {
    None
}
