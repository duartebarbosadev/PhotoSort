//! Reads the open folder's metadata (EXIF and movie headers) on a few
//! threads of its own, for Cull's filters and the groupings by date, camera
//! and place. It does not wait for the image worker's analysis: the readers
//! finish a large folder in a fraction of an analysis run.
//!
//! The results go out in batches, in the order they finish. `done` only
//! grows and the batch with `done == total` is the run's last, so the
//! window can end the run on it. A run that is cancelled or replaced
//! publishes nothing more, also not a read that was under way.
use super::{Event, Publisher, RunGeneration};
use crate::core::{
    cache::Control,
    model::{Media, MediaId, Metadata},
    pipeline::{Pipeline, Stats},
};
use std::{
    path::PathBuf,
    sync::{Arc, Condvar, Mutex},
    thread,
};

/// Photos per batch, so the window is not woken per photo.
const BATCH: usize = 64;

/// Readers at once. A header read is a few milliseconds of CPU, mostly
/// parsing, and reads run in parallel, so up to half the cores: the index
/// runs once per folder and takes them from an analysis only briefly.
fn thread_count() -> usize {
    (crate::core::processing::available() / 2).clamp(2, 8)
}

struct Job {
    epoch: u64,
    run: u64,
    media: Arc<Vec<Media>>,
    /// The next photo a reader takes.
    next: usize,
    /// Photos read, published or waiting in `batch`.
    finished: usize,
    batch: Vec<(MediaId, Result<Metadata, String>)>,
}

#[derive(Default)]
struct State {
    job: Option<Job>,
    /// Every reader's counts added up, as the image worker's are.
    stats: Stats,
    stop: bool,
}

#[derive(Default)]
struct Shared {
    state: Mutex<State>,
    work: Condvar,
}

pub(super) struct Readers {
    shared: Arc<Shared>,
    threads: Vec<thread::JoinHandle<()>>,
}

impl Readers {
    pub(super) fn new(
        publisher: Publisher,
        generation: Arc<RunGeneration>,
        cache: PathBuf,
        control: Control,
    ) -> Self {
        let shared = Arc::new(Shared::default());
        let threads = (0..thread_count())
            .map(|n| {
                let reader = Reader {
                    shared: shared.clone(),
                    publisher: publisher.clone(),
                    generation: generation.clone(),
                    control: control.clone(),
                    pipeline: {
                        let mut pipeline = Pipeline::new(0, cache.clone());
                        pipeline.share_writes(control.writes());
                        pipeline.limit_threads(1);
                        pipeline
                    },
                    run: None,
                    counted: Stats::default(),
                };
                thread::Builder::new()
                    .name(format!("photosort-metadata-{n}"))
                    .spawn(move || reader.run())
                    .expect("metadata thread starts")
            })
            .collect();
        Self { shared, threads }
    }

    /// Reads these photos' metadata as run `run`, instead of any run still
    /// going. The run must already be the current one: readers drop a run
    /// as soon as the generation moves past it.
    pub(super) fn start(&self, epoch: u64, run: u64, media: Arc<Vec<Media>>) {
        let mut state = self.shared.state.lock().unwrap();
        state.job = Some(Job {
            epoch,
            run,
            media,
            next: 0,
            finished: 0,
            batch: Vec::with_capacity(BATCH),
        });
        drop(state);
        self.shared.work.notify_all();
    }

    pub(super) fn shutdown(&mut self) {
        self.shared.state.lock().unwrap().stop = true;
        self.shared.work.notify_all();
        for thread in self.threads.drain(..) {
            let _ = thread.join();
        }
    }
}

struct Reader {
    shared: Arc<Shared>,
    publisher: Publisher,
    generation: Arc<RunGeneration>,
    control: Control,
    pipeline: Pipeline,
    /// The run this reader read for last.
    run: Option<u64>,
    /// The pipeline's counts already added to `State::stats`.
    counted: Stats,
}

impl Reader {
    fn cancelled(&self, epoch: u64, run: u64) -> bool {
        self.publisher.cancelled(epoch) || self.generation.current() != run
    }

    fn run(mut self) {
        loop {
            let (epoch, run, media) = {
                let mut state = self.shared.state.lock().unwrap();
                loop {
                    if state.stop {
                        return;
                    }
                    // An empty run still ends with its one batch.
                    if let Some(job) = &state.job
                        && (job.next < job.media.len() || job.media.is_empty())
                    {
                        break;
                    }
                    state = self.shared.work.wait(state).unwrap();
                }
                let job = state.job.as_mut().unwrap();
                let media = job.media.get(job.next).cloned();
                job.next += 1;
                (job.epoch, job.run, media)
            };
            if self.cancelled(epoch, run) {
                self.drop_job(epoch, run);
                continue;
            }
            let read = media.map(|media| (media.id, self.read(&media, epoch, run)));
            let now = self.pipeline.stats;
            let mut state = self.shared.state.lock().unwrap();
            add(&mut state.stats, &now, &self.counted);
            self.counted = now;
            self.finish(&mut state, epoch, run, read);
        }
    }

    fn read(&mut self, media: &Media, epoch: u64, run: u64) -> Result<Metadata, String> {
        // Memory holds one run's reads: a later run (after an Apply, say)
        // reads again, from the disk cache.
        if self.run != Some(run) {
            self.run = Some(run);
            self.pipeline.clear_memory();
        }
        // The disk cache limits as they are now: off writes nothing, and a
        // trim keeps to the size the user chose.
        self.pipeline.configure_cache(self.control.limits());
        let publisher = &self.publisher;
        let generation = &self.generation;
        let pipeline = &mut self.pipeline;
        crate::core::crash::catch(|| {
            pipeline
                .metadata_cancellable(media, &|| {
                    publisher.cancelled(epoch) || generation.current() != run
                })
                .map_err(|e| format!("{e:#}"))
        })
        .and_then(|result| result)
    }

    /// Adds a read to its run and publishes the run's batch when it is
    /// full or the run is complete. Publishing under the lock keeps the
    /// batches in the order of their counts.
    fn finish(
        &self,
        state: &mut State,
        epoch: u64,
        run: u64,
        read: Option<(MediaId, Result<Metadata, String>)>,
    ) {
        let stats = state.stats;
        let Some(job) = state
            .job
            .as_mut()
            .filter(|job| job.epoch == epoch && job.run == run)
        else {
            return;
        };
        // A cancellation during the read must not publish a partial
        // snapshot into the current browser generation.
        if self.cancelled(epoch, run) {
            state.job = None;
            return;
        }
        if let Some(read) = read {
            job.batch.push(read);
            job.finished += 1;
        }
        let complete = job.finished == job.media.len();
        if job.batch.len() >= BATCH || complete {
            self.publisher.send_checked(
                epoch,
                Event::MetadataBatch {
                    run,
                    items: std::mem::take(&mut job.batch),
                    done: job.finished,
                    total: job.media.len(),
                    stats,
                },
                || self.generation.current() != run,
            );
        }
        if complete {
            state.job = None;
        }
    }

    fn drop_job(&self, epoch: u64, run: u64) {
        let mut state = self.shared.state.lock().unwrap();
        if state
            .job
            .as_ref()
            .is_some_and(|job| job.epoch == epoch && job.run == run)
        {
            state.job = None;
        }
    }
}

/// Adds what one reader counted since `before`.
fn add(total: &mut Stats, now: &Stats, before: &Stats) {
    total.metadata_reads += now.metadata_reads - before.metadata_reads;
    total.metadata_disk_hits += now.metadata_disk_hits - before.metadata_disk_hits;
    total.disk_written += now.disk_written - before.disk_written;
}
