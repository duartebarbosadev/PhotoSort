//! The review card shared by the guided steps' grids (Easy Delete, Fix
//! Rotation and Pick Best): the photos of one suggestion or group, what
//! PhotoSort suggests for each, and a few icon actions in its header. The
//! steps describe cards; this module draws them and reports what was
//! clicked, so every grid looks and behaves alike.
use super::library::{photo_tint, reveal, shimmer};
use super::*;

/// One photo on a card.
pub(super) struct CardPhoto {
    pub id: MediaId,
    /// Quarter turns to show it with.
    pub turns: u8,
    /// The pill over its top-right corner.
    pub badge: Badge,
    /// Marks PhotoSort's suggested keeper beside the pill.
    pub suggested: bool,
    /// Shown under the photo when the grid has captions.
    pub caption: String,
    /// Its accessible name and tooltip.
    pub name: String,
    /// Deciding facts in one line under it, when the layout has room.
    pub facts: Vec<Fact>,
    /// Edged in red: it goes to Trash.
    pub trash: bool,
    /// Marked for Trash in another step: drawn darker.
    pub dimmed: bool,
    /// Makes the pill a Keep/Trash switch, with this tooltip.
    pub toggle: Option<String>,
    /// Why it is the suggested keeper, over its Suggested mark.
    pub suggested_hover: Option<String>,
    /// A zoomed detail over its lower-left corner.
    pub inset: Option<Inset>,
}

/// Zoomed parts of a card photo drawn over it, such as the eyes of each
/// person in a closed-eyes shot, with a quiet label under them.
pub(super) struct Inset {
    /// Each detail, cut sharp from the original (`None` while it decodes),
    /// with its width over its height.
    pub strips: Vec<(Option<super::people::FaceImage>, f32)>,
    pub label: String,
    /// Shut eyes rather than open ones: picks the label's icon.
    pub closed: bool,
}

/// One fact under a card photo, such as "4.1 MB".
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Fact {
    pub text: String,
    /// Better than the other photo's value: highlighted.
    pub better: bool,
}

/// A pill over a photo: Keep or Trash, or none.
#[derive(Clone, Debug, PartialEq)]
pub(super) enum Badge {
    Keep(String),
    Trash(String),
    /// A quiet pill that marks a preview, such as a turn not taken yet.
    Note(String),
    /// A turn staged for Review, by quarter turns clockwise: green, as
    /// Keep is, since it is what Apply will do.
    Turn(u8),
    /// No pill: the photo speaks for itself.
    None,
}
impl Badge {
    pub fn keep(keep: bool) -> Self {
        if keep {
            Self::Keep("Keep".into())
        } else {
            Self::Trash("Trash".into())
        }
    }
}

/// An icon button at the right of a card's header.
pub(super) struct CardButton {
    /// Its icon.
    pub text: String,
    pub hover: String,
    pub enabled: bool,
}
impl CardButton {
    pub fn new(text: impl Into<String>, hover: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            hover: hover.into(),
            enabled: true,
        }
    }
    pub fn enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }
}

/// One choice for the whole card, at the right of its header in place of
/// the Undo link: which file of a RAW + JPEG pair to keep.
pub(super) struct CardChoice {
    pub options: Vec<Segment>,
    /// The same choices in fewer letters, for a narrow card. No card is
    /// narrower than these: see `choice_card_width`.
    pub short: Vec<Segment>,
    pub selected: Option<usize>,
    pub enabled: bool,
}

pub(super) struct ReviewCard {
    pub title: String,
    /// The title gives way to it: the photos' names are under them.
    pub choice: Option<CardChoice>,
    /// A quiet word at the right of the header, such as how many photos a
    /// Pick Best group has beyond those shown.
    pub state_text: Option<String>,
    pub photos: Vec<CardPhoto>,
    pub buttons: Vec<CardButton>,
    /// The title's tooltip: the full explanation behind a short tag.
    pub title_hover: Option<String>,
    /// Shown large beside the grid: a soft, neutral highlight that eases in.
    pub shown: bool,
    /// A link in the header back to the suggestion: its label (such as
    /// "Undo") and tooltip, if any.
    pub undo: Option<(String, String)>,
    /// The link's icon, when it is not the usual one: a check on a filled
    /// link, the arrow back otherwise. Fix Rotation's Use suggestion leads
    /// with the sparkle of its Suggested pill, so it never reads as Undo.
    pub undo_icon: Option<&'static str>,
    /// The link is the card's first decision ("Accept suggestion" on a card
    /// nobody has decided yet): drawn as a filled button, not a quiet link.
    pub filled: bool,
}

/// What a card was asked to do this frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum CardEvent {
    /// A click on the card, or on one of its photos.
    Select(usize),
    /// A double click on the card, or on one of its photos.
    Open(usize),
    /// One of its buttons, by index.
    Button(usize),
    /// A photo's Keep/Trash pill.
    Toggle(usize),
    /// The header's Undo link.
    Undo,
    /// An option of its choice, by index.
    Choose(usize),
}

/// The header action of an Easy Delete card or a Pick Best group, and of
/// its panel's button.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum GroupLink {
    /// Nobody has decided it yet: take its suggestion.
    Accept,
    /// Back to where the step started it.
    Undo,
}

impl GroupLink {
    /// What a group offers. An undecided one offers Accept when it has a
    /// suggestion to take. A decided one offers Undo: always, where the step
    /// starts with nothing marked, so an accepted group can be taken back;
    /// where suggestions apply on their own, once it differs from its
    /// suggestion.
    pub(super) fn of(
        enabled: bool,
        undecided: bool,
        acceptable: bool,
        auto: bool,
        changed: bool,
    ) -> Option<Self> {
        if !enabled {
            None
        } else if undecided {
            acceptable.then_some(Self::Accept)
        } else {
            (!auto || changed).then_some(Self::Undo)
        }
    }
}

/// What marking a photo for Trash is called on its buttons.
pub(super) const MOVE_TO_TRASH: &str = "Move to Trash";

/// What a click on a card's photo, or its number, does: switch it between
/// Keep and Trash. A photo on a card nobody has started counts as kept, so
/// the first press sends it to Trash. U starts the card over.
pub(super) fn keep_text(keep: bool, side: usize) -> String {
    let what = if keep { MOVE_TO_TRASH } else { "Keep this one" };
    // Only the first nine photos have a number key.
    if side < 9 {
        format!("{what} · {}", side + 1)
    } else {
        what.to_owned()
    }
}

/// A photo Accept all suggestions changed: its Trash mark and quarter turns
/// before and as Accept all left them, and whether each had been chosen by
/// hand before it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct AcceptedPhoto {
    id: MediaId,
    before: (bool, u8),
    after: (bool, u8),
    by_hand: (bool, bool),
    /// The Pick Best mode it was accepted in: each mode's Undo all takes
    /// back only its own. Similar in every other step.
    mode: super::pick_review::PickMode,
}

/// One photo Undo all puts back: the Trash mark and the turns Accept all
/// changed and nobody changed since, each on its own.
type Restore = (MediaId, Option<bool>, Option<u8>);

impl PhotoSortApp {
    /// Whether a card is under way: any of its photos chosen by hand, or
    /// marked for Trash, by its Accept, Accept all or a suggestion applied
    /// on its own. The first number pressed on an untouched card also marks
    /// its other photos Keep by hand. Its Undo (U) starts it over.
    pub(super) fn card_started(&self, photos: &[MediaId]) -> bool {
        photos
            .iter()
            .any(|id| self.by_hand.contains(id) || self.decision(*id).rejected)
    }
    /// A photo's Trash mark and quarter turns, what Accept all changes.
    fn accept_mark(&self, id: MediaId) -> (bool, u8) {
        let decision = self.decision(id);
        (decision.rejected, decision.turns % 4)
    }
    /// Whether a photo's Keep or Trash, and its turns, were chosen by hand.
    fn chosen_by_hand(&self, id: MediaId) -> (bool, bool) {
        (
            self.by_hand.contains(&id),
            self.rotation_review.by_hand().contains(&id),
        )
    }
    /// Before an Accept all: the marks of the photos it may change.
    pub(super) fn accept_marks(&self, ids: &[MediaId]) -> Vec<(MediaId, (bool, u8))> {
        ids.iter().map(|id| (*id, self.accept_mark(*id))).collect()
    }
    /// After the summary's Accept all: notes each photo it changed, for
    /// Undo all. A second Accept all adds to the first, so Undo all takes
    /// back both.
    pub(super) fn note_accepted(&mut self, step: Step, before: Vec<(MediaId, (bool, u8))>) {
        let mode = self.accept_mode(step);
        let changed: Vec<AcceptedPhoto> = before
            .into_iter()
            .map(|(id, before)| AcceptedPhoto {
                id,
                before,
                after: self.accept_mark(id),
                by_hand: self.chosen_by_hand(id),
                mode,
            })
            .filter(|photo| photo.before != photo.after)
            .collect();
        let noted = self.accepted.entry(step).or_default();
        for photo in changed {
            match noted
                .iter_mut()
                .find(|p| p.id == photo.id && p.mode == photo.mode)
            {
                Some(earlier) => earlier.after = photo.after,
                None => noted.push(photo),
            }
        }
        noted.retain(|p| p.before != p.after);
    }
    /// The Pick Best mode shown, whose Accept all and Undo all go together.
    fn accept_mode(&self, step: Step) -> super::pick_review::PickMode {
        if step == Step::PickBest {
            self.pick_modes.mode
        } else {
            Default::default()
        }
    }
    /// The photos the step shows now, in Easy Delete the selected tab's and
    /// in Pick Best the groups shown: Undo all reaches only them, as Accept
    /// all does. `None` for all.
    fn accept_scope(&self, step: Step) -> Option<HashSet<MediaId>> {
        match step {
            Step::EasyDelete => Some(
                self.delete_candidates(&self.delete_review_ids())
                    .into_iter()
                    .collect(),
            ),
            // Pick Best's mode and people filter shown.
            Step::PickBest => Some(
                self.pick_review
                    .clusters()
                    .iter()
                    .flat_map(|c| c.ordered.iter().copied())
                    .collect(),
            ),
            _ => None,
        }
    }
    /// What Undo all would put back, for the photos shown: the Trash mark
    /// and the turns Accept all changed, each only while it is still as
    /// Accept all left it and was not chosen by hand since: then it is the
    /// user's, even where it ended up as Accept all left it.
    fn accepted_left(&self, step: Step) -> Vec<Restore> {
        let Some(noted) = self.accepted.get(&step).filter(|n| !n.is_empty()) else {
            return Vec::new();
        };
        let scope = self.accept_scope(step);
        let mode = self.accept_mode(step);
        noted
            .iter()
            .filter(|p| p.mode == mode)
            .filter(|p| scope.as_ref().is_none_or(|shown| shown.contains(&p.id)))
            .filter_map(|p| {
                let now = self.accept_mark(p.id);
                let hand = self.chosen_by_hand(p.id);
                let trash =
                    (p.before.0 != p.after.0 && now.0 == p.after.0 && (p.by_hand.0 || !hand.0))
                        .then_some(p.before.0);
                let turns =
                    (p.before.1 != p.after.1 && now.1 == p.after.1 && (p.by_hand.1 || !hand.1))
                        .then_some(p.before.1);
                (trash.is_some() || turns.is_some()).then_some((p.id, trash, turns))
            })
            .collect()
    }
    /// Whether the step's summary offers Undo all in place of Accept all:
    /// Accept all has nothing left to do, and what it did is still there.
    pub(super) fn offers_undo_all(&self, step: Step, acceptable: bool) -> bool {
        !acceptable && !self.accepted_left(step).is_empty()
    }
    /// Whether the step takes changes now, as its buttons say.
    fn step_enabled(&self, step: Step) -> bool {
        match step {
            Step::EasyDelete => self.delete_enabled(),
            Step::PickBest => self.pick_enabled(),
            Step::Rotation => self.rotation_enabled(),
            _ => false,
        }
    }
    /// Undo all, Shift+U: what this step's Accept all suggestions changed
    /// goes back as it was, and only that. Waits while the step is busy,
    /// as the button does.
    pub(super) fn undo_accepted(&mut self, step: Step) {
        if !self.step_enabled(step) {
            return;
        }
        let photos = self.accepted_left(step);
        // Forgotten for the photos shown; another tab's or mode's stay for
        // its own Undo all.
        let scope = self.accept_scope(step);
        let mode = self.accept_mode(step);
        if let Some(noted) = self.accepted.get_mut(&step) {
            noted.retain(|p| {
                p.mode != mode || scope.as_ref().is_some_and(|shown| !shown.contains(&p.id))
            });
        }
        for (id, trash, turns) in &photos {
            if let Some(trash) = trash {
                crate::core::model::update_trash(&mut self.decisions, [(*id, *trash)]);
            }
            if let Some(turns) = turns {
                crate::core::rotation::set_turns(&mut self.decisions, *id, *turns);
            }
        }
        self.set_status(match photos.len() {
            0 => "Nothing to undo".into(),
            1 => "Accept all undone · 1 photo back as it was".into(),
            n => format!("Accept all undone · {n} photos back as they were"),
        });
        if !photos.is_empty() {
            self.pending_bookmark = None;
            self.changed_items(photos.iter().map(|p| p.0));
        }
    }
    /// The summary's Accept all suggestions, or, once it has nothing left
    /// to do and what it did is still there, Undo Accept all in its place.
    /// `short` says only "Accept all", for a bar with little room.
    pub(super) fn accept_or_undo_button(
        &mut self,
        ui: &mut egui::Ui,
        acceptable: bool,
        enabled: bool,
        short: bool,
    ) -> Option<bool> {
        let undo = self.offers_undo_all(self.step, acceptable);
        let (button, key) = if undo {
            (
                egui::Button::new(format!(
                    "{}  Undo Accept all",
                    egui_phosphor::regular::ARROW_U_UP_LEFT
                )),
                "Puts back what Accept all changed; your own choices stay · Shift+U",
            )
        } else {
            let text = if short {
                "Accept all"
            } else {
                "Accept all suggestions"
            };
            (egui::Button::new(text), "Shift+A")
        };
        let response = ui.add_enabled(enabled && (undo || acceptable), button);
        let response = if short && !undo {
            named(response, egui::Role::Button, "Accept all suggestions")
                .on_hover_text("Accept all suggestions · Shift+A")
        } else {
            response.on_hover_text(key)
        };
        response.clicked().then_some(undo)
    }
}

