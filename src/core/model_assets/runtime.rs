//! ONNX Runtime packages PhotoSort installs only when the user asks: the CPU
//! runtime on every platform, and NVIDIA GPU support (CUDA) on Windows. Every
//! archive comes from its publisher (Microsoft, NVIDIA), is pinned by size and
//! SHA-256, and only the libraries PhotoSort loads are kept. Packages land in
//! the app's data folder, which `models::runtime_path` already searches.
use super::*;

pub const ORT_VERSION: &str = "1.32.0";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Package {
    /// ONNX Runtime for the CPU.
    Cpu,
    /// ONNX Runtime's CUDA build with the NVIDIA libraries it loads. Its
    /// runtime also runs every model on the CPU, so it replaces `Cpu`.
    Cuda,
}

/// One pinned archive and the libraries to keep from it.
pub struct Archive {
    pub url: &'static str,
    pub bytes: u64,
    pub sha256: &'static str,
    /// Archive members to keep, as (path in the archive, installed file name).
    /// A path ending in `/` keeps every library directly inside that folder.
    pub members: &'static [(&'static str, &'static str)],
}

pub struct Info {
    pub package: Package,
    pub title: &'static str,
    pub publisher: &'static str,
    /// The installed folder's name inside the data folder.
    pub directory: &'static str,
    /// The project page, linked as its Source.
    pub page: &'static str,
    pub license: &'static str,
    pub archives: &'static [Archive],
}

impl Info {
    pub fn download_bytes(&self) -> u64 {
        self.archives.iter().map(|a| a.bytes).sum()
    }
}

const LIBRARY_SUFFIXES: [&str; 3] = [".dll", ".so", ".dylib"];

#[cfg(all(target_os = "windows", target_arch = "x86_64"))]
const CATALOG: &[Info] = &[
    Info {
        package: Package::Cpu,
        title: "ONNX Runtime 1.32.0",
        publisher: "Microsoft",
        directory: "runtime",
        page: "https://onnxruntime.ai",
        license: "MIT",
        archives: &[Archive {
            url: "https://github.com/microsoft/onnxruntime/releases/download/v1.32.0/onnxruntime-win-x64-1.32.0.zip",
            bytes: 96_945_131,
            sha256: "aaa1d04fcf86bd31e84b90bc0cbde80e632bd0720dcc5d8ba05c4fe45c09d127",
            members: &[
                (
                    "onnxruntime-win-x64-1.32.0/lib/onnxruntime.dll",
                    "onnxruntime.dll",
                ),
                (
                    "onnxruntime-win-x64-1.32.0/lib/onnxruntime_providers_shared.dll",
                    "onnxruntime_providers_shared.dll",
                ),
            ],
        }],
    },
    Info {
        package: Package::Cuda,
        title: "NVIDIA GPU support (CUDA 12, cuDNN 9)",
        publisher: "Microsoft and NVIDIA",
        directory: "runtime-cuda",
        page: "https://onnxruntime.ai",
        license: "MIT · NVIDIA CUDA and cuDNN licences",
        archives: &[
            Archive {
                url: "https://github.com/microsoft/onnxruntime/releases/download/v1.32.0/onnxruntime-win-x64-gpu_cuda12-1.32.0.zip",
                bytes: 463_230_136,
                sha256: "11b2ee6bc3c25b559503ec52eca14515d6e38dc4c532cc3017644b0f01d83a39",
                members: &[
                    (
                        "onnxruntime-win-x64-gpu_cuda12-1.32.0/lib/onnxruntime.dll",
                        "onnxruntime.dll",
                    ),
                    (
                        "onnxruntime-win-x64-gpu_cuda12-1.32.0/lib/onnxruntime_providers_shared.dll",
                        "onnxruntime_providers_shared.dll",
                    ),
                    (
                        "onnxruntime-win-x64-gpu_cuda12-1.32.0/lib/onnxruntime_providers_cuda.dll",
                        "onnxruntime_providers_cuda.dll",
                    ),
                ],
            },
            Archive {
                url: "https://developer.download.nvidia.com/compute/cuda/redist/cuda_cudart/windows-x86_64/cuda_cudart-windows-x86_64-12.9.79-archive.zip",
                bytes: 3_521_238,
                sha256: "179e9c43b0735ffe67207b3da556eb5a0c50f3047961882b7657d3b822d34ef8",
                members: &[(
                    "cuda_cudart-windows-x86_64-12.9.79-archive/bin/cudart64_12.dll",
                    "cudart64_12.dll",
                )],
            },
            Archive {
                url: "https://developer.download.nvidia.com/compute/cuda/redist/libcublas/windows-x86_64/libcublas-windows-x86_64-12.9.2.10-archive.zip",
                bytes: 549_731_131,
                sha256: "62782c354e1536118caab8fe5fd295ac5fd9076e4814aba0bdaf032fe2b833ae",
                members: &[
                    (
                        "libcublas-windows-x86_64-12.9.2.10-archive/bin/cublas64_12.dll",
                        "cublas64_12.dll",
                    ),
                    (
                        "libcublas-windows-x86_64-12.9.2.10-archive/bin/cublasLt64_12.dll",
                        "cublasLt64_12.dll",
                    ),
                ],
            },
            Archive {
                url: "https://developer.download.nvidia.com/compute/cuda/redist/libcufft/windows-x86_64/libcufft-windows-x86_64-11.4.1.4-archive.zip",
                bytes: 198_361_265,
                sha256: "f26f80bb9abff3269c548e1559e8c2b4ba58ccb8acc6095bbc6404fc962d4b80",
                members: &[(
                    "libcufft-windows-x86_64-11.4.1.4-archive/bin/cufft64_11.dll",
                    "cufft64_11.dll",
                )],
            },
            Archive {
                url: "https://developer.download.nvidia.com/compute/cudnn/redist/cudnn/windows-x86_64/cudnn-windows-x86_64-9.28.1.4_cuda12-archive.zip",
                bytes: 1_885_727_510,
                sha256: "75bf8c4201adfe994213ac080b97ecba0e04ee86be10c1774982e837bee3ee8f",
                members: &[("cudnn-windows-x86_64-9.28.1.4_cuda12-archive/bin/x64/", "")],
            },
        ],
    },
];

