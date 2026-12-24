//! Tests for shots of a person the bottom of the picture cuts, run through
//! the framer at 30 Hz as the catalog runs it: the averaged assumed head
//! count ([`crate::person::assumed`]) keeps the crop and the "(limited)"
//! verdict steady through gestures, a walk to a side edge, a crown bobbing
//! at the top of a tight camera and boxes that end short of the bottom
//! edge, from a shot's first frame on.
//!
//! The reference subject is the sermon speaker of the Mac run of
//! 2026-10-24, a box `(0.45, 0.65, 0.10, 0.35)` cut at about the knees: on
//! an assumed head their Close is drawn at the 4x ceiling (0.25 of the
//! frame high, limited), their Medium close 0.2855 and their Medium 0.3804
//! high.

use super::*;
use crate::person::{compose_person, looks_truncated};

/// One frame at 30 Hz, in seconds.
const DT: f64 = 1.0 / 30.0;

/// The sizes a box the bottom of the picture cuts is framed at on an
/// assumed head, tightest first.
const TIGHT: [ShotSize; 3] = [ShotSize::Close, ShotSize::MediumClose, ShotSize::Medium];

/// The crop heights of [`TIGHT`] for the speaker standing still: the 4x
/// ceiling, `2.3 * 0.35 / 3 / 0.94` and `0.35 / 0.92`.
const STEADY: [(ShotSize, f64); 3] = [
    (ShotSize::Close, 0.25),
    (ShotSize::MediumClose, 0.2855),
    (ShotSize::Medium, 0.3804),
];

/// The sermon speaker, cut off at about the knees, with the left edge of
/// their box at `x` and the box `w` wide.
fn speaker(x: f64, w: f64) -> Rect {
    Rect::new(x, 0.65, w, 0.35)
}

/// The speaker standing still in the middle of the picture, arms down.
fn standing_still(_t: f64) -> Rect {
    speaker(0.45, 0.10)
}

/// What a shot did over a run.
struct Trace {
    /// Height of the smoothed crop on each frame.
    heights: Vec<f64>,
    /// The shot's "(limited)" verdict on each frame.
    limited: Vec<bool>,
    /// The framer at the end of the run.
    framer: ShotFramer,
}

impl Trace {
    /// Smallest and largest crop height from `from` seconds on.
    fn height_range(&self, from: f64) -> (f64, f64) {
        let tail = &self.heights[(from / DT).round() as usize..];
        let lo = tail.iter().copied().fold(f64::INFINITY, f64::min);
        let hi = tail.iter().copied().fold(f64::NEG_INFINITY, f64::max);
        (lo, hi)
    }

    /// How many times the verdict changed over the run.
    fn flips(&self) -> usize {
        self.limited.windows(2).filter(|w| w[0] != w[1]).count()
    }

    /// The last crop height.
    fn last_height(&self) -> f64 {
        *self.heights.last().unwrap()
    }

    /// The last verdict.
    fn last_limited(&self) -> bool {
        *self.limited.last().unwrap()
    }
}

/// Runs a new standard `size` shot on the person boxes `boxes(t)` for
/// `seconds`, starting at rest on the crop of the first box, as the catalog
/// starts one.
fn run_shot(size: ShotSize, seconds: f64, boxes: impl Fn(f64) -> Rect) -> Trace {
    let p = standard(size);
    let first = SubjectGeometry::new(boxes(0.0), Extent::Person);
    let initial = compose_subject(&first, &p, A, A);
    let mut framer = ShotFramer::new(FramerConfig::default(), initial, A, A);
    let mut heights = vec![];
    let mut limited = vec![];
    for i in 0..(seconds / DT).round() as usize {
        let target = framer.aim(&boxes(i as f64 * DT), Extent::Person, &p, DT);
        let c = framer.step(Some(target), DT);
        heights.push(c.rect(A, A).h);
        limited.push(c.limited_by_zoom);
    }
    Trace {
        heights,
        limited,
        framer,
    }
}

