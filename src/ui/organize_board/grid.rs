//! The board itself: the shown folders' headers and photo rows, laid out
//! once and reused, with scrolling, gliding and the selection rectangle.
use super::sidebar::{preview_card, resting};
use super::*;

/// A row of the board: a folder's header, or a row of its photos.
pub(in crate::ui::workspace) enum Row {
    Header(usize),
    Tiles(usize, photo_rows::PhotoRow),
}

/// What the board's rows are laid out from.
#[derive(Clone, PartialEq)]
pub(in crate::ui::workspace) struct BoardRowsKey {
    arranged: u64,
    focus: Vec<String>,
    width: f32,
    target: f32,
    gap: f32,
    spacing: f32,
}

/// The shown sections laid out as header and photo rows, with each row's
/// top, height and bottom in the scrolled board, and the board's height.
pub(in crate::ui::workspace) struct BoardRows {
    key: BoardRowsKey,
    rows: Vec<Row>,
    tops: Vec<f32>,
    heights: Vec<f32>,
    bottoms: Vec<f32>,
    total: f32,
    /// The shape each photo was laid out with, by its place in `filtered`;
    /// zero for a photo in a folder that is not shown.
    aspects: Vec<f32>,
    /// Each photo's place in `filtered`, by its place in `media`.
    places: Vec<u32>,
}

/// How long a board just opened waits for its first screenful's shapes
/// before it lays them out as 4:3 and lets them glide when they come.
const SHAPES_WAIT: std::time::Duration = std::time::Duration::from_millis(600);
/// The most photos at the top of a board just opened whose shapes it waits
/// for: a screen of small tiles.
const SHAPES_FIRST: usize = 64;

/// How long after the rows last moved new shapes wait to move them again.
const RESHAPE_EVERY: f64 = 0.15;

/// A photo's tile: its photo at the row's height and the inset around it.
fn tile(aspect: f32) -> photo_rows::Tile {
    photo_rows::Tile {
        aspect,
        extra: 2.0 * TILE_INSET,
        min_width: MIN_TILE,
    }
}

/// A tile row's height: its photo at the row's height, the inset around
/// it and the caption under it.
fn tile_height(photo: f32) -> f32 {
    photo + TILE_INSET + library::CAPTION
}

impl BoardRows {
    /// Where the photo at `place` in `filtered` is laid out on the board.
    fn tile_rect(&self, place: usize, sections: &[Section]) -> Option<egui::Rect> {
        let row = self
            .rows
            .partition_point(|row| Self::start(row, sections) <= place)
            .checked_sub(1)?;
        let Row::Tiles(_, tiles) = &self.rows[row] else {
            return None;
        };
        let &(left, width) = tiles.tiles.get(place.checked_sub(tiles.range.start)?)?;
        Some(egui::Rect::from_min_size(
            egui::pos2(left, self.tops[row]),
            egui::vec2(width, self.heights[row]),
        ))
    }
    /// The first photo of a row, or of a header's folder.
    fn start(row: &Row, sections: &[Section]) -> usize {
        match row {
            Row::Header(section) => sections[*section].range.start,
            Row::Tiles(_, tiles) => tiles.range.start,
        }
    }
    /// Lays out again the rows around the photos at the places in
    /// `changed` (ascending), now in the shapes given, and leaves every
    /// other row as it is: exactly what laying out every row would give.
    /// A row is made from its own photos and the one after them, so the
    /// rows from the one before a changed photo are made again until a new
    /// row starts where an old one did. `false` when the rows are not the
    /// ones `sections` was laid out as.
    fn reshape(&mut self, sections: &[Section], changed: &[(usize, f32)]) -> bool {
        for &(place, aspect) in changed {
            self.aspects[place] = aspect;
        }
        let mut lowest = self.rows.len();
        let mut justifier: Option<(usize, photo_rows::Justifier)> = None;
        // From the last one back, so the rows before stay where they are.
        for &(place, _) in changed.iter().rev() {
            let holding = self
                .rows
                .partition_point(|row| Self::start(row, sections) <= place)
                .saturating_sub(1);
            let Some(Row::Tiles(section, row)) = self.rows.get(holding) else {
                return false;
            };
            let section = *section;
            let range = sections[section].range.clone();
            if !row.range.contains(&place) || !range.contains(&place) {
                return false;
            }
            // The first photo of a row also decided where the row before
            // it ended.
            let first = match holding.checked_sub(1).map(|before| &self.rows[before]) {
                Some(Row::Tiles(..)) if row.range.start == place => holding - 1,
                _ => holding,
            };
            let Row::Tiles(_, row) = &self.rows[first] else {
                return false;
            };
            let mut at = row.range.start;
            if justifier.as_ref().is_none_or(|(of, _)| *of != section) {
                let tiles = self.aspects[range.clone()]
                    .iter()
                    .map(|a| tile(*a))
                    .collect();
                justifier = Some((
                    section,
                    photo_rows::Justifier::new(
                        tiles,
                        self.key.width,
                        self.key.target,
                        self.key.gap,
                    ),
                ));
            }
            let layout = &justifier.as_ref().unwrap().1;
            let mut fresh = Vec::new();
            let mut until = first;
            loop {
                let mut row = layout.row(at - range.start);
                row.range = row.range.start + range.start..row.range.end + range.start;
                at = row.range.end;
                fresh.push(row);
                // Old rows of this folder that start before the new row's
                // end are replaced.
                while let Some(Row::Tiles(of, old)) = self.rows.get(until)
                    && *of == section
                    && old.range.start < at
                {
                    until += 1;
                }
                let joins = matches!(
                    self.rows.get(until),
                    Some(Row::Tiles(of, old)) if *of == section && old.range.start == at
                );
                if at > place && (at == range.end || joins) {
                    break;
                }
            }
            self.heights.splice(
                first..until,
                fresh.iter().map(|row| tile_height(row.height)),
            );
            self.rows.splice(
                first..until,
                fresh.into_iter().map(|row| Row::Tiles(section, row)),
            );
            lowest = lowest.min(first);
        }
        // Every row from the first one made again gets its place, by the
        // sums a whole layout makes.
        let mut y = self.tops.get(lowest).copied().unwrap_or(self.total);
        self.tops.truncate(lowest);
        self.bottoms.truncate(lowest);
        for (row, height) in self.rows.iter().zip(&self.heights).skip(lowest) {
            self.tops.push(y);
            self.bottoms.push(y + height);
            y += match row {
                Row::Header(_) => *height,
                Row::Tiles(..) => height + self.key.spacing,
            };
        }
        self.total = y;
        true
    }
}