#[cfg(all(target_os = "macos", target_arch = "aarch64"))]
const CATALOG: &[Info] = &[Info {
    package: Package::Cpu,
    title: "ONNX Runtime 1.32.0",
    publisher: "Microsoft",
    directory: "runtime",
    page: "https://onnxruntime.ai",
    license: "MIT",
    archives: &[Archive {
        url: "https://github.com/microsoft/onnxruntime/releases/download/v1.32.0/onnxruntime-osx-arm64-1.32.0.tgz",
        bytes: 38_721_388,
        sha256: "8ddca23f532b9d4fbb279ba9b08dab6c0ac94fdc9aec2eb44a1db7049216c043",
        members: &[(
            "onnxruntime-osx-arm64-1.32.0/lib/libonnxruntime.dylib",
            "libonnxruntime.dylib",
        )],
    }],
}];

#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
const CATALOG: &[Info] = &[Info {
    package: Package::Cpu,
    title: "ONNX Runtime 1.32.0",
    publisher: "Microsoft",
    directory: "runtime",
    page: "https://onnxruntime.ai",
    license: "MIT",
    archives: &[Archive {
        url: "https://github.com/microsoft/onnxruntime/releases/download/v1.32.0/onnxruntime-linux-x64-1.32.0.tgz",
        bytes: 13_425_244,
        sha256: "bb169b7e374731730d2ae406fb39de7be4b315f413a9132efe896261c31bb503",
        // The versioned file is the library itself; the unversioned names are links.
        members: &[(
            "onnxruntime-linux-x64-1.32.0/lib/libonnxruntime.so.1.32.0",
            "libonnxruntime.so",
        )],
    }],
}];

