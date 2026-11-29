use super::*;

/// Height of the bottom page bar (status, step tabs, progress); photos and
/// controls must end above it.
pub(super) const STATUS_HEIGHT: f32 = 44.0;

impl Step {
    /// The step's icon, as shown in Settings.
    pub(super) fn icon(self) -> &'static str {
        use egui_phosphor::regular as icon;
        match self {
            Step::Organize => icon::FOLDERS,
            Step::EasyDelete => icon::BROOM,
            Step::Rotation => icon::ARROW_CLOCKWISE,
            Step::PickBest => icon::CROWN_SIMPLE,
            Step::Cull => icon::STAR,
            Step::Review => icon::LIST_CHECKS,
        }
    }
}

/// Height of the bottom bar's step control.
const STEP_HEIGHT: f32 = 28.0;
/// Inset between the step control's container and its segments.
const STEP_INSET: f32 = 3.0;
/// A step's label in the bottom bar: its name, or its icon when narrow.
/// Review adds how many changes wait for it.
fn step_label(step: Step, compact: bool, pending: usize) -> String {
    let label = if compact { step.icon() } else { step.title() };
    if step == Step::Review && pending > 0 {
        format!("{label} · {pending}")
    } else {
        label.to_owned()
    }
}
/// Widths of the step control's segments.
fn step_tab_widths(ui: &egui::Ui, steps: &[Step], compact: bool, pending: usize) -> Vec<f32> {
    steps
        .iter()
        .map(|step| {
            let text = ui
                .painter()
                .layout_no_wrap(step_label(*step, compact, pending), semibold(11.5), INK)
                .size()
                .x;
            text + 2.0 * if compact { S2 + 2.0 } else { S3 + 2.0 }
        })
        .collect()
}
/// The whole step control's width, container included.
fn step_bar_width(ui: &egui::Ui, steps: &[Step], compact: bool, pending: usize) -> f32 {
    step_tab_widths(ui, steps, compact, pending)
        .iter()
        .sum::<f32>()
        + 2.0 * STEP_INSET
}

impl PhotoSortApp {
    /// The workflow steps as a segmented control in the bottom bar: one
    /// rounded container, one label per step, and an accent pill on the current
    /// step that slides to the next one when the step changes.
    fn step_tabs(&mut self, ui: &mut egui::Ui, area: egui::Rect, compact: bool) {
        let steps = self.navigation_steps();
        let pending = self.staged_change_count();
        let widths = step_tab_widths(ui, &steps, compact, pending);
        let total = step_bar_width(ui, &steps, compact, pending);
        let time = ui.style().animation_time;
        let container = egui::Rect::from_center_size(
            egui::pos2(area.center().x, area.center().y),
            egui::vec2(total, STEP_HEIGHT),
        );
        let inner = container.shrink(STEP_INSET);
        let mut x = inner.left();
        // Interact first, so the pill can be painted under every label.
        let mut tabs = Vec::with_capacity(steps.len());
        let applying = self.review_applying();
        for (step, width) in steps.iter().zip(widths) {
            let rect = egui::Rect::from_min_size(
                egui::pos2(x, inner.top()),
                egui::vec2(width, inner.height()),
            );
            x += width;
            let active = *step == self.step;
            let enabled = active || !(self.busy || applying);
            let tip = if enabled && *step == Step::Review && pending > 0 {
                format!(
                    "Review {pending} {} · Ctrl/Cmd+{}+{}",
                    if pending == 1 { "change" } else { "changes" },
                    super::dialogs::ALT,
                    step.index() + 1
                )
            } else if enabled {
                format!(
                    "{} · Ctrl/Cmd+{}+{}",
                    step.title(),
                    super::dialogs::ALT,
                    step.index() + 1
                )
            } else {
                format!(
                    "{} · available when the current task finishes",
                    step.title()
                )
            };
            let response = ui
                .interact(rect, egui::Id::new(("step-tab", *step)), Sense::click())
                .on_hover_text(tip);
            let name = step.title();
            response.widget_info(|| {
                egui::WidgetInfo::selected(egui::WidgetType::Button, enabled, active, name)
            });
            let ctx = ui.ctx();
            let hover = ctx.animate_bool_with_time(
                response.id.with("hover"),
                enabled && !active && response.hovered(),
                time,
            );
            let press = enabled && !active && response.is_pointer_button_down_on();
            tabs.push((*step, rect, active, enabled, hover, press));
            if response.clicked() && enabled && !active {
                self.switch_step(*step);
            }
        }
        let painter = ui.painter();
        let outer = egui::CornerRadius::same(R_CONTROL + 3);
        let radius = egui::CornerRadius::same(R_CONTROL);
        painter.rect(
            container,
            outer,
            PANEL,
            Stroke::new(1.0, LINE),
            StrokeKind::Inside,
        );
        // Inactive steps have no frame of their own; hovering one fades in a
        // faint backdrop so it still reads as clickable.
        for &(_, rect, _, _, hover, press) in &tabs {
            if hover > 0.0 {
                let fill = if press { SELECTED } else { CARD_HOVER };
                painter.rect_filled(rect, radius, fill.gamma_multiply(hover));
            }
        }
        let mut pill = None;
        if let Some(&(_, rect, ..)) = tabs.iter().find(|t| t.2) {
            let ctx = ui.ctx();
            let id = egui::Id::new("step-indicator");
            let left = ctx.animate_value_with_time(id.with("left"), rect.left(), time);
            let right = ctx.animate_value_with_time(id.with("right"), rect.right(), time);
            let slid = egui::Rect::from_x_y_ranges(left..=right, rect.y_range());
            pill = Some(slid);
            painter.rect(
                slid,
                radius,
                ACCENT,
                Stroke::new(1.0, lerp_color(ACCENT, Color32::WHITE, 0.3)),
                StrokeKind::Inside,
            );
            #[cfg(test)]
            ctx.data_mut(|data| data.insert_temp(id, slid));
        }
        for (step, rect, active, enabled, hover, _) in tabs {
            let rest = if enabled {
                lerp_color(MUTED, INK, hover)
            } else {
                FAINT
            };
            // While the pill slides, a label takes the pill's text colour as
            // far as the pill covers it.
            let covered = pill.map_or(0.0, |pill| {
                (pill.right().min(rect.right()) - pill.left().max(rect.left())).max(0.0)
                    / rect.width()
            });
            let color = lerp_color(rest, ON_ACCENT, covered);
            let font = if active && covered > 0.5 {
                semibold(11.5)
            } else {
                medium(11.5)
            };
            let text = painter.layout_no_wrap(step_label(step, compact, pending), font, color);
            painter.galley(rect.center() - text.size() / 2.0, text, color);
        }
    }

