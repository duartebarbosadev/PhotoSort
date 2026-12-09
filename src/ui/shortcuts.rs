//! Application shortcuts share the existing navigation and departure actions.
use super::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ApplicationKey {
    Open,
    Find,
    About,
    Settings,
    Analyze,
}
fn application_key(key: egui::Key, modifiers: egui::Modifiers) -> Option<ApplicationKey> {
    if modifiers.alt || modifiers.shift {
        return None;
    }
    let command = modifiers.command || modifiers.ctrl;
    match key {
        egui::Key::O if command => Some(ApplicationKey::Open),
        egui::Key::F if command => Some(ApplicationKey::Find),
        egui::Key::S if command => Some(ApplicationKey::Analyze),
        egui::Key::F12 if !command => Some(ApplicationKey::About),
        egui::Key::F10 if !command => Some(ApplicationKey::Settings),
        egui::Key::Comma if command => Some(ApplicationKey::Settings),
        _ => None,
    }
}
impl PhotoSortApp {
    /// Global controls work while search is focused. Dialog/popup/busy ownership
    /// is checked by the caller before collecting anything from the event queue.
    pub(super) fn application_shortcuts(&mut self, ctx: &egui::Context) -> bool {
        let mut requested = None;
        ctx.input_mut(|input| {
            input.events.retain(|event| {
                if let egui::Event::Key {
                    key,
                    modifiers,
                    pressed,
                    repeat,
                    ..
                } = event
                    && let Some(action) = application_key(*key, *modifiers)
                {
                    if *pressed && !*repeat && requested.is_none() {
                        requested = Some(action);
                    }
                    return false;
                }
                true
            })
        });
        let Some(action) = requested else {
            return false;
        };
        match action {
            ApplicationKey::Open => self.select_folder(ctx),
            ApplicationKey::Find => {
                if self.root.is_some() && self.step != Step::PickBest {
                    let search = egui::Id::unique("library_search");
                    let mut state =
                        egui::text_edit::TextEditState::load(ctx, search).unwrap_or_default();
                    state
                        .cursor
                        .set_char_range(Some(egui::text::CCursorRange::two(
                            egui::text::CCursor::new(0),
                            egui::text::CCursor::new(self.query.chars().count()),
                        )));
                    state.store(ctx, search);
                    ctx.memory_mut(|memory| memory.request_focus(search));
                }
            }
            ApplicationKey::About => self.about = true,
            ApplicationKey::Settings => self.open_settings(preferences::Section::General),
            ApplicationKey::Analyze => self.request_analysis(),
        }
        true
    }
    /// Leaves the Viewer for the grid.
    pub(super) fn show_grid(&mut self) {
        self.review = false;
        self.library_reveal = true;
        self.pending_bookmark = None;
    }
    pub(super) fn view_shortcut(&mut self, key: egui::Key, modifiers: egui::Modifiers) -> bool {
        if modifiers.command || modifiers.ctrl || modifiers.shift {
            return false;
        }
        if self.step == Step::Organize && modifiers.alt {
            // Retain the workflow's established keys, independently of the
            // additional Date/Camera choices and their dropdown order.
            let mode = match key {
                egui::Key::Num1 => GroupMode::Current,
                egui::Key::Num2 => GroupMode::Mixed,
                egui::Key::Num3 => GroupMode::Visual,
                egui::Key::Num4 => GroupMode::Faces,
                egui::Key::Num5 => GroupMode::Location,
                _ => return false,
            };
            if self.root.is_some() {
                self.set_group_mode(mode);
            }
            return true;
        }
        if self.step != Step::Cull {
            return false;
        }
        if modifiers.alt {
            return false;
        }
        if key != egui::Key::F {
            return false;
        }
        self.set_navigator(!self.navigator.enabled);
        true
    }

