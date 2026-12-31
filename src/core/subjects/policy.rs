use super::{Artifact, Evidence, Geometry, People, cosine, cosine_of, length};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Strictness {
    Conservative,
    #[default]
    Standard,
    Broad,
}
#[derive(Clone, Copy)]
struct Policy {
    subject: f64,
    scene: f64,
    exceptional: f64,
    confidence: f64,
    geometry_subject: f64,
    geometry_scene: f64,
    /// How alike the whole picture must be for one subject from another
    /// angle; see `Pair::same_subject`.
    angle: f64,
    /// How much of the two photos must match part for part when they were
    /// not taken within `MOMENT_SECONDS`; see `Pair::same_subject`.
    instance: f64,
    /// Below this the main people of two photos taken within
    /// `MOMENT_SECONDS` are different people; see `Pair::same_subject`.
    people: f64,
    /// The same for photos taken further apart, when the people around
    /// one subject change.
    people_later: f64,
    /// How alike the whole pictures of one sitting must be; see
    /// `Pair::sitting`.
    sitting: f64,
    /// Below this no face of one photo is anyone in the other; see
    /// `Pair::strangers`.
    faces: f64,
}
impl Strictness {
    fn policy(self) -> Policy {
        let (subject, scene, exceptional, confidence, geometry_subject, geometry_scene) = match self
        {
            Self::Conservative => (0.88, 0.82, 0.95, 0.88, 0.68, 0.86),
            Self::Standard => (0.84, 0.78, 0.92, 0.84, 0.64, 0.82),
            Self::Broad => (0.80, 0.74, 0.89, 0.80, 0.60, 0.78),
        };
        // Two framings of one subject measured 0.74 here, photos of
        // unrelated things below 0.3.
        let angle = match self {
            Self::Conservative => 0.74,
            Self::Standard => 0.70,
            Self::Broad => 0.66,
        };
        // One subject seen again, also in other light, matched 0.21 and
        // more (a beach umbrella from afternoon to sunset, a sunset over
        // 40 minutes); another building of one temple or another street
        // walked to at most 0.18.
        let instance = match self {
            Self::Conservative => 0.215,
            Self::Standard => 0.20,
            Self::Broad => 0.185,
        };
        // Within a moment one person matched 0.53 and more, a woman and a
        // man taking turns on one court at most 0.37.
        let people = match self {
            Self::Conservative => 0.50,
            Self::Standard => 0.45,
            Self::Broad => 0.40,
        };
        // Minutes apart, the people around one subject change: a temple
        // hall with its crowd matched 0.35 and 0.43 three and five minutes
        // on. A man posing and people walking away down the same path two
        // minutes on matched 0.14, a temple gate and its hall 0.17.
        let people_later = match self {
            Self::Conservative => 0.30,
            Self::Standard => 0.25,
            Self::Broad => 0.20,
        };
        // One man posing on one spot for half a minute, looking down in one
        // photo and at the camera in the next, half body and then full: his
        // face was lost or matched only 0.76, and the pictures were 0.57
        // alike. He matched himself 0.50 and more, two friends taking turns
        // 0.22.
        let sitting = match self {
            Self::Conservative => 0.60,
            Self::Standard => 0.55,
            Self::Broad => 0.50,
        };
        let faces = match self {
            Self::Conservative => 0.40,
            Self::Standard => 0.34,
            Self::Broad => 0.30,
        };
        Policy {
            subject,
            scene,
            exceptional,
            confidence,
            geometry_subject,
            geometry_scene,
            angle,
            instance,
            people,
            people_later,
            sitting,
            faces,
        }
    }
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Pair {
    pub subject_similarity: f64,
    pub face_similarity: Option<f64>,
    pub scene_similarity: f64,
    pub complete: bool,
    pub geometry: Geometry,
    pub time_delta_seconds: Option<f64>,
    /// The share of the photos' parts that match one to one
    /// (`Patches::matched`), measured only when Same subject needs it.
    #[serde(default)]
    pub instance: Option<f64>,
    /// How alike the photos' main people look (`People::alike`), measured
    /// only when Same subject needs it and both photos' people are described.
    #[serde(default)]
    pub people: Option<f64>,
    /// Whether the person matching model found people in both photos:
    /// `people` is 1 when either has nobody.
    #[serde(default)]
    pub people_found: bool,
    /// How alike the photos' most alike faces are to the face recognition
    /// model (`People::faces_alike`), measured with `people`. None when
    /// either photo has no face to recognize. `face_similarity` is the
    /// scene model's, which tells one picture from another, not who it is.
    #[serde(default)]
    pub faces: Option<f64>,
    /// Whether the photos' subject regions pair off one to one; `complete`
    /// asks it of their faces too.
    #[serde(default)]
    pub subjects_complete: bool,
    pub confidence: f64,
    pub accepted: bool,
    pub reason: String,
}
impl Pair {
    /// Reclassify immutable raw evidence without any decoder, model or geometry work.
    pub fn with_strictness(&self, strictness: Strictness) -> Self {
        let mut result = self.clone();
        let p = strictness.policy();
        let face_safe = self.face_similarity.is_none_or(|v| v >= p.subject);
        let exceptional = self.subject_similarity >= p.exceptional
            || self.face_similarity.is_some_and(|v| v >= p.exceptional);
        let semantic = self.subject_similarity >= p.subject
            && (self.geometry.strong() || exceptional)
            && self.confidence >= p.confidence;
        let geometry = self.geometry.strong()
            && self.subject_similarity >= p.geometry_subject
            && self.scene_similarity >= p.geometry_scene;
        result.accepted = self.complete
            && face_safe
            && self.scene_similarity >= p.scene
            && (semantic || geometry);
        result.reason = if result.accepted {
            "same_subject"
        } else if !self.complete {
            "subject_set_changed"
        } else if !face_safe {
            "face_identity_uncertain"
        } else if self.scene_similarity < p.scene {
            "scene_changed"
        } else if self.subject_similarity < p.geometry_subject {
            "subject_identity_uncertain"
        } else if !self.geometry.evaluated || !self.geometry.strong() {
            "geometry_uncertain"
        } else if self.subject_similarity < p.subject {
            "subject_identity_uncertain"
        } else {
            "confidence_below_policy"
        }
        .into();
        result
    }
    pub fn needs_geometry(&self, strictness: Strictness) -> bool {
        if self.accepted || self.geometry.evaluated || !self.complete {
            return false;
        }
        let p = strictness.policy();
        self.face_similarity.is_none_or(|v| v >= p.subject)
            && ((self.subject_similarity >= p.subject && self.scene_similarity >= p.scene)
                || (self.subject_similarity >= p.geometry_subject
                    && self.scene_similarity >= p.geometry_scene))
    }
}

/// Photos further apart than this are never one subject seen from another
/// angle: walking around a statue or a building takes minutes, not hours.
/// Wide enough for a subject shot again as the light changes: a beach
/// umbrella in the afternoon sun and against the sunset measured 0.75 to
/// 0.91 alike over 27 minutes.
pub const ANGLE_WINDOW_SECONDS: f64 = 45.0 * 60.0;

/// Photos taken within this of each other are one subject reframed or
/// zoomed, as the photographer is still where they were: Same subject asks
/// them for no match part for part. Two buildings of one temple were taken
/// 2.2 minutes apart at the closest.
pub const MOMENT_SECONDS: f64 = 120.0;

/// What a pair must show to share a group.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Rule {
    /// The same picture taken again: Cull's and Pick Best's similar groups.
    Similar(Strictness),
    /// The same subject, also from another angle or framing: Pick Best's
    /// Same subject groups. Every similar pair passes it too.
    SameSubject(Strictness),
}
impl From<Strictness> for Rule {
    fn from(strictness: Strictness) -> Self {
        Self::Similar(strictness)
    }
}
impl Rule {
    pub fn strictness(self) -> Strictness {
        match self {
            Self::Similar(strictness) | Self::SameSubject(strictness) => strictness,
        }
    }
    /// The pair's verdict under this rule, from its raw evidence alone.
    pub fn classify(self, pair: &Pair) -> Pair {
        let mut result = pair.with_strictness(self.strictness());
        if let Self::SameSubject(strictness) = self
            && !result.accepted
            && pair.same_subject(strictness)
        {
            result.accepted = true;
            result.reason = "same_subject_angle".into();
        } else if let Self::SameSubject(strictness) = self
            && !result.accepted
            && pair.sitting(strictness)
        {
            result.accepted = true;
            result.reason = "same_subject_sitting".into();
        }
        result
    }
    /// How surely an accepted pair belongs together: groups merge their
    /// surest pairs first, and a pair a merge leaves out may find no group.
    /// `confidence` weighs the matched objects most, which another angle
    /// changes by its nature, so Same subject merges such a pair by how
    /// alike the whole pictures are, what accepted it, and after every pair
    /// that is the same picture taken again. Two framings of one temple
    /// hall measured 0.95 alike, but less confident than a hall and a gate
    /// building that were 0.84 alike.
    pub fn strength(self, pair: &Pair) -> f64 {
        match self {
            Self::SameSubject(strictness) if !pair.with_strictness(strictness).accepted => {
                pair.scene_similarity
            }
            Self::SameSubject(_) => 1.0 + pair.confidence,
            Self::Similar(_) => pair.confidence,
        }
    }
    /// Whether a classified pair still needs its geometry checked.
    pub fn needs_geometry(self, pair: &Pair) -> bool {
        pair.needs_geometry(self.strictness())
    }
    /// Whether a classified pair still needs its parts matched: Same
    /// subject's other angle, where only that is missing.
    pub fn needs_instance(self, pair: &Pair) -> bool {
        match self {
            Self::Similar(_) => false,
            Self::SameSubject(strictness) => {
                !pair.accepted
                    && pair.instance.is_none()
                    && !pair.within_moment()
                    && pair.angle(strictness)
            }
        }
    }
    /// Whether a classified pair still needs its people compared: Same
    /// subject's other angle, accepted until its people are compared, or
    /// a pair that may be one sitting. Without the person matching model
    /// this stays so: the other angle is accepted without, one sitting is
    /// not.
    pub fn needs_people(self, pair: &Pair) -> bool {
        match self {
            Self::Similar(_) => false,
            // A pair Similar accepts is the same picture and keeps its
            // people.
            Self::SameSubject(strictness) => {
                pair.people.is_none()
                    && (pair.same_subject(strictness) || pair.may_be_sitting(strictness))
                    && !pair.with_strictness(strictness).accepted
            }
        }
    }
    /// Whether a classified pair needs its photos' evidence again: its
    /// geometry, or its parts. People come from small records of their own.
    pub fn needs_evidence(self, pair: &Pair) -> bool {
        self.needs_geometry(pair) || self.needs_instance(pair)
    }
}
impl Pair {
    /// One subject seen from another angle or framing. Another angle changes
    /// the background and defeats point matching, so neither the regions
    /// nor the geometry are asked for: the whole picture must still read as
    /// alike, the photos must be taken within `ANGLE_WINDOW_SECONDS`, and
    /// the same people must be in both. Without a capture time on both the
    /// picture must be more alike still. Past `MOMENT_SECONDS` a walk
    /// through one place gives many photos that read alike as a whole, so
    /// their parts must also match one to one. People taking turns on one
    /// spot, or walking down one path minutes apart, read alike as a whole
    /// and part for part, so their main people must not be plainly
    /// different people.
    fn same_subject(&self, strictness: Strictness) -> bool {
        let p = strictness.policy();
        let people = if self.within_moment() {
            p.people
        } else {
            p.people_later
        };
        self.angle(strictness)
            && !self.strangers(strictness)
            && self.people.is_none_or(|v| v >= people)
            && (self.within_moment() || self.instance.is_some_and(|v| v >= p.instance))
    }
    /// Everything `same_subject` asks but the parts.
    fn angle(&self, strictness: Strictness) -> bool {
        let p = strictness.policy();
        let face_safe = self.face_similarity.is_none_or(|v| v >= p.subject);
        let floor = match self.time_delta_seconds {
            Some(apart) if apart <= ANGLE_WINDOW_SECONDS => p.angle,
            Some(_) => return false,
            None => p.angle + 0.08,
        };
        self.complete && face_safe && self.scene_similarity >= floor
    }
    /// Compares the photos' people; false when another model described
    /// them.
    pub fn compare_people(&mut self, left: &People, right: &People) -> bool {
        let Some(alike) = left.alike(right) else {
            return false;
        };
        self.people = Some(alike);
        self.people_found = left.found() && right.found();
        self.faces = left.faces_alike(right);
        true
    }
    /// Faces recognized in both photos, and nobody in one is in the other:
    /// different people, however alike their clothes and the pictures.
    fn strangers(&self, strictness: Strictness) -> bool {
        self.faces.is_some_and(|v| v < strictness.policy().faces)
    }
    /// One person posing on one spot: within `MOMENT_SECONDS`, the same
    /// main people in both, found by the person matching model, and the
    /// pictures alike. Half body against full body is less alike than another
    /// angle, and the scene model matches one face poorly as the light and
    /// the angle change, so neither is asked; only faces recognized as
    /// other people's keep them apart.
    fn sitting(&self, strictness: Strictness) -> bool {
        let p = strictness.policy();
        self.may_be_sitting(strictness)
            && self.people_found
            && !self.strangers(strictness)
            && self.people.is_some_and(|v| v >= p.people)
    }
    /// Everything `sitting` asks but the people.
    fn may_be_sitting(&self, strictness: Strictness) -> bool {
        let p = strictness.policy();
        self.within_moment() && self.subjects_complete && self.scene_similarity >= p.sitting
    }
    fn within_moment(&self) -> bool {
        self.time_delta_seconds
            .is_some_and(|apart| apart <= MOMENT_SECONDS)
    }
}