    /// Photos with a staged Trash mark, rating or rotation, plus Organize's
    /// planned moves, renames and new folders: everything the Review step
    /// applies. A photo marked for Trash that also moves counts once, as the
    /// Review step lists it, and a folder the Trash marks leave with only
    /// leftover files counts too. While that list is on screen the count is the
    /// list's own, so the badge, the sentence and the Apply button always
    /// say the same number. While an Apply that did not finish waits to be
    /// resolved, the count is what it left to do, as the status bar and the
    /// Review step say it: nothing else is applied before that.
    pub(super) fn staged_change_count(&self) -> usize {
        // Counted once per plan, not on every frame: see `unfinished`.
        if let Some(unfinished) = self.unfinished() {
            return unfinished.left;
        }
        if let Some(listed) = self.review_listed_count() {
            return listed;
        }
        // A plan made for leaving has read the disk: it knows the folders
        // that go to the Trash with their leftover files, as Review will.
        let organize = self
            .departure_listed_count()
            .unwrap_or_else(|| self.organize_change_count());
        (self.staged_choice_count() + organize).saturating_sub(self.moved_to_trash_count())
            + self.marks_folder_count()
    }
    pub(super) fn switch_step(&mut self, step: Step) {
        if self.step != step && self.preferences.visible(step) {
            self.request_departure(Destination::Step(step));
        }
    }
    pub(super) fn set_step(&mut self, step: Step) {
        self.browse_filters_open = false;
        self.panel_focus = false;
        if self.step != step {
            self.organize_preview_requested = false;
            if step == Step::Review {
                self.review_from = self.step;
            }
            // The Review step's list and result belong to it alone.
            if self.step == Step::Review {
                self.review_outcome = None;
                self.plan_rows.release_scroll();
                if !self.plan_open && self.retry_plan.is_none() && !self.busy {
                    self.set_review_plan(None);
                }
            }
        }
        self.checkpoint_bookmarks();
        self.runtime.browsing.cancel();
        self.browse_run = None;
        // Cull and a grouping by metadata both read it: a run the next step
        // needs too keeps going.
        if step != Step::Cull && !self.metadata_organize_mode() {
            self.cancel_metadata_index();
        }
        self.step = step;
        self.discard_stale_model_retry();
        self.navigation_notice = None;
        self.selection.clear();
        self.library_reveal = true;
        self.comparison.clear();
        self.comparison_focus = None;
        self.filter = Filter::All;
        self.filter_dirty = true;
        self.trash_last = None;
        self.review = !matches!(step, Step::Organize | Step::Rotation | Step::Review);
        self.fit_view();
        self.view_started = Instant::now();
        self.start_ready_analysis();
        self.prepare_bookmark();
        // The guided steps select nothing until the user picks a card or a
        // group (a saved view restores its own); another step's photo is
        // not on screen for Copy, rating or rotation to act on.
        if matches!(
            step,
            Step::EasyDelete | Step::Rotation | Step::PickBest | Step::Review
        ) {
            self.active = None;
        }
        if step == Step::Review {
            self.review_stale = true;
        }
        if step == Step::EasyDelete {
            self.stage_delete_suggestions();
        }
        if step == Step::Rotation {
            self.rotation_panel = false;
            self.stage_rotation_suggestions();
        }
        if step == Step::PickBest {
            self.pick_current = None;
            self.pick_panel = false;
            // Turns staged in another step change which photos show as
            // portrait: the orientation filter reads them again.
            if self.pick_modes.has_groups() {
                self.show_pick_groups();
            }
            self.stage_pick_suggestions();
        }
        if step == Step::Cull || self.metadata_organize_mode() {
            self.start_metadata_index();
        }
    }

    pub(super) fn set_group_mode(&mut self, mode: GroupMode) {
        if self.group_mode != mode {
            // An explicit choice supersedes deferred view restoration, whether
            // it came from the dropdown or the workflow's mode shortcuts.
            self.pending_bookmark = None;
            let was_metadata = self.metadata_organize_mode();
            // A folder being named belongs to the old grouping's plan.
            self.board_cancel_edit();
            self.group_mode = mode;
            self.organize_preview_requested = false;
            self.discard_stale_model_retry();
            if self.metadata_organize_mode() {
                self.start_metadata_index();
            } else if was_metadata {
                self.cancel_metadata_index();
            }
        }
        // Choosing an analysis-based grouping, or choosing it again after it
        // stopped, starts it; without this nothing happened until a review.
        self.start_organize_grouping();
    }

