//! Imaging actor. It alone owns decoding, cached evidence and model sessions, so
//! analysis, previews, inspection and cache maintenance interleave one step at a time.
use super::{
    AnalysisProfile, AnalysisStats, Event, ImageWork, Message, Publisher, RunGeneration,
    ahead::{self, Ahead, Measured, Taken},
    similarity::{EvidenceReply, EvidenceRequest, SimilarityJob},
    subjects::SubjectJob,
};
use crate::core::{
    analysis::{self, Analysis, Thresholds, VisualGroups},
    cache, dates, eyes, face_groups, faces, inspection, manual_groups, memory,
    model::*,
    model_assets, models, near_duplicates, operations,
    pipeline::{self, Pipeline},
    processing, regional, rotation, subjects,
};
use anyhow::Context;
use std::{
    collections::HashMap,
    path::PathBuf,
    sync::{
        Arc, Mutex,
        atomic::Ordering,
        mpsc::{Receiver, SyncSender},
    },
    thread,
    time::Duration,
};

/// Everything the worker thread takes over from `Runtime::with_cache`.
pub(super) struct Wiring {
    pub(super) publisher: Publisher,
    pub(super) previews: super::previews::Throttle,
    pub(super) cache: PathBuf,
    pub(super) cache_control: cache::Control,
    pub(super) processing: processing::Control,
    pub(super) raw_look: super::super::raw_look::Control,
    pub(super) inspection: Arc<Mutex<inspection::Queue>>,
    pub(super) analysis: Arc<RunGeneration>,
    pub(super) metadata: Arc<RunGeneration>,
    pub(super) images: Receiver<Message<ImageWork>>,
    pub(super) priority: Receiver<Message<ImageWork>>,
    pub(super) evidence: Receiver<EvidenceRequest>,
    /// Signalled by everyone who queues work for this worker.
    pub(super) wake: super::Wake,
    pub(super) similarity: SyncSender<SimilarityJob>,
    pub(super) subjects: SyncSender<SubjectJob>,
}

pub(super) fn spawn(wiring: Wiring) -> thread::JoinHandle<()> {
    thread::Builder::new()
        .name("photosort-images".into())
        .spawn(move || ImageWorker::new(wiring).run())
        .expect("Start imaging worker")
}

/// All analysis profiles, including rotation, share the same evidence owner.
fn prepare_evidence_store(
    store: &mut Option<Arc<subjects::store::Store>>,
    root: &std::path::Path,
    persistent: bool,
    reset: &mut bool,
) -> anyhow::Result<()> {
    if *reset {
        *store = None;
    }
    if store.is_none() {
        *store = Some(Arc::new(subjects::store::Store::new(
            root.into(),
            persistent,
        )?));
    }
    *reset = false;
    Ok(())
}

struct CachedAnalysis {
    technical: Analysis,
    hash: String,
    dimensions: (u32, u32),
    /// The decoded photo's stored size (`Measurements::source_width`).
    source: (u32, u32),
    embedding: Option<Vec<f32>>,
    aesthetic: Option<f32>,
    faces: Option<faces::FaceSummary>,
    /// The people found in it (`persons`), for Pick Best.
    persons: Option<Vec<crate::core::persons::Person>>,
}

/// Retire cached results made with other models, returning whether the analysis
/// models changed (which also retires stored subjects). Aesthetic scores come
/// from their own model, so replacing it clears only the scores.
fn retire_stale_results(
    results: &mut HashMap<String, CachedAnalysis>,
    analysis: (&mut String, String),
    aesthetic: (&mut String, String),
) -> bool {
    let changed = *analysis.0 != analysis.1;
    if changed {
        results.clear();
        *analysis.0 = analysis.1;
    }
    if *aesthetic.0 != aesthetic.1 {
        for cached in results.values_mut() {
            cached.aesthetic = None;
        }
        *aesthetic.0 = aesthetic.1;
    }
    changed
}

/// Identity of one analysis run. Superseded by a new folder generation or run.
struct Scope {
    publisher: Publisher,
    generation: Arc<RunGeneration>,
    epoch: u64,
    run: u64,
}
impl Scope {
    fn cancelled(&self) -> bool {
        self.publisher.cancelled(self.epoch) || self.generation.current() != self.run
    }
    fn send(&self, event: Event) {
        self.publisher.send(self.epoch, event);
    }
    fn send_checked(&self, event: Event) {
        self.publisher
            .send_checked(self.epoch, event, || self.cancelled());
    }
}

/// Options of the analysis currently being collected.
struct Selection {
    profile: AnalysisProfile,
    thresholds: Thresholds,
    strictness: subjects::Strictness,
    similarity_distance: f32,
    scene_groups: Arc<manual_groups::ManualGroups>,
}

/// Evidence gathered per photo for the grouping workers.
#[derive(Default)]
struct Gathered {
    subject: Vec<subjects::grouping::Input>,
    duplicate: Vec<near_duplicates::batch::Input>,
    regional: Vec<regional::grouping::Record>,
    sources: Vec<(Media, String)>,
}
impl Gathered {
    fn clear(&mut self) {
        self.subject.clear();
        self.duplicate.clear();
        self.regional.clear();
        self.sources.clear();
    }
}

/// The analysis in progress, advanced one photo per loop iteration.
struct Pending {
    scope: Arc<Scope>,
    media: Arc<Vec<Media>>,
    index: usize,
}

struct MetadataIndex {
    epoch: u64,
    run: u64,
    media: Arc<Vec<Media>>,
    next: usize,
    batch: Vec<(MediaId, Result<Metadata, String>)>,
}

/// Decoded at most once per photo, and only when cached evidence is not enough.
#[derive(Default)]
struct Prepared(Option<pipeline::Asset>);
impl Prepared {
    fn get(
        &mut self,
        pipeline: &mut Pipeline,
        media: &Media,
        scope: &Scope,
    ) -> anyhow::Result<pipeline::Asset> {
        anyhow::ensure!(!scope.cancelled(), "Analysis cancelled");
        if self.0.is_none() {
            self.0 = Some(pipeline.analysis(media, || scope.cancelled())?);
        }
        Ok(self.0.as_ref().unwrap().clone())
    }
}

/// One photo moving through the analysis stages.
struct Item<'a> {
    scope: &'a Scope,
    media: &'a Media,
    source_key: String,
    prepared: Prepared,
    /// Decoded and measured by a helper while earlier photos were analyzed.
    ahead: Option<Measured>,
}
impl Item<'_> {
    fn asset(&mut self, pipeline: &mut Pipeline) -> anyhow::Result<pipeline::Asset> {
        self.prepared.get(pipeline, self.media, self.scope)
    }
}

/// Cached measurements scored under the current thresholds.
struct Scored {
    technical: Analysis,
    hash: String,
    dimensions: (u32, u32),
    source: (u32, u32),
    embedding: Option<Vec<f32>>,
}

