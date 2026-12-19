//! The Review step: every change staged in the other steps, listed by what
//! happens to the photos, each one undoable, and applied with one button.
//! Nothing changes on disk before this step's Apply.
use super::plan_review::ReviewAction;
use super::states::{state_card, state_frame};
use super::*;
use crate::core::operations::{Kept, KeptFolder};
use crate::core::text::TRASH;
use egui_phosphor::regular as icon;
use std::path::{Path, PathBuf};

/// What the last Apply on the Review step did.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Outcome {
    /// What the list said it would do: "Moved 3 photos and sent 2 photos to
    /// the Trash.", once the folders that stayed are known.
    pub applied: super::plan_review::Applied,
    /// Every part finished, nothing is left to retry.
    pub done: bool,
    /// Listed photos that stayed in the folder they were listed in while
    /// the rest moved to another: their choices are still staged there.
    pub left_behind: Option<(usize, PathBuf)>,
    /// Folders the list removed or sent to the Trash that are still on
    /// disk, each with the reason.
    pub kept_folders: Vec<KeptFolder>,
    /// The same, kept by the runs before the Retry this is the result of.
    /// They are named with the others; this run's list never counted them.
    pub kept_before: Vec<KeptFolder>,
}
impl Outcome {
    /// What the Apply did. A folder listed for the Trash that is still
    /// there is not said to have gone.
    pub(super) fn sentence(&self) -> String {
        let kept = self.kept_folders.iter().filter(|k| k.for_trash).count();
        self.applied.sentence(kept)
    }
    /// Every folder that was listed as going and is still there.
    pub(super) fn kept(&self) -> Vec<KeptFolder> {
        [self.kept_before.as_slice(), self.kept_folders.as_slice()].concat()
    }
}

pub(super) use crate::core::session::Waiting;
impl Waiting {
    /// One line each. `elsewhere` is the folder the photos move to when it
    /// is not the one that is open: the choices of the photos that already
    /// moved went there with them.
    pub(super) fn lines(&self, elsewhere: Option<&Path>) -> Vec<String> {
        let mut lines = kept_lines(&self.kept_folders);
        if self.staged {
            let staged = "Trash marks, ratings and rotations are still staged.";
            lines.push(match elsewhere {
                Some(folder) => format!(
                    "{staged} Those of photos that already moved wait with them in {}.",
                    folder.file_name().map_or_else(
                        || crate::core::text::shown(folder),
                        |name| name.to_string_lossy().into_owned()
                    )
                ),
                None => staged.to_owned(),
            });
        }
        lines
    }
}

/// What an Apply or a Retry left to do, counted as the Review list counts
/// changes (see `plan_review::plan_changes`), so the top bar's button, the
/// "did not finish" card and the list of what is left say the same numbers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Unfinished {
    /// Changes the run that stopped had finished. `None` when the plan was
    /// found saved by an earlier session, which did not say.
    pub finished: Option<usize>,
    /// Changes still to do.
    pub left: usize,
}
impl Unfinished {
    /// The top bar's button while changes wait for Retry: the one place
    /// outside the Review step that says so.
    pub(super) fn label(&self) -> String {
        match self.left {
            // Only folders to make or tidy away are left.
            0 => "Resolve unfinished changes".into(),
            1 => "Resolve 1 unfinished change".into(),
            n => format!("Resolve {n} unfinished changes"),
        }
    }
    /// The "did not finish" card's line: how many finished, how many did not.
    pub(super) fn sentence(&self) -> String {
        let changes = |n: usize| match n {
            1 => "1 change".to_owned(),
            n => format!("{n} changes"),
        };
        let counted = match (self.finished, self.left) {
            (_, 0) => "The changes that finished are applied.".to_owned(),
            (Some(0), left) => format!("{} did not finish.", changes(left)),
            (Some(done), left) => {
                format!("{} finished and {left} did not.", changes(done))
            }
            (None, left) => format!("{} did not finish.", changes(left)),
        };
        format!("{counted} Retry the rest, choose another destination or discard them.")
    }
}

/// Why the Review step lists nothing and waits for Organize instead.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Blocked {
    /// Organize's automatic grouping has no result yet, and only Organize
    /// groups the photos.
    Ungrouped,
    /// Organize's folders come from metadata some photos' files could not
    /// give: reading it again from here would only fail again.
    MetadataUnread,
}

/// An Apply on the Review step whose moves come first: what it listed,
/// applied once the moves are done and the folder is read again.
#[derive(Clone, Debug)]
pub(super) struct Chain {
    /// The listed Trash marks, ratings and rotations, by each photo's id
    /// after the moves.
    pub decisions: HashMap<MediaId, Decision>,
    /// The RAW and XMP files listed as going to the Trash with those marks,
    /// by id after the moves. Nothing else follows a mark there.
    pub followers: HashSet<MediaId>,
    /// The folders the moves made: one left empty by the Trash marks is
    /// removed with them. Set once the moves are applied.
    pub created: Vec<PathBuf>,
    /// The folders listed as left empty by the Trash marks, each with the
    /// leftovers listed for it: removed after the marks are applied.
    pub tidy: Vec<(PathBuf, Vec<String>)>,
    /// The folder the moves were listed in.
    pub source: PathBuf,
    /// The folder read again after the moves; set once they are applied.
    pub root: Option<PathBuf>,
}

