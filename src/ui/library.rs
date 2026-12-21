use super::*;

impl PhotoSortApp {
    pub(super) fn library(&mut self, ui: &mut egui::Ui) {
        if self.step == Step::Organize {
            self.organize_board(ui);
            return;
        }
        // Guided steps show one review card per suggestion or group.
        match self.step {
            Step::EasyDelete => return self.delete_grid(ui),
            Step::Rotation => return self.rotation_grid(ui),
            Step::PickBest => return self.pick_grid(ui),
            _ => {}
        }
        self.grid(ui);
    }
    /// Cull's photos break into similarity sections, each under a header.
    pub(super) fn grouped_view(&self) -> bool {
        self.step == Step::Cull
            && self.browse.group_sort != crate::core::browsing::GroupSort::Flat
            && !self.group_best.is_empty()
    }
    /// The lines of a grid or strip of `columns`: rows of photos, and with
    /// [`Self::grouped_view`] a header before each similar set and before
    /// the photos between them.
    pub(super) fn photo_lines(
        &self,
        ctx: &egui::Context,
        columns: usize,
        row: f32,
        gap: f32,
        header: f32,
    ) -> Lines {
        let mut lines = Lines {
            columns: columns.max(1),
            row,
            gap,
            header,
            count: self.filtered.len(),
            sections: None,
        };
        if !self.grouped_view() {
            return lines;
        }
        let sets = self.photo_sets(ctx);
        // The sets' tops, kept for these sets at this size, as the sets are.
        type Tops = (Arc<PhotoSets>, [u32; 4], Arc<[f32]>, f32);
        let size = [
            columns as u32,
            row.to_bits(),
            gap.to_bits(),
            header.to_bits(),
        ];
        let id = egui::Id::unique("photo_set_tops");
        let cached = ctx.data(|d| d.get_temp::<Tops>(id));
        let (tops, height) = match cached {
            Some((for_sets, for_size, tops, height))
                if Arc::ptr_eq(&for_sets, &sets) && for_size == size =>
            {
                (tops, height)
            }
            _ => {
                let mut tops = Vec::with_capacity(sets.runs.len());
                let mut top = 0.0;
                for (_, start, end) in &sets.runs {
                    tops.push(top);
                    top += header + (end - start).div_ceil(lines.columns) as f32 * lines.stride();
                }
                let tops: Arc<[f32]> = tops.into();
                ctx.data_mut(|d| d.insert_temp(id, (sets.clone(), size, tops.clone(), top)));
                (tops, top)
            }
        };
        lines.sections = Some(Sections { sets, tops, height });
        lines
    }
    /// Cull's shown photos as runs of one similar set each (or of photos in
    /// none), worked out once for the photos shown and their groups and
    /// kept between frames.
    pub(super) fn photo_sets(&self, ctx: &egui::Context) -> Arc<PhotoSets> {
        let key = (
            self.filtered.len(),
            order_checksum(&self.filtered),
            self.group_best.len(),
        );
        let id = egui::Id::unique("photo_sets");
        // The groups are compared by identity: a new grouping is a new map,
        // and the weak reference keeps its address from being reused.
        if let Some(cached) = ctx.data(|d| d.get_temp::<SetsCache>(id))
            && cached.key == key
            && std::ptr::eq(cached.groups.as_ptr(), Arc::as_ptr(&self.cull_groups))
        {
            return cached.sets;
        }
        let set = |position: usize| {
            let id = self.media[self.filtered[position]].id;
            self.similar_group(id).map(|(group, ..)| group)
        };
        let mut runs = Vec::new();
        let mut start = 0;
        while start < self.filtered.len() {
            let group = set(start);
            let mut end = start + 1;
            while end < self.filtered.len() && set(end) == group {
                end += 1;
            }
            runs.push((group, start, end));
            start = end;
        }
        let sets = Arc::new(PhotoSets { runs });
        ctx.data_mut(|d| {
            d.insert_temp(
                id,
                SetsCache {
                    key,
                    groups: Arc::downgrade(&self.cull_groups),
                    sets: sets.clone(),
                },
            )
        });
        sets
    }
    /// A Cull grid or strip's scroll area, scrolled to what it must show
    /// once: a saved position, a folder chosen in the navigator, or the
    /// active photo when it changed off screen. The offset is where to
    /// move the view, if anywhere.
    pub(super) fn photos_scroll(
        &mut self,
        ui: &egui::Ui,
        lines: &Lines,
        id: egui::Id,
        restore: bool,
    ) -> (egui::ScrollArea, Option<f32>) {
        let scroll = egui::ScrollArea::vertical()
            .id_salt(id)
            .auto_shrink([false, false]);
        if restore && let Some(offset) = self.library_restore_offset.take() {
            return (scroll, Some(offset));
        }
        if self.step == Step::Cull
            && let Some(position) = self.take_folder_scroll()
        {
            self.library_reveal = false;
            return (scroll, Some(lines.section_top(position)));
        }
        if self.step == Step::Cull
            && std::mem::take(&mut self.library_reveal)
            && let Some(position) = self
                .active
                .and_then(|id| self.index.get(&id))
                .and_then(|index| self.filtered.iter().position(|i| i == index))
        {
            let top = lines.top(position);
            let offset = egui::scroll_area::State::load(
                ui.ctx(),
                ui.make_persistent_id(egui::IdSalt::new(id)),
            )
            .map_or(0.0, |state| state.clamped_offset().y);
            if top < offset {
                return (scroll, Some(top));
            } else if top + lines.row > offset + ui.available_height() {
                return (
                    scroll,
                    Some((top + lines.row - ui.available_height()).max(0.0)),
                );
            }
        }
        (scroll, None)
    }
    /// After a Cull grid or strip is drawn: the navigator follows the
    /// photos, as Organize's sidebar follows its board.
    pub(super) fn follow_lines(&mut self, lines: &Lines, viewport: egui::Rect) {
        if self.step != Step::Cull || !self.navigator.enabled {
            return;
        }
        // Looked for among the rows on screen, not the whole library.
        let active = self.active.and_then(|id| self.index.get(&id)).copied();
        let active = active.is_some_and(|index| {
            lines
                .visible(viewport.top(), viewport.bottom())
                .iter()
                .any(|line| match line.kind {
                    LineKind::Cells { start, end } => {
                        line.top + lines.row > viewport.top()
                            && line.top < viewport.bottom()
                            && self.filtered[start..end].contains(&index)
                    }
                    LineKind::Header { .. } => false,
                })
        });
        let top = lines.position_at(viewport.top() + lines.row * 0.25);
        self.follow_photos(active, top, viewport.top());
    }
    pub(super) fn grid(&mut self, ui: &mut egui::Ui) {
        if self.step == Step::Cull {
            self.photos_header(ui, false);
        }
        let gap = ui.spacing().item_spacing.x;
        let columns = ((ui.available_width() + gap) / 200.0).floor().max(1.0) as usize;
        let cell_width =
            (ui.available_width() - gap * (columns.saturating_sub(1) as f32)) / columns as f32;
        // Hiding file names gives a denser, image-only grid.
        let (look, caption) = if self.preferences.show_filenames {
            (TileLook::Named, CAPTION)
        } else {
            (TileLook::Bare, 0.0)
        };
        let row_height = cell_width * 0.75 + caption;
        let lines = self.photo_lines(
            ui.ctx(),
            columns,
            row_height,
            ui.spacing().item_spacing.y,
            SET_HEADER,
        );
        let (scroll, set_to) =
            self.photos_scroll(ui, &lines, egui::Id::unique("library_grid"), true);
        let output = crate::ui::theme::show_at(ui, scroll, set_to, |ui, viewport| {
            let origin = ui.max_rect().min;
            ui.set_min_size(egui::vec2(ui.available_width(), lines.height()));
            for line in lines.visible(viewport.top(), viewport.bottom()) {
                let left = origin + egui::vec2(0.0, line.top);
                match line.kind {
                    LineKind::Header { group, start, end } => {
                        let rect = egui::Rect::from_min_size(
                            left,
                            egui::vec2(ui.available_width(), SET_HEADER),
                        );
                        self.set_header(ui, rect, group, start, end - start);
                    }
                    LineKind::Cells { start, end } => {
                        for (column, position) in (start..end).enumerate() {
                            let rect = egui::Rect::from_min_size(
                                left + egui::vec2(column as f32 * (cell_width + gap), 0.0),
                                egui::vec2(cell_width, row_height),
                            );
                            let index = self.filtered[position];
                            // Keyed by photo: a click pressed on one photo
                            // never lands on another sorted into its place.
                            ui.scope_builder(
                                egui::UiBuilder::new()
                                    .id_salt(self.media[index].id)
                                    .max_rect(rect),
                                |ui| self.card(ui, index, cell_width, row_height, look),
                            );
                        }
                    }
                }
            }
            viewport
        });
        self.library_offset = output.state.clamped_offset().y;
        self.follow_lines(&lines, output.inner);
    }
    /// The header of one section of a grouped grid or strip: a similar set
    /// with its colour, size and best photo, or the photos between sets.
    /// Photos dropped on a set's header move into it.
    pub(super) fn set_header(
        &mut self,
        ui: &mut egui::Ui,
        rect: egui::Rect,
        group: Option<usize>,
        start: usize,
        shown: usize,
    ) {
        let response = ui.interact(
            rect,
            ui.scope_id().with(("set-header", group, start)),
            Sense::click(),
        );
        let painter = ui.painter_at(rect);
        let y = rect.center().y + 2.0;
        let Some((group, &(best, size))) =
            group.and_then(|group| Some((group, self.group_best.get(&group)?)))
        else {
            painter.text(
                egui::pos2(rect.left() + 2.0, y),
                Align2::LEFT_CENTER,
                format!("Not in a set · {shown}"),
                medium(10.5),
                colors().faint,
            );
            return;
        };
        let color = super::grouping::group_color(group);
        painter.circle_filled(egui::pos2(rect.left() + 6.0, y), 3.5, color);
        let best_name = self
            .index
            .get(&best)
            .map_or_else(String::new, |i| self.shown_name(&self.media[*i]));
        // The best photo carries its own badge in the set.
        painter.text(
            egui::pos2(rect.left() + 16.0, y),
            Align2::LEFT_CENTER,
            format!("{size} similar photos"),
            medium(11.0),
            colors().ink,
        );
        let name = format!("Similar set of {size} · best {best_name}");
        response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &name));
        if response
            .dnd_hover_payload::<super::grouping::PhotoDrag>()
            .is_some()
        {
            ui.painter().rect_stroke(
                rect,
                R_CONTROL,
                Stroke::new(2.0, colors().focus),
                StrokeKind::Inside,
            );
        }
        if let Some(drag) = response.dnd_release_payload::<super::grouping::PhotoDrag>() {
            self.drop_on_group(&drag, group);
        }
        response
            .on_hover_text(
                "Drop photos here to move them into this set · right-click to compare it",
            )
            .context_menu(|ui| {
                let count = self.group_members(group).len();
                if ui
                    .add_enabled(
                        (2..=9).contains(&count),
                        egui::Button::new(format!("Compare these {count}")),
                    )
                    .on_disabled_hover_text("Comparison shows 2 to 9 photos")
                    .clicked()
                {
                    self.compare_group(group);
                    ui.close();
                }
            });
    }
    /// A photo tile, shared by grids and photo strips. Its tooltip always
    /// gives the file's path and any problems.
    pub(super) fn card(
        &mut self,
        ui: &mut egui::Ui,
        index: usize,
        width: f32,
        height: f32,
        look: TileLook,
    ) {
        self.card_settling(ui, index, width, height, look, None);
    }
    /// [`Self::card`] for a tile on its way to a new place, which it
    /// reaches at `settled`: its loading shimmer keeps the pace of the
    /// wave there rather than racing or stalling as the tile moves.
    pub(super) fn card_settling(
        &mut self,
        ui: &mut egui::Ui,
        index: usize,
        width: f32,
        height: f32,
        look: TileLook,
        settled: Option<egui::Pos2>,
    ) {
        use egui_phosphor::regular as icon;
        let media = self.media[index].clone();
        let id = media.id;
        let captioned = look == TileLook::Named;
        let texture = self.texture(id, false);
        let d = self.decision(id);
        let active = self.active == Some(id);
        let comparison = self.comparison.contains(&id);
        let selected = self.library_selection_mode() && self.selection.contains(id);
        let (rect, response) = ui.allocate_exact_size(egui::vec2(width, height), self.tile_sense());
        response.widget_info(|| {
            egui::WidgetInfo::selected(
                egui::Role::Button,
                true,
                active || selected,
                self.shown_name(&media),
            )
        });
        let painter = ui.painter_at(rect);
        let hovered = response.hovered();
        let hover = ui
            .ctx()
            .animate_bool_responsive(response.id.with("hover"), hovered);
        let fill = lerp_color(colors().card, colors().card_hover, hover);
        painter.rect_filled(rect, R_TILE, fill);
        // Thumbnails sit on the tile itself, inset so their rounded corners
        // follow the tile's.
        let inset = if captioned { 6.0 } else { 4.0 };
        let image_rect = egui::Rect::from_min_max(
            rect.min + egui::vec2(inset, inset),
            egui::pos2(
                rect.right() - inset,
                rect.bottom() - if captioned { CAPTION } else { inset },
            ),
        );
        let image_radius = if captioned { 8.0 } else { 6.0 };
        let shown = reveal(ui, id, texture.is_some());
        let mut drawn = image_rect;
        // The placeholder stays under a thumbnail while it fades in.
        if texture.is_none() || shown < 1.0 {
            painter.rect_filled(image_rect, image_radius, colors().well);
        }
        if let Some(texture) = texture {
            drawn = paint_image_tinted(
                ui,
                &texture,
                image_rect,
                1.0,
                Vec2::ZERO,
                self.preview_turns(id),
                photo_tint(shown, self.trashed_elsewhere(id)),
            );
            round_corners(&painter, drawn, image_radius, fill);
        } else if self.requested.contains(&(id, false)) {
            let settled = settled.unwrap_or(rect.min);
            shimmer_from(ui, image_rect, settled + (image_rect.min - rect.min));
        } else {
            painter.text(
                image_rect.center(),
                Align2::CENTER_CENTER,
                if self.failures.contains_key(&id) {
                    icon::IMAGE_BROKEN
                } else if media.kind == MediaKind::Video {
                    icon::FILM_STRIP
                } else {
                    icon::IMAGE
                },
                FontId::proportional(22.0),
                colors().faint,
            );
        }
        // Badges along the bottom share the bottom of the photo as drawn,
        // which may be shorter than its place on the tile. In a strip that
        // would bring them up to the stars at the top.
        let bottom = if look == TileLook::Strip {
            image_rect.bottom()
        } else {
            drawn.bottom()
        };
        let bottom_left = egui::pos2(image_rect.left() + S1, bottom - S1);
        // Where those on the left end, so one on the right stops short.
        let mut left_end = image_rect.left();
        if media.kind == MediaKind::Video && self.textures.contains_key(&(id, false)) {
            left_end = badge(
                &painter,
                bottom_left,
                Align2::LEFT_BOTTOM,
                icon::PLAY,
                PHOTO_INK,
            )
            .right();
        }
        if d.rejected {
            // Edged in red, and darkened only when marked in another step:
            // a mark made here is still being judged.
            painter.rect_stroke(
                drawn,
                image_radius,
                Stroke::new(TRASH_EDGE, colors().red),
                StrokeKind::Inside,
            );
            badge(
                &painter,
                image_rect.left_top() + egui::vec2(S1, S1),
                Align2::LEFT_TOP,
                &format!("{} Trash", icon::TRASH),
                PHOTO_RED,
            );
        }
        if let Some((_, best, size)) = self.similar_group(id)
            && best == id
        {
            let mut at = bottom_left;
            let mut text = format!("{} Best of {size}", icon::CROWN_SIMPLE);
            // Beside a video's play badge, and shorter where a strip's
            // small tile has no room for both.
            if left_end > image_rect.left() {
                at.x = left_end + S1;
                if at.x + badge_width(&painter, &text) > image_rect.right() - S1 {
                    text = format!("{} {size}", icon::CROWN_SIMPLE);
                }
            }
            left_end = badge(&painter, at, Align2::LEFT_BOTTOM, &text, PHOTO_SUGGEST).right();
        }
        let rating = self.selected_rating(id);
        if rating > 0 && look == TileLook::Strip {
            badge(
                &painter,
                image_rect.right_top() + egui::vec2(-S1, S1),
                Align2::RIGHT_TOP,
                &"★".repeat(rating as usize),
                PHOTO_GOLD,
            );
        }
        let check = image_rect.right_bottom() - egui::vec2(S2 + 1.0, S2 + 1.0);
        let problems = self
            .analysis
            .get(&id)
            .filter(|a| !a.issues.is_empty())
            .map(|a| a.issues.join(" · "));
        if look != TileLook::Strip && (rating > 0 || problems.is_some()) {
            // On the photo's bottom right, clear of the check mark and of
            // badges on the bottom left.
            let mut corner = drawn.right_bottom() - egui::vec2(S1, S1);
            let mut limit = image_rect.right() - S1;
            if self.library_selection_mode() {
                limit = check.x - CHECK_RADIUS - S1;
                corner.x = corner.x.min(limit);
            }
            let left = left_end.max(drawn.left()) + S1;
            let room = corner.x - left;
            if rating > 0 {
                // Stars where all five would fit, else a count, so photos of
                // one shape look the same whatever their rating. One too thin
                // even for that has it reach past its right edge, never cut.
                let mut stars = "★".repeat(rating as usize);
                if badge_width(&painter, "★★★★★") > room {
                    stars = format!("{rating}★");
                    corner.x = corner.x.max(left + badge_width(&painter, &stars));
                    corner.x = corner.x.min(limit);
                }
                badge(&painter, corner, Align2::RIGHT_BOTTOM, &stars, PHOTO_GOLD);
            } else if let Some(whole) = &problems
                && room >= 24.0
            {
                // One word where the whole label doesn't fit, cut short with
                // "…" if even that doesn't, or left out where not even a
                // letter would; the tooltip has it whole.
                let mut text = whole.clone();
                if badge_width(&painter, &text) > room {
                    let issues = self.analysis[&id].issues.iter();
                    let short: Vec<_> = issues
                        .map(|issue| crate::core::analysis::short_issue(issue))
                        .collect();
                    text = short.join(" · ");
                }
                fitted_badge(
                    &painter,
                    corner,
                    Align2::RIGHT_BOTTOM,
                    &text,
                    PHOTO_RED,
                    room,
                );
            }
        }
        ring(
            ui,
            response.id,
            rect,
            R_TILE,
            active,
            comparison || selected,
        );
        if self.library_selection_mode()
            && shows_check(selected, hovered, active, self.selection.len())
        {
            check_mark(&painter, check, selected);
        }
        if captioned {
            let text_rect = egui::Rect::from_min_max(
                egui::pos2(rect.left() + S2, image_rect.bottom()),
                egui::pos2(rect.right() - S2, rect.bottom()),
            );
            // Organize names each tile's folder in the board's section header;
            // the guided steps have review cards instead.
            let mut job = egui::text::LayoutJob::simple_singleline(
                self.shown_name(&media),
                FontId::proportional(11.5),
                colors().ink,
            );
            job.wrap = egui::text::TextWrapping::truncate_at_width(text_rect.width());
            let name = painter.layout_job(job);
            let at = Align2::LEFT_CENTER.anchor_size(text_rect.left_center(), name.size());
            painter.galley(at.min, name, colors().ink);
        }
        let mut tip = crate::core::text::shown(&media.path).to_string();
        if let Some(problems) = problems {
            tip = format!("{tip}\n{problems}");
        }
        self.library_response(ui, response.on_hover_text(tip), id, Some(check));
    }
    /// One row of Review's compact strip: a small thumbnail with the name
    /// and one line of facts beside it. Clicks, drags and the context menu
    /// behave as on a tile.
    pub(super) fn strip_row(&mut self, ui: &mut egui::Ui, index: usize, rect: egui::Rect) {
        use egui_phosphor::regular as icon;
        let media = self.media[index].clone();
        let id = media.id;
        let texture = self.texture(id, false);
        let d = self.decision(id);
        let active = self.active == Some(id);
        let comparison = self.comparison.contains(&id);
        let response = ui.interact(
            rect,
            ui.scope_id().with(("strip-row", id)),
            self.tile_sense(),
        );
        response.widget_info(|| {
            egui::WidgetInfo::selected(egui::Role::Button, true, active, self.shown_name(&media))
        });
        let painter = ui.painter_at(rect);
        let hover = ui
            .ctx()
            .animate_bool_responsive(response.id.with("hover"), response.hovered());
        if active || hover > 0.0 {
            let fill = if active {
                colors().selected
            } else {
                colors().card_hover.gamma_multiply(hover)
            };
            painter.rect_filled(rect, R_CONTROL, fill);
        }
        let thumb = egui::Rect::from_min_size(
            rect.min + egui::vec2(S1, S1),
            egui::vec2(rect.height() * 1.25, rect.height()) - egui::vec2(0.0, 2.0 * S1),
        );
        let shown = reveal(ui, id, texture.is_some());
        let mut drawn = thumb;
        if texture.is_none() || shown < 1.0 {
            painter.rect_filled(thumb, 5.0, colors().well);
        }
        if let Some(texture) = texture {
            drawn = paint_image_tinted(
                ui,
                &texture,
                thumb,
                1.0,
                Vec2::ZERO,
                self.preview_turns(id),
                photo_tint(shown, self.trashed_elsewhere(id)),
            );
        } else if self.requested.contains(&(id, false)) {
            shimmer(ui, thumb);
        }
        if d.rejected {
            painter.rect_stroke(
                drawn,
                3.0,
                Stroke::new(2.0, colors().red),
                StrokeKind::Inside,
            );
        }
        let left = thumb.right() + S2;
        let text = egui::Rect::from_min_max(
            egui::pos2(left, rect.top()),
            egui::pos2(rect.right() - S1, rect.bottom()),
        );
        let clip = painter.with_clip_rect(text);
        clip.text(
            egui::pos2(left, rect.center().y - 7.0),
            Align2::LEFT_CENTER,
            self.shown_name(&media),
            FontId::proportional(11.5),
            if active {
                colors().ink
            } else {
                lerp_color(colors().muted, colors().ink, 0.5)
            },
        );
        // Most telling first: Trash, then a group's best, then the rating.
        let rating = self.selected_rating(id);
        let mut job = egui::text::LayoutJob::default();
        let add = |job: &mut egui::text::LayoutJob, text: &str, color: Color32| {
            if !job.text.is_empty() {
                job.append(
                    " · ",
                    0.0,
                    egui::TextFormat::simple(medium(10.5), colors().faint),
                );
            }
            job.append(text, 0.0, egui::TextFormat::simple(medium(10.5), color));
        };
        if d.rejected {
            add(&mut job, &format!("{} Trash", icon::TRASH), colors().red);
        }
        if let Some((_, best, size)) = self.similar_group(id)
            && best == id
        {
            add(
                &mut job,
                &format!("{} Best of {size}", icon::CROWN_SIMPLE),
                colors().suggest,
            );
        }
        if rating > 0 {
            add(&mut job, &"★".repeat(rating as usize), colors().gold);
        }
        if job.text.is_empty() {
            add(
                &mut job,
                &format!("{:.1} MB", media.fingerprint.bytes as f64 / 1048576.0),
                colors().faint,
            );
        }
        job.wrap = egui::text::TextWrapping::truncate_at_width(text.width());
        let galley = ui.painter().layout_job(job);
        clip.galley(
            egui::pos2(left, rect.center().y + 1.0),
            galley,
            colors().muted,
        );
        ring(
            ui,
            response.id,
            rect,
            R_CONTROL,
            false,
            comparison && !active,
        );
        self.library_response(
            ui,
            response.on_hover_text(crate::core::text::shown(&media.path)),
            id,
            None,
        );
    }
    /// Grid tiles and strip rows: dragged onto a similar set once Cull has
    /// sets, otherwise only clicked.
    fn tile_sense(&self) -> Sense {
        if self.photo_drag_enabled() {
            Sense::click_and_drag()
        } else {
            Sense::click()
        }
    }
    /// `check` is where the tile draws its selection circle: a click there
    /// adds or removes the photo, as Ctrl/Cmd-click does.
    fn library_response(
        &mut self,
        ui: &egui::Ui,
        response: egui::Response,
        id: MediaId,
        check: Option<egui::Pos2>,
    ) {
        if self.photo_drag_enabled() && response.drag_started() {
            // Drag the whole selection when the tile belongs to it.
            let ids = if self.selection.contains(id) {
                self.selection.ordered(&self.media, &self.filtered)
            } else {
                vec![id]
            };
            response.dnd_set_drag_payload(super::grouping::PhotoDrag(ids));
        }
        if response.clicked() {
            self.pending_bookmark = None;
            if self.library_selection_mode() {
                let modifiers = ui.input(|i| i.modifiers);
                let on_check = check
                    .zip(response.interact_pointer_pos())
                    .is_some_and(|(check, pointer)| check.distance(pointer) <= CHECK_RADIUS + 3.0);
                self.select_library(
                    id,
                    modifiers.command || modifiers.ctrl || on_check,
                    modifiers.shift,
                );
            } else if ui.input(|i| i.modifiers.command || i.modifiers.shift) {
                self.compare_with(id);
                self.review = true;
            } else {
                self.comparison.clear();
                self.set_active(id);
            }
        }
        if response.double_clicked() {
            if matches!(self.step, Step::Cull | Step::Organize) {
                self.selection.single(id);
            }
            self.set_active(id);
            self.review = self.step != Step::Organize;
        }
        if response.secondary_clicked()
            && self.library_selection_mode()
            && !self.selection.contains(id)
        {
            self.select_library(id, false, false);
        }
        response.context_menu(|ui| {
            self.library_path_menu(ui, id);
            ui.separator();
            if self.library_selection_mode() {
                if self.step == Step::Organize {
                    self.board_move_menu(ui, id);
                    if self.scene_editing() {
                        self.group_controls(ui);
                    }
                    ui.separator();
                    let count = self.selection.len();
                    if ui
                        .add_enabled(
                            (2..=9).contains(&count),
                            egui::Button::new("Compare selected"),
                        )
                        .clicked()
                    {
                        self.compare_selection();
                        ui.close();
                    }
                } else {
                    self.selection_actions(ui);
                }
                return;
            }
            if ui.button("View photo").clicked() {
                self.set_active(id);
                self.review = true;
                ui.close();
            }
            if ui.button("Compare with selected").clicked() {
                self.compare_with(id);
                self.review = true;
                ui.close();
            }
            ui.menu_button("Rotate", |ui| {
                let half = format!("180° · {}+R", super::dialogs::ALT);
                for (label, turns) in [
                    ("Clockwise · R", 1),
                    ("Counterclockwise · Shift+R", 3),
                    (half.as_str(), 2),
                ] {
                    if ui.button(label).clicked() {
                        self.rotate(id, turns);
                        ui.close();
                    }
                }
            });
            if ui
                .button(if self.decision(id).rejected {
                    "Unmark"
                } else {
                    "Mark for Trash"
                })
                .clicked()
            {
                self.reject(id);
                ui.close();
            }
        });
    }
}