impl PhotoSortApp {
    /// After a group card's Accept, Undo or R, for its photos: Undo where
    /// the step starts with nothing marked (`clear`) unmarks every one of
    /// them, so its Accept shows again. Accept, and Undo where suggestions
    /// apply on their own, have taken the suggestion already. Either way
    /// none of them counts as chosen by hand.
    pub(super) fn undo_group(&mut self, photos: Vec<MediaId>, clear: bool) {
        if clear {
            crate::core::model::update_trash(
                &mut self.decisions,
                photos.iter().map(|id| (*id, false)),
            );
        }
        for id in &photos {
            self.by_hand.remove(id);
        }
        self.changed_items(photos);
    }
}

impl PhotoSortApp {
    /// Accept all suggestions and the photo size, at the right of the top
    /// bar of a step with a card grid. A bar with no room (`folded`) keeps
    /// the slider in a popover and says only "Accept all". What the button
    /// asked for, as `accept_or_undo_button`.
    pub(super) fn accept_and_size(
        &mut self,
        ui: &mut egui::Ui,
        acceptable: bool,
        enabled: bool,
        folded: bool,
    ) -> Option<bool> {
        let asked = self.accept_or_undo_button(ui, acceptable, enabled, folded);
        ui.add_space(if folded { S1 } else { S3 });
        if folded {
            super::top_bar::overflow_popover(
                ui,
                egui::Id::unique("bar_photo_size"),
                "Photo size",
                |ui| {
                    ui.horizontal(|ui| self.size_slider(ui));
                },
            );
        } else {
            self.size_slider(ui);
        }
        asked
    }
}

/// What a sectioned grid was asked to do this frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum GridClick {
    Card(usize, CardEvent),
    /// A click between and around the cards.
    Background,
}

/// The geometry of the cards in one grid row.
#[derive(Clone, Debug)]
pub(super) struct CardLayout {
    /// The height of its photos, shared by its row; each photo is as wide
    /// as its shape needs at that height.
    pub photo_height: f32,
    /// The first photo of each line after the first, on a card whose photos
    /// do not fit on one line. Such a card has its row to itself.
    pub breaks: Vec<usize>,
    /// A header over the photos, for a title or buttons. Without one, Undo
    /// sits over the first photo's top-left corner.
    pub header: bool,
    pub captions: bool,
    /// A line of facts under each photo.
    pub facts: bool,
}

/// Around a card's photos, the same at every photo size.
const PAD: f32 = S2;
const HEADER: f32 = 18.0;
/// Between the header and the photos.
const HEADER_GAP: f32 = 6.0;
/// Between photos on one card, and between its lines of them.
const PHOTO_GAP: f32 = S1 + 2.0;
const CAPTION: f32 = 16.0;
const FACTS: f32 = 16.0;
/// A section header's row in a sectioned grid.
const SECTION: f32 = 36.0;
const RADIUS: f32 = 8.0;

impl CardLayout {
    pub fn height(&self) -> f32 {
        let lines = self.lines() as f32;
        self.line_top(0) + lines * self.line_height() + (lines - 1.0) * PHOTO_GAP + PAD
    }
    fn lines(&self) -> usize {
        self.breaks.len() + 1
    }
    /// The line photo `side` is on.
    fn line_of(&self, side: usize) -> usize {
        self.breaks.partition_point(|first| *first <= side)
    }
    /// The photos on `line`, of the card's `count`.
    fn photos_on(&self, line: usize, count: usize) -> std::ops::Range<usize> {
        let first = |line: usize| line.checked_sub(1).map_or(0, |at| self.breaks[at]);
        let end = if line < self.breaks.len() {
            first(line + 1)
        } else {
            count
        };
        first(line).min(count)..end.min(count)
    }
    /// A line of photos and what is written under them.
    fn line_height(&self) -> f32 {
        self.photo_height
            + if self.captions { CAPTION } else { 0.0 }
            + if self.facts { FACTS } else { 0.0 }
    }
    /// How far under the card's top the photos of `line` start.
    fn line_top(&self, line: usize) -> f32 {
        PAD + if self.header {
            HEADER + HEADER_GAP
        } else {
            0.0
        } + line as f32 * (self.line_height() + PHOTO_GAP)
    }
}

/// What the guided steps' grids keep from frame to frame, so that a frame
/// in which nothing changed costs what it draws, not what the step holds.
#[derive(Default)]
pub(super) struct Grids {
    /// Stamped each time a step's list of photos is built again.
    pub listed: u64,
    /// Stamped each time the photos a step shows last are taken again.
    pub last_noted: u64,
    /// The rows of the grid on screen.
    pub rows: CardRows,
    /// Set when the cards were changed for others: a card and one of its
    /// photos, and how far under the top of the view to show it next.
    pub hold: Option<((usize, usize), f32)>,
    /// How far the grid was scrolled for `hold`, until it is scrolled again.
    pub held_at: Option<f32>,
    /// The height of the grid's view in the last frame.
    pub view: f32,
    pub delete: super::delete_review::Deck,
    pub rotation: super::rotation::Deck,
    pub pick: super::pick_review::Deck,
    /// What the footer last said of the step's own counts and notes.
    pub footer: String,
}

/// Where a grid's rows put what: each line's top and height, and each of
/// its cards' left edge and width.
#[cfg(test)]
pub(super) type LaidRows = Vec<(f32, f32, Vec<(f32, f32)>)>;

/// One line of a card grid.
enum Row {
    /// A section's header, by section.
    Header(usize),
    Cards(super::photo_rows::PhotoRow, CardLayout),
}

/// What a grid needs to know about a card to place it.
#[derive(Clone, PartialEq)]
struct CardInputs {
    /// Its photos' widths over their heights.
    aspects: Vec<f32>,
    facts: bool,
    titled: bool,
    /// The narrowest it gets: what its header has to show in full.
    narrowest: f32,
}

/// Something in a card grid that eases to a new place: a section's header,
/// or a card by its first photo, so a card never glides from the place of
/// another that a new list put there.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum CardSlot {
    Header(usize),
    Card(MediaId),
}

