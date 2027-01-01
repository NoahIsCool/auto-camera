//! Tests that a walk on a source slower than the program is followed as
//! the walk it shows: at even beats and uneven ones, from a source with a
//! clock of its own, past the fastest pace carried, and to a stop; and
//! what a re-seat costs there. See "A target that stays" in
//! [`crate::pace`].

use super::noise::{along, row, steady};
use super::*;

/// `places` as a source shows them that has a new one only after each of
/// `beats` frames in turn, and the one before until then.
fn held(places: &[f64], beats: &[usize]) -> Vec<f64> {
    let (mut shown, mut due, mut turn) = (places[0], beats[0], 0);
    places
        .iter()
        .map(|&place| {
            due -= 1;
            if due == 0 {
                shown = place;
                turn += 1;
                due = beats[turn % beats.len()];
            }
            shown
        })
        .collect()
}

/// The default framer, shown `places` as a source of `beats` has them;
/// see [`followed_by`].
fn followed(places: &[f64], beats: &[usize]) -> (Vec<Frame>, Vec<f64>, f64) {
    followed_by(FramerConfig::default(), places, beats)
}

/// A framer of `config`, shown `places` as a source of `beats` has them
/// ([`held`]) at 30 frames a second: its frames, how far each crop is
/// behind the place its subject is really at, in crop widths, and the
/// pace carried at the end, in crop widths a second.
fn followed_by(
    config: FramerConfig,
    places: &[f64],
    beats: &[usize],
) -> (Vec<Frame>, Vec<f64>, f64) {
    let start = at(places[0], 0.5, W);
    let mut f = ShotFramer::new(config, start, A, A);
    let frames = along(&mut f, start, &held(places, beats), 30.0);
    let behind = frames
        .iter()
        .zip(places)
        .map(|(x, &place)| (place - x.crop.center.x) / W)
        .collect();
    (frames, behind, f.x.carried / W)
}

#[test]
fn a_walk_on_a_slower_source_is_followed_as_on_one_that_shows_every_frame() {
    // 0.8 crop widths a second. Read frame by frame, a source at a third
    // of the rate shows nothing twice and then 2.4 a second, a leap: no
    // pace at all, and a camera at its own 0.4 a second, more than a crop
    // width behind after three seconds. Each line: the frames between
    // two places; the furthest behind as the walk starts and the furthest
    // in its fourth second, for the camera with no cap on what it picks
    // up and for the default one, which is within three thousandths of a
    // crop width of it on every line; and the same two under half the
    // default's cap. So capped, the camera closes on the walker more
    // gently once it has their pace, and the later the pace is read the
    // more ground there is to close: one or two hundredths of the crop
    // further behind at worst on a source half or a third as fast as the
    // program, a twentieth on one a fifth as fast.
    let places = row(0.15, steady(0.8, 3.5));
    let lines: [(&[usize], [f64; 2], [f64; 2]); 6] = [
        (&[1], [0.24, 0.012], [0.24, 0.012]),
        (&[2], [0.26, 0.025], [0.27, 0.025]),
        (&[3], [0.30, 0.042], [0.31, 0.042]),
        (&[2, 3], [0.29, 0.036], [0.30, 0.036]),
        (&[1, 2, 1, 1, 2, 2], [0.25, 0.020], [0.25, 0.020]),
        (&[5], [0.40, 0.080], [0.44, 0.085]),
    ];
    for (beats, free, eased) in lines {
        for (config, [starting, trailing], steady) in [
            (uncapped(), free, 0.06),
            (FramerConfig::default(), free, 0.06),
            (capped(1.25), eased, 0.08),
        ] {
            let (frames, behind, carried) = followed_by(config, &places, beats);
            let worst = behind.iter().cloned().fold(0.0, f64::max);
            assert!(
                worst < starting && worst > starting - 0.03,
                "{beats:?}: {worst}"
            );
            // Then the camera travels at the walk's pace, behind the
            // walker by less than the oldest place it is shown is: no
            // place it is shown says where they are by now.
            let oldest = 0.8 * (beats.iter().max().unwrap() - 1) as f64 / 30.0;
            for (x, &b) in frames.iter().zip(&behind).skip(75) {
                assert!(b > 0.0 && b < trailing, "{beats:?}: {b}");
                assert!(b < oldest + 0.012, "{beats:?}: {b}");
                assert!((x.vx - 0.8).abs() < steady, "{beats:?}: {}", x.vx);
            }
            assert!((carried - 0.8).abs() < 1e-3, "{beats:?}: {carried}");
        }
    }
    // The camera that carries nothing, for scale.
    let start = at(places[0], 0.5, W);
    let mut f = ShotFramer::new(plain(), start, A, A);
    let frames = along(&mut f, start, &held(&places, &[3]), 30.0);
    assert!(frames.last().unwrap().behind(1.0) > 1.4);
}

