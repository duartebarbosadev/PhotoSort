use photosort::core::{
    catalog::Catalog,
    metadata::{self, WritePolicy, WriteTarget},
    model::*,
    operations::{self, Action, Plan},
    pipeline::Pipeline,
};
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
};
fn fixture() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/metadata/mixed.jpg")
}
fn plan(catalog: &Catalog, decisions: &HashMap<MediaId, Decision>, policy: WritePolicy) -> Plan {
    let mut pipeline = Pipeline::new(16 * 1024 * 1024, catalog.root.join("cache"));
    operations::decisions_plan_with_metadata(
        catalog,
        decisions,
        policy,
        |m| pipeline.metadata(m),
        || false,
    )
    .unwrap()
}
#[test]
fn legacy_plans_remain_sidecar_only_and_policy_round_trips() {
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("photo.jpg");
    std::fs::copy(fixture(), &path).unwrap();
    let c = Catalog::scan(temp.path(), || false, |_| {}).unwrap();
    let d = HashMap::from([(
        c.media[0].id,
        Decision {
            rating: Some(2),
            ..Default::default()
        },
    )]);
    let p = operations::decisions_plan(&c, &d).unwrap();
    let mut value = serde_json::to_value(&p).unwrap();
    value["actions"][0]["Metadata"]
        .as_object_mut()
        .unwrap()
        .remove("target");
    let restored: Plan = serde_json::from_value(value).unwrap();
    assert!(matches!(
        restored.actions[0],
        Action::Metadata {
            target: WriteTarget::Sidecar,
            ..
        }
    ));
    let prefs = photosort::core::preferences::Preferences {
        metadata_writes: WritePolicy::SidecarOnly,
        ..Default::default()
    };
    let file = temp.path().join("prefs.json");
    prefs.save(&file).unwrap();
    assert_eq!(
        photosort::core::preferences::Preferences::load(&file)
            .unwrap()
            .metadata_writes,
        WritePolicy::SidecarOnly
    );
}
#[test]
fn shared_sidecars_are_resolved_before_any_companion_edit_is_accepted() {
    let temp = tempfile::tempdir().unwrap();
    for name in ["pair.jpg", "pair.png"] {
        std::fs::write(temp.path().join(name), b"fixture").unwrap();
    }
    let c = Catalog::scan(temp.path(), || false, |_| {}).unwrap();
    let decisions = HashMap::from([
        (
            c.media[0].id,
            Decision {
                rating: Some(2),
                ..Default::default()
            },
        ),
        (
            c.media[1].id,
            Decision {
                rating: Some(5),
                ..Default::default()
            },
        ),
    ]);
    let load = |_: &Media| {
        Ok(Metadata {
            embedded_metadata_writable: true,
            ..Default::default()
        })
    };
    let independent = operations::decisions_plan_with_metadata(
        &c,
        &decisions,
        WritePolicy::EmbedWhenSupported,
        load,
        || false,
    )
    .unwrap();
    assert_eq!(independent.actions.len(), 2);
    assert!(independent.actions.iter().all(|a| matches!(
        a,
        Action::Metadata {
            target: WriteTarget::Embedded,
            ..
        }
    )));
    let report = operations::Report {
        completed: vec![independent.actions[0].clone()],
        ..Default::default()
    };
    assert_eq!(report.affected_media().len(), 1);
    metadata::write_sidecar(&c.media[0].path, Some(1), None).unwrap();
    assert!(
        operations::decisions_plan_with_metadata(
            &c,
            &decisions,
            WritePolicy::EmbedWhenSupported,
            load,
            || false
        )
        .is_err()
    );
    let single = HashMap::from([(c.media[0].id, decisions[&c.media[0].id].clone())]);
    let shared = operations::decisions_plan_with_metadata(
        &c,
        &single,
        WritePolicy::EmbedWhenSupported,
        load,
        || false,
    )
    .unwrap();
    assert!(matches!(
        shared.actions[0],
        Action::Metadata {
            target: WriteTarget::Sidecar,
            ..
        }
    ));
    let report = operations::Report {
        completed: shared.actions,
        ..Default::default()
    };
    assert_eq!(report.affected_media().len(), 2);
    assert!(
        operations::decisions_plan_with_metadata(
            &c,
            &single,
            WritePolicy::EmbedWhenSupported,
            load,
            || true
        )
        .is_err()
    );
}
#[test]
fn raw_files_are_never_edited_even_when_exiv2_could() {
    let temp = tempfile::tempdir().unwrap();
    let sample = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/samples/arw_sample.ARW");
    let original = std::fs::read(sample).unwrap();
    let path = temp.path().join("photo.ARW");
    std::fs::write(&path, &original).unwrap();
    // Exiv2 offers to write it, and would drop Sony's private data.
    let before = metadata::read(&path);
    assert!(before.embedded_metadata_writable);
    let c = Catalog::scan(temp.path(), || false, |_| {}).unwrap();
    let decisions = HashMap::from([(
        c.media[0].id,
        Decision {
            rating: Some(4),
            turns: 1,
            ..Default::default()
        },
    )]);
    let reviewed = plan(&c, &decisions, WritePolicy::EmbedWhenSupported);
    let pixels = plan(&c, &decisions, WritePolicy::EmbedOrRotatePixels);
    for plan in [&reviewed, &pixels] {
        assert!(matches!(
            plan.actions[..],
            [Action::Metadata {
                target: WriteTarget::Sidecar,
                ..
            }]
        ));
    }

    // A plan saved by an earlier version fails instead of editing the file.
    let mut saved = reviewed.clone();
    let Action::Metadata { target, .. } = &mut saved.actions[0] else {
        unreachable!()
    };
    *target = WriteTarget::Embedded;
    let journal = temp.path().join("journal");
    let report = operations::execute(&saved, &journal, || false, |_, _| {}).unwrap();
    assert_eq!((report.errors.len(), report.completed.len()), (1, 0));
    assert!(std::fs::read(&path).unwrap() == original);

    let report = operations::execute(&reviewed, &journal, || false, |_, _| {}).unwrap();
    assert!(report.errors.is_empty(), "{:?}", report.errors);
    assert!(std::fs::read(&path).unwrap() == original);
    let after = metadata::read(&path);
    assert_eq!(after.rating, 4);
    assert_eq!(
        after.orientation,
        metadata::rotate_orientation(before.orientation, 1)
    );
}
#[test]
fn tiff_files_are_never_edited_because_some_are_raw() {
    use tiff::encoder::{TiffEncoder, colortype::RGB8};
    let temp = tempfile::tempdir().unwrap();
    // Two images, a preview and the picture, like Canon's EOS-1D RAW files.
    for (name, images) in [("scan.tiff", 1), ("raw.TIF", 2)] {
        let mut encoder =
            TiffEncoder::new(std::fs::File::create(temp.path().join(name)).unwrap()).unwrap();
        for _ in 0..images {
            encoder.write_image::<RGB8>(3, 2, &[90; 18]).unwrap();
        }
    }
    let c = Catalog::scan(temp.path(), || false, |_| {}).unwrap();
    assert_eq!(c.media.len(), 2);
    let bytes = || -> Vec<_> {
        let read = |m: &Media| std::fs::read(&m.path).unwrap();
        c.media.iter().map(read).collect()
    };
    let original = bytes();
    let journal = temp.path().join("journal");
    for policy in [
        WritePolicy::EmbedWhenSupported,
        WritePolicy::SidecarOnly,
        WritePolicy::EmbedOrRotatePixels,
    ] {
        for rating in [None, Some(4)] {
            let decision = Decision {
                rating,
                turns: 1,
                ..Default::default()
            };
            let decisions = c.media.iter().map(|m| (m.id, decision.clone())).collect();
            let reviewed = plan(&c, &decisions, policy);

            // A plan saved by an earlier version fails instead of editing them.
            for old in [WriteTarget::Embedded, WriteTarget::Pixels] {
                let mut saved = reviewed.clone();
                for action in &mut saved.actions {
                    let Action::Metadata { target, .. } = action else {
                        unreachable!()
                    };
                    assert_eq!(*target, WriteTarget::Sidecar);
                    *target = old;
                }
                let report = operations::execute(&saved, &journal, || false, |_, _| {}).unwrap();
                assert_eq!((report.errors.len(), report.completed.len()), (2, 0));
                assert!(bytes() == original);
            }

            let report = operations::execute(&reviewed, &journal, || false, |_, _| {}).unwrap();
            assert!(report.errors.is_empty(), "{:?}", report.errors);
            assert!(bytes() == original);
            for media in &c.media {
                let after = metadata::read(&media.path);
                assert_eq!((after.rating, after.orientation), (rating.unwrap_or(0), 6));
                std::fs::remove_file(metadata::sidecar(&media.path)).unwrap();
            }
        }
    }
}
#[test]
fn a_raw_and_its_jpeg_share_edits_that_fit_in_one_sidecar() {
    let temp = tempfile::tempdir().unwrap();
    for name in ["pair.ARW", "pair.JPG"] {
        std::fs::write(temp.path().join(name), b"fixture").unwrap();
    }
    let c = Catalog::scan(temp.path(), || false, |_| {}).unwrap();
    let edits = |raw: (Option<u8>, u8), jpeg: (Option<u8>, u8)| {
        let decisions = c
            .media
            .iter()
            .map(|m| {
                let (rating, turns) = if m.kind == MediaKind::Raw { raw } else { jpeg };
                let decision = Decision {
                    rating,
                    turns,
                    ..Default::default()
                };
                (m.id, decision)
            })
            .collect();
        operations::decisions_plan_with_metadata(
            &c,
            &decisions,
            WritePolicy::EmbedWhenSupported,
            |_| {
                Ok(Metadata {
                    embedded_metadata_writable: true,
                    orientation: 1,
                    ..Default::default()
                })
            },
            || false,
        )
    };
    // What goes in the XMP file, and what goes inside the JPEG.
    for (raw, jpeg, inside) in [
        ((Some(4), 1), (None, 1), None),
        ((None, 1), (Some(4), 1), Some((Some(4), None))),
        ((None, 1), (Some(4), 0), Some((Some(4), None))),
        // Only the JPEG is turned, so the RAW doesn't turn with it.
        ((Some(4), 0), (None, 1), Some((None, Some(6)))),
        ((Some(4), 0), (Some(4), 1), Some((Some(4), Some(6)))),
    ] {
        let mut written = Vec::new();
        for action in edits(raw, jpeg).unwrap().actions {
            let Action::Metadata {
                source,
                target,
                rating,
                orientation,
                ..
            } = action
            else {
                panic!("{action:?}");
            };
            let name = source.path.file_name().unwrap().to_owned();
            written.push((name, target, (rating, orientation)));
        }
        let shared = (Some(4), (raw.1 > 0).then_some(6));
        let mut expected = vec![("pair.ARW".into(), WriteTarget::Sidecar, shared)];
        expected.extend(inside.map(|i| ("pair.JPG".into(), WriteTarget::AlsoEmbedded, i)));
        assert_eq!(written, expected, "{raw:?} {jpeg:?}");
    }
    for (raw, jpeg) in [((Some(5), 0), (Some(2), 0)), ((None, 1), (None, 2))] {
        let error = format!("{:#}", edits(raw, jpeg).unwrap_err());
        assert!(
            error.contains("pair.ARW") && error.contains("pair.JPG"),
            "{error}"
        );
    }
}
/// Stars on a RAW and its JPEG are read back from both, a second time too.
/// Other apps find them inside the JPEG, unless that is switched off, and an
/// XMP file that is only about one of the two stays in use for it.
#[test]
fn a_pairs_stars_are_saved_for_both_files() {
    let policies = [
        WritePolicy::EmbedWhenSupported,
        WritePolicy::SidecarOnly,
        WritePolicy::EmbedOrRotatePixels,
    ];
    for (raw, policy, own) in ["pair.ARW", "pair.NEF"]
        .into_iter()
        .flat_map(|raw| policies.map(|policy| (raw, policy)))
        .flat_map(|(raw, policy)| [None, Some("pair.JPG"), Some(raw)].map(|own| (raw, policy, own)))
    {
        let case = format!("{raw} {policy:?} {own:?}");
        let temp = tempfile::tempdir().unwrap();
        let elsewhere = tempfile::tempdir().unwrap();
        let at = |name: &str| temp.path().join(name);
        std::fs::write(at(raw), b"fixture").unwrap();
        std::fs::copy(fixture(), at("pair.JPG")).unwrap();
        if let Some(own) = own {
            metadata::write_xmp(metadata::own_sidecar(&at(own)), Some(1), Some(8)).unwrap();
        }
        let upright = metadata::read(&at("pair.JPG")).orientation;
        let raw_before = metadata::read(&at(raw)).orientation;
        let inside_before = metadata::read(&fixture()).rating;
        let upright_inside = metadata::read(&fixture()).orientation;
        // The JPEG is turned as well, also once there is an XMP file. The last
        // time the RAW is gone: the JPEG must not keep its old stars inside.
        for (rating, turns) in [(4, 1), (2, 2), (0, 3)] {
            if turns == 3 {
                std::fs::remove_file(at(raw)).unwrap();
            }
            let turned = metadata::rotate_orientation(upright, turns);
            let c = Catalog::scan(temp.path(), || false, |_| {}).unwrap();
            let decisions = (c.media.iter())
                .map(|m| {
                    let decision = Decision {
                        rating: Some(rating),
                        turns: u8::from(m.kind != MediaKind::Raw),
                        ..Default::default()
                    };
                    (m.id, decision)
                })
                .collect();
            let journal = elsewhere.path().join("journal");
            let plan = plan(&c, &decisions, policy);
            let report = operations::execute(&plan, &journal, || false, |_, _| {}).unwrap();
            assert!(report.errors.is_empty(), "{case}: {:?}", report.errors);
            for name in [raw, "pair.JPG"].iter().filter(|name| at(name).exists()) {
                assert_eq!(metadata::read(&at(name)).rating, rating, "{case}: {name}");
            }
            assert_eq!(
                metadata::read(&at("pair.JPG")).orientation,
                turned,
                "{case}"
            );
            // The RAW turns with it only when the shared XMP has to hold it.
            let shared_turn = policy == WritePolicy::SidecarOnly && own.is_none();
            let expected = if shared_turn { turned } else { raw_before };
            if turns < 3 {
                assert_eq!(metadata::read(&at(raw)).orientation, expected, "{case}");
            }
            assert_eq!(at("pair.xmp").exists(), own.is_none(), "{case}");
            let alone = elsewhere.path().join("alone.JPG");
            std::fs::copy(at("pair.JPG"), &alone).unwrap();
            let embeds = policy.embeds() && own != Some("pair.JPG");
            let expected = if embeds { rating } else { inside_before };
            let inside = metadata::read(&alone);
            assert_eq!(inside.rating, expected, "{case}");
            let expected = if embeds { turned } else { upright_inside };
            assert_eq!(inside.orientation, expected, "{case}");
        }
    }
}
/// Apply stopped after the first file of a pair: what is not saved yet stays
/// staged, and what is saved is never done again.
#[test]
fn a_half_saved_pair_keeps_only_what_is_not_saved_yet() {
    // The turn of the RAW and of the JPEG, whether the JPEG has its own XMP
    // file, and whether each is done after the first write.
    for (raw_turn, jpeg_turn, own, done) in [
        (0, 0, false, [true, true]),
        (0, 1, false, [true, false]),
        (1, 1, true, [true, false]),
    ] {
        let temp = tempfile::tempdir().unwrap();
        let journal = tempfile::tempdir().unwrap();
        let folder = temp.path().canonicalize().unwrap();
        let (raw, jpeg) = (folder.join("pair.ARW"), folder.join("pair.JPG"));
        std::fs::write(&raw, b"fixture").unwrap();
        std::fs::copy(fixture(), &jpeg).unwrap();
        if own {
            metadata::write_xmp(metadata::own_sidecar(&jpeg), Some(1), None).unwrap();
        }
        let c = Catalog::scan(&folder, || false, |_| {}).unwrap();
        let decisions =
            HashMap::from([(&raw, raw_turn), (&jpeg, jpeg_turn)].map(|(path, turns)| {
                let decision = Decision {
                    rating: Some(4),
                    turns,
                    ..Default::default()
                };
                (MediaId::for_path(path), decision)
            }));
        let plan = plan(&c, &decisions, WritePolicy::EmbedWhenSupported);
        let written = || metadata::read(&raw).rating == 4;
        let report = operations::execute(&plan, journal.path(), written, |_, _| {}).unwrap();
        let counts = (report.completed.len(), report.remaining.actions.len());
        assert_eq!(counts, (1, 1));
        let applied = report.applied_decisions();
        assert_eq!(
            [&raw, &jpeg].map(|path| applied.contains(&MediaId::for_path(path))),
            done
        );
        let retried =
            operations::execute(&report.remaining, journal.path(), || false, |_, _| {}).unwrap();
        assert!(retried.errors.is_empty(), "{:?}", retried.errors);
        assert_eq!(metadata::read(&jpeg).rating, 4);
    }
}
/// Two names can lead to one XMP file: by letter case where the disk ignores
/// it, or because one photo's full name is the other's name. Each staged turn
/// is made once, also when Apply runs again, and no other photo gets it.
#[test]
fn photos_that_meet_in_one_xmp_file_are_turned_once() {
    let full_name = Some("IMG.CR2.xmp");
    let jpeg_stars = [(None, 1), (Some(4), 1)];
    // The RAW and the JPEG, an XMP file that is there, and the stars and turn
    // staged for each.
    for (raw, jpeg, xmp, staged) in [
        ("IMG.CR2", "img.jpg", None, jpeg_stars),
        ("IMG.CR2", "IMG.CR2.jpg", full_name, jpeg_stars),
        // The JPEG comes first by name, and makes the RAW's own XMP file.
        ("img.CR2", "IMG.CR2.jpg", None, jpeg_stars),
        ("img.CR2", "IMG.CR2.jpg", None, [(Some(5), 1), (None, 1)]),
        // The JPEG is first in the file they share.
        (
            "img.CR2",
            "IMG.CR2.jpg",
            full_name,
            [(Some(5), 0), (None, 1)],
        ),
        // The RAW can't make "IMG.xmp": "IMG.jpg" would stop reading its own.
        ("IMG.CR2", "IMG.CR2.jpg", Some("IMG.jpg.xmp"), jpeg_stars),
    ] {
        for policy in [WritePolicy::SidecarOnly, WritePolicy::EmbedWhenSupported] {
            let case = format!("{raw} {jpeg} {xmp:?} {staged:?} {policy:?}");
            let temp = tempfile::tempdir().unwrap();
            let journal = tempfile::tempdir().unwrap();
            // A folder name without letters can't show what the disk does.
            let folder = temp.path().canonicalize().unwrap().join("2025");
            std::fs::create_dir(&folder).unwrap();
            let photos = [raw, jpeg].map(|name| folder.join(name));
            std::fs::write(&photos[0], b"fixture").unwrap();
            std::fs::copy(fixture(), &photos[1]).unwrap();
            let expected = Fingerprint::read(&photos[1]).unwrap();
            metadata::write_embedded(&photos[1], expected, None, Some(1)).unwrap();
            if let Some(xmp) = xmp {
                metadata::write_xmp(folder.join(xmp), Some(3), None).unwrap();
            }
            let other = (xmp == Some("IMG.jpg.xmp")).then(|| folder.join("IMG.jpg"));
            if let Some(other) = &other {
                std::fs::copy(&photos[1], other).unwrap();
            }
            let mut decisions: HashMap<_, _> = (photos.iter().zip(staged))
                .map(|(path, (rating, turns))| {
                    let decision = Decision {
                        rating,
                        turns,
                        ..Default::default()
                    };
                    (MediaId::for_path(path), decision)
                })
                .collect();
            let mut errors = Vec::new();
            for _ in 0..2 {
                let c = Catalog::scan(&folder, || false, |_| {}).unwrap();
                let plan = plan(&c, &decisions, policy);
                let report = operations::execute(&plan, journal.path(), || false, |_, _| {});
                let report = report.unwrap();
                for id in report.applied_decisions() {
                    decisions.remove(&id);
                }
                errors.extend(report.errors);
            }
            let read = |path: &Path| {
                let saved = metadata::read(path);
                (saved.rating, saved.orientation)
            };
            for (path, (rating, turns)) in photos.iter().zip(staged) {
                let saved = read(path);
                if let Some(rating) = rating {
                    assert_eq!(saved.0, rating, "{case}: {path:?} {errors:?}");
                }
                if turns > 0 {
                    assert_eq!(saved.1, 6, "{case}: {path:?} {errors:?}");
                }
            }
            if let Some(other) = &other {
                assert_eq!(read(other), (3, 1), "{case}");
            }
            assert!(errors.is_empty(), "{case}: {errors:?}");
            assert!(decisions.is_empty(), "{case}");
        }
    }
}
/// A choice changed while an Apply waits for Retry is not lost: Retry saves
/// what it listed, and what is still missing stays staged. Applying that ends
/// with the photos as if the last choices had been applied right away.
#[test]
fn a_choice_changed_before_retry_stays_staged() {
    use operations::recovery::{Context, Store};
    use photosort::core::session::Session;
    let of = |rating, turns| Decision {
        rating,
        turns,
        ..Default::default()
    };
    let trashed = |rating| Decision {
        rejected: true,
        rating,
        ..Default::default()
    };
    let none = Decision::default;
    let embed = WritePolicy::EmbedWhenSupported;
    // What Apply listed, what is staged when Retry runs, and what is left.
    // Each for a RAW and its JPEG, which share an XMP file.
    let mut cases = vec![
        (
            "other stars",
            [of(Some(4), 0), of(Some(4), 0)],
            [of(Some(5), 0), of(Some(5), 0)],
            [of(Some(5), 0), of(Some(5), 0)],
        ),
        (
            "nothing new",
            [of(Some(4), 1), of(Some(4), 0)],
            [of(Some(4), 1), of(Some(4), 0)],
            [none(), none()],
        ),
        (
            "stars added to a turn",
            [of(None, 1), none()],
            [of(Some(5), 1), of(Some(5), 0)],
            [of(Some(5), 0), of(Some(5), 0)],
        ),
        (
            "turned further",
            [of(None, 1), of(None, 1)],
            [of(None, 3), of(None, 3)],
            [of(None, 2), of(None, 2)],
        ),
        (
            "turned back",
            [of(Some(4), 1), of(Some(4), 1)],
            [of(Some(4), 0), of(Some(4), 0)],
            [of(None, 3), of(None, 3)],
        ),
        (
            "turned back, with nothing else staged",
            [of(None, 1), of(None, 1)],
            [none(), none()],
            [of(None, 3), of(None, 3)],
        ),
        (
            "one of the two turned back",
            [of(None, 1), of(None, 1)],
            [none(), of(None, 1)],
            [none(), none()],
        ),
        (
            "turned back beside one marked for the Trash",
            [of(None, 1), of(None, 1)],
            [
                none(),
                Decision {
                    turns: 1,
                    ..trashed(None)
                },
            ],
            [of(None, 3), trashed(None)],
        ),
        (
            "the JPEG turned in place of the RAW",
            [of(None, 1), none()],
            [none(), of(None, 3)],
            [none(), of(None, 2)],
        ),
        (
            "the JPEG turned like the RAW, which turns it already",
            [of(None, 1), none()],
            [of(None, 1), of(None, 1)],
            [none(), none()],
        ),
        (
            "marked for the Trash",
            [of(Some(4), 0), of(Some(4), 0)],
            [of(Some(4), 0), trashed(Some(4))],
            [none(), trashed(None)],
        ),
    ]
    .into_iter()
    .map(|(case, listed, now, left)| (case, Some(true), embed, listed, now, left))
    .collect::<Vec<_>>();
    // Nothing new, where the turn goes inside the JPEG and the stars in both,
    // and where only the XMP file has the stars.
    for (xmp, policy, turns) in [(false, embed, 1), (true, WritePolicy::SidecarOnly, 0)] {
        let listed = || [of(Some(4), 0), of(Some(4), turns)];
        let left = [none(), none()];
        cases.push(("unchanged", Some(xmp), policy, listed(), listed(), left));
    }
    // The change goes inside a JPEG of its own.
    cases.push((
        "alone",
        None,
        embed,
        [none(), of(Some(4), 1)],
        [none(), of(Some(5), 2)],
        [none(), of(Some(5), 1)],
    ));
    // The JPEG and the XMP file: also a JPEG with the RAW's full name.
    let names = [("pair.JPG", "pair.xmp"), ("pair.ARW.JPG", "pair.ARW.xmp")];
    let cases = names.map(|names| cases.iter().cloned().map(move |case| (names, case)));
    // `pair` is whether the two have an XMP file already.
    for ((jpeg, xmp_name), (case, pair, policy, listed, now, left)) in cases.into_iter().flatten() {
        // Without an XMP file, only the first two names share one.
        if jpeg == "pair.ARW.JPG" && pair != Some(true) {
            continue;
        }
        let case = format!("{case}: {jpeg}");
        let (temp, direct) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        let journals = tempfile::tempdir().unwrap();
        let folder = temp.path().canonicalize().unwrap();
        let store = Store::new(journals.path().canonicalize().unwrap());
        let paths = [folder.join("pair.ARW"), folder.join(jpeg)];
        std::fs::copy(fixture(), &paths[1]).unwrap();
        if let Some(xmp) = pair {
            std::fs::write(&paths[0], b"fixture").unwrap();
            if xmp {
                metadata::write_xmp(folder.join(xmp_name), Some(1), Some(1)).unwrap();
            }
        }
        for file in std::fs::read_dir(&folder).unwrap() {
            let file = file.unwrap();
            std::fs::copy(file.path(), direct.path().join(file.file_name())).unwrap();
        }
        let ids = [&paths[0], &paths[1]].map(|path| MediaId::for_path(path));
        let staged = |choices: [Decision; 2]| -> HashMap<MediaId, Decision> {
            let choices = ids.into_iter().zip(choices);
            choices.filter(|(_, d)| !d.is_empty()).collect()
        };
        let scan = || Catalog::scan(&folder, || false, |_| {}).unwrap();
        let context = |catalog: &Catalog, decisions: &HashMap<MediaId, Decision>| {
            let index = (catalog.media.iter().enumerate())
                .map(|(i, m)| (m.id, i))
                .collect();
            let session = Session {
                decisions: decisions.clone(),
                ..Default::default()
            };
            Context::capture_catalog(false, catalog, &index, session, Default::default())
        };
        let catalog = scan();
        let (listed, now) = (staged(listed), staged(now));
        let first = plan(&catalog, &listed, policy);
        let stopped = store
            .execute_stoppable(
                &context(&catalog, &listed),
                &first,
                None,
                || false,
                || true,
                |_, _| {},
            )
            .unwrap();
        assert!(stopped.completed.is_empty(), "{case}");
        let retried = store
            .execute(
                &context(&catalog, &now),
                &stopped.remaining,
                stopped.recovery.as_ref(),
                || false,
                |_, _| {},
            )
            .unwrap();
        assert!(retried.errors.is_empty(), "{case}: {:?}", retried.errors);
        // Read again as when the folder is opened later.
        let mut session = Session::load(&folder).unwrap();
        let catalog = scan();
        session.reconcile(&catalog.media);
        assert_eq!(session.decisions, staged(left), "{case}");
        if session.decisions.values().any(|d| d.rejected) {
            continue;
        }
        let rest = plan(&catalog, &session.decisions, policy);
        let report = operations::execute(&rest, journals.path(), || false, |_, _| {}).unwrap();
        assert!(report.errors.is_empty(), "{case}: {:?}", report.errors);
        let catalog = Catalog::scan(direct.path(), || false, |_| {}).unwrap();
        let chosen = (catalog.media.iter())
            .filter_map(|m| Some((m.id, now.get(&MediaId::for_path(&folder.join(m.name())))?)))
            .map(|(id, decision)| (id, decision.clone()))
            .collect();
        let at_once = plan(&catalog, &chosen, policy);
        let report = operations::execute(&at_once, journals.path(), || false, |_, _| {}).unwrap();
        assert!(report.errors.is_empty(), "{case}: {:?}", report.errors);
        for m in &catalog.media {
            let [saved, expected] = [&folder.join(m.name()), &m.path].map(|path| {
                let saved = metadata::read(path);
                (saved.rating, saved.orientation)
            });
            assert_eq!(saved, expected, "{case}: {}", m.name());
        }
    }
}
/// Nothing can go inside a write-protected JPEG, so an XMP file has it all:
/// the one of its RAW, or its own when the RAW has its own too. An XMP file
/// that says so already, from a run that was cut off, is not a clash.
#[test]
fn a_write_protected_jpeg_is_saved_in_an_xmp_file() {
    for (raw, own) in [(true, false), (true, true), (false, false)] {
        let temp = tempfile::tempdir().unwrap();
        let journal = tempfile::tempdir().unwrap();
        let jpeg = temp.path().join("pair.JPG");
        if raw {
            std::fs::write(temp.path().join("pair.ARW"), b"fixture").unwrap();
        }
        if own {
            let xmp = metadata::own_sidecar(&temp.path().join("pair.ARW"));
            metadata::write_xmp(xmp, Some(1), None).unwrap();
        }
        std::fs::copy(fixture(), &jpeg).unwrap();
        let mut permissions = std::fs::metadata(&jpeg).unwrap().permissions();
        permissions.set_readonly(true);
        std::fs::set_permissions(&jpeg, permissions).unwrap();
        let c = Catalog::scan(temp.path(), || false, |_| {}).unwrap();
        let decisions = (c.media.iter())
            .map(|m| {
                let decision = Decision {
                    rating: Some(4),
                    turns: u8::from(m.kind != MediaKind::Raw),
                    ..Default::default()
                };
                (m.id, decision)
            })
            .collect();
        let turned = metadata::rotate_orientation(metadata::read(&jpeg).orientation, 1);
        let plan = plan(&c, &decisions, WritePolicy::EmbedWhenSupported);
        for run in ["first", "again"] {
            let report = operations::execute(&plan, journal.path(), || false, |_, _| {}).unwrap();
            assert!(
                report.errors.is_empty(),
                "{raw} {own} {run}: {:?}",
                report.errors
            );
            let saved = metadata::read(&jpeg);
            assert_eq!(
                (saved.rating, saved.orientation),
                (4, turned),
                "{raw} {own} {run}"
            );
        }
    }
}
#[test]
fn every_raw_format_uses_a_sidecar() {
    let writable = Metadata {
        embedded_metadata_writable: true,
        ..Default::default()
    };
    for extension in [
        "ARW", "cr2", "CR3", "nef", "dng", "orf", "raf", "rw2", "pef", "TIF", "tiff",
    ] {
        let path = PathBuf::from(format!("photo.{extension}"));
        for policy in [
            WritePolicy::EmbedWhenSupported,
            WritePolicy::EmbedOrRotatePixels,
        ] {
            let target = metadata::write_target(&path, &writable, policy);
            assert_eq!(target, WriteTarget::Sidecar, "{extension}");
        }
    }
}
#[test]
fn unsupported_formats_retain_reviewed_sidecar_fallback() {
    let temp = tempfile::tempdir().unwrap();
    image::RgbImage::new(12, 8)
        .save(temp.path().join("photo.bmp"))
        .unwrap();
    let c = Catalog::scan(temp.path(), || false, |_| {}).unwrap();
    let source = &c.media[0];
    let before = std::fs::read(&source.path).unwrap();
    let p = plan(
        &c,
        &HashMap::from([(
            source.id,
            Decision {
                rating: Some(3),
                turns: 1,
                ..Default::default()
            },
        )]),
        WritePolicy::EmbedWhenSupported,
    );
    assert!(matches!(
        p.actions[0],
        Action::Metadata {
            target: WriteTarget::Sidecar,
            ..
        }
    ));
    let report =
        operations::execute(&p, &temp.path().join("journal"), || false, |_, _| {}).unwrap();
    assert!(report.errors.is_empty(), "{:?}", report.errors);
    assert_eq!(std::fs::read(&source.path).unwrap(), before);
    let updated = metadata::read(&source.path);
    assert_eq!((updated.rating, updated.orientation), (3, 6));
}
fn jpeg_scan(bytes: &[u8]) -> &[u8] {
    assert_eq!(&bytes[..2], &[0xff, 0xd8]);
    let mut p = 2;
    loop {
        assert_eq!(bytes[p], 0xff);
        let marker = bytes[p + 1];
        if marker == 0xda {
            return &bytes[p..];
        }
        let n = u16::from_be_bytes([bytes[p + 2], bytes[p + 3]]) as usize;
        p += 2 + n;
    }
}
#[test]
fn embedded_edits_preserve_jpeg_pixels_unrelated_metadata_and_hardlinked_sources() {
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("métadonnées.jpg");
    std::fs::copy(fixture(), &path).unwrap();
    let alias = temp.path().join("independent-copy.jpg");
    std::fs::hard_link(&path, &alias).unwrap();
    let before = std::fs::read(&path).unwrap();
    let meta = metadata::read(&path);
    assert!(meta.embedded_metadata_writable);
    let expected = Fingerprint::read(&path).unwrap();
    metadata::write_embedded(&path, expected, Some(5), Some(3)).unwrap();
    let after = std::fs::read(&path).unwrap();
    assert_ne!(before, after);
    assert_eq!(jpeg_scan(&before), jpeg_scan(&after));
    assert_eq!(std::fs::read(&alias).unwrap(), before);
    let updated = metadata::read(&path);
    assert_eq!((updated.rating, updated.orientation), (5, 3));
    assert_eq!(updated.camera, meta.camera);
    assert_eq!(updated.lens, meta.lens);
    assert_eq!(updated.captured, meta.captured);
    assert!(!metadata::sidecar(&path).exists());
    assert!(!temp.path().read_dir().unwrap().any(|e| {
        e.unwrap()
            .file_name()
            .to_string_lossy()
            .starts_with(".photosort-")
    }));
    metadata::write_embedded(&path, Fingerprint::read(&path).unwrap(), Some(0), None).unwrap();
    assert_eq!(metadata::read(&path).rating, 0);
}
#[test]
fn failed_or_stale_embedded_writes_preserve_sources_and_retry_plan() {
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("photo.jpg");
    std::fs::copy(fixture(), &path).unwrap();
    let before = std::fs::read(&path).unwrap();
    let c = Catalog::scan(temp.path(), || false, |_| {}).unwrap();
    let p = plan(
        &c,
        &HashMap::from([(
            c.media[0].id,
            Decision {
                rating: Some(2),
                ..Default::default()
            },
        )]),
        WritePolicy::EmbedWhenSupported,
    );
    assert!(matches!(
        p.actions[0],
        Action::Metadata {
            target: WriteTarget::Embedded,
            ..
        }
    ));
    metadata::write_sidecar(&path, Some(1), None).unwrap();
    let report =
        operations::execute(&p, &temp.path().join("journal"), || false, |_, _| {}).unwrap();
    assert_eq!(report.errors.len(), 1);
    assert_eq!(report.remaining.actions.len(), 1);
    assert!(report.completed.is_empty());
    assert_eq!(std::fs::read(&path).unwrap(), before);
    assert!(metadata::write_embedded(&path, c.media[0].fingerprint, Some(6), None).is_err());
    assert_eq!(std::fs::read(&path).unwrap(), before);
    let unsupported = temp.path().join("bad.bmp");
    image::RgbImage::new(8, 8).save(&unsupported).unwrap();
    let old = std::fs::read(&unsupported).unwrap();
    assert!(
        metadata::write_embedded(
            &unsupported,
            Fingerprint::read(&unsupported).unwrap(),
            Some(3),
            None
        )
        .is_err()
    );
    assert_eq!(std::fs::read(&unsupported).unwrap(), old);
    std::fs::write(&path, b"externally replaced").unwrap();
    assert!(metadata::write_embedded(&path, c.media[0].fingerprint, Some(3), None).is_err());
    assert_eq!(std::fs::read(&path).unwrap(), b"externally replaced");
    assert!(!temp.path().read_dir().unwrap().any(|e| {
        e.unwrap()
            .file_name()
            .to_string_lossy()
            .starts_with(".photosort-metadata-")
    }));
}
#[test]
fn the_file_worker_plans_embedded_edits_and_the_image_actor_reads_nothing_again() {
    use photosort::core::jobs::{Event, IoWork, Runtime};
    use std::{
        sync::{Arc, atomic::AtomicBool},
        time::{Duration, Instant},
    };
    let temp = tempfile::tempdir().unwrap();
    std::fs::copy(fixture(), temp.path().join("photo.jpg")).unwrap();
    let c = Arc::new(Catalog::scan(temp.path(), || false, |_| {}).unwrap());
    let media = c.media[0].clone();
    let mut rt = Runtime::with_cache(|| {}, temp.path().join("cache"));
    rt.index_metadata(Arc::new(c.media.clone())).unwrap();
    let indexed_deadline = Instant::now() + crate::test_support::worker_patience();
    loop {
        assert!(Instant::now() < indexed_deadline);
        match rt.events.recv_timeout(Duration::from_millis(200)) {
            Ok(e) => match e.event {
                Event::MetadataBatch {
                    done, total, stats, ..
                } if done == total => {
                    assert_eq!((stats.metadata_reads, stats.decodes), (1, 0));
                    break;
                }
                Event::Error(e) => panic!("{e}"),
                _ => {}
            },
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {}
            Err(e) => panic!("{e}"),
        }
    }
    // The file worker plans it, from the file itself.
    rt.io(IoWork::PlanDecisions {
        catalog: c,
        decisions: HashMap::from([(
            media.id,
            Decision {
                rating: Some(2),
                ..Default::default()
            },
        )]),
        followers: None,
        created: Vec::new(),
        tidy: Vec::new(),
        policy: WritePolicy::EmbedWhenSupported,
        cancelled: Arc::new(AtomicBool::new(false)),
    })
    .unwrap();
    let deadline = Instant::now() + crate::test_support::worker_patience();
    let mut planned = false;
    loop {
        assert!(Instant::now() < deadline);
        match rt.events.recv_timeout(Duration::from_millis(200)) {
            Ok(e) => match e.event {
                Event::Planned(p) => {
                    assert!(matches!(
                        p.actions[0],
                        Action::Metadata {
                            target: WriteTarget::Embedded,
                            ..
                        }
                    ));
                    planned = true;
                    rt.show(media.clone(), true).unwrap();
                }
                Event::Asset {
                    stats: Some(stats), ..
                } => {
                    assert!(planned);
                    // The metadata readers' record, not another header read.
                    assert_eq!((stats.metadata_reads, stats.decodes), (0, 1));
                    assert_eq!(stats.metadata_disk_hits, 1);
                    break;
                }
                Event::Error(e) => panic!("{e}"),
                _ => {}
            },
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {}
            Err(e) => panic!("{e}"),
        }
    }
    rt.shutdown();
}
#[test]
#[ignore = "copies the reference photos and verifies native metadata edits and pixel preservation"]
fn sample_photo_copies_embed_ratings_and_rotations_without_changing_pixels() {
    let samples =
        PathBuf::from(std::env::var_os("PHOTOSORT_SAMPLE_DIR").expect("Set PHOTOSORT_SAMPLE_DIR"));
    let temp = tempfile::tempdir().unwrap();
    let mut pipeline = Pipeline::new(128 * 1024 * 1024, temp.path().join("cache"));
    for original in Catalog::scan(&samples, || false, |_| {}).unwrap().media {
        // RAW and TIFF files are never edited.
        let tiff = original
            .path
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("tif") || e.eq_ignore_ascii_case("tiff"));
        if original.kind != MediaKind::Photo || tiff {
            continue;
        }
        let original_bytes = std::fs::read(&original.path).unwrap();
        let path = temp.path().join(original.name());
        std::fs::copy(&original.path, &path).unwrap();
        let media = Media {
            id: MediaId::for_path(&path),
            fingerprint: Fingerprint::read(&path).unwrap(),
            path,
            kind: original.kind,
        };
        let before = pipeline.load(&media).unwrap();
        assert!(
            before.metadata.embedded_metadata_writable,
            "{}",
            media.name()
        );
        metadata::write_embedded(&media.path, media.fingerprint, Some(5), None).unwrap();
        let after = pipeline.load(&media).unwrap();
        assert_eq!(after.metadata.rating, 5);
        assert_eq!(
            after.pixels,
            before.pixels,
            "{} pixels changed",
            media.name()
        );
        assert_eq!(after.metadata.camera, before.metadata.camera);
        assert_eq!(after.metadata.orientation, before.metadata.orientation);
        let turned = metadata::rotate_orientation(before.metadata.orientation, 1);
        metadata::write_embedded(
            &media.path,
            Fingerprint::read(&media.path).unwrap(),
            None,
            Some(turned),
        )
        .unwrap();
        assert_eq!(metadata::read(&media.path).orientation, turned);
        metadata::write_embedded(
            &media.path,
            Fingerprint::read(&media.path).unwrap(),
            None,
            Some(before.metadata.orientation),
        )
        .unwrap();
        let restored = pipeline.load(&media).unwrap();
        assert_eq!(
            restored.pixels,
            before.pixels,
            "{} pixels changed after rotation round-trip",
            media.name()
        );
        assert_eq!(std::fs::read(&original.path).unwrap(), original_bytes);
        assert!(!metadata::sidecar(&media.path).exists());
        eprintln!(
            "{}: embedded rating and rotation round-trip verified, canonical pixels unchanged",
            media.name()
        );
    }
}

