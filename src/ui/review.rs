use super::library::LineKind;
use super::*;

impl PhotoSortApp {
    pub(super) fn comparison_ids(&self) -> Vec<MediaId> {
        if self.step == Step::PickBest {
            return self.pick_panel_ids();
        }
        if self.step == Step::EasyDelete {
            return self
                .delete_current
                .and_then(|id| self.delete_review.entry(id))
                .map(|e| e.candidates())
                .unwrap_or_default();
        }
        if self.comparison.is_empty() {
            self.board_selection_comparison()
                .unwrap_or_else(|| self.active.into_iter().collect())
        } else {
            self.comparison.clone()
        }
    }
    pub(super) fn compare_with(&mut self, id: MediaId) {
        if self.comparison.is_empty()
            && let Some(active) = self.active
        {
            self.comparison.push(active);
        }
        if !self.comparison.contains(&id) && self.comparison.len() < 9 {
            self.comparison.push(id);
        }
        if self.step == Step::Cull {
            self.selection.replace(self.comparison.iter().copied());
            self.comparison_focus = None;
        }
        self.review = true;
    }
    fn manual_review_ready(&self, id: MediaId) -> bool {
        self.review
            && !self.scanning
            && !self.modal_active()
            && self.error.is_none()
            && matches!(self.step, Step::Organize | Step::Cull)
            && self
                .index
                .get(&id)
                .and_then(|i| self.media.get(*i))
                .is_some_and(|m| m.id == id)
            && self.comparison_ids().contains(&id)
    }
    fn comparison_others(&self, id: MediaId) -> Vec<MediaId> {
        if !self.manual_review_ready(id) {
            return Vec::new();
        }
        let mut seen = HashSet::new();
        self.comparison_ids()
            .into_iter()
            .filter(|other| {
                *other != id
                    && seen.insert(*other)
                    && self
                        .index
                        .get(other)
                        .and_then(|i| self.media.get(*i))
                        .is_some_and(|m| m.id == *other)
            })
            .collect()
    }
    fn mark_comparison_others(&mut self, id: MediaId, rejected: bool) {
        let others = self
            .comparison_others(id)
            .into_iter()
            .filter(|other| self.decision(*other).rejected != rejected)
            .collect::<Vec<_>>();
        if !others.is_empty() {
            self.stage_manual(others, crate::core::decisions::Change::Trash(rejected));
        }
    }
    pub(super) fn review_context_menu(&mut self, ui: &mut egui::Ui, id: MediaId) {
        self.library_path_menu(ui, id);
        // Guided reviews retain their own provisional choices and confirmation.
        if !matches!(self.step, Step::Organize | Step::Cull) {
            return;
        }
        ui.separator();
        let ready = self.manual_review_ready(id);
        if ui
            .add_enabled(
                ready,
                egui::Button::new(if self.decision(id).rejected {
                    "Unmark this item"
                } else {
                    "Mark this item for Trash"
                }),
            )
            .clicked()
        {
            self.reject(id);
            ui.close();
        }
        let others = self.comparison_others(id);
        if others.is_empty() {
            return;
        }
        let count = others.len();
        for (rejected, label) in [
            (true, format!("Mark other {count} for Trash")),
            (false, format!("Unmark other {count}")),
        ] {
            let changes = others
                .iter()
                .any(|other| self.decision(*other).rejected != rejected);
            if ui.add_enabled(changes, egui::Button::new(label)).clicked() {
                self.mark_comparison_others(id, rejected);
                ui.close();
            }
        }
    }
    /// Whether the canvases drawn so far this frame already wait for as much
    /// detail as the decoder queues at once. The focused photo goes first
    /// whenever it is drawn, so it has a place either way.
    fn detail_queue_full(&self) -> bool {
        let others = self
            .inspection_wanted
            .iter()
            .filter(|request| {
                request.slot != self.focused_slot
                    && self
                        .inspection_frames
                        .get(&request.slot)
                        .is_none_or(|frame| frame.request != **request)
            })
            .count();
        others + 1 >= inspection::Queue::WAITING
    }
    pub(super) fn view_for(&self, slot: u64) -> InspectionView {
        if self.sync_views {
            self.inspection_view
        } else {
            self.independent_views
                .get(&slot)
                .copied()
                .unwrap_or_default()
        }
    }
    pub(super) fn set_view(&mut self, slot: u64, view: InspectionView) {
        self.pending_bookmark = None;
        if self.sync_views {
            self.inspection_view = view;
        } else {
            self.independent_views.insert(slot, view);
        }
    }
    pub(super) fn fit_view(&mut self) {
        self.set_view(self.focused_slot, InspectionView::default());
    }
    pub(super) fn actual_size(&mut self) {
        self.set_view(
            self.focused_slot,
            InspectionView {
                actual_size: true,
                ..InspectionView::default()
            },
        );
    }
    /// Zooms around the centre of the view (keyboard and slider).
    pub(super) fn zoom_view(&mut self, factor: f32) {
        self.zoom_view_at(factor, egui::Vec2::ZERO);
    }
    /// Zooms keeping the image point at `anchor` (relative to the slot's
    /// centre) under the pointer. Zooming out stops at Fit, recentred.
    pub(super) fn zoom_view_at(&mut self, factor: f32, anchor: egui::Vec2) {
        let fit = self.fit_zooms.get(&self.focused_slot).copied();
        let mut view = self.view_for(self.focused_slot);
        let old = view.zoom;
        view.zoom = (old * factor).clamp(view.min_zoom(fit), InspectionView::MAX_ZOOM);
        let ratio = view.zoom / old.max(f32::EPSILON);
        view.pan = [
            anchor.x - (anchor.x - view.pan[0]) * ratio,
            anchor.y - (anchor.y - view.pan[1]) * ratio,
        ];
        self.set_view(self.focused_slot, view.clamped(fit));
    }
    pub(super) fn toggle_sync(&mut self) {
        if self.sync_views {
            for slot in 0..9 {
                self.independent_views.insert(slot, self.inspection_view);
            }
        } else {
            self.inspection_view = self.view_for(self.focused_slot);
        }
        self.sync_views ^= true;
    }
    pub(super) fn review_canvas(&mut self, ui: &mut egui::Ui) {
        let Some(active) = self.active else {
            ui.centered_and_justified(|ui| {
                ui.label("Select a photo to begin.");
            });
            return;
        };
        let ids = if self.step == Step::Rotation {
            self.rotation_canvas_ids(active)
        } else {
            self.comparison_ids()
        };
        if ids.is_empty() {
            ui.label("No review candidates yet. Analyze the library to begin.");
            return;
        }
        let compact = ui.available_width() < 1100.0;
        // On short windows, give the photos room and use Previous/Next instead
        // of squeezing both the canvas and a clipped thumbnail strip below it.
        // The strip can sit in a column on the left instead.
        // Easy Delete, Fix Rotation and Pick Best show this beside their
        // grid, which is their strip.
        let beside_grid = matches!(
            self.step,
            Step::EasyDelete | Step::Rotation | Step::PickBest
        );
        let side_strip = !beside_grid
            && self.preferences.strip_position == crate::core::preferences::StripPosition::Left
            && ui.available_width() >= 640.0;
        if side_strip {
            let rows = self.preferences.compact_strip;
            let (id, default) = side_strip_panel(rows);
            share_panel(ui, id);
            egui::Panel::left(id)
                .resizable(true)
                .default_size(default)
                .size_range(if rows { 140.0..=340.0 } else { 100.0..=300.0 })
                .frame(egui::Frame::new().inner_margin(egui::Margin {
                    left: 0,
                    right: 8,
                    top: 0,
                    bottom: 0,
                }))
                .show(ui, |ui| self.side_strip(ui));
        }
        let show_filmstrip = !side_strip && !beside_grid && ui.available_height() >= 360.0;
        let filmstrip_height = FILMSTRIP + 26.0 + if self.strip_names() { STRIP_NAME } else { 0.0 };
        let short = ui.ctx().content_rect().height() < 760.0;
        // What the floating bar holds: a card of another size or one with
        // stars gets a bar of its own width and height.
        let stars = self.bar_stars_shown(active);
        let shape = (compact, self.step, ids.len().min(10), stars);
        // The floating bar's height as last drawn: in a narrow panel its
        // controls can wrap to another row. Beside a grid it is one row
        // until the panel is too narrow for that.
        let bar_key = egui::Id::unique(("review_bar_height", shape));
        let controls_height = ui.data(|d| d.get_temp::<f32>(bar_key)).unwrap_or(
            match (compact && !beside_grid, short) {
                (true, true) => 80.0,
                (true, false) => 100.0,
                (false, _) => 60.0,
            },
        );
        let height = (ui.available_height()
            - controls_height
            - if show_filmstrip {
                filmstrip_height
            } else {
                0.0
            })
        .max(40.0);
        // Easy Delete and Pick Best: F shows one photo of the card at a
        // time, as large as the panel. A card of more than two photos is
        // fitted into the panel, in the rows that show its photos largest;
        // only one with too many photos for that sits in one row scrolling
        // sideways.
        let cards = matches!(self.step, Step::EasyDelete | Step::PickBest);
        let focus = cards && self.panel_focus && ids.len() > 1;
        let row = cards && !focus && ids.len() > 2;
        let fitted = if row {
            let aspects: Vec<f32> = ids.iter().map(|id| self.photo_aspect(*id, 0)).collect();
            fit_photo_rows(
                &aspects,
                ui.available_width(),
                height,
                ui.spacing().item_spacing.x,
            )
        } else {
            None
        };
        let ideal_columns = if ids.len() == 4 { 2 } else { 3 };
        let columns = if beside_grid && ids.len() == 2 {
            // A narrow panel: side by side or stacked, whichever shows the
            // photos larger for their shape.
            let ratio = if self.step == Step::Rotation {
                self.rotation_card_ratio(active)
            } else if self.step == Step::PickBest {
                ids.iter()
                    .map(|id| {
                        self.metadata.get(id).map_or(0.75, |m| {
                            super::review_card::slot_ratio(m.width, m.height, m.orientation)
                        })
                    })
                    .fold(0.0, f32::max)
            } else {
                self.delete_current
                    .map_or(0.75, |id| self.delete_card_ratio(id))
            };
            two_photo_columns(
                ui.available_width(),
                height,
                ui.spacing().item_spacing.x,
                ratio,
            )
        } else {
            ((ui.available_width() / 250.0).floor() as usize)
                .clamp(1, ideal_columns)
                .min(ids.len())
        };
        let rows = ids.len().div_ceil(columns);
        // A single comparison must fit even in a short window. Minimum row
        // height is useful only when multiple rows need a scrolling viewport.
        let row_height = if rows == 1 {
            height
        } else {
            ((height - ROW_GAP * (rows - 1) as f32) / rows as f32).max(100.0)
        };
        let focus_key = egui::Id::unique("inspection_focus_layout");
        let focus_layout = (
            self.focused_slot,
            columns,
            height.round() as u32,
            self.step.index(),
        );
        let follow_focus = ui.data(|data| data.get_temp::<(u64, usize, u32, usize)>(focus_key))
            != Some(focus_layout);
        ui.data_mut(|data| data.insert_temp(focus_key, focus_layout));
        // A click between compared selected photos lets go of a clicked one.
        // Registered first, so the photos drawn over it keep their clicks.
        let background = self.selection_compared().then(|| {
            ui.interact(
                egui::Rect::from_min_size(
                    ui.cursor().min,
                    egui::vec2(ui.available_width(), height),
                ),
                ui.scope_id().with("comparison-background"),
                Sense::click(),
            )
        });
        // Floating bars fade out even with AlwaysVisible. Review reserves the
        // wheel for zoom, so its scroll affordance must stay discoverable.
        let scroll_style = ui.spacing().scroll;
        ui.spacing_mut().scroll = egui::style::ScrollStyle::solid();
        if self.step == Step::Cull && self.swipe_shown() {
            self.swipe_canvas(ui, egui::vec2(ui.available_width(), height));
        } else if focus {
            let slot = (self.focused_slot as usize).min(ids.len() - 1);
            self.photo_canvas(
                ui,
                ids[slot],
                slot as u64,
                egui::vec2(ui.available_width(), height),
                true,
            );
            self.keep_focus_frames(&ids, slot);
        } else if let Some(rows) = fitted {
            self.fitted_photos(ui, &ids, &rows, height);
        } else if row {
            self.photo_row(ui, &ids, height, follow_focus);
        } else {
            egui::ScrollArea::vertical()
                .id_salt("inspection_canvas")
                .scroll_bar_visibility(if rows > 1 {
                    egui::scroll_area::ScrollBarVisibility::AlwaysVisible
                } else {
                    egui::scroll_area::ScrollBarVisibility::VisibleWhenNeeded
                })
                .scroll_source(egui::scroll_area::ScrollSource {
                    scroll_bar: true,
                    drag: egui::scroll_area::DragScroll::Never,
                    mouse_wheel: false,
                })
                .max_height(height)
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    for row in 0..rows {
                        if follow_focus && row == self.focused_slot as usize / columns {
                            ui.scroll_to_rect(
                                egui::Rect::from_min_size(
                                    ui.next_widget_position(),
                                    egui::vec2(ui.available_width(), row_height),
                                ),
                                Some(Align::Center),
                            );
                        }
                        ui.horizontal(|ui| {
                            let width = (ui.available_width()
                                - ui.spacing().item_spacing.x * columns.saturating_sub(1) as f32)
                                / columns as f32;
                            for column in 0..columns {
                                let slot = row * columns + column;
                                if let Some(id) = ids.get(slot) {
                                    self.photo_canvas(
                                        ui,
                                        *id,
                                        slot as u64,
                                        egui::vec2(width, row_height),
                                        self.step != Step::Rotation || slot == 1,
                                    );
                                }
                            }
                        });
                    }
                });
        }
        ui.spacing_mut().scroll = scroll_style;
        if background.is_some_and(|response| response.clicked()) {
            self.comparison_focus = None;
        }
        let bar_top = ui.cursor().top();
        ui.add_space(S1);
        // The bar's groups share one row, with a rule between them, and a
        // narrow panel moves a whole group to the next row: never a lone star
        // or the zoom slider apart from Fit. The bar keeps a width per number
        // of rows, so neither a first frame of one long row nor a window made
        // narrower leaves it wider than its rows.
        let groups_key = egui::Id::unique(("review_bar_groups", shape));
        let rows = ui.data(|d| {
            d.get_temp::<(Vec<f32>, Vec<f32>)>(groups_key)
                .map_or(0, |(_, rows)| rows.len())
        });
        floating_bar(ui, egui::Id::unique(("review_bar", shape, rows)), |ui| {
            use egui_phosphor::regular as icon;
            let mut groups = BarGroups::new(ui, groups_key);
            const NAVIGATION: &str = "Hold Ctrl or Cmd to include marked photos";
            if icon_button(
                ui,
                icon::CARET_LEFT,
                &format!("Previous photo · Up\n{NAVIGATION}"),
            )
            .clicked()
            {
                self.navigate_selection(
                    -1,
                    false,
                    ui.input(|i| i.modifiers.command || i.modifiers.ctrl),
                );
            }
            if icon_button(
                ui,
                icon::CARET_RIGHT,
                &format!("Next photo · Down\n{NAVIGATION}"),
            )
            .clicked()
            {
                self.navigate_selection(
                    1,
                    false,
                    ui.input(|i| i.modifiers.command || i.modifiers.ctrl),
                );
            }
            groups.end(ui);
            // Fix Rotation's Rotate and its link are on the card.
            let actions = self.step != Step::Rotation || !self.comparison.is_empty();
            if actions {
                groups.start(ui);
            }
            if matches!(self.step, Step::EasyDelete | Step::PickBest) {
                // A Keep/Trash switch per photo, labelled with its number
                // key. A long burst has more photos than keys: the rest
                // are switched by a click on the photo, as these are too.
                // In a group or card nobody has decided yet they say
                // so, not Keep: nothing is chosen until the user does.
                // A press sends that photo to Trash and keeps the others.
                let undecided = self.panel_undecided();
                for (side, id) in ids.iter().enumerate().take(9) {
                    let kept = !self.decision(*id).rejected;
                    let keep = (!undecided).then_some(kept);
                    let name = format!(
                        "Photo {}: {}",
                        side + 1,
                        match keep {
                            None => "not decided",
                            Some(true) => "Keep",
                            Some(false) => "Trash",
                        }
                    );
                    if named(
                        ui.add(decision_button(side, keep)),
                        egui::Role::Button,
                        &name,
                    )
                    .on_hover_text(super::review_card::keep_text(kept, side))
                    .clicked()
                    {
                        if self.step == Step::EasyDelete {
                            self.press_delete_candidate(side);
                        } else {
                            self.press_pick(*id);
                        }
                    }
                }
                // Accept and Undo are on the card beside the panel,
                // which stays in view: not here too.
                if ids.len() > 1
                        && ui
                            .selectable_label(self.panel_focus, "Focus")
                            .on_hover_text(
                                "One photo at a time: the arrows or a number show another, D sends it to Trash or back · F",
                            )
                            .clicked()
                    {
                        self.panel_focus ^= true;
                    }
            } else if self.step != Step::Rotation {
                let (all, rejected) = self.trash_button_state(active);
                let (label, hover) = selection::trash_button_text(all, rejected, ids.len() > 1);
                // Every label gets the widest one's width so toggling never
                // resizes the bar.
                let wide = selection::trash_button_width(ui, self.selection_compared());
                if icon_text_button_min(ui, true, rejected, icon::TRASH, label, wide)
                    .on_hover_text(hover)
                    .clicked()
                {
                    self.trash_button_clicked(active);
                }
            }
            if !self.comparison.is_empty() && ui.small_button("End comparison").clicked() {
                self.comparison.clear();
                self.focused_slot = 0;
            }
            if actions {
                groups.end(ui);
            }
            if stars {
                groups.start(ui);
                self.review_stars(ui, active);
                groups.end(ui);
            }
            groups.start(ui);
            self.review_view_controls(ui);
            groups.end(ui);
            groups.store(ui);
        });
        // Room for the bar as drawn now, from the next frame; a different
        // height redraws at once.
        let used = (ui.cursor().top() - bar_top).ceil();
        if (used - controls_height).abs() > 0.5 {
            ui.data_mut(|d| d.insert_temp(bar_key, used));
            ui.ctx().request_repaint();
        }
        if show_filmstrip {
            ui.add_space(S1);
            self.photos_header(ui, true);
            self.filmstrip(ui);
        }
    }
    pub(super) fn review_ratings(&mut self, ui: &mut egui::Ui, active: MediaId) {
        if self.bar_stars_shown(active) {
            ui.add_space(S2);
            self.review_stars(ui, active);
        }
        self.review_view_controls(ui);
    }
    /// Whether the review bar rates `active`. Fix Rotation stages turns
    /// only, and a video has no stars. A comparison rates each photo from
    /// its own stars on the canvas, and an Easy Delete or Pick Best card of
    /// several shows no photo as the one they would rate.
    fn bar_stars_shown(&self, active: MediaId) -> bool {
        !(self.step == Step::Rotation
            || self
                .index
                .get(&active)
                .is_some_and(|i| self.media[*i].kind == MediaKind::Video)
            || (matches!(self.step, Step::Cull | Step::Organize)
                && self.comparison_ids().len() > 1)
            || self.unmarked_active())
    }
    fn review_stars(&mut self, ui: &mut egui::Ui, active: MediaId) {
        let rating = self.selected_rating(active);
        for star in 1..=5 {
            let name = if star == 1 {
                "Rate 1 star".to_owned()
            } else {
                format!("Rate {star} stars")
            };
            if named(
                ui.add(
                    egui::Button::new(RichText::new("★").size(16.0).color(if rating >= star {
                        ACCENT
                    } else {
                        FAINT
                    }))
                    .frame(false),
                ),
                egui::Role::Button,
                &name,
            )
            .on_hover_text(if rating == star {
                "Clear rating · Ctrl/Cmd+0".to_owned()
            } else {
                format!("Rate {star} · Ctrl/Cmd+{star}")
            })
            .clicked()
            {
                // Clicking the current rating again clears it.
                self.rating(active, if rating == star { 0 } else { star });
            }
        }
    }
    fn review_view_controls(&mut self, ui: &mut egui::Ui) {
        if self
            .active
            .and_then(|id| self.index.get(&id))
            .is_some_and(|i| self.media[*i].kind == MediaKind::Video)
        {
            ui.label(
                RichText::new(format!(
                    "Space: play/pause · {}+←/→: seek 10 s",
                    super::dialogs::ALT
                ))
                .small()
                .color(MUTED),
            );
            return;
        }
        // Full-height buttons, so a row they start lines up with Sync.
        if ui.button("Fit").clicked() {
            self.fit_view();
        }
        if ui.button("1:1").on_hover_text("Actual pixels").clicked() {
            self.actual_size();
        }
        // A single photo has nothing to sync with. Fix Rotation always shows
        // the original beside its correction.
        let several = self.step == Step::Rotation || self.comparison_ids().len() > 1;
        if several
            && ui
                .selectable_label(self.sync_views, "Sync")
                .on_hover_text("Same pan and zoom for every photo · F3")
                .clicked()
        {
            self.toggle_sync();
        }
        let mut view = self.view_for(self.focused_slot);
        let fit = self.fit_zooms.get(&self.focused_slot).copied();
        let lowest = view.min_zoom(fit);
        ui.spacing_mut().slider_width = 60.0;
        // A small handle suits the floating bar.
        ui.spacing_mut().interact_size.y = 14.0;
        // In a wrapping row the slider and its percentage move to the next
        // line together rather than run past the edge.
        let caption = ui
            .painter()
            .layout_no_wrap(
                "100%".into(),
                egui::TextStyle::Small.resolve(ui.style()),
                MUTED,
            )
            .size()
            .x;
        // (A wrapping row reports its whole width as available.)
        let left = ui.max_rect().right() - ui.cursor().left();
        if ui.layout().main_wrap && left < 60.0 + caption + 2.0 * ui.spacing().item_spacing.x {
            ui.end_row();
        }
        // The slider's lowest position is Fit. Its rail is drawn a step
        // above the bar, so it reads as a slider rather than a lone circle.
        let zoomed = ui
            .scope(|ui| {
                let visuals = ui.visuals_mut();
                for state in [
                    &mut visuals.widgets.inactive,
                    &mut visuals.widgets.hovered,
                    &mut visuals.widgets.active,
                ] {
                    state.bg_fill = SELECTED;
                }
                visuals.selection.bg_fill = FAINT;
                named(
                    ui.add(
                        egui::Slider::new(&mut view.zoom, lowest..=InspectionView::MAX_ZOOM)
                            .logarithmic(true)
                            .show_value(false),
                    ),
                    egui::Role::Slider,
                    "Zoom",
                )
                .on_hover_text("Zoom")
                .changed()
            })
            .inner;
        if zoomed {
            self.set_view(self.focused_slot, view.clamped(fit));
        }
        ui.label(
            RichText::new(format!("{:.0}%", view.zoom * 100.0))
                .small()
                .color(MUTED),
        )
        .on_hover_text("Zoom relative to fitting the whole photo");
    }
    /// Whether photo-strip tiles show file names, in every step.
    pub(super) fn strip_names(&self) -> bool {
        self.preferences.show_filenames
    }
    /// One strip tile: the shared card, with its name below when enabled.
    fn strip_tile(&mut self, ui: &mut egui::Ui, position: usize, rect: egui::Rect, image: Vec2) {
        let index = self.filtered[position];
        ui.scope_builder(
            egui::UiBuilder::new()
                .id_salt(self.media[index].id)
                .max_rect(rect),
            |ui| {
                ui.set_clip_rect(ui.clip_rect().intersect(rect));
                self.card(ui, index, image.x, image.y, false);
            },
        );
        if self.strip_names() {
            let active = Some(self.media[index].id) == self.active;
            let color = if active { INK } else { MUTED };
            let mut job = egui::text::LayoutJob::simple_singleline(
                self.shown_name(&self.media[index]),
                FontId::proportional(10.0),
                color,
            );
            job.wrap = egui::text::TextWrapping::truncate_at_width(rect.width() - 4.0);
            let galley = ui.painter().layout_job(job);
            let at = egui::pos2(
                rect.center().x - galley.size().x / 2.0,
                rect.top() + image.y + (STRIP_NAME - galley.size().y) / 2.0 + 1.0,
            );
            ui.painter().with_clip_rect(rect).galley(at, galley, color);
        }
    }
    fn filmstrip(&mut self, ui: &mut egui::Ui) {
        // The strip is for orientation, the canvas for judging.
        const WIDTH: f32 = 84.0;
        const HEIGHT: f32 = 56.0;
        let name = if self.strip_names() { STRIP_NAME } else { 0.0 };
        let stride = WIDTH + ui.spacing().item_spacing.x;
        let selection_key = egui::Id::unique("filmstrip_selection");
        let previous = ui.data(|data| data.get_temp::<MediaId>(selection_key));
        let follow = previous != self.active;
        if let Some(active) = self.active {
            ui.data_mut(|data| data.insert_temp(selection_key, active));
        }
        // A folder clicked in the navigator comes to the strip's left edge;
        // the photo under review stays.
        let folder = if self.step == Step::Cull {
            self.take_folder_scroll()
        } else {
            None
        };
        egui::ScrollArea::horizontal()
            .id_salt("review_filmstrip")
            .auto_shrink([false, false])
            .max_height(HEIGHT + name + 8.0)
            .show_viewport(ui, |ui, viewport| {
                let origin = ui.max_rect().min;
                ui.set_min_size(egui::vec2(
                    (self.filtered.len() as f32 * stride - ui.spacing().item_spacing.x).max(0.0),
                    HEIGHT + name,
                ));
                let tile = |position: usize| {
                    egui::Rect::from_min_size(
                        origin + egui::vec2(position as f32 * stride, 0.0),
                        egui::vec2(WIDTH, HEIGHT),
                    )
                };
                if let Some(position) = folder {
                    ui.scroll_to_rect(tile(position), Some(Align::Min));
                } else if follow
                    && let Some(position) = self
                        .filtered
                        .iter()
                        .position(|index| Some(self.media[*index].id) == self.active)
                {
                    ui.scroll_to_rect(tile(position), Some(Align::Center));
                }
                let start = (viewport.min.x / stride).floor().max(0.0) as usize;
                let end = ((viewport.max.x / stride).ceil() as usize + 1).min(self.filtered.len());
                let cells: Vec<(usize, egui::Rect)> = (start..end)
                    .map(|position| {
                        let rect = egui::Rect::from_min_size(
                            origin + egui::vec2(position as f32 * stride, 0.0),
                            egui::vec2(WIDTH, HEIGHT + name),
                        );
                        (position, rect)
                    })
                    .collect();
                self.group_marks(ui, &cells, 0.0);
                for (position, rect) in cells {
                    self.strip_tile(ui, position, rect, egui::vec2(WIDTH, HEIGHT));
                }
            });
    }
    /// The photo strip as a vertical column beside the canvas: compact rows
    /// (or small thumbnails without names), or large tiles.
    fn side_strip(&mut self, ui: &mut egui::Ui) {
        self.photos_header(ui, true);
        let names = self.strip_names();
        let compact = self.preferences.compact_strip;
        let spacing = ui.spacing().item_spacing;
        // One column leaves room on its left for the group marks.
        let single = !compact || names;
        let gutter = if single && !self.group_best.is_empty() && self.step == Step::Cull {
            GROUP_GUTTER
        } else {
            0.0
        };
        let width = (ui.available_width() - 10.0 - gutter).max(60.0);
        let (columns, cell, image) = if compact && names {
            (1, egui::vec2(width, STRIP_ROW), None)
        } else if compact {
            let columns = ((width + spacing.x) / (STRIP_THUMB + spacing.x))
                .floor()
                .max(1.0) as usize;
            let side = ((width - spacing.x * (columns - 1) as f32) / columns as f32).floor();
            (
                columns,
                egui::vec2(side, side * 0.8),
                Some(egui::vec2(side, side * 0.8)),
            )
        } else {
            let name = if names { STRIP_NAME } else { 0.0 };
            let height = (width * 0.66).round();
            (
                1,
                egui::vec2(width, height + name),
                Some(egui::vec2(width, height)),
            )
        };
        // Rows sit closer together than tiles.
        let gap = if image.is_none() { 2.0 } else { spacing.y };
        let stride_x = cell.x + spacing.x;
        let lines = self.photo_lines(ui.ctx(), columns, cell.y, gap, super::library::SET_HEADER);
        let selection_key = egui::Id::unique("side_strip_selection");
        let previous = ui.data(|data| data.get_temp::<MediaId>(selection_key));
        let follow = previous != self.active;
        if let Some(active) = self.active {
            ui.data_mut(|data| data.insert_temp(selection_key, active));
        }
        let scroll = egui::ScrollArea::vertical()
            .id_salt(("review_side_strip", compact, names))
            .auto_shrink([false, false]);
        // A folder clicked in the navigator comes to the top of the strip;
        // the photo under review stays.
        let set_to = self
            .take_folder_scroll()
            .map(|position| lines.section_top(position));
        let folder = set_to.is_some();
        let output = crate::ui::theme::show_at(ui, scroll, set_to, |ui, viewport| {
            let origin = ui.max_rect().min;
            let at = |position: usize| {
                egui::Rect::from_min_size(
                    origin
                        + egui::vec2(
                            gutter + (position % columns) as f32 * stride_x,
                            lines.top(position),
                        ),
                    cell,
                )
            };
            ui.set_min_size(egui::vec2(gutter + width, lines.height()));
            if follow
                && !folder
                && let Some(position) = self
                    .filtered
                    .iter()
                    .position(|index| Some(self.media[*index].id) == self.active)
            {
                ui.scroll_to_rect(at(position), Some(Align::Center));
            }
            let mut cells = Vec::new();
            for line in lines.visible(viewport.top(), viewport.bottom()) {
                match line.kind {
                    LineKind::Header { group, start, end } => {
                        let rect = egui::Rect::from_min_size(
                            origin + egui::vec2(0.0, line.top),
                            egui::vec2(gutter + width, super::library::SET_HEADER),
                        );
                        self.set_header(ui, rect, group, start, end - start);
                    }
                    LineKind::Cells { start, end } => {
                        for position in start..end {
                            let rect = egui::Rect::from_min_size(
                                origin
                                    + egui::vec2(
                                        gutter + (position - start) as f32 * stride_x,
                                        line.top,
                                    ),
                                cell,
                            );
                            cells.push((position, rect));
                        }
                    }
                }
            }
            // Under the photos, so a group's band shows around them.
            self.group_marks(ui, &cells, gutter);
            for (position, rect) in cells {
                match image {
                    Some(image) => self.strip_tile(ui, position, rect, image),
                    None => self.strip_row(ui, self.filtered[position], rect),
                }
            }
            viewport
        });
        self.follow_lines(&lines, output.inner);
    }
    pub(super) fn set_compact_strip(&mut self, compact: bool) {
        if self.preferences.compact_strip != compact {
            self.preferences.compact_strip = compact;
            self.save_preferences();
        }
    }
    /// Where a reviewed photo stands in its similarity group, beside its
    /// label: the best photo offers to compare the whole group, any other
    /// photo goes to the best one.
    fn group_chip(&mut self, ui: &mut egui::Ui, id: MediaId, at: egui::Pos2, clip: egui::Rect) {
        use egui_phosphor::regular as icon;
        let Some((group, best, size)) = self.similar_group(id) else {
            return;
        };
        // A best photo the filters hide cannot be gone to: the photo under
        // review would be one D and the rating keys act on unseen.
        let mut go = true;
        let (text, hover) = if best == id {
            (
                format!("{} Best of {size} · Compare all", icon::CROWN_SIMPLE),
                format!(
                    "The best scored of {size} similar photos. Compare them side by side; the others are marked in the strip."
                ),
            )
        } else {
            let (rank, shown) = self.group_standing(ui.ctx(), id, group, best);
            let rank = ordinal(rank);
            let best = self
                .index
                .get(&best)
                .map_or_else(String::new, |i| self.shown_name(&self.media[*i]));
            go = shown;
            if shown {
                (
                    format!("{rank} of {size} · Go to best"),
                    format!("{best} scored best of these {size} similar photos."),
                )
            } else {
                (
                    format!("{rank} of {size}"),
                    format!(
                        "{best} scored best of these {size} similar photos. The filters hide it."
                    ),
                )
            }
        };
        let color = super::grouping::group_color(group);
        let galley = ui.painter().layout_no_wrap(text.clone(), medium(10.5), INK);
        let size_px = galley.size() + egui::vec2(22.0, 6.0);
        let chip = Align2::LEFT_CENTER.anchor_size(at, size_px);
        if !clip.contains_rect(chip) {
            return;
        }
        let sense = if go { Sense::click() } else { Sense::hover() };
        let response = ui
            .interact(chip, ui.scope_id().with(("group-chip", id)), sense)
            .on_hover_text(hover);
        let kind = if go {
            egui::Role::Button
        } else {
            egui::Role::Label
        };
        response.widget_info(|| egui::WidgetInfo::labeled(kind, true, &text));
        let painter = ui.painter();
        let fill = if go && response.hovered() {
            Color32::from_black_alpha(200)
        } else {
            Color32::from_black_alpha(150)
        };
        painter.rect_filled(chip, chip.height() / 2.0, fill);
        painter.circle_filled(chip.left_center() + egui::vec2(9.0, 0.0), 3.0, color);
        painter.galley(chip.min + egui::vec2(16.0, 3.0), galley, INK);
        if response.clicked() {
            self.pending_bookmark = None;
            if best == id {
                self.compare_group(group);
            } else if go {
                self.comparison.clear();
                self.set_active(best);
            }
        }
    }
    /// The photo under review's [`Self::group_rank`], and whether its
    /// group's `best` photo is among those shown. Both look through the
    /// whole library, so they are kept between frames: the rank until the
    /// grouping or a score in the group changes, the other until the photos
    /// shown do.
    fn group_standing(
        &self,
        ctx: &egui::Context,
        id: MediaId,
        group: usize,
        best: MediaId,
    ) -> (usize, bool) {
        type Groups = std::sync::Weak<HashMap<MediaId, usize>>;
        let same_groups =
            |groups: &Groups| std::ptr::eq(groups.as_ptr(), Arc::as_ptr(&self.cull_groups));
        let at = egui::Id::unique("group_standing_members");
        let cached = ctx.data(|d| d.get_temp::<(usize, Groups, Arc<Vec<MediaId>>)>(at));
        let members = match cached {
            Some((for_group, groups, members)) if for_group == group && same_groups(&groups) => {
                members
            }
            _ => {
                let members: Arc<Vec<MediaId>> = Arc::new(
                    self.cull_groups
                        .iter()
                        .filter(|(_, g)| **g == group)
                        .map(|(member, _)| *member)
                        .collect(),
                );
                let groups = Arc::downgrade(&self.cull_groups);
                ctx.data_mut(|d| d.insert_temp(at, (group, groups, members.clone())));
                members
            }
        };
        // A new analysis can change the scores without regrouping.
        let scores = members.iter().fold(0u64, |hash, member| {
            let score = self
                .analysis
                .get(member)
                .map_or(u64::MAX, |a| a.score.to_bits());
            (hash.rotate_left(5) ^ score).wrapping_mul(0x5851_f42d_4c95_7f2d)
        });
        let at = egui::Id::unique("group_standing_rank");
        let rank = match ctx.data(|d| d.get_temp::<((MediaId, usize, u64), Groups, usize)>(at)) {
            Some((key, groups, rank)) if key == (id, group, scores) && same_groups(&groups) => rank,
            _ => {
                let rank = self.group_rank(id, group);
                let groups = Arc::downgrade(&self.cull_groups);
                ctx.data_mut(|d| d.insert_temp(at, ((id, group, scores), groups, rank)));
                rank
            }
        };
        let at = egui::Id::unique("group_standing_best_shown");
        let key = (
            best,
            self.filtered.len(),
            super::library::order_checksum(&self.filtered),
        );
        let shown = match ctx.data(|d| d.get_temp::<((MediaId, usize, u64), bool)>(at)) {
            Some((for_key, shown)) if for_key == key => shown,
            _ => {
                let shown = self
                    .index
                    .get(&best)
                    .is_some_and(|index| self.filtered.contains(index));
                ctx.data_mut(|d| d.insert_temp(at, (key, shown)));
                shown
            }
        };
        (rank, shown)
    }
    /// Ties the photos of each similarity group together in a strip: a bar
    /// in the `gutter` beside one column, else a line under the photos.
    /// The shown photo's group gets a soft band too, so its best photo and
    /// the ones it beat read as one set.
    fn group_marks(&self, ui: &egui::Ui, cells: &[(usize, egui::Rect)], gutter: f32) {
        if self.step != Step::Cull || self.group_best.is_empty() {
            return;
        }
        let group_of = |position: usize| {
            let id = self.media[self.filtered[position]].id;
            self.similar_group(id).map(|(group, ..)| group)
        };
        let current = self
            .active
            .and_then(|id| self.similar_group(id))
            .map(|(group, ..)| group);
        let painter = ui.painter();
        let beside = gutter > 0.0;
        // Consecutive photos of one group, by their first and last cell.
        let mut runs: Vec<(usize, egui::Rect, egui::Rect)> = Vec::new();
        for (position, rect) in cells {
            let Some(group) = group_of(*position) else {
                continue;
            };
            match runs.last_mut() {
                Some((g, _, last))
                    if *g == group
                        && *position > 0
                        && group_of(*position - 1) == Some(group)
                        && (beside || (rect.top() - last.top()).abs() < 1.0) =>
                {
                    *last = *rect
                }
                _ => runs.push((group, *rect, *rect)),
            }
        }
        for (group, first, last) in runs {
            let color = super::grouping::group_color(group);
            let shown = current == Some(group);
            let strength = if shown { 1.0 } else { 0.45 };
            if beside {
                if shown {
                    let band = egui::Rect::from_min_max(
                        egui::pos2(first.left() - gutter, first.top() - 2.0),
                        egui::pos2(last.right() + 2.0, last.bottom() + 2.0),
                    );
                    painter.rect_filled(band, R_CONTROL, color.gamma_multiply(0.12));
                }
                let bar = egui::Rect::from_min_max(
                    egui::pos2(first.left() - gutter + 2.0, first.top() + 3.0),
                    egui::pos2(first.left() - gutter + 5.0, last.bottom() - 3.0),
                );
                painter.rect_filled(bar, 1.5, color.gamma_multiply(strength));
            } else {
                let line = egui::Rect::from_min_max(
                    egui::pos2(first.left() + 3.0, first.bottom() + 1.5),
                    egui::pos2(last.right() - 3.0, first.bottom() + 4.0),
                );
                painter.rect_filled(line, 1.25, color.gamma_multiply(strength));
            }
        }
    }

    pub(super) fn photo_canvas(
        &mut self,
        ui: &mut egui::Ui,
        id: MediaId,
        slot: u64,
        size: Vec2,
        corrected: bool,
    ) {
        if let Some(index) = self.index.get(&id).copied()
            && self.media[index].kind == MediaKind::Video
        {
            self.video_canvas(ui, id, slot, size);
            return;
        }
        let count = if self.step == Step::Rotation {
            self.rotation_canvas_ids(id).len()
        } else {
            self.comparison_ids().len().max(1)
        };
        self.canvas_drag.begin_frame(
            ui.ctx(),
            egui::Id::unique(("review-pan", self.step, self.comparison_ids())),
        );
        let (rect, response) = ui.allocate_exact_size(size, Sense::click_and_drag());
        if !ui.is_rect_visible(rect) {
            return;
        }
        response.context_menu(|ui| self.review_context_menu(ui, id));
        let pan = self.canvas_drag.take_pan_delta(ui, &response);
        if let Some(delta) = pan {
            self.active = Some(id);
            self.focused_slot = slot;
            let mut view = self.view_for(slot);
            // At Fit the whole photo is on screen: a drag still counts as a
            // pan, so it never clicks, but the photo stays put.
            if !view.shows_whole_photo(self.fit_zooms.get(&slot).copied()) {
                view.pan[0] += delta.x;
                view.pan[1] += delta.y;
                self.set_view(slot, view);
            }
            ui.ctx().request_repaint();
        }
        // Many compared photos are small: their thumbnails do. A large slot
        // (one photo, a few, or a card's row) takes the 2048 px preview.
        let large = count <= 4
            || rect.width().max(rect.height()) * ui.ctx().pixels_per_point()
                > crate::core::pipeline::THUMB_EDGE as f32 * 1.15;
        let texture = self.texture(id, large).or_else(|| self.texture(id, false));
        if count == 1 && self.textures.contains_key(&(id, true)) {
            self.prefetch_neighbours(id);
        }
        let d = self.decision(id);
        // Compared photos sit on soft cards; the focused one is outlined.
        if count > 1 {
            ui.painter().rect_filled(rect, R_SURFACE, CHROME);
        }
        // The outline shows what D acts on. Compared selected photos are all
        // outlined until one is clicked, which then stands out alone. Easy
        // Delete outlines nothing: an outline could be read as Keep or Trash.
        // Fix Rotation shows one photo twice: nothing to pick.
        let faint = Stroke::new(1.5, ACCENT.gamma_multiply(0.85));
        let outline = if count > 1 && self.selection_compared() {
            match self.focused_comparison_photo() {
                Some(focus) => (focus == id).then_some(Stroke::new(3.0, ACCENT)),
                None => Some(faint),
            }
        } else {
            (count > 1
                && self.focused_slot == slot
                && !matches!(self.step, Step::EasyDelete | Step::Rotation))
            .then_some(faint)
        };
        if let Some(stroke) = outline {
            ui.painter()
                .rect_stroke(rect, R_SURFACE, stroke, StrokeKind::Inside);
        }
        let content = egui::Rect::from_min_max(
            rect.min + egui::vec2(SLOT_MARGIN, SLOT_LABEL),
            rect.max - egui::vec2(SLOT_MARGIN, SLOT_MARGIN),
        );
        let mut view = self.view_for(slot);
        let turns = if !corrected {
            0
        } else if self.step == Step::Rotation {
            // The staged turn, or the suggestion not taken yet.
            self.rotation_after(id).map_or(0, |(turns, _)| turns)
        } else {
            self.preview_turns(id)
        };
        let known_size = self
            .metadata
            .get(&id)
            .is_some_and(|m| m.width > 0 && m.height > 0);
        let source = self
            .metadata
            .get(&id)
            .filter(|m| m.width > 0 && m.height > 0)
            .map(|m| {
                if (5..=8).contains(&m.orientation) {
                    [m.height, m.width]
                } else {
                    [m.width, m.height]
                }
            })
            .or_else(|| {
                texture
                    .as_ref()
                    .map(|t| [t.resolution()[0] as u32, t.resolution()[1] as u32])
            });
        let mut detail = false;
        // Where "see Details" is drawn, while this photo's preview failed.
        let mut unavailable = None;
        if let Some(source) = source {
            let ppp = ui.ctx().pixels_per_point();
            let viewport = [content.width(), content.height()];
            let fit = InspectionView::fit_zoom(source, viewport, turns, ppp);
            self.fit_zooms.insert(slot, fit);
            // After a resize a view at Fit still fits, and one now below the
            // new Fit snaps to it. Synced views follow the focused photo, so
            // photos of different shapes cannot pull the shared view apart.
            let limited = view.clamped(Some(fit));
            if limited != view && (!self.sync_views || slot == self.focused_slot) {
                view = limited;
                if self.sync_views {
                    self.inspection_view = view;
                } else {
                    self.independent_views.insert(slot, view);
                }
                ui.ctx().request_repaint();
            }
            let scale = view.scale(source, viewport, turns, ppp);
            if let Some(texture) = texture.as_ref() {
                paint_region(
                    ui,
                    texture,
                    content,
                    source,
                    inspection::Region::full(source[0], source[1]),
                    view,
                    turns,
                );
            }
            let preview = texture
                .as_ref()
                .map(|t| [t.resolution()[0] as u32, t.resolution()[1] as u32]);
            // Only a size read from metadata can show the preview is complete;
            // the texture fallback above would always look complete. 1:1 is an
            // explicit request for source pixels and always loads them.
            let complete = !view.actual_size
                && known_size
                && preview
                    .is_some_and(|preview| InspectionView::preview_is_complete(source, preview));
            let needs_original =
                !complete && view.needs_original(source, preview, viewport, turns, ppp);
            if needs_original
                && (view.actual_size
                    || view.zoom > 1.0
                    || self.view_started.elapsed() >= Duration::from_millis(300))
                && let Some(region) = view.visible_region(source, viewport, turns, ppp)
                && let Some(index) = self.index.get(&id).copied()
                && self.media[index].kind != MediaKind::Video
            {
                let request = InspectionRequest {
                    slot,
                    media: self.media[index].clone(),
                    region,
                    output_edge: (region.width.max(region.height) as f32 * scale * ppp)
                        .ceil()
                        .clamp(1.0, 4096.0) as u32,
                    allow_large: self.limits.open_large.contains(&id),
                };
                // The decoder takes a few requests at a time, in order: the
                // focused photo and the one under the pointer go first, the
                // others as drawn. One past its queue gets its turn in a
                // later frame, as earlier ones complete.
                let first = slot == self.focused_slot || response.hovered();
                let frame = self
                    .inspection_frames
                    .get(&slot)
                    .filter(|frame| frame.request == request);
                let failed = frame.is_some_and(|frame| frame.texture.is_none());
                let queued = frame.is_none() && !first && self.detail_queue_full();
                // More than four photos show thumbnails, too small to stand
                // in for detail. The 2048 px preview does: loaded when the
                // detail failed, and only if already in memory while the
                // detail waits behind the other photos'.
                if !large && (failed || queued) {
                    let preview = if failed {
                        self.texture(id, true)
                    } else {
                        let tick = self.tick;
                        self.textures.get_mut(&(id, true)).map(|texture| {
                            texture.used = tick;
                            texture.handle.clone()
                        })
                    };
                    if let Some(preview) = preview {
                        paint_region(
                            ui,
                            &preview,
                            content,
                            source,
                            inspection::Region::full(source[0], source[1]),
                            view,
                            turns,
                        );
                    }
                }
                let mut refused = None;
                if let Some(frame) = self
                    .inspection_frames
                    .get(&slot)
                    .filter(|frame| frame.request == request)
                {
                    if let Some(texture) = &frame.texture {
                        paint_region(ui, texture, content, source, region, view, turns);
                        detail = true;
                    }
                    refused = frame.too_large;
                    if let Some(error) = frame.error.as_ref().filter(|_| refused.is_none()) {
                        ui.painter().text(
                            rect.left_bottom() + egui::vec2(10.0, -8.0),
                            Align2::LEFT_BOTTOM,
                            "Detail unavailable · preview retained",
                            FontId::proportional(11.0),
                            RED,
                        );
                        response.clone().on_hover_text(error);
                    }
                } else if !queued {
                    self.detail_loading_label(ui, rect, slot, id);
                }
                if let Some(too_large) = refused {
                    let card = egui::Rect::from_min_max(
                        content.left_bottom() - egui::vec2(0.0, 150.0),
                        content.left_bottom() + egui::vec2(content.width().min(400.0), 0.0),
                    );
                    ui.scope_builder(
                        egui::UiBuilder::new()
                            .max_rect(card)
                            .layout(egui::Layout::bottom_up(Align::Min)),
                        |ui| self.large_photo_card(ui, id, too_large),
                    );
                }
                if first {
                    self.inspection_wanted.insert(0, request);
                } else {
                    self.inspection_wanted.push(request);
                }
            } else if needs_original {
                ui.ctx().request_repaint_after(Duration::from_millis(300));
            }
        }
        if let Some(texture) = &texture {
            self.held.insert(
                slot,
                Held {
                    id,
                    handle: texture.clone(),
                    turns,
                    shown: Instant::now(),
                },
            );
        } else if !detail {
            // Until this photo's pixels arrive, Cull's single view keeps the
            // previous photo on screen rather than flashing an empty canvas.
            // Guided comparisons never do: their pills, badges and keys
            // already belong to the new photo, so they show it loading.
            let hold = self.step == Step::Cull && count == 1;
            let held = self
                .held
                .get(&slot)
                .filter(|held| hold && held.id != id && held.shown.elapsed() < HOLD)
                .map(|held| (held.handle.clone(), held.turns));
            let failed = self.failures.contains_key(&id);
            if let Some((handle, turns)) = held.filter(|_| !failed) {
                paint_image(ui, &handle, content, 1.0, Vec2::ZERO, turns);
                ui.ctx().request_repaint_after(HOLD);
            } else if failed {
                let font = FontId::proportional(13.0);
                let mut job = egui::text::LayoutJob::simple_singleline(
                    "Preview unavailable · ".into(),
                    font.clone(),
                    MUTED,
                );
                job.append("see Details", 0.0, egui::TextFormat::simple(font, ACCENT));
                let galley = ui.painter().layout_job(job);
                let at = content.center() - galley.size() / 2.0;
                unavailable = Some(egui::Rect::from_min_size(at, galley.size()));
                ui.painter().galley(at, galley, MUTED);
            } else if self.view_started.elapsed() >= LOADING_TEXT_DELAY {
                ui.painter().text(
                    content.center(),
                    Align2::CENTER_CENTER,
                    "Loading preview…",
                    FontId::proportional(13.0),
                    MUTED,
                );
            } else {
                ui.ctx().request_repaint_after(LOADING_TEXT_DELAY);
            }
        }
        // Decision pills, badges and stars appear with the photo's own pixels.
        let pixels = texture.is_some() || detail;
        response.widget_info(|| {
            egui::WidgetInfo::selected(
                egui::Role::Button,
                true,
                self.focused_slot == slot,
                format!(
                    "Photo {}: {} · {}",
                    slot + 1,
                    self.index
                        .get(&id)
                        .map(|index| self.shown_name(&self.media[*index]))
                        .unwrap_or_default(),
                    if detail { "Original detail" } else { "Preview" }
                ),
            )
        });
        if detail {
            ui.painter().text(
                rect.left_bottom() + egui::vec2(10.0, -8.0),
                Align2::LEFT_BOTTOM,
                if view.actual_size && view.zoom == 1.0 {
                    "Original · 1:1"
                } else {
                    "Original detail"
                },
                FontId::proportional(10.0),
                ACCENT,
            );
        }
        if self.index.contains_key(&id) {
            // The photo's name shows under its strip tile and over Details,
            // so a photo here is labelled only by its number when there are
            // several: the number Details lists it under, and in Easy Delete
            // and Pick Best its key. Fix Rotation shows one photo twice and
            // needs none. Cull and Organize add any issue analysis found.
            let mut label = if count > 1 && self.step != Step::Rotation {
                (slot + 1).to_string()
            } else {
                String::new()
            };
            if matches!(self.step, Step::Cull | Step::Organize)
                && let Some(analysis) = self.analysis.get(&id)
            {
                for issue in &analysis.issues {
                    if !label.is_empty() {
                        label.push_str(" · ");
                    }
                    label.push_str(issue);
                }
            }
            // Leave room for the Keep/Trash pill in the top-right corner.
            let pill = matches!(self.step, Step::EasyDelete | Step::PickBest) || d.rejected;
            let mut label_clip = rect;
            if pill {
                // Pick Best and Easy Delete add a star beside it.
                label_clip.max.x -= if self.step == Step::PickBest
                    || (self.step == Step::EasyDelete && self.delete_suggested_keeper(id))
                {
                    150.0
                } else {
                    104.0
                };
            }
            let shown = ui.painter().with_clip_rect(label_clip).text(
                rect.left_top() + egui::vec2(10.0, 14.0),
                Align2::LEFT_CENTER,
                label,
                FontId::proportional(11.0),
                MUTED,
            );
            if self.comparison_ids().len() == 1 {
                let gap = if shown.width() > 0.0 { 8.0 } else { 0.0 };
                self.group_chip(
                    ui,
                    id,
                    shown.right_center() + egui::vec2(gap, 0.0),
                    label_clip,
                );
            }
        }
        if let Some(warning) = self.image_warnings.get(&id) {
            let area = egui::Rect::from_min_size(
                rect.left_top() + egui::vec2(10.0, 28.0),
                egui::vec2(130.0, 20.0),
            );
            ui.painter().with_clip_rect(rect).text(
                area.left_center(),
                Align2::LEFT_CENTER,
                "Preview warning",
                FontId::proportional(11.0),
                egui::Color32::from_rgb(233, 191, 116),
            );
            ui.interact(
                area,
                ui.scope_id().with(("image-warning", id)),
                egui::Sense::hover(),
            )
            .on_hover_text(warning);
        }
        // A photo going to Trash is edged in red, as on the grid, and stays
        // at full brightness so it can still be compared with the keeper.
        if pixels && d.rejected {
            ui.painter().with_clip_rect(rect).rect_stroke(
                rect,
                R_TILE,
                Stroke::new(TRASH_EDGE, RED),
                egui::StrokeKind::Inside,
            );
        }
        if pixels && matches!(self.step, Step::EasyDelete | Step::PickBest) {
            // Nothing decided in its group or card, or the photo kept: no
            // pill, only the suggestion's star where it would be. Only Trash
            // is marked.
            let pill = if self.panel_undecided() || !d.rejected {
                Align2::RIGHT_TOP.anchor_size(rect.right_top() + egui::vec2(-S2, S2), Vec2::ZERO)
            } else {
                decision_pill(ui.painter(), rect, !d.rejected)
            };
            let suggested = if self.step == Step::PickBest {
                self.pick_review
                    .cluster_of(id)
                    .is_some_and(|c| c.best() == id)
            } else {
                self.delete_suggested_keeper(id)
            };
            if suggested {
                let badge = suggested_badge(ui.painter(), pill);
                let why = if self.step == Step::PickBest {
                    self.pick_review
                        .cluster_of(id)
                        .map(|c| self.pick_keep_why(c))
                } else {
                    self.delete_keep_why(id)
                };
                if let Some(why) = why {
                    ui.interact(
                        badge,
                        ui.scope_id().with(("suggested", slot)),
                        Sense::hover(),
                    )
                    .on_hover_text(why);
                }
            }
        } else if pixels && d.rejected {
            decision_pill(ui.painter(), rect, false);
        }
        // In a comparison each photo carries its own stars, so several can be
        // rated without changing focus. Single view keeps the toolbar stars.
        if pixels
            && matches!(self.step, Step::Cull | Step::Organize)
            && self.comparison_ids().len() > 1
        {
            self.slot_stars(ui, rect, id);
        }
        // Photos compared in Easy Delete or Pick Best switch between Keep
        // and Trash when clicked. A single photo does not: a click there is
        // too easily meant for the photo itself, and its number or D marks it.
        let marks = matches!(self.step, Step::EasyDelete | Step::PickBest) && count > 1;
        // A failed preview's empty slot opens Details, which says why. Where
        // a click marks the photo, only the message itself does.
        let explains = unavailable.filter(|message| {
            let on = |pos: Option<egui::Pos2>| pos.is_some_and(|p| message.expand(4.0).contains(p));
            !marks || on(response.hover_pos()) || on(response.interact_pointer_pos())
        });
        if explains.is_some() && response.hovered() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        let explain = pan.is_none() && response.clicked() && explains.is_some();
        if explain {
            self.inspector = true;
        }
        if pan.is_none() && response.clicked() && !explain && marks {
            if self.step == Step::EasyDelete {
                self.press_delete_candidate(slot as usize);
            } else {
                self.press_pick(id);
            }
        }
        if response.clicked() {
            self.pending_bookmark = None;
            self.active = Some(id);
            self.focused_slot = slot;
            // Among compared selected photos, D now marks only this one.
            if count > 1 && matches!(self.step, Step::Cull | Step::Organize) {
                self.comparison_focus = Some(id);
            }
        }
        if response.hovered() {
            // Scrolling zooms, and so does a trackpad pinch (or Ctrl+scroll,
            // which egui reports as a zoom instead of a scroll). A mostly
            // sideways swipe is not a zoom: a card's row scrolls with it.
            // The card steps' panel zooms at half the rate, so a swipe meant
            // to move along the row does not jump the zoom.
            let (scroll, pinch) = ui.input(|i| (i.smooth_scroll_delta, i.zoom_delta()));
            let delta = if sideways(scroll) { 0.0 } else { scroll.y };
            let rate = if matches!(
                self.step,
                Step::EasyDelete | Step::PickBest | Step::Rotation
            ) {
                0.0015
            } else {
                0.003
            };
            let factor = (delta * rate).exp() * pinch;
            if factor != 1.0 {
                self.focused_slot = slot;
                let anchor = response
                    .hover_pos()
                    .map_or(egui::Vec2::ZERO, |pointer| pointer - rect.center());
                self.zoom_view_at(factor, anchor);
            }
        }
        if pan.is_none() && response.double_clicked() {
            self.focused_slot = slot;
            if self.view_for(slot).actual_size {
                self.fit_view();
            } else {
                self.actual_size();
            }
        }
    }
}

