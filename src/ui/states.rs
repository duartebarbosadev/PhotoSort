//! Full-panel states: work in progress, and empty views with the obvious
//! next action, so no step ever ends on a bare sentence.
use super::*;
use crate::core::delete_review::Category;
use egui_phosphor::regular as icon;

impl PhotoSortApp {
    /// Keeps the start time of the current progress run for elapsed/estimate.
    pub(super) fn track_progress_clock(&mut self) {
        match (self.progress, self.progress_started) {
            (Some(_), None) => {
                self.progress_started = Some(Instant::now());
                self.progress_prep = Default::default();
            }
            (None, Some(_)) => self.progress_started = None,
            _ => {}
        }
        match (self.preparing_model().is_some(), self.progress_prep.1) {
            (true, None) => self.progress_prep.1 = Some(Instant::now()),
            (false, Some(since)) => {
                self.progress_prep.0 += since.elapsed();
                self.progress_prep.1 = None;
            }
            _ => {}
        }
    }

    /// "1:05 elapsed · about 2 min left", once there is enough to estimate.
    /// Model preparation is not photo work: it is left out of the estimate,
    /// and no estimate shows while a model prepares.
    pub(super) fn progress_timing(&self) -> Option<String> {
        let (done, total) = self.progress?;
        let elapsed = self.progress_started?.elapsed();
        let working = elapsed.saturating_sub(self.progress_prep.0);
        let mut text = format!("{} elapsed", clock(elapsed));
        if self.progress_prep.1.is_none()
            && done >= 3
            && done < total
            && working >= Duration::from_secs(3)
        {
            let left = working.mul_f64((total - done) as f64 / done as f64);
            text.push_str(&format!(" · about {} left", rough(left)));
        }
        Some(text)
    }

    /// A model the running analysis is still preparing (Core ML compiles a
    /// model the first time it is used).
    pub(super) fn preparing_model(&self) -> Option<crate::core::processing::ModelStatus> {
        if self.analysis_run.is_none() && self.rotation_run.is_none() {
            return None;
        }
        self.runtime
            .processing
            .status()
            .into_iter()
            .find(|s| s.preparing)
    }

    /// What preparing the current model is doing, for the card and status bar.
    pub(super) fn prep_note(&self) -> Option<PrepNote> {
        let status = self.preparing_model()?;
        let ready = self
            .runtime
            .processing
            .status()
            .iter()
            .filter(|s| !s.preparing && !s.detail.starts_with("Initialization stopped"))
            .count();
        Some(prep_note(
            &status,
            ready,
            self.runtime.processing.snapshot_run().backend,
            Instant::now(),
        ))
    }

    /// What the running analysis is for, in the words of the step that
    /// started it: a title and one sentence.
    pub(super) fn analysis_owner(&self) -> Option<(&'static str, &'static str)> {
        let run = self.analysis_run?;
        Some(match self.organize_run {
            Some((owner, mode)) if owner == run => (
                organize_activity(mode),
                "Previews stay available. Folders appear when grouping finishes.",
            ),
            _ if self.rotation_run == Some(run) => ("Checking orientation", ""),
            _ if self.delete_run == Some(run) => ("Looking for photos to clean up", ""),
            _ if self.pick_run == Some(run) => ("Finding similar photos", ""),
            _ if self.cull_group_run == Some(run) => (
                "Analyzing the library",
                "Finding similar photos and subjects. You can keep culling meanwhile.",
            ),
            _ => ("Analyzing photos", "Previews stay available."),
        })
    }

