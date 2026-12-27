//! Worker events applied to the application state. Each variant has a named
//! handler; `poll` only drains the queue and schedules repaints.
use super::*;
use image::RgbaImage;
use std::ops::ControlFlow;

/// Failures with no success before analysis stops as a whole.
const SYSTEMIC_FAILURES: usize = 5;

/// What a photo's tile shape is drawn from.
fn shape(metadata: &Metadata) -> (u32, u32, u8) {
    (metadata.width, metadata.height, metadata.orientation)
}

/// What a grouping by date, camera or place names a photo's folder from.
fn folder_key(metadata: &Metadata) -> impl PartialEq + '_ {
    (
        &metadata.captured,
        metadata.grouping_date.as_deref(),
        metadata.created_ms,
        &metadata.camera,
        metadata
            .location
            .as_ref()
            .map(|l| (&l.country, &l.region, &l.city)),
        metadata.gps,
    )
}

/// What browsing filters and sorts by in a photo's metadata: its rating and
/// everything its capture time and day are read from.
fn browse_key(metadata: &Metadata) -> (u8, Option<i64>, &str, Option<&str>, Option<i64>) {
    (
        metadata.rating,
        metadata.captured_ms,
        &metadata.captured,
        metadata.grouping_date.as_deref(),
        metadata.created_ms,
    )
}

impl PhotoSortApp {
    /// `Break` ends the current poll without the end-of-frame repaint and save
    /// bookkeeping; only a failed session hand-off after Apply needs that.
    pub(super) fn handle_event(&mut self, ctx: &egui::Context, event: Event) -> ControlFlow<()> {
        match event {
            Event::MetadataBatch {
                run,
                items,
                done,
                total,
                stats,
            } => self.on_metadata_batch(run, items, done, total, stats),
            Event::Batch(batch) => self.on_batch(batch),
            Event::Shapes(shapes) => self.on_shapes(shapes),
            Event::Opened(catalog, session, views) => self.on_opened(catalog, session, views),
            Event::FolderUnavailable { folder, problem } => {
                self.on_folder_unavailable(&folder, problem)
            }
            Event::Asset {
                id,
                preview,
                pixels,
                decoder_warning,
                metadata,
                stats,
            } => self.on_asset(ctx, (id, preview), pixels, decoder_warning, metadata, stats),
            Event::Inspected {
                request,
                result,
                decoder_warning,
                too_large,
                stats,
            } => self.on_inspected(ctx, request, (result, too_large), decoder_warning, stats),
            Event::AnalysisError { run, id, error } => self.on_analysis_error(run, id, error),
            Event::RunError { run, error } => {
                if self.analysis_run == Some(run) {
                    self.on_error(error);
                }
            }
            Event::AssetError { id, preview, error } => self.on_asset_error(id, preview, error),
            Event::Analyzed {
                run,
                id,
                analysis,
                embedding,
                group,
                duplicate,
                metadata,
            } => self.on_analyzed(run, id, (analysis, embedding), (group, duplicate), metadata),
            Event::Rotation {
                run,
                id,
                suggestion,
            } => self.on_rotation(run, id, suggestion),
            Event::Progress { run, done, total } => self.on_progress(run, done, total),
            Event::GeneralStarted { run } => self.on_general_started(run),
            Event::GeneralGroups {
                run,
                automatic,
                choices,
                groups,
            } => self.on_general_groups(run, automatic, choices, groups),
            Event::DuplicateStarted { run } => self.on_duplicate_started(run),
            Event::DuplicatePairs {
                run,
                pairs,
                copies,
                blinks,
            } => self.on_duplicate_pairs(run, pairs, copies, blinks),
            Event::SubjectStarted { run } => self.on_subject_started(run),
            Event::FaceGroups { run, groups } => self.on_face_groups(run, groups),
            Event::SubjectGroups { run, groups } => self.on_subject_groups(run, groups),
            Event::SameSubjectGroups { run, groups } => self.on_same_subject_groups(run, groups),
            Event::MixedGroups { run, labels } => self.on_mixed_groups(run, labels),
            Event::GroupsEdited(result) => self.finish_group_edit(result),
            Event::ModelsNeeded { run, issue } => self.models_needed(run, issue),
            Event::AnalysisDone { run, .. } => self.on_analysis_done(run),
            Event::PlanningCancelled => self.on_planning_cancelled(),
            Event::Planned(plan) => self.on_planned(plan),
            Event::TidyPlanned { question, plan } => self.on_tidy_planned(&question, plan),
            Event::WritesPlanned { question, writes } => {
                self.on_writes_planned(&question, writes);
            }
            Event::OperationsRestored(restored) => self.restore_operations(restored),
            Event::ApplyFailed(error) => self.on_apply_failed(error),
            Event::OperationsAmended(result) => self.on_operations_amended(result),
            Event::OperationsDiscarded => self.on_operations_discarded(),
            Event::Applied(report) => return self.on_applied(report),
            Event::CacheStats(stats) => self.stats = stats,
            Event::Saved => {}
            Event::Checkpointed(result) => self.on_checkpointed(result),
            Event::ViewError(error) | Event::PreferencesError(error) => {
                // A failed forget must not leave its success line behind.
                self.forget_message = None;
                self.error = Some(error);
            }
            Event::Error(e) => self.on_error(e),
            Event::WorkerStopped(worker) => self.on_worker_stopped(worker),
        }
        ControlFlow::Continue(())
    }

    fn on_metadata_batch(
        &mut self,
        run: u64,
        items: Vec<(MediaId, Result<Metadata, String>)>,
        done: usize,
        total: usize,
        stats: Stats,
    ) {
        if self.metadata_run == Some(run) {
            for (id, result) in items {
                if !self.index.contains_key(&id) {
                    continue;
                }
                match result {
                    Ok(metadata) => {
                        if let std::collections::hash_map::Entry::Vacant(entry) =
                            self.metadata.entry(id)
                        {
                            entry.insert(metadata);
                            // Its size is known now: its tile may change shape.
                            self.board.reshaped.note(id);
                        }
                        self.update_browse_item(id);
                        self.metadata_failures.remove(&id);
                    }
                    Err(error) => {
                        self.metadata_failures.insert(id, error);
                    }
                }
            }
            // The readers count only their own reads; the rest of the
            // counts are the image worker's.
            self.stats.metadata_reads = stats.metadata_reads;
            self.stats.metadata_disk_hits = stats.metadata_disk_hits;
            self.metadata_progress = Some((done, total));
            if done == total {
                self.metadata_run = None;
                if self.metadata_organize_mode()
                    && self.organize_departure.is_some()
                    && self.plan.is_none()
                    && self.organize_metadata_ready()
                {
                    self.organize();
                }
            }
            self.browse_data_changed();
        }
    }

