//! Tests of the sound offset's arithmetic and of its two delay lines: what
//! goes in comes out later by exactly the delay, sample for sample and
//! frame for frame, whatever the sizes of the pieces.

use std::sync::Arc;
use std::time::Duration;

use ac_core::SourceId;
use ac_media::AudioBlock;

use super::*;
use crate::config::AUDIO_DELAY_MS;

/// A stereo 48 kHz block of `frames` sample frames whose samples count up
/// from `first`, so every sample says where in the stream it was.
fn counting(first: u32, frames: usize, pts: Duration) -> AudioBlock {
    let samples: Vec<f32> = (0..frames * 2).map(|i| (first + i as u32) as f32).collect();
    AudioBlock {
        source: SourceId("board".into()),
        seq: 7,
        pts,
        sample_rate: 48_000,
        channels: 2,
        samples: Arc::from(samples),
    }
}

/// The samples of `items` as the encoder gets them: silence as zeros.
fn samples(items: &[PacedAudio]) -> Vec<f32> {
    let mut out = Vec::new();
    for item in items {
        match item {
            PacedAudio::Block(block) => out.extend_from_slice(&block.samples),
            PacedAudio::Silence(frames) => out.extend(vec![0.0; *frames as usize * 2]),
        }
    }
    out
}

/// A program frame whose every byte is `value`.
fn frame(value: u8) -> VideoFrame {
    VideoFrame::new(
        SourceId("program".into()),
        u64::from(value),
        Duration::ZERO,
        2,
        2,
        Arc::from(vec![value; 16]),
    )
    .unwrap()
}

/// A small deterministic generator (xorshift), so a failing case repeats.
struct Dice(u64);

impl Dice {
    /// The next number below `n`.
    fn below(&mut self, n: u64) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0 % n
    }
}

#[test]
fn a_positive_offset_holds_only_the_sound() {
    assert_eq!(Offset::of(0, 30, 48_000), Offset::default());
    assert_eq!(
        Offset::of(40, 30, 48_000),
        Offset {
            frames: 0,
            samples: 1920
        }
    );
    // To the nearest sample frame: 44.1 and 132.3 of them.
    assert_eq!(Offset::of(1, 30, 44_100).samples, 44);
    assert_eq!(Offset::of(3, 30, 44_100).samples, 132);
    assert_eq!(Offset::of(2000, 60, 48_000).samples, 96_000);
}

#[test]
fn a_negative_offset_holds_the_picture_by_whole_frames_and_the_sound_for_the_rest() {
    // 40 ms is more than one frame at 30 fps: two frames (66.7 ms) of
    // picture and 26.7 ms of sound.
    assert_eq!(
        Offset::of(-40, 30, 48_000),
        Offset {
            frames: 2,
            samples: 1280
        }
    );
    // A whole number of frames needs no sound held.
    assert_eq!(
        Offset::of(-100, 30, 48_000),
        Offset {
            frames: 3,
            samples: 0
        }
    );
    assert_eq!(
        Offset::of(-500, 60, 48_000),
        Offset {
            frames: 30,
            samples: 0
        }
    );
    // One millisecond is still a whole frame of picture.
    assert_eq!(
        Offset::of(-1, 25, 48_000),
        Offset {
            frames: 1,
            samples: 1872
        }
    );
}

#[test]
fn every_offset_a_studio_may_ask_for_comes_out_to_half_a_sample() {
    for fps in [24, 25, 30, 50, 60, 120] {
        for rate in [8_000, 44_100, 48_000, 96_000, 192_000] {
            for ms in AUDIO_DELAY_MS {
                let offset = Offset::of(ms, fps, rate);
                let got = offset.sound_later_ms(fps, rate);
                let half_sample = 500.0 / f64::from(rate);
                assert!(
                    (got - f64::from(ms)).abs() <= half_sample + 1e-9,
                    "{ms} ms at {fps} fps, {rate} Hz: {offset:?} is {got} ms"
                );
                assert_eq!(
                    offset.frames > 0,
                    ms < 0,
                    "pictures only for a negative one"
                );
                // The picture is never held a whole frame more than asked.
                let held_ms = f64::from(offset.frames) * 1000.0 / f64::from(fps);
                assert!(held_ms < f64::from(ms.unsigned_abs()) + 1000.0 / f64::from(fps));
            }
        }
    }
}

