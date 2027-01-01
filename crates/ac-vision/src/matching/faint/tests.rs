//! Tests for faint boxes, on synthetic boxes.

use ac_core::{Basis, Extent, QueryId, Rect};

use super::*;
use crate::api::PromptQuery;
use crate::matching::MatchParams;

/// A box from corner coordinates.
fn r(x0: f64, y0: f64, x1: f64, y1: f64) -> Rect {
    Rect {
        x: x0,
        y: y0,
        w: x1 - x0,
        h: y1 - y0,
    }
}

/// A model detection for model query `id`.
fn det(id: &str, bbox: Rect, score: f32) -> Detection {
    Detection {
        query: QueryId(id.into()),
        bbox,
        score,
        extent: Extent::Object,
    }
}

/// The model's "person" box `bbox` at `score`.
fn person(bbox: Rect, score: f32) -> Detection {
    det("#person", bbox, score)
}

/// The model's "guitar" box `bbox` at `score`.
fn guitar(bbox: Rect, score: f32) -> Detection {
    det("#object1", bbox, score)
}

/// The three kinds of query there are: `everyone` ("a person"),
/// `guitarist` (the people holding "a guitar") and `guitar` (the guitars
/// themselves).
fn queries() -> Vec<PromptQuery> {
    vec![
        PromptQuery::new("everyone", "a person"),
        PromptQuery::new("guitarist", "a person playing guitar"),
        PromptQuery::new("guitar", "a guitar").with_basis(Basis::Object),
    ]
}

/// A plan for [`queries`] at the default thresholds (people 0.15, objects
/// 0.3) with the keep fraction `keep`.
fn plan(keep: f32) -> MatchPlan {
    let params = MatchParams {
        keep,
        ..MatchParams::default()
    };
    MatchPlan::new(&queries(), |_| None, params)
}

/// The boxes and scores of `query` among `detections`, in their order.
fn of(detections: &[Detection], query: &str) -> Vec<(Rect, f32)> {
    detections
        .iter()
        .filter(|d| d.query.0 == query)
        .map(|d| (d.bbox, d.score))
        .collect()
}

/// A place of its own for the `i`th of several boxes that must not touch.
fn place(i: usize) -> Rect {
    let x = 0.05 + 0.09 * i as f64;
    r(x, 0.40, x + 0.05, 0.50)
}

#[test]
fn the_plan_asks_the_model_for_people_and_for_guitars_once() {
    let plan = plan(0.5);
    let ids: Vec<&str> = plan.queries().iter().map(|q| q.id.0.as_str()).collect();
    assert_eq!(ids, ["#person", "#object1"]);
}

#[test]
fn the_floors_are_the_thresholds_times_the_keep_fraction() {
    let plan = plan(0.5);
    assert_eq!(plan.thresholds(), [0.15, 0.3]);
    assert_eq!(plan.floors(), [0.075, 0.15]);
    assert_eq!(floors(&[0.3, 0.5], 0.5), [0.15, 0.25]);
}

/// Unless its settings say otherwise a pass gives its faint boxes, down
/// to half of each threshold: 0.15 for a guitar and 0.075 for a person.
#[test]
fn by_default_a_box_is_faint_down_to_half_its_threshold() {
    assert_eq!(MatchParams::default().keep, 0.5);
    let plan = MatchPlan::new(&queries(), |_| None, MatchParams::default());
    assert_eq!(plan.floors(), [0.075, 0.15]);
    let seen = plan.see(&[guitar(place(0), 0.16), guitar(place(1), 0.14)]);
    assert!(seen.found.is_empty());
    assert_eq!(of(&seen.faint, "guitar"), [(place(0), 0.16)]);
}

#[test]
fn a_keep_that_is_no_fraction_gives_nothing_faint_and_decodes_at_the_thresholds() {
    let seen = [
        person(r(0.1, 0.2, 0.2, 0.9), 0.10),
        person(r(0.5, 0.2, 0.6, 0.9), 0.20),
        guitar(r(0.52, 0.5, 0.58, 0.6), 0.25),
        guitar(r(0.8, 0.5, 0.9, 0.6), 0.29),
    ];
    for keep in [1.0, 1.5, 0.0, -0.5, f32::NAN, f32::INFINITY] {
        let plan = plan(keep);
        assert_eq!(plan.floors(), plan.thresholds(), "keep {keep}");
        assert_eq!(floors(&[0.3, 0.5], keep), [0.3, 0.5], "keep {keep}");
        let out = plan.see(&seen);
        assert!(out.faint.is_empty(), "keep {keep}: {:?}", out.faint);
        assert_eq!(out.found, plan.assign(&seen), "keep {keep}");
    }
}