    fn on_batch(&mut self, batch: Vec<Media>) {
        for item in batch {
            self.index.insert(item.id, self.media.len());
            self.media.push(item);
        }
        // The board shows a folder being read a few times a second, not
        // once per batch of a list that keeps growing.
        if self.step == Step::Organize {
            self.board_data_changed();
        } else {
            self.filter_dirty = true;
        }
        self.set_status(format!("Discovered {} items…", self.media.len()));
    }

    /// Back to the welcome screen with a sentence that names the folder.
    fn on_folder_unavailable(
        &mut self,
        folder: &std::path::Path,
        problem: crate::core::catalog::Unavailable,
    ) {
        self.scanning = false;
        self.progress = None;
        self.root = None;
        self.output.clear();
        self.clear_status();
        self.abandon_review_apply();
        // A disconnected drive leaves Recents until it is back; a folder
        // that needs permission still exists and stays listed.
        if problem == crate::core::catalog::Unavailable::Missing {
            self.missing_recent.insert(folder.to_path_buf());
        }
        let message = problem.message(folder);
        // A failed apply rescans and reports first; keep both.
        self.error = Some(match self.error.take() {
            Some(earlier) => format!("{earlier}\n{message}"),
            None => message,
        });
    }

    fn on_opened(
        &mut self,
        catalog: Arc<Catalog>,
        session: Session,
        views: crate::core::views::Saved,
    ) {
        if self.navigation_notice.as_deref() == Some(super::selection::STILL_READING) {
            self.navigation_notice = None;
        }
        // The scan worker already resolved aliases and relative paths.
        // Follow that identity only while destination still has its
        // initial value; preserve edits made during discovery.
        if self
            .root
            .as_ref()
            .is_some_and(|root| self.output == root.to_string_lossy())
        {
            self.output = catalog.root.display().to_string();
        }
        self.media = catalog.media.clone();
        self.index = self
            .media
            .iter()
            .enumerate()
            .map(|(i, m)| (m.id, i))
            .collect();
        self.manual_groups = session.manual_groups;
        self.scene_groups = session.scene_groups;
        self.decisions = session.decisions.into();
        self.trash_steps = session.trash_steps;
        self.by_hand = session.by_hand;
        self.pair_choices = session.pair_choices;
        self.pick_modes.subject_hand = session.pick_subject_hand;
        self.pick_modes.similar_hand = session.pick_similar_hand;
        self.accepted.clear();
        self.trash_steps
            .retain(|id, _| self.decisions.get(id).is_some_and(|d| d.rejected));
        self.delete_review.restore_suggested(session.suggested);
        self.pick_review.restore_suggested(session.pick_suggested);
        self.rotation_review
            .restore_staged(session.rotations_staged);
        self.rotation_review
            .restore_by_hand(session.rotations_by_hand);
        if let Some(intent) = session.organize {
            self.organize_drafts = intent.drafts;
            self.file_names = intent.names;
            self.output = intent.output.to_string_lossy().into_owned();
        }
        // What the unfinished plan found saved here leaves unsaid, as it
        // was recorded when its last run stopped.
        if let Some(waiting) = session.waiting.filter(|_| self.retry_plan.is_some()) {
            self.waiting = waiting;
        }
        // Only a photo opened by the user while the folder was being read is
        // selected by now.
        let opened = self.active.filter(|id| {
            self.step == Step::Organize
                && self.selection.contains(*id)
                && self.index.contains_key(id)
        });
        self.active = opened.or_else(|| self.media.first().map(|m| m.id));
        self.root = Some(catalog.root.clone());
        self.clear_status();
        self.report_scan_warnings(&catalog.warnings);
        self.preferences.remember(&catalog.root);
        self.missing_recent.remove(&catalog.root);
        self.save_preferences();
        self.catalog = Some(catalog);
        // An unfinished plan found saved here was counted before its photos
        // and their choices were known.
        if self.unfinished.get().is_some_and(|u| u.finished.is_none()) {
            self.unfinished.set(None);
        }
        self.initialize_browse();
        self.scanning = false;
        // A folder chosen in place of another opens with clean views, even
        // ones it saved itself; reopening or reloading the same folder keeps
        // them. It goes back to the step it was left on, and a folder never
        // opened before starts in Organize. Its staged changes come from its
        // session either way.
        let views = if self
            .switched_from
            .take()
            .is_some_and(|previous| self.root.as_ref() != Some(&previous))
        {
            crate::core::views::Saved {
                step: Some(views.step.unwrap_or(Step::Organize)),
                ..Default::default()
            }
        } else {
            views
        };
        self.views_forgotten = false;
        // An Apply from the Review step ends there, whichever step this
        // folder was last left on.
        let mut views = views;
        if self.step == Step::Review && self.review_outcome.as_ref().is_some_and(|o| !o.done) {
            views.step = Some(Step::Review);
        } else if opened.is_some() {
            // It stays open where it is, in place of the saved view's photo.
            let (selected, anchor) = self.selection.snapshot();
            views.step = Some(Step::Organize);
            let view = views.bookmarks.entry(Step::Organize).or_default();
            view.active = opened;
            view.selected = selected;
            view.anchor = anchor;
            view.scroll = self.library_offset;
        }
        self.load_bookmarks(views);
        if let Some(mut review) = self.rotation_reload.take() {
            review.retain(|id| self.index.contains_key(&id));
            // The library's session knows which files changed since.
            review.restore_staged(self.rotation_review.staged().clone());
            review.restore_by_hand(self.rotation_review.by_hand().clone());
            self.rotation_review = review;
            self.rotation_queue_only = true;
        }
        self.filter_dirty = true;
        self.trash_last = None;
        // The Review step's Apply covered the moves and the staged choices:
        // the moves are applied, so plan the choices it listed for the moved
        // files and apply them without a second review. Only in the folder
        // the moves went to; a departure waits until they are applied.
        let expected = self.review_after_moves.take();
        let dropped = expected.is_some();
        // What the moves finished counts on only into the second half of
        // that same Apply. It is given back below when that half starts.
        let moves_finished = std::mem::take(&mut self.applied_before);
        let chain = expected.filter(|chain| {
            chain
                .root
                .as_deref()
                .zip(self.root.as_deref())
                .is_some_and(|(expected, opened)| review_step::same_folder(expected, opened))
        });
        // Another folder than the moves went to: nothing it listed is applied.
        if dropped && chain.is_none() {
            self.review_outcome = None;
        }
        if let Some(chain) = chain
            && self.retry_plan.is_none()
        {
            let listed = chain.decisions.len();
            let decisions: HashMap<MediaId, Decision> = chain
                .decisions
                .into_iter()
                .filter(|(id, _)| self.index.contains_key(id))
                .collect();
            // Photos left where they were, in a folder no longer open.
            let left = listed - decisions.len();
            if left > 0
                && let Some(outcome) = &mut self.review_outcome
            {
                outcome.left_behind = Some((left, chain.source));
            }
            if !decisions.is_empty() {
                self.apply_planned = true;
                self.plan_decisions(decisions, Some(chain.followers), chain.created, chain.tidy);
                if self.busy {
                    self.applied_before = moves_finished;
                } else {
                    self.apply_planned = false;
                }
            }
        }
        if !self.apply_planned
            && let Some(destination) = self.after_apply.take()
        {
            self.continue_departure(destination);
        }
        // The Review step lists what is left once its Apply has finished.
        if self.step == Step::Review && !self.apply_planned {
            self.review_stale = true;
            if let Some(outcome) = &mut self.review_outcome {
                if self.retry_plan.is_some() || self.error.is_some() {
                    self.review_outcome = None;
                } else {
                    outcome.done = true;
                }
            }
        }
        if !self.manual_groups.is_empty() {
            self.resolve_groups(
                self.automatic_groups.clone(),
                crate::core::manual_groups::Edit::Resolve,
                None,
                false,
            );
        }
        self.start_ready_analysis();
        self.build_previews();
        // Read in the background whatever the step, so Cull and the
        // groupings by date, camera and place are ready when opened.
        self.start_metadata_index();
    }