#[test]
fn figures_no_studio_has_do_not_panic() {
    for ms in [i32::MIN, -1, 0, 1, i32::MAX] {
        for fps in [0, 1, u32::MAX] {
            for rate in [0, 1, u32::MAX] {
                let offset = Offset::of(ms, fps, rate);
                assert!(offset.sound_later_ms(fps, rate).is_finite());
            }
        }
    }
    // No frames a second is taken as one, and no rate holds no sound.
    assert_eq!(Offset::of(-1500, 0, 48_000), Offset::of(-1500, 1, 48_000));
    assert_eq!(Offset::of(250, 30, 0).samples, 0);
}

#[test]
fn no_delay_gives_back_the_very_items() {
    let mut line = SoundDelay::new(0);
    let block = counting(0, 480, Duration::ZERO);
    let out = line.pass(vec![
        PacedAudio::Block(block.clone()),
        PacedAudio::Silence(5),
    ]);
    assert_eq!(out.len(), 2);
    match &out[0] {
        PacedAudio::Block(b) => assert!(Arc::ptr_eq(&b.samples, &block.samples)),
        other => panic!("{other:?}"),
    }
    assert!(matches!(out[1], PacedAudio::Silence(5)));
    assert_eq!(line.held(), 0);
}

#[test]
fn sound_comes_out_the_delay_later_behind_a_lead_in_of_silence() {
    let mut line = SoundDelay::new(1000);
    assert_eq!(line.held(), 1000);
    let first = counting(1, 480, Duration::from_millis(100));
    let second = counting(1001, 480, Duration::from_millis(110));
    let third = counting(2001, 480, Duration::from_millis(120));
    // Two ticks of nothing but lead-in.
    for block in [&first, &second] {
        let out = line.pass(vec![PacedAudio::Block(block.clone())]);
        assert!(matches!(out[..], [PacedAudio::Silence(480)]), "{out:?}");
        assert_eq!(line.held(), 1000);
    }
    // The third: the lead-in's last 40 frames, then the first 440 of the
    // first block, which is split there.
    let out = line.pass(vec![PacedAudio::Block(third.clone())]);
    let [PacedAudio::Silence(40), PacedAudio::Block(head)] = &out[..] else {
        panic!("{out:?}");
    };
    assert_eq!(head.samples[..], first.samples[..880]);
    assert_eq!((head.pts, head.seq), (first.pts, first.seq));
    assert_eq!(line.held(), 1000);
    // Then the rest of it, its PTS moved on by what went before, and the
    // second block whole: the very block.
    let out = line.pass(vec![PacedAudio::Silence(520)]);
    let [PacedAudio::Block(tail), PacedAudio::Block(whole)] = &out[..] else {
        panic!("{out:?}");
    };
    assert_eq!(tail.samples[..], first.samples[880..]);
    let moved = Duration::from_nanos(440 * 1_000_000_000 / 48_000);
    assert_eq!(tail.pts, first.pts + moved);
    assert!(Arc::ptr_eq(&whole.samples, &second.samples));
    assert_eq!(line.held(), 1000);
}

#[test]
fn pieces_of_any_size_come_out_as_many_frames_and_in_order() {
    for seed in 1..=40u64 {
        let mut dice = Dice(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15));
        let delay = dice.below(3000);
        let mut line = SoundDelay::new(delay);
        let (mut sent, mut got) = (Vec::new(), Vec::new());
        let mut next = 1u32;
        for _ in 0..60 {
            let mut items = Vec::new();
            for _ in 0..dice.below(4) {
                let frames = dice.below(700) as usize;
                if dice.below(4) == 0 {
                    items.push(PacedAudio::Silence(frames as u64));
                } else {
                    items.push(PacedAudio::Block(counting(next, frames, Duration::ZERO)));
                    next += frames as u32 * 2;
                }
            }
            let given = samples(&items);
            let out = line.pass(items);
            let taken = samples(&out);
            assert_eq!(taken.len(), given.len(), "seed {seed}: as much out as in");
            assert!(
                out.iter().all(|item| frames_of(item) > 0),
                "seed {seed}: nothing empty is passed on"
            );
            assert_eq!(line.held(), delay, "seed {seed}");
            sent.extend(given);
            got.extend(taken);
        }
        // What came out is the delay's silence and then what went in.
        let mut want = vec![0.0; delay as usize * 2];
        want.extend(&sent);
        want.truncate(got.len());
        assert_eq!(got, want, "seed {seed}, delay {delay}");
    }
}