struct ImageWorker {
    publisher: Publisher,
    analysis_generation: Arc<RunGeneration>,
    metadata_generation: Arc<RunGeneration>,
    cache_control: cache::Control,
    inspection: Arc<Mutex<inspection::Queue>>,
    images: Receiver<Message<ImageWork>>,
    priority: Receiver<Message<ImageWork>>,
    evidence: Receiver<EvidenceRequest>,
    wake: super::Wake,
    /// The last turn answered an evidence request, so this one goes to the
    /// other queues first.
    served_evidence: bool,
    similarity: SyncSender<SimilarityJob>,
    subjects: SyncSender<SubjectJob>,
    subject_root: PathBuf,
    subject_store: Option<Arc<subjects::store::Store>>,
    gathered: Gathered,
    subject_reset: bool,
    subject_persistent: bool,
    selection: Selection,
    pipeline: Pipeline,
    raw_look: super::super::raw_look::Control,
    pending: Option<Pending>,
    groups: VisualGroups,
    hashes: HashMap<String, MediaId>,
    metadata_index: Option<MetadataIndex>,
    results: HashMap<String, CachedAnalysis>,
    result_epoch: u64,
    model_signature: String,
    aesthetic_signature: String,
    persons_signature: String,
    identity_signature: String,
    technical_measurements: u64,
    content_hashes: u64,
    quality_measurements: u64,
    models: models::Models,
    orientation_model: Option<rotation::Detector>,
    ahead: Ahead,
    /// The processing settings of the run in progress.
    run_config: processing::RunConfig,
    previews: super::previews::Throttle,
    /// The preview builders the run in progress leaves running; `None`
    /// between runs, when all of them build.
    builders: Option<usize>,
    /// Source decodes helpers made for analysis runs.
    ahead_decodes: u64,
}

impl ImageWorker {
    fn new(wiring: Wiring) -> Self {
        let Wiring {
            publisher,
            previews,
            cache,
            cache_control,
            processing,
            raw_look,
            inspection,
            analysis,
            metadata,
            images,
            priority,
            evidence,
            wake,
            similarity,
            subjects,
        } = wiring;
        let subject_root = cache.clone();
        // Working sets a crash or force quit left behind.
        subjects::store::sweep_stale_working_sets(subject_root.clone());
        let ahead = Ahead::new(cache.clone(), cache_control.writes());
        let mut pipeline = Pipeline::new(128 * 1024 * 1024, cache);
        pipeline.share_writes(cache_control.writes());
        processing.remember_timings(subject_root.join("model-prepare-times.json"));
        let run_config = processing.snapshot_run();
        let mut models = models::Models::with_processing(processing);
        models.configure_compiled_cache(subject_root.clone(), false);
        Self {
            raw_look,
            publisher,
            analysis_generation: analysis,
            metadata_generation: metadata,
            cache_control,
            inspection,
            images,
            priority,
            evidence,
            wake,
            served_evidence: false,
            similarity,
            subjects,
            subject_root,
            subject_store: None,
            gathered: Gathered::default(),
            subject_reset: false,
            subject_persistent: true,
            selection: Selection {
                profile: AnalysisProfile::Technical,
                thresholds: Thresholds::default(),
                strictness: subjects::Strictness::default(),
                similarity_distance: regional::DEFAULT_EPS,
                scene_groups: Arc::default(),
            },
            pipeline,
            pending: None,
            groups: VisualGroups::default(),
            hashes: HashMap::new(),
            metadata_index: None,
            results: HashMap::new(),
            result_epoch: 0,
            model_signature: String::new(),
            aesthetic_signature: String::new(),
            persons_signature: String::new(),
            identity_signature: String::new(),
            technical_measurements: 0,
            content_hashes: 0,
            quality_measurements: 0,
            models,
            orientation_model: None,
            ahead,
            run_config,
            previews,
            builders: None,
            ahead_decodes: 0,
        }
    }

    /// Each step reports whether it did work, in which case the loop starts over so
    /// cache maintenance, inspection and evidence requests keep their priority.
    fn run(&mut self) {
        // Work that panics every time (one corrupt state) must not spin; after
        // a few failures in a row this worker stops and the crash notice
        // asks for a restart.
        let mut failures = 0;
        while !self.publisher.stop.load(Ordering::Relaxed) && failures < 3 {
            let publisher = self.publisher.clone();
            // A Settings change applies to the next preview or detail request.
            self.pipeline.set_raw_look(self.raw_look.get());
            self.pipeline.set_raw_detail(self.raw_look.detail());
            self.pipeline.apply_pressure(memory::Pressure::current());
            let ok = publisher.guard(super::Worker::Images, || {
                self.pace();
                if self.handle_cache_request() || self.handle_inspection() {
                    return;
                }
                // Duplicate review asks for evidence back to back. The
                // requests of the window get every other turn, so a review
                // cannot keep a preview waiting.
                let evidence = !std::mem::take(&mut self.served_evidence) && self.handle_evidence();
                self.served_evidence = evidence;
                if evidence || self.handle_work() || self.step_analysis() {
                    return;
                }
                self.step_metadata_index();
            });
            failures = if ok { 0 } else { failures + 1 };
        }
    }

    fn scope(&self, epoch: u64, run: u64) -> Scope {
        Scope {
            publisher: self.publisher.clone(),
            generation: self.analysis_generation.clone(),
            epoch,
            run,
        }
    }

    fn stats(&self) -> AnalysisStats {
        AnalysisStats {
            decodes: self.pipeline.stats.decodes + self.ahead_decodes,
            quality_measurements: self.quality_measurements,
            technical_measurements: self.technical_measurements,
            content_hashes: self.content_hashes,
            model_initializations: self.models.initializations,
            model_inferences: self.models.inferences,
            model_threads: self.models.cpu_threads(),
        }
    }

    /// The decode helpers and preview builders a run of these settings
    /// keeps busy, by where its models run now.
    fn crew(&self) -> ahead::Crew {
        let models = self.orientation_model.is_some()
            || self.selection.profile != AnalysisProfile::Technical;
        ahead::crew(
            self.run_config,
            models && self.models.on_cpu(),
            processing::available(),
        )
    }

    /// Keeps the threads of an analysis run within the cores. Where a model
    /// runs is only known once it is prepared, on the run's first photos, so
    /// this is looked at again on every turn: helpers are lowered when a
    /// model turned out to run on the CPU, and the preview builders are held
    /// back for the run and let go after it.
    fn pace(&mut self) {
        let builders = self.pending.is_some().then(|| {
            let crew = self.crew();
            self.ahead.limit(crew.helpers);
            crew.builders
        });
        if builders != self.builders {
            self.builders = builders;
            self.previews.limit(builders);
        }
    }

    /// Cached evidence belongs to one folder generation.
    fn enter_epoch(&mut self, epoch: u64) {
        if self.result_epoch != epoch {
            self.results.clear();
            self.subject_store = None;
            self.pipeline.clear_memory();
            self.result_epoch = epoch;
        }
    }

