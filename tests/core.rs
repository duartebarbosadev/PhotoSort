use crate::test_support;
use image::{DynamicImage, Rgba, RgbaImage};
use photosort::core::{
    analysis::{self, Thresholds},
    catalog::Catalog,
    metadata,
    model::*,
    operations::{self, Action, Plan, Source},
    pipeline::{Pipeline, orient},
    session::Session,
};
use std::{collections::HashMap, fs, sync::Arc};
use tempfile::TempDir;

fn photo(dir: &std::path::Path, name: &str) -> Media {
    let path = dir.canonicalize().unwrap().join(name);
    image::RgbImage::from_fn(96, 64, |x, y| {
        image::Rgb([((x * 7 + y * 3) % 255) as u8, (y * 3) as u8, (x * 2) as u8])
    })
    .save(&path)
    .unwrap();
    Media {
        id: MediaId::for_path(&path),
        kind: MediaKind::Photo,
        fingerprint: Fingerprint::read(&path).unwrap(),
        path,
    }
}
fn catalog(root: &std::path::Path) -> Catalog {
    Catalog::scan(root, || false, |_| {}).unwrap()
}
#[test]
fn scanner_is_batched_and_companions_reuse_inventory() {
    let dir = TempDir::new().unwrap();
    photo(dir.path(), "pair.JPG");
    fs::write(dir.path().join("pair.ARW"), b"raw").unwrap();
    fs::write(dir.path().join("pair.xmp"), b"xmp").unwrap();
    fs::write(dir.path().join("notes.txt"), b"notes").unwrap();
    let mut batches = 0;
    let c = Catalog::scan(dir.path(), || false, |b| batches += b.len()).unwrap();
    assert_eq!(batches, 2);
    assert_eq!(c.inventory.len(), 4);
    assert_eq!(
        c.companion_index()[&dir.path().canonicalize().unwrap().join("pair")].len(),
        3
    );
}
#[test]
fn scan_cancellation_does_not_emit_completed_catalog() {
    let d = TempDir::new().unwrap();
    photo(d.path(), "a.png");
    assert!(Catalog::scan(d.path(), || true, |_| panic!("cancelled scan emitted")).is_err());
}
#[cfg(unix)]
#[test]
fn scanner_never_follows_directory_or_file_symlinks() {
    let d = TempDir::new().unwrap();
    let external = TempDir::new().unwrap();
    photo(external.path(), "a.png");
    std::os::unix::fs::symlink(external.path(), d.path().join("link")).unwrap();
    assert!(catalog(d.path()).media.is_empty());
}
#[test]
fn every_step_shares_one_decode_and_one_thumbnail() {
    let d = TempDir::new().unwrap();
    let m = photo(d.path(), "a.png");
    let cache = TempDir::new().unwrap();
    let mut p = Pipeline::new(4 * 1024 * 1024, cache.path().to_owned());
    let first = p.load(&m).unwrap();
    for _step in Step::ALL {
        let next = p.load(&m).unwrap();
        assert!(Arc::ptr_eq(&first.pixels, &next.pixels));
        assert!(Arc::ptr_eq(&first.thumbnail, &next.thumbnail));
    }
    assert_eq!(p.stats.decodes, 1);
    assert_eq!(p.stats.hits, Step::ALL.len() as u64);
}
#[test]
fn proxy_survives_memory_eviction_without_redecoding_source() {
    let d = TempDir::new().unwrap();
    let m = photo(d.path(), "a.png");
    let cache = TempDir::new().unwrap();
    let mut p = Pipeline::new(1, cache.path().to_owned());
    p.load(&m).unwrap();
    assert_eq!(p.stats.resident_bytes, 0);
    p.load(&m).unwrap();
    assert_eq!(p.stats.decodes, 1);
    assert_eq!(p.stats.disk_hits, 1);
}
#[test]
fn display_previews_are_the_same_jpeg_pixels_whatever_the_cache_holds() {
    let d = TempDir::new().unwrap();
    let m = photo(d.path(), "a.png");
    let cache = TempDir::new().unwrap();
    let with = |ext: &str| {
        fs::read_dir(cache.path())
            .unwrap()
            .map(|e| e.unwrap().path())
            .filter(|p| p.extension().is_some_and(|e| e == ext))
            .collect::<Vec<_>>()
    };
    let fresh = Pipeline::new(1_000_000, cache.path().to_owned())
        .load(&m)
        .unwrap();
    // The display preview and the grid thumbnail.
    assert_eq!((with("jpg").len(), with("png").len()), (2, 0));
    // A new session reads the very pixels the first one showed.
    let mut reopened = Pipeline::new(1_000_000, cache.path().to_owned());
    assert_eq!(*reopened.load(&m).unwrap().pixels, *fresh.pixels);
    assert_eq!(reopened.stats.decodes, 0);
    // Without a disk cache the photo shows (and is analysed) the same way.
    let mut uncached = Pipeline::new(1_000_000, cache.path().join("unused"));
    uncached.configure_cache(photosort::core::cache::Limits {
        disk_mib: 0,
        ..Default::default()
    });
    assert_eq!(*uncached.load(&m).unwrap().pixels, *fresh.pixels);
}
#[test]
fn grid_thumbnails_reopen_from_their_own_artifact_without_decoding() {
    let d = TempDir::new().unwrap();
    let m = photo(d.path(), "a.png");
    let cache = TempDir::new().unwrap();
    let loaded = Pipeline::new(1_000_000, cache.path().to_owned())
        .load(&m)
        .unwrap();
    // A new session: nothing in memory, the display proxy is not decoded.
    let mut reopened = Pipeline::new(1_000_000, cache.path().to_owned());
    let thumb = reopened.cached_thumbnail(&m, || false).unwrap();
    assert_eq!(*thumb.thumbnail, *loaded.thumbnail);
    assert_eq!(thumb.metadata.width, loaded.metadata.width);
    assert_eq!(reopened.stats.decodes, 0);
    // Editing the sidecar changes the photo's key, so the old tile is not reused.
    metadata::write_sidecar(&m.path, Some(4), Some(6)).unwrap();
    assert!(reopened.cached_thumbnail(&m, || false).is_none());
}
#[test]
fn sidecar_mutation_invalidates_canonical_preview() {
    let d = TempDir::new().unwrap();
    let m = photo(d.path(), "a.png");
    let cache = TempDir::new().unwrap();
    let mut p = Pipeline::new(1_000_000, cache.path().to_owned());
    assert_eq!(p.load(&m).unwrap().pixels.dimensions(), (96, 64));
    metadata::write_sidecar(&m.path, Some(4), Some(6)).unwrap();
    let result = p.load(&m).unwrap();
    assert_eq!(result.pixels.dimensions(), (64, 96));
    assert_eq!(result.metadata.rating, 4);
    assert_eq!(p.stats.decodes, 2);
}
#[test]
fn all_exif_rotations_turn_the_shown_photo_clockwise_in_four_turn_cycles() {
    let image = DynamicImage::ImageRgba8(RgbaImage::from_fn(3, 2, |x, y| {
        Rgba([(x + y * 3) as u8, 0, 0, 255])
    }));
    for orientation in 1..=8 {
        // Mirrored values included: a turned selfie must not end up upside down.
        let turned = metadata::rotate_orientation(orientation, 1);
        assert_eq!(
            orient(image.clone(), turned).to_rgba8(),
            orient(image.clone(), orientation).rotate90().to_rgba8(),
            "one clockwise turn of orientation {orientation}"
        );
        let mut current = orientation;
        for _ in 0..4 {
            current = metadata::rotate_orientation(current, 1);
        }
        assert_eq!(current, orientation);
    }
}
#[test]
fn invalid_orientation_and_zero_gps_read_as_unset() {
    // IFD0: Orientation 9 and a GPS IFD of 0° 0' 0" N, 0° 0' 0" E, as cameras
    // without a fix write it.
    let mut tiff = b"II*\0\x08\0\0\0".to_vec();
    let entry = |tiff: &mut Vec<u8>, tag: u16, kind: u16, count: u32, value: [u8; 4]| {
        tiff.extend(tag.to_le_bytes());
        tiff.extend(kind.to_le_bytes());
        tiff.extend(count.to_le_bytes());
        tiff.extend(value);
    };
    tiff.extend(2u16.to_le_bytes());
    entry(&mut tiff, 0x0112, 3, 1, [9, 0, 0, 0]);
    entry(&mut tiff, 0x8825, 4, 1, 38u32.to_le_bytes());
    tiff.extend(0u32.to_le_bytes());
    tiff.extend(4u16.to_le_bytes());
    entry(&mut tiff, 1, 2, 2, *b"N\0\0\0");
    entry(&mut tiff, 2, 5, 3, 92u32.to_le_bytes());
    entry(&mut tiff, 3, 2, 2, *b"E\0\0\0");
    entry(&mut tiff, 4, 5, 3, 116u32.to_le_bytes());
    tiff.extend(0u32.to_le_bytes());
    for _ in 0..6 {
        tiff.extend(0u32.to_le_bytes());
        tiff.extend(1u32.to_le_bytes());
    }
    assert_eq!(tiff.len(), 140);
    let d = TempDir::new().unwrap();
    let path = d.path().join("no-fix.jpg");
    let mut encoder = jpeg_encoder::Encoder::new(fs::File::create(&path).unwrap(), 90);
    encoder
        .add_app_segment(1, [b"Exif\0\0".as_slice(), &tiff].concat())
        .unwrap();
    encoder
        .encode(&[128; 3 * 64], 8, 8, jpeg_encoder::ColorType::Rgb)
        .unwrap();
    let meta = metadata::read(&path);
    assert_eq!(meta.orientation, 1);
    assert_eq!(meta.gps, None);
}
#[test]
fn exif_mirrored_orientations_are_not_lost() {
    let image = RgbaImage::from_fn(3, 2, |x, y| Rgba([(x + y * 3) as u8, 0, 0, 255]));
    let transposed = orient(DynamicImage::ImageRgba8(image.clone()), 5).to_rgba8();
    assert_eq!(transposed.dimensions(), (2, 3));
    for y in 0..2 {
        for x in 0..3 {
            assert_eq!(transposed.get_pixel(y, x), image.get_pixel(x, y));
        }
    }
}
#[test]
fn xmp_preserves_unknown_namespaces_and_replaces_alias_attributes() {
    let xml = r#"<x:xmpmeta xmlns:x="adobe:ns:meta/"><r:RDF xmlns:r="http://www.w3.org/1999/02/22-rdf-syntax-ns#"><r:Description xmlns:score="http://ns.adobe.com/xap/1.0/" xmlns:custom="urn:mine" score:Rating="1" custom:Keep="yes"><custom:Edit>retain me</custom:Edit></r:Description></r:RDF></x:xmpmeta>"#;
    let updated = metadata::update_xmp(xml, Some(5), Some(8)).unwrap();
    assert!(updated.contains("custom:Keep=\"yes\""));
    assert!(updated.contains("retain me"));
    assert!(!updated.contains("score:Rating"));
    assert_eq!(metadata::read_xmp(&updated).unwrap(), (Some(5), Some(8)));
}
#[test]
fn xmp_replaces_element_values_without_losing_siblings() {
    let xml = r#"<rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#"><rdf:Description xmlns:xmp="http://ns.adobe.com/xap/1.0/"><xmp:Rating>2</xmp:Rating><xmp:Label>Green</xmp:Label></rdf:Description></rdf:RDF>"#;
    let updated = metadata::update_xmp(xml, Some(4), None).unwrap();
    assert!(!updated.contains("<xmp:Rating>"));
    assert!(updated.contains("Green"));
    assert_eq!(metadata::read_xmp(&updated).unwrap().0, Some(4));
}
#[test]
fn xmp_rewrite_keeps_packet_comments_entities_and_cdata_byte_for_byte() {
    let packet = |fields: &str, added: &str| {
        format!(
            "<?xpacket begin=\"\u{feff}\"?>\n<x:xmpmeta xmlns:x=\"adobe:ns:meta/\" x:xmptk=\"A &amp; B &#x41;\">\n <!-- note -->\n <rdf:RDF xmlns:rdf=\"http://www.w3.org/1999/02/22-rdf-syntax-ns#\">\n  <rdf:Description xmlns:xmp=\"http://ns.adobe.com/xap/1.0/\" xmlns:tiff=\"http://ns.adobe.com/tiff/1.0/\" xmlns:dc=\"http://purl.org/dc/elements/1.1/\">\n{fields}   <dc:title><rdf:li xml:lang=\"x-default\">Fish &amp; chips &lt;3 &#233;</rdf:li></dc:title>\n   <dc:description><![CDATA[raw <b>cdata</b> & stuff]]></dc:description>\n  </rdf:Description>\n {added}</rdf:RDF>\n</x:xmpmeta>\n<?xpacket end=\"w\"?>"
        )
    };
    let xml = packet(
        "   <xmp:Rating>3</xmp:Rating>\n   <tiff:Orientation>6</tiff:Orientation>\n",
        "",
    );
    assert_eq!(metadata::read_xmp(&xml).unwrap(), (Some(3), Some(6)));
    let updated = metadata::update_xmp(&xml, Some(5), None).unwrap();
    assert_eq!(
        updated,
        packet(
            "   \n   <tiff:Orientation>6</tiff:Orientation>\n",
            "<rdf:Description xmlns:rdf=\"http://www.w3.org/1999/02/22-rdf-syntax-ns#\" xmlns:xmp=\"http://ns.adobe.com/xap/1.0/\" xmlns:tiff=\"http://ns.adobe.com/tiff/1.0/\" rdf:about=\"\" xmp:Rating=\"5\"/>",
        )
    );
    assert_eq!(metadata::read_xmp(&updated).unwrap(), (Some(5), Some(6)));
}
#[test]
fn invalid_xmp_is_never_silently_overwritten() {
    let d = TempDir::new().unwrap();
    let m = photo(d.path(), "a.png");
    let path = m.path.with_extension("xmp");
    fs::write(&path, "not valid xmp").unwrap();
    assert!(metadata::write_sidecar(&m.path, Some(4), None).is_err());
    assert_eq!(fs::read_to_string(path).unwrap(), "not valid xmp");
}
#[test]
fn invalid_ratings_are_rejected() {
    assert!(metadata::update_xmp("", Some(6), None).is_err());
}
#[test]
fn move_plan_keeps_companions_on_same_collision_suffix() {
    let d = TempDir::new().unwrap();
    let m = photo(d.path(), "pair.jpg");
    fs::write(d.path().join("pair.arw"), b"raw").unwrap();
    fs::write(d.path().join("pair.xmp"), b"xmp").unwrap();
    let c = catalog(d.path());
    let output = TempDir::new().unwrap();
    fs::create_dir(output.path().join("Trip")).unwrap();
    fs::write(output.path().join("Trip/pair.jpg"), b"existing").unwrap();
    let labels = c.media.iter().map(|m| (m.id, "Trip".to_owned())).collect();
    let plan = operations::organize_plan(&c, &labels, output.path(), true).unwrap();
    assert_eq!(plan.actions.len(), 1);
    let Action::Move { files } = &plan.actions[0] else {
        panic!()
    };
    assert_eq!(files.len(), 3);
    for (_, to) in files {
        assert!(to.file_stem().unwrap().to_string_lossy().ends_with("_1"));
    }
    assert!(m.path.exists());
    let journals = TempDir::new().unwrap();
    let result = operations::execute(&plan, journals.path(), || false, |_, _| {}).unwrap();
    assert!(result.errors.is_empty());
    assert!(!m.path.exists());
    assert_eq!(
        fs::read(output.path().join("Trip/pair.jpg")).unwrap(),
        b"existing"
    );
    assert!(output.path().join("Trip/pair_1.xmp").exists());
}
#[test]
fn stale_sources_are_rejected_before_any_move() {
    let d = TempDir::new().unwrap();
    let m = photo(d.path(), "a.png");
    let output = TempDir::new().unwrap();
    let source = Source::capture(m.path.clone()).unwrap();
    fs::write(&m.path, b"changed").unwrap();
    let dest = output.path().join("a.png");
    let plan = Plan {
        actions: vec![Action::Move {
            files: vec![(source, dest.clone())],
        }],
        description: String::new(),
        ..Default::default()
    };
    let result = operations::execute(&plan, output.path(), || false, |_, _| {}).unwrap();
    assert_eq!(result.errors.len(), 1);
    assert!(!dest.exists());
    assert_eq!(fs::read(m.path).unwrap(), b"changed");
}
#[cfg(unix)]
#[test]
fn a_saved_plan_runs_after_its_drive_is_mounted_again_but_not_on_a_replaced_file() {
    let d = TempDir::new().unwrap();
    let output = TempDir::new().unwrap();
    let to = output.path().canonicalize().unwrap();
    let kept = photo(d.path(), "a.png");
    let replaced = photo(d.path(), "b.png");
    // Reviewed under an earlier mount: another device number, and other
    // inodes where the volume keeps a birth time to know its files by.
    let saved = |m: &Media| {
        let mut source = Source::capture(m.path.clone()).unwrap();
        source.fingerprint.identity[0] += 12;
        if source.fingerprint.identity[2..] != [0, 0] {
            source.fingerprint.identity[1] += 1000;
        }
        source
    };
    let (first, second) = (saved(&kept), saved(&replaced));
    // Another file of the same size and modified time takes b.png's place.
    test_support::replace_keeping_modified_time(
        &replaced.path,
        &vec![0; replaced.fingerprint.bytes as usize],
    );
    let plan = Plan {
        actions: vec![
            Action::Move {
                files: vec![(first, to.join("a.png"))],
            },
            Action::Move {
                files: vec![(second, to.join("b.png"))],
            },
        ],
        ..Default::default()
    };
    let result = operations::execute(&plan, output.path(), || false, |_, _| {}).unwrap();
    assert_eq!(result.errors.len(), 1, "{:?}", result.errors);
    assert!(result.errors[0].contains("File changed since review"));
    assert!(to.join("a.png").exists() && !kept.path.exists());
    assert!(replaced.path.exists() && !to.join("b.png").exists());
}
#[test]
fn late_destination_collision_is_never_overwritten() {
    let d = TempDir::new().unwrap();
    let m = photo(d.path(), "a.png");
    let output = TempDir::new().unwrap();
    let dest = output.path().join("a.png");
    let action = Action::Move {
        files: vec![(Source::capture(m.path.clone()).unwrap(), dest.clone())],
    };
    fs::write(&dest, b"precious").unwrap();
    let result = operations::execute(
        &Plan {
            actions: vec![action],
            description: String::new(),
            ..Default::default()
        },
        output.path(),
        || false,
        |_, _| {},
    )
    .unwrap();
    assert_eq!(result.errors.len(), 1);
    assert!(m.path.exists());
    assert_eq!(fs::read(dest).unwrap(), b"precious");
}
#[test]
fn cancellation_preserves_unstarted_operations() {
    let d = TempDir::new().unwrap();
    let m = photo(d.path(), "a.png");
    let plan = Plan {
        actions: vec![Action::Trash {
            files: vec![Source::capture(m.path.clone()).unwrap()],
        }],
        description: String::new(),
        ..Default::default()
    };
    let result = operations::execute(&plan, d.path(), || true, |_, _| {}).unwrap();
    assert!(result.cancelled);
    assert!(m.path.exists());
}
#[test]
fn conflicting_raw_jpeg_sidecar_edits_require_resolution() {
    let d = TempDir::new().unwrap();
    photo(d.path(), "pair.jpg");
    photo(d.path(), "pair.png");
    let c = catalog(d.path());
    let mut decisions = HashMap::new();
    decisions.insert(
        c.media[0].id,
        Decision {
            rating: Some(1),
            ..Default::default()
        },
    );
    decisions.insert(
        c.media[1].id,
        Decision {
            rating: Some(5),
            ..Default::default()
        },
    );
    assert!(operations::decisions_plan(&c, &decisions).is_err());
}
#[test]
fn saving_again_keeps_the_sidecars_own_name() {
    // On Windows and macOS "photo.XMP" also finds "photo.xmp".
    for name in ["photo.xmp", "photo.XMP"] {
        let temp = tempfile::tempdir().unwrap();
        let photo = temp.path().join("photo.ARW");
        fs::write(&photo, b"fixture").unwrap();
        metadata::write_sidecar(&photo, Some(1), None).unwrap();
        fs::rename(temp.path().join("photo.xmp"), temp.path().join(name)).unwrap();
        for rating in [2, 3] {
            metadata::write_sidecar(&photo, Some(rating), None).unwrap();
            assert_eq!(metadata::read(&photo).rating, rating);
            let mut names: Vec<_> = fs::read_dir(temp.path())
                .unwrap()
                .map(|entry| entry.unwrap().file_name().into_string().unwrap())
                .collect();
            names.sort();
            assert_eq!(names, ["photo.ARW", name]);
        }
    }
}
#[test]
fn metadata_plan_detects_external_sidecar_edits() {
    let d = TempDir::new().unwrap();
    let m = photo(d.path(), "a.png");
    let c = catalog(d.path());
    let decisions = HashMap::from([(
        m.id,
        Decision {
            rating: Some(5),
            ..Default::default()
        },
    )]);
    let plan = operations::decisions_plan(&c, &decisions).unwrap();
    metadata::write_sidecar(&m.path, Some(2), None).unwrap();
    let result = operations::execute(&plan, d.path(), || false, |_, _| {}).unwrap();
    assert_eq!(result.errors.len(), 1);
    assert_eq!(metadata::read(&m.path).rating, 2);
}
#[test]
fn session_drops_stale_decisions() {
    let d = TempDir::new().unwrap();
    let m = photo(d.path(), "a.png");
    let mut s = Session {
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
                rejected: true,
                ..Default::default()
            },
        )]),
        fingerprints: HashMap::from([(m.id, m.fingerprint)]).into(),
        waiting: None,
    };
    let mut changed = m.clone();
    changed.fingerprint.bytes += 1;
    s.reconcile(&[changed]);
    assert!(s.decisions.is_empty());
    // With nothing waiting for Retry the file is written as it always was.
    // What waits is read back, and notes that cannot be read, a later
    // build's say, are skipped: they never cost the staged choices.
    assert!(!serde_json::to_string(&s).unwrap().contains("waiting"));
    let saved = |notes: &str| -> Session {
        serde_json::from_str(&format!(
            r#"{{"decisions":{{"1":{{"rejected":true,"rating":null,"turns":0}}}},"fingerprints":{{}},"waiting_for_retry":{notes}}}"#
        ))
        .unwrap()
    };
    let read = saved(
        r#"{"kept_folders":[{"path":"/p/Locked","for_trash":true,"why":{"in_use":"desktop.ini"}}],"staged":true}"#,
    );
    let waiting = read.waiting.unwrap();
    assert!(waiting.staged && waiting.kept_folders[0].path.ends_with("Locked"));
    let later = saved(r#"{"kept_folders":[{"path":"/p/Locked","why":{"later_reason":1}}]}"#);
    assert!(later.waiting.is_none() && later.decisions[&MediaId(1)].rejected);
}
#[cfg(unix)]
#[test]
fn session_keeps_choices_when_only_the_device_and_inode_numbers_changed() {
    // As saved by the version that compared all of the identity, which is
    // [device, inode, birth seconds, birth nanoseconds].
    let mut s: Session = serde_json::from_str(
        r#"{"decisions":{"1":{"rejected":true,"rating":null,"turns":0},
                         "2":{"rejected":false,"rating":4,"turns":1},
                         "3":{"rejected":false,"rating":2,"turns":0}},
            "staged_suggestions":[1],
            "fingerprints":{
                "1":{"bytes":10,"modified_ns":5,"identity":[16777237,9,1794395126,7]},
                "2":{"bytes":20,"modified_ns":6,"identity":[16777237,11,1794395126,8]},
                "3":{"bytes":30,"modified_ns":7,"identity":[16777237,12,0,0]}}}"#,
    )
    .unwrap();
    let seen = |id, bytes, modified_ns, identity| Media {
        id: MediaId(id),
        path: format!("/missing/{id}.jpg").into(),
        kind: MediaKind::Photo,
        fingerprint: Fingerprint {
            bytes,
            modified_ns,
            identity,
        },
    };
    // The drive was plugged in again: a new device number and other inodes.
    // The third file's volume keeps no birth time, so its inode is all that
    // tells it from another file of its size and modified time.
    let mut now = vec![
        seen(1, 10, 5, [16777249, 40, 1794395126, 7]),
        seen(2, 20, 6, [16777249, 41, 1794395126, 8]),
        seen(3, 30, 7, [16777249, 12, 0, 0]),
    ];
    s.reconcile(&now);
    assert!(s.decisions[&MediaId(1)].rejected);
    assert_eq!(s.decisions[&MediaId(2)].rating, Some(4));
    assert_eq!(s.decisions[&MediaId(3)].rating, Some(2));
    assert!(s.suggested.contains(&MediaId(1)));
    assert_eq!(s.fingerprints[&MediaId(1)], now[0].fingerprint);
    // Same size and modified time, born at another moment: a different file.
    now[0].fingerprint.identity[3] += 1;
    // With no birth time to go by, another inode is a different file too.
    now[2].fingerprint.identity[1] = 42;
    s.reconcile(&now);
    assert!(!s.decisions.contains_key(&MediaId(1)) && !s.suggested.contains(&MediaId(1)));
    assert_eq!(s.decisions[&MediaId(2)].rating, Some(4));
    assert!(!s.decisions.contains_key(&MediaId(3)));
}
#[test]
fn blur_detection_prefers_detailed_over_uniform_images() {
    let d = TempDir::new().unwrap();
    let m = photo(d.path(), "detailed.png");
    let blank = d.path().canonicalize().unwrap().join("blank.png");
    RgbaImage::from_pixel(96, 64, Rgba([120, 120, 120, 255]))
        .save(&blank)
        .unwrap();
    let c = catalog(d.path());
    let mut pipeline = Pipeline::new(1_000_000, d.path().join("cache"));
    let sharp = analysis::analyze(&pipeline.load(&m).unwrap(), Thresholds::default());
    let flat = analysis::analyze(
        &pipeline
            .load(c.media.iter().find(|m| m.path == blank).unwrap())
            .unwrap(),
        Thresholds::default(),
    );
    assert!(sharp.sharpness > flat.sharpness);
    assert!(flat.issues.contains(&"Possibly soft".to_string()));
    assert!(sharp.score > flat.score);
}
#[test]
fn sanitization_prevents_folder_traversal() {
    assert_eq!(operations::safe_component(".."), "Unsorted");
    assert!(!operations::safe_component("../../outside").contains('/'));
}

