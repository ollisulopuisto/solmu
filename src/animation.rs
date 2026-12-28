//! Playback for WhatsApp GIFs, animated WebP stickers, and GIF files.
//!
//! Decoding runs off the UI thread. WebP, GIF, and H.264 MP4 decode in-process;
//! other MP4 codecs use `ffmpeg` when available. Idle animations are removed
//! from memory, and a paused one keeps only its first frame, the poster, until
//! it plays.

use std::collections::{HashMap, HashSet};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use egui::{ColorImage, TextureHandle, TextureOptions};

/// Tallest frame kept, for a picture far taller than wide.
const MAX_HEIGHT: u32 = 4 * MAX_WIDTH;
/// The most video samples read while looking for frames.
const MAX_SAMPLES: u32 = 10_000;
/// Maximum frame width uploaded to the GPU.
const MAX_WIDTH: u32 = 320;
/// Maximum frames kept per animation.
const MAX_FRAMES: usize = 150;
/// Time an unseen animation remains decoded.
const IDLE: Duration = Duration::from_secs(20);
/// Maximum concurrent decoders.
const MAX_DECODERS: usize = 2;
/// Global texture-frame budget. Least-recently-used animations are removed first.
const MAX_RESIDENT_FRAMES: usize = 450;

static DECODING: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

/// Guard for one decoder slot.
struct DecodeSlot;

impl Drop for DecodeSlot {
    fn drop(&mut self) {
        DECODING.fetch_sub(1, std::sync::atomic::Ordering::AcqRel);
    }
}

struct Decoded {
    frames: Vec<(ColorImage, Duration)>,
}

struct Playing {
    frames: Vec<(TextureHandle, Duration)>,
    total: Duration,
    started: Instant,
    last_drawn: Instant,
    animating: bool,
    /// The last pass that drew it playing. A paused draw of the same file in
    /// another place, such as a chat bubble behind the sticker viewer, must
    /// not restart it from the first frame on every pass.
    played_in: u64,
    /// Whether every frame is decoded. A paused animation decodes only its
    /// poster: a picker full of animated stickers would otherwise hold more
    /// frames than the budget, and each decode would evict a visible tile that
    /// then decodes again, flickering endlessly (#165).
    complete: bool,
    /// A decode of every frame is running for this poster.
    upgrading: bool,
}

enum Entry {
    Decoding,
    Failed,
    Ready(Playing),
}

/// Resident animations plus the bookkeeping the eviction sweep needs.
#[derive(Default)]
struct Animations {
    entries: HashMap<PathBuf, Entry>,
    /// Paths a sweep found idle. A `frame` call for the path clears the mark,
    /// so only an animation that misses a whole sweep interval undrawn is
    /// evicted.
    idle: HashSet<PathBuf>,
    /// When the eviction sweep last ran.
    last_sweep: Option<Instant>,
}

#[derive(Clone, Default)]
struct Cache(Arc<Mutex<Animations>>);

/// Result returned by a decoder thread, and whether it holds every frame
/// rather than only the poster.
type Delivery = (PathBuf, Option<Decoded>, bool);

/// Decoded frames waiting for texture upload.
#[derive(Clone, Default)]
struct Inbox(Arc<Mutex<Vec<Delivery>>>);

fn cache(ctx: &egui::Context) -> Cache {
    ctx.data_mut(|data| {
        data.get_temp_mut_or_default::<Cache>(egui::Id::new("animations"))
            .clone()
    })
}

fn inbox(ctx: &egui::Context) -> Inbox {
    ctx.data_mut(|data| {
        data.get_temp_mut_or_default::<Inbox>(egui::Id::new("animation-inbox"))
            .clone()
    })
}

/// Current display state for an animated file.
pub enum Frame {
    /// Current animation frame.
    Ready(TextureHandle),
    /// Decode in progress; show the poster.
    Pending,
    /// Unsupported in-app; show the poster and allow opening the file.
    Unavailable,
}

/// Whether an animation moves.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Play {
    /// It shows its first frame.
    Still,
    /// It moves by itself, when the frame budget has room for it beside the
    /// others that do. Without room it stays still: taking turns would have
    /// the ones on screen decode over and over.
    WithRoom,
    /// It moves, at the cost of others when the budget is full.
    Now,
}

impl From<bool> for Play {
    fn from(play: bool) -> Self {
        if play { Self::Now } else { Self::Still }
    }
}

/// Whether every frame of one more animation fits beside those that move and
/// the first frames of the rest.
fn has_room(animations: &Animations, path: &Path, pass: u64) -> bool {
    let held: usize = animations
        .entries
        .iter()
        .filter(|(other, _)| other.as_path() != path)
        .map(|(_, entry)| match entry {
            Entry::Ready(playing) if playing.played_in + 1 >= pass => {
                if playing.upgrading {
                    MAX_FRAMES
                } else {
                    playing.frames.len()
                }
            }
            Entry::Ready(_) | Entry::Decoding => 1,
            Entry::Failed => 0,
        })
        .sum();
    held + MAX_FRAMES <= MAX_RESIDENT_FRAMES
}

/// Returns the current frame, starting decoding when needed.
///
/// A visible but paused animation returns its first frame without scheduling
/// another repaint. This keeps animated media idle until playback is wanted.
pub fn frame(ui: &egui::Ui, path: &Path, rect: egui::Rect, play: impl Into<Play>) -> Frame {
    let play = play.into();
    // ScrollArea still lays out clipped rows. They must neither start decoders
    // nor keep the window repainting while their pixels are off screen.
    if !ui.is_rect_visible(rect) {
        return Frame::Pending;
    }
    let ctx = ui.ctx();
    let cache = cache(ctx);
    let inbox = inbox(ctx);
    // Upload decoded frames on the UI thread.
    let arrived: Vec<Delivery> =
        std::mem::take(&mut *inbox.0.lock().unwrap_or_else(|p| p.into_inner()));
    let mut animations = cache.0.lock().unwrap_or_else(|p| p.into_inner());
    let uploaded = !arrived.is_empty();
    let side = ctx.input(|input| input.max_texture_side);
    for (arrived_path, decoded, complete) in arrived {
        let entry = match decoded {
            Some(_)
                if !complete
                    && matches!(
                        animations.entries.get(&arrived_path),
                        Some(Entry::Ready(playing)) if playing.complete
                    ) =>
            {
                // Every frame is already here; a late poster adds nothing.
                continue;
            }
            Some(decoded) if !decoded.frames.is_empty() => {
                let mut total = Duration::ZERO;
                let frames = decoded
                    .frames
                    .into_iter()
                    .enumerate()
                    .map(|(index, (image, delay))| {
                        let image = crate::decode_guard::shrunk(image, side);
                        total += delay;
                        let name = format!("{}#{index}", arrived_path.display());
                        (ctx.load_texture(name, image, TextureOptions::LINEAR), delay)
                    })
                    .collect();
                Entry::Ready(Playing {
                    frames,
                    total: total.max(Duration::from_millis(50)),
                    started: Instant::now(),
                    last_drawn: Instant::now(),
                    animating: false,
                    played_in: 0,
                    complete,
                    upgrading: false,
                })
            }
            _ => match animations.entries.get_mut(&arrived_path) {
                // A poster whose other frames failed stays a still picture
                // instead of asking again on every frame.
                Some(Entry::Ready(playing)) => {
                    playing.upgrading = false;
                    playing.complete = true;
                    continue;
                }
                _ => Entry::Failed,
            },
        };
        animations.entries.insert(arrived_path, entry);
    }
    let now = Instant::now();
    // Refresh the animation being drawn before the sweep: its own `frame` call
    // is the only proof that it is on screen, and a sibling drawn later in this
    // same pass has not had that chance yet.
    if let Some(Entry::Ready(playing)) = animations.entries.get_mut(path) {
        playing.last_drawn = now;
    }
    animations.idle.remove(path);
    // Eviction is rate limited to one sweep per `IDLE` instead of running
    // inside every `frame` call, and a sweep only marks what it finds idle.
    // With vsync off and event-driven repaints a visible, paused animation can
    // sit longer than `IDLE` without being drawn, so a sweep cannot tell "off
    // screen" from "not visited yet in this pass": evicting either would
    // re-decode media that is still on screen and flash the poster. The mark
    // is cleared by the next `frame` call for the path, so only an animation
    // that misses a whole sweep interval undrawn is evicted. That trades up to
    // one extra `IDLE` of resident frames for a stable poster while the media
    // is visible.
    if animations
        .last_sweep
        .is_none_or(|last| now.duration_since(last) >= IDLE)
    {
        animations.last_sweep = Some(now);
        let previously_idle = std::mem::take(&mut animations.idle);
        let mut idle = HashSet::new();
        animations.entries.retain(|entry_path, entry| match entry {
            Entry::Ready(playing) if now.duration_since(playing.last_drawn) >= IDLE => {
                if previously_idle.contains(entry_path) {
                    false
                } else {
                    idle.insert(entry_path.clone());
                    true
                }
            }
            _ => true,
        });
        animations.idle = idle;
        enforce_budget(&mut animations, path, now);
    } else if uploaded {
        // New frames can exceed the budget between sweeps.
        enforce_budget(&mut animations, path, now);
    }
    let pass = ctx.cumulative_frame_nr();
    let animate = match play {
        Play::Still => false,
        Play::Now => true,
        // One that has every frame, or is getting them, keeps its place.
        Play::WithRoom => match animations.entries.get(path) {
            Some(Entry::Ready(playing)) if playing.complete || playing.upgrading => true,
            Some(Entry::Ready(_)) => has_room(&animations, path, pass),
            // Its first frame comes first, and shows while the rest decode.
            _ => false,
        },
    };
    match animations.entries.get_mut(path) {
        Some(Entry::Ready(playing)) => {
            if !animate {
                if playing.played_in + 1 < pass {
                    playing.animating = false;
                }
                return Frame::Ready(playing.frames[0].0.clone());
            }
            playing.played_in = pass;
            if !playing.complete {
                // Keep showing the poster while the other frames decode.
                if !playing.upgrading {
                    match start_decode(ctx, &inbox, path, true) {
                        Start::Started => playing.upgrading = true,
                        Start::Busy => {
                            ctx.request_repaint_after(Duration::from_millis(150));
                        }
                        Start::Failed => playing.complete = true,
                    }
                }
                return Frame::Ready(playing.frames[0].0.clone());
            }
            if !playing.animating {
                playing.started = now;
                playing.animating = true;
            }
            let elapsed = now.duration_since(playing.started);
            let mut position =
                Duration::from_nanos((elapsed.as_nanos() % playing.total.as_nanos()) as u64);
            let mut chosen = 0;
            let mut until_next = Duration::from_millis(40);
            for (index, (_, delay)) in playing.frames.iter().enumerate() {
                if position < *delay {
                    chosen = index;
                    until_next = *delay - position;
                    break;
                }
                position -= *delay;
            }
            if playing.frames.len() > 1 {
                // The frame shown follows the clock, so a stepped sticker or
                // GIF skips frames rather than slowing down.
                crate::motion::request_frame_after(ctx, until_next.max(Duration::from_millis(10)));
            }
            Frame::Ready(playing.frames[chosen].0.clone())
        }
        Some(Entry::Decoding) => Frame::Pending,
        Some(Entry::Failed) => Frame::Unavailable,
        None => match start_decode(ctx, &inbox, path, animate) {
            Start::Started => {
                animations
                    .entries
                    .insert(path.to_path_buf(), Entry::Decoding);
                Frame::Pending
            }
            Start::Busy => {
                // Retry shortly when all decoder slots are busy.
                ctx.request_repaint_after(Duration::from_millis(150));
                Frame::Pending
            }
            Start::Failed => {
                animations.entries.insert(path.to_path_buf(), Entry::Failed);
                Frame::Unavailable
            }
        },
    }
}