fn paint_region(
    ui: &egui::Ui,
    texture: &TextureHandle,
    rect: egui::Rect,
    source: [u32; 2],
    region: inspection::Region,
    view: InspectionView,
    turns: u8,
) {
    paint_region_clipped(ui, texture, rect, rect, source, region, view, turns);
}
/// [`paint_region`] showing only the part inside `clip`, as swipe compare
/// does either side of its divider.
#[allow(clippy::too_many_arguments)]
pub(super) fn paint_region_clipped(
    ui: &egui::Ui,
    texture: &TextureHandle,
    rect: egui::Rect,
    clip: egui::Rect,
    source: [u32; 2],
    region: inspection::Region,
    view: InspectionView,
    turns: u8,
) {
    let scale = view.scale(
        source,
        [rect.width(), rect.height()],
        turns,
        ui.ctx().pixels_per_point(),
    );
    let center = rect.center() + egui::vec2(view.pan[0], view.pan[1]);
    let mut mesh = egui::Mesh::with_texture(texture.id());
    for ([x, y], uv) in [
        ([region.x, region.y], egui::pos2(0.0, 0.0)),
        ([region.x + region.width, region.y], egui::pos2(1.0, 0.0)),
        (
            [region.x + region.width, region.y + region.height],
            egui::pos2(1.0, 1.0),
        ),
        ([region.x, region.y + region.height], egui::pos2(0.0, 1.0)),
    ] {
        let [x, y] = inspection::rotate(
            [
                (x as f32 - source[0] as f32 / 2.0) * scale,
                (y as f32 - source[1] as f32 / 2.0) * scale,
            ],
            turns,
        );
        mesh.vertices.push(egui::epaint::Vertex {
            pos: center + egui::vec2(x, y),
            uv,
            color: Color32::WHITE,
        });
    }
    mesh.indices = vec![0, 1, 2, 0, 2, 3];
    ui.painter()
        .with_clip_rect(clip.intersect(rect))
        .add(egui::Shape::mesh(mesh));
}