/// Asked by the Review step's Apply, before anything changes on disk: RAW
/// files the user rated, rotated or chose to keep would go to the Trash
/// with the JPEG that shares their name.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct RawQuestion {
    /// The RAW files it is about.
    pub files: Vec<WantedRawFile>,
    /// "Don't ask again" is ticked: the answer is remembered.
    pub quiet: bool,
}

/// A RAW file the user rated, rotated or chose to keep, whose JPEG is
/// listed for the Trash.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct WantedRawFile {
    pub id: MediaId,
    pub raw: PathBuf,
    /// The photo listed for the Trash that shares its name.
    pub photo: PathBuf,
    /// The XMP files that go to the Trash only if the RAW does.
    pub sidecars: Vec<PathBuf>,
    pub rating: Option<u8>,
    /// Quarter turns staged for it.
    pub turns: u8,
    /// Kept over another photo in Pick Best or Easy Delete.
    pub kept: bool,
}

fn name_of(path: &Path) -> String {
    path.file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .into()
}

/// "a", "a and b", "a, b and c", with `last` in place of "and".
fn joined(words: &[&str], last: &str) -> String {
    match words {
        [] => String::new(),
        [one] => (*one).to_owned(),
        [rest @ .., end] => format!("{} {last} {end}", rest.join(", ")),
    }
}

impl WantedRawFile {
    /// What the user did to it: "★★★★", "Rotated", "Kept".
    pub(super) fn did(&self) -> String {
        let mut parts = Vec::new();
        match self.rating {
            Some(0) => parts.push("Rating cleared".to_owned()),
            Some(n) => parts.push("★".repeat(n.into())),
            None => {}
        }
        if self.turns != 0 {
            parts.push("Rotated".to_owned());
        }
        if self.kept {
            parts.push("Kept".to_owned());
        }
        parts.join(" · ")
    }
    /// The sidecars that go with it, under its name: "+ IMG_1.xmp".
    pub(super) fn sidecar_line(&self) -> Option<String> {
        let names: Vec<String> = self.sidecars.iter().map(|p| name_of(p)).collect();
        (!names.is_empty()).then(|| format!("+ {}", names.join(", ")))
    }
    /// What the user did, as the question says it.
    fn verbs(&self) -> Vec<&'static str> {
        [
            (self.rating.is_some_and(|n| n > 0), "rated"),
            (self.turns != 0, "rotated"),
            (self.kept, "kept"),
            (self.rating == Some(0), "cleared the rating of"),
        ]
        .into_iter()
        .filter_map(|(done, verb)| done.then_some(verb))
        .collect()
    }
}

impl RawQuestion {
    pub(super) fn title(&self) -> String {
        match self.files.as_slice() {
            [file] => format!("Keep {}?", name_of(&file.raw)),
            files => format!("Keep {} RAW files?", files.len()),
        }
    }
    /// The photos it is about, each once, in the order of their RAW files.
    fn photos(&self) -> Vec<&Path> {
        let mut photos: Vec<&Path> = Vec::new();
        for file in &self.files {
            if !photos.contains(&file.photo.as_path()) {
                photos.push(&file.photo);
            }
        }
        photos
    }
    pub(super) fn sentence(&self) -> String {
        let mut verbs: Vec<&str> = Vec::new();
        for verb in self.files.iter().flat_map(WantedRawFile::verbs) {
            if !verbs.contains(&verb) {
                verbs.push(verb);
            }
        }
        // "rotated or cleared the rating of": the odd one last.
        verbs.sort_by_key(|verb| *verb == "cleared the rating of");
        match (self.photos().as_slice(), self.files.len()) {
            ([photo], 1) => format!(
                "{} is going to the {TRASH}, but you {} its RAW file. Trash the RAW too, or keep it?",
                name_of(photo),
                joined(&verbs, "and")
            ),
            ([photo], raws) => format!(
                "{} is going to the {TRASH}, but you {} its {raws} RAW files. Trash the RAWs too, or keep them?",
                name_of(photo),
                joined(&verbs, "or")
            ),
            (photos, _) => format!(
                "{} photos are going to the {TRASH}, but you {} their RAW files. Trash the RAWs too, or keep them?",
                photos.len(),
                joined(&verbs, "or")
            ),
        }
    }
    /// Said over the Review list once "Trash RAW too" changed it.
    pub(super) fn trashed_notice(&self) -> String {
        let with = match self.photos().as_slice() {
            [photo] => name_of(photo),
            _ => "their photos".to_owned(),
        };
        let what = match self.files.as_slice() {
            [file] => match file.sidecars.len() {
                0 => format!("{} now goes", name_of(&file.raw)),
                1 => format!("{} and its XMP now go", name_of(&file.raw)),
                n => format!("{} and its {n} XMP files now go", name_of(&file.raw)),
            },
            files => format!("{} RAW files now go", files.len()),
        };
        format!("{what} to the {TRASH} with {with}. Check the list, then apply.")
    }
}