/// Height of the name under grid tiles.
pub(super) const CAPTION: f32 = 22.0;

/// What a photo tile shows besides the photo and its badges.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum TileLook {
    /// Its name below, and stars or problems on the photo's bottom right.
    Named,
    /// The same without the name.
    Bare,
    /// A photo strip's small tile: only its stars, at the top right.
    Strip,
}

/// The space a [`badge`] adds around its text, both sides together.
const BADGE_PADDING: Vec2 = egui::vec2(12.0, 4.0);

/// A small pill on top of an image: dark translucent fill, coloured text.
/// Returns where it was drawn.
fn badge(
    painter: &egui::Painter,
    anchor: egui::Pos2,
    align: Align2,
    text: &str,
    color: Color32,
) -> egui::Rect {
    fitted_badge(painter, anchor, align, text, color, f32::INFINITY)
}

/// How wide a [`badge`] with `text` is.
fn badge_width(painter: &egui::Painter, text: &str) -> f32 {
    let text = painter.layout_no_wrap(text.to_owned(), medium(10.5), Color32::PLACEHOLDER);
    text.size().x + BADGE_PADDING.x
}

/// A [`badge`] at most `width` wide, its text cut short with "…" to fit.
fn fitted_badge(
    painter: &egui::Painter,
    anchor: egui::Pos2,
    align: Align2,
    text: &str,
    color: Color32,
    width: f32,
) -> egui::Rect {
    let mut job = egui::text::LayoutJob::simple_singleline(text.to_owned(), medium(10.5), color);
    job.wrap = egui::text::TextWrapping::truncate_at_width(width - BADGE_PADDING.x);
    let galley = painter.layout_job(job);
    let size = galley.size() + BADGE_PADDING;
    let rect = align.anchor_size(anchor, size);
    painter.rect_filled(rect, size.y / 2.0, PHOTO_BACKING);
    painter.galley(rect.min + BADGE_PADDING / 2.0, galley, color);
    rect
}

