//! Tests for the group rule, on synthetic boxes shaped like the stages it
//! has to get right: a line of people, a speaker in front of other people,
//! a performer boxed together with their own parts.

use super::*;

/// A box from corner coordinates.
fn r(x0: f64, y0: f64, x1: f64, y1: f64) -> Rect {
    Rect {
        x: x0,
        y: y0,
        w: x1 - x0,
        h: y1 - y0,
    }
}

/// The boxes of `boxes` that [`drop_groups`] keeps, in order.
fn kept(boxes: &[Rect]) -> Vec<Rect> {
    let mut people: Vec<(Rect, f32)> = boxes.iter().map(|b| (*b, 0.2)).collect();
    drop_groups(&mut people);
    people.into_iter().map(|(b, _)| b).collect()
}

/// Three band members standing in a line, left to right.
fn line() -> [Rect; 3] {
    [
        r(0.12, 0.42, 0.24, 0.90),
        r(0.34, 0.44, 0.46, 0.91),
        r(0.56, 0.43, 0.68, 0.90),
    ]
}

#[test]
fn a_box_around_a_line_of_people_is_dropped() {
    let band = r(0.10, 0.40, 0.70, 0.92);
    let [a, b, c] = line();
    assert_eq!(kept(&[band, a, b, c]), [a, b, c]);
}

#[test]
fn two_people_are_enough_to_make_a_group() {
    let pair = r(0.10, 0.40, 0.48, 0.92);
    let [a, b, _] = line();
    assert_eq!(kept(&[pair, a, b]), [a, b]);
}

#[test]
fn a_speaker_in_front_of_smaller_people_is_kept() {
    // Downstage, nearly the height of the frame; two choir members at the
    // back are a third of that height and fall inside the speaker's box.
    let speaker = r(0.30, 0.10, 0.55, 0.95);
    let choir = [r(0.32, 0.30, 0.38, 0.58), r(0.45, 0.31, 0.51, 0.59)];
    let all = [speaker, choir[0], choir[1]];
    assert_eq!(kept(&all), all);
}

#[test]
fn a_performer_boxed_with_their_own_parts_is_kept() {
    // Head and shoulders, the upper body and the legs: the last two are
    // each over half the person's height and hardly overlap each other,
    // but they are stacked, not side by side.
    let body = r(0.40, 0.20, 0.52, 0.92);
    let head = r(0.42, 0.20, 0.50, 0.34);
    let upper = r(0.40, 0.20, 0.52, 0.58);
    let legs = r(0.41, 0.54, 0.51, 0.92);
    let all = [body, head, upper, legs];
    assert_eq!(kept(&all), all);
}

#[test]
fn two_boxes_on_the_same_person_are_not_two_people() {
    // The detector's own near-duplicates: both tall, one on top of the
    // other.
    let body = r(0.40, 0.20, 0.52, 0.92);
    let again = r(0.41, 0.24, 0.51, 0.92);
    let tighter = r(0.42, 0.30, 0.52, 0.90);
    let all = [body, again, tighter];
    assert_eq!(kept(&all), all);
}

#[test]
fn audience_heads_in_front_of_a_performer_do_not_make_a_group() {
    let performer = r(0.40, 0.25, 0.56, 0.95);
    let heads = [
        r(0.41, 0.80, 0.47, 0.93),
        r(0.49, 0.82, 0.55, 0.95),
        r(0.44, 0.70, 0.49, 0.80),
    ];
    let all = [performer, heads[0], heads[1], heads[2]];
    assert_eq!(kept(&all), all);
}

#[test]
fn a_box_holding_small_people_is_kept() {
    // The documented limit: a projection screen of photos boxed as a
    // person looks, in boxes, like a speaker in front of those people.
    let screen = r(0.10, 0.17, 0.76, 0.83);
    let photos = [r(0.15, 0.20, 0.20, 0.30), r(0.40, 0.25, 0.45, 0.35)];
    let all = [screen, photos[0], photos[1]];
    assert_eq!(kept(&all), all);
}

#[test]
fn people_beside_a_box_are_not_its_members() {
    // Two tall neighbours, each only half inside the middle person's box.
    let middle = r(0.40, 0.30, 0.60, 0.90);
    let left = r(0.30, 0.32, 0.50, 0.90);
    let right = r(0.50, 0.32, 0.70, 0.90);
    let all = [middle, left, right];
    assert_eq!(kept(&all), all);
}

#[test]
fn one_tall_member_and_small_people_do_not_make_a_group() {
    let outer = r(0.20, 0.20, 0.60, 0.90);
    let tall = r(0.22, 0.25, 0.36, 0.90);
    let small = [r(0.42, 0.30, 0.48, 0.50), r(0.50, 0.30, 0.56, 0.50)];
    let all = [outer, tall, small[0], small[1]];
    assert_eq!(kept(&all), all);
}