#[test]
fn nothing_in_gives_nothing_out() {
    let mut line = SoundDelay::new(480);
    assert!(line.pass(Vec::new()).is_empty());
    assert!(line.pass(vec![PacedAudio::Silence(0)]).is_empty());
    let empty = counting(0, 0, Duration::ZERO);
    assert!(line.pass(vec![PacedAudio::Block(empty)]).is_empty());
    assert_eq!(line.held(), 480);
}

#[test]
fn no_picture_delay_gives_back_the_very_frame() {
    let mut line = PictureDelay::new(0);
    let f = frame(1);
    assert!(Arc::ptr_eq(&line.pass(&f).data, &f.data));
    assert_eq!(line.held(), 0);
}

#[test]
fn a_picture_comes_out_its_delay_of_frames_later_behind_the_first_one() {
    let mut line = PictureDelay::new(2);
    let frames: Vec<VideoFrame> = (0..6).map(frame).collect();
    let out: Vec<u64> = frames.iter().map(|f| line.pass(f).seq).collect();
    // The first picture stands in until two have gone by.
    assert_eq!(out, [0, 0, 0, 1, 2, 3]);
    assert_eq!(line.held(), 2, "never more than the delay between calls");
    // Nothing is copied: what comes out is the frame that went in.
    let next = frame(9);
    assert!(Arc::ptr_eq(&line.pass(&next).data, &frames[4].data));
}

#[test]
fn a_picture_delay_of_one_frame_shows_the_frame_before() {
    let mut line = PictureDelay::new(1);
    let out: Vec<u64> = (0..4).map(|v| line.pass(&frame(v)).seq).collect();
    assert_eq!(out, [0, 0, 1, 2]);
}

/// A line of `delay` sample frames filled with `blocks`, which together
/// hold as many: the lead-in has gone out and the blocks are what is held.
fn filled(delay: u64, blocks: &[AudioBlock]) -> SoundDelay {
    let mut line = SoundDelay::new(delay);
    let lead_in = line.pass(blocks.iter().cloned().map(PacedAudio::Block).collect());
    assert!(samples(&lead_in).iter().all(|s| *s == 0.0));
    assert_eq!(line.held(), delay);
    line
}

/// What `line` holds, read out by pushing as much silence in.
fn read_out(line: &mut SoundDelay) -> Vec<f32> {
    let held = line.held();
    samples(&line.pass(vec![PacedAudio::Silence(held)]))
}

#[test]
fn hushing_fades_what_is_due_out_and_silences_the_rest_frame_for_frame() {
    // Three pieces of sound, so the ramp of 480 frames runs across the
    // first and into the second.
    let blocks = [
        counting(1, 100, Duration::ZERO),
        counting(201, 480, Duration::ZERO),
        counting(1161, 480, Duration::ZERO),
    ];
    let sound: Vec<f32> = blocks.iter().flat_map(|b| b.samples.to_vec()).collect();
    let mut line = filled(1060, &blocks);
    assert!(line.hush(480));
    assert_eq!(line.held(), 1060, "as many sample frames as before");
    let out = read_out(&mut line);
    assert_eq!(out.len(), sound.len());
    for frame in 0..480 {
        let gain = 1.0 - ((frame + 1) as f32 / 480.0).min(1.0);
        for channel in 0..2 {
            let i = frame * 2 + channel;
            assert_eq!(out[i], sound[i] * gain, "frame {frame} of the ramp");
        }
    }
    assert!(out[0] > 0.99 * sound[0], "the ramp starts at full level");
    assert_eq!(out[958], 0.0, "and ends on a frame of silence");
    assert!(out[960..].iter().all(|s| *s == 0.0), "silence behind it");
    // What comes in afterwards goes through the line as ever.
    let next = counting(5001, 1060, Duration::ZERO);
    line.pass(vec![PacedAudio::Block(next.clone())]);
    assert_eq!(read_out(&mut line), next.samples.to_vec());
}