    fn handle_cache_request(&mut self) -> bool {
        let Some(request) = self.cache_control.take() else {
            return false;
        };
        self.models
            .configure_compiled_cache(self.subject_root.clone(), request.clear);
        self.pipeline.configure_cache(request.limits);
        self.ahead.configure_cache(request.limits);
        self.subject_persistent = request.limits.disk_mib > 0;
        if let Some(store) = &self.subject_store {
            store.persistent(self.subject_persistent);
        }
        if request.clear {
            self.invalidate();
        }
        let result = self
            .pipeline
            .maintain_cache(request.clear, || {
                self.cache_control.cancelled(request) || self.publisher.stop.load(Ordering::Relaxed)
            })
            .map(|mut usage| {
                usage.analysis_entries = self.results.len();
                usage
            });
        self.publisher.send(
            self.publisher.generation.load(Ordering::Acquire),
            Event::CacheStats(self.pipeline.stats),
        );
        self.cache_control.finish(result, request.clear);
        (self.publisher.wake)();
        true
    }

    /// Drop decoded images and cached evidence. A running analysis keeps its store.
    fn invalidate(&mut self) {
        self.pipeline.clear_memory();
        self.results.clear();
        self.subject_reset = true;
        if self.pending.is_none() {
            self.subject_store = None;
        }
    }

    fn handle_inspection(&mut self) -> bool {
        let inspect = self.inspection.lock().unwrap().take();
        let Some((epoch, request)) = inspect else {
            return false;
        };
        if self.publisher.cancelled(epoch) {
            return true;
        }
        self.enter_epoch(epoch);
        let rendered = self.pipeline.inspect_with_warning(&request, &|| {
            self.publisher.cancelled(epoch)
                || !self.inspection.lock().unwrap().accepts(epoch, &request)
        });
        let (result, decoder_warning, too_large) = match rendered {
            Ok((pixels, warning)) => (Ok(pixels), warning, None),
            Err(error) => (
                Err(format!("{error:#}")),
                None,
                error.downcast_ref::<memory::TooLarge>().copied(),
            ),
        };
        let accepted = self.inspection.lock().unwrap().accepts(epoch, &request);
        if accepted {
            self.publisher.send(
                epoch,
                Event::Inspected {
                    request,
                    result,
                    decoder_warning,
                    too_large,
                    stats: self.pipeline.stats,
                },
            );
        }
        true
    }

    fn handle_evidence(&mut self) -> bool {
        let Ok(request) = self.evidence.try_recv() else {
            return false;
        };
        let scope = self.scope(request.epoch, request.run);
        if scope.cancelled() {
            return true;
        }
        let result = self.evidence_reply(&request, &scope);
        let _ = request.reply.try_send(result);
        true
    }

    fn evidence_reply(
        &mut self,
        request: &EvidenceRequest,
        scope: &Scope,
    ) -> anyhow::Result<EvidenceReply> {
        let media = &request.input.media;
        anyhow::ensure!(
            Pipeline::key(media)? == request.input.source,
            "Photo changed during duplicate review"
        );
        // Eyes judged before need no pixels and no faces: on a library seen
        // before, the closed-eyes scan reads one small record per photo.
        let eyes_key = request.people.then(|| {
            subjects::store::Store::eyes_key(
                &request.input.source,
                &format!("{}:{}", eyes::RECIPE, models::face_signature()),
            )
        });
        if let Some(people) = eyes_key.as_ref().and_then(|key| request.store.eyes(key)) {
            return Ok((None, None, Some(people), self.stats()));
        }
        let asset = self.pipeline.analysis(media, || scope.cancelled())?;
        let faces = if request.faces {
            self.evidence_faces(request, &asset, scope)?
        } else {
            None
        };
        let people = match (&faces, eyes_key) {
            (Some(faces), Some(key)) => {
                Some(self.evidence_people(request, &key, &asset, faces, scope)?)
            }
            _ => None,
        };
        anyhow::ensure!(
            !scope.cancelled() && Pipeline::key(media)? == request.input.source,
            "Photo changed during duplicate review"
        );
        Ok((Some(asset), faces, people, self.stats()))
    }

    /// Each person's eyes for Easy Delete, kept under `key` for next time
    /// (`evidence_reply` answers from there). Faces too small to judge on the
    /// analysis image are measured again on the display image, decoded only
    /// when one needs it.
    fn evidence_people(
        &mut self,
        request: &EvidenceRequest,
        key: &str,
        asset: &pipeline::Asset,
        faces: &[faces::Face],
        scope: &Scope,
    ) -> anyhow::Result<Vec<eyes::Person>> {
        let (width, height) = asset.pixels.dimensions();
        let media = &request.input.media;
        let (pipeline, models) = (&mut self.pipeline, &mut self.models);
        let mut display: Option<Option<pipeline::Asset>> = None;
        let mut failed = false;
        let people = eyes::judge_people(faces, width, height, |face| {
            let display = display
                .get_or_insert_with(|| {
                    pipeline
                        .load_neutral_cancellable(media, || scope.cancelled())
                        .ok()
                })
                .as_ref()
                .filter(|d| d.pixels.width() > width);
            let Some(display) = display else {
                failed = true;
                return None;
            };
            match faces::rejudge(models, display, face) {
                Ok(again) => again.map(|f| (f, display.pixels.width(), display.pixels.height())),
                Err(_) => {
                    failed = true;
                    None
                }
            }
        });
        anyhow::ensure!(!scope.cancelled(), "Duplicate review cancelled");
        // A display image that failed to decode may decode next time.
        if !failed {
            request.store.put_eyes(key, &people)?;
        }
        Ok(people)
    }

    /// Faces for duplicate review, found and added to the subject record when
    /// it has none yet.
    fn evidence_faces(
        &mut self,
        request: &EvidenceRequest,
        asset: &pipeline::Asset,
        scope: &Scope,
    ) -> anyhow::Result<Option<Vec<faces::Face>>> {
        let mut features = request
            .store
            .get(&request.input.key)
            .context("Shared model evidence is no longer available")?;
        if features.faces.is_none() {
            let faces = faces::cached(
                &mut self.models,
                asset,
                &request.store,
                &request.input.source,
                None,
                || scope.cancelled(),
            )?;
            // Identities describe face crops, so new faces need new ones.
            features.identities = None;
            features.faces = Some(faces);
            request.store.put(&request.input.key, &features)?;
        }
        Ok(features.faces.map(|f| f.geometry))
    }

