//! The one walk that reads a photo folder. Listing folders mostly waits for
//! the disk, so several are listed at a time.
use super::is_system_name;
use crate::core::{
    model::{Fingerprint, Media, MediaId, MediaKind},
    operations::is_temporary_name,
    text::shown,
};
use anyhow::Result;
use std::{
    fs::{DirEntry, Metadata},
    path::{Path, PathBuf},
    sync::{
        Mutex,
        atomic::{AtomicBool, Ordering},
        mpsc::{self, RecvTimeoutError},
    },
    time::Duration,
};

/// More than this gains nothing, even on a fast drive.
const THREADS: usize = 8;
/// How often a walk that waits for a slow drive asks whether to stop.
const WATCH: Duration = Duration::from_millis(50);
/// How many photos of one folder are read in one go. A folder with more is
/// shared between the threads, and its first photos show before the rest.
const PHOTOS: usize = 128;

/// Some of what one folder holds, without what is in the folders inside it.
#[derive(Default)]
pub(super) struct Part {
    /// The folder itself with its identity, only in its first part.
    pub folder: Option<(PathBuf, Option<[u64; 4]>)>,
    /// The photos and videos that could be read.
    pub media: Vec<Media>,
    /// Every file, photos and videos included, in the order the system lists
    /// them. The other files come with their fingerprint.
    pub files: Vec<(PathBuf, Option<Fingerprint>)>,
    /// The system's own folders inside, which are not entered.
    pub system_folders: Vec<PathBuf>,
    pub warnings: Vec<String>,
}
enum Work {
    /// A folder to list, with its details from the listing it was found in.
    Folder(PathBuf, Metadata),
    /// Photos and videos of one folder to read.
    Photos(Vec<(PathBuf, MediaKind)>),
}
#[derive(Default)]
struct Done {
    part: Part,
    more: Vec<Work>,
    /// Nothing more comes from the work this is a result of.
    last: bool,
}

/// Lists `root` and every folder below it. `each` gets them in parts on the
/// calling thread, a folder always before the ones inside it.
pub(super) fn folders(
    root: &Path,
    cancelled: impl Fn() -> bool,
    mut each: impl FnMut(Part),
) -> Result<()> {
    let details = std::fs::symlink_metadata(root)?;
    let threads = std::thread::available_parallelism().map_or(1, |n| n.get().min(THREADS));
    let stop = AtomicBool::new(false);
    let (work, waiting) = mpsc::channel::<Work>();
    let waiting = Mutex::new(waiting);
    let (stop, waiting) = (&stop, &waiting);
    std::thread::scope(move |scope| {
        let (done, results) = mpsc::channel();
        let helpers: Vec<_> = (0..threads)
            .map(|_| {
                let done = done.clone();
                scope.spawn(move || {
                    let stopped = || stop.load(Ordering::Relaxed);
                    loop {
                        let next = waiting.lock().map(|waiting| waiting.recv());
                        let Ok(Ok(work)) = next else {
                            return;
                        };
                        if run(work, &stopped, &done).is_none() {
                            return;
                        }
                    }
                })
            })
            .collect();
        let collect = || {
            work.send(Work::Folder(root.to_path_buf(), details))?;
            let mut left = 1;
            while left > 0 {
                anyhow::ensure!(!cancelled(), "Cancelled");
                match results.recv_timeout(WATCH) {
                    Ok(Done { part, more, last }) => {
                        left += more.len();
                        left -= usize::from(last);
                        for found in more {
                            work.send(found)?;
                        }
                        each(part);
                    }
                    // A helper only ends early by a panic, which the scope
                    // passes on.
                    Err(RecvTimeoutError::Timeout) => anyhow::ensure!(
                        !helpers.iter().any(|helper| helper.is_finished()),
                        "The folder could not be read"
                    ),
                    Err(error) => return Err(error.into()),
                }
            }
            Ok(())
        };
        let result = collect();
        // The helpers end once nothing more can come.
        stop.store(true, Ordering::Relaxed);
        drop(work);
        result
    })
}

