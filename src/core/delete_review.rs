//! Easy Delete decisions, independent of presentation and shared with file planning.
//!
//! A suggestion is the default decision: once per photo, its suggested Trash
//! marks are staged in the shared decisions, which Review changes shows and
//! applies. The user changes only the ones they disagree with; each card can
//! go back to its suggestion.
use super::catalog::KeepOrder;
use super::eyes::{self, Blink};
use super::faces::EyeState;
use super::model::{Decision, MediaId, update_trash};
use super::near_duplicates::batch::{Keeper, Kind};
use super::pick_review::{Accepted, Review as PickReview};
use super::text::TO_TRASH;
use std::collections::{HashMap, HashSet};

#[derive(
    Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, serde::Serialize, serde::Deserialize,
)]
pub enum Category {
    Exact,
    /// One shot saved as a JPEG and a HEIC.
    Formats,
    /// One shot saved as a RAW and a JPEG, by their names.
    RawJpeg,
    Near,
    /// Someone's eyes are closed: with a better shot of the same moment, a
    /// Trash suggestion; without one, kept, for information.
    EyesClosed,
    Blur,
    Dark,
    Bright,
}
impl Category {
    pub const ALL: [Self; 8] = [
        Self::Exact,
        Self::Formats,
        Self::RawJpeg,
        Self::Near,
        Self::EyesClosed,
        Self::Blur,
        Self::Dark,
        Self::Bright,
    ];
    /// The group's tab.
    pub fn title(self) -> &'static str {
        match self {
            Self::Exact => "Exact copies",
            Self::Formats => "Two formats",
            Self::RawJpeg => "RAW + JPEG",
            Self::Near => "Near-duplicates",
            Self::EyesClosed => "Eyes closed",
            Self::Blur => "Blurry",
            Self::Dark => "Too dark",
            Self::Bright => "Too bright",
        }
    }
    /// What the group is, in a few words.
    pub fn heading(self) -> &'static str {
        match self {
            Self::Formats => "Same photo, two formats",
            Self::RawJpeg => "Same photo, RAW + JPEG",
            other => other.title(),
        }
    }
    /// One shot saved as two files: neither is worse, so nothing is
    /// suggested and the user picks which to keep.
    pub fn is_choice(self) -> bool {
        matches!(self, Self::Formats | Self::RawJpeg)
    }
}

/// Which file of one shot saved as two to keep.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum FormatChoice {
    Both,
    Subject,
    Companion,
}
impl FormatChoice {
    /// The choices in the order a group shows them: the better quality
    /// first, HEIC or RAW, then the JPEG.
    pub fn of(category: Category) -> [Self; 3] {
        if category == Category::RawJpeg {
            [Self::Both, Self::Subject, Self::Companion]
        } else {
            [Self::Both, Self::Companion, Self::Subject]
        }
    }
    /// Keep flags for (subject, companion).
    pub fn keeps(self) -> [bool; 2] {
        [self != Self::Companion, self != Self::Subject]
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    /// The suggested discard; for two formats, the JPEG. For RAW + JPEG, the
    /// RAW: it is the subject of no other card, so the JPEG can have one.
    pub subject: MediaId,
    /// The suggested keeper; for two formats, the HEIC. For RAW + JPEG, the
    /// JPEG (or the HEIC, PNG... of that name).
    pub companion: Option<MediaId>,
    pub category: Category,
    /// A few words on the card, such as "Sharper kept".
    pub tag: String,
    /// The full explanation, in the tag's tooltip.
    pub reason: String,
    /// Why the suggested keeper is the one to keep, shown when the pointer
    /// is over its Suggested mark. Empty when no single photo is suggested.
    pub keep_why: String,
    /// For closed eyes: where the eyes are in each photo, to show zoomed.
    pub eyes: Vec<EyeCrop>,
    /// More photos that share the subject's suggestion, each on the card:
    /// the other closed-eyes shots of a moment with one better shot, such as
    /// an identical copy or the next frame of a burst. Also the RAW of the
    /// subject's name, when it has the same problem.
    pub extra: Vec<MediaId>,
}
/// The eyes of one person in one photo of a card.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct EyeCrop {
    pub id: MediaId,
    /// Normalized `[left, top, right, bottom]` in the shown photo.
    pub rect: [f32; 4],
    pub closed: bool,
}
impl Entry {
    /// Closed eyes with no better shot: kept, and shown for information.
    pub fn informational(&self) -> bool {
        self.category == Category::EyesClosed && self.companion.is_none()
    }
    /// Every photo of the card, each with its own decision: the subject,
    /// the other photos that share its suggestion, then the companion.
    pub fn candidates(&self) -> Vec<MediaId> {
        std::iter::once(self.subject)
            .chain(self.extra.iter().copied())
            .chain(self.companion.filter(|id| *id != self.subject))
            .collect()
    }
    /// The suggested Keep flag of each candidate. Two formats of one shot
    /// keep both: neither is worse, and which to drop is a preference. A
    /// closed-eyes shot with no better one is kept: it may be the only one.
    pub fn suggestion(&self) -> Vec<bool> {
        self.candidates()
            .iter()
            .map(|id| {
                self.category.is_choice()
                    || self.informational()
                    || (*id != self.subject && !self.extra.contains(id))
            })
            .collect()
    }
}