/// What a card grid's rows were laid out from, but for its cards' shapes:
/// the grid, its sections, headers, width, photo size, captions and gap.
type GridKey = (&'static str, Vec<usize>, bool, (f32, f32, bool, f32));

/// Where a card is in the scrolled content.
#[derive(Clone, Copy)]
struct CardSpan {
    /// In a section's first row, from its header.
    top: f32,
    height: f32,
    /// Its line in the grid.
    row: usize,
}

/// A card grid's rows, kept between frames: what each card asks of its row,
/// and the rows laid out from that for one width and photo size.
#[derive(Default)]
pub(super) struct CardRows {
    /// The grid, its stamp, its sections and whether they have headers,
    /// as they were when the cards were last asked.
    asked: Option<(&'static str, u64, Vec<usize>, bool)>,
    cards: Vec<CardInputs>,
    /// The width, photo size, captions and gap the rows were laid out for.
    laid: Option<(f32, f32, bool, f32)>,
    /// Each line's top and height in the scrolled content, top to bottom.
    rows: Vec<(f32, f32, Row)>,
    /// Each card's place, for scrolling to it.
    spans: Vec<CardSpan>,
    /// The height of the content.
    height: f32,
    /// Cards and headers easing to new places when photos' shapes change
    /// the rows, by what the rows were laid out from.
    reflow: super::reflow::Reflow<CardSlot, GridKey>,
    /// How many times the rows were laid out.
    #[cfg(test)]
    layouts: usize,
}

impl CardRows {
    fn asked_for(&self, salt: &str, stamp: u64, sections: &[usize], headers: bool) -> bool {
        self.asked.as_ref().is_some_and(|(s, at, of, with)| {
            *s == salt && *at == stamp && of == sections && *with == headers
        })
    }

    /// Takes the cards' new answers. The rows stand when none changed.
    fn ask(
        &mut self,
        salt: &'static str,
        stamp: u64,
        sections: &[usize],
        headers: bool,
        cards: Vec<CardInputs>,
    ) {
        let same = self
            .asked
            .as_ref()
            .is_some_and(|(s, _, of, with)| *s == salt && of == sections && *with == headers)
            && self.cards == cards;
        self.asked = Some((salt, stamp, sections.to_vec(), headers));
        if !same {
            self.cards = cards;
            self.laid = None;
        }
    }

    /// Lays the cards out in rows, unless they already are for this width,
    /// photo size, captions and gap.
    fn lay_out(&mut self, width: f32, target: f32, captions: bool, gap: f32) {
        if self.laid == Some((width, target, captions, gap)) {
            return;
        }
        let Some((_, _, sections, headers)) = &self.asked else {
            return;
        };
        self.rows.clear();
        self.spans.clear();
        let mut tiles = Vec::new();
        let mut top = 0.0;
        let mut start = 0;
        for (section, &len) in sections.iter().enumerate() {
            let header_top = top;
            if *headers {
                self.rows.push((top, SECTION, Row::Header(section)));
                top += SECTION;
            }
            let cards = &self.cards[start..start + len];
            tiles.clear();
            tiles.extend(
                cards
                    .iter()
                    .map(|card| card_tile(&card.aspects, card.narrowest)),
            );
            for (n, mut row) in super::photo_rows::justify(&tiles, width, target, gap)
                .into_iter()
                .enumerate()
            {
                let of_row = &cards[row.range.clone()];
                row.range = row.range.start + start..row.range.end + start;
                // A group too big for one line goes on over more. Its row is
                // its own: no other card fits beside it.
                let wrapped = match of_row {
                    [card] => {
                        super::photo_rows::wrap(&card.aspects, width - 2.0 * PAD, target, PHOTO_GAP)
                    }
                    _ => None,
                };
                let breaks = wrapped.map_or_else(Vec::new, |lines| {
                    row.height = lines.height;
                    row.tiles = vec![(0.0, lines.width + 2.0 * PAD)];
                    lines.breaks
                });
                let layout = CardLayout {
                    photo_height: row.height,
                    breaks,
                    header: of_row.iter().any(|card| card.titled),
                    captions,
                    facts: of_row.iter().any(|card| card.facts),
                };
                let height = layout.height();
                for _ in row.range.clone() {
                    // The first row keeps its section's header in view.
                    let from = if n == 0 { header_top } else { top };
                    self.spans.push(CardSpan {
                        top: from,
                        height: top + height - from,
                        row: self.rows.len(),
                    });
                }
                self.rows.push((top, height, Row::Cards(row, layout)));
                top += height + gap;
            }
            start += len;
        }
        self.height = top;
        self.laid = Some((width, target, captions, gap));
        #[cfg(test)]
        {
            self.layouts += 1;
        }
    }

    /// The line photo `side` of a card is on.
    fn line_of(&self, card: usize, side: usize) -> usize {
        match self.spans.get(card).map(|span| &self.rows[span.row].2) {
            Some(Row::Cards(_, layout)) => layout.line_of(side),
            _ => 0,
        }
    }

    /// The top and height of one of a card's lines of photos. The first
    /// starts at the card's top and the last ends at its bottom, so the one
    /// line of most cards is the whole card.
    fn line_span(&self, card: usize, line: usize) -> (f32, f32) {
        let Some(span) = self.spans.get(card) else {
            return (0.0, 0.0);
        };
        let (row_top, _, Row::Cards(_, layout)) = &self.rows[span.row] else {
            return (span.top, span.height);
        };
        let top = if line == 0 {
            span.top
        } else {
            row_top + layout.line_top(line)
        };
        let bottom = if line + 1 == layout.lines() {
            span.top + span.height
        } else {
            row_top + layout.line_top(line) + layout.line_height()
        };
        (top, bottom - top)
    }

    /// Where the grid `salt` is, with `view` its offset and height: the
    /// current photo if its line is in view, else the first line that is of
    /// its card, of the first card that starts there or of the one that
    /// fills it. With how far under the top of the view that is.
    pub(super) fn place(
        &self,
        salt: &str,
        (offset, view): (f32, f32),
        current: Option<(usize, usize)>,
    ) -> Option<((usize, usize), f32)> {
        self.asked.as_ref().filter(|asked| asked.0 == salt)?;
        let in_view = |(top, height): (f32, f32)| top < offset + view && top + height > offset;
        let current = current.filter(|(card, _)| {
            let span = self.spans.get(*card);
            span.is_some_and(|span| in_view((span.top, span.height)))
        });
        let line = |card, side| self.line_span(card, self.line_of(card, side));
        let current = current.map(|(card, side)| {
            if in_view(line(card, side)) {
                (card, side)
            } else {
                (card, self.first_under(card, offset))
            }
        });
        let (card, side) = current.or_else(|| {
            let starts = |span: &CardSpan| span.top + 1.0 > offset && span.top < offset + view;
            let fills = |span: &CardSpan| span.top + span.height > offset;
            let card = self.spans.iter().position(starts);
            let card = card.or_else(|| self.spans.iter().position(fills))?;
            Some((card, self.first_under(card, offset)))
        })?;
        Some(((card, side), line(card, side).0 - offset))
    }

    /// The first photo of a card's first line that ends under `offset`.
    fn first_under(&self, card: usize, offset: f32) -> usize {
        let Some(Row::Cards(_, layout)) = self.spans.get(card).map(|s| &self.rows[s.row].2) else {
            return 0;
        };
        (0..layout.lines())
            .find(|line| {
                let (top, height) = self.line_span(card, *line);
                top + height > offset
            })
            .and_then(|line| line.checked_sub(1))
            .map_or(0, |line| layout.breaks[line])
    }

    /// How many times the rows were laid out, and where they put what.
    #[cfg(test)]
    pub(super) fn laid(&self) -> (usize, LaidRows) {
        let rows = self
            .rows
            .iter()
            .map(|(top, height, row)| {
                let cards = match row {
                    Row::Header(_) => Vec::new(),
                    Row::Cards(row, _) => row.tiles.clone(),
                };
                (*top, *height, cards)
            })
            .collect();
        (self.layouts, rows)
    }
}

/// A card's place in a justified row: its photos' shapes side by side and
/// the padding around them. A card fits its photos and its header and pills
/// shorten to fit a narrow one, but it is never under `narrowest`.
fn card_tile(aspects: &[f32], narrowest: f32) -> super::photo_rows::Tile {
    super::photo_rows::Tile {
        aspect: aspects.iter().sum(),
        extra: 2.0 * PAD + PHOTO_GAP * aspects.len().saturating_sub(1) as f32,
        min_width: narrowest,
    }
}

/// How wide a card is at least, to show the short form of its choice.
pub(super) fn choice_card_width(ui: &egui::Ui, short: &[Segment]) -> f32 {
    segmented_width(ui, short) + 2.0 * PAD
}

impl PhotoSortApp {
    /// How far the grid `salt` was scrolled in the last frame.
    fn grid_offset(ui: &egui::Ui, salt: &str) -> f32 {
        egui::scroll_area::State::load(
            ui.ctx(),
            ui.make_persistent_id(egui::IdSalt::new(("card_grid", salt))),
        )
        .map_or(0.0, |state| state.clamped_offset().y)
    }

    /// The grids' scroll area. It restores a saved offset, or follows the
    /// current card whenever it changes, as Review's strip follows its photo.
    /// On a card taller than the view it follows the current photo's line.
    /// `current` is a card and one of its photos. `anchored` is the offset
    /// that keeps the view where it was after the rows were laid out again
    /// at another width; the current card, or the photo `hold` asks for, is
    /// brought into view from there too. The offset is where to move the
    /// view, if anywhere.
    fn card_scroll(
        &mut self,
        ui: &egui::Ui,
        salt: &str,
        grid: &CardRows,
        current: Option<(usize, usize)>,
        hold: Option<(usize, usize)>,
        anchored: Option<f32>,
    ) -> (egui::ScrollArea, Option<f32>) {
        let scroll = egui::ScrollArea::vertical()
            .id_salt(("card_grid", salt))
            .auto_shrink([false, false]);
        if let Some(offset) = self.library_restore_offset.take() {
            return (scroll, Some(offset));
        }
        let key = egui::Id::unique(("card_grid_current", salt));
        let previous = ui.data(|d| d.get_temp::<Option<(usize, usize)>>(key));
        ui.data_mut(|d| d.insert_temp(key, current));
        let Some(now) = hold.or(current) else {
            return (scroll, anchored);
        };
        let (card, side) = now;
        let Some(span) = grid.spans.get(card) else {
            return (scroll, anchored);
        };
        let view = ui.available_height();
        let tall = span.height > view;
        let moved = previous.flatten().is_none_or(|was| {
            was.0 != now.0 || tall && grid.line_of(now.0, was.1) != grid.line_of(now.0, now.1)
        });
        if moved || anchored.is_some() {
            let (top, height) = if tall {
                grid.line_span(card, grid.line_of(card, side))
            } else {
                (span.top, span.height)
            };
            let offset = anchored.unwrap_or_else(|| Self::grid_offset(ui, salt));
            if top < offset || top + height > offset + view {
                let to = if tall {
                    // With as much of the card after that line as fits.
                    top.min(span.top + span.height - view)
                } else if top < offset {
                    top
                } else {
                    top + height - view
                };
                return (scroll, Some(to.max(0.0)));
            }
        }
        (scroll, anchored)
    }

    /// Before the rows are laid out again at another width or photo size:
    /// the photo to keep in place, as its card and its place on it, and how
    /// far below the view's top its line is. It is the current photo, or
    /// without one the first in view. `None` when the rows stand, or were
    /// never laid out for these cards.
    fn held_photo(
        ui: &egui::Ui,
        salt: &str,
        grid: &CardRows,
        current: Option<(usize, usize)>,
        laid: (f32, f32, bool, f32),
    ) -> Option<((usize, usize), f32)> {
        if grid.laid.is_none_or(|was| was == laid) {
            return None;
        }
        let offset = Self::grid_offset(ui, salt);
        let photo = current.or_else(|| {
            let card = grid
                .spans
                .iter()
                .position(|span| span.top + span.height > offset)?;
            Some((card, grid.first_under(card, offset)))
        })?;
        grid.spans.get(photo.0)?;
        let (top, _) = grid.line_span(photo.0, grid.line_of(photo.0, photo.1));
        Some((photo, top - offset))
    }

    /// A virtualized grid of review cards in sections, each under a header
    /// row that `header` draws. Cards sit in justified rows: the photos of
    /// a row share one height, near the shared photo size, and each photo
    /// is as wide as its shape needs, so it fills its slot. `aspects` adds
    /// a card's photos' widths over their heights, from what is known
    /// without drawing it, `facts` says whether it shows a line of facts
    /// under its photos, and `titled` whether it has a title; a row keeps
    /// that line, or a header, only when one of its cards needs it. Cards
    /// are numbered across sections, `sections` holding each one's count.
    /// A group too big for one line has a row to itself and goes on over
    /// more lines in its card. `current` is the current card and which of
    /// its photos is, to keep in view.
    ///
    /// The rows are kept from frame to frame. The three are asked about
    /// every card only when `stamp` or the sections change, so `stamp` must
    /// change whenever any card's answer may have; the rows are laid out
    /// again only when an answer did change, or the width, the photo size
    /// or the captions did. A frame otherwise asks about the cards it draws.
    /// Returns the card and event clicked this frame, or a click on the
    /// empty space around the cards.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn sectioned_card_grid(
        &mut self,
        ui: &mut egui::Ui,
        salt: &'static str,
        sections: &[usize],
        stamp: u64,
        aspects: impl Fn(&Self, usize, &mut Vec<f32>),
        facts: impl Fn(&Self, usize) -> bool,
        titled: impl Fn(&Self, usize) -> bool,
        narrowest: impl Fn(&Self, &egui::Ui, usize) -> f32,
        header: impl FnMut(&mut Self, &mut egui::Ui, usize),
        card: impl FnMut(&mut Self, usize) -> Option<ReviewCard>,
        current: Option<(usize, usize)>,
    ) -> Option<GridClick> {
        self.rows_card_grid(
            ui, salt, sections, true, stamp, aspects, facts, titled, narrowest, header, card,
            current,
        )
    }

    /// `sectioned_card_grid` with one section and no header.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn flat_card_grid(
        &mut self,
        ui: &mut egui::Ui,
        salt: &'static str,
        count: usize,
        stamp: u64,
        aspects: impl Fn(&Self, usize, &mut Vec<f32>),
        facts: impl Fn(&Self, usize) -> bool,
        card: impl FnMut(&mut Self, usize) -> Option<ReviewCard>,
        current: Option<(usize, usize)>,
    ) -> Option<GridClick> {
        self.rows_card_grid(
            ui,
            salt,
            &[count],
            false,
            stamp,
            aspects,
            facts,
            |_, _| true,
            |_, _, _| 0.0,
            |_, _, _| {},
            card,
            current,
        )
    }

    #[allow(clippy::too_many_arguments)]
    fn rows_card_grid(
        &mut self,
        ui: &mut egui::Ui,
        salt: &'static str,
        sections: &[usize],
        headers: bool,
        stamp: u64,
        aspects: impl Fn(&Self, usize, &mut Vec<f32>),
        facts: impl Fn(&Self, usize) -> bool,
        titled: impl Fn(&Self, usize) -> bool,
        narrowest: impl Fn(&Self, &egui::Ui, usize) -> f32,
        mut header: impl FnMut(&mut Self, &mut egui::Ui, usize),
        mut card: impl FnMut(&mut Self, usize) -> Option<ReviewCard>,
        current: Option<(usize, usize)>,
    ) -> Option<GridClick> {
        let gap = S2;
        ui.spacing_mut().item_spacing = egui::vec2(gap, gap);
        let width = ui.available_width();
        let target = self.photo_size();
        let captions = self.preferences.show_filenames;

        // Out of `self` while the cards, which need all of it, are drawn.
        let mut grid = std::mem::take(&mut self.grids.rows);
        if !grid.asked_for(salt, stamp, sections, headers) {
            let count = sections.iter().sum();
            let mut cards = Vec::with_capacity(count);
            for i in 0..count {
                let mut shapes = Vec::new();
                aspects(self, i, &mut shapes);
                cards.push(CardInputs {
                    aspects: shapes,
                    facts: facts(self, i),
                    titled: titled(self, i),
                    narrowest: narrowest(self, ui, i),
                });
            }
            grid.ask(salt, stamp, sections, headers, cards);
        }
        // Another width or photo size moves every card: the view keeps the
        // current card, or the first one in view, where it was on screen.
        let laid = (width, target, captions, gap);
        // Other cards, after a filter, start from the photo it chose.
        let hold = self.grids.hold.take();
        let held = hold.or_else(|| Self::held_photo(ui, salt, &grid, current, laid));
        grid.lay_out(width, target, captions, gap);
        let anchored = held.map(|((card, side), below)| {
            let (top, _) = grid.line_span(card, grid.line_of(card, side));
            (top - below).max(0.0)
        });

        let (scroll, set_to) = self.card_scroll(
            ui,
            salt,
            &grid,
            current,
            hold.map(|(photo, _)| photo),
            anchored,
        );
        let mut shapes = Vec::new();
        let mut clicked = None;
        let reflow_key: GridKey = (salt, sections.to_vec(), headers, laid);
        // A view moved to other cards has nothing to glide from.
        let still = hold.is_some() || ui.style().animation_time == 0.0;
        let dt = ui.input(|i| i.stable_dt);
        let frame = ui.ctx().cumulative_frame_nr();
        let output = crate::ui::theme::show_at(ui, scroll, set_to, |ui, viewport| {
            ui.set_min_height(grid.height);
            let origin = ui.max_rect().min;
            grid.reflow.begin(&reflow_key, frame, 0.0, dt, still);
            // Under every card and header, which take their own clicks.
            let background = egui::Rect::from_min_max(
                origin + viewport.min.to_vec2(),
                origin + egui::vec2(width, viewport.max.y),
            );
            if ui
                .interact(
                    background,
                    ui.scope_id().with("grid_background"),
                    Sense::click(),
                )
                .clicked()
            {
                clicked = Some(GridClick::Background);
            }
            // Rows go down the content in order: the first one in view is
            // found without walking those above it.
            let first = grid
                .rows
                .partition_point(|(top, height, _)| top + height < viewport.min.y);
            for (row_top, height, row) in &grid.rows[first..] {
                if *row_top > viewport.max.y {
                    break;
                }
                match row {
                    Row::Header(section) => {
                        let rect = grid
                            .reflow
                            .place(
                                CardSlot::Header(*section),
                                egui::Rect::from_min_size(
                                    egui::pos2(0.0, *row_top),
                                    egui::vec2(width, SECTION),
                                ),
                            )
                            .translate(origin.to_vec2());
                        ui.scope_builder(
                            egui::UiBuilder::new()
                                .id_salt((salt, "section", *section))
                                .max_rect(rect)
                                .layout(egui::Layout::left_to_right(Align::Center)),
                            |ui| header(self, ui, *section),
                        );
                    }
                    Row::Cards(row, layout) => {
                        for (index, &(left, card_width)) in row.range.clone().zip(&row.tiles) {
                            let Some(spec) = card(self, index) else {
                                continue;
                            };
                            let target = egui::Rect::from_min_size(
                                egui::pos2(left, *row_top),
                                egui::vec2(card_width, *height),
                            );
                            let rect = match spec.photos.first() {
                                Some(photo) => grid.reflow.place(CardSlot::Card(photo.id), target),
                                None => target,
                            }
                            .translate(origin.to_vec2());
                            // On its way to a new place the card's photos
                            // take the height it has so far.
                            let layout = CardLayout {
                                photo_height: (layout.photo_height
                                    + (rect.height() - height) / layout.lines() as f32)
                                    .max(1.0),
                                ..layout.clone()
                            };
                            shapes.clear();
                            aspects(self, index, &mut shapes);
                            let event = ui
                                .scope_builder(
                                    egui::UiBuilder::new().id_salt((salt, index)).max_rect(rect),
                                    |ui| self.review_card(ui, rect, &spec, layout, &shapes),
                                )
                                .inner;
                            if let Some(event) = event {
                                clicked = Some(GridClick::Card(index, event));
                            }
                        }
                    }
                }
            }
            if grid.reflow.end() {
                ui.ctx().request_repaint();
            }
        });
        self.library_offset = output.state.clamped_offset().y;
        self.grids.view = output.inner_rect.height();
        let stands = hold.is_some() || self.grids.held_at == Some(self.library_offset);
        self.grids.held_at = stands.then_some(self.library_offset);
        self.grids.rows = grid;
        clicked
    }

    /// Draws one card in `rect`. Returns what was clicked on it.
    pub(super) fn review_card(
        &mut self,
        ui: &mut egui::Ui,
        rect: egui::Rect,
        card: &ReviewCard,
        layout: CardLayout,
        // Each photo's width over its height; a photo without one is 4:3.
        aspects: &[f32],
    ) -> Option<CardEvent> {
        let mut event = None;
        let response = ui.interact(rect, ui.scope_id().with("card"), Sense::click());
        let photos = card
            .photos
            .iter()
            .map(|p| p.name.as_str())
            .collect::<Vec<_>>()
            .join(" and ");
        response.widget_info(|| {
            egui::WidgetInfo::labeled(
                egui::Role::Button,
                true,
                if card.title.is_empty() {
                    photos.clone()
                } else {
                    format!("{}: {photos}", card.title)
                },
            )
        });
        let hover = ui
            .ctx()
            .animate_bool_responsive(response.id.with("hover"), response.hovered());
        let shown = ui
            .ctx()
            .animate_bool_responsive(response.id.with("shown"), card.shown);
        let fill = lerp_color(colors().card, colors().card_hover, hover.max(shown));
        let painter = ui.painter_at(rect.expand(4.0));
        painter.rect_filled(rect, R_TILE, fill);
        if shown > 0.0 {
            painter.rect_stroke(
                rect,
                R_TILE,
                Stroke::new(1.5, colors().ink.gamma_multiply(0.35 * shown)),
                egui::StrokeKind::Inside,
            );
        }
        if response.double_clicked() {
            event = Some(CardEvent::Open(0));
        } else if response.clicked() {
            event = Some(CardEvent::Select(0));
        }

        // Header: what the suggestion is, then its buttons as icons and the
        // link back to the suggestion, from the right.
        let link_icon = card.undo_icon.unwrap_or(if card.filled {
            egui_phosphor::regular::CHECK
        } else {
            egui_phosphor::regular::ARROW_U_UP_LEFT
        });
        let inner = rect.shrink(PAD);
        let header = egui::Rect::from_min_size(inner.min, egui::vec2(inner.width(), HEADER));
        // The link sits over the last photo on a card without a header, or
        // with one too narrow for even its icon beside the buttons.
        let mut link_over_photo = !layout.header;
        let mut undo = card.undo.as_ref();
        if layout.header {
            let mut right = header.right();
            // The title comes first on a narrow card: what is beside it gives
            // way, so it is never cut for them nor drawn under them.
            let needs = if card.title.is_empty() {
                0.0
            } else {
                painter
                    .layout_no_wrap(card.title.clone(), semibold(13.0), colors().ink)
                    .size()
                    .x
                    + S3
            };
            if let Some(choice) = &card.choice {
                let options = if needs + segmented_width(ui, &choice.options) <= header.width() {
                    &choice.options
                } else {
                    &choice.short
                };
                let rect = Align2::RIGHT_CENTER.anchor_size(
                    header.right_center(),
                    egui::vec2(segmented_width(ui, options), HEADER + 2.0),
                );
                let mut bar = ui.new_child(egui::UiBuilder::new().max_rect(rect));
                bar.add_enabled_ui(choice.enabled, |ui| {
                    let id = ui.scope_id().with("choice");
                    let clicked = segmented(ui, id, options, choice.selected, rect.height());
                    event = clicked.map(CardEvent::Choose).or(event);
                });
                undo = None;
                right = rect.left() - S2;
            }
            // On a card narrower than its buttons they share its width.
            let buttons = card.buttons.len().max(1) as f32;
            let widest = (header.width() + 2.0) / buttons - 2.0;
            for (index, button) in card.buttons.iter().enumerate().rev() {
                let ink = if button.enabled {
                    colors().muted
                } else {
                    colors().faint
                };
                let glyph =
                    painter.layout_no_wrap(button.text.clone(), FontId::proportional(15.0), ink);
                let rect = Align2::RIGHT_CENTER.anchor_size(
                    egui::pos2(right, header.center().y),
                    egui::vec2((glyph.size().x + 10.0).min(widest), HEADER + 4.0),
                );
                let response = ui
                    .interact(rect, ui.scope_id().with(("button", index)), Sense::click())
                    .on_hover_text(&button.hover);
                response.widget_info(|| {
                    egui::WidgetInfo::labeled(egui::Role::Button, button.enabled, &button.hover)
                });
                if button.enabled && response.hovered() {
                    painter.rect_filled(rect, R_CONTROL, colors().accent_soft);
                }
                painter.galley(rect.center() - glyph.size() / 2.0, glyph, ink);
                if button.enabled && response.clicked() {
                    event = Some(CardEvent::Button(index));
                }
                right = rect.left() - 2.0;
            }
            if !card.buttons.is_empty() {
                right -= S1;
            }
            let full = card.state_text.as_deref().unwrap_or_default();
            let short = full.split(',').next().unwrap_or_default();
            if let Some((label, hover)) = undo {
                // The link is its icon alone when its label would not fit
                // beside the title and the short state text; the label is
                // then in its hover. The card's first decision (filled)
                // comes before the state text, and says its first word
                // ("Accept") before it is an icon alone, unless it has an
                // icon of its own that says it.
                let width = |label: &str| {
                    link_width(&painter, link_icon, label, LinkStyle::Header, card.filled)
                };
                let beside = if short.is_empty() || card.filled {
                    0.0
                } else {
                    painter
                        .layout_no_wrap(short.to_owned(), medium(11.0), colors().muted)
                        .size()
                        .x
                        + S3
                };
                let room = right - header.left();
                let taken = if needs > 0.0 { needs + S2 } else { 0.0 };
                let fits = |label: &str| taken + beside + width(label) <= room;
                let first = label.split_whitespace().next().unwrap_or(label);
                let (style, shown) = if fits(label) {
                    (LinkStyle::Header, label.as_str())
                } else if card.filled && card.undo_icon.is_none() && fits(first) {
                    (LinkStyle::Header, first)
                } else {
                    (LinkStyle::Icon, label.as_str())
                };
                link_over_photo = style == LinkStyle::Icon
                    && link_width(&painter, link_icon, label, style, card.filled) > room;
                // A shortened label keeps the whole one in its hover.
                let hover = if shown == label {
                    hover.clone()
                } else if hover.is_empty() {
                    label.clone()
                } else {
                    format!("{label} · {hover}")
                };
                if !link_over_photo {
                    let (link, clicked) = undo_link(
                        ui,
                        &painter,
                        Align2::RIGHT_CENTER,
                        egui::pos2(right, header.center().y),
                        link_icon,
                        shown,
                        &hover,
                        style,
                        card.filled,
                    );
                    if clicked {
                        event = Some(CardEvent::Undo);
                    }
                    right = link.left() - S2;
                }
            }
            // The state text is shown whole, or up to its first comma, or
            // not at all: whichever still leaves the title its room. What
            // was left out is in the title's hover.
            let room = (right - header.left()).max(0.0);
            let state = [full, short]
                .into_iter()
                .filter(|text| !text.is_empty())
                .map(|text| painter.layout_no_wrap(text.to_owned(), medium(11.0), colors().muted))
                .find(|state| needs + state.size().x <= room);
            let whole = state.as_ref().is_some_and(|s| s.text() == full) || full.is_empty();
            let mut taken = 0.0;
            if let Some(state) = state {
                taken = state.size().x + S3;
                painter.galley(
                    egui::pos2(
                        right - state.size().x,
                        header.center().y - state.size().y / 2.0,
                    ),
                    state,
                    colors().muted,
                );
            }
            // Beside a card's choice the title is whole or not there.
            let title = if card.choice.is_some() && needs > room {
                String::new()
            } else {
                card.title.clone()
            };
            let mut title =
                egui::text::LayoutJob::simple_singleline(title, semibold(13.0), colors().ink);
            title.wrap = egui::text::TextWrapping::truncate_at_width((room - taken).max(0.0));
            let title = painter.layout_job(title);
            let title_rect = egui::Rect::from_min_size(
                header.left_center() - egui::vec2(0.0, title.size().y / 2.0),
                title.size(),
            );
            painter.galley(title_rect.min, title, colors().ink);
            let hover = match (&card.title_hover, whole) {
                (Some(hover), true) => Some(hover.clone()),
                (Some(hover), false) => Some(format!("{hover}\n{full}")),
                (None, false) => Some(format!("{} · {full}", card.title)),
                (None, true) => None,
            };
            if let Some(hover) = hover {
                ui.interact(title_rect, ui.scope_id().with("title"), Sense::hover())
                    .on_hover_text(hover);
            }
        }

        // Photos, side by side, each as wide as its shape needs, over as
        // many lines as they take; while a card eases to another width they
        // are centred in it.
        let mut last = None;
        let widths: Vec<f32> = (0..card.photos.len())
            .map(|i| aspects.get(i).copied().unwrap_or(4.0 / 3.0) * layout.photo_height)
            .collect();
        let used = (0..layout.lines())
            .map(|line| {
                let on_line = &widths[layout.photos_on(line, widths.len())];
                on_line.iter().sum::<f32>() + PHOTO_GAP * on_line.len().saturating_sub(1) as f32
            })
            .fold(0.0, f32::max);
        // Rounding can leave the photos a hair wider than the card: they
        // share what there is.
        let scale = (inner.width() / used).min(1.0);
        let start = inner.left() + ((inner.width() - used) / 2.0).max(0.0);
        let mut left = start;
        for (side, photo) in card.photos.iter().enumerate() {
            let line = layout.line_of(side);
            if side == layout.photos_on(line, widths.len()).start {
                left = start;
            }
            let top = rect.top() + layout.line_top(line);
            let slot = egui::Rect::from_min_size(
                egui::pos2(left, top),
                egui::vec2(widths[side] * scale, layout.photo_height),
            );
            left = slot.right() + PHOTO_GAP;
            last = Some(slot);
            // A card can be much taller than the view: only the lines in it
            // are drawn, and only their photos loaded.
            if !ui.is_rect_visible(slot.with_max_y(top + layout.line_height())) {
                continue;
            }
            let (pill, mark) = self.card_photo(ui, &painter, slot, fill, photo);
            let response = ui.interact(slot, ui.scope_id().with(("photo", side)), Sense::click());
            response.widget_info(|| {
                egui::WidgetInfo::labeled(
                    egui::Role::Button,
                    true,
                    format!(
                        "Photo {}: {} · {}",
                        side + 1,
                        photo.name,
                        match &photo.badge {
                            Badge::Keep(text) | Badge::Trash(text) | Badge::Note(text) => text,
                            Badge::Turn(turns) => turn_label(*turns),
                            Badge::None => "",
                        }
                    ),
                )
            });
            // One tooltip at a time: over the Suggested mark, which only
            // watches the pointer and so leaves the photo under it hovered
            // too, the mark's reason shows and the photo's name does not.
            let on_mark = photo.suggested_hover.is_some()
                && mark.is_some_and(|mark| ui.rect_contains_pointer(mark));
            let named = |response: egui::Response, text: String| {
                if on_mark {
                    response
                } else {
                    response.on_hover_text(text)
                }
            };
            // A photo with a Keep/Trash switch is the switch itself; the
            // card around it selects the card.
            if let Some(toggle) = &photo.toggle {
                let response = named(response, format!("{}\n{toggle}", photo.name))
                    .on_hover_cursor(egui::CursorIcon::PointingHand);
                if response.clicked() {
                    event = Some(CardEvent::Toggle(side));
                }
            } else {
                let response = named(response, photo.name.clone());
                if response.double_clicked() {
                    event = Some(CardEvent::Open(side));
                } else if response.clicked() {
                    event = Some(CardEvent::Select(side));
                }
            }
            if let (Some(mark), Some(hover)) = (mark, &photo.suggested_hover) {
                ui.interact(
                    mark,
                    ui.scope_id().with(("suggested", side)),
                    Sense::hover(),
                )
                .on_hover_text(hover);
            }
            if let Some(hover) = &photo.toggle {
                let response = ui
                    .interact(pill, ui.scope_id().with(("pill", side)), Sense::click())
                    .on_hover_text(hover)
                    .on_hover_cursor(egui::CursorIcon::PointingHand);
                response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, hover));
                if response.hovered() {
                    painter.rect_stroke(
                        pill.expand(1.0),
                        R_CONTROL,
                        Stroke::new(1.5, Color32::WHITE),
                        egui::StrokeKind::Outside,
                    );
                }
                if response.clicked() {
                    event = Some(CardEvent::Toggle(side));
                }
            }
            if layout.facts && !photo.facts.is_empty() {
                let top = slot.bottom() + if layout.captions { CAPTION } else { 0.0 };
                let mut job = egui::text::LayoutJob::default();
                for (i, fact) in photo.facts.iter().enumerate() {
                    if i > 0 {
                        job.append(
                            " · ",
                            0.0,
                            egui::TextFormat::simple(FontId::proportional(11.0), colors().faint),
                        );
                    }
                    job.append(
                        &fact.text,
                        0.0,
                        if fact.better {
                            egui::TextFormat::simple(medium(11.0), colors().green)
                        } else {
                            egui::TextFormat::simple(FontId::proportional(11.0), colors().muted)
                        },
                    );
                }
                job.wrap = egui::text::TextWrapping::truncate_at_width(slot.width());
                let galley = painter.layout_job(job);
                let at = egui::pos2(
                    slot.center().x - galley.size().x / 2.0,
                    top + (FACTS - galley.size().y) / 2.0,
                );
                let rect = egui::Rect::from_min_size(at, galley.size());
                painter.galley(at, galley, colors().muted);
                let full = photo
                    .facts
                    .iter()
                    .map(|f| f.text.as_str())
                    .collect::<Vec<_>>()
                    .join(" · ");
                ui.interact(rect, ui.scope_id().with(("facts", side)), Sense::hover())
                    .on_hover_text(full);
            }
            if layout.captions && !photo.caption.is_empty() {
                let mut job = egui::text::LayoutJob::simple_singleline(
                    photo.caption.clone(),
                    FontId::proportional(11.0),
                    colors().muted,
                );
                // A lone photo's name may use the card's width.
                job.wrap = egui::text::TextWrapping::truncate_at_width(if card.photos.len() == 1 {
                    inner.width()
                } else {
                    slot.width()
                });
                let galley = painter.layout_job(job);
                painter.galley(
                    egui::pos2(
                        slot.center().x - galley.size().x / 2.0,
                        slot.bottom() + (CAPTION - galley.size().y) / 2.0,
                    ),
                    galley,
                    colors().muted,
                );
            }
        }
        // Such a link goes in the last photo's lower-right corner, clear of
        // the pills and the eye insets, and after the photos so it takes the
        // click.
        if link_over_photo && let (Some((label, hover)), Some(last)) = (undo, last) {
            // It may reach past a narrow last photo's left edge, but never
            // past the card's: it is its icon alone when its label would.
            let width =
                |style| link_width(&painter, link_icon, label, style, card.filled) + S1 + 2.0;
            let style = if width(LinkStyle::OverPhoto) <= inner.width() {
                LinkStyle::OverPhoto
            } else {
                LinkStyle::IconOverPhoto
            };
            let right = last.right() - S1 - 2.0;
            let at = egui::pos2(right, last.bottom() - S1 - 2.0);
            if undo_link(
                ui,
                &painter,
                Align2::RIGHT_BOTTOM,
                at,
                link_icon,
                label,
                hover,
                style,
                card.filled,
            )
            .1
            {
                event = Some(CardEvent::Undo);
            }
        }

        event
    }

    /// A card's photo, fitted to its slot on a dark well, with its pill.
    /// A photo going to Trash is edged in red, so a page of cards can be
    /// scanned at a glance, and stays at full brightness so it can still be
    /// compared with the keeper. Returns the pill's rect.
    fn card_photo(
        &mut self,
        ui: &egui::Ui,
        painter: &egui::Painter,
        slot: egui::Rect,
        fill: Color32,
        photo: &CardPhoto,
    ) -> (egui::Rect, Option<egui::Rect>) {
        use egui_phosphor::regular as icon;
        let id = photo.id;
        // A large card slot, as on a Retina screen, outgrows the grid
        // thumbnail: it shows the display preview once that has loaded.
        let pixels = slot.width().max(slot.height()) * ui.ctx().pixels_per_point();
        let texture = if pixels > crate::core::pipeline::THUMB_EDGE as f32 * 1.15 {
            self.texture(id, true).or_else(|| self.texture(id, false))
        } else {
            self.texture(id, false)
        };
        let shown = reveal(ui, id, texture.is_some());
        painter.rect_filled(slot, RADIUS, colors().stage);
        if texture.is_none() || shown < 1.0 {
            painter.rect_filled(slot, RADIUS, colors().well);
        }
        let trash = ui
            .ctx()
            .animate_bool_responsive(ui.scope_id().with(("trash", id, photo.turns)), photo.trash);
        if let Some(texture) = texture {
            let drawn = paint_image_tinted(
                ui,
                &texture,
                slot,
                1.0,
                Vec2::ZERO,
                photo.turns,
                photo_tint(shown, photo.dimmed),
            );
            round_corners(painter, drawn, RADIUS, colors().stage);
            round_corners(painter, slot, RADIUS, fill);
        } else if self.requested.contains(&(id, false)) {
            shimmer(ui, slot);
        } else {
            painter.text(
                slot.center(),
                Align2::CENTER_CENTER,
                if self.failures.contains_key(&id) {
                    icon::IMAGE_BROKEN
                } else {
                    icon::IMAGE
                },
                FontId::proportional(22.0),
                colors().faint,
            );
        }
        if trash > 0.0 {
            painter.rect_stroke(
                slot,
                RADIUS,
                Stroke::new(TRASH_EDGE, colors().red.gamma_multiply(trash)),
                egui::StrokeKind::Inside,
            );
        }
        // A staged turn is edged in green, as Trash is in red: a page of
        // cards shows at a glance which photos Apply will turn.
        let turn = ui.ctx().animate_bool_responsive(
            ui.scope_id().with(("turn", id, photo.turns)),
            matches!(photo.badge, Badge::Turn(_)),
        );
        if turn > 0.0 {
            painter.rect_stroke(
                slot,
                RADIUS,
                Stroke::new(2.0, colors().green.gamma_multiply(turn)),
                egui::StrokeKind::Inside,
            );
        }
        if let Some(inset) = &photo.inset {
            paint_inset(painter, slot, inset);
        }
        let pill = badge_pill(painter, slot, &photo.badge);
        let mark = photo.suggested.then(|| suggested_mark(painter, slot, pill));
        (pill, mark)
    }
}