    fn handle_work(&mut self) -> bool {
        let queued = |worker: &Self| {
            worker
                .priority
                .try_recv()
                .ok()
                .or_else(|| worker.images.try_recv().ok())
        };
        let message = queued(self).or_else(|| {
            if self.pending.is_some() || self.metadata_index.is_some() {
                return None;
            }
            // Idle. Every sender signals, so a request is taken up at once;
            // the timeout only bounds what is polled (cache requests, stop).
            self.wake.wait(Duration::from_millis(15));
            queued(self)
        });
        let Some(message) = message else {
            return false;
        };
        let epoch = message.epoch;
        if self.publisher.cancelled(epoch)
            || !message
                .work
                .is_current(&self.analysis_generation, &self.metadata_generation)
        {
            return true;
        }
        self.enter_epoch(epoch);
        match message.work {
            ImageWork::IndexMetadata { run, media } => {
                self.metadata_index = Some(MetadataIndex {
                    epoch,
                    run,
                    media,
                    next: 0,
                    batch: Vec::with_capacity(64),
                });
            }
            ImageWork::Invalidate => self.invalidate(),
            ImageWork::Analyze {
                run,
                media,
                profile,
                thresholds,
                strictness,
                similarity_distance,
                scene_groups,
                model_config,
            } => {
                let selection = Selection {
                    profile,
                    thresholds,
                    strictness,
                    similarity_distance,
                    scene_groups,
                };
                self.analyze(epoch, run, media, selection, model_config)
            }
            ImageWork::Orient {
                run,
                media,
                model,
                model_config,
            } => self.orient(epoch, run, media, model, model_config),
            ImageWork::Asset(media, preview) => self.load_asset(epoch, &media, preview),
        }
        true
    }

    fn load_asset(&mut self, epoch: u64, media: &Media, preview: bool) {
        let cancelled = || self.publisher.cancelled(epoch);
        let fast = (!preview)
            .then(|| self.pipeline.cached_thumbnail(media, cancelled))
            .flatten();
        let loaded = fast.map_or_else(
            || {
                super::super::crash::catch(|| {
                    self.pipeline
                        .load_cancellable(media, || self.publisher.cancelled(epoch))
                })
                .unwrap_or_else(|error| Err(anyhow::anyhow!(error)))
            },
            Ok,
        );
        // Cancellation can stop a decode midway (libvips then reports
        // "killed"). The UI drops superseded results anyway, so publish
        // nothing: a cancelled load is not logged as a failed one.
        if self.publisher.cancelled(epoch) {
            return;
        }
        match loaded {
            Ok(asset) => {
                let pixels = if preview {
                    asset.pixels
                } else {
                    asset.thumbnail
                };
                // Converted here: for a 2048 px preview that is a copy of
                // 11 MB the UI thread would otherwise make between frames.
                let pixels = Arc::new(eframe::egui::ColorImage::from_rgba_unmultiplied(
                    [pixels.width() as usize, pixels.height() as usize],
                    pixels.as_raw(),
                ));
                self.publisher.send(
                    epoch,
                    Event::Asset {
                        id: media.id,
                        preview,
                        decoder_warning: asset.decoder_warning,
                        pixels,
                        metadata: asset.metadata,
                        stats: self.pipeline.stats,
                    },
                )
            }
            Err(e) => self.publisher.send(
                epoch,
                Event::AssetError {
                    id: media.id,
                    preview,
                    error: format!("{e:#}"),
                },
            ),
        }
    }

    fn analyze(
        &mut self,
        epoch: u64,
        run: u64,
        media: Arc<Vec<Media>>,
        selection: Selection,
        model_config: processing::RunConfig,
    ) {
        let scope = Arc::new(self.scope(epoch, run));
        let issue = model_assets::preflight(model_assets::required(selection.profile));
        if self.blocked_by_models(&scope, issue) {
            return;
        }
        self.begin_models(&scope, model_config);
        self.run_config = model_config;
        if retire_stale_results(
            &mut self.results,
            (&mut self.model_signature, models::analysis_signature()),
            (&mut self.aesthetic_signature, models::aesthetic_signature()),
        ) {
            self.subject_store = None;
        }
        // People come from their own model: replacing it clears only them.
        let persons = models::persons_signature();
        if self.persons_signature != persons {
            for cached in self.results.values_mut() {
                cached.persons = None;
            }
            self.persons_signature = persons;
        }
        self.identity_signature = models::identity_signature();
        if self.evidence_unavailable(&scope) || scope.cancelled() {
            return;
        }
        self.gathered.clear();
        self.selection = selection;
        self.orientation_model = None;
        self.start(scope, media);
    }

    fn orient(
        &mut self,
        epoch: u64,
        run: u64,
        media: Arc<Vec<Media>>,
        model: PathBuf,
        model_config: processing::RunConfig,
    ) {
        let scope = Arc::new(self.scope(epoch, run));
        let mut issue = model_assets::preflight(&[model_assets::Id::Rotation]);
        // Explicit caller-selected orientation files are permitted.
        issue.missing = if Fingerprint::read(&model).is_ok_and(|fp| fp.bytes > 0) {
            Vec::new()
        } else {
            vec![model_assets::Id::Rotation]
        };
        if self.blocked_by_models(&scope, issue) {
            return;
        }
        let detector = match rotation::Detector::new(model) {
            Ok(detector) => detector,
            Err(error) => {
                scope.send_checked(Event::Error(format!(
                    "Cannot prepare rotation model: {error}"
                )));
                return;
            }
        };
        if self.evidence_unavailable(&scope) || scope.cancelled() {
            return;
        }
        self.begin_models(&scope, model_config);
        self.run_config = model_config;
        self.orientation_model = Some(detector);
        self.start(scope, media);
    }

    /// True when the run must not start: it was superseded or its models are missing.
    fn blocked_by_models(&self, scope: &Scope, issue: model_assets::Issue) -> bool {
        if scope.cancelled() {
            return true;
        }
        if !issue.is_empty() {
            scope.send_checked(Event::ModelsNeeded {
                run: scope.run,
                issue,
            });
            return true;
        }
        false
    }

    fn begin_models(&mut self, scope: &Arc<Scope>, config: processing::RunConfig) {
        let scope = scope.clone();
        self.models.begin_run(config, move || scope.cancelled());
    }

    /// True when the evidence store could not be prepared; the failure was reported.
    fn evidence_unavailable(&mut self, scope: &Scope) -> bool {
        match prepare_evidence_store(
            &mut self.subject_store,
            &self.subject_root,
            self.subject_persistent,
            &mut self.subject_reset,
        ) {
            Ok(()) => false,
            Err(error) => {
                scope.send_checked(Event::Error(format!(
                    "Cannot prepare analysis evidence: {error}"
                )));
                true
            }
        }
    }

    fn start(&mut self, scope: Arc<Scope>, media: Arc<Vec<Media>>) {
        self.groups = VisualGroups::default();
        self.hashes = HashMap::new();
        // Helpers measure ahead for every profile that measures; rotation
        // and face grouping read other evidence.
        let measures =
            self.orientation_model.is_none() && self.selection.profile != AnalysisProfile::Faces;
        match (&self.subject_store, measures) {
            (Some(store), true) => {
                let cancelled = scope.clone();
                self.ahead.begin(
                    media.clone(),
                    store.clone(),
                    Arc::new(move || cancelled.cancelled()),
                    self.crew().helpers,
                );
            }
            _ => self.ahead.end(),
        }
        self.pending = Some(Pending {
            scope,
            media,
            index: 0,
        });
    }