fn kept(decisions: &HashMap<MediaId, Decision>, id: MediaId) -> bool {
    !decisions.get(&id).is_some_and(|d| d.rejected)
}

#[derive(Default)]
pub struct Review {
    entries: Vec<Entry>,
    index: HashMap<MediaId, usize>,
    /// The RAWs beside each photo of a RAW + JPEG pair.
    raws: HashMap<MediaId, Vec<MediaId>>,
    /// The photo beside each RAW of a RAW + JPEG pair.
    photo_of: HashMap<MediaId, MediaId>,
    /// The photos on a card that keeps no other photo instead of them, such
    /// as a blurry one.
    alone: HashSet<MediaId>,
    /// Every set of identical files, and the set each file is in.
    copies: Vec<Vec<MediaId>>,
    copies_of: HashMap<MediaId, usize>,
    /// Photos whose suggestion was staged once; see `Session::suggested`.
    suggested: HashSet<MediaId>,
    /// The stamp of the last change to the review itself.
    revision: u64,
}
impl Review {
    pub fn entries(&self) -> &[Entry] {
        &self.entries
    }
    /// Changes whenever the review does, never with the decisions: what
    /// was worked out from its cards stays good while this is the same.
    pub fn revision(&self) -> u64 {
        self.revision
    }
    pub fn entry(&self, id: MediaId) -> Option<&Entry> {
        self.index.get(&id).map(|i| &self.entries[*i])
    }
    /// The caller supplies category/capture ordering.
    pub fn replace(&mut self, entries: Vec<Entry>) {
        self.index = entries
            .iter()
            .enumerate()
            .map(|(i, e)| (e.subject, i))
            .collect();
        self.raws.clear();
        self.photo_of.clear();
        self.alone = entries
            .iter()
            .filter(|e| e.companion.is_none())
            .flat_map(Entry::candidates)
            .collect();
        for pair in entries.iter().filter(|e| e.category == Category::RawJpeg) {
            if let Some(photo) = pair.companion {
                self.raws.entry(photo).or_default().push(pair.subject);
                self.photo_of.insert(pair.subject, photo);
            }
        }
        self.entries = entries;
        self.revision = super::revision::next();
    }
    /// The sets of identical files of the folder, also those on no card.
    pub fn set_copies(&mut self, copies: Vec<Vec<MediaId>>) {
        self.copies_of = copies
            .iter()
            .enumerate()
            .flat_map(|(set, ids)| ids.iter().map(move |id| (*id, set)))
            .collect();
        self.copies = copies;
        self.revision = super::revision::next();
    }
    /// Whether a photo is the last one left of itself once those `gone` go:
    /// all its identical copies go, or, with none, every other file of its
    /// RAW + JPEG pair and one of them was marked before. The files of a
    /// pair that nobody marked may still go together, all blurry say.
    fn last_left(
        &self,
        id: MediaId,
        decisions: &HashMap<MediaId, Decision>,
        gone: impl Fn(MediaId) -> bool,
    ) -> bool {
        if let Some(set) = self.copies_of.get(&id) {
            return self.copies[*set]
                .iter()
                .all(|copy| *copy == id || gone(*copy));
        }
        // One photo, and the RAWs beside it: there can be two.
        let photo = self.photo_of.get(&id).copied().unwrap_or(id);
        let raws = self.raws.get(&photo).into_iter().flatten().copied();
        let beside = raws.chain([photo]).filter(|other| *other != id);
        beside.clone().any(|other| !kept(decisions, other)) && beside.clone().all(gone)
    }
    /// The photos of a card whose Trash suggestion is held back because each
    /// is the last one left of itself. None where the card's own photo to
    /// keep stays: that one is kept instead.
    pub fn held_last(&self, id: MediaId, decisions: &HashMap<MediaId, Decision>) -> Vec<MediaId> {
        let gone = |other| !kept(decisions, other);
        let entry = self
            .entry(id)
            .filter(|e| e.companion.is_none_or(|keeper| !kept(decisions, keeper)));
        entry.map_or_else(Vec::new, |e| {
            self.suggestion(e, decisions)
                .into_iter()
                .filter(|(id, keep)| !keep && kept(decisions, *id))
                .filter(|(id, _)| self.last_left(*id, decisions, gone))
                .map(|(id, _)| id)
                .collect()
        })
    }
    /// Takes the Trash marks out of `marks` that would leave nothing of a
    /// photo. A card with a photo to keep has that one instead, so only the
    /// others are held back.
    fn spare(&self, decisions: &HashMap<MediaId, Decision>, marks: &mut Vec<(MediaId, bool)>) {
        let back: HashSet<MediaId> = marks
            .iter()
            .filter_map(|(id, trash)| (!trash).then_some(*id))
            .collect();
        let mut going: HashSet<MediaId> = marks
            .iter()
            .filter_map(|(id, trash)| (*trash && !self.alone.contains(id)).then_some(*id))
            .collect();
        marks.retain(|(id, trash)| {
            let gone = |other: MediaId| {
                going.contains(&other) || (!kept(decisions, other) && !back.contains(&other))
            };
            if !trash || !self.alone.contains(id) {
                return true;
            }
            if self.last_left(*id, decisions, gone) {
                return false;
            }
            going.insert(*id);
            true
        });
    }
    pub fn suggested(&self) -> &HashSet<MediaId> {
        &self.suggested
    }
    pub fn restore_suggested(&mut self, ids: HashSet<MediaId>) {
        self.suggested = ids;
        self.revision = super::revision::next();
    }
    /// Stages the suggested Trash marks of photos seen for the first time.
    /// Never unmarks anything, and never repeats for a photo: a later
    /// analysis leaves the user's choices alone. A card whose suggested
    /// keeper is already marked for Trash (by Pick Best or by hand) is left
    /// as it is, so both photos never go to Trash on their own. Returns the
    /// photos marked.
    pub fn stage_new_suggestions(
        &mut self,
        decisions: &mut HashMap<MediaId, Decision>,
    ) -> Vec<MediaId> {
        self.stage_new_suggestions_sparing(&Default::default(), &HashSet::new(), decisions)
    }
    /// As `stage_new_suggestions`, beside Pick Best's groups: a photo that
    /// is the last one still kept of its group is not marked, so a whole
    /// group never goes to Trash on its own. Its card stays as it is. So
    /// does a photo chosen by hand, and the last of a photo's identical
    /// copies or of its RAW + JPEG pair.
    pub fn stage_new_suggestions_sparing(
        &mut self,
        groups: &PickReview,
        by_hand: &HashSet<MediaId>,
        decisions: &mut HashMap<MediaId, Decision>,
    ) -> Vec<MediaId> {
        let mut marks = Vec::new();
        // A RAW + JPEG pair suggests nothing, and its JPEG may still have a
        // suggestion of its own.
        let suggesting = |e: &&Entry| e.category != Category::RawJpeg;
        let cards: Vec<_> = self
            .entries
            .iter()
            .filter(suggesting)
            .map(|e| (e.companion, self.suggestion(e, decisions)))
            .collect();
        for (keeper, suggestion) in cards {
            let keeper_kept = keeper.is_none_or(|id| kept(decisions, id));
            for (id, keep) in suggestion {
                if self.suggested.insert(id) && !keep && keeper_kept && !by_hand.contains(&id) {
                    marks.push((id, true));
                }
            }
        }
        groups.spare(decisions, &mut marks);
        self.spare(decisions, &mut marks);
        update_trash(decisions, marks.iter().copied());
        self.revision = super::revision::next();
        marks.into_iter().map(|(id, _)| id).collect()
    }
    pub fn keeps(decisions: &HashMap<MediaId, Decision>, candidate: MediaId) -> bool {
        kept(decisions, candidate)
    }
    /// Whether anything on a card was decided: a photo of it is marked for
    /// Trash, or one was chosen by hand. An undecided card shows no Keep or
    /// Trash, only its suggestion, and changes nothing on disk.
    pub fn decided(
        &self,
        id: MediaId,
        decisions: &HashMap<MediaId, Decision>,
        by_hand: &HashSet<MediaId>,
    ) -> bool {
        self.entry(id).is_some_and(|e| {
            e.candidates().iter().any(|id| !kept(decisions, *id))
                || Self::chosen_by_hand(e, decisions, by_hand)
        })
    }
    /// Whether a card suggests sending a photo to Trash. Two formats of one
    /// shot, and a closed-eyes shot with no better one, suggest keeping all.
    pub fn suggests_trash(&self, id: MediaId) -> bool {
        self.entry(id)
            .is_some_and(|e| e.suggestion().iter().any(|keep| !keep))
    }
    /// Each photo of a card and whether the card suggests keeping it, as
    /// things are now. The RAW beside an identical copy goes with the copy
    /// only while the RAW beside the photo to keep stays.
    pub fn suggestion(
        &self,
        entry: &Entry,
        decisions: &HashMap<MediaId, Decision>,
    ) -> Vec<(MediaId, bool)> {
        let twins = entry
            .companion
            .filter(|_| entry.category == Category::Exact)
            .and_then(|keeper| self.raws.get(&keeper));
        let raw_goes = twins.is_some_and(|raws| raws.iter().any(|raw| !kept(decisions, *raw)));
        entry
            .candidates()
            .into_iter()
            .zip(entry.suggestion())
            .map(|(id, keep)| (id, keep || (raw_goes && entry.extra.contains(&id))))
            .collect()
    }
    pub fn changed(&self, id: MediaId, decisions: &HashMap<MediaId, Decision>) -> bool {
        self.entry(id).is_some_and(|e| {
            self.suggestion(e, decisions)
                .into_iter()
                .any(|(id, keep)| kept(decisions, id) != keep)
        })
    }
    /// Whether a photo of a card was chosen by hand. The suggested keeper
    /// kept by hand, on its RAW + JPEG pair say, is what the card suggests:
    /// it leaves the other photo undecided.
    fn chosen_by_hand(
        entry: &Entry,
        decisions: &HashMap<MediaId, Decision>,
        by_hand: &HashSet<MediaId>,
    ) -> bool {
        let agrees = |id: &MediaId| {
            !entry.category.is_choice() && entry.companion == Some(*id) && kept(decisions, *id)
        };
        entry
            .candidates()
            .iter()
            .any(|id| by_hand.contains(id) && !agrees(id))
    }
    pub fn toggle(
        &self,
        id: MediaId,
        candidate: MediaId,
        decisions: &mut HashMap<MediaId, Decision>,
    ) {
        if self
            .entry(id)
            .is_some_and(|e| e.candidates().contains(&candidate))
        {
            update_trash(decisions, [(candidate, kept(decisions, candidate))]);
        }
    }
    /// Puts each card back to its suggestion.
    pub fn accept(&self, ids: &[MediaId], decisions: &mut HashMap<MediaId, Decision>) {
        let marks: Vec<_> = ids
            .iter()
            .filter_map(|id| self.entry(*id))
            .flat_map(|e| self.suggestion(e, decisions))
            .map(|(id, keep)| (id, !keep))
            .collect();
        update_trash(decisions, marks);
    }
    /// Accept all: every card of these that nobody decided by hand takes its
    /// suggestion; a card with a choice made by hand stays as it is. No card
    /// of several photos and no Pick Best group is left with no photo kept:
    /// a photo that would be the last one to go to Trash is left as it is.
    /// So is the last of a photo's identical copies or of its RAW + JPEG
    /// pair. Returns the photos changed, and the cards.
    pub fn accept_sparing(
        &self,
        ids: &[MediaId],
        groups: &PickReview,
        decisions: &mut HashMap<MediaId, Decision>,
        by_hand: &HashSet<MediaId>,
    ) -> Accepted {
        let cards: Vec<Vec<(MediaId, bool)>> = ids
            .iter()
            .filter_map(|id| self.entry(*id))
            .map(|entry| self.undecided_marks(entry, decisions, by_hand))
            .collect();
        let mut marks: Vec<(MediaId, bool)> = cards.iter().flatten().copied().collect();
        groups.spare(decisions, &mut marks);
        self.spare(decisions, &mut marks);
        update_trash(decisions, marks.iter().copied());
        // A card counts when a mark of it is left after sparing.
        let left: HashSet<(MediaId, bool)> = marks.iter().copied().collect();
        let suggestions = cards
            .iter()
            .filter(|card| card.iter().any(|mark| left.contains(mark)))
            .count();
        // A better shot can be on two cards: it is counted once.
        let mut seen = HashSet::new();
        Accepted {
            photos: marks
                .into_iter()
                .map(|(id, _)| id)
                .filter(|id| seen.insert(*id))
                .collect(),
            suggestions,
        }
    }
    /// What Accept all sets on one card: the suggestion of each photo that
    /// differs from it, unless a photo of the card was decided by hand. On a
    /// card with a photo to keep, none goes to Trash where that would leave
    /// no photo of it kept.
    fn undecided_marks(
        &self,
        entry: &Entry,
        decisions: &HashMap<MediaId, Decision>,
        by_hand: &HashSet<MediaId>,
    ) -> Vec<(MediaId, bool)> {
        // A card the user has started on stays as it is, and a RAW + JPEG
        // pair is only ever chosen by hand.
        if entry.category == Category::RawJpeg || Self::chosen_by_hand(entry, decisions, by_hand) {
            return Vec::new();
        }
        let mut marks: Vec<(MediaId, bool)> = self
            .suggestion(entry, decisions)
            .into_iter()
            .filter(|(id, keep)| kept(decisions, *id) != *keep)
            .map(|(id, keep)| (id, !keep))
            .collect();
        let goes = |id: &MediaId| {
            marks
                .iter()
                .find(|(marked, _)| marked == id)
                .map_or(!kept(decisions, *id), |(_, trash)| *trash)
        };
        if entry.companion.is_some() && entry.candidates().iter().all(goes) {
            marks.retain(|(_, trash)| !trash);
        }
        self.spare(decisions, &mut marks);
        marks
    }
    /// The photos of a card whose Trash suggestion is held back: each is
    /// in `last_kept`, the last photos still kept of their Pick Best groups.
    pub fn held(&self, id: MediaId, last_kept: &HashSet<MediaId>) -> Vec<MediaId> {
        self.entry(id).map_or_else(Vec::new, |e| {
            e.candidates()
                .into_iter()
                .zip(e.suggestion())
                .filter(|(id, keep)| !keep && last_kept.contains(id))
                .map(|(id, _)| id)
                .collect()
        })
    }
    /// Whether Accept all would change a card: a photo not decided by hand
    /// differs from its suggestion, by more than the photos held back.
    pub fn pending(
        &self,
        id: MediaId,
        decisions: &HashMap<MediaId, Decision>,
        last_kept: &HashSet<MediaId>,
        by_hand: &HashSet<MediaId>,
    ) -> bool {
        self.entry(id).is_some_and(|e| {
            self.undecided_marks(e, decisions, by_hand)
                .iter()
                .any(|(id, trash)| !trash || !last_kept.contains(id))
        })
    }
    /// How many of these cards differ from their suggestion.
    pub fn changed_count(&self, ids: &[MediaId], decisions: &HashMap<MediaId, Decision>) -> usize {
        ids.iter()
            .filter(|id| self.changed(**id, decisions))
            .count()
    }
    /// Applies one choice to every card among `ids` with two files of one
    /// shot.
    pub fn choose_formats(
        &self,
        ids: &[MediaId],
        choice: FormatChoice,
        decisions: &mut HashMap<MediaId, Decision>,
    ) {
        let marks: Vec<_> = self
            .format_pairs(ids)
            .flat_map(|(_, pair)| pair.into_iter().zip(choice.keeps()))
            .map(|(id, keep)| (id, !keep))
            .collect();
        update_trash(decisions, marks);
    }
    /// The choice every card among `ids` shares, if they agree.
    pub fn format_choice(
        &self,
        ids: &[MediaId],
        decisions: &HashMap<MediaId, Decision>,
    ) -> Option<FormatChoice> {
        let mut choices = self.format_pairs(ids).map(|(entry, pair)| {
            let keeps = pair.map(|id| kept(decisions, id));
            FormatChoice::of(entry.category)
                .into_iter()
                .find(|c| c.keeps() == keeps)
        });
        let first = choices.next()??;
        choices.all(|c| c == Some(first)).then_some(first)
    }
    fn format_pairs<'a>(
        &'a self,
        ids: &'a [MediaId],
    ) -> impl Iterator<Item = (&'a Entry, [MediaId; 2])> + 'a {
        ids.iter()
            .filter_map(|id| self.entry(*id))
            .filter(|e| e.category.is_choice())
            .filter_map(|e| Some((e, [e.subject, e.companion?])))
    }
}

