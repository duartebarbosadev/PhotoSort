mod walk;

use super::model::*;
use super::text;
use anyhow::{Context, Result};
use std::{
    collections::{HashMap, HashSet},
    path::{Path, PathBuf},
};

/// Folders an operating system or a NAS keeps for itself: trash, thumbnails
/// and indexes. What is inside is not the library's.
const SYSTEM_FOLDERS: [&str; 12] = [
    ".Trashes",
    ".Trash",
    "$RECYCLE.BIN",
    "System Volume Information",
    ".Spotlight-V100",
    ".fseventsd",
    ".TemporaryItems",
    ".DocumentRevisions-V100",
    "@eaDir",
    "#recycle",
    "@Recycle",
    ".@__thumb",
];

/// True for a folder the scan must not enter or list. The folder the walk
/// starts from is never one, so a library can still be opened anywhere.
pub(crate) fn is_system_folder(entry: &walkdir::DirEntry) -> bool {
    entry.depth() > 0 && entry.file_type().is_dir() && is_system_name(entry.file_name())
}
fn is_system_name(name: &std::ffi::OsStr) -> bool {
    name.to_str().is_some_and(|name| {
        // Linux keeps one trash per user at the top of a volume: ".Trash-1000".
        name.starts_with(".Trash-")
            || SYSTEM_FOLDERS
                .iter()
                .any(|known| name.eq_ignore_ascii_case(known))
    })
}

/// What does not keep a folder alive once Organize has moved its photos out:
/// NAS thumbnail folders, the files a file manager keeps in a folder for
/// itself and AppleDouble files. Trash and volume folders are not in these
/// lists; a folder holding one is a drive.
const LEFTOVER_FOLDERS: [&str; 2] = ["@eaDir", ".@__thumb"];
const LEFTOVER_FILES: [&str; 3] = [".DS_Store", "Thumbs.db", "desktop.ini"];

/// True for a file a file manager keeps in a folder for itself: how the
/// folder is shown, its thumbnails. Whatever the letter case, as Windows
/// spells "Desktop.ini" both ways. Such a file belongs to the folder it is
/// in, so Organize never moves it: it is not one of the "other files".
fn is_folder_view_file(name: &std::ffi::OsStr) -> bool {
    name.to_str().is_some_and(|name| {
        LEFTOVER_FILES
            .iter()
            .any(|known| name.eq_ignore_ascii_case(known))
    })
}

/// True for a file that is never one of Organize's "other files": a file
/// manager's own file, the "._" file macOS keeps beside it, and any "._"
/// file where the system moves those itself. It stays in its folder.
pub(crate) fn stays_behind(name: &std::ffi::OsStr, system_moves_apple_double: bool) -> bool {
    if !is_apple_double(Path::new(name)) {
        return is_folder_view_file(name);
    }
    system_moves_apple_double
        || name
            .to_str()
            .and_then(|name| name.strip_prefix("._"))
            .is_some_and(|owner| is_folder_view_file(owner.as_ref()))
}

/// True for a file or folder of that kind, by name.
pub(crate) fn is_leftover(name: &std::ffi::OsStr, is_dir: bool) -> bool {
    if is_dir {
        name.to_str().is_some_and(|name| {
            LEFTOVER_FOLDERS
                .iter()
                .any(|known| name.eq_ignore_ascii_case(known))
        })
    } else {
        is_folder_view_file(name) || is_apple_double(Path::new(name))
    }
}

/// True when the system itself keeps a file's "._name" sibling with it on the
/// volume holding `path`. macOS does on volumes without extended attributes
/// of their own (exFAT, FAT, most network shares): it moves and trashes the
/// sibling together with the file. Elsewhere "._name" is an ordinary file.
fn system_moves_apple_double(path: &Path) -> bool {
    #[cfg(target_os = "macos")]
    {
        use std::os::unix::ffi::OsStrExt;
        #[repr(C, packed(4))]
        struct Reply {
            length: u32,
            capabilities: libc::vol_capabilities_attr_t,
        }
        let Ok(path) = std::ffi::CString::new(path.as_os_str().as_bytes()) else {
            return true;
        };
        let mut request = libc::attrlist {
            bitmapcount: libc::ATTR_BIT_MAP_COUNT,
            reserved: 0,
            commonattr: 0,
            volattr: libc::ATTR_VOL_INFO | libc::ATTR_VOL_CAPABILITIES,
            dirattr: 0,
            fileattr: 0,
            forkattr: 0,
        };
        let mut reply = std::mem::MaybeUninit::<Reply>::zeroed();
        // SAFETY: `path` is a NUL-terminated string, `request` and `reply`
        // are valid for the call, and the reply size is the buffer's own.
        let status = unsafe {
            libc::getattrlist(
                path.as_ptr(),
                (&raw mut request).cast(),
                reply.as_mut_ptr().cast(),
                size_of::<Reply>(),
                0,
            )
        };
        if status != 0 {
            // Unknown: leave the files to the system, which is never wrong
            // about a file it does not manage.
            return true;
        }
        // SAFETY: zeroed before the call and filled by it.
        let capabilities = unsafe { reply.assume_init() }.capabilities;
        let interfaces = libc::VOL_CAPABILITIES_INTERFACES;
        let own = libc::VOL_CAP_INT_EXTENDED_ATTR;
        capabilities.valid[interfaces] & own == 0
            || capabilities.capabilities[interfaces] & own == 0
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = path;
        false
    }
}

