//! Headless screenshot gallery of the real application UI.
//! Usage: ui_gallery <photo-folder> <new-output-dir> [max-photos]
//! With GALLERY_ONLY=dialogs only the dialog shots are taken.
//! With --readme alone it retakes the README's screenshots in place instead,
//! from tests/samples. Needs cwebp on the PATH, and macOS for its window buttons.
//! Photos are copied into a temporary library; data and cache roots are
//! temporary too, so nothing outside the output directory is written.
use eframe::egui;
use egui_kittest::Harness;
use photosort::{
    core::model::Step,
    ui::{MIN_WINDOW_WIDTH, PhotoSortApp},
};
use std::{path::PathBuf, time::Duration};

fn main() -> anyhow::Result<()> {
    let mut args = std::env::args_os().skip(1).peekable();
    let readme = args.next_if(|arg| arg == "--readme").is_some();
    let (source, out) = if readme {
        let repository = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
        (
            repository.join("tests/samples"),
            repository.join("assets/screenshots"),
        )
    } else {
        (
            PathBuf::from(args.next().ok_or_else(|| anyhow::anyhow!("photo folder"))?),
            PathBuf::from(args.next().ok_or_else(|| anyhow::anyhow!("output dir"))?),
        )
    };
    let limit: usize = args
        .next()
        .map(|v| v.to_string_lossy().parse())
        .transpose()?
        .unwrap_or(36);
    if !readme {
        std::fs::create_dir(&out)?;
    }
    let data = tempfile::tempdir()?;
    let cache = tempfile::tempdir()?;
    // SAFETY: set before any other thread exists.
    unsafe {
        // Real paths: applying refuses a journal reached through a link,
        // such as macOS's /var.
        std::env::set_var("PHOTOSORT_DATA_ROOT", data.path().canonicalize()?);
        std::env::set_var("PHOTOSORT_CACHE_ROOT", cache.path().canonicalize()?);
    }
    let library = tempfile::tempdir()?;
    let mut photos: Vec<_> = walkdir::WalkDir::new(&source)
        .into_iter()
        .flatten()
        .filter(|e| {
            e.file_type().is_file()
                && e.path()
                    .extension()
                    .and_then(|x| x.to_str())
                    .is_some_and(|x| {
                        matches!(
                            x.to_ascii_lowercase().as_str(),
                            "jpg" | "jpeg" | "png" | "arw"
                        )
                    })
        })
        .map(|e| e.into_path())
        .collect();
    photos.sort();
    // A plain folder name for the title bar; photos keep their own names unless
    // two sources share one.
    let root = library.path().join("Photos");
    std::fs::create_dir(&root)?;
    for (i, photo) in photos.iter().take(limit).enumerate() {
        let name = photo.file_name().unwrap().to_string_lossy();
        let mut target = root.join(name.as_ref());
        if target.exists() {
            target = root.join(format!("{i:03}-{name}"));
        }
        std::fs::copy(photo, target)?;
    }

    write_demo_photos(&root)?;
    if readme {
        // Nearly black or white frames say little in a README.
        for name in [
            "20230428_035435_IMG_4666 copy.JPG",
            "DSC01310.jpg",
            "DSC01320.jpg",
        ] {
            std::fs::remove_file(root.join(name))?;
        }
    }
    fixed_times(&root)?;
    if readme {
        return readme_shots(&root, &out);
    }

    let shots: &[(&str, Option<Step>, bool, [f32; 2])] = &[
        (
            "01-cull-grid-wide",
            Some(Step::Cull),
            false,
            [1440.0, 900.0],
        ),
        (
            "01c-cull-navigator-wide",
            Some(Step::Cull),
            false,
            [1440.0, 900.0],
        ),
        // The navigator's capture dates.
        (
            "01d-cull-navigator-dates-wide",
            Some(Step::Cull),
            false,
            [1440.0, 900.0],
        ),
        (
            "02-cull-review-wide",
            Some(Step::Cull),
            true,
            [1440.0, 900.0],
        ),
        (
            "03-organize-wide",
            Some(Step::Organize),
            false,
            [1440.0, 900.0],
        ),
        (
            "03c-organize-compare-wide",
            Some(Step::Organize),
            false,
            [1440.0, 900.0],
        ),
        (
            "04-easy-delete-wide",
            Some(Step::EasyDelete),
            true,
            [1440.0, 900.0],
        ),
        (
            "04b-easy-delete-grid-wide",
            Some(Step::EasyDelete),
            false,
            [1440.0, 900.0],
        ),
        (
            "05-rotation-wide",
            Some(Step::Rotation),
            true,
            [1440.0, 900.0],
        ),
        (
            "05b-rotation-grid-wide",
            Some(Step::Rotation),
            false,
            [1440.0, 900.0],
        ),
        (
            "06b-pick-best-grid-wide",
            Some(Step::PickBest),
            false,
            [1440.0, 900.0],
        ),
        (
            "06c-pick-best-review-left-strip-no-names",
            Some(Step::PickBest),
            true,
            [1440.0, 900.0],
        ),
        (
            "06-pick-best-wide",
            Some(Step::PickBest),
            true,
            [1440.0, 900.0],
        ),
        (
            "02b-cull-review-left-strip",
            Some(Step::Cull),
            true,
            [1440.0, 900.0],
        ),
        (
            "02c-cull-grid-no-names",
            Some(Step::Cull),
            false,
            [1440.0, 900.0],
        ),
        (
            "02d-cull-review-left-strip-no-names",
            Some(Step::Cull),
            true,
            [1440.0, 900.0],
        ),
        // The left strip's large tiles, the style before compact rows.
        (
            "02e-cull-review-left-strip-large",
            Some(Step::Cull),
            true,
            [1440.0, 900.0],
        ),
        // The library navigator stays beside Review and its strip.
        (
            "02f-cull-review-left-strip-navigator",
            Some(Step::Cull),
            true,
            [1440.0, 900.0],
        ),
        // With less room it folds into its popover button.
        (
            "02g-cull-review-left-strip-navigator-medium",
            Some(Step::Cull),
            true,
            [900.0, 700.0],
        ),
        // A group's best photo: the strip bands its group together.
        (
            "02h-cull-review-left-strip-group-best",
            Some(Step::Cull),
            true,
            [1440.0, 900.0],
        ),
        // Similar photos in sets, each under a header.
        (
            "02i-cull-grid-grouped",
            Some(Step::Cull),
            false,
            [1440.0, 900.0],
        ),
        (
            "02j-cull-review-left-strip-grouped",
            Some(Step::Cull),
            true,
            [1440.0, 900.0],
        ),
        // Swipe compare: one photo over the other, a divider between.
        (
            "02k-cull-review-swipe",
            Some(Step::Cull),
            true,
            [1440.0, 900.0],
        ),
        (
            "07-cull-grid-compact",
            Some(Step::Cull),
            false,
            [900.0, 700.0],
        ),
        (
            "08-easy-delete-compact",
            Some(Step::EasyDelete),
            true,
            [900.0, 700.0],
        ),
        (
            "08b-easy-delete-grid-compact",
            Some(Step::EasyDelete),
            false,
            [900.0, 700.0],
        ),
        (
            "09-pick-best-compact",
            Some(Step::PickBest),
            true,
            [900.0, 700.0],
        ),
        (
            "10-organize-compact",
            Some(Step::Organize),
            false,
            [900.0, 700.0],
        ),
        // The smallest window: the top bar's tightest fit.
        (
            "07b-cull-grid-narrow",
            Some(Step::Cull),
            false,
            [MIN_WINDOW_WIDTH, 700.0],
        ),
        (
            "10c-organize-narrow",
            Some(Step::Organize),
            false,
            [MIN_WINDOW_WIDTH, 700.0],
        ),
        // Comparing in a compact window: the preview keeps to its column.
        (
            "10d-organize-compare-compact",
            Some(Step::Organize),
            false,
            [900.0, 700.0],
        ),
        // Narrower, the preview opens over the board from its header.
        (
            "10e-organize-compare-narrow-preview",
            Some(Step::Organize),
            false,
            [640.0, 700.0],
        ),
        // Narrowest, the folders fold into a popover on the board's header.
        (
            "10f-organize-folders-narrow",
            Some(Step::Organize),
            false,
            [600.0, 700.0],
        ),
        // Swipe compare in Organize's preview.
        (
            "03k-organize-compare-swipe-wide",
            Some(Step::Organize),
            false,
            [1440.0, 900.0],
        ),
        (
            "03i-organize-compare-details-wide",
            Some(Step::Organize),
            false,
            [1300.0, 900.0],
        ),
        (
            "03e-organize-grouping-wide",
            Some(Step::Organize),
            false,
            [1440.0, 900.0],
        ),
        (
            "10b-organize-grouping-compact",
            Some(Step::Organize),
            false,
            [900.0, 700.0],
        ),
        (
            "03f-organize-destination-wide",
            Some(Step::Organize),
            false,
            [1440.0, 900.0],
        ),
        (
            "03h-organize-shortcuts-wide",
            Some(Step::Organize),
            false,
            [1440.0, 900.0],
        ),
        (
            "03g-organize-faces-wide",
            Some(Step::Organize),
            false,
            [1440.0, 900.0],
        ),
        (
            "06d-pick-best-preparing-wide",
            Some(Step::PickBest),
            false,
            [1440.0, 900.0],
        ),
        (
            "01b-cull-analyzing-wide",
            Some(Step::Cull),
            false,
            [1440.0, 900.0],
        ),
    ];
    // Each scene reopens the same folder, which restores its saved session, so a
    // scene that leaves staged folder changes must run last (see the end).
    let shoot = |folder: &std::path::Path,
                 name: &str,
                 step: Option<Step>,
                 review: bool,
                 size: [f32; 2]|
     -> anyhow::Result<()> {
        let folder = folder.to_path_buf();
        let mut harness = Harness::builder()
            .with_size(egui::vec2(size[0], size[1]))
            .with_pixels_per_point(2.0)
            .build_eframe(|cc| PhotoSortApp::new(cc, Some(folder)));
        settle(&mut harness);
        harness.state_mut().gallery_seed_reviews(true);
        harness
            .state_mut()
            .gallery_left_strip(name.contains("left-strip"));
        harness
            .state_mut()
            .gallery_show_filenames(!name.contains("no-names"));
        harness
            .state_mut()
            .gallery_compact_strip(!name.contains("strip-large"));
        if let Some(step) = step {
            harness.state_mut().gallery_step(step);
            settle(&mut harness);
            if name.contains("by-date") {
                harness.state_mut().gallery_organize_by_date();
                settle(&mut harness);
            }
            if name.contains("faces") {
                harness.state_mut().gallery_organize_by_faces();
                settle(&mut harness);
                harness.state_mut().gallery_face_portraits();
                settle(&mut harness);
                harness.state_mut().gallery_select(1);
                settle(&mut harness);
            }
            harness.state_mut().gallery_review(review);
            settle(&mut harness);
            if name.contains("navigator") {
                harness.state_mut().gallery_navigator();
                settle(&mut harness);
            }
            if name.contains("dates") {
                harness.state_mut().gallery_navigator_dates();
                settle(&mut harness);
            }
            if name.contains("grouped") {
                harness.state_mut().gallery_group_similar();
                settle(&mut harness);
            }
            if name.contains("group-best") {
                harness.state_mut().gallery_review_group_best();
                settle(&mut harness);
            }
            harness.state_mut().gallery_close_model_dialog();
            settle(&mut harness);
            if name.contains("compare") {
                harness.state_mut().gallery_select(3);
                settle(&mut harness);
            }
            if name.contains("swipe") {
                harness.state_mut().gallery_swipe();
                settle(&mut harness);
            }
            if name.contains("details") {
                harness.state_mut().gallery_details(true);
                settle(&mut harness);
            }
            if name.contains("preview") {
                harness.state_mut().gallery_organize_preview_overlay();
                settle(&mut harness);
            }
            if name.contains("folders-narrow") {
                harness.state_mut().gallery_organize_folders_popover();
                settle(&mut harness);
            }
            if name.contains("destination") {
                // The destination chip in the Organize toolbar opens its popover.
                use egui_kittest::kittest::Queryable;
                let chip = ["Organize into", "Move to"]
                    .into_iter()
                    .find_map(|label| harness.query_all_by_label_contains(label).next())
                    .ok_or_else(|| anyhow::anyhow!("destination chip"))?;
                chip.click();
                for _ in 0..5 {
                    harness.step();
                }
            }
            if name.contains("preparing") {
                harness.state_mut().gallery_preparing_model();
                for _ in 0..5 {
                    harness.step();
                }
            }
            if name.contains("shortcuts") {
                // The Shortcuts button in the bottom bar opens the shortcuts window.
                use egui_kittest::kittest::Queryable;
                harness.get_by_label("Keyboard shortcuts").click();
                for _ in 0..5 {
                    harness.step();
                }
            }
            if name.contains("grouping") || name.contains("analyzing") {
                // A pretend run: settling would wait for it to finish.
                harness.state_mut().gallery_running_analysis();
                for _ in 0..5 {
                    harness.step();
                }
            }
        }
        let image = harness.render().map_err(|e| anyhow::anyhow!("{e}"))?;
        image.save(out.join(format!("{name}.png")))?;
        eprintln!("{name}");
        Ok(())
    };
    let only = std::env::var("GALLERY_ONLY").ok();
    let dialogs_only = only.as_deref() == Some("dialogs");
    if !dialogs_only {
        for (name, step, review, size) in shots {
            // Any other GALLERY_ONLY value picks the shots whose name has it.
            if only.as_deref().is_some_and(|only| !name.contains(only)) {
                continue;
            }
            shoot(&root, name, *step, *review, *size)?;
        }
        if only
            .as_deref()
            .is_none_or(|only| "20-review".contains(only))
        {
            review_scenes(&root, &out)?;
        }
        if only.is_some() {
            return Ok(());
        }
    }
    // Dialogs over the Cull grid.
    for (name, open, size) in [
        ("11-settings", Dialog::Settings(0), [1440.0, 900.0]),
        (
            "11b-settings-appearance",
            Dialog::Settings(1),
            [1440.0, 900.0],
        ),
        ("11c-settings-steps", Dialog::Settings(2), [1440.0, 900.0]),
        (
            "11d-settings-performance",
            Dialog::Settings(3),
            [1440.0, 900.0],
        ),
        ("11e-settings-storage", Dialog::Settings(4), [1440.0, 900.0]),
        (
            "11f-settings-steps-small",
            Dialog::Settings(2),
            [760.0, 560.0],
        ),
        (
            "11g-settings-storage-compact",
            Dialog::Settings(4),
            [600.0, 500.0],
        ),
        (
            "11h-settings-unsaved",
            Dialog::SettingsEdited(2),
            [1440.0, 900.0],
        ),
        ("15-about", Dialog::About, [1440.0, 900.0]),
        ("15b-keyboard-shortcuts", Dialog::Shortcuts, [1440.0, 900.0]),
        (
            "16-organize-new-folder",
            Dialog::OrganizeNewFolder,
            [1440.0, 900.0],
        ),
        ("17-cull-compare", Dialog::Compare, [1440.0, 900.0]),
        ("18-ai-models", Dialog::Models, [1440.0, 900.0]),
        // Last: it stages Trash marks, which the folder's saved session keeps.
        ("12-plan-review", Dialog::PlanReview, [1440.0, 900.0]),
    ] {
        let folder = root.clone();
        let mut harness = Harness::builder()
            .with_size(egui::vec2(size[0], size[1]))
            .with_pixels_per_point(2.0)
            .build_eframe(|cc| PhotoSortApp::new(cc, Some(folder)));
        settle(&mut harness);
        harness.state_mut().gallery_step(Step::Cull);
        settle(&mut harness);
        match open {
            Dialog::Settings(page) => harness.state_mut().gallery_settings_page(page),
            Dialog::SettingsEdited(page) => {
                harness.state_mut().gallery_settings_page(page);
                harness.state_mut().gallery_settings_edit();
            }
            Dialog::PlanReview => harness.state_mut().gallery_plan_review(3),
            Dialog::About => harness.state_mut().gallery_about(),
            Dialog::Shortcuts => harness.state_mut().gallery_shortcuts(),
            Dialog::Compare => harness.state_mut().gallery_compare(3),
            Dialog::Models => harness.state_mut().gallery_models(),
            Dialog::OrganizeNewFolder => {
                harness.state_mut().gallery_step(Step::Organize);
                settle(&mut harness);
                harness.state_mut().gallery_organize_by_folders();
                settle(&mut harness);
                harness.state_mut().gallery_organize_new_folder();
            }
        }
        settle(&mut harness);
        let image = harness.render().map_err(|e| anyhow::anyhow!("{e}"))?;
        image.save(out.join(format!("{name}.png")))?;
        eprintln!("{name}");
    }
    if dialogs_only {
        return Ok(());
    }
    // The welcome screen, before any folder is chosen.
    let mut harness = Harness::builder()
        .with_size(egui::vec2(1440.0, 900.0))
        .with_pixels_per_point(2.0)
        .build_eframe(|cc| PhotoSortApp::new(cc, None));
    settle(&mut harness);
    harness
        .render()
        .map_err(|e| anyhow::anyhow!("{e}"))?
        .save(out.join("00-welcome.png"))?;
    // The first-run intro over the welcome screen, once the film shows a frame
    // and the card has faded in.
    harness.state_mut().gallery_intro();
    for _ in 0..400 {
        harness.step();
        if harness.state().gallery_intro_ready() {
            break;
        }
        pump_main();
    }
    for _ in 0..40 {
        harness.step();
        pump_main();
    }
    harness
        .render()
        .map_err(|e| anyhow::anyhow!("{e}"))?
        .save(out.join("19-intro.png"))?;
    eprintln!("19-intro");
    // Grouping by date stages folder changes, and the scenes above stage Trash
    // marks. Each folder restores its own session, so use a separate copy.
    let dated = tempfile::tempdir()?;
    let dated_root = dated.path().join("Photos");
    std::fs::create_dir(&dated_root)?;
    for entry in std::fs::read_dir(&root)? {
        let entry = entry?;
        if entry.file_type()?.is_file() {
            std::fs::copy(entry.path(), dated_root.join(entry.file_name()))?;
        }
    }
    fixed_times(&dated_root)?;
    shoot(
        &dated_root,
        "03b-organize-by-date-wide",
        Some(Step::Organize),
        false,
        [1440.0, 900.0],
    )?;
    // A date grouping, where most photos move: held backslash shows the
    // folders as they are now, then one review covers moves and Trash marks.
    let folder = dated_root.clone();
    let mut harness = Harness::builder()
        .with_size(egui::vec2(1440.0, 900.0))
        .with_pixels_per_point(2.0)
        .build_eframe(|cc| PhotoSortApp::new(cc, Some(folder)));
    settle(&mut harness);
    harness.state_mut().gallery_step(Step::Organize);
    settle(&mut harness);
    harness.state_mut().gallery_organize_by_date();
    settle(&mut harness);
    harness.key_down(egui::Key::Backslash);
    settle(&mut harness);
    harness
        .render()
        .map_err(|e| anyhow::anyhow!("{e}"))?
        .save(out.join("16b-organize-original-by-date.png"))?;
    eprintln!("16b-organize-original-by-date");
    harness.key_up(egui::Key::Backslash);
    settle(&mut harness);
    harness.state_mut().gallery_plan_review(2);
    settle(&mut harness);
    harness
        .render()
        .map_err(|e| anyhow::anyhow!("{e}"))?
        .save(out.join("16c-organize-review-changes.png"))?;
    eprintln!("16c-organize-review-changes");
    // Photos from several folders gathered into a new one: its card groups
    // them by the folder each comes from. A library with subfolders, so the
    // photos really come from different folders.
    let sources = tempfile::tempdir()?;
    let sources_root = sources.path().join("Photos");
    let mut samples: Vec<_> = std::fs::read_dir(&root)?
        .filter_map(|e| e.ok())
        .filter(|e| e.file_type().is_ok_and(|t| t.is_file()))
        .map(|e| e.path())
        .collect();
    samples.sort();
    for (i, folder) in ["2023-04-28/group-1", "2023-04-28/group-2", "2024-04-18"]
        .into_iter()
        .enumerate()
    {
        let dir = sources_root.join(folder);
        std::fs::create_dir_all(&dir)?;
        for sample in samples.iter().skip(i * 2).take(2) {
            std::fs::copy(sample, dir.join(sample.file_name().unwrap()))?;
        }
    }
    fixed_times(&sources_root)?;
    let folder = sources_root.clone();
    let mut harness = Harness::builder()
        .with_size(egui::vec2(1440.0, 900.0))
        .with_pixels_per_point(2.0)
        .build_eframe(|cc| PhotoSortApp::new(cc, Some(folder)));
    settle(&mut harness);
    harness.state_mut().gallery_step(Step::Organize);
    settle(&mut harness);
    harness.state_mut().gallery_organize_by_folders();
    settle(&mut harness);
    harness.state_mut().gallery_organize_gather(3);
    settle(&mut harness);
    harness
        .render()
        .map_err(|e| anyhow::anyhow!("{e}"))?
        .save(out.join("16d-organize-review-sources.png"))?;
    eprintln!("16d-organize-review-sources");
    // The notice after a crash in the previous session.
    photosort::core::crash::write_report(
        &photosort::core::crash::directory(),
        "main",
        "gallery example",
        "examples/ui_gallery.rs",
        "",
    )?;
    // Over the welcome screen: a reopened folder's paused analysis would
    // open the models dialog on top of it.
    let mut harness = Harness::builder()
        .with_size(egui::vec2(1440.0, 900.0))
        .with_pixels_per_point(2.0)
        .build_eframe(|cc| PhotoSortApp::new(cc, None));
    settle(&mut harness);
    harness
        .render()
        .map_err(|e| anyhow::anyhow!("{e}"))?
        .save(out.join("13-crash-notice.png"))?;
    eprintln!("13-crash-notice");
    Ok(())
}

