//! Normalized cross-correlation (NCC) template matching on an image pyramid.
//!
//! For a template `T` and an equally sized image window `I` over `n` pixels,
//!
//! ```text
//! NCC = (Σ T·I − Σ T · Σ I / n) / sqrt((Σ T² − (Σ T)² / n) · (Σ I² − (Σ I)² / n))
//! ```
//!
//! which is the Pearson correlation of the two patches: `1` for a perfect match
//! under any brightness and contrast change, around `0` for unrelated texture,
//! and defined here as `0` when either side is flat (no variance).
//!
//! Window sums `Σ I` and `Σ I²` come from integral images in O(1) per
//! position, so the cost per position is one `n`-element dot product. The
//! template is stored zero-mean, which makes `Σ T = 0` for a full overlap and
//! avoids subtracting two large, nearly equal numbers.
//!
//! Placements may hang over the image border: the score is then computed on
//! the overlapping part only (template sub-sums also come from integral
//! images), provided at least a minimum fraction of the template is visible.
//! This keeps subjects trackable as they leave the frame.
//!
//! A [`ScoreMap`] evaluates every integer offset in a square window around a
//! predicted placement. Its peak is refined to sub-pixel precision with a
//! parabola through the peak and its neighbours on each axis. Its further
//! *separate* local maxima (each outside an exclusion radius around the
//! peaks before it) are the other places the template fits, strongest
//! first: a second one that is as good as the peak means the match cannot
//! be trusted, unless the caller knows what that place shows.

use std::sync::OnceLock;

use rayon::prelude::*;

use crate::image::{GrayImage, dot};

/// Variance per pixel below which a patch counts as flat (about a quarter of
/// one 8-bit grey level of standard deviation).
const MIN_VARIANCE: f64 = 1e-6;

/// Summed-area table: entry `(x, y)` is the sum of all samples above and to
/// the left of `(x, y)`.
#[derive(Debug, Clone)]
pub(crate) struct Integral {
    /// Row length (`width + 1`).
    stride: usize,
    /// `(width + 1) * (height + 1)` partial sums.
    data: Vec<f64>,
}

impl Integral {
    /// Integral images of `values` and of their squares.
    pub fn pair(width: usize, height: usize, values: &[f32]) -> (Integral, Integral) {
        let stride = width + 1;
        let mut sum = vec![0.0f64; stride * (height + 1)];
        let mut sq = vec![0.0f64; stride * (height + 1)];
        for y in 0..height {
            let (mut row_sum, mut row_sq) = (0.0f64, 0.0f64);
            for x in 0..width {
                let v = values[y * width + x] as f64;
                row_sum += v;
                row_sq += v * v;
                let i = (y + 1) * stride + x + 1;
                sum[i] = sum[i - stride] + row_sum;
                sq[i] = sq[i - stride] + row_sq;
            }
        }
        (
            Integral { stride, data: sum },
            Integral { stride, data: sq },
        )
    }

    /// Sum over the half-open rectangle `[x0, x1) x [y0, y1)`.
    pub fn sum(&self, x0: usize, y0: usize, x1: usize, y1: usize) -> f64 {
        let at = |x: usize, y: usize| self.data[y * self.stride + x];
        at(x1, y1) - at(x0, y1) - at(x1, y0) + at(x0, y0)
    }
}

/// One pyramid level with its integral images.
///
/// The integral images are built the first time a template is scored on
/// the level, not with it: a frame's subjects use one or two of its levels,
/// and the tables of the others (level 0 above all, which holds three
/// quarters of the pyramid's samples) would be built for nothing.
#[derive(Debug, Clone)]
pub(crate) struct Level {
    /// Pixels.
    pub img: GrayImage,
    /// Integrals of the pixels and of the squared pixels, once needed.
    integrals: OnceLock<(Integral, Integral)>,
}

impl Level {
    /// Wraps `img`.
    pub fn new(img: GrayImage) -> Self {
        Self {
            img,
            integrals: OnceLock::new(),
        }
    }

    /// Builds the integral images now, on this thread, when they are not
    /// built yet: for a caller that knows the level will be matched on and
    /// has threads to spare before the matching starts.
    pub fn prepare(&self) {
        self.integrals();
    }