/// An inset over a card photo's lower-left corner: the zoomed details,
/// stacked, on a dark plate with their label under them. Neutral, so the
/// photo's Keep/Trash pill stays the only colour that decides.
fn paint_inset(painter: &egui::Painter, slot: egui::Rect, inset: &Inset) {
    use egui_phosphor::regular as icon;
    if inset.strips.is_empty() {
        return;
    }
    let (margin, pad, gap) = (6.0, 3.0, 2.0);
    let eye = if inset.closed {
        icon::EYE_CLOSED
    } else {
        icon::EYE
    };
    let layout = |text: String| painter.layout_no_wrap(text, FontId::proportional(10.5), PHOTO_INK);
    let mut label = layout(format!("{eye}  {}", inset.label));
    // On a photo too narrow for its words, the eye alone.
    if label.size().x > slot.width() - 2.0 * (margin + pad) {
        label = layout(eye.to_owned());
    }
    let aspects: Vec<f32> = inset
        .strips
        .iter()
        .map(|(_, aspect)| aspect.clamp(1.5, 6.0))
        .collect();
    let band = label.size().y + 4.0;
    // As wide as fits, then narrower until the stack fits under the pill.
    let mut width = (slot.width() * 0.42)
        .min(170.0)
        .max(label.size().x)
        .min(slot.width() - 2.0 * (margin + pad));
    let stack = |width: f32| {
        aspects.iter().map(|a| width / a).sum::<f32>() + gap * (aspects.len() - 1) as f32
    };
    let room = slot.height() * 0.45 - band - 2.0 * pad;
    if stack(width) > room {
        width *= room / stack(width);
    }
    let rect = egui::Rect::from_min_size(
        egui::pos2(
            slot.left() + margin,
            slot.bottom() - margin - stack(width) - band - 2.0 * pad,
        ),
        egui::vec2(
            width.max(label.size().x) + 2.0 * pad,
            stack(width) + band + 2.0 * pad,
        ),
    );
    painter.rect_filled(rect, R_CONTROL, PHOTO_BACKING);
    let mut top = rect.top() + pad;
    for ((image, _), aspect) in inset.strips.iter().zip(&aspects) {
        let strip = egui::Rect::from_min_size(
            egui::pos2(rect.left() + pad, top),
            egui::vec2(width, width / aspect),
        );
        match image {
            Some(face) => painter.image(face.texture, strip, face.uv, Color32::WHITE),
            None => painter.rect_filled(strip, 2.0, colors().well),
        };
        top = strip.bottom() + gap;
    }
    painter.galley(
        egui::pos2(rect.left() + pad, rect.bottom() - pad - label.size().y),
        label,
        PHOTO_INK,
    );
}