/// The same folder, however it is spelled: the scan resolves links, and a
/// folder name may differ only in case on a case-insensitive disk.
pub(super) fn same_folder(a: &Path, b: &Path) -> bool {
    a.components().eq(b.components())
        || matches!(
            (std::fs::canonicalize(a), std::fs::canonicalize(b)),
            (Ok(a), Ok(b)) if a == b
        )
        || same_directory(a, b)
}
/// One folder on disk under two spellings, links followed. The volume
/// answers (device and inode, or volume and file index on Windows).
fn same_directory(a: &Path, b: &Path) -> bool {
    a.is_dir() && same_file::is_same_file(a, b).unwrap_or(false)
}

/// The widest the Review step's column gets, so lines stay readable.
const COLUMN: f32 = 980.0;

impl PhotoSortApp {
    /// Shift+Enter, the bar's Review button and every "Review and apply"
    /// lead to the Review step.
    pub(super) fn review_changes(&mut self) {
        if self.step == Step::Review {
            if self.retry_plan.is_some() {
                self.review_remaining_operations();
            }
            return;
        }
        self.switch_step(Step::Review);
    }

    /// Lists the changes again when they may have changed: Organize's moves
    /// need a dry-run plan, which comes back from the file worker.
    pub(super) fn refresh_review(&mut self) {
        // A guard's Keep editing or Discard, or a discarded retry, drops the
        // list without an error: it is listed again.
        if self.step == Step::Review
            && !self.busy
            && self.plan.is_none()
            && self.error.is_none()
            && self.review_blocked.is_none()
        {
            self.review_stale = true;
        }
        if self.step != Step::Review
            || !self.review_stale
            || self.busy
            || self.scanning
            || self.catalog.is_none()
            || self.retry_plan.is_some()
            || self.review_needs_metadata()
            || self.close_authorized
        {
            return;
        }
        // An automatic grouping still running lists its folders when done.
        if self
            .analysis_run
            .is_some_and(|run| self.organize_run.is_some_and(|(owner, _)| owner == run))
        {
            return;
        }
        self.review_stale = false;
        self.review_targets = false;
        self.review_tidy = false;
        self.review_blocked = None;
        // Organize's folders need every photo's metadata; Organize says
        // which files could not be read and reads them again.
        if self.metadata_run.is_none()
            && !self.organize_metadata_ready()
            && self.media.iter().all(|m| {
                self.metadata.contains_key(&m.id) || self.metadata_failures.contains_key(&m.id)
            })
        {
            self.set_review_plan(None);
            self.review_blocked = Some(Blocked::MetadataUnread);
            return;
        }
        let grouping =
            self.automatic_organize_mode() && !self.organize_drafts.contains_key(&self.group_mode);
        // New names need Organize's folders first. Only Organize groups its
        // photos: an analysis started here would run another step's profile.
        if grouping
            && !self.organize_grouping_ready()
            && self.file_names.values().any(|name| !name.trim().is_empty())
        {
            self.set_review_plan(None);
            self.review_blocked = Some(Blocked::Ungrouped);
            return;
        }
        if !self.organize_changes_pending() {
            self.list_review(Plan::default());
            return;
        }
        // Another analysis comes first; Organize's plan waits for it.
        if grouping && self.analysis_run.is_some() {
            self.review_stale = true;
            return;
        }
        self.set_review_plan(None);
        self.review_preview = true;
        self.organize();
        if !self.busy {
            self.review_preview = false;
            // Metadata or a grouping comes first; the list waits for it.
            if self.metadata_run.is_some() || self.analysis_run.is_some() {
                self.review_stale = true;
            } else if self.error.is_none() {
                // Never a list without Organize's changes: say so instead.
                self.error = Some("Organize's folder changes could not be planned.".into());
            }
        }
    }

    /// Organize's folders come from the photos' metadata still being read:
    /// the list waits for it, and says how far it is.
    fn review_needs_metadata(&self) -> bool {
        self.metadata_run.is_some()
            && self.metadata_organize_mode()
            && !self.organize_drafts.contains_key(&self.group_mode)
    }

    /// The changes the Review step lists right now, added up as its
    /// sentence says them. `None` while there is no current list: on another
    /// step, while it is being made again, or during an Apply.
    pub(super) fn review_listed_count(&self) -> Option<usize> {
        (self.step == Step::Review
            && self.plan.is_some()
            && self.plan_rows.editable
            && !self.review_stale
            && !self.busy
            && !self.review_applying()
            && self.retry_plan.is_none())
        .then(|| self.plan_rows.total())
    }

