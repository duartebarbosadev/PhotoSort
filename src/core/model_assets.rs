//! One catalog and verification/install policy for every native model.
use super::{model::Fingerprint, models};
use anyhow::{Context, Result, ensure};
use sha2::{Digest, Sha256};
use std::{
    collections::HashMap,
    fs::File,
    io::{Read, Write},
    path::{Path, PathBuf},
};
mod worker;
pub use worker::{Changes, Progress, State, Work, Worker};
mod download;
pub mod runtime;
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Id {
    Scene,
    Aesthetic,
    Detector,
    Landmarks,
    Blendshapes,
    People,
    Persons,
    Identity,
    Rotation,
}
#[derive(Clone, Copy)]
pub struct Asset {
    pub id: Id,
    pub name: &'static str,
    pub title: &'static str,
    /// The model's own short name, shown beside its role.
    pub model: &'static str,
    pub bytes: u64,
    /// Direct download of the pinned file.
    pub url: &'static str,
    pub license: &'static str,
    /// Terms to read before downloading, shown beside the Download action.
    pub download_note: Option<&'static str>,
    /// The upstream model or project page (resources/ASSETS.md).
    pub page: &'static str,
    /// Where the file comes from and what kind of model it is.
    pub origin: &'static str,
    /// What it does, in plain language.
    pub about: &'static str,
    /// Needed only by an optional mode or step (People folders, Fix
    /// Rotation) rather than by the analysis most steps share.
    pub optional: bool,
}
pub const ALL: [Asset; 9] = [
    Asset {
        id: Id::Scene,
        name: "dinov2-small.onnx",
        title: "Scene and subject similarity",
        model: "DINOv2 small",
        bytes: 88_532_934,
        url: "https://huggingface.co/onnx-community/dinov2-small/resolve/8b1f705a3a7f6f062f6bdd21986c1583d3ef105d/onnx/model.onnx",
        license: "Apache-2.0",
        download_note: None,
        page: "https://huggingface.co/onnx-community/dinov2-small/tree/8b1f705a3a7f6f062f6bdd21986c1583d3ef105d",
        origin: "Meta DINOv2 small (ViT-S/14), ONNX export by onnx-community, pinned revision",
        about: "Recognises what each photo shows, so similar shots and bursts can be grouped.",
        optional: false,
    },
    Asset {
        id: Id::Aesthetic,
        name: "aesthetic.onnx",
        title: "Aesthetic scoring",
        model: "cafe_aesthetic",
        // Basic-level ORT folding of the pinned export (examples/fold_model.rs),
        // then Gemm weights stored pre-transposed (scripts/transpose_gemm_weights.py).
        bytes: 534_515_718,
        url: "https://github.com/duartebarbosadev/PhotoSort/releases/download/models-4/aesthetic.onnx",
        license: "AGPL-3.0 model card",
        download_note: Some(
            "This model is licensed under AGPL-3.0, unlike the others. Its licence and model card are on its Source page.",
        ),
        page: "https://huggingface.co/cafeai/cafe_aesthetic/tree/48a343764f786abc1ca8aaddfcd60a688a70da9b",
        origin: "cafe_aesthetic (BEiT image classifier), exported to ONNX and folded for this app",
        about: "Rates how appealing a photo looks, to rank the candidates in Pick Best.",
        optional: false,
    },
    Asset {
        id: Id::Detector,
        name: "face_detector.onnx",
        title: "Face detection",
        model: "MediaPipe BlazeFace",
        bytes: 425_659,
        url: "https://github.com/duartebarbosadev/PhotoSort/releases/download/models-4/face_detector.onnx",
        license: "MediaPipe / Apache-2.0",
        download_note: None,
        page: "https://github.com/google-ai-edge/mediapipe",
        origin: "Google MediaPipe face detector from face_landmarker.task, converted to ONNX",
        about: "Finds the faces in each photo.",
        optional: false,
    },
    Asset {
        id: Id::Landmarks,
        name: "face_landmarks_detector.onnx",
        title: "Face landmarks",
        model: "MediaPipe Face Mesh V2",
        // Pooling pads made explicit for Core ML (scripts/explicit_pads.py).
        bytes: 4_996_107,
        url: "https://github.com/duartebarbosadev/PhotoSort/releases/download/models-4/face_landmarks_detector.onnx",
        license: "MediaPipe / Apache-2.0",
        download_note: None,
        page: "https://storage.googleapis.com/mediapipe-assets/Model%20Card%20MediaPipe%20Face%20Mesh%20V2.pdf",
        origin: "Google MediaPipe Face Mesh V2, converted to ONNX",
        about: "Maps the points of each face, used for eyes and alignment.",
        optional: false,
    },
    Asset {
        id: Id::Blendshapes,
        name: "face_blendshapes.onnx",
        title: "Eye openness",
        model: "MediaPipe Blendshapes",
        // MediaPipe face_blendshapes.tflite via scripts/convert_blendshapes.py.
        bytes: 1_884_171,
        url: "https://github.com/duartebarbosadev/PhotoSort/releases/download/models-4/face_blendshapes.onnx",
        license: "MediaPipe / Apache-2.0",
        download_note: None,
        page: "https://github.com/google-ai-edge/mediapipe",
        origin: "Google MediaPipe face blendshapes (52 expression scores), converted to ONNX",
        about: "Tells whether eyes are open or closed.",
        optional: false,
    },
    Asset {
        id: Id::People,
        name: "face_recognition_sface.onnx",
        title: "Person recognition",
        model: "SFace",
        bytes: 38_696_353,
        url: "https://media.githubusercontent.com/media/opencv/opencv_zoo/47534e27c9851bb1128ccc0102f1145e27f23f98/models/face_recognition_sface/face_recognition_sface_2021dec.onnx",
        license: "Apache-2.0",
        download_note: None,
        page: "https://github.com/opencv/opencv_zoo/tree/47534e27c9851bb1128ccc0102f1145e27f23f98/models/face_recognition_sface",
        origin: "OpenCV Zoo SFace (MobileFaceNet), unmodified, pinned revision",
        about: "Recognises the same person across photos, for People folders in Organize, and keeps photos of different people apart in Pick Best's Same subject.",
        optional: true,
    },
    Asset {
        id: Id::Persons,
        name: "person_detector.onnx",
        title: "Person detection",
        model: "YOLOX-nano",
        bytes: 3_659_407,
        url: "https://github.com/Megvii-BaseDetection/YOLOX/releases/download/0.1.1rc0/yolox_nano.onnx",
        license: "Apache-2.0",
        download_note: None,
        page: "https://github.com/Megvii-BaseDetection/YOLOX/releases/tag/0.1.1rc0",
        origin: "Megvii YOLOX-nano (COCO object detector), unmodified 0.1.1rc0 release asset",
        about: "Finds the people in each photo, also seen from behind, for Pick Best's people filter.",
        optional: false,
    },
    Asset {
        id: Id::Identity,
        name: "person_reid.onnx",
        title: "Person matching",
        model: "YoutuReID",
        // OpenCV Zoo YoutuReID in half precision (scripts/convert_person_reid.py).
        bytes: 53_466_391,
        url: "https://github.com/duartebarbosadev/PhotoSort/releases/download/models-4/person_reid.onnx",
        license: "Apache-2.0",
        download_note: None,
        page: "https://github.com/opencv/opencv_zoo/tree/953d93cef45b6532d5fcdced815e6b5dae898d93/models/person_reid_youtureid",
        origin: "OpenCV Zoo YoutuReID (Tencent Youtu Lab), stored in half precision for this app",
        about: "Tells two people apart without their faces, so Pick Best's Same subject keeps photos of different people apart.",
        optional: false,
    },
    Asset {
        id: Id::Rotation,
        name: "orientation.onnx",
        title: "Orientation detection",
        model: "Deep Image Orientation v2",
        bytes: 80_578_424,
        url: "https://github.com/duartebarbosadev/deep-image-orientation-detection/releases/download/v2/orientation_model_v2_0.9882.onnx",
        license: "MIT (upstream repository)",
        download_note: None,
        page: "https://github.com/duartebarbosadev/deep-image-orientation-detection/releases/tag/v2",
        origin: "deep-image-orientation-detection v2 release asset, unmodified",
        about: "Spots photos that are sideways or upside down.",
        optional: true,
    },
];
impl Id {
    pub fn asset(self) -> &'static Asset {
        ALL.iter().find(|a| a.id == self).unwrap()
    }
}
impl Asset {
    pub fn checksum(&self) -> &'static str {
        let path = format!("models/{}", self.name);
        include_str!("../../resources/SHA256SUMS")
            .lines()
            .find_map(|line| {
                let (sum, file) = line.split_once("  ")?;
                (file == path).then_some(sum)
            })
            .expect("Every managed asset has a pinned checksum")
    }
}
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Issue {
    pub missing: Vec<Id>,
    pub runtime_missing: bool,
}
impl Issue {
    pub fn is_empty(&self) -> bool {
        self.missing.is_empty() && !self.runtime_missing
    }
}
pub fn required(profile: super::jobs::AnalysisProfile) -> &'static [Id] {
    use super::jobs::AnalysisProfile::*;
    match profile {
        Technical => &[],
        Visual | Mixed => &[Id::Scene],
        Faces => &[Id::Detector, Id::Landmarks, Id::Blendshapes, Id::People],
        Duplicates | Subjects => &[Id::Scene, Id::Detector, Id::Landmarks, Id::Blendshapes],
        Quality => &[
            Id::Scene,
            Id::Aesthetic,
            Id::Detector,
            Id::Landmarks,
            Id::Blendshapes,
            Id::Persons,
            Id::Identity,
            Id::People,
        ],
    }
}
fn runtime_file() -> Option<PathBuf> {
    models::runtime_path().filter(|path| usable_runtime_file(path))
}
fn usable_runtime_file(path: &Path) -> bool {
    Fingerprint::read(path).is_ok_and(|f| f.bytes > 0)
}
/// Cheap worker-side prerequisite check. Full hash verification is explicit in
/// model setup and on import; never hash hundreds of MB on a UI frame.
pub fn preflight(ids: &[Id]) -> Issue {
    if ids.is_empty() {
        return Issue::default();
    }
    Issue {
        runtime_missing: runtime_file().is_none(),
        missing: ids
            .iter()
            .copied()
            .filter(|id| {
                let path = if *id == Id::Rotation {
                    models::orientation_model()
                } else {
                    models::model_path(id.asset().name)
                };
                path.and_then(|p| Fingerprint::read(&p).ok())
                    .is_none_or(|f| {
                        f.bytes == 0 || (*id != Id::Rotation && f.bytes != id.asset().bytes)
                    })
            })
            .collect(),
    }
}
#[derive(Clone, Debug)]
pub enum Health {
    Missing,
    Verified(PathBuf),
    /// The copy in the data folder is another build's version of the model.
    /// Every install there is checked before it is kept, so a copy that no
    /// longer matches came from another build, not from damage.
    Outdated(PathBuf),
    Invalid(PathBuf, String),
}
#[derive(Clone)]
pub struct Row {
    pub id: Id,
    pub health: Health,
    pub bundled: Option<PathBuf>,
    pub managed: Option<ManagedCopy>,
    /// Bytes an interrupted download kept, which the next one continues from.
    pub partial: u64,
}
#[derive(Clone)]
pub struct Snapshot {
    pub orientation_override: Option<(PathBuf, bool)>,
    pub rows: Vec<Row>,
    pub runtime: Option<PathBuf>,
    /// The ONNX Runtime downloaded into the data folder, when complete. It
    /// can be removed; a copy inside the app cannot.
    pub cpu: Option<PathBuf>,
    /// The installed NVIDIA GPU support package, when complete.
    pub cuda: Option<PathBuf>,
    /// NVIDIA GPU support from another build is installed; see
    /// [`runtime::outdated`].
    pub cuda_outdated: bool,
    pub hash_reads: usize,
}
#[derive(Default)]
pub struct Inspector {
    cache: HashMap<PathBuf, (Fingerprint, &'static str, bool)>,
    pub hash_reads: usize,
}
pub struct Installed {
    pub path: PathBuf,
    pub fingerprint: Fingerprint,
}
impl Inspector {
    fn remember_install(&mut self, asset: &Asset, installed: &Installed) {
        self.cache.insert(
            installed.path.clone(),
            (installed.fingerprint, asset.checksum(), true),
        );
    }
    pub fn verify(
        &mut self,
        asset: &Asset,
        path: &Path,
        cancelled: &impl Fn() -> bool,
    ) -> Result<bool> {
        self.verify_expected(path, asset.bytes, asset.checksum(), cancelled)
    }
    fn verify_expected(
        &mut self,
        path: &Path,
        bytes: u64,
        checksum: &'static str,
        cancelled: &impl Fn() -> bool,
    ) -> Result<bool> {
        let before = Fingerprint::read(path)?;
        if before.bytes != bytes {
            return Ok(false);
        }
        if let Some((fp, expected, valid)) = self.cache.get(path)
            && *fp == before
            && *expected == checksum
        {
            return Ok(*valid);
        }
        let mut file = File::open(path)?;
        let mut hash = Sha256::new();
        let mut buf = [0; 64 * 1024];
        loop {
            ensure!(!cancelled(), "Cancelled");
            let n = file.read(&mut buf)?;
            if n == 0 {
                break;
            }
            hash.update(&buf[..n]);
        }
        ensure!(
            Fingerprint::read(path)? == before,
            "Model changed while verifying"
        );
        let valid = hex(&hash.finalize()) == checksum;
        self.hash_reads += 1;
        self.cache.insert(path.into(), (before, checksum, valid));
        Ok(valid)
    }
    pub fn inspect(
        &mut self,
        roots: &[PathBuf],
        cancelled: &impl Fn() -> bool,
    ) -> Result<Snapshot> {
        let mut rows = Vec::new();
        for asset in ALL {
            ensure!(!cancelled(), "Cancelled");
            let candidates: Vec<_> = roots
                .iter()
                .map(|root| root.join("models").join(asset.name))
                .collect();
            let current = candidates.iter().find(|p| p.symlink_metadata().is_ok());
            let health = match current {
                None => Health::Missing,
                Some(path) => match self.verify(&asset, path, cancelled) {
                    Ok(true) => Health::Verified(path.clone()),
                    Ok(false) if Some(path) == candidates.first() => Health::Outdated(path.clone()),
                    Ok(false) => Health::Invalid(
                        path.clone(),
                        "Size or SHA-256 differs from this build’s model".into(),
                    ),
                    Err(e) => {
                        ensure!(!cancelled(), "Cancelled");
                        Health::Invalid(path.clone(), e.to_string())
                    }
                },
            };
            let managed = roots
                .first()
                .and_then(|root| review_managed(root, asset.id).ok().flatten());
            let bundled = candidates.into_iter().skip(1).find(|p| p.is_file());
            let partial = roots
                .first()
                .map_or(0, |root| partial_bytes(root, asset.name))
                .min(asset.bytes);
            rows.push(Row {
                id: asset.id,
                health,
                bundled,
                managed,
                partial,
            });
        }
        Ok(Snapshot {
            orientation_override: std::env::var_os("PHOTOSORT_ROTATION_MODEL")
                .map(PathBuf::from)
                .map(|p| {
                    let valid = Fingerprint::read(&p).is_ok_and(|fp| fp.bytes > 0);
                    (p, valid)
                }),
            rows,
            runtime: runtime_file(),
            cpu: roots
                .first()
                .and_then(|root| runtime::installed(root, runtime::Package::Cpu)),
            cuda: roots
                .first()
                .and_then(|root| runtime::installed(root, runtime::Package::Cuda)),
            cuda_outdated: roots
                .first()
                .is_some_and(|root| runtime::outdated(root, runtime::Package::Cuda)),
            hash_reads: self.hash_reads,
        })
    }
}
#[derive(Debug, Default)]
pub struct ClearReport {
    pub removed: Vec<PathBuf>,
    pub bytes: u64,
    pub errors: Vec<String>,
    pub cancelled: bool,
}
/// An opaque review of one catalog-owned file. It cannot name arbitrary files.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ManagedCopy {
    id: Id,
    path: PathBuf,
    fingerprint: Fingerprint,
    directory: PathBuf,
}
impl ManagedCopy {
    pub fn id(&self) -> Id {
        self.id
    }
    pub fn path(&self) -> &Path {
        &self.path
    }
    pub fn bytes(&self) -> u64 {
        self.fingerprint.bytes
    }
}
fn managed_directory(root: &Path) -> Result<Option<PathBuf>> {
    let directory = root.join("models");
    for path in [root, directory.as_path()] {
        match path.symlink_metadata() {
            Ok(meta) => ensure!(
                meta.is_dir() && !meta.file_type().is_symlink(),
                "Managed model directory is not a regular directory: {}",
                crate::core::text::shown(path)
            ),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(e) => return Err(e.into()),
        }
    }
    Ok(Some(directory.canonicalize()?))
}
pub fn review_managed(root: &Path, id: Id) -> Result<Option<ManagedCopy>> {
    let Some(directory) = managed_directory(root)? else {
        return Ok(None);
    };
    let path = root.join("models").join(id.asset().name);
    match path.symlink_metadata() {
        Ok(_) => Ok(Some(ManagedCopy {
            id,
            fingerprint: Fingerprint::read(&path)?,
            path,
            directory,
        })),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e.into()),
    }
}
/// Shared CLI/UI removal boundary. Recheck the exact review before unlinking;
/// bundled resources, overrides, unknown names and links are never candidates.
pub fn remove_reviewed(
    root: &Path,
    reviewed: &[ManagedCopy],
    cancelled: &impl Fn() -> bool,
) -> Result<ClearReport> {
    let mut report = ClearReport::default();
    for copy in reviewed {
        if cancelled() {
            report.cancelled = true;
            break;
        }
        let result = (|| -> Result<()> {
            ensure!(
                copy.path == root.join("models").join(copy.id.asset().name),
                "Model review belongs to another directory"
            );
            ensure!(
                managed_directory(root)?.as_ref() == Some(&copy.directory),
                "Managed model directory changed; refresh and review again"
            );
            ensure!(
                Fingerprint::read(&copy.path)? == copy.fingerprint,
                "Model changed since review; refresh and review again"
            );
            std::fs::remove_file(&copy.path)?;
            Ok(())
        })();
        match result {
            Ok(()) => {
                report.bytes += copy.bytes();
                report.removed.push(copy.path.clone());
            }
            Err(error) => report.errors.push(format!(
                "{}: {error:#}",
                crate::core::text::shown(&copy.path)
            )),
        }
    }
    Ok(report)
}
/// Clear only known managed copies, with an all-files preflight before removal.
pub fn clear_managed(root: &Path, cancelled: &impl Fn() -> bool) -> Result<ClearReport> {
    ensure!(!cancelled(), "Cancelled");
    if managed_directory(root)?.is_none() {
        return Ok(ClearReport::default());
    }
    let mut reviewed = Vec::new();
    for asset in ALL {
        ensure!(!cancelled(), "Cancelled");
        if let Some(copy) = review_managed(root, asset.id)? {
            reviewed.push(copy);
        }
    }
    let mut report = remove_reviewed(root, &reviewed, cancelled)?;
    // What interrupted downloads kept goes too: known names, plain files only.
    for asset in ALL {
        let bytes = partial_bytes(root, asset.name);
        if report.cancelled || bytes == 0 {
            continue;
        }
        let path = partial_path(root, asset.name);
        match std::fs::remove_file(&path) {
            Ok(()) => {
                report.bytes += bytes;
                report.removed.push(path);
            }
            Err(error) => report
                .errors
                .push(format!("{}: {error:#}", crate::core::text::shown(&path))),
        }
    }
    Ok(report)
}