    fn on_asset(
        &mut self,
        ctx: &egui::Context,
        (id, preview): (MediaId, bool),
        pixels: Arc<egui::ColorImage>,
        decoder_warning: Option<String>,
        metadata: Metadata,
        stats: Stats,
    ) {
        self.requested.remove(&(id, preview));
        self.accept_image_warning(id, decoder_warning);
        self.failures.remove(&id);
        // Most decodes bring metadata the views already have; only a new
        // rating or capture time can change what they show or their order.
        let reorders = self
            .metadata
            .get(&id)
            .is_none_or(|known| browse_key(known) != browse_key(&metadata));
        self.replace_metadata(id, metadata);
        self.update_browse_item(id);
        self.metadata_failures.remove(&id);
        if reorders && (self.filter == Filter::Rated || self.step == Step::Cull) {
            self.browse_data_changed();
        }
        self.stats = stats;
        let bytes = pixels.pixels().len() * 4;
        self.evict(bytes);
        // The worker built the image; it is handed over as it is.
        let handle = ctx.load_texture(
            format!("{}-{preview}-{}", id.0, self.tick),
            pixels,
            egui::TextureOptions::LINEAR,
        );
        self.textures.insert(
            (id, preview),
            Texture {
                handle,
                bytes,
                used: self.tick,
            },
        );
    }

    fn on_inspected(
        &mut self,
        ctx: &egui::Context,
        request: InspectionRequest,
        (result, too_large): (Result<Arc<RgbaImage>, String>, Option<TooLarge>),
        decoder_warning: Option<String>,
        stats: Stats,
    ) {
        self.detail_waiting.remove(&request.slot);
        if self.inspection_wanted.contains(&request) {
            if let Some(too_large) = too_large {
                self.on_too_large(request.media.id, too_large);
            }
            if result.is_ok() {
                self.accept_image_warning(request.media.id, decoder_warning);
            }
            self.stats = stats;
            let (texture, error) = match result {
                Ok(pixels) => (
                    Some(ctx.load_texture(
                        format!("detail-{}-{}", request.slot, self.tick),
                        egui::ColorImage::from_rgba_unmultiplied(
                            [pixels.width() as usize, pixels.height() as usize],
                            pixels.as_raw(),
                        ),
                        egui::TextureOptions::LINEAR,
                    )),
                    None,
                ),
                Err(error) => (None, Some(error)),
            };
            self.inspection_frames.insert(
                request.slot,
                InspectionFrame {
                    request,
                    texture,
                    error,
                    too_large,
                },
            );
        }
    }

    pub(super) fn on_analysis_error(&mut self, run: u64, id: MediaId, error: String) {
        if self.analysis_run != Some(run) {
            return;
        }
        // One unreadable photo must not stop the library's analysis. Record
        // it, keep going, and report the count when the step's results land.
        // Pick Best leaves out groups with an unscored member; Easy Delete
        // simply has no suggestion for it. Nothing unanalyzed is ever marked.
        tracing::warn!(?id, %error, "photo could not be analyzed");
        let name = self
            .index
            .get(&id)
            .map(|&i| self.shown_name(&self.media[i]))
            .unwrap_or_default();
        // When nothing works at all (a broken model, a missing runtime), the
        // same error repeats for every photo: stop early and say so once.
        if self.analysis_successes == 0 && self.analysis_failures.len() + 1 >= SYSTEMIC_FAILURES {
            self.analysis_failures.insert(id, error.clone());
            self.runtime.cancel_analysis();
            self.analysis_run = None;
            self.drop_rotation_run();
            self.delete_run = None;
            self.pick_run = None;
            self.halt_organize_run();
            self.organize_preview_requested = false;
            self.progress = None;
            self.set_status("Analysis stopped · the first photos could not be analyzed".into());
            self.error = Some(format!(
                "Analysis stopped: the first {SYSTEMIC_FAILURES} photos could not be analyzed: {error}"
            ));
            return;
        }
        self.analysis_failures.insert(id, error);
        self.set_status(format!(
            "{name} could not be analyzed · {} so far · analysis continues",
            self.analysis_failures.len()
        ));
    }
    /// A worker task panicked. File work may have been interrupted, so it
    /// takes the full error path (an unfinished apply becomes a retry plan);
    /// other workers only release the runs and requests they own.
    fn on_worker_stopped(&mut self, worker: crate::core::jobs::Worker) {
        tracing::error!(?worker, "background task stopped");
        if worker == crate::core::jobs::Worker::Files {
            self.on_error(crate::core::jobs::WORKER_STOPPED.into());
            return;
        }
        self.drop_unchecked_list();
        // The choices an Apply from the Review step was planning are not
        // coming back.
        self.abandon_review_apply();
        self.runtime.cancel_analysis();
        self.analysis_run = None;
        self.drop_rotation_run();
        self.delete_run = None;
        self.pick_run = None;
        self.organize_run = None;
        self.organize_preview_requested = false;
        self.group_task = None;
        if worker == crate::core::jobs::Worker::Images {
            // Let visible tiles ask again once the worker is taking work.
            self.requested.clear();
        }
        if self.applying_plan.is_none() && self.apply_stop.is_none() {
            self.busy = false;
            self.progress = None;
        }
        // The crash notice explains a panic when the hook is installed.
        if crate::core::crash::background_panic().is_none() {
            self.error = Some(crate::core::jobs::WORKER_STOPPED.into());
        }
    }
    /// " · 2 photos could not be analyzed", for completion statuses.
    pub(super) fn failure_note(&self) -> String {
        match self.analysis_failures.len() {
            0 => String::new(),
            1 => " · 1 photo could not be analyzed (see Details)".into(),
            n => format!(" · {n} photos could not be analyzed (see Details)"),
        }
    }

