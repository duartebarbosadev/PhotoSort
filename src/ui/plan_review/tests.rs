use super::*;
use crate::core::operations::Source;
use crate::core::text::TRASH;

fn source(name: &str) -> Source {
    Source {
        path: Path::new("/library").join(name),
        fingerprint: Fingerprint::default(),
    }
}
fn plan() -> Plan {
    Plan {
        actions: vec![
            Action::Move {
                files: ["ARW", "JPG", "xmp"]
                    .into_iter()
                    .map(|ext| {
                        (
                            source(&format!("sample.{ext}")),
                            Path::new("/library").join(format!("keepers.{ext}")),
                        )
                    })
                    .collect(),
            },
            Action::Move {
                files: vec![(source("notes.txt"), "/library/Trip notes.txt".into())],
            },
            Action::Trash {
                files: vec![source("rejected.jpg"), source("rejected.xmp")],
            },
            Action::CreateDirectory {
                path: "/library/Empty".into(),
            },
        ],
        output_root: Some("/library".into()),
        ..Default::default()
    }
}

/// Waits for the details of a list just made: the file worker's answers.
fn listed(app: &mut PhotoSortApp) {
    let until = std::time::Instant::now() + crate::test_support::worker_patience();
    while app.busy {
        assert!(std::time::Instant::now() < until, "worker did not finish");
        app.poll(&egui::Context::default());
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// A mouse wheel turned far past the end of the scroll area at `viewport`.
fn wheel_past_end(viewport: egui::Rect) -> Vec<egui::Event> {
    vec![
        egui::Event::PointerMoved(viewport.center()),
        egui::Event::MouseWheel {
            source: egui::MouseWheelSource::Wheel,
            phase: egui::TouchPhase::Move,
            unit: egui::MouseWheelUnit::Point,
            delta: egui::vec2(0.0, -1.0e9),
            modifiers: Default::default(),
        },
    ]
}

/// The accessible texts of the review dialog after a few frames at `size`.
fn dialog_texts(app: &mut PhotoSortApp, ctx: &egui::Context, size: egui::Vec2) -> Vec<String> {
    let mut output = None;
    for _ in 0..3 {
        output = Some(ctx.run_test(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, size)),
                ..Default::default()
            },
            |ui| {
                let ctx = &ui.ctx().clone();
                app.plan_review_dialog(ctx)
            },
        ));
    }
    let tree = output.unwrap().platform_output.accesskit_update.unwrap();
    tree.nodes
        .iter()
        .filter_map(|(_, n)| n.value().or(n.label()).map(str::to_string))
        .collect()
}

#[test]
fn review_rows_cover_every_companion_and_refresh_on_plan_replacement() {
    let temp = tempfile::tempdir().unwrap();
    let mut app =
        PhotoSortApp::with_runtime(Runtime::with_cache(|| {}, temp.path().join("cache")), None);
    app.set_review_plan(Some(plan()));
    assert_eq!(app.plan_rows.len(), 7);
    assert_eq!(
        (0..7).map(|i| app.plan_rows.at(i)).collect::<Vec<_>>(),
        [(0, 0), (0, 1), (0, 2), (1, 0), (2, 0), (2, 1), (3, 0)]
    );
    let generation = app.plan_rows.generation;
    // Same group count but different cohort sizes must never reuse stale offsets.
    let mut changed = plan();
    changed.actions[0] = Action::Trash {
        files: vec![source("only-one.jpg")],
    };
    app.set_review_plan(Some(changed));
    assert_eq!(app.plan_rows.len(), 5);
    assert_ne!(app.plan_rows.generation, generation);
    assert_eq!(app.plan_rows.at(1), (1, 0));
    app.set_review_plan(None);
    assert_eq!(app.plan_rows.len(), 0);
    assert!(app.plan_rows.folders.is_empty() && app.plan_rows.trash.is_empty());
    app.runtime.shutdown();
}

#[test]
fn plain_view_counts_photos_and_groups_them_by_folder() {
    let temp = tempfile::tempdir().unwrap();
    let mut app =
        PhotoSortApp::with_runtime(Runtime::with_cache(|| {}, temp.path().join("cache")), None);
    app.root = Some("/library".into());
    app.set_review_plan(Some(plan()));
    let rows = &app.plan_rows;
    // A photo with its RAW and sidecar is one photo, and a notes file is a
    // file, never a photo; renames in place keep their card.
    assert_eq!(rows.folders.len(), 2);
    assert_eq!(
        rows.folders[0].groups,
        [("/library".into(), vec![Item::Group(0), Item::Group(1)])]
    );
    assert!(!rows.folders[0].new && !rows.folders[0].arrivals);
    assert!(rows.folders[1].new && rows.folders[1].groups.is_empty());
    let plan = app.plan.as_ref().unwrap();
    assert_eq!(
        app.card_sentence(plan, &rows.folders[0]),
        "1 photo and 1 other file in library get new names"
    );
    assert_eq!(
        app.card_sentence(plan, &rows.folders[1]),
        "Empty is created and stays empty for now"
    );
    assert_eq!(rows.trash, [Item::Group(2)]);
    assert_eq!(
        lead_and_extras(&[Path::new("a.ARW"), Path::new("a.JPG"), Path::new("a.xmp")]),
        (1, "+ RAW, XMP".to_string())
    );
    // The sentence and the button read the same counts.
    assert_eq!(
        app.review_sentence(app.plan.as_ref().unwrap(), rows),
        format!(
            "You're about to rename 1 photo and 1 other file, create 1 empty folder and send 1 photo (2 files) to the {TRASH}."
        )
    );
    assert_eq!(rows.summary.apply_label(), "Apply all changes");
    app.runtime.shutdown();
}

/// The Organize plan from a sample_images_2 screenshot: photos from two
/// folders go into a new subfolder, and the folders they leave may be removed.
fn organize_plan() -> Plan {
    let root = Path::new("/library");
    let day = root.join("2025-10-25");
    let new = day.join("group-2/h");
    let mut actions: Vec<Action> = ["group-6/a.heic", "group-6/b.heic", "group-2/c.heic"]
        .into_iter()
        .map(|from| Action::Move {
            files: vec![(
                source(&format!("2025-10-25/{from}")),
                new.join(Path::new(from).file_name().unwrap()),
            )],
        })
        .collect();
    actions.push(Action::CreateDirectory { path: new.clone() });
    for folder in [day.join("group-6"), day.join("group-2"), day.clone()] {
        actions.push(Action::RemoveEmptyDirectory {
            path: folder,
            root: root.into(),
            after: Vec::new(),
            leftovers: Vec::new(),
        });
    }
    Plan {
        actions,
        output_root: Some(root.into()),
        ..Default::default()
    }
}

#[test]
fn organize_review_reads_as_plain_sentences_without_full_paths() {
    let temp = tempfile::tempdir().unwrap();
    let mut app =
        PhotoSortApp::with_runtime(Runtime::with_cache(|| {}, temp.path().join("cache")), None);
    app.root = Some("/library".into());
    app.set_review_plan(Some(organize_plan()));
    app.plan_open = true;
    let ctx = egui::Context::default();
    theme_install(&ctx);
    ctx.enable_accesskit();
    for size in [egui::vec2(600.0, 500.0), egui::vec2(1280.0, 800.0)] {
        let texts = dialog_texts(&mut app, &ctx, size);
        for expected in [
            "You're about to move 3 photos into a new folder \"h\".",
            "Moving",
            // The card says where its photos go and where they come from,
            // then shows them by source folder.
            "h (in 2025-10-25 / group-2) gets 3 photos from 2 folders, new folder",
            "From 2025-10-25 / group-2 · 1 photo",
            "From 2025-10-25 / group-6 · 2 photos",
            "a.heic",
            "c.heic",
            "Back",
            // The button says what it does, with the sentence's count.
            "Move 3 photos",
        ] {
            assert!(texts.iter().any(|t| t == expected), "{expected}: {texts:?}");
        }
        if size.y > 600.0 {
            // Folder cleanup is one quiet, conditional line, never one row per folder.
            assert!(
                texts
                    .iter()
                    .any(|t| t.starts_with("Folders left empty are removed: 2025-10-25")),
                "{texts:?}"
            );
        }
        assert!(!texts.iter().any(|t| t.contains("Remove folder if empty")
            || t.contains("/library/")
            || t.starts_with("Apply")));
    }
    // A folder that keeps Finder or NAS leftovers is not "left empty": the
    // list says it goes to the Trash and what goes with it.
    let mut plan = organize_plan();
    for action in &mut plan.actions {
        if let Action::RemoveEmptyDirectory {
            path, leftovers, ..
        } = action
            && path.ends_with("group-6")
        {
            *leftovers = [".DS_Store", "._.DS_Store", "._@eaDir", "@eaDir"]
                .map(String::from)
                .to_vec();
        }
    }
    app.set_review_plan(Some(plan));
    let texts = dialog_texts(&mut app, &ctx, egui::vec2(1280.0, 800.0));
    for expected in [
        &format!(
            "You're about to move 3 photos into a new folder \"h\" and send 1 folder to the {TRASH}."
        ),
        &format!(
            "Going to the {TRASH}: 2025-10-25 / group-6, with .DS_Store and @eaDir. Folders left empty are removed: 2025-10-25 / group-2, 2025-10-25"
        ),
        "Apply all changes",
    ] {
        assert!(texts.iter().any(|t| t == expected), "{expected}: {texts:?}");
    }
    assert_eq!(app.stats.decodes, 0);
    app.runtime.shutdown();
}

/// Every change Apply makes is on the list once, however many there are and
/// however wide the window is.
#[test]
fn every_listed_change_is_drawn_once_at_any_width() {
    let temp = tempfile::tempdir().unwrap();
    let mut app =
        PhotoSortApp::with_runtime(Runtime::with_cache(|| {}, temp.path().join("cache")), None);
    app.root = Some("/library".into());
    let metadata = |name: String, orientation, rating| Action::Metadata {
        source: source(&name),
        sidecar_before: None,
        target: crate::core::metadata::WriteTarget::Embedded,
        rating,
        orientation,
        also_for: Vec::new(),
        turns: Vec::new(),
    };
    let to = |name: String| Path::new("/library").join(name);
    let mut actions = Vec::new();
    let mut expected = Vec::new();
    for i in 0..49 {
        actions.extend([
            metadata(format!("rated{i}.jpg"), None, Some(3)),
            metadata(format!("turned{i}.jpg"), Some(6), None),
            Action::Trash {
                files: vec![source(&format!("trashed{i}.jpg"))],
            },
            // Two folders gathered into one, and new names in place.
            Action::Move {
                files: vec![(
                    source(&format!("From{}/moved{i}.jpg", i % 2)),
                    to(format!("Sorted/moved{i}.jpg")),
                )],
            },
            Action::RenameFile {
                source: source(&format!("named{i}.jpg")),
                to: to(format!("Trip {i}.jpg")),
            },
            Action::RenameDirectory(crate::core::operations::DirectoryRename {
                from: to(format!("Old{i}")),
                to: to(format!("New{i}")),
                inventory: Default::default(),
            }),
        ]);
        expected.extend([
            format!("Don't change the rating of rated{i}.jpg"),
            format!("Don't rotate turned{i}.jpg"),
            format!("Keep trashed{i}.jpg"),
            format!("Leave moved{i}.jpg where it is"),
            format!("Leave named{i}.jpg where it is"),
            format!("Old{i}  →  New{i}"),
        ]);
    }
    let plan = Plan {
        actions,
        output_root: Some("/library".into()),
        ..Default::default()
    };
    for width in [360.0, 640.0, 960.0, 1440.0, 2560.0] {
        let ctx = egui::Context::default();
        theme_install(&ctx);
        ctx.enable_accesskit();
        let mut rows = Rows::default();
        rows.replace(Some(&plan), &[], &HashMap::new(), &HashSet::new());
        rows.editable = true;
        // Tall enough to draw the whole list.
        let size = egui::vec2(width, 60_000.0);
        let mut output = None;
        for _ in 0..3 {
            output = Some(ctx.run_test(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, size)),
                    ..Default::default()
                },
                |ui| {
                    egui::CentralPanel::default().show(ui, |ui| {
                        app.plain_view(ui, &plan, &mut rows, size.y);
                    });
                },
            ));
        }
        let tree = output.unwrap().platform_output.accesskit_update.unwrap();
        let mut drawn = HashMap::<&str, usize>::new();
        for (_, node) in &tree.nodes {
            if let Some(text) = node.value().or(node.label()) {
                *drawn.entry(text).or_default() += 1;
            }
        }
        let wrong: Vec<_> = expected
            .iter()
            .map(|label| (label, drawn.get(label.as_str()).copied().unwrap_or(0)))
            .filter(|(_, times)| *times != 1)
            .collect();
        assert!(wrong.is_empty(), "{width} wide: {wrong:?}");
    }
    app.runtime.shutdown();
}

