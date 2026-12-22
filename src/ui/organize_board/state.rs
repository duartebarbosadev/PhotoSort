//! The board's state and the small vocabulary every part of it shares:
//! sections, folder rows, the folder actions and the path helpers.
use super::grid::{BoardRows, BoardRowsKey};
use super::*;

/// What the board was arranged from; a change rearranges it.
#[derive(Clone, PartialEq)]
pub(in crate::ui::workspace) struct BoardKey {
    pub(super) mode: GroupMode,
    pub(super) epoch: u64,
    pub(super) media: usize,
    pub(super) metadata: usize,
    pub(super) draft: Option<(usize, usize)>,
    pub(super) grouped: [bool; 3],
    pub(super) layout: crate::core::geography::Layout,
    pub(super) faceless: crate::core::preferences::Faceless,
    pub(super) original: bool,
}

/// A library by identity: a catalog freed and another made in its place
/// can share an address, so the catalog is held weakly, which keeps the
/// address from being used again.
#[derive(Clone, Default)]
pub(in crate::ui::workspace) struct Library {
    /// Counts the folders opened; discovery has no catalog yet.
    pub(super) opened: u64,
    pub(super) catalog: Option<std::sync::Weak<Catalog>>,
}

impl PartialEq for Library {
    fn eq(&self, other: &Self) -> bool {
        self.opened == other.opened
            && match (&self.catalog, &other.catalog) {
                (Some(a), Some(b)) => a.ptr_eq(b),
                (None, None) => true,
                _ => false,
            }
    }
}

/// What the folders a grouping proposes are worked out from.
#[derive(Clone, PartialEq)]
pub(in crate::ui::workspace) struct ProposalKey {
    pub(super) mode: GroupMode,
    pub(super) library: Library,
    pub(super) media: usize,
    /// How many photos have metadata and how often a known photo's changed
    /// what a folder is named from; zero for a grouping that reads neither.
    pub(super) metadata: (usize, u64),
    pub(super) layout: crate::core::geography::Layout,
    /// A date in a file name counts up to ten years ahead.
    pub(super) year: i32,
}

/// What the board's per-photo folders were read from.
#[derive(Clone, PartialEq)]
pub(in crate::ui::workspace) struct InputsKey {
    pub(super) board: BoardKey,
    pub(super) proposal: ProposalKey,
}

/// A photo that stays where it is, in [`Inputs::folder`].
pub(super) const UNPLACED: u32 = u32::MAX;

/// Every photo's destination folder, kept between arrangements: a search
/// or a filter changes which photos are shown, not where they go.
pub(in crate::ui::workspace) struct Inputs {
    /// `None` is never reused: an analysis replaces its groups in place,
    /// with nothing to tell the old result from the new one by.
    pub(super) key: Option<InputsKey>,
    /// The photos' destination folders, sorted.
    pub(super) folders: Vec<String>,
    /// Each photo's folder in `folders`, by its place in `media`.
    pub(super) folder: Vec<u32>,
    /// The folders the grouping proposes or the ones on disk now; the
    /// draft holds them once a folder is edited by hand.
    pub(super) labels: Option<Arc<HashMap<MediaId, String>>>,
    /// The planned changes, and the destination, the new names and the
    /// "keep RAW and JPEG together" choice they were counted with.
    pub(super) changes: Option<(String, u64, bool, usize)>,
    /// How many photos each shown folder had when the tree was last built:
    /// until that changes the tree is the same.
    pub(super) listed: Option<Vec<(Option<String>, usize)>>,
}

/// The day each file's name carries, read once: only photos without a
/// capture time ask, and a name never changes.
#[derive(Default)]
pub(in crate::ui::workspace) struct NameDays {
    pub(super) library: Library,
    pub(super) year: i32,
    /// By place in `media`; `None` until asked.
    pub(super) days: Vec<Option<Option<i64>>>,
}