/// How bright a photo marked for Trash in another step is drawn in grids
/// and cards. The large views keep it bright, so it can still be judged.
const DIMMED: f32 = 0.4;
/// The tint of a thumbnail fading in (`shown`), dimmed when marked for Trash
/// in another step.
pub(super) fn photo_tint(shown: f32, dimmed: bool) -> Color32 {
    let alpha = (shown * 255.0) as u8;
    if dimmed {
        let level = (shown * DIMMED * 255.0) as u8;
        Color32::from_rgba_premultiplied(level, level, level, alpha)
    } else {
        Color32::from_white_alpha(alpha)
    }
}

/// How far a thumbnail has faded in. The first frame with pixels starts the
/// fade, so a scrolling grid fills softly instead of popping; thumbnails that
/// were already loaded appear at once.
pub(super) fn reveal(ui: &egui::Ui, id: MediaId, loaded: bool) -> f32 {
    let time = ui.ctx().global_style().animation_time * 1.75;
    ui.ctx().animate_bool_with_time_and_easing(
        egui::Id::unique(("thumbnail-reveal", id)),
        loaded,
        time,
        egui::emath::easing::quadratic_out,
    )
}

/// The placeholder for a thumbnail on its way: a recessed well with a soft
/// band of light sweeping across it. The band stays in phase across tiles,
/// so a loading grid reads as one wave rather than many blinking cells.
/// Reduce motion keeps the well and drops the sweep.
pub(super) fn shimmer(ui: &egui::Ui, rect: egui::Rect) {
    shimmer_from(ui, rect, rect.min);
}