/// Where an interrupted download of `name` keeps what it received, beside the
/// model it will become. Never loaded as a model: only `Install::finish`
/// renames it, after the whole file passed its size and SHA-256 check.
pub fn partial_path(root: &Path, name: &str) -> PathBuf {
    root.join("models").join(format!("{name}.part"))
}
/// How much of `name` an interrupted download left behind.
fn partial_bytes(root: &Path, name: &str) -> u64 {
    partial_path(root, name)
        .symlink_metadata()
        .ok()
        .filter(|meta| meta.is_file())
        .map_or(0, |meta| meta.len())
}

/// Streaming installation owns only a private temporary file until exact size
/// and content are verified. Existing installed files survive every failure.
struct Install {
    file: tempfile::NamedTempFile,
    destination: PathBuf,
    prior: Option<Fingerprint>,
    hash: Sha256,
    received: u64,
}
impl Install {
    /// The models folder and what is installed under `name` now.
    fn prepare(root: &Path, name: &str) -> Result<(PathBuf, PathBuf, Option<Fingerprint>)> {
        let directory = root.join("models");
        std::fs::create_dir_all(&directory)?;
        ensure!(
            !root.symlink_metadata()?.file_type().is_symlink()
                && !directory.symlink_metadata()?.file_type().is_symlink(),
            "Model directory must not be a symbolic link"
        );
        let destination = directory.join(name);
        let prior = if destination.symlink_metadata().is_ok() {
            Some(Fingerprint::read(&destination)?)
        } else {
            None
        };
        Ok((directory, destination, prior))
    }
    fn new(root: &Path, name: &str) -> Result<Self> {
        let (directory, destination, prior) = Self::prepare(root, name)?;
        Ok(Self {
            file: tempfile::NamedTempFile::new_in(directory)?,
            destination,
            prior,
            hash: Sha256::new(),
            received: 0,
        })
    }
    /// A download that continues what an interrupted one kept in
    /// `partial_path`, or starts that file. The bytes already there are read
    /// back into the hash, so the finished file is verified whole whatever
    /// they are; a file that cannot be continued is replaced. Unless `keep`
    /// is called, the file is removed with this value, as in `new`.
    fn resume(root: &Path, name: &str, bytes: u64, cancelled: &impl Fn() -> bool) -> Result<Self> {
        let (_, destination, prior) = Self::prepare(root, name)?;
        let path = partial_path(root, name);
        let mut hash = Sha256::new();
        let mut received = 0;
        let kept = path
            .symlink_metadata()
            .ok()
            .filter(|meta| meta.is_file() && (1..=bytes).contains(&meta.len()));
        let file = if kept.is_some() {
            let mut file = std::fs::OpenOptions::new()
                .read(true)
                .write(true)
                .open(&path)?;
            let mut buffer = vec![0; 1 << 20];
            loop {
                ensure!(!cancelled(), "Cancelled");
                let n = file.read(&mut buffer)?;
                if n == 0 {
                    break;
                }
                hash.update(&buffer[..n]);
                received += n as u64;
            }
            file
        } else {
            // A link, a folder or a file of the wrong size is not a partial
            // download: only the name is removed, never what a link points to.
            match std::fs::remove_file(&path) {
                Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(e.into()),
                _ => {}
            }
            let mut options = std::fs::OpenOptions::new();
            options.read(true).write(true).create_new(true);
            // As private as the temporary file of an import.
            #[cfg(unix)]
            std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
            options.open(&path)?
        };
        Ok(Self {
            file: tempfile::NamedTempFile::from_parts(
                file,
                tempfile::TempPath::try_from_path(path)?,
            ),
            destination,
            prior,
            hash,
            received,
        })
    }
    /// Forgets what was received: the server sent the file from its start.
    fn restart(&mut self) -> Result<()> {
        use std::io::Seek;
        self.file.as_file().set_len(0)?;
        self.file.as_file_mut().rewind()?;
        self.hash = Sha256::new();
        self.received = 0;
        Ok(())
    }
    /// Leaves what was received in `partial_path` for the next `resume`.
    fn keep(self) {
        if self.received > 0 && self.file.as_file().sync_all().is_ok() {
            let _ = self.file.keep();
        }
    }
    fn write(&mut self, chunk: &[u8], expected: u64, cancelled: &impl Fn() -> bool) -> Result<()> {
        ensure!(!cancelled(), "Cancelled");
        ensure!(
            self.received + chunk.len() as u64 <= expected,
            "Download is larger than the expected model"
        );
        self.file.write_all(chunk)?;
        self.hash.update(chunk);
        self.received += chunk.len() as u64;
        Ok(())
    }
    fn finish(
        mut self,
        bytes: u64,
        checksum: &str,
        cancelled: &impl Fn() -> bool,
    ) -> Result<Installed> {
        ensure!(!cancelled(), "Cancelled");
        ensure!(
            self.received == bytes,
            "Model is incomplete: {} of {bytes} bytes",
            self.received
        );
        ensure!(
            hex(&self.hash.finalize()) == checksum,
            "Model SHA-256 verification failed"
        );
        self.file.flush()?;
        self.file.as_file().sync_all()?;
        let now = if self.destination.symlink_metadata().is_ok() {
            Some(Fingerprint::read(&self.destination)?)
        } else {
            None
        };
        ensure!(
            now == self.prior,
            "Installed model changed during transfer; refresh and retry"
        );
        ensure!(!cancelled(), "Cancelled");
        let verified = Fingerprint::read(self.file.path())?;
        if self.prior.is_none() {
            self.file.persist_noclobber(&self.destination)?;
        } else {
            self.file.persist(&self.destination)?;
        }
        ensure!(
            Fingerprint::read(&self.destination)? == verified,
            "Installed model changed before verification completed"
        );
        Ok(Installed {
            path: self.destination,
            fingerprint: verified,
        })
    }
}
pub fn import(
    asset: &Asset,
    source: &Path,
    root: &Path,
    cancelled: &impl Fn() -> bool,
    progress: &impl Fn(u64),
) -> Result<Installed> {
    let before = Fingerprint::read(source)?;
    ensure!(
        before.bytes == asset.bytes,
        "Choose this build’s {} ({} bytes)",
        asset.name,
        asset.bytes
    );
    let mut input = File::open(source).context("Open prepared ONNX model")?;
    let mut install = Install::new(root, asset.name)?;
    let mut buffer = [0; 64 * 1024];
    loop {
        ensure!(!cancelled(), "Cancelled");
        let n = input.read(&mut buffer)?;
        if n == 0 {
            break;
        }
        install.write(&buffer[..n], asset.bytes, cancelled)?;
        progress(install.received);
    }
    ensure!(
        Fingerprint::read(source)? == before,
        "Source model changed during import"
    );
    install.finish(asset.bytes, asset.checksum(), cancelled)
}