    /// A single status line: what is happening on the left, progress and safe
    /// stop controls on the right, keyboard hints when there is room.
    pub(super) fn footer(&mut self, root: &mut egui::Ui) {
        egui::Panel::bottom("status")
            .exact_size(STATUS_HEIGHT)
            .show_separator_line(false)
            .frame(
                egui::Frame::new()
                    .fill(CHROME)
                    .inner_margin(egui::Margin::symmetric(S3 as i8, 0)),
            )
            .show(root, |ui| {
                ui.spacing_mut().button_padding = egui::vec2(S2, 2.0);
                let narrow = ui.ctx().content_rect().width() < 900.0;
                let full = ui.max_rect();
                // Reserve controls at the right edge first: Stop must remain
                // reachable even with long paths in small windows.
                let right = ui
                    .scope_builder(
                        egui::UiBuilder::new()
                            .max_rect(full)
                            .layout(egui::Layout::right_to_left(Align::Center)),
                        |ui| {
                            self.footer_controls(ui, narrow);
                            ui.min_rect()
                        },
                    )
                    .inner;
                let right_edge = if right.width() > 0.5 {
                    right.left() - S3
                } else {
                    full.right()
                };
                // The pages sit centred in the window, like an editing suite's
                // page bar; they shift left or drop their labels before they
                // would collide with the controls on the right.
                let mut left_edge = right_edge;
                if self.root.is_some() {
                    let steps = self.navigation_steps();
                    let pending = self.staged_change_count();
                    let mid = ui.ctx().content_rect().center().x;
                    let labelled = step_bar_width(ui, &steps, false, pending);
                    let compact = mid + labelled / 2.0 > right_edge
                        || mid - labelled / 2.0 < full.left() + 140.0;
                    let width = if compact {
                        step_bar_width(ui, &steps, true, pending)
                    } else {
                        labelled
                    };
                    let center = mid
                        .min(right_edge - width / 2.0)
                        .max(full.left() + width / 2.0);
                    let area = egui::Rect::from_center_size(
                        egui::pos2(center, full.center().y),
                        egui::vec2(width, full.height()),
                    );
                    self.step_tabs(ui, area, compact);
                    left_edge = area.left() - S3;
                }
                let left = full.with_max_x(left_edge.max(full.left()));
                if left.width() > 16.0 {
                    ui.scope_builder(
                        egui::UiBuilder::new()
                            .max_rect(left)
                            .layout(egui::Layout::left_to_right(Align::Center)),
                        |ui| self.footer_status(ui),
                    );
                }
            });
    }
    /// What Pick Best, Easy Delete and Fix Rotation say in the footer, from counts
    /// brought up to date: what is marked and what is hidden. Empty when
    /// they have nothing to say.
    fn step_status(&mut self) -> String {
        match self.step {
            Step::PickBest if self.pick_run.is_none() => {
                self.pick_deck();
                self.pick_status()
            }
            Step::EasyDelete => {
                self.delete_deck();
                self.delete_status()
            }
            Step::Rotation if !self.filtered.is_empty() => {
                self.rotation_deck();
                self.rotation_status()
            }
            _ => String::new(),
        }
    }
    /// The step's text for the footer, noted: the footer is drawn before
    /// the grid, so it keeps what it showed.
    pub(super) fn step_footer_status(&mut self) -> String {
        let status = self.step_status();
        self.grids.footer.clone_from(&status);
        status
    }
    /// After the grid: whether what it changed this frame (a choice, Accept
    /// all, a filter) leaves the footer behind, so it is drawn again.
    pub(super) fn step_footer_behind(&mut self) -> bool {
        if !matches!(
            self.step,
            Step::PickBest | Step::EasyDelete | Step::Rotation
        ) {
            return false;
        }
        // Noted here too, so a footer too narrow to draw it costs one
        // repaint per change, not one every frame.
        let status = self.step_status();
        let behind = status != self.grids.footer;
        self.grids.footer = status;
        behind
    }
    /// The status line: what is happening, then the Shortcuts button.
    fn footer_status(&mut self, ui: &mut egui::Ui) {
        let models = self.runtime.model_assets.state();
        let recovery_status = self.model_recovery_status(&models);
        let scoped_status = self.workflow_status();
        let mut status = self
            .navigation_notice
            .clone()
            .or(recovery_status.map(str::to_owned))
            .unwrap_or_else(|| scoped_status.into_owned());
        // The step's own counts and notes, after anything gone wrong.
        let step = self.step_footer_status();
        if !step.is_empty() {
            status = if status.is_empty() {
                step
            } else {
                format!("{status} · {step}")
            };
        }
        if self.scanning
            || self.busy
            || self.analysis_run.is_some()
            || !self.requested.is_empty()
            || self.browse_run.is_some()
        {
            ui.add(egui::Spinner::new().size(12.0));
        }
        // A download whose panel was closed stays in sight here.
        self.model_work_chip(ui, &models);
        let font = egui::TextStyle::Small.resolve(ui.style());
        let status_width = ui
            .painter()
            .layout_no_wrap(status.clone(), font, MUTED)
            .size()
            .x;
        // The status message has priority; the Shortcuts button drops its
        // label, then itself, when the bar runs out of room.
        let room = ui.available_width() - status_width - S3;
        let gap = ui.spacing().item_spacing.x;
        let shortcuts = self.root.is_some() && room >= shortcuts_button_width(ui, false) + gap;
        let labelled = shortcuts && room > 260.0;
        if !status.is_empty() {
            ui.add(egui::Label::new(RichText::new(&status).small().color(MUTED)).truncate())
                .on_hover_text(&status);
        }
        if shortcuts {
            self.shortcuts_button(ui, labelled);
        }
    }
    /// The Shortcuts button: opens the keyboard shortcuts window.
    fn shortcuts_button(&mut self, ui: &mut egui::Ui, labelled: bool) {
        let button = ui.add(
            egui::Button::new(
                RichText::new(shortcuts_label(labelled))
                    .size(11.5)
                    .color(MUTED),
            )
            .fill(PANEL)
            .stroke(Stroke::new(1.0, LINE))
            .corner_radius(R_CONTROL)
            .min_size(egui::vec2(26.0, 22.0)),
        );
        // The icon alone needs its name on hover; the labelled button shows it.
        let button = if labelled {
            button
        } else {
            button.on_hover_text("Keyboard shortcuts")
        };
        if named(button, egui::WidgetType::Button, "Keyboard shortcuts").clicked() {
            self.help = true;
        }
    }
    /// Stop and cancel controls, progress and the photo count, added right
    /// to left so the changing text never moves the buttons.
    fn footer_controls(&mut self, ui: &mut egui::Ui, narrow: bool) {
        if let Some(stop) = &self.plan_stop {
            let stopping = stop.load(std::sync::atomic::Ordering::Acquire);
            if ui
                .add_enabled(
                    !stopping,
                    egui::Button::new(if stopping {
                        "Cancelling…"
                    } else {
                        "Cancel planning"
                    }),
                )
                .clicked()
            {
                stop.store(true, std::sync::atomic::Ordering::Release);
            }
        }
        if let Some(stop) = &self.apply_stop {
            let stopping = stop.load(std::sync::atomic::Ordering::Acquire);
            if ui
                .add_enabled(
                    !stopping,
                    egui::Button::new(if stopping { "Stopping…" } else { "Stop" })
                        .min_size(egui::vec2(96.0, 24.0)),
                )
                .on_hover_text(
                    "Stop safely. Completed changes stay applied; unfinished work stays available for Retry.",
                )
                .clicked()
            {
                self.stop_file_operations();
            }
        }
        self.footer_metadata(ui, narrow);
        if let Some((done, total)) = self.progress {
            let bar = ui.add(
                egui::ProgressBar::new(done as f32 / total.max(1) as f32)
                    .desired_width(if narrow { 90.0 } else { 160.0 })
                    .desired_height(12.0)
                    .text(RichText::new(format!("{done} / {total}")).small()),
            );
            if let Some(timing) = self.progress_timing() {
                bar.on_hover_text(timing);
            }
        } else if self.apply_stop.is_none() && !narrow {
            // Thumbnails and previews still decoding for what is on screen.
            let loading = self.requested.len();
            // A refreshing view is reported here, in the fixed-height bar: a
            // row above the photos would push the grid and navigator under
            // the pointer whenever a query starts.
            // Only work in progress: the photos are counted where they are.
            let work = if self.browse_run.is_some() && !self.scanning {
                "Updating library view".to_owned()
            } else if loading > 0 && !self.scanning {
                format!(
                    "Loading {loading} {}",
                    if loading == 1 { "preview" } else { "previews" }
                )
            } else {
                String::new()
            };
            if !work.is_empty() {
                ui.label(RichText::new(work).small().color(MUTED))
                    .on_hover_text(format!(
                        "{:.0} MB of previews in memory",
                        self.stats.resident_bytes as f64 / 1048576.0
                    ));
            }
        }
    }