#[test]
fn a_walk_past_the_fastest_pace_carried_gets_both_caps_on_a_slower_source_too() {
    // 1.2 a second, as in
    // `a_walk_faster_than_the_follow_cap_gets_what_both_caps_allow`: at
    // half the rate every step would be a leap, read frame by frame.
    // (The frames between two places, how many frames old the place
    // shown is at most, and how near the walk's speed the default camera
    // is as the walk ends: capped in what it picks up, it is still
    // closing on a walker whom a slow source showed it late.)
    let places = row(0.15, steady(1.2, 2.9));
    let trail = 0.2 * plain_trail(30.0);
    let lines: [(&[usize], f64, f64); 4] = [
        (&[1], 0.0, 0.02),
        (&[2], 1.0, 0.03),
        (&[3], 2.0, 0.08),
        (&[2, 3], 2.0, 0.05),
    ];
    for (beats, old, eased) in lines {
        for (config, settled) in [(uncapped(), 0.02), (FramerConfig::default(), eased)] {
            let (frames, behind, carried) = followed_by(config, &places, beats);
            let (last, end) = (frames.last().unwrap(), *behind.last().unwrap());
            // As a spring trails a goal at the 0.2 that is not carried,
            // and by what the place shown is old at most.
            assert!(end > trail - 0.01, "{beats:?}: {end}");
            assert!(end < trail + 1.2 * old / 30.0 + 0.01, "{beats:?}: {end}");
            assert!((last.vx - 1.2).abs() < settled, "{beats:?}: {}", last.vx);
            let top = frames.iter().map(|x| x.vx).fold(0.0, f64::max);
            assert!((top - 1.4).abs() < 1e-9, "{beats:?}: {top}");
            assert!((carried - 1.0).abs() < 1e-9, "{beats:?}: {carried}");
        }
    }
}

#[test]
fn a_beat_too_uneven_to_wait_for_is_still_followed() {
    // One, one, one and two frames: the stay comes after three beats of a
    // single frame and is read as a stop, and the step after it over its
    // own frame. The pace read ripples by a quarter; what the camera
    // carries changes gradually, and its speed by a twentieth.
    let places = row(0.15, steady(0.8, 3.5));
    let (frames, behind, carried) = followed(&places, &[1, 1, 1, 2]);
    let worst = behind.iter().cloned().fold(0.0, f64::max);
    assert!(worst < 0.26, "{worst}");
    for (x, &b) in frames.iter().zip(&behind).skip(75) {
        assert!(b > 0.0 && b < 0.03, "{b}");
        assert!((x.vx - 0.8).abs() < 0.04, "{}", x.vx);
    }
    assert!(carried > 0.74 && carried < 0.86, "{carried}");
}

#[test]
fn a_stop_on_a_slower_source_is_run_past_no_further() {
    // From 0.6 a second. The target is waited for as long as its beat,
    // so the stop is seen that much later than on a source that shows
    // every frame; but the camera was that much further behind the
    // walker too.
    let stop = |beat: usize, shift: usize| {
        let steps = steady(0.6, 2.0 + shift as f64 / 30.0).chain(steady(0.0, 3.0));
        let places = row(0.15, steps);
        let (frames, behind, carried) = followed(&places, &[beat]);
        assert_eq!(carried, 0.0);
        // At rest on the place in the end.
        assert!(behind.last().unwrap().abs() < 1e-3);
        assert!(frames.last().unwrap().vx.abs() < 5e-3);
        -behind.iter().cloned().fold(0.0, f64::min)
    };
    let every = stop(1, 0);
    assert!((every - 0.102).abs() < 2e-3, "{every}");
    // Wherever in the beat the walker stops.
    for beat in [2, 3, 5] {
        for shift in 0..beat {
            let past = stop(beat, shift);
            assert!(
                past > every - 0.003 && past < every + 0.009,
                "{beat} {shift}: {past}"
            );
        }
    }
}