#[test]
fn plain_view_virtualizes_hundreds_of_thousands_of_photos() {
    let temp = tempfile::tempdir().unwrap();
    let mut app =
        PhotoSortApp::with_runtime(Runtime::with_cache(|| {}, temp.path().join("cache")), None);
    app.root = Some("/library".into());
    let ctx = egui::Context::default();
    theme_install(&ctx);
    ctx.enable_accesskit();
    let plan = Plan {
        actions: (0..100_000)
            .map(|i| Action::Move {
                files: vec![(
                    source(&format!("{i}.jpg")),
                    Path::new("/library/Sorted").join(format!("{i}.jpg")),
                )],
            })
            .collect(),
        output_root: Some("/library".into()),
        ..Default::default()
    };
    let mut rows = Rows::default();
    rows.replace(Some(&plan), &[], &HashMap::new(), &HashSet::new());
    assert_eq!(rows.folders.len(), 1);
    assert_eq!(rows.folders[0].tally().photos, 100_000);
    let mut scroll = None;
    for at_end in [false, true] {
        // Past the end; the scroll area stops at the last row whatever the row height.
        let mut events = if at_end {
            wheel_past_end(scroll.take().unwrap())
        } else {
            Vec::new()
        };
        let mut output = None;
        for _ in 0..3 {
            output = Some(ctx.run_test(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(640.0, 500.0),
                    )),
                    events: std::mem::take(&mut events),
                    ..Default::default()
                },
                |ui| {
                    egui::CentralPanel::default().show(ui, |ui| {
                        let shown = app.plain_view(ui, &plan, &mut rows, 300.0);
                        assert!(shown.inner <= 8, "{} rendered pieces", shown.inner);
                        scroll = Some(shown.inner_rect);
                    });
                },
            ));
        }
        let tree = output.unwrap().platform_output.accesskit_update.unwrap();
        let expected = if at_end {
            "99999.jpg"
        } else {
            "100000 photos from library move to Sorted"
        };
        assert!(
            tree.nodes
                .iter()
                .any(|(_, n)| n.value().or(n.label()) == Some(expected)),
            "{expected}"
        );
        assert!(tree.nodes.len() < 100, "{} nodes", tree.nodes.len());
    }
    // Rows past the end were laid out once, never drawn.
    assert!(rows.layout.len() > 10_000);
    app.runtime.shutdown();
}

#[test]
fn review_virtualization_reaches_last_file_without_materializing_other_rows() {
    let ctx = egui::Context::default();
    theme_install(&ctx);
    ctx.enable_accesskit();
    let mut plan = plan();
    plan.actions = vec![Action::Move {
        files: (0..100_000)
            .map(|i| {
                (
                    source(&format!("before-{i}.jpg")),
                    PathBuf::from(format!("/library/after-{i}.jpg")),
                )
            })
            .collect(),
    }];
    let mut index = Rows::default();
    index.replace(Some(&plan), &[], &HashMap::new(), &HashSet::new());
    assert_eq!(index.ends.len(), 1);
    let mut scroll = None;
    for at_end in [false, true] {
        // Past the end; the scroll area stops at the last row whatever the row height.
        let mut events = if at_end {
            wheel_past_end(scroll.take().unwrap())
        } else {
            Vec::new()
        };
        let mut output = None;
        for _ in 0..3 {
            output = Some(ctx.run_test(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(640.0, 500.0),
                    )),
                    events: std::mem::take(&mut events),
                    ..Default::default()
                },
                |ui| {
                    egui::CentralPanel::default().show(ui, |ui| {
                        let shown =
                            file_rows(ui, &plan, &index, Some(Path::new("/library")), 220.0);
                        assert!(shown.inner <= 6, "{} rendered rows", shown.inner);
                        scroll = Some(shown.inner_rect);
                    });
                },
            ));
        }
        let tree = output.unwrap().platform_output.accesskit_update.unwrap();
        let expected = if at_end {
            "To    after-99999.jpg"
        } else {
            "To    after-0.jpg"
        };
        assert!(
            tree.nodes.iter().any(|(_, n)| n.value() == Some(expected)),
            "{expected}"
        );
        assert!(
            tree.nodes.len() < 100,
            "virtualization emitted {} nodes",
            tree.nodes.len()
        );
    }
}

#[test]
fn shared_review_exposes_names_and_keeps_apply_visible_in_compact_and_retry_views() {
    let temp = tempfile::tempdir().unwrap();
    let mut app =
        PhotoSortApp::with_runtime(Runtime::with_cache(|| {}, temp.path().join("cache")), None);
    app.root = Some("/library".into());
    app.set_review_plan(Some(plan()));
    app.plan_open = true;
    let ctx = egui::Context::default();
    theme_install(&ctx);
    ctx.enable_accesskit();
    for step in Step::ALL {
        app.step = step;
        for retry in [false, true] {
            app.retry_plan = retry.then(plan);
            let mut reviewed = plan();
            if retry {
                reviewed.actions[0] = Action::FinishMove {
                    files: vec![(source("sample.ARW"), "/library/keepers.ARW".into())],
                };
            }
            app.set_review_plan(Some(reviewed));
            app.recovery_ticket = retry.then(|| crate::core::operations::recovery::Ticket {
                journal: "test".into(),
                fingerprint: Default::default(),
            });
            app.after_apply = retry.then_some(Destination::Close);
            app.error = retry.then(|| "A file changed since review. ".repeat(500));
            for size in [
                egui::vec2(600.0, 500.0),
                egui::vec2(640.0, 600.0),
                egui::vec2(1280.0, 800.0),
            ] {
                let mut output = None;
                for _ in 0..3 {
                    output = Some(ctx.run_test(
                        egui::RawInput {
                            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, size)),
                            ..Default::default()
                        },
                        |ui| {
                            let ctx = &ui.ctx().clone();
                            app.plan_review_dialog(ctx)
                        },
                    ));
                }
                let tree = output.unwrap().platform_output.accesskit_update.unwrap();
                // Retries open every file operation; a first review shows photos.
                let going = format!("Going to the {TRASH}");
                let names: &[&str] = if retry {
                    &["From  sample.ARW", "To    keepers.ARW"]
                } else {
                    &[going.as_str(), "rejected.jpg, with rejected.xmp"]
                };
                if retry {
                    assert!(tree.nodes.iter().any(|(_, n)| {
                        n.value()
                            .is_some_and(|text| text.contains("Finish staged move"))
                    }));
                }
                for name in names {
                    assert!(
                        tree.nodes
                            .iter()
                            .any(|(_, n)| n.value().or(n.label()) == Some(name)),
                        "missing visible {name}"
                    );
                }
                for label in [
                    if retry { "Save plan and quit" } else { "Back" },
                    if retry {
                        "Retry unfinished changes"
                    } else {
                        "Apply all changes"
                    },
                ] {
                    let n = tree
                        .nodes
                        .iter()
                        .find(|(_, n)| n.label() == Some(label))
                        .expect(label);
                    let bounds = n.1.bounds().unwrap();
                    assert!(
                        bounds.y0 >= 0.0
                            && bounds.y1 <= f64::from(size.y)
                            && bounds.x0 >= 0.0
                            && bounds.x1 <= f64::from(size.x),
                        "{step:?} {size:?} retry={retry}: {label} {bounds:?}"
                    );
                }
                // Plan paths outside the library have no thumbnails to load.
                assert!(
                    app.requested.is_empty()
                        && app.analysis_run.is_none()
                        && app.rotation_run.is_none()
                );
                assert_eq!(app.stats.decodes, 0);
                assert!(app.decisions.is_empty());
            }
        }
    }
    app.runtime.shutdown();
}

#[test]
fn review_names_lossless_pixel_rotations() {
    use crate::core::metadata::WriteTarget;
    let temp = tempfile::tempdir().unwrap();
    let mut app =
        PhotoSortApp::with_runtime(Runtime::with_cache(|| {}, temp.path().join("cache")), None);
    app.root = Some("/library".into());
    app.set_review_plan(Some(Plan {
        actions: vec![Action::Metadata {
            source: source("scan.bmp"),
            sidecar_before: None,
            target: WriteTarget::Pixels,
            rating: None,
            orientation: Some(6),
            also_for: Vec::new(),
            turns: Vec::new(),
        }],
        ..Default::default()
    }));
    app.plan_open = true;
    let ctx = egui::Context::default();
    theme_install(&ctx);
    ctx.enable_accesskit();
    let texts = dialog_texts(&mut app, &ctx, egui::vec2(900.0, 700.0));
    for expected in [
        "You're about to rotate 1 photo.",
        "Rotating",
        "scan.bmp: Rotate right (re-saves the image)",
        "Rotate 1 photo",
    ] {
        assert!(texts.iter().any(|t| t == expected), "{expected}: {texts:?}");
    }
    app.runtime.shutdown();
}