    /// What a running analysis is doing between counts: some passes end
    /// with a step that has no count of its own.
    pub(super) fn analysis_phase(&self) -> Option<&'static str> {
        let run = self.analysis_run?;
        if self.progress.is_some() {
            return None;
        }
        Some(if self.organize_run == Some((run, GroupMode::Faces)) {
            "Grouping the faces found into people…"
        } else {
            "Comparing the analyzed photos…"
        })
    }

    /// Where the running analysis's models run, resolved per model: "Running
    /// on NVIDIA CUDA", or on the CPU when no accelerator could start.
    pub(super) fn running_on(&self) -> Option<String> {
        if self.analysis_run.is_none() && self.rotation_run.is_none() {
            return None;
        }
        Some(self.runtime.processing.placement()?.label())
    }

    /// The step whose run the running analysis is, the one that shows it
    /// on screen. Elsewhere, and for a run no step owns, the footer does.
    pub(super) fn analysis_step(&self) -> Option<Step> {
        let run = self.analysis_run?;
        match self.organize_run {
            Some((owner, _)) if owner == run => Some(Step::Organize),
            _ if self.rotation_run == Some(run) => Some(Step::Rotation),
            _ if self.delete_run == Some(run) => Some(Step::EasyDelete),
            _ if self.pick_run == Some(run) => Some(Step::PickBest),
            _ if self.cull_group_run == Some(run) => Some(Step::Cull),
            _ => None,
        }
    }

    /// Whether this step shows the running analysis itself, as a card in
    /// its panel or a banner above its content; then the footer does not.
    pub(super) fn analysis_here(&self) -> bool {
        self.analysis_step() == Some(self.step)
    }

    /// The progress card's contents for the running analysis.
    fn activity(&self, ctx: &egui::Context, title: &str, detail: &str) -> Activity {
        // Nothing spins while the count stands still (a model being
        // prepared): the clocks still tick once a second.
        ctx.request_repaint_after(Duration::from_secs(1));
        Activity {
            title: title.to_owned(),
            detail: detail.to_owned(),
            count: self.progress,
            timing: self.progress_timing(),
            phase: self.analysis_phase(),
            preparing: self.prep_note(),
            running_on: self.running_on(),
        }
    }

    /// Work this step waits for, filling the panel so it is not blank. On
    /// the step that runs the analysis, it also has its progress and Cancel;
    /// elsewhere those are in the footer.
    pub(super) fn working_state(&mut self, ui: &mut egui::Ui, title: &str, detail: &str) {
        let glyph = self.step.icon();
        if !self.analysis_here() {
            return state_card(ui, glyph, title, detail, |_| {});
        }
        let activity = self.activity(ui.ctx(), title, detail);
        if progress_state(ui, glyph, &activity) {
            self.cancel_analysis();
        }
    }

    /// The running analysis above content that stays usable, on the step
    /// that runs it.
    pub(super) fn analysis_banner(&mut self, ui: &mut egui::Ui) {
        if !self.analysis_here() {
            return;
        }
        let Some((title, detail)) = self.analysis_owner() else {
            return;
        };
        let activity = self.activity(ui.ctx(), title, detail);
        if progress_banner(ui, &activity) {
            self.cancel_analysis();
        }
        ui.add_space(S2);
    }

    /// The folder has no photos, or this step's view is empty.
    pub(super) fn empty_state(&mut self, ui: &mut egui::Ui) {
        // Organize's search sits on its board, so the board stays when the
        // search or filter hides every photo; it says so itself.
        if self.step == Step::Organize && !self.media.is_empty() {
            return self.library(ui);
        }
        // Easy Delete and Pick Best say "nothing found" only once their own
        // analysis has run. Entered while another step's is running, they
        // wait for it and start theirs when it ends.
        let unanalysed = !self.media.is_empty() && self.step_unanalysed();
        if unanalysed && self.analysis_run.is_some() {
            return self.working_state(
                ui,
                "Waiting for the current analysis to finish",
                if self.step == Step::PickBest {
                    "Pick Best looks for similar photos as soon as it is done."
                } else {
                    "Easy Delete looks for photos to clean up as soon as it is done."
                },
            );
        }
        let next = self.preferences.neighbor(self.step, true);
        let can_analyze = self.can_start_analysis();
        // While the analysis waits for a model download, its button says so
        // and shows the download.
        let models = self.runtime.model_assets.state();
        let waiting = self.analysis_waits_for_models() && models.running;
        let analyze_label = |label: &str| {
            if waiting {
                match model_setup::download_percent(&models) {
                    Some(percent) => format!("Waiting for model download · {percent}%"),
                    None => "Waiting for model download".to_owned(),
                }
            } else {
                label.to_owned()
            }
        };
        // After an analysis that found nothing, the same button runs it
        // again, with the top bar's icon for that.
        let analyze_text = if self.step_analyzed() {
            format!("{}  Analyze again", icon::ARROWS_CLOCKWISE)
        } else {
            "Analyze library".to_owned()
        };
        let waiting_note = "Starts when the AI model download finishes.";
        let mut action = None;
        if self.media.is_empty() {
            state_card(
                ui,
                icon::IMAGES,
                "No photos in this folder",
                "PhotoSort found no photos or videos it can open here, including in subfolders.",
                |ui| {
                    if ui.add(primary("Open another folder")).clicked() {
                        action = Some(Empty::OpenFolder);
                    }
                },
            );
        } else if self.step == Step::Rotation {
            let detected = self.rotation_detected();
            state_card(
                ui,
                icon::ARROW_CLOCKWISE,
                if detected {
                    "Every photo looks upright"
                } else {
                    "Find sideways photos"
                },
                // Detection starts on request, so its button says why it
                // cannot be pressed yet.
                if !detected && self.analysis_run.is_some() {
                    "Available when the current analysis finishes."
                } else if !detected && waiting {
                    waiting_note
                } else {
                    ""
                },
                |ui| {
                    if !detected
                        && ui
                            .add_enabled(
                                can_analyze || waiting,
                                primary(analyze_label("Detect rotations")),
                            )
                            .clicked()
                    {
                        action = Some(Empty::Analyze);
                    }
                    if self.rotation_queue_only && ui.button("Show all photos").clicked() {
                        action = Some(Empty::ShowAllRotations);
                    }
                    next_button(ui, next, &mut action);
                },
            );
        } else if self.step == Step::PickBest {
            // Once analyzed, the other mode and the people filter stay at
            // hand: an empty view is only this mode's, or this filter's.
            let (title, note) = if unanalysed {
                ("Find similar photos".to_owned(), String::new())
            } else {
                self.pick_modes_bar(ui, false);
                self.pick_empty_text()
            };
            let note = if waiting { waiting_note } else { note.as_str() };
            // Every group hidden by the filters: the way back is the
            // filters, not another analysis.
            let filtered = !unanalysed && self.pick_filter_hides_all();
            let mut show_all = false;
            state_card(ui, icon::STACK, &title, note, |ui| {
                if filtered {
                    show_all = ui.add(primary("Show all groups")).clicked();
                } else if ui
                    .add_enabled(
                        can_analyze || waiting,
                        primary(analyze_label(&analyze_text)),
                    )
                    .clicked()
                {
                    action = Some(Empty::Analyze);
                }
                next_button(ui, next, &mut action);
            });
            if show_all {
                self.clear_pick_filters();
            }
        } else if self.step == Step::EasyDelete {
            let hidden = !self.delete_review.entries().is_empty();
            state_card(
                ui,
                icon::BROOM,
                if hidden {
                    "No suggestions match"
                } else if unanalysed {
                    "Find photos to clean up"
                } else {
                    "Nothing to clean up"
                },
                if hidden {
                    "The search or the selected group hides every suggestion."
                } else if waiting {
                    waiting_note
                } else {
                    ""
                },
                |ui| {
                    if hidden {
                        if ui.add(primary("Show all suggestions")).clicked() {
                            action = Some(Empty::ShowAllCategories);
                        }
                    } else if ui
                        .add_enabled(
                            can_analyze || waiting,
                            primary(analyze_label(&analyze_text)),
                        )
                        .clicked()
                    {
                        action = Some(Empty::Analyze);
                    }
                    next_button(ui, next, &mut action);
                },
            );
        } else {
            state_card(
                ui,
                icon::MAGNIFYING_GLASS,
                "No photos match",
                "The search and filters hide every photo in this folder.",
                |ui| {
                    if ui.add(primary("Clear search and filters")).clicked() {
                        action = Some(Empty::ClearFilters);
                    }
                },
            );
        }
        match action {
            Some(Empty::OpenFolder) => self.select_folder(ui.ctx()),
            Some(Empty::Analyze) => self.request_analysis(),
            Some(Empty::ShowAllRotations) => {
                self.rotation_queue_only = false;
                self.filter_dirty = true;
            }
            Some(Empty::ShowAllCategories) => {
                self.delete_categories = Category::ALL.into_iter().collect();
                self.query.clear();
                self.filter_dirty = true;
            }
            Some(Empty::ClearFilters) => self.clear_browse_filters(),
            Some(Empty::Continue(step)) => self.switch_step(step),
            None => {}
        }
    }
}