#[derive(Default)]
pub struct Catalog {
    pub root: PathBuf,
    pub media: Vec<Media>,
    pub inventory: Vec<PathBuf>,
    /// Identity snapshots for Organize's supporting files; never image inputs.
    pub supporting_fingerprints: HashMap<MediaId, Fingerprint>,
    pub directories: Vec<PathBuf>,
    /// Stable identities from the shared scan; layout restoration never stats on the UI thread.
    pub directory_identities: HashMap<PathBuf, [u64; 4]>,
    /// Folders the scan did not enter (see `is_system_folder`), so that a
    /// folder is known to hold one without reading the disk again.
    pub system_folders: Vec<PathBuf>,
    /// What each folder holds, worked out once: see [`Catalog::census`].
    #[doc(hidden)]
    pub census: std::sync::OnceLock<Census>,
    /// The files that follow their folder, worked out once: see
    /// [`Catalog::supporting`].
    #[doc(hidden)]
    pub supporting: std::sync::OnceLock<Supporting>,
    /// The system moves "._name" files with their file on this library's
    /// volume, so PhotoSort plans nothing for them. See the function.
    pub system_moves_apple_double: bool,
    /// XMP files that name no photo or video beside them. Set by the scan;
    /// they are supporting files, so they follow their folder.
    pub unowned_sidecars: HashSet<PathBuf>,
    /// The photos, RAW files and videos that share their name with an XMP
    /// file. Set by the scan.
    pub with_xmp: HashSet<MediaId>,
    /// The RAW files with a photo of their name, and those photos: see
    /// [`raw_pairs`]. Set by the scan.
    pub paired: HashSet<MediaId>,
    /// The library's volume ignores letter case in names: "anna" and "Anna"
    /// are one folder. Set by the scan. See [`Catalog::same_folder`].
    pub names_ignore_case: bool,
    /// The library's volume takes the composed and decomposed spellings of
    /// an accented name ("é" as one character, or as "e" and a combining
    /// accent) for one folder, as APFS does. Set by the scan.
    pub names_ignore_form: bool,
    pub warnings: Vec<String>,
}
impl Catalog {
    pub fn scan(
        root: &Path,
        cancelled: impl Fn() -> bool,
        mut batch: impl FnMut(Vec<Media>),
    ) -> Result<Self> {
        anyhow::ensure!(!cancelled(), "Cancelled");
        let root = root.canonicalize().context("Open photo folder")?;
        anyhow::ensure!(root.is_dir(), "Choose a folder, not a file");
        let mut catalog = Self {
            system_moves_apple_double: system_moves_apple_double(&root),
            root: root.clone(),
            ..Default::default()
        };
        let mut pending = Vec::with_capacity(128);
        // Media and Organize inventory are discovered inside hidden folders
        // too. Keep one complete walk; do not follow file/directory links.
        // Only OS trash and system folders are left out, with all they hold.
        let mut listed = Vec::new();
        walk::folders(&root, &cancelled, |part| {
            for item in part.media {
                catalog.media.push(item.clone());
                pending.push(item);
                if pending.len() >= 128 {
                    batch(std::mem::take(&mut pending));
                }
            }
            if let Some((folder, identity)) = part.folder {
                if let Some(identity) = identity {
                    catalog
                        .directory_identities
                        .insert(folder.clone(), identity);
                }
                catalog.directories.push(folder);
            }
            for (path, fingerprint) in part.files {
                catalog.inventory.push(path);
                listed.push(fingerprint);
            }
            catalog.system_folders.extend(part.system_folders);
            catalog.warnings.extend(part.warnings);
        })?;
        // Folders are listed in no fixed order.
        catalog.directories.sort_by_cached_key(|path| order(path));
        if !pending.is_empty() {
            batch(pending);
        }
        catalog.names_ignore_case = names_ignore_case(&catalog);
        catalog.names_ignore_form = names_ignore_form(&catalog);
        let companions = catalog.companion_index();
        catalog.with_xmp = companions
            .values()
            .filter(|group| group.iter().any(|path| is_xmp(path)))
            .flatten()
            .filter(|path| !is_xmp(path))
            .map(|path| MediaId::for_path(path))
            .collect();
        catalog.paired = raw_pairs(catalog.media.iter())
            .into_iter()
            .flat_map(|(raw, photo)| [raw, photo.id])
            .collect();
        // A sidecar whose group holds no photo or video belongs to nothing.
        catalog.unowned_sidecars = companions
            .into_values()
            .filter(|group| group.iter().all(|path| is_xmp(path)))
            .flatten()
            .collect();
        // Only the files that follow their folder keep the identity the walk
        // gave them; which ones do is known once every photo is.
        catalog.supporting_fingerprints = catalog
            .supporting()
            .files
            .iter()
            .filter_map(|file| Some((file.id, listed[file.place]?)))
            .collect();
        anyhow::ensure!(!cancelled(), "Cancelled");
        catalog.media.sort_by(|a, b| a.path.cmp(&b.path));
        // Worked out here, on the scan's thread, so that the first count of
        // staged changes costs the window nothing.
        catalog.census();
        Ok(catalog)
    }
    /// What each folder holds, as the scan found it. Worked out once per
    /// catalog, without reading the disk.
    pub fn census(&self) -> &Census {
        self.census.get_or_init(|| Census::new(self))
    }
    /// Organize reuses the scan inventory. Its scope is the media plus any extra
    /// files in media directories or their descendants. An XMP file is one of
    /// them only when no photo or video beside it owns it.
    pub fn organize_files(&self) -> Vec<(MediaId, &Path)> {
        self.media
            .iter()
            .map(|m| (m.id, m.path.as_path()))
            .chain(self.supporting_files())
            .collect()
    }