    /// Integrals of the pixels and of the squared pixels, built on first
    /// use (callers on other threads wait for the one that builds them).
    fn integrals(&self) -> &(Integral, Integral) {
        self.integrals
            .get_or_init(|| Integral::pair(self.img.width, self.img.height, &self.img.data))
    }

    /// How much one place shows the same picture on this level and on
    /// `then`: the Pearson correlation of the `w x h` window with its
    /// top-left corner at `(x, y)` on the two, `1` for the same picture
    /// under any change of brightness and contrast.
    ///
    /// The window is clipped to the image. `None` when the levels differ in
    /// size or less than `min_visible` of the window lies inside; `0` when
    /// either side is flat there. It reads the pixels and needs no integral
    /// images.
    pub fn same_window(
        &self,
        then: &Level,
        (x, y): (isize, isize),
        (w, h): (usize, usize),
        min_visible: f64,
    ) -> Option<f32> {
        let (iw, ih) = (self.img.width, self.img.height);
        if (then.img.width, then.img.height) != (iw, ih) {
            return None;
        }
        let (x0, y0) = (x.max(0) as usize, y.max(0) as usize);
        let x1 = (x + w as isize).clamp(0, iw as isize) as usize;
        let y1 = (y + h as isize).clamp(0, ih as isize) as usize;
        if x1 <= x0 || y1 <= y0 {
            return None;
        }
        let n = ((x1 - x0) * (y1 - y0)) as f64;
        if n < min_visible * (w * h) as f64 {
            return None;
        }
        let (mut sa, mut sb, mut saa, mut sbb, mut sab) = (0.0f64, 0.0f64, 0.0f64, 0.0f64, 0.0f64);
        for row in y0..y1 {
            let a = &self.img.data[row * iw + x0..row * iw + x1];
            let b = &then.img.data[row * iw + x0..row * iw + x1];
            for (&p, &q) in a.iter().zip(b) {
                let (p, q) = (p as f64, q as f64);
                sa += p;
                sb += q;
                saa += p * p;
                sbb += q * q;
                sab += p * q;
            }
        }
        let (var_a, var_b) = (saa - sa * sa / n, sbb - sb * sb / n);
        if var_a <= MIN_VARIANCE * n || var_b <= MIN_VARIANCE * n {
            return Some(0.0);
        }
        let r = (sab - sa * sb / n) / (var_a * var_b).sqrt();
        Some(r.clamp(-1.0, 1.0) as f32)
    }
}

/// A mean pyramid built by repeated 2x2 averaging.
///
/// Level `k` has about `1 / 2^k` of the base resolution. Construction costs
/// about `4/3` of the base pixel count; the integral images of a level are
/// added when it is first matched on.
#[derive(Debug, Clone)]
pub(crate) struct Pyramid {
    /// Levels from finest (`0`) to coarsest.
    pub levels: Vec<Level>,
}

impl Pyramid {
    /// Builds up to `max_levels` levels, stopping before a level's shorter
    /// side would drop below `min_side` pixels. Always has at least one level.
    pub fn new(base: GrayImage, min_side: usize, max_levels: usize) -> Self {
        let mut images = vec![base];
        while images.len() < max_levels.max(1) {
            let last = &images[images.len() - 1];
            if last.width.min(last.height) / 2 < min_side.max(1) {
                break;
            }
            let next = last.downsample2();
            images.push(next);
        }
        Self {
            levels: images.into_iter().map(Level::new).collect(),
        }
    }
}

/// A zero-mean template ready for matching.
#[derive(Debug, Clone)]
pub(crate) struct Template {
    /// Width in pixels.
    pub w: usize,
    /// Height in pixels.
    pub h: usize,
    /// Zero-mean samples.
    data: Vec<f32>,
    /// Integral of `data` (for partial overlaps).
    sum: Integral,
    /// Integral of `data²` (for partial overlaps).
    sq: Integral,
    /// `Σ data²` over the full template.
    energy: f64,
}

impl Template {
    /// Prepares `raw` (`w * h` samples). Returns `None` for a flat patch.
    pub fn new(w: usize, h: usize, raw: &[f32]) -> Option<Self> {
        assert_eq!(raw.len(), w * h, "template size");
        let n = (w * h) as f64;
        let mean = raw.iter().map(|&v| v as f64).sum::<f64>() / n;
        let data: Vec<f32> = raw.iter().map(|&v| (v as f64 - mean) as f32).collect();
        let energy: f64 = data.iter().map(|&v| (v as f64) * (v as f64)).sum();
        if energy <= MIN_VARIANCE * n {
            return None;
        }
        let (sum, sq) = Integral::pair(w, h, &data);
        Some(Self {
            w,
            h,
            data,
            sum,
            sq,
            energy,
        })
    }