    /// The library search field; Ctrl/Cmd+F focuses it.
    pub(super) fn search_field(&mut self, ui: &mut egui::Ui) {
        let width = if self.bar_fit >= top_bar::Fit::Tight {
            110.0
        } else {
            150.0
        };
        wrap_before(ui, width + 2.0 * S3);
        self.search_box(ui, width, BG);
    }
    /// The search text field itself, `width` wide on a `fill` background.
    pub(super) fn search_box(
        &mut self,
        ui: &mut egui::Ui,
        width: f32,
        fill: Color32,
    ) -> egui::Response {
        let mut query = self.query.clone();
        let response = ui.add(
            egui::TextEdit::singleline(&mut query)
                .id(egui::Id::new("library_search"))
                .hint_text(format!(
                    "{}  Search",
                    egui_phosphor::regular::MAGNIFYING_GLASS
                ))
                .background_color(fill)
                .desired_width(width)
                // Its full width even at the end of a full bar, so the bar
                // sees it does not fit instead of squeezing it.
                .min_size(egui::vec2(width, 0.0)),
        );
        if response.changed() {
            self.query = query;
            self.filter_dirty = true;
            // A saved view waiting to be restored must not undo the typing.
            self.pending_bookmark = None;
        }
        response
    }
    /// Which photos the step shows: all, unmarked, marked, rated and so on.
    pub(super) fn filter_combo(&mut self, ui: &mut egui::Ui) {
        wrap_before(ui, ui.spacing().combo_width + 2.0 * S3);
        egui::ComboBox::from_id_salt("filter")
            .selected_text(self.filter.title())
            .show_ui(ui, |ui| self.filter_choices(ui));
    }
    pub(super) fn filter_choices(&mut self, ui: &mut egui::Ui) {
        for f in Filter::ALL {
            if ui.selectable_label(self.filter == f, f.title()).clicked() {
                self.filter = f;
                self.filter_dirty = true;
                self.pending_bookmark = None;
                ui.close();
                if f == Filter::Rated {
                    self.start_metadata_index();
                }
            }
        }
    }
    pub(super) fn welcome(&mut self, ui: &mut egui::Ui) {
        use egui_phosphor::regular as icon;
        let width = ui.available_width();
        let column = (width - 2.0 * S6).clamp(280.0, 520.0);
        egui::ScrollArea::vertical()
            .id_salt("welcome")
            .show(ui, |ui| {
                ui.add_space((ui.available_height() * 0.12).max(S6));
                ui.vertical_centered(|ui| {
                    crate::ui::brand::app_logo(ui, 64.0);
                    ui.add_space(S4);
                    ui.label(RichText::new("PhotoSort").font(semibold(if width > 750.0 {
                        34.0
                    } else {
                        26.0
                    })));
                    ui.add_space(S6);
                    let open = ui.add(
                        primary(format!("{}  Open a photo folder", icon::FOLDER_OPEN))
                            .min_size(egui::vec2(220.0, 42.0)),
                    );
                    let enabled = open.enabled();
                    open.widget_info(|| {
                        egui::WidgetInfo::labeled(
                            egui::WidgetType::Button,
                            enabled,
                            "Open a photo folder",
                        )
                    });
                    if open.clicked() {
                        self.select_folder(ui.ctx());
                    }
                    ui.add_space(S2);
                    ui.label(RichText::new("or drop a folder here").small().color(FAINT));
                    let recent: Vec<PathBuf> = self
                        .preferences
                        .recent_folders
                        .iter()
                        .filter(|p| !self.missing_recent.contains(*p))
                        .take(5)
                        .cloned()
                        .collect();
                    if !recent.is_empty() {
                        ui.add_space(S6);
                        welcome_section(ui, column, "Recent folders", |ui| {
                            let labels = crate::core::preferences::folder_labels(&recent);
                            for (path, name) in recent.into_iter().zip(labels) {
                                let row = ui
                                    .add_enabled(
                                        !self.busy,
                                        // Framed only when hovered or focused, like a
                                        // menu row.
                                        egui::Button::new(format!("{}  {name}", icon::FOLDER))
                                            .frame_when_inactive(false)
                                            .min_size(egui::vec2(column - 2.0 * S3, 30.0)),
                                    )
                                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                                    .on_hover_text(crate::core::text::shown(&path));
                                let enabled = row.enabled();
                                row.widget_info(|| {
                                    egui::WidgetInfo::labeled(
                                        egui::WidgetType::Button,
                                        enabled,
                                        &name,
                                    )
                                });
                                if row.clicked() {
                                    self.open(path);
                                }
                            }
                        });
                    }
                    ui.add_space(S6);
                });
            });
    }
}