pub fn verify_pair(
    a: &Artifact,
    b: &Artifact,
    geometry: Geometry,
    time_a: Option<i64>,
    time_b: Option<i64>,
    strictness: Strictness,
) -> Pair {
    let (complete_subjects, subject_similarity) = match_sets(&a.subjects, &b.subjects);
    let (complete_faces, face_similarity) = match_sets(&a.faces, &b.faces);
    let scene_similarity = cosine(&a.global, &b.global).unwrap_or(0.0);
    let time_delta_seconds = time_a
        .zip(time_b)
        .map(|(a, b)| a.abs_diff(b) as f64 / 1000.0);
    let time_boost = time_delta_seconds
        .filter(|t| *t <= 600.0)
        .map_or(0.0, |t| 0.03 * (1.0 - t / 600.0));
    let geometry_score =
        (geometry.inlier_ratio * 1.5 + geometry.coverage_a.min(geometry.coverage_b)).min(1.0);
    Pair {
        subject_similarity,
        face_similarity: (!a.faces.is_empty() || !b.faces.is_empty()).then_some(face_similarity),
        scene_similarity,
        complete: complete_subjects && complete_faces,
        geometry,
        time_delta_seconds,
        instance: None,
        people: None,
        people_found: false,
        faces: None,
        subjects_complete: complete_subjects,
        confidence: (0.68 * subject_similarity
            + 0.22 * scene_similarity
            + 0.10 * geometry_score
            + time_boost)
            .min(1.0),
        accepted: false,
        reason: String::new(),
    }
    .with_strictness(strictness)
}