/// A framer of `config` that follows a walk at `speed` crop widths a
/// second which a program at `program` ticks a second sees through a
/// source at `source` frames a second, on every tick the place in the
/// source's newest frame, for three and a half seconds (the fastest walk
/// here ends short of where a crop is slowed before the picture's edge):
/// in the last of them, the furthest and the least the crop is behind
/// the walker, in crop widths, and its slowest and fastest speed, in crop
/// widths a second.
fn clocked(config: FramerConfig, speed: f64, source: f64, program: f64) -> [f64; 4] {
    let start = at(0.1, 0.5, W);
    let mut f = ShotFramer::new(config, start, A, A);
    let dt = 1.0 / program;
    let ticks = (3.5 * program) as usize;
    let mut last = f.current().center.x;
    let mut out = [
        f64::NEG_INFINITY,
        f64::INFINITY,
        f64::INFINITY,
        f64::NEG_INFINITY,
    ];
    for tick in 1..=ticks {
        let frame = (tick as f64 * source / program + 1e-9).floor();
        let mut target = start;
        target.center.x = 0.1 + speed * W * frame / source;
        let x = f.step(Some(target), dt).center.x;
        if tick > ticks - program as usize {
            let behind = (0.1 + speed * W * tick as f64 * dt - x) / W;
            let v = (x - last) / dt / W;
            out = [
                out[0].max(behind),
                out[1].min(behind),
                out[2].min(v),
                out[3].max(v),
            ];
        }
        last = x;
    }
    out
}

#[test]
fn a_walk_on_a_source_with_a_clock_of_its_own_is_followed() {
    // Frame rates that the program's ticks do not divide: a new place
    // after two ticks and after three by turns, or after one and two.
    // The camera travels at the walk's pace, behind the walker by about
    // the age of what it is shown.
    // (the walk, the source's rate, the program's, and the furthest the
    // crop is behind in the last second and how far over the walk's speed
    // it is at most: with no cap on what the camera picks up, and by
    // default)
    for (speed, source, program, free, eased) in [
        (0.8, 12.0, 30.0, (0.05, 0.04), (0.05, 0.04)),
        (0.8, 12.5, 30.0, (0.05, 0.04), (0.05, 0.04)),
        (0.8, 20.0, 30.0, (0.03, 0.04), (0.03, 0.04)),
        (0.8, 25.0, 30.0, (0.04, 0.04), (0.04, 0.04)),
        (0.8, 24.0, 60.0, (0.03, 0.04), (0.03, 0.04)),
        (0.8, 25.0, 60.0, (0.03, 0.04), (0.03, 0.04)),
        (0.8, 50.0, 60.0, (0.025, 0.04), (0.025, 0.04)),
        // Two ticks, two, three, two and three: with only two beats
        // remembered, the step after three ticks was read over one, at
        // this pace a leap, and the camera fell 0.19 and 0.13 behind.
        // Capped in what it picks up, the camera is not done closing on
        // this walker in the last second.
        (1.0, 12.5, 30.0, (0.07, 0.04), (0.08, 0.06)),
        (1.0, 25.0, 60.0, (0.045, 0.04), (0.045, 0.04)),
    ] {
        for (config, (trailing, over)) in [(uncapped(), free), (FramerConfig::default(), eased)] {
            let [furthest, least, slowest, fastest] = clocked(config, speed, source, program);
            let line =
                format!("{speed} {source} {program}: {furthest} {least} {slowest} {fastest}");
            assert!(furthest < trailing && least > 0.01, "{line}");
            assert!(slowest > speed - 0.02 && fastest < speed + over, "{line}");
        }
    }
}

