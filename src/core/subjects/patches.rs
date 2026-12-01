//! What each part of a photo shows, for telling one subject from another of
//! the same kind. The whole-picture vector reads a temple's gate and its main
//! hall as alike as two views of the gate; their parts do not match one to
//! one, while two views of one subject, or the same subject in other light,
//! match part for part.
use super::normalized;
use anyhow::{Result, ensure};
use serde::{Deserialize, Serialize};

/// How the patches are made: a whole photo cropped to 3:2 (or 2:3), seen
/// at 448 by 672, its 32 by 48 patches averaged in twos to 16 by 24 and
/// stored in four bits each. A change here makes new records.
pub const RECIPE: &str = "whole-3x2-448-pool2-q4-v1";
/// The model's patch side in pixels.
const PATCH: usize = 14;
const WIDTH: usize = 384;
/// Patches whose best match is more alike than this count as the same
/// part. Pair records keep the share matched, so a change here needs new
/// ones (`Store::pair_id`).
const ALIKE: f32 = 0.7;
/// Four-bit codes from -7 to 7.
const LEVELS: f32 = 7.0;

/// One photo's patches, each a direction in DINO's space.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Patches {
    columns: u16,
    rows: u16,
    /// Each patch's largest absolute value over `LEVELS`.
    scales: Vec<f32>,
    /// Two signed four-bit values per byte, low half first.
    codes: Vec<u8>,
}
impl Patches {
    /// The model's input for a landscape photo, height by width. Core ML
    /// keeps the prepared model by session name (`dinov2_landscape`,
    /// `dinov2_portrait`), so another shape needs new names.
    pub const LANDSCAPE: (u32, u32) = (448, 672);
    /// And for a portrait one.
    pub const PORTRAIT: (u32, u32) = (672, 448);
    /// From the model's patch tokens, row by row, `columns` by `rows` of
    /// them: averaged in twos each way, then stored in four bits.
    pub fn from_tokens(tokens: &[f32], columns: usize, rows: usize) -> Result<Self> {
        ensure!(
            columns >= 2
                && rows >= 2
                && tokens.len() == columns * rows * WIDTH
                && tokens.iter().all(|v| v.is_finite()),
            "Expected a finite grid of DINO patch tokens"
        );
        let unit: Vec<Vec<f32>> = tokens
            .as_chunks::<WIDTH>()
            .0
            .iter()
            .map(|t| normalized(t))
            .collect();
        let (pooled_columns, pooled_rows) = (columns / 2, rows / 2);
        let mut scales = Vec::with_capacity(pooled_columns * pooled_rows);
        let mut codes = Vec::with_capacity(pooled_columns * pooled_rows * WIDTH / 2);
        for row in 0..pooled_rows {
            for column in 0..pooled_columns {
                let mut sum = [0.0f32; WIDTH];
                for (y, x) in [(0, 0), (0, 1), (1, 0), (1, 1)] {
                    let patch = &unit[(row * 2 + y) * columns + column * 2 + x];
                    for (total, value) in sum.iter_mut().zip(patch) {
                        *total += value;
                    }
                }
                let patch = normalized(&sum);
                let largest = patch.iter().fold(0.0f32, |m, v| m.max(v.abs()));
                let scale = (largest / LEVELS).max(f32::MIN_POSITIVE);
                scales.push(scale);
                for pair in patch.as_chunks::<2>().0 {
                    let code =
                        |v: f32| ((v / scale).round().clamp(-LEVELS, LEVELS) as i8 as u8) & 0x0f;
                    codes.push(code(pair[0]) | (code(pair[1]) << 4));
                }
            }
        }
        Ok(Self {
            columns: pooled_columns as u16,
            rows: pooled_rows as u16,
            scales,
            codes,
        })
    }
    /// The model input for a photo `width` by `height`: its centre cropped
    /// to the input's shape, as (crop, input), each (left, top, width,
    /// height) and (height, width).
    pub fn input_for(width: u32, height: u32) -> ([u32; 4], (u32, u32)) {
        let (rows, columns) = if width >= height {
            Self::LANDSCAPE
        } else {
            Self::PORTRAIT
        };
        // The widest crop of the photo with the input's shape.
        let (w, h) = (u64::from(width), u64::from(height));
        let (cw, ch) = if w * u64::from(rows) >= h * u64::from(columns) {
            ((h * u64::from(columns) / u64::from(rows)).max(1), h)
        } else {
            (w, (w * u64::from(rows) / u64::from(columns)).max(1))
        };
        let (cw, ch) = (cw as u32, ch as u32);
        (
            [(width - cw) / 2, (height - ch) / 2, cw, ch],
            (rows, columns),
        )
    }
    /// The patch grid the model returns for an input `height` by `width`.
    pub fn grid(height: u32, width: u32) -> (usize, usize) {
        (width as usize / PATCH, height as usize / PATCH)
    }
    pub fn valid(&self) -> bool {
        let count = usize::from(self.columns) * usize::from(self.rows);
        count > 0
            && self.scales.len() == count
            && self.codes.len() == count * WIDTH / 2
            && self.scales.iter().all(|s| s.is_finite() && *s > 0.0)
    }
    fn vectors(&self) -> Vec<f32> {
        let mut values = Vec::with_capacity(self.scales.len() * WIDTH);
        for (scale, codes) in self
            .scales
            .iter()
            .zip(self.codes.as_chunks::<{ WIDTH / 2 }>().0)
        {
            let start = values.len();
            for byte in codes {
                for half in [byte << 4, byte & 0xf0] {
                    values.push(f32::from((half as i8) >> 4) * scale);
                }
            }
            let patch = normalized(&values[start..]);
            values[start..].copy_from_slice(&patch);
        }
        values
    }
    /// The share of patches that are each other's best match in the two
    /// photos and alike enough to be the same part, of the smaller photo's
    /// patches: a fifth to two fifths for one subject seen again, also in
    /// other light, and less for another subject of the same kind.
    pub fn matched(&self, other: &Self) -> f64 {
        if !self.valid() || !other.valid() {
            return 0.0;
        }
        let (a, b) = (self.vectors(), other.vectors());
        let (n, m) = (a.len() / WIDTH, b.len() / WIDTH);
        let a = nalgebra::DMatrix::from_column_slice(WIDTH, n, &a);
        let b = nalgebra::DMatrix::from_column_slice(WIDTH, m, &b);
        // similarity[(i, j)] is patch i of this photo against patch j of the other.
        let similarity = a.transpose() * b;
        let best_of_row: Vec<(usize, f32)> = (0..n)
            .map(|i| best(similarity.row(i).iter().copied()))
            .collect();
        let best_of_column: Vec<usize> = (0..m)
            .map(|j| best(similarity.column(j).iter().copied()).0)
            .collect();
        let mutual = best_of_row
            .iter()
            .enumerate()
            .filter(|&(i, &(j, value))| best_of_column[j] == i && value > ALIKE)
            .count();
        mutual as f64 / n.min(m) as f64
    }
}
/// The first largest value and where it is.
fn best(values: impl Iterator<Item = f32>) -> (usize, f32) {
    values
        .enumerate()
        .fold((0, f32::NEG_INFINITY), |best, (index, value)| {
            if value > best.1 { (index, value) } else { best }
        })
}