#[test]
fn a_speaker_standing_still_holds_three_different_shots() {
    for (size, h) in STEADY {
        let trace = run_shot(size, 30.0, standing_still);
        let (lo, hi) = trace.height_range(0.0);
        assert!(hi - lo < 1e-9, "{size:?}: {lo}..{hi}");
        assert!((lo - h).abs() < 1e-4, "{size:?}: {lo}");
        assert_eq!(trace.flips(), 0, "{size:?}");
        assert_eq!(trace.last_limited(), size == ShotSize::Close, "{size:?}");
        assert_eq!(trace.framer.head_height(), None, "{size:?}");
        assert_eq!(trace.framer.assumed_heads(), Some(3.0), "{size:?}");
    }
}

#[test]
fn gestures_neither_pump_the_zoom_nor_flip_the_limited_mark() {
    // Arms out for 1 s in every 4 s double the width of the box. Read box
    // by box that is 1.85 heads instead of 3: a Medium close 30% taller and
    // a Close within the ceiling, on every gesture.
    let gesturing = |t: f64| {
        if t % 4.0 >= 3.0 {
            speaker(0.40, 0.20)
        } else {
            speaker(0.45, 0.10)
        }
    };
    let own = |b: Rect, size| {
        let subject = SubjectGeometry::new(b, Extent::Person);
        compose_subject(&subject, &standard(size), A, A)
    };
    let (arms_down, arms_out) = (gesturing(0.0), gesturing(3.5));
    let chest = ShotSize::MediumClose;
    assert!(own(arms_out, chest).width > 1.3 * own(arms_down, chest).width);
    assert!(own(arms_down, ShotSize::Close).limited_by_zoom);
    assert!(!own(arms_out, ShotSize::Close).limited_by_zoom);
    // Averaged, the first gesture (the memory is three seconds old) eases
    // the Medium close out once, by under a tenth; from then on the dead
    // zone holds every shot still, and the verdict never changes.
    for (size, h) in STEADY {
        let trace = run_shot(size, 60.0, gesturing);
        assert_eq!(trace.flips(), 0, "{size:?}");
        assert_eq!(trace.limited[0], size == ShotSize::Close, "{size:?}");
        let (lo, hi) = trace.height_range(0.0);
        assert!((lo - h).abs() < 1e-4, "{size:?}: from {lo}");
        assert!(hi / lo < 1.09, "{size:?}: {lo}..{hi}");
        let (lo, hi) = trace.height_range(8.0);
        assert!(hi / lo - 1.0 < 1e-3, "{size:?}: {lo}..{hi} once old");
        if size != chest {
            assert!((hi - h).abs() < 1e-4, "{size:?}: {hi}");
        }
        // A quarter of the time at 1.85 heads: the count stays near 3.
        let count = trace.framer.assumed_heads().unwrap();
        assert!((2.6..2.8).contains(&count), "{size:?}: {count}");
    }
}

#[test]
fn a_speaker_pacing_to_a_side_edge_keeps_every_shot_steady() {
    // Walking to the left edge (5 s), staying there (5 s), walking back
    // (5 s) and standing (5 s), three times. At the edge the picture cuts
    // the box (`narrow`: to 0.06 wide) and it has no count of its own; the
    // stored one frames it.
    for narrow in [0.10, 0.06] {
        let pacing = |t: f64| match t % 20.0 {
            p if p < 5.0 => speaker(0.45 * (1.0 - p / 5.0), 0.10),
            p if p < 10.0 => speaker(0.0, narrow),
            p if p < 15.0 => speaker(0.45 * (p - 10.0) / 5.0, 0.10),
            _ => speaker(0.45, 0.10),
        };
        for (size, h) in STEADY {
            let trace = run_shot(size, 60.0, pacing);
            let (lo, hi) = trace.height_range(0.0);
            assert!(hi - lo < 1e-9, "{size:?} {narrow}: {lo}..{hi}");
            assert!((lo - h).abs() < 1e-4, "{size:?} {narrow}: {lo}");
            assert_eq!(trace.flips(), 0, "{size:?} {narrow}");
            assert_eq!(trace.framer.assumed_heads(), Some(3.0), "{size:?}");
        }
    }
}