    /// Advance the analysis by one photo. Returns true when the loop must start over.
    fn step_analysis(&mut self) -> bool {
        // Taken while a photo is processed so stages can borrow the worker freely.
        let Some(mut pending) = self.pending.take() else {
            return false;
        };
        if pending.scope.cancelled() {
            self.ahead.end();
            return true;
        }
        if pending.index >= pending.media.len() {
            self.ahead.end();
            self.finish_analysis(&pending.scope);
            return true;
        }
        let item = &pending.media[pending.index];
        if item.kind != MediaKind::Video {
            let ahead = match self.ahead.take(pending.index) {
                Taken::Ready(measured) => measured.map(|measured| *measured),
                Taken::Absent => None,
                // A helper is still on this photo: serve other requests
                // meanwhile, then ask again.
                Taken::Waiting => {
                    self.pending = Some(pending);
                    return true;
                }
            };
            if self.analyze_photo(&pending.scope, item, ahead) {
                self.ahead.end();
                return true;
            }
        }
        pending.index += 1;
        pending.scope.send(Event::Progress {
            run: pending.scope.run,
            done: pending.index,
            total: pending.media.len(),
        });
        self.pending = Some(pending);
        false
    }

    fn finish_analysis(&mut self, scope: &Scope) {
        let stats = self.stats();
        let profile = self.selection.profile;
        if self.orientation_model.is_none()
            && matches!(
                profile,
                AnalysisProfile::Duplicates
                    | AnalysisProfile::Visual
                    | AnalysisProfile::Mixed
                    | AnalysisProfile::Faces
            )
        {
            self.start_similarity(scope, stats);
        } else if self.orientation_model.is_none()
            && matches!(
                profile,
                AnalysisProfile::Subjects | AnalysisProfile::Quality
            )
        {
            self.start_subjects(scope, stats);
        } else {
            scope.send(Event::AnalysisDone {
                run: scope.run,
                stats,
            });
        }
        let _ = self
            .pipeline
            .maintain_cache(false, || self.publisher.stop.load(Ordering::Relaxed));
    }

    fn start_similarity(&mut self, scope: &Scope, stats: AnalysisStats) {
        scope.send(Event::GeneralStarted { run: scope.run });
        let job = SimilarityJob {
            scene_groups: self.selection.scene_groups.clone(),
            similarity_distance: self.selection.similarity_distance,
            epoch: scope.epoch,
            run: scope.run,
            inputs: std::mem::take(&mut self.gathered.duplicate),
            regional: std::mem::take(&mut self.gathered.regional),
            sources: std::mem::take(&mut self.gathered.sources),
            profile: self.selection.profile,
            store: self.subject_store.as_ref().unwrap().clone(),
            stats,
            wake: self.wake.clone(),
        };
        if self.similarity.try_send(job).is_err() {
            scope.send(Event::Error(
                "Similarity worker is busy; retry analysis".into(),
            ));
        }
    }

    fn start_subjects(&mut self, scope: &Scope, stats: AnalysisStats) {
        scope.send(Event::SubjectStarted { run: scope.run });
        let job = SubjectJob {
            epoch: scope.epoch,
            run: scope.run,
            inputs: std::mem::take(&mut self.gathered.subject),
            store: self.subject_store.as_ref().unwrap().clone(),
            strictness: self.selection.strictness,
            same_subject: self.selection.profile == AnalysisProfile::Quality,
            stats,
        };
        if self.subjects.try_send(job).is_err() {
            scope.send(Event::Error(
                "Subject worker is busy; retry analysis".into(),
            ));
        }
    }

    /// Analyze one photo. Returns true when the run was superseded meanwhile.
    fn analyze_photo(&mut self, scope: &Scope, item: &Media, ahead: Option<Measured>) -> bool {
        let mut item_metadata = Metadata::default();
        let result = super::super::crash::catch(|| {
            self.analyze_item(scope, item, &mut item_metadata, ahead)
        })
        .unwrap_or_else(|error| Err(anyhow::anyhow!(error)));
        // Cancellation can interrupt preparation, measurements or
        // native models. Retire the run before publishing errors,
        // fallback groups or progress for work the user superseded.
        if scope.cancelled() {
            return true;
        }
        if let Err(e) = result {
            if matches!(
                self.selection.profile,
                AnalysisProfile::Mixed | AnalysisProfile::Faces
            ) && self.orientation_model.is_none()
            {
                self.gathered.regional.push(regional::grouping::Record {
                    id: item.id,
                    key: None,
                    portrait: false,
                    date: dates::label(item, &item_metadata),
                });
            }
            scope.send(Event::AnalysisError {
                run: scope.run,
                id: item.id,
                error: format!("{e:#}"),
            });
        }
        false
    }

    fn analyze_item(
        &mut self,
        scope: &Scope,
        item: &Media,
        item_metadata: &mut Metadata,
        ahead: Option<Measured>,
    ) -> anyhow::Result<()> {
        let source_key = Pipeline::key(item)?;
        if self.selection.profile == AnalysisProfile::Faces && self.orientation_model.is_none() {
            return self.group_faces(scope, item, source_key);
        }
        let cancelled = || scope.cancelled();
        if let Some(detector) = &self.orientation_model {
            let store = self
                .subject_store
                .as_ref()
                .context("Rotation cache was cleared; retry detection")?;
            let suggestion = detector.detect(
                item,
                &mut self.pipeline,
                &mut self.models,
                store,
                &cancelled,
            )?;
            anyhow::ensure!(
                !cancelled() && Pipeline::key(item)? == source_key,
                "Photo changed or analysis cancelled"
            );
            scope.send(Event::Rotation {
                run: scope.run,
                id: item.id,
                suggestion,
            });
            return Ok(());
        }
        *item_metadata = self.pipeline.metadata_cancellable(item, &cancelled)?;
        let mut it = Item {
            scope,
            media: item,
            source_key,
            prepared: Prepared::default(),
            ahead,
        };
        let store = self
            .subject_store
            .clone()
            .context("Analysis cache was cleared; retry analysis")?;
        self.measure(&mut it, &store)?;
        if self.selection.profile != AnalysisProfile::Technical {
            self.subject_evidence(&mut it, item_metadata)?;
        }
        if self.selection.profile == AnalysisProfile::Quality {
            self.aesthetic(&mut it, &store)?;
            self.persons(&mut it, &store)?;
            self.whole_patches(&mut it, &store)?;
            self.people(&mut it, &store)?;
        }
        self.publish(&mut it)
    }