#[cfg(not(any(
    all(target_os = "windows", target_arch = "x86_64"),
    all(target_os = "macos", target_arch = "aarch64"),
    all(target_os = "linux", target_arch = "x86_64"),
)))]
const CATALOG: &[Info] = &[];

/// The packages this platform can download.
pub fn catalog() -> &'static [Info] {
    CATALOG
}

pub fn info(package: Package) -> Option<&'static Info> {
    CATALOG.iter().find(|info| info.package == package)
}

/// Marks a complete install; written last, so a folder without it is not trusted.
const MARKER: &str = "photosort-runtime.txt";

/// The installed folder of `package` under the data folder `root`, when complete.
pub fn installed(root: &Path, package: Package) -> Option<PathBuf> {
    let info = info(package)?;
    let directory = root.join(info.directory);
    let marker = std::fs::read_to_string(directory.join(MARKER)).ok()?;
    (marker.trim() == marker_text(info)).then_some(directory)
}

/// A complete install of `package` from another build: its marker names
/// other pins, so this build does not load it until it is updated.
pub fn outdated(root: &Path, package: Package) -> bool {
    info(package).is_some_and(|info| {
        std::fs::read_to_string(root.join(info.directory).join(MARKER))
            .is_ok_and(|marker| marker.trim() != marker_text(info))
    })
}

fn marker_text(info: &Info) -> String {
    let sums: Vec<_> = info.archives.iter().map(|a| a.sha256).collect();
    format!("{} {}", info.title, sums.join(" "))
}

/// Whether this computer has an NVIDIA driver, which CUDA needs and no
/// download can provide.
pub fn nvidia_driver_present() -> bool {
    #[cfg(target_os = "windows")]
    {
        std::env::var_os("SystemRoot")
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from(r"C:\Windows"))
            .join("System32")
            .join("nvcuda.dll")
            .is_file()
    }
    #[cfg(not(target_os = "windows"))]
    {
        false
    }
}

/// Downloads, verifies and installs `package` into `root`, replacing an older
/// copy only once the new one is complete.
pub(super) fn install(
    root: &Path,
    package: Package,
    cancelled: &impl Fn() -> bool,
    progress: &impl Fn(u64, u64),
) -> Result<PathBuf> {
    install_from(
        root,
        package,
        cancelled,
        progress,
        &|archive, file, cancelled, progress| {
            super::download::fetch(
                archive.url,
                archive.bytes,
                archive.sha256,
                file,
                &cancelled,
                &progress,
            )
        },
    )
}

/// Places one archive at the given path; `install_from` verifies it afterwards.
type Obtain<'a> = dyn Fn(&Archive, &Path, &dyn Fn() -> bool, &dyn Fn(u64)) -> Result<()> + 'a;

/// Installs `package` from archives `obtain` provides (downloads in the app,
/// local copies in tests). Each archive is checked by size and SHA-256 before
/// anything is unpacked, whatever its source.
fn install_from(
    root: &Path,
    package: Package,
    cancelled: &dyn Fn() -> bool,
    progress: &dyn Fn(u64, u64),
    obtain: &Obtain,
) -> Result<PathBuf> {
    let info = info(package).context("This package is not available on this platform")?;
    std::fs::create_dir_all(root)?;
    sweep(root);
    let staging = tempfile::Builder::new()
        .prefix(&format!(".{}-", info.directory))
        .tempdir_in(root)?;
    let total = info.download_bytes();
    let mut done = 0;
    for (index, archive) in info.archives.iter().enumerate() {
        ensure!(!cancelled(), "Cancelled");
        let name = archive.url.rsplit('/').next().unwrap_or("archive");
        let file = staging.path().join(format!("download-{index}-{name}"));
        obtain(archive, &file, cancelled, &|n| progress(done + n, total))
            .with_context(|| format!("Download {name}"))?;
        verify(&file, archive, cancelled).with_context(|| format!("Verify {name}"))?;
        done += archive.bytes;
        extract(&file, archive, staging.path(), cancelled)
            .with_context(|| format!("Unpack {name}"))?;
        std::fs::remove_file(&file)?;
    }
    ensure!(!cancelled(), "Cancelled");
    std::fs::write(staging.path().join(MARKER), marker_text(info))?;
    let destination = root.join(info.directory);
    replace_directory(staging.keep(), &destination)?;
    Ok(destination)
}