/// The README's screenshots: one session taken through the steps in order, so
/// what one shot accepts is still there in the next. Nothing is applied.
fn readme_shots(root: &std::path::Path, out: &std::path::Path) -> anyhow::Result<()> {
    use egui_kittest::kittest::Queryable;
    let folder = root.to_path_buf();
    let mut harness = Harness::builder()
        .with_size(egui::vec2(1440.0, 960.0))
        .with_pixels_per_point(2.0)
        .with_theme(egui::Theme::Dark)
        .build_eframe(|cc| PhotoSortApp::new(cc, Some(folder)));
    settle(&mut harness);
    harness.state_mut().gallery_seed_reviews(false);
    if cfg!(target_os = "macos") {
        harness.state_mut().gallery_window_buttons();
    }
    harness.state_mut().gallery_left_strip(true);
    let open = |harness: &mut Harness<'_, PhotoSortApp>, step: Step, photo_size: f32| {
        harness.state_mut().gallery_step(step);
        harness.state_mut().gallery_photo_size(photo_size);
        settle(harness);
        harness.state_mut().gallery_close_model_dialog();
        settle(harness);
    };
    let accept_first = |harness: &mut Harness<'_, PhotoSortApp>, label: &str| {
        let suggestion = harness
            .query_all_by_label_contains(label)
            .next()
            .ok_or_else(|| anyhow::anyhow!("no {label} button"))?;
        suggestion.click();
        settle(harness);
        anyhow::Ok(())
    };
    let shot = |harness: &mut Harness<'_, PhotoSortApp>, name: &str| -> anyhow::Result<()> {
        // No pointer, so nothing is drawn hovered.
        harness.event(egui::Event::PointerGone);
        settle(harness);
        let mut image = harness.render().map_err(|e| anyhow::anyhow!("{e}"))?;
        draw_window(&mut image);
        save_webp(&image, &out.join(format!("{name}.webp")))?;
        eprintln!("{name}");
        Ok(())
    };
    open(&mut harness, Step::Organize, 220.0);
    harness.state_mut().gallery_organize_by_date();
    settle(&mut harness);
    harness.state_mut().gallery_select(1);
    shot(&mut harness, "organize")?;
    open(&mut harness, Step::EasyDelete, 300.0);
    accept_first(&mut harness, "Accept suggestion")?;
    shot(&mut harness, "easy-delete")?;
    open(&mut harness, Step::Rotation, 420.0);
    shot(&mut harness, "fix-rotation")?;
    accept_first(&mut harness, "Use suggestion")?;
    open(&mut harness, Step::PickBest, 260.0);
    accept_first(&mut harness, "Accept suggestion")?;
    shot(&mut harness, "pick-best")?;
    open(&mut harness, Step::Cull, 220.0);
    harness.state_mut().gallery_review(true);
    harness.state_mut().gallery_details(true);
    harness.state_mut().gallery_select(1);
    shot(&mut harness, "cull")?;
    harness
        .state_mut()
        .gallery_compare_named(&["jpg_sample.jpg", "DSC01232.jpg"]);
    shot(&mut harness, "viewer-compare")?;
    open(&mut harness, Step::Review, 220.0);
    shot(&mut harness, "review")?;
    Ok(())
}