/// [`shimmer`] in phase with the wave at `wave`: where the placeholder
/// will rest when it is easing to a new place.
fn shimmer_from(ui: &egui::Ui, rect: egui::Rect, wave: egui::Pos2) {
    let painter = ui.painter().with_clip_rect(rect.intersect(ui.clip_rect()));
    painter.rect_filled(rect, 6.0, colors().well);
    if ui.ctx().global_style().animation_time == 0.0 {
        return;
    }
    const PERIOD: f64 = 1.4;
    let band = rect.width().max(rect.height()) * 0.7;
    let skew = rect.height() * 0.35;
    // Offset by position so the wave travels diagonally across the grid.
    let phase = (ui.input(|i| i.time) / PERIOD - f64::from(wave.x + wave.y * 0.6) / 1800.0)
        .rem_euclid(1.0) as f32;
    let x = rect.left() - band - skew + phase * (rect.width() + band + skew);
    let mut mesh = egui::Mesh::default();
    for (offset, alpha) in [(0.0, 0), (band / 2.0, 11), (band, 0)] {
        let color = Color32::from_white_alpha(alpha);
        mesh.colored_vertex(egui::pos2(x + offset + skew, rect.top()), color);
        mesh.colored_vertex(egui::pos2(x + offset, rect.bottom()), color);
    }
    for i in [0, 2] {
        mesh.add_triangle(i, i + 1, i + 2);
        mesh.add_triangle(i + 1, i + 2, i + 3);
    }
    painter.add(mesh);
    ui.ctx().request_repaint();
}