    /// NCC with the template's top-left corner at `(x, y)` in `level`.
    ///
    /// Returns `None` when less than `min_visible` of the template's area lies
    /// inside the image.
    pub fn ncc_at(&self, level: &Level, x: isize, y: isize, min_visible: f64) -> Option<f32> {
        let (iw, ih) = (level.img.width as isize, level.img.height as isize);
        let (tw, th) = (self.w as isize, self.h as isize);
        let (tx0, ty0) = ((-x).max(0), (-y).max(0));
        let (tx1, ty1) = ((iw - x).min(tw), (ih - y).min(th));
        if tx1 <= tx0 || ty1 <= ty0 {
            return None;
        }
        let n = ((tx1 - tx0) * (ty1 - ty0)) as usize;
        if (n as f64) < min_visible * (self.w * self.h) as f64 {
            return None;
        }
        let (tx0, ty0, tx1, ty1) = (tx0 as usize, ty0 as usize, tx1 as usize, ty1 as usize);
        let (ix0, iy0) = ((x + tx0 as isize) as usize, (y + ty0 as isize) as usize);
        let cols = tx1 - tx0;
        let mut cross = 0.0f64;
        for ty in ty0..ty1 {
            let t = &self.data[ty * self.w + tx0..ty * self.w + tx1];
            let row = iy0 + ty - ty0;
            let i =
                &level.img.data[row * level.img.width + ix0..row * level.img.width + ix0 + cols];
            cross += dot(t, i) as f64;
        }
        let (st, st2) = if n == self.w * self.h {
            (0.0, self.energy)
        } else {
            (
                self.sum.sum(tx0, ty0, tx1, ty1),
                self.sq.sum(tx0, ty0, tx1, ty1),
            )
        };
        let (ix1, iy1) = (ix0 + cols, iy0 + (ty1 - ty0));
        let (sum, sq) = level.integrals();
        let si = sum.sum(ix0, iy0, ix1, iy1);
        let si2 = sq.sum(ix0, iy0, ix1, iy1);
        let nf = n as f64;
        let var_t = st2 - st * st / nf;
        let var_i = si2 - si * si / nf;
        if var_t <= MIN_VARIANCE * nf || var_i <= MIN_VARIANCE * nf {
            return Some(0.0);
        }
        let ncc = (cross - st * si / nf) / (var_t * var_i).sqrt();
        Some(ncc.clamp(-1.0, 1.0) as f32)
    }

    /// NCC with an equally sized `patch` (row-major, `w * h` samples).
    pub fn ncc_patch(&self, patch: &[f32]) -> f32 {
        assert_eq!(patch.len(), self.data.len(), "patch size");
        let n = patch.len() as f64;
        let mean = patch.iter().map(|&v| v as f64).sum::<f64>() / n;
        let var: f64 = patch.iter().map(|&v| (v as f64 - mean).powi(2)).sum();
        if var <= MIN_VARIANCE * n {
            return 0.0;
        }
        // The template is zero-mean, so the patch mean cancels from Σ T·I.
        let cross = dot(&self.data, patch) as f64;
        (cross / (self.energy * var).sqrt()).clamp(-1.0, 1.0) as f32
    }
}

/// NCC scores for every integer offset in `-radius..=radius` on both axes
/// around an origin placement. Invalid placements score `-inf`.
#[derive(Debug, Clone)]
pub(crate) struct ScoreMap {
    /// Half-width of the window.
    pub radius: usize,
    /// Row-major scores, `(2 * radius + 1)²` entries.
    scores: Vec<f32>,
}

/// The best placement found in a [`ScoreMap`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Peak {
    /// Horizontal offset from the origin, in pixels (integer part).
    pub dx: isize,
    /// Vertical offset from the origin, in pixels (integer part).
    pub dy: isize,
    /// NCC at the peak.
    pub score: f32,
}