enum Empty {
    OpenFolder,
    Analyze,
    ShowAllRotations,
    ShowAllCategories,
    ClearFilters,
    Continue(Step),
}

fn next_button(ui: &mut egui::Ui, next: Option<Step>, action: &mut Option<Empty>) {
    if let Some(step) = next
        && ui
            .add(egui::Button::new(format!("Continue to {}", step.title())).frame(false))
            .clicked()
    {
        *action = Some(Empty::Continue(step));
    }
}

/// Centred column used by every full-panel state.
pub(super) fn state_frame(ui: &mut egui::Ui, body: impl FnOnce(&mut egui::Ui)) {
    let top = (ui.available_height() * 0.22).max(S4);
    ui.vertical_centered(|ui| {
        ui.add_space(top);
        ui.set_max_width(440.0);
        body(ui);
    });
}

pub(super) fn state_card(
    ui: &mut egui::Ui,
    glyph: &str,
    title: &str,
    body: &str,
    actions: impl FnOnce(&mut egui::Ui),
) {
    state_frame(ui, |ui| {
        ui.label(RichText::new(glyph).size(40.0).color(colors().faint));
        ui.add_space(S3);
        ui.label(RichText::new(title).font(semibold(18.0)));
        if !body.is_empty() {
            ui.add_space(S1);
            ui.add(egui::Label::new(RichText::new(body).color(colors().muted)).wrap());
        }
        ui.add_space(S4);
        ui.spacing_mut().item_spacing.y = S2;
        actions(ui);
    });
}