/// How a card's link back to its suggestion is drawn.
#[derive(Clone, Copy, PartialEq)]
enum LinkStyle {
    /// In the card's header, with its label.
    Header,
    /// In a header too narrow for the label: its icon alone, with the label
    /// in its hover.
    Icon,
    /// Over a photo, on a dark backing.
    OverPhoto,
    /// Over a photo too narrow for the label: its icon alone.
    IconOverPhoto,
}
impl LinkStyle {
    fn icon_alone(self) -> bool {
        matches!(self, Self::Icon | Self::IconOverPhoto)
    }
    fn over_photo(self) -> bool {
        matches!(self, Self::OverPhoto | Self::IconOverPhoto)
    }
}

/// The colour of a link's text: over a photo it sits on a dark backing.
fn link_ink(style: LinkStyle, filled: bool) -> Color32 {
    if filled {
        ON_SUGGEST
    } else if style.over_photo() {
        PHOTO_ACCENT
    } else {
        colors().accent
    }
}

/// A link's text: its icon and label, or the icon alone.
fn undo_text(
    painter: &egui::Painter,
    icon: &str,
    label: &str,
    style: LinkStyle,
    filled: bool,
) -> Arc<egui::Galley> {
    painter.layout_no_wrap(
        if style.icon_alone() {
            icon.to_owned()
        } else {
            format!("{icon}  {label}")
        },
        medium(11.0),
        link_ink(style, filled),
    )
}