    /// The files that are not photos or videos and follow their folder when
    /// it is renamed or moved: a lone XMP, a notes file, an AppleDouble file
    /// the system does not move itself. In path order.
    pub fn supporting_files(&self) -> impl Iterator<Item = (MediaId, &Path)> {
        self.supporting_in(|_| true).map(|(id, path, _)| (id, path))
    }
    /// The supporting files directly in the folders `wanted` answers yes
    /// for, asked once a folder, each with its folder.
    pub fn supporting_in(
        &self,
        wanted: impl FnMut(&SupportingFolder) -> bool,
    ) -> impl Iterator<Item = (MediaId, &Path, &SupportingFolder)> {
        let Supporting { files, folders } = self.supporting();
        let wanted: Vec<bool> = folders.iter().map(wanted).collect();
        files
            .iter()
            .filter(move |file| wanted[file.folder])
            .map(|file| {
                (
                    file.id,
                    self.inventory[file.place].as_path(),
                    &folders[file.folder],
                )
            })
    }
    /// The supporting files with their folders. A library can hold far more
    /// of them than photos, so they are looked for once per catalog, on the
    /// scan's thread, and never by the window.
    pub fn supporting(&self) -> &Supporting {
        self.supporting.get_or_init(|| Supporting::new(self))
    }

    /// AppleDouble files ("._IMG_0001.JPG", "._IMG_0001.xmp") are supporting
    /// files whatever their extension says, so they follow their folder.
    /// Not where the system moves one together with the file it belongs to:
    /// a second, planned move would find it already gone.
    ///
    /// A file manager's own file (".DS_Store", "Thumbs.db", "desktop.ini")
    /// is never one. It stays where it is, so it makes no folder at the
    /// destination; a folder the moves leave with nothing else is listed in
    /// the review and goes to the Trash with it.
    fn is_supporting_kind(&self, path: &Path) -> bool {
        let stays = path
            .file_name()
            .is_some_and(|name| stays_behind(name, self.system_moves_apple_double));
        if is_apple_double(path) {
            !stays
        } else if is_xmp(path) {
            self.unowned_sidecars.contains(path)
        } else {
            MediaKind::from_path(path).is_none() && !stays
        }
    }

    /// See [`KeepOrder`].
    pub fn keep_order(&self, media: &Media) -> KeepOrder {
        let name = media.path.file_stem().unwrap_or_default();
        (
            !self.with_xmp.contains(&media.id),
            !self.paired.contains(&media.id),
            name.to_string_lossy().chars().count(),
        )
    }