    /// Keys that reach the photo canvas once dialogs, popups and text fields have
    /// declined them. Each stage returns whether it consumed the key.
    pub(super) fn keyboard(&mut self, ctx: &egui::Context) {
        if egui::Popup::is_any_open(ctx) || self.navigator_popup_open(ctx) || self.modal_active() {
            return;
        }
        // An inline name field in Organize keeps its keys: egui lets go of
        // its focus on Escape before this runs, and the field then cancels.
        let naming = self.step == Step::Organize && self.board.typing;
        if self.application_shortcuts(ctx) || ctx.egui_wants_keyboard_input() || naming {
            return;
        }
        // A focused text field keeps Cmd/Ctrl+C for its text (returned above).
        self.copy_shortcut(ctx);
        self.video_keyboard(ctx);
        let guided = matches!(
            self.step,
            Step::Rotation | Step::EasyDelete | Step::PickBest
        );
        for (pressed, modifiers, repeat) in pressed_keys(ctx, guided) {
            if self.modal_active() {
                break;
            }
            // The Review step has no photo to act on: only the step keys,
            // and clearing every Trash mark, which lists the rest again.
            if self.step == Step::Review {
                if selection::clear_trash_shortcut(pressed, modifiers) {
                    self.clear_all_trash_marks();
                    self.review_stale = true;
                } else {
                    self.workflow_shortcut(pressed, modifiers);
                }
                continue;
            }
            let step = self.step;
            if self.workflow_shortcut(pressed, modifiers) {
                // Later keys of the frame were meant for the step just left.
                if self.step != step {
                    break;
                }
                continue;
            }
            if self.organize_shortcut(pressed, modifiers)
                || self.view_shortcut(pressed, modifiers)
                || self.swipe_key(pressed, modifiers)
            {
                continue;
            }
            if selection::clear_trash_shortcut(pressed, modifiers) {
                self.clear_all_trash_marks();
                continue;
            }
            let command = modifiers.command || modifiers.ctrl;
            if command && !modifiers.alt && !modifiers.shift && pressed == egui::Key::Z {
                self.undo_card();
                continue;
            }
            if command && (modifiers.alt || !command_chord_allowed(pressed))
                || modifiers.alt && pressed != egui::Key::R
            {
                continue;
            }
            self.pending_bookmark = None;
            if self.cull_selection_key(pressed, modifiers) {
                continue;
            }
            if command && pressed == egui::Key::A {
                continue; // Select All belongs to the Cull browser or a text field.
            }
            if !command && !modifiers.alt && self.guided_step_key(pressed, modifiers, repeat) {
                continue;
            }
            self.arrow_key(pressed, modifiers);
            self.photo_key(pressed, modifiers);
            self.numeric_key(pressed, modifiers);
        }
    }

    fn guided_step_key(
        &mut self,
        pressed: egui::Key,
        modifiers: egui::Modifiers,
        repeat: bool,
    ) -> bool {
        match self.step {
            Step::PickBest => self.pick_key(pressed, modifiers, repeat),
            Step::EasyDelete => self.delete_key(pressed, modifiers, repeat),
            Step::Rotation => self.rotation_key(pressed, modifiers, repeat),
            _ => false,
        }
    }

    /// U, and for now Ctrl/Cmd+Z: the selected card's Undo, in the steps
    /// that show cards. Help names U alone, so Ctrl/Cmd+Z stays free for a
    /// fuller undo later.
    fn undo_card(&mut self) {
        match self.step {
            Step::EasyDelete => self.undo_delete_card(),
            Step::PickBest => self.undo_pick_card(),
            Step::Rotation => self.undo_rotation(),
            _ => {}
        }
    }

    /// D in the steps that show cards: the selected card's photo goes to
    /// Trash, or back, as D does in Cull; Delete and Backspace (`toggle`
    /// false) only mark it, and wait while busy, as in Cull. A card of
    /// several photos has no one photo selected (a click on one switches
    /// it), so these keys there say how to choose one instead of guessing.
    fn trash_card_photo(&mut self, toggle: bool) {
        if !toggle && self.busy {
            return;
        }
        // In focus they act on the photo shown, alone.
        if self.focus_active() {
            if let Some(id) = self
                .comparison_ids()
                .get(self.focused_slot as usize)
                .copied()
                && (toggle || !self.decision(id).rejected)
            {
                self.reject(id);
            }
            return;
        }
        let photos: Vec<MediaId> = match self.step {
            Step::EasyDelete => self
                .delete_current
                .and_then(|id| self.delete_review.entry(id))
                .map(|entry| entry.candidates())
                .unwrap_or_default(),
            Step::PickBest => self.pick_panel_ids(),
            Step::Rotation => self.active.into_iter().collect(),
            _ => return,
        };
        match photos.as_slice() {
            [] => {}
            [id] if toggle || !self.decision(*id).rejected => self.reject(*id),
            [_] => {}
            _ => self.set_status(
                "This card has several photos: click one or press its number to send it to Trash, or open the card, press F, then D for the one shown"
                    .into(),
            ),
        }
    }