/// A card for every RAW with a photo of its name beside it, from the file
/// names alone: no analysis is needed.
fn raw_entries(media: &[super::model::Media]) -> Vec<Entry> {
    super::catalog::raw_pairs(media.iter())
        .into_iter()
        .map(|(raw, photo)| {
            let format = super::near_duplicates::formats::title(&photo.path);
            Entry {
                subject: raw,
                companion: Some(photo.id),
                category: Category::RawJpeg,
                tag: format!("RAW + {format}"),
                reason: format!(
                    "The same photo saved as RAW and {format}: both files have the same name."
                ),
                keep_why: String::new(),
                eyes: Vec::new(),
                extra: Vec::new(),
            }
        })
        .collect()
}

/// Of two identical files, the one that comes first by `order` stays.
pub fn keep_originals(
    pairs: &mut [super::near_duplicates::batch::Pair],
    order: impl Fn(MediaId) -> Option<KeepOrder>,
) {
    for pair in pairs.iter_mut().filter(|pair| pair.kind == Kind::Exact) {
        let (Some(mut keep), Some(mut discard)) = (order(pair.keep), order(pair.discard)) else {
            continue;
        };
        if discard < keep {
            std::mem::swap(&mut pair.discard, &mut pair.keep);
            std::mem::swap(&mut discard, &mut keep);
        }
        pair.keeper = if keep.0 != discard.0 {
            Keeper::Xmp
        } else if keep.1 != discard.1 {
            Keeper::Paired
        } else if keep.2 != discard.2 {
            Keeper::ShorterName
        } else {
            Keeper::First
        };
    }
}