    fn on_asset_error(&mut self, id: MediaId, preview: bool, error: String) {
        self.requested.remove(&(id, preview));
        self.failures.insert(id, error);
    }

    fn on_analyzed(
        &mut self,
        run: u64,
        id: MediaId,
        (analysis, embedding): (Analysis, Option<Arc<Vec<f32>>>),
        (group, duplicate): (usize, Option<MediaId>),
        metadata: Metadata,
    ) {
        if self.analysis_run == Some(run) {
            self.analysis_successes += 1;
            if let Some(embedding) = embedding {
                self.embeddings.insert(id, embedding);
            }
            self.analysis.insert(id, analysis);
            // A new score can change which photo of its Cull group is best.
            if let Some(&shown) = self.cull_groups.get(&id) {
                self.group_best_stale.insert(shown);
            }
            if group > 0 && self.cull_group_run != Some(run) {
                self.record_analysis_group(run, id, group);
            }
            self.replace_metadata(id, metadata);
            self.metadata_failures.remove(&id);
            if let Some(original) = duplicate {
                self.duplicates.insert(id, original);
            }
            self.update_browse_item(id);
            if self.step == Step::Cull
                || matches!(
                    self.filter,
                    Filter::Issues | Filter::Duplicates | Filter::Rated
                )
            {
                self.browse_data_changed();
            }
        }
    }

    /// Keeps a decode's metadata. A photo that is new, or whose size or
    /// orientation differs, may change shape on Organize's board, which
    /// then lays its rows out again. A known photo whose date, camera or
    /// place differs advances `metadata_revision`, so folders named from
    /// the old ones are named again; a new photo already changes the
    /// map's size.
    /// Shapes read ahead of thumbnails: the grids lay those photos out
    /// again in them. A photo whose metadata came first keeps that.
    fn on_shapes(&mut self, shapes: Vec<(MediaId, crate::core::jobs::Shape)>) {
        let mut any = false;
        for (id, shape) in shapes {
            if self.metadata.contains_key(&id) || !self.index.contains_key(&id) {
                continue;
            }
            if self.shapes.insert(id, shape) != Some(shape) {
                self.board.reshaped.note(id);
                any = true;
            }
        }
        // The guided grids key their cached rows on this.
        self.metadata_shapes += u64::from(any);
    }
    fn replace_metadata(&mut self, id: MediaId, metadata: Metadata) {
        let known = self.metadata.insert(id, metadata);
        self.shapes.remove(&id);
        let now = &self.metadata[&id];
        if known
            .as_ref()
            .is_none_or(|known| shape(known) != shape(now))
        {
            self.board.reshaped.note(id);
            // The guided grids key their cached rows on this.
            if known.is_some() {
                self.metadata_shapes += 1;
            }
        }
        if known.is_some_and(|known| folder_key(&known) != folder_key(now)) {
            self.metadata_revision += 1;
        }
    }

    /// Picks again the best photo of each group whose scores changed, by
    /// `publish_groups`'s rule: Pick Best's order, for groups of two or more
    /// whose best photo has a score.
    pub(super) fn refresh_group_best(&mut self) {
        if self.group_best_stale.is_empty() {
            return;
        }
        let stale = std::mem::take(&mut self.group_best_stale);
        let best = super::grouping::group_best(&self.ranked_groups(Some(&stale)), &self.analysis);
        for group in stale {
            match best.get(&group) {
                Some(found) => {
                    self.group_best.insert(group, *found);
                }
                None => {
                    self.group_best.remove(&group);
                }
            }
        }
    }

    fn on_rotation(
        &mut self,
        run: u64,
        id: MediaId,
        suggestion: crate::core::models::RotationSuggestion,
    ) {
        if self.analysis_run == Some(run) {
            self.analysis_successes += 1;
            self.rotations.insert(id, suggestion);
        }
    }

    fn on_progress(&mut self, run: u64, done: usize, total: usize) {
        if run == 0 || self.analysis_run == Some(run) {
            self.progress = Some((done, total));
        }
    }

    fn on_general_started(&mut self, run: u64) {
        if self.analysis_run == Some(run) {
            self.clear_status();
            self.progress = None;
        }
    }

    fn on_general_groups(
        &mut self,
        run: u64,
        automatic: Arc<HashMap<MediaId, usize>>,
        choices: Vec<(usize, usize, MediaId)>,
        groups: HashMap<MediaId, usize>,
    ) {
        if self.analysis_run == Some(run)
            && self.organize_run != Some((run, GroupMode::Mixed))
            && self.cull_group_run != Some(run)
            && self.organize_run != Some((run, GroupMode::Faces))
        {
            self.automatic_scenes = automatic;
            self.scene_choices = choices;
            self.visual_groups = Some(groups);
            self.filter_dirty = true;
        }
    }

    fn on_duplicate_started(&mut self, run: u64) {
        if self.analysis_run == Some(run) && self.delete_run == Some(run) {
            self.clear_status();
            self.progress = None;
        }
    }

    fn on_duplicate_pairs(
        &mut self,
        run: u64,
        pairs: Vec<crate::core::near_duplicates::batch::Pair>,
        copies: Vec<Vec<MediaId>>,
        blinks: Vec<crate::core::eyes::Blink>,
    ) {
        if self.analysis_run == Some(run) && self.delete_run == Some(run) {
            self.delete_pairs = pairs;
            self.delete_copies = copies;
            self.delete_blinks = blinks;
        }
    }

    fn on_subject_started(&mut self, run: u64) {
        if self.analysis_run == Some(run) && self.cull_group_run == Some(run) {
            self.clear_status();
            self.progress = None;
        }
    }

    fn on_face_groups(&mut self, run: u64, groups: crate::core::regional::grouping::Output) {
        if self.analysis_run == Some(run) && self.organize_run == Some((run, GroupMode::Faces)) {
            self.face_groups = Some(groups);
            self.filter_dirty = true;
        }
    }

    fn on_subject_groups(&mut self, run: u64, groups: HashMap<MediaId, usize>) {
        if self.analysis_run == Some(run) && self.cull_group_run == Some(run) {
            let automatic = Arc::new(groups);
            if self.manual_groups.is_empty() {
                self.automatic_groups = automatic.clone();
                self.publish_groups(automatic);
            } else {
                self.resolve_groups(
                    automatic,
                    crate::core::manual_groups::Edit::Resolve,
                    Some(run),
                    false,
                );
            }
        }
    }

    fn on_same_subject_groups(
        &mut self,
        run: u64,
        groups: Result<HashMap<MediaId, usize>, String>,
    ) {
        if self.analysis_run == Some(run) && self.pick_run == Some(run) {
            self.pick_modes.found = Some(groups);
        }
    }

    fn on_mixed_groups(&mut self, run: u64, labels: HashMap<MediaId, String>) {
        if self.analysis_run == Some(run) && self.organize_run == Some((run, GroupMode::Mixed)) {
            self.mixed_labels = Some(labels);
        }
    }

