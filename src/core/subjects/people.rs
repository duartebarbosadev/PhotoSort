//! Who the people in a photo are, without their faces: the person matching
//! model's description of each person the detector counts, mostly of what
//! they wear. Two people taking turns on one spot look alike as a whole
//! picture and part for part; their descriptions do not.
use serde::{Deserialize, Serialize};

/// How the descriptions are made: each counted person cropped to their box,
/// seen at 128 by 256. A change here makes new records.
pub const RECIPE: &str = "people-crop-128x256-v1";
/// The model's input, height by width.
pub const INPUT: (u32, u32) = (256, 128);
pub const WIDTH: usize = 768;
/// The people described in a photo, largest first.
pub const MOST: usize = 6;

/// One photo's people, as the model with signature `model` described them.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct People {
    model: String,
    /// One unit vector per person, largest first. Empty when nobody counts.
    identities: Vec<Vec<f32>>,
}
impl People {
    pub fn new(model: String, identities: Vec<Vec<f32>>) -> Self {
        Self {
            model,
            identities: identities
                .iter()
                .take(MOST)
                .map(|v| super::normalized(v))
                .collect(),
        }
    }
    /// Whether anybody counts in the photo.
    pub fn found(&self) -> bool {
        !self.identities.is_empty()
    }
    /// Made by the model with this signature.
    pub fn by(&self, model: &str) -> bool {
        self.model == model
    }
    pub fn valid(&self) -> bool {
        self.identities.len() <= MOST
            && self
                .identities
                .iter()
                .all(|v| v.len() == WIDTH && v.iter().all(|x| x.is_finite()))
    }
    /// How alike the main people of two photos look, from -1 to 1: each
    /// photo's largest person against whoever in the other photo looks most
    /// like them, the less alike of the two. Someone else in the background
    /// of one photo, or the two people of both swapping places, does not
    /// count against them, but each photo's main person must be in the
    /// other: a woman in the background of a photo of her friend is not a
    /// photo of her. 1 when either photo has nobody to tell apart; None when
    /// another model described them.
    pub fn alike(&self, other: &Self) -> Option<f64> {
        if self.model != other.model || !self.valid() || !other.valid() {
            return None;
        }
        let (Some(main), Some(other_main)) = (self.identities.first(), other.identities.first())
        else {
            return Some(1.0);
        };
        let best = |person: &[f32], set: &[Vec<f32>]| {
            set.iter()
                .map(|other| f64::from(super::dot(person, other)))
                .fold(-1.0, f64::max)
        };
        Some(
            best(main, &other.identities)
                .min(best(other_main, &self.identities))
                .clamp(-1.0, 1.0),
        )
    }
}