/// The focus ring: accent for the active photo, a quieter line for compared
/// or selected ones. It eases in and out so moving through photos glides.
pub(super) fn ring(
    ui: &egui::Ui,
    id: egui::Id,
    rect: egui::Rect,
    radius: u8,
    active: bool,
    marked: bool,
) {
    let ctx = ui.ctx();
    let strength = ctx.animate_bool_responsive(id.with("ring"), active);
    let marked = ctx.animate_bool_responsive(id.with("marked"), marked && !active);
    if marked > 0.0 {
        ui.painter().rect_stroke(
            rect,
            radius,
            Stroke::new(1.5, colors().muted.gamma_multiply(marked)),
            StrokeKind::Inside,
        );
    }
    if strength > 0.0 {
        ui.painter().rect_stroke(
            rect,
            radius,
            Stroke::new(2.0, colors().focus.gamma_multiply(strength)),
            StrokeKind::Inside,
        );
        // A soft halo outside the tile lifts the active photo off the grid.
        ui.painter().rect_stroke(
            rect,
            radius,
            Stroke::new(3.0, colors().accent_soft.gamma_multiply(strength)),
            StrokeKind::Outside,
        );
    }
}

/// Whether a tile in selection mode carries the check. The active tile's
/// outline already marks a single selection; among several selected photos
/// it is checked like the rest.
fn shows_check(selected: bool, hovered: bool, active: bool, selected_count: usize) -> bool {
    if active {
        selected && selected_count > 1
    } else {
        selected || hovered
    }
}