#[test]
fn a_shot_made_at_a_side_edge_joins_the_rule_when_the_speaker_steps_clear() {
    // No count yet: the fill rule, until the first box that can be guessed.
    let stepping_clear = |t: f64| {
        if t < 5.0 {
            speaker(0.0, 0.10)
        } else {
            speaker((0.09 * (t - 5.0)).min(0.45), 0.10)
        }
    };
    for (size, h) in STEADY {
        let p = standard(size);
        let at_the_edge = run_shot(size, 5.0, stepping_clear);
        assert_eq!(at_the_edge.framer.assumed_heads(), None, "{size:?}");
        let fill = crate::compose(&speaker(0.0, 0.10), &p, A, A).rect(A, A).h;
        assert!((at_the_edge.last_height() - fill).abs() < 1e-9, "{size:?}");
        let trace = run_shot(size, 40.0, stepping_clear);
        assert_eq!(trace.framer.assumed_heads(), Some(3.0), "{size:?}");
        let last = trace.last_height();
        assert!((last / h - 1.0).abs() < 0.02, "{size:?}: {last}");
        assert_eq!(trace.last_limited(), size == ShotSize::Close, "{size:?}");
    }
}

#[test]
fn a_crown_bobbing_at_the_top_keeps_a_tight_camera_steady() {
    // A chest-up camera: the box fills the picture below the crown, which
    // bobs across the 1% top band (0.005 to 0.03, a 2 s cycle), starting
    // either clear of the band or in it. With the crown in the band the box
    // has no count of its own, and without a stored one the fill rule
    // would answer with the whole picture on every bob.
    let clear_first = |t: f64| {
        let y = 0.0175 + 0.0125 * (t * std::f64::consts::PI).sin();
        Rect::new(0.3, y, 0.40, 1.0 - y)
    };
    let in_the_band_first = |t: f64| {
        let y = 0.0175 - 0.0125 * (t * std::f64::consts::PI).cos();
        Rect::new(0.3, y, 0.40, 1.0 - y)
    };
    let in_band = in_the_band_first(0.0);
    assert!(in_band.y < crate::person::TOP_MARGIN);
    let whole_picture = crate::compose(&in_band, &standard(ShotSize::Close), A, A);
    assert_eq!(whole_picture.rect(A, A), Rect::FULL);
    for (name, bobbing) in [
        ("clear first", &clear_first as &dyn Fn(f64) -> Rect),
        ("in the band first", &in_the_band_first),
    ] {
        let close = run_shot(ShotSize::Close, 60.0, bobbing);
        let (lo, hi) = close.height_range(30.0);
        assert!(hi / lo - 1.0 < 0.02, "{name}: {lo}..{hi}");
        assert!(
            (0.6..0.65).contains(&lo),
            "{name}: head and shoulders, not 1.0: {lo}"
        );
        let chest = run_shot(ShotSize::MediumClose, 60.0, bobbing);
        let (lo, hi) = chest.height_range(30.0);
        assert!(hi / lo - 1.0 < 0.02, "{name}: {lo}..{hi}");
        assert!(hi < 0.95, "{name}: {hi}");
        for trace in [&close, &chest] {
            assert_eq!(trace.flips(), 0, "{name}");
            assert_eq!(trace.framer.head_height(), None, "{name}");
            // A squat box: fewer than three heads, by its pixel aspect.
            let count = trace.framer.assumed_heads().unwrap();
            assert!((2.55..2.62).contains(&count), "{name}: {count}");
        }
    }
}

