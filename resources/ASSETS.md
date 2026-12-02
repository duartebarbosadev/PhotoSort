# Asset provenance

This file records where every bundled model, runtime and data file comes from, how it was
prepared, and the terms it is distributed under. `SHA256SUMS` pins the exact content of
each file, and the app verifies against it.

Large ONNX weights and native runtime libraries are not stored in Git (see `.gitignore`).
A fresh clone gets them in one of four ways:

- **In the app.** Menu → AI models downloads all nine models: DINOv2, SFace, YOLOX and
  orientation from their pinned upstream files, and the aesthetic, MediaPipe and person matching
  exports from this repository's `models-4` prerelease. Downloads stream into private temporary
  files and are installed only after their exact size and SHA-256 match. Nothing is downloaded
  automatically.
- **Import.** The same panel imports a prepared ONNX file and verifies it against
  `SHA256SUMS` (for example, from another copy of a full app bundle).
- **Download the converted exports.** The aesthetic, MediaPipe and person matching files that
  release builds ship are assets of the
  [`models-4` prerelease](https://github.com/duartebarbosadev/PhotoSort/releases/tag/models-4);
  check them with `shasum -a 256 -c --ignore-missing SHA256SUMS` from `resources/`.
- **Recreate.** The aesthetic and MediaPipe exports can be rebuilt with the recipes below, and
  the person matching file with the one in [Person matching model](#person-matching-model).

ONNX Runtime is a separate download; see [ONNX Runtime](#onnx-runtime).

| File | Source / conversion | Terms |
| --- | --- | --- |
| `models/orientation.onnx` | Unmodified upstream `v2` release asset `orientation_model_v2_0.9882.onnx`; RGB 416 resize, center crop 384 | MIT; `licenses/ORIENTATION-MIT.txt` |
| `models/dinov2-small.onnx`, `models/dinov2-preprocessor.json` | `onnx-community/dinov2-small`, revision `8b1f705a3a7f6f062f6bdd21986c1583d3ef105d`, `onnx/model.onnx` | Apache-2.0 |
| `models/aesthetic.onnx` | `cafeai/cafe_aesthetic` (BEiT), revision `48a343764f786abc1ca8aaddfcd60a688a70da9b`; exported with `scripts/export_aesthetic.py` (opset 17), then folded with `examples/fold_model.rs` | AGPL-3.0; `licenses/CAFE-AESTHETIC-AGPL-3.0.txt`, model card in `licenses/cafe-aesthetic-model-card.md` |
| `models/face_detector.onnx`, `models/face_landmarks_detector.onnx` | MediaPipe face detector and Face Mesh V2 from `face_landmarker.task` (see below); `scripts/normalize_faces.py` folds float16 constants, then tflite2onnx 0.4.1 exports opset 11 | Apache-2.0 (MediaPipe) |
| `models/face_blendshapes.onnx` | MediaPipe `face_blendshapes.tflite` from the same `face_landmarker.task` (52 expression scores from 146 Face Mesh points); `scripts/convert_blendshapes.py` with TensorFlow 2.16.2 and tf2onnx 1.16.1, opset 17, explicit convolution pads; verified against TFLite within 3e-6 | Apache-2.0 (MediaPipe) |
| `models/face_recognition_sface.onnx` | OpenCV Zoo `face_recognition_sface_2021dec.onnx`, unmodified (see below) | Apache-2.0; `licenses/APACHE-2.0.txt` |
| `models/person_detector.onnx` | YOLOX-nano `yolox_nano.onnx` from the YOLOX 0.1.1rc0 release, unmodified (see below) | Apache-2.0; `licenses/APACHE-2.0.txt` |
| `models/person_reid.onnx` | OpenCV Zoo YoutuReID `person_reid_youtu_2021nov.onnx` stored in half precision with `scripts/convert_person_reid.py` (see below) | Apache-2.0; `licenses/APACHE-2.0.txt` |
| `runtime/libonnxruntime.dylib` | ONNX Runtime 1.29.0 shared library, unmodified from the official macOS arm64 release archive (see below) | MIT; `licenses/ONNXRUNTIME-MIT.txt` |
| `runtime/onnxruntime.dll`, `runtime/onnxruntime_providers_shared.dll` | ONNX Runtime 1.29.0, unmodified from the official Windows x64 release archive (see below) | MIT; `licenses/ONNXRUNTIME-MIT.txt` |
| `locations.tsv` | 155,210 latitude/longitude/country/region/city records converted from reverse_geocode 1.6.6's GeoNames dataset | GeoNames CC BY 4.0, `licenses/GEONAMES-CC-BY-4.0.txt`; reverse_geocode package LGPL |
| `fonts/Inter-*.ttf` | Inter 4.001 (Regular, Medium, SemiBold) | SIL OFL 1.1; `licenses/INTER-OFL-1.1.txt` |
| `icons/app_icon.png` | PhotoSort's app icon, 1024×1024 RGBA; unchanged from the Python app's `assets/app_icon.png` (tag `python-final`). The app sets it as the window and Dock icon, and the macOS packager derives `AppIcon.icns` from it with `sips` and `iconutil` | Project artwork, Apache-2.0 with the source |
| `intro/intro.mp4` | The first-run intro film: H.264, 1920×1080, 30 fps, 54.0 s, AAC stereo sound; drawn by `scripts/intro/film.html` with `scripts/intro/kit.js`, with sound synthesized by `scripts/intro/sound.py`, and rendered with `scripts/render_intro.py` | Project artwork, Apache-2.0 with the source |
| `intro/organize.mp4` | The film for the Organize step, in the style of the intro film: H.264, 1920×1080, 30 fps, 41.5 s, AAC stereo sound; drawn by `scripts/intro/organize.html` with `scripts/intro/kit.js`, with sound synthesized by `scripts/intro/sound.py`, and rendered with `scripts/render_intro.py --film organize`. Played the first time its step is opened with a folder in it | Project artwork, Apache-2.0 with the source |
| `intro/easy-delete.mp4` | The film for the Easy Delete step, made the same way: 34.9 s; drawn by `scripts/intro/easy-delete.html`, rendered with `scripts/render_intro.py --film easy-delete`. Played the first time its step is opened with a folder in it | Project artwork, Apache-2.0 with the source |
| `intro/fix-rotation.mp4` | The film for the Fix Rotation step, made the same way: 34.2 s; drawn by `scripts/intro/fix-rotation.html`, rendered with `scripts/render_intro.py --film fix-rotation`. Played the first time its step is opened with a folder in it | Project artwork, Apache-2.0 with the source |
| `intro/pick-best.mp4` | The film for the Pick Best step, made the same way: 33.4 s; drawn by `scripts/intro/pick-best.html`, rendered with `scripts/render_intro.py --film pick-best`. Played the first time its step is opened with a folder in it | Project artwork, Apache-2.0 with the source |
| `intro/cull.mp4` | The film for the Cull step, made the same way: 38.9 s; drawn by `scripts/intro/cull.html`, rendered with `scripts/render_intro.py --film cull`. Played the first time its step is opened with a folder in it | Project artwork, Apache-2.0 with the source |
| `intro/review.mp4` | The film for the Review step, made the same way: 29.2 s; drawn by `scripts/intro/review.html`, rendered with `scripts/render_intro.py --film review`. Played the first time its step is opened with a folder in it | Project artwork, Apache-2.0 with the source |

Links: [DINOv2 export](https://huggingface.co/onnx-community/dinov2-small/tree/8b1f705a3a7f6f062f6bdd21986c1583d3ef105d),
[BEiT aesthetic model](https://huggingface.co/cafeai/cafe_aesthetic/tree/48a343764f786abc1ca8aaddfcd60a688a70da9b),
[MediaPipe](https://github.com/google-ai-edge/mediapipe),
[Face Mesh model card](https://storage.googleapis.com/mediapipe-assets/Model%20Card%20MediaPipe%20Face%20Mesh%20V2.pdf),
[ONNX Runtime](https://github.com/microsoft/onnxruntime),
[GeoNames](https://www.geonames.org/),
[reverse_geocode](https://github.com/richardpenman/reverse_geocode),
[Inter](https://github.com/rsms/inter).

The application source license does not replace these assets' terms.

## Licensing notes for distributors

`scripts/package_macos.py` and `scripts/package_windows.py` copy all of `resources/` into
the app, so a full build ships the aesthetic model. AGPL-3.0 then applies to that model
file: ship its licence and model card (both in `licenses/`) and offer the corresponding
source of the shipped file, which is the pinned upstream revision plus
`scripts/export_aesthetic.py`, `examples/fold_model.rs` and
`scripts/transpose_gemm_weights.py`. A release that cannot meet those terms should leave the model
out; Pick Best then ranks without aesthetic scores. The same terms cover the copy that the
app downloads from the `models-4` prerelease, whose notes name the licence; the model panel
states it beside the download.

PhotoSort links Exiv2, which is GPL-2.0-or-later (see
[Native metadata library](#native-metadata-library)). Distributors should review the
obligations of every bundled native library, not only the application's Apache-2.0 source
license.

## Recreating model exports

Use a separate export environment with torch, transformers, onnx, numpy, flatbuffers,
tflite 2.18.0 and tflite2onnx 0.4.1. These are build tools, not application dependencies.

The MediaPipe models come from Google's Face Landmarker float16 bundle:

- Source: https://storage.googleapis.com/mediapipe-models/face_landmarker/face_landmarker/float16/latest/face_landmarker.task
- SHA-256: `64184e229b263107bc2b804c6625db1341ff2bb731874b0bcc2fe6544e0bc9ff` (3,758,596 bytes)

```sh
python scripts/export_aesthetic.py /path/to/pinned/beit/snapshot aesthetic-export.onnx
cargo run --release --example fold_model -- aesthetic-export.onnx aesthetic-folded.onnx
python scripts/transpose_gemm_weights.py aesthetic-folded.onnx resources/models/aesthetic.onnx
python scripts/normalize_faces.py /path/to/face_landmarker.task resources/models
python scripts/explicit_pads.py resources/models/face_landmarks_detector.onnx landmarks.onnx
mv landmarks.onnx resources/models/face_landmarks_detector.onnx
python scripts/convert_blendshapes.py /path/to/face_landmarker.task resources/models/face_blendshapes.onnx
```

`transpose_gemm_weights.py` stores the folded model's Gemm weights pre-transposed
(`transB=1`), so ONNX Runtime's Core ML converter does not inline a transposed copy of each
one; the Core ML model then compiles in seconds instead of minutes. Like `fold_model`, it
only writes its output after ONNX Runtime returns bit-identical results (needs `onnx`,
`onnxruntime`).

`explicit_pads.py` gives pooling and convolution layers without padding explicit zero
pads, which Core ML requires, and only writes its output after ONNX Runtime returns
bit-identical results (needs `onnx`, `onnxruntime`). `convert_blendshapes.py` needs a
throwaway Python 3.12 environment with TensorFlow 2.16.2 and tf2onnx 1.16.1; it checks the
ONNX file against TFLite before writing it. tf2onnx names and orders generated nodes
differently on each run, so a rebuilt blendshape file behaves the same but has a different
checksum, which must then be re-pinned in `SHA256SUMS`.

Folding pre-computes the aesthetic export's constant subgraphs, so the first load peaks
under 1 GiB instead of about 3.5 GiB. `fold_model` refuses to finish unless the folded
graph gives bit-identical outputs. The pinned checksum was produced with ONNX
Runtime 1.29.0 (export `6e6aa39e…`, 378,039,625 bytes → folded `862b59e3…`,
534,515,358 bytes → transposed `0574cd73…`, 534,515,718 bytes, with onnx 1.23.2 and
onnxruntime 1.23.2 for the check); another runtime version may serialize different bytes,
which then needs a new checksum. Import only the final file.

The face conversion converts constant half-precision buffers to exact float32 values and
removes their redundant DEQUANTIZE operators. It does not train or quantize the models.
The resulting ONNX graphs are NCHW. Detector inputs use [-1, 1]; Face Mesh inputs use
[0, 1].

## ONNX Runtime

Inference uses ONNX Runtime 1.29.0, loaded at run time. Official builds are published at
https://github.com/microsoft/onnxruntime/releases/tag/v1.29.0. The download pins are in
[src/core/model_assets/runtime.rs](../src/core/model_assets/runtime.rs), and the search order
is `runtime_path` in [src/core/models.rs](../src/core/models.rs).

The pinned macOS library is `lib/libonnxruntime.dylib` from the official
`onnxruntime-osx-arm64-1.29.0.tgz` (41,578,864 bytes, SHA-256
`d0706fc34f315d8c88639d0a8c81f2e09e815f282cabed3493c06a054352cf92`, matching the digest
GitHub publishes for the asset). The release workflow downloads that archive and checks
both hashes; locally, extract the same file into `resources/runtime/`.

On Windows, the release ships `lib/onnxruntime.dll` and `lib/onnxruntime_providers_shared.dll`
from the official `onnxruntime-win-x64-1.29.0.zip` (SHA-256
`c9b4b7086b529ad814f428c1bad028e20a25d7dc0699836775faace4ab5b78b2`). The release workflow
checks the archive; `SHA256SUMS` pins only the macOS library. Locally, extract the two DLLs
into `resources/runtime/`, or install them from Menu → AI models.

## Native metadata library

PhotoSort links Exiv2 0.28+ for embedded metadata: the macOS packager copies Homebrew's
library into the app, and the Windows build links vcpkg's static library. No Exiv2
command-line tool runs. Exiv2 is GPL-2.0-or-later; its COPYING and notice are kept as
`licenses/EXIV2-GPL-2.0.txt` and `licenses/EXIV2-NOTICE.txt`. Source and upstream terms:
https://exiv2.org/download.html. Both packagers collect the licence files of LibRaw and the
other native libraries they bundle into `DependencyNotices/`.

## Person recognition model

`models/face_recognition_sface.onnx` is OpenCV Zoo's unmodified full-precision
`face_recognition_sface_2021dec.onnx` (MobileFaceNet/SFace), revision
`47534e27c9851bb1128ccc0102f1145e27f23f98`, 38,696,353 bytes,
SHA-256 `0ba9fbfa01b5270c96627c4ef784da859931e02f04419c829e83484087c34e79`.
[Upstream model and Apache-2.0 license](https://github.com/opencv/opencv_zoo/tree/47534e27c9851bb1128ccc0102f1145e27f23f98/models/face_recognition_sface).
Five-point alignment is implemented in Rust; the model consumes RGB 0..255 at 112×112.
The pinned file can be restored from
https://media.githubusercontent.com/media/opencv/opencv_zoo/47534e27c9851bb1128ccc0102f1145e27f23f98/models/face_recognition_sface/face_recognition_sface_2021dec.onnx.

## Person detection model

`models/person_detector.onnx` is Megvii's unmodified `yolox_nano.onnx` (YOLOX-nano, trained
on COCO) from the [YOLOX 0.1.1rc0 release](https://github.com/Megvii-BaseDetection/YOLOX/releases/tag/0.1.1rc0),
3,659,407 bytes, SHA-256 `c789161ed43c8269fcd4e67c67eeeb4e80c622da2eb296a20bc6007bd18a0b7d`.
[Upstream project and Apache-2.0 license](https://github.com/Megvii-BaseDetection/YOLOX).
Only its person class is read (`src/core/persons.rs`): the photo is letterboxed to 416×416 BGR
0..255 on grey 114, and the 3,549 grid cells of strides 8, 16 and 32 are decoded in Rust. It finds
people Pick Best's people filter counts, seen from any side, where the face detector finds faces only.
The pinned file can be restored from
https://github.com/Megvii-BaseDetection/YOLOX/releases/download/0.1.1rc0/yolox_nano.onnx.

## Person matching model

`models/person_reid.onnx` is OpenCV Zoo's YoutuReID person re-identification model (provided by
Tencent Youtu Lab) at revision `953d93cef45b6532d5fcdced815e6b5dae898d93`,
`person_reid_youtu_2021nov.onnx`, 106,878,407 bytes, SHA-256
`0579683334d4b9440221606dcb461656dd0dc64143b18f48faedaced9b4f580d`.
[Upstream model and Apache-2.0 license](https://github.com/opencv/opencv_zoo/tree/953d93cef45b6532d5fcdced815e6b5dae898d93/models/person_reid_youtureid):
the folder's README licenses all its files under Apache 2.0. It does not name the data the model
was trained on; person re-identification models are commonly trained on research datasets with
their own terms, so distributors should review that question for their use.

`scripts/convert_person_reid.py` stores its weights and arithmetic in float16 with
onnxconverter-common 1.16.0 (onnx 1.23.2, onnxruntime 1.32.0, numpy 2.5.5), keeping float32
input and output, and writes the file only after ONNX Runtime gives the same 768-value
descriptors as the original (cosine at least 0.9999). The result is 53,466,391 bytes; two runs
give the same SHA-256. It is published as `person_reid.onnx` on the `models-4` prerelease.

The app crops each person the person detector counts, resizes the crop to 128x256 RGB with
ImageNet normalization, and compares descriptors by cosine (`src/core/subjects/people.rs`).
Pick Best needs it, like the person detector.

The pinned source can be restored from
https://media.githubusercontent.com/media/opencv/opencv_zoo/953d93cef45b6532d5fcdced815e6b5dae898d93/models/person_reid_youtureid/person_reid_youtu_2021nov.onnx
and converted with:

```sh
python scripts/convert_person_reid.py person_reid_youtu_2021nov.onnx resources/models/person_reid.onnx
```

## Orientation model

Fix Rotation downloads the unmodified
[v2 ONNX release](https://github.com/duartebarbosadev/deep-image-orientation-detection/releases/tag/v2)
through the same installer as DINOv2 and SFace. Release asset `272536092` is 80,578,424
bytes, SHA-256 `cffe911c1dff47fbfbbd90110aaab9c07134645c460d35b3ae8832079bea91ba`. A changed
asset at that URL fails the pinned content checks instead of silently changing inference.
The [upstream MIT notice](https://github.com/duartebarbosadev/deep-image-orientation-detection/blob/675bb69662bd65d58da8fa4b55eef87d8c3f859b/LICENSE)
is kept verbatim in `licenses/ORIENTATION-MIT.txt`.