/// A folder made in the plan to be named right away, and what making it
/// changed. Only that is taken back when the name is refused or given up:
/// every other edit made while the name field was open stays.
#[derive(Clone, Debug)]
pub(in crate::ui::workspace) struct MadeToName {
    /// The grouping whose folder edits it is part of.
    pub(in crate::ui::workspace) mode: GroupMode,
    /// The new folder.
    pub(in crate::ui::workspace) path: String,
    /// That grouping had no folder edit before it.
    pub(in crate::ui::workspace) first_edit: bool,
    pub(in crate::ui::workspace) holds: Made,
    /// What making it said in the status bar ("Moved 2 items to New
    /// folder"). It is taken back with the folder while it still shows.
    pub(in crate::ui::workspace) notice: Option<String>,
}
#[derive(Clone, Debug)]
pub(in crate::ui::workspace) enum Made {
    /// The items moved into it, each with the folder it was in before
    /// (`None`: it was not moving). Empty for an empty new folder.
    Items(Vec<(MediaId, Option<String>)>),
    /// It was put around this folder, named as it was before.
    Around(String),
}

/// Background work (a folder being read, metadata arriving, an analysis)
/// changed what the board would show. While that work runs the board
/// catches up a few times a second instead of once per batch.
#[derive(Default)]
pub(in crate::ui::workspace) struct Refresh {
    pub(in crate::ui::workspace) owed: bool,
    /// When the board last caught up with background work.
    pub(in crate::ui::workspace) last: Option<Instant>,
    /// How long the last filter and arrangement took.
    pub(in crate::ui::workspace) cost: Duration,
}

/// The least time between two arrangements for background work.
pub(super) const REFRESH_EVERY: Duration = Duration::from_millis(300);

/// Photos whose shape (size, orientation or staged turns) may differ from
/// the one the board's rows were laid out with.
#[derive(Default)]
pub(in crate::ui::workspace) struct Reshaped {
    pub(super) ids: Vec<MediaId>,
    /// Too many to check one by one: every row is laid out again.
    pub(super) all: bool,
}

/// Something on the board that eases to a new place.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub(in crate::ui::workspace) enum Slot {
    Photo(MediaId),
    Header(usize),
}

impl Reshaped {
    /// Nothing is waiting.
    pub(super) fn is_empty(&self) -> bool {
        !self.all && self.ids.is_empty()
    }
    /// Adds what `other` noted.
    pub(super) fn merge(&mut self, other: Self) {
        if other.all {
            self.everything();
        } else {
            for id in other.ids {
                self.note(id);
            }
        }
    }
    pub(in crate::ui::workspace) fn note(&mut self, id: MediaId) {
        if self.all {
            return;
        }
        if self.ids.len() >= 4096 {
            self.everything();
        } else {
            self.ids.push(id);
        }
    }
    pub(in crate::ui::workspace) fn everything(&mut self) {
        self.all = true;
        self.ids = Vec::new();
    }
    pub(super) fn clear(&mut self) {
        self.all = false;
        self.ids.clear();
    }
}

impl BoardKey {
    /// Whether `now` differs only by photos found or metadata read since.
    pub(super) fn grown_to(&self, now: &Self) -> bool {
        Self {
            media: now.media,
            metadata: now.metadata,
            ..self.clone()
        } == *now
    }
}

/// One destination folder's run of photos in `filtered` order.
pub(in crate::ui::workspace) struct Section {
    /// Destination relative to the output folder; `None` stays in place.
    pub(in crate::ui::workspace) path: Option<String>,
    pub(in crate::ui::workspace) range: std::ops::Range<usize>,
    pub(in crate::ui::workspace) videos: usize,
}

/// A row of the folder tree.
pub(in crate::ui::workspace) struct FolderRow {
    pub(in crate::ui::workspace) path: String,
    pub(in crate::ui::workspace) depth: usize,
    /// Photos and videos directly in this folder, and including subfolders.
    pub(in crate::ui::workspace) direct: usize,
    pub(in crate::ui::workspace) total: usize,
}

/// The folder clicked in the sidebar that the board is scrolling to, eased
/// over a few frames.
pub(in crate::ui::workspace) struct Glide(pub(in crate::ui::workspace) String);