    /// What the unfinished plan leaves to do, counted once per plan: the
    /// status bar, the step tabs and the Review step ask every time they
    /// are drawn. Counting indexes every row of the plan, so the number is
    /// kept until the plan is replaced.
    /// What the changes that wait for Retry leave unsaid, one line each.
    pub(super) fn waiting_lines(&self) -> Vec<String> {
        let elsewhere = self
            .retry_plan
            .as_ref()
            .and_then(|plan| plan.output_root.as_deref())
            .filter(|output| Some(*output) != self.root.as_deref());
        self.waiting.lines(elsewhere)
    }
    pub(super) fn unfinished(&self) -> Option<Unfinished> {
        let plan = self.retry_plan.as_ref()?;
        if self.unfinished.get().is_none() {
            self.unfinished.set(Some(Unfinished {
                finished: None,
                left: super::plan_review::plan_changes(plan),
            }));
        }
        self.unfinished.get()
    }

    /// How many photos `staged_choices` lists, without listing them: what
    /// the Review badge counts off the Review step, and the folder and
    /// Close guards.
    pub(super) fn staged_choice_count(&self) -> usize {
        self.decisions
            .iter()
            .filter(|(id, d)| !d.is_empty() && self.index.contains_key(id))
            .count()
    }

    /// The same count in words, for the folder and Close guards: "1 photo",
    /// "3 photos and 1 video".
    pub(super) fn staged_choice_tally(&self) -> super::plan_review::Tally {
        let mut tally = super::plan_review::Tally::default();
        for (id, decision) in &self.decisions {
            match self.index.get(id) {
                Some(i) if !decision.is_empty() => {
                    if self.media[*i].kind == MediaKind::Video {
                        tally.videos += 1;
                    } else {
                        tally.photos += 1;
                    }
                }
                _ => {}
            }
        }
        tally
    }

    /// The staged Trash marks, ratings and rotations of photos in this
    /// folder, in folder order: what the Review step lists.
    pub(super) fn staged_choices(&self) -> Vec<(MediaId, Decision)> {
        let mut staged: Vec<(MediaId, Decision)> = self
            .decisions
            .iter()
            .filter(|(id, d)| !d.is_empty() && self.index.contains_key(id))
            .map(|(id, d)| (*id, d.clone()))
            .collect();
        staged.sort_by_key(|(id, _)| self.index[id]);
        staged
    }

    /// Lists Organize's `plan` with every staged choice. Two details come
    /// from the file worker a moment later, with the list already shown:
    /// which folders the Trash marks leave empty, and which rotations would
    /// re-save the image.
    pub(super) fn list_review(&mut self, plan: Plan) {
        self.set_review_plan(Some(plan));
        self.review_listed = self.staged_choices().into_iter().collect();
        if !self.ask_review_tidy() {
            self.ask_review_targets();
        }
    }

    /// Asks which folders that were there before hold nothing once the
    /// listed moves and Trash marks are applied, so "Tidying up" can name
    /// them before anything changes. True when the question was sent.
    fn ask_review_tidy(&mut self) -> bool {
        let trashed = self.plan_rows.trash_paths();
        let (Some(catalog), Some(plan)) = (self.catalog.clone(), &self.plan) else {
            return false;
        };
        // Marks on photos organized into another folder are applied there,
        // to folders this Apply makes.
        let elsewhere = plan
            .output_root
            .as_ref()
            .is_some_and(|output| *output != catalog.root);
        if trashed.is_empty() || elsewhere {
            return false;
        }
        let cancelled = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let asked = self
            .runtime
            .io(IoWork::PlanTidy {
                catalog,
                moves: plan.clone(),
                trashed,
                cancelled: cancelled.clone(),
            })
            .is_ok();
        if asked {
            self.busy = true;
            self.review_tidy = true;
            // Cancelling leaves the list as it is: no folder is removed.
            self.plan_stop = Some(cancelled);
        }
        asked
    }

    /// Asks which listed rotations would re-save the image, to say so on
    /// their tiles.
    pub(super) fn ask_review_targets(&mut self) {
        let policy = self.preferences.metadata_writes;
        let updates: HashMap<MediaId, Decision> = self
            .review_listed
            .iter()
            .filter(|(_, d)| !d.rejected && d.turns % 4 != 0)
            .map(|(id, d)| (*id, d.clone()))
            .collect();
        // Only this policy ever re-saves an image to turn it.
        if policy != crate::core::metadata::WritePolicy::EmbedOrRotatePixels || updates.is_empty() {
            return;
        }
        let Some(catalog) = self.catalog.clone() else {
            return;
        };
        let cancelled = Arc::new(std::sync::atomic::AtomicBool::new(false));
        if self
            .runtime
            .io(IoWork::PlanDecisions {
                catalog,
                decisions: updates,
                companions: self.companions,
                followers: None,
                created: Vec::new(),
                tidy: Vec::new(),
                policy,
                cancelled: cancelled.clone(),
            })
            .is_ok()
        {
            self.busy = true;
            self.review_targets = true;
            // Cancelling leaves the list as it is, without this detail.
            self.plan_stop = Some(cancelled);
            self.set_status("Checking how the rotations are saved…".into());
        }
    }