/// What a progress card shows; built by [`PhotoSortApp::activity`].
struct Activity {
    title: String,
    detail: String,
    /// Photos done and in all.
    count: Option<(usize, usize)>,
    /// "0:40 elapsed · about 12 min left".
    timing: Option<String>,
    /// What a pass without a count is doing.
    phase: Option<&'static str>,
    /// The model being prepared and its current step.
    preparing: Option<PrepNote>,
    /// Where the ready models run: "Running on Apple Core ML".
    running_on: Option<String>,
}

impl Activity {
    /// "27 of 502 photos".
    fn count_line(&self) -> Option<String> {
        let (done, total) = self.count?;
        Some(format!(
            "{done} of {total} {}",
            if total == 1 { "photo" } else { "photos" }
        ))
    }
}

/// A progress bar whose empty track shows against any surface.
pub(super) fn progress_track(ui: &mut egui::Ui, fraction: f32, size: egui::Vec2) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(size, egui::Sense::hover());
    let radius = size.y / 2.0;
    let painter = ui.painter();
    painter.rect_filled(rect, radius, colors().selected);
    let fraction = fraction.clamp(0.0, 1.0);
    if fraction > 0.0 {
        let mut fill = rect;
        fill.set_width((rect.width() * fraction).max(size.y));
        painter.rect_filled(fill, radius, ACCENT_FILL);
    }
    response
}

/// The model being prepared: its headline, its current step, and what can
/// be done when it is slow, with the rest on hover.
fn preparing_lines(ui: &mut egui::Ui, note: &PrepNote) {
    let details = note.details();
    ui.add(
        egui::Label::new(
            RichText::new(format!("{}  {}", icon::GEAR, note.headline))
                .small()
                .color(colors().accent),
        )
        .wrap(),
    )
    .on_hover_text(details);
    if let Some(step) = &note.step {
        ui.add(
            egui::Label::new(RichText::new(step).small().color(if note.slow {
                colors().warn
            } else {
                colors().muted
            }))
            .wrap(),
        );
    }
    if let Some(advice) = note.advice {
        ui.add(egui::Label::new(RichText::new(advice).small().color(colors().muted)).wrap());
    }
}