/// Forgets what is known of `path`, a failure included, so the file there is
/// decoded afresh the next time it is drawn.
pub fn forget(ctx: &egui::Context, path: &Path) {
    let cache = cache(ctx);
    let mut animations = cache.0.lock().unwrap_or_else(|p| p.into_inner());
    animations.entries.remove(path);
    animations.idle.remove(path);
}

/// Whether a decoder thread could be started.
enum Start {
    Started,
    /// Every decoder slot is taken; try again shortly.
    Busy,
    Failed,
}

/// Decodes `path` on a thread, every frame when `all` and otherwise only the
/// poster, and delivers the result to `inbox`.
fn start_decode(ctx: &egui::Context, inbox: &Inbox, path: &Path, all: bool) -> Start {
    if DECODING.load(std::sync::atomic::Ordering::Acquire) >= MAX_DECODERS {
        return Start::Busy;
    }
    DECODING.fetch_add(1, std::sync::atomic::Ordering::AcqRel);
    let slot = DecodeSlot;
    let file = path.to_path_buf();
    let ctx = ctx.clone();
    let inbox = inbox.clone();
    let limit = if all { MAX_FRAMES } else { 1 };
    let spawned = std::thread::Builder::new()
        .name("animation-decode".into())
        .spawn(move || {
            let _slot = slot;
            // Convert decoder panics to failed results.
            let decoded = crate::decode_guard::guarded(|| decode(&file, limit)).flatten();
            inbox
                .0
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .push((file, decoded, all));
            ctx.request_repaint();
        });
    if spawned.is_err() {
        return Start::Failed;
    }
    Start::Started
}

/// MP4 playback is always available because H.264 decodes in-process.
/// Whether a WebP file's header announces an animation, without decoding it.
/// The format requires an animated file to start with a VP8X chunk whose
/// flags carry the animation bit; the ANIM chunk itself can come after a
/// colour profile, far from the start.
pub fn webp_moves(head: &[u8]) -> bool {
    if head.len() < 12 || &head[0..4] != b"RIFF" || &head[8..12] != b"WEBP" {
        return false;
    }
    let flagged = head.len() >= 21 && &head[12..16] == b"VP8X" && head[20] & 0x02 != 0;
    flagged
        || head[..head.len().min(64)]
            .windows(4)
            .any(|window| window == b"ANIM")
}

/// Whether `ffmpeg` is available for other MP4 codecs.
fn ffmpeg_present() -> bool {
    // Called only by a decoder thread. Do not permanently cache a missing
    // executable, Preferences can select one during this session.
    crate::media_tools::resolve("ffmpeg")
        .is_ok_and(|path| crate::media_tools::verify(&path, "ffmpeg").is_ok())
}

/// Drop failures and old decoder inboxes when Preferences changes tools.
/// In-flight old decoders retain their detached inbox, never poisoning retries.
pub fn media_tools_changed(ctx: &egui::Context) {
    ctx.data_mut(|data| {
        data.remove::<Cache>(egui::Id::new("animations"));
        data.remove::<Inbox>(egui::Id::new("animation-inbox"));
    });
    ctx.request_repaint();
}

/// Decodes up to `limit` frames.
fn decode(path: &Path, limit: usize) -> Option<Decoded> {
    let extension = path
        .extension()
        .and_then(|extension| extension.to_str())
        .map(|extension| extension.to_ascii_lowercase())
        .unwrap_or_default();
    match extension.as_str() {
        "webp" | "gif" => decode_image(path, &extension, limit),
        _ => decode_video(path, limit),
    }
}

/// Decodes animated GIF with the `image` crate.
fn decode_image(path: &Path, extension: &str, limit: usize) -> Option<Decoded> {
    use image::AnimationDecoder;
    if extension != "gif" {
        return decode_webp(path, limit);
    }
    let bytes = std::fs::read(path).ok()?;
    if !crate::decode_guard::picture_fits(&bytes) {
        return None;
    }
    let frames = image::codecs::gif::GifDecoder::new(std::io::Cursor::new(bytes))
        .ok()?
        .into_frames();
    let mut kept = Thinned::new(limit);
    for frame in frames.take(kept.read) {
        let frame = frame.ok()?;
        let (numerator, denominator) = frame.delay().numer_denom_ms();
        let delay = Duration::from_millis(u64::from(numerator / denominator.max(1)).max(20));
        kept.take(delay, || Some(to_color_image(frame.buffer())))?;
    }
    Some(Decoded {
        frames: kept.frames,
    })
}

/// Decodes animated WebP with libwebp. It returns complete canvas frames,
/// unlike the `image` decoder, which did not apply frame disposal correctly.
fn decode_webp(path: &Path, limit: usize) -> Option<Decoded> {
    let bytes = std::fs::read(path).ok()?;
    if !crate::decode_guard::picture_fits(&bytes) {
        return None;
    }
    let decoder = webp_animation::Decoder::new(&bytes).ok()?;
    let (width, height) = decoder.dimensions();
    // A second frame tells an animation from a still, even for a poster.
    let mut kept = Thinned::new(limit.max(2));
    let mut previous = 0i64;
    for frame in decoder.into_iter().take(kept.read) {
        let delay = (i64::from(frame.timestamp()) - previous).max(20) as u64;
        previous = i64::from(frame.timestamp());
        kept.take(Duration::from_millis(delay), || {
            let image = image::RgbaImage::from_raw(width, height, frame.data().to_vec())?;
            Some(to_color_image(&image))
        })?;
    }
    let mut decoded = kept.frames;
    // Single-frame files use the static-image path.
    if decoded.len() < 2 {
        return None;
    }
    decoded.truncate(limit);
    Some(Decoded { frames: decoded })
}

/// The pictures kept of an animation that does not say how many it has. Each
/// time they are too many, every other one goes and leaves its time to the
/// one before it.
struct Thinned {
    limit: usize,
    /// How many pictures are read at most.
    read: usize,
    /// One picture in this many is kept.
    every: usize,
    seen: usize,
    frames: Vec<(ColorImage, Duration)>,
}

impl Thinned {
    /// Keeps the first `limit` pictures, or with [`MAX_FRAMES`] the whole
    /// animation thinned to it.
    fn new(limit: usize) -> Self {
        let read = if limit >= MAX_FRAMES {
            limit.saturating_mul(MAX_THINNING)
        } else {
            limit
        };
        Self {
            limit,
            read,
            every: 1,
            seen: 0,
            frames: Vec::new(),
        }
    }