#[test]
fn one_box_that_ends_short_of_the_bottom_edge_changes_nothing() {
    // A single box ending at 0.985 (11 px short at 720p) at t = 10 s. Read
    // as a whole body it would measure `b.h / 7.5`, and Medium close and
    // Medium would collapse onto the Close at the ceiling. It is inside
    // the bottom band, so it measures nothing.
    let lifted_once = |t: f64| {
        if (t - 10.0).abs() < DT / 2.0 {
            Rect::new(0.45, 0.65, 0.10, 0.335)
        } else {
            standing_still(t)
        }
    };
    assert!(looks_truncated(&lifted_once(10.0), A));
    for (size, h) in STEADY {
        let lifted = run_shot(size, 30.0, lifted_once);
        let steady = run_shot(size, 30.0, standing_still);
        assert_eq!(lifted.framer.head_height(), None, "{size:?}");
        assert_eq!(lifted.heights, steady.heights, "{size:?}");
        assert_eq!(lifted.limited, steady.limited, "{size:?}");
        assert!((lifted.last_height() - h).abs() < 1e-4, "{size:?}");
    }
}

#[test]
fn a_speaker_stepping_out_from_a_lectern_is_still_read_as_cut() {
    // Cut by the bottom for 10 s, behind a lectern for 5 s (a squat box
    // ending at 0.80, framed on the fill rule), one box ending at 0.985 as
    // they step out, then cut by the bottom again for 30 s.
    let lectern_exit = |t: f64| {
        if t < 10.0 {
            standing_still(t)
        } else if t < 15.0 {
            Rect::new(0.45, 0.65, 0.10, 0.15)
        } else if (t - 15.0).abs() < DT / 2.0 {
            Rect::new(0.45, 0.65, 0.10, 0.335)
        } else {
            standing_still(t)
        }
    };
    for (size, h) in STEADY {
        let trace = run_shot(size, 45.0, lectern_exit);
        assert_eq!(trace.framer.head_height(), None, "{size:?}");
        assert_eq!(trace.framer.assumed_heads(), Some(3.0), "{size:?}");
        let last = trace.last_height();
        assert!((last - h).abs() < 1e-3, "{size:?}: {last}");
        assert_eq!(trace.last_limited(), size == ShotSize::Close, "{size:?}");
    }
}

/// The box of the third round of Mac checks: a person the frame cuts at
/// the knees, half the frame high, ending 1.5% short of the bottom edge,
/// under a tracker whose scale steps (5%, about the centre) make it larger
/// on two frames in seven and smaller on one.
fn knee_up(t: f64) -> Rect {
    let scale = match (t / DT).round() as usize % 7 {
        0 | 1 => 1.05,
        4 => 0.95,
        _ => 1.0,
    };
    let (w, h) = (0.15 * scale, 0.5 * scale);
    Rect::new(0.475 - w / 2.0, 0.735 - h / 2.0, w, h)
}

#[test]
fn a_box_that_stops_short_of_the_edge_is_three_reachable_shots_from_the_first_frame() {
    // Every one of these boxes ends above the bottom edge, the first frame
    // included, and none is measured: there is no first box to race.
    for i in 0..7 {
        let b = knee_up(i as f64 * DT);
        assert!((0.97..0.999).contains(&b.bottom()), "{b:?}");
        assert!(looks_truncated(&b, A), "{b:?}");
    }
    let mut last = 0.0;
    for size in TIGHT {
        let trace = run_shot(size, 60.0, knee_up);
        assert!(trace.limited.iter().all(|l| !l), "{size:?}");
        assert_eq!(trace.framer.head_height(), None, "{size:?}");
        assert_eq!(trace.framer.assumed_heads(), Some(3.0), "{size:?}");
        // One small move as the first frames come in, then at rest.
        let (lo, hi) = trace.height_range(0.0);
        assert!(hi / lo < 1.06, "{size:?}: {lo}..{hi}");
        let (lo, hi) = trace.height_range(5.0);
        assert!(hi / lo - 1.0 < 1e-3, "{size:?}: {lo}..{hi}");
        assert!(lo > 1.2 * last, "{size:?}: {lo} after {last}");
        last = lo;
    }
}

