use photosort::core::{
    face_groups::Recognition,
    subjects::{
        Artifact, Geometry, MOMENT_SECONDS, Pair, Patches, People, Rule, Strictness, candidates,
        clusters, verify_geometry, verify_pair,
    },
};
use serde::Deserialize;
use std::{cell::Cell, collections::BTreeMap};

#[derive(Deserialize)]
struct PairCase {
    name: String,
    first: Artifact,
    second: Artifact,
    strictness: Strictness,
    geometry: Geometry,
    time_a: Option<i64>,
    time_b: Option<i64>,
    expected: Pair,
    needs_geometry: bool,
}
#[derive(Deserialize)]
struct CandidateCase {
    name: String,
    artifacts: Vec<Artifact>,
    times: Vec<Option<i64>>,
    expected: Vec<(usize, usize)>,
}
#[derive(Deserialize)]
struct Edge {
    a: usize,
    b: usize,
    pair: Pair,
}
#[derive(Deserialize)]
struct ClusterCase {
    count: usize,
    pairs: Vec<Edge>,
    expected: Vec<usize>,
}
#[derive(Deserialize)]
struct GeometryCase {
    name: String,
    first: Artifact,
    second: Artifact,
    expected: Geometry,
    strong: bool,
}
#[derive(Deserialize)]
struct DenseCase {
    name: String,
    tokens: Vec<f32>,
    width: usize,
    expected: Artifact,
}
#[derive(Deserialize)]
struct Reference {
    dense: Vec<DenseCase>,
    pairs: Vec<PairCase>,
    candidates: Vec<CandidateCase>,
    clusters: Vec<ClusterCase>,
    geometry: Vec<GeometryCase>,
}
fn reference() -> Reference {
    serde_json::from_str(include_str!("subject_reference.json")).unwrap()
}
fn close(a: f64, b: f64, context: &str) {
    assert!((a - b).abs() < 2e-6, "{context}: {a} != {b}");
}
#[test]
fn pair_policy_and_assignment_match_python_reference() {
    let cases = reference().pairs;
    assert_eq!(cases.len(), 624);
    for c in cases {
        let actual = verify_pair(
            &c.first,
            &c.second,
            c.geometry,
            c.time_a,
            c.time_b,
            c.strictness,
        );
        let expected = c.expected;
        assert_eq!(
            (actual.accepted, actual.complete, &actual.reason),
            (expected.accepted, expected.complete, &expected.reason),
            "{} {:?}",
            c.name,
            c.strictness
        );
        close(
            actual.subject_similarity,
            expected.subject_similarity,
            &c.name,
        );
        close(actual.scene_similarity, expected.scene_similarity, &c.name);
        close(actual.confidence, expected.confidence, &c.name);
        assert_eq!(
            actual.face_similarity.is_some(),
            expected.face_similarity.is_some()
        );
        if let Some(a) = actual.face_similarity {
            close(a, expected.face_similarity.unwrap(), &c.name);
        }
        assert_eq!(
            actual.time_delta_seconds, expected.time_delta_seconds,
            "{}",
            c.name
        );
        assert_eq!(
            actual.needs_geometry(c.strictness),
            c.needs_geometry,
            "{}",
            c.name
        );
        // Policy changes consume immutable pair evidence, so cannot decode or infer.
        for policy in [
            Strictness::Broad,
            Strictness::Standard,
            Strictness::Conservative,
        ] {
            let reclassified = actual.with_strictness(policy);
            let fresh = verify_pair(&c.first, &c.second, c.geometry, c.time_a, c.time_b, policy);
            assert_eq!(reclassified.accepted, fresh.accepted);
            assert_eq!(reclassified.reason, fresh.reason);
            assert_eq!(reclassified.confidence, actual.confidence);
        }
    }
}
#[test]
fn semantic_and_temporal_candidates_match_python_reference() {
    let cases = reference().candidates;
    assert_eq!(cases.len(), 27);
    for c in cases {
        assert_eq!(
            candidates(&c.artifacts, &c.times, || false).unwrap(),
            c.expected,
            "{}",
            c.name
        );
    }
}
#[test]
fn complete_link_matches_python_without_bridging_missing_or_rejected_pairs() {
    let cases = reference().clusters;
    assert_eq!(cases.len(), 48);
    for c in cases {
        let pairs = c.pairs.into_iter().map(|e| ((e.a, e.b), e.pair)).collect();
        assert_eq!(clusters(c.count, &pairs, || false).unwrap(), c.expected);
    }
    let accepted = reference()
        .pairs
        .into_iter()
        .find(|c| c.expected.accepted)
        .unwrap()
        .expected;
    let pairs = BTreeMap::from([((0, 1), accepted.clone()), ((1, 2), accepted)]);
    assert_eq!(clusters(3, &pairs, || false), Some(vec![1, 1, 2]));
}
#[test]
fn geometric_verification_matches_reference_on_transforms_and_rejects_degeneracy() {
    let cases = reference().geometry;
    assert_eq!(cases.len(), 27);
    for c in cases {
        let actual = verify_geometry(&c.first, &c.second, || false).unwrap();
        assert_eq!(actual.evaluated, c.expected.evaluated);
        assert_eq!(
            actual.strong(),
            c.strong,
            "{}: {:?} vs {:?}",
            c.name,
            actual,
            c.expected
        );
        // Different deterministic RANSAC sampling/refinement can select a different
        // mask on noisy/outlier cases. Exact masks are required on clean transforms.
        if !c.name.starts_with("noise") && !c.name.starts_with("outliers") {
            assert_eq!(actual.inlier_count, c.expected.inlier_count, "{}", c.name);
            close(actual.inlier_ratio, c.expected.inlier_ratio, &c.name);
            close(actual.coverage_a, c.expected.coverage_a, &c.name);
            close(actual.coverage_b, c.expected.coverage_b, &c.name);
        }
    }
}
#[test]
fn subject_work_is_cancellable_before_and_during_expensive_loops() {
    let r = reference();
    let a = &r.candidates.last().unwrap().artifacts;
    assert!(candidates(a, &[], || true).is_none());
    let calls = Cell::new(0);
    assert!(
        candidates(a, &[], || {
            calls.set(calls.get() + 1);
            calls.get() > a.len() + 20
        })
        .is_none()
    );
    assert!(calls.get() > a.len() + 20);
    // Check the temporal pass separately, after normalization and semantic search.
    let calls = Cell::new(0);
    assert!(
        candidates(a, &r.candidates.last().unwrap().times, || {
            calls.set(calls.get() + 1);
            calls.get() > a.len() * 3 + 4
        })
        .is_none()
    );
    let c = r.geometry.iter().find(|c| c.name == "outliers-0").unwrap();
    assert!(verify_geometry(&c.first, &c.second, || true).is_none());
    let calls = Cell::new(0);
    assert!(
        verify_geometry(&c.first, &c.second, || {
            calls.set(calls.get() + 1);
            calls.get() > 18
        })
        .is_none()
    );
    let c = r.clusters.into_iter().last().unwrap();
    let pairs = c.pairs.into_iter().map(|e| ((e.a, e.b), e.pair)).collect();
    assert!(clusters(c.count, &pairs, || true).is_none());
    let calls = Cell::new(0);
    assert!(
        clusters(c.count, &pairs, || {
            calls.set(calls.get() + 1);
            calls.get() > 4
        })
        .is_none()
    );
}