    /// Takes the next picture, which `picture` makes only when it is kept.
    /// `None` when it could not be made.
    fn take(
        &mut self,
        shown: Duration,
        picture: impl FnOnce() -> Option<ColorImage>,
    ) -> Option<()> {
        if self.frames.len() >= self.limit && self.seen.is_multiple_of(self.every) {
            self.every *= 2;
            let mut index = 0;
            let times: Vec<_> = self.frames.iter().map(|(_, shown)| *shown).collect();
            self.frames.retain_mut(|(_, shown)| {
                let kept = index % 2 == 0;
                if kept {
                    *shown += times.get(index + 1).copied().unwrap_or_default();
                }
                index += 1;
                kept
            });
        }
        let kept = self.seen.is_multiple_of(self.every);
        self.seen += 1;
        match self.frames.last_mut() {
            Some((_, before)) if !kept => *before += shown,
            _ => self.frames.push((picture()?, shown)),
        }
        Some(())
    }
}

fn to_color_image(image: &image::RgbaImage) -> ColorImage {
    let (width, height) = image.dimensions();
    let image = if width > MAX_WIDTH || height > MAX_HEIGHT {
        let scale = |length: u32| {
            let fits_width = u64::from(length) * u64::from(MAX_WIDTH) / u64::from(width);
            let fits_height = u64::from(length) * u64::from(MAX_HEIGHT) / u64::from(height);
            (fits_width.min(fits_height) as u32).max(1)
        };
        image::imageops::resize(
            image,
            scale(width),
            scale(height),
            image::imageops::FilterType::Triangle,
        )
    } else {
        image.clone()
    };
    ColorImage::from_rgba_unmultiplied(
        [image.width() as usize, image.height() as usize],
        image.as_raw(),
    )
}

/// Whether sample `id` of `track` can be in a file of `size` bytes.
fn sample_fits(track: &mp4::Mp4Track, id: u32, size: u64) -> bool {
    let sizes = &track.trak.mdia.minf.stbl.stsz;
    let told = match sizes.sample_size {
        0 => id
            .checked_sub(1)
            .and_then(|index| sizes.sample_sizes.get(index as usize).copied()),
        same => Some(same),
    };
    told.is_none_or(|told| u64::from(told) <= size)
}

/// Reads sample `id` of `track`. The reader sets room aside for as many bytes
/// as the file says the sample has, so one larger than the file is no sample.
pub(crate) fn read_sample<R: std::io::Read + std::io::Seek>(
    mp4: &mut mp4::Mp4Reader<R>,
    track: u32,
    id: u32,
) -> mp4::Result<Option<mp4::Mp4Sample>> {
    let size = mp4.size();
    let fits = |known: &mp4::Mp4Track| sample_fits(known, id, size);
    if !mp4.tracks().get(&track).is_none_or(fits) {
        return Ok(None);
    }
    mp4.read_sample(track, id)
}

/// Decodes MP4 to scaled RGBA frames with `ffmpeg`.
fn decode_video(path: &Path, limit: usize) -> Option<Decoded> {
    // Decode WhatsApp's H.264 MP4s in-process and use ffmpeg for other codecs.
    decode_mp4(path, limit).or_else(|| decode_with_ffmpeg(path, limit))
}

/// Decodes an MP4 video track in-process.
fn decode_mp4(path: &Path, limit: usize) -> Option<Decoded> {
    let file = std::fs::File::open(path).ok()?;
    let size = file.metadata().ok()?.len();
    decode_mp4_from(std::io::BufReader::new(file), size, limit)
}

/// How many frames of a clip are read for each one kept, at most. A clip with
/// more frames than are kept is thinned evenly, so it plays to its end; one
/// longer still stops there instead of costing ever more to read.
const MAX_THINNING: usize = 4;

/// Decodes the video track of an MP4 of `size` bytes read from `reader`: its
/// first `limit` frames, or with [`MAX_FRAMES`] the whole clip thinned to it.
fn decode_mp4_from<R: std::io::Read + std::io::Seek>(
    reader: R,
    size: u64,
    limit: usize,
) -> Option<Decoded> {
    decode_mp4_thinned(reader, size, limit, limit >= MAX_FRAMES)
}

fn decode_mp4_thinned<R: std::io::Read + std::io::Seek>(
    reader: R,
    size: u64,
    limit: usize,
    thin: bool,
) -> Option<Decoded> {
    let mut mp4 = mp4::Mp4Reader::read_header(reader, size).ok()?;
    let (track_id, timeline, sps, pps, count) = {
        let track = mp4
            .tracks()
            .values()
            .find(|track| track.track_type().ok() == Some(mp4::TrackType::Video))?;
        (
            track.track_id(),
            crate::video::Timeline::of(track),
            track.sequence_parameter_set().ok()?.to_vec(),
            track.picture_parameter_set().ok()?.to_vec(),
            track.sample_count().min(MAX_SAMPLES),
        )
    };
    let every = if thin {
        (count as usize)
            .div_ceil(limit.max(1))
            .clamp(1, MAX_THINNING)
    } else {
        1
    };
    let mut decoder = crate::video::h264_decoder().ok()?;
    let mut kept = Kept {
        every,
        limit: limit.saturating_mul(every),
        seen: 0,
        frames: Vec::new(),
    };
    let mut order = crate::video::Reorder::default();
    // When the last frame read so far stops showing.
    let mut end = Duration::ZERO;
    // Send parameter sets and samples to the decoder in Annex B format.
    let mut parameters = Vec::new();
    push_annex_b(&mut parameters, &sps);
    push_annex_b(&mut parameters, &pps);
    let _ = decoder.decode(&parameters);
    for sample_id in 1..=count {
        if kept.full() {
            break;
        }
        let Ok(Some(sample)) = read_sample(&mut mp4, track_id, sample_id) else {
            break;
        };
        let start = sample.start_time as i64 + i64::from(sample.rendering_offset);
        order.push(start);
        end = end.max(timeline.time(start + i64::from(sample.duration)));
        let mut annex_b = Vec::with_capacity(sample.bytes.len() + 16);
        avcc_to_annex_b(&mut annex_b, &sample.bytes);
        if let Ok(Some(yuv)) = decoder.decode(&annex_b) {
            kept.take(timeline.time(order.pop().unwrap_or_default()), &yuv);
        }
    }
    if !kept.full()
        && let Ok(rest) = decoder.flush_remaining()
    {
        for yuv in &rest {
            kept.take(timeline.time(order.pop().unwrap_or_default()), yuv);
        }
    }
    // Reading that stopped early leaves the last frame until the next is due.
    let end = match order.pop() {
        Some(next) if kept.full() => timeline.time(next),
        _ => end,
    };
    let shown_until = kept
        .frames
        .iter()
        .skip(1)
        .map(|(_, at)| *at)
        .chain([end])
        .collect::<Vec<_>>();
    let frames = kept
        .frames
        .into_iter()
        .zip(shown_until)
        .map(|((image, at), until)| {
            let shown = until.saturating_sub(at);
            (
                image,
                shown.clamp(Duration::from_millis(20), Duration::from_secs(1)),
            )
        })
        .collect::<Vec<_>>();
    (!frames.is_empty()).then_some(Decoded { frames })
}

/// The frames of a clip kept while it is read, each with the time it shows at.
struct Kept {
    /// One frame in this many is kept.
    every: usize,
    /// How many frames are read at most.
    limit: usize,
    seen: usize,
    frames: Vec<(ColorImage, Duration)>,
}

impl Kept {
    fn full(&self) -> bool {
        self.seen >= self.limit
    }

    fn take(&mut self, at: Duration, yuv: &openh264::decoder::DecodedYUV<'_>) {
        if self.full() {
            return;
        }
        if self.seen.is_multiple_of(self.every)
            && let Some(image) = frame_of(yuv)
        {
            self.frames.push((image, at));
        }
        self.seen += 1;
    }
}

/// What an MP4 says about itself, with a picture from its start.
#[cfg(test)]
pub(crate) struct Poster {
    /// A frame about a second in (openings are often black), scaled down.
    /// `None` when the codec is not one decoded in-process.
    pub picture: Option<image::RgbImage>,
    pub width: u32,
    pub height: u32,
    pub seconds: u32,
}

/// Reads the size, length, and a poster frame of the MP4 in `bytes`.
#[cfg(test)]
pub(crate) fn poster(bytes: &[u8]) -> Option<Poster> {
    let size = bytes.len() as u64;
    let mp4 = mp4::Mp4Reader::read_header(std::io::Cursor::new(bytes), size).ok()?;
    let track = mp4
        .tracks()
        .values()
        .find(|track| track.track_type().ok() == Some(mp4::TrackType::Video))?;
    let (width, height) = (u32::from(track.width()), u32::from(track.height()));
    let seconds = mp4.duration().as_secs_f64().round() as u32;
    // A second in, within what a sixty-frame clip costs to decode.
    let frames = (track.frame_rate().round() as usize).clamp(1, 60);
    let picture = decode_mp4_from(std::io::Cursor::new(bytes), size, frames)
        .and_then(|decoded| decoded.frames.into_iter().last())
        .and_then(|(frame, _)| {
            let [frame_width, frame_height] = frame.size;
            let rgb = frame
                .pixels
                .iter()
                .flat_map(|pixel| {
                    let [r, g, b, _] = pixel.to_srgba_unmultiplied();
                    [r, g, b]
                })
                .collect();
            image::RgbImage::from_raw(frame_width as u32, frame_height as u32, rgb)
        });
    (width > 0 && height > 0).then_some(Poster {
        picture,
        width,
        height,
        seconds,
    })
}