#[test]
fn a_line_too_short_for_the_ramp_is_left_as_it_is() {
    let block = counting(1, 100, Duration::ZERO);
    let mut line = filled(100, std::slice::from_ref(&block));
    assert!(!line.hush(480));
    let out = line.pass(vec![PacedAudio::Silence(100)]);
    let [PacedAudio::Block(same)] = &out[..] else {
        panic!("{out:?}");
    };
    assert!(Arc::ptr_eq(&same.samples, &block.samples));
    // No delay holds nothing to hush, and a ramp of no length is none.
    assert!(!SoundDelay::new(0).hush(480));
    let mut line = filled(100, &[block]);
    assert!(!line.hush(0));
    assert!(read_out(&mut line).iter().all(|s| *s != 0.0));
    // A line exactly as long as the ramp is all ramp.
    let block = counting(1, 480, Duration::ZERO);
    let mut line = filled(480, std::slice::from_ref(&block));
    assert!(line.hush(480));
    assert_eq!(line.held(), 480);
    let out = read_out(&mut line);
    assert!(out[0] > 0.0 && out[958] == 0.0 && out[959] == 0.0);
}

#[test]
fn silence_in_the_ramps_way_ends_it() {
    // The lead-in itself: silence stays silence, as long as it was.
    let mut line = SoundDelay::new(1000);
    assert!(line.hush(480));
    assert_eq!(line.held(), 1000);
    assert!(read_out(&mut line).iter().all(|s| *s == 0.0));
    // Sound, a gap the pacer filled, more sound: the first piece starts
    // the ramp and nothing after the gap is heard.
    let mut line = SoundDelay::new(1000);
    line.pass(vec![
        PacedAudio::Block(counting(1, 100, Duration::ZERO)),
        PacedAudio::Silence(50),
        PacedAudio::Block(counting(301, 850, Duration::ZERO)),
    ]);
    assert!(line.hush(480));
    assert_eq!(line.held(), 1000);
    let out = read_out(&mut line);
    assert_eq!(out[0], 1.0 - 1.0 / 480.0);
    assert!(out[..200].iter().all(|s| *s > 0.0), "the ramp's start");
    assert!(out[200..].iter().all(|s| *s == 0.0), "silent from the gap");
}

#[test]
fn hushing_never_changes_how_much_the_line_holds_or_gives() {
    for seed in 1..=40u64 {
        let mut dice = Dice(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1);
        let delay = dice.below(3000);
        let mut line = SoundDelay::new(delay);
        let mut next = 1u32;
        for step in 0..60 {
            if dice.below(4) == 0 {
                let ramp = dice.below(700);
                let hushed = line.hush(ramp);
                assert_eq!(hushed, ramp > 0 && delay >= ramp, "seed {seed}");
            }
            let mut items = Vec::new();
            let mut given = 0u64;
            for _ in 0..dice.below(4) {
                let frames = dice.below(600);
                given += frames;
                if dice.below(5) == 0 {
                    items.push(PacedAudio::Silence(frames));
                } else {
                    items.push(PacedAudio::Block(counting(
                        next,
                        frames as usize,
                        Duration::ZERO,
                    )));
                    next += frames as u32 * 2;
                }
            }
            let out = line.pass(items);
            let got: u64 = out.iter().map(frames_of).sum();
            assert_eq!(got, given, "seed {seed}, step {step}");
            assert_eq!(line.held(), delay, "seed {seed}, step {step}");
        }
    }
}

#[test]
fn a_cleared_picture_line_keeps_its_delay_and_starts_over() {
    let mut line = PictureDelay::new(2);
    for value in 1..=3 {
        line.pass(&frame(value));
    }
    assert_eq!(line.held(), 2);
    line.clear();
    assert_eq!(line.held(), 0);
    // The next session's first picture is its lead-in, not an old one.
    let shown: Vec<u8> = (10..=13).map(|v| line.pass(&frame(v)).data[0]).collect();
    assert_eq!(shown, [10, 10, 10, 11]);
    // A line without a delay has nothing to let go of.
    let mut none = PictureDelay::new(0);
    none.clear();
    assert_eq!(none.pass(&frame(7)).data[0], 7);
}