fn verify(file: &Path, archive: &Archive, cancelled: &dyn Fn() -> bool) -> Result<()> {
    let mut input = File::open(file)?;
    let mut hash = Sha256::new();
    let mut buffer = vec![0; 1 << 20];
    let mut bytes = 0u64;
    loop {
        ensure!(!cancelled(), "Cancelled");
        let n = input.read(&mut buffer)?;
        if n == 0 {
            break;
        }
        hash.update(&buffer[..n]);
        bytes += n as u64;
    }
    ensure!(
        bytes == archive.bytes,
        "Size differs from the pinned {} bytes",
        archive.bytes
    );
    ensure!(
        hex(&hash.finalize()) == archive.sha256,
        "SHA-256 differs from the pinned value"
    );
    Ok(())
}

/// Unpacks only the listed members with the system `tar` (bsdtar on Windows 10+
/// and macOS reads .zip and .tgz; GNU tar on Linux reads .tgz).
fn extract(
    archive: &Path,
    spec: &Archive,
    into: &Path,
    cancelled: &dyn Fn() -> bool,
) -> Result<()> {
    let scratch = tempfile::Builder::new()
        .prefix(".unpack-")
        .tempdir_in(into)?;
    // Unpacks these members of the archive into the scratch folder.
    let unpack = |members: &[&str]| -> Result<()> {
        let mut command = std::process::Command::new(tar_program());
        command
            .arg("-xf")
            .arg(archive)
            .arg("-C")
            .arg(scratch.path())
            .args(members);
        let output = command.output().context("Run tar to unpack the download")?;
        ensure!(
            output.status.success(),
            "tar failed: {}",
            String::from_utf8_lossy(&output.stderr).trim()
        );
        Ok(())
    };
    let members: Vec<&str> = spec
        .members
        .iter()
        .map(|(member, _)| member.trim_end_matches('/'))
        .collect();
    unpack(&members)?;
    for (member, name) in spec.members {
        ensure!(!cancelled(), "Cancelled");
        let source = scratch.path().join(member.trim_end_matches('/'));
        if member.ends_with('/') {
            let mut kept = 0;
            for entry in std::fs::read_dir(&source)? {
                let entry = entry?;
                let file_name = entry.file_name();
                let text = file_name.to_string_lossy();
                if entry.file_type()?.is_file()
                    && LIBRARY_SUFFIXES.iter().any(|s| text.ends_with(s))
                {
                    std::fs::rename(entry.path(), into.join(&file_name))?;
                    kept += 1;
                }
            }
            ensure!(kept > 0, "{member} holds no libraries");
        } else {
            let metadata = std::fs::symlink_metadata(&source)
                .with_context(|| format!("{member} is missing from the download"))?;
            // macOS archives name the library by a link to its versioned
            // file beside it: unpack and keep that file instead.
            let source = if metadata.file_type().is_symlink() {
                let link = std::fs::read_link(&source)?;
                let sibling = link
                    .to_str()
                    .filter(|name| !name.is_empty() && !name.contains(['/', '\\']) && *name != "..")
                    .with_context(|| format!("{member} links outside its folder"))?;
                let target = match member.rsplit_once('/') {
                    Some((folder, _)) => format!("{folder}/{sibling}"),
                    None => sibling.to_owned(),
                };
                unpack(&[&target])?;
                scratch.path().join(target)
            } else {
                source
            };
            ensure!(
                std::fs::symlink_metadata(&source)?.file_type().is_file(),
                "{member} is not a regular file"
            );
            std::fs::rename(&source, into.join(name))?;
        }
    }
    Ok(())
}