/// A rotation reads "before → after": the photo as it is, then turned, and
/// its caption names the turn from how it looks now, not the tag it ends
/// with ("Set upright" for a photo tagged sideways reads "Rotate left").
#[test]
fn review_shows_rotations_before_and_after_named_by_the_turn() {
    let temp = tempfile::tempdir().unwrap();
    let mut app =
        PhotoSortApp::with_runtime(Runtime::with_cache(|| {}, temp.path().join("cache")), None);
    app.root = Some("/library".into());
    let metadata = |name: &str, orientation, rating| Action::Metadata {
        source: source(name),
        sidecar_before: None,
        target: crate::core::metadata::WriteTarget::Embedded,
        rating,
        orientation,
        also_for: Vec::new(),
        turns: Vec::new(),
    };
    for (name, orientation) in [("o1.jpg", 6), ("o6.jpg", 1)] {
        app.metadata.insert(
            MediaId::for_path(&Path::new("/library").join(name)),
            Metadata {
                orientation,
                ..Default::default()
            },
        );
    }
    app.set_review_plan(Some(Plan {
        actions: vec![
            metadata("o1.jpg", Some(1), None),
            metadata("o6.jpg", Some(6), Some(3)),
        ],
        ..Default::default()
    }));
    app.plan_open = true;
    let ctx = egui::Context::default();
    theme_install(&ctx);
    ctx.enable_accesskit();
    let texts = dialog_texts(&mut app, &ctx, egui::vec2(900.0, 700.0));
    // A photo rotated and rated is in both sections, each saying its part.
    for expected in ["o1.jpg: Rotate left", "o6.jpg: Rotate right", "o6.jpg: ★★★"] {
        assert!(texts.iter().any(|t| t == expected), "{expected}: {texts:?}");
    }
    assert!(
        !texts.iter().any(|t| t.contains("Set upright")),
        "{texts:?}"
    );
    // Under each photo: its name, as in the Trash list, with the turn after
    // it or the stars before it.
    let output = ctx.run_test(
        egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(900.0, 700.0),
            )),
            ..Default::default()
        },
        |ui| {
            let ctx = &ui.ctx().clone();
            app.plan_review_dialog(ctx)
        },
    );
    let painted = super::super::review_card::painted_text(&output);
    for expected in [
        "o1.jpg · Rotate left",
        "o6.jpg · Rotate right",
        "★★★ · o6.jpg",
    ] {
        assert!(painted.contains(expected), "{expected}: {painted}");
    }
    assert_eq!(app.plan_rows.slot(List::Rotate), PAIR);
    // A rating's caption has the room of a pair, so its name is not cut.
    assert_eq!(app.plan_rows.slot(List::Rate), PAIR);
    assert_eq!(app.plan_rows.slot(List::Trash), TILE.x);
    // A mirror or an unknown orientation is still named, without a pair.
    assert_eq!(turns_between(2, 7), Some(1));
    assert_eq!(turns_between(1, 2), None);
    app.runtime.shutdown();
}

/// The Review step lists Organize's renames with the choices staged in the
/// other steps, and one Apply applies the moves, then plans and applies the
/// staged choices for the moved files without a second review.
#[test]
fn one_review_applies_moves_then_staged_choices_without_a_second_review() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().canonicalize().unwrap();
    std::fs::create_dir_all(root.join("Before")).unwrap();
    for name in ["a.jpg", "c.jpg", "d.jpg"] {
        std::fs::copy(
            Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/samples/jpg_sample.jpg"),
            root.join("Before").join(name),
        )
        .unwrap();
    }
    // The marked photo's sidecar, listed with its mark.
    std::fs::write(root.join("Before/d.xmp"), "<x:xmpmeta/>").unwrap();
    let catalog = crate::core::catalog::Catalog::scan(&root, || false, |_| {}).unwrap();
    let mut app = PhotoSortApp::with_runtime(Runtime::with_cache(|| {}, root.join("cache")), None);
    app.root = Some(root.clone());
    app.output = root.display().to_string();
    app.media = catalog.media.clone();
    app.catalog = Some(Arc::new(catalog));
    app.index = app
        .media
        .iter()
        .enumerate()
        .map(|(i, m)| (m.id, i))
        .collect();
    let id = |app: &PhotoSortApp, name: &str| {
        app.media
            .iter()
            .find(|m| m.path.ends_with(name))
            .unwrap()
            .id
    };
    let (a, c, d) = (id(&app, "a.jpg"), id(&app, "c.jpg"), id(&app, "d.jpg"));
    // Renames in Organize, a rating and a Trash mark in Cull and a turn in
    // Fix Rotation.
    app.step = Step::Organize;
    app.file_names.insert(a, "b".into());
    app.file_names.insert(d, "e".into());
    app.switch_step(Step::Cull);
    app.rating(a, 3);
    app.reject(d);
    app.switch_step(Step::Rotation);
    crate::core::rotation::set_turns(&mut app.decisions, c, 1);
    app.changed_item(c);
    // The photo that is renamed and marked for Trash counts once.
    assert_eq!(app.staged_change_count(), 4);
    let settle = |app: &mut PhotoSortApp| {
        let until = std::time::Instant::now() + crate::test_support::worker_patience();
        loop {
            let expired = std::time::Instant::now() >= until;
            app.poll(&egui::Context::default());
            app.refresh_review();
            if !app.busy && !app.scanning && app.metadata_run.is_none() && !app.review_stale {
                break;
            }
            assert!(!expired, "worker did not finish");
            std::thread::sleep(Duration::from_millis(5));
        }
    };
    // Shift+Enter, the bar's button and the footer tab all lead here.
    app.review_changes();
    assert_eq!(app.step, Step::Review);
    settle(&mut app);
    assert!(!app.plan_open && app.error.is_none(), "{:?}", app.error);
    assert_eq!(
        (
            app.plan_rows.ratings.len(),
            app.plan_rows.rotations.len(),
            app.plan_rows.trash.len()
        ),
        (1, 1, 1)
    );
    // The moves are planned first; the Trash mark waits for the moved file.
    assert!(
        app.plan
            .as_ref()
            .unwrap()
            .actions
            .iter()
            .all(|a| !matches!(a, Action::Trash { .. } | Action::TrashDirectory(_)))
    );
    assert_eq!(
        app.review_sentence(app.plan.as_ref().unwrap(), &app.plan_rows),
        format!(
            "You're about to rename 1 photo, change the rating or rotation of 2 photos and send 1 photo (2 files) to the {TRASH}."
        )
    );
    assert_eq!(app.plan_rows.apply_label(), "Apply all changes");
    assert_eq!(named_with(&app, d), ["d.xmp"]);
    // Nothing has changed on disk while the changes are only listed.
    assert!(root.join("Before/a.jpg").is_file() && root.join("Before/d.jpg").is_file());
    app.apply_review();
    // The moves are applied: the listed choices follow the moved files.
    let until = std::time::Instant::now() + crate::test_support::worker_patience();
    while !app
        .review_after_moves
        .as_ref()
        .is_some_and(|chain| chain.root.is_some())
    {
        assert!(std::time::Instant::now() < until, "moves did not finish");
        app.poll(&egui::Context::default());
        std::thread::sleep(Duration::from_millis(5));
    }
    let moved = MediaId::for_path(&root.join("Before/e.jpg"));
    // What the moves finished is kept for the result of the whole Apply:
    // one photo renamed. The other was renamed on its way to the Trash and
    // counts there, once, as the list counted it.
    assert_eq!(app.applied_before, 1);
    let chain = app.review_after_moves.as_mut().unwrap();
    assert!(chain.decisions[&moved].rejected && !chain.decisions.contains_key(&d));
    // Only the sidecar the mark listed may follow it, under its new name.
    assert_eq!(
        chain.followers,
        HashSet::from([MediaId::for_path(&root.join("Before/e.xmp"))])
    );
    assert_eq!(
        chain.decisions[&MediaId::for_path(&root.join("Before/b.jpg"))].rating,
        Some(3)
    );
    // Kept out of the computer's Trash: the chain applies only what it holds.
    chain.decisions.remove(&moved);
    settle(&mut app);
    assert!(app.error.is_none(), "{:?}", app.error);
    assert!(app.retry_plan.is_none() && !app.plan_open && !app.apply_planned);
    assert_eq!(app.applied_before, 0, "added to the second half's count");
    // Each apply journals on its own; a finished chain leaves none behind.
    assert!(app.recovery_ticket.is_none());
    assert!(root.join("Before/b.jpg").exists() && root.join("Before/e.jpg").exists());
    // The rating and the turn were applied too: only the mark taken out of
    // the chain is left staged, and the page says what was done.
    assert!(
        app.decisions
            .iter()
            .all(|(id, d)| d.is_empty() || (*id == moved && d.rejected)),
        "{:?}",
        app.decisions
    );
    assert_eq!(app.step, Step::Review);
    assert_eq!(app.staged_change_count(), 1);
    let outcome = app.review_outcome.as_ref().unwrap();
    assert_eq!(
        outcome.sentence(),
        format!(
            "Renamed 1 photo, rotated 1 photo, rated 1 photo and sent 1 photo (2 files) to the {TRASH}."
        )
    );
    assert!(outcome.done && outcome.left_behind.is_none() && outcome.kept_folders.is_empty());
    app.runtime.shutdown();
}
#[test]
fn destination_editor_virtualizes_large_plans_and_keeps_compact_controls_visible() {
    let temp = tempfile::tempdir().unwrap();
    let mut app =
        PhotoSortApp::with_runtime(Runtime::with_cache(|| {}, temp.path().join("cache")), None);
    app.root = Some("/library".into());
    let mut plan = plan();
    plan.actions = (0..100_000)
        .map(|i| Action::Move {
            files: vec![(
                source(&format!("{i}.jpg")),
                Path::new("/library/Sorted").join(format!("{i}.jpg")),
            )],
        })
        .collect();
    app.retry_plan = Some(plan.clone());
    app.recovery_ticket = Some(crate::core::operations::recovery::Ticket {
        journal: "test".into(),
        fingerprint: Default::default(),
    });
    app.set_review_plan(Some(plan));
    app.plan_open = true;
    app.begin_destination_edit();
    app.retry_edit.as_mut().unwrap().error = Some("A source changed. ".repeat(100));
    app.retry_edit.as_mut().unwrap().stem = "Reviewed name".into();
    let ctx = egui::Context::default();
    theme_install(&ctx);
    ctx.enable_accesskit();
    for size in [egui::vec2(600., 500.), egui::vec2(1280., 800.)] {
        let mut output = None;
        for _ in 0..3 {
            output = Some(ctx.run_test(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, size)),
                    ..Default::default()
                },
                |ui| {
                    let ctx = &ui.ctx().clone();
                    app.plan_review_dialog(ctx)
                },
            ));
        }
        let tree = output.unwrap().platform_output.accesskit_update.unwrap();
        for label in ["Cancel", "Save destination"] {
            let bounds = tree
                .nodes
                .iter()
                .find(|(_, n)| n.label() == Some(label))
                .unwrap()
                .1
                .bounds()
                .unwrap();
            assert!(
                bounds.y0 >= 0.
                    && bounds.y1 <= f64::from(size.y)
                    && bounds.x0 >= 0.
                    && bounds.x1 <= f64::from(size.x),
                "{label}: {bounds:?}"
            );
        }
        assert!(tree.nodes.len() < 100);
    }
    assert_eq!(app.stats.decodes, 0);
    app.set_review_plan(None);
    assert!(app.retry_edit.is_none() && app.plan_rows.movable.is_empty());
    app.runtime.shutdown();
}

#[test]
fn card_sentences_name_one_source_or_count_several() {
    let temp = tempfile::tempdir().unwrap();
    let mut app =
        PhotoSortApp::with_runtime(Runtime::with_cache(|| {}, temp.path().join("cache")), None);
    app.root = Some("/library".into());
    let mut plan = organize_plan();
    // Only the group-6 photos: one source folder.
    plan.actions.remove(2);
    app.set_review_plan(Some(plan));
    let rows = &app.plan_rows;
    assert_eq!(
        app.card_sentence(app.plan.as_ref().unwrap(), &rows.folders[0]),
        "2 photos from 2025-10-25 / group-6 move to h (in 2025-10-25 / group-2)"
    );
    // One source is named by the sentence, so the card has no source heading.
    assert!(rows.layout.is_empty());
    app.plan_rows.lay_out(800.0);
    assert!(
        !app.plan_rows
            .layout
            .iter()
            .any(|p| matches!(p.block, Block::SourceHead(..)))
    );
    // Organized into another folder, where each folder keeps its name: the
    // destination is named after that folder, not "from Big move to Big".
    let to = |name: &str| Path::new("/sorted").join(name);
    app.set_review_plan(Some(Plan {
        actions: ["Big/a.jpg", "Big/b.jpg", "c.jpg"]
            .into_iter()
            .map(|name| Action::Move {
                files: vec![(source(name), to(name))],
            })
            .collect(),
        output_root: Some("/sorted".into()),
        ..Default::default()
    }));
    let sentences: Vec<String> = app
        .plan_rows
        .folders
        .iter()
        .map(|folder| app.card_sentence(app.plan.as_ref().unwrap(), folder))
        .collect();
    assert_eq!(
        sentences,
        [
            "1 photo from library moves to sorted",
            "2 photos from Big move to sorted / Big"
        ]
    );
    app.runtime.shutdown();
}