#[test]
fn dense_pooling_matches_python_on_square_irregular_and_zero_patch_grids() {
    let cases = reference().dense;
    assert_eq!(cases.len(), 16);
    for c in cases {
        let dense =
            photosort::core::subjects::DenseEmbedding::from_tokens(&c.tokens, c.width).unwrap();
        let artifact = dense.into_artifact(Vec::new());
        assert_eq!(artifact.global, c.expected.global, "{} CLS", c.name);
        assert_eq!(artifact.subjects.len(), c.expected.subjects.len());
        assert!(artifact.subjects.len() <= 16);
        for (a, b) in artifact.subjects.iter().zip(&c.expected.subjects) {
            assert_eq!(a.descriptor, b.descriptor, "{} descriptor", c.name);
            assert_eq!(a.bbox, b.bbox, "{} bbox", c.name);
            assert_eq!(a.area, b.area, "{} area", c.name);
            assert_eq!(a.kind, b.kind);
        }
    }
    for (tokens, width) in [
        (vec![], 8),
        (vec![0.0; 8], 8),
        (vec![0.0; 17], 8),
        (vec![0.0; 16], 0),
        (vec![f32::NAN; 16], 8),
    ] {
        assert!(photosort::core::subjects::DenseEmbedding::from_tokens(&tokens, width).is_err());
    }
}