    /// Files that share a name in one folder, keyed by that name without its
    /// extension: the photos, RAW files and videos called "IMG_1" and their
    /// XMP sidecars, both "IMG_1.xmp" and, as darktable and digiKam write
    /// them, "IMG_1.CR2.xmp". A sidecar that names nothing there is alone
    /// under its own name. Media come first in a group.
    /// Build once from the inventory, never walk the filesystem per photo/workflow.
    pub fn companion_index(&self) -> HashMap<PathBuf, Vec<PathBuf>> {
        let mut index: HashMap<PathBuf, Vec<PathBuf>> = HashMap::new();
        let mut sidecars = Vec::new();
        for path in &self.inventory {
            if is_apple_double(path) {
                continue;
            }
            if MediaKind::from_path(path).is_some() {
                index
                    .entry(path.with_extension(""))
                    .or_default()
                    .push(path.clone());
            } else if is_xmp(path) {
                sidecars.push(path);
            }
        }
        for path in sidecars {
            let named = path.with_extension("");
            let key = match MediaKind::from_path(&named) {
                // "IMG_1.CR2.xmp" beside "IMG_1.CR2" joins the group "IMG_1".
                Some(_) => {
                    let name = named.with_extension("");
                    match index.get(&name) {
                        Some(group) if group.contains(&named) => name,
                        _ => named,
                    }
                }
                None => named,
            };
            index.entry(key).or_default().push(path.clone());
        }
        index
    }

    /// Whether `a` and `b` are one folder of this library: the same path, or
    /// paths that differ only in what the volume ignores, letter case or the
    /// composed and decomposed spelling of accents. No filesystem access.
    /// Not valid Unicode: only the same path.
    pub fn same_folder(&self, a: &Path, b: &Path) -> bool {
        a == b
            || ((self.names_ignore_case || self.names_ignore_form)
                && a.to_str().zip(b.to_str()).is_some_and(|(a, b)| {
                    text::same_name(a, b, self.names_ignore_case, self.names_ignore_form)
                }))
    }

    /// The key under which the library's volume keeps one name: two paths
    /// with the same key are one folder or file there. A folder of another
    /// volume inside the library can differ.
    pub fn name_key<'a>(&self, path: &'a str) -> std::borrow::Cow<'a, str> {
        text::name_key(path, self.names_ignore_case, self.names_ignore_form)
    }
}

/// Sorts as the path itself does, compared as plain bytes: paths compared
/// name by name take seconds for a million files.
fn order(path: &Path) -> Vec<u8> {
    let mut key = path.as_os_str().as_encoded_bytes().to_vec();
    for byte in &mut key {
        if std::path::is_separator(char::from(*byte)) {
            *byte = 0;
        }
    }
    key
}

/// The files that follow their folder without being photos or videos, and
/// the folders they are in.
#[derive(Default)]
pub struct Supporting {
    /// In path order.
    files: Vec<SupportingFile>,
    folders: Vec<SupportingFolder>,
}
struct SupportingFile {
    id: MediaId,
    /// Its place in the catalog's inventory.
    place: usize,
    /// Its place in `folders`.
    folder: usize,
}
/// A folder that holds supporting files.
pub struct SupportingFolder {
    pub path: PathBuf,
    /// The folder relative to the library; `None` when its name is not
    /// valid Unicode, and its files stay where they are.
    pub label: Option<String>,
}
impl Supporting {
    fn new(catalog: &Catalog) -> Self {
        let media: HashSet<&Path> = catalog
            .media
            .iter()
            .filter_map(|m| m.path.parent())
            .collect();
        // Many files share a folder: each folder is looked at once.
        let mut known: HashMap<&Path, Option<usize>> = HashMap::new();
        let mut folders = Vec::new();
        let mut files = Vec::new();
        for (place, path) in catalog.inventory.iter().enumerate() {
            let Some(parent) = path.parent() else {
                continue;
            };
            if !catalog.is_supporting_kind(path) {
                continue;
            }
            let folder = *known.entry(parent).or_insert_with(|| {
                parent.ancestors().any(|p| media.contains(p)).then(|| {
                    folders.push(SupportingFolder {
                        path: parent.to_path_buf(),
                        label: parent
                            .strip_prefix(&catalog.root)
                            .ok()
                            .and_then(super::names::relative_label),
                    });
                    folders.len() - 1
                })
            });
            if let Some(folder) = folder {
                files.push(SupportingFile {
                    id: MediaId::for_path(path),
                    place,
                    folder,
                });
            }
        }
        files.sort_by_cached_key(|file| order(&catalog.inventory[file.place]));
        files.dedup_by_key(|file| file.id);
        Self { files, folders }
    }
    pub fn folders(&self) -> &[SupportingFolder] {
        &self.folders
    }
}