    fn on_analysis_done(&mut self, run: u64) {
        if self.analysis_run == Some(run) {
            self.analysis_run = None;
            self.progress = None;
            if let Some((_, completed)) = self.organize_run.filter(|(owner, _)| *owner == run) {
                self.organize_run = None;
                let faces = (completed == GroupMode::Faces)
                    .then(|| {
                        self.face_groups
                            .as_ref()
                            .map(crate::core::face_groups::summarize)
                    })
                    .flatten();
                // The groups are on the board; only a people summary or
                // photos that failed need saying.
                let message = match completed {
                    GroupMode::Faces => self.face_group_status().unwrap_or_default(),
                    _ => String::new(),
                } + &self.failure_note();
                let message = message.trim_start_matches(" · ").to_owned();
                self.set_organize_status(completed, message);
                // Without a single recognized face every photo stays in place, so
                // a preview would move nothing; the message is the result.
                let preview = std::mem::take(&mut self.organize_preview_requested)
                    && faces.is_none_or(|summary| summary.photos > 0);
                if preview
                    && self.step == Step::Organize
                    && self.group_mode == completed
                    && self.organize_grouping_ready()
                {
                    self.organize();
                }
                if !self.organize_grouping_ready() && self.group_mode == completed {
                    self.organize_halted = Some(completed);
                }
            } else if self.rotation_run == Some(run) {
                self.finish_rotation_detection();
            } else if self.pick_run == Some(run) {
                if self.group_task.is_none() {
                    self.finish_pick_analysis();
                }
            } else if self.delete_run == Some(run) {
                self.finish_delete_analysis();
            } else {
                let note = self.failure_note();
                self.set_status(note.trim_start_matches(" · ").to_owned());
            }
            // What waited for this run starts now: a grouping chosen while it
            // was busy, or the analysis of a guided step entered meanwhile.
            if self.analysis_run.is_none() {
                self.start_ready_analysis();
            }
        }
    }

    fn on_planning_cancelled(&mut self) {
        self.drop_unchecked_list();
        // Organize's moves for the list were still being planned: Review
        // waits for "List again" instead of planning them again at once.
        if self.step == Step::Review && self.review_preview {
            self.review_blocked = Some(review_step::Blocked::Unchecked);
        }
        self.abandon_review_apply();
        self.review_preview = false;
        self.plan_stop = None;
        self.busy = false;
        self.organize_departure = None;
        self.clear_status();
        self.close_after_cancelled_plan();
    }

    /// The window was closed while the plan just cancelled was being made.
    fn close_after_cancelled_plan(&mut self) {
        if std::mem::take(&mut self.close_after_planning) {
            self.request_departure(Destination::Close);
        }
    }

    /// Ends the wait for the file worker's answer. True when it was cancelled
    /// after the answer had been sent, which is then dropped.
    fn planning_stopped(&mut self) -> bool {
        let Some(stop) = self.plan_stop.take() else {
            return false;
        };
        let stopped = stop.load(std::sync::atomic::Ordering::Acquire);
        if stopped {
            self.on_planning_cancelled();
        } else {
            self.clear_status();
        }
        stopped
    }

    /// Whether an answer about the Review list is still waited for: not when
    /// that list was made again since, or dropped.
    fn waits_for(&self, question: &Arc<std::sync::atomic::AtomicBool>) -> bool {
        self.plan_stop
            .as_ref()
            .is_some_and(|asked| Arc::ptr_eq(asked, question))
    }

    /// The folders the Review step's Trash marks leave empty, for its
    /// "Tidying up" line; then how its other changes would be written.
    fn on_tidy_planned(
        &mut self,
        question: &Arc<std::sync::atomic::AtomicBool>,
        plan: Option<Plan>,
    ) {
        if !self.waits_for(question) {
            return;
        }
        let Some(plan) = plan else {
            self.on_planning_cancelled();
            return;
        };
        if self.planning_stopped() {
            return;
        }
        self.busy = false;
        // An answer for a list that was left is dropped: Review lists again
        // when it is opened.
        if std::mem::take(&mut self.review_tidy) && self.step == Step::Review {
            self.plan_rows.set_emptied(&plan);
            self.ask_review_targets();
        }
    }

    /// How the Review step's ratings and rotations would be written.
    pub(super) fn on_writes_planned(
        &mut self,
        question: &Arc<std::sync::atomic::AtomicBool>,
        writes: Option<crate::core::operations::Writes>,
    ) {
        if !self.waits_for(question) {
            return;
        }
        let Some(writes) = writes else {
            self.on_planning_cancelled();
            return;
        };
        if self.planning_stopped() {
            return;
        }
        self.busy = false;
        if std::mem::take(&mut self.review_targets) {
            self.plan_rows.set_targets(writes);
        }
    }

    fn on_planned(&mut self, mut plan: Plan) {
        if self.planning_stopped() {
            return;
        }

        if self.rotation_plan {
            plan.description = "Apply confirmed rotation corrections".into();
        }
        self.busy = false;
        // The staged choices of an applied review: apply them, unreviewed again.
        if std::mem::take(&mut self.apply_planned) {
            if plan.actions.is_empty() {
                self.set_review_plan(None);
                self.applied_before = 0;
                // Nothing left to write: the Review step's Apply is done.
                if let Some(outcome) = &mut self.review_outcome {
                    outcome.done = true;
                    self.review_stale = true;
                }
                if let Some(destination) = self.after_apply.take() {
                    self.continue_departure(destination);
                }
            } else {
                self.set_review_plan(Some(plan));
                // Still the same Apply: what its moves finished counts on.
                let before = self.applied_before;
                self.apply_reviewed_plan();
                self.applied_before = before;
            }
            return;
        }
        // The Review step lists the plan; Apply there applies it.
        if std::mem::take(&mut self.review_preview) {
            self.list_review(plan);
            return;
        }
        if self.organize_departure.is_some() && plan.actions.is_empty() {
            let destination = self.organize_departure.take().unwrap();
            self.set_review_plan(None);
            self.continue_departure(destination);
        } else {
            self.set_review_plan(Some(plan));
            self.plan_open = self.organize_departure.is_none();
        }
    }

    fn on_apply_failed(&mut self, error: String) {
        self.abandon_review_apply();
        self.applying_plan = None;
        self.apply_stop = None;
        self.rotation_plan = false;
        self.busy = false;
        self.after_apply = None;
        self.dirty = None;
        if let Some(root) = self.root.clone() {
            self.scan_folder(root);
        }
        self.error = Some(error);
    }