    /// Shift+U: Undo all, in the steps that show cards: what the step's
    /// Accept all suggestions changed goes back, and only that.
    fn undo_all_cards(&mut self) {
        if matches!(
            self.step,
            Step::EasyDelete | Step::PickBest | Step::Rotation
        ) {
            self.undo_accepted(self.step);
        }
    }

    // In the three steps that show cards, D marks the selected card's photo,
    // A accepts its suggestion, Shift+A accepts them all, U (and Ctrl/Cmd+Z,
    // in `keyboard`) undoes the card, Shift+U undoes what Accept all did, and Enter only moves on, as the arrows
    // do: accepting is always a key of its own.
    fn pick_key(&mut self, pressed: egui::Key, modifiers: egui::Modifiers, repeat: bool) -> bool {
        // Keys that change a photo act on the group shown beside the grid,
        // once per press: a held key's repeats would switch it back and forth.
        let shown = self.pick_panel && self.pick_current.is_some();
        let digit = [
            egui::Key::Num1,
            egui::Key::Num2,
            egui::Key::Num3,
            egui::Key::Num4,
            egui::Key::Num5,
            egui::Key::Num6,
            egui::Key::Num7,
            egui::Key::Num8,
            egui::Key::Num9,
        ]
        .iter()
        .position(|k| *k == pressed);
        match pressed {
            _ if digit.is_some() => {
                if shown
                    && !repeat
                    && let Some(slot) = digit
                {
                    self.press_pick_slot(slot);
                }
            }
            // In focus the arrows flip between the group's photos.
            egui::Key::ArrowLeft | egui::Key::ArrowUp if self.focus_active() => self.flip_focus(-1),
            egui::Key::ArrowRight | egui::Key::ArrowDown if self.focus_active() => {
                self.flip_focus(1)
            }
            egui::Key::ArrowLeft | egui::Key::ArrowUp => self.navigate_pick(-1),
            egui::Key::ArrowRight | egui::Key::ArrowDown => self.navigate_pick(1),
            egui::Key::F if repeat => {}
            egui::Key::F => self.toggle_panel_focus(),
            egui::Key::Escape if self.focus_active() => self.panel_focus = false,
            egui::Key::U if modifiers.shift && repeat => {}
            egui::Key::U if modifiers.shift => self.undo_all_cards(),
            egui::Key::U => self.undo_card(),
            egui::Key::D if repeat => {}
            egui::Key::D => self.trash_card_photo(true),
            egui::Key::Delete | egui::Key::Backspace => self.trash_card_photo(false),
            egui::Key::A if modifiers.shift => self.accept_pick_defaults(),
            egui::Key::A => self.accept_pick_card(),
            // Nothing turns here: a group shows several photos, none chosen.
            egui::Key::R => {}
            egui::Key::Enter if modifiers.shift => self.review_changes(),
            egui::Key::Enter => self.navigate_pick(1),
            egui::Key::Escape if self.pick_panel => self.pick_panel = false,
            _ => return false,
        }
        true
    }

