//! Decodes pictures on a few threads.
//!
//! egui's own loader starts a thread for each picture it meets, all at once.
//! Opening a chat full of photos, or scrolling through one, then keeps every
//! core busy and leaves none for the window itself. This loader is asked
//! before that one and decodes with the same code, on at most half the cores
//! and never more than four threads. The picture asked for last goes first: it is
//! the one on screen. A picture forgotten while it waits is not decoded.
//!
//! The threads live only while there is something to decode.

use crate::decode_guard;
use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard};

use egui::ColorImage;
use egui::load::{Bytes, BytesPoll, ImageLoadResult, ImageLoader, ImagePoll, LoadError, SizeHint};

/// The most threads that decode at once, on any machine.
const MOST: usize = 4;

type Decode = dyn Fn(&[u8]) -> Result<ColorImage, String> + Send + Sync;

struct Job {
    uri: String,
    /// Which request this is: a picture forgotten and asked for again must
    /// not be answered by the first request.
    ticket: u64,
    bytes: Bytes,
    /// The longest side the graphics driver takes.
    side: usize,
    ctx: egui::Context,
}

enum Entry {
    Waiting(u64),
    Done(Result<Arc<ColorImage>, String>),
}

#[derive(Default)]
struct State {
    entries: HashMap<String, Entry>,
    /// Pictures to decode; the last is next.
    queue: Vec<Job>,
    running: usize,
    /// Whether each GIF or WebP is small enough to play; the others show
    /// their first frame.
    plays: HashMap<String, bool>,
    tickets: u64,
}

struct Shared {
    state: Mutex<State>,
    threads: usize,
    decode: Box<Decode>,
}

impl Shared {
    fn lock(&self) -> MutexGuard<'_, State> {
        self.state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }
}

/// See the module's own words.
pub struct PictureLoader {
    shared: Arc<Shared>,
}

/// Half the cores, at least one and at most [`MOST`].
fn threads(cores: usize) -> usize {
    (cores / 2).clamp(1, MOST)
}

impl PictureLoader {
    pub const ID: &'static str = egui::generate_loader_id!(PictureLoader);

    fn new(threads: usize, decode: Box<Decode>) -> Self {
        Self {
            shared: Arc::new(Shared {
                state: Mutex::default(),
                threads,
                decode,
            }),
        }
    }
}

impl PictureLoader {
    /// Whether the animation at `uri` is small enough to play; `None` until
    /// its bytes are read.
    fn plays(
        &self,
        ctx: &egui::Context,
        uri: &str,
        side: usize,
    ) -> Result<Option<bool>, LoadError> {
        if let Some(plays) = self.shared.lock().plays.get(uri) {
            return Ok(Some(*plays));
        }
        let BytesPoll::Ready { bytes, .. } = ctx.try_load_bytes(uri)? else {
            return Ok(None);
        };
        let plays = decode_guard::animation_fits(&bytes, side);
        self.shared.lock().plays.insert(uri.to_owned(), plays);
        Ok(Some(plays))
    }
}

/// Puts the loader in front of egui's own.
pub fn install(ctx: &egui::Context) {
    if ctx.is_loader_installed(PictureLoader::ID) {
        return;
    }
    let cores = std::thread::available_parallelism().map_or(1, |cores| cores.get());
    ctx.add_image_loader(Arc::new(PictureLoader::new(
        threads(cores),
        Box::new(|bytes| {
            if !decode_guard::picture_fits(bytes) {
                return Err("the picture is broken or too large".into());
            }
            egui_extras::image::load_image_bytes(bytes).map_err(|error| error.to_string())
        }),
    )));
}