    fn on_operations_amended(
        &mut self,
        result: Result<crate::core::operations::recovery::Restored, String>,
    ) {
        self.busy = false;
        match result {
            Ok(restored) => {
                self.retry_edit = None;
                self.recovery_ticket = Some(restored.ticket);
                self.retry_plan = Some(restored.plan.clone());
                // Another destination can change how the rest is counted.
                let finished = self
                    .unfinished
                    .get()
                    .and_then(|unfinished| unfinished.finished);
                self.unfinished.set(Some(review_step::Unfinished {
                    finished,
                    left: self.changes_left(&restored.plan),
                }));
                self.set_review_plan(Some(restored.plan));
                self.error = None;
                self.set_status(
                    "Destination saved · review the revised plan before retrying".into(),
                );
            }
            Err(error) => {
                if let Some(edit) = &mut self.retry_edit {
                    if edit.cancelled.load(std::sync::atomic::Ordering::Acquire) {
                        self.retry_edit = None;
                        self.clear_status();
                    } else {
                        edit.saving = false;
                        edit.error = Some(error);
                    }
                }
            }
        }
    }

    fn on_operations_discarded(&mut self) {
        self.busy = false;
        self.recovery_ticket = None;
        let dropped = self.nothing_left_to_retry();
        let error = self.error.take();
        self.discard_remaining_operations();
        if dropped {
            // Not asked for: it says so, and what went wrong stays on screen.
            self.error = error;
            self.review_stale = true;
            self.set_status("Nothing left to retry · the rest is not marked for Trash".into());
        }
    }

    /// The listed ratings and turns that `written` holds without an operation
    /// of their own there or in `others`: a RAW and its JPEG share one XMP
    /// file, which is written once for both.
    pub(super) fn carried_changes(
        &self,
        written: &[crate::core::operations::Action],
        others: &[crate::core::operations::Action],
    ) -> Vec<Decision> {
        let own: HashSet<MediaId> = (written.iter())
            .chain(others)
            .flat_map(crate::core::operations::Action::sources)
            .map(MediaId::for_path)
            .collect();
        let written = crate::core::operations::Report {
            completed: written.to_vec(),
            ..Default::default()
        };
        (written.affected_media(&self.media).difference(&own))
            .filter_map(|id| self.decisions.get(id))
            .filter(|d| !d.rejected && (d.rating.is_some() || d.turns % 4 != 0))
            .cloned()
            .collect()
    }
    /// How many changes an unfinished `plan` still has to do.
    pub(super) fn changes_left(&self, plan: &Plan) -> usize {
        super::plan_review::plan_changes(plan) + self.carried_changes(&plan.actions, &[]).len()
    }
    fn on_applied(&mut self, mut report: crate::core::operations::Report) -> ControlFlow<()> {
        let recovery_ticket = report.recovery.clone();
        self.busy = false;
        // What finished and what is left, counted as the Review list counts
        // changes: its sentence, the status bar and the "did not finish"
        // card then say the same numbers.
        // The moves the same Apply finished before these choices count too.
        let finished = finished_changes(&mut report)
            + self
                .carried_changes(&report.completed, &report.remaining.actions)
                .len()
            + std::mem::take(&mut self.applied_before);
        let unfinished = (!report.remaining.actions.is_empty()).then(|| review_step::Unfinished {
            finished: Some(finished),
            left: super::plan_review::plan_changes(&report.remaining)
                + self
                    .carried_changes(&report.remaining.actions, &report.completed)
                    .len(),
        });
        // The pre-apply bookmark is already in the durable operation
        // context. Do not enqueue that old identity snapshot here.
        self.saved_views.relocate(&report.relocated);
        if let Some(root) = self.root.clone().filter(|_| !self.views_forgotten) {
            let _ = self.runtime.io(IoWork::SaveViews {
                root,
                views: self.saved_views.clone(),
            });
        }
        self.progress = None;
        self.applying_plan = None;
        self.apply_stop = None;
        let mut session = self.session_snapshot();
        if !self.rotation_plan {
            session.apply_report(&report, &self.media);
        } else {
            session.apply_verified_identities(&report.relocated);
        }
        self.decisions = session.decisions.clone().into();
        self.trash_steps = session.trash_steps.clone();
        self.by_hand = session.by_hand.clone();
        self.pair_choices = session.pair_choices.clone();
        self.pick_modes.subject_hand = session.pick_subject_hand.clone();
        self.pick_modes.similar_hand = session.pick_similar_hand.clone();
        self.accepted.clear();
        self.delete_review
            .restore_suggested(session.suggested.clone());
        self.pick_review
            .restore_suggested(session.pick_suggested.clone());
        self.manual_groups = session.manual_groups.clone();
        self.scene_groups = session.scene_groups.clone();
        self.rotation_review
            .complete(&report.applied_decisions(&self.media));
        self.rotation_review.relocate(&report.relocated);
        // The session's set is already remapped once; it wins.
        self.rotation_review
            .restore_staged(session.rotations_staged.clone());
        self.rotation_review
            .restore_by_hand(session.rotations_by_hand.clone());
        let remaining_rotations = self.rotation_review.clone();
        let retry_rotation = self.rotation_plan;
        self.rotation_plan = false;
        let incomplete =
            report.cancelled || !report.errors.is_empty() || !report.remaining.actions.is_empty();
        // The staged choices wait for the moves; they stay staged, not lost.
        let staged_kept = incomplete && self.review_after_moves.is_some();
        if incomplete {
            self.after_apply = None;
            self.review_after_moves = None;
        }
        let output = report.remaining.output_root.clone();
        // The listed choices follow their photos to where they moved, and
        // wait for the folder read next.
        if let Some(chain) = &mut self.review_after_moves {
            let moved: HashMap<MediaId, MediaId> = report
                .relocated
                .iter()
                .map(|(old, new, _)| (*old, *new))
                .collect();
            chain.decisions = std::mem::take(&mut chain.decisions)
                .into_iter()
                .map(|(id, d)| (moved.get(&id).copied().unwrap_or(id), d))
                .collect();
            chain.followers = std::mem::take(&mut chain.followers)
                .into_iter()
                .map(|id| moved.get(&id).copied().unwrap_or(id))
                .collect();
            chain.created = report.created_folders.clone();
            chain.root = self.root.clone().map(|root| output.clone().unwrap_or(root));
            // The second half adds to these. A photo that moved on its way
            // to the Trash is counted there, once, as the list counted it.
            let passing = moved_on_the_way_to_trash(&report.completed, |id| {
                chain.decisions.get(&id).is_some_and(|d| d.rejected)
                    || chain.followers.contains(&id)
            });
            self.applied_before = finished.saturating_sub(passing);
        }
        let retry = (!report.remaining.actions.is_empty()).then_some(report.remaining);
        // A folder the list removed or sent to the Trash that is still
        // there: the result says so, and why. While changes wait for Retry
        // there is no result, and what is left never names the folder: it
        // is kept with them, for the "did not finish" card now and for the
        // result of the Retry.
        let mut waiting = std::mem::take(&mut self.waiting);
        let kept_before = std::mem::take(&mut waiting.kept_folders);
        let mut kept_all = [kept_before.as_slice(), report.kept_folders.as_slice()].concat();
        let kept: String = super::review_step::kept_lines(&kept_all)
            .iter()
            .map(|line| format!(" · {}", line.trim_end_matches('.')))
            .collect();
        if let Some(outcome) = &mut self.review_outcome {
            outcome.kept_folders.extend(report.kept_folders);
            outcome.kept_before = kept_before;
            // With what the moves kept, when these are the choices after them.
            kept_all = outcome.kept();
        }
        let waiting = if retry.is_some() {
            review_step::Waiting {
                kept_folders: kept_all,
                staged: waiting.staged || staged_kept,
            }
        } else {
            Default::default()
        };
        // Saved below with the staged choices, to be said again when this
        // folder is opened later and the changes still wait.
        session.waiting = (!waiting.is_empty()).then(|| waiting.clone());
        let message = format!(
            "{finished} {} applied{}{kept}",
            if finished == 1 { "change" } else { "changes" },
            if staged_kept {
                " · unfinished changes kept for Retry · Trash marks, ratings and rotations are still staged"
            } else if incomplete {
                " · unfinished changes kept for Retry"
            } else {
                ""
            }
        );
        let _ = self.runtime.image(ImageWork::Invalidate);
        if let Some(root) = self.root.clone() {
            // Save before the epoch changes. These explicit-root jobs
            // survive navigation and execute before the following scan.
            if let Err(error) = self.runtime.io(IoWork::Save {
                root: root.clone(),
                session: session.clone(),
            }) {
                self.error = Some(error);
                self.retry_plan = retry;
                self.unfinished.set(unfinished);
                self.waiting = waiting;
                self.review_after_moves = None;
                self.review_outcome = None;
                return ControlFlow::Break(());
            }
            if let Some(output) = output.as_ref().filter(|output| **output != root)
                && let Err(error) = self.runtime.io(IoWork::MergeSession {
                    root: output.clone(),
                    session,
                })
            {
                self.error = Some(error);
                self.retry_plan = retry;
                self.unfinished.set(unfinished);
                self.waiting = waiting;
                self.review_after_moves = None;
                self.review_outcome = None;
                return ControlFlow::Break(());
            }
            self.scan_folder(if incomplete {
                root
            } else {
                output.unwrap_or(root)
            });
            self.rotation_reload = Some(remaining_rotations);
        }
        self.retry_plan = retry;
        // After the folder is read again above, which forgets the old plan.
        self.unfinished.set(unfinished);
        self.waiting = waiting;
        self.recovery_ticket = recovery_ticket;
        if self.retry_plan.is_some() {
            self.rotation_plan = retry_rotation;
        }
        self.set_status(message);
        if !report.errors.is_empty() {
            self.error = Some(report.errors.join("\n"));
        }
        ControlFlow::Continue(())
    }