#[derive(Default)]
pub(in crate::ui::workspace) struct Board {
    pub(in crate::ui::workspace) key: Option<BoardKey>,
    pub(in crate::ui::workspace) sections: Vec<Section>,
    pub(in crate::ui::workspace) folders: Vec<FolderRow>,
    /// Items that stay where they are (not part of any proposed folder),
    /// and how many of them are videos.
    pub(in crate::ui::workspace) unplaced: usize,
    pub(in crate::ui::workspace) unplaced_videos: usize,
    /// The folders shown in the middle, chosen in the sidebar; empty shows
    /// every folder. None is inside another.
    pub(in crate::ui::workspace) focus: Vec<String>,
    /// The folder a Shift-click in the sidebar spans from: the last one
    /// clicked without Shift.
    pub(in crate::ui::workspace) folder_anchor: Option<String>,
    /// A folder being renamed in place: (folder, typed name).
    pub(in crate::ui::workspace) editing: Option<(String, String)>,
    /// Set while the folder being renamed was made a moment ago to be named:
    /// what making it changed, so a name that is refused or given up takes
    /// back exactly that and no "New folder" is left staged.
    pub(in crate::ui::workspace) made_to_name: Option<MadeToName>,
    /// What the status bar says about the last name typed, when it was
    /// refused. It is about that name field only: the next one to open
    /// clears it.
    pub(in crate::ui::workspace) name_refusal: Option<String>,
    pub(in crate::ui::workspace) edit_focus: bool,
    /// The sidebar scrolls the folder being renamed into view once.
    pub(in crate::ui::workspace) reveal_editing: bool,
    /// The folder you are looking at: the active photo's while it is on
    /// screen, otherwise the topmost one shown. `None` before the board is
    /// drawn, or for items staying where they are. The sidebar highlights it.
    pub(in crate::ui::workspace) current: Option<Option<String>>,
    /// A folder just chosen in the sidebar: highlighted until the board
    /// scrolls or the active photo changes from where they were (recorded
    /// on the first frame after the choice).
    pub(in crate::ui::workspace) hold: Option<Option<(f32, Option<MediaId>)>>,
    /// The sidebar scrolls `current` into view once after it changes.
    pub(in crate::ui::workspace) reveal_current: bool,
    /// A folder clicked in the sidebar that the board is scrolling to.
    pub(in crate::ui::workspace) glide: Option<Glide>,
    /// The board's scroll offset and active photo when the sidebar last
    /// followed them: a hand scroll follows the folder at the top, a new
    /// active photo its own folder.
    pub(in crate::ui::workspace) spy: Option<(f32, Option<MediaId>)>,
    /// The board was last scrolled by hand rather than by a new active photo.
    pub(in crate::ui::workspace) scrolled: bool,
    /// Photos were just moved to other folders: the photo the view holds
    /// still on once the board is arranged again (`None`: no photo in view
    /// stayed), and the arrangement the move was made in. See
    /// [`PhotoSortApp::board_hold_view`].
    pub(in crate::ui::workspace) held: Option<(u64, Option<(MediaId, f32)>)>,
    /// The board scrolls back to its top once, after the folders shown change.
    pub(in crate::ui::workspace) to_top: bool,
    /// The sidebar's scroll offset and height in the last frame.
    pub(in crate::ui::workspace) tree_view: (f32, f32),
    /// The folders as they are on disk now, shown while "Show original" or
    /// the backslash key is held; the planned folders come back on release.
    pub(in crate::ui::workspace) original: bool,
    /// "Show original" was held down in the last frame.
    pub(in crate::ui::workspace) original_button: bool,
    /// The folders shown before the original layout was, restored after it.
    pub(in crate::ui::workspace) focus_before: Option<Vec<String>>,
    /// A selection rectangle being dragged from empty space in the board:
    /// where it started (in board coordinates) and the photos selected
    /// before it, kept when Shift or Ctrl/Cmd was held.
    pub(in crate::ui::workspace) marquee: Option<(egui::Pos2, Vec<MediaId>)>,
    /// A photo being renamed in the preview's title: (photo, typed name).
    pub(in crate::ui::workspace) renaming: Option<(MediaId, String)>,
    pub(in crate::ui::workspace) rename_focus: bool,
    /// A folder or photo name field had focus in the last frame.
    pub(in crate::ui::workspace) typing: bool,
    /// Planned changes when the board was last arranged: photos and videos
    /// that move or are renamed, a RAW counted with its JPEG, and new
    /// folders that stay empty.
    pub(in crate::ui::workspace) changes: usize,
    /// "Reset changes" is asking for confirmation.
    pub(in crate::ui::workspace) confirm_reset: bool,
    /// Faces: who each folder shows and each person's face.
    pub(in crate::ui::workspace) people: people::People,
    /// The single preview was chosen over the contact sheet for a selection
    /// of this many photos; another selection shows the sheet again.
    pub(in crate::ui::workspace) single: Option<usize>,
    /// The board's search field is open in a narrow header, where it is
    /// otherwise a magnifier button.
    pub(in crate::ui::workspace) searching: bool,
    /// The frame in which the folder sidebar was drawn at the window's edge;
    /// the board then leaves it out.
    pub(in crate::ui::workspace) sidebar_frame: Option<u64>,
    /// What fits beside the board in this window.
    pub(in crate::ui::workspace) layout: BoardLayout,
    /// The preview, when it does not fit beside the board, is open over it.
    pub(in crate::ui::workspace) preview_open: bool,
    /// The folders, when the sidebar does not fit, are open in a popover.
    pub(in crate::ui::workspace) folders_open: bool,
    /// Counts the times the board was arranged, so its row layout knows
    /// when the sections or the photos' shapes and turns may have changed.
    pub(in crate::ui::workspace) arranged: u64,
    /// The board's rows as last laid out; reused while nothing they depend
    /// on has changed.
    pub(in crate::ui::workspace) rows: Option<Arc<BoardRows>>,
    /// Photos whose rows may need laying out again.
    pub(in crate::ui::workspace) reshaped: Reshaped,
    /// When photos' new shapes last moved the rows (egui time): more
    /// arriving soon after wait a moment, so the board settles in a few
    /// moves instead of one per photo.
    pub(in crate::ui::workspace) reshaped_at: Option<f64>,
    /// A photo's shape changed the rows: set when they are laid out again.
    pub(in crate::ui::workspace) reflowed: bool,
    /// When the board, opened before any of its photos' shapes were known,
    /// started waiting for the first screenful of them; see `SHAPES_WAIT`.
    pub(in crate::ui::workspace) shapes_wait: Option<std::time::Instant>,
    /// The tiles and headers easing to their new places.
    pub(in crate::ui::workspace) reflow: reflow::Reflow<Slot, BoardRowsKey>,
    /// Background work the board has yet to catch up with.
    pub(in crate::ui::workspace) refresh: Refresh,
    /// The folders the grouping proposes, while no folder is edited by hand.
    pub(in crate::ui::workspace) proposal: Option<(ProposalKey, Arc<HashMap<MediaId, String>>)>,
    /// Every photo's folder as last arranged.
    pub(in crate::ui::workspace) inputs: Option<Inputs>,
    pub(in crate::ui::workspace) name_days: NameDays,
}