/// Does one piece of work, or gives `None` once the walk has stopped.
fn run(work: Work, stopped: &impl Fn() -> bool, done: &mpsc::Sender<Done>) -> Option<()> {
    let mut found = Done::default();
    match work {
        Work::Folder(path, details) => list(path, &details, &mut found, stopped, done)?,
        Work::Photos(photos) => read(photos, &mut found.part, stopped)?,
    }
    found.last = true;
    done.send(found).ok()
}

fn list(
    path: PathBuf,
    details: &Metadata,
    found: &mut Done,
    stopped: &impl Fn() -> bool,
    done: &mpsc::Sender<Done>,
) -> Option<()> {
    let identity = match Fingerprint::listed_directory(&path, details) {
        Ok(fingerprint) => Some(fingerprint.identity),
        Err(error) => {
            found.part.warnings.push(warning(&path, &error));
            None
        }
    };
    found.part.folder = Some((path.clone(), identity));
    let mut photos = Vec::new();
    match std::fs::read_dir(&path) {
        Ok(entries) => {
            for entry in entries {
                if stopped() {
                    return None;
                }
                let failed = match &entry {
                    Ok(entry) => add(entry, found, &mut photos)
                        .err()
                        .map(|error| warning(&entry.path(), &error)),
                    Err(error) => Some(warning(&path, error)),
                };
                found.part.warnings.extend(failed);
                if photos.len() == PHOTOS {
                    found.more.push(Work::Photos(std::mem::take(&mut photos)));
                    done.send(std::mem::take(found)).ok()?;
                }
            }
        }
        Err(error) => found.part.warnings.push(warning(&path, &error)),
    }
    read(photos, &mut found.part, stopped)
}

fn add(
    entry: &DirEntry,
    found: &mut Done,
    photos: &mut Vec<(PathBuf, MediaKind)>,
) -> std::io::Result<()> {
    // Links are neither followed nor listed.
    let kind = entry.file_type()?;
    let path = entry.path();
    if kind.is_dir() {
        if is_system_name(&entry.file_name()) {
            found.part.system_folders.push(path);
        } else {
            found.more.push(Work::Folder(path, entry.metadata()?));
        }
        return Ok(());
    }
    // A copy still being written, or left by a crash, is not a library file.
    if !kind.is_file() || is_temporary_name(&entry.file_name()) {
        return Ok(());
    }
    if let Some(kind) = MediaKind::from_path(&path) {
        photos.push((path.clone(), kind));
        found.part.files.push((path, None));
        return Ok(());
    }
    let fingerprint = entry
        .metadata()
        .and_then(|m| Fingerprint::from_metadata(&m));
    let (fingerprint, failed) = match fingerprint {
        Ok(fingerprint) => (Some(fingerprint), Ok(())),
        Err(error) => (None, Err(error)),
    };
    found.part.files.push((path, fingerprint));
    failed
}

fn read(
    photos: Vec<(PathBuf, MediaKind)>,
    part: &mut Part,
    stopped: &impl Fn() -> bool,
) -> Option<()> {
    for (path, kind) in photos {
        if stopped() {
            return None;
        }
        // Opened, not taken from the listing: thumbnails are kept by this.
        match Fingerprint::read(&path) {
            Ok(fingerprint) => part.media.push(Media {
                id: MediaId::for_path(&path),
                path,
                kind,
                fingerprint,
            }),
            Err(error) => part.warnings.push(warning(&path, &error)),
        }
    }
    Some(())
}