/// Windows ships bsdtar as `%SystemRoot%\System32\tar.exe`; use it by full path so
/// another `tar` on PATH (Git's GNU tar cannot read .zip) is never picked.
fn tar_program() -> PathBuf {
    #[cfg(target_os = "windows")]
    {
        let system = std::env::var_os("SystemRoot")
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from(r"C:\Windows"))
            .join("System32")
            .join("tar.exe");
        if system.is_file() {
            return system;
        }
    }
    PathBuf::from("tar")
}

/// Moves the completed `staging` folder to `destination`. An existing copy is
/// set aside first and removed afterwards. Windows lets a folder whose
/// libraries are loaded be renamed but not deleted, so a copy in use is set
/// aside for [`sweep`]; if it cannot even be renamed, the error asks for a
/// restart and nothing changes.
fn replace_directory(staging: PathBuf, destination: &Path) -> Result<()> {
    if destination.exists() {
        let old = destination.with_extension("old");
        if let Err(error) = [destination, &old]
            .into_iter()
            .filter(|folder| folder.exists())
            .try_for_each(ensure_installed_here)
        {
            let _ = std::fs::remove_dir_all(&staging);
            return Err(error);
        }
        if old.exists()
            && let Err(error) = discard(&old)
        {
            let _ = std::fs::remove_dir_all(&staging);
            anyhow::bail!(
                "The previous runtime is in use ({error}). Restart PhotoSort, then install again"
            );
        }
        if let Err(error) = std::fs::rename(destination, &old) {
            let _ = std::fs::remove_dir_all(&staging);
            anyhow::bail!(
                "The installed runtime is in use ({error}). Restart PhotoSort, then install again"
            );
        }
        if let Err(error) = std::fs::rename(&staging, destination) {
            let _ = std::fs::rename(&old, destination);
            let _ = std::fs::remove_dir_all(&staging);
            return Err(error.into());
        }
        // Still loaded on Windows until a restart: what stays is set aside
        // for the sweep at the next start.
        let _ = discard(&old);
    } else {
        std::fs::rename(&staging, destination)?;
    }
    Ok(())
}

/// Refuses a folder PhotoSort did not install: one without the marker, as
/// a "runtime" folder of their own in a data root the user chose, or one
/// they copied a library into by hand. An install from another build has
/// its marker and is PhotoSort's to replace or remove.
fn ensure_installed_here(directory: &Path) -> Result<()> {
    let marked =
        |path: &Path| std::fs::symlink_metadata(path).is_ok_and(|meta| meta.file_type().is_file());
    ensure!(
        std::fs::symlink_metadata(directory).is_ok_and(|meta| meta.file_type().is_dir())
            && marked(&directory.join(MARKER)),
        "{} was not installed by PhotoSort, so it is left as it is. Move what is in it elsewhere, then try again",
        crate::core::text::shown(directory)
    );
    Ok(())
}

/// A runtime folder being removed is renamed to this first, so a removal
/// that stops partway never leaves a half-removed install, without its
/// marker, where one is looked for. Folders left with this name are
/// PhotoSort's own: [`sweep`] removes them.
const REMOVING: &str = ".runtime-removing-";

/// What [`discard`] did with a folder.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Discarded {
    /// Deleted.
    Gone,
    /// Out of the way, but files in it are still in use (Windows keeps
    /// loaded libraries until PhotoSort quits): [`sweep`] deletes them at
    /// the next start. This is the folder they are in until then.
    SetAside(PathBuf),
}

/// Removes PhotoSort's own `directory`: renamed aside first, then deleted.
/// Windows allows the rename while a library in it is loaded but not the
/// delete, so what cannot be deleted stays aside for [`sweep`].
fn discard(directory: &Path) -> std::io::Result<Discarded> {
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |since| since.as_nanos());
    let aside = directory.with_file_name(format!("{REMOVING}{}-{stamp}", std::process::id()));
    std::fs::rename(directory, &aside)?;
    Ok(match std::fs::remove_dir_all(&aside) {
        Ok(()) => Discarded::Gone,
        Err(error) => {
            tracing::info!(path = %aside.display(), %error, "runtime folder in use, removed at the next start");
            Discarded::SetAside(aside)
        }
    })
}

