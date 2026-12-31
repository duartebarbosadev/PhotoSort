//! Loads the photos on screen, several at a time, and otherwise builds the
//! opened folder's display previews and grid thumbnails on disk, so browsing
//! and Review find them ready instead of decoding each photo when it is first
//! shown. A photo on screen always goes before one that is only built ahead.
//!
//! The image worker takes photos on screen from the same queue, between its
//! other work, and previews first when it is idle. It alone loads videos and
//! whatever a builder failed at, so a failure is only reported by the worker
//! with the whole decode allowance.
//! Each builder owns its own pipeline and keeps nothing in memory; the disk
//! cache is the only thing shared, and its writes are atomic.
use super::{Event, Publisher, Wake};
use crate::core::{
    cache::{Control, Limits},
    memory::Pressure,
    model::{Media, MediaId, MediaKind},
    pipeline::{Asset, Pipeline},
    raw_look::{self, RawLook},
};
use std::{
    collections::{HashSet, VecDeque},
    path::PathBuf,
    sync::{
        Arc, Condvar, Mutex,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    thread,
    time::Duration,
};

/// Previews and thumbnails that may wait for a thread. Few previews: the
/// window asks again for what is still on screen, so stepping fast through
/// photos is followed at once. It limits its thumbnails itself.
const PREVIEWS_WAITING: usize = 4;
const THUMBNAILS_WAITING: usize = 48;

/// A photo on screen: its preview, or its thumbnail.
pub(super) struct Shown {
    pub epoch: u64,
    pub media: Media,
    pub preview: bool,
    /// A builder could not load it.
    failed: bool,
}
/// What a builder does next.
enum Task {
    Show(Shown),
    Build(Media),
}
impl Task {
    fn photo(&self) -> &Media {
        match self {
            Self::Show(shown) => &shown.media,
            Self::Build(media) => media,
        }
    }
}
/// What is on screen and what is being built. A new folder replaces both;
/// threads notice through the epoch and `generation`, and drop the photo they
/// are on.
#[derive(Default)]
struct Queue {
    /// Photos on screen no thread has taken yet.
    shown: VecDeque<Shown>,
    /// Photos any thread is on right now, so none is decoded twice at once.
    loading: HashSet<MediaId>,
    /// The image worker waits for work. A preview is left to it then: it
    /// decodes on all cores, and remembers the photo for going back to it.
    image_worker_idle: bool,
    media: Arc<Vec<Media>>,
    /// Indices of `media` in build order: outward from the photo on screen,
    /// which comes last.
    order: Vec<usize>,
    next: usize,
    /// Builders on a photo right now.
    busy: usize,
    limits: Limits,
    look: RawLook,
    /// Disk bytes all threads wrote for this folder.
    written: u64,
    /// The most photos built at a time, while an analysis run needs the
    /// cores; see `Screen::limit`.
    limit: Option<usize>,
}
impl Queue {
    /// The next photo for a builder, if there is one it may take now.
    fn take(&mut self, pressure: Pressure, disk: bool) -> Option<Task> {
        // Someone waits for a photo on screen, so one builder helps even next
        // to an analysis or when memory is short, but not once it has run out.
        let helpers = match pressure {
            // Without the disk cache only the image worker remembers what it
            // decoded; a builder's work would be thrown away.
            _ if !disk => 0,
            Pressure::Normal => self.limit.map_or(usize::MAX, |limit| limit.max(1)),
            Pressure::Warn => 1,
            Pressure::Critical => 0,
        };
        let idle = self.image_worker_idle;
        if self.busy < helpers
            && let Some(shown) = self.take_shown(|s| {
                !s.failed && Pipeline::shared_decode(&s.media) && !(s.preview && idle)
            })
        {
            self.busy += 1;
            return Some(Task::Show(shown));
        }
        // The system is short of memory: wait instead of adding to it.
        if pressure > Pressure::Normal {
            return None;
        }
        // Stop well before the limit: building more would only push out
        // previews made a moment ago.
        let room = u64::from(self.limits.disk_mib) * crate::core::cache::MIB / 4 * 3;
        if self.next < self.order.len() && self.written >= room {
            // Out of room: the rest counts as looked at.
            self.next = self.order.len();
        }
        if self.limit.is_some_and(|limit| self.busy >= limit) {
            return None;
        }
        // One on screen, or whose build is out of date and still stopping, is
        // looked at later.
        let free = (self.next..self.order.len()).find(|&n| {
            let id = self.media[self.order[n]].id;
            !self.loading.contains(&id) && self.shown.iter().all(|s| s.media.id != id)
        })?;
        self.order.swap(self.next, free);
        let media = self.media[self.order[self.next]].clone();
        self.next += 1;
        self.loading.insert(media.id);
        self.busy += 1;
        Some(Task::Build(media))
    }
    /// The first photo on screen `wanted` accepts that nobody is on, previews
    /// before thumbnails. A photo's thumbnail waits for its preview, which
    /// makes both.
    fn take_shown(&mut self, wanted: impl Fn(&Shown) -> bool) -> Option<Shown> {
        let previewed = |id| self.shown.iter().any(|s| s.preview && s.media.id == id);
        let find = |preview| {
            self.shown.iter().position(|s| {
                let id = s.media.id;
                s.preview == preview
                    && wanted(s)
                    && !self.loading.contains(&id)
                    && (preview || !previewed(id))
            })
        };
        let shown = self.shown.remove(find(true).or_else(|| find(false))?)?;
        self.loading.insert(shown.media.id);
        Some(shown)
    }
}
/// A photo a thread is on; dropping it, also in a panic, says it is done.
pub(super) struct Taken {
    shared: Arc<Shared>,
    id: MediaId,
    builder: bool,
}
impl Drop for Taken {
    fn drop(&mut self) {
        let mut queue = self.shared.lock();
        queue.loading.remove(&self.id);
        if self.builder {
            queue.busy -= 1;
            if queue.busy == 0 && queue.next >= queue.order.len() {
                self.shared.idle.notify_all();
            }
        }
        // It may have failed, or its other size may have waited for it.
        let waiting = !queue.shown.is_empty();
        drop(queue);
        if waiting {
            self.shared.work.notify_all();
            self.shared.image_wake.notify();
        }
    }
}
/// The image worker's side of the queue.
#[derive(Clone, Default)]
pub struct Screen(Arc<Shared>);
impl Screen {
    /// At most `builders` photos are built at a time from now on, while an
    /// analysis run uses the cores; a photo being built is finished, and one
    /// builder still helps with photos on screen. `None` lifts the limit.
    pub(super) fn limit(&self, builders: Option<usize>) {
        let mut queue = self.0.lock();
        if queue.limit != builders {
            queue.limit = builders;
            drop(queue);
            self.0.work.notify_all();
        }
    }
    /// The image worker is about to wait for work, until it next takes some.
    pub(super) fn idle(&self) {
        self.0.lock().image_worker_idle = true;
    }
    /// The next photo on screen for the image worker, which can load any.
    pub(super) fn take(&self, previews_only: bool) -> Option<(Shown, Taken)> {
        let mut queue = self.0.lock();
        let shown = queue.take_shown(|s| s.preview || !previews_only);
        // What it was idle for and leaves now is for the builders.
        if std::mem::take(&mut queue.image_worker_idle) && !queue.shown.is_empty() {
            self.0.work.notify_all();
        }
        drop(queue);
        let shown = shown?;
        let taken = Taken {
            shared: self.0.clone(),
            id: shown.media.id,
            builder: false,
        };
        Some((shown, taken))
    }
}
#[derive(Default)]
struct Shared {
    queue: Mutex<Queue>,
    work: Condvar,
    /// Wakes the image worker, which waits for more than this queue.
    image_wake: Wake,
    generation: AtomicU64,
    stop: AtomicBool,
    built: AtomicU64,
    /// Signalled when the queue runs out and no builder is on a photo.
    idle: Condvar,
}
impl Shared {
    fn lock(&self) -> std::sync::MutexGuard<'_, Queue> {
        self.queue
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }
}
pub struct Builder {
    shared: Arc<Shared>,
    threads: Vec<thread::JoinHandle<()>>,
}
/// Half the cores, at most four: browsing and analysis keep the rest. Test
/// runtimes build nothing in the background, so what they count is exact.
pub(super) fn thread_count() -> usize {
    if cfg!(any(test, feature = "test-isolation")) {
        0
    } else {
        (crate::core::processing::available() / 2).clamp(1, 4)
    }
}
/// `0, 1, ..` reordered to alternate outward from `start`. `start` itself
/// goes last: it is on screen, so it is being loaded already.
fn outward(len: usize, start: usize) -> Vec<usize> {
    let start = start.min(len.saturating_sub(1));
    let mut order = Vec::with_capacity(len);
    for step in 1..len {
        order.extend(start.checked_add(step).filter(|&i| i < len));
        order.extend(start.checked_sub(step));
    }
    order.extend((start < len).then_some(start));
    order
}
impl Builder {
    pub(super) fn new(
        threads: usize,
        cache: PathBuf,
        control: Control,
        looks: raw_look::Control,
        publisher: Publisher,
        image_wake: Wake,
    ) -> Self {
        let shared = Arc::new(Shared {
            image_wake,
            ..Default::default()
        });
        // Several run next to the image worker: each takes a small share of
        // the quiet decode allowance, enough for a camera preview or a
        // half-size RAW, never a full-size decode.
        let quiet = crate::core::memory::Machine::current().quiet_allowance();
        let cap = (quiet / (threads as u64 + 2)).min(1 << 30);
        let threads = (0..threads)
            .filter_map(|n| {
                let mut pipeline = Pipeline::new(0, cache.clone());
                pipeline.share_writes(control.writes());
                pipeline.limit_quiet_allowance(cap);
                pipeline.limit_threads(1);
                let worker = Worker {
                    shared: shared.clone(),
                    control: control.clone(),
                    looks: looks.clone(),
                    publisher: publisher.clone(),
                };
                thread::Builder::new()
                    .name(format!("preview-builder-{n}"))
                    .spawn(move || {
                        worker.run(pipeline, load, |pipeline, media, stale| {
                            pipeline.build_preview(media, stale)
                        })
                    })
                    .ok()
            })
            .collect();
        Self { shared, threads }
    }
    pub(super) fn screen(&self) -> Screen {
        Screen(self.shared.clone())
    }
    /// Has a photo on screen loaded, before anything built ahead. Refused
    /// when too many wait already; the window asks again.
    pub(super) fn show(&self, epoch: u64, media: Media, preview: bool) -> Result<(), String> {
        let mut queue = self.shared.lock();
        let waiting = queue.shown.iter().filter(|s| s.preview == preview).count();
        let room = if preview {
            PREVIEWS_WAITING
        } else {
            THUMBNAILS_WAITING
        };
        if waiting >= room || self.shared.stop.load(Ordering::Acquire) {
            return Err("Image queue is full".into());
        }
        queue.shown.push_back(Shown {
            epoch,
            media,
            preview,
            failed: false,
        });
        drop(queue);
        self.shared.work.notify_all();
        self.shared.image_wake.notify();
        Ok(())
    }
    /// Builds what is missing for `media`, outward from `start` (the photo on
    /// screen). The same folder again (same photos) keeps its progress;
    /// anything else starts over.
    pub fn build(&self, media: Arc<Vec<Media>>, start: usize, limits: Limits, look: RawLook) {
        let mut queue = self.shared.lock();
        let same = queue.media.len() == media.len()
            && queue
                .media
                .iter()
                .zip(media.iter())
                .all(|(a, b)| a.id == b.id)
            && queue.limits == limits
            && queue.look == look;
        if same {
            return;
        }
        self.shared.generation.fetch_add(1, Ordering::AcqRel);
        queue.order = outward(media.len(), start);
        queue.media = media;
        queue.next = 0;
        queue.limits = limits;
        queue.look = look;
        queue.written = 0;
        drop(queue);
        self.shared.work.notify_all();
    }
    /// Stops building for the current folder, and drops what was on screen.
    pub fn clear(&self) {
        self.shared.lock().shown.clear();
        self.build(Arc::default(), 0, Limits::default(), RawLook::default());
    }
    /// Waits until every photo of the current folder was looked at and no
    /// thread is building one; false if `timeout` passed first.
    pub fn wait_idle(&self, timeout: Duration) -> bool {
        let queue = self.shared.lock();
        let (_queue, result) = self
            .shared
            .idle
            .wait_timeout_while(queue, timeout, |q| q.busy > 0 || q.next < q.order.len())
            .unwrap();
        !result.timed_out()
    }
    /// Photos built since the app started.
    pub fn built(&self) -> u64 {
        self.shared.built.load(Ordering::Relaxed)
    }
    pub fn shutdown(&mut self) {
        {
            // Under the queue's lock: a thread that has just seen `stop` unset
            // and is about to wait would otherwise miss this wakeup, and the
            // join below would never return.
            let _queue = self.shared.lock();
            self.shared.stop.store(true, Ordering::Release);
        }
        self.shared.work.notify_all();
        for thread in self.threads.drain(..) {
            let _ = thread.join();
        }
    }
}
impl Drop for Builder {
    fn drop(&mut self) {
        self.shutdown();
    }
}
/// Loads a photo on screen: its thumbnail alone when that is enough and on
/// disk already, else all of it.
pub(super) fn load(
    pipeline: &mut Pipeline,
    media: &Media,
    preview: bool,
    cancelled: &(dyn Fn() -> bool + Sync),
) -> anyhow::Result<Asset> {
    if !preview && let Some(thumbnail) = pipeline.cached_thumbnail(media, cancelled) {
        return Ok(thumbnail);
    }
    pipeline.load_cancellable(media, cancelled)
}
/// The event that puts a loaded photo on screen.
pub(super) fn loaded(
    shown: &Shown,
    asset: Asset,
    stats: Option<crate::core::pipeline::Stats>,
) -> Event {
    let pixels = if shown.preview {
        asset.pixels
    } else {
        asset.thumbnail
    };
    Event::Asset {
        id: shown.media.id,
        preview: shown.preview,
        decoder_warning: asset.decoder_warning,
        // Converted here: for a 2048 px preview that is a copy of 11 MB the
        // UI thread would otherwise make between frames.
        pixels: Arc::new(eframe::egui::ColorImage::from_rgba_unmultiplied(
            [pixels.width() as usize, pixels.height() as usize],
            pixels.as_raw(),
        )),
        metadata: asset.metadata,
        stats,
    }
}
type Cancelled<'a> = &'a (dyn Fn() -> bool + Sync);
/// One builder thread's share of the runtime.
struct Worker {
    shared: Arc<Shared>,
    control: Control,
    looks: raw_look::Control,
    publisher: Publisher,
}
impl Worker {
    /// Takes photos until told to stop. `load` loads one for the screen;
    /// `build` makes one ahead and answers whether it had to.
    fn run(
        &self,
        mut pipeline: Pipeline,
        load: impl Fn(&mut Pipeline, &Media, bool, Cancelled) -> anyhow::Result<Asset>,
        build: impl Fn(&mut Pipeline, &Media, Cancelled) -> anyhow::Result<bool>,
    ) {
        while let Some((generation, task, limits, look)) = self.next() {
            let taken = Taken {
                shared: self.shared.clone(),
                id: task.photo().id,
                builder: true,
            };
            let before = pipeline.disk_written();
            match task {
                Task::Show(shown) => self.show(&mut pipeline, shown, &load),
                Task::Build(media) => {
                    let stale = || {
                        self.shared.stop.load(Ordering::Acquire)
                            || self.shared.generation.load(Ordering::Acquire) != generation
                    };
                    pipeline.configure_cache(limits);
                    pipeline.set_raw_look(look);
                    // A decoder that panics on one photo must not end this
                    // thread.
                    let built = crate::core::crash::catch(|| build(&mut pipeline, &media, &stale))
                        .unwrap_or_else(|error| Err(anyhow::anyhow!(error)));
                    match built {
                        Ok(true) => {
                            self.shared.built.fetch_add(1, Ordering::Relaxed);
                        }
                        Ok(false) => {}
                        // The image worker reports failures when the photo is
                        // shown.
                        Err(error) => {
                            tracing::debug!(path = ?media.path, %error, "preview not built");
                        }
                    }
                }
            }
            let written = pipeline.disk_written().saturating_sub(before);
            let mut queue = self.shared.lock();
            if self.shared.generation.load(Ordering::Acquire) == generation {
                queue.written += written;
            }
            drop(queue);
            drop(taken);
        }
    }
    /// The next photo to load or build, waiting while there is none. None to
    /// stop.
    fn next(&self) -> Option<(u64, Task, Limits, RawLook)> {
        let shared = &self.shared;
        let mut queue = shared.lock();
        loop {
            if shared.stop.load(Ordering::Acquire) {
                return None;
            }
            let disk = self.control.limits().disk_mib > 0;
            if let Some(task) = queue.take(Pressure::current(), disk) {
                return Some((
                    shared.generation.load(Ordering::Acquire),
                    task,
                    queue.limits,
                    queue.look,
                ));
            }
            if queue.busy == 0 && queue.next >= queue.order.len() {
                shared.idle.notify_all();
            }
            // Nobody signals when memory is free again, nor when a photo
            // looked at later can be: look now and then.
            let held = queue.next < queue.order.len() || !queue.shown.is_empty();
            queue = if held {
                shared
                    .work
                    .wait_timeout(queue, Duration::from_secs(1))
                    .unwrap_or_else(std::sync::PoisonError::into_inner)
                    .0
            } else {
                shared
                    .work
                    .wait(queue)
                    .unwrap_or_else(std::sync::PoisonError::into_inner)
            };
        }
    }
    fn show(
        &self,
        pipeline: &mut Pipeline,
        mut shown: Shown,
        load: &impl Fn(&mut Pipeline, &Media, bool, Cancelled) -> anyhow::Result<Asset>,
    ) {
        let cancelled =
            || self.shared.stop.load(Ordering::Acquire) || self.publisher.cancelled(shown.epoch);
        pipeline.configure_cache(self.control.limits());
        let asset = loop {
            let look = self.looks.get();
            pipeline.set_raw_look(look);
            let asset = crate::core::crash::catch(|| {
                load(pipeline, &shown.media, shown.preview, &cancelled)
            })
            .unwrap_or_else(|error| Err(anyhow::anyhow!(error)));
            pipeline.clear_memory();
            if cancelled() {
                return;
            }
            // Settings changed the look meanwhile: this one is out of date.
            if shown.media.kind != MediaKind::Raw || self.looks.get() == look {
                break asset;
            }
        };
        match asset {
            // Its memory counts are the image worker's to report.
            Ok(asset) => self
                .publisher
                .send(shown.epoch, loaded(&shown, asset, None)),
            Err(error) => {
                tracing::debug!(path = ?shown.media.path, %error, "left to the image worker");
                shown.failed = true;
                self.shared.lock().shown.push_front(shown);
            }
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::{jobs::Envelope, model::Fingerprint};
    use std::sync::mpsc::{Receiver, sync_channel};

    /// A builder's share of a runtime whose folder is generation 0.
    fn worker(cache: PathBuf) -> (Worker, Receiver<Envelope>) {
        let (tx, events) = sync_channel(8);
        let worker = Worker {
            shared: Arc::default(),
            control: Control::with_directory(cache),
            looks: Default::default(),
            publisher: Publisher {
                tx,
                generation: Arc::default(),
                stop: Arc::default(),
                wake: Arc::new(|| {}),
            },
        };
        (worker, events)
    }
    fn builder(threads: usize, cache: PathBuf) -> (Builder, Receiver<Envelope>) {
        let (w, events) = worker(cache.clone());
        let builder = Builder::new(
            threads,
            cache,
            w.control,
            w.looks,
            w.publisher,
            Wake::default(),
        );
        (builder, events)
    }
    /// Photos that are only names: no test that uses them decodes one.
    fn named(count: usize) -> Arc<Vec<Media>> {
        let photo = |n| {
            let path = PathBuf::from(format!("/photos/{n}.bmp"));
            Media {
                id: MediaId::for_path(&path),
                fingerprint: Fingerprint::default(),
                path,
                kind: MediaKind::Photo,
            }
        };
        Arc::new((0..count).map(photo).collect())
    }
    #[test]
    fn the_builder_fills_the_cache_next_to_the_image_worker() {
        assert_eq!(outward(5, 2), [3, 1, 4, 0, 2]);
        assert_eq!(outward(3, 9), [1, 0, 2]);
        let photos = tempfile::tempdir().unwrap();
        let cache = tempfile::tempdir().unwrap();
        // BMP decodes outside libvips in every build, so it is built here.
        let media: Arc<Vec<Media>> = Arc::new(
            (0..6)
                .map(|n| {
                    let path = photos.path().join(format!("{n}.bmp"));
                    image::RgbImage::from_fn(300, 200, |x, y| image::Rgb([x as u8, y as u8, n]))
                        .save(&path)
                        .unwrap();
                    Media {
                        id: MediaId::for_path(&path),
                        fingerprint: Fingerprint::read(&path).unwrap(),
                        path,
                        kind: MediaKind::Photo,
                    }
                })
                .collect(),
        );
        let patience = crate::test_support::worker_patience();
        let (mut builder, _events) = builder(3, cache.path().to_owned());
        builder.build(media.clone(), 3, Limits::default(), RawLook::Neutral);
        // The image worker shows the same photos while the builder runs.
        let mut image_worker = Pipeline::new(64 << 20, cache.path().to_owned());
        let shown: Vec<_> = media
            .iter()
            .map(|m| image_worker.load(m).unwrap())
            .collect();
        assert!(builder.wait_idle(patience));
        let built = builder.built();
        // Between them every photo was made; both may race for the same one.
        assert!(built + image_worker.stats.decodes >= 6);
        // A new session finds every one on disk, as the first one showed it.
        let mut reopened = Pipeline::new(64 << 20, cache.path().to_owned());
        for (photo, asset) in media.iter().zip(&shown) {
            assert_eq!(*reopened.load(photo).unwrap().pixels, *asset.pixels);
        }
        assert_eq!((reopened.stats.decodes, reopened.stats.disk_hits), (0, 6));
        // The same folder again builds nothing more.
        builder.build(media.clone(), 0, Limits::default(), RawLook::Neutral);
        assert!(builder.wait_idle(patience));
        assert_eq!(builder.built(), built);
        builder.shutdown();
        // A decoder that panics on a photo costs that photo only: with two
        // threads and three such photos, the rest are still built, nothing
        // stays counted as being built, and closing joins both threads.
        let shared = Arc::new(Shared::default());
        let threads = (0..2)
            .map(|_| {
                let worker = Worker {
                    shared: shared.clone(),
                    ..worker(PathBuf::new()).0
                };
                thread::spawn(move || {
                    worker.run(Pipeline::new(0, PathBuf::new()), load, |_, media, _| {
                        let name = media.path.file_stem().unwrap().to_str().unwrap();
                        assert!(name.parse::<u8>().unwrap() % 2 == 0, "decoder went bad");
                        Ok(true)
                    })
                })
            })
            .collect();
        let mut builder = Builder { shared, threads };
        builder.build(media, 0, Limits::default(), RawLook::Neutral);
        assert!(builder.wait_idle(patience));
        assert_eq!(builder.built(), 3);
        assert_eq!(builder.shared.queue.lock().unwrap().busy, 0);
        builder.shutdown();
    }
    #[test]
    fn low_memory_and_analysis_hold_back_only_what_is_not_on_screen() {
        let media = named(5);
        // No threads: the queue alone decides who may load what.
        let (builder, _events) = builder(0, PathBuf::new());
        let screen = builder.screen();
        let take = |pressure| {
            let task = builder.shared.lock().take(pressure, true)?;
            let (id, on_screen) = (task.photo().id, matches!(task, Task::Show(_)));
            let taken = Taken {
                shared: builder.shared.clone(),
                id,
                builder: true,
            };
            Some((id, on_screen, taken))
        };
        let got = |task: &Option<(MediaId, bool, Taken)>| {
            task.as_ref().map(|(id, on_screen, _)| (*id, *on_screen))
        };
        builder.build(media.clone(), 0, Limits::default(), RawLook::Neutral);
        // Short of memory nothing is built ahead, but one builder still
        // helps with the photos on screen until there is none to spare.
        assert!(take(Pressure::Warn).is_none());
        for n in [2, 3] {
            builder.show(0, media[n].clone(), false).unwrap();
        }
        assert!(take(Pressure::Critical).is_none());
        // Without the disk cache its work would be thrown away.
        assert!(builder.shared.lock().take(Pressure::Warn, false).is_none());
        let first = take(Pressure::Warn);
        assert_eq!(got(&first), Some((media[2].id, true)));
        assert!(take(Pressure::Warn).is_none());
        drop(first);
        // So it does while an analysis leaves no core over.
        screen.limit(Some(0));
        let second = take(Pressure::Normal);
        assert_eq!(got(&second), Some((media[3].id, true)));
        builder.show(0, media[4].clone(), false).unwrap();
        assert!(take(Pressure::Normal).is_none());
        // The analysis ended.
        screen.limit(None);
        let third = take(Pressure::Normal);
        assert_eq!(got(&third), Some((media[4].id, true)));
        // A preview is left to the image worker while it is idle, and goes
        // before thumbnails. Nobody takes the photo's own thumbnail, nor
        // builds it, meanwhile: that would decode it again.
        builder.show(0, media[1].clone(), false).unwrap();
        builder.show(0, media[1].clone(), true).unwrap();
        screen.idle();
        let built = take(Pressure::Normal);
        assert_eq!(got(&built), Some((media[2].id, false)));
        let (preview, by_image_worker) = screen.take(false).unwrap();
        assert!(preview.preview && preview.media.id == media[1].id);
        // With all of the screen taken, the rest of the folder is built, and
        // the photos someone is on once they are done with.
        let last = take(Pressure::Normal);
        assert_eq!(got(&last), Some((media[0].id, false)));
        assert!(take(Pressure::Normal).is_none());
        drop((second, third, built, last, by_image_worker));
        let (thumbnail, taken) = screen.take(false).unwrap();
        assert!(!thumbnail.preview && thumbnail.media.id == media[1].id);
        drop(taken);
        assert_eq!(std::iter::from_fn(|| take(Pressure::Normal)).count(), 3);
        assert_eq!(builder.shared.lock().busy, 0);
        assert!(builder.wait_idle(Duration::ZERO));
    }
    #[test]
    fn every_photo_on_screen_is_answered_or_left_to_the_image_worker() {
        let media = named(5);
        let (mut worker, events) = worker(PathBuf::new());
        let shared = Arc::new(Shared::default());
        worker.shared = shared.clone();
        worker.publisher.generation = Arc::new(AtomicU64::new(1));
        let thread = {
            let media = media.clone();
            thread::spawn(move || {
                worker.run(
                    Pipeline::new(0, PathBuf::new()),
                    |_, photo, _, _| match media.iter().position(|m| m.id == photo.id) {
                        Some(1) => anyhow::bail!("too large next to others"),
                        Some(2) => panic!("decoder went bad"),
                        _ => Ok(Asset {
                            pixels: Arc::default(),
                            thumbnail: Arc::default(),
                            metadata: Default::default(),
                            decoder_warning: None,
                        }),
                    },
                    |_, _, _| Ok(true),
                );
            })
        };
        let mut builder = Builder {
            shared,
            threads: vec![thread],
        };
        // The last one is asked for in a folder left meanwhile.
        for (n, photo) in media.iter().enumerate() {
            let epoch = u64::from(n != 4);
            builder.show(epoch, photo.clone(), n == 3).unwrap();
        }
        // New settings start the building over, not the photos on screen.
        builder.build(media.clone(), 0, Limits::default(), RawLook::Neutral);
        let patience = crate::test_support::worker_patience();
        let mut shown = HashSet::new();
        while shown.len() < 2 {
            let Event::Asset {
                id, preview, stats, ..
            } = events.recv_timeout(patience).unwrap().event
            else {
                panic!("a builder reports no failure");
            };
            // Its counts would replace the image worker's.
            assert!(stats.is_none());
            shown.insert((id, preview));
        }
        assert_eq!(
            shown,
            [(media[0].id, false), (media[3].id, true)]
                .into_iter()
                .collect()
        );
        let deadline = std::time::Instant::now() + patience;
        while {
            let queue = builder.shared.lock();
            queue.busy > 0 || queue.shown.iter().any(|s| !s.failed)
        } {
            assert!(std::time::Instant::now() < deadline);
            thread::sleep(Duration::from_millis(1));
        }
        let mut left = HashSet::new();
        while let Some((shown, _taken)) = builder.screen().take(false) {
            left.insert(shown.media.id);
        }
        assert_eq!(left, [media[1].id, media[2].id].into_iter().collect());
        assert!(builder.wait_idle(patience));
        builder.shutdown();
        assert!(events.try_recv().is_err(), "nothing for the folder left");
        assert!(builder.show(1, media[0].clone(), false).is_err());
    }
}