/// Decodes until nothing waits.
fn serve(shared: &Shared) {
    loop {
        let job = {
            let mut state = shared.lock();
            let Some(job) = state.queue.pop() else {
                state.running -= 1;
                return;
            };
            job
        };
        // A decoder that panics on a broken file fails that picture only.
        let result = decode_guard::guarded(|| {
            (shared.decode)(&job.bytes).map(|image| decode_guard::shrunk(image, job.side))
        })
        .unwrap_or_else(|| Err("the picture could not be decoded".into()));
        let mut state = shared.lock();
        let wanted = matches!(
            state.entries.get(&job.uri),
            Some(Entry::Waiting(ticket)) if *ticket == job.ticket
        );
        if wanted {
            state
                .entries
                .insert(job.uri, Entry::Done(result.map(Arc::new)));
        }
        // The context has a lock of its own, which the window holds while it
        // asks this loader: never take it with the state locked.
        drop(state);
        if wanted {
            job.ctx.request_repaint();
        }
    }
}

impl ImageLoader for PictureLoader {
    fn id(&self) -> &str {
        Self::ID
    }

    fn load(&self, ctx: &egui::Context, uri: &str, _: SizeHint) -> ImageLoadResult {
        let side = ctx.input(|input| input.max_texture_side);
        // A frame of an animation, which egui's GIF and WebP loaders pick.
        // They decode every frame, so one too large for that is drawn here,
        // as a still.
        let uri = match egui::decode_animated_image_uri(uri) {
            Ok((animation, _)) => {
                match self.plays(ctx, animation, side) {
                    Ok(Some(true)) => return Err(LoadError::NotSupported),
                    Ok(Some(false)) => {}
                    Ok(None) => return Ok(ImagePoll::Pending { size: None }),
                    Err(error) => return Err(error),
                }
                animation
            }
            Err(_) => uri,
        };
        match self.shared.lock().entries.get(uri) {
            Some(Entry::Done(Ok(image))) => {
                return Ok(ImagePoll::Ready {
                    image: image.clone(),
                });
            }
            Some(Entry::Done(Err(error))) => return Err(LoadError::Loading(error.clone())),
            Some(Entry::Waiting(_)) => return Ok(ImagePoll::Pending { size: None }),
            None => {}
        }
        let bytes = match ctx.try_load_bytes(uri)? {
            BytesPoll::Ready { bytes, .. } => bytes,
            BytesPoll::Pending { size } => return Ok(ImagePoll::Pending { size }),
        };
        // Icons and anything else that is no photo stay with their loaders.
        if !image::guess_format(&bytes).is_ok_and(|format| format.reading_enabled()) {
            return Err(LoadError::NotSupported);
        }
        let mut state = self.shared.lock();
        state.tickets += 1;
        let ticket = state.tickets;
        state.entries.insert(uri.to_owned(), Entry::Waiting(ticket));
        state.queue.push(Job {
            uri: uri.to_owned(),
            ticket,
            bytes,
            side,
            ctx: ctx.clone(),
        });
        if state.running < self.shared.threads {
            state.running += 1;
            let shared = self.shared.clone();
            let spawned = std::thread::Builder::new()
                .name("picture-decode".into())
                .spawn(move || serve(&shared));
            if let Err(error) = spawned {
                state.running -= 1;
                // With another thread at work the picture still gets its turn.
                if state.running == 0 {
                    state.queue.clear();
                    state.entries.remove(uri);
                    return Err(LoadError::Loading(error.to_string()));
                }
            }
        }
        Ok(ImagePoll::Pending { size: None })
    }

    fn forget(&self, uri: &str) {
        let mut state = self.shared.lock();
        state.entries.remove(uri);
        state.plays.remove(uri);
        state.queue.retain(|job| job.uri != uri);
    }

    fn forget_all(&self) {
        let mut state = self.shared.lock();
        state.entries.clear();
        state.plays.clear();
        state.queue.clear();
    }

    fn byte_size(&self) -> usize {
        self.shared
            .lock()
            .entries
            .values()
            .map(|entry| match entry {
                Entry::Done(Ok(image)) => image.pixels.len() * size_of::<egui::Color32>(),
                Entry::Done(Err(error)) => error.len(),
                Entry::Waiting(_) => 0,
            })
            .sum()
    }

    fn has_pending(&self) -> bool {
        self.shared
            .lock()
            .entries
            .values()
            .any(|entry| matches!(entry, Entry::Waiting(_)))
    }
}