impl ScoreMap {
    /// Scores `template` at top-left placements `(ox + dx, oy + dy)`.
    ///
    /// Costs `(2 * radius + 1)²` dot products of the template's size; rows of
    /// the window are evaluated in parallel.
    pub fn compute(
        level: &Level,
        template: &Template,
        ox: isize,
        oy: isize,
        radius: usize,
        min_visible: f64,
    ) -> Self {
        let side = 2 * radius + 1;
        let r = radius as isize;
        let mut scores = vec![f32::NEG_INFINITY; side * side];
        scores
            .par_chunks_mut(side)
            .enumerate()
            .for_each(|(j, row)| {
                let y = oy + j as isize - r;
                for (i, s) in row.iter_mut().enumerate() {
                    let x = ox + i as isize - r;
                    if let Some(v) = template.ncc_at(level, x, y, min_visible) {
                        *s = v;
                    }
                }
            });
        Self { radius, scores }
    }

    /// A map from precomputed row-major scores.
    pub fn from_scores(radius: usize, scores: Vec<f32>) -> Self {
        assert_eq!(scores.len(), (2 * radius + 1).pow(2), "score map size");
        Self { radius, scores }
    }

    /// Score at offset `(dx, dy)`; `-inf` outside the window.
    pub fn get(&self, dx: isize, dy: isize) -> f32 {
        let r = self.radius as isize;
        if dx.abs() > r || dy.abs() > r {
            return f32::NEG_INFINITY;
        }
        let side = 2 * self.radius + 1;
        self.scores[(dy + r) as usize * side + (dx + r) as usize]
    }

    /// Offsets of the window in row-major order.
    fn offsets(&self) -> impl Iterator<Item = (isize, isize)> + '_ {
        let r = self.radius as isize;
        (-r..=r).flat_map(move |dy| (-r..=r).map(move |dx| (dx, dy)))
    }

    /// Highest valid score; the first in row-major order on ties.
    pub fn best(&self) -> Option<Peak> {
        let mut best: Option<Peak> = None;
        for (dx, dy) in self.offsets() {
            let score = self.get(dx, dy);
            if score.is_finite() && best.is_none_or(|b| score > b.score) {
                best = Some(Peak { dx, dy, score });
            }
        }
        best
    }

    /// Strongest local maximum farther than `exclusion` pixels (Chebyshev
    /// distance) from every peak in `taken`, or `None` when there is none;
    /// the first in row-major order on ties. Called with the peaks found so
    /// far, it lists a window's separate peaks from the strongest down.
    ///
    /// Only interior positions with all eight neighbours valid count, so the
    /// slope of a peak running into the window edge is not mistaken for
    /// another object.
    pub fn next_peak(&self, taken: &[Peak], exclusion: usize) -> Option<Peak> {
        let ex = exclusion as isize;
        let r = self.radius as isize;
        let mut next: Option<Peak> = None;
        for (dx, dy) in self.offsets() {
            let near = |p: &Peak| (dx - p.dx).abs().max((dy - p.dy).abs()) <= ex;
            if dx.abs() == r || dy.abs() == r || taken.iter().any(near) {
                continue;
            }
            let score = self.get(dx, dy);
            if !score.is_finite() || next.is_some_and(|n| score <= n.score) {
                continue;
            }
            let neighbours = (-1..=1).flat_map(|j| (-1..=1).map(move |i| (i, j)));
            let is_max = neighbours.filter(|&(i, j)| i != 0 || j != 0).all(|(i, j)| {
                let n = self.get(dx + i, dy + j);
                n.is_finite() && n <= score
            });
            if is_max {
                next = Some(Peak { dx, dy, score });
            }
        }
        next
    }

    /// Sub-pixel offset of `peak` from parabolas through its neighbours, each
    /// axis in `-0.5..=0.5`. Zero on an axis whose neighbours are missing.
    pub fn subpixel(&self, peak: Peak) -> (f64, f64) {
        let c = peak.score;
        let fit = |l: f32, r: f32| -> f64 {
            if !l.is_finite() || !r.is_finite() {
                return 0.0;
            }
            let curvature = l as f64 - 2.0 * c as f64 + r as f64;
            if curvature >= 0.0 {
                return 0.0;
            }
            (0.5 * (l as f64 - r as f64) / curvature).clamp(-0.5, 0.5)
        };
        let (x, y) = (peak.dx, peak.dy);
        (
            fit(self.get(x - 1, y), self.get(x + 1, y)),
            fit(self.get(x, y - 1), self.get(x, y + 1)),
        )
    }
}

#[cfg(test)]
mod tests;
