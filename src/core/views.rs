//! Durable presentation state. Contains no file decisions or model results.
use super::{browsing, delete_review::Category, inspection, model::*};
use serde::{Deserialize, Serialize};
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum GroupMode {
    #[default]
    Current,
    Date,
    Camera,
    Location,
    Visual,
    Faces,
    Mixed,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Bookmark {
    #[serde(skip)]
    pub missing_focus: bool,
    pub editor: Option<EditorBookmark>,
    pub active: Option<MediaId>,
    pub selected: Vec<MediaId>,
    pub anchor: Option<MediaId>,
    pub comparison: Vec<MediaId>,
    pub review: bool,
    pub inspector: bool,
    pub query: String,
    pub filter: browsing::Filter,
    pub browse: browsing::Options,
    pub navigator: browsing::tree::State,
    pub group_anchor: Option<MediaId>,
    pub group_mode: GroupMode,
    pub delete_current: Option<MediaId>,
    pub delete_categories: Vec<Category>,
    /// Fix Rotation's "Suggestions only" switch, kept only once detection
    /// has found something to show: None means on. Views saved before this
    /// could not tell the two apart, so the old key is left unread.
    #[serde(rename = "rotation_suggestions_only")]
    pub rotation_queue_only: Option<bool>,
    pub pick_focus: bool,
    pub view: inspection::View,
    pub independent_views: HashMap<u64, inspection::View>,
    pub sync_views: bool,
    pub scroll: f32,
}
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct EditorBookmark {
    pub focused: Option<MediaId>,
    pub anchor: Option<MediaId>,
    pub selected: Vec<MediaId>,
    pub folders: Vec<String>,
    pub folder_anchor: Option<String>,
    pub folder: String,
    pub photo_scroll: f32,
    pub folder_scroll: f32,
    pub compact_folders: bool,
    pub collapsed: std::collections::BTreeSet<browsing::tree::Key>,
}
impl EditorBookmark {
    fn ids(&self) -> impl Iterator<Item = MediaId> + '_ {
        self.selected
            .iter()
            .copied()
            .chain(self.focused)
            .chain(self.anchor)
    }
    fn ids_mut(&mut self) -> impl Iterator<Item = &mut MediaId> {
        self.selected
            .iter_mut()
            .chain(self.focused.iter_mut())
            .chain(self.anchor.iter_mut())
    }
}
impl Default for Bookmark {
    fn default() -> Self {
        Self {
            missing_focus: false,
            editor: None,
            active: None,
            selected: vec![],
            anchor: None,
            comparison: vec![],
            review: false,
            inspector: false,
            query: String::new(),
            filter: Default::default(),
            browse: Default::default(),
            navigator: Default::default(),
            group_anchor: None,
            group_mode: GroupMode::Current,
            delete_current: None,
            delete_categories: Category::ALL.to_vec(),
            rotation_queue_only: None,
            pick_focus: false,
            view: Default::default(),
            independent_views: HashMap::new(),
            sync_views: true,
            scroll: 0.0,
        }
    }
}
impl Bookmark {
    pub fn ids(&self) -> impl Iterator<Item = MediaId> + '_ {
        self.active
            .into_iter()
            .chain(self.selected.iter().copied())
            .chain(self.comparison.iter().copied())
            .chain(self.delete_current)
            .chain(self.group_anchor)
            .chain(self.anchor)
            .chain(self.editor.iter().flat_map(EditorBookmark::ids))
    }
    fn reconcile(
        &mut self,
        valid: &impl Fn(MediaId) -> bool,
        valid_file: &impl Fn(MediaId) -> bool,
    ) {
        self.missing_focus = self.active.is_some_and(|id| !valid(id));
        self.active = self.active.filter(|id| valid(*id));
        self.make_storable();
        if let Some(editor) = self.editor.as_mut() {
            editor.selected.retain(|id| valid_file(*id));
            editor.focused = editor.focused.filter(|id| valid_file(*id));
            editor.anchor = editor.anchor.filter(|id| valid_file(*id));
            for offset in [&mut editor.photo_scroll, &mut editor.folder_scroll] {
                *offset = offset.max(0.0);
            }
        }
        self.selected.retain(|id| valid(*id));
        self.anchor = self.anchor.filter(|id| valid(*id));
        if self.comparison.len() > 9 || self.comparison.iter().any(|id| !valid(*id)) {
            self.comparison.clear();
        }
        self.delete_current = self.delete_current.filter(|id| valid(*id));
        self.group_anchor = self.group_anchor.filter(|id| valid(*id));
        if self.group_anchor.is_none() {
            self.browse.group = None;
        }
        self.scroll = self.scroll.max(0.0);
        // A view saved zoomed out past Fit comes back at Fit. 1:1 views
        // are limited when their photo is laid out again.
        self.view = self.view.clamped(None);
        self.independent_views.retain(|slot, v| {
            *v = v.clamped(None);
            *slot < 9
        });
    }
    /// What JSON cannot hold goes back to its default: serde_json writes
    /// NaN and infinity as `null`, which would make the whole file
    /// unreadable, and refuses folder paths that are not UTF-8.
    fn make_storable(&mut self) {
        if let Some(editor) = self.editor.as_mut() {
            for offset in [&mut editor.photo_scroll, &mut editor.folder_scroll] {
                if !offset.is_finite() {
                    *offset = 0.0;
                }
            }
        }
        if !self.scroll.is_finite() {
            self.scroll = 0.0;
        }
        for view in std::iter::once(&mut self.view).chain(self.independent_views.values_mut()) {
            if !view.zoom.is_finite() || view.pan.iter().any(|n| !n.is_finite()) {
                *view = Default::default();
            }
        }
        let folder = &self.browse.folder;
        if folder
            .path
            .iter()
            .chain(&folder.also)
            .any(|p| p.to_str().is_none())
        {
            self.browse.folder = Default::default();
        }
        self.navigator.collapsed.retain(|key| match key {
            browsing::tree::Key::Folder(path) => path.to_str().is_some(),
            _ => true,
        });
    }
}
/// The saved views format.
const VERSION: u32 = 2;
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Saved {
    pub step: Option<Step>,
    pub bookmarks: HashMap<Step, Bookmark>,
    pub fingerprints: HashMap<MediaId, Fingerprint>,
}
impl Saved {
    pub fn reconcile(&mut self, media: &[Media]) {
        self.reconcile_identities(
            &media.iter().map(|m| (m.id, m.fingerprint)).collect(),
            &HashMap::new(),
        );
    }
    pub fn reconcile_catalog(&mut self, catalog: &super::catalog::Catalog) {
        self.reconcile_identities(
            &catalog
                .media
                .iter()
                .map(|m| (m.id, m.fingerprint))
                .collect(),
            &catalog.supporting_fingerprints,
        );
    }
    fn reconcile_identities(
        &mut self,
        media: &HashMap<MediaId, Fingerprint>,
        supporting: &HashMap<MediaId, Fingerprint>,
    ) {
        let same = |current: Option<&Fingerprint>, saved: &Fingerprint| {
            current.is_some_and(|current| current.unchanged(saved))
        };
        let valid = |id| {
            self.fingerprints
                .get(&id)
                .is_some_and(|f| same(media.get(&id), f))
        };
        let valid_file = |id| {
            valid(id)
                || self
                    .fingerprints
                    .get(&id)
                    .is_some_and(|f| same(supporting.get(&id), f))
        };
        for view in self.bookmarks.values_mut() {
            view.reconcile(&valid, &valid_file);
        }
        self.fingerprints
            .retain(|id, f| same(media.get(id).or_else(|| supporting.get(id)), f));
    }
    /// Checkpoints reuse the scan's supporting-file identities. No UI-thread IO.
    pub fn capture_catalog_fingerprints(
        &mut self,
        catalog: &super::catalog::Catalog,
        index: &HashMap<MediaId, usize>,
    ) {
        self.capture_fingerprints(&catalog.media, index);
        for id in self
            .bookmarks
            .values()
            .flat_map(|view| view.editor.iter())
            .flat_map(EditorBookmark::ids)
        {
            if let Some(fingerprint) = catalog.supporting_fingerprints.get(&id) {
                self.fingerprints.insert(id, *fingerprint);
            }
        }
    }
    pub fn capture_fingerprints(&mut self, media: &[Media], index: &HashMap<MediaId, usize>) {
        self.fingerprints = self
            .bookmarks
            .values()
            .flat_map(Bookmark::ids)
            .filter_map(|id| {
                index
                    .get(&id)
                    .and_then(|i| media.get(*i))
                    .map(|m| (id, m.fingerprint))
            })
            .collect();
    }
    pub fn relocate(&mut self, moves: &[(MediaId, MediaId, Fingerprint)]) {
        let mapping: HashMap<_, _> = moves.iter().map(|(a, b, f)| (*a, (*b, *f))).collect();
        for view in self.bookmarks.values_mut() {
            for id in view
                .active
                .iter_mut()
                .chain(view.selected.iter_mut())
                .chain(view.comparison.iter_mut())
                .chain(view.delete_current.iter_mut())
                .chain(view.group_anchor.iter_mut())
                .chain(view.anchor.iter_mut())
                .chain(view.editor.iter_mut().flat_map(EditorBookmark::ids_mut))
            {
                if let Some((new, _)) = mapping.get(id) {
                    *id = *new;
                }
            }
            // Folder paths may have moved; media focus remains the stable navigation anchor.
            if moves.iter().any(|(old, new, _)| old != new) {
                view.browse.folder = Default::default();
            }
        }
        for (old, (new, fingerprint)) in mapping {
            if self.fingerprints.remove(&old).is_some() {
                self.fingerprints.insert(new, fingerprint);
            }
        }
    }
    /// Merge only bookmarks that refer to verified arrivals. Unrelated destination
    /// workflows retain their own state. No catalog scan or image work is needed.
    pub fn import_relocated(
        &mut self,
        source: &Self,
        moves: &[(MediaId, MediaId, Fingerprint)],
    ) -> bool {
        let arrivals: HashMap<_, _> = moves
            .iter()
            .filter(|(old, new, _)| old != new && source.fingerprints.contains_key(old))
            .map(|(old, new, fingerprint)| (*old, (*new, *fingerprint)))
            .collect();
        let mut incoming = Self {
            step: source.step,
            bookmarks: source
                .bookmarks
                .iter()
                .filter(|(_, view)| view.ids().any(|id| arrivals.contains_key(&id)))
                .map(|(step, view)| (*step, view.clone()))
                .collect(),
            fingerprints: arrivals
                .keys()
                .filter_map(|id| source.fingerprints.get(id).map(|f| (*id, *f)))
                .collect(),
        };
        if incoming.bookmarks.is_empty() {
            return false;
        }
        incoming.relocate(moves);
        for view in incoming.bookmarks.values_mut() {
            view.reconcile(&|id| incoming.fingerprints.contains_key(&id), &|id| {
                incoming.fingerprints.contains_key(&id)
            });
            view.active = view.active.or_else(|| view.selected.first().copied());
            view.missing_focus = false;
            // Folder paths, generated group numbers and scroll offsets belong to
            // the source inventory. Keep layout/inspection preferences and use
            // media identities to restore focus in the destination inventory.
            view.browse.folder = Default::default();
            view.browse.group = None;
            view.navigator.collapsed.clear();
            view.scroll = 0.0;
            if let Some(editor) = &mut view.editor {
                editor.folders.clear();
                editor.folder_anchor = None;
                editor.collapsed.clear();
                editor.folder.clear();
                editor.photo_scroll = 0.0;
                editor.folder_scroll = 0.0;
            }
        }
        if incoming
            .step
            .is_some_and(|step| incoming.bookmarks.contains_key(&step))
        {
            self.step = incoming.step;
        }
        self.bookmarks.extend(incoming.bookmarks);
        self.fingerprints.extend(incoming.fingerprints);
        // Drop identities owned only by overwritten bookmarks, without touching
        // fingerprints used by the destination's unrelated workflow bookmarks.
        let referenced: std::collections::HashSet<_> =
            self.bookmarks.values().flat_map(Bookmark::ids).collect();
        self.fingerprints.retain(|id, _| referenced.contains(id));
        true
    }
    pub fn path(root: &Path) -> PathBuf {
        let root: PathBuf = root.components().collect();
        dir(&super::session::data_dir()).join(format!(
            "{}.json",
            blake3::hash(root.as_os_str().as_encoded_bytes()).to_hex()
        ))
    }
    pub fn load(root: &Path) -> anyhow::Result<Self> {
        let path = Self::path(root);
        if !path.exists() {
            return Ok(Self::default());
        }
        // Views saved in another format open as new; they are only presentation.
        let (version, saved): (u32, serde_json::Value) =
            serde_json::from_slice(&std::fs::read(path)?)?;
        if version != VERSION {
            return Ok(Self::default());
        }
        Ok(serde_json::from_value(saved)?)
    }
    pub fn save(&self, root: &Path) -> anyhow::Result<()> {
        let mut saved = self.clone();
        saved
            .bookmarks
            .values_mut()
            .for_each(Bookmark::make_storable);
        super::metadata::atomic_write(&Self::path(root), &serde_json::to_vec(&(VERSION, saved))?)
    }
}