/// The image a canvas slot last showed. See `PhotoSortApp::held`.
pub(super) struct Held {
    id: MediaId,
    handle: TextureHandle,
    turns: u8,
    shown: Instant,
}
/// How long a slot keeps showing the previous photo while the next loads.
const HOLD: Duration = Duration::from_millis(700);
/// How long a slot stays quiet before saying the preview is loading.
const LOADING_TEXT_DELAY: Duration = Duration::from_millis(250);

impl PhotoSortApp {
    /// Requests the previews of the photos before and after `id` in view
    /// order, so stepping to them is instant. Once per active photo, and
    /// only after its own preview has arrived, so it never delays it.
    fn prefetch_neighbours(&mut self, id: MediaId) {
        if self.prefetched_for == Some(id) {
            return;
        }
        self.prefetched_for = Some(id);
        let Some(position) = self
            .index
            .get(&id)
            .and_then(|index| self.filtered.iter().position(|i| i == index))
        else {
            return;
        };
        for next in [position + 1, position.wrapping_sub(1)] {
            if let Some(&index) = self.filtered.get(next)
                && self.media[index].kind != MediaKind::Video
            {
                let _ = self.texture(self.media[index].id, true);
            }
        }
    }
}

/// Height reserved for the filmstrip below the review canvas.
impl PhotoSortApp {
    /// A card's photos fitted into the panel by `fit_photo_rows`: each row
    /// centred, the rows together centred in the panel's height.
    fn fitted_photos(
        &mut self,
        ui: &mut egui::Ui,
        ids: &[MediaId],
        rows: &[Vec<Vec2>],
        height: f32,
    ) {
        let gap = ui.spacing().item_spacing.x;
        let area =
            egui::Rect::from_min_size(ui.cursor().min, egui::vec2(ui.available_width(), height));
        let used = rows.iter().map(|row| row[0].y).sum::<f32>() + ROW_GAP * (rows.len() - 1) as f32;
        let mut top = area.top() + ((height - used) / 2.0).max(0.0);
        let mut slot = 0;
        for row in rows {
            let wide = row.iter().map(|size| size.x).sum::<f32>() + gap * (row.len() - 1) as f32;
            let mut left = area.left() + ((area.width() - wide) / 2.0).max(0.0);
            for size in row {
                let rect = egui::Rect::from_min_size(egui::pos2(left, top), *size);
                ui.scope_builder(egui::UiBuilder::new().max_rect(rect), |ui| {
                    self.photo_canvas(ui, ids[slot], slot as u64, *size, true);
                });
                left += size.x + gap;
                slot += 1;
            }
            top += row[0].y + ROW_GAP;
        }
        ui.advance_cursor_after_rect(area);
    }
    /// A card with too many photos to fit them all at a useful size, in one
    /// row: each as tall as the panel allows within half its width, so two
    /// are always side by side, the row scrolling sideways with its bar (the
    /// wheel zooms) and following the focused photo.
    fn photo_row(&mut self, ui: &mut egui::Ui, ids: &[MediaId], height: f32, follow: bool) {
        let gap = ui.spacing().item_spacing.x;
        let half = ((ui.available_width() - gap) / 2.0).max(100.0);
        let tall = height - ui.spacing().scroll.allocated_width();
        let widths: Vec<f32> = ids
            .iter()
            .map(|id| {
                let photo = (tall - SLOT_LABEL - SLOT_MARGIN) * self.photo_aspect(*id, 0);
                (photo + 2.0 * SLOT_MARGIN).min(half)
            })
            .collect();
        // Each card's row scrolls on its own: the next opens at its start.
        egui::ScrollArea::horizontal()
            .id_salt(("inspection_row", ids.first().copied()))
            .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysVisible)
            .scroll_source(egui::scroll_area::ScrollSource {
                scroll_bar: true,
                drag: egui::scroll_area::DragScroll::Never,
                mouse_wheel: false,
            })
            .max_height(height)
            .auto_shrink([false, false])
            .show(ui, |ui| {
                // A two-finger swipe across the row scrolls it; the canvas
                // leaves a mostly sideways one alone (see `sideways`).
                let swipe = ui.input(|i| i.smooth_scroll_delta);
                let over = ui
                    .ctx()
                    .pointer_hover_pos()
                    .is_some_and(|pointer| ui.clip_rect().contains(pointer));
                if over && swipe.x != 0.0 && sideways(swipe) {
                    ui.scroll_with_delta(egui::vec2(swipe.x, 0.0));
                }
                ui.horizontal(|ui| {
                    for (slot, id) in ids.iter().enumerate() {
                        let size = egui::vec2(widths[slot], tall);
                        if follow && slot as u64 == self.focused_slot {
                            ui.scroll_to_rect(
                                egui::Rect::from_min_size(ui.next_widget_position(), size),
                                Some(Align::Center),
                            );
                        }
                        self.photo_canvas(ui, *id, slot as u64, size, true);
                    }
                });
            });
    }
    /// In focus, the card's other photos of the same size are asked for in
    /// the focused one's view too, so their detail is decoded and kept:
    /// flipping to one shows it at once, never its preview first.
    fn keep_focus_frames(&mut self, ids: &[MediaId], focused: usize) {
        let Some(request) = self
            .inspection_wanted
            .iter()
            .find(|r| r.slot == focused as u64)
            .cloned()
        else {
            return;
        };
        let shape = |app: &Self, id: &MediaId| {
            app.metadata
                .get(id)
                .map(|m| (m.width, m.height, m.orientation))
        };
        let Some(focused_shape) = shape(self, &ids[focused]) else {
            return;
        };
        for (slot, id) in ids.iter().enumerate() {
            if slot == focused || shape(self, id) != Some(focused_shape) {
                continue;
            }
            if let Some(index) = self.index.get(id).copied() {
                let mut other = request.clone();
                other.slot = slot as u64;
                other.media = self.media[index].clone();
                other.allow_large = self.limits.open_large.contains(id);
                self.inspection_wanted.push(other);
            }
        }
    }
    /// Whether the card's panel shows one photo at a time (F).
    pub(super) fn focus_active(&self) -> bool {
        let shown = match self.step {
            Step::EasyDelete => self.delete_panel && self.delete_current.is_some(),
            Step::PickBest => self.pick_panel && self.pick_current.is_some(),
            _ => false,
        };
        self.panel_focus && shown && self.comparison_ids().len() > 1
    }
    /// F: the panel shows one photo of the card at a time, or all again.
    pub(super) fn toggle_panel_focus(&mut self) {
        let shown = match self.step {
            Step::EasyDelete => self.delete_panel && self.delete_current.is_some(),
            Step::PickBest => self.pick_panel && self.pick_current.is_some(),
            _ => false,
        };
        if shown && self.comparison_ids().len() > 1 {
            self.panel_focus ^= true;
        }
    }
    /// The arrows in focus: the previous or next photo of the card, round
    /// from the last to the first. The view and its detail stay as they are.
    pub(super) fn flip_focus(&mut self, delta: isize) {
        let ids = self.comparison_ids();
        if ids.len() < 2 {
            return;
        }
        let next = (self.focused_slot as isize + delta).rem_euclid(ids.len() as isize) as usize;
        if self.step == Step::PickBest {
            self.set_active(ids[next]);
        } else {
            self.active = Some(ids[next]);
        }
        self.focused_slot = next as u64;
    }
}