/// What the system draws around the app's own picture: a window's rounded
/// corners and, on macOS, its three buttons.
fn draw_window(image: &mut image::RgbaImage) {
    const RADIUS: f32 = 32.0;
    let (width, height) = (image.width() as f32, image.height() as f32);
    for (x, y, pixel) in image.enumerate_pixels_mut() {
        let (x, y) = (x as f32 + 0.5, y as f32 + 0.5);
        let dx = (RADIUS - x).max(x - (width - RADIUS)).max(0.0);
        let dy = (RADIUS - y).max(y - (height - RADIUS)).max(0.0);
        let inside = (RADIUS + 0.5 - dx.hypot(dy)).clamp(0.0, 1.0);
        pixel[3] = (f32::from(pixel[3]) * inside) as u8;
        if cfg!(target_os = "macos") {
            for (center, color) in [
                (42.0, [0xFF_u8, 0x5F, 0x57]),
                (88.0, [0xFE, 0xBC, 0x2E]),
                (134.0, [0x28, 0xC8, 0x40]),
            ] {
                let over = (14.5 - (x - center).hypot(y - 44.0)).clamp(0.0, 1.0);
                for (channel, color) in pixel.0.iter_mut().zip(color) {
                    *channel = egui::lerp(f32::from(*channel)..=f32::from(color), over) as u8;
                }
            }
        }
    }
}