/// A folder's header above its photos: name, parent path and counts.
#[allow(clippy::too_many_arguments)]
fn section_header(
    ui: &egui::Ui,
    rect: egui::Rect,
    path: Option<&str>,
    root: &str,
    counts: &str,
    hovered: bool,
    pending: Option<Pending>,
    faces: Option<&[people::FaceImage]>,
) {
    use egui_phosphor::regular as icon;
    let painter = ui.painter_at(rect);
    let y = rect.bottom() - 16.0;
    let (glyph, title, parent) = match path {
        None => (
            match pending {
                None => icon::PUSH_PIN,
                Some(Pending::Running) => icon::HOURGLASS_MEDIUM,
                Some(_) => icon::CIRCLE_DASHED,
            },
            unplaced_title(pending).to_owned(),
            String::new(),
        ),
        Some("") => (icon::HARD_DRIVES, root.to_owned(), String::new()),
        Some(path) => (
            icon::FOLDER_SIMPLE,
            leaf(path).to_owned(),
            path.rsplit_once('/')
                .map(|(parent, _)| parent.replace('/', " / "))
                .unwrap_or_default(),
        ),
    };
    let color = if hovered { colors().ink } else { colors().gold };
    match faces {
        // A person's folder shows their face, a little larger than in the sidebar.
        Some(faces) if !faces.is_empty() => {
            use people::HEADER_FACE;
            people::paint_faces(
                &painter,
                egui::Rect::from_min_size(
                    egui::pos2(rect.left(), y - HEADER_FACE / 2.0),
                    egui::vec2(HEADER_FACE * 1.55, HEADER_FACE),
                ),
                faces,
                colors().bg,
            )
        }
        _ => {
            painter.text(
                egui::pos2(rect.left() + 2.0, y),
                Align2::LEFT_CENTER,
                glyph,
                FontId::proportional(16.0),
                color,
            );
        }
    }
    let title = painter.layout_no_wrap(title, semibold(14.0), colors().ink);
    let mut x = rect.left()
        + match faces.map_or(0, <[_]>::len) {
            0 => 26.0,
            1 => people::HEADER_FACE + 8.0,
            _ => people::HEADER_FACE * 1.55 + 8.0,
        };
    let title_width = title.size().x;
    painter.galley(egui::pos2(x, y - title.size().y / 2.0), title, colors().ink);
    x += title_width + 10.0;
    if !parent.is_empty() {
        let parent = painter.layout_no_wrap(
            format!("in {parent}"),
            FontId::proportional(11.5),
            colors().faint,
        );
        let width = parent.size().x;
        painter.galley(
            egui::pos2(x, y - parent.size().y / 2.0),
            parent,
            colors().faint,
        );
        x += width + 10.0;
    }
    let mut job = egui::text::LayoutJob::simple_singleline(
        counts.to_owned(),
        FontId::proportional(11.5),
        colors().muted,
    );
    job.wrap = egui::text::TextWrapping::truncate_at_width((rect.right() - x).max(10.0));
    let counts = painter.layout_job(job);
    painter.galley(
        egui::pos2(x, y - counts.size().y / 2.0),
        counts,
        colors().muted,
    );
}