/// A link's padding before its text, and all it adds to the text's size.
fn link_padding(style: LinkStyle, filled: bool) -> (Vec2, Vec2) {
    if style.over_photo() || filled {
        (egui::vec2(8.0, 3.0), egui::vec2(16.0, 6.0))
    } else {
        (egui::vec2(4.0, 2.0), egui::vec2(8.0, 4.0))
    }
}

/// How wide a link is, with its padding.
fn link_width(
    painter: &egui::Painter,
    icon: &str,
    label: &str,
    style: LinkStyle,
    filled: bool,
) -> f32 {
    undo_text(painter, icon, label, style, filled).size().x + link_padding(style, filled).1.x
}

/// The link that puts a card back to its suggestion, anchored at `at`, or,
/// `filled`, the button that accepts it on a card nobody has decided yet.
/// Returns its rect and whether it was clicked.
#[allow(clippy::too_many_arguments)]
fn undo_link(
    ui: &egui::Ui,
    painter: &egui::Painter,
    align: Align2,
    at: egui::Pos2,
    icon: &str,
    label: &str,
    hover: &str,
    style: LinkStyle,
    filled: bool,
) -> (egui::Rect, bool) {
    let text = undo_text(painter, icon, label, style, filled);
    let (pad, around) = link_padding(style, filled);
    let link = align.anchor_size(at, text.size() + around);
    let mut response = ui
        .interact(link, ui.scope_id().with("undo"), Sense::click())
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    if style.icon_alone() {
        response = response.on_hover_text(if hover.is_empty() {
            label.to_owned()
        } else {
            format!("{label} · {hover}")
        });
    } else if !hover.is_empty() {
        response = response.on_hover_text(hover);
    }
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, label));
    if filled {
        let fill = if response.hovered() {
            SUGGEST_FILL.gamma_multiply(0.85)
        } else {
            SUGGEST_FILL
        };
        painter.rect_filled(link, R_CONTROL, fill);
        painter.galley(link.min + pad, text, link_ink(style, filled));
        return (link, response.clicked());
    }
    if style.over_photo() {
        painter.rect_filled(link, R_CONTROL, PHOTO_BACKING);
    }
    if response.hovered() {
        painter.rect_filled(link, R_CONTROL, colors().accent_soft);
    }
    painter.galley(link.min + pad, text, link_ink(style, filled));
    (link, response.clicked())
}