#[test]
fn a_member_is_at_least_half_the_height_and_mostly_inside() {
    // Exactly representable numbers, so the thresholds themselves are
    // tested: half the height is tall enough, a hair under is not.
    let outer = r(0.0, 0.0, 0.5, 0.5);
    let a = r(0.0, 0.25, 0.125, 0.5);
    let b = r(0.25, 0.25, 0.375, 0.5);
    assert_eq!(kept(&[outer, a, b]), [a, b], "both exactly half as tall");
    let short = r(0.25, 0.265625, 0.375, 0.5);
    assert_eq!(kept(&[outer, a, short]).len(), 3, "one under half");
    // Four fifths inside is enough, a little less is not.
    let b = r(0.375, 0.25, 0.53125, 0.5);
    assert_eq!(kept(&[outer, a, b]), [a, b], "0.125 of 0.15625 wide inside");
    let b = r(0.375, 0.25, 0.546875, 0.5);
    assert_eq!(kept(&[outer, a, b]).len(), 3, "0.125 of 0.171875 inside");
}

#[test]
fn members_are_at_least_half_the_wider_width_apart() {
    let outer = r(0.0, 0.0, 0.5, 0.5);
    let a = r(0.0, 0.0, 0.25, 0.5);
    // Centres exactly half of the wider box's width apart.
    let b = r(0.1875, 0.0, 0.3125, 0.5);
    assert_eq!(kept(&[outer, a, b]), [a, b]);
    // One step further in, they are one on top of the other.
    let b = r(0.1796875, 0.0, 0.3046875, 0.5);
    assert_eq!(kept(&[outer, a, b]).len(), 3);
    // Touching and apart both count as side by side.
    let b = r(0.25, 0.0, 0.375, 0.5);
    assert_eq!(kept(&[outer, a, b]), [a, b]);
    let b = r(0.375, 0.0, 0.5, 0.5);
    assert_eq!(kept(&[outer, a, b]), [a, b]);
}

/// Two singers at one microphone overlap by almost half a body; the box
/// around the pair is still not a person.
#[test]
fn a_duet_at_one_microphone_is_a_group() {
    let left = r(0.40, 0.30, 0.50, 0.90);
    let right = r(0.46, 0.31, 0.56, 0.90);
    let pair = r(0.40, 0.30, 0.56, 0.90);
    assert_eq!(kept(&[pair, left, right]), [left, right]);
}

/// A narrow tall part at the side of a body (a leg, an arm holding a
/// stand) lies inside the upper body's width, so the two are not
/// neighbours, however narrow the part is.
#[test]
fn a_narrow_part_at_the_side_of_a_body_is_not_a_neighbour() {
    let body = r(0.40, 0.20, 0.52, 0.92);
    let upper = r(0.40, 0.20, 0.52, 0.60);
    let leg = r(0.47, 0.52, 0.52, 0.92);
    let arm = r(0.40, 0.25, 0.43, 0.62);
    for part in [leg, arm] {
        let all = [body, upper, part];
        assert_eq!(kept(&all), all);
    }
}

#[test]
fn the_result_does_not_depend_on_the_order_of_the_boxes() {
    let band = r(0.10, 0.40, 0.70, 0.92);
    let [a, b, c] = line();
    let speaker = r(0.74, 0.10, 0.99, 0.95);
    let behind = [r(0.76, 0.30, 0.82, 0.58), r(0.89, 0.31, 0.95, 0.59)];
    let mut boxes = vec![band, a, b, c, speaker, behind[0], behind[1]];
    for _ in 0..boxes.len() {
        boxes.rotate_left(1);
        let out = kept(&boxes);
        assert_eq!(out.len(), 6, "{out:?}");
        assert!(!out.contains(&band));
        assert!(out.contains(&speaker));
    }
    boxes.reverse();
    assert!(!kept(&boxes).contains(&band));
}

#[test]
fn scores_are_carried_along_untouched() {
    let band = r(0.10, 0.40, 0.70, 0.92);
    let [a, b, c] = line();
    let mut people = vec![(a, 0.21), (band, 0.9), (b, 0.19), (c, 0.2)];
    drop_groups(&mut people);
    assert_eq!(people, [(a, 0.21), (b, 0.19), (c, 0.2)]);
}

#[test]
fn fewer_than_three_boxes_are_never_changed() {
    assert!(kept(&[]).is_empty());
    let outer = r(0.1, 0.1, 0.9, 0.9);
    let inner = r(0.2, 0.2, 0.4, 0.9);
    assert_eq!(kept(&[outer]), [outer]);
    assert_eq!(kept(&[outer, inner]), [outer, inner]);
}

#[test]
fn identical_and_empty_boxes_are_nobodys_members() {
    // The same box three times: no box is another's member.
    let body = r(0.40, 0.20, 0.52, 0.92);
    assert_eq!(kept(&[body, body, body]).len(), 3);
    // Boxes without area lie inside nothing, and nothing lies inside them.
    let outer = r(0.0, 0.0, 0.5, 0.5);
    let line_a = r(0.1, 0.0, 0.1, 0.5);
    let line_b = r(0.3, 0.0, 0.3, 0.5);
    assert_eq!(kept(&[outer, line_a, line_b]).len(), 3);
    let flat = r(0.0, 0.2, 0.5, 0.2);
    let a = r(0.0, 0.0, 0.2, 0.5);
    let b = r(0.3, 0.0, 0.5, 0.5);
    let out = kept(&[flat, a, b, outer]);
    assert_eq!(out, [flat, a, b], "only the real group box goes");
}