#[test]
fn embedded_rotation_preserves_unapplied_ratings_and_saved_focus_across_reload() {
    use photosort::core::{
        session::Session,
        views::{Bookmark, Saved},
    };
    let temp = tempfile::tempdir().unwrap();
    std::fs::copy(fixture(), temp.path().join("photo.jpg")).unwrap();
    let c = Catalog::scan(temp.path(), || false, |_| {}).unwrap();
    let m = &c.media[0];
    let p = plan(
        &c,
        &HashMap::from([(
            m.id,
            Decision {
                turns: 1,
                ..Default::default()
            },
        )]),
        WritePolicy::EmbedWhenSupported,
    );
    let mut session = Session {
        suggested: Default::default(),
        pick_suggested: Default::default(),
        rotations_staged: Default::default(),
        rotations_by_hand: Default::default(),
        trash_steps: Default::default(),
        by_hand: Default::default(),
        pick_subject_hand: Default::default(),
        pick_similar_hand: Default::default(),
        pair_choices: Default::default(),
        organize: None,
        manual_groups: Default::default(),
        scene_groups: Default::default(),
        decisions: HashMap::from([(
            m.id,
            Decision {
                rating: Some(2),
                ..Default::default()
            },
        )]),
        fingerprints: HashMap::from([(m.id, m.fingerprint)]).into(),
        waiting: None,
    };
    let mut views = Saved::default();
    views.bookmarks.insert(
        Step::Cull,
        Bookmark {
            active: Some(m.id),
            selected: vec![m.id],
            ..Default::default()
        },
    );
    views.fingerprints.insert(m.id, m.fingerprint);
    views
        .bookmarks
        .get_mut(&Step::Cull)
        .unwrap()
        .browse
        .folder
        .path = Some(temp.path().to_path_buf());
    let report =
        operations::execute(&p, &temp.path().join("journal"), || false, |_, _| {}).unwrap();
    assert!(report.errors.is_empty(), "{:?}", report.errors);
    assert_eq!(report.relocated.len(), 1);
    assert_eq!(report.relocated[0].0, report.relocated[0].1);
    session.apply_verified_identities(&report.relocated);
    views.relocate(&report.relocated);
    let refreshed = Catalog::scan(temp.path(), || false, |_| {}).unwrap();
    session.reconcile(&refreshed.media);
    views.reconcile(&refreshed.media);
    assert_eq!(session.decisions[&m.id].rating, Some(2));
    assert_eq!(views.bookmarks[&Step::Cull].active, Some(m.id));
    assert_eq!(views.bookmarks[&Step::Cull].selected, vec![m.id]);
    assert_eq!(
        views.bookmarks[&Step::Cull].browse.folder.path.as_deref(),
        Some(temp.path())
    );
    assert_eq!(metadata::read(&m.path).orientation, 3);
}

#[cfg(unix)]
#[test]
fn embedded_updates_preserve_permissions_and_refuse_symlink_sources() {
    use std::os::unix::fs::{PermissionsExt, symlink};
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("photo.jpg");
    std::fs::copy(fixture(), &path).unwrap();
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o640)).unwrap();
    metadata::write_embedded(&path, Fingerprint::read(&path).unwrap(), Some(3), None).unwrap();
    assert_eq!(
        std::fs::metadata(&path).unwrap().permissions().mode() & 0o777,
        0o640
    );
    let link = temp.path().join("link.jpg");
    symlink(&path, &link).unwrap();
    let before = std::fs::read(&path).unwrap();
    assert!(
        metadata::write_embedded(&link, Fingerprint::read(&path).unwrap(), Some(1), None).is_err()
    );
    assert_eq!(std::fs::read(&path).unwrap(), before);
}