    fn delete_key(&mut self, pressed: egui::Key, modifiers: egui::Modifiers, repeat: bool) -> bool {
        // Keys that change a card act on the one shown beside the grid, once
        // per press: a held key's repeats would switch a photo back and forth.
        let decides = self.delete_panel && !repeat;
        // A digit is a photo's place on the card, as its switch's tooltip
        // says: an Eyes closed card can show more than two.
        let photo = digit(pressed).filter(|d| *d > 0);
        match pressed {
            _ if photo.is_some() => {
                if decides && let Some(photo) = photo {
                    self.press_delete_candidate(photo - 1);
                }
            }
            egui::Key::U if modifiers.shift && repeat => {}
            egui::Key::U if modifiers.shift => self.undo_all_cards(),
            egui::Key::U => self.undo_card(),
            egui::Key::D if repeat => {}
            egui::Key::D => self.trash_card_photo(true),
            egui::Key::Delete | egui::Key::Backspace => self.trash_card_photo(false),
            egui::Key::A if modifiers.shift => self.accept_delete_defaults(),
            egui::Key::A => self.accept_delete_card(),
            // Nothing turns here: a card shows its photos, none chosen.
            egui::Key::R => {}
            egui::Key::Enter if modifiers.shift => self.review_changes(),
            egui::Key::Enter => self.next_delete_card(),
            // In focus the arrows flip between the card's photos; otherwise
            // they move between cards (`arrow_key`).
            egui::Key::ArrowLeft | egui::Key::ArrowUp if self.focus_active() => self.flip_focus(-1),
            egui::Key::ArrowRight | egui::Key::ArrowDown if self.focus_active() => {
                self.flip_focus(1)
            }
            egui::Key::F if repeat => {}
            egui::Key::F => self.toggle_panel_focus(),
            egui::Key::Escape if self.focus_active() => self.panel_focus = false,
            egui::Key::Escape if self.delete_panel => self.delete_panel = false,
            _ => return false,
        }
        true
    }

    fn rotation_key(
        &mut self,
        pressed: egui::Key,
        modifiers: egui::Modifiers,
        repeat: bool,
    ) -> bool {
        // Keys that turn a photo act on the selected one, outlined in the
        // grid with the panel hidden too, as A, U and D do. R and Shift+R
        // turn it right and left as in Cull; Q and E still do too.
        let shown = self.rotation_panel;
        match pressed {
            egui::Key::Q | egui::Key::E | egui::Key::R if self.active.is_some() => {
                let left = pressed == egui::Key::Q || pressed == egui::Key::R && modifiers.shift;
                if let Some(id) = self.active {
                    self.rotate_card(id, if left { 3 } else { 1 });
                }
            }
            egui::Key::Q | egui::Key::E | egui::Key::R => {}
            egui::Key::U if modifiers.shift && repeat => {}
            egui::Key::U if modifiers.shift => self.undo_all_cards(),
            egui::Key::U => self.undo_card(),
            egui::Key::D if repeat => {}
            egui::Key::D => self.trash_card_photo(true),
            egui::Key::Delete | egui::Key::Backspace => self.trash_card_photo(false),
            egui::Key::A if modifiers.shift => self.accept_rotation_suggestions(),
            egui::Key::A => self.accept_rotation_card(),
            egui::Key::Enter if modifiers.shift => self.review_changes(),
            egui::Key::Enter => self.next_rotation_card(),
            egui::Key::Escape if shown => self.rotation_panel = false,
            _ => return false,
        }
        true
    }

    fn arrow_key(&mut self, pressed: egui::Key, modifiers: egui::Modifiers) {
        let command = modifiers.command || modifiers.ctrl;
        let (direction, horizontal) = match pressed {
            egui::Key::ArrowRight => (1, true),
            egui::Key::ArrowDown => (1, false),
            egui::Key::ArrowLeft => (-1, true),
            egui::Key::ArrowUp => (-1, false),
            _ => return,
        };
        self.navigate_axis(direction, modifiers.shift, command, horizontal);
        // Easy Delete and Fix Rotation show the selected card beside their grid.
        if self.step == Step::EasyDelete {
            self.delete_panel = self.delete_current.is_some();
        }
        if self.step == Step::Rotation {
            self.rotation_panel = self.active.is_some();
        }
    }

    /// An Easy Delete or Pick Best card of several photos shows none of them
    /// as the active one (in Easy Delete it is the one suggested for Trash),
    /// so a rating or a turn there would change a photo the user never
    /// chose. Each photo of the card has its own Keep/Trash switch instead.
    pub(super) fn unmarked_active(&self) -> bool {
        matches!(self.step, Step::EasyDelete | Step::PickBest) && self.comparison_ids().len() > 1
    }

