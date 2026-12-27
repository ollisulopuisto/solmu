//! Attachment downloads, a few side by side.
//!
//! One thread used to fetch every attachment, and it kept the media cache
//! locked from its first request to the last byte. A long video then held up
//! every other picture, and the avatars, which are kept in the same folder.
//! Now some threads take the requests from one queue ([`Pool`]), and the cache
//! is locked only while room is set aside or files are deleted or renamed
//! ([`Cache`]).
use super::*;
use crate::model::LINK_PICTURE;
use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};

/// Threads that download. More would add load on Beeper and its tunnel, and
/// each transfer would get a smaller share of the same line.
const WORKERS: usize = 4;
/// One worker leaves files larger than this to the others. However many long
/// videos are on their way, pictures still come.
const LONG: u64 = 8 * 1024 * 1024;

/// A download that was asked for.
#[derive(Clone)]
pub(super) struct Job {
    pub(super) manual: bool,
    pub(super) card: Option<usize>,
    pub(super) chat: ChatId,
    pub(super) message: String,
    /// Found to be larger than [`LONG`].
    pub(super) long: bool,
}

/// The downloads no worker has taken yet.
#[derive(Default)]
struct Queue {
    waiting: VecDeque<Job>,
    closed: bool,
}

impl Queue {
    const LIMIT: usize = 256;

    /// Queues the job, clicks before automatic ones. Hands back a job that has
    /// no place, which must be reported as failed.
    fn add(&mut self, job: Job) -> Option<Job> {
        if let Some(index) = self.waiting.iter().position(|waiting| {
            (&waiting.chat, &waiting.message, waiting.card) == (&job.chat, &job.message, job.card)
        }) {
            // A click upgrades an automatic request, including the permission
            // to download media which automatic-download settings may forbid.
            if !job.manual || self.waiting[index].manual {
                return None;
            }
            self.waiting.remove(index);
        } else if self.waiting.len() >= Self::LIMIT {
            // Keep accepted automatic work in FIFO order; a new click may
            // replace one automatic job, but never another accepted click.
            let last = self.waiting.iter().rposition(|waiting| !waiting.manual);
            let Some(index) = last.filter(|_| job.manual) else {
                return Some(job);
            };
            let displaced = self.waiting.remove(index);
            self.insert(job);
            return displaced;
        }
        self.insert(job);
        None
    }

    fn insert(&mut self, job: Job) {
        let automatic = self.waiting.iter().position(|waiting| !waiting.manual);
        let index = automatic.filter(|_| job.manual);
        self.waiting
            .insert(index.unwrap_or(self.waiting.len()), job);
    }

    /// The next job; with `short`, the next that is not known to be long.
    fn take(&mut self, short: bool) -> Option<Job> {
        let index = self.waiting.iter().position(|job| !(short && job.long))?;
        self.waiting.remove(index)
    }
}

#[derive(Default)]
struct Shared {
    queue: Mutex<Queue>,
    ready: Condvar,
}

impl Shared {
    fn lock(&self) -> MutexGuard<'_, Queue> {
        self.queue.lock().unwrap_or_else(|p| p.into_inner())
    }

    /// Waits for a job. `None` when the pool is gone.
    fn next(&self, short: bool) -> Option<Job> {
        let mut queue = self.lock();
        while !queue.closed {
            if let Some(job) = queue.take(short) {
                return Some(job);
            }
            queue = self.ready.wait(queue).unwrap_or_else(|p| p.into_inner());
        }
        None
    }
}

/// The download threads. Dropping the pool drops the jobs not yet started; a
/// transfer on its way is not waited for.
pub(super) struct Pool(Arc<Shared>);

impl Pool {
    pub(super) fn new(
        api: &Api,
        dirs: &AccountDirs,
        events: &std::sync::mpsc::Sender<Event>,
        waker: &Waker,
    ) -> Self {
        let shared = Arc::new(Shared::default());
        for n in 0..WORKERS {
            let (shared, api, dirs) = (shared.clone(), api.clone(), dirs.clone());
            let (events, waker) = (events.clone(), waker.clone());
            std::thread::Builder::new()
                .name(format!("beeper-media-{n}"))
                .spawn(move || serve(&shared, n == 0, &api, &dirs, &events, &waker))
                .expect("Beeper media worker");
        }
        Self(shared)
    }

    /// Queues the job, or hands back one that must be reported as failed.
    pub(super) fn submit(&self, job: Job) -> Option<Job> {
        let refused = self.0.lock().add(job);
        self.0.ready.notify_all();
        refused
    }
}

impl Drop for Pool {
    fn drop(&mut self) {
        self.0.lock().closed = true;
        self.0.ready.notify_all();
    }
}