fn warning(path: &Path, error: &std::io::Error) -> String {
    format!("{}: {error}", shown(path))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::catalog::Catalog;

    /// Many folders are listed at once, and other files are not opened, yet
    /// the catalog is the one that reading them one by one would give.
    #[test]
    fn a_folder_read_by_several_threads_misses_nothing_and_knows_every_file() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().canonicalize().unwrap();
        let mut expected = Vec::new();
        for folder in 0..60 {
            let path = root.join(format!("a{}/b{folder}", folder % 7));
            std::fs::create_dir_all(&path).unwrap();
            for name in ["1.jpg", "1.xmp", "notes.txt"] {
                std::fs::write(path.join(name), format!("{folder}{name}")).unwrap();
                expected.push(path.join(name));
            }
        }
        std::fs::create_dir(root.join("@eaDir")).unwrap();
        std::fs::write(root.join("@eaDir/thumb.jpg"), "x").unwrap();
        let mut sent = 0;
        let catalog = Catalog::scan(&root, || false, |batch| sent += batch.len()).unwrap();
        assert_eq!((sent, catalog.media.len()), (60, 60));
        assert!(catalog.warnings.is_empty(), "{:?}", catalog.warnings);
        assert_eq!(catalog.system_folders, [root.join("@eaDir")]);
        assert_eq!(catalog.directories.len(), 1 + 7 + 60);
        assert_eq!(catalog.directories[0], root);
        let mut found = catalog.inventory.clone();
        found.sort();
        expected.sort();
        assert_eq!(found, expected);
        for path in &catalog.directories {
            assert_eq!(
                catalog.directory_identities[path],
                Fingerprint::read_directory(path).unwrap().identity
            );
        }
        let notes: Vec<_> = catalog.supporting_files().collect();
        assert_eq!(notes.len(), 60);
        assert!(notes.is_sorted_by(|a, b| a.1 < b.1));
        for (id, path) in notes {
            assert_eq!(
                catalog.supporting_fingerprints[&id],
                Fingerprint::read(path).unwrap()
            );
        }
    }

    #[test]
    fn a_cancelled_walk_ends_with_folders_still_waiting() {
        let dir = tempfile::tempdir().unwrap();
        for folder in 0..40 {
            std::fs::create_dir(dir.path().join(folder.to_string())).unwrap();
        }
        let listed = std::cell::Cell::new(0);
        let result = folders(
            dir.path(),
            || listed.get() == 3,
            |_| listed.set(listed.get() + 1),
        );
        assert!(result.is_err());
        assert_eq!(listed.get(), 3);
    }

    /// One folder with everything in it, as a camera card is often copied.
    fn flat(photos: usize) -> tempfile::TempDir {
        let dir = tempfile::tempdir().unwrap();
        for photo in 0..photos {
            std::fs::write(dir.path().join(format!("{photo}.jpg")), "x").unwrap();
        }
        dir
    }

    #[test]
    fn a_big_folder_shows_its_first_photos_before_it_is_read_and_misses_none() {
        let photos = PHOTOS * 5 + 7;
        let dir = flat(photos);
        let mut parts = Vec::new();
        let mut folders_seen = 0;
        folders(
            dir.path(),
            || false,
            |part| {
                if let Some((folder, _)) = &part.folder {
                    assert!(parts.is_empty(), "the folder comes before its photos");
                    assert_eq!(folder, dir.path());
                    folders_seen += 1;
                }
                parts.push(part);
            },
        )
        .unwrap();
        assert_eq!(folders_seen, 1);
        assert!(parts.iter().all(|part| part.media.len() <= PHOTOS));
        let listed: usize = parts.iter().map(|part| part.files.len()).sum();
        let read: std::collections::HashSet<_> = parts
            .iter()
            .flat_map(|part| part.media.iter().map(|photo| photo.id))
            .collect();
        assert_eq!((listed, read.len()), (photos, photos));
        // Cancelled as soon as some are there, most have not been.
        let shown = std::cell::Cell::new(0);
        let result = folders(
            dir.path(),
            || shown.get() > 0,
            |part| shown.set(shown.get() + part.media.len()),
        );
        assert!(result.is_err());
        assert!((1..=PHOTOS).contains(&shown.get()));
    }

    #[test]
    fn a_stopped_walk_leaves_the_folder_it_is_in_the_middle_of() {
        let dir = flat(PHOTOS * 3);
        let photos = std::fs::read_dir(dir.path())
            .unwrap()
            .map(|entry| (entry.unwrap().path(), MediaKind::Photo))
            .collect();
        let details = std::fs::symlink_metadata(dir.path()).unwrap();
        for work in [
            Work::Folder(dir.path().to_path_buf(), details),
            Work::Photos(photos),
        ] {
            let asked = std::cell::Cell::new(0);
            let stopped = || {
                asked.set(asked.get() + 1);
                asked.get() > PHOTOS + 10
            };
            let (done, results) = mpsc::channel();
            assert!(run(work, &stopped, &done).is_none());
            drop(done);
            assert_eq!(asked.get(), PHOTOS + 11, "nothing is read after that");
            assert!(results.iter().all(|done| !done.last));
        }
    }
}