/// Saves a lossy WebP with cwebp: the image crate only writes lossless ones,
/// several times the size.
fn save_webp(image: &image::RgbaImage, path: &std::path::Path) -> anyhow::Result<()> {
    use anyhow::Context as _;
    let folder = tempfile::tempdir()?;
    let png = folder.path().join("shot.png");
    image.save(&png)?;
    let status = std::process::Command::new("cwebp")
        .args(["-quiet", "-q", "88", "-m", "6"])
        .arg(&png)
        .arg("-o")
        .arg(path)
        .status()
        .context("cwebp is needed to save the screenshots")?;
    anyhow::ensure!(status.success(), "cwebp could not write {}", path.display());
    Ok(())
}

/// The Review step in a copy of the library: empty, with changes from
/// several steps, and after Apply.
fn review_scenes(root: &std::path::Path, out: &std::path::Path) -> anyhow::Result<()> {
    let copy = tempfile::tempdir()?;
    // Applying refuses a path through a link, such as macOS's /var.
    let folder = copy.path().canonicalize()?.join("Photos");
    std::fs::create_dir(&folder)?;
    for entry in std::fs::read_dir(root)? {
        let entry = entry?;
        if entry.file_type()?.is_file() {
            std::fs::copy(entry.path(), folder.join(entry.file_name()))?;
        }
    }
    fixed_times(&folder)?;
    let mut harness = Harness::builder()
        .with_size(egui::vec2(1440.0, 900.0))
        .with_pixels_per_point(2.0)
        .build_eframe(|cc| PhotoSortApp::new(cc, Some(folder)));
    settle(&mut harness);
    harness.state_mut().gallery_close_model_dialog();
    harness.state_mut().gallery_step(Step::Review);
    settle(&mut harness);
    let shot = |harness: &mut Harness<'_, PhotoSortApp>, name: &str| -> anyhow::Result<()> {
        let image = harness.render().map_err(|e| anyhow::anyhow!("{e}"))?;
        image.save(out.join(format!("{name}.png")))?;
        eprintln!("{name}");
        Ok(())
    };
    shot(&mut harness, "20-review-empty")?;
    harness.state_mut().gallery_step(Step::Cull);
    settle(&mut harness);
    harness.state_mut().gallery_review_mixed();
    settle(&mut harness);
    shot(&mut harness, "20b-review-mixed")?;
    harness.state_mut().gallery_review_keep_all();
    settle(&mut harness);
    harness.state_mut().gallery_review_apply();
    settle(&mut harness);
    shot(&mut harness, "20c-review-applied")?;
    Ok(())
}