/// A framer of `config` shown a standing box that trembles, of which a
/// new place is seen on every `beat`-th frame at 30 frames a second, and
/// that is re-seated by `seat` crop widths after forty such places: the
/// crop's top speed, the most that speed grew in a second the way the
/// crop went, the most pace carried, how far the crop went past the new
/// place, and the most its speed fell in a second.
fn re_seated(config: FramerConfig, beat: usize, seat: f64) -> [f64; 5] {
    let start = at(0.3, 0.5, W);
    let mut f = ShotFramer::new(config, start, A, A);
    let (dt, mut state, mut shown) = (1.0 / 30.0, 7u64, 0.3);
    let (mut last, mut last_v) = (f.current().center.x, 0.0);
    let mut out = [0.0f64; 5];
    for k in 0..beat * 60 + 150 {
        if (k + 1) % beat == 0 {
            let seated = if k >= beat * 40 { seat * W } else { 0.0 };
            let tremble = if k < beat * 60 {
                0.002 * W * (2.0 * draw(&mut state) - 1.0)
            } else {
                0.0
            };
            shown = 0.3 + seated + tremble;
        }
        let mut target = start;
        target.center.x = shown;
        let x = f.step(Some(target), dt).center.x;
        let v = (x - last) / dt / W;
        let grew = (v.abs() - (last_v * v.signum()).max(0.0)) / dt;
        out = [
            out[0].max(v.abs()),
            out[1].max(grew),
            out[2].max(f.x.carried.abs() / W),
            out[3].max((x - (0.3 + seat * W)) / W),
            out[4].max(-grew),
        ];
        (last, last_v) = (x, v);
    }
    out
}

#[test]
fn a_re_seat_that_a_slower_source_shows_passes_for_a_step() {
    // What waiting costs. At the full rate a box re-seated by 0.15 crop
    // widths is a leap, and the crop goes to it as the plain camera's.
    let [top, _, carried, past, _] = re_seated(FramerConfig::default(), 1, 0.15);
    let [plain_top, ..] = re_seated(plain(), 1, 0.15);
    assert!(top < plain_top + 0.005 && carried < 0.01 && past < 1e-4);
    // Seen on every third frame, the same step took a tenth of a second
    // as far as anyone can tell: 1.5 crop widths a second, a sprint that
    // the camera takes up. It reframes about twice as fast and as hard
    // as the plain camera, and ends on the place all the same.
    let [top, grew, carried, past, _] = re_seated(FramerConfig::default(), 3, 0.15);
    let [plain_top, plain_grew, ..] = re_seated(plain(), 3, 0.15);
    assert!(top > 0.31 && top < 0.35, "{top}");
    assert!(plain_top > 0.16 && plain_top < 0.18, "{plain_top}");
    assert!(grew > 2.2 && grew < 2.5, "{grew}");
    assert!(plain_grew > 1.0 && plain_grew < 1.2, "{plain_grew}");
    assert!(carried > 0.35 && carried < 0.39, "{carried}");
    assert!(past > 0.0 && past < 0.008, "{past}");
    // The larger the step that still passes for one, the faster: every
    // fifth frame and 0.3 crop widths is over the pan cap. The camera
    // with no cap on what it picks up takes that sprint up at 3.4 crop
    // widths a second each second, and loses it as hard.
    let [top, grew, carried, past, fell] = re_seated(uncapped(), 5, 0.3);
    assert!(top > 0.6 && top < 0.68, "{top}");
    assert!(grew > 3.3 && grew < 3.5, "{grew}");
    assert!(fell > 3.2 && fell < 3.4, "{fell}");
    assert!(carried > 0.63 && carried < 0.7, "{carried}");
    assert!(past > 0.006 && past < 0.012, "{past}");
    // By default it is held to the 2.5 that a camera may pick up in the
    // picture: a tenth slower at its fastest, and a third as far past
    // the place. How hard it slows down is not held, and the pace it let
    // go of takes that much off it in one frame still.
    let [top, grew, carried, past, fell] = re_seated(FramerConfig::default(), 5, 0.3);
    assert!(top > 0.56 && top < 0.6, "{top}");
    assert!((grew - 2.5).abs() < 1e-9, "{grew}");
    assert!(fell > 2.5 && fell < 2.56, "{fell}");
    assert!(carried > 0.63 && carried < 0.7, "{carried}");
    assert!(past > 0.0 && past < 0.004, "{past}");
}