fn match_sets(a: &[Evidence], b: &[Evidence]) -> (bool, f64) {
    if a.len() != b.len() {
        return (false, 0.0);
    }
    if a.is_empty() {
        return (true, 1.0);
    }
    if a.iter().chain(b).any(|e| {
        e.descriptor.is_empty()
            || !e.area.is_finite()
            || e.area < 0.0
            || e.bbox.iter().chain(&e.descriptor).any(|v| !v.is_finite())
    }) {
        return (false, 0.0);
    }
    let n = a.len();
    let mut scores = vec![vec![0.0; n]; n];
    // Every descriptor is finite here; its length is the same for each of
    // the other photo's regions it is compared with.
    let lengths =
        |set: &[Evidence]| -> Vec<f32> { set.iter().map(|e| length(&e.descriptor)).collect() };
    let (lengths_a, lengths_b) = (lengths(a), lengths(b));
    for (i, a) in a.iter().enumerate() {
        for (j, b) in b.iter().enumerate() {
            if a.kind != b.kind || a.descriptor.len() != b.descriptor.len() {
                continue;
            }
            let Some(similarity) =
                cosine_of(&a.descriptor, &b.descriptor, lengths_a[i], lengths_b[j])
            else {
                continue;
            };
            let aspect = |e: &Evidence| {
                (f64::from(e.bbox[2]) - f64::from(e.bbox[0])).max(1e-6)
                    / (f64::from(e.bbox[3]) - f64::from(e.bbox[1])).max(1e-6)
            };
            let (aa, ba) = (aspect(a), aspect(b));
            let area = (a.area.min(b.area) as f64) / (a.area.max(b.area) as f64).max(1e-6);
            scores[i][j] = (0.90 * similarity.max(0.0)
                + 0.05 * area
                + 0.05 * aa.min(ba) / aa.max(ba)) as f32 as f64;
        }
    }
    // Hungarian assignment maximizes total similarity, then returns the weakest
    // chosen match (equivalent to SciPy's linear_sum_assignment).
    let (mut u, mut v, mut p, mut way) = (
        vec![0.0; n + 1],
        vec![0.0; n + 1],
        vec![0; n + 1],
        vec![0; n + 1],
    );
    for i in 1..=n {
        p[0] = i;
        let mut j0 = 0;
        let mut min = vec![f64::INFINITY; n + 1];
        let mut used = vec![false; n + 1];
        loop {
            used[j0] = true;
            let i0 = p[j0];
            let (mut delta, mut j1) = (f64::INFINITY, 0);
            for j in 1..=n {
                if !used[j] {
                    let cur = -scores[i0 - 1][j - 1] - u[i0] - v[j];
                    if cur < min[j] {
                        min[j] = cur;
                        way[j] = j0;
                    }
                    if min[j] < delta {
                        delta = min[j];
                        j1 = j;
                    }
                }
            }
            for j in 0..=n {
                if used[j] {
                    u[p[j]] += delta;
                    v[j] -= delta;
                } else {
                    min[j] -= delta;
                }
            }
            j0 = j1;
            if p[j0] == 0 {
                break;
            }
        }
        loop {
            let j1 = way[j0];
            p[j0] = p[j1];
            j0 = j1;
            if j0 == 0 {
                break;
            }
        }
    }
    (
        true,
        (1..=n)
            .map(|j| scores[p[j] - 1][j - 1])
            .fold(f64::INFINITY, f64::min),
    )
}