/// The Review step lists the changes made in several steps by what happens
/// to the photos, and each photo's Undo takes back its change alone. A
/// section with more than one photo also has an Undo all, for that section
/// only.
#[test]
fn the_review_step_lists_changes_from_every_step_and_undoes_one_or_a_whole_section() {
    use super::super::compact_cull_tests::{click_label, fixture, frame, rendered};
    let (_temp, mut app) = fixture();
    app.output = app.root.as_ref().unwrap().display().to_string();
    let ids: Vec<MediaId> = app.media.iter().map(|m| m.id).collect();
    let name = |i: usize| app.media[i].name();
    let names: Vec<String> = (1..5).map(name).collect();
    // Cull: a Trash mark and two ratings.
    app.stage_manual([ids[1]], crate::core::decisions::Change::Trash(true));
    app.rating(ids[2], 4);
    app.rating(ids[4], 2);
    // Organize: a new name. Fix Rotation: two turns, one on a rated photo.
    app.switch_step(Step::Organize);
    app.file_names.insert(ids[3], "Keeper".into());
    app.switch_step(Step::Rotation);
    for id in [ids[4], ids[6]] {
        crate::core::rotation::set_turns(&mut app.decisions, id, 1);
        app.changed_item(id);
    }
    let ctx = egui::Context::default();
    theme_install(&ctx);
    ctx.enable_accesskit();
    let size = egui::vec2(1440.0, 900.0);
    let list = |app: &mut PhotoSortApp| {
        let until = std::time::Instant::now() + crate::test_support::worker_patience();
        loop {
            frame(app, &ctx, size, Vec::new());
            if !app.busy && !app.review_stale {
                break;
            }
            assert!(std::time::Instant::now() < until, "the list did not come");
            std::thread::sleep(Duration::from_millis(5));
        }
        rendered(app, &ctx, size)
    };
    app.switch_step(Step::Review);
    let nodes = list(&mut app);
    let has = |nodes: &[(String, egui::Rect)], label: &str| nodes.iter().any(|(l, _)| l == label);
    for label in [
        &format!(
            "You're about to rename 1 photo, change the rating or rotation of 3 photos and send 1 photo (2 files) to the {TRASH}."
        ),
        "Apply all changes",
        &format!("Keep {}", names[0]),
        &format!("Don't change the rating of {}", names[1]),
        &format!("Leave {} where it is", names[2]),
        &format!("Don't rotate {}", names[3]),
    ] {
        assert!(
            has(&nodes, label),
            "{label}: {:?}",
            nodes.iter().map(|n| &n.0).collect::<Vec<_>>()
        );
    }
    assert!(!app.plan_open);
    // Undo sits on the photo it is for; on a turned one, on the photo after.
    let left = |label: &str| {
        let node = nodes.iter().find(|(l, _)| l == label);
        node.unwrap_or_else(|| panic!("{label}: {nodes:?}"))
            .1
            .left()
    };
    for (photo, undo, from) in [
        (
            format!("{}: ★★★★", names[1]),
            format!("Don't change the rating of {}", names[1]),
            0.0,
        ),
        (
            format!("{}: Rotate right", names[3]),
            format!("Don't rotate {}", names[3]),
            TILE.x + ARROW,
        ),
    ] {
        let offset = left(&undo) - left(&photo) - from;
        assert!((0.0..TILE.x).contains(&offset), "{undo}: {offset}");
    }
    // Rotating and Rating each list two photos; the one Trash mark and the
    // one rename have their own Undo only. A link and its text are both
    // named: one per row.
    let undo_all = |nodes: &[(String, egui::Rect)]| {
        nodes
            .iter()
            .filter(|(label, _)| label.ends_with("Undo all"))
            .map(|(_, rect)| rect.center().y.round() as i32)
            .collect::<std::collections::BTreeSet<_>>()
            .len()
    };
    assert_eq!(undo_all(&nodes), 2);
    // Undo on one photo: only its Trash mark goes.
    click_label(&mut app, &ctx, size, &format!("Keep {}", names[0]));
    assert!(!app.decision(ids[1]).rejected);
    assert_eq!(app.decision(ids[2]).rating, Some(4));
    // The list is made again without it at once, from the moves already
    // planned. Apply applies what is left once the file worker has said how
    // the ratings are saved.
    let planned = |app: &PhotoSortApp| app.plan.as_ref().map_or(0, |plan| plan.actions.len());
    assert!(!app.review_stale && planned(&app) > 0);
    listed(&mut app);
    frame(&mut app, &ctx, size, Vec::new());
    assert!(!app.review_stale && !app.busy && planned(&app) > 0);
    assert_eq!(
        app.review_listed,
        app.staged_choices().into_iter().collect::<HashMap<_, _>>()
    );
    assert!(!app.review_listed.contains_key(&ids[1]));
    let nodes = list(&mut app);
    assert!(!has(&nodes, &format!("Keep {}", names[0])));
    // Undo on a rename plans the folder changes again, without it.
    click_label(
        &mut app,
        &ctx,
        size,
        &format!("Leave {} where it is", names[2]),
    );
    let nodes = list(&mut app);
    assert!(app.file_names.is_empty());
    assert!(!has(&nodes, &format!("Leave {} where it is", names[2])));
    assert!(has(&nodes, &format!("Don't rotate {}", names[3])));
    assert_eq!(app.staged_change_count(), 3);
    assert_eq!(undo_all(&nodes), 2);
    // Undo all on Rotating takes back both turns at once, like each photo's
    // Undo: the rating on the turned photo and the Rating section stay.
    // Both turns are suggestions, and taken back by hand they stay taken
    // back when Fix Rotation's Accept all comes later.
    app.rotation_review
        .replace_suggestions(vec![(ids[4], 1), (ids[6], 1)]);
    let scrolled = app.plan_rows.generation;
    app.review_action = Some(ReviewAction::UndoAll(Section::Rotate));
    let nodes = list(&mut app);
    assert!(app.plan_rows.rotations.is_empty());
    app.accept_rotation_suggestions();
    assert!(
        [ids[4], ids[6]]
            .iter()
            .all(|id| app.decision(*id).turns % 4 == 0)
    );
    assert_eq!(app.decision(ids[4]).rating, Some(2));
    assert_eq!(app.decision(ids[2]).rating, Some(4));
    assert_eq!(app.plan_rows.ratings.len(), 2);
    assert!(!has(&nodes, &format!("Don't rotate {}", names[3])));
    assert_eq!(undo_all(&nodes), 1);
    assert_eq!(app.plan_rows.generation, scrolled);
    assert!(!app.review_stale && app.plan.is_some());
    // Two Trash marks, as a suggestion accepted elsewhere sets them: not by
    // hand yet. The Trash header gets its Undo all too.
    let marks = [ids[5], ids[7]];
    for id in marks {
        app.decisions.entry(id).or_default().rejected = true;
        app.changed_item(id);
    }
    let nodes = list(&mut app);
    assert_eq!(app.plan_rows.undoable(Section::Trash).len(), 2);
    assert_eq!(undo_all(&nodes), 2);
    // Undo all on Trash keeps both, as each photo's Keep would: both count
    // as decided by hand, and the ratings stay listed.
    app.review_action = Some(ReviewAction::UndoAll(Section::Trash));
    let nodes = list(&mut app);
    assert!(marks.iter().all(|id| !app.decision(*id).rejected));
    assert!(marks.iter().all(|id| app.by_hand.contains(id)));
    assert!(app.plan_rows.trash.is_empty() && app.plan_rows.rotations.is_empty());
    assert_eq!(app.plan_rows.ratings.len(), 2);
    assert_eq!(app.decision(ids[4]).rating, Some(2));
    assert_eq!(app.decision(ids[2]).rating, Some(4));
    assert_eq!(undo_all(&nodes), 1);
    assert!(!app.review_stale && app.plan.is_some());
    // Nothing changed on disk.
    assert!(app.media.iter().all(|m| m.path.is_file()));
    app.runtime.shutdown();
}

/// The files the Trash tile of staged mark `id` names under it.
fn named_with(app: &PhotoSortApp, id: MediaId) -> Vec<String> {
    let plan = app.plan.as_ref().unwrap();
    app.plan_rows
        .trash
        .iter()
        .find(|item| matches!(item, Item::Staged { id: marked, .. } if *marked == id))
        .and_then(|item| app.thumb(plan, &app.plan_rows, *item, List::Trash))
        .map(|tile| tile.with)
        .unwrap_or_default()
}

/// A folder of `names` open on the Review step, its Trash a stand-in:
/// the folder, the stand-in Trash and the app.
fn raw_folder(names: &[&str]) -> (tempfile::TempDir, tempfile::TempDir, PhotoSortApp) {
    let dir = tempfile::tempdir().unwrap();
    for name in names {
        std::fs::write(dir.path().join(name), name).unwrap();
    }
    let catalog = crate::core::catalog::Catalog::scan(dir.path(), || false, |_| {}).unwrap();
    let trash = tempfile::tempdir().unwrap();
    crate::core::operations::trash_stand_in(&catalog.root, trash.path());
    let mut app = PhotoSortApp::with_runtime(crate::core::jobs::Runtime::new(|| {}), None);
    app.root = Some(catalog.root.clone());
    app.media = catalog.media.clone();
    app.index = app
        .media
        .iter()
        .enumerate()
        .map(|(i, m)| (m.id, i))
        .collect();
    app.catalog = Some(std::sync::Arc::new(catalog));
    app.step = Step::Review;
    (dir, trash, app)
}

/// The id of the file called `name` in `app`'s folder.
fn media_id(app: &PhotoSortApp, name: &str) -> MediaId {
    app.media
        .iter()
        .find(|m| m.name() == name)
        .map(|m| m.id)
        .unwrap()
}