fn serve(
    shared: &Shared,
    short: bool,
    api: &Api,
    dirs: &AccountDirs,
    events: &std::sync::mpsc::Sender<Event>,
    waker: &Waker,
) {
    while let Some(job) = shared.next(short) {
        let result = if job.card.is_some_and(|card| card != LINK_PICTURE) {
            Err("Carousel attachments are not supported yet".into())
        } else {
            // A split message's part fetches its own attachment of the
            // shared bridge message; the event keeps the displayed id.
            let (wire, index) = crate::model::attachment_part(&job.message);
            let index = job.card.unwrap_or(index);
            let most = if short { LONG } else { u64::MAX };
            api.download_media_at(&job.chat, wire, index, dirs, job.manual, most)
        };
        // Too large for this worker, or for the limits: another one tells.
        if short && matches!(result, Err(DownloadError::TooLarge { .. })) {
            shared.lock().waiting.push_front(Job { long: true, ..job });
            shared.ready.notify_all();
            continue;
        }
        if let Err(DownloadError::Other(error)) = &result {
            log::warn!("an attachment did not download: {error}");
        }
        let event = Event::Media {
            card: job.card,
            chat: job.chat,
            message: job.message,
            result,
        };
        if events.send(event).is_err() {
            return;
        }
        waker.wake();
    }
}

/// What the running transfers need of the media cache. It is never locked
/// during a request.
#[derive(Default)]
pub(super) struct Cache {
    transfers: Mutex<Transfers>,
    /// A transfer has ended: its file is there, or its room is free.
    ended: Condvar,
}

/// The running transfers, by the file that each of them writes.
type Transfers = HashMap<PathBuf, Transfer>;

#[derive(Default)]
struct Transfer {
    /// Bytes set aside for it, whether written yet or not.
    room: u64,
    /// Files finished since it got its room. It never deletes these.
    newer: Vec<PathBuf>,
}

impl Cache {
    fn lock(&self) -> MutexGuard<'_, Transfers> {
        self.transfers.lock().unwrap_or_else(|p| p.into_inner())
    }

    /// Announces a transfer that writes `file`. Waits while another one does.
    pub(super) fn claim(&self, file: &Path) -> Claim<'_> {
        let mut transfers = self
            .ended
            .wait_while(self.lock(), |transfers| transfers.contains_key(file))
            .unwrap_or_else(|p| p.into_inner());
        transfers.insert(file.to_owned(), Transfer::default());
        Claim {
            cache: self,
            file: file.to_owned(),
        }
    }

    /// Deletes the oldest files until the others, and what is on its way, take
    /// at most `budget`. Files that are being written stay.
    pub(super) fn trim(&self, dirs: &AccountDirs, budget: u64) -> std::io::Result<()> {
        let transfers = self.lock();
        let rooms = transfers.values().map(|transfer| transfer.room).sum();
        trim_files(dirs, budget.saturating_sub(rooms), &transfers, &[]).map(drop)
    }
}

/// Deletes the oldest files until they take at most `budget`, and returns what
/// they take. Leaves out those being written, which have room of their own.
fn trim_files(
    dirs: &AccountDirs,
    budget: u64,
    transfers: &Transfers,
    newer: &[PathBuf],
) -> std::io::Result<u64> {
    let mut files = cache_files(dirs)?;
    files.retain(|(_, path, _)| !transfers.contains_key(path));
    let mut size: u64 = files.iter().map(|(_, _, bytes)| bytes).sum();
    for (_, path, bytes) in files {
        if size <= budget {
            break;
        }
        // A registered temp upload is still referenced by a staged draft or
        // an in-flight send; deleting it would lose an unsent crop or paste
        // that retrying cannot recover.
        if keeps_temp_upload(&path) || newer.contains(&path) {
            continue;
        }
        std::fs::remove_file(path)?;
        size = size.saturating_sub(bytes);
    }
    Ok(size)
}

/// A transfer's place in the cache, from before its request until its file is
/// whole or given up.
pub(super) struct Claim<'a> {
    cache: &'a Cache,
    file: PathBuf,
}