/// Whether a scroll is mostly sideways: a swipe along a card's row, not a
/// zoom. A trackpad swipe is never perfectly level, so it counts as sideways
/// unless it goes at least twice as far up or down as across.
pub(super) fn sideways(scroll: Vec2) -> bool {
    scroll.y.abs() <= scroll.x.abs() * 2.0
}

/// A compared photo's slot: the strip over the photo for its number and
/// marks, and the margin on its other sides.
const SLOT_LABEL: f32 = 28.0;
const SLOT_MARGIN: f32 = 8.0;
/// The gap between rows of compared photos.
const ROW_GAP: f32 = 10.0;

/// Groups of controls in a wrapping floating bar. Each group starts on the
/// current row after a rule when its width as last drawn fits there, and on
/// the next row otherwise. Rows of different widths are centred under each
/// other.
struct BarGroups {
    key: egui::Id,
    /// Group and row widths as last drawn.
    last: (Vec<f32>, Vec<f32>),
    groups: Vec<f32>,
    rows: Vec<f32>,
    group_start: egui::Pos2,
    /// Where the current row's controls start, after its centring space.
    row_start: f32,
    indent: f32,
}
impl BarGroups {
    /// The rule between two groups.
    const RULE: f32 = 11.0;
    fn new(ui: &mut egui::Ui, key: egui::Id) -> Self {
        let mut groups = Self {
            key,
            last: ui.data(|d| d.get_temp(key)).unwrap_or_default(),
            groups: Vec::new(),
            rows: Vec::new(),
            group_start: ui.cursor().min,
            row_start: 0.0,
            indent: 0.0,
        };
        groups.indent_row(ui);
        groups
    }
    fn indent_row(&mut self, ui: &mut egui::Ui) {
        let rows = &self.last.1;
        let widest = rows.iter().copied().fold(0.0, f32::max);
        self.indent = match rows.get(self.rows.len()) {
            Some(width) if rows.len() > 1 => ((widest - width) / 2.0).floor().max(0.0),
            _ => 0.0,
        };
        ui.add_space(self.indent);
        self.row_start = ui.cursor().left();
    }
    fn start(&mut self, ui: &mut egui::Ui) {
        let width = self.last.0.get(self.groups.len()).copied().unwrap_or(0.0);
        // Room as if the row were not indented, so centring never moves a
        // group to another row. (A wrapping row reports its whole width as
        // available.)
        let left = ui.max_rect().right() - ui.cursor().left() + self.indent;
        if width + Self::RULE + ui.spacing().item_spacing.x > left {
            self.rows.push(ui.cursor().left() - self.row_start);
            ui.end_row();
            self.indent_row(ui);
        } else {
            divider(ui);
        }
        self.group_start = ui.cursor().min;
    }
    fn end(&mut self, ui: &egui::Ui) {
        let end = ui.cursor().min;
        // A group that wrapped inside itself needs a row of its own.
        self.groups.push(if end.y > self.group_start.y + 0.5 {
            ui.max_rect().width()
        } else {
            (end.x - self.group_start.x).max(0.0)
        });
    }
    fn store(mut self, ui: &egui::Ui) {
        self.rows.push(ui.cursor().left() - self.row_start);
        let same = |a: &[f32], b: &[f32]| {
            a.len() == b.len() && a.iter().zip(b).all(|(a, b)| (a - b).abs() <= 0.5)
        };
        if !same(&self.groups, &self.last.0) || !same(&self.rows, &self.last.1) {
            ui.data_mut(|d| d.insert_temp(self.key, (self.groups, self.rows)));
            ui.ctx().request_repaint();
        }
    }
}