enum Dialog {
    Settings(usize),
    SettingsEdited(usize),
    PlanReview,
    About,
    Shortcuts,
    OrganizeNewFolder,
    Compare,
    Models,
}

/// AVFoundation finishes loading on the main run loop, which a headless
/// harness never runs by itself (as in `video_probe`).
fn pump_main() {
    #[cfg(target_os = "macos")]
    {
        use std::ffi::c_void;
        #[link(name = "CoreFoundation", kind = "framework")]
        unsafe extern "C" {
            static kCFRunLoopDefaultMode: *const c_void;
            fn CFRunLoopRunInMode(
                mode: *const c_void,
                seconds: f64,
                return_after_source: u8,
            ) -> i32;
        }
        // SAFETY: called on the main thread with the system's default mode.
        unsafe {
            CFRunLoopRunInMode(kCFRunLoopDefaultMode, 0.025, 0);
        }
    }
    #[cfg(not(target_os = "macos"))]
    std::thread::sleep(Duration::from_millis(25));
}

/// Demo photos for the review scenes, derived from tests/samples and named as a
/// camera would name them (see `PhotoSortApp::gallery_seed_reviews`): for Easy
/// Delete an exact copy of the harbour, a softer, slightly shifted copy of the
/// island, an out-of-focus desert, an underexposed and an overexposed frame; a
/// sideways Chrysler Building for Fix Rotation, and a burst of the street whose
/// last two frames are out of focus.
fn write_demo_photos(root: &std::path::Path) -> anyhow::Result<()> {
    use image::{DynamicImage, imageops::FilterType};
    let open = |name: &str| -> anyhow::Result<DynamicImage> {
        let image = image::open(root.join(name))?;
        // Demo copies need no more than 3000 pixels, and blurring stays fast.
        Ok(image.resize(3000, 3000, FilterType::Triangle))
    };
    // Each made-up photo has a capture date, a minute after the last, as a
    // camera would write it; otherwise it would be dated by its file, which
    // differs on every run.
    let taken = std::cell::Cell::new(0);
    let save = |image: &DynamicImage, name: &str| -> anyhow::Result<()> {
        use image::ImageEncoder;
        let minute = taken.replace(taken.get() + 1);
        let date = exif::Field {
            tag: exif::Tag::DateTimeOriginal,
            ifd_num: exif::In::PRIMARY,
            value: exif::Value::Ascii(vec![format!("2024:04:25 10:{minute:02}:00").into_bytes()]),
        };
        let mut fields = exif::experimental::Writer::new();
        fields.push_field(&date);
        let mut tiff = std::io::Cursor::new(Vec::new());
        fields.write(&mut tiff, false)?;
        let file = std::fs::File::create(root.join(name))?;
        let mut writer = std::io::BufWriter::new(file);
        let mut encoder = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut writer, 90);
        encoder.set_exif_metadata(tiff.into_inner())?;
        encoder.encode_image(&image.to_rgb8())?;
        Ok(())
    };
    let crop = |image: &DynamicImage, x: f32, y: f32| {
        let (w, h) = (image.width() as f32, image.height() as f32);
        image.crop_imm(
            (w * x) as u32,
            (h * y) as u32,
            (w * 0.96) as u32,
            (h * 0.96) as u32,
        )
    };
    // What a real library also holds: system files and other documents.
    std::fs::write(root.join(".DS_Store"), b"\0\0\0\x01Bud1")?;
    std::fs::write(root.join("notes.json"), b"{}")?;
    if root.join("20230428_035435_IMG_4666.JPG").is_file() {
        std::fs::copy(
            root.join("20230428_035435_IMG_4666.JPG"),
            root.join("20230428_035435_IMG_4666 copy.JPG"),
        )?;
    }
    if root.join("20230428_042445_IMG_4667.JPG").is_file() {
        save(
            &open("20230428_042445_IMG_4667.JPG")?.brighten(-110),
            "DSC01310.jpg",
        )?;
    }
    if root.join("20230428_034640_IMG_4658.JPG").is_file() {
        save(
            &open("20230428_034640_IMG_4658.JPG")?.brighten(120),
            "DSC01320.jpg",
        )?;
    }
    if root.join("GAB00915.jpg").is_file() {
        let island = open("GAB00915.jpg")?;
        save(&crop(&island, 0.03, 0.02).blur(4.0), "GAB00915 (2).jpg")?;
    }
    if root.join("GAB02000-min.png").is_file() {
        save(&open("GAB02000-min.png")?.blur(9.0), "GAB02000-2.jpg")?;
    }
    if root.join("20230428_034640_IMG_4658.JPG").is_file() {
        // A quarter turn counterclockwise; the seeded suggestion turns it back.
        let tower = open("20230428_034640_IMG_4658.JPG")?.rotate270();
        save(&tower, "DSC01180.jpg")?;
    }
    if root.join("jpg_sample.jpg").is_file() {
        let street = open("jpg_sample.jpg")?;
        save(&crop(&street, 0.02, 0.02), "DSC01231.jpg")?;
        save(&crop(&street, 0.03, 0.025).blur(6.0), "DSC01232.jpg")?;
        save(&crop(&street, 0.035, 0.03).blur(10.0), "DSC01233.jpg")?;
    }
    Ok(())
}

