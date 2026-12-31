<h1 align="center">PhotoSort</h1>

<p align="center">
  <strong>Choose which photos to keep before you start editing.</strong>
</p>

<p align="center">
  <a href="https://github.com/duartebarbosadev/PhotoSort/actions/workflows/check.yml"><img src="https://github.com/duartebarbosadev/PhotoSort/actions/workflows/check.yml/badge.svg" alt="Rust checks"></a>
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-Apache--2.0-blue.svg" alt="License: Apache-2.0"></a>
  <a href="#quick-start"><img src="https://img.shields.io/badge/download-macOS%20%7C%20Windows-lightgrey.svg" alt="Download for macOS and Windows"></a>
</p>

PhotoSort helps you go from a folder full of new photos to the ones worth keeping. It finds
blurry shots and duplicates, puts similar photos side by side so you can pick the best, fixes
sideways photos and sorts everything into folders. Nothing on disk changes until you review
the exact list of moves and deletions, and everything runs on your computer: no photo is ever
uploaded.

> [!WARNING]
> PhotoSort moves, renames and deletes your photos. **Back up your photos before you use
> it**, and keep that backup until you have checked the result. See
> [Keep your photos safe](#keep-your-photos-safe).

[![PhotoSort reviewing a photo in Cull](assets/screenshots/cull.webp)](assets/screenshots/cull.webp)

PhotoSort 3 is a native rewrite. The 2.x releases are the old Python version, whose code is
at the [`python-final`](https://github.com/duartebarbosadev/PhotoSort/tree/python-final) tag.

## Quick start

1. Download PhotoSort from the
   [latest release](https://github.com/duartebarbosadev/PhotoSort/releases/latest):
   `PhotoSort-<version>-macos-arm64.dmg` for an Apple Silicon Mac, or
   `PhotoSort-<version>-windows-x64.zip` for Windows.
2. **Mac:** open it and drag PhotoSort to Applications. The app is not notarized by Apple,
   so macOS blocks it the first time you open it. Open it once, then choose
   **System Settings → Privacy & Security → Open Anyway**. **Windows:** unzip it anywhere
   and run `photosort.exe` in the `PhotoSort` folder. The app is not signed, so if Windows
   SmartScreen warns you, click **More info**, then **Run anyway**.
3. [Back up your photos](#keep-your-photos-safe), then open a folder with Ctrl/Cmd+O. The AI
   models come with the app.
4. Use the steps you need, then open **Review** and click **Apply**.

On an Intel Mac or Linux, [build it from source](#build-from-source).

PhotoSort opens JPEG, PNG, TIFF, WebP, HEIC, GIF, BMP and most camera RAW formats, and plays common
video formats. Ratings and rotations go into the photo's metadata, an XMP sidecar or both, so
Lightroom and other editors see them.

## Six steps

The steps sit along the bottom of the window. Use only the ones you need, in any order, and
finish in **Review** to apply everything at once. PhotoSort remembers where you left off in
each folder. **Menu → Watch the intro** shows a
54-second tour, and each step plays a short film of its own the first time you open it.

| Step | What it's for |
| --- | --- |
| **Organize** | Sort a messy import into folders. |
| **Easy Delete** | Clear out duplicates, blurry shots and bad exposures. |
| **Fix Rotation** | Straighten sideways and upside-down photos. |
| **Pick Best** | Keep the best shot from each burst. |
| **Cull** | Go through everything yourself and decide what stays. |
| **Review** | See every change from the other steps, undo any of them, and apply them all. |

### Organize

Sort photos into folders by date, place, camera, people or similar scenes. Drag photos
between folders and rename folders in place. RAW + JPEG pairs and their sidecars move
together.

**Fast way:** press Alt/Option+2 to sort by date and split similar scenes into their own
folders in one go. Step through the folders with Up/Down, and hold `\` to see where each photo
came from. F2 renames a photo and Ctrl/Cmd+Shift+N adds a folder.

[![Organize sorting photos into folders](assets/screenshots/organize.webp)](assets/screenshots/organize.webp)

### Easy Delete

PhotoSort finds exact and near duplicates, JPEG and HEIC copies of the same shot, blurry
shots and bad exposures, and shows each next to its better match. Nothing starts marked:
accept one suggestion with A, or all of them with **Accept all**. To have them marked from
the start, turn on **Settings → Easy Delete → Apply suggestions automatically**.

Photos saved as RAW + JPEG get a group of their own. Choose **Keep both**, **Keep RAW** or
**Keep JPEG** for each pair, or once for all of them. In every step only the files you mark
go to the Trash: trash a JPEG and its RAW stays, with the XMP file they share.

**Fast way:** if the suggestions look right, Shift+A accepts them all and Shift+U takes that
back. To go card by card, press A to accept, 1–9 to switch a photo between Keep and Trash,
and Enter for the next card. U undoes.

[![Easy Delete comparing a photo with a near duplicate](assets/screenshots/easy-delete.webp)](assets/screenshots/easy-delete.webp)

### Fix Rotation

Compare each sideways or upside-down photo with the suggested correction, then confirm it or
turn the photo yourself. Rotations are saved without re-compressing the photo.

**Fast way:** Shift+A accepts every suggestion. For the unsure ones, press A to take the
suggestion or R / Shift+R to turn the photo yourself, then Enter for the next one.

[![Fix Rotation showing the original and the suggested correction](assets/screenshots/fix-rotation.webp)](assets/screenshots/fix-rotation.webp)

### Pick Best

PhotoSort puts each group of shots on one card, best first: the sharper, better composed one
with everyone's eyes open. **Similar** groups bursts and near-identical shots; **Same subject**
also groups other angles of the same thing, so you keep one of each. Filter by photos with or
without people, or by orientation to keep a tall and a wide shot of each. You make every final
call, and you can keep more than one.

**Fast way:** Shift+A keeps the suggested best of every group. To check a group yourself,
press a photo's number (1–9) to switch it between Keep and Trash, F to see one photo large,
and Enter for the next group.

[![Pick Best showing groups of similar shots with the best one first](assets/screenshots/pick-best.webp)](assets/screenshots/pick-best.webp)

### Cull

Scan the folder as a grid, rate your favorites, mark the rest for Trash, and filter by rating
or by group of similar shots.

Open the **Viewer** to see one photo large (F1), or compare up to nine similar shots side by
side with shared zoom (F2). Press C to swipe between two of them.

**Fast way:** Left/Right steps through the photos and Up/Down jumps to the next group of
similar shots. Press D to mark a photo for Trash and Ctrl/Cmd+1–5 to rate it. Select several
photos first to mark, rate or turn them all at once.

[![The Viewer comparing similar shots side by side](assets/screenshots/viewer-compare.webp)](assets/screenshots/viewer-compare.webp)

### Review: nothing changes until you say so

Folder plans, Trash marks, ratings and rotations stay staged while you move between steps.
Photos marked for Trash stay visible in the other steps with a red edge, so you can still
change your mind. The **Review** step lists every move, rename, rating, rotation and photo
sent to Trash, grouped by what happens to it. The **Review** button in the top bar shows how
many changes are waiting. Undo any single change or a whole section there, or go back to a
step to change more. **Apply** applies them all: moves and renames first, then everything
else. If PhotoSort stops halfway, reopen the folder to finish the rest.

**Fast way:** press Shift+Enter from any step to jump here.

[![Review listing every staged change before it is applied](assets/screenshots/review.webp)](assets/screenshots/review.webp)

## Keep your photos safe

PhotoSort changes the files in the folder you open. Treat it like any tool that edits your
library:

- **Back up first.** Copy the folder to another drive, or check that your backup (Time
  Machine, File History, a NAS or cloud backup) is current before you apply changes.
- **Work on a copy of new imports.** Keep the photos on the memory card until you have sorted
  them and backed up the result.
- **Read the review list.** Check every move and deletion in the **Review** step first.
- **Empty the Trash later.** Deleted photos go to the system Trash (Recycle Bin on Windows).
  Keep them there until you are sure.
- **Leave originals untouched.** **Settings → Save changes to → Sidecars only** writes
  ratings and rotations to XMP sidecars instead of the photo files. RAW and TIFF files
  always use sidecars.

## Useful shortcuts

These work in every step. Each step above has its own keys, and **Menu → Keyboard Shortcuts**
lists them all.

| What you want to do | Shortcut |
| --- | --- |
| Open a folder | Ctrl/Cmd+O |
| Switch step | Ctrl/Cmd+Alt+1–6 |
| Search | Ctrl/Cmd+F |
| Go to Review to check and apply your changes | Shift+Enter |

## Local AI

All analysis runs on your computer, with no account. Every step also works by hand.

- **Similar shots** (Organize, Easy Delete, Pick Best, Cull): Meta's DINOv2.
- **Faces and closed eyes** (Organize, Easy Delete, Pick Best): MediaPipe face models, and
  OpenCV's SFace to recognize the same person across photos.
- **Best shot** (Pick Best): an aesthetic model, combined with sharpness and open eyes.
- **People and Same subject** (Pick Best): Megvii's YOLOX finds the people in each photo, also
  seen from behind. SFace tells two people apart by their faces, and Tencent Youtu Lab's
  YoutuReID (from OpenCV Zoo) without them.
- **Rotation** (Fix Rotation): [deep-image-orientation-detection](https://github.com/duartebarbosadev/deep-image-orientation-detection).
- Blur, exposure and exact duplicates use plain image measurements, not AI.

The release downloads include the models. When you build from source, **Menu → AI models**
downloads and verifies them; nothing downloads on its own. On a Mac, AI runs on Apple Core ML
out of the box. On a Windows PC it runs on the CPU, unless it has an NVIDIA graphics card and
you install **NVIDIA GPU support** from **Menu → AI models**. If the graphics card can't start,
it falls back to the CPU. **Settings → Performance → Run AI on** changes this and shows where
the models run.

## Build from source

You need [Rust](https://rustup.rs) 1.95 or later and the native libraries listed in
[CONTRIBUTING.md](CONTRIBUTING.md#building) for macOS, Windows and Linux. Then run:

```sh
cargo run --release -- --folder /path/to/photos
```

CI builds and tests all three platforms. Desktop use on Linux is not verified.

### Built with

| Component | Used for | Version |
| --- | --- | --- |
| [Rust](https://www.rust-lang.org) and [egui](https://github.com/emilk/egui) | The app and its interface | Rust 1.95+, egui 0.38 |
| [ONNX Runtime](https://onnxruntime.ai) | Local AI on the CPU, Apple Core ML or NVIDIA CUDA | 1.32.0 |
| [libvips](https://www.libvips.org) and [Little CMS](https://www.littlecms.com) | JPEG, PNG, TIFF and GIF photos, color management | 8.18+, 2.16+ |
| [LibRaw](https://www.libraw.org) | RAW photos | 0.21+ |
| [Exiv2](https://exiv2.org) | Ratings, rotation and other metadata inside photos | 0.28+ |
| [libheif](https://github.com/strukturag/libheif) | HEIC photos on Windows and Linux (macOS uses its own) | 1.23+ |
| [GStreamer](https://gstreamer.freedesktop.org) | Video on Windows and Linux (macOS uses AVFoundation) | 1.20+ |

## Questions or feedback?

[Open an issue](https://github.com/duartebarbosadev/PhotoSort/issues). For bugs, include your
PhotoSort version, operating system, the file formats involved and the steps that led there.

## License

The source code is licensed under the [Apache License 2.0](LICENSE). Released app binaries
link Exiv2 (GPL-2.0-or-later), so they are distributed under the GNU GPL, version 3.
Third-party components keep their own terms: see [resources/ASSETS.md](resources/ASSETS.md)
and [resources/licenses/](resources/licenses/).