/// Removes what earlier removals in `root` left aside. Runs on every start,
/// with the model check, before an install and before a removal. Nothing
/// loads from these folders, since none is where a runtime is looked for,
/// so at the next start they can be deleted.
pub fn sweep(root: &Path) {
    let Ok(entries) = std::fs::read_dir(root) else {
        return;
    };
    for entry in entries.flatten() {
        let aside = entry
            .file_name()
            .to_str()
            .is_some_and(|name| name.starts_with(REMOVING));
        if aside && entry.file_type().is_ok_and(|kind| kind.is_dir()) {
            match std::fs::remove_dir_all(entry.path()) {
                Ok(()) => {
                    tracing::info!(path = %entry.path().display(), "removed a runtime set aside earlier")
                }
                Err(error) => {
                    tracing::info!(path = %entry.path().display(), %error, "runtime set aside earlier is still in use")
                }
            }
        }
    }
}

/// Removes an installed package. While its libraries are loaded, its files
/// are set aside and deleted at the next start.
pub(super) fn remove(root: &Path, package: Package) -> Result<Discarded> {
    let info = info(package).context("This package is not available on this platform")?;
    sweep(root);
    let directory = root.join(info.directory);
    if !directory.exists() {
        return Ok(Discarded::Gone);
    }
    ensure_installed_here(&directory)?;
    discard(&directory).map_err(|error| {
        anyhow::anyhow!(
            "{} is in use ({error}). Restart PhotoSort, then remove it again",
            info.title
        )
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn every_archive_is_pinned_from_its_publisher_and_keeps_libraries_only() {
        for info in catalog() {
            assert!(!info.archives.is_empty(), "{}", info.title);
            for archive in info.archives {
                assert!(
                    archive.url.starts_with(
                        "https://github.com/microsoft/onnxruntime/releases/download/v1.32.0/"
                    ) || archive
                        .url
                        .starts_with("https://developer.download.nvidia.com/compute/"),
                    "{}",
                    archive.url
                );
                assert_eq!(archive.sha256.len(), 64);
                assert!(
                    archive
                        .sha256
                        .bytes()
                        .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
                );
                assert!(archive.bytes > 0);
                for (member, name) in archive.members {
                    assert!(
                        member.ends_with('/') || LIBRARY_SUFFIXES.iter().any(|s| name.ends_with(s)),
                        "{member}"
                    );
                }
            }
        }
        // Every platform PhotoSort releases on can install the CPU runtime.
        if cfg!(any(
            all(target_os = "windows", target_arch = "x86_64"),
            all(target_os = "macos", target_arch = "aarch64"),
            all(target_os = "linux", target_arch = "x86_64"),
        )) {
            assert!(info(Package::Cpu).is_some());
        }
    }
    /// Installs every package from local copies of its pinned archives:
    /// `PHOTOSORT_RUNTIME_ARCHIVES=<folder> PHOTOSORT_RUNTIME_ROOT=<data folder>
    /// cargo test runtime_packages_install_from_local_archives -- --ignored`.
    /// Copies with any other content are refused like a bad download.
    #[test]
    #[ignore = "needs the pinned archives on disk"]
    fn runtime_packages_install_from_local_archives() {
        let archives = PathBuf::from(std::env::var_os("PHOTOSORT_RUNTIME_ARCHIVES").unwrap());
        let root = PathBuf::from(std::env::var_os("PHOTOSORT_RUNTIME_ROOT").unwrap());
        for info in catalog() {
            let directory = install_from(
                &root,
                info.package,
                &|| false,
                &|_, _| {},
                &|archive, file, _, _| {
                    let name = archive.url.rsplit('/').next().unwrap();
                    std::fs::copy(archives.join(name), file)?;
                    Ok(())
                },
            )
            .unwrap();
            assert_eq!(installed(&root, info.package), Some(directory.clone()));
            let files = std::fs::read_dir(&directory).unwrap().count();
            eprintln!("{}: {files} files in {}", info.title, directory.display());
        }
    }
    #[test]
    fn a_download_with_other_content_is_refused_and_nothing_is_installed() {
        let Some(info) = info(Package::Cpu) else {
            return;
        };
        let root = tempfile::tempdir().unwrap();
        let result = install_from(
            root.path(),
            Package::Cpu,
            &|| false,
            &|_, _| {},
            &|_, file, _, _| {
                std::fs::write(file, b"not the pinned archive")?;
                Ok(())
            },
        );
        assert!(format!("{:#}", result.unwrap_err()).contains("Size differs"));
        assert!(installed(root.path(), Package::Cpu).is_none());
        assert!(!root.path().join(info.directory).exists());
        // Only the emptied staging folder's removal is pending; nothing else was left.
        assert_eq!(std::fs::read_dir(root.path()).unwrap().count(), 0);
    }
    #[test]
    fn a_folder_counts_as_installed_only_with_the_marker_for_these_pins() {
        let Some(info) = info(Package::Cpu) else {
            return;
        };
        let root = tempfile::tempdir().unwrap();
        assert!(installed(root.path(), Package::Cpu).is_none());
        let directory = root.path().join(info.directory);
        std::fs::create_dir_all(&directory).unwrap();
        assert!(installed(root.path(), Package::Cpu).is_none());
        assert!(
            !outdated(root.path(), Package::Cpu),
            "unfinished, not older"
        );
        std::fs::write(directory.join(MARKER), "an older package").unwrap();
        assert!(installed(root.path(), Package::Cpu).is_none());
        assert!(outdated(root.path(), Package::Cpu));
        std::fs::write(directory.join(MARKER), marker_text(info)).unwrap();
        assert_eq!(installed(root.path(), Package::Cpu), Some(directory));
        assert!(!outdated(root.path(), Package::Cpu));
        assert_eq!(remove(root.path(), Package::Cpu).unwrap(), Discarded::Gone);
        assert!(installed(root.path(), Package::Cpu).is_none());
        assert_eq!(std::fs::read_dir(root.path()).unwrap().count(), 0);
    }
    /// A finished download, ready to be moved into place.
    fn staged(root: &Path, info: &Info) -> PathBuf {
        let staging = root.join(".runtime-staging");
        std::fs::create_dir_all(&staging).unwrap();
        std::fs::write(staging.join(MARKER), marker_text(info)).unwrap();
        staging
    }
    #[test]
    fn a_runtime_folder_photosort_did_not_install_is_never_removed_or_replaced() {
        let Some(info) = info(Package::Cpu) else {
            return;
        };
        // PHOTOSORT_DATA_ROOT can name a folder that has a "runtime" of its
        // own, and users once copied a library into it by hand.
        let root = tempfile::tempdir().unwrap();
        let directory = root.path().join(info.directory);
        let old = directory.with_extension("old");
        for folder in [&directory, &old] {
            std::fs::create_dir_all(folder).unwrap();
            std::fs::write(folder.join("theirs.jpg"), b"photo").unwrap();
        }
        assert!(remove(root.path(), Package::Cpu).is_err());
        assert!(replace_directory(staged(root.path(), info), &directory).is_err());
        std::fs::remove_dir_all(&old).unwrap();
        assert!(replace_directory(staged(root.path(), info), &directory).is_err());
        assert_eq!(
            std::fs::read(directory.join("theirs.jpg")).unwrap(),
            b"photo"
        );
        // PhotoSort's own install beside a "runtime.old" of the user's: the
        // install stays, and so does their folder.
        std::fs::remove_file(directory.join("theirs.jpg")).unwrap();
        std::fs::write(directory.join(MARKER), "an older package").unwrap();
        std::fs::create_dir_all(&old).unwrap();
        std::fs::write(old.join("theirs.jpg"), b"photo").unwrap();
        assert!(replace_directory(staged(root.path(), info), &directory).is_err());
        assert!(directory.join(MARKER).is_file());
        assert_eq!(std::fs::read(old.join("theirs.jpg")).unwrap(), b"photo");
        // An install from another build is PhotoSort's own: it is replaced.
        std::fs::remove_dir_all(&old).unwrap();
        replace_directory(staged(root.path(), info), &directory).unwrap();
        assert_eq!(installed(root.path(), Package::Cpu), Some(directory));
    }
    /// A removal that stops partway, as with a library Windows keeps
    /// loaded, leaves nothing PhotoSort would later refuse as not its own.
    #[cfg(unix)]
    #[test]
    fn a_runtime_removal_that_stops_partway_is_finished_later() {
        use std::os::unix::fs::PermissionsExt;
        let Some(info) = info(Package::Cpu) else {
            return;
        };
        let root = tempfile::tempdir().unwrap();
        let directory = root.path().join(info.directory);
        replace_directory(staged(root.path(), info), &directory).unwrap();
        let locked = directory.join("lib");
        std::fs::create_dir_all(&locked).unwrap();
        std::fs::write(locked.join("onnxruntime.dll"), b"in use").unwrap();
        std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o500)).unwrap();
        // Reported, so the user knows it goes at the next start.
        let Discarded::SetAside(left) = remove(root.path(), Package::Cpu).unwrap() else {
            panic!("a library in it could not be deleted");
        };
        // Out of the way at once, the rest set aside under PhotoSort's name.
        assert!(!directory.exists());
        let aside: Vec<PathBuf> = std::fs::read_dir(root.path())
            .unwrap()
            .flatten()
            .map(|entry| entry.path())
            .filter(|path| {
                path.file_name()
                    .unwrap()
                    .to_string_lossy()
                    .starts_with(REMOVING)
            })
            .collect();
        assert_eq!(aside, [left]);
        // A new install goes ahead, and the next start removes what was left.
        replace_directory(staged(root.path(), info), &directory).unwrap();
        assert_eq!(installed(root.path(), Package::Cpu), Some(directory));
        std::fs::set_permissions(aside[0].join("lib"), std::fs::Permissions::from_mode(0o700))
            .unwrap();
        sweep(root.path());
        assert!(!aside[0].exists());
    }
    /// Windows keeps a loaded runtime's files until PhotoSort quits: the
    /// restart that takes is said for as long as they are there.
    #[cfg(unix)]
    #[test]
    fn the_restart_reminder_stays_until_the_removed_files_are_gone() {
        use std::os::unix::fs::PermissionsExt;
        let Some(info) = info(Package::Cpu) else {
            return;
        };
        let root = tempfile::tempdir().unwrap();
        let directory = root.path().join(info.directory);
        replace_directory(staged(root.path(), info), &directory).unwrap();
        let locked = directory.join("lib");
        std::fs::create_dir_all(&locked).unwrap();
        std::fs::write(locked.join("onnxruntime.dll"), b"in use").unwrap();
        std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o500)).unwrap();
        let mut worker = Worker::new(vec![root.path().into()], std::sync::Arc::new(|| {}));
        let mut message_after = |work| {
            worker.start(work).unwrap();
            let until = std::time::Instant::now() + crate::test_support::worker_patience();
            while worker.state().running {
                assert!(std::time::Instant::now() < until);
                std::thread::sleep(std::time::Duration::from_millis(1));
            }
            worker.state().message
        };
        let reminder = "Restart PhotoSort to finish removing the AI runtime";
        assert_eq!(message_after(Work::RemoveRuntime(Package::Cpu)), reminder);
        assert_eq!(message_after(Work::Inspect), reminder);
        // Other work says its own result, and the next check the reminder.
        assert_eq!(
            message_after(Work::All(Vec::new())),
            "Downloaded and verified · 0 items"
        );
        assert_eq!(message_after(Work::Inspect), reminder);
        let left = std::fs::read_dir(root.path())
            .unwrap()
            .flatten()
            .map(|entry| entry.path())
            .find(|path| path.join("lib").is_dir())
            .unwrap();
        std::fs::set_permissions(left.join("lib"), std::fs::Permissions::from_mode(0o700)).unwrap();
        assert_eq!(message_after(Work::Inspect), "");
        assert!(!left.exists());
    }
}