    /// Recognition vectors for face grouping; no per-photo analysis event is published.
    fn group_faces(
        &mut self,
        scope: &Scope,
        item: &Media,
        source_key: String,
    ) -> anyhow::Result<()> {
        let cancelled = || scope.cancelled();
        let store = self
            .subject_store
            .as_ref()
            .context("Face cache was cleared; retry analysis")?;
        let face_key = subjects::store::Store::face_key(&source_key, &models::face_signature());
        let recognition_key =
            subjects::store::Store::recognition_key(&face_key, &models::recognition_signature());
        let recognition = if let Some(recognition) = store.recognition(&recognition_key) {
            recognition
        } else {
            let asset = self.pipeline.analysis(item, cancelled)?;
            let old = store.get(&subjects::store::Store::key(
                &source_key,
                &self.model_signature,
            ));
            let faces = faces::cached(
                &mut self.models,
                &asset,
                store,
                &source_key,
                old.as_ref().and_then(|f| f.faces.as_ref()),
                cancelled,
            )?;
            let pipeline = &mut self.pipeline;
            let recognition = face_groups::describe_detailed(
                &mut self.models,
                &asset,
                &faces,
                || pipeline.load_neutral_cancellable(item, cancelled),
                cancelled,
            )?;
            anyhow::ensure!(
                !cancelled() && Pipeline::key(item)? == source_key,
                "Photo changed during face grouping"
            );
            store.put_recognition(&recognition_key, &recognition)?;
            recognition
        };
        anyhow::ensure!(
            !cancelled()
                && Pipeline::key(item)? == source_key
                && Fingerprint::read(&item.path)? == item.fingerprint,
            "Photo changed during face grouping"
        );
        self.gathered.regional.push(regional::grouping::Record {
            id: item.id,
            key: (!recognition.vectors.is_empty()).then_some(recognition_key),
            portrait: false,
            date: None,
        });
        self.gathered.sources.push((item.clone(), source_key));
        Ok(())
    }

    /// The entry exists once `measure` succeeded for this photo.
    fn cached_mut(&mut self, key: &str) -> &mut CachedAnalysis {
        self.results
            .get_mut(key)
            .expect("measurements are cached before later stages")
    }

    fn measure(&mut self, it: &mut Item, store: &subjects::store::Store) -> anyhow::Result<()> {
        // Keep descriptors bounded independently of the decoded-image budget.
        if self.results.len() >= 20_000 && !self.results.contains_key(&it.source_key) {
            self.results.clear();
        }
        if self.results.contains_key(&it.source_key) {
            return Ok(());
        }
        let value = self.measurements(it, store)?;
        self.results.insert(
            it.source_key.clone(),
            CachedAnalysis {
                technical: value.analysis,
                hash: value.content_hash,
                dimensions: (value.width, value.height),
                source: (value.source_width, value.source_height),
                embedding: None,
                aesthetic: None,
                faces: None,
                persons: None,
            },
        );
        Ok(())
    }

    fn measurements(
        &mut self,
        it: &mut Item,
        store: &subjects::store::Store,
    ) -> anyhow::Result<analysis::Measurements> {
        let key = subjects::store::Store::measurements_key(&it.source_key);
        if let Some(value) = store.measurements(&key) {
            return Ok(value);
        }
        let scope = it.scope;
        let cancelled = || scope.cancelled();
        // A helper made these from the same recipe, and the analysis image
        // it decoded serves the later stages too.
        if let Some(measured) = it.ahead.take()
            && measured.source_key == it.source_key
        {
            anyhow::ensure!(
                !cancelled() && Pipeline::key(it.media)? == it.source_key,
                "Photo changed or analysis cancelled"
            );
            self.ahead_decodes += measured.decodes;
            self.technical_measurements += 1;
            self.quality_measurements += 1;
            self.content_hashes += 1;
            let asset = self.pipeline.adopt_analysis(it.media, measured.asset)?;
            it.prepared = Prepared(Some(asset));
            store.put_measurements(&key, &measured.measurements)?;
            return Ok(measured.measurements);
        }
        let asset = it.asset(&mut self.pipeline)?;
        let mut technical = analysis::analyze_cancellable(&asset, Thresholds::default(), cancelled)
            .context("Image measurements cancelled")?;
        self.technical_measurements += 1;
        self.quality_measurements += 1;
        technical.issues.clear();
        let content_hash = operations::content_hash(&it.media.path, cancelled)?;
        self.content_hashes += 1;
        anyhow::ensure!(
            !cancelled() && Pipeline::key(it.media)? == it.source_key,
            "Photo changed or analysis cancelled"
        );
        let value = analysis::Measurements {
            analysis: technical,
            width: asset.pixels.width(),
            height: asset.pixels.height(),
            content_hash,
            source_width: asset.metadata.width,
            source_height: asset.metadata.height,
        };
        store.put_measurements(&key, &value)?;
        Ok(value)
    }

    /// Dense, face and region evidence for every profile beyond plain technical checks.
    fn subject_evidence(&mut self, it: &mut Item, metadata: &Metadata) -> anyhow::Result<()> {
        let profile = self.selection.profile;
        let grouped = matches!(
            profile,
            AnalysisProfile::Quality | AnalysisProfile::Subjects
        );
        let store = self
            .subject_store
            .clone()
            .context("Subject cache was cleared; retry analysis")?;
        let subject_key =
            subjects::store::Store::key(&Pipeline::key(it.media)?, &self.model_signature);
        let previous = store.get(&subject_key);
        let mut changed = previous.is_none();
        let mut features = match previous {
            Some(features) => features,
            None => subjects::store::Features {
                dense: self
                    .models
                    .dense_embedding(&it.asset(&mut self.pipeline)?)?,
                faces: None,
                identities: None,
            },
        };
        let embedding = features.dense.global.clone();
        self.cached_mut(&it.source_key).embedding = Some(embedding);
        // Easy Delete finds closed eyes when the face models are installed.
        if grouped || (profile == AnalysisProfile::Duplicates && faces::installed()) {
            changed |= self.complete_faces(it, &store, &mut features)?;
        }
        if let Some(faces) = &features.faces {
            // Faces were found on the measured analysis frame.
            let cached = self.cached_mut(&it.source_key);
            let (width, height) = cached.dimensions;
            cached.faces = Some(faces.summary(width, height));
        }
        if grouped {
            if features.identities.is_none() {
                self.face_identities(it, &mut features)?;
                changed = true;
            }
            self.gathered.subject.push(subjects::grouping::Input {
                id: it.media.id,
                path: it.media.path.clone(),
                key: subject_key.clone(),
                global: features
                    .dense
                    .global
                    .iter()
                    .map(|v| half::f16::from_f32(*v).to_f32())
                    .collect(),
                timestamp: metadata.captured_ms,
            });
        }
        if changed {
            store.put(&subject_key, &features)?;
        }
        if matches!(
            profile,
            AnalysisProfile::Duplicates | AnalysisProfile::Visual | AnalysisProfile::Mixed
        ) {
            self.similarity_regions(it, &store, &subject_key, &features)?;
        }
        Ok(())
    }