/// Adapt the application's existing analysis output; never scan or decode here.
pub fn from_analysis(
    media: &[super::model::Media],
    analysis: &HashMap<MediaId, super::analysis::Analysis>,
    metadata: &HashMap<MediaId, super::model::Metadata>,
    pairs: &[super::near_duplicates::batch::Pair],
    blinks: &[Blink],
) -> Vec<Entry> {
    let mut entries = Vec::new();
    let present: HashSet<_> = media.iter().map(|m| m.id).collect();
    // A RAW with a JPEG beside it has a card for the pair. What it shows is
    // said on its JPEG's card, below.
    let raw_pairs = raw_entries(media);
    let raws: HashSet<MediaId> = raw_pairs.iter().map(|e| e.subject).collect();
    let raw_copies = pairs
        .iter()
        .filter(|p| p.kind == Kind::Exact && p.assessment.accepted());
    let raw_copies: HashSet<[MediaId; 2]> = raw_copies
        .flat_map(|p| [[p.discard, p.keep], [p.keep, p.discard]])
        .collect();
    let pairs: Vec<_> = pairs
        .iter()
        .filter(|pair| !raws.contains(&pair.discard))
        .cloned()
        .collect();
    // Closed eyes and near-duplicates are found by comparing shots: there the
    // JPEG is compared and its RAW is not.
    let blinks: Vec<Blink> = blinks
        .iter()
        .filter(|blink| !raws.contains(&blink.frame.id))
        .cloned()
        .map(|mut blink| {
            blink.others.retain(|other| !raws.contains(&other.id));
            blink
        })
        .collect();
    for item in media.iter().filter(|m| !raws.contains(&m.id)) {
        let Some(a) = analysis.get(&item.id) else {
            continue;
        };
        if let Some(issue) = a.issues.first() {
            let Some(category) = problem(a) else {
                continue;
            };
            entries.push(Entry {
                subject: item.id,
                companion: None,
                category,
                tag: category.title().into(),
                keep_why: String::new(),
                eyes: Vec::new(),
                extra: Vec::new(),
                reason: match a.shake.filter(|_| issue == "Motion blurred") {
                    Some(shake) => format!(
                        "{issue}: sharpness {:.1} along the blur but {:.1} across it, brightness {:.1}/255. PhotoSort suggests moving it {TO_TRASH}.",
                        a.sharpness, shake.sharpness, a.brightness
                    ),
                    None => format!(
                        "{issue}: sharpness {:.1}, brightness {:.1}/255. PhotoSort suggests moving it {TO_TRASH}.",
                        a.sharpness, a.brightness
                    ),
                },
            });
        }
    }
    for pair in &pairs {
        if !(pair.kind == Kind::Formats || pair.assessment.accepted())
            || pair.discard == pair.keep
            || !present.contains(&pair.discard)
            || !present.contains(&pair.keep)
            || [pair.discard, pair.keep]
                .iter()
                .any(|id| !analysis.contains_key(id))
        {
            continue;
        }
        // A pair outranks a single-photo issue for either member: comparing the
        // two is the more useful review, and the keeper is already the better
        // one. Say so instead of hiding the duplicate behind the issue.
        let keep_why = match (pair.kind, pair.keeper) {
            (Kind::Formats, _) => "",
            (Kind::Exact, Keeper::Xmp) => {
                "The two files are identical, but this one has an XMP file, which can hold stars and edits."
            }
            (Kind::Exact, Keeper::Paired) => {
                "The two files are identical, but this one has its RAW or JPEG beside it."
            }
            (Kind::Exact, Keeper::ShorterName) => {
                "The two files are identical. This one has the shorter name, so it is more likely the original."
            }
            (Kind::Exact, _) => {
                "The two files are identical, so either can go. This one keeps its place in the library."
            }
            (Kind::Near, Keeper::FullSize) => {
                "The other photo is a smaller copy of this one, so this one holds more detail."
            }
            (Kind::Near, Keeper::Sharper) => "It is the sharper photo of the two.",
            (Kind::Near, Keeper::MoreMetadata) => {
                "Both are equally sharp, and this one carries more metadata, such as camera settings and location."
            }
            (Kind::Near, Keeper::LargerFile) => {
                "Both are equally sharp, and this one is the larger file, so it holds more detail."
            }
            (Kind::Near, _) => {
                "Nothing tells the two apart, so PhotoSort keeps the one that comes first in the library."
            }
        };
        let (category, tag) = match (pair.kind, pair.keeper) {
            (Kind::Exact, _) => (Category::Exact, "Identical copy"),
            (Kind::Formats, _) => (Category::Formats, "JPEG + HEIC"),
            (Kind::Near, Keeper::FullSize) => (Category::Near, "Full size kept"),
            (Kind::Near, Keeper::Sharper) => (Category::Near, "Sharper kept"),
            (Kind::Near, Keeper::MoreMetadata) => (Category::Near, "Fuller metadata kept"),
            (Kind::Near, Keeper::LargerFile) => (Category::Near, "Larger file kept"),
            (Kind::Near, _) => (Category::Near, "Near-duplicate"),
        };
        let mut reason = pair.reason.replace(" · ", ". ");
        reason.push('.');
        if category != Category::Formats {
            for (role, id) in [("suggested discard", pair.discard), ("keeper", pair.keep)] {
                if let Some(issue) = analysis[&id].issues.first() {
                    reason.push_str(&format!(" The {role} is also {}.", issue.to_lowercase()));
                }
            }
        }
        entries.push(Entry {
            subject: pair.discard,
            companion: Some(pair.keep),
            category,
            tag: tag.into(),
            reason: sentences(&reason),
            keep_why: keep_why.into(),
            eyes: Vec::new(),
            extra: Vec::new(),
        });
    }
    entries.extend(eyes_entries(media, analysis, &pairs, &blinks));
    let order: HashMap<_, _> = media
        .iter()
        .map(|m| (m.id, super::dates::capture_order(m, metadata.get(&m.id))))
        .collect();
    // Choose ownership before capture sorting so metadata updates cannot
    // transfer a pending decision to the other image in the pair. Each photo
    // belongs to one card, the first by precedence, with one exception: the
    // better shot of an Eyes closed card, kept there, may also be kept on one
    // more card of its own (its identical copy, its other format) and be the
    // better shot of other Eyes closed cards. A card that would show a photo
    // a second time otherwise is dropped, so a photo never gets two
    // suggestions and Trash comes from one card only.
    entries.sort_by_key(precedence);
    // Each photo's card count and whether it is an Eyes closed keeper.
    let mut owned: HashMap<MediaId, (usize, bool)> = HashMap::new();
    entries.retain(|e| {
        let better = e.category == Category::EyesClosed && e.companion.is_some();
        let suggestion: Vec<_> = e.candidates().into_iter().zip(e.suggestion()).collect();
        let fits = suggestion.iter().all(|(id, keep)| match owned.get(id) {
            None => true,
            // Another Eyes closed card with the same better shot.
            Some((_, true)) if better && e.companion == Some(*id) => true,
            // The better shot, kept on one card of its own as well.
            Some((1, true)) => *keep && !better && !e.informational(),
            _ => false,
        });
        if fits {
            for (id, _) in suggestion {
                let keeper = better && e.companion == Some(id);
                let slot = owned.entry(id).or_insert((0, false));
                slot.0 += 1;
                slot.1 |= keeper;
            }
        }
        fits
    });
    // A RAW with the problem of its JPEG, or a copy like it, is on that card
    // too: Trash only takes the files a card shows. Not a RAW another card
    // keeps, nor one with an identical copy: that is no reason to lose both.
    let copied: HashSet<MediaId> = raw_copies.iter().map(|[raw, _]| *raw).collect();
    let mut raws_of: HashMap<MediaId, Vec<MediaId>> = HashMap::new();
    for pair in &raw_pairs {
        if let Some(photo) = pair.companion {
            raws_of.entry(photo).or_default().push(pair.subject);
        }
    }
    for entry in &mut entries {
        let none = Vec::new();
        let beside = |id: &MediaId| raws_of.get(id).unwrap_or(&none);
        let same = |raw: &&MediaId| match (entry.category, &entry.companion) {
            (Category::Exact, Some(keep)) => {
                let mut kept = beside(keep).iter();
                kept.any(|other| raw_copies.contains(&[**raw, *other]))
            }
            (Category::Blur | Category::Dark | Category::Bright, _) => {
                !copied.contains(raw) && analysis.get(raw).and_then(problem) == Some(entry.category)
            }
            _ => false,
        };
        let found: Vec<MediaId> = beside(&entry.subject)
            .iter()
            .filter(|raw| !owned.contains_key(raw))
            .filter(same)
            .copied()
            .collect();
        entry.extra.extend(found);
    }
    // Beside the others: a blurry JPEG has its own card and its pair's.
    entries.extend(raw_pairs);
    entries.sort_by(|a, b| {
        a.category
            .cmp(&b.category)
            .then_with(|| order[&a.subject].cmp(&order[&b.subject]))
    });
    entries
}