/// The pill over a card photo's top-right corner. Returns its rect.
fn badge_pill(painter: &egui::Painter, slot: egui::Rect, badge: &Badge) -> egui::Rect {
    use egui_phosphor::regular as icon;
    let (text, fill, ink) = match badge {
        Badge::Keep(text) => (
            pill_text(painter, slot, icon::CHECK, text),
            colors().green,
            colors().on_mark,
        ),
        Badge::Trash(text) => (
            pill_text(painter, slot, icon::TRASH, text),
            colors().red,
            colors().on_mark,
        ),
        Badge::Note(text) => (
            pill_text(painter, slot, icon::SPARKLE, text),
            PHOTO_BACKING,
            PHOTO_INK,
        ),
        Badge::Turn(turns) => (
            pill_text(painter, slot, turn_icon(*turns), turn_label(*turns)),
            colors().green,
            colors().on_mark,
        ),
        // Where the pill would be, so the Suggested mark beside it keeps
        // its place on a photo nobody has decided yet.
        Badge::None => {
            return Align2::RIGHT_TOP.anchor_size(
                slot.right_top() + egui::vec2(-S1 - 2.0, S1 + 2.0),
                Vec2::ZERO,
            );
        }
    };
    let galley = painter.layout_no_wrap(text, medium(11.0), ink);
    let size = galley.size() + egui::vec2(16.0, 6.0);
    let rect =
        Align2::RIGHT_TOP.anchor_size(slot.right_top() + egui::vec2(-S1 - 2.0, S1 + 2.0), size);
    painter.rect_filled(rect, R_CONTROL, fill);
    painter.galley(rect.min + egui::vec2(8.0, 3.0), galley, ink);
    rect
}

/// A pill's icon and words, or its icon alone when the photo is too narrow
/// for its words.
fn pill_text(painter: &egui::Painter, slot: egui::Rect, icon: &str, text: &str) -> String {
    let full = format!("{icon}  {text}");
    let wide = painter
        .layout_no_wrap(full.clone(), medium(11.0), colors().ink)
        .size()
        .x
        + 16.0;
    if wide <= slot.width() - 2.0 * (S1 + 2.0) {
        full
    } else {
        icon.to_owned()
    }
}

/// What a staged turn's pill says.
pub(super) fn turn_label(turns: u8) -> &'static str {
    match turns % 4 {
        1 => "Will turn right",
        2 => "Will turn 180°",
        3 => "Will turn left",
        _ => "",
    }
}

/// The arrow a staged turn's pill leads with: the way it turns.
fn turn_icon(turns: u8) -> &'static str {
    if turns % 4 == 3 {
        egui_phosphor::regular::ARROW_COUNTER_CLOCKWISE
    } else {
        egui_phosphor::regular::ARROW_CLOCKWISE
    }
}

/// A star beside the pill of the photo PhotoSort suggests keeping, or under
/// it when the photo is too narrow for both side by side: the pill says the
/// choice, the star whose it was. Returns its rect.
fn suggested_mark(painter: &egui::Painter, slot: egui::Rect, pill: egui::Rect) -> egui::Rect {
    let galley = painter.layout_no_wrap(
        egui_phosphor::regular::STAR.to_owned(),
        medium(11.0),
        PHOTO_SUGGEST,
    );
    let size = galley.size() + egui::vec2(14.0, 6.0);
    let mut rect = Align2::RIGHT_TOP.anchor_size(pill.left_top() - egui::vec2(S1, 0.0), size);
    if rect.left() < slot.left() + S1 {
        rect = Align2::RIGHT_TOP.anchor_size(pill.right_bottom() + egui::vec2(0.0, S1), size);
    }
    painter.rect_filled(rect, R_CONTROL, PHOTO_BACKING);
    painter.galley(rect.min + egui::vec2(7.0, 3.0), galley, PHOTO_SUGGEST);
    rect
}

/// A photo slot's height over its width for one photo: portrait photos get
/// taller cells instead of dark bars beside them.
pub(super) fn slot_ratio(width: u32, height: u32, orientation: u8) -> f32 {
    if width == 0 || height == 0 {
        return 0.75;
    }
    let (w, h) = if (5..=8).contains(&orientation) {
        (height, width)
    } else {
        (width, height)
    };
    (h as f32 / w as f32).clamp(0.56, 1.5)
}

pub(super) fn size_text(bytes: u64) -> String {
    let megabytes = bytes as f64 / 1_048_576.0;
    if megabytes >= 1024.0 {
        format!("{:.1} GB", megabytes / 1024.0)
    } else {
        format!("{megabytes:.1} MB")
    }
}

impl PhotoSortApp {
    /// A photo's width over its height as a grid shows it, from its
    /// metadata, with `turns` more quarter turns. Never from its texture,
    /// so rows do not move as thumbnails arrive. Before its metadata, from
    /// the shape read ahead of its thumbnail; 4:3 until then.
    pub(super) fn photo_aspect(&self, id: MediaId, turns: u8) -> f32 {
        let (width, height, orientation) = match self.metadata.get(&id) {
            Some(m) => (m.width, m.height, m.orientation),
            None => match self.shapes.get(&id) {
                Some(&shape) => shape,
                None => return 4.0 / 3.0,
            },
        };
        super::photo_rows::aspect(width, height, orientation, turns)
    }

    /// Changes when a photo's metadata arrives or its size or orientation
    /// turns out different: what was laid out from the old one is stale.
    pub(super) fn metadata_stamp(&self) -> (usize, u64) {
        (self.metadata.len(), self.metadata_shapes)
    }

    /// A guided step's status once its analysis finishes: only the photos
    /// it could not analyze. What it found shows in the step itself, and
    /// what is staged on the Review button.
    pub(super) fn finish_step_status(&mut self, step: Step) {
        let note = self.failure_note();
        self.set_workflow_status(step, note.trim_start_matches(" · ").to_owned());
    }

    /// The photo size every grid shares: the height of its photos.
    pub(super) fn photo_size(&self) -> f32 {
        self.preferences.photo_size
    }

    /// The photo size slider every grid shows over it: small image, slider,
    /// large image. One size for every step, kept in preferences: changing
    /// it in one step changes it in all of them.
    pub(super) fn size_slider(&mut self, ui: &mut egui::Ui) {
        use egui_phosphor::regular as icon;
        ui.label(RichText::new(icon::IMAGE).size(16.0).color(colors().muted));
        let mut value = self.photo_size();
        quiet_slider(ui);
        ui.spacing_mut().slider_width = 90.0;
        ui.spacing_mut().interact_size.y = 14.0;
        let response = named(
            ui.add(
                egui::Slider::new(&mut value, crate::core::preferences::PHOTO_SIZES)
                    .show_value(false),
            ),
            egui::Role::Slider,
            "Photo size",
        )
        .on_hover_text("Photo size");
        if response.changed() {
            self.preferences.photo_size = value;
        }
        // Saved once a drag ends, not on every frame of it.
        if response.drag_stopped() || (response.changed() && !response.dragged()) {
            self.save_preferences();
        }
        ui.label(RichText::new(icon::IMAGE).size(11.0).color(colors().muted));
    }

    /// The width of the preview beside `step`'s grid, as the user left it:
    /// one for every step, or with Settings' sharing off, the step's own.
    pub(super) fn preview_width(&self, step: Step) -> Option<f32> {
        let preferences = &self.preferences;
        if preferences.same_preview_size {
            preferences.preview_width
        } else {
            preferences
                .preview_widths
                .get(&step)
                .copied()
                .or(preferences.preview_width)
        }
    }

    /// Follows a drag of the preview's left edge, `edge` from
    /// [`side_panel`], in `step`. Saved once the drag ends, not on every
    /// frame of it.
    pub(super) fn resize_preview(
        &mut self,
        step: Step,
        layout: &PanelLayout,
        edge: &egui::Response,
    ) {
        if edge.dragged() {
            let width = (layout.width - edge.drag_delta().x).clamp(NARROWEST_PANEL, layout.widest);
            let preferences = &mut self.preferences;
            if preferences.same_preview_size {
                preferences.preview_width = Some(width);
            } else {
                preferences.preview_widths.insert(step, width);
            }
        }
        if edge.drag_stopped() {
            self.save_preferences();
        }
    }
}

/// The narrowest the panel beside a grid can be.
const NARROWEST_PANEL: f32 = 360.0;

/// A grid with a panel that slides over it from the right.
pub(super) struct PanelLayout {
    /// The grid and the panel together.
    pub area: egui::Rect,
    /// The grid: its final width at once, so it reflows once per open or
    /// close, never once per frame of the slide.
    pub grid: egui::Rect,
    pub width: f32,
    /// The widest the panel can be in this area.
    pub widest: f32,
    /// How far in the panel is, 0 to 1.
    pub slide: f32,
}

/// Lays out a grid beside a panel that is `shown`, keeping room for one
/// card. `width` is the width the user left the panel at, fitted into the
/// window; without one the panel is as wide as it can be.
pub(super) fn panel_layout(
    ui: &egui::Ui,
    salt: &str,
    shown: bool,
    width: Option<f32>,
) -> PanelLayout {
    let area = ui.available_rect_before_wrap();
    let slide = ui
        .ctx()
        .animate_bool_responsive(egui::Id::unique(salt), shown);
    let widest = (area.width() - 460.0).max(NARROWEST_PANEL);
    let panel = width.unwrap_or(widest).clamp(NARROWEST_PANEL, widest);
    PanelLayout {
        area,
        grid: if shown {
            area.with_max_x(area.right() - panel - S3)
        } else {
            area
        },
        width: panel,
        widest,
        slide,
    }
}