#[test]
fn switching_folders_discards_old_generation_results() {
    use photosort::core::jobs::{Event, IoWork, Runtime};
    use std::time::{Duration, Instant};
    let first = TempDir::new().unwrap();
    let second = TempDir::new().unwrap();
    let cache = TempDir::new().unwrap();
    for i in 0..500 {
        fs::write(first.path().join(format!("{i}.jpg")), b"scan-only").unwrap();
    }
    photo(second.path(), "current.png");
    let mut runtime = Runtime::with_cache(|| {}, cache.path().to_owned());
    runtime.next_epoch();
    runtime.io(IoWork::Scan(first.path().to_owned())).unwrap();
    let current = runtime.next_epoch();
    runtime.io(IoWork::Scan(second.path().to_owned())).unwrap();
    let deadline = Instant::now() + test_support::worker_patience();
    let mut opened = false;
    while Instant::now() < deadline {
        if let Ok(event) = runtime.events.recv_timeout(Duration::from_millis(100)) {
            if event.epoch != current {
                continue;
            }
            if let Event::Opened(catalog, _, _) = event.event {
                assert_eq!(catalog.media.len(), 1);
                assert_eq!(catalog.media[0].name(), "current.png");
                opened = true;
                break;
            }
        }
    }
    runtime.shutdown();
    assert!(opened, "Latest folder did not finish");
}