    pub(super) fn on_error(&mut self, e: String) {
        self.applied_before = 0;
        self.drop_unchecked_list();
        self.plan_stop = None;
        self.close_after_planning = false;
        self.abandon_review_apply();
        self.review_preview = false;
        self.apply_stop = None;
        self.group_task = None;
        self.resume_suspended = self.pending_bookmark.is_some();
        if let Some(plan) = self.applying_plan.take() {
            self.retry_plan = Some(plan);
            self.taken_back.set(None);
            // Counted here, once: the bar and the step tabs read the number
            // on every frame, from whichever step is open.
            self.unfinished.set(None);
            self.unfinished();
        }
        self.runtime.cancel_analysis();
        self.analysis_run = None;
        // A worker panic is explained by the crash notice when the hook is
        // installed; show the plain message only if there is no report.
        if e != crate::core::jobs::WORKER_STOPPED
            || crate::core::crash::background_panic().is_none()
        {
            self.error = Some(e);
        }
        self.after_apply = None;
        if self.retry_plan.is_none() {
            self.rotation_plan = false;
        }
        self.drop_rotation_run();
        self.delete_run = None;
        self.pick_run = None;
        if let Some((_, mode)) = self.organize_run {
            self.set_organize_status(
                mode,
                format!(
                    "Grouping by {} failed · choose it again to retry",
                    mode.title().to_lowercase()
                ),
            );
        }
        self.halt_organize_run();
        self.organize_preview_requested = false;
        self.busy = false;
        self.scanning = false;
        self.progress = None;
    }

    fn on_checkpointed(&mut self, result: Result<(), String>) {
        if self.close_save_pending {
            self.close_save_pending = false;
            self.busy = false;
            match result {
                Ok(()) => {
                    self.dirty = None;
                    self.close_checkpointed = true;
                    self.close_authorized = true;
                }
                Err(error) => {
                    self.error = Some(error);
                    self.set_status("Save failed · your unfinished plan is still available".into());
                }
            }
        }
    }
}

/// How many changes a run finished, counted as the Review list counts
/// changes (see `plan_review::plan_changes`). Not finished: a folder that
/// was to go to the Trash and is still there, whether the Trash refused it
/// or it now holds something else, and a photo that is only partly done:
/// its RAW or JPEG went while the other was refused, or its stars are in the
/// XMP file but not inside it yet. It is counted with what is left.
fn finished_changes(report: &mut crate::core::operations::Report) -> usize {
    use crate::core::operations::Action;
    let done = Plan {
        actions: std::mem::take(&mut report.completed),
        ..Default::default()
    };
    let count = super::plan_review::plan_changes(&done);
    report.completed = done.actions;
    let edited = |actions: &[Action]| -> HashSet<MediaId> {
        (actions.iter())
            .filter(|a| matches!(a, Action::Metadata { .. }))
            .flat_map(Action::sources)
            .map(MediaId::for_path)
            .collect()
    };
    let partly = edited(&report.completed)
        .intersection(&edited(&report.remaining.actions))
        .count();
    count
        .saturating_sub(partly)
        .saturating_sub(report.kept_folders.iter().filter(|k| k.for_trash).count())
        .saturating_sub(report.split_trash_groups)
}

/// How many photos among `completed` moves were only passing through: every
/// photo or video of the group is `gone`, marked for the Trash or listed as
/// going there with one that is. A RAW and JPEG that move together are one
/// photo, as the Review list counts them, and a group that keeps its RAW
/// while the JPEG goes still counts as moved.
fn moved_on_the_way_to_trash(
    completed: &[crate::core::operations::Action],
    gone: impl Fn(MediaId) -> bool,
) -> usize {
    use crate::core::operations::Action;
    let passes = |destinations: &mut dyn Iterator<Item = &PathBuf>| {
        let mut media = destinations
            .filter(|to| MediaKind::from_path(to).is_some())
            .peekable();
        media.peek().is_some() && media.all(|to| gone(MediaId::for_path(to)))
    };
    completed
        .iter()
        .filter(|action| match action {
            Action::Move { files } | Action::FinishMove { files } => {
                passes(&mut files.iter().map(|(_, to)| to))
            }
            Action::RenameFile { to, .. } => passes(&mut std::iter::once(to)),
            _ => false,
        })
        .count()
}