    /// Single-photo actions shared by every workflow that shows a canvas.
    fn photo_key(&mut self, pressed: egui::Key, modifiers: egui::Modifiers) {
        // Easy Delete, Pick Best and Fix Rotation mark with their own keys.
        let marks = !matches!(
            self.step,
            Step::EasyDelete | Step::PickBest | Step::Rotation
        );
        match pressed {
            egui::Key::D if marks => {
                if let Some(id) = self.active {
                    self.reject(id);
                }
            }
            // From a guided step only Alt+R gets here: R and Shift+R are its own.
            egui::Key::R if !self.unmarked_active() => {
                if let Some(id) = self.active {
                    let turns = if modifiers.alt {
                        2
                    } else if modifiers.shift {
                        3
                    } else {
                        1
                    };
                    self.rotate(id, turns);
                }
            }
            egui::Key::I => self.inspector ^= true,
            egui::Key::F1 => self.toggle_single_view(),
            egui::Key::F2 => self.compare_similar(),
            egui::Key::F3 => self.toggle_sync(),
            egui::Key::A => self.actual_size(),
            egui::Key::Plus | egui::Key::Equals => self.zoom_view(1.25),
            egui::Key::Minus => self.zoom_view(0.8),
            egui::Key::Escape => {
                self.comparison.clear();
                self.fit_view();
            }
            egui::Key::Enter if modifiers.shift => self.review_changes(),
            // Marks the photo, with its RAW, JPEG and XMP companions as D
            // does; the Review step applies it with the other changes.
            egui::Key::Delete | egui::Key::Backspace if marks && !self.busy => {
                if let Some(id) = self.active {
                    self.stage_manual([id], crate::core::decisions::Change::Trash(true));
                }
            }
            _ => {}
        }
    }

    /// Digits focus a comparison slot; with Ctrl/Cmd they set the star rating.
    pub(super) fn numeric_key(&mut self, pressed: egui::Key, modifiers: egui::Modifiers) {
        let command = modifiers.command || modifiers.ctrl;
        let Some(digit) = digit(pressed) else { return };
        if command {
            if !self.unmarked_active()
                && let Some(id) = self.active
            {
                self.rating(id, digit.min(5) as u8);
            }
            return;
        }
        let ids = self.comparison_ids();
        if digit == 0 {
            self.fit_view();
        } else if ids.len() > 1 {
            if let Some(&id) = ids.get(digit - 1) {
                self.active = Some(id);
                self.focused_slot = (digit - 1) as u64;
                // Like a click: D now marks only this compared photo.
                self.comparison_focus = Some(id);
            }
        } else if self.step == Step::Cull
            && let Some(group) = self
                .active
                .and_then(|id| self.cull_groups.get(&id).copied())
            && let Some(&id) = self.group_members(group).get(digit - 1)
        {
            // Single view: digits pick the nth photo of the active photo's group.
            self.set_active(id);
        }
    }
}

/// With Ctrl/Cmd held, only select-all, zoom, arrows and digits reach the canvas.
fn command_chord_allowed(key: egui::Key) -> bool {
    matches!(
        key,
        egui::Key::A
            | egui::Key::Plus
            | egui::Key::Equals
            | egui::Key::Minus
            | egui::Key::ArrowLeft
            | egui::Key::ArrowRight
            | egui::Key::ArrowUp
            | egui::Key::ArrowDown
    ) || matches!(digit(key), Some(0..=5))
}

pub(super) fn digit(key: egui::Key) -> Option<usize> {
    Some(match key {
        egui::Key::Num0 => 0,
        egui::Key::Num1 => 1,
        egui::Key::Num2 => 2,
        egui::Key::Num3 => 3,
        egui::Key::Num4 => 4,
        egui::Key::Num5 => 5,
        egui::Key::Num6 => 6,
        egui::Key::Num7 => 7,
        egui::Key::Num8 => 8,
        egui::Key::Num9 => 9,
        _ => return None,
    })
}

#[cfg(test)]
#[path = "shortcuts/tests.rs"]
mod tests;