    /// Applies everything listed: Organize's moves first, then, once the
    /// folder is read again, the Trash marks, ratings and rotations of the
    /// moved photos, with no second review.
    pub(super) fn apply_review(&mut self) {
        if self.busy
            || self.scanning
            || self.review_stale
            || self.retry_plan.is_some()
            || self.raw_question.is_some()
        {
            return;
        }
        let Some(plan) = &self.plan else {
            return;
        };
        if self.plan_rows.is_empty() {
            return;
        }
        // A choice staged or taken back since the list was made, by a
        // finished analysis say, is listed before anything is applied.
        let live: HashMap<MediaId, Decision> = self.staged_choices().into_iter().collect();
        if live != self.review_listed {
            self.review_stale = true;
            return;
        }
        // RAW files the user kept would follow their JPEG to the Trash:
        // that is theirs to say, once for each, unless they answered for good.
        let unanswered: Vec<WantedRawFile> = self
            .plan_rows
            .wanted_raws()
            .iter()
            .filter(|file| !self.raw_answers.contains_key(&file.id))
            .cloned()
            .collect();
        if !unanswered.is_empty() && self.preferences.limit_prompts.wanted_raw.is_none() {
            self.raw_question = Some(RawQuestion {
                files: unanswered,
                quiet: false,
            });
            return;
        }
        let listed = live;
        // The answers were for this Apply: the next list asks again.
        self.raw_answers.clear();
        self.review_notice = None;
        let moves = !plan.actions.is_empty();
        // A new Apply: nothing of an earlier one counts toward it.
        self.applied_before = 0;
        // Apply's own plan is never taken for the list's write targets.
        self.review_targets = false;
        self.review_tidy = false;
        // Only the folders "Tidying up" names are removed after the marks.
        let tidy = self.plan_rows.emptied();
        self.review_outcome = Some(review_step::Outcome {
            applied: self.plan_rows.applied(),
            done: false,
            left_behind: None,
            kept_folders: Vec::new(),
            kept_before: Vec::new(),
        });
        self.error = None;
        if moves {
            self.review_after_moves = (!listed.is_empty()).then(|| Chain {
                decisions: listed,
                followers: self.plan_rows.follower_ids(),
                created: Vec::new(),
                tidy,
                source: self.root.clone().unwrap_or_default(),
                root: None,
            });
            self.apply_reviewed_plan();
            if !self.busy {
                self.review_after_moves = None;
                self.review_outcome = None;
            }
        } else if !listed.is_empty() {
            self.apply_planned = true;
            let followers = self.plan_rows.follower_ids();
            self.plan_decisions(listed, Some(followers), Vec::new(), tidy);
            if !self.busy {
                self.apply_planned = false;
                self.review_outcome = None;
            }
        }
    }

    /// Ends the RAW question. "Keep" changes nothing on the list, so the
    /// Apply goes on. "Trash" lists the changes again with the RAW files
    /// under the Trash and says so over the list: the user checks it and
    /// presses Apply again. "Don't ask again" remembers the answer. Without
    /// an answer nothing changes.
    pub(super) fn answer_raw_question(
        &mut self,
        answer: Option<crate::core::preferences::WantedRaw>,
    ) {
        let Some(question) = self.raw_question.take() else {
            return;
        };
        let Some(answer) = answer else {
            return;
        };
        if question.quiet {
            self.preferences.limit_prompts.wanted_raw = Some(answer);
            self.save_preferences();
        }
        for file in &question.files {
            self.raw_answers.insert(file.id, answer);
        }
        if answer == crate::core::preferences::WantedRaw::Keep {
            self.apply_review();
            return;
        }
        // The list, its "Tidying up" folders and the result said once
        // applied all follow the answer.
        if let Some(plan) = self.plan.clone() {
            self.list_review(plan);
            self.review_notice = Some(question.trashed_notice());
        }
    }