/// Selection mode's check: a filled accent disc when selected, an empty ring
/// on hover to show the tile can be picked.
const CHECK_RADIUS: f32 = 9.0;
fn check_mark(painter: &egui::Painter, center: egui::Pos2, selected: bool) {
    const RADIUS: f32 = CHECK_RADIUS;
    if selected {
        painter.circle_filled(center, RADIUS, ACCENT_FILL);
        painter.text(
            center,
            Align2::CENTER_CENTER,
            egui_phosphor::regular::CHECK,
            FontId::proportional(12.0),
            ON_ACCENT,
        );
    } else {
        painter.circle(
            center,
            RADIUS,
            Color32::from_black_alpha(90),
            Stroke::new(1.5, Color32::from_white_alpha(200)),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn the_active_tile_is_checked_only_among_several_selected() {
        // (selected, hovered, active, selected count) -> check
        for (selected, hovered, active, count, check) in [
            (true, false, false, 1, true),
            (false, true, false, 0, true),
            (false, false, false, 2, false),
            (true, false, true, 1, false),
            (true, true, true, 1, false),
            (false, true, true, 2, false),
            (true, false, true, 2, true),
            (true, false, true, 9, true),
        ] {
            assert_eq!(
                shows_check(selected, hovered, active, count),
                check,
                "selected {selected}, hovered {hovered}, active {active}, {count} selected"
            );
        }
    }
    /// Draws one tile holding a photo (or, named .MP4, a video) of `photo`
    /// pixels, and gives its texts as drawn (a cut one ends in "…") and
    /// where, with a pill's padding around those on the photo; and the tile.
    fn tile_texts(
        app: &mut PhotoSortApp,
        ctx: &egui::Context,
        name: &str,
        width: f32,
        photo: [usize; 2],
        look: TileLook,
    ) -> (Vec<(String, egui::Rect)>, egui::Rect) {
        let id = MediaId(1);
        app.media = vec![Media {
            id,
            path: PathBuf::from("/photos").join(name),
            kind: if name.ends_with(".MP4") {
                MediaKind::Video
            } else {
                MediaKind::Photo
            },
            fingerprint: Fingerprint {
                bytes: 24 * 1048576,
                ..Default::default()
            },
        }];
        app.index.insert(id, 0);
        let pixels = egui::ColorImage::filled(photo, Color32::WHITE);
        app.textures.insert(
            (id, false),
            Texture {
                handle: ctx.load_texture("photo", pixels, egui::TextureOptions::LINEAR),
                bytes: 0,
                used: 0,
            },
        );
        let caption = if look == TileLook::Named {
            CAPTION
        } else {
            0.0
        };
        let mut tile = egui::Rect::NOTHING;
        let output = ctx.run_test(Default::default(), |ui| {
            egui::CentralPanel::default().show(ui, |ui| {
                let size = egui::vec2(width, width * 0.75 + caption);
                tile = egui::Rect::from_min_size(ui.cursor().min, size);
                app.card(ui, 0, size.x, size.y, look);
            });
        });
        let texts = output
            .shapes
            .iter()
            .filter_map(|clipped| match &clipped.shape {
                egui::Shape::Text(text) => {
                    let rows = text.galley.rows.iter();
                    let drawn = rows.flat_map(|row| row.row.glyphs.iter().map(|glyph| glyph.chr));
                    let rect = egui::Rect::from_min_size(text.pos, text.galley.size());
                    let pill = rect.top() < tile.bottom() - caption;
                    let around = if pill {
                        BADGE_PADDING / 2.0
                    } else {
                        Vec2::ZERO
                    };
                    Some((drawn.collect(), rect.expand2(around)))
                }
                _ => None,
            })
            .collect();
        (texts, tile)
    }
    #[test]
    fn a_tile_shows_only_its_name_below_with_stars_and_problems_on_the_photo() {
        let temp = tempfile::tempdir().unwrap();
        let mut app =
            PhotoSortApp::with_runtime(Runtime::with_cache(|| {}, temp.path().join("cache")), None);
        app.step = Step::Cull;
        app.review = false;
        let id = MediaId(1);
        let ctx = egui::Context::default();
        theme_install(&ctx);
        let draw = |app: &mut PhotoSortApp, name: &str, width, photo, look| {
            let (shown, tile) = tile_texts(app, &ctx, name, width, photo, look);
            let (texts, places): (Vec<_>, Vec<_>) = shown.into_iter().unzip();
            (texts, places, tile)
        };
        let (named, bare, strip) = (TileLook::Named, TileLook::Bare, TileLook::Strip);
        // Only the name, cut short with "…" where it doesn't fit.
        let (short, long) = ("GAB08541.ARW", "20230428_034640_IMG_4658.JPG");
        let (shown, ..) = draw(&mut app, short, 400.0, [40, 30], named);
        assert_eq!(shown, [short]);
        let (shown, places, tile) = draw(&mut app, long, 120.0, [40, 30], named);
        assert!(shown[0].starts_with("2023") && shown[0].ends_with('…'));
        assert!(places[0].right() <= tile.right() - S2);
        // Stars sit on the photo's bottom right, clear of the check mark,
        // and in the same place whether the name is short, long or hidden.
        app.decisions.entry(id).or_default().rating = Some(4);
        for (name, look, below) in [
            (short, named, CAPTION),
            (long, named, CAPTION),
            (short, bare, 0.0),
        ] {
            let (shown, places, tile) = draw(&mut app, name, 200.0, [40, 30], look);
            assert_eq!(shown[0], "★★★★");
            assert_eq!(shown.len(), if look == named { 2 } else { 1 });
            let photo = tile.bottom() - below;
            assert!(places[0].bottom() < photo && places[0].bottom() > photo - 20.0);
            assert!(places[0].right() < tile.right() - 4.0 - 2.0 * CHECK_RADIUS);
            assert!(places[0].center().x > tile.center().x);
        }
        // A photo with no room for five has a count, whole, whatever its
        // rating, even one thinner than the count.
        for (rating, photo) in [(4, [22, 30]), (1, [22, 30]), (5, [22, 30]), (4, [6, 40])] {
            app.decisions.entry(id).or_default().rating = Some(rating);
            let (shown, places, tile) = draw(&mut app, short, 120.0, photo, named);
            assert_eq!(shown[0], format!("{rating}★"));
            assert!(places[0].right() < tile.right() - 6.0 - 2.0 * CHECK_RADIUS);
        }
        // A problem is shortened to a word, and cut only if that is too long.
        app.decisions.clear();
        let analysis = crate::core::analysis::Analysis {
            issues: vec!["Motion blurred".into()],
            ..Default::default()
        };
        app.analysis.insert(id, analysis);
        for look in [named, bare] {
            let (shown, ..) = draw(&mut app, short, 200.0, [40, 30], look);
            assert_eq!(shown[0], "Motion blurred");
            let (shown, ..) = draw(&mut app, short, 120.0, [22, 30], look);
            assert_eq!(shown[0], "Blurred");
        }
        let (shown, ..) = draw(&mut app, short, 120.0, [19, 40], named);
        assert!(
            shown[0].starts_with('B') && shown[0].ends_with('…'),
            "{shown:?}"
        );
        // On a video wider than its place, play, "Best of" and the stars
        // share a line at the bottom of the picture, apart from each other.
        app.decisions.entry(id).or_default().rating = Some(4);
        app.cull_groups = Arc::new(HashMap::from([(id, 1)]));
        app.group_best = HashMap::from([(1, (id, 3))]);
        let (shown, places, tile) = draw(&mut app, "clip.MP4", 260.0, [80, 30], named);
        assert!(
            shown[1].ends_with("Best of 3") && shown[2] == "★★★★",
            "{shown:?}"
        );
        assert!(places[0].right() < places[1].left() && places[1].right() < places[2].left());
        for place in &places[..3] {
            assert!((place.bottom() - places[0].bottom()).abs() < 1.0);
            assert!(place.bottom() < tile.bottom() - CAPTION - 20.0);
        }
        // A strip's small tile keeps its stars at the top, off those badges.
        let (shown, places, tile) = draw(&mut app, "clip.MP4", 84.0, [80, 24], strip);
        assert!(shown[1].ends_with(" 3") && shown[2] == "★★★★", "{shown:?}");
        assert!(places[0].right() < places[1].left() && places[1].right() < tile.right());
        assert!(places[2].bottom() < places[1].top());
    }
    #[test]
    fn staged_rotation_updates_every_thumbnail_layout_without_new_image_work() {
        let temp = tempfile::tempdir().unwrap();
        let mut app =
            PhotoSortApp::with_runtime(Runtime::with_cache(|| {}, temp.path().join("cache")), None);
        let id = MediaId(1);
        app.media = vec![Media {
            id,
            path: temp.path().join("photo.jpg"),
            kind: MediaKind::Photo,
            fingerprint: Fingerprint::default(),
        }];
        app.index.insert(id, 0);
        app.filtered = vec![0];
        app.active = Some(id);
        let ctx = egui::Context::default();
        theme_install(&ctx);
        let texture = ctx.load_texture(
            "canonical",
            egui::ColorImage::filled([40, 20], Color32::WHITE),
            egui::TextureOptions::LINEAR,
        );
        let texture_id = texture.id();
        // Easy Delete's grid shows suggestions, so give the photo one.
        app.delete_review
            .replace(vec![crate::core::delete_review::Entry {
                subject: id,
                companion: None,
                category: crate::core::delete_review::Category::Dark,
                tag: "Tag".into(),
                keep_why: String::new(),
                eyes: Vec::new(),
                extra: Vec::new(),
                reason: "dark".into(),
            }]);
        app.textures.insert(
            (id, false),
            Texture {
                handle: texture,
                bytes: 3200,
                used: 0,
            },
        );
        // Pick Best's grid needs a group of two; its cards draw photos the
        // same way as Easy Delete's.
        for step in [Step::Cull, Step::Organize, Step::EasyDelete, Step::Rotation] {
            app.step = step;
            // Each workflow is checked on its own requests.
            app.requested.clear();
            for turns in [0, 1, 2, 3] {
                app.decisions.entry(id).or_default().turns = turns;
                app.rotation_review.replace_suggestions(vec![(id, turns)]);
                {
                    let output = ctx.run_test(
                        egui::RawInput {
                            screen_rect: Some(egui::Rect::from_min_size(
                                egui::Pos2::ZERO,
                                egui::vec2(640.0, 600.0),
                            )),
                            ..Default::default()
                        },
                        |ui| {
                            egui::CentralPanel::default().show(ui, |ui| {
                                app.library(ui);
                            });
                        },
                    );
                    // Every image drawn from the texture (a tile, and in
                    // Organize also its preview panel) keeps the turned shape.
                    let mut images = Vec::new();
                    for clipped in &output.shapes {
                        if let egui::Shape::Mesh(mesh) = &clipped.shape
                            && mesh.texture_id == texture_id
                        {
                            let mut bounds = egui::Rect::NOTHING;
                            for vertex in &mesh.vertices {
                                bounds.extend_with(vertex.pos);
                            }
                            images.push(bounds);
                        }
                    }
                    assert!(!images.is_empty());
                    let turned = if turns % 2 == 0 { 2.0 } else { 0.5 };
                    let count = images.len();
                    for (i, bounds) in images.into_iter().enumerate() {
                        // Fix Rotation's card shows the untouched original
                        // before the correction.
                        let expected = if step == Step::Rotation && count > 1 && i == 0 {
                            2.0
                        } else {
                            turned
                        };
                        assert!(bounds.is_positive());
                        assert!((bounds.width() / bounds.height() - expected).abs() < 0.01);
                    }
                    // Organize's preview panel asks for the larger preview
                    // of the clicked photo, rotated or not; thumbnails are
                    // never decoded again for a rotation.
                    assert!(
                        app.requested
                            .iter()
                            .all(|request| step == Step::Organize && *request == (id, true)),
                        "rotation must reuse canonical pixels"
                    );
                    assert_eq!(app.textures.len(), 1);
                }
            }
        }
    }
    #[test]
    fn photos_marked_for_trash_stay_bright_where_marked_and_dim_elsewhere() {
        let temp = tempfile::tempdir().unwrap();
        let mut app =
            PhotoSortApp::with_runtime(Runtime::with_cache(|| {}, temp.path().join("cache")), None);
        let id = MediaId(1);
        app.media = vec![Media {
            id,
            path: temp.path().join("photo.jpg"),
            kind: MediaKind::Photo,
            fingerprint: Fingerprint::default(),
        }];
        app.index.insert(id, 0);
        app.filtered = vec![0];
        app.active = Some(id);
        app.decisions.entry(id).or_default().rejected = true;
        let ctx = egui::Context::default();
        theme_install(&ctx);
        // Fade-ins finish at once, so a dim would show in a single frame.
        ctx.global_style_mut(|style| style.animation_time = 0.0);
        let texture = ctx.load_texture(
            "photo",
            egui::ColorImage::filled([40, 30], Color32::WHITE),
            egui::TextureOptions::LINEAR,
        );
        let texture_id = texture.id();
        app.delete_review
            .replace(vec![crate::core::delete_review::Entry {
                subject: id,
                companion: None,
                category: crate::core::delete_review::Category::Dark,
                tag: "Tag".into(),
                keep_why: String::new(),
                eyes: Vec::new(),
                extra: Vec::new(),
                reason: "dark".into(),
            }]);
        for preview in [true, false] {
            app.textures.insert(
                (id, preview),
                Texture {
                    handle: texture.clone(),
                    bytes: 4800,
                    used: 0,
                },
            );
        }
        let render = |app: &mut PhotoSortApp| {
            ctx.run_test(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(640.0, 600.0),
                    )),
                    ..Default::default()
                },
                |ui| {
                    egui::CentralPanel::default().show(ui, |ui| app.library(ui));
                },
            )
        };
        for step in [Step::Cull, Step::EasyDelete] {
            app.step = step;
            app.trash_steps.insert(id, step);
            let output = render(&mut app);
            super::super::review_card::assert_trash_drawn_bright(&output, texture_id);
            // Marked in another step: still there, still edged, but darker.
            app.trash_steps.insert(id, Step::PickBest);
            let output = render(&mut app);
            let dimmed = output.shapes.iter().any(|clipped| {
                let mut shapes = vec![&clipped.shape];
                while let Some(shape) = shapes.pop() {
                    match shape {
                        egui::Shape::Vec(inner) => shapes.extend(inner),
                        egui::Shape::Mesh(mesh) if mesh.texture_id == texture_id => {
                            return mesh.vertices.iter().all(|v| v.color.r() < 128);
                        }
                        _ => {}
                    }
                }
                false
            });
            assert!(dimmed, "{step:?}");
        }
    }
    #[test]
    fn similar_sets_lay_out_from_runs_kept_until_the_photos_or_groups_change() {
        let temp = tempfile::tempdir().unwrap();
        let mut app =
            PhotoSortApp::with_runtime(Runtime::with_cache(|| {}, temp.path().join("cache")), None);
        app.step = Step::Cull;
        app.browse.group_sort = crate::core::browsing::GroupSort::Time;
        app.media = (0..40)
            .map(|n| Media {
                id: MediaId(n),
                path: temp.path().join(format!("photo-{n}.jpg")),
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
        app.filtered = (0..40).collect();
        // Sets of 1, 5 and 7 photos between photos in none, and two runs
        // of set 3 apart.
        let set = |n: u64| match n {
            2 => Some(1),
            5..=9 => Some(2),
            12..=18 | 30..=31 => Some(3),
            _ => None,
        };
        app.cull_groups = Arc::new(
            (0..40)
                .filter_map(|n| Some((MediaId(n), set(n)?)))
                .collect(),
        );
        app.group_best = [
            (1, (MediaId(2), 1)),
            (2, (MediaId(5), 5)),
            (3, (MediaId(12), 9)),
        ]
        .into_iter()
        .collect();
        let ctx = egui::Context::default();
        let sets = app.photo_sets(&ctx);
        let groups: HashSet<_> = sets.runs.iter().filter_map(|(group, ..)| *group).collect();
        assert_eq!(groups.len(), 3);
        assert!(
            Arc::ptr_eq(&sets, &app.photo_sets(&ctx)),
            "kept between frames"
        );
        // Every line, position and section top as when they were all laid
        // out up front, at any width.
        for columns in 1..=4 {
            let (row, gap, header) = (50.0, 4.0, SET_HEADER);
            let lines = app.photo_lines(&ctx, columns, row, gap, header);
            let again = app.photo_lines(&ctx, columns, row, gap, header);
            let tops = |lines: &Lines| lines.sections.as_ref().unwrap().tops.clone();
            assert!(Arc::ptr_eq(&tops(&lines), &tops(&again)), "tops kept");
            let mut all = Vec::new();
            let mut top = 0.0;
            for &(group, start, end) in &sets.runs {
                all.push(Line {
                    top,
                    kind: LineKind::Header { group, start, end },
                });
                top += header;
                for first in (start..end).step_by(columns) {
                    let end = (first + columns).min(end);
                    all.push(Line {
                        top,
                        kind: LineKind::Cells { start: first, end },
                    });
                    top += row + gap;
                }
            }
            assert_eq!(lines.height(), top);
            let mut y = -30.0;
            while y < top + 60.0 {
                let first = all.partition_point(|l| l.top <= y).saturating_sub(1);
                let expected: Vec<Line> = all[first..]
                    .iter()
                    .take_while(|l| l.top < y + 170.0)
                    .copied()
                    .collect();
                assert_eq!(
                    lines.visible(y, y + 170.0),
                    expected,
                    "{columns} columns at {y}"
                );
                y += 7.0;
            }
            for position in 0..40 {
                let row = all.iter().find(|l| {
                    matches!(l.kind, LineKind::Cells { start, end } if (start..end).contains(&position))
                });
                assert_eq!(lines.top(position), row.unwrap().top);
                let header = all.iter().find(
                    |l| matches!(l.kind, LineKind::Header { start, .. } if start == position),
                );
                assert_eq!(lines.section_top(position), header.or(row).unwrap().top);
            }
        }
        // Another order or another grouping works them out again.
        app.filtered.reverse();
        let reordered = app.photo_sets(&ctx);
        assert!(!Arc::ptr_eq(&sets, &reordered));
        assert_eq!(reordered.runs[0], (None, 0, 8));
        app.cull_groups = Arc::new((*app.cull_groups).clone());
        assert!(!Arc::ptr_eq(&reordered, &app.photo_sets(&ctx)));
    }
    #[test]
    fn grid_virtualizes_and_keeps_requests_focus_and_comparison() {
        let temp = tempfile::tempdir().unwrap();
        let mut app =
            PhotoSortApp::with_runtime(Runtime::with_cache(|| {}, temp.path().join("cache")), None);
        app.step = Step::Cull;
        app.media = (0..100_000)
            .map(|n| Media {
                id: MediaId(n),
                path: temp.path().join(format!("photo-{n}.jpg")),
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
        app.filtered = (0..app.media.len()).collect();
        app.active = Some(MediaId(1));
        app.comparison = vec![MediaId(1), MediaId(2)];
        let ctx = egui::Context::default();
        theme_install(&ctx);
        let render = |app: &mut PhotoSortApp, width| {
            let mut offset = None;
            let _ = ctx.run_test(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(width, 600.0),
                    )),
                    ..Default::default()
                },
                |ui| {
                    let ctx = &ui.ctx().clone();
                    {
                        egui::CentralPanel::default().show(ui, |ui| {
                            app.library(ui);
                            assert!(ui.min_rect().right() <= width);
                            let salt = egui::Id::unique("library_grid");
                            offset = egui::scroll_area::State::load(
                                ctx,
                                ui.make_persistent_id(egui::IdSalt::new(salt)),
                            )
                            .map(|s| s.clamped_offset().y);
                        });
                    }
                },
            );
            offset.expect("rendered scroll state")
        };
        render(&mut app, 360.0);
        let first = app.requested.clone();
        assert!(
            !first.is_empty() && first.len() < 20,
            "virtualization requested {} of 100k images",
            first.len()
        );
        render(&mut app, 360.0);
        assert_eq!(
            first, app.requested,
            "redraw must not request the same thumbnails twice"
        );
        assert_eq!(app.active, Some(MediaId(1)));
        assert_eq!(app.comparison, vec![MediaId(1), MediaId(2)]);
        assert!(app.decisions.is_empty());
        app.set_active(MediaId(0));
        assert_eq!(
            render(&mut app, 576.0),
            0.0,
            "selecting a visible row must not jump the viewport"
        );
        // The thumbnails asked for so far have arrived; at most a few are
        // queued at once, so the revealed item can be requested next.
        app.requested.clear();
        app.set_active(MediaId(99_999));
        render(&mut app, 576.0);
        assert!(
            app.requested.contains(&(MediaId(99_999), false)),
            "keyboard focus must reveal an offscreen item"
        );
        assert!(
            app.requested.len() < 40,
            "revealing focus must stay virtualized"
        );
    }
}