#[test]
fn same_subject_joins_another_framing_taken_soon_after_that_similar_keeps_apart() {
    // Two framings of one tower at night, eight minutes apart, as the
    // sample photos measured: unlike enough that Similar keeps them apart,
    // and their parts match one to one.
    let framing = Pair {
        subject_similarity: 0.60,
        face_similarity: None,
        scene_similarity: 0.745,
        complete: true,
        geometry: Geometry::default(),
        time_delta_seconds: Some(475.0),
        instance: Some(0.33),
        people: None,
        people_found: false,
        faces: None,
        subjects_complete: true,
        confidence: 0.58,
        accepted: false,
        reason: String::new(),
    };
    let accepted = |rule: Rule, pair: &Pair| rule.classify(pair).accepted;
    for strictness in [
        Strictness::Conservative,
        Strictness::Standard,
        Strictness::Broad,
    ] {
        assert!(!accepted(Rule::Similar(strictness), &framing));
        assert!(accepted(Rule::SameSubject(strictness), &framing));
        assert!(!Rule::Similar(strictness).needs_evidence(&Pair {
            instance: None,
            ..framing.clone()
        }));
    }
    let standard = Rule::SameSubject(Strictness::Standard);
    // A subject shot again as the light changes, as a beach umbrella in
    // the afternoon and at sunset measured: 27 minutes apart, still one.
    let relit = Pair {
        subject_similarity: 0.55,
        scene_similarity: 0.851,
        time_delta_seconds: Some(1620.0),
        instance: Some(0.22),
        ..framing.clone()
    };
    assert!(!accepted(Rule::Similar(Strictness::Standard), &relit));
    assert!(accepted(standard, &relit));
    // Another building of the same temple ten minutes on reads as alike as
    // a whole, but its parts do not match: not the same subject.
    let neighbour = Pair {
        scene_similarity: 0.895,
        time_delta_seconds: Some(636.0),
        instance: Some(0.18),
        ..framing.clone()
    };
    assert!(!accepted(standard, &neighbour));
    // Until its parts are matched it is held back, and asks for them.
    let unmatched = Pair {
        instance: None,
        ..neighbour.clone()
    };
    assert!(!accepted(standard, &unmatched));
    assert!(standard.needs_evidence(&standard.classify(&unmatched)));
    // Reframed or zoomed within a moment, the parts are not asked for.
    let reframed = Pair {
        time_delta_seconds: Some(MOMENT_SECONDS),
        ..unmatched
    };
    assert!(accepted(standard, &reframed));
    assert!(!standard.needs_evidence(&standard.classify(&reframed)));
    // Two people taking turns on one spot read alike as a whole: their
    // people are asked for, and plainly different people stay apart.
    assert!(standard.needs_people(&standard.classify(&reframed)));
    let turns = Pair {
        people: Some(0.35),
        ..reframed.clone()
    };
    assert!(!accepted(standard, &turns));
    let same_person = Pair {
        people: Some(0.6),
        ..reframed.clone()
    };
    assert!(accepted(standard, &same_person));
    // The same picture again keeps its people.
    let again = Pair {
        subject_similarity: 0.95,
        scene_similarity: 0.95,
        confidence: 0.95,
        ..reframed.clone()
    };
    assert!(!standard.needs_people(&standard.classify(&again)));
    // Minutes on, the crowd around one subject changes, but a man posing
    // and people walking away down the same path are not one subject.
    assert!(standard.needs_people(&standard.classify(&framing)));
    let crowd = Pair {
        people: Some(0.35),
        ..framing.clone()
    };
    assert!(accepted(standard, &crowd));
    let walkers = Pair {
        people: Some(0.14),
        ..framing.clone()
    };
    assert!(!accepted(standard, &walkers));
    // The same picture an hour on is another moment, not another angle.
    let later = Pair {
        time_delta_seconds: Some(3600.0),
        ..framing.clone()
    };
    assert!(!accepted(standard, &later));
    // One man posing on one spot, looking down in one photo, half body and
    // then full: his face is lost and the pictures only 0.64 alike, but the
    // person matching model finds him in both. One sitting, once his
    // people are compared, and only with people found in both.
    let posing = Pair {
        scene_similarity: 0.64,
        face_similarity: Some(0.0),
        complete: false,
        subjects_complete: true,
        time_delta_seconds: Some(6.0),
        instance: None,
        ..framing.clone()
    };
    assert!(!accepted(standard, &posing));
    assert!(standard.needs_people(&standard.classify(&posing)));
    let him = Pair {
        people: Some(0.68),
        people_found: true,
        ..posing.clone()
    };
    assert!(accepted(standard, &him));
    assert!(!accepted(Rule::Similar(Strictness::Standard), &him));
    assert!(!accepted(
        standard,
        &Pair {
            people: Some(1.0),
            people_found: false,
            ..posing.clone()
        }
    ));
    // Two friends taking turns there are not one sitting.
    assert!(!accepted(
        standard,
        &Pair {
            people: Some(0.22),
            ..him.clone()
        }
    ));
    // Friends photographed in turn, as a night party measured: their people
    // are alike enough, their recognized faces are not. That holds for
    // another framing as for one sitting; without a face the people decide.
    for (faces, together) in [(Some(0.32), false), (Some(0.6), true), (None, true)] {
        let sitting = Pair {
            faces,
            ..him.clone()
        };
        let framed = Pair {
            faces,
            ..same_person.clone()
        };
        assert_eq!(accepted(standard, &sitting), together, "{faces:?}");
        assert_eq!(accepted(standard, &framed), together, "{faces:?}");
    }
    // Someone else in one of them: not the same subject.
    let stranger = Pair {
        face_similarity: Some(0.3),
        ..framing.clone()
    };
    assert!(!accepted(standard, &stranger));
    // Unrelated photos taken together stay apart.
    let unrelated = Pair {
        scene_similarity: 0.3,
        ..framing
    };
    assert!(!accepted(standard, &unrelated));
}