    /// The RAW question, over the Review step until it is answered: each
    /// RAW it is about, with what the user did to it and the sidecars that
    /// would go with it.
    pub(super) fn raw_question_dialog(&mut self, ctx: &egui::Context) {
        use crate::core::preferences::WantedRaw;
        const TILE: f32 = 48.0;
        const ROWS: f32 = 4.0;
        let Some(question) = self.raw_question.clone() else {
            return;
        };
        let one = question.files.len() == 1;
        let mut quiet = question.quiet;
        let mut answer = None;
        let mut cancel = false;
        let response = modal(egui::Id::unique("wanted_raw")).show(ctx, |ui| {
            ui.set_max_width(440.0_f32.min((ctx.content_rect().width() - 60.0).max(180.0)));
            ui.heading(question.title());
            ui.add(egui::Label::new(question.sentence()).wrap());
            ui.add_space(S2);
            let row = TILE + ui.spacing().item_spacing.y;
            egui::ScrollArea::vertical()
                .max_height(ROWS * row - ui.spacing().item_spacing.y)
                .auto_shrink([false, true])
                .show(ui, |ui| {
                    for file in &question.files {
                        ui.horizontal(|ui| {
                            let (tile, _) =
                                ui.allocate_exact_size(egui::vec2(TILE, TILE), Sense::hover());
                            self.paint_tile(ui, file.id, false, tile, file.turns, colors().panel);
                            ui.vertical(|ui| {
                                ui.set_min_height(TILE);
                                ui.spacing_mut().item_spacing.y = 2.0;
                                ui.add_space(S1);
                                ui.horizontal(|ui| {
                                    ui.add(egui::Label::new(name_of(&file.raw)).truncate());
                                    ui.label(RichText::new(file.did()).color(colors().muted));
                                });
                                if let Some(line) = file.sidecar_line() {
                                    ui.add(
                                        egui::Label::new(RichText::new(line).small().color(colors().muted))
                                            .truncate(),
                                    );
                                }
                            });
                        });
                    }
                });
            ui.add_space(S1);
            ui.label(
                RichText::new(if one {
                    "Trash RAW too lists it under the Trash for you to check before anything changes."
                } else {
                    "Trash RAWs too lists them under the Trash for you to check before anything changes."
                })
                .small()
                .color(colors().muted),
            );
            ui.add_space(S2);
            ui.horizontal(|ui| {
                ui.checkbox(
                    &mut quiet,
                    RichText::new("Don't ask again").small().color(colors().muted),
                )
                .on_hover_text("Remembers your answer. Settings can bring the question back.");
                ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                    if ui
                        .add(primary(if one { "Keep RAW" } else { "Keep RAWs" }))
                        .on_hover_text(format!("Only the JPEGs go to the {TRASH}"))
                        .clicked()
                    {
                        answer = Some(WantedRaw::Keep);
                    }
                    if ui
                        .button(if one {
                            "Trash RAW too"
                        } else {
                            "Trash RAWs too"
                        })
                        .on_hover_text(format!("Each goes to the {TRASH} with its JPEG"))
                        .clicked()
                    {
                        answer = Some(WantedRaw::Trash);
                    }
                    if ui.add(egui::Button::new("Cancel").frame(false)).clicked() {
                        cancel = true;
                    }
                });
            });
        });
        if let Some(question) = &mut self.raw_question {
            question.quiet = quiet;
        }
        if answer.is_some() || cancel || response.should_close() {
            self.answer_raw_question(answer);
        }
    }

    /// Gives up an Apply from the Review step that cannot go on: an error,
    /// a failed apply, a folder that is gone or a stopped worker. Without
    /// this, its lock on the steps and folders would stay until a restart.
    pub(super) fn abandon_review_apply(&mut self) {
        self.applied_before = 0;
        self.review_after_moves = None;
        self.apply_planned = false;
        self.review_targets = false;
        self.review_tidy = false;
        self.review_outcome = None;
    }

    /// An Apply from the Review step is still on its way: its moves, the
    /// folder read again after them, or the choices applied next.
    pub(super) fn review_applying(&self) -> bool {
        self.review_after_moves.is_some() || self.apply_planned
    }

    /// Leaves items where they are on disk with their names: the Review
    /// step's Undo on a move or rename.
    pub(super) fn keep_organize_items_in_place(&mut self, ids: &HashSet<MediaId>) {
        let Some(catalog) = self.catalog.clone() else {
            return;
        };
        if !self.organize_drafts.contains_key(&self.group_mode) {
            let draft =
                crate::core::organize::Draft::from_catalog(&catalog, self.organize_labels());
            self.organize_drafts.insert(self.group_mode, draft);
        }
        if let Some(draft) = self.organize_drafts.get_mut(&self.group_mode) {
            draft.keep_in_place(ids, &self.media, false);
        }
        for id in ids {
            self.file_names.remove(id);
        }
        self.board_epoch += 1;
        self.dirty = Some(Instant::now());
        self.review_stale = true;
    }

    /// The Review step's page.
    pub(super) fn review_page(&mut self, ui: &mut egui::Ui) {
        let full = ui.available_rect_before_wrap();
        let width = full.width().min(COLUMN);
        let column = egui::Rect::from_min_size(
            egui::pos2(full.center().x - width / 2.0, full.top()),
            egui::vec2(width, full.height()),
        );
        ui.scope_builder(
            egui::UiBuilder::new()
                .max_rect(column)
                .layout(egui::Layout::top_down(Align::Min)),
            |ui| self.review_column(ui),
        );
        ui.allocate_rect(full, Sense::hover());
        if let Some(action) = self.review_action.take() {
            match action {
                ReviewAction::Undo(list, item) => self.undo_review_item(list, item),
                ReviewAction::UndoAll(section) => self.undo_review_section(section),
                ReviewAction::Open(step) => self.switch_step(step),
            }
        }
    }

    fn review_column(&mut self, ui: &mut egui::Ui) {
        let applying = self.applying_plan.is_some()
            || self.apply_planned
            || self.review_outcome.as_ref().is_some_and(|o| !o.done)
                && (self.busy || self.scanning);
        // A Retry at work is an Apply at work: the card that says some
        // changes did not finish waits until it is known whether they did.
        if self.retry_plan.is_some() && !applying {
            let mut body = self.unfinished().map_or_else(
                || "The changes that finished are applied. Retry the rest, choose another destination or discard them.".to_owned(),
                |unfinished| unfinished.sentence(),
            );
            // What Retry will not name: a folder that stayed, and the
            // choices that wait for the moves.
            for line in self.waiting_lines() {
                body.push('\n');
                body.push_str(&line);
            }
            let mut open = false;
            state_card(
                ui,
                icon::WARNING_CIRCLE,
                "Some changes did not finish",
                &body,
                |ui| {
                    open = ui
                        .add_enabled(!self.busy, primary("Review unfinished changes…"))
                        .clicked()
                },
            );
            if open {
                self.review_remaining_operations();
            }
            return;
        }
        if applying {
            let total = self.applying_plan.as_ref().map(|plan| plan.actions.len());
            let title = if self.retry_plan.is_some() {
                "Retrying the unfinished changes"
            } else {
                "Applying your changes"
            };
            state_frame(ui, |ui| {
                ui.add(egui::Spinner::new().size(28.0).color(colors().accent));
                ui.add_space(S3);
                ui.label(RichText::new(title).font(semibold(18.0)));
                ui.add_space(S1);
                let detail = match total {
                    Some(n) => format!(
                        "{n} file {} on the way. Stop finishes the current one and keeps the rest for later.",
                        if n == 1 { "operation" } else { "operations" }
                    ),
                    None => "Reading the folder again.".into(),
                };
                ui.add(egui::Label::new(RichText::new(detail).color(colors().muted)).wrap());
            });
            return;
        }
        // The list stays on screen while only a detail of it is being
        // checked: an Undo answers at once, Apply waits for the detail.
        let detail = self.review_tidy || self.review_targets;
        if self.review_stale || (self.busy && !detail) {
            state_frame(ui, |ui| {
                ui.add(egui::Spinner::new().size(28.0).color(colors().accent));
                ui.add_space(S3);
                ui.label(RichText::new("Listing your changes").font(semibold(18.0)));
                if let Some((done, total)) = self.metadata_progress
                    && self.review_needs_metadata()
                {
                    ui.add_space(S1);
                    ui.label(
                        RichText::new(format!("Reading photo metadata · {done} / {total}"))
                            .color(colors().muted),
                    );
                }
            });
            return;
        }
        if let Some(blocked) = self.review_blocked {
            let (title, body) = match blocked {
                Blocked::Ungrouped => (
                    "Organize's folders are not grouped yet",
                    "Renamed photos need Organize's grouping first, so nothing can be applied yet.",
                ),
                Blocked::MetadataUnread => (
                    "Some photos' metadata could not be read",
                    "Organize's folders depend on it, so nothing can be applied yet.",
                ),
            };
            let mut open = false;
            state_card(ui, icon::FOLDERS, title, body, |ui| {
                open = ui.add(primary("Open Organize")).clicked()
            });
            if open {
                self.switch_step(Step::Organize);
            }
            return;
        }
        if self.plan.is_none() {
            let mut retry = false;
            state_card(
                ui,
                icon::WARNING_CIRCLE,
                "The changes could not be listed",
                "Nothing was changed. Try again, or go back to Organize to check its folders.",
                |ui| retry = ui.add(primary("Try again")).clicked(),
            );
            if retry {
                self.error = None;
                self.review_stale = true;
            }
            return;
        }
        if self.plan_rows.is_empty() {
            self.review_empty(ui);
            return;
        }
        let Some(plan) = self.plan.take() else {
            return;
        };
        let mut rows = std::mem::take(&mut self.plan_rows);
        let mut apply = false;
        ui.add_space(S2);
        ui.horizontal(|ui| {
            ui.label(
                RichText::new("Review")
                    .font(semibold(22.0))
                    .color(colors().ink),
            );
            ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                apply = ui
                    .add_enabled(
                        !self.busy,
                        primary(rows.apply_label()).min_size(egui::vec2(0.0, 30.0)),
                    )
                    .on_hover_text("Apply every change listed here")
                    .clicked();
            });
        });
        ui.add_space(S1);
        // An Apply just finished, and this folder had choices of its own.
        if let Some(outcome) = self.review_outcome.as_ref().filter(|o| o.done) {
            ui.add(
                egui::Label::new(RichText::new(outcome.sentence()).color(colors().green)).wrap(),
            );
            if let Some(text) = left_behind_text(outcome) {
                ui.add(egui::Label::new(RichText::new(text).color(colors().muted)).wrap());
            }
            ui.add_space(S1);
        }
        // What the RAW answer just changed on the list.
        if let Some(notice) = &self.review_notice {
            ui.add(egui::Label::new(RichText::new(notice).color(colors().accent)).wrap());
            ui.add_space(S1);
        }
        ui.add(
            egui::Label::new(
                RichText::new(self.review_sentence(&plan, &rows))
                    .font(medium(15.0))
                    .color(colors().ink),
            )
            .wrap(),
        );
        ui.add_space(S2);
        ui.separator();
        let height = ui.available_height();
        self.plain_view(ui, &plan, &mut rows, height);
        self.plan = Some(plan);
        self.plan_rows = rows;
        if apply {
            self.apply_review();
        }
    }

    /// Nothing staged: what was just applied, or how changes get here.
    fn review_empty(&mut self, ui: &mut egui::Ui) {
        let back = self
            .preferences
            .neighbor(Step::Review, false)
            .filter(|step| *step != Step::Review)
            .unwrap_or(Step::Cull);
        let back = if self.preferences.visible(self.review_from) && self.review_from != Step::Review
        {
            self.review_from
        } else {
            back
        };
        let mut open = None;
        match &self.review_outcome {
            Some(outcome) if outcome.done => {
                let sentence = outcome.sentence();
                let left = left_behind_text(outcome);
                state_frame(ui, |ui| {
                    ui.label(
                        RichText::new(icon::CHECK_CIRCLE)
                            .size(40.0)
                            .color(colors().green),
                    );
                    ui.add_space(S3);
                    let title = if left.is_some() {
                        "Changes applied"
                    } else {
                        "All changes applied"
                    };
                    ui.label(RichText::new(title).font(semibold(18.0)));
                    ui.add_space(S1);
                    ui.add(egui::Label::new(RichText::new(sentence).color(colors().ink)).wrap());
                    if let Some(left) = left {
                        ui.add(egui::Label::new(RichText::new(left).color(colors().muted)).wrap());
                    }
                    ui.add_space(S4);
                    if ui
                        .add(primary(format!("Back to {}", back.title())))
                        .clicked()
                    {
                        open = Some(back);
                    }
                });
            }
            _ => state_card(ui, icon::LIST_CHECKS, "Nothing to apply yet", "", |ui| {
                if ui
                    .add(primary(format!("Back to {}", back.title())))
                    .clicked()
                {
                    open = Some(back);
                }
            }),
        }
        if let Some(step) = open {
            self.switch_step(step);
        }
    }
}

