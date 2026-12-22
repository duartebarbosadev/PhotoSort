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

/// What one folder holds, without what is in the folders inside it.
#[derive(Default)]
pub(super) struct Folder {
    pub path: PathBuf,
    pub identity: Option<[u64; 4]>,
    /// The photos and videos that could be read.
    pub media: Vec<Media>,
    /// Every file, photos and videos included, in the order the system lists
    /// them. The other files come with their fingerprint.
    pub files: Vec<(PathBuf, Option<Fingerprint>)>,
    /// The system's own folders inside, which are not entered.
    pub system_folders: Vec<PathBuf>,
    pub warnings: Vec<String>,
}
/// A folder to list, with its details from the listing it was found in.
type Found = (PathBuf, Metadata);

/// Lists `root` and every folder below it. `each` gets the folders on the
/// calling thread, a folder always before the ones inside it.
pub(super) fn folders(
    root: &Path,
    cancelled: impl Fn() -> bool,
    mut each: impl FnMut(Folder),
) -> Result<()> {
    let details = std::fs::symlink_metadata(root)?;
    let threads = std::thread::available_parallelism().map_or(1, |n| n.get().min(THREADS));
    let stop = AtomicBool::new(false);
    let (work, waiting) = mpsc::channel::<Found>();
    let waiting = Mutex::new(waiting);
    let (stop, waiting) = (&stop, &waiting);
    std::thread::scope(move |scope| {
        let (done, listed) = mpsc::channel();
        let helpers: Vec<_> = (0..threads)
            .map(|_| {
                let done = done.clone();
                scope.spawn(move || {
                    loop {
                        let next = waiting.lock().map(|waiting| waiting.recv());
                        let Ok(Ok((path, details))) = next else {
                            return;
                        };
                        if stop.load(Ordering::Relaxed) || done.send(list(path, &details)).is_err()
                        {
                            return;
                        }
                    }
                })
            })
            .collect();
        let collect = || {
            work.send((root.to_path_buf(), details))?;
            let mut left = 1;
            while left > 0 {
                anyhow::ensure!(!cancelled(), "Cancelled");
                match listed.recv_timeout(WATCH) {
                    Ok((folder, inside)) => {
                        left += inside.len();
                        left -= 1;
                        for found in inside {
                            work.send(found)?;
                        }
                        each(folder);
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

fn list(path: PathBuf, details: &Metadata) -> (Folder, Vec<Found>) {
    let mut folder = Folder::default();
    let mut inside = Vec::new();
    let warning = |path: &Path, error: std::io::Error| format!("{}: {error}", shown(path));
    match Fingerprint::listed_directory(&path, details) {
        Ok(fingerprint) => folder.identity = Some(fingerprint.identity),
        Err(error) => folder.warnings.push(warning(&path, error)),
    }
    match std::fs::read_dir(&path) {
        Ok(entries) => {
            for entry in entries {
                let failed = match &entry {
                    Ok(entry) => add(entry, &mut folder, &mut inside)
                        .err()
                        .map(|error| warning(&entry.path(), error)),
                    Err(error) => Some(format!("{}: {error}", shown(&path))),
                };
                folder.warnings.extend(failed);
            }
        }
        Err(error) => folder.warnings.push(warning(&path, error)),
    }
    folder.path = path;
    (folder, inside)
}

fn add(entry: &DirEntry, folder: &mut Folder, inside: &mut Vec<Found>) -> std::io::Result<()> {
    // Links are neither followed nor listed.
    let kind = entry.file_type()?;
    let path = entry.path();
    if kind.is_dir() {
        if is_system_name(&entry.file_name()) {
            folder.system_folders.push(path);
        } else {
            inside.push((path, entry.metadata()?));
        }
        return Ok(());
    }
    // A copy still being written, or left by a crash, is not a library file.
    if !kind.is_file() || is_temporary_name(&entry.file_name()) {
        return Ok(());
    }
    let Some(kind) = MediaKind::from_path(&path) else {
        let fingerprint = entry
            .metadata()
            .and_then(|m| Fingerprint::from_metadata(&m));
        let (fingerprint, failed) = match fingerprint {
            Ok(fingerprint) => (Some(fingerprint), Ok(())),
            Err(error) => (None, Err(error)),
        };
        folder.files.push((path, fingerprint));
        return failed;
    };
    folder.files.push((path.clone(), None));
    // Opened, not taken from the listing: thumbnails are kept by this.
    let fingerprint = Fingerprint::read(&path)?;
    folder.media.push(Media {
        id: MediaId::for_path(&path),
        path,
        kind,
        fingerprint,
    });
    Ok(())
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
}