/// Stars and turns changed while the "did not finish" card waits are listed
/// in Review once Retry has saved the ones it had.
#[test]
fn choices_changed_before_retry_are_listed_after_it() {
    use crate::core::decisions::Change;
    use crate::core::metadata::{self, WritePolicy};
    let names = ["IMG_1.CR2", "IMG_1.JPG", "IMG_2.JPG"];
    let (_dir, _trash, mut app) = raw_folder(&names);
    let [raw, jpeg, alone] = names.map(|name| media_id(&app, name));
    let root = app.root.clone().unwrap();
    let xmps = ["IMG_1", "IMG_2"].map(|name| root.join(name).with_extension("xmp"));
    for xmp in &xmps {
        metadata::write_xmp(xmp.clone(), Some(1), Some(1)).unwrap();
    }
    app.stage_manual([raw], Change::Rating(4));
    app.stage_manual([alone], Change::Rotate(1));
    let plan = crate::core::operations::decisions_plan_with_metadata(
        app.catalog.as_ref().unwrap(),
        &app.decisions,
        WritePolicy::SidecarOnly,
        |m| Ok(metadata::read(&m.path)),
        || false,
    )
    .unwrap();
    let settle = |app: &mut PhotoSortApp| {
        let until = std::time::Instant::now() + crate::test_support::worker_patience();
        while app.busy || app.scanning || (app.review_stale && app.retry_plan.is_none()) {
            assert!(std::time::Instant::now() < until, "worker did not finish");
            app.poll(&egui::Context::default());
            app.refresh_review();
            std::thread::sleep(Duration::from_millis(5));
        }
    };
    // Both XMP files are away, so nothing can be saved.
    let away = |xmp: &Path| xmp.with_extension("away");
    for xmp in &xmps {
        std::fs::rename(xmp, away(xmp)).unwrap();
    }
    app.set_review_plan(Some(plan));
    app.apply_reviewed_plan();
    settle(&mut app);
    assert_eq!(app.retry_plan.as_ref().unwrap().actions.len(), 2);
    app.stage_manual([jpeg], Change::Rating(5));
    app.stage_manual([alone], Change::Rotate(3));
    for xmp in &xmps {
        std::fs::rename(away(xmp), xmp).unwrap();
    }
    app.error = None;
    app.review_changes();
    app.apply_listed_plan();
    settle(&mut app);
    assert!(app.retry_plan.is_none() && app.error.is_none());
    assert_eq!(metadata::read(&root.join(names[1])).rating, 4);
    assert_eq!(metadata::read(&root.join(names[2])).orientation, 6);
    // The turn that was taken back before Retry is listed as a turn back.
    let left = |id| (app.decision(id).rating, app.decision(id).turns);
    assert_eq!(
        [raw, jpeg, alone].map(left),
        [(Some(5), 0), (Some(5), 0), (None, 3)]
    );
    let rows = &app.plan_rows;
    assert_eq!((rows.ratings.len(), rows.rotations.len()), (2, 1));
    app.runtime.shutdown();
}

/// The "did not finish" card counts both photos of one XMP file, also after a
/// restart, and a photo whose stars are only half saved once.
#[test]
fn unfinished_stars_are_counted_the_same_after_a_restart() {
    use crate::core::metadata::{WritePolicy, WriteTarget};
    use crate::core::operations::{self, Report, recovery};
    use review_step::Unfinished;
    let names = ["IMG_1.CR2", "IMG_1.JPG", "IMG_2.JPG"];
    let (dir, _trash, mut app) = raw_folder(&names);
    let all = names.map(|name| media_id(&app, name));
    app.stage_manual(all, crate::core::decisions::Change::Rating(4));
    let catalog = app.catalog.clone().unwrap();
    let mut plan = operations::decisions_plan_with_metadata(
        &catalog,
        &app.decisions,
        WritePolicy::SidecarOnly,
        |_| Ok(Default::default()),
        || false,
    )
    .unwrap();
    assert_eq!(plan.actions.len(), 2);
    let session = app.session_snapshot();
    let restored = |plan: &Plan| recovery::Restored {
        plan: plan.clone(),
        ticket: recovery::Ticket {
            journal: String::new(),
            fingerprint: crate::core::model::Fingerprint::read(&dir.path().join(names[0])).unwrap(),
        },
        errors: Vec::new(),
        uncertain: 0,
        rotation_only: false,
    };
    // After a restart the plan is found before the photos are.
    let media = std::mem::take(&mut app.media);
    app.decisions = Default::default();
    app.restore_operations(restored(&plan));
    app.media = media;
    let ctx = egui::Context::default();
    let _ = app.handle_event(&ctx, Event::Opened(catalog, session, Default::default()));
    let left = |app: &PhotoSortApp| app.unfinished().unwrap();
    let expected = Unfinished {
        finished: None,
        left: 3,
    };
    assert_eq!(left(&app), expected);
    app.set_review_plan(Some(plan.clone()));
    assert_eq!(app.plan_rows.total(), 3, "the list says the same");
    // The XMP file of IMG_2 is written, the stars inside it are not.
    let done = plan.actions.pop().unwrap();
    let mut inside = done.clone();
    let Action::Metadata { target, .. } = &mut inside else {
        panic!("{inside:?}");
    };
    *target = WriteTarget::AlsoEmbedded;
    plan.actions.push(inside);
    app.root = None;
    let report = Report {
        completed: vec![done],
        remaining: plan,
        ..Default::default()
    };
    let _ = app.handle_event(&ctx, Event::Applied(report));
    let expected = Unfinished {
        finished: Some(0),
        left: 3,
    };
    assert_eq!(left(&app), expected);
    app.runtime.shutdown();
}

/// Only marked files go to the Trash: the RAW beside a marked JPEG stays,
/// with the XMP the two share, until it is marked as well.
#[test]
fn a_marked_jpeg_leaves_its_raw_and_their_xmp_until_the_raw_is_marked_too() {
    // Both sidecar spellings: "IMG_1.xmp" is shared, the others name one file.
    let (dir, trash, mut app) = raw_folder(&[
        "IMG_1.JPG",
        "IMG_1.CR2",
        "IMG_1.xmp",
        "IMG_1.JPG.xmp",
        "IMG_1.CR2.xmp",
    ]);
    let (jpeg, raw) = (media_id(&app, "IMG_1.JPG"), media_id(&app, "IMG_1.CR2"));
    app.decisions.entry(jpeg).or_default().rejected = true;
    app.list_review(Plan::default());
    listed(&mut app);
    assert_eq!(named_with(&app, jpeg), ["IMG_1.JPG.xmp"]);
    // Both marked: every file goes, each named once.
    app.decisions.entry(raw).or_default().rejected = true;
    app.list_review(Plan::default());
    listed(&mut app);
    let mut named = [named_with(&app, jpeg), named_with(&app, raw)].concat();
    named.sort();
    assert_eq!(named, ["IMG_1.CR2.xmp", "IMG_1.JPG.xmp", "IMG_1.xmp"]);
    assert_eq!(
        app.plan_rows.apply_label(),
        format!("Move 2 photos (5 files) to the {TRASH}")
    );
    // Undo on the RAW keeps it, and the XMP they share with it.
    let undo = app
        .plan_rows
        .trash
        .iter()
        .find(|item| matches!(item, Item::Staged { id, .. } if *id == raw));
    app.undo_review_item(List::Trash, *undo.unwrap());
    listed(&mut app);
    app.review_stale = false;
    app.list_review(Plan::default());
    listed(&mut app);
    assert_eq!(named_with(&app, jpeg), ["IMG_1.JPG.xmp"]);
    app.apply_review();
    assert_eq!(
        app.review_outcome.as_ref().map(|o| o.sentence()).as_deref(),
        Some(format!("Sent 1 photo (2 files) to the {TRASH}.").as_str())
    );
    listed(&mut app);
    let mut left: Vec<String> = std::fs::read_dir(dir.path())
        .unwrap()
        .flatten()
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .collect();
    left.sort();
    assert_eq!(left, ["IMG_1.CR2", "IMG_1.CR2.xmp", "IMG_1.xmp"]);
    assert_eq!(walk_count(trash.path()), 2);
    app.runtime.shutdown();
}

/// A Trash mark taken back while the "did not finish" card waits: Retry does
/// not list the photo and leaves it, the XMP files it uses and the folder it
/// is in. With no mark left, there is nothing to retry.
#[test]
fn a_mark_taken_back_before_retry_keeps_the_photo() {
    use crate::core::decisions::Change;
    let (dir, trash, mut app) = raw_folder(&[]);
    let root = app.root.clone().unwrap();
    let names = [
        "Pair/IMG_1.CR2",
        "Pair/IMG_1.CR2.xmp",
        "Pair/IMG_1.JPG",
        "Pair/IMG_1.JPG.xmp",
        "Pair/IMG_1.xmp",
        "Solo/IMG_2.JPG",
    ];
    for name in names {
        std::fs::create_dir_all(root.join(name).parent().unwrap()).unwrap();
        std::fs::write(root.join(name), name).unwrap();
    }
    let settle = |app: &mut PhotoSortApp| {
        let until = std::time::Instant::now() + crate::test_support::worker_patience();
        loop {
            app.poll(&egui::Context::default());
            app.refresh_review();
            if !app.busy && !app.scanning && (!app.review_stale || app.retry_plan.is_some()) {
                break;
            }
            assert!(std::time::Instant::now() < until, "worker did not finish");
            std::thread::sleep(Duration::from_millis(5));
        }
    };
    app.scan_folder(root.clone());
    settle(&mut app);
    let [raw, jpeg, solo] = ["IMG_1.CR2", "IMG_1.JPG", "IMG_2.JPG"].map(|n| media_id(&app, n));
    // The Trash takes nothing while a file is in its place.
    let stand_in = trash.path().to_path_buf();
    std::fs::remove_dir(&stand_in).unwrap();
    std::fs::write(&stand_in, "").unwrap();
    app.stage_manual([raw, jpeg, solo], Change::Trash(true));
    app.set_step(Step::Review);
    settle(&mut app);
    app.apply_review();
    settle(&mut app);
    // The RAW and the JPEG go in one step, for the XMP file they share.
    assert_eq!(app.unfinished().map(|u| u.left), Some(2));

    app.stage_manual([raw, solo], Change::Trash(false));
    assert_eq!(app.unfinished().map(|u| u.left), Some(1));
    // Marked again: it is part of what is left again.
    app.stage_manual([solo], Change::Trash(true));
    assert_eq!(app.unfinished().map(|u| u.left), Some(2));
    app.stage_manual([solo], Change::Trash(false));
    app.review_changes();
    let going: Vec<_> = (app.plan.iter().flat_map(|plan| &plan.actions))
        .flat_map(Action::sources)
        .collect();
    assert_eq!(going, [root.join(names[2]), root.join(names[3])]);
    // Neither folder is left empty now, so none is to be removed.
    assert_eq!(app.plan.as_ref().unwrap().actions.len(), 1);
    // The Trash still refuses it: what is left is saved without the others,
    // also without one marked again after the list was made.
    app.decisions.entry(solo).or_default().rejected = true;
    app.apply_listed_plan();
    settle(&mut app);
    assert_eq!(app.unfinished().map(|u| u.left), Some(1));
    app.stage_manual([solo], Change::Trash(false));
    std::fs::remove_file(&stand_in).unwrap();
    std::fs::create_dir(&stand_in).unwrap();
    app.review_changes();
    app.apply_listed_plan();
    settle(&mut app);
    assert!(app.retry_plan.is_none() && app.error.is_none());
    let there = names.map(|name| root.join(name).exists());
    assert_eq!(there, [true, true, false, false, true, true]);
    assert_eq!(walk_count(&stand_in), 2);

    // The only mark of an Apply that did not finish: nothing is left of it.
    std::fs::remove_dir_all(&stand_in).unwrap();
    std::fs::write(&stand_in, "").unwrap();
    app.stage_manual([solo], Change::Trash(true));
    settle(&mut app);
    app.apply_review();
    settle(&mut app);
    assert!(app.recovery_ticket.is_some());
    app.error = None;
    app.stage_manual([solo], Change::Trash(false));
    settle(&mut app);
    settle(&mut app);
    assert!(app.retry_plan.is_none() && app.recovery_ticket.is_none());
    assert!(app.error.is_none() && app.plan_rows.is_empty() && !app.plan_open);
    std::fs::remove_file(&stand_in).unwrap();
    app.runtime.shutdown();
    drop(dir);
}