/// The running analysis in the empty panel of the step that runs it, in
/// the empty states' own words: the step's glyph and title, the bar with
/// one line under it, and Cancel. The model being prepared says its step;
/// the elapsed time and where it runs are on hover. Returns whether
/// Cancel was pressed.
fn progress_state(ui: &mut egui::Ui, glyph: &str, activity: &Activity) -> bool {
    let mut cancel = false;
    state_frame(ui, |ui| {
        ui.label(RichText::new(glyph).size(40.0).color(colors().faint));
        ui.add_space(S3);
        ui.label(RichText::new(&activity.title).font(semibold(18.0)));
        if !activity.detail.is_empty() {
            ui.add_space(S1);
            ui.add(egui::Label::new(RichText::new(&activity.detail).color(colors().muted)).wrap());
        }
        ui.add_space(S4);
        let hover = activity
            .timing
            .iter()
            .chain(&activity.running_on)
            .map(String::as_str)
            .collect::<Vec<_>>()
            .join("\n");
        let line = if let Some((done, total)) = activity.count {
            let width = ui.available_width().min(320.0);
            progress_track(
                ui,
                done as f32 / total.max(1) as f32,
                egui::vec2(width, 6.0),
            );
            ui.add_space(S2);
            let left = activity
                .timing
                .as_deref()
                .and_then(|timing| timing.split(" · ").find(|part| part.ends_with("left")));
            activity.count_line().map(|count| match left {
                Some(left) => format!("{count} · {left}"),
                None => count,
            })
        } else {
            activity.phase.map(str::to_owned)
        };
        if let Some(line) = line {
            let label = ui.label(RichText::new(line).color(colors().muted));
            if !hover.is_empty() {
                label.on_hover_text(&hover);
            }
        }
        if let Some(note) = &activity.preparing {
            ui.add_space(S1);
            let line = match &note.step {
                Some(step) => format!("{} · {step}", note.headline),
                None => note.headline.clone(),
            };
            ui.add(
                egui::Label::new(RichText::new(line).small().color(if note.slow {
                    colors().warn
                } else {
                    colors().faint
                }))
                .wrap(),
            )
            .on_hover_text(note.details());
        }
        ui.add_space(S4);
        cancel = ui
            .button("Cancel")
            .on_hover_text("Cancel analysis · completed results are kept")
            .clicked();
    });
    cancel
}

/// The same progress as a banner above content that stays usable: what
/// runs and Cancel, the bar, then the count and time. Where it runs is on
/// hover. Returns whether Cancel was pressed.
fn progress_banner(ui: &mut egui::Ui, activity: &Activity) -> bool {
    let mut cancel = false;
    let hover = std::iter::once(activity.detail.as_str())
        .chain(activity.running_on.as_deref())
        .filter(|line| !line.is_empty())
        .collect::<Vec<_>>()
        .join("\n");
    egui::Frame::new()
        .fill(colors().elevated)
        .stroke(Stroke::new(1.0, colors().line))
        .corner_radius(R_SURFACE)
        .inner_margin(egui::Margin::symmetric(S4 as i8, S3 as i8))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing.y = S2;
            ui.horizontal(|ui| {
                ui.set_height(24.0);
                // The button first, so a long title truncates instead of
                // running under it.
                ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                    cancel = icon_text_button(ui, true, false, icon::X_CIRCLE, "Cancel")
                        .on_hover_text("Cancel analysis · completed results are kept")
                        .clicked();
                    if let Some(timing) = &activity.timing {
                        ui.label(RichText::new(timing).small().color(colors().faint));
                    }
                    ui.with_layout(egui::Layout::left_to_right(Align::Center), |ui| {
                        let title = ui.add(
                            egui::Label::new(RichText::new(&activity.title).font(semibold(14.0)))
                                .truncate(),
                        );
                        if !hover.is_empty() {
                            title.on_hover_text(&hover);
                        }
                        if let Some(line) = activity.count_line() {
                            ui.label(RichText::new(line).small().color(colors().muted));
                        }
                    });
                });
            });
            if let Some((done, total)) = activity.count {
                let width = ui.available_width();
                progress_track(
                    ui,
                    done as f32 / total.max(1) as f32,
                    egui::vec2(width, 6.0),
                );
            } else if let Some(phase) = activity.phase {
                ui.horizontal(|ui| {
                    ui.add(egui::Spinner::new().size(12.0).color(colors().accent));
                    ui.label(RichText::new(phase).small().color(colors().muted));
                });
            }
            if let Some(note) = &activity.preparing {
                preparing_lines(ui, note);
            }
        });
    cancel
}