#[cfg(all(test, feature = "demo"))]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::time::{Duration, Instant};

    /// A picture whose first pixel is `shade`.
    fn png(shade: u8) -> Vec<u8> {
        let picture = image::RgbaImage::from_pixel(4, 4, image::Rgba([shade, 0, 0, 255]));
        let mut bytes = std::io::Cursor::new(Vec::new());
        picture
            .write_to(&mut bytes, image::ImageFormat::Png)
            .unwrap();
        bytes.into_inner()
    }

    fn uri(n: u8) -> String {
        format!("bytes://picture-{n}.png")
    }

    /// A context with the pictures `0..count` and only `loader` to decode.
    fn context(count: u8, loader: PictureLoader) -> egui::Context {
        let ctx = egui::Context::default();
        for n in 0..count {
            ctx.include_bytes(uri(n), png(n));
        }
        ctx.add_image_loader(Arc::new(loader));
        ctx
    }

    fn ask(ctx: &egui::Context, n: u8) -> ImageLoadResult {
        ctx.try_load_image(&uri(n), SizeHint::default())
    }

    fn shade(result: ImageLoadResult) -> Option<u8> {
        match result {
            Ok(ImagePoll::Ready { image }) => Some(image.pixels[0].r()),
            _ => None,
        }
    }

    fn until(what: &str, done: impl Fn() -> bool) {
        let start = Instant::now();
        while !done() {
            assert!(start.elapsed() < Duration::from_secs(20), "{what}");
            std::thread::sleep(Duration::from_millis(2));
        }
    }

    /// A gate the decoders wait at, with the shades that reached it.
    #[derive(Default)]
    struct Gate {
        open: std::sync::atomic::AtomicBool,
        now: AtomicUsize,
        most: AtomicUsize,
        order: Mutex<Vec<u8>>,
    }

    fn gated(threads: usize) -> (PictureLoader, Arc<Gate>) {
        let gate = Arc::new(Gate::default());
        let own = gate.clone();
        let loader = PictureLoader::new(
            threads,
            Box::new(move |bytes| {
                let image = egui_extras::image::load_image_bytes(bytes).unwrap();
                own.order.lock().unwrap().push(image.pixels[0].r());
                let now = own.now.fetch_add(1, Ordering::SeqCst) + 1;
                own.most.fetch_max(now, Ordering::SeqCst);
                while !own.open.load(Ordering::SeqCst) {
                    std::thread::sleep(Duration::from_millis(1));
                }
                own.now.fetch_sub(1, Ordering::SeqCst);
                Ok(image)
            }),
        );
        (loader, gate)
    }

    #[test]
    fn half_the_cores_decode_at_least_one_and_at_most_four() {
        for (cores, expected) in [(1, 1), (2, 1), (4, 2), (8, 4), (32, 4)] {
            assert_eq!(threads(cores), expected, "{cores} cores");
        }
    }

    #[test]
    fn many_pictures_share_the_threads_and_all_arrive() {
        let (loader, gate) = gated(2);
        let ctx = context(20, loader);
        for n in 0..20 {
            assert!(matches!(ask(&ctx, n), Ok(ImagePoll::Pending { .. })));
        }
        until("two decode", || gate.now.load(Ordering::SeqCst) == 2);
        std::thread::sleep(Duration::from_millis(50));
        gate.open.store(true, Ordering::SeqCst);
        until("all arrive", || {
            (0..20).all(|n| shade(ask(&ctx, n)) == Some(n))
        });
        assert_eq!(gate.most.load(Ordering::SeqCst), 2, "never more at once");
        assert_eq!(gate.order.lock().unwrap().len(), 20, "each decoded once");
    }

    #[test]
    fn the_newest_goes_first_and_a_forgotten_one_not_at_all() {
        let (loader, gate) = gated(1);
        let ctx = context(5, loader);
        let _ = ask(&ctx, 0);
        until("the first decodes", || {
            gate.order.lock().unwrap().len() == 1
        });
        for n in 1..5 {
            let _ = ask(&ctx, n);
        }
        // Scrolled away while it waited.
        ctx.forget_image(&uri(3));
        gate.open.store(true, Ordering::SeqCst);
        until("the rest arrive", || {
            [0, 1, 2, 4].iter().all(|&n| shade(ask(&ctx, n)) == Some(n))
        });
        assert_eq!(*gate.order.lock().unwrap(), [0, 4, 2, 1]);
    }

    #[test]
    fn a_decoder_that_panics_fails_only_its_own_picture() {
        let loader = PictureLoader::new(
            1,
            Box::new(|bytes| {
                let image = egui_extras::image::load_image_bytes(bytes).unwrap();
                assert_ne!(image.pixels[0].r(), 1, "a broken file");
                Ok(image)
            }),
        );
        let ctx = context(3, loader);
        for n in 0..3 {
            let _ = ask(&ctx, n);
        }
        until("the others arrive", || {
            shade(ask(&ctx, 0)) == Some(0) && shade(ask(&ctx, 2)) == Some(2)
        });
        until("the broken one fails", || ask(&ctx, 1).is_err());
    }

    /// The app's own setup sends photos here and leaves icons to theirs.
    /// What the app's own decoder makes of `bytes` as a file called `name`,
    /// drawn as an image.
    fn drawn(name: &str, bytes: Vec<u8>) -> Result<[usize; 2], String> {
        let ctx = egui::Context::default();
        egui_extras::install_image_loaders(&ctx);
        install(&ctx);
        let uri = format!("bytes://{name}");
        ctx.include_bytes(uri.clone(), bytes);
        let start = Instant::now();
        loop {
            match egui::Image::new(uri.clone()).load_for_size(&ctx, egui::vec2(100.0, 100.0)) {
                Ok(egui::load::TexturePoll::Ready { texture }) => {
                    return Ok([texture.size.x as usize, texture.size.y as usize]);
                }
                Ok(egui::load::TexturePoll::Pending { .. }) => {
                    assert!(start.elapsed() < Duration::from_secs(60), "{name}");
                    std::thread::sleep(Duration::from_millis(2));
                }
                Err(error) => return Err(error.to_string()),
            }
        }
    }

    /// The painter stops the app over a side longer than the driver takes,
    /// 2048 points here.
    #[test]
    fn a_picture_longer_than_the_driver_takes_is_drawn_smaller() {
        let mut long = std::io::Cursor::new(Vec::new());
        image::RgbaImage::new(40_000, 2)
            .write_to(&mut long, image::ImageFormat::Png)
            .unwrap();
        assert_eq!(drawn("long.png", long.into_inner()), Ok([2048, 1]));
        assert_eq!(drawn("small.png", png(9)), Ok([4, 4]));
    }

    /// A thousand frames of this size would take 16 GB.
    #[test]
    fn an_animation_too_large_to_keep_shows_its_first_frame() {
        let gif = decode_guard::tests::gif;
        assert_eq!(drawn("large.gif", gif(2000, 2000, 1000)), Ok([2000, 2000]));
        assert_eq!(drawn("small.gif", gif(20, 10, 3)), Ok([20, 10]));
    }

    #[test]
    fn a_picture_that_declares_too_many_pixels_is_not_decoded() {
        let refused = drawn("huge.gif", decode_guard::tests::gif(60_000, 60_000, 1));
        assert!(refused.unwrap_err().contains("too large"));
    }

    #[test]
    fn the_app_decodes_photos_here_and_icons_as_before() {
        let ctx = egui::Context::default();
        crate::theme::install(&ctx);
        assert!(ctx.is_loader_installed(PictureLoader::ID));
        let loader = PictureLoader::new(1, Box::new(|_| Err("not reached".into())));
        let svg = "bytes://drawing.svg";
        ctx.include_bytes(svg, b"<svg xmlns='http://www.w3.org/2000/svg'/>");
        assert!(matches!(
            loader.load(&ctx, svg, SizeHint::default()),
            Err(LoadError::NotSupported)
        ));
        assert!(!loader.has_pending());
    }
}