fn hex(bytes: &[u8]) -> String {
    use std::fmt::Write;
    let mut result = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        write!(&mut result, "{byte:02x}").unwrap();
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::worker_patience;
    const ABC: &str = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";
    fn count(root: &Path) -> usize {
        std::fs::read_dir(root.join("models")).unwrap().count()
    }
    #[test]
    fn streamed_install_rejects_truncation_corruption_oversize_and_cancel_without_replacing_model()
    {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir(dir.path().join("models")).unwrap();
        let path = dir.path().join("models/a.onnx");
        std::fs::write(&path, b"old").unwrap();
        for bytes in [b"ab".as_slice(), b"xyz", b"abcd"] {
            let mut install = Install::new(dir.path(), "a.onnx").unwrap();
            let result = install
                .write(bytes, 3, &|| false)
                .and_then(|_| install.finish(3, ABC, &|| false));
            assert!(result.is_err());
            assert_eq!(std::fs::read(&path).unwrap(), b"old");
            assert_eq!(count(dir.path()), 1);
        }
        let mut install = Install::new(dir.path(), "a.onnx").unwrap();
        install.write(b"abc", 3, &|| false).unwrap();
        assert!(install.finish(3, ABC, &|| true).is_err());
        assert_eq!(count(dir.path()), 1);
        let mut install = Install::new(dir.path(), "a.onnx").unwrap();
        install.write(b"a", 3, &|| false).unwrap();
        install.write(b"bc", 3, &|| false).unwrap();
        let installed = install.finish(3, ABC, &|| false).unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), b"abc");
        assert_eq!(installed.fingerprint, Fingerprint::read(&path).unwrap());
        assert_eq!(count(dir.path()), 1);
    }
    #[test]
    fn install_rechecks_destination_and_refuses_symbolic_links() {
        let dir = tempfile::tempdir().unwrap();
        let mut install = Install::new(dir.path(), "a.onnx").unwrap();
        install.write(b"abc", 3, &|| false).unwrap();
        let path = dir.path().join("models/a.onnx");
        std::fs::write(&path, b"new").unwrap();
        assert!(install.finish(3, ABC, &|| false).is_err());
        assert_eq!(std::fs::read(&path).unwrap(), b"new");
        #[cfg(unix)]
        {
            let link = dir.path().join("models/link.onnx");
            std::os::unix::fs::symlink(&path, &link).unwrap();
            assert!(Install::new(dir.path(), "link.onnx").is_err());
        }
    }
    #[test]
    fn verification_cache_reuses_identity_but_rechecks_replacements_and_expected_hash() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("model.onnx");
        std::fs::write(&path, b"abc").unwrap();
        let mut inspector = Inspector::default();
        assert!(inspector.verify_expected(&path, 3, ABC, &|| false).unwrap());
        assert!(inspector.verify_expected(&path, 3, ABC, &|| false).unwrap());
        assert_eq!(inspector.hash_reads, 1);
        assert!(
            !inspector
                .verify_expected(&path, 3, "bad", &|| false)
                .unwrap()
        );
        assert_eq!(inspector.hash_reads, 2);
        let replacement = dir.path().join("replacement");
        std::fs::write(&replacement, b"xyz").unwrap();
        std::fs::rename(&replacement, &path).unwrap();
        assert!(!inspector.verify_expected(&path, 3, ABC, &|| false).unwrap());
        assert_eq!(inspector.hash_reads, 3);
        let checks = std::cell::Cell::new(0);
        std::fs::write(&path, vec![4; 512 * 1024]).unwrap();
        assert!(
            inspector
                .verify_expected(&path, 512 * 1024, ABC, &|| {
                    checks.set(checks.get() + 1);
                    checks.get() > 2
                })
                .is_err()
        );
        assert_eq!(
            inspector.hash_reads, 3,
            "Canceled hashes must not enter the cache"
        );
    }
    #[test]
    fn catalog_has_pinned_hashes_unique_filenames_and_one_dependency_map_for_every_workflow() {
        let mut names = std::collections::HashSet::new();
        for a in ALL {
            assert!(names.insert(a.name));
            assert_eq!(a.checksum().len(), 64);
            assert!(!a.name.contains('/'));
            assert!(a.url.starts_with("https://"));
        }
        // The converted exports have no upstream file; they are this
        // repository's release assets, all on one release under their own names.
        for id in [
            Id::Aesthetic,
            Id::Detector,
            Id::Landmarks,
            Id::Blendshapes,
            Id::Identity,
        ] {
            let asset = id.asset();
            assert_eq!(
                asset.url,
                format!(
                    "https://github.com/duartebarbosadev/PhotoSort/releases/download/models-4/{}",
                    asset.name
                )
            );
        }
        assert!(
            Id::Aesthetic
                .asset()
                .download_note
                .unwrap()
                .contains("AGPL-3.0")
        );
        use super::super::jobs::AnalysisProfile::*;
        assert!(required(Technical).is_empty());
        assert_eq!(required(Visual), required(Mixed));
        assert_eq!(required(Duplicates), required(Subjects));
        assert!(required(Quality).contains(&Id::Aesthetic));
        assert!(required(Quality).contains(&Id::Identity));
        assert!(required(Quality).contains(&Id::People));
        assert!(!required(Faces).contains(&Id::Scene));
        assert!(preflight(&[]).is_empty());
    }
    #[test]
    fn lazy_worker_does_no_initial_scan_and_reports_missing_models_without_inference() {
        use std::{
            sync::Arc,
            time::{Duration, Instant},
        };
        let dir = tempfile::tempdir().unwrap();
        // The 2.x app kept its own models in a folder of the same name.
        let foreign = ["orientation_model_v2.onnx", "face_landmarker.task"];
        std::fs::create_dir(dir.path().join("models")).unwrap();
        for name in foreign {
            std::fs::write(dir.path().join("models").join(name), b"2.x model").unwrap();
        }
        let mut worker = Worker::new(vec![dir.path().into()], Arc::new(|| {}));
        assert!(!worker.state().running);
        assert!(worker.state().snapshot.is_none());
        worker.start(Work::Inspect).unwrap();
        let until = Instant::now() + worker_patience();
        while worker.state().running {
            assert!(Instant::now() < until);
            std::thread::sleep(Duration::from_millis(1));
        }
        let state = worker.state();
        assert!(state.error.is_none());
        let snapshot = state.snapshot.unwrap();
        assert_eq!(snapshot.rows.len(), ALL.len());
        assert!(
            snapshot
                .rows
                .iter()
                .all(|r| matches!(r.health, Health::Missing))
        );
        assert_eq!(snapshot.hash_reads, 0);
        // Files of other names are not this app's: never read, listed as
        // damaged, or removed, here or when its own models are cleared.
        assert!(
            clear_managed(dir.path(), &|| false)
                .unwrap()
                .removed
                .is_empty()
        );
        for name in foreign {
            let path = dir.path().join("models").join(name);
            assert_eq!(std::fs::read(path).unwrap(), b"2.x model");
        }
        worker.shutdown();
        assert!(worker.start(Work::Inspect).is_err());
    }
    #[test]
    fn worker_shutdown_cancels_a_pending_large_import_and_removes_partial_files() {
        use std::{
            sync::Arc,
            time::{Duration, Instant},
        };
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("managed");
        std::fs::create_dir_all(root.join("models")).unwrap();
        let source = dir.path().join("source.onnx");
        File::create(&source)
            .unwrap()
            .set_len(Id::Aesthetic.asset().bytes)
            .unwrap();
        let destination = root.join("models").join(Id::Aesthetic.asset().name);
        std::fs::write(&destination, b"prior model").unwrap();
        let mut worker = Worker::new(vec![root.clone()], Arc::new(|| {}));
        worker.start(Work::Import(Id::Aesthetic, source)).unwrap();
        assert!(
            worker.start(Work::Inspect).is_err(),
            "Bound the queue to one accepted operation"
        );
        let start = Instant::now();
        worker.shutdown();
        assert!(start.elapsed() < Duration::from_secs(2));
        assert_eq!(std::fs::read(destination).unwrap(), b"prior model");
        assert_eq!(count(&root), 1);
    }
    #[test]
    fn a_queue_shows_each_finished_step_at_once_and_a_resumed_download_starts_where_it_stopped() {
        use std::{sync::Arc, time::Instant};
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("managed");
        std::fs::create_dir_all(root.join("models")).unwrap();
        // A quick first step, then one that takes a while: importing a file
        // of the aesthetic model's size.
        let quick = root.join("models").join(Id::Detector.asset().name);
        std::fs::write(&quick, b"disposable").unwrap();
        let copy = review_managed(&root, Id::Detector).unwrap().unwrap();
        let source = dir.path().join("source.onnx");
        File::create(&source)
            .unwrap()
            .set_len(Id::Aesthetic.asset().bytes)
            .unwrap();
        let mut worker = Worker::new(vec![root.clone()], Arc::new(|| {}));
        worker
            .start(Work::All(vec![
                Work::Remove(copy),
                Work::Import(Id::Aesthetic, source),
            ]))
            .unwrap();
        let until = Instant::now() + worker_patience();
        loop {
            let state = worker.state();
            let shown = state.snapshot.is_some_and(|snapshot| {
                snapshot
                    .rows
                    .iter()
                    .any(|row| row.id == Id::Detector && matches!(row.health, Health::Missing))
            });
            if shown {
                break;
            }
            assert!(
                state.running && Instant::now() < until,
                "The first step must show before the queue ends"
            );
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
        worker.shutdown();
        // What an interrupted download kept is where the next one's
        // progress starts; other work starts at nothing.
        std::fs::write(partial_path(&root, Id::Scene.asset().name), b"kept").unwrap();
        assert_eq!(Work::Download(Id::Scene).kept(Some(&root)), 4);
        assert_eq!(Work::Download(Id::People).kept(Some(&root)), 0);
        assert_eq!(Work::Restore(Id::Scene).kept(Some(&root)), 0);
        // What a queue that stopped says of what it finished, for one and
        // for several.
        assert_eq!(
            worker::finished_text(1, 3),
            "1 of 3 finished and stays installed"
        );
        assert_eq!(
            worker::finished_text(2, 3),
            "2 of 3 finished and stay installed"
        );
    }
}

#[cfg(test)]
mod runtime_presence_tests {
    use super::*;
    #[test]
    fn runtime_presence_requires_a_nonempty_regular_file_but_does_not_claim_loadability() {
        let root = tempfile::tempdir().unwrap();
        let path = root.path().join("runtime");
        assert!(!usable_runtime_file(&path));
        std::fs::write(&path, []).unwrap();
        assert!(!usable_runtime_file(&path));
        std::fs::write(&path, b"not a dynamic library").unwrap();
        assert!(usable_runtime_file(&path));
        #[cfg(unix)]
        {
            let link = root.path().join("linked");
            std::os::unix::fs::symlink(&path, &link).unwrap();
            assert!(!usable_runtime_file(&link));
        }
    }
}