    /// Returns true when the face evidence was missing and has been computed.
    fn complete_faces(
        &mut self,
        it: &mut Item,
        store: &subjects::store::Store,
        features: &mut subjects::store::Features,
    ) -> anyhow::Result<bool> {
        let complete = features.faces.as_ref().is_some_and(|f| f.complete());
        let (scope, media) = (it.scope, it.media);
        let faces = faces::cached_lazy(
            &mut self.models,
            store,
            &it.source_key,
            features.faces.as_ref(),
            || it.prepared.get(&mut self.pipeline, media, scope),
            || scope.cancelled(),
        )?;
        if complete {
            return Ok(false);
        }
        features.identities = None;
        features.faces = Some(faces);
        Ok(true)
    }

    fn face_identities(
        &mut self,
        it: &mut Item,
        features: &mut subjects::store::Features,
    ) -> anyhow::Result<()> {
        let mut identities = Vec::new();
        for face in &features.faces.as_ref().unwrap().geometry {
            anyhow::ensure!(!it.scope.cancelled(), "Analysis cancelled");
            let crop = faces::aligned_crop(&it.asset(&mut self.pipeline)?, face)?;
            let descriptor = self
                .models
                .embedding(&crop)?
                .into_iter()
                .map(|v| half::f16::from_f32(v).to_f32())
                .collect();
            identities.push(subjects::Evidence {
                descriptor,
                bbox: face.bbox,
                area: ((face.bbox[2] - face.bbox[0]) * (face.bbox[3] - face.bbox[1])).max(0.0),
                kind: "face".into(),
            });
        }
        features.identities = Some(identities);
        Ok(())
    }

    fn similarity_regions(
        &mut self,
        it: &mut Item,
        store: &subjects::store::Store,
        subject_key: &str,
        features: &subjects::store::Features,
    ) -> anyhow::Result<()> {
        let regional_key = subjects::store::Store::regional_key(subject_key);
        if store.regional(&regional_key).is_none() {
            let scope = it.scope;
            let regions = self.models.similarity_regions(
                &it.asset(&mut self.pipeline)?,
                &features.dense.global,
                || scope.cancelled(),
            )?;
            store.put_regional(&regional_key, &regions)?;
        }
        Ok(())
    }

    fn aesthetic(&mut self, it: &mut Item, store: &subjects::store::Store) -> anyhow::Result<()> {
        if self.cached_mut(&it.source_key).aesthetic.is_some() {
            return Ok(());
        }
        let key =
            subjects::store::Store::aesthetic_key(&it.source_key, &models::aesthetic_signature());
        let value = if let Some(value) = store.aesthetic(&key) {
            value
        } else {
            let value = self.models.aesthetic(&it.asset(&mut self.pipeline)?)?;
            anyhow::ensure!(
                !it.scope.cancelled() && Pipeline::key(it.media)? == it.source_key,
                "Photo changed or analysis cancelled"
            );
            store.put_aesthetic(&key, value)?;
            value
        };
        self.cached_mut(&it.source_key).aesthetic = Some(value);
        Ok(())
    }

    /// The people in the photo, for Pick Best's people filter: from the
    /// store when this model found them before.
    fn persons(&mut self, it: &mut Item, store: &subjects::store::Store) -> anyhow::Result<()> {
        if self.cached_mut(&it.source_key).persons.is_some() {
            return Ok(());
        }
        let key = subjects::store::Store::persons_key(&it.source_key, &models::persons_signature());
        let people = if let Some(people) = store.persons(&key) {
            people
        } else {
            let people = self.models.persons(&it.asset(&mut self.pipeline)?)?;
            anyhow::ensure!(
                !it.scope.cancelled() && Pipeline::key(it.media)? == it.source_key,
                "Photo changed or analysis cancelled"
            );
            store.put_persons(&key, &people)?;
            people
        };
        self.cached_mut(&it.source_key).persons = Some(people);
        Ok(())
    }

    /// What each part of the photo shows, for Pick Best's Same subject: in
    /// the store for the subject worker, which reads it there.
    fn whole_patches(
        &mut self,
        it: &mut Item,
        store: &subjects::store::Store,
    ) -> anyhow::Result<()> {
        let key = subjects::store::Store::patches_key(&subjects::store::Store::key(
            &Pipeline::key(it.media)?,
            &self.model_signature,
        ));
        // Reading it keeps it in this run's working set.
        if store.patches(&key).is_none() {
            let patches = self.models.whole_patches(&it.asset(&mut self.pipeline)?)?;
            anyhow::ensure!(
                !it.scope.cancelled() && Pipeline::key(it.media)? == it.source_key,
                "Photo changed or analysis cancelled"
            );
            store.put_patches(&key, &patches)?;
        }
        Ok(())
    }

    /// Who the people the detector counts are, for Same subject to keep
    /// different people apart.
    fn people(&mut self, it: &mut Item, store: &subjects::store::Store) -> anyhow::Result<()> {
        let key = subjects::store::Store::people_key(&subjects::store::Store::key(
            &Pipeline::key(it.media)?,
            &self.model_signature,
        ));
        if store
            .people(&key)
            .is_some_and(|people| people.by(&self.identity_signature))
        {
            return Ok(());
        }
        let mut boxes: Vec<[f32; 4]> = self
            .cached_mut(&it.source_key)
            .persons
            .as_deref()
            .unwrap_or_default()
            .iter()
            .filter(|person| person.clear())
            .map(|person| person.bbox)
            .collect();
        let area = |b: &[f32; 4]| (b[2] - b[0]) * (b[3] - b[1]);
        boxes.sort_by(|a, b| area(b).total_cmp(&area(a)));
        boxes.truncate(subjects::people::MOST);
        let identities = if boxes.is_empty() {
            Vec::new()
        } else {
            self.models
                .identities(&it.asset(&mut self.pipeline)?, &boxes)?
        };
        anyhow::ensure!(
            !it.scope.cancelled() && Pipeline::key(it.media)? == it.source_key,
            "Photo changed or analysis cancelled"
        );
        store.put_people(
            &key,
            &subjects::People::new(self.identity_signature.clone(), identities),
        )?;
        Ok(())
    }

    /// Cached measurements for `key`, reclassified and scored for the current options.
    fn scored(&self, key: &str) -> Scored {
        let cached = self
            .results
            .get(key)
            .expect("measurements are cached before later stages");
        let mut technical = cached.technical.clone();
        technical.reclassify(self.selection.thresholds);
        technical.faces = cached.faces.clone();
        technical.people = cached.persons.as_deref().map(crate::core::persons::count);
        if let Some(aesthetic) = cached.aesthetic {
            technical.aesthetic = Some(aesthetic);
            let sharpness = technical
                .quality_sharpness
                .expect("Shared measurements include whole-image sharpness");
            let blur = 0.35 * (1.0 - sharpness / 110.0).clamp(0.0, 1.0);
            let eyes = cached.faces.as_ref().map_or(0.0, |faces| {
                0.30 * faces.closed_eyes as f64 / faces.count.max(1) as f64
            });
            technical.score = 100.0 * (f64::from(aesthetic) - blur - eyes);
        }
        Scored {
            technical,
            hash: cached.hash.clone(),
            dimensions: cached.dimensions,
            source: cached.source,
            embedding: cached.embedding.clone(),
        }
    }