/// Every folder's saved step and views, under the app's data folder.
fn dir(data: &Path) -> PathBuf {
    data.join("views")
}
/// Forgets the saved step and views of every folder, so each one opens as if
/// it had never been opened. Staged changes, preferences and models live
/// elsewhere in `data` and are kept. Only the files this app names there go
/// (see [`Saved::path`]), and the folder once nothing else is in it: the data
/// folder can be one the user chose, with a "views" folder of their own.
pub fn forget_all(data: &Path) -> std::io::Result<()> {
    let dir = dir(data);
    let entries = match std::fs::read_dir(&dir) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        entries => entries?,
    };
    for entry in entries {
        let entry = entry?;
        let name = entry.file_name();
        let saved = name.to_str().is_some_and(|name| {
            name.strip_suffix(".json").is_some_and(|hash| {
                hash.len() == 64 && hash.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
            })
        }) || super::operations::is_temporary_name(&name);
        if saved && entry.file_type()?.is_file() {
            std::fs::remove_file(entry.path())?;
        }
    }
    match std::fs::remove_dir(&dir) {
        Err(e) if e.kind() == std::io::ErrorKind::DirectoryNotEmpty => Ok(()),
        result => result,
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn forgetting_folders_removes_only_saved_views() {
        let data = tempfile::tempdir().unwrap();
        let saved = |name: &str| format!("views/{}.json", blake3::hash(name.as_bytes()).to_hex());
        let kept = ["sessions/a.json", "preferences.json", "models/m.onnx"];
        for file in [saved("a"), saved("b")]
            .iter()
            .chain(&kept.map(String::from))
        {
            let path = data.path().join(file);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, b"{}").unwrap();
        }
        super::forget_all(data.path()).unwrap();
        assert!(!data.path().join("views").exists());
        for file in kept {
            assert!(data.path().join(file).exists(), "{file} was removed");
        }
        // Nothing left to forget is not an error.
        super::forget_all(data.path()).unwrap();

        // PHOTOSORT_DATA_ROOT can name a drive or a photo folder that has a
        // "views" folder of its own: only the saved views go.
        let theirs = [
            "views/beach.jpg",
            "views/2024/sunset.jpg",
            "views/notes.json",
        ];
        for file in [saved("c")].iter().chain(&theirs.map(String::from)) {
            let path = data.path().join(file);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, b"photo").unwrap();
        }
        super::forget_all(data.path()).unwrap();
        assert!(!data.path().join(saved("c")).exists());
        for file in theirs {
            assert!(data.path().join(file).exists(), "{file} was removed");
        }
    }
    #[test]
    fn views_json_cannot_hold_are_saved_as_defaults_and_still_open() {
        use super::*;
        let root = tempfile::tempdir().unwrap();
        let mut view = Bookmark {
            scroll: f32::NAN,
            query: "kept".into(),
            ..Default::default()
        };
        view.view.zoom = f32::INFINITY;
        #[cfg(unix)]
        {
            use std::os::unix::ffi::OsStrExt;
            let latin1 = root.path().join(std::ffi::OsStr::from_bytes(b"F\xe9vrier"));
            view.browse.folder.path = Some(latin1.clone());
            view.navigator
                .collapsed
                .insert(browsing::tree::Key::Folder(latin1));
        }
        let saved = Saved {
            step: Some(Step::Cull),
            bookmarks: HashMap::from([(Step::Cull, view)]),
            ..Default::default()
        };
        saved.save(root.path()).unwrap();
        let loaded = Saved::load(root.path()).unwrap();
        let view = &loaded.bookmarks[&Step::Cull];
        assert_eq!(view.query, "kept");
        assert_eq!(view.scroll, 0.0);
        assert_eq!(view.view, inspection::View::default());
        assert_eq!(view.browse.folder, Default::default());
        assert!(view.navigator.collapsed.is_empty());
    }
}