/// The same file times on every run, a minute apart in name order, for the
/// sample photos that have no capture date of their own. Linux cannot set
/// creation times, which come first, so there such samples still vary.
fn fixed_times(root: &std::path::Path) -> anyhow::Result<()> {
    let start = std::time::UNIX_EPOCH + Duration::from_secs(1_714_035_600); // 2024-04-25
    let mut files: Vec<_> = walkdir::WalkDir::new(root)
        .into_iter()
        .filter_map(Result::ok)
        .filter(|e| e.file_type().is_file())
        .map(|e| e.into_path())
        .collect();
    files.sort();
    for (minute, path) in (0u64..).zip(files) {
        let time = start + Duration::from_secs(60 * minute);
        let times = std::fs::FileTimes::new().set_modified(time);
        #[cfg(target_os = "macos")]
        let times = std::os::macos::fs::FileTimesExt::set_created(times, time);
        #[cfg(windows)]
        let times = std::os::windows::fs::FileTimesExt::set_created(times, time);
        std::fs::File::options()
            .write(true)
            .open(path)?
            .set_times(times)?;
    }
    Ok(())
}

/// Step frames until background work settles (or ~20 s pass).
fn settle(harness: &mut Harness<'_, PhotoSortApp>) {
    let mut quiet = 0;
    for _ in 0..400 {
        harness.step();
        if harness.state().gallery_busy() {
            quiet = 0;
        } else {
            quiet += 1;
            if quiet > 10 {
                break;
            }
        }
        std::thread::sleep(Duration::from_millis(50));
    }
}