/// The panel beside a grid, `slide` of the way in from the right edge of
/// its area, over the grid's cards while it slides out. Its left edge
/// resizes it: returns that edge, for [`PhotoSortApp::resize_preview`].
pub(super) fn side_panel(
    ui: &mut egui::Ui,
    layout: &PanelLayout,
    salt: &str,
    content: impl FnOnce(&mut egui::Ui),
) -> egui::Response {
    let (area, width) = (layout.area, layout.width);
    let rect = egui::Rect::from_min_size(
        egui::pos2(area.right() - (width + S3) * layout.slide + S3, area.top()),
        egui::vec2(width, area.height()),
    );
    ui.scope_builder(
        egui::UiBuilder::new()
            .id_salt(salt)
            .max_rect(rect)
            .layout(egui::Layout::top_down(Align::Min)),
        |ui| {
            ui.set_clip_rect(area.intersect(ui.clip_rect()));
            egui::Frame::new()
                .fill(colors().panel)
                .stroke(Stroke::new(1.0, colors().edge))
                .corner_radius(R_SURFACE)
                .inner_margin(S2 - 1.0)
                .show(ui, |ui| {
                    ui.set_min_size(ui.available_size());
                    content(ui);
                });
        },
    );
    let handle = egui::Rect::from_x_y_ranges(
        rect.left() - 4.0..=rect.left() + 2.0,
        rect.top()..=rect.bottom(),
    );
    ui.interact(handle, egui::Id::unique((salt, "resize")), Sense::drag())
        .on_hover_cursor(egui::CursorIcon::ResizeHorizontal)
}

/// Every piece of text a frame painted, one per line, for tests.
#[cfg(test)]
pub(super) fn painted_text(output: &egui::FullOutput) -> String {
    fn collect(shape: &egui::Shape, out: &mut String) {
        match shape {
            egui::Shape::Text(text) => {
                out.push_str(text.galley.text());
                out.push('\n');
            }
            egui::Shape::Vec(shapes) => shapes.iter().for_each(|s| collect(s, out)),
            _ => {}
        }
    }
    let mut out = String::new();
    for shape in &output.shapes {
        collect(&shape.shape, &mut out);
    }
    out
}

/// Checks how a frame drew a photo marked for Trash: `texture` at full
/// brightness, nothing filled over its middle afterwards, and a red edge.
#[cfg(test)]
pub(super) fn assert_trash_drawn_bright(output: &egui::FullOutput, texture: egui::TextureId) {
    fn flatten<'a>(shape: &'a egui::Shape, out: &mut Vec<&'a egui::Shape>) {
        match shape {
            egui::Shape::Vec(shapes) => shapes.iter().for_each(|s| flatten(s, out)),
            shape => out.push(shape),
        }
    }
    let mut shapes = Vec::new();
    for clipped in &output.shapes {
        flatten(&clipped.shape, &mut shapes);
    }
    let at = shapes
        .iter()
        .position(|s| matches!(s, egui::Shape::Mesh(m) if m.texture_id == texture))
        .expect("the photo was drawn");
    let egui::Shape::Mesh(mesh) = shapes[at] else {
        unreachable!()
    };
    assert!(
        mesh.vertices.iter().all(|v| v.color == Color32::WHITE),
        "the photo was tinted {:?}",
        mesh.vertices[0].color
    );
    let middle = mesh.calc_bounds().center();
    assert!(
        !shapes[at + 1..].iter().any(|s| matches!(
            s,
            egui::Shape::Rect(r) if r.fill.a() > 0 && r.rect.contains(middle)
        )),
        "something was filled over the photo"
    );
    assert!(
        shapes.iter().any(|s| matches!(
            s,
            egui::Shape::Rect(r) if r.stroke.color == colors().red && r.stroke.width >= TRASH_EDGE
        )),
        "no red edge"
    );
}

/// Draws one frame of a guided step's grid, as the workspace would.
#[cfg(test)]
pub(super) fn render_grid(app: &mut PhotoSortApp) -> String {
    render_grid_at(app, 1200.0)
}

/// `render_grid` in a window `width` wide.
#[cfg(test)]
pub(super) fn render_grid_at(app: &mut PhotoSortApp, width: f32) -> String {
    let ctx = egui::Context::default();
    theme_install(&ctx);
    app.review = false;
    let output = ctx.run_test(
        egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(width, 900.0),
            )),
            ..Default::default()
        },
        |ui| {
            egui::CentralPanel::default().show(ui, |ui| app.library(ui));
        },
    );
    painted_text(&output)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cards_reserve_lines_only_for_what_they_show() {
        let bare = CardLayout {
            photo_height: 160.0,
            breaks: Vec::new(),
            header: true,
            captions: false,
            facts: false,
        };
        // Header, the photo and padding: nothing under the photo.
        assert_eq!(bare.height(), PAD + HEADER + HEADER_GAP + 160.0 + PAD);
        // A row of untitled cards has no header.
        let untitled = CardLayout {
            header: false,
            ..bare.clone()
        };
        assert_eq!(untitled.height(), PAD + 160.0 + PAD);
        let named = CardLayout {
            captions: true,
            ..bare.clone()
        };
        assert_eq!(named.height(), bare.height() + CAPTION);
        let full = CardLayout {
            facts: true,
            ..named.clone()
        };
        assert_eq!(full.height(), bare.height() + CAPTION + FACTS);
    }

    #[test]
    fn a_card_fits_its_photos_with_the_same_padding_at_every_size() {
        // One photo to a card and two, portrait, landscape and a sliver, and
        // groups of 3, 4, 5, 18 and 40, in the grid with the preview open and
        // closed.
        let mix = |count: usize| -> Vec<f32> {
            (0..count)
                .map(|i| if i % 4 == 2 { 2.0 / 3.0 } else { 1.5 })
                .collect()
        };
        let cards = [
            vec![2.0 / 3.0],
            vec![1.5, 1.5],
            vec![0.5],
            mix(18),
            vec![0.75, 0.75],
            vec![1.5; 5],
            vec![1.5],
            mix(40),
            vec![1.5; 3],
            mix(4),
            vec![2.0 / 3.0],
        ];
        for width in [448.0, 1400.0] {
            let mut grid = CardRows::default();
            // The two portraits side by side have a choice in their header,
            // which always fits.
            let narrowest = |index: usize| if index == 4 { 190.0 } else { 0.0 };
            let inputs = cards.iter().enumerate().map(|(i, aspects)| CardInputs {
                aspects: aspects.clone(),
                facts: false,
                titled: true,
                narrowest: narrowest(i),
            });
            grid.ask("test", 1, &[cards.len()], false, inputs.collect());
            let mut groups = Vec::new();
            for size in (90..=420).step_by(10) {
                let size = size as f32;
                grid.lay_out(width, size, true, S2);
                for (_, height, row) in &grid.rows {
                    let Row::Cards(row, layout) = row else {
                        unreachable!()
                    };
                    assert_eq!(*height, layout.height());
                    for (index, (left, card)) in row.range.clone().zip(&row.tiles) {
                        let shapes = &cards[index];
                        let at = format!("card {index} at {size} in {width}");
                        let mut lines = vec![-PHOTO_GAP; layout.lines()];
                        for (side, shape) in shapes.iter().enumerate() {
                            lines[layout.line_of(side)] += shape * layout.photo_height + PHOTO_GAP;
                        }
                        let photos = lines.into_iter().fold(0.0, f32::max);
                        let fitted = (photos + 2.0 * PAD).max(narrowest(index));
                        assert!((card - fitted).abs() < 0.01, "{at}");
                        assert!(left + card <= width + 0.01, "{at}");
                        if shapes.len() < 5 {
                            // A small group always stays on one line.
                            assert!(layout.breaks.is_empty(), "{at}");
                        } else {
                            // A group follows the slider, down to no smaller
                            // than the grid's rows go, unless one photo alone
                            // fills a line.
                            let widest = shapes.iter().copied().fold(0.0, f32::max);
                            let alone = (width - 2.0 * PAD) / widest;
                            let least = (size / 1.36).min(alone - 0.01);
                            assert!(layout.photo_height >= least, "{at}");
                        }
                        if index == 3 {
                            groups.push(layout.photo_height);
                        }
                    }
                }
            }
            assert!(
                groups.windows(2).all(|pair| pair[0] <= pair[1] + 0.01),
                "{groups:?}"
            );
            assert!(groups[0] < 130.0 && groups[groups.len() - 1] >= 280.0);
        }
    }

    #[test]
    fn the_photo_size_slider_is_shared_and_saved_once_released() {
        use std::time::{Duration, Instant};
        let root = tempfile::tempdir().unwrap();
        let mut app =
            PhotoSortApp::with_runtime(Runtime::with_cache(|| {}, root.path().join("cache")), None);
        let path = root.path().join("preferences.json");
        app.preferences_path = Some(path.clone());
        assert_eq!(app.photo_size(), crate::core::preferences::PHOTO_SIZE);
        let ctx = egui::Context::default();
        theme_install(&ctx);
        ctx.enable_accesskit();
        let frame = |app: &mut PhotoSortApp, events: Vec<egui::Event>| {
            ctx.run_test(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(400.0, 100.0),
                    )),
                    events,
                    ..Default::default()
                },
                |ui| {
                    egui::CentralPanel::default().show(ui, |ui| {
                        ui.horizontal(|ui| app.size_slider(ui));
                    });
                },
            )
        };
        let output = frame(&mut app, vec![]);
        let slider = output
            .platform_output
            .accesskit_update
            .unwrap()
            .nodes
            .into_iter()
            .map(|(_, node)| node)
            .find(|node| node.role() == egui::accesskit::Role::Slider)
            .unwrap();
        assert_eq!(slider.label(), Some("Photo size"));
        assert_eq!(
            slider.numeric_value(),
            Some(f64::from(crate::core::preferences::PHOTO_SIZE))
        );
        let bounds = slider.bounds().unwrap();
        let end = egui::pos2(
            bounds.x1 as f32 - 1.0,
            ((bounds.y0 + bounds.y1) / 2.0) as f32,
        );
        let press = |pressed| egui::Event::PointerButton {
            pos: end,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        frame(&mut app, vec![egui::Event::PointerMoved(end), press(true)]);
        let largest = *crate::core::preferences::PHOTO_SIZES.end();
        assert_eq!(app.preferences.photo_size, largest);
        // Not saved while the pointer is down ...
        assert!(!path.exists());
        frame(&mut app, vec![press(false)]);
        frame(&mut app, vec![]);
        // ... and saved once it is released, for the next launch.
        let until = Instant::now() + Duration::from_secs(10);
        loop {
            // A missing file loads as the defaults.
            if path.exists()
                && let Ok(saved) = crate::core::preferences::Preferences::load(&path)
            {
                assert_eq!(saved.photo_size, largest);
                break;
            }
            assert!(Instant::now() < until, "the photo size was never saved");
            std::thread::sleep(Duration::from_millis(5));
        }
        app.runtime.shutdown();
    }
}