/// A RAW and its JPEG get stars and a turn in the XMP file they share, and
/// the JPEG is marked for the Trash, which refuses it. Unmarked, it has them
/// once: whether the XMP file was written before that or by the Retry.
#[test]
fn an_unmarked_jpeg_is_not_turned_again_with_its_raw() {
    use crate::core::{decisions::Change, metadata};
    for written_first in [true, false] {
        let names = ["IMG_1.CR2", "IMG_1.JPG"];
        let (_dir, trash, mut app) = raw_folder(&names);
        let root = app.root.clone().unwrap();
        let (xmp, away) = (root.join("IMG_1.xmp"), root.join("IMG_1.away"));
        metadata::write_xmp(xmp.clone(), Some(1), Some(1)).unwrap();
        let settle = |app: &mut PhotoSortApp| {
            let until = std::time::Instant::now() + crate::test_support::worker_patience();
            loop {
                app.poll(&egui::Context::default());
                app.refresh_review();
                if !app.busy && !app.scanning && (!app.review_stale || app.retry_plan.is_some()) {
                    break;
                }
                assert!(std::time::Instant::now() < until, "worker did not finish");
                std::thread::sleep(Duration::from_millis(5));
            }
        };
        app.scan_folder(root.clone());
        settle(&mut app);
        let both = names.map(|name| media_id(&app, name));
        let stand_in = trash.path().to_path_buf();
        std::fs::remove_dir(&stand_in).unwrap();
        std::fs::write(&stand_in, "").unwrap();
        app.stage_manual(both, Change::Rating(4));
        app.stage_manual(both, Change::Rotate(1));
        app.stage_manual([both[1]], Change::Trash(true));
        let plan = crate::core::operations::decisions_plan_with_metadata(
            app.catalog.as_ref().unwrap(),
            &app.decisions,
            metadata::WritePolicy::SidecarOnly,
            |m| Ok(metadata::read(&m.path)),
            || false,
        )
        .unwrap();
        // Without the XMP file the plan was made for, it is not written.
        if !written_first {
            std::fs::rename(&xmp, &away).unwrap();
        }
        app.set_review_plan(Some(plan));
        app.apply_reviewed_plan();
        settle(&mut app);
        assert!(app.retry_plan.is_some());
        assert!(app.decision(both[1]).rejected);
        app.error = None;
        app.stage_manual([both[1]], Change::Trash(false));
        if !written_first {
            std::fs::rename(&away, &xmp).unwrap();
            let left = app.unfinished().map(|u| u.left);
            app.review_changes();
            assert_eq!(left, Some(app.plan_rows.total()));
            app.apply_listed_plan();
            settle(&mut app);
        }
        settle(&mut app);
        assert!(app.retry_plan.is_none(), "{:?}", app.error);
        let staged = app.decisions.values().any(|d| !d.is_empty());
        assert!(!staged, "{:?}", app.decisions);
        for name in names {
            let read = metadata::read(&root.join(name));
            assert_eq!((read.rating, read.orientation), (4, 6), "{name}");
        }
        app.runtime.shutdown();
    }
}

/// A RAW and a JPEG of one name can read the same XMP file, so a change to
/// one changes the other. Its tile says so, and only when it is true.
#[test]
fn a_rating_or_turn_names_the_other_photo_it_also_changes() {
    use super::super::compact_cull_tests::rendered;
    let (dir, _trash, mut app) = raw_folder(&[
        "IMG_1.CR2",
        "IMG_1.JPG",
        "IMG_2.CR2",
        "IMG_2.JPG",
        "IMG_3.CR2",
        "IMG_3.JPG",
        "IMG_3.MOV",
        "IMG_4.CR2",
        "IMG_4.CR2.xmp",
        "IMG_4.JPG",
        "IMG_5.CR2",
        "IMG_5.JPG",
        "IMG_5.xmp",
        "IMG_6.CR2",
        "IMG_6.JPG",
        "IMG_7.CR2",
        "IMG_7.JPG",
        "IMG_7.JPG.xmp",
        "SCAN.BMP",
        "SCAN.JPG",
    ]);
    // Real JPEGs: they keep their stars inside themselves.
    for media in app.media.iter().filter(|m| m.kind == MediaKind::Photo) {
        image::RgbImage::new(8, 8).save(&media.path).unwrap();
    }
    // An XMP file with a turn in it turns every photo that reads it.
    let xmp = dir.path().join("IMG_5.xmp");
    std::fs::remove_file(&xmp).unwrap();
    crate::core::metadata::write_xmp(xmp, None, Some(1)).unwrap();
    let ids = |names: [&str; 2]| names.map(|name| media_id(&app, name));
    let [raw, jpeg] = ids(["IMG_3.CR2", "IMG_3.JPG"]);
    let [own_xmp, shared_xmp] = ids(["IMG_4.CR2", "IMG_5.JPG"]);
    let [beside_trash, trashed] = ids(["IMG_6.CR2", "IMG_6.JPG"]);
    let [embedded, beside_own] = ids(["IMG_2.JPG", "IMG_7.CR2"]);
    let first = media_id(&app, "IMG_1.CR2");
    let rated = [first, embedded, raw, own_xmp, beside_trash, beside_own];
    app.stage_manual(rated, crate::core::decisions::Change::Rating(4));
    for id in [first, jpeg, shared_xmp, beside_own] {
        crate::core::rotation::set_turns(&mut app.decisions, id, 1);
    }
    app.decisions.entry(trashed).or_default().rejected = true;
    app.review_stale = false;
    let also = |app: &PhotoSortApp, list: List, id: MediaId| {
        let mut items = app.plan_rows.items(list).iter();
        let item = items.find(|i| matches!(i, Item::Staged { id: listed, .. } if *listed == id));
        let plan = app.plan.as_ref().unwrap();
        app.thumb(plan, &app.plan_rows, *item.unwrap(), list)
            .unwrap()
            .also
    };
    app.list_review(Plan::default());
    listed(&mut app);
    for (list, id, expected) in [
        // Its JPEG has the same stars in this list, but no turn.
        (List::Rate, first, vec![]),
        (List::Rotate, first, vec!["IMG_1.JPG"]),
        (List::Rate, embedded, vec![]),
        // A video shows the stars too, but doesn't turn.
        (List::Rate, raw, vec!["IMG_3.MOV"]),
        (List::Rate, jpeg, vec!["IMG_3.MOV"]),
        // The turn stays inside the JPEG.
        (List::Rotate, jpeg, vec![]),
        (List::Rate, own_xmp, vec![]),
        (List::Rotate, shared_xmp, vec!["IMG_5.CR2"]),
        (List::Rate, beside_trash, vec![]),
        // IMG_7.JPG has an XMP file of its own, so the RAW gets one too.
        (List::Rotate, beside_own, vec![]),
    ] {
        assert_eq!(also(&app, list, id), expected, "{list:?} {id:?}");
    }
    let ctx = egui::Context::default();
    theme_install(&ctx);
    ctx.enable_accesskit();
    let nodes = rendered(&mut app, &ctx, egui::vec2(1440.0, 900.0));
    let spoken = "IMG_1.CR2: Rotate right, also changes IMG_1.JPG";
    assert!(nodes.iter().any(|(l, _)| l == spoken), "{nodes:?}");
    // Organize takes the JPEG to another folder first: they part.
    let from = app.root.clone().unwrap().join("IMG_1.JPG");
    let to = app.root.clone().unwrap().join("Apart").join("IMG_1.JPG");
    app.list_review(Plan {
        actions: vec![Action::Move {
            files: vec![(Source::capture(from).unwrap(), to)],
        }],
        ..Default::default()
    });
    listed(&mut app);
    assert!(also(&app, List::Rotate, first).is_empty());
    assert_eq!(also(&app, List::Rate, raw), ["IMG_3.MOV"]);
    // A turned scan is saved again only when no other file has its name,
    // here once the JPEG beside it has moved away.
    app.preferences.metadata_writes = crate::core::metadata::WritePolicy::EmbedOrRotatePixels;
    let scan = media_id(&app, "SCAN.BMP");
    crate::core::rotation::set_turns(&mut app.decisions, scan, 1);
    let from = app.root.clone().unwrap().join("SCAN.JPG");
    let to = app.root.clone().unwrap().join("Apart").join("SCAN.JPG");
    let apart = Action::Move {
        files: vec![(Source::capture(from).unwrap(), to)],
    };
    for (actions, resaved, beside) in [
        (vec![], false, vec!["SCAN.JPG"]),
        (vec![apart], true, vec![]),
    ] {
        app.list_review(Plan {
            actions,
            ..Default::default()
        });
        listed(&mut app);
        assert_eq!(app.plan_rows.writes.resaved.contains(&scan), resaved);
        assert_eq!(also(&app, List::Rotate, scan), beside);
    }
    // It joins a RAW that is already in another output folder.
    let output = tempfile::tempdir().unwrap();
    std::fs::write(output.path().join("IMG_2.CR2"), "raw").unwrap();
    std::fs::write(output.path().join("IMG_2.xmp"), "").unwrap();
    let from = app.media[app.index[&embedded]].path.clone();
    app.list_review(Plan {
        actions: vec![Action::Move {
            files: vec![(
                Source::capture(from).unwrap(),
                output.path().join("IMG_2.JPG"),
            )],
        }],
        ..Default::default()
    });
    listed(&mut app);
    assert_eq!(also(&app, List::Rate, embedded), ["IMG_2.CR2"]);
    app.runtime.shutdown();
    drop(dir);
}

/// Stars on a RAW or its JPEG count for both at once, also while one of them
/// is marked for the Trash, and Undo in Review takes back both.
#[test]
fn stars_on_a_raw_or_its_jpeg_count_for_both() {
    use crate::core::decisions::Change;
    // The HEIC reads the XMP file the others share, so it is one of them.
    let names = ["IMG_1.CR2", "IMG_1.HEIC", "IMG_1.JPG", "IMG_1.MOV"];
    let (_dir, _trash, mut app) = raw_folder(&[&names[..], &["IMG_2.JPG"]].concat());
    let [cr2, heic, jpeg, video] = names.map(|name| media_id(&app, name));
    let alone = media_id(&app, "IMG_2.JPG");
    let stars = |app: &PhotoSortApp| {
        [cr2, heic, jpeg, video, alone].map(|id| app.decisions.get(&id).and_then(|d| d.rating))
    };
    // The JPEG has 2 stars on disk: shown as it is until one is rated.
    app.metadata.entry(jpeg).or_default().rating = 2;
    assert_eq!([cr2, jpeg].map(|id| app.selected_rating(id)), [0, 2]);
    for (id, rating) in [(cr2, 4), (jpeg, 1), (heic, 0)] {
        app.rating(id, rating);
        assert_eq!(stars(&app)[..3], [Some(rating); 3]);
        assert_eq!([cr2, jpeg].map(|id| app.selected_rating(id)), [rating; 2]);
    }
    app.stage_manual([jpeg, alone], Change::Rating(5));
    let all = [Some(5), Some(5), Some(5), None, Some(5)];
    assert_eq!(stars(&app), all);
    // Keep RAW: the JPEG goes, the others keep the stars.
    app.stage_manual([jpeg], Change::Trash(true));
    for undone in [cr2, heic] {
        app.list_review(Plan::default());
        listed(&mut app);
        let item = |id: MediaId| {
            let mut items = app.plan_rows.ratings.iter().copied();
            items.find(|i| matches!(i, Item::Staged { id: listed, .. } if *listed == id))
        };
        assert!(item(cr2).is_some() && item(heic).is_some() && item(jpeg).is_none());
        app.undo_review_item(List::Rate, item(undone).unwrap());
        listed(&mut app);
        assert_eq!(stars(&app), [None, None, None, None, Some(5)]);
        assert!(app.decision(jpeg).rejected);
        app.rating(jpeg, 5);
        assert_eq!(stars(&app), all);
    }
    // Unmarked again, the JPEG still has the same stars.
    app.stage_manual([jpeg], Change::Trash(false));
    assert_eq!(stars(&app), all);
    app.runtime.shutdown();
}