#[test]
fn a_head_the_shot_remembers_sizes_the_shot_whatever_the_count() {
    // Seen whole for three seconds, then walking toward the camera until
    // the bottom of the picture cuts them: the remembered head, never the
    // guess.
    let p = standard(ShotSize::Medium);
    let mut f = framer();
    aim_for(&mut f, standing(), &p, 3.0);
    for i in 1..=90 {
        f.aim(&approaching(i as f64 / 90.0), Extent::Person, &p, DT);
    }
    let close_by = approaching(1.0);
    assert!(crate::person::assumed::cut_by_bottom(&close_by));
    let target = aim_for(&mut f, close_by, &p, 3.0);
    assert!(f.assumed_heads().is_some(), "a count is kept all the same");
    let head = f.head_height().unwrap().max(close_by.h / 7.5);
    assert_eq!(target, compose_person(&close_by, head, &p, A, A));
    let guessed = crate::person::assumed::compose_assumed(&close_by, 3.0, &p, A, A);
    assert!(target.width < 0.5 * guessed.width, "{}", target.width);
}

#[test]
fn one_box_that_ends_above_the_band_still_makes_a_head_that_outranks_the_count() {
    // The limit this change leaves where it was (see "Limits" in the
    // person module): a single box ending 4% above the bottom edge passes
    // as a whole body a third the size, and the head it leaves sizes the
    // cut boxes that follow, before the count does. Medium close and Medium
    // are drawn at the ceiling from then on, until whole boxes come.
    let lifted_high_once = |t: f64| {
        if (t - 10.0).abs() < DT / 2.0 {
            Rect::new(0.45, 0.65, 0.10, 0.31)
        } else {
            standing_still(t)
        }
    };
    assert!(!looks_truncated(&lifted_high_once(10.0), A));
    for size in [ShotSize::MediumClose, ShotSize::Medium] {
        let trace = run_shot(size, 30.0, lifted_high_once);
        assert!(!trace.limited[299], "{size:?}: fine until then");
        assert!(trace.last_limited(), "{size:?}");
        assert!((trace.last_height() - 0.25).abs() < 1e-3, "{size:?}");
        let head = trace.framer.head_height().unwrap();
        assert!(head < 0.35 / 7.5 + 1e-12, "{size:?}: {head}");
        assert_eq!(trace.framer.assumed_heads(), Some(3.0), "{size:?}");
    }
}

#[test]
fn objects_and_bad_time_steps_leave_the_count_usable() {
    // An object is never guessed: the fill rule, and no count.
    let p = standard(ShotSize::Close);
    let b = standing_still(0.0);
    let mut f = framer();
    let target = f.aim(&b, Extent::Object, &p, DT);
    assert_eq!(f.assumed_heads(), None);
    assert_eq!(target, crate::compose(&b, &p, A, A));
    // A person box seeds the count whatever the time step, and no step
    // makes it or the crop unusable.
    for dt in [f64::NAN, -1.0, 0.0, f64::INFINITY, DT] {
        let mut f = framer();
        let wide = speaker(0.40, 0.20);
        for b in [wide, b, wide, Rect::new(0.45, f64::NAN, 0.1, 0.35), b] {
            let target = f.aim(&b, Extent::Person, &p, dt);
            let r = target.rect(A, A);
            assert!(r.h.is_finite() && r.h > 0.0 && r.h <= 1.0, "{dt}: {r:?}");
            let count = f.assumed_heads().unwrap();
            assert!((1.6..=3.0).contains(&count), "{dt}: {count}");
        }
        assert_eq!(f.head_height(), None, "{dt}");
    }
}