#[test]
fn an_object_under_its_threshold_is_faint_down_to_its_keep_floor() {
    let scores = [0.31, 0.29, 0.16, 0.14];
    let seen: Vec<Detection> = scores
        .iter()
        .enumerate()
        .map(|(i, &s)| guitar(place(i), s))
        .collect();
    let out = plan(0.5).see(&seen);
    assert_eq!(of(&out.found, "guitar"), [(place(0), 0.31)]);
    assert_eq!(
        of(&out.faint, "guitar"),
        [(place(1), 0.29), (place(2), 0.16)]
    );
    // A box of the thing itself, as a found one is.
    assert!(out.faint.iter().all(|d| d.extent == Extent::Object));
    // Nobody holds them: no guitarist, found or faint.
    assert!(of(&out.found, "guitarist").is_empty());
    assert!(of(&out.faint, "guitarist").is_empty());
}

#[test]
fn a_person_under_the_person_threshold_is_faint_for_everyone() {
    let people = [
        (r(0.10, 0.2, 0.18, 0.9), 0.16),
        (r(0.30, 0.2, 0.38, 0.9), 0.10),
        (r(0.50, 0.2, 0.58, 0.9), 0.07),
    ];
    let seen: Vec<Detection> = people.iter().map(|&(b, s)| person(b, s)).collect();
    let out = plan(0.5).see(&seen);
    assert_eq!(of(&out.found, "everyone"), [people[0]]);
    assert_eq!(of(&out.faint, "everyone"), [people[1]]);
    assert!(out.faint.iter().all(|d| d.extent == Extent::Person));
}

#[test]
fn a_faint_guitar_makes_the_person_who_holds_it_a_faint_guitarist() {
    let player = r(0.40, 0.2, 0.50, 0.9);
    let held = r(0.42, 0.5, 0.48, 0.6);
    let seen = [person(player, 0.20), guitar(held, 0.25)];
    let out = plan(0.5).see(&seen);
    assert!(of(&out.found, "guitarist").is_empty());
    // The person's box, with the guitar's score, as a found pick has.
    assert_eq!(of(&out.faint, "guitarist"), [(player, 0.25)]);
    // The guitar is a faint box of the prompt for guitars themselves.
    assert_eq!(of(&out.faint, "guitar"), [(held, 0.25)]);
    let extents: Vec<Extent> = out.faint.iter().map(|d| d.extent).collect();
    assert_eq!(extents, [Extent::Person, Extent::Object]);
    // The person was found, and is nobody's faint box.
    assert_eq!(of(&out.found, "everyone"), [(player, 0.20)]);
    assert!(of(&out.faint, "everyone").is_empty());
}

#[test]
fn a_guitar_on_a_faint_person_makes_a_faint_guitarist() {
    let player = r(0.40, 0.2, 0.50, 0.9);
    let held = r(0.42, 0.5, 0.48, 0.6);
    let seen = [person(player, 0.10), guitar(held, 0.60)];
    let out = plan(0.5).see(&seen);
    // The guitar is found; nobody who was found holds it.
    assert_eq!(of(&out.found, "guitar"), [(held, 0.60)]);
    assert!(of(&out.found, "guitarist").is_empty());
    assert_eq!(of(&out.faint, "guitarist"), [(player, 0.60)]);
    assert_eq!(of(&out.faint, "everyone"), [(player, 0.10)]);
}

#[test]
fn what_a_query_found_is_not_among_its_faint_boxes() {
    let player = r(0.40, 0.2, 0.50, 0.9);
    let seen = [
        person(player, 0.20),
        guitar(r(0.42, 0.5, 0.48, 0.6), 0.60),
        // A second, fainter box on the same instrument.
        guitar(r(0.41, 0.62, 0.49, 0.70), 0.25),
    ];
    let out = plan(0.5).see(&seen);
    assert_eq!(of(&out.found, "guitarist"), [(player, 0.60)]);
    assert!(of(&out.faint, "guitarist").is_empty(), "{:?}", out.faint);
    assert_eq!(
        of(&out.faint, "guitar"),
        [(r(0.41, 0.62, 0.49, 0.70), 0.25)]
    );
}