#[test]
fn shutdown_does_not_deadlock_when_result_queue_is_full() {
    use photosort::core::jobs::{ImageWork, Runtime};
    use std::time::{Duration, Instant};
    let folder = TempDir::new().unwrap();
    let cache = TempDir::new().unwrap();
    let media = photo(folder.path(), "a.png");
    let mut runtime = Runtime::with_cache(|| {}, cache.path().to_owned());
    for _ in 0..32 {
        let _ = runtime.image(ImageWork::Asset(media.clone(), false));
    }
    std::thread::sleep(Duration::from_millis(100));
    let start = Instant::now();
    runtime.shutdown();
    assert!(start.elapsed() < Duration::from_secs(3));
}

#[test]
fn nearest_city_handles_the_antimeridian() {
    let temp = TempDir::new().unwrap();
    let path = temp.path().join("places.tsv");
    fs::write(&path, "0\t-179.9\tFiji\tEast\tNear\n0\t170\tFiji\tWest\tFar\n-31.95\t115.86\tAustralia\tWA\tPerth\n").unwrap();
    let geo = photosort::core::geography::Geography::load(&path).unwrap();
    assert_eq!(geo.nearest(0.0, 179.9).unwrap().city, "Near");
    assert_eq!(geo.nearest(-31.9, 115.9).unwrap().city, "Perth");
    assert!(geo.nearest(f64::NAN, 0.0).is_none());
}
#[test]
fn sharpness_gate_protects_against_aesthetic_but_blurred_choice() {
    let entries = vec![
        (
            MediaId(1),
            1,
            analysis::Analysis {
                sharpness: 200.0,
                score: 75.0,
                ..Default::default()
            },
        ),
        (
            MediaId(2),
            1,
            analysis::Analysis {
                sharpness: 80.0,
                score: 99.0,
                ..Default::default()
            },
        ),
        (
            MediaId(3),
            2,
            analysis::Analysis {
                sharpness: 10.0,
                score: 30.0,
                ..Default::default()
            },
        ),
    ];
    assert_eq!(
        analysis::best_per_group(entries),
        vec![MediaId(1), MediaId(3)]
    );
}
#[test]
fn organize_preserves_nested_paths_and_renames_companions() {
    let source = TempDir::new().unwrap();
    let destination = TempDir::new().unwrap();
    let m = photo(source.path(), "a.png");
    fs::write(source.path().join("a.xmp"), b"metadata").unwrap();
    let c = catalog(source.path());
    let plan = operations::organize_plan_with_names(
        &c,
        &HashMap::from([(m.id, "2026/September".into())]),
        &HashMap::from([(m.id, "Holiday".into())]),
        destination.path(),
        false,
    )
    .unwrap();
    let Action::Move { files } = &plan.actions[0] else {
        panic!()
    };
    assert_eq!(files.len(), 2);
    assert!(
        files
            .iter()
            .any(|(_, p)| p.ends_with("2026/September/Holiday.png"))
    );
    assert!(
        files
            .iter()
            .any(|(_, p)| p.ends_with("2026/September/Holiday.xmp"))
    );
}