/// What sits beside Organize's board. As the window narrows the preview
/// gives way first and opens over the board on request; then the folder
/// sidebar folds into a button on the board's header.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(in crate::ui::workspace) struct BoardLayout {
    pub sidebar: bool,
    pub preview: bool,
}

impl Default for BoardLayout {
    fn default() -> Self {
        Self {
            sidebar: true,
            preview: true,
        }
    }
}

/// The board keeps at least this width beside the preview: its header and
/// two rows of small tiles.
pub(super) const BOARD_MIN: f32 = 300.0;

/// Beside the sidebar alone the board keeps a little more, so a narrow
/// window gives the photos the room rather than the folder list.
pub(super) const BOARD_MIN_BESIDE_SIDEBAR: f32 = 360.0;

/// The narrowest the preview gets: its controls need about this in two rows.
pub(super) const PREVIEW_MIN: f32 = 330.0;

/// What fits in `room` (the width for the sidebar, board and preview) with a
/// `sidebar` this wide.
pub(in crate::ui::workspace) fn board_layout(room: f32, sidebar: f32) -> BoardLayout {
    let sidebar_fits = room >= sidebar + BOARD_MIN_BESIDE_SIDEBAR;
    BoardLayout {
        sidebar: sidebar_fits,
        preview: sidebar_fits && room >= sidebar + BOARD_MIN + BOARD_GAP + PREVIEW_MIN,
    }
}