    fn publish(&mut self, it: &mut Item) -> anyhow::Result<()> {
        let (scope, item) = (it.scope, it.media);
        let cancelled = || scope.cancelled();
        let profile = self.selection.profile;
        let Scored {
            technical,
            hash,
            dimensions,
            source,
            embedding,
        } = self.scored(&it.source_key);
        // Reload the shared metadata snapshot after any cold decode has
        // refined its dimensions. Warm evidence never needs pixel IO.
        let mut metadata = self.pipeline.metadata_cancellable(item, &cancelled)?;
        // The measurements hold the size the decode found, so a reopened run
        // publishes it even when the render descriptor is gone (pruned, not
        // written, or cleared mid-run) and the snapshot has only EXIF's.
        if item.kind != MediaKind::Video && source.0 > 0 && source.1 > 0 {
            (metadata.width, metadata.height) = source;
        }
        let duplicate = self.hashes.get(&hash).copied();
        self.hashes.entry(hash.clone()).or_insert(item.id);
        let group = if profile != AnalysisProfile::Technical {
            0 // Subject and regional groups publish only after full verification.
        } else {
            self.groups.assign(&technical)
        };
        if matches!(
            profile,
            AnalysisProfile::Duplicates | AnalysisProfile::Visual | AnalysisProfile::Mixed
        ) {
            self.gather_regional(it, &metadata, dimensions)?;
        }
        if profile == AnalysisProfile::Duplicates {
            let embedding = embedding.clone().unwrap();
            self.gather_duplicate(it, &metadata, &technical, hash, group, embedding)?;
        }
        anyhow::ensure!(
            !cancelled()
                && Pipeline::key(item)? == it.source_key
                && Fingerprint::read(&item.path)? == item.fingerprint,
            "Photo changed or analysis cancelled"
        );
        scope.send(Event::Analyzed {
            run: scope.run,
            id: item.id,
            analysis: technical,
            embedding: embedding.map(Arc::new),
            group,
            duplicate: if profile == AnalysisProfile::Duplicates {
                None
            } else {
                duplicate
            },
            metadata,
        });
        Ok(())
    }

    fn gather_regional(
        &mut self,
        it: &Item,
        metadata: &Metadata,
        dimensions: (u32, u32),
    ) -> anyhow::Result<()> {
        let source = Pipeline::key(it.media)?;
        anyhow::ensure!(
            source == it.source_key && Fingerprint::read(&it.media.path)? == it.media.fingerprint,
            "Photo changed during analysis; reopen the folder"
        );
        self.gathered.regional.push(regional::grouping::Record {
            id: it.media.id,
            key: Some(subjects::store::Store::regional_key(
                &subjects::store::Store::key(&source, &self.model_signature),
            )),
            portrait: regional::portrait(dimensions.0, dimensions.1),
            date: dates::label(it.media, metadata),
        });
        self.gathered.sources.push((it.media.clone(), source));
        Ok(())
    }

    fn gather_duplicate(
        &mut self,
        it: &Item,
        metadata: &Metadata,
        technical: &Analysis,
        hash: String,
        group: usize,
        embedding: Vec<f32>,
    ) -> anyhow::Result<()> {
        let source = Pipeline::key(it.media)?;
        anyhow::ensure!(
            source == it.source_key && Fingerprint::read(&it.media.path)? == it.media.fingerprint,
            "Photo changed during analysis; reopen the folder"
        );
        self.gathered.duplicate.push(near_duplicates::batch::Input {
            media: it.media.clone(),
            key: subjects::store::Store::key(&source, &self.model_signature),
            source,
            hash,
            group,
            embedding,
            sharpness: technical
                .sharpness
                .is_finite()
                .then_some(technical.sharpness),
            pixels: u64::from(metadata.width) * u64::from(metadata.height),
            metadata_fields: metadata.metadata_fields,
            shot: near_duplicates::formats::Shot::new(&it.media.path, metadata),
            camera: metadata.camera.trim().to_owned(),
            captured_ms: metadata
                .captured_ms
                .map(|ms| ms + i64::from(metadata.captured_subsec_ms.unwrap_or(0))),
            faces: technical.faces.as_ref().map_or(0, |f| f.count),
        });
        Ok(())
    }

    /// One metadata read per iteration. Inspection, preview requests and
    /// analysis share this actor and get a chance before the next item.
    fn step_metadata_index(&mut self) {
        let Some(index) = &mut self.metadata_index else {
            return;
        };
        if self.publisher.cancelled(index.epoch) || self.metadata_generation.current() != index.run
        {
            self.metadata_index = None;
            return;
        }
        if let Some(media) = index.media.get(index.next) {
            let read = super::super::crash::catch(|| {
                self.pipeline
                    .metadata_cancellable(media, &|| {
                        self.publisher.cancelled(index.epoch)
                            || self.metadata_generation.current() != index.run
                    })
                    .map_err(|e| format!("{e:#}"))
            });
            index.batch.push((media.id, read.and_then(|result| result)));
            index.next += 1;
        }
        // A cancellation during a header read must not publish a partial
        // snapshot into the current browser generation.
        if self.publisher.cancelled(index.epoch) || self.metadata_generation.current() != index.run
        {
            self.metadata_index = None;
            return;
        }
        let complete = index.next == index.media.len();
        if index.batch.len() >= 64 || complete {
            self.publisher.send(
                index.epoch,
                Event::MetadataBatch {
                    run: index.run,
                    items: std::mem::take(&mut index.batch),
                    done: index.next,
                    total: index.media.len(),
                    stats: self.pipeline.stats,
                },
            );
        }
        if complete {
            self.metadata_index = None;
        }
    }
}

#[cfg(test)]
mod signature_tests {
    use super::*;

    fn scored() -> HashMap<String, CachedAnalysis> {
        let cached = CachedAnalysis {
            technical: Analysis::default(),
            hash: "hash".into(),
            dimensions: (4, 3),
            source: (8, 6),
            embedding: Some(vec![1.0]),
            aesthetic: Some(0.7),
            faces: None,
            persons: None,
        };
        HashMap::from([("photo".to_owned(), cached)])
    }

    #[test]
    fn a_new_aesthetic_model_retires_only_the_scores() {
        let mut results = scored();
        let (mut analysis, mut aesthetic) = ("scenes".to_owned(), "old".to_owned());
        let changed = retire_stale_results(
            &mut results,
            (&mut analysis, "scenes".into()),
            (&mut aesthetic, "new".into()),
        );
        assert!(!changed);
        assert_eq!(aesthetic, "new");
        let cached = &results["photo"];
        assert_eq!(cached.aesthetic, None, "rerunning Quality scores again");
        assert_eq!(cached.embedding.as_deref(), Some(&[1.0][..]));

        let changed = retire_stale_results(
            &mut results,
            (&mut analysis, "other scenes".into()),
            (&mut aesthetic, "new".into()),
        );
        assert!(changed);
        assert!(results.is_empty());
    }
}
