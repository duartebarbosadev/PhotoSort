use super::*;
use crate::test_support::worker_patience;
fn fixture() -> (tempfile::TempDir, PhotoSortApp) {
    let dir = tempfile::tempdir().unwrap();
    let mut app =
        PhotoSortApp::with_runtime(Runtime::with_cache(|| {}, dir.path().join("cache")), None);
    // These tests cover suggestions applied automatically.
    app.preferences.easy_delete_auto = true;
    app.preferences.pick_best_auto = true;
    app.preferences.rotation_auto = true;
    app.media = (0..12)
        .map(|i| Media {
            id: MediaId(i),
            path: dir.path().join(format!("{i:03}.jpg")),
            kind: MediaKind::Photo,
            fingerprint: Fingerprint::default(),
        })
        .collect();
    app.index = app
        .media
        .iter()
        .enumerate()
        .map(|(i, m)| (m.id, i))
        .collect();
    app.catalog = Some(Arc::new(Catalog {
        root: dir.path().into(),
        media: app.media.clone(),
        ..Default::default()
    }));
    app.step = Step::Cull;
    app.active = Some(MediaId(0));
    app.filtered = (0..12).collect();
    (dir, app)
}
fn settle(app: &mut PhotoSortApp) {
    let until = Instant::now() + worker_patience();
    loop {
        let expired = Instant::now() >= until;
        app.refilter();
        if app.browse_run.is_none() {
            break;
        }
        assert!(!expired);
        std::thread::sleep(Duration::from_millis(1));
    }
}
#[test]
fn browser_selection_bulk_staging_and_comparison_share_one_filtered_order() {
    let (_dir, mut app) = fixture();
    settle(&mut app);
    app.select_library(MediaId(1), false, false);
    app.select_library(MediaId(4), false, true);
    assert_eq!(app.selection.len(), 4);
    assert_eq!(app.active, Some(MediaId(4)));
    assert!(app.comparison.is_empty() && !app.review);
    app.select_library(MediaId(2), true, false);
    assert_eq!(app.selection.len(), 3);
    app.stage_selection(Change::Rating(5));
    settle(&mut app);
    assert_eq!(app.decisions.len(), 3);
    assert!(!app.decisions.contains_key(&MediaId(2)));
    app.compare_selection();
    assert!(app.review);
    assert_eq!(app.comparison.len(), 3);
    let active = app.active.unwrap();
    app.rating(active, 1);
    assert_eq!(
        app.decisions[&MediaId(1)].rating,
        Some(5),
        "viewer stars target one photo"
    );
    assert_eq!(app.decisions[&active].rating, Some(1));
    app.review = false;
    app.browse.rating = crate::core::browsing::RatingFilter::Exactly(5);
    app.filter_dirty = true;
    settle(&mut app);
    assert_eq!(app.selection.len(), 2);
    app.stage_selection(Change::Trash(true));
    settle(&mut app);
    assert!(app.decisions[&MediaId(1)].rejected);
    assert!(!app.decisions[&active].rejected);
    // A filter hiding the active photo hands it to a selected one still
    // shown, not to the first photo shown, which D would then skip.
    app.browse.rating = crate::core::browsing::RatingFilter::All;
    app.filter_dirty = true;
    settle(&mut app);
    app.stage_manual([MediaId(0), MediaId(7)], Change::Rating(3));
    settle(&mut app);
    app.select_library(MediaId(5), false, false);
    app.select_library(MediaId(7), true, false);
    app.set_active(MediaId(5));
    app.browse.rating = crate::core::browsing::RatingFilter::Exactly(3);
    app.filter_dirty = true;
    settle(&mut app);
    assert_eq!(
        app.selection.ordered(&app.media, &app.filtered),
        [MediaId(7)]
    );
    assert_eq!(app.active, Some(MediaId(7)));
    assert_eq!(app.stats.decodes, 0);
    assert_eq!(app.stats.metadata_reads, 0);
    assert!(app.plan.is_none(), "staging must not start file operations");
}
#[test]
fn keyboard_ranges_select_all_and_explicit_compare_keep_bulk_selection_unbounded() {
    let (_dir, mut app) = fixture();
    settle(&mut app);
    app.navigate_selection(1, true, false);
    assert_eq!(app.selection.len(), 2);
    assert!(app.comparison.is_empty());
    assert!(app.cull_selection_key(egui::Key::A, egui::Modifiers::COMMAND));
    assert_eq!(app.selection.len(), 12);
    app.compare_selection();
    assert!(!app.review);
    app.cull_selection_key(egui::Key::Num3, egui::Modifiers::COMMAND);
    settle(&mut app);
    assert_eq!(app.decisions.len(), 12);
    app.cull_selection_key(egui::Key::R, egui::Modifiers::NONE);
    settle(&mut app);
    assert!(app.decisions.values().all(|d| d.turns == 1));
    app.cull_selection_key(egui::Key::D, egui::Modifiers::NONE);
    settle(&mut app);
    assert!(app.decisions.values().all(|d| d.rejected));
    app.cull_selection_key(egui::Key::Escape, egui::Modifiers::NONE);
    assert!(app.selection.is_empty() && app.active.is_none());
    app.cull_selection_key(egui::Key::D, egui::Modifiers::NONE);
    assert!(
        app.decisions.values().all(|d| d.rejected),
        "cleared selection must not target old focus"
    );
}
#[test]
fn single_review_navigation_rates_current_photo_and_comparison_rates_its_members() {
    let (_dir, mut app) = fixture();
    settle(&mut app);
    app.review = true;
    app.navigate_selection(1, false, false);
    assert_eq!(app.active, Some(MediaId(1)));
    assert_eq!(
        app.selection.ordered(&app.media, &app.filtered),
        [MediaId(1)]
    );
    // One photo shown: the rating keys reach the canvas's photo.
    assert!(!app.cull_selection_key(egui::Key::Num5, egui::Modifiers::COMMAND));
    app.numeric_key(egui::Key::Num5, egui::Modifiers::COMMAND);
    settle(&mut app);
    assert_eq!(app.decisions.len(), 1);
    assert_eq!(app.decisions[&MediaId(1)].rating, Some(5));
    app.compare_with(MediaId(3));
    app.cull_selection_key(egui::Key::Num2, egui::Modifiers::COMMAND);
    settle(&mut app);
    assert_eq!(app.decisions[&MediaId(1)].rating, Some(2));
    assert_eq!(app.decisions[&MediaId(3)].rating, Some(2));
    // The comparison is the selection: D marks both until one is focused.
    assert!(app.cull_selection_key(egui::Key::D, egui::Modifiers::NONE));
    settle(&mut app);
    assert!(app.decisions[&MediaId(1)].rejected);
    assert!(app.decisions[&MediaId(3)].rejected);
    app.numeric_key(egui::Key::Num2, egui::Modifiers::NONE);
    assert!(app.cull_selection_key(egui::Key::D, egui::Modifiers::NONE));
    settle(&mut app);
    assert!(app.decisions[&MediaId(1)].rejected);
    assert!(!app.decisions[&MediaId(3)].rejected);
}
#[test]
fn selection_does_not_act_on_pending_views_busy_mutations_or_other_workflows() {
    let (_dir, mut app) = fixture();
    settle(&mut app);
    app.select_all_visible();
    app.browse_run = Some(123);
    app.stage_selection(Change::Trash(true));
    app.select_library(MediaId(2), false, false);
    assert_eq!(app.selection.len(), 12);
    assert!(app.decisions.is_empty());
    app.browse_run = None;
    app.busy = true;
    app.stage_selection(Change::Rating(5));
    assert!(app.decisions.is_empty());
    app.busy = false;
    for step in [Step::EasyDelete, Step::Rotation, Step::PickBest] {
        app.step = step;
        assert!(!app.cull_selection_key(egui::Key::D, egui::Modifiers::NONE));
        app.stage_selection(Change::Trash(true));
        assert!(app.decisions.is_empty());
    }
    app.step = Step::Cull;
    app.set_step(Step::Organize);
    assert!(app.selection.is_empty());
    assert_eq!(app.stats.decodes, 0);
}
#[test]
fn clear_all_trash_does_not_resurrect_marks_and_lets_suggestions_return() {
    use crate::core::{delete_review, pick_review};
    let (dir, mut app) = fixture();
    app.root = Some(dir.path().into());
    app.review = true;
    for id in [MediaId(0), MediaId(2), MediaId(4)] {
        app.decisions.insert(
            id,
            Decision {
                rejected: true,
                rating: Some(4),
                turns: 1,
            },
        );
    }
    app.delete_review.replace(vec![delete_review::Entry {
        subject: MediaId(0),
        companion: Some(MediaId(1)),
        category: delete_review::Category::Exact,
        tag: "Tag".into(),
        keep_why: String::new(),
        eyes: Vec::new(),
        extra: Vec::new(),
        reason: "fixture".into(),
    }]);
    app.delete_review
        .toggle(MediaId(0), MediaId(0), &mut app.decisions);
    app.pick_review.replace(vec![pick_review::Cluster::new(
        1,
        vec![MediaId(2), MediaId(3)],
        HashMap::from([(MediaId(2), 0.2), (MediaId(3), 0.8)]),
    )]);
    app.pick_review
        .restore_suggested([MediaId(2), MediaId(3)].into_iter().collect());
    app.pick_review.toggle(MediaId(2), &mut app.decisions);
    assert!(!app.decision(MediaId(0)).rejected && !app.decision(MediaId(2)).rejected);
    let ctx = egui::Context::default();
    theme_install(&ctx);
    let _ = ctx.run_test(
        egui::RawInput {
            events: vec![egui::Event::Key {
                key: egui::Key::D,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::ALT,
            }],
            ..Default::default()
        },
        |ui| {
            let ctx = &ui.ctx().clone();
            app.keyboard(ctx)
        },
    );
    assert!(app.decisions.values().all(|d| !d.rejected));
    // Both steps stage their suggestions again the next time they open.
    assert!(app.pick_review.suggested().is_empty());
    assert!(app.delete_review.suggested().is_empty());
    for id in [MediaId(0), MediaId(2), MediaId(4)] {
        assert_eq!(app.decision(id).rating, Some(4));
        assert_eq!(app.decision(id).turns, 1);
    }
    assert_eq!((app.stats.decodes, app.stats.metadata_reads), (0, 0));
    assert!(app.plan.is_none());
    app.runtime.shutdown();
}
fn clear_key(app: &mut PhotoSortApp, ctx: &egui::Context, modifiers: egui::Modifiers) {
    let _ = ctx.run_test(
        egui::RawInput {
            events: vec![egui::Event::Key {
                key: egui::Key::D,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers,
            }],
            ..Default::default()
        },
        |ui| {
            let ctx = &ui.ctx().clone();
            app.keyboard(ctx)
        },
    );
}
#[test]
fn clear_all_trash_shared_action_covers_every_workflow_and_retains_unconfirmed_choices() {
    use crate::core::{delete_review, pick_review};
    for step in Step::ALL {
        let (dir, mut app) = fixture();
        app.root = Some(dir.path().into());
        app.step = step;
        app.media[7].kind = MediaKind::Video;
        Arc::get_mut(app.catalog.as_mut().unwrap())
            .unwrap()
            .supporting_fingerprints
            .insert(MediaId(100), Default::default());
        app.filtered = vec![2];
        app.selection
            .restore([MediaId(2), MediaId(4)], Some(MediaId(2)));
        app.active = Some(MediaId(2));
        app.comparison = vec![MediaId(2), MediaId(3)];
        app.inspection_view.zoom = 2.0;
        app.delete_review.replace(vec![delete_review::Entry {
            subject: MediaId(0),
            companion: Some(MediaId(1)),
            category: delete_review::Category::Exact,
            tag: "Tag".into(),
            keep_why: String::new(),
            eyes: Vec::new(),
            extra: Vec::new(),
            reason: "fixture".into(),
        }]);
        app.delete_review
            .toggle(MediaId(0), MediaId(0), &mut app.decisions);
        app.pick_review.replace(vec![pick_review::Cluster::new(
            1,
            vec![MediaId(2), MediaId(3)],
            HashMap::from([(MediaId(2), 0.2), (MediaId(3), 0.8)]),
        )]);
        app.pick_review.toggle(MediaId(2), &mut app.decisions);
        for id in [MediaId(4), MediaId(7), MediaId(100), MediaId(999)] {
            app.decisions.insert(
                id,
                Decision {
                    rejected: true,
                    ..Default::default()
                },
            );
        }
        app.decisions.get_mut(&MediaId(4)).unwrap().rating = Some(5);
        app.decisions.get_mut(&MediaId(4)).unwrap().turns = 1;
        let catalog = app.catalog.clone().unwrap();
        let selected = app.selection.snapshot();
        let ctx = egui::Context::default();
        theme_install(&ctx);
        clear_key(&mut app, &ctx, egui::Modifiers::ALT);
        assert!(app.decisions.values().all(|d| !d.rejected), "{step:?}");
        assert_eq!(app.decision(MediaId(4)).rating, Some(5));
        assert_eq!(app.decision(MediaId(4)).turns, 1);
        assert_eq!(app.selection.snapshot(), selected);
        assert_eq!(app.active, Some(MediaId(2)));
        assert_eq!(app.comparison, vec![MediaId(2), MediaId(3)]);
        assert_eq!(app.inspection_view.zoom, 2.0);
        // The card keeps its photo, now unlike its suggestion, with Undo.
        assert!(app.delete_review.changed(MediaId(0), &app.decisions));
        assert!(delete_review::Review::keeps(&app.decisions, MediaId(0)));
        // So does the group, which now keeps both photos.
        assert!(app.pick_review.changed(0, &app.decisions));
        assert!(Arc::ptr_eq(&catalog, app.catalog.as_ref().unwrap()));
        assert!(
            app.session_snapshot()
                .decisions
                .values()
                .all(|d| !d.rejected)
        );
        assert_eq!((app.stats.decodes, app.stats.metadata_reads), (0, 0));
        assert!(
            app.requested.is_empty()
                && app.analysis_run.is_none()
                && app.metadata_run.is_none()
                && app.plan.is_none()
        );
        let dirty = app.dirty;
        app.clear_all_trash_marks();
        assert_eq!(
            app.dirty, dirty,
            "repeated clear must not publish another update"
        );
        app.runtime.shutdown();
    }
}
#[test]
fn clear_all_trash_respects_scanning_dialogs_and_pending_file_plans() {
    for blocked in 0..10 {
        let (dir, mut app) = fixture();
        app.root = Some(dir.path().into());
        app.decisions.insert(
            MediaId(0),
            Decision {
                rejected: true,
                rating: Some(4),
                turns: 1,
            },
        );
        match blocked {
            0 => app.root = None,
            1 => app.catalog = None,
            2 => app.scanning = true,
            3 => app.busy = true,
            4 => app.help = true,
            5 => app.plan_open = true,
            6 => app.browse_filters_open = true,
            7 => app.retry_plan = Some(Default::default()),
            8 => app.close_authorized = true,
            _ => app.after_apply = Some(Destination::Close),
        }
        let before = app.decisions.clone();
        assert!(!app.can_clear_trash_marks());
        app.clear_all_trash_marks();
        clear_key(&mut app, &egui::Context::default(), egui::Modifiers::ALT);
        assert_eq!(app.decisions, before, "guard {blocked}");
        assert!(app.dirty.is_none());
        app.runtime.shutdown();
    }
}
#[test]
fn clear_all_trash_after_keep_reviewing_invalidates_only_the_cached_plan() {
    use super::super::compact_cull_tests::{click_label, fixture};
    let (_dir, mut app) = fixture();
    app.step = Step::Organize;
    let id = app.media[0].id;
    app.decisions.insert(
        id,
        Decision {
            rejected: true,
            rating: Some(4),
            turns: 1,
        },
    );
    app.file_names.insert(id, "retained-name.JPG".into());
    app.set_review_plan(Some(Default::default()));
    app.plan_open = true;
    let ctx = egui::Context::default();
    theme_install(&ctx);
    ctx.enable_accesskit();
    let size = egui::vec2(640., 600.);
    click_label(&mut app, &ctx, size, "Back");
    assert!(!app.plan_open && app.plan.is_some());
    // The visible grid loads its previews; let that settle so the check
    // below measures only what clearing the marks does.
    use super::super::compact_cull_tests::rendered;
    let until = std::time::Instant::now() + worker_patience();
    loop {
        rendered(&mut app, &ctx, size);
        if app.requested.is_empty() {
            break;
        }
        assert!(
            std::time::Instant::now() < until,
            "previews did not finish loading"
        );
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    let image_work = (app.stats.decodes, app.stats.metadata_reads);
    assert!(
        app.can_clear_trash_marks(),
        "A closed cached preview blocked clearing marks"
    );
    click_label(&mut app, &ctx, size, "Menu");
    // The key is named as this system's keyboard names it.
    let label = clear_trash_marks_label();
    assert_eq!(
        label.contains("Option+D"),
        cfg!(target_os = "macos"),
        "{label}"
    );
    click_label(&mut app, &ctx, size, &label);
    assert!(!app.decision(id).rejected);
    assert_eq!(app.decision(id).rating, Some(4));
    assert_eq!(app.decision(id).turns, 1);
    assert!(app.plan.is_none() && !app.plan_open);
    assert_eq!(
        app.file_names.get(&id).map(String::as_str),
        Some("retained-name.JPG")
    );
    assert_eq!(
        (app.stats.decodes, app.stats.metadata_reads),
        image_work,
        "clearing marks decodes nothing"
    );
    app.runtime.shutdown();
}
#[test]
fn clear_all_trash_shortcut_preserves_text_and_requires_exact_modifiers() {
    for modifiers in [
        egui::Modifiers::ALT | egui::Modifiers::SHIFT,
        egui::Modifiers::ALT | egui::Modifiers::CTRL,
        egui::Modifiers::ALT | egui::Modifiers::COMMAND,
    ] {
        let (dir, mut app) = fixture();
        app.root = Some(dir.path().into());
        app.decisions.insert(
            MediaId(0),
            Decision {
                rejected: true,
                ..Default::default()
            },
        );
        clear_key(&mut app, &egui::Context::default(), modifiers);
        assert!(app.decision(MediaId(0)).rejected);
        app.runtime.shutdown();
    }
    let (dir, mut app) = fixture();
    app.root = Some(dir.path().into());
    app.decisions.insert(
        MediaId(0),
        Decision {
            rejected: true,
            ..Default::default()
        },
    );
    let ctx = egui::Context::default();
    theme_install(&ctx);
    let field = egui::Id::unique("clear-test-input");
    let mut text = "unfinished".to_string();
    for _ in 0..2 {
        let _ = ctx.run_test(Default::default(), |ui| {
            egui::CentralPanel::default().show(ui, |ui| {
                ui.add(egui::TextEdit::singleline(&mut text).id(field))
                    .request_focus();
            });
        });
    }
    assert!(ctx.egui_wants_keyboard_input());
    clear_key(&mut app, &ctx, egui::Modifiers::ALT);
    assert!(app.decision(MediaId(0)).rejected);
    assert_eq!(text, "unfinished");
    app.runtime.shutdown();
}
#[test]
fn clear_all_trash_keeps_the_selected_pick_group_without_reanalysis() {
    let (dir, mut app) = fixture();
    app.root = Some(dir.path().into());
    app.step = Step::PickBest;
    app.pick_review
        .replace(vec![crate::core::pick_review::Cluster::new(
            1,
            (0..4).map(MediaId).collect(),
            (0..4).map(|i| (MediaId(i), i as f64)).collect(),
        )]);
    app.view_data_ready.insert(Step::PickBest);
    app.stage_pick_suggestions();
    app.set_active(MediaId(1));
    app.pick_panel = true;
    assert_eq!(app.decisions.values().filter(|d| d.rejected).count(), 3);
    app.clear_all_trash_marks();
    assert!(app.decisions.values().all(|d| !d.rejected));
    assert_eq!(app.pick_group(), Some(0));
    assert!(app.pick_panel);
    assert!(app.pick_review.changed(0, &app.decisions));
    assert_eq!((app.stats.decodes, app.stats.metadata_reads), (0, 0));
    assert!(app.analysis_run.is_none() && app.requested.is_empty());
    app.runtime.shutdown();
}
#[test]
fn clear_all_trash_menu_clears_hidden_marks_at_compact_and_wide_sizes() {
    use super::super::compact_cull_tests::{click_label, rendered};
    for step in [Step::Organize, Step::Cull] {
        for size in [egui::vec2(640., 600.), egui::vec2(1440., 960.)] {
            let (_dir, mut app) = super::super::compact_cull_tests::fixture();
            app.step = step;
            app.query = "photo-0".into();
            app.filter_dirty = true;
            let ids = [app.media[0].id, app.media[8].id];
            for id in ids {
                app.decisions.insert(
                    id,
                    Decision {
                        rejected: true,
                        rating: Some(4),
                        turns: 1,
                    },
                );
            }
            let ctx = egui::Context::default();
            theme_install(&ctx);
            ctx.enable_accesskit();
            click_label(&mut app, &ctx, size, "Menu");
            let nodes = rendered(&mut app, &ctx, size);
            let label = &clear_trash_marks_label();
            let rect = nodes
                .iter()
                .find(|(name, _)| name == label)
                .expect("missing clear action")
                .1;
            assert!(
                rect.min.x >= 0.
                    && rect.min.y >= 0.
                    && rect.max.x <= size.x
                    && rect.max.y <= size.y
            );
            click_label(&mut app, &ctx, size, label);
            for id in ids {
                assert!(!app.decision(id).rejected);
                assert_eq!(app.decision(id).rating, Some(4));
                assert_eq!(app.decision(id).turns, 1);
            }
            assert!(app.plan.is_none() && !app.plan_open);
            app.runtime.shutdown();
        }
    }
}

#[test]
fn review_compares_a_selection_and_f1_returns_to_the_comparison() {
    let (_dir, mut app) = fixture();
    for id in [2, 5, 7] {
        app.select_library(MediaId(id), true, false);
    }
    assert_eq!(app.selection.len(), 3);
    app.open_review();
    assert!(app.review);
    assert_eq!(app.comparison, [MediaId(2), MediaId(5), MediaId(7)]);
    // F1: one photo, then the same comparison again.
    app.toggle_single_view();
    assert!(app.comparison.is_empty() && app.review);
    app.toggle_single_view();
    assert_eq!(app.comparison, [MediaId(2), MediaId(5), MediaId(7)]);
    // A photo filtered out meanwhile does not come back.
    app.toggle_single_view();
    app.filtered.retain(|i| *i != 5);
    app.toggle_single_view();
    assert_eq!(app.comparison, [MediaId(2), MediaId(7)]);
    // Review with a single selected photo stays a single view.
    app.review = false;
    app.comparison.clear();
    app.clear_library_selection();
    app.select_library(MediaId(3), true, false);
    app.open_review();
    assert!(app.review && app.comparison.is_empty());
    app.runtime.shutdown();
}

#[test]
fn a_similarity_group_opens_as_one_comparison() {
    let (_dir, mut app) = fixture();
    app.cull_groups = Arc::new(
        [(1, 3), (4, 3), (6, 3), (2, 8)]
            .into_iter()
            .map(|(id, g)| (MediaId(id), g))
            .collect(),
    );
    assert_eq!(app.group_members(3), [MediaId(1), MediaId(4), MediaId(6)]);
    app.compare_group(3);
    assert!(app.review);
    assert_eq!(app.comparison, [MediaId(1), MediaId(4), MediaId(6)]);
    assert_eq!(app.active, Some(MediaId(1)));
    // A single-photo group has nothing to compare.
    app.review = false;
    app.comparison.clear();
    app.compare_group(8);
    assert!(!app.review && app.comparison.is_empty());
    app.runtime.shutdown();
}

#[test]
fn digits_pick_within_the_active_photos_group_in_single_view() {
    let (_dir, mut app) = fixture();
    app.cull_groups = Arc::new(
        [(1, 3), (4, 3), (6, 3)]
            .into_iter()
            .map(|(id, g)| (MediaId(id), g))
            .collect(),
    );
    app.review = true;
    app.active = Some(MediaId(4));
    app.numeric_key(egui::Key::Num3, egui::Modifiers::NONE);
    assert_eq!(app.active, Some(MediaId(6)));
    app.numeric_key(egui::Key::Num1, egui::Modifiers::NONE);
    assert_eq!(app.active, Some(MediaId(1)));
    // Past the end of the group, nothing changes.
    app.numeric_key(egui::Key::Num7, egui::Modifiers::NONE);
    assert_eq!(app.active, Some(MediaId(1)));
    app.runtime.shutdown();
}

#[test]
fn keys_act_on_every_selected_photo_in_organize_and_cull_and_d_never_flips_a_mixed_selection() {
    for step in [Step::Organize, Step::Cull] {
        let (_dir, mut app) = fixture();
        settle(&mut app);
        app.step = step;
        app.decisions.entry(MediaId(2)).or_default().rejected = true;
        app.select_library(MediaId(1), false, false);
        app.select_library(MediaId(4), false, true);
        assert_eq!(app.selection.len(), 4);
        // One photo was already marked: D marks the rest instead of unmarking it.
        assert!(app.cull_selection_key(egui::Key::D, egui::Modifiers::NONE));
        settle(&mut app);
        let marked =
            |app: &PhotoSortApp, i| app.decisions.get(&MediaId(i)).is_some_and(|d| d.rejected);
        assert!(
            (1..=4).all(|i| marked(&app, i)),
            "{step:?}: every selected photo is marked"
        );
        assert!(
            !marked(&app, 0) && !marked(&app, 5),
            "{step:?}: unselected photos stay"
        );
        // All marked: D unmarks them all.
        assert!(app.cull_selection_key(egui::Key::D, egui::Modifiers::NONE));
        settle(&mut app);
        assert!(
            (1..=4).all(|i| !marked(&app, i)),
            "{step:?}: D again unmarks them all"
        );
        // R and a rating reach every selected photo too, not only the one
        // clicked last.
        assert!(app.cull_selection_key(egui::Key::R, egui::Modifiers::NONE));
        assert!(app.cull_selection_key(egui::Key::Num3, egui::Modifiers::COMMAND));
        settle(&mut app);
        let staged = |app: &PhotoSortApp, i| {
            app.decisions
                .get(&MediaId(i))
                .map(|d| (d.turns, d.rating))
                .unwrap_or_default()
        };
        assert!(
            (1..=4).all(|i| staged(&app, i) == (1, Some(3))),
            "{step:?}: every selected photo is turned and rated"
        );
        assert_eq!(staged(&app, 0), (0, None), "{step:?}");
        assert_eq!(staged(&app, 5), (0, None), "{step:?}");
        assert!(app.plan.is_none(), "staging must not start file operations");
    }
}

#[test]
fn d_on_one_selected_photo_in_organize_stays_with_the_canvas() {
    let (_dir, mut app) = fixture();
    settle(&mut app);
    app.step = Step::Organize;
    app.select_library(MediaId(3), false, false);
    assert!(!app.cull_selection_key(egui::Key::D, egui::Modifiers::NONE));
    assert!(app.decisions.is_empty());
}

#[test]
fn d_marks_only_the_compared_photo_picked_and_every_one_otherwise() {
    let marked = |app: &PhotoSortApp, i| app.decisions.get(&MediaId(i)).is_some_and(|d| d.rejected);
    for step in [Step::Organize, Step::Cull] {
        let (_dir, mut app) = fixture();
        settle(&mut app);
        app.step = step;
        app.select_library(MediaId(1), false, false);
        for id in [3, 5] {
            app.select_library(MediaId(id), true, false);
        }
        app.compare_selection();
        assert!(app.selection_compared(), "{step:?}");
        assert_eq!(app.comparison_ids(), [MediaId(1), MediaId(3), MediaId(5)]);
        // A digit picks the second photo, as a click on it does: D marks it
        // alone, and again unmarks it.
        app.numeric_key(egui::Key::Num2, egui::Modifiers::NONE);
        assert_eq!(app.focused_comparison_photo(), Some(MediaId(3)));
        assert!(app.cull_selection_key(egui::Key::D, egui::Modifiers::NONE));
        settle(&mut app);
        assert!(
            marked(&app, 3) && !marked(&app, 1) && !marked(&app, 5),
            "{step:?}"
        );
        // R and a rating reach it alone too.
        assert!(app.cull_selection_key(egui::Key::R, egui::Modifiers::NONE));
        assert!(app.cull_selection_key(egui::Key::Num4, egui::Modifiers::COMMAND));
        settle(&mut app);
        assert_eq!(app.decisions[&MediaId(3)].turns, 1, "{step:?}");
        assert_eq!(app.decisions[&MediaId(3)].rating, Some(4), "{step:?}");
        assert!(
            [1, 5]
                .iter()
                .all(|i| app.decisions.get(&MediaId(*i)).is_none()),
            "{step:?}"
        );
        // The Trash button acts on the same photo D does.
        assert_eq!(app.trash_button_state(MediaId(3)), (false, true));
        app.trash_button_clicked(MediaId(3));
        settle(&mut app);
        assert!(!marked(&app, 3), "{step:?}");
        // Escape lets go of it: D marks every compared photo.
        assert!(app.cull_selection_key(egui::Key::Escape, egui::Modifiers::NONE));
        assert_eq!(app.focused_comparison_photo(), None);
        assert!(app.selection_compared(), "{step:?}: the comparison stays");
        assert_eq!(app.trash_button_state(MediaId(3)), (true, false));
        assert!(app.cull_selection_key(egui::Key::D, egui::Modifiers::NONE));
        settle(&mut app);
        assert!([1, 3, 5].iter().all(|i| marked(&app, *i)), "{step:?}");
        assert!(!marked(&app, 2), "{step:?}");
        assert!(app.cull_selection_key(egui::Key::R, egui::Modifiers::SHIFT));
        settle(&mut app);
        let turns = [1, 3, 5].map(|i| app.decisions[&MediaId(i)].turns);
        assert_eq!(
            turns,
            [3, 0, 3],
            "{step:?}: Shift+R turns every compared photo"
        );
        // A new selection lets go of a picked photo too.
        app.numeric_key(egui::Key::Num1, egui::Modifiers::NONE);
        assert_eq!(app.focused_comparison_photo(), Some(MediaId(1)));
        app.review = false;
        app.select_library(MediaId(7), true, false);
        app.compare_selection();
        assert_eq!(app.comparison_focus, None, "{step:?}");
    }
}

#[test]
fn a_similarity_group_comparison_keeps_d_on_the_current_photo() {
    let (_dir, mut app) = fixture();
    settle(&mut app);
    app.cull_groups = Arc::new(
        [(1, 3), (4, 3), (6, 3)]
            .into_iter()
            .map(|(id, g)| (MediaId(id), g))
            .collect(),
    );
    app.select_library(MediaId(9), false, false);
    app.select_library(MediaId(10), true, false);
    app.compare_group(3);
    // The group is not the selection: D stays with the canvas's photo.
    assert!(!app.selection_compared());
    assert!(!app.cull_selection_key(egui::Key::D, egui::Modifiers::NONE));
    assert_eq!(app.trash_button_state(MediaId(1)), (false, false));
    // Ratings too: the selected photos off screen keep theirs.
    assert!(!app.cull_selection_key(egui::Key::Num4, egui::Modifiers::COMMAND));
    app.numeric_key(egui::Key::Num4, egui::Modifiers::COMMAND);
    settle(&mut app);
    assert_eq!(app.decisions[&MediaId(1)].rating, Some(4));
    assert!(!app.decisions.contains_key(&MediaId(9)));
    assert!(!app.decisions.contains_key(&MediaId(10)));
    // A filter hiding the photo on screen hands it to another compared
    // photo, not to a selected one on no canvas.
    let rated = [4, 6, 9, 10].map(MediaId);
    app.stage_manual(rated, Change::Rating(3));
    app.browse.rating = crate::core::browsing::RatingFilter::Exactly(3);
    app.filter_dirty = true;
    settle(&mut app);
    assert_eq!(app.comparison, [MediaId(4), MediaId(6)]);
    assert_eq!(app.active, Some(MediaId(4)));
}

/// Real frames: a click on a compared photo picks it for D, and a click
/// between the photos lets go of it. Cull ignores selection keys while a
/// background query runs, and any frame can start one (a mark, or a preview
/// worker's late result), so D goes straight to the key handler once the
/// query is done rather than through a frame.
#[test]
fn clicking_a_compared_photo_picks_it_for_d_and_empty_space_lets_go() {
    use super::super::compact_cull_tests::{fixture as files, frame, rendered};
    for step in [Step::Organize, Step::Cull] {
        let (_temp, mut app) = files();
        app.step = step;
        app.output = app.root.as_ref().unwrap().display().to_string();
        app.filter_dirty = true;
        settle(&mut app);
        let ids: Vec<MediaId> = app.filtered.iter().map(|i| app.media[*i].id).collect();
        let ctx = egui::Context::default();
        super::theme_install(&ctx);
        ctx.enable_accesskit();
        let size = egui::vec2(1500.0, 1000.0);
        rendered(&mut app, &ctx, size);
        // Cull ignores selection clicks while its browse query runs.
        settle(&mut app);
        app.select_library(ids[0], false, false);
        app.select_library(ids[2], true, false);
        assert_eq!(app.selection.len(), 2, "{step:?}");
        if step == Step::Cull {
            app.compare_selection();
            assert!(app.review, "{step:?}");
        }
        assert_eq!(app.comparison_ids(), [ids[0], ids[2]], "{step:?}");
        let click = |app: &mut PhotoSortApp, pos: egui::Pos2| {
            settle(app);
            for pressed in [true, false] {
                frame(
                    app,
                    &ctx,
                    size,
                    vec![
                        egui::Event::PointerMoved(pos),
                        egui::Event::PointerButton {
                            pos,
                            button: egui::PointerButton::Primary,
                            pressed,
                            modifiers: Default::default(),
                        },
                    ],
                );
            }
            // Let the click age, so the next one is not a double click.
            for _ in 0..30 {
                frame(app, &ctx, size, Vec::new());
            }
        };
        let press_d = |app: &mut PhotoSortApp| {
            settle(app);
            assert!(app.selection_ready(), "{step:?}: D would be ignored");
            assert!(
                app.cull_selection_key(egui::Key::D, egui::Modifiers::NONE),
                "{step:?}: D goes to the selection"
            );
            settle(app);
        };
        let nodes = rendered(&mut app, &ctx, size);
        let second = nodes
            .iter()
            .find(|(label, _)| label.starts_with("Photo 2: "))
            .unwrap_or_else(|| panic!("{step:?}: no canvas 2"))
            .1;
        assert!(
            nodes.iter().any(|(l, _)| l.contains("Mark all for Trash")),
            "{step:?}"
        );
        // Click the second photo: D marks only it.
        click(&mut app, second.center());
        assert_eq!(app.comparison_focus, Some(ids[2]), "{step:?}");
        let nodes = rendered(&mut app, &ctx, size);
        assert!(
            !nodes.iter().any(|(l, _)| l.contains("Mark all for Trash")),
            "{step:?}: the Trash button follows the picked photo"
        );
        press_d(&mut app);
        assert!(app.decision(ids[2]).rejected, "{step:?}");
        assert!(!app.decision(ids[0]).rejected, "{step:?}");
        // Organize's selection keys never wait on a query, so R goes through
        // a real frame there: the picked photo alone turns.
        let press_r = |app: &mut PhotoSortApp| {
            let key = egui::Event::Key {
                key: egui::Key::R,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: Default::default(),
            };
            frame(app, &ctx, size, vec![key]);
            settle(app);
        };
        if step == Step::Organize {
            press_r(&mut app);
            assert_eq!(app.decision(ids[2]).turns, 1);
            assert_eq!(app.decision(ids[0]).turns, 0);
        }
        // Click between the photos: D marks both. The photos are read again
        // from a settled frame.
        settle(&mut app);
        let nodes = rendered(&mut app, &ctx, size);
        let canvas = |slot: usize| {
            nodes
                .iter()
                .find(|(label, _)| label.starts_with(&format!("Photo {slot}: ")))
                .unwrap_or_else(|| panic!("{step:?}: no canvas {slot}"))
                .1
        };
        let (first, second) = (canvas(1), canvas(2));
        let gap = if second.left() > first.right() {
            egui::pos2((first.right() + second.left()) / 2.0, first.center().y)
        } else {
            egui::pos2(first.center().x, (first.bottom() + second.top()) / 2.0)
        };
        click(&mut app, gap);
        assert_eq!(app.comparison_focus, None, "{step:?}");
        assert_eq!(app.selection.len(), 2, "{step:?}: the selection stays");
        press_d(&mut app);
        assert!(app.decision(ids[0]).rejected, "{step:?}");
        assert!(app.decision(ids[2]).rejected, "{step:?}");
        // Let go of the picked photo: R turns both.
        if step == Step::Organize {
            press_r(&mut app);
            assert_eq!(app.decision(ids[2]).turns, 2);
            assert_eq!(app.decision(ids[0]).turns, 1);
        }
        app.runtime.shutdown();
    }
}