/// A section header's height in a grouped grid or strip.
pub(super) const SET_HEADER: f32 = 26.0;

/// The lines of a Cull grid or strip, see [`PhotoSortApp::photo_lines`].
/// Every line is worked out when asked for, from the rows' height or the
/// similar sets' tops, so a library of any size costs nothing to lay out.
pub(super) struct Lines {
    pub(super) columns: usize,
    /// A row of photos' height.
    pub(super) row: f32,
    gap: f32,
    /// A similar set's header height.
    header: f32,
    count: usize,
    sections: Option<Sections>,
}
/// A grouped grid or strip's similar sets, with the top of each one's
/// header and the height of them all.
struct Sections {
    sets: Arc<PhotoSets>,
    tops: Arc<[f32]>,
    height: f32,
}
/// Cull's shown photos split into similar sets, see
/// [`PhotoSortApp::photo_sets`].
pub(super) struct PhotoSets {
    /// Each run of shown photos in one set, or in none: its set and its
    /// first and past-the-end positions.
    runs: Vec<(Option<usize>, usize, usize)>,
}
/// [`PhotoSets`] kept in the context between frames, with what they were
/// worked out from.
#[derive(Clone)]
struct SetsCache {
    key: (usize, u64, usize),
    groups: std::sync::Weak<HashMap<MediaId, usize>>,
    sets: Arc<PhotoSets>,
}
/// A cheap fingerprint of the photos shown, in order.
pub(super) fn order_checksum(order: &[usize]) -> u64 {
    order.iter().fold(0xcbf2_9ce4_8422_2325, |hash, &i| {
        (hash.rotate_left(5) ^ i as u64).wrapping_mul(0x5851_f42d_4c95_7f2d)
    })
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Line {
    pub(super) top: f32,
    pub(super) kind: LineKind,
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum LineKind {
    /// A similar set (or `None`, photos in no set) shown from `start` to `end`.
    Header {
        group: Option<usize>,
        start: usize,
        end: usize,
    },
    /// Photos `start..end`, side by side.
    Cells { start: usize, end: usize },
}
impl Lines {
    fn stride(&self) -> f32 {
        self.row + self.gap
    }
    fn rows(&self) -> usize {
        self.count.div_ceil(self.columns)
    }
    pub(super) fn height(&self) -> f32 {
        match &self.sections {
            Some(sections) => sections.height,
            None => (self.rows() as f32 * self.stride() - self.gap).max(0.0),
        }
    }
    /// Row `row` of the photos from `start` to `end`, whose first row is at `top`.
    fn row_line(&self, top: f32, start: usize, end: usize, row: usize) -> Line {
        let first = start + row * self.columns;
        Line {
            top: top + row as f32 * self.stride(),
            kind: LineKind::Cells {
                start: first,
                end: (first + self.columns).min(end),
            },
        }
    }
    /// The lines between `top` and `bottom`: the one `top` falls in, and
    /// each after it that starts above `bottom`.
    pub(super) fn visible(&self, top: f32, bottom: f32) -> Vec<Line> {
        let stride = self.stride();
        // The first row of `rows` starting at `first` that reaches below `top`.
        let first_row = |first: f32, rows: usize| {
            (((top - first) / stride).floor().max(0.0) as usize).min(rows.saturating_sub(1))
        };
        let Some(sections) = &self.sections else {
            let rows = self.rows();
            let first = (top / stride).floor().max(0.0) as usize;
            let last = ((bottom / stride).ceil() as usize + 1).min(rows);
            return (first..last)
                .map(|row| self.row_line(0.0, 0, self.count, row))
                .collect();
        };
        let runs = &sections.sets.runs;
        let mut lines = Vec::new();
        let first = sections
            .tops
            .partition_point(|t| *t <= top)
            .saturating_sub(1);
        for (n, (&(group, start, end), &header)) in runs
            .iter()
            .zip(sections.tops.iter())
            .enumerate()
            .skip(first)
        {
            if header >= bottom {
                break;
            }
            let rows_top = header + self.header;
            if n > first || rows_top > top {
                lines.push(Line {
                    top: header,
                    kind: LineKind::Header { group, start, end },
                });
            }
            let rows = (end - start).div_ceil(self.columns);
            // Rows above `top` in a later set cannot be: it starts below.
            let from = if n == first {
                first_row(rows_top, rows)
            } else {
                0
            };
            for row in from..rows {
                let line = self.row_line(rows_top, start, end, row);
                if line.top >= bottom {
                    break;
                }
                lines.push(line);
            }
        }
        lines
    }
    /// The top of the row holding `position`.
    pub(super) fn top(&self, position: usize) -> f32 {
        let Some(sections) = &self.sections else {
            return (position / self.columns) as f32 * self.stride();
        };
        let runs = &sections.sets.runs;
        let at = runs
            .partition_point(|(_, start, _)| *start <= position)
            .saturating_sub(1);
        match runs.get(at) {
            Some(&(_, start, end)) if (start..end).contains(&position) => {
                sections.tops[at]
                    + self.header
                    + ((position - start) / self.columns) as f32 * self.stride()
            }
            _ => 0.0,
        }
    }
    /// The top of the row holding `position`, or of its section's header
    /// when it is the first photo there.
    pub(super) fn section_top(&self, position: usize) -> f32 {
        if let Some(sections) = &self.sections
            && let Ok(at) = sections
                .sets
                .runs
                .binary_search_by_key(&position, |(_, start, _)| *start)
        {
            return sections.tops[at];
        }
        self.top(position)
    }
    /// The first photo on the line at `y`, or on the next line with photos.
    pub(super) fn position_at(&self, y: f32) -> Option<usize> {
        let lines = self.visible(y, y + self.stride() * 2.0);
        lines.into_iter().find_map(|line| match line.kind {
            LineKind::Cells { start, end } if start < end => Some(start),
            _ => None,
        })
    }
}