/// "2 photos stayed in Holidays, still staged there."
pub(super) fn left_behind_text(outcome: &Outcome) -> Option<String> {
    let name = |folder: &Path| {
        folder
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_else(|| crate::core::text::shown(folder))
    };
    let mut lines = Vec::new();
    if let Some((n, folder)) = &outcome.left_behind {
        lines.push(format!(
            "{n} {} in {}, still staged there.",
            if *n == 1 {
                "photo stayed"
            } else {
                "photos stayed"
            },
            name(folder)
        ));
    }
    lines.extend(kept_lines(&outcome.kept()));
    (!lines.is_empty()).then(|| lines.join(" "))
}

/// What to say about folders the list removed or sent to the Trash that are
/// still there: "Roll was kept: it now holds keep.txt, which Review did not
/// list."
pub(super) fn kept_lines(kept: &[KeptFolder]) -> Vec<String> {
    let name = |folder: &KeptFolder| {
        folder
            .path
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_else(|| crate::core::text::shown(&folder.path))
    };
    let names = |folders: &[&KeptFolder]| {
        folders
            .iter()
            .map(|folder| name(folder))
            .collect::<Vec<_>>()
            .join(", ")
    };
    let (refused, holding): (Vec<&KeptFolder>, Vec<&KeptFolder>) = kept
        .iter()
        .partition(|folder| !matches!(folder.why, Kept::Holds(_)));
    // Why, when the folder itself said: a program has a file in it open.
    let because = |folder: &KeptFolder| match &folder.why {
        Kept::InUse(Some(file)) => format!(" because a program has {file} open"),
        Kept::InUse(None) => " because a program has it open".to_owned(),
        _ => String::new(),
    };
    let reasons = refused.iter().any(|folder| !because(folder).is_empty());
    let mut lines = Vec::new();
    match refused.as_slice() {
        [] => {}
        // Each with its reason, while that stays short enough to read.
        folders if folders.len() == 1 || (reasons && folders.len() <= 3) => {
            lines.extend(folders.iter().map(|folder| {
                format!(
                    "{} could not be moved to the {TRASH}{}, so it is still there with its leftover files.",
                    name(folder),
                    because(folder)
                )
            }))
        }
        folders => lines.push(format!(
            "{} folders could not be moved to the {TRASH}, so they are still there with their leftover files: {}.",
            folders.len(),
            names(folders)
        )),
    }
    match holding.as_slice() {
        // Each with what it holds, while that stays short enough to read.
        folders if folders.len() <= 3 => {
            lines.extend(folders.iter().map(|folder| {
                match &folder.why {
                    // A folder inside it that was kept, and is named already.
                    Kept::Holds(Some(inside))
                        if kept
                            .iter()
                            .any(|other| other.path == folder.path.join(inside)) =>
                    {
                        format!("{} was kept: {inside} is still in it.", name(folder))
                    }
                    Kept::Holds(Some(file)) => format!(
                        "{} was kept: it now holds {file}, which Review did not list.",
                        name(folder)
                    ),
                    _ => format!(
                        "{} was kept: it now holds something Review did not list.",
                        name(folder)
                    ),
                }
            }))
        }
        folders => lines.push(format!(
            "{} folders were kept because they now hold something Review did not list: {}.",
            folders.len(),
            names(folders)
        )),
    }
    lines
}
