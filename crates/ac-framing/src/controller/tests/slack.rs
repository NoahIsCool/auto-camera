//! [`ShotFramer::slack`]: how far the ideal crop may reach past a crop at
//! rest.

use super::*;

/// True when no axis of `f` is travelling.
fn at_rest(f: &ShotFramer) -> bool {
    !(f.x.moving || f.y.moving || f.log_w.moving)
}

/// How far `inner` reaches outside `outer`, as fractions of `outer`'s
/// width and of its height (zero when it is inside).
fn overhang(inner: &Rect, outer: &Rect) -> (f64, f64) {
    let x = (outer.x - inner.x)
        .max(inner.right() - outer.right())
        .max(0.0);
    let y = (outer.y - inner.y)
        .max(inner.bottom() - outer.bottom())
        .max(0.0);
    (x / outer.w, y / outer.h)
}

/// The next value of a fixed pseudo-random sequence, in `0..1`.
fn next(state: &mut u64) -> f64 {
    *state = state
        .wrapping_mul(6364136223846793005)
        .wrapping_add(1442695040888963407);
    (*state >> 11) as f64 / (1u64 << 53) as f64
}

#[test]
fn slack_is_the_dead_zones_plus_half_the_zoom_band_a_side() {
    let f = ShotFramer::new(FramerConfig::default(), at(0.5, 0.5, 0.5), A, A);
    let (x, y) = f.slack();
    assert!((x - (0.08 + 0.035)).abs() < 1e-12 && (y - (0.05 + 0.035)).abs() < 1e-12);
    // Dead zones that are no numbers, or negative, give no slack.
    for bad in [-0.2, f64::NAN] {
        let config = FramerConfig {
            dead_zone_x: bad,
            dead_zone_y: bad,
            dead_zone_zoom: bad,
            ..FramerConfig::default()
        };
        let f = ShotFramer::new(config, at(0.5, 0.5, 0.5), A, A);
        assert_eq!(f.slack(), (0.0, 0.0));
    }
}

#[test]
fn a_crop_at_rest_has_its_ideal_within_the_slack() {
    // Ideal crops that wander anywhere in the picture, in small steps and
    // large, at two aspect ratios. Whenever the framer rests, the ideal
    // crop is inside the crop grown by the slack: the engine's score
    // counts on exactly that, so there is no give beyond rounding. The
    // walk comes close to the bound, so the slack is no looser than it
    // need be either.
    let give = 1.0 + 1e-9;
    let (mut rests, mut closest) = (0, (0.0_f64, 0.0_f64));
    for (source, seed) in [(A, 7u64), (4.0 / 3.0, 99)] {
        let mut state = seed;
        let mut f = ShotFramer::new(FramerConfig::default(), at(0.5, 0.5, 0.4), source, A);
        let (slack_x, slack_y) = f.slack();
        let mut target = at(0.5, 0.5, 0.4);
        let widest = max_width(source, A);
        for step in 0..40_000 {
            // A new ideal now and then: mostly a nudge, sometimes a jump.
            if step % 20 == 0 {
                let far = next(&mut state) < 0.15;
                let reach = if far { 0.5 } else { 0.03 };
                let width =
                    (target.width * (1.0 + reach * (next(&mut state) - 0.5))).clamp(0.1, widest);
                let half_w = width / 2.0;
                let half_h = half_w * height_per_width(source, A);
                let x = target.center.x + reach * (next(&mut state) - 0.5);
                let y = target.center.y + reach * (next(&mut state) - 0.5);
                target = at(
                    x.clamp(half_w, 1.0 - half_w),
                    y.clamp(half_h, 1.0 - half_h),
                    width,
                );
            }
            let current = f.step(Some(target), 1.0 / 30.0);
            if !at_rest(&f) {
                continue;
            }
            rests += 1;
            let (over_x, over_y) = overhang(&target.rect(source, A), &current.rect(source, A));
            assert!(
                over_x <= slack_x * give && over_y <= slack_y * give,
                "step {step}: the ideal reaches {over_x:.4} and {over_y:.4} past a resting crop"
            );
            closest = (
                closest.0.max(over_x / slack_x),
                closest.1.max(over_y / slack_y),
            );
        }
    }
    // The walk rests often enough for the claim to mean something, and
    // uses three quarters of the slack and more both ways.
    assert!(rests > 10_000, "{rests}");
    assert!(closest.0 > 0.75 && closest.1 > 0.75, "{closest:?}");
}

#[test]
fn the_slack_is_needed_a_crop_at_rest_does_stand_off_its_ideal() {
    // Without the slack the claim would be false: a nudge inside the dead
    // zone leaves the crop where it was, with the ideal past its edge.
    let mut f = ShotFramer::new(FramerConfig::default(), at(0.5, 0.5, 0.4), A, A);
    let nudged = at(0.5 + 0.07 * 0.4, 0.5 + 0.04 * 0.4, 0.4 * 1.06);
    let current = run(&mut f, nudged, 3.0);
    assert!(at_rest(&f));
    let (over_x, over_y) = overhang(&nudged.rect(A, A), &current.rect(A, A));
    let (slack_x, slack_y) = f.slack();
    assert!(over_x > 0.09 && over_x <= slack_x, "{over_x}");
    assert!(over_y > 0.06 && over_y <= slack_y, "{over_y}");
}