/// Frame `index` of a video (or its last, if shorter), for demo posters.
#[cfg(any(test, feature = "demo"))]
pub(crate) fn video_frame(path: &Path, index: usize) -> Option<ColorImage> {
    decode_video(path, index + 1)?
        .frames
        .pop()
        .map(|(image, _)| image)
}

/// Trims animations until the resident frames fit the budget, sparing the
/// one being drawn. What the last sweep found idle goes first; an animation
/// drawn since only drops back to its poster, so a tile that is still on
/// screen never flashes its placeholder, and posters go last.
fn enforce_budget(animations: &mut Animations, path: &Path, now: Instant) {
    let mut resident: usize = animations
        .entries
        .values()
        .map(|entry| match entry {
            Entry::Ready(playing) => playing.frames.len(),
            _ => 0,
        })
        .sum();
    while resident > MAX_RESIDENT_FRAMES {
        let victim = animations
            .entries
            .iter()
            .filter(|(entry_path, entry)| {
                entry_path.as_path() != path && matches!(entry, Entry::Ready(_))
            })
            .min_by_key(|(entry_path, entry)| match entry {
                Entry::Ready(playing) => (
                    u8::from(!animations.idle.contains(*entry_path)),
                    u8::from(playing.frames.len() == 1),
                    playing.last_drawn,
                ),
                _ => (1, 1, now),
            })
            .map(|(entry_path, _)| entry_path.clone());
        let Some(victim) = victim else {
            break;
        };
        let idle = animations.idle.contains(&victim);
        match animations.entries.get_mut(&victim) {
            Some(Entry::Ready(playing)) if !idle && playing.frames.len() > 1 => {
                resident -= playing.frames.len() - 1;
                playing.frames.truncate(1);
                playing.complete = false;
                playing.upgrading = false;
                playing.animating = false;
            }
            Some(Entry::Ready(playing)) => {
                resident -= playing.frames.len();
                animations.entries.remove(&victim);
            }
            _ => {
                animations.entries.remove(&victim);
            }
        }
    }
}

/// Converts and scales one decoded frame.
fn frame_of(yuv: &openh264::decoder::DecodedYUV<'_>) -> Option<ColorImage> {
    use openh264::formats::YUVSource;

    let (width, height) = yuv.dimensions();
    if width == 0 || height == 0 {
        return None;
    }
    let mut rgba = vec![0u8; width * height * 4];
    yuv.write_rgba8(&mut rgba);
    let image = image::RgbaImage::from_raw(width as u32, height as u32, rgba)?;
    let out_width = (width as u32).min(MAX_WIDTH);
    let out_height = ((height as u64 * out_width as u64 / width as u64) as u32).max(1);
    let scaled = if out_width == width as u32 {
        image
    } else {
        image::imageops::resize(
            &image,
            out_width,
            out_height,
            image::imageops::FilterType::Triangle,
        )
    };
    Some(to_color_image(&scaled))
}

pub(crate) fn push_annex_b(out: &mut Vec<u8>, nal: &[u8]) {
    out.extend_from_slice(&[0, 0, 0, 1]);
    out.extend_from_slice(nal);
}

/// Converts length-prefixed AVCC NAL units to Annex B start codes.
pub(crate) fn avcc_to_annex_b(out: &mut Vec<u8>, sample: &[u8]) {
    let mut rest = sample;
    while rest.len() >= 4 {
        let length = u32::from_be_bytes([rest[0], rest[1], rest[2], rest[3]]) as usize;
        rest = &rest[4..];
        if length == 0 || length > rest.len() {
            break;
        }
        push_annex_b(out, &rest[..length]);
        rest = &rest[length..];
    }
}

/// The size `ffmpeg` scales a video of `width` by `height` to: within the
/// largest frame kept, in the same shape and with an even height.
fn ffmpeg_size(width: u32, height: u32) -> Option<(u32, u32)> {
    if width == 0 || height == 0 {
        return None;
    }
    let (wide, tall) = (u64::from(width), u64::from(height));
    let mut out = (width.min(MAX_WIDTH), 0);
    out.1 = (tall * u64::from(out.0) / wide).min(u64::from(u32::MAX)) as u32;
    if out.1 > MAX_HEIGHT {
        out = (
            ((wide * u64::from(MAX_HEIGHT) / tall) as u32).max(1),
            MAX_HEIGHT,
        );
    }
    Some((out.0, out.1.max(2) & !1))
}

fn decode_with_ffmpeg(path: &Path, limit: usize) -> Option<Decoded> {
    if !ffmpeg_present() {
        return None;
    }
    let probe = Command::new(crate::media_tools::resolve("ffprobe").ok()?)
        .args([
            "-v",
            "error",
            "-select_streams",
            "v:0",
            "-show_entries",
            "stream=width,height",
            "-of",
            "csv=p=0",
        ])
        .args(crate::media_tools::video_input(path))
        .output()
        .ok()?;
    let dimensions = String::from_utf8_lossy(&probe.stdout);
    let mut parts = dimensions.trim().split(',');
    let width: u32 = parts.next()?.trim().parse().ok()?;
    let height: u32 = parts.next()?.trim().parse().ok()?;
    let (out_width, out_height) = ffmpeg_size(width, height)?;
    let fps = 15u32;
    let mut child = Command::new(crate::media_tools::resolve("ffmpeg").ok()?)
        .args(["-v", "error"])
        .args(crate::media_tools::video_input(path))
        .args([
            "-an",
            "-vf",
            &format!("fps={fps},scale={out_width}:{out_height}"),
            "-f",
            "rawvideo",
            "-pix_fmt",
            "rgba",
            "pipe:1",
        ])
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .stdin(Stdio::null())
        .spawn()
        .ok()?;
    let mut stdout = child.stdout.take()?;
    let frame_bytes = (out_width * out_height * 4) as usize;
    let mut frames = Vec::new();
    let delay = Duration::from_millis(1000 / u64::from(fps));
    let mut buffer = vec![0u8; frame_bytes];
    while frames.len() < limit {
        if stdout.read_exact(&mut buffer).is_err() {
            break;
        }
        frames.push((
            ColorImage::from_rgba_unmultiplied([out_width as usize, out_height as usize], &buffer),
            delay,
        ));
    }
    let _ = child.kill();
    let _ = child.wait();
    (!frames.is_empty()).then_some(Decoded { frames })
}