/// The single-photo group an analysis puts a photo in, if any.
fn problem(analysis: &super::analysis::Analysis) -> Option<Category> {
    match analysis.issues.first()?.as_str() {
        "Very dark" => Some(Category::Dark),
        "Possibly soft" | "Motion blurred" => Some(Category::Blur),
        "Overexposed" => Some(Category::Bright),
        _ => None,
    }
}

/// Which card keeps a photo shared by several. A closed-eyes shot with a
/// better shot of the same moment goes first: its exact copy, its other
/// format or its near-duplicate shows the same closed eyes, so each gets its
/// own Eyes closed card and goes to Trash for the better shot. Copies and
/// formats come next (they are certain), then near-duplicates, then single
/// problem photos. A closed-eyes shot with no better shot is only a note,
/// shown when no other card has the photo.
fn precedence(entry: &Entry) -> u8 {
    match entry.category {
        Category::EyesClosed if entry.companion.is_some() => 0,
        Category::Exact => 1,
        Category::Formats | Category::RawJpeg => 2,
        Category::Near => 3,
        Category::Blur | Category::Dark | Category::Bright => 4,
        Category::EyesClosed => 5,
    }
}

/// A closed-eyes shot, with its better shot and the people matched in both.
type Choice<'a> = (
    &'a eyes::Frame,
    Option<(&'a eyes::Frame, Vec<(usize, usize)>)>,
);