fn shortcuts_label(labelled: bool) -> String {
    use egui_phosphor::regular as icon;
    if labelled {
        format!("{}  Shortcuts", icon::KEYBOARD)
    } else {
        icon::KEYBOARD.to_owned()
    }
}
/// Width of the Shortcuts button, so the status line knows its room.
fn shortcuts_button_width(ui: &egui::Ui, labelled: bool) -> f32 {
    let text = ui
        .painter()
        .layout_no_wrap(shortcuts_label(labelled), FontId::proportional(11.5), MUTED)
        .size()
        .x;
    (text + 2.0 * ui.spacing().button_padding.x).max(26.0)
}

/// A left-aligned card centred in the welcome column.
fn welcome_section(ui: &mut egui::Ui, width: f32, title: &str, body: impl FnOnce(&mut egui::Ui)) {
    egui::Frame::new()
        .fill(PANEL)
        .stroke(Stroke::new(1.0, EDGE))
        .corner_radius(R_SURFACE)
        .inner_margin(S3)
        .show(ui, |ui| {
            ui.set_width(width - 2.0 * S3);
            ui.with_layout(egui::Layout::top_down(Align::Min), |ui| {
                ui.label(RichText::new(title).font(medium(12.5)).color(MUTED));
                ui.add_space(S1);
                body(ui);
            });
        });
}