impl PhotoSortApp {
    /// The shown sections as header and tile rows: justified rows, each
    /// photo as wide as its shape needs at the row's height. Laid out again
    /// only when what they depend on changes, so a still board costs
    /// nothing per frame however many photos it holds. A photo whose shape
    /// changed (its size arrived with its thumbnail, or it was turned)
    /// lays out the rows around it alone.
    fn board_rows(&mut self, key: BoardRowsKey) -> Arc<BoardRows> {
        if let Some(rows) = &self.board.rows
            && rows.key == key
        {
            let reshaped = &self.board.reshaped;
            if !reshaped.all && (reshaped.ids.is_empty() || self.reshape_rows()) {
                self.board.reshaped.clear();
                return self.board.rows.clone().expect("rows were just checked");
            }
        }
        // Laid out again in full with nothing else changed: a photo's
        // shape did (every photo turned at once, or one too many to patch).
        self.board.reflowed |= self.board.rows.as_ref().is_some_and(|rows| rows.key == key)
            && !self.board.reshaped.is_empty();
        self.board.reshaped.clear();
        let mut rows = Vec::new();
        let mut tops = Vec::new();
        let mut heights = Vec::new();
        let mut aspects = vec![0.0; self.filtered.len()];
        let mut y = 0.0;
        for (index, section) in self.board.sections.iter().enumerate() {
            if !shows(&key.focus, section.path.as_deref()) {
                continue;
            }
            rows.push(Row::Header(index));
            tops.push(y);
            heights.push(HEADER);
            y += HEADER;
            let tiles: Vec<photo_rows::Tile> = section
                .range
                .clone()
                .map(|position| {
                    let id = self.media[self.filtered[position]].id;
                    let aspect = self.photo_aspect(id, self.preview_turns(id));
                    aspects[position] = aspect;
                    tile(aspect)
                })
                .collect();
            for mut row in photo_rows::justify(&tiles, key.width, key.target, key.gap) {
                row.range =
                    row.range.start + section.range.start..row.range.end + section.range.start;
                let height = tile_height(row.height);
                rows.push(Row::Tiles(index, row));
                tops.push(y);
                heights.push(height);
                y += height + key.spacing;
            }
        }
        let bottoms = tops.iter().zip(&heights).map(|(t, h)| t + h).collect();
        let mut places = vec![u32::MAX; self.media.len()];
        for (position, &index) in self.filtered.iter().enumerate() {
            places[index] = position as u32;
        }
        let laid = Arc::new(BoardRows {
            key,
            rows,
            tops,
            heights,
            bottoms,
            total: y,
            aspects,
            places,
        });
        self.board.rows = Some(laid.clone());
        laid
    }
    /// Draws the photo at `position` in `filtered` on its way to `target`
    /// (both in board coordinates), unless `viewport` is given and none of
    /// it is in view.
    fn board_tile(
        &mut self,
        ui: &mut egui::Ui,
        origin: egui::Pos2,
        viewport: Option<egui::Rect>,
        position: usize,
        target: egui::Rect,
        dim: bool,
    ) {
        let Some(&media) = self.filtered.get(position) else {
            return;
        };
        let rect = self
            .board
            .reflow
            .place(Slot::Photo(self.media[media].id), target);
        if viewport.is_some_and(|viewport| !rect.intersects(viewport)) {
            return;
        }
        let rect = rect.translate(origin.to_vec2());
        let settled = target.min + origin.to_vec2();
        ui.scope_builder(
            egui::UiBuilder::new()
                .id_salt(("board", position))
                .max_rect(rect),
            |ui| {
                // Photos wait, dimmed, for the grouping that will place them.
                if dim {
                    ui.multiply_opacity(0.45);
                }
                self.card_settling(
                    ui,
                    media,
                    rect.width(),
                    rect.height(),
                    library::TileLook::Named,
                    Some(settled),
                )
            },
        );
    }
    /// A board just opened draws nothing for a moment while the shapes of
    /// the `screen` photos at its top are read, so they appear in shape
    /// instead of as 4:3 tiles that reshape at once. Reading them takes a
    /// few milliseconds each; a slow disk gives up after `SHAPES_WAIT`.
    /// Their thumbnails are asked for meanwhile, so the wait costs them
    /// nothing; one that comes first brings its shape too.
    fn board_waits_for_shapes(&mut self, screen: usize) -> bool {
        let Some(since) = self.board.shapes_wait else {
            return false;
        };
        let focus = &self.board.focus;
        let unknown: Vec<MediaId> = self
            .board
            .sections
            .iter()
            .filter(|section| shows(focus, section.path.as_deref()))
            .flat_map(|section| section.range.clone())
            .filter_map(|position| self.media.get(*self.filtered.get(position)?))
            .filter(|m| m.kind != MediaKind::Video)
            .take(screen)
            .map(|m| m.id)
            .filter(|id| {
                !self.metadata.contains_key(id)
                    && !self.shapes.contains_key(id)
                    && !self.textures.contains_key(&(*id, false))
            })
            .collect();
        let waiting = since.elapsed() < SHAPES_WAIT && !unknown.is_empty();
        if waiting {
            for id in unknown {
                self.texture(id, false);
            }
        } else {
            self.board.shapes_wait = None;
        }
        waiting
    }
    /// Checks the photos noted as possibly reshaped against the shapes the
    /// rows were laid out with, and lays out again the rows around those
    /// that differ. Most do not: a thumbnail usually brings the size the
    /// rows assumed, and a Trash mark or a rating changes no shape.
    /// `false` when the rows have to be laid out in full instead.
    fn reshape_rows(&mut self) -> bool {
        let Some(laid) = &self.board.rows else {
            return false;
        };
        let mut changed: Vec<(usize, f32)> = self
            .board
            .reshaped
            .ids
            .iter()
            .filter_map(|id| {
                let place = *laid.places.get(*self.index.get(id)?)? as usize;
                let was = *laid.aspects.get(place)?;
                let now = self.photo_aspect(*id, self.preview_turns(*id));
                (was != 0.0 && was != now).then_some((place, now))
            })
            .collect();
        if changed.is_empty() {
            return true;
        }
        self.board.reflowed = true;
        changed.sort_by_key(|(place, _)| *place);
        changed.dedup_by_key(|(place, _)| *place);
        // Shared only while a frame draws from them; then lay out in full.
        self.board
            .rows
            .as_mut()
            .and_then(Arc::get_mut)
            .is_some_and(|laid| laid.reshape(&self.board.sections, &changed))
    }
    /// Photos were just moved to other folders. The scroll anchor would
    /// follow the photo at the top of the view to wherever it now sits, so
    /// the view holds still on the first photo from its top that stayed in
    /// its folder instead. Read from the rows as last drawn, before the
    /// board is arranged again.
    pub(super) fn board_hold_view(&mut self) {
        let arranged = self.board.arranged;
        let Some(laid) = self
            .board
            .rows
            .clone()
            .filter(|l| l.key.arranged == arranged)
        else {
            return;
        };
        let Some(draft) = self.organize_drafts.get(&self.group_mode) else {
            return;
        };
        let offset = self.library_offset;
        let top = laid.bottoms.partition_point(|bottom| *bottom <= offset);
        let stayed = laid
            .rows
            .iter()
            .zip(&laid.tops)
            .skip(top)
            .find_map(|(row, top)| {
                let Row::Tiles(section, tiles) = row else {
                    return None;
                };
                let folder = self.board.sections.get(*section)?.path.as_ref();
                tiles.range.clone().find_map(|position| {
                    let id = self.media[*self.filtered.get(position)?].id;
                    (draft.labels().get(&id) == folder).then_some((id, top - offset))
                })
            });
        self.board.held = Some((arranged, stayed));
    }
    /// The middle of Organize: photos grouped under their destination folder.
    pub(in crate::ui::workspace) fn organize_board(&mut self, ui: &mut egui::Ui) {
        if self.board.sidebar_frame != Some(ui.ctx().cumulative_frame_nr()) {
            self.organize_sidebar(ui, ui.available_width());
        } else if self.board.sections.last().map_or(0, |s| s.range.end) != self.filtered.len() {
            // The bar, drawn after the sidebar, changed what is shown.
            self.filter_dirty = true;
            self.refilter();
        }
        // The clicked photo, large, on the right, when it fits beside a
        // usable board; otherwise it opens over the board on request.
        if self.board.layout.preview {
            let widest = (ui.available_width() - BOARD_MIN - BOARD_GAP).clamp(PREVIEW_MIN, 1100.0);
            let preview_width = (ui.available_width() * 0.42).clamp(PREVIEW_MIN, widest.min(900.0));
            share_panel(ui, "organize_preview_panel");
            egui::Panel::right("organize_preview_panel")
                .resizable(true)
                .default_size(preview_width)
                .size_range(PREVIEW_MIN..=widest)
                .frame(
                    egui::Frame::new()
                        .fill(colors().panel)
                        .stroke(Stroke::new(1.0, colors().edge))
                        .corner_radius(R_SURFACE)
                        .inner_margin(S2 - 1.0)
                        .outer_margin(egui::Margin {
                            left: BOARD_GAP as i8,
                            right: 0,
                            top: 0,
                            bottom: 0,
                        }),
                )
                .show(ui, |ui| self.board_preview(ui));
        } else {
            let board = ui.available_rect_before_wrap();
            self.board_preview_overlay(ui.ctx(), board);
        }
        let pending = self.board_pending();
        self.analysis_banner(ui);
        if pending.is_some_and(|p| p != Pending::Running) {
            self.organize_notice(ui);
            ui.add_space(S2);
        }
        self.board_summary(ui);
        // A minimized or collapsed window has no room for a tile: the rows
        // stay as they are for when it comes back, rather than be laid out
        // one photo per row and then again.
        if ui.available_width() < MIN_TILE || ui.available_height() <= 0.0 {
            return;
        }
        // As many photos as the view can show: rows of the narrowest tiles.
        let screen = {
            let size = self.photo_size();
            let gap = ui.spacing().item_spacing.x;
            let narrowest = (size * photo_rows::ASPECTS.start() + 2.0 * TILE_INSET).max(MIN_TILE);
            let across = ((ui.available_width() + gap) / (narrowest + gap)).floor();
            let down = (ui.available_height() / tile_height(size)).floor() + 1.0;
            ((across.max(1.0) * down) as usize).min(SHAPES_FIRST)
        };
        if self.board_waits_for_shapes(screen) {
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_millis(16));
            return;
        }
        let width = ui.available_width();
        let spacing = ui.spacing().item_spacing.y;
        // Shapes that arrive soon after the rows last moved wait a moment
        // and move them together, so a loading board settles in a few
        // smooth moves rather than one per thumbnail.
        let now = ui.input(|i| i.time);
        let wait = self
            .board
            .reshaped_at
            .map_or(0.0, |at| RESHAPE_EVERY - (now - at));
        let held = (wait > 0.0).then(|| std::mem::take(&mut self.board.reshaped));
        let laid = self.board_rows(BoardRowsKey {
            arranged: self.board.arranged,
            focus: self.board.focus.clone(),
            width,
            target: self.photo_size(),
            gap: ui.spacing().item_spacing.x,
            spacing,
        });
        if let Some(held) = held.filter(|held| !held.is_empty()) {
            self.board.reshaped.merge(held);
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_secs_f64(wait));
        }
        if std::mem::take(&mut self.board.reflowed) {
            self.board.reshaped_at = Some(now);
        }
        let focus = &laid.key.focus;
        let (rows, tops, heights, bottoms) = (&laid.rows, &laid.tops, &laid.heights, &laid.bottoms);
        let total = laid.total;
        if rows.is_empty() {
            if self.filtered.is_empty()
                && (!self.query.trim().is_empty() || self.filter != Filter::All)
            {
                let clear = states::notice_card(
                    ui,
                    egui_phosphor::regular::MAGNIFYING_GLASS,
                    "No photos match",
                    "The search and filter hide every photo here.",
                    Some(("Clear search and filter", true)),
                );
                if clear {
                    self.query.clear();
                    self.filter = Filter::All;
                    self.filter_dirty = true;
                }
                return;
            }
            ui.centered_and_justified(|ui| {
                ui.label(
                    RichText::new(if focus.len() > 1 {
                        "These folders are empty. Drag photos here."
                    } else {
                        "This folder is empty. Drag photos here."
                    })
                    .color(colors().muted),
                );
            });
            return;
        }
        let holds = |row: &Row, position: usize| match row {
            Row::Tiles(_, tiles) => tiles.range.contains(&position),
            Row::Header(_) => false,
        };
        let scroll = egui::ScrollArea::vertical()
            .id_salt(("organize_board", self.group_mode))
            .auto_shrink([false, false]);
        let saved_offset = || {
            egui::scroll_area::State::load(
                ui.ctx(),
                ui.make_persistent_id(egui::IdSalt::new(("organize_board", self.group_mode))),
            )
            .map(|state| state.clamped_offset().y)
        };
        // Rows above the view change height as photos' sizes arrive with
        // their thumbnails, or as the window is resized: the photo at the
        // top of the view stays where it was.
        // Kept per library, so another folder's photo is never the anchor.
        let anchor_key = egui::Id::unique(("organize-board-anchor", self.group_mode, &self.root));
        // A photo just moved to another folder is not followed there: the
        // view holds on one that stayed, see `board_hold_view`.
        let arranged = self.board.arranged;
        let held = self.board.held.take_if(|held| held.0 != arranged);
        let anchor = match held {
            Some((_, stayed)) => stayed,
            None => ui
                .data(|d| d.get_temp::<Option<(MediaId, f32)>>(anchor_key))
                .flatten(),
        };
        let anchor = anchor
            .and_then(|(id, shift)| {
                let position = self
                    .index
                    .get(&id)
                    .and_then(|index| self.filtered.iter().position(|i| i == index))?;
                let row = rows.iter().position(|row| holds(row, position))?;
                Some(tops[row] - shift)
            })
            .zip(saved_offset())
            .filter(|(wanted, offset)| (wanted - offset).abs() > 0.5)
            .map(|(wanted, _)| wanted.max(0.0));
        // A folder clicked in the sidebar: its header (or, without one, the
        // first folder inside it) eases up to the top of the view, or jumps
        // there when motion is reduced.
        let glide_to = self.board.glide.take().and_then(|glide| {
            let header = |row: &Row| match row {
                Row::Header(index) => self.board.sections[*index].path.as_deref(),
                Row::Tiles(..) => None,
            };
            let row =
                (0..rows.len()).find(|i| header(&rows[*i]).is_some_and(|p| within(p, &glide.0)))?;
            let end = (total - ui.available_height()).max(0.0);
            self.board.glide = Some(glide);
            Some(tops[row].min(end))
        });
        let mut glide = None;
        // Where the view is moved this frame, if it is.
        let mut set_to = None;
        // The view scrolls to hold the photo at its top still.
        let mut holding = false;
        if let Some(target) = glide_to {
            self.library_reveal = false;
            self.board.to_top = false;
            let from = saved_offset().unwrap_or(0.0);
            let dt = ui.input(|i| i.stable_dt).min(0.1);
            let step = if ui.style().animation_time == 0.0 {
                1.0
            } else {
                1.0 - (-dt * 14.0).exp()
            };
            let next = from + (target - from) * step;
            let next = if (target - next).abs() < 1.0 {
                target
            } else {
                next
            };
            set_to = Some(next);
            glide = Some((next, target));
            ui.ctx().request_repaint();
        } else if std::mem::take(&mut self.board.to_top) {
            set_to = Some(0.0);
        } else if std::mem::take(&mut self.library_reveal)
            && let Some(position) = self
                .active
                .and_then(|id| self.index.get(&id))
                .and_then(|index| self.filtered.iter().position(|i| i == index))
            && let Some(row) = rows.iter().position(|row| holds(row, position))
        {
            let offset = anchor.or(saved_offset()).unwrap_or(0.0);
            let (top, height) = (tops[row], heights[row]);
            if top < offset {
                set_to = Some((top - HEADER).max(0.0));
            } else if top + height > offset + ui.available_height() {
                set_to = Some((top + height - ui.available_height()).max(0.0));
            } else if let Some(offset) = anchor {
                set_to = Some(offset);
                holding = true;
            }
        } else if let Some(offset) = anchor {
            set_to = Some(offset);
            holding = true;
        }
        let was_offset = saved_offset().unwrap_or(0.0);
        let still = ui.style().animation_time == 0.0;
        let dt = ui.input(|i| i.stable_dt);
        let frame = ui.ctx().cumulative_frame_nr();
        let faces_mode = self.board.people.signature.is_some();
        let editable = self.board_editable();
        let root = self.board_root_name();
        let dim = matches!(pending, Some(Pending::Running | Pending::Waiting));
        let mut keep: Option<Vec<MediaId>> = None;
        let mut drop: Option<(Vec<MediaId>, String)> = None;
        let mut select_section: Option<(usize, egui::Modifiers)> = None;
        let active_position = self
            .active
            .and_then(|id| self.index.get(&id))
            .and_then(|index| self.filtered.iter().position(|i| i == index));
        let selecting = self.library_selection_mode() && self.selection_ready();
        let mut marquee: Option<(egui::Rect, Vec<MediaId>)> = None;
        let output = crate::ui::theme::show_at(ui, scroll, set_to, |ui, viewport| {
            let origin = ui.max_rect().min;
            ui.set_min_size(egui::vec2(width, total));
            // Tiles ease to the places a photo's new shape gave them.
            let held = if holding {
                viewport.min.y - was_offset
            } else {
                0.0
            };
            self.board.reflow.begin(&laid.key, frame, held, dt, still);
            // Registered before the tiles, so a press on a tile still picks
            // or drags that photo; only empty space starts a rectangle.
            let background = ui.interact(
                egui::Rect::from_min_size(origin + viewport.min.to_vec2(), viewport.size()),
                egui::Id::unique("organize-board-marquee"),
                if selecting {
                    Sense::drag()
                } else {
                    Sense::hover()
                },
            );
            let board_pos = |pos: egui::Pos2| pos - origin.to_vec2();
            if background.drag_started()
                && let Some(start) = ui.input(|i| i.pointer.press_origin())
            {
                let keep =
                    ui.input(|i| i.modifiers.shift || i.modifiers.command || i.modifiers.ctrl);
                let base = if keep {
                    self.selection.ordered(&self.media, &self.filtered)
                } else {
                    Vec::new()
                };
                self.board.marquee = Some((board_pos(start), base));
            }
            if let Some((start, base)) = &self.board.marquee
                && let Some(pointer) = ui.input(|i| i.pointer.interact_pos())
            {
                let area = egui::Rect::from_two_pos(*start, board_pos(pointer));
                // Every tile the rectangle touches, drawn or not.
                let mut hit = Vec::new();
                for ((row, top), height) in rows.iter().zip(tops).zip(heights) {
                    let Row::Tiles(_, tiles) = row else {
                        continue;
                    };
                    if *top > area.max.y || top + height < area.min.y {
                        continue;
                    }
                    for (position, (left, w)) in tiles.range.clone().zip(&tiles.tiles) {
                        if *left <= area.max.x && left + w >= area.min.x {
                            hit.push(self.media[self.filtered[position]].id);
                        }
                    }
                }
                let mut ids = base.clone();
                let kept: HashSet<MediaId> = base.iter().copied().collect();
                ids.extend(hit.into_iter().filter(|id| !kept.contains(id)));
                marquee = Some((area.translate(origin.to_vec2()), ids));
                // Near or past the top or bottom edge, the board scrolls.
                let edge = 24.0;
                let shown = background.rect;
                let speed = if pointer.y < shown.top() + edge {
                    (shown.top() + edge - pointer.y).min(80.0) * 0.5
                } else if pointer.y > shown.bottom() - edge {
                    -(pointer.y - shown.bottom() + edge).min(80.0) * 0.5
                } else {
                    0.0
                };
                if speed != 0.0 {
                    ui.scroll_with_delta(egui::vec2(0.0, speed));
                    ui.ctx().request_repaint();
                }
            }
            // The folder you are looking at: the active photo's while its
            // tile is on screen, and the topmost folder shown.
            let section = |row: &Row| match row {
                Row::Header(index) | Row::Tiles(index, _) => *index,
            };
            let on_screen = |i: usize| {
                tops[i] + heights[i] > viewport.min.y + 8.0 && tops[i] < viewport.max.y - 8.0
            };
            let looking = (
                active_position
                    .and_then(|position| (0..rows.len()).find(|i| holds(&rows[*i], position)))
                    .filter(|i| on_screen(*i))
                    .map(|i| section(&rows[i])),
                (0..rows.len())
                    .find(|i| on_screen(*i))
                    .map(|i| section(&rows[i])),
            );
            let first = bottoms.partition_point(|bottom| bottom + spacing < viewport.min.y);
            for ((row, top), height) in rows.iter().zip(tops).zip(heights).skip(first) {
                if *top > viewport.max.y {
                    break;
                }
                match row {
                    Row::Header(index) => {
                        let faces = faces_mode.then(|| {
                            self.board.sections[*index]
                                .path
                                .clone()
                                .map(|path| self.folder_faces(&path, ui.ctx().pixels_per_point()))
                                .unwrap_or_default()
                        });
                        let rect = self.board.reflow.place(
                            Slot::Header(*index),
                            egui::Rect::from_min_size(
                                egui::pos2(0.0, *top),
                                egui::vec2(width, HEADER),
                            ),
                        );
                        let rect = rect.translate(origin.to_vec2());
                        let section = &self.board.sections[*index];
                        let response = ui.interact(
                            rect,
                            egui::Id::unique(("organize-section", &section.path)),
                            Sense::click(),
                        );
                        let count = section.range.len();
                        let photos = count - section.videos;
                        let counts = match (photos, section.videos) {
                            _ if section.path.is_none() && pending.is_none() => {
                                self.unplaced_phrase(photos, section.videos)
                            }
                            (p, 0) => format!("{p} {}", if p == 1 { "photo" } else { "photos" }),
                            (0, v) => format!("{v} {}", if v == 1 { "video" } else { "videos" }),
                            (p, v) => format!(
                                "{p} {} · {v} {}",
                                if p == 1 { "photo" } else { "photos" },
                                if v == 1 { "video" } else { "videos" }
                            ),
                        };
                        section_header(
                            ui,
                            rect,
                            section.path.as_deref(),
                            &root,
                            &counts,
                            response.hovered(),
                            pending,
                            faces.as_deref(),
                        );
                        // Photos dropped on a folder move there; dropped on
                        // "Not moving", they stay where they are.
                        if editable && (section.path.is_some() || pending.is_none()) {
                            if response
                                .dnd_hover_payload::<grouping::PhotoDrag>()
                                .is_some()
                            {
                                ui.painter().rect_stroke(
                                    rect.shrink2(egui::vec2(0.0, 4.0)),
                                    R_CONTROL,
                                    Stroke::new(1.5, colors().accent),
                                    StrokeKind::Inside,
                                );
                            }
                            if let Some(payload) =
                                response.dnd_release_payload::<grouping::PhotoDrag>()
                            {
                                match &section.path {
                                    Some(path) => drop = Some((payload.0.clone(), path.clone())),
                                    None => keep = Some(payload.0.clone()),
                                }
                            }
                        }
                        let name = match section.path.as_deref() {
                            None if pending.is_some() => "Photos not grouped yet".to_owned(),
                            None => format!("Not moving · {counts}"),
                            Some("") => format!("Folder {root}"),
                            Some(path) => format!("Folder {path}"),
                        };
                        response.widget_info(|| {
                            egui::WidgetInfo::labeled(egui::Role::Button, true, &name)
                        });
                        let tip = "Click to select its photos";
                        // A person's folder shows their faces larger on hover.
                        let path = self.board.sections[*index].path.clone();
                        let card = match &path {
                            Some(path)
                                if response.hovered()
                                    && faces.as_ref().is_some_and(|f| !f.is_empty()) =>
                            {
                                self.folder_card(path, ui.ctx().pixels_per_point())
                            }
                            _ => Vec::new(),
                        };
                        // Any other folder previews what is inside it.
                        let preview = path
                            .filter(|_| card.is_empty() && response.hovered())
                            .map(|path| self.folder_preview(&path, resting(ui)));
                        let response = match (&preview, card.is_empty()) {
                            (_, false) => response.on_hover_ui(|ui| {
                                let width = people::face_card(ui, &card);
                                ui.set_max_width(width);
                                ui.label(RichText::new(tip).small().color(colors().muted));
                            }),
                            (Some(preview), true) => response.on_hover_ui(|ui| {
                                preview_card(ui, preview);
                                ui.label(RichText::new(tip).small().color(colors().muted));
                            }),
                            (None, true) => response.on_hover_text(tip),
                        };
                        if response.clicked() {
                            select_section = Some((*index, ui.input(|i| i.modifiers)));
                        }
                    }
                    Row::Tiles(_, tiles) => {
                        for (position, &(left, w)) in tiles.range.clone().zip(&tiles.tiles) {
                            let target = egui::Rect::from_min_size(
                                egui::pos2(left, *top),
                                egui::vec2(w, *height),
                            );
                            self.board_tile(ui, origin, None, position, target, dim);
                        }
                    }
                }
            }
            // A tile leaving the view on its way keeps gliding, drawn while
            // any of it is still in view, rather than vanishing: the rows
            // just outside the view are placed, and so is every tile drawn
            // in the last frame that has not been yet, wherever it is going.
            let last = tops.partition_point(|top| *top <= viewport.max.y);
            for margin in [first.checked_sub(1), Some(last)].into_iter().flatten() {
                match rows.get(margin) {
                    Some(Row::Header(index)) => {
                        self.board.reflow.place(
                            Slot::Header(*index),
                            egui::Rect::from_min_size(
                                egui::pos2(0.0, tops[margin]),
                                egui::vec2(width, HEADER),
                            ),
                        );
                    }
                    Some(Row::Tiles(_, tiles)) => {
                        for (position, &(left, w)) in tiles.range.clone().zip(&tiles.tiles) {
                            let target = egui::Rect::from_min_size(
                                egui::pos2(left, tops[margin]),
                                egui::vec2(w, heights[margin]),
                            );
                            self.board_tile(ui, origin, Some(viewport), position, target, dim);
                        }
                    }
                    None => {}
                }
            }
            for slot in self.board.reflow.unplaced() {
                let Slot::Photo(id) = slot else {
                    continue;
                };
                let Some(position) = self
                    .index
                    .get(&id)
                    .and_then(|index| laid.places.get(*index))
                    .map(|place| *place as usize)
                else {
                    continue;
                };
                if let Some(target) = laid.tile_rect(position, &self.board.sections) {
                    self.board_tile(ui, origin, Some(viewport), position, target, dim);
                }
            }
            if self.board.reflow.end() {
                ui.ctx().request_repaint();
            }
            if let Some((area, _)) = &marquee {
                let painter = ui.painter();
                painter.rect_filled(*area, 2.0, colors().accent.gamma_multiply(0.12));
                painter.rect_stroke(
                    *area,
                    2.0,
                    Stroke::new(1.0, colors().accent),
                    StrokeKind::Inside,
                );
            }
            looking
        });
        self.library_offset = output.state.clamped_offset().y;
        let looking = output.inner;
        // The photo at the top of the view once this frame's scrolling is
        // done, and how far below the top of the view its row starts.
        let offset = output.state.clamped_offset().y;
        let top_photo = rows
            .iter()
            .zip(tops)
            .skip(bottoms.partition_point(|bottom| *bottom <= offset))
            .find_map(|(row, top)| match row {
                Row::Tiles(_, tiles) => Some((
                    self.media[self.filtered[tiles.range.start]].id,
                    top - offset,
                )),
                Row::Header(_) => None,
            });
        ui.data_mut(|d| d.insert_temp(anchor_key, top_photo));
        if let Some((_, ids)) = marquee {
            self.selection.replace(ids.iter().copied());
            self.comparison.clear();
            self.comparison_focus = None;
            if !ui.input(|i| i.pointer.any_down()) {
                self.board.marquee = None;
                // The preview follows: the active photo stays when selected.
                if let Some(&first) = ids.first()
                    && !self.active.is_some_and(|a| ids.contains(&a))
                {
                    self.set_active(first);
                }
            }
        } else if !ui.input(|i| i.pointer.any_down()) {
            self.board.marquee = None;
        }
        // The board ending up anywhere but where the glide asked means you
        // scrolled it, which stops the glide; it stops on arriving too.
        if let Some((asked, target)) = glide {
            if (output.state.unclamped_offset().y - asked).abs() > 0.5 {
                self.board.glide = None;
                self.board.hold = None;
            } else if asked == target {
                self.board.glide = None;
            }
        }
        let (active, top) = looking;
        let path = |index: usize| self.board.sections[index].path.clone();
        self.board_look_at(
            active.map(path),
            top.map(path),
            output.state.clamped_offset().y,
        );
        // The sidebar was drawn first, so it reveals the folder in the next
        // frame. Folded away with its popover closed, it reveals the folder
        // when it is next shown: asking for frames until then never ends.
        if self.board.reveal_current && (self.board.layout.sidebar || self.board.folders_open) {
            ui.ctx().request_repaint();
        }
        if let Some((index, modifiers)) = select_section
            && self.library_selection_mode()
        {
            self.board_select_section(index, modifiers);
        }
        if let Some((ids, target)) = drop {
            self.board_move(&ids, &target);
        }
        if let Some(ids) = keep {
            self.board_keep_in_place(&ids);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Everything the rows place, to compare two layouts.
    type Laid = (
        Vec<(usize, Option<photo_rows::PhotoRow>)>,
        Vec<f32>,
        Vec<f32>,
        Vec<f32>,
        f32,
    );
    fn laid(rows: &BoardRows) -> Laid {
        let placed = rows
            .rows
            .iter()
            .map(|row| match row {
                Row::Header(section) => (*section, None),
                Row::Tiles(section, tiles) => (*section, Some(tiles.clone())),
            })
            .collect();
        (
            placed,
            rows.tops.clone(),
            rows.heights.clone(),
            rows.bottoms.clone(),
            rows.total,
        )
    }

    #[test]
    fn a_photos_new_shape_lays_out_the_rows_around_it_again() {
        let (_temp, mut app) = super::super::compact_cull_tests::fixture_with(40);
        app.step = Step::Organize;
        app.review = false;
        app.output = app.root.as_ref().unwrap().display().to_string();
        // One photo's size is not known yet: it is laid out as 4:3.
        let unread = app.media[20].id;
        let read = app.metadata.remove(&unread).unwrap();
        app.filter_dirty = true;
        app.refilter();
        // Narrow enough for several rows in each folder.
        let key = |app: &PhotoSortApp| BoardRowsKey {
            arranged: app.board.arranged,
            focus: Vec::new(),
            width: 520.0,
            target: 120.0,
            gap: 8.0,
            spacing: 8.0,
        };
        let decoded = |app: &mut PhotoSortApp, id, width, height| {
            let metadata = Metadata {
                width,
                height,
                ..app.metadata.get(&id).unwrap_or(&read).clone()
            };
            let _ = app.handle_event(
                &egui::Context::default(),
                Event::Asset {
                    id,
                    preview: false,
                    pixels: Arc::new(egui::ColorImage::filled([1, 1], Color32::BLACK)),
                    decoder_warning: None,
                    metadata,
                    stats: Default::default(),
                },
            );
        };
        let first = app.board_rows(key(&app));
        let before = laid(&first);
        // The same shape again keeps the rows; so does a shape read ahead
        // as the 4:3 the rows assumed, its decode a few pixels larger (as a
        // RAW's is), and a Trash mark.
        let id = app.media[0].id;
        let (width, height) = (app.metadata[&id].width, app.metadata[&id].height);
        decoded(&mut app, id, width, height);
        let _ = app.handle_event(
            &egui::Context::default(),
            Event::Shapes(vec![(unread, (4000, 3000, 1))]),
        );
        assert!(app.board.reshaped.ids.contains(&unread));
        decoded(&mut app, unread, 4016, 3016);
        assert!(app.shapes.is_empty());
        app.reject(id);
        assert!(!app.filter_dirty && !app.board.reshaped.ids.is_empty());
        let same = app.board_rows(key(&app));
        assert!(Arc::ptr_eq(&first, &same) && before == laid(&same));
        drop((first, same));
        // A decode that finds a photo is wide or tall, and a quarter turn,
        // lay out the rows around that photo alone: the rows a layout of
        // the whole board gives, without arranging the board again.
        let arranged = app.board.arranged;
        let ids: Vec<MediaId> = app.media.iter().map(|m| m.id).collect();
        let mut reshaped = 0;
        for n in 0..ids.len() {
            // Its neighbour and a photo further on change in the same frame.
            for (id, shape) in [
                (ids[n], n),
                (ids[(n + 1) % 40], n + 1),
                (ids[(n + 17) % 40], n + 2),
            ] {
                match shape % 3 {
                    0 => decoded(&mut app, id, 3000, 1000),
                    1 => decoded(&mut app, id, 1000, 2000),
                    _ => {
                        decoded(&mut app, id, 1600, 900);
                        app.stage_manual([id], crate::core::decisions::Change::Rotate(1));
                    }
                }
            }
            let was = app.board.rows.as_ref().map(Arc::as_ptr);
            let patched = laid(&app.board_rows(key(&app)));
            reshaped += usize::from(app.board.rows.as_ref().map(Arc::as_ptr) == was);
            app.board.rows = None;
            assert_eq!(patched, laid(&app.board_rows(key(&app))), "photo {n}");
            assert_ne!(patched, before);
        }
        assert_eq!((reshaped, app.board.arranged), (40, arranged));
        app.runtime.shutdown();
    }
}