/// Two photos in the panel beside a grid: side by side (2 columns) or
/// stacked (1), whichever shows them larger once each slot's label strip and
/// margins and the gap between them are taken out. `ratio` is the photos'
/// height over width; a tie goes side by side, the way their card shows them.
fn two_photo_columns(width: f32, height: f32, gap: f32, ratio: f32) -> usize {
    let photo = |slot_width: f32, slot_height: f32| {
        (slot_width - 2.0 * SLOT_MARGIN).min((slot_height - SLOT_LABEL - SLOT_MARGIN) / ratio)
    };
    let side_by_side = photo((width - gap) / 2.0, height);
    let stacked = photo(width, (height - ROW_GAP) / 2.0);
    if side_by_side >= stacked { 2 } else { 1 }
}

/// The shortest a fitted photo may be before its card's row scrolls
/// sideways instead (unless that row would show it shorter still).
const MIN_FITTED: f32 = 200.0;

/// A card's photos fitted into the panel, every one on screen: split in
/// order into rows, each row as tall as the width allows for its photos'
/// shapes (a justified grid), and the rows sharing the height so none grows
/// past another while that one has to shrink. Of one row, two and so on,
/// the one whose smallest photo is largest wins; another row has to make it
/// a tenth larger. `aspects` are the photos' widths over heights. The
/// slots' sizes, row by row, or None when the smallest photo would be
/// shorter than `MIN_FITTED` and clearly smaller than the sideways row
/// would show it.
fn fit_photo_rows(aspects: &[f32], width: f32, height: f32, gap: f32) -> Option<Vec<Vec<Vec2>>> {
    // What the sideways row shows: each photo as tall as the panel within
    // half its width.
    let half = (width - gap) / 2.0 - 2.0 * SLOT_MARGIN;
    let scrolled = aspects
        .iter()
        .map(|a| (height - SLOT_LABEL - SLOT_MARGIN).min(half / a))
        .fold(f32::INFINITY, f32::min);
    // Every photo on screen is worth a little of their size: fitted, they
    // may come out a twentieth smaller than that row shows them.
    let floor = MIN_FITTED.min(scrolled * 0.95);
    // No row of photos at least `floor` tall fits when their area alone
    // is more than the panel's: a long burst scrolls without trying.
    let total: f32 = aspects.iter().sum();
    if floor * floor * total > width * height {
        return None;
    }
    // sums[i]: the first i photos' aspects added up.
    let sums: Vec<f32> = std::iter::once(0.0)
        .chain(aspects.iter().scan(0.0, |sum, a| {
            *sum += a;
            Some(*sum)
        }))
        .collect();
    // The photo height that fills the width with photos from..to side by
    // side.
    let limit = |from: usize, to: usize| {
        let count = (to - from) as f32;
        let room = width - gap * (count - 1.0) - 2.0 * SLOT_MARGIN * count;
        (room / (sums[to] - sums[from])).max(0.0)
    };
    let mut best: Option<(f32, f32, Vec<Vec<Vec2>>)> = None;
    for count in 1..=aspects.len() {
        let room =
            height - count as f32 * (SLOT_LABEL + SLOT_MARGIN) - ROW_GAP * (count - 1) as f32;
        // Every row has to hold photos at least `floor` tall.
        if room < floor * count as f32 {
            break;
        }
        let Some(lengths) = balanced_rows(aspects.len(), count, limit) else {
            continue;
        };
        let mut start = 0;
        let spans: Vec<(usize, usize)> = lengths
            .iter()
            .map(|n| {
                start += n;
                (start - n, start)
            })
            .collect();
        let rows: Vec<&[f32]> = spans.iter().map(|&(a, b)| &aspects[a..b]).collect();
        let limits: Vec<f32> = spans.iter().map(|&(a, b)| limit(a, b)).collect();
        let cap = shared_cap(&limits, room);
        let heights: Vec<f32> = limits.iter().map(|l| l.min(cap).floor()).collect();
        let smallest = rows
            .iter()
            .zip(&heights)
            .flat_map(|(row, h)| row.iter().map(move |a| h * h * a))
            .fold(f32::INFINITY, f32::min)
            .sqrt();
        if best.as_ref().is_none_or(|(size, ..)| smallest > size * 1.1) {
            let shortest = heights.iter().copied().fold(f32::INFINITY, f32::min);
            let sizes = rows
                .iter()
                .zip(&heights)
                .map(|(row, h)| {
                    row.iter()
                        .map(|a| {
                            egui::vec2(h * a + 2.0 * SLOT_MARGIN, h + SLOT_LABEL + SLOT_MARGIN)
                        })
                        .collect()
                })
                .collect();
            best = Some((smallest, shortest, sizes));
        }
    }
    let (_, shortest, sizes) = best?;
    (shortest >= floor).then_some(sizes)
}