#[cfg(test)]
mod cull_navigation_tests {
    use super::*;
    fn fixture() -> PhotoSortApp {
        let mut app = PhotoSortApp::with_runtime(Runtime::new(|| {}), None);
        app.step = Step::Cull;
        app.media = (0..5)
            .map(|i| Media {
                id: MediaId(i),
                path: format!("/missing/{i}.jpg").into(),
                kind: MediaKind::Photo,
                fingerprint: Fingerprint::default(),
            })
            .collect();
        app.index = app
            .media
            .iter()
            .enumerate()
            .map(|(i, m)| (m.id, i))
            .collect();
        app.filtered = (0..5).collect();
        app.active = Some(MediaId(0));
        for i in [1, 2] {
            app.decisions.insert(
                MediaId(i),
                Decision {
                    rejected: true,
                    ..Default::default()
                },
            );
        }
        app
    }
    #[test]
    fn cull_skips_marks_and_shift_comparison_uses_the_same_target() {
        let mut app = fixture();
        app.review = true;
        app.navigate_selection(1, false, false);
        assert_eq!(app.active, Some(MediaId(3)));
        app.navigate_selection(-1, false, true);
        assert_eq!(app.active, Some(MediaId(2)));
        app.navigate_selection(-1, false, false);
        assert_eq!(app.active, Some(MediaId(0)));
        app.navigate_selection(1, true, false);
        assert_eq!(app.comparison, vec![MediaId(0), MediaId(3)]);
        assert_eq!(app.active, Some(MediaId(3)));
        app.navigate_selection(-1, true, true);
        assert_eq!(app.comparison, vec![MediaId(0), MediaId(3), MediaId(2)]);
        assert_eq!(app.stats.decodes, 0);
    }
    #[test]
    fn all_marked_edges_and_other_workflows_preserve_expected_navigation() {
        let mut app = fixture();
        for m in &app.media {
            app.decisions.entry(m.id).or_default().rejected = true;
        }
        app.inspection_view.zoom = 3.0;
        app.navigate_selection(1, false, false);
        assert_eq!(app.active, Some(MediaId(0)));
        assert_eq!(
            app.inspection_view.zoom, 3.0,
            "no candidate must not reset zoom"
        );
        app.filter = Filter::Rejected;
        app.navigate_selection(1, false, false);
        assert_eq!(
            app.active,
            Some(MediaId(1)),
            "explicit Trash-only review includes marks"
        );
        app.filter = Filter::All;
        for step in [Step::Organize, Step::Rotation] {
            app.step = step;
            app.active = Some(MediaId(0));
            app.navigate_selection(1, false, false);
            assert_eq!(app.active, Some(MediaId(1)));
        }
    }
    #[test]
    fn plain_and_ctrl_or_command_arrow_events_route_skip_override() {
        for modifiers in [
            egui::Modifiers::NONE,
            egui::Modifiers::CTRL,
            egui::Modifiers::COMMAND,
        ] {
            let mut app = fixture();
            let ctx = egui::Context::default();
            theme_install(&ctx);
            let _ = ctx.run_test(
                egui::RawInput {
                    events: vec![egui::Event::Key {
                        key: egui::Key::ArrowDown,
                        physical_key: None,
                        pressed: true,
                        repeat: false,
                        modifiers,
                    }],
                    ..Default::default()
                },
                |ui| {
                    let ctx = &ui.ctx().clone();
                    app.keyboard(ctx)
                },
            );
            assert_eq!(
                app.active,
                Some(MediaId(if modifiers == egui::Modifiers::NONE {
                    3
                } else {
                    1
                }))
            );
        }
    }
    #[test]
    fn shared_navigation_preferences_route_buttons_keys_and_preserve_other_workflows() {
        let mut app = fixture();
        app.decisions.clear();
        app.filter_dirty = false;
        app.navigation_index = Some(Arc::new(
            crate::core::navigation::Index::build(
                (0..5).map(|i| (MediaId(i), Some(i as usize / 2), Some(i as u8), false)),
                || false,
            )
            .unwrap(),
        ));
        app.status = "Analysis results retained".into();
        app.preferences.navigation.rating = Some(3);
        app.navigate_selection(1, false, false);
        assert_eq!(app.active, Some(MediaId(3)));
        app.navigate_selection(1, false, false);
        assert_eq!(app.active, Some(MediaId(3)));
        assert!(
            app.navigation_notice
                .as_deref()
                .unwrap()
                .contains("No more photos")
        );
        assert_eq!(app.status, "Analysis results retained");
        app.navigate_selection(1, false, true);
        assert_eq!(app.active, Some(MediaId(4)));
        assert!(app.navigation_notice.is_none());
        assert_eq!(app.status, "Analysis results retained");
        app.navigate_selection(1, false, false);
        assert!(app.navigation_notice.is_some());
        app.set_active(MediaId(3));
        assert!(
            app.navigation_notice.is_none(),
            "pointer selection also clears movement feedback"
        );
        app.preferences.navigation.cycle_similarity = true;
        app.active = Some(MediaId(3));
        app.navigate_axis(1, false, false, true);
        assert_eq!(app.active, Some(MediaId(2)));
        app.browse_run = Some(99);
        app.navigate_axis(1, false, false, true);
        assert_eq!(app.active, Some(MediaId(2)));
        app.browse_run = None;
        app.filter_dirty = true;
        app.navigate_axis(1, false, false, true);
        assert_eq!(app.active, Some(MediaId(2)));
        app.filter_dirty = false;
        // New metadata or analysis results never hold a key press back.
        app.browse_data_changed();
        app.navigate_axis(1, false, false, true);
        assert_eq!(app.active, Some(MediaId(3)));
        assert!(!app.filter_dirty && app.navigation_notice.is_none());
        app.active = Some(MediaId(4));
        app.inspection_view.zoom = 3.0;
        app.navigate_axis(1, false, false, true);
        assert_eq!(
            app.inspection_view.zoom, 3.0,
            "single-photo cycle preserves inspection"
        );
        for step in [Step::Organize, Step::Rotation] {
            app.step = step;
            app.active = Some(MediaId(0));
            app.navigate_selection(1, false, false);
            assert_eq!(app.active, Some(MediaId(1)));
        }
        app.step = Step::Cull;
        app.active = Some(MediaId(0));
        app.navigation_index = None;
        app.scanning = true;
        app.navigate_axis(1, false, false, true);
        assert_eq!(app.active, Some(MediaId(0)));
        app.scanning = false;
        app.browse_run = Some(123);
        app.navigate_selection(1, false, false);
        assert_eq!(app.active, Some(MediaId(0)));
        app.browse_run = None;
        app.busy = true;
        app.navigate_selection(1, false, true);
        assert_eq!(app.active, Some(MediaId(0)));
        assert_eq!((app.stats.decodes, app.stats.metadata_reads), (0, 0));
        assert!(app.requested.is_empty() && app.analysis_run.is_none());
    }
}

#[cfg(test)]
mod step_bar_tests {
    use super::super::compact_cull_tests::{click_label, fixture, rendered};
    use super::*;
    use crate::core::models::RotationSuggestion;
    use crate::core::pick_review::Cluster;