/// Until the list says which other photos change, it can't be applied. A
/// check that is cancelled or fails takes the list away; an Undo starts a new
/// one and the old answer is dropped.
#[test]
fn a_list_that_was_not_fully_checked_is_never_left_to_apply() {
    let (dir, _trash, mut app) = raw_folder(&["IMG_1.CR2", "IMG_1.JPG", "IMG_2.CR2"]);
    let [first, second] = ["IMG_1.CR2", "IMG_2.CR2"].map(|name| media_id(&app, name));
    for id in [first, second] {
        app.decisions.entry(id).or_default().rating = Some(4);
    }
    for failed in [false, true] {
        app.review_stale = false;
        app.review_blocked = None;
        app.list_review(Plan::default());
        assert!(app.busy && app.review_targets);
        if failed {
            app.on_error("Grouping failed".into());
        } else {
            let stop = app.plan_stop.as_ref().unwrap();
            stop.store(true, std::sync::atomic::Ordering::Release);
        }
        listed(&mut app);
        app.error = None;
        // It stays so until the user asks for the list again.
        app.refresh_review();
        assert_eq!(app.review_blocked, Some(review_step::Blocked::Unchecked));
        assert!(app.plan.is_none() && !app.busy && !app.review_stale);
    }
    // "List again", cancelled while Organize's moves are still being planned:
    // with another output folder, every photo has one.
    app.output = dir.path().join("Sorted").display().to_string();
    app.review_stale = true;
    app.refresh_review();
    assert!(app.review_blocked.is_none() && app.busy && app.review_preview);
    let stop = app.plan_stop.as_ref().unwrap();
    stop.store(true, std::sync::atomic::Ordering::Release);
    listed(&mut app);
    app.refresh_review();
    assert_eq!(app.review_blocked, Some(review_step::Blocked::Unchecked));
    assert!(app.plan.is_none() && !app.busy);
    // "List again", with the photos staying where they are.
    app.output = app.root.as_ref().unwrap().display().to_string();
    app.review_stale = true;
    app.refresh_review();
    assert!(app.review_blocked.is_none() && app.plan.is_some());
    let old = app.plan_stop.clone().unwrap();
    let mut ratings = app.plan_rows.ratings.iter().copied();
    let undo = ratings.find(|i| matches!(i, Item::Staged { id, .. } if *id == second));
    app.undo_review_item(List::Rate, undo.unwrap());
    assert!(app.busy && app.review_targets && app.decision(second).rating.is_none());
    let stale = Some(Writes::default());
    app.on_writes_planned(&old, stale);
    assert!(app.busy, "the old answer is not taken for the new one");
    listed(&mut app);
    assert_eq!(app.plan_rows.also(List::Rate, first), ["IMG_1.JPG"]);
    app.runtime.shutdown();
}

/// Files anywhere under `dir`.
fn walk_count(dir: &std::path::Path) -> usize {
    std::fs::read_dir(dir).map_or(0, |entries| {
        entries
            .flatten()
            .map(|e| {
                if e.path().is_dir() {
                    walk_count(&e.path())
                } else {
                    1
                }
            })
            .sum()
    })
}

/// A photo marked for Trash that Organize also moves is listed once, under
/// Trash, with where it moves first. The RAW beside it is still listed as
/// moving. Keeping the photo lists it as an ordinary move again, from the
/// moves already planned.
#[test]
fn a_photo_that_moves_and_goes_to_the_trash_is_listed_once_under_trash() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().canonicalize().unwrap();
    std::fs::create_dir_all(root.join("Before")).unwrap();
    for name in ["IMG_1.JPG", "IMG_1.CR2", "IMG_1.xmp", "IMG_2.JPG"] {
        std::fs::write(root.join("Before").join(name), name).unwrap();
    }
    let catalog = crate::core::catalog::Catalog::scan(&root, || false, |_| {}).unwrap();
    let mut app = PhotoSortApp::with_runtime(Runtime::with_cache(|| {}, root.join("cache")), None);
    app.root = Some(root.clone());
    app.output = root.display().to_string();
    app.media = catalog.media.clone();
    app.catalog = Some(Arc::new(catalog));
    app.index = app
        .media
        .iter()
        .enumerate()
        .map(|(i, m)| (m.id, i))
        .collect();
    let id = |name: &str| MediaId::for_path(&root.join("Before").join(name));
    let (jpeg, raw, other) = (id("IMG_1.JPG"), id("IMG_1.CR2"), id("IMG_2.JPG"));
    app.step = Step::Organize;
    app.organize_drafts.insert(
        app.group_mode,
        crate::core::organize::Draft::new(HashMap::from([
            (jpeg, "Trips/Gone".to_owned()),
            (raw, "Trips/Gone".to_owned()),
            (other, "Kept".to_owned()),
        ])),
    );
    app.decisions.entry(jpeg).or_default().rejected = true;
    app.changed_item(jpeg);
    // Before the list is made the badge already counts as the list will:
    // the JPEG goes, its RAW and the other photo move.
    assert_eq!(app.staged_change_count(), 3);
    let settle = |app: &mut PhotoSortApp| {
        let until = std::time::Instant::now() + crate::test_support::worker_patience();
        loop {
            let expired = std::time::Instant::now() >= until;
            app.poll(&egui::Context::default());
            app.refresh_review();
            if !app.busy && !app.scanning && app.metadata_run.is_none() && !app.review_stale {
                break;
            }
            assert!(!expired, "worker did not finish");
            std::thread::sleep(Duration::from_millis(5));
        }
    };
    app.review_changes();
    settle(&mut app);
    assert!(app.error.is_none(), "{:?}", app.error);
    // What the Moving section shows: each photo's name and the files with it.
    let moving = |app: &PhotoSortApp| -> Vec<(String, String)> {
        let (plan, rows) = (app.plan.as_ref().unwrap(), &app.plan_rows);
        let mut shown = Vec::new();
        for (f, folder) in rows.folders.iter().enumerate() {
            for (g, (_, items)) in folder.groups.iter().enumerate() {
                for item in items {
                    let thumb = app.thumb(plan, rows, *item, List::Folder(f, g)).unwrap();
                    shown.push((thumb.file, thumb.extras));
                }
            }
        }
        shown
    };
    let sentence =
        |app: &PhotoSortApp| app.review_sentence(app.plan.as_ref().unwrap(), &app.plan_rows);
    // Once, under Trash. The RAW moves with the XMP the two share.
    let staying = [
        ("IMG_2.JPG".to_owned(), String::new()),
        ("IMG_1.CR2".to_owned(), "+ XMP".to_owned()),
    ];
    assert_eq!(moving(&app), staying);
    assert_eq!(app.plan_rows.total(), 3);
    assert_eq!(
        sentence(&app),
        format!("You're about to move 2 photos into 2 folders and send 1 photo to the {TRASH}.")
    );
    assert_eq!(app.plan_rows.apply_label(), "Apply all changes");
    let moves = app
        .plan
        .as_ref()
        .unwrap()
        .actions
        .iter()
        .filter(|action| matches!(action, Action::Move { .. }))
        .count();
    assert_eq!(moves, 2);
    let mark = app.plan_rows.trash[0];
    let tile = app
        .thumb(
            app.plan.as_ref().unwrap(),
            &app.plan_rows,
            mark,
            List::Trash,
        )
        .unwrap();
    assert_eq!(
        (
            tile.file.as_str(),
            tile.with.is_empty(),
            tile.first.as_str()
        ),
        ("IMG_1.JPG", true, "Gone")
    );
    assert!(
        tile.hover.ends_with("Moves to Trips / Gone first"),
        "{}",
        tile.hover
    );
    // Keep: an ordinary moving photo again, and nothing is planned again.
    // The list stays where it was scrolled to: it is the same scroll area.
    let scrolled = app.plan_rows.generation;
    app.undo_review_item(List::Trash, mark);
    assert_eq!(app.plan_rows.generation, scrolled);
    assert!(!app.busy && !app.review_stale && app.plan.is_some());
    assert!(app.plan_rows.trash.is_empty() && app.plan_rows.moves_first.is_empty());
    assert_eq!(
        moving(&app),
        [
            ("IMG_2.JPG".to_owned(), String::new()),
            ("IMG_1.JPG".to_owned(), "+ RAW, XMP".to_owned())
        ]
    );
    assert_eq!(
        sentence(&app),
        "You're about to move 2 photos into 2 folders."
    );
    assert_eq!(app.staged_change_count(), 2);
    app.runtime.shutdown();
}