/// How many of `n` photos go in each of `count` rows, in order, so that the
/// shortest row's photos (by `limit`, the height the width allows photos
/// from..to) are as tall as can be. A tie leaves the fuller rows first.
fn balanced_rows(
    n: usize,
    count: usize,
    limit: impl Fn(usize, usize) -> f32,
) -> Option<Vec<usize>> {
    let cost = |from: usize, to: usize| {
        let h = limit(from, to);
        if h > 0.0 { 1.0 / h } else { f32::INFINITY }
    };
    // worst[j][i]: the least worst row of the first i photos in j rows;
    // start[j][i]: where its last row starts.
    let mut worst = vec![vec![f32::INFINITY; n + 1]; count + 1];
    let mut start = vec![vec![0; n + 1]; count + 1];
    worst[0][0] = 0.0;
    for j in 1..=count {
        for i in j..=n {
            for k in j - 1..i {
                let w = worst[j - 1][k].max(cost(k, i));
                if w <= worst[j][i] {
                    worst[j][i] = w;
                    start[j][i] = k;
                }
            }
        }
    }
    if !worst[count][n].is_finite() {
        return None;
    }
    let mut lengths = vec![0; count];
    let mut end = n;
    for j in (1..=count).rev() {
        lengths[j - 1] = end - start[j][end];
        end = start[j][end];
    }
    Some(lengths)
}