#[cfg(test)]
mod tests {
    #[test]
    fn clipped_animation_does_not_decode_or_schedule_frames() {
        let ctx = egui::Context::default();
        let path = std::path::Path::new("offscreen.gif");
        let mut delay = Duration::ZERO;
        for index in 0..4 {
            let mut output = ctx.run_ui(
                egui::RawInput {
                    time: Some(index as f64),
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(200.0, 200.0),
                    )),
                    ..Default::default()
                },
                |ui| {
                    let rect =
                        egui::Rect::from_min_size(egui::pos2(0.0, 1000.0), egui::vec2(50.0, 50.0));
                    assert!(matches!(
                        super::frame(ui, path, rect, true),
                        super::Frame::Pending
                    ));
                },
            );
            delay = output.viewport_output[&egui::ViewportId::ROOT].repaint_delay;
            output.textures_delta.clear();
        }
        assert!(super::cache(&ctx).0.lock().unwrap().entries.is_empty());
        assert!(
            delay > Duration::from_secs(1),
            "offscreen media requested {delay:?}"
        );
    }

    use super::*;

    #[test]
    fn a_video_frame_from_ffmpeg_keeps_its_shape_within_the_largest_frame() {
        assert_eq!(ffmpeg_size(640, 480), Some((320, 240)));
        assert_eq!(ffmpeg_size(100, 51), Some((100, 50)));
        assert_eq!(ffmpeg_size(1080, 1920), Some((320, 568)));
        assert_eq!(ffmpeg_size(0, 480), None);
        for (width, height) in [(320, 16_384), (1, u32::MAX), (u32::MAX, 1), (4000, 60_000)] {
            let (wide, tall) = ffmpeg_size(width, height).unwrap();
            assert!((1..=MAX_WIDTH).contains(&wide), "{width}x{height}: {wide}");
            assert!((2..=MAX_HEIGHT).contains(&tall), "{width}x{height}: {tall}");
        }
    }

    /// A video is read, and a list that names one is not followed.
    #[test]
    #[ignore = "needs ffmpeg and ffprobe"]
    fn a_received_file_is_read_as_a_video_or_not_at_all() {
        let folder = tempfile::tempdir().unwrap();
        let video = folder.path().join("video.mkv");
        let made = Command::new(crate::media_tools::detect("ffmpeg").unwrap())
            .args(["-v", "error", "-f", "lavfi", "-i", "testsrc=d=1:s=64x48"])
            .args(["-c:v", "mpeg4"])
            .arg(&video)
            .stdin(Stdio::null())
            .status();
        assert!(made.is_ok_and(|status| status.success()));
        let list = folder.path().join("list.mkv");
        std::fs::write(&list, "ffconcat version 1.0\nfile video.mkv\n").unwrap();
        let read = decode_with_ffmpeg(&video, 1).expect("the video is read");
        assert_eq!(read.frames[0].0.size, [64, 48]);
        assert!(decode_with_ffmpeg(&list, 1).is_none());
    }

    /// A video being sent gets its picture, size, and length from its bytes.
    #[test]
    fn a_video_says_its_size_and_length_and_shows_a_frame() {
        let bytes = include_bytes!("../tests/fixtures/video/sample.mp4");
        let poster = poster(bytes).expect("an MP4");
        assert_eq!((poster.width, poster.height, poster.seconds), (320, 180, 3));
        let picture = poster.picture.expect("H.264 decodes in-process");
        assert_eq!(picture.width() * 180, picture.height() * 320);
        // Bars of colour, not a blank frame.
        let first = picture.get_pixel(4, picture.height() / 2);
        let last = picture.get_pixel(picture.width() - 4, picture.height() / 2);
        assert_ne!(first, last);
        assert!(super::poster(b"not a video").is_none());
    }

    /// Verifies animated WebP frame disposal.
    #[test]
    fn a_moving_subject_leaves_no_trace_behind() {
        use webp_animation::prelude::*;
        let side = 64u32;
        let square = |x0: u32, y0: u32, color: [u8; 4]| {
            let mut frame = vec![0u8; (side * side * 4) as usize];
            for y in y0..y0 + 16 {
                for x in x0..x0 + 16 {
                    let at = ((y * side + x) * 4) as usize;
                    frame[at..at + 4].copy_from_slice(&color);
                }
            }
            frame
        };
        let mut encoder = Encoder::new((side, side)).expect("encoder");
        encoder
            .add_frame(&square(0, 0, [255, 0, 0, 255]), 0)
            .expect("frame");
        encoder
            .add_frame(&square(40, 40, [0, 255, 0, 255]), 100)
            .expect("frame");
        let webp = encoder.finalize(200).expect("finalizes");
        let dir = std::env::temp_dir().join(format!("solmu-ghost-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("dir");
        let path = dir.join("moving.webp");
        std::fs::write(&path, &webp).expect("writes");
        let decoded = decode(&path, MAX_FRAMES).expect("decodes");
        assert_eq!(decoded.frames.len(), 2);
        let second = &decoded.frames[1].0;
        let old = second.pixels[8 * second.width() + 8];
        assert_eq!(old.a(), 0, "the first frame's square is gone: {old:?}");
        let new = second.pixels[48 * second.width() + 48];
        assert!(new.a() > 200, "the second frame's square shows: {new:?}");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn animated_webp_decodes_into_frames() {
        // Two frames 100 ms apart.
        let dir = std::env::temp_dir().join(format!("solmu-anim-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("dir");
        let path = dir.join("two.gif");
        {
            let file = std::fs::File::create(&path).expect("file");
            let mut encoder = image::codecs::gif::GifEncoder::new(file);
            encoder
                .set_repeat(image::codecs::gif::Repeat::Infinite)
                .expect("repeat");
            for shade in [40u8, 200u8] {
                let frame = image::Frame::from_parts(
                    image::RgbaImage::from_pixel(8, 8, image::Rgba([shade, shade, shade, 255])),
                    0,
                    0,
                    image::Delay::from_numer_denom_ms(100, 1),
                );
                encoder.encode_frame(frame).expect("frame");
            }
        }
        let decoded = decode(&path, MAX_FRAMES).expect("decodes");
        assert_eq!(decoded.frames.len(), 2);
        assert_eq!(decoded.frames[0].1, Duration::from_millis(100));
        let _ = std::fs::remove_dir_all(dir);
    }

    /// A GIF or a sticker with more pictures than are kept plays to its end
    /// in its own time, as a clip does.
    #[test]
    fn a_long_gif_or_sticker_plays_to_its_end() {
        const PICTURES: usize = 400;
        let shade = |index: usize| (index * 255 / (PICTURES - 1)) as u8;
        let dir = tempfile::tempdir().unwrap();
        let gif = dir.path().join("long.gif");
        {
            let file = std::fs::File::create(&gif).unwrap();
            let mut encoder = image::codecs::gif::GifEncoder::new(file);
            for index in 0..PICTURES {
                let tone = shade(index);
                let picture =
                    image::RgbaImage::from_pixel(4, 4, image::Rgba([tone, tone, tone, 255]));
                let delay = image::Delay::from_numer_denom_ms(50, 1);
                let frame = image::Frame::from_parts(picture, 0, 0, delay);
                encoder.encode_frame(frame).unwrap();
            }
        }
        let webp = dir.path().join("long.webp");
        {
            let mut encoder = webp_animation::Encoder::new((4, 4)).unwrap();
            for index in 0..PICTURES {
                let tone = shade(index);
                let picture = [tone, tone, tone, 255].repeat(16);
                encoder.add_frame(&picture, index as i32 * 50).unwrap();
            }
            let bytes = encoder.finalize(PICTURES as i32 * 50).unwrap();
            std::fs::write(&webp, &bytes[..]).unwrap();
        }
        for path in [&gif, &webp] {
            let decoded = decode(path, MAX_FRAMES).expect("decodes");
            assert!(
                (MAX_FRAMES / 2..=MAX_FRAMES).contains(&decoded.frames.len()),
                "{} pictures of {path:?}",
                decoded.frames.len()
            );
            let total: Duration = decoded.frames.iter().map(|(_, shown)| *shown).sum();
            assert!(
                total.abs_diff(Duration::from_secs(20)) <= Duration::from_millis(100),
                "{path:?} plays for {total:?}"
            );
            let last = decoded.frames.last().unwrap().0.pixels[0];
            assert!(last.r() > 245, "{path:?} ends with {last:?}");
        }
    }

    /// The clip is in the repository, so the test never depends on an
    /// installed ffmpeg: 45 frames of 320 by 180 at 15 a second.
    #[test]
    fn an_mp4_decodes_in_process_and_keeps_its_timing() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/video/sample.mp4");
        let decoded = decode(&path, 5).expect("decodes");
        assert_eq!(decoded.frames.len(), 5);
        for (picture, shown) in &decoded.frames {
            assert_eq!(picture.width() * 180, picture.height() * 320);
            assert!(
                shown.abs_diff(Duration::from_secs(1) / 15) <= Duration::from_millis(1),
                "one frame at 15 a second: {shown:?}"
            );
        }
        assert_ne!(
            decoded.frames[0].0, decoded.frames[4].0,
            "the frames are not one picture repeated"
        );
    }

    /// The sample video with the four bytes `at` bytes into each `name` box
    /// replaced by `value`.
    fn damaged(name: &[u8; 4], at: usize, value: u32) -> Vec<u8> {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/video/sample.mp4");
        let mut bytes = std::fs::read(path).unwrap();
        let places: Vec<usize> = (0..bytes.len() - 24)
            .filter(|&place| &bytes[place..place + 4] == name)
            .collect();
        assert!(!places.is_empty());
        for place in places {
            bytes[place + at..place + at + 4].copy_from_slice(&value.to_be_bytes());
        }
        bytes
    }

    /// A frame that says it is larger than the file is not read.
    #[test]
    fn a_frame_larger_than_its_file_is_no_frame() {
        let open = |bytes: Vec<u8>| {
            let size = bytes.len() as u64;
            mp4::Mp4Reader::read_header(std::io::Cursor::new(bytes), size).unwrap()
        };
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/video/sample.mp4");
        let honest = std::fs::read(path).unwrap();
        let largest = honest.len() as u32;
        let mut video = open(honest);
        let track = *video.tracks().keys().next().unwrap();
        assert!(read_sample(&mut video, track, 1).unwrap().is_some());
        // The one size that all frames are said to have.
        let fits = |told: u32| {
            let video = open(damaged(b"stsz", 8, told));
            sample_fits(&video.tracks()[&track], 1, video.size())
        };
        assert!(fits(largest));
        assert!(!fits(largest + 1));
    }

    /// A video without its table of times made the MP4 reader panic.
    #[test]
    fn a_video_without_its_times_shows_nothing_and_ends_nothing() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("broken.mp4");
        std::fs::write(&path, damaged(b"stts", 8, 0)).unwrap();
        let ctx = egui::Context::default();
        let inbox = Inbox::default();
        let started = Instant::now();
        // The decoder slots are shared with the tests that run beside this
        // one. A busy one is asked again, as a drawn animation does.
        loop {
            match start_decode(&ctx, &inbox, &path, false) {
                Start::Started => break,
                Start::Busy => {
                    assert!(started.elapsed() < Duration::from_secs(60), "no free slot");
                    std::thread::sleep(Duration::from_millis(5));
                }
                Start::Failed => panic!("the decoder thread did not start"),
            }
        }
        let arrived = loop {
            if let Some(arrived) = inbox.0.lock().unwrap().pop() {
                break arrived;
            }
            assert!(started.elapsed() < Duration::from_secs(60), "no answer");
            std::thread::sleep(Duration::from_millis(5));
        };
        assert!(arrived.1.is_none());
    }

    #[test]
    fn a_picture_far_taller_than_wide_is_kept_small() {
        let tall = to_color_image(&image::RgbaImage::new(4, 20_000));
        assert_eq!(tall.size, [1, MAX_HEIGHT as usize]);
        let wide = to_color_image(&image::RgbaImage::new(640, 360));
        assert_eq!(wide.size, [320, 180]);
    }

    #[test]
    fn a_still_webp_is_not_an_animation() {
        let dir = std::env::temp_dir().join(format!("solmu-still-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("dir");
        let path = dir.join("still.webp");
        image::RgbaImage::from_pixel(4, 4, image::Rgba([1, 2, 3, 255]))
            .save(&path)
            .expect("saves");
        assert!(decode(&path, MAX_FRAMES).is_none());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_paused_animation_stays_idle_and_restarts_at_the_first_frame() {
        let ctx = egui::Context::default();
        let path = PathBuf::from("paused.gif");
        let frames = [egui::Color32::WHITE, egui::Color32::BLACK]
            .into_iter()
            .enumerate()
            .map(|(index, color)| {
                (
                    ctx.load_texture(
                        format!("paused-frame-{index}"),
                        ColorImage::new([1, 1], vec![color]),
                        TextureOptions::LINEAR,
                    ),
                    Duration::from_secs(60),
                )
            })
            .collect::<Vec<_>>();
        let first = frames[0].0.id();
        cache(&ctx)
            .0
            .lock()
            .expect("animation cache")
            .entries
            .insert(
                path.clone(),
                Entry::Ready(Playing {
                    frames,
                    total: Duration::from_secs(120),
                    // Without a playback-state reset, the next animated pass
                    // would land halfway through the second frame.
                    started: Instant::now() - Duration::from_secs(90),
                    last_drawn: Instant::now(),
                    animating: false,
                    played_in: 0,
                    complete: true,
                    upgrading: false,
                }),
            );
        // Settle texture uploads before checking the paused frame itself.
        for _ in 0..3 {
            let mut output = ctx.run_ui(egui::RawInput::default(), |_| {});
            output.textures_delta.clear();
        }
        let mut output = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(200.0, 200.0),
                )),
                ..Default::default()
            },
            |ui| {
                let (rect, _) =
                    ui.allocate_exact_size(egui::vec2(50.0, 50.0), egui::Sense::hover());
                assert!(matches!(frame(ui, &path, rect, false), Frame::Ready(_)));
            },
        );
        let delay = output.viewport_output[&egui::ViewportId::ROOT].repaint_delay;
        output.textures_delta.clear();
        assert!(
            delay > Duration::from_secs(1),
            "a paused frame requested another repaint after {delay:?}"
        );

        let mut resumed = None;
        let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
            let (rect, _) = ui.allocate_exact_size(egui::vec2(50.0, 50.0), egui::Sense::hover());
            if let Frame::Ready(texture) = frame(ui, &path, rect, true) {
                resumed = Some(texture.id());
            }
        });
        output.textures_delta.clear();
        assert_eq!(resumed, Some(first));
    }

    #[test]
    fn a_visible_animation_is_not_evicted_or_redecoded_while_idle() {
        let ctx = egui::Context::default();
        let path = PathBuf::from("idle-visible.gif");
        let frames = [egui::Color32::WHITE, egui::Color32::BLACK]
            .into_iter()
            .enumerate()
            .map(|(index, color)| {
                (
                    ctx.load_texture(
                        format!("idle-visible-frame-{index}"),
                        ColorImage::new([1, 1], vec![color]),
                        TextureOptions::LINEAR,
                    ),
                    Duration::from_secs(60),
                )
            })
            .collect::<Vec<_>>();
        let first = frames[0].0.id();
        cache(&ctx)
            .0
            .lock()
            .expect("animation cache")
            .entries
            .insert(
                path.clone(),
                Entry::Ready(Playing {
                    frames,
                    total: Duration::from_secs(120),
                    started: Instant::now(),
                    // A visible animation whose last draw was long ago: with
                    // event-driven repaints it can go this long without a frame.
                    last_drawn: Instant::now() - IDLE - Duration::from_secs(10),
                    animating: false,
                    played_in: 0,
                    complete: true,
                    upgrading: false,
                }),
            );
        let mut output = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(200.0, 200.0),
                )),
                ..Default::default()
            },
            |ui| {
                let (rect, _) =
                    ui.allocate_exact_size(egui::vec2(50.0, 50.0), egui::Sense::hover());
                assert!(matches!(frame(ui, &path, rect, false), Frame::Ready(_)));
            },
        );
        output.textures_delta.clear();
        // Still decoded, same first frame: not evicted, not re-decoded.
        let store = cache(&ctx);
        let animations = store.0.lock().expect("animation cache");
        let entries = &animations.entries;
        let Entry::Ready(playing) = entries.get(&path).expect("still cached") else {
            panic!("the visible animation was evicted");
        };
        assert_eq!(playing.frames[0].0.id(), first);
    }

    #[test]
    fn an_unseen_animation_is_evicted_after_idle() {
        let ctx = egui::Context::default();
        let stale = PathBuf::from("stale.gif");
        let fresh = PathBuf::from("fresh.gif");
        let frames = |name: &str| {
            [egui::Color32::WHITE, egui::Color32::BLACK]
                .into_iter()
                .enumerate()
                .map(|(index, color)| {
                    (
                        ctx.load_texture(
                            format!("{name}-frame-{index}"),
                            ColorImage::new([1, 1], vec![color]),
                            TextureOptions::LINEAR,
                        ),
                        Duration::from_secs(60),
                    )
                })
                .collect::<Vec<_>>()
        };
        cache(&ctx)
            .0
            .lock()
            .expect("animation cache")
            .entries
            .insert(
                stale.clone(),
                Entry::Ready(Playing {
                    frames: frames("stale"),
                    total: Duration::from_secs(120),
                    started: Instant::now(),
                    last_drawn: Instant::now() - IDLE - Duration::from_secs(10),
                    animating: false,
                    played_in: 0,
                    complete: true,
                    upgrading: false,
                }),
            );
        cache(&ctx)
            .0
            .lock()
            .expect("animation cache")
            .entries
            .insert(
                fresh.clone(),
                Entry::Ready(Playing {
                    frames: frames("fresh"),
                    total: Duration::from_secs(120),
                    started: Instant::now(),
                    last_drawn: Instant::now(),
                    animating: false,
                    played_in: 0,
                    complete: true,
                    upgrading: false,
                }),
            );
        let mut output = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(200.0, 200.0),
                )),
                ..Default::default()
            },
            |ui| {
                let (rect, _) =
                    ui.allocate_exact_size(egui::vec2(50.0, 50.0), egui::Sense::hover());
                assert!(matches!(frame(ui, &fresh, rect, false), Frame::Ready(_)));
            },
        );
        output.textures_delta.clear();
        // A sweep cannot tell an animation that is off screen from one that has
        // not had its `frame` call yet in this pass, so it only marks what it
        // finds idle.
        {
            let store = cache(&ctx);
            let animations = store.0.lock().expect("animation cache");
            assert!(
                animations.entries.contains_key(&stale),
                "the first sweep only marks the unseen animation"
            );
            assert!(
                animations.idle.contains(&stale),
                "the unseen path is marked"
            );
        }
        // A whole sweep later it is still undrawn, so it is evicted.
        {
            let store = cache(&ctx);
            let mut animations = store.0.lock().expect("animation cache");
            animations.last_sweep = Some(Instant::now() - IDLE - Duration::from_secs(10));
            let Entry::Ready(playing) = animations
                .entries
                .get_mut(&stale)
                .expect("the marked animation is still cached")
            else {
                panic!("the unseen animation was evicted before its second sweep");
            };
            playing.last_drawn = Instant::now() - IDLE - Duration::from_secs(20);
        }
        let mut output = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(200.0, 200.0),
                )),
                ..Default::default()
            },
            |ui| {
                let (rect, _) =
                    ui.allocate_exact_size(egui::vec2(50.0, 50.0), egui::Sense::hover());
                assert!(matches!(frame(ui, &fresh, rect, false), Frame::Ready(_)));
            },
        );
        output.textures_delta.clear();
        let store = cache(&ctx);
        let animations = store.0.lock().expect("animation cache");
        assert!(
            animations.entries.contains_key(&fresh),
            "the drawn animation stays"
        );
        assert!(
            !animations.entries.contains_key(&stale),
            "an unseen animation must be evicted once it misses a sweep"
        );
    }

    #[test]
    fn frames_arriving_between_sweeps_still_respect_the_budget() {
        let ctx = egui::Context::default();
        let old = PathBuf::from("old.gif");
        let new = PathBuf::from("new.gif");
        let count = MAX_RESIDENT_FRAMES / 2 + 1;
        let frames: Vec<_> = (0..count)
            .map(|index| {
                (
                    ctx.load_texture(
                        format!("old-frame-{index}"),
                        ColorImage::new([1, 1], vec![egui::Color32::WHITE]),
                        TextureOptions::LINEAR,
                    ),
                    Duration::from_millis(50),
                )
            })
            .collect();
        {
            let store = cache(&ctx);
            let mut animations = store.0.lock().expect("animation cache");
            animations.entries.insert(
                old.clone(),
                Entry::Ready(Playing {
                    frames,
                    total: Duration::from_secs(10),
                    started: Instant::now(),
                    last_drawn: Instant::now() - Duration::from_secs(1),
                    animating: false,
                    played_in: 0,
                    complete: true,
                    upgrading: false,
                }),
            );
            // No sweep is due during this frame.
            animations.last_sweep = Some(Instant::now());
        }
        inbox(&ctx).0.lock().expect("inbox").push((
            new.clone(),
            Some(Decoded {
                frames: (0..count)
                    .map(|_| {
                        (
                            ColorImage::new([1, 1], vec![egui::Color32::BLACK]),
                            Duration::from_millis(50),
                        )
                    })
                    .collect(),
            }),
            true,
        ));
        let mut output = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(200.0, 200.0),
                )),
                ..Default::default()
            },
            |ui| {
                let (rect, _) =
                    ui.allocate_exact_size(egui::vec2(50.0, 50.0), egui::Sense::hover());
                assert!(matches!(frame(ui, &new, rect, false), Frame::Ready(_)));
            },
        );
        output.textures_delta.clear();
        let store = cache(&ctx);
        let animations = store.0.lock().expect("animation cache");
        assert!(
            animations.entries.contains_key(&new),
            "the drawn animation stays"
        );
        // The old animation was drawn a second ago and may still be on
        // screen, so it keeps its poster instead of flashing a placeholder.
        let Some(Entry::Ready(old)) = animations.entries.get(&old) else {
            panic!("a recently drawn animation keeps its poster");
        };
        assert_eq!(old.frames.len(), 1);
        assert!(!old.complete, "it decodes again when it next plays");
    }

    /// WhatsApp stickers can carry their EXIF metadata ahead of the animation.
    #[test]
    fn a_sticker_with_metadata_before_its_frames_still_plays() {
        let dir = tempfile::tempdir().expect("temp");
        let plain = std::fs::read(animated_webp(dir.path(), "plain.webp", 3)).expect("reads");
        assert_eq!(&plain[12..16], b"VP8X");
        let mut bytes = plain[..30].to_vec();
        bytes[20] |= 0x08;
        bytes.extend_from_slice(b"EXIF");
        bytes.extend_from_slice(&8u32.to_le_bytes());
        bytes.extend_from_slice(b"MM\0*\0\0\0\x08");
        bytes.extend_from_slice(&plain[30..]);
        let size = (bytes.len() - 8) as u32;
        bytes[4..8].copy_from_slice(&size.to_le_bytes());
        let path = dir.path().join("sticker.webp");
        std::fs::write(&path, &bytes).expect("writes");
        assert!(webp_moves(&bytes));
        let decoded = decode(&path, MAX_FRAMES).expect("decodes");
        assert_eq!(decoded.frames.len(), 3);
    }

    #[test]
    fn a_webp_moves_when_its_header_says_so() {
        // A colour profile ahead of the animation chunk, as other apps write.
        let mut moving = b"RIFF\0\0\0\0WEBPVP8X\x0a\0\0\0\x22\0\0\0\0\0\0\0\0\0".to_vec();
        moving.extend_from_slice(b"ICCP\x00\x01\0\0");
        moving.extend(std::iter::repeat_n(0u8, 256));
        moving.extend_from_slice(b"ANIM");
        assert!(webp_moves(&moving[..64]), "the VP8X flag is enough");
        let still = b"RIFF\0\0\0\0WEBPVP8X\x0a\0\0\0\x10\0\0\0\0\0\0\0\0\0";
        assert!(!webp_moves(still), "alpha alone is not motion");
        assert!(!webp_moves(b"RIFF\0\0\0\0WEBPVP8 \0\0\0\0\x02\0\0\0"));
        assert!(webp_moves(b"RIFF\0\0\0\0WEBPANIM"));
        assert!(!webp_moves(b"GIF89aANIM"));
        assert!(!webp_moves(b"RIFF"));
    }

    /// An animated WebP of `count` 8x8 frames that all differ.
    fn animated_webp(dir: &Path, name: &str, count: i32) -> PathBuf {
        let mut encoder = webp_animation::Encoder::new((8, 8)).expect("encoder");
        for index in 0..count {
            let shade = (index * 255 / count) as u8;
            let frame =
                image::RgbaImage::from_pixel(8, 8, image::Rgba([shade, 0, 255 - shade, 255]));
            encoder.add_frame(&frame, index * 40).expect("frame");
        }
        let webp = encoder.finalize(count * 40).expect("finalizes");
        let path = dir.join(name);
        std::fs::write(&path, &*webp).expect("writes");
        path
    }

    /// Draws `paths` side by side, on screen, returning what each showed.
    fn draw_all(ctx: &egui::Context, paths: &[PathBuf], animate: bool) -> Vec<Frame> {
        let mut shown = Vec::new();
        let mut output = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(800.0, 200.0),
                )),
                ..Default::default()
            },
            |ui| {
                ui.horizontal(|ui| {
                    for path in paths {
                        let (rect, _) =
                            ui.allocate_exact_size(egui::vec2(40.0, 40.0), egui::Sense::hover());
                        shown.push(frame(ui, path, rect, animate));
                    }
                });
            },
        );
        output.textures_delta.clear();
        shown
    }

    /// A sticker playing in one place keeps playing while the same file is
    /// drawn paused elsewhere in the same pass, as a chat bubble is behind the
    /// sticker viewer.
    #[test]
    fn a_paused_copy_does_not_hold_a_playing_one_on_its_first_frame() {
        let dir = tempfile::tempdir().expect("temp");
        let path = animated_webp(dir.path(), "shared.webp", 4);
        let ctx = egui::Context::default();
        let pass = || {
            let mut playing = None;
            let mut output = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(800.0, 200.0),
                    )),
                    ..Default::default()
                },
                |ui| {
                    ui.horizontal(|ui| {
                        let (bubble, _) =
                            ui.allocate_exact_size(egui::vec2(40.0, 40.0), egui::Sense::hover());
                        let _ = frame(ui, &path, bubble, false);
                        let (viewer, _) =
                            ui.allocate_exact_size(egui::vec2(40.0, 40.0), egui::Sense::hover());
                        if let Frame::Ready(texture) = frame(ui, &path, viewer, true) {
                            playing = Some(texture.id());
                        }
                    });
                },
            );
            output.textures_delta.clear();
            playing
        };
        let mut seen = HashSet::new();
        let deadline = Instant::now() + Duration::from_secs(20);
        while seen.len() < 3 && Instant::now() < deadline {
            seen.extend(pass());
            std::thread::sleep(Duration::from_millis(15));
        }
        assert!(seen.len() >= 3, "the viewer showed {} frames", seen.len());
    }

    /// Draws until every path shows a frame, or panics after a few seconds.
    fn settle(ctx: &egui::Context, paths: &[PathBuf], animate: bool) {
        let deadline = Instant::now() + Duration::from_secs(20);
        while !draw_all(ctx, paths, animate)
            .iter()
            .all(|shown| matches!(shown, Frame::Ready(_)))
        {
            assert!(Instant::now() < deadline, "the animations never settled");
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    #[test]
    fn paused_stickers_beyond_the_frame_budget_stay_on_screen() {
        // A sticker picker full of animated stickers holds more frames than
        // the budget. Fully decoded, each arrival evicted a tile still on
        // screen, which decoded again and evicted another: tiles flickered
        // between the sticker and its placeholder for as long as the picker
        // stayed open (#165).
        let dir = std::env::temp_dir().join(format!("solmu-budget-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("dir");
        let per_file = 80;
        let paths: Vec<_> = (0..MAX_RESIDENT_FRAMES / per_file as usize + 2)
            .map(|index| animated_webp(&dir, &format!("tile-{index}.webp"), per_file))
            .collect();
        let ctx = egui::Context::default();
        settle(&ctx, &paths, false);
        for _ in 0..30 {
            let shown = draw_all(&ctx, &paths, false);
            assert!(
                shown.iter().all(|shown| matches!(shown, Frame::Ready(_))),
                "a visible paused sticker fell back to its placeholder"
            );
            std::thread::sleep(Duration::from_millis(5));
        }
        let store = cache(&ctx);
        let animations = store.0.lock().expect("animation cache");
        for path in &paths {
            let Some(Entry::Ready(playing)) = animations.entries.get(path) else {
                panic!("{} is not resident", path.display());
            };
            assert_eq!(playing.frames.len(), 1, "a paused sticker holds its poster");
        }
        drop(animations);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_poster_plays_every_frame_without_a_placeholder_in_between() {
        let dir = std::env::temp_dir().join(format!("solmu-poster-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("dir");
        let paths = vec![animated_webp(&dir, "hover.webp", 3)];
        let ctx = egui::Context::default();
        settle(&ctx, &paths, false);
        let poster = match &draw_all(&ctx, &paths, false)[0] {
            Frame::Ready(texture) => texture.id(),
            _ => panic!("the poster is resident"),
        };
        // Hovering shows the poster until the other frames arrive.
        let deadline = Instant::now() + Duration::from_secs(20);
        loop {
            let shown = draw_all(&ctx, &paths, true);
            let Frame::Ready(texture) = &shown[0] else {
                panic!("playing a poster showed a placeholder");
            };
            let complete = matches!(
                cache(&ctx).0.lock().expect("cache").entries.get(&paths[0]),
                Some(Entry::Ready(playing)) if playing.complete
            );
            if complete {
                break;
            }
            assert_eq!(texture.id(), poster);
            assert!(Instant::now() < deadline, "the other frames never arrived");
            std::thread::sleep(Duration::from_millis(10));
        }
        let store = cache(&ctx);
        let animations = store.0.lock().expect("animation cache");
        let Some(Entry::Ready(playing)) = animations.entries.get(&paths[0]) else {
            panic!("the animation is resident");
        };
        assert_eq!(playing.frames.len(), 3);
        drop(animations);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_sibling_drawn_in_the_same_pass_survives_the_sweep() {
        // Two paused animations that are both on screen and both past `IDLE`,
        // the state an event-driven repaint wakes up in. The first item's
        // `frame` call runs the sweep and must not evict the second before that
        // item's own call in this pass, which would re-decode it and flash the
        // poster: exactly the flicker this module avoids.
        let ctx = egui::Context::default();
        let first_path = PathBuf::from("sibling-first.gif");
        let second_path = PathBuf::from("sibling-second.gif");
        let frames = |name: &str| {
            [egui::Color32::WHITE, egui::Color32::BLACK]
                .into_iter()
                .enumerate()
                .map(|(index, color)| {
                    (
                        ctx.load_texture(
                            format!("{name}-frame-{index}"),
                            ColorImage::new([1, 1], vec![color]),
                            TextureOptions::LINEAR,
                        ),
                        Duration::from_secs(60),
                    )
                })
                .collect::<Vec<_>>()
        };
        let mut first_textures = Vec::new();
        for (name, path) in [("first", &first_path), ("second", &second_path)] {
            let playing_frames = frames(name);
            first_textures.push(playing_frames[0].0.id());
            cache(&ctx)
                .0
                .lock()
                .expect("animation cache")
                .entries
                .insert(
                    path.clone(),
                    Entry::Ready(Playing {
                        frames: playing_frames,
                        total: Duration::from_secs(120),
                        started: Instant::now(),
                        last_drawn: Instant::now() - IDLE - Duration::from_secs(10),
                        animating: false,
                        played_in: 0,
                        complete: true,
                        upgrading: false,
                    }),
                );
        }
        // The next `frame` call is due to sweep.
        cache(&ctx).0.lock().expect("animation cache").last_sweep =
            Some(Instant::now() - IDLE - Duration::from_secs(10));
        let mut output = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(200.0, 200.0),
                )),
                ..Default::default()
            },
            |ui| {
                let (rect, _) =
                    ui.allocate_exact_size(egui::vec2(50.0, 50.0), egui::Sense::hover());
                assert!(matches!(
                    frame(ui, &first_path, rect, false),
                    Frame::Ready(_)
                ));
                let (rect, _) =
                    ui.allocate_exact_size(egui::vec2(50.0, 50.0), egui::Sense::hover());
                assert!(matches!(
                    frame(ui, &second_path, rect, false),
                    Frame::Ready(_)
                ));
            },
        );
        output.textures_delta.clear();
        let store = cache(&ctx);
        let animations = store.0.lock().expect("animation cache");
        let Entry::Ready(second) = animations
            .entries
            .get(&second_path)
            .expect("the sibling survives the sweep the first draw triggered")
        else {
            panic!("the second animation was evicted before its own frame call");
        };
        assert_eq!(
            second.frames[0].0.id(),
            first_textures[1],
            "the sibling keeps its decoded frames instead of re-decoding"
        );
    }
}

#[cfg(test)]
mod probe {
    use super::*;

    /// Decodes the file in `SOLMU_MP4_PROBE`:
    /// `SOLMU_MP4_PROBE=some.mp4 cargo test --all-features probe -- --ignored --nocapture`.
    #[test]
    #[ignore = "needs a file to look at"]
    fn decodes_the_file_named_by_the_environment() {
        let Some(path) = std::env::var_os("SOLMU_MP4_PROBE") else {
            return;
        };
        let started = Instant::now();
        let decoded = decode_mp4(Path::new(&path), MAX_FRAMES).expect("decodes in-process");
        eprintln!(
            "{} frames of {:?}, first delay {:?}, in {:?}",
            decoded.frames.len(),
            decoded.frames[0].0.size,
            decoded.frames[0].1,
            started.elapsed()
        );
        assert!(!decoded.frames.is_empty());
        let started = Instant::now();
        let bytes = std::fs::read(&path).expect("the file");
        let poster = poster(&bytes).expect("its size and length");
        eprintln!(
            "poster {:?} of {}x{}, {} s, in {:?}",
            poster.picture.as_ref().map(|picture| picture.dimensions()),
            poster.width,
            poster.height,
            poster.seconds,
            started.elapsed()
        );
    }
}

#[cfg(test)]
mod media_tool_change_tests {
    use super::*;
    #[test]
    fn changed_tool_retries_failed_media_and_detaches_late_old_failures() {
        let ctx = egui::Context::default();
        let path = PathBuf::from("failed-video.mp4");
        cache(&ctx)
            .0
            .lock()
            .unwrap()
            .entries
            .insert(path.clone(), Entry::Failed);
        let old_inbox = inbox(&ctx);
        media_tools_changed(&ctx);
        assert!(cache(&ctx).0.lock().unwrap().entries.is_empty());
        old_inbox.0.lock().unwrap().push((path, None, true));
        assert!(inbox(&ctx).0.lock().unwrap().is_empty());
    }

    /// Every frame of a clip with reordered frames comes out, in the order it
    /// is shown: the fixture has 45, with B-frames, as phones' clips do.
    #[test]
    fn a_clip_with_reordered_frames_keeps_every_frame() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/video/sample.mp4");
        let decoded = decode_mp4(&path, MAX_FRAMES).expect("the clip decodes");
        assert_eq!(decoded.frames.len(), 45);
        let total: Duration = decoded.frames.iter().map(|(_, shown)| *shown).sum();
        assert!(
            total.abs_diff(Duration::from_secs(3)) <= Duration::from_millis(50),
            "the clip keeps its three seconds: {total:?}"
        );
    }

    /// A clip with more frames than are kept plays to its end, in its own
    /// time, with fewer frames.
    #[test]
    fn a_long_clip_is_thinned_and_not_cut() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/video/sample.mp4");
        let bytes = std::fs::read(path).unwrap();
        let size = bytes.len() as u64;
        let decoded = decode_mp4_thinned(std::io::Cursor::new(bytes), size, 20, true)
            .expect("the clip decodes");
        assert_eq!(decoded.frames.len(), 15);
        let total: Duration = decoded.frames.iter().map(|(_, shown)| *shown).sum();
        assert!(
            total.abs_diff(Duration::from_secs(3)) <= Duration::from_millis(50),
            "{total:?}"
        );
    }

    /// With more GIFs in view than the budget holds, some play and the rest
    /// stand still. They used to push each other out and decode in turns.
    #[test]
    fn more_gifs_than_the_budget_holds_do_not_take_turns() {
        let dir = tempfile::tempdir().unwrap();
        let sample = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/video/sample.mp4");
        let paths: Vec<PathBuf> = (0..14)
            .map(|index| {
                let path = dir.path().join(format!("{index}.mp4"));
                std::fs::copy(&sample, &path).unwrap();
                path
            })
            .collect();
        let ctx = egui::Context::default();
        let draw = || {
            let mut output = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(200.0, 200.0),
                    )),
                    ..Default::default()
                },
                |ui| {
                    let rect = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(50.0, 50.0));
                    for path in &paths {
                        super::frame(ui, path, rect, Play::WithRoom);
                    }
                },
            );
            output.textures_delta.clear();
        };
        let complete = || -> Option<HashSet<PathBuf>> {
            let store = cache(&ctx);
            let animations = store.0.lock().unwrap();
            let mut moving = HashSet::new();
            for path in &paths {
                match animations.entries.get(path) {
                    Some(Entry::Ready(playing)) if playing.upgrading => return None,
                    Some(Entry::Ready(playing)) if playing.complete => {
                        moving.insert(path.clone());
                    }
                    Some(Entry::Ready(_)) => {}
                    _ => return None,
                }
            }
            (!moving.is_empty()).then_some(moving)
        };
        let deadline = Instant::now() + Duration::from_secs(30);
        let mut steady = 0;
        let mut before = None;
        while steady < 20 {
            assert!(Instant::now() < deadline, "the GIFs never settled");
            draw();
            let now = complete();
            steady = if now.is_some() && now == before {
                steady + 1
            } else {
                0
            };
            before = now;
            std::thread::sleep(Duration::from_millis(10));
        }
        let moving = before.unwrap().len();
        assert!((2..paths.len()).contains(&moving), "{moving} play");
    }
}