/// What the last scan found in each folder: enough to tell which folders a
/// set of moves leaves with only files that stay behind, as the plan does by
/// reading the disk (`operations::leftovers_after`), without reading it.
/// The count of staged changes asks this while the folders are edited.
#[derive(Default)]
pub struct Census {
    folders: HashMap<PathBuf, FolderCensus>,
    /// The folders that hold nothing, or only what a file manager keeps in
    /// them for itself, as labels: see `organize::Draft::from_catalog`.
    empty: Vec<String>,
}
#[derive(Default)]
struct FolderCensus {
    /// Files that leave only when a plan moves them: photos, videos and
    /// the other files that follow their folder.
    movers: u32,
    /// Something in it never moves and is no leftover: the folder stays.
    held: bool,
    /// It holds a leftover (see `is_leftover`): once everything else is
    /// gone, the folder goes to the Trash with it.
    leftovers: bool,
    subfolders: Vec<PathBuf>,
}
impl Census {
    fn new(catalog: &Catalog) -> Self {
        let mut folders: HashMap<&Path, FolderCensus> = catalog
            .directories
            .iter()
            .map(|path| (path.as_path(), FolderCensus::default()))
            .collect();
        for path in &catalog.directories {
            if let Some(above) = path.parent().and_then(|parent| folders.get_mut(parent)) {
                above.subfolders.push(path.clone());
            }
        }
        // A folder the scan does not enter: a thumbnail folder is a
        // leftover, a trash or volume folder marks a drive.
        for path in &catalog.system_folders {
            let (Some(name), Some(above)) = (
                path.file_name(),
                path.parent().and_then(|parent| folders.get_mut(parent)),
            ) else {
                continue;
            };
            match is_leftover(name, true) {
                true => above.leftovers = true,
                false => above.held = true,
            }
        }
        let media: HashSet<&Path> = catalog.media.iter().map(|m| m.path.as_path()).collect();
        let mut supporting = vec![false; catalog.inventory.len()];
        for file in &catalog.supporting().files {
            supporting[file.place] = true;
        }
        // "._name" files that go wherever "name" goes.
        let mut following = Vec::new();
        for (place, path) in catalog.inventory.iter().enumerate() {
            let (Some(name), Some(folder)) = (
                path.file_name(),
                path.parent().and_then(|parent| folders.get_mut(parent)),
            ) else {
                continue;
            };
            if MediaKind::from_path(path).is_some() {
                // One the scan could not read is not planned.
                match media.contains(path.as_path()) {
                    true => folder.movers += 1,
                    false => folder.held = true,
                }
            } else if supporting[place] {
                folder.movers += 1;
            } else if is_apple_double(path) {
                match stays_behind(name, catalog.system_moves_apple_double) {
                    true => following.push(path.as_path()),
                    false => folder.leftovers = true,
                }
            } else if is_folder_view_file(name) {
                folder.leftovers = true;
            } else if is_xmp(path) && !catalog.unowned_sidecars.contains(path) {
                // Goes with the photo that owns it.
            } else {
                folder.held = true;
            }
        }
        if !following.is_empty() {
            let files: HashSet<&Path> = catalog.inventory.iter().map(PathBuf::as_path).collect();
            for path in following {
                let owner = path.file_name().and_then(|name| {
                    let owner = name.to_str()?.strip_prefix("._")?;
                    Some((
                        path.with_file_name(owner),
                        is_folder_view_file(owner.as_ref()),
                    ))
                });
                // Left behind unless the system takes it along with a file
                // that moves or a folder that goes.
                let follows = owner.is_some_and(|(owner, view)| {
                    !view
                        && (files.contains(owner.as_path())
                            || folders.contains_key(owner.as_path()))
                });
                if !follows
                    && let Some(folder) = path.parent().and_then(|parent| folders.get_mut(parent))
                {
                    folder.leftovers = true;
                }
            }
        }
        let occupied = super::organize::occupied_folders(catalog);
        let empty = catalog
            .directories
            .iter()
            .filter(|path| !occupied.contains(path.as_path()))
            .filter_map(|path| {
                let label = path
                    .strip_prefix(&catalog.root)
                    .ok()
                    .and_then(super::names::relative_label)?;
                (!label.is_empty()).then_some(label)
            })
            .collect();
        Self {
            folders: folders
                .into_iter()
                .map(|(path, folder)| (path.to_path_buf(), folder))
                .collect(),
            empty,
        }
    }
    /// The folders that hold nothing, or only what a file manager keeps in
    /// them for itself, as labels.
    pub fn empty_folders(&self) -> &[String] {
        &self.empty
    }
    /// How many folders the review will list as sent to the Trash with
    /// their leftovers: `leaving` counts the files a plan moves out of each
    /// folder, `emptied` are the empty folders it makes again elsewhere, and
    /// `stays` is true for a folder the plan keeps or moves a file into.
    /// A folder goes when everything in it but leftovers leaves and every
    /// folder inside goes too; it is counted when a leftover is in it, and
    /// only removed, uncounted, when nothing is. Never the library folder.
    pub fn left_with_leftovers(
        &self,
        root: &Path,
        leaving: &HashMap<&Path, u32>,
        emptied: &[PathBuf],
        stays: impl Fn(&Path) -> bool,
    ) -> usize {
        let mut candidates = HashSet::new();
        let sources = leaving
            .keys()
            .copied()
            .chain(emptied.iter().map(PathBuf::as_path));
        for folder in sources {
            for path in folder.ancestors() {
                if path == root || !path.starts_with(root) || !candidates.insert(path) {
                    break;
                }
            }
        }
        let mut candidates: Vec<&Path> =
            candidates.into_iter().filter(|path| !stays(path)).collect();
        // Deepest first: a folder is gone for the one above it.
        candidates.sort_by_key(|path| std::cmp::Reverse(path.components().count()));
        let mut going = HashSet::new();
        let mut counted = 0;
        for path in candidates {
            let Some(folder) = self.folders.get(path) else {
                continue;
            };
            let emptied = !folder.held
                && leaving.get(path).copied().unwrap_or(0) >= folder.movers
                && folder
                    .subfolders
                    .iter()
                    .all(|inside| going.contains(inside.as_path()));
            if emptied {
                going.insert(path);
                counted += usize::from(folder.leftovers);
            }
        }
        counted
    }
}