#[test]
fn faint_people_take_nothing_from_the_people_who_were_found() {
    // A performer, and two faint "person" boxes inside theirs, side by
    // side and nearly as tall: with those two in the list the performer's
    // box is a group, and the guitar goes to one of the two.
    let performer = r(0.40, 0.20, 0.60, 0.90);
    let left = r(0.40, 0.30, 0.49, 0.90);
    let right = r(0.51, 0.30, 0.60, 0.90);
    let held = r(0.42, 0.55, 0.48, 0.65);
    let found_alone = [person(performer, 0.20), guitar(held, 0.60)];
    let seen = [
        person(performer, 0.20),
        person(left, 0.10),
        person(right, 0.09),
        guitar(held, 0.60),
    ];
    let plan = plan(0.5);
    let out = plan.see(&seen);
    assert_eq!(out.found, plan.assign(&found_alone));
    assert_eq!(of(&out.found, "everyone"), [(performer, 0.20)]);
    assert_eq!(of(&out.found, "guitarist"), [(performer, 0.60)]);
    // What the keep floors alone would have made of the stage is faint.
    assert_eq!(of(&out.faint, "everyone"), [(left, 0.10), (right, 0.09)]);
    assert_eq!(of(&out.faint, "guitarist"), [(left, 0.60)]);
}

#[test]
fn a_query_with_a_threshold_of_its_own_has_its_own_keep_floor() {
    let scores = [0.70, 0.45, 0.31, 0.20];
    let seen: Vec<Detection> = scores
        .iter()
        .enumerate()
        .map(|(i, &s)| guitar(place(i), s))
        .collect();
    let own = |id: &QueryId| (id.0 == "guitar").then_some(0.6);
    let params = MatchParams {
        keep: 0.5,
        ..MatchParams::default()
    };
    let plan = MatchPlan::new(&queries(), own, params);
    // The guitarists still ask for guitars at 0.3, so the model's query
    // is decoded for them.
    assert_eq!(plan.floors(), [0.075, 0.15]);
    let out = plan.see(&seen);
    assert_eq!(of(&out.found, "guitar"), [(place(0), 0.70)]);
    assert_eq!(
        of(&out.faint, "guitar"),
        [(place(1), 0.45), (place(2), 0.31)]
    );
}

/// A prompt for things has no more boxes, found and faint together, than
/// the most it may have: the faint ones take the room the found ones
/// leave, best first.
#[test]
fn the_faint_boxes_of_a_prompt_for_things_take_the_room_the_found_ones_leave() {
    let scores = [0.9, 0.8, 0.29, 0.28, 0.27, 0.26, 0.25];
    let seen: Vec<Detection> = scores
        .iter()
        .enumerate()
        .map(|(i, &s)| guitar(place(i), s))
        .collect();
    let params = MatchParams {
        keep: 0.5,
        max_per_query: 4,
        ..MatchParams::default()
    };
    let out = MatchPlan::new(&queries(), |_| None, params).see(&seen);
    assert_eq!(of(&out.found, "guitar").len(), 2);
    // The best of the faint ones, as many as there is room for.
    assert_eq!(
        of(&out.faint, "guitar"),
        [(place(2), 0.29), (place(3), 0.28)]
    );
}

/// A prompt for people can have its most of each. At the thresholds the
/// performer's box is the one person there is. At the keep floors two
/// fainter people stand inside it, which makes it a group's box to the
/// same rules, and the better of the two is the prompt's one pick: found
/// the performer, faint the person inside, two boxes where the prompt may
/// have one of a kind. Neither list is longer than the most there may be.
#[test]
fn a_prompt_for_people_can_have_its_most_found_and_its_most_faint() {
    let performer = r(0.40, 0.20, 0.60, 0.90);
    let left = r(0.40, 0.30, 0.49, 0.90);
    let right = r(0.51, 0.30, 0.60, 0.90);
    let seen = [
        person(performer, 0.20),
        person(left, 0.10),
        person(right, 0.09),
    ];
    let params = MatchParams {
        keep: 0.5,
        max_per_query: 1,
        ..MatchParams::default()
    };
    let out = MatchPlan::new(&queries(), |_| None, params).see(&seen);
    assert_eq!(of(&out.found, "everyone"), [(performer, 0.20)]);
    assert_eq!(of(&out.faint, "everyone"), [(left, 0.10)]);
}

