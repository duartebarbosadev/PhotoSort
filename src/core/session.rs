use super::{metadata::atomic_write, model::*};
use anyhow::Result;
use serde::{Deserialize, Serialize};
use std::{
    collections::{HashMap, HashSet},
    path::{Path, PathBuf},
};

/// The app's folder under the system's data and cache folders. The 2.x app
/// used the same name. What it left there has other names (its own files in
/// `models`, `folder-views`, its caches) and is never read, changed or
/// removed: this app only touches the entries it creates itself.
const FOLDER: &str = "PhotoSort";

/// The other file of a pair and the choice made for the two.
pub type PairChoices = HashMap<MediaId, (MediaId, super::delete_review::FormatChoice)>;

/// Application data (preferences, sessions, saved views, models). Set
/// `PHOTOSORT_DATA_ROOT` to relocate it, e.g. for portable or isolated runs.
pub fn data_dir() -> PathBuf {
    if let Some(root) = root_override("PHOTOSORT_DATA_ROOT") {
        return resolved(root);
    }
    isolated_root("data").unwrap_or_else(|| {
        resolved(
            dirs::data_local_dir()
                .unwrap_or_else(std::env::temp_dir)
                .join(FOLDER),
        )
    })
}
/// Operation journals refuse a path that passes through a link, and the data
/// folder can sit behind one: `C:\Users` moved through a junction, a linked
/// `/home` or `~/.local/share`, a linked `PHOTOSORT_DATA_ROOT`. The links are
/// followed once, the first time the folder is asked for, so every path
/// derived from it is a real one for the rest of the run.
fn resolved(path: PathBuf) -> PathBuf {
    static RESOLVED: std::sync::Mutex<Option<(PathBuf, PathBuf)>> = std::sync::Mutex::new(None);
    let mut known = RESOLVED
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    if let Some((asked, real)) = &*known
        && *asked == path
    {
        return real.clone();
    }
    let real = without_links(&path);
    *known = Some((path, real.clone()));
    real
}
/// The folder may not exist yet on a first run: the deepest part that does is
/// resolved and the rest is appended as written.
fn without_links(path: &Path) -> PathBuf {
    for ancestor in path.ancestors() {
        // Not `Path::canonicalize`: on Windows that returns a `\\?\` path, which
        // the model runtime and other native code do not all accept.
        if let Ok(real) = dunce::canonicalize(ancestor) {
            return match path.strip_prefix(ancestor) {
                Ok(rest) if !rest.as_os_str().is_empty() => real.join(rest),
                _ => real,
            };
        }
    }
    path.to_path_buf()
}
/// Regenerable caches. `PHOTOSORT_CACHE_ROOT` relocates them.
pub fn cache_dir() -> PathBuf {
    root_override("PHOTOSORT_CACHE_ROOT")
        .or_else(|| isolated_root("cache"))
        .unwrap_or_else(|| {
            dirs::cache_dir()
                .unwrap_or_else(std::env::temp_dir)
                .join(FOLDER)
        })
        .join("proxy-v1")
}
/// Tests and examples never touch the user's real data or caches: each
/// process gets its own temporary root (in the system temp folder).
fn isolated_root(kind: &str) -> Option<PathBuf> {
    if !cfg!(any(test, feature = "test-isolation")) {
        return None;
    }
    static ROOT: std::sync::OnceLock<Option<PathBuf>> = std::sync::OnceLock::new();
    // Statics are never dropped, so the folder is removed when the process exits.
    // nextest runs every test in its own process, which would otherwise leave
    // one folder behind per test.
    extern "C" fn remove_root() {
        if let Some(Some(path)) = ROOT.get() {
            let _ = std::fs::remove_dir_all(path);
        }
    }
    unsafe extern "C" {
        fn atexit(callback: extern "C" fn()) -> std::ffi::c_int;
    }
    let root = ROOT.get_or_init(|| {
        let dir = tempfile::Builder::new()
            .prefix("photosort-test-")
            .tempdir()
            .ok()?;
        // SAFETY: registers a plain function with the C runtime, once per process.
        unsafe { atexit(remove_root) };
        Some(dir.keep())
    });
    // Journals refuse symlinked paths; macOS temp lives under the /var link.
    let path = root.as_deref()?;
    Some(
        path.canonicalize()
            .unwrap_or_else(|_| path.to_path_buf())
            .join(kind),
    )
}
/// Only absolute paths are honoured, so a stray relative value cannot scatter
/// state into whatever the working directory happens to be.
fn root_override(name: &str) -> Option<PathBuf> {
    let path = PathBuf::from(std::env::var_os(name)?);
    path.is_absolute().then_some(path)
}
#[derive(Clone, Default, Serialize, Deserialize)]
pub struct Session {
    #[serde(default)]
    pub manual_groups: std::sync::Arc<super::manual_groups::ManualGroups>,
    /// General scene membership is independent of Cull/Pick Best subject groups.
    #[serde(default)]
    pub scene_groups: std::sync::Arc<super::manual_groups::ManualGroups>,
    #[serde(default)]
    pub organize: Option<super::organize::Intent>,
    pub decisions: HashMap<MediaId, Decision>,
    /// Shared with the open catalog's own map, so a save copies none of it.
    pub fingerprints: Shared<HashMap<MediaId, Fingerprint>>,
    /// Photos whose Easy Delete suggestion was already staged. A later analysis
    /// never stages it again, so a photo the user chose to keep stays kept.
    /// Discarding staged choices forgets it, so the suggestions return.
    #[serde(default, rename = "staged_suggestions")]
    pub suggested: HashSet<MediaId>,
    /// The same for Pick Best's suggestions, kept apart: a photo Easy Delete
    /// kept can still be one Pick Best suggests moving to Trash.
    #[serde(default, rename = "staged_pick_suggestions")]
    pub pick_suggested: HashSet<MediaId>,
    /// Photos whose Fix Rotation suggestion was already staged, kept apart
    /// from Easy Delete's: one photo can be a suggestion in both steps.
    #[serde(default, rename = "staged_rotations")]
    pub rotations_staged: HashSet<MediaId>,
    /// Photos whose turns were chosen by hand, in Fix Rotation or any other
    /// step. Fix Rotation's Accept all suggestions leaves them as they are.
    #[serde(default, rename = "rotated_by_hand")]
    pub rotations_by_hand: HashSet<MediaId>,
    /// The step each Trash mark was made in; other steps show it dimmed.
    #[serde(default)]
    pub trash_steps: HashMap<MediaId, super::model::Step>,
    /// Photos whose Keep or Trash was chosen by hand, in any step. Accept
    /// all suggestions leaves them as they are.
    #[serde(default, rename = "decided_by_hand")]
    pub by_hand: HashSet<MediaId>,
    /// Of those, the photos last chosen in Pick Best's Same subject mode:
    /// its Similar mode leaves them as they are, and the other way round.
    #[serde(default)]
    pub pick_subject_hand: HashSet<MediaId>,
    /// The same for its Similar mode.
    #[serde(default)]
    pub pick_similar_hand: HashSet<MediaId>,
    /// The choice last made for each pair of two files of one shot, by the
    /// pair's first file, with its other file. The choice for the whole
    /// group changes these pairs and leaves others decided by hand.
    #[serde(default)]
    pub pair_choices: PairChoices,
    /// What this folder's unfinished file plan does not say itself, while
    /// that plan waits for Retry. An earlier build skips it; one that
    /// cannot be read is dropped and never costs the staged choices.
    #[serde(
        default,
        rename = "waiting_for_retry",
        skip_serializing_if = "Option::is_none",
        deserialize_with = "readable"
    )]
    pub waiting: Option<Waiting>,
}
/// What the changes that wait for Retry do not say themselves, kept with
/// them so that nothing the list named goes unsaid: the "did not finish"
/// card and the list of what is left show it, and the result of the Retry
/// names the folders again. Saved with the staged choices, so it is said
/// again when the folder is opened later and its unfinished plan is found.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Waiting {
    /// Folders the list removed or sent to the Trash that the runs so far
    /// kept. Their step is over, so what is left to retry never names them.
    #[serde(default)]
    pub kept_folders: Vec<super::operations::KeptFolder>,
    /// The Apply that stopped also listed Trash marks, ratings or
    /// rotations. They wait for the moves, so none of them was applied.
    #[serde(default)]
    pub staged: bool,
}
impl Waiting {
    pub fn is_empty(&self) -> bool {
        self.kept_folders.is_empty() && !self.staged
    }
}
/// A value that reads, or nothing: whatever else is in its place, a later
/// build's spelling say, is skipped like a field that is not known.
fn readable<'de, D, T>(deserializer: D) -> Result<Option<T>, D::Error>
where
    D: serde::Deserializer<'de>,
    T: serde::de::DeserializeOwned,
{
    let value = serde_json::Value::deserialize(deserializer)?;
    Ok(serde_json::from_value(value).ok())
}
pub(crate) fn session_path(root: &Path) -> PathBuf {
    // Equivalent trailing separators must not create different session stores.
    let root: PathBuf = root.components().collect();
    data_dir().join("sessions").join(format!(
        "{}.json",
        blake3::hash(root.as_os_str().as_encoded_bytes()).to_hex()
    ))
}
impl Session {
    pub fn manual_group_ids(&self) -> impl Iterator<Item = MediaId> + '_ {
        self.manual_groups.ids().chain(self.scene_groups.ids())
    }
    pub fn load(root: &Path) -> Result<Self> {
        Ok(Self::load_or_set_aside(root)?.0)
    }
    /// A damaged session file must never lock the user out of their library.
    /// It is renamed aside, kept for inspection, and an empty session starts;
    /// the returned path names the kept copy so the caller can say so.
    pub fn load_or_set_aside(root: &Path) -> Result<(Self, Option<PathBuf>)> {
        let p = session_path(root);
        let bytes = match std::fs::read(&p) {
            Ok(bytes) => bytes,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                return Ok((Self::default(), None));
            }
            Err(e) => return Err(e.into()),
        };
        match serde_json::from_slice(&bytes) {
            Ok(session) => Ok((session, None)),
            Err(error) => {
                let stamp = std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .unwrap_or_default()
                    .as_millis();
                let kept = p.with_extension(format!("damaged-{stamp}.json"));
                std::fs::rename(&p, &kept)?;
                tracing::warn!(path = %kept.display(), %error, "set aside a damaged session file");
                Ok((Self::default(), Some(kept)))
            }
        }
    }
    pub fn save(&self, root: &Path) -> Result<()> {
        atomic_write(&session_path(root), &serde_json::to_vec(self)?)
    }
    /// Migrate review intent using the executor's verified results, not guessed
    /// paths or new filesystem reads. Moves do not apply ratings/Trash decisions.
    pub fn apply_report(&mut self, report: &super::operations::Report, media: &[Media]) {
        report.settle_decisions(media, &mut self.decisions);
        // A turn back can be all that is staged for a photo. Without the file
        // it is about, it would be dropped when the folder is read again.
        for source in report.turned() {
            let id = MediaId::for_path(&source.path);
            if self.decisions.contains_key(&id) && !self.fingerprints.contains_key(&id) {
                self.fingerprints.insert(id, source.fingerprint);
            }
        }
        self.apply_verified_identities(&report.relocated);
        if report.remaining.output_root.is_some() && report.remaining.actions.is_empty() {
            self.organize = None;
        }
    }
    /// Adopt executor-verified identities while retaining unrelated staged edits.
    pub fn apply_verified_identities(&mut self, changes: &[(MediaId, MediaId, Fingerprint)]) {
        if let Some(intent) = &mut self.organize {
            intent.relocate(changes);
        }
        for groups in [&mut self.manual_groups, &mut self.scene_groups] {
            std::sync::Arc::make_mut(groups).relocate(changes);
        }
        remap_media_ids(&mut self.decisions, changes);
        remap_media_ids(&mut self.trash_steps, changes);
        remap_media_ids(&mut self.pair_choices, changes);
        let moved: HashMap<_, _> = changes.iter().map(|(old, new, _)| (*old, *new)).collect();
        for (other, _) in self.pair_choices.values_mut() {
            *other = moved.get(other).copied().unwrap_or(*other);
        }
        for (old, new, _) in changes {
            for staged in [
                &mut self.suggested,
                &mut self.pick_suggested,
                &mut self.rotations_staged,
                &mut self.rotations_by_hand,
                &mut self.by_hand,
                &mut self.pick_subject_hand,
                &mut self.pick_similar_hand,
            ] {
                if staged.remove(old) {
                    staged.insert(*new);
                }
            }
        }
        // Fingerprints come from the executor, not from the old entries. Remove
        // every old key first so a later source cannot erase a newly inserted key.
        for (old, _, _) in changes {
            self.fingerprints.remove(old);
        }
        self.fingerprints.extend(
            changes
                .iter()
                .map(|(_, new, fingerprint)| (*new, *fingerprint)),
        );
    }
    /// Preserve existing destination-library decisions while adding relocated
    /// sources. Fingerprints are reconciled by the destination scan afterwards.
    pub fn merge(&mut self, other: Self) {
        for (groups, incoming) in [
            (&mut self.manual_groups, &other.manual_groups),
            (&mut self.scene_groups, &other.scene_groups),
        ] {
            std::sync::Arc::make_mut(groups).merge(incoming);
        }
        self.decisions.extend(other.decisions);
        self.trash_steps.extend(other.trash_steps);
        self.suggested.extend(other.suggested);
        self.pick_suggested.extend(other.pick_suggested);
        self.rotations_staged.extend(other.rotations_staged);
        self.rotations_by_hand.extend(other.rotations_by_hand);
        self.by_hand.extend(other.by_hand);
        self.pick_subject_hand.extend(other.pick_subject_hand);
        self.pick_similar_hand.extend(other.pick_similar_hand);
        self.pair_choices.extend(other.pair_choices);
        self.fingerprints
            .extend(other.fingerprints.iter().map(|(id, f)| (*id, *f)));
    }
    pub fn reconcile(&mut self, media: &[Media]) {
        self.reconcile_files(media, &HashMap::new());
    }
    pub fn reconcile_catalog(&mut self, catalog: &super::catalog::Catalog) {
        self.reconcile_files(&catalog.media, &catalog.supporting_fingerprints);
        if let Some(intent) = &mut self.organize {
            intent.reconcile(catalog);
        }
    }
    fn reconcile_files(&mut self, media: &[Media], supporting: &HashMap<MediaId, Fingerprint>) {
        let mut fingerprints: HashMap<_, _> = media.iter().map(|m| (m.id, m.fingerprint)).collect();
        for groups in [&mut self.manual_groups, &mut self.scene_groups] {
            std::sync::Arc::make_mut(groups).retain(|id| {
                self.fingerprints
                    .get(&id)
                    .zip(fingerprints.get(&id))
                    .is_some_and(|(saved, current)| current.unchanged(saved))
            });
        }
        // An edited file is a new photo: its suggestion may be staged again,
        // and a choice made by hand was about the photo it was.
        for staged in [
            &mut self.suggested,
            &mut self.pick_suggested,
            &mut self.rotations_staged,
            &mut self.rotations_by_hand,
            &mut self.by_hand,
        ] {
            staged.retain(|id| {
                self.fingerprints
                    .get(id)
                    .zip(fingerprints.get(id))
                    .is_some_and(|(saved, current)| current.unchanged(saved))
            });
        }
        fingerprints.extend(
            supporting
                .iter()
                .map(|(id, fingerprint)| (*id, *fingerprint)),
        );
        self.decisions.retain(|id, decision| {
            if supporting.contains_key(id) {
                decision.rating = None;
                decision.turns = 0;
            }
            self.fingerprints
                .get(id)
                .zip(fingerprints.get(id))
                .is_some_and(|(saved, current)| current.unchanged(saved))
        });
        self.fingerprints = fingerprints.into();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(unix)]
    #[test]
    fn a_data_folder_behind_a_link_still_takes_operation_journals() {
        use crate::core::operations::{self, recovery};
        let home = tempfile::tempdir().unwrap();
        let home = home.path().canonicalize().unwrap();
        std::fs::create_dir(home.join("disk")).unwrap();
        std::os::unix::fs::symlink(home.join("disk"), home.join("share")).unwrap();
        // Nothing below the link exists yet, as on a first run.
        let linked = home.join("share/PhotoSort");
        assert!(operations::reject_symlink_components(&linked.join("operations")).is_err());
        let data = without_links(&linked);
        assert_eq!(data, home.join("disk/PhotoSort"));

        let library = home.join("library");
        std::fs::create_dir(&library).unwrap();
        let context = recovery::Context {
            root: library.clone(),
            rotation_only: false,
            media: vec![],
            session: Session::default(),
            views: Default::default(),
        };
        let plan = operations::Plan {
            actions: vec![operations::Action::CreateDirectory {
                path: library.join("2024"),
            }],
            ..Default::default()
        };
        let report = recovery::Store::new(data.join("operations"))
            .execute(&context, &plan, None, || false, |_, _| {})
            .unwrap();
        assert!(report.errors.is_empty() && report.remaining.actions.is_empty());
        assert!(library.join("2024").is_dir());
    }

    #[test]
    fn damaged_session_is_set_aside_instead_of_blocking_the_library() {
        let library = tempfile::tempdir().unwrap();
        let path = session_path(library.path());
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, b"{\"decisions\": {tru").unwrap();
        let (session, kept) = Session::load_or_set_aside(library.path()).unwrap();
        assert!(session.decisions.is_empty());
        let kept = kept.expect("the damaged file is reported");
        assert_eq!(std::fs::read(&kept).unwrap(), b"{\"decisions\": {tru");
        assert!(!path.exists());
        // The next open starts cleanly and a save works as usual.
        assert!(Session::load(library.path()).unwrap().decisions.is_empty());
        session.save(library.path()).unwrap();
        assert!(
            Session::load_or_set_aside(library.path())
                .unwrap()
                .1
                .is_none()
        );
    }
}