/// Of identical files, the one that comes first by this is the one to keep,
/// in every step: one with an XMP file, as its stars and edits would go to
/// the Trash with it, then one with its RAW or JPEG beside it, then the one
/// with the shortest name, as a copy's is longer: "IMG_1 - Copy".
pub type KeepOrder = (bool, bool, usize);

/// True for an XMP sidecar, by its extension in any letter case.
pub fn is_xmp(path: &Path) -> bool {
    path.extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("xmp"))
}

/// The one file in `group` (an entry of [`Catalog::companion_index`]) that
/// `sidecar` names in full: "IMG_1.CR2" for "IMG_1.CR2.xmp". `None` for
/// "IMG_1.xmp", which belongs to every photo of that name.
pub fn sidecar_owner<'a>(group: &'a [PathBuf], sidecar: &Path) -> Option<&'a PathBuf> {
    if !is_xmp(sidecar) {
        return None;
    }
    let named = sidecar.with_extension("");
    group
        .iter()
        .find(|path| **path == named && MediaKind::from_path(path).is_some())
}

/// Every RAW file with a photo of its name in its folder, as
/// [`Catalog::companion_index`] groups them, and that photo: the JPEG where
/// there is one, otherwise the first by path. By name only, without the disk.
pub fn raw_pairs<'a>(media: impl Iterator<Item = &'a Media> + Clone) -> Vec<(MediaId, &'a Media)> {
    let raws: HashSet<PathBuf> = media
        .clone()
        .filter(|m| m.kind == MediaKind::Raw)
        .map(|m| m.path.with_extension(""))
        .collect();
    if raws.is_empty() {
        return Vec::new();
    }
    let order = |m: &Media| (!is_jpeg(&m.path), m.path.clone());
    let mut photos: HashMap<PathBuf, &Media> = HashMap::new();
    for photo in media.clone().filter(|m| m.kind == MediaKind::Photo) {
        let name = photo.path.with_extension("");
        if raws.contains(&name) {
            photos
                .entry(name)
                .and_modify(|first| {
                    if order(photo) < order(first) {
                        *first = photo;
                    }
                })
                .or_insert(photo);
        }
    }
    media
        .filter(|m| m.kind == MediaKind::Raw)
        .filter_map(|raw| Some((raw.id, *photos.get(&raw.path.with_extension(""))?)))
        .collect()
}