#[test]
fn parts_match_one_subject_seen_again_but_not_another_of_its_kind() {
    // A grid of patch tokens, 8 by 6, each mostly its own direction with a
    // shared "kind of scene" direction mixed in.
    let token = |seed: usize, kind: f32| {
        let mut token = vec![0.0f32; 384];
        token[seed % 384] = 1.0;
        token[(seed * 7 + 3) % 384] += 0.5;
        token[383] += kind;
        token
    };
    let photo = |offset: usize, kind: f32| -> Vec<f32> {
        (0..48).flat_map(|i| token(i + offset, kind)).collect()
    };
    let subject = Patches::from_tokens(&photo(0, 0.4), 8, 6).unwrap();
    // The same subject again, in other light: the same parts, scaled.
    let relit: Vec<f32> = photo(0, 0.4).iter().map(|v| v * 0.3).collect();
    let relit = Patches::from_tokens(&relit, 8, 6).unwrap();
    // Another subject of the same kind: other parts, the same shared mix.
    let other = Patches::from_tokens(&photo(200, 0.4), 8, 6).unwrap();
    assert!(subject.valid() && relit.valid() && other.valid());
    assert_eq!(subject.matched(&relit), 1.0);
    assert_eq!(subject.matched(&other), 0.0);
    assert!(Patches::from_tokens(&photo(0, 0.4)[..384 * 47], 8, 6).is_err());

    // People: each photo's largest person against whoever looks most like
    // them in the other, so a passer-by in one photo does not count.
    let person = |seed: usize| {
        let mut v = vec![0.0f32; 768];
        v[seed] = 1.0;
        v[seed + 1] = 0.5;
        v
    };
    let faces = |seeds: &[usize]| Recognition {
        vectors: seeds
            .iter()
            .map(|&seed| (0..128).map(|i| f32::from(i == seed)).collect())
            .collect(),
    };
    let model = || "model".to_string();
    let her = People::new(model(), vec![person(10)], faces(&[1]));
    let her_and_passer_by = People::new(model(), vec![person(10), person(500)], faces(&[1, 50]));
    let him = People::new(model(), vec![person(300)], faces(&[80]));
    assert!(her.alike(&her_and_passer_by).unwrap() > 0.99);
    assert!(her.alike(&him).unwrap() < 0.01);
    // A photo of him with her in the background is not a photo of her.
    let him_and_her_behind = People::new(model(), vec![person(300), person(10)], faces(&[]));
    assert!(her.alike(&him_and_her_behind).unwrap() < 0.01);
    // One face seen in both is enough; without any there is nothing to say.
    assert_eq!(her.faces_alike(&her_and_passer_by), Some(1.0));
    assert_eq!(her.faces_alike(&him), Some(0.0));
    assert_eq!(her.faces_alike(&him_and_her_behind), None);
    // Nobody to tell apart, or described by another model.
    assert_eq!(
        her.alike(&People::new(model(), Vec::new(), faces(&[]))),
        Some(1.0)
    );
    assert_eq!(
        her.alike(&People::new("other".into(), vec![person(10)], faces(&[1]))),
        None
    );

    // The model sees the photo's centre at the input's shape, by orientation.
    assert_eq!(
        Patches::input_for(6000, 4000),
        ([0, 0, 6000, 4000], Patches::LANDSCAPE)
    );
    assert_eq!(
        Patches::input_for(4000, 3000),
        ([0, 167, 4000, 2666], Patches::LANDSCAPE)
    );
    assert_eq!(
        Patches::input_for(3000, 4000),
        ([167, 0, 2666, 4000], Patches::PORTRAIT)
    );
}