/// What an Organize grouping is doing, as its title.
pub(super) fn organize_activity(mode: GroupMode) -> &'static str {
    match mode {
        GroupMode::Faces => "Finding faces",
        GroupMode::Mixed => "Grouping by date and similarity",
        _ => "Grouping by visual similarity",
    }
}

/// A card above content saying why something has not happened yet, with
/// the action that starts it. Returns whether the action was pressed.
pub(super) fn notice_card(
    ui: &mut egui::Ui,
    glyph: &str,
    title: &str,
    body: &str,
    action: Option<(&str, bool)>,
) -> bool {
    let mut clicked = false;
    egui::Frame::new()
        .fill(colors().elevated)
        .corner_radius(R_SURFACE)
        .inner_margin(S3)
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing.y = S1;
            ui.horizontal(|ui| {
                ui.set_height(26.0);
                ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                    if let Some((label, enabled)) = action {
                        clicked = ui.add_enabled(enabled, egui::Button::new(label)).clicked();
                    }
                    ui.with_layout(egui::Layout::left_to_right(Align::Center), |ui| {
                        ui.label(RichText::new(glyph).size(16.0).color(colors().muted));
                        ui.add(
                            egui::Label::new(RichText::new(title).font(semibold(14.0))).truncate(),
                        );
                    });
                });
            });
            ui.add(egui::Label::new(RichText::new(body).small().color(colors().muted)).wrap());
        });
    clicked
}

/// What the progress card or status bar says about one model being prepared.
#[derive(Debug)]
pub(super) struct PrepNote {
    /// "Preparing the aesthetic scoring model".
    pub headline: String,
    /// "2 other models ready", on hover.
    pub ready: Option<String>,
    /// "Optimizing for this computer · 1:12 · about 40 s left".
    pub step: Option<String>,
    /// Past the usual time for this step.
    pub slow: bool,
    /// What the user can do once the step is slow.
    pub advice: Option<&'static str>,
    /// The model's file name and where it runs.
    pub hover: String,
}

impl PrepNote {
    /// What shows on hover: the other models ready, what
    /// can be done about a slow step, and the model file and where it runs.
    pub(super) fn details(&self) -> String {
        self.ready
            .iter()
            .map(String::as_str)
            .chain(self.advice)
            .chain(std::iter::once(self.hover.as_str()))
            .collect::<Vec<_>>()
            .join("\n")
    }
}

/// The model in the words the models dialog uses.
fn model_name(kind: &str) -> &str {
    match kind {
        "dinov2" => "similarity",
        "dinov2_landscape" | "dinov2_portrait" => "same subject",
        "person_reid" => "person matching",
        "aesthetic" => "aesthetic scoring",
        "face_detector" => "face detection",
        "face_landmarks" => "face landmarks",
        "face_blendshapes" => "eye openness",
        "sface" => "person recognition",
        "orientation" => "orientation",
        other => other,
    }
}