/// The tallest every row may be so the rows fit `room` together: a row
/// whose width allows less keeps that, the rest share what is left.
fn shared_cap(limits: &[f32], room: f32) -> f32 {
    let mut sorted = limits.to_vec();
    sorted.sort_by(f32::total_cmp);
    let mut left = room;
    for (i, limit) in sorted.iter().enumerate() {
        let rows = (sorted.len() - i) as f32;
        if limit * rows > left {
            return left / rows;
        }
        left -= limit;
    }
    f32::INFINITY
}

const FILMSTRIP: f32 = 72.0;
/// Height of a file name under a strip tile.
const STRIP_NAME: f32 = 15.0;
/// Height of a row in the compact left strip.
const STRIP_ROW: f32 = 44.0;
/// The smallest thumbnail in the compact left strip without names.
const STRIP_THUMB: f32 = 72.0;
/// Room beside a one-column strip for its similarity group marks.
const GROUP_GUTTER: f32 = 9.0;

/// Keep/Trash toggle for one side of a guided comparison: its number key
/// and an icon, as the photo's own pill says the word.
impl PhotoSortApp {
    /// Whether the group (Pick Best) or card (Easy Delete) shown beside the
    /// grid is one nobody has decided yet.
    fn panel_undecided(&self) -> bool {
        match self.step {
            Step::PickBest => self.pick_group().is_some_and(|g| self.pick_undecided(g)),
            Step::EasyDelete => self
                .delete_current
                .is_some_and(|id| self.delete_undecided(id)),
            _ => false,
        }
    }
}