/// The most closed-eyes shots on one card, beside their better shot.
const MAX_SHOTS: usize = 3;

/// The most people whose eyes a card shows zoomed.
const EYE_CROPS: usize = 3;

/// Cards for photos with closed eyes. A better shot is another photo of the
/// moment with the same people where everyone whose eyes were closed has
/// them open and nobody is worse off (`eyes::better_shot`). It must not be a
/// photo another card suggests moving to Trash for a reason the eyes do not
/// outrank: a blurry, dark or bright photo, or the copy of an identical pair
/// (its twin is the same shot and is preferred). The keeper of a pair is
/// preferred over its discard, then the closest in time.
///
/// One card per better shot: every closed-eyes shot that chose it, such as
/// an identical copy or the next frame of a burst, is shown together with it
/// instead of repeating the better shot on a card each. A closed-eyes shot
/// with no better shot gets a card of its own that keeps it.
fn eyes_entries(
    media: &[super::model::Media],
    analysis: &HashMap<MediaId, super::analysis::Analysis>,
    pairs: &[super::near_duplicates::batch::Pair],
    blinks: &[Blink],
) -> Vec<Entry> {
    let names: HashMap<_, _> = media.iter().map(|m| (m.id, m.name())).collect();
    let issue = |id: &MediaId| {
        analysis.get(id).is_none_or(|a| {
            a.issues.first().is_some_and(|i| {
                matches!(
                    i.as_str(),
                    "Very dark" | "Possibly soft" | "Motion blurred" | "Overexposed"
                )
            })
        })
    };
    let accepted = || {
        pairs
            .iter()
            .filter(|p| p.kind == Kind::Formats || p.assessment.accepted())
    };
    let discards: HashSet<MediaId> = accepted().map(|p| p.discard).collect();
    let copies: HashSet<MediaId> = accepted()
        .filter(|p| p.kind == Kind::Exact)
        .map(|p| p.discard)
        .collect();
    let exact: HashSet<(MediaId, MediaId)> = accepted()
        .filter(|p| p.kind == Kind::Exact)
        .map(|p| (p.discard, p.keep))
        .collect();
    let identical = |a: MediaId, b: MediaId| exact.contains(&(a, b)) || exact.contains(&(b, a));
    // Each closed-eyes shot with its better shot, if any.
    let mut chosen: Vec<Choice> = Vec::new();
    for blink in blinks {
        let shot = &blink.frame;
        if !names.contains_key(&shot.id)
            || !analysis.contains_key(&shot.id)
            || !shot.people.iter().any(|p| p.state == EyeState::Closed)
        {
            continue;
        }
        let better = blink
            .others
            .iter()
            .filter(|o| {
                o.id != shot.id
                    && names.contains_key(&o.id)
                    && !issue(&o.id)
                    && !copies.contains(&o.id)
            })
            .filter_map(|o| Some((o, eyes::better_shot(&shot.people, &o.people)?)))
            .min_by_key(|(o, _)| (discards.contains(&o.id), (o.at_ms - shot.at_ms).abs()));
        chosen.push((shot, better));
    }
    let closed_crops = |shot: &eyes::Frame| -> Vec<EyeCrop> {
        shot.people
            .iter()
            .filter(|p| p.state == EyeState::Closed)
            .filter_map(|p| {
                Some(EyeCrop {
                    id: shot.id,
                    rect: p.eyes?,
                    closed: true,
                })
            })
            .take(EYE_CROPS)
            .collect()
    };
    let who = |shot: &eyes::Frame| {
        let closed = shot
            .people
            .iter()
            .filter(|p| p.state == EyeState::Closed)
            .count();
        match (closed, shot.people.len()) {
            (_, 1) => "Eyes closed".to_owned(),
            (1, n) => format!("Eyes closed for 1 of {n} people"),
            (c, n) if c == n => format!("Eyes closed for all {n} people"),
            (c, n) => format!("Eyes closed for {c} of {n} people"),
        }
    };
    // Every closed-eyes shot that chose the same better shot, in order.
    let mut by_better: HashMap<MediaId, Vec<&eyes::Frame>> = HashMap::new();
    for (shot, better) in &chosen {
        if let Some((other, _)) = better {
            by_better.entry(other.id).or_default().push(shot);
        }
    }
    let mut entries = Vec::new();
    let mut grouped: HashSet<MediaId> = HashSet::new();
    for (shot, better) in &chosen {
        let Some((other, matched)) = better else {
            entries.push(Entry {
                subject: shot.id,
                companion: None,
                category: Category::EyesClosed,
                tag: "No shot with eyes open - kept".into(),
                reason: format!(
                    "{}. No other photo of this moment has everyone's eyes open, so PhotoSort keeps it: a photo with closed eyes can be better than none. Choose Trash if you do not want it.",
                    who(shot)
                ),
                keep_why: String::new(),
                eyes: closed_crops(shot),
                extra: Vec::new(),
            });
            continue;
        };
        if grouped.contains(&shot.id) {
            continue;
        }
        // A few shots to a card so each one shows at a useful size.
        let members = &by_better[&other.id];
        grouped.extend(members.iter().map(|m| m.id));
        let everyone = if shot.people.len() == 1 {
            "with the eyes open"
        } else {
            "with the same people and everyone's eyes open"
        };
        for group in members.chunks(MAX_SHOTS) {
            let first = group[0];
            let extra: Vec<MediaId> = group[1..].iter().map(|m| m.id).collect();
            let copies = extra.iter().filter(|e| identical(**e, first.id)).count();
            let lead = match (extra.len(), copies) {
                (0, _) => format!("{}.", who(first)),
                (n, 0) => format!("{} in {} shots of this moment.", who(first), n + 1),
                (n, c) if c == n => format!(
                    "{}, in this photo and {}.",
                    who(first),
                    if c == 1 {
                        "an identical copy".to_owned()
                    } else {
                        format!("{c} identical copies")
                    }
                ),
                (n, c) => format!(
                    "{} in {} shots of this moment, {c} of them identical copies.",
                    who(first),
                    n + 1
                ),
            };
            // Each closed-eyes shot's closed eyes, then the same people in
            // the better shot with their eyes open.
            let mut eyes: Vec<EyeCrop> = group.iter().flat_map(|m| closed_crops(m)).collect();
            eyes.extend(
                matched
                    .iter()
                    .filter(|(i, _)| shot.people[*i].state == EyeState::Closed)
                    .filter_map(|(_, j)| {
                        Some(EyeCrop {
                            id: other.id,
                            rect: other.people[*j].eyes?,
                            closed: false,
                        })
                    })
                    .take(EYE_CROPS),
            );
            entries.push(Entry {
                subject: first.id,
                companion: Some(other.id),
                category: Category::EyesClosed,
                tag: "Keep the shot with eyes open".into(),
                reason: format!(
                    "{lead} {} shows the same moment {everyone}. PhotoSort suggests moving the closed-eyes {} {TO_TRASH} and keeping that one.",
                    names[&other.id],
                    if extra.is_empty() { "shot" } else { "shots" }
                ),
                keep_why: "Everyone's eyes are open here.".into(),
                eyes,
                extra,
            });
        }
    }
    entries
}

/// Starts every sentence with a capital letter.
fn sentences(text: &str) -> String {
    text.split(". ")
        .map(|sentence| {
            let mut chars = sentence.chars();
            chars
                .next()
                .map(|c| c.to_uppercase().chain(chars).collect::<String>())
                .unwrap_or_default()
        })
        .collect::<Vec<_>>()
        .join(". ")
}