pub(super) fn prep_note(
    status: &crate::core::processing::ModelStatus,
    ready: usize,
    requested: crate::core::processing::Backend,
    now: Instant,
) -> PrepNote {
    use crate::core::processing::{Backend, PrepStep};
    let headline = format!("Preparing the {} model", model_name(status.model));
    let ready = (ready > 0).then(|| {
        format!(
            "{ready} other {} ready",
            if ready == 1 { "model" } else { "models" }
        )
    });
    let hover = format!("{} · {}", status.model, status.backend.label());
    let Some(prep) = status.prep else {
        return PrepNote {
            headline,
            ready,
            step: Some("Starting…".into()),
            slow: false,
            advice: None,
            hover,
        };
    };
    let elapsed = prep.elapsed(now);
    let label = if prep.step == PrepStep::Loading && requested != Backend::Cpu {
        "Accelerator unavailable, loading on the CPU instead"
    } else {
        prep.step.label()
    };
    let mut step = format!("{label} · {}", clock(elapsed));
    let (slow, stalled) = (prep.slow(now), prep.stalled(now));
    if stalled {
        step.push_str(" · this may be stuck");
    } else if slow && prep.usual.is_some() {
        step.push_str(" · taking longer than usual");
    } else if slow {
        step.push_str(" · taking longer than expected");
    } else if let Some(usual) = prep.usual.filter(|u| *u >= Duration::from_secs(5)) {
        if usual > elapsed {
            step.push_str(&format!(" · about {} left", rough(usual - elapsed)));
        } else {
            step.push_str(" · almost done");
        }
    }
    // Native compilation is one call that cannot be interrupted; hashing can.
    let native = matches!(
        prep.step,
        PrepStep::Compiling | PrepStep::Reusing | PrepStep::Loading
    );
    let advice = match (slow, stalled, native) {
        (_, true, true) if status.backend != Backend::Cpu => Some(
            "Closing waits for this step. If it never ends, force quit and choose CPU in Settings › Performance › Run AI on.",
        ),
        (_, true, true) => {
            Some("Closing waits for this step. If it never ends, force quit PhotoSort.")
        }
        (true, _, true) if status.backend != Backend::Cpu => Some(
            "This step can't be interrupted; Cancel takes effect when it ends. CPU in Settings › Performance › Run AI on skips it.",
        ),
        (true, _, true) => {
            Some("This step can't be interrupted; Cancel takes effect when it ends.")
        }
        (true, _, false) => {
            Some("Large models check slowly on a busy disk. Cancel stops right away.")
        }
        _ => None,
    };
    PrepNote {
        headline,
        ready,
        step: Some(step),
        slow,
        advice,
        hover,
    }
}

fn clock(duration: Duration) -> String {
    let seconds = duration.as_secs();
    format!("{}:{:02}", seconds / 60, seconds % 60)
}

fn rough(duration: Duration) -> String {
    let seconds = duration.as_secs();
    if seconds < 60 {
        format!("{} s", seconds.max(5).div_ceil(5) * 5)
    } else {
        format!("{} min", seconds.div_ceil(60))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn timing_reads_as_elapsed_clock_and_rounded_estimate() {
        assert_eq!(clock(Duration::from_secs(65)), "1:05");
        assert_eq!(rough(Duration::from_secs(3)), "5 s");
        assert_eq!(rough(Duration::from_secs(42)), "45 s");
        assert_eq!(rough(Duration::from_secs(61)), "2 min");
    }

    #[test]
    fn model_preparation_estimates_then_says_slow_then_possibly_stuck() {
        use crate::core::processing::{Backend, ModelStatus, Prep, PrepStep};
        let start = Instant::now();
        let status = |usual| ModelStatus {
            model: "aesthetic",
            backend: Backend::CoreMl,
            detail: String::new(),
            preparing: true,
            prep: Some(Prep {
                step: PrepStep::Compiling,
                started: start,
                step_started: start,
                usual,
            }),
        };
        let at = |secs| start + Duration::from_secs(secs);
        let known = status(Some(Duration::from_secs(120)));
        let note = prep_note(&known, 2, Backend::Auto, at(80));
        assert_eq!(note.headline, "Preparing the aesthetic scoring model");
        assert_eq!(note.ready.as_deref(), Some("2 other models ready"));
        assert_eq!(
            note.step.as_deref(),
            Some("Optimizing for this computer · 1:20 · about 40 s left")
        );
        assert!(!note.slow && note.advice.is_none());
        let note = prep_note(&known, 0, Backend::Auto, at(200));
        assert!(note.slow && note.step.unwrap().ends_with("taking longer than usual"));
        assert!(
            note.advice
                .unwrap()
                .contains("Cancel takes effect when it ends")
        );
        // With no earlier timing, a first compile gets five minutes before
        // it is called slow, and fifteen before it may be stuck.
        let first = status(None);
        assert!(!prep_note(&first, 0, Backend::Auto, at(290)).slow);
        let note = prep_note(&first, 0, Backend::Auto, at(310));
        assert!(note.step.unwrap().ends_with("taking longer than expected"));
        let note = prep_note(&first, 0, Backend::Auto, at(901));
        assert!(note.step.unwrap().ends_with("this may be stuck"));
        assert!(note.advice.unwrap().contains("force quit"));
    }
}