/// A compared photo's Keep/Trash switch with its number key; `None` while
/// its group or card is not decided yet, which shows neither.
fn decision_button(side: usize, keep: Option<bool>) -> egui::Button<'static> {
    use egui_phosphor::regular as icon;
    let (glyph, color) = match keep {
        None => (icon::CIRCLE_DASHED, MUTED),
        Some(true) => (icon::CHECK, GREEN),
        Some(false) => (icon::TRASH, RED),
    };
    egui::Button::new(RichText::new(format!("{}  {glyph}", side + 1)).color(color))
}

#[cfg(test)]
#[path = "review/tests.rs"]
mod tests;

/// The Keep/Trash state of a compared photo, pinned to the slot's top-right
/// corner where it stays readable on any image.
pub(super) fn decision_pill(painter: &egui::Painter, slot: egui::Rect, keep: bool) -> egui::Rect {
    use egui_phosphor::regular as icon;
    let (text, fill) = if keep {
        (format!("{}  Keep", icon::CHECK), GREEN)
    } else {
        (format!("{}  Trash", icon::TRASH), RED)
    };
    let galley = painter.layout_no_wrap(text, medium(12.0), Color32::from_rgb(16, 16, 16));
    let size = galley.size() + egui::vec2(20.0, 8.0);
    let rect = Align2::RIGHT_TOP.anchor_size(slot.right_top() + egui::vec2(-S2, S2), size);
    painter.rect_filled(rect, R_CONTROL, fill);
    painter.galley(rect.min + egui::vec2(10.0, 4.0), galley, Color32::BLACK);
    rect
}
/// Marks the keeper PhotoSort suggests with a star beside its Keep/Trash
/// pill: the pill says the choice, the star whose it was, and its tooltip
/// why.
fn suggested_badge(painter: &egui::Painter, pill: egui::Rect) -> egui::Rect {
    let galley = painter.layout_no_wrap(
        egui_phosphor::regular::STAR.to_owned(),
        medium(12.0),
        ACCENT,
    );
    let size = galley.size() + egui::vec2(16.0, 8.0);
    let rect = Align2::RIGHT_TOP.anchor_size(pill.left_top() - egui::vec2(S1 + 2.0, 0.0), size);
    painter.rect_filled(rect, R_CONTROL, Color32::from_black_alpha(170));
    painter.rect_stroke(
        rect,
        R_CONTROL,
        Stroke::new(1.0, ACCENT.gamma_multiply(0.6)),
        StrokeKind::Inside,
    );
    painter.galley(rect.min + egui::vec2(8.0, 4.0), galley, ACCENT);
    rect
}

impl PhotoSortApp {
    /// Five frameless stars over a comparison slot's bottom-left corner.
    fn slot_stars(&mut self, ui: &mut egui::Ui, slot: egui::Rect, id: MediaId) {
        let rating = self.selected_rating(id);
        let size = egui::vec2(22.0, 22.0);
        let origin = slot.left_bottom() + egui::vec2(S2, -S2 - size.y);
        let backdrop = egui::Rect::from_min_size(
            origin - egui::vec2(4.0, 2.0),
            egui::vec2(size.x * 5.0 + 8.0, size.y + 4.0),
        );
        ui.painter()
            .rect_filled(backdrop, R_CONTROL, Color32::from_black_alpha(150));
        let responses: Vec<_> = (1..=5u8)
            .map(|star| {
                let rect = egui::Rect::from_min_size(
                    origin + egui::vec2(size.x * f32::from(star - 1), 0.0),
                    size,
                );
                let id = ui.scope_id().with(("slot-star", id, star));
                (star, ui.interact(rect, id, Sense::click()))
            })
            .collect();
        // Hovering previews the rating a click would set.
        let shown = responses
            .iter()
            .find(|(_, r)| r.hovered())
            .map_or(rating, |(star, _)| *star);
        for (star, response) in responses {
            ui.painter().text(
                response.rect.center(),
                Align2::CENTER_CENTER,
                "★",
                FontId::proportional(16.0),
                if star <= shown {
                    ACCENT
                } else {
                    Color32::from_gray(150)
                },
            );
            let label = if rating == star {
                "Clear rating".to_owned()
            } else {
                format!("Rate {star}")
            };
            response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &label));
            if response.on_hover_text(&label).clicked() {
                self.rating(id, if rating == star { 0 } else { star });
            }
        }
    }
}

/// The left strip's panel and its starting width: rows want more width than
/// tiles, so each style keeps its own.
pub(super) fn side_strip_panel(rows: bool) -> (&'static str, f32) {
    if rows {
        ("review_side_strip_rows", 210.0)
    } else {
        ("review_side_strip", 150.0)
    }
}

/// "1st", "2nd", "3rd", "4th" ... for a photo's place in its group.
fn ordinal(n: usize) -> String {
    let suffix = match (n % 10, n % 100) {
        (_, 11..=13) => "th",
        (1, _) => "st",
        (2, _) => "nd",
        (3, _) => "rd",
        _ => "th",
    };
    format!("{n}{suffix}")
}