/// With no move at all: Trash marks that take the last photos out of a
/// folder that was there before remove it too, and "Tidying up" names it
/// first. A folder left with only Finder's leftovers goes to the Trash with
/// them, a parent emptied by its only subfolder goes as well, and a folder
/// that keeps a notes file or another photo stays, like the library folder.
#[test]
fn trash_marks_alone_remove_the_folders_they_empty_and_the_list_names_them_first() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().canonicalize().unwrap();
    let trash = tempfile::tempdir().unwrap();
    crate::core::operations::trash_stand_in(&root, trash.path());
    for name in [
        "Solo/a.jpg",
        "Solo/a.CR2",
        "Solo/a.xmp",
        "Solo/.DS_Store",
        "Deep/Inner/b.jpg",
        "Notes/c.jpg",
        "Notes/notes.txt",
        "Mixed/d.jpg",
        "Mixed/e.jpg",
        "Roll/f.jpg",
        "Roll/Thumbs.db",
    ] {
        std::fs::create_dir_all(root.join(name).parent().unwrap()).unwrap();
        std::fs::write(root.join(name), name).unwrap();
    }
    let catalog = crate::core::catalog::Catalog::scan(&root, || false, |_| {}).unwrap();
    let mut app = PhotoSortApp::with_runtime(Runtime::with_cache(|| {}, root.join("cache")), None);
    app.root = Some(root.clone());
    app.output = root.display().to_string();
    app.media = catalog.media.clone();
    app.catalog = Some(Arc::new(catalog));
    app.index = app
        .media
        .iter()
        .enumerate()
        .map(|(i, m)| (m.id, i))
        .collect();
    app.step = Step::Cull;
    for name in [
        "Solo/a.jpg",
        "Solo/a.CR2",
        "Deep/Inner/b.jpg",
        "Notes/c.jpg",
        "Mixed/d.jpg",
        "Roll/f.jpg",
    ] {
        app.reject(MediaId::for_path(&root.join(name)));
    }
    let settle = |app: &mut PhotoSortApp| {
        let until = std::time::Instant::now() + crate::test_support::worker_patience();
        loop {
            let expired = std::time::Instant::now() >= until;
            app.poll(&egui::Context::default());
            app.refresh_review();
            if !app.busy && !app.scanning && app.metadata_run.is_none() && !app.review_stale {
                break;
            }
            assert!(!expired, "worker did not finish");
            std::thread::sleep(Duration::from_millis(5));
        }
    };
    // Before the changes are listed, the Review button and the step tabs
    // already count what the list will: the six photos, and the two folders
    // left with only a leftover file once they are gone. Solo's XMP goes
    // with its photos; Deep is only removed, and not counted.
    assert_eq!(app.staged_change_count(), 8);
    app.review_changes();
    settle(&mut app);
    assert!(app.error.is_none(), "{:?}", app.error);
    let plan = app.plan.as_ref().unwrap();
    assert!(plan.actions.is_empty(), "nothing moves");
    assert_eq!(
        cleanup_text(plan, &app.plan_rows, Some(&root), 3, false),
        format!(
            "Going to the {TRASH}: Roll, with Thumbs.db; Solo, with .DS_Store. Folders left empty are removed: Deep / Inner, Deep"
        )
    );
    // (An empty folder inside one that is removed is named too: no folder
    // goes without being listed.)
    // The folders that go to the Trash are counted, as the sentence says.
    assert_eq!(
        app.review_sentence(plan, &app.plan_rows),
        format!("You're about to send 6 photos (7 files) and 2 folders to the {TRASH}.")
    );
    assert_eq!(app.staged_change_count(), 8);
    // Nothing has changed on disk while the changes are only listed.
    assert!(root.join("Solo/a.jpg").is_file() && root.join("Deep/Inner").is_dir());
    // A file put into a listed folder before Apply keeps that folder.
    std::fs::write(root.join("Roll/keep.txt"), "keep me").unwrap();
    app.apply_review();
    settle(&mut app);
    assert!(app.error.is_none(), "{:?}", app.error);
    assert!(app.retry_plan.is_none() && !app.review_applying());
    // The result does not say the kept folder went, and says why it stayed.
    let outcome = app.review_outcome.as_ref().unwrap();
    assert_eq!(
        outcome.sentence(),
        format!("Sent 6 photos (7 files) and 1 folder to the {TRASH}.")
    );
    assert_eq!(
        review_step::kept_lines(&outcome.kept_folders),
        ["Roll was kept: it now holds keep.txt, which Review did not list."]
    );
    assert!(root.join("Roll/keep.txt").is_file() && root.join("Roll/Thumbs.db").is_file());
    assert!(!trash.path().join("Roll").exists());
    // What the list named is gone, and nothing else.
    assert!(!root.join("Solo").exists() && !root.join("Deep").exists());
    assert!(trash.path().join("Solo/.DS_Store").is_file());
    assert!(root.join("Notes/notes.txt").is_file());
    assert!(root.join("Mixed/e.jpg").is_file() && !root.join("Mixed/d.jpg").exists());
    assert!(root.is_dir());
    app.runtime.shutdown();
}

/// A photo renamed where it is leaves its folder as full as it was: the RAW
/// with its XMP files, a plain JPEG, one beside a photo that moves away and
/// one beside a photo marked for Trash. None of these folders is planned for
/// removal or named in "Tidying up", and all are there after Apply. A folder
/// whose only photo is renamed and marked for Trash does end up empty.
#[test]
fn a_folder_whose_photos_are_only_renamed_is_not_tidied_away() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().canonicalize().unwrap();
    let trash = tempfile::tempdir().unwrap();
    crate::core::operations::trash_stand_in(&root, trash.path());
    for name in [
        "raw/R1.ARW",
        "raw/R1.ARW.xmp",
        "raw/R1.xmp",
        "plain/P1.JPG",
        "mix/M1.JPG",
        "mix/M2.JPG",
        "marks/K1.JPG",
        "marks/K2.JPG",
        "both/B1.JPG",
        "gone/G1.JPG",
    ] {
        std::fs::create_dir_all(root.join(name).parent().unwrap()).unwrap();
        std::fs::write(root.join(name), name).unwrap();
    }
    let catalog = Arc::new(crate::core::catalog::Catalog::scan(&root, || false, |_| {}).unwrap());
    let mut app = PhotoSortApp::with_runtime(Runtime::with_cache(|| {}, root.join("cache")), None);
    app.root = Some(root.clone());
    app.output = root.display().to_string();
    app.media = catalog.media.clone();
    app.catalog = Some(catalog.clone());
    app.index = app
        .media
        .iter()
        .enumerate()
        .map(|(i, m)| (m.id, i))
        .collect();
    let id = |name: &str| MediaId::for_path(&root.join(name));
    app.step = Step::Organize;
    for (name, stem) in [
        ("raw/R1.ARW", "R1NEW"),
        ("plain/P1.JPG", "P1NEW"),
        ("mix/M1.JPG", "M1NEW"),
        ("marks/K1.JPG", "K1NEW"),
        ("both/B1.JPG", "B1NEW"),
    ] {
        crate::core::organize::set_file_name(
            &catalog,
            &mut app.file_names,
            id(name),
            stem,
            app.companions,
        )
        .unwrap();
    }
    app.organize_drafts.insert(
        app.group_mode,
        crate::core::organize::Draft::new(
            [("mix/M2.JPG", "plain"), ("gone/G1.JPG", "plain")]
                .into_iter()
                .map(|(name, folder)| (id(name), folder.to_owned()))
                .collect(),
        ),
    );
    let marked = [id("marks/K2.JPG"), id("both/B1.JPG")];
    for mark in marked {
        app.decisions.entry(mark).or_default().rejected = true;
    }
    app.changed_items(marked);
    let settle = |app: &mut PhotoSortApp| {
        let until = std::time::Instant::now() + crate::test_support::worker_patience();
        loop {
            let expired = std::time::Instant::now() >= until;
            app.poll(&egui::Context::default());
            app.refresh_review();
            if !app.busy && !app.scanning && app.metadata_run.is_none() && !app.review_stale {
                break;
            }
            assert!(!expired, "worker did not finish");
            std::thread::sleep(Duration::from_millis(5));
        }
    };
    app.review_changes();
    settle(&mut app);
    assert!(app.error.is_none(), "{:?}", app.error);
    let plan = app.plan.as_ref().unwrap();
    let removed: Vec<_> = plan
        .actions
        .iter()
        .filter_map(|action| match action {
            Action::RemoveEmptyDirectory { path, .. } => Some(path.clone()),
            _ => None,
        })
        .collect();
    assert_eq!(removed, [root.join("gone")]);
    assert_eq!(
        cleanup_text(plan, &app.plan_rows, Some(&root), 3, false),
        "Folders left empty are removed: gone, both"
    );
    app.apply_review();
    settle(&mut app);
    assert!(app.error.is_none(), "{:?}", app.error);
    assert!(app.retry_plan.is_none() && !app.review_applying());
    for kept in [
        "raw/R1NEW.ARW",
        "raw/R1NEW.ARW.xmp",
        "raw/R1NEW.xmp",
        "plain/P1NEW.JPG",
        "plain/M2.JPG",
        "plain/G1.JPG",
        "mix/M1NEW.JPG",
        "marks/K1NEW.JPG",
    ] {
        assert!(root.join(kept).is_file(), "{kept}");
    }
    assert!(!root.join("marks/K2.JPG").exists());
    assert!(!root.join("gone").exists() && !root.join("both").exists());
    app.runtime.shutdown();
}

/// The Review badge, the sentence and the Apply button say one number. A
/// JPEG that moves with its RAW and XMP is one photo, a notes
/// file that follows its renamed folder is a file and not a photo, and
/// "Tidying up" names only the folder that really ends up empty.
#[test]
fn the_review_badge_says_the_number_the_sentence_and_the_button_say() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().canonicalize().unwrap();
    for name in [
        "trip/EX_1.JPG",
        "trip/EX_2.JPG",
        "trip/EX_2.ARW",
        "trip/notes.txt",
        "raw/EXR_1.JPG",
        "raw/EXR_1.ARW",
        "raw/EXR_1.xmp",
        "raw/EXR_2.JPG",
        "raw/EXR_2.ARW",
        "raw/EXR_2.xmp",
    ] {
        std::fs::create_dir_all(root.join(name).parent().unwrap()).unwrap();
        std::fs::write(root.join(name), name).unwrap();
    }
    let catalog = crate::core::catalog::Catalog::scan(&root, || false, |_| {}).unwrap();
    let mut app = PhotoSortApp::with_runtime(Runtime::with_cache(|| {}, root.join("cache")), None);
    app.root = Some(root.clone());
    app.output = root.display().to_string();
    app.media = catalog.media.clone();
    app.catalog = Some(Arc::new(catalog));
    app.index = app
        .media
        .iter()
        .enumerate()
        .map(|(i, m)| (m.id, i))
        .collect();
    let id = |name: &str| MediaId::for_path(&root.join(name));
    // "trip" is renamed "trip2" with everything in it, one photo is dragged
    // there with its RAW, and the other photo of "raw" and its RAW are
    // marked for Trash.
    app.step = Step::Organize;
    let labels = [
        ("trip/EX_1.JPG", "trip2"),
        ("trip/EX_2.JPG", "trip2"),
        ("trip/EX_2.ARW", "trip2"),
        ("trip/notes.txt", "trip2"),
        ("raw/EXR_2.JPG", "trip2"),
        ("raw/EXR_2.ARW", "trip2"),
        ("raw/EXR_1.JPG", "raw"),
        ("raw/EXR_1.ARW", "raw"),
    ];
    app.organize_drafts.insert(
        app.group_mode,
        crate::core::organize::Draft::new(
            labels
                .into_iter()
                .map(|(name, folder)| (id(name), folder.to_owned()))
                .collect(),
        ),
    );
    let marked = [id("raw/EXR_1.JPG"), id("raw/EXR_1.ARW")];
    for mark in marked {
        app.decisions.entry(mark).or_default().rejected = true;
    }
    app.changed_items(marked);
    // Three photos and the notes file move, two files are marked.
    assert_eq!(app.staged_change_count(), 6);
    app.review_changes();
    let until = std::time::Instant::now() + crate::test_support::worker_patience();
    loop {
        let expired = std::time::Instant::now() >= until;
        app.poll(&egui::Context::default());
        app.refresh_review();
        if !app.busy && !app.scanning && app.metadata_run.is_none() && !app.review_stale {
            break;
        }
        assert!(!expired, "worker did not finish");
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(app.error.is_none(), "{:?}", app.error);
    let plan = app.plan.as_ref().unwrap();
    assert_eq!(
        app.review_sentence(plan, &app.plan_rows),
        format!(
            "You're about to move 3 photos and 1 other file into the folder \"trip2\" and send 2 photos (3 files) to the {TRASH}."
        )
    );
    assert_eq!(app.plan_rows.apply_label(), "Apply all changes");
    assert_eq!(app.plan_rows.total(), 6);
    assert_eq!(app.staged_change_count(), 6);
    assert_eq!(named_with(&app, marked[1]), ["EXR_1.xmp"]);
    // The moves empty "trip"; the marked photo, its RAW and their XMP are
    // the last things in "raw", so the Trash marks empty that one.
    assert_eq!(
        cleanup_text(plan, &app.plan_rows, Some(&root), 3, false),
        "Folders left empty are removed: trip, raw"
    );
    app.runtime.shutdown();
}