/// `ids` with the RAW files and photos of the same name in the same folder,
/// where one of them is a RAW: the pairs of [`raw_pairs`], and any other photo
/// that would read the XMP file the two share.
pub fn with_pairs(media: &[Media], ids: &[MediaId]) -> Vec<MediaId> {
    fn name(media: &Media) -> (Option<&std::ffi::OsStr>, Option<&Path>) {
        (media.path.file_stem(), media.path.parent())
    }
    let mut seen: HashSet<MediaId> = ids.iter().copied().collect();
    let names: HashSet<_> = media
        .iter()
        .filter(|m| seen.contains(&m.id) && m.kind != MediaKind::Video)
        .map(name)
        .collect();
    let named: Vec<&Media> = media
        .iter()
        .filter(|m| m.kind != MediaKind::Video && names.contains(&name(m)))
        .collect();
    let raws: HashSet<_> = named
        .iter()
        .filter(|m| m.kind == MediaKind::Raw)
        .map(|m| name(m))
        .collect();
    let mut all = ids.to_vec();
    all.extend(
        named
            .iter()
            .filter(|m| raws.contains(&name(m)) && seen.insert(m.id))
            .map(|m| m.id),
    );
    all
}

fn is_jpeg(path: &Path) -> bool {
    use super::near_duplicates::formats::Family;
    Family::of(path) == Some(Family::Jpeg)
}

/// Whether `a` and `b` are one folder on disk under two spellings. The
/// volume answers (device and inode, or volume and file index on Windows).
/// Neither may be a link, and a folder that cannot be opened counts as no.
pub(crate) fn one_folder_on_disk(a: &Path, b: &Path) -> bool {
    let folder = |path: &Path| std::fs::symlink_metadata(path).is_ok_and(|m| m.is_dir());
    folder(a) && folder(b) && one_on_disk(a, b)
}
fn one_on_disk(a: &Path, b: &Path) -> bool {
    same_file::is_same_file(a, b).unwrap_or(false)
}

/// Asks the volume once: spelled in the other letter case, is a photo the
/// scan found still that photo? Unknown counts as no, which plans as before.
fn names_ignore_case(catalog: &Catalog) -> bool {
    let swap = |c: char| {
        if c.is_ascii_lowercase() {
            c.to_ascii_uppercase()
        } else {
            c.to_ascii_lowercase()
        }
    };
    still_found(catalog, |name| {
        name.contains(|c: char| c.is_ascii_alphabetic())
            .then(|| name.chars().map(swap).collect())
    })
}

/// Asks the volume once, with a photo or folder the scan found whose name has
/// accents: spelled in the other form, composed for decomposed, is it still
/// found? A library with no such name has nothing to merge. Unknown counts as
/// no, which plans as before.
fn names_ignore_form(catalog: &Catalog) -> bool {
    still_found(catalog, text::other_form)
}

/// Whether the volume finds a photo under the `other` spelling of its name,
/// or a folder where no photo has one. Never the library's own folder: for a
/// drive opened at its top, that name is on the disk it is mounted on.
fn still_found(catalog: &Catalog, other: impl Fn(&str) -> Option<String>) -> bool {
    let other = |path: &Path| Some(path.with_file_name(other(path.file_name()?.to_str()?)?));
    let photo = catalog.media.iter().find_map(|media| {
        let other = other(&media.path)?;
        (media.fingerprint.identity != [0; 4]).then(|| {
            // Both spellings listed are two files, or one with two names. A
            // link with the other spelling is not listed.
            let file = std::fs::symlink_metadata(&other).is_ok_and(|m| m.is_file());
            file && one_on_disk(&media.path, &other)
                && catalog.media.iter().all(|m| m.path != other)
        })
    });
    let folder = || {
        catalog.directories.iter().find_map(|folder| {
            let other = other(folder).filter(|_| *folder != catalog.root)?;
            let identity = catalog.directory_identities.get(folder)?;
            (*identity != [0; 4]).then(|| one_folder_on_disk(folder, &other))
        })
    };
    photo.or_else(folder).unwrap_or(false)
}

/// Why a chosen photo folder can't be opened. The raw OS error belongs in
/// the log; [`Unavailable::message`] is what the person reads.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Unavailable {
    /// Gone, renamed, or on a drive that isn't connected.
    Missing,
    NotAFolder,
    NoPermission,
    Other,
}

impl Unavailable {
    fn of(error: &std::io::Error) -> Self {
        use std::io::ErrorKind;
        match error.kind() {
            ErrorKind::NotFound | ErrorKind::NotADirectory => Self::Missing,
            ErrorKind::PermissionDenied => Self::NoPermission,
            _ => Self::Other,
        }
    }