/// A small generator of numbers that look random and are the same on
/// every run (a linear congruential one).
struct Dice(u64);

impl Dice {
    /// The next number in `0.0..1.0`.
    fn roll(&mut self) -> f64 {
        self.0 = self
            .0
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        (self.0 >> 11) as f64 / (1u64 << 53) as f64
    }

    /// A box somewhere on a stage, up to `w` wide and `h` high.
    fn bbox(&mut self, w: f64, h: f64) -> Rect {
        let (w, h) = (0.02 + self.roll() * w, 0.05 + self.roll() * h);
        let (x, y) = (self.roll() * (1.0 - w), self.roll() * (1.0 - h));
        Rect { x, y, w, h }
    }

    /// A score between 0.05 and 0.95.
    fn score(&mut self) -> f32 {
        (0.05 + 0.9 * self.roll()) as f32
    }
}

#[test]
fn what_is_found_does_not_depend_on_the_boxes_under_the_thresholds() {
    let mut dice = Dice(7);
    let reference = plan(1.0);
    let with_faint = plan(0.5);
    let (mut faint_seen, mut scenes_with_less) = (0, 0);
    for scene in 0..300 {
        let mut seen = Vec::new();
        for _ in 0..(2 + scene % 9) {
            seen.push(person(dice.bbox(0.25, 0.7), dice.score() * 0.4));
        }
        for _ in 0..(1 + scene % 7) {
            seen.push(guitar(dice.bbox(0.12, 0.15), dice.score()));
        }
        let firm: Vec<Detection> = seen
            .iter()
            .filter(|d| d.score >= if d.query.0 == "#person" { 0.15 } else { 0.3 })
            .cloned()
            .collect();
        let out = with_faint.see(&seen);
        // What the thresholds alone find, from the boxes at or above
        // them and from all of them.
        assert_eq!(out.found, reference.assign(&firm), "scene {scene}");
        assert_eq!(out.found, reference.assign(&seen), "scene {scene}");
        scenes_with_less += usize::from(firm.len() < seen.len());
        for d in &out.faint {
            let same = |f: &&Detection| f.query == d.query && f.bbox == d.bbox;
            assert!(
                out.found.iter().find(same).is_none(),
                "scene {scene}: {d:?}"
            );
            match d.query.0.as_str() {
                "everyone" => assert!((0.075..0.15).contains(&d.score), "{d:?}"),
                "guitar" => assert!((0.15..0.3).contains(&d.score), "{d:?}"),
                "guitarist" => assert!(d.score >= 0.15, "{d:?}"),
                other => panic!("a faint box of {other}"),
            }
        }
        faint_seen += out.faint.len();
    }
    // The scenes did hold boxes under the thresholds, and faint ones
    // came of them.
    assert!(scenes_with_less > 250, "{scenes_with_less}");
    assert!(faint_seen > 500, "{faint_seen}");
}

#[test]
fn split_finds_each_box_by_its_querys_threshold_and_keeps_the_order() {
    let boxes = [
        det("a", place(0), 0.9),
        det("b", place(1), 0.6),
        det("a", place(2), 0.5),
        det("b", place(3), 0.5),
        det("a", place(4), 0.2),
    ];
    let threshold = |id: &QueryId| if id.0 == "a" { 0.5 } else { 0.55 };
    let out = split(boxes.to_vec(), threshold);
    assert_eq!(
        out.found,
        [boxes[0].clone(), boxes[1].clone(), boxes[2].clone()]
    );
    assert_eq!(out.faint, [boxes[3].clone(), boxes[4].clone()]);
    // A score that is no number is not found.
    let none = split(vec![det("a", place(0), f32::NAN)], threshold);
    assert!(none.found.is_empty());
}