impl Claim<'_> {
    /// Sets aside room for `size` bytes in all and deletes the oldest files in
    /// the way. Waits when only other transfers are in the way, but not once
    /// it has some room: two such transfers could wait for each other for
    /// ever. Returns whether it waited.
    pub(super) fn reserve(
        &self,
        dirs: &AccountDirs,
        budget: u64,
        size: u64,
    ) -> std::io::Result<bool> {
        let mut transfers = self.cache.lock();
        let mut waited = false;
        loop {
            let own = &transfers[&self.file];
            if size <= own.room {
                return Ok(waited);
            }
            let rooms: u64 = transfers.values().map(|transfer| transfer.room).sum();
            let others = rooms - own.room;
            if let Some(left) = budget.checked_sub(others + size)
                && trim_files(dirs, left, &transfers, &own.newer)? <= left
            {
                transfers.entry(self.file.clone()).or_default().room = size;
                return Ok(waited);
            }
            if others == 0 || own.room > 0 {
                return Err(std::io::Error::other("Cache budget exhausted"));
            }
            transfers = self
                .cache
                .ended
                .wait(transfers)
                .unwrap_or_else(|p| p.into_inner());
            waited = true;
        }
    }

    /// Gives the whole file its name.
    pub(super) fn finish(&self, path: &Path) -> std::io::Result<()> {
        let mut transfers = self.cache.lock();
        std::fs::rename(&self.file, path)?;
        // The file itself counts from here on.
        transfers.entry(self.file.clone()).or_default().room = 0;
        for other in transfers.values_mut().filter(|other| other.room > 0) {
            other.newer.push(path.to_owned());
        }
        Ok(())
    }
}

impl Drop for Claim<'_> {
    fn drop(&mut self) {
        self.cache.lock().remove(&self.file);
        self.cache.ended.notify_all();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn job(message: &str, manual: bool) -> Job {
        Job {
            manual,
            card: None,
            chat: "c".to_owned(),
            message: message.to_owned(),
            long: false,
        }
    }

    fn order(queue: &mut Queue) -> Vec<(String, bool)> {
        std::iter::from_fn(|| queue.take(false))
            .map(|job| (job.message, job.manual))
            .collect()
    }

    #[test]
    fn clicks_go_before_automatic_downloads_and_nothing_waits_twice() {
        let mut queue = Queue::default();
        for (message, manual) in [
            ("a", false),
            ("b", false),
            ("b", false),
            ("first click", true),
            ("a", true),
            ("a", false),
        ] {
            assert!(queue.add(job(message, manual)).is_none());
        }
        let wanted = [("first click", true), ("a", true), ("b", false)];
        assert_eq!(order(&mut queue), wanted.map(|(m, c)| (m.to_owned(), c)));
    }

    #[test]
    fn a_click_takes_the_place_of_an_automatic_download_when_the_queue_is_full() {
        let mut queue = Queue::default();
        assert!(queue.add(job("click", true)).is_none());
        for n in 1..Queue::LIMIT {
            assert!(queue.add(job(&format!("auto-{n}"), false)).is_none());
        }
        let refused = queue.add(job("one too many", false)).unwrap();
        assert_eq!(refused.message, "one too many");
        let refused = queue.add(job("second click", true)).unwrap();
        assert_eq!(refused.message, format!("auto-{}", Queue::LIMIT - 1));
        assert_eq!(queue.waiting.len(), Queue::LIMIT);
        let order = order(&mut queue);
        assert_eq!(order[1].0, "second click");
        assert_eq!(order[2].0, "auto-1");
    }

    #[test]
    fn one_worker_leaves_long_files_to_the_others() {
        let mut queue = Queue::default();
        queue.waiting.push_back(Job {
            long: true,
            ..job("video", true)
        });
        assert!(queue.take(true).is_none());
        queue.add(job("picture", false));
        assert_eq!(queue.take(true).unwrap().message, "picture");
        assert_eq!(queue.take(false).unwrap().message, "video");
    }

    /// Nobody told the size of the first file, so it makes room as it grows.
    #[test]
    fn a_growing_file_spares_itself_and_what_came_meanwhile() {
        let root = tempfile::tempdir().unwrap();
        let dirs = crate::paths::AppDirs::under(root.path()).as_account();
        std::fs::create_dir_all(dirs.media_cache_dir()).unwrap();
        let file = |name: &str, bytes: usize| {
            let path = dirs.media_cache_dir().join(name);
            std::fs::write(&path, vec![1u8; bytes]).unwrap();
            path
        };
        let cache = Cache::default();
        let old = file("beeper-old.png", 4);
        let growing = file("beeper-growing.part", 3);
        let claim = cache.claim(&growing);
        claim.reserve(&dirs, 10, 3).unwrap();

        let partial = file("beeper-picture.part", 3);
        let picture = dirs.media_cache_dir().join("beeper-picture.png");
        let other = cache.claim(&partial);
        other.reserve(&dirs, 10, 3).unwrap();
        assert!(old.exists(), "there is room for all three");
        assert!(claim.reserve(&dirs, 10, 8).is_err(), "not beside the other");
        assert!(partial.exists());
        other.finish(&picture).unwrap();
        drop(other);

        claim.reserve(&dirs, 10, 7).unwrap();
        assert!(!old.exists());
        assert!(claim.reserve(&dirs, 10, 8).is_err());
        assert!(picture.exists());

        cache.trim(&dirs, 0).unwrap();
        assert!(!picture.exists());
        assert!(growing.exists());
    }
}