    /// One plain sentence or two naming the folder; never an OS error code.
    pub fn message(self, folder: &Path) -> String {
        let folder = shown_path(folder);
        match self {
            Self::Missing => format!(
                "Can't open “{folder}” because it doesn't exist or isn't connected. If it's on an external drive, connect it and try again."
            ),
            Self::NotAFolder => format!(
                "Can't open “{folder}” because it's a file, not a folder. Choose the folder that holds your photos."
            ),
            Self::NoPermission if cfg!(target_os = "macos") => format!(
                "PhotoSort isn't allowed to open “{folder}”. Allow access in System Settings › Privacy & Security › Files and Folders, then try again."
            ),
            Self::NoPermission => format!(
                "PhotoSort isn't allowed to open “{folder}”. Make sure your account can read this folder, then try again."
            ),
            Self::Other => format!(
                "Can't open “{folder}”. Check that its drive is connected and readable, then try again."
            ),
        }
    }
}

/// Checks that `root` is a folder PhotoSort can list before any scan or
/// recovery work touches it, and returns its canonical path.
pub fn open_root(root: &Path) -> std::result::Result<PathBuf, (Unavailable, std::io::Error)> {
    let canonical = root
        .canonicalize()
        .map_err(|error| (Unavailable::of(&error), error))?;
    if !canonical.is_dir() {
        return Err((
            Unavailable::NotAFolder,
            std::io::Error::from(std::io::ErrorKind::NotADirectory),
        ));
    }
    std::fs::read_dir(&canonical).map_err(|error| (Unavailable::of(&error), error))?;
    Ok(canonical)
}

/// Very long paths keep their start (the drive) and their end (the folder
/// itself) so the message stays a few lines long.
fn shown_path(path: &Path) -> String {
    const LIMIT: usize = 100;
    let full = crate::core::text::shown(path);
    let count = full.chars().count();
    if count <= LIMIT {
        return full;
    }
    let head: String = full.chars().take(30).collect();
    let tail: String = full.chars().skip(count - (LIMIT - 31)).collect();
    format!("{head}…{tail}")
}

#[cfg(test)]
mod unavailable_tests {
    use super::*;

    #[test]
    fn messages_name_the_folder_and_never_the_os_error() {
        let dir = tempfile::tempdir().unwrap();
        let missing = dir.path().join("Photos 2024");
        let (problem, error) = open_root(&missing).unwrap_err();
        assert_eq!(problem, Unavailable::Missing);
        assert!(error.to_string().contains("os error"));
        let message = problem.message(&missing);
        assert!(message.contains(&format!("“{}”", crate::core::text::shown(&missing))));
        assert!(message.contains("doesn't exist or isn't connected"));
        assert!(message.contains("external drive"));

        let file = dir.path().join("photo.jpg");
        std::fs::write(&file, b"").unwrap();
        assert_eq!(open_root(&file).unwrap_err().0, Unavailable::NotAFolder);
        assert!(
            Unavailable::NotAFolder
                .message(&file)
                .contains("it's a file, not a folder")
        );
        // A path through a file is as missing as a path that never existed.
        assert_eq!(
            open_root(&file.join("inside")).unwrap_err().0,
            Unavailable::Missing
        );

        assert_eq!(
            open_root(dir.path()).unwrap(),
            dir.path().canonicalize().unwrap()
        );
        for problem in [
            Unavailable::Missing,
            Unavailable::NotAFolder,
            Unavailable::NoPermission,
            Unavailable::Other,
        ] {
            let message = problem.message(&missing);
            assert!(
                !message.contains("os error") && !message.contains(": "),
                "{message}"
            );
        }
        assert!(
            Unavailable::NoPermission
                .message(&missing)
                .contains("isn't allowed to open")
        );
    }

    #[test]
    fn long_paths_keep_the_drive_and_the_folder_name() {
        let long = PathBuf::from(format!(
            "/Volumes/Samsung T7/{}/Lisbon trip",
            "nested/".repeat(30)
        ));
        let message = Unavailable::Missing.message(&long);
        assert!(message.contains("“/Volumes/Samsung T7/"));
        assert!(message.contains("…"));
        assert!(message.contains("/Lisbon trip”"));
        assert!(shown_path(&long).chars().count() <= 100);
    }

    #[cfg(unix)]
    #[test]
    fn unreadable_folders_ask_for_access() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let locked = dir.path().join("locked");
        std::fs::create_dir(&locked).unwrap();
        std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o000)).unwrap();
        let result = open_root(&locked);
        std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o755)).unwrap();
        // Root reads anything; the check only means something for other users.
        let Err((problem, _)) = result else {
            return;
        };
        assert_eq!(problem, Unavailable::NoPermission);
    }
}