/// The space between Organize's panels, and under the bar above them.
pub(in crate::ui::workspace) const BOARD_GAP: f32 = 10.0;

pub(super) const HEADER: f32 = 44.0;

/// The inset around a board tile's photo, as `library::card` draws it.
pub(super) const TILE_INSET: f32 = 6.0;

/// The narrowest a board tile gets, so its name and details stay readable.
pub(super) const MIN_TILE: f32 = 104.0;

pub(super) fn leaf(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}

pub(super) fn join(parent: &str, name: &str) -> String {
    if parent.is_empty() {
        name.to_owned()
    } else {
        format!("{parent}/{name}")
    }
}

/// Whether folder `source` can move into `target`: not into itself, a
/// folder inside it, or the parent it is already in.
pub(super) fn can_nest(source: &str, target: &str) -> bool {
    !source.is_empty()
        && !within(target, source)
        && source.rsplit_once('/').map_or("", |(p, _)| p) != target
}

/// A folder being dragged in the sidebar onto another folder.
pub(in crate::ui::workspace) struct FolderDrag(pub(in crate::ui::workspace) String);

/// What a folder's right-click menu, drag or the new-folder button asked for.
pub(in crate::ui::workspace) enum FolderAction {
    /// Shows only this folder (`None`: every folder again).
    ShowOnly(Option<String>),
    NewInside(String),
    Rename(String),
    MoveSelected(String),
    /// Moves a folder into another (`""`: the top level).
    Nest(String, String),
    /// Puts a folder inside a new folder made where it is.
    Wrap(String),
    Reveal(PathBuf),
    Trash(String),
    /// Reviews moving a folder that exists on disk to Trash, with every
    /// file and empty folder inside it.
    TrashFolder(PathBuf),
    Remove(String),
    StartOver,
    /// Grouped by faces: the first folder's person is the second's.
    SamePerson(String, String),
}

/// Whether a section in folder `path` (`None`: staying in place) is shown
/// while the `focus` folders are chosen.
pub(super) fn shows(focus: &[String], path: Option<&str>) -> bool {
    focus.is_empty() || path.is_some_and(|path| focus.iter().any(|f| within(path, f)))
}

/// The folders to show, without those inside another one: they are shown
/// with it already.
pub(super) fn outermost(focus: Vec<String>) -> Vec<String> {
    let mut chosen: Vec<String> = Vec::new();
    for folder in focus {
        if !chosen.iter().any(|c| within(&folder, c)) {
            chosen.retain(|c| !within(c, &folder));
            chosen.push(folder);
        }
    }
    chosen
}

/// Whether sidebar folder `folder` holds a section in folder `path`
/// (`None`: staying in place). The library folder, the top row, holds
/// every item.
pub(super) fn in_folder(folder: &str, path: Option<&str>) -> bool {
    folder.is_empty() || path.is_some_and(|path| within(path, folder))
}

pub(super) fn within(path: &str, folder: &str) -> bool {
    folder.is_empty()
        || path == folder
        || path
            .strip_prefix(folder)
            .is_some_and(|rest| rest.starts_with('/'))
}

/// The heading over photos outside every proposed folder. Until an
/// analysis-based grouping has a result, they are waiting, not staying.
pub(in crate::ui::workspace) fn unplaced_title(pending: Option<Pending>) -> &'static str {
    match pending {
        None => "Not moving",
        Some(Pending::Running) => "Grouping…",
        Some(_) => "Not grouped yet",
    }
}