#[cfg(test)]
mod tests {
    use super::*;
    /// What a run finished is counted as the Review list counts changes,
    /// and only what is done: not a folder that is still there, and not
    /// the half of a photo that went while its other file was refused.
    #[test]
    fn finished_changes_leave_out_kept_folders_and_half_trashed_photos() {
        use crate::core::operations::{Action, Kept, KeptFolder, Report, Source};
        let at = |name: &str| PathBuf::from("/library/Trip").join(name);
        let source = |name: &str| Source {
            path: at(name),
            fingerprint: Default::default(),
        };
        let trash = |names: &[&str]| Action::Trash {
            files: names.iter().map(|name| source(name)).collect(),
        };
        let moved = |names: &[&str]| Action::Move {
            files: names
                .iter()
                .map(|name| (source(name), PathBuf::from("/library/Sorted").join(name)))
                .collect(),
        };
        let folder = PathBuf::from("/library/Old");
        let mut report = Report {
            completed: vec![
                moved(&["a.jpg"]),
                trash(&["b.jpg"]),
                // The JPEG went; the Trash refused the RAW of the same group.
                trash(&["c.jpg"]),
                // A group of its own that went: the video of the same name is
                // another group, which the Trash refused.
                trash(&["d.HEIC"]),
                // Recorded as over: the Trash refused it, so it is still there.
                Action::RemoveEmptyDirectory {
                    path: folder.clone(),
                    root: PathBuf::from("/library"),
                    after: Vec::new(),
                    leftovers: vec![".DS_Store".into()],
                },
            ],
            // A folder that was only to be removed and now holds a file is
            // kept too, and was never one of the changes counted.
            kept_folders: vec![
                KeptFolder {
                    path: folder,
                    for_trash: true,
                    why: Kept::TrashRefused,
                },
                KeptFolder {
                    path: PathBuf::from("/library/Empty"),
                    for_trash: false,
                    why: Kept::Holds(Some("new.txt".into())),
                },
            ],
            split_trash_groups: 1,
            ..Default::default()
        };
        report.remaining.actions = vec![trash(&["c.CR2", "c.CR2.xmp"]), trash(&["d.MOV"])];
        // One photo moved and two went to the Trash.
        assert_eq!(finished_changes(&mut report), 3);
        assert_eq!(report.completed.len(), 5, "the report is left as it was");
        // The photo still half there and the video are what is left.
        assert_eq!(
            super::super::plan_review::plan_changes(&report.remaining),
            2
        );
        // Of the photos that moved, those only on their way to the Trash
        // are counted there. A RAW and JPEG that both go are one photo; a
        // group whose RAW is kept still moved.
        let completed = [
            moved(&["a.jpg"]),
            moved(&["e.jpg", "e.CR2", "e.xmp"]),
            moved(&["f.jpg", "f.CR2"]),
        ];
        let going = ["e.jpg", "e.CR2", "f.jpg"]
            .map(|name| MediaId::for_path(&PathBuf::from("/library/Sorted").join(name)));
        assert_eq!(
            moved_on_the_way_to_trash(&completed, |id| going.contains(&id)),
            1
        );
    }
    #[test]
    fn a_decoded_thumbnail_requeries_cull_only_when_its_metadata_changes_the_view() {
        let (_temp, mut app) = super::super::compact_cull_tests::fixture();
        let ctx = egui::Context::default();
        let id = app.media[1].id;
        let asset = |metadata: Metadata| Event::Asset {
            id,
            preview: false,
            pixels: Arc::new(egui::ColorImage::filled([1, 1], Color32::BLACK)),
            decoder_warning: None,
            metadata,
            stats: Stats::default(),
        };
        let known = app.metadata[&id].clone();
        app.filter_dirty = false;
        let _ = app.handle_event(&ctx, asset(known.clone()));
        assert!(
            !app.filter_dirty && !app.browse_refresh.pending(),
            "the same metadata re-ran the query"
        );
        let rated = Metadata { rating: 1, ..known };
        let _ = app.handle_event(&ctx, asset(rated));
        // Owed to the view, without replacing a query the user is waiting for.
        assert!(app.browse_refresh.pending() && !app.filter_dirty);
        assert_eq!(app.metadata[&id].rating, 1);
        app.runtime.shutdown();
    }
    #[test]
    fn a_new_score_moves_its_cull_groups_best_photo() {
        let (_temp, mut app) = super::super::compact_cull_tests::fixture();
        let ids: Vec<_> = app.media.iter().take(3).map(|m| m.id).collect();
        app.cull_groups = Arc::new(ids.iter().map(|id| (*id, 1)).collect());
        for (id, score) in ids.iter().zip([0.9, 0.5, 0.2]) {
            app.analysis.insert(
                *id,
                Analysis {
                    score,
                    ..Default::default()
                },
            );
        }
        app.group_best = HashMap::from([(1, (ids[0], 3))]);
        app.analysis_run = Some(7);
        let scored = |app: &mut PhotoSortApp, id: MediaId, score: f64| {
            let (sender, receiver) = std::sync::mpsc::sync_channel(1);
            let original = std::mem::replace(&mut app.runtime.events, receiver);
            sender
                .send(crate::core::jobs::Envelope {
                    epoch: app.runtime.epoch(),
                    event: Event::Analyzed {
                        run: 7,
                        id,
                        analysis: Analysis {
                            score,
                            ..Default::default()
                        },
                        embedding: None,
                        group: 0,
                        duplicate: None,
                        metadata: app.metadata[&id].clone(),
                    },
                })
                .unwrap();
            app.poll(&egui::Context::default());
            app.runtime.events = original;
        };
        // A re-analysis scores the second photo above the first...
        scored(&mut app, ids[1], 0.95);
        assert_eq!(app.group_best[&1], (ids[1], 3));
        // ...and the first again once that score drops.
        scored(&mut app, ids[1], 0.1);
        assert_eq!(app.group_best[&1], (ids[0], 3));
        app.runtime.shutdown();
    }
    #[test]
    fn choices_in_easy_delete_never_rescan_its_grid() {
        let (_temp, mut app) = super::super::compact_cull_tests::fixture();
        let id = app.media[1].id;
        for (step, rescans) in [(Step::EasyDelete, false), (Step::Cull, true)] {
            app.step = step;
            app.filter_dirty = false;
            app.decisions.entry(id).or_default().rejected ^= true;
            app.changed_items([id]);
            assert_eq!(app.filter_dirty, rescans, "{step:?}");
            app.filter_dirty = false;
            app.changed();
            assert_eq!(app.filter_dirty, rescans, "{step:?}");
        }
        app.runtime.shutdown();
    }
}