    fn found<'a>(nodes: &'a [(String, egui::Rect)], label: &str) -> Vec<&'a egui::Rect> {
        nodes
            .iter()
            .filter(|(s, _)| s == label)
            .map(|(_, rect)| rect)
            .collect()
    }
    /// Real photos with two rotation suggestions, the second uncertain,
    /// and one Pick Best group, so no step starts an analysis on entry.
    fn app() -> (tempfile::TempDir, PhotoSortApp, Vec<MediaId>) {
        let (temp, mut app) = fixture();
        // Certain turns are staged as soon as they are found.
        app.preferences.rotation_auto = true;
        let ids: Vec<MediaId> = app.media.iter().map(|m| m.id).collect();
        for (id, turns, uncertain) in [(ids[0], 1, false), (ids[1], 3, true)] {
            app.rotations.insert(
                id,
                RotationSuggestion {
                    turns,
                    confidence: 0.9,
                    uncertain,
                    views: 3,
                },
            );
        }
        app.finish_rotation_detection();
        app.pick_review.replace(vec![Cluster::new(
            1,
            vec![ids[2], ids[3]],
            HashMap::from([(ids[2], 10.), (ids[3], 20.)]),
        )]);
        (temp, app, ids)
    }
    /// One frame at `time` seconds; returns the accessible nodes.
    fn frame_at(
        app: &mut PhotoSortApp,
        ctx: &egui::Context,
        time: f64,
        events: Vec<egui::Event>,
    ) -> Vec<(String, egui::Rect)> {
        let out = ctx.run_test(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(1800.0, 900.0),
                )),
                time: Some(time),
                events,
                ..Default::default()
            },
            |ui| app.update_workspace(ui, false),
        );
        out.platform_output
            .accesskit_update
            .unwrap()
            .nodes
            .into_iter()
            .filter_map(|(_, n)| {
                let b = n.bounds()?;
                Some((
                    n.label()?.to_owned(),
                    egui::Rect::from_min_max(
                        egui::pos2(b.x0 as f32, b.y0 as f32),
                        egui::pos2(b.x1 as f32, b.y1 as f32),
                    ),
                ))
            })
            .collect()
    }
    fn indicator(ctx: &egui::Context) -> egui::Rect {
        ctx.data(|d| d.get_temp(egui::Id::new("step-indicator")))
            .expect("the step bar paints its indicator")
    }
    #[test]
    fn step_buttons_switch_steps_but_wait_while_busy() {
        let (temp, mut app, ids) = app();
        let ctx = egui::Context::default();
        theme_install(&ctx);
        ctx.enable_accesskit();
        let size = egui::vec2(1800.0, 900.0);
        // Staged rotations would ask to resolve them before leaving.
        app.decisions.clear();
        app.busy = true;
        click_label(&mut app, &ctx, size, "Pick Best");
        assert_eq!(app.step, Step::Cull, "a busy app keeps its step");
        app.busy = false;
        // A photo clicked in Cull's comparison is not what Copy or Trash act
        // on in the next step, or in the next folder.
        app.comparison_focus = Some(ids[0]);
        assert!(app.active.is_some());
        click_label(&mut app, &ctx, size, "Pick Best");
        assert_eq!(app.step, Step::PickBest);
        assert_eq!(app.comparison_focus, None);
        // Cull's photo is not shown here, so Copy or Alt+R must not act on it.
        assert_eq!(app.active, None);
        app.comparison_focus = Some(ids[0]);
        app.scan_folder(temp.path().to_path_buf());
        assert_eq!(app.comparison_focus, None);
        app.runtime.shutdown();
    }
    #[test]
    fn step_tabs_show_names_and_the_shortcuts_button_opens_the_keyboard_window() {
        let (_temp, mut app, _) = app();
        let ctx = egui::Context::default();
        theme_install(&ctx);
        ctx.enable_accesskit();
        let size = egui::vec2(1800.0, 900.0);
        let nodes = rendered(&mut app, &ctx, size);
        for step in Step::ALL {
            // Cull's Grid and Review view switch shares the Review step's name.
            let expected = if step == Step::Review { 2 } else { 1 };
            assert_eq!(found(&nodes, step.title()).len(), expected, "{step:?}");
        }
        let steps = found(&nodes, "Organize")[0].left();
        assert!(found(&nodes, "Keyboard shortcuts")[0].right() < steps);
        assert!(!app.help);
        click_label(&mut app, &ctx, size, "Keyboard shortcuts");
        assert!(app.help);
        app.runtime.shutdown();
    }
    #[test]
    fn the_step_indicator_slides_unless_motion_is_reduced() {
        let (_temp, mut app, _) = app();
        let ctx = egui::Context::default();
        theme_install(&ctx);
        ctx.enable_accesskit();
        for reduce in [true, false] {
            set_reduce_motion(&ctx, reduce);
            app.set_step(Step::Cull);
            let mut time = if reduce { 0.0 } else { 100.0 };
            for _ in 0..3 {
                time += 1.0;
                frame_at(&mut app, &ctx, time, Vec::new());
            }
            app.set_step(Step::Rotation);
            time += 1.0 / 60.0;
            let nodes = frame_at(&mut app, &ctx, time, Vec::new());
            let target = *found(&nodes, "Fix Rotation")[0];
            let moving = indicator(&ctx);
            if reduce {
                assert!(
                    (moving.center().x - target.center().x).abs() < 3.0,
                    "{moving:?}"
                );
            } else {
                assert!(moving.center().x - target.center().x > 20.0, "{moving:?}");
                time += 1.0;
                frame_at(&mut app, &ctx, time, Vec::new());
                let rest = indicator(&ctx);
                assert!(
                    (rest.center().x - target.center().x).abs() < 3.0,
                    "{rest:?}"
                );
            }
        }
        app.runtime.shutdown();
    }
    #[test]
    fn rotation_pick_and_cull_bars_hold_their_actions_without_a_more_menu() {
        let (_temp, mut app, _) = app();
        let ctx = egui::Context::default();
        theme_install(&ctx);
        ctx.enable_accesskit();
        for step in [Step::Rotation, Step::PickBest, Step::Cull] {
            app.set_step(step);
            assert!(app.analysis_run.is_none(), "{step:?}");
            // Rotations are detected and Pick Best has a group: Analyze
            // runs those again.
            let analyze = match step {
                Step::Rotation => "Detect rotations again · Ctrl/Cmd+S",
                Step::PickBest => "Analyze again · Ctrl/Cmd+S",
                _ => "Analyze library · Ctrl/Cmd+S",
            };
            let bar = [analyze, "Details"];
            for width in [760.0, 1000.0, 1280.0, 1800.0] {
                let nodes = rendered(&mut app, &ctx, egui::vec2(width, 800.0));
                assert!(
                    found(&nodes, "More actions").is_empty(),
                    "{step:?} at {width}"
                );
                let rects: Vec<egui::Rect> = bar
                    .iter()
                    .map(|name| {
                        let rects = found(&nodes, name);
                        assert_eq!(rects.len(), 1, "{name} in {step:?} at {width}");
                        *rects[0]
                    })
                    .collect();
                for (name, rect) in bar.iter().zip(&rects) {
                    assert!(
                        rect.left() >= 0.0 && rect.right() <= width,
                        "{name} {rect:?} outside the window in {step:?} at {width}"
                    );
                }
                for pair in rects.windows(2) {
                    assert!(
                        pair[0].right() <= pair[1].left() + 0.5,
                        "{pair:?} overlap in {step:?} at {width}"
                    );
                    assert!(
                        (pair[0].center().y - pair[1].center().y).abs() < 1.0,
                        "{pair:?} out of line in {step:?} at {width}"
                    );
                }
            }
            // Pick Best's one bar: the switches give way to the photo size
            // and Accept all at the right, wrapping in narrow windows.
            if step == Step::PickBest {
                for width in [900.0, 1440.0] {
                    let nodes = rendered(&mut app, &ctx, egui::vec2(width, 800.0));
                    let one = |name: &str| {
                        let rects = found(&nodes, name);
                        assert_eq!(rects.len(), 1, "{name} at {width}: {nodes:?}");
                        *rects[0]
                    };
                    let accept = one("Accept all suggestions");
                    let size = one("Photo size");
                    for name in ["Same subject", "Without people", "Mixed only"] {
                        let rect = one(name);
                        assert!(
                            !rect.intersects(size) && !rect.intersects(accept),
                            "{name} {rect:?} over the actions at {width}"
                        );
                        if width > 1000.0 {
                            assert!((rect.center().y - accept.center().y).abs() < 2.0);
                        }
                    }
                }
            }
            // While an analysis runs, Cancel analysis takes Analyze's place.
            app.analysis_run = Some(1);
            let nodes = rendered(&mut app, &ctx, egui::vec2(1280.0, 800.0));
            assert!(found(&nodes, analyze).is_empty(), "{step:?}");
            assert_eq!(found(&nodes, "Cancel analysis").len(), 1, "{step:?}");
            app.analysis_run = None;
        }
        // Before Pick Best has found anything, it analyzes for the first time.
        app.set_step(Step::PickBest);
        app.pick_review.replace(Vec::new());
        let nodes = rendered(&mut app, &ctx, egui::vec2(1280.0, 800.0));
        assert_eq!(found(&nodes, "Analyze library · Ctrl/Cmd+S").len(), 1);
        assert!(found(&nodes, "Analyze again · Ctrl/Cmd+S").is_empty());
        assert_eq!(found(&nodes, "Analyze library").len(), 1);
        // An analysis that found nothing: the bar and the empty view both
        // offer to run it again.
        app.view_data_ready.insert(Step::PickBest);
        let nodes = rendered(&mut app, &ctx, egui::vec2(1280.0, 800.0));
        assert_eq!(found(&nodes, "Analyze again · Ctrl/Cmd+S").len(), 1);
        let again = format!(
            "{}  Analyze again",
            egui_phosphor::regular::ARROWS_CLOCKWISE
        );
        assert_eq!(found(&nodes, &again).len(), 1, "{nodes:?}");
        assert!(found(&nodes, "Analyze library").is_empty());
        app.runtime.shutdown();
    }
    #[test]
    fn fix_rotation_bar_has_no_confirm_or_view_switch_and_stages_certain_turns() {
        let (_temp, mut app, ids) = app();
        app.set_step(Step::Rotation);
        let ctx = egui::Context::default();
        theme_install(&ctx);
        ctx.enable_accesskit();
        let nodes = rendered(&mut app, &ctx, egui::vec2(1440.0, 800.0));
        for gone in ["Confirm all suggestions", "Grid"] {
            assert!(found(&nodes, gone).is_empty(), "{gone}");
        }
        // Only the Review step's tab: no Grid and Review view switch.
        assert_eq!(found(&nodes, "Review").len(), 1);
        assert_eq!(found(&nodes, "Suggestions only").len(), 1);
        assert_eq!(app.decision(ids[0]).turns, 1);
        assert_eq!(app.decision(ids[1]).turns, 0, "the uncertain photo waits");
        app.runtime.shutdown();
    }
}
