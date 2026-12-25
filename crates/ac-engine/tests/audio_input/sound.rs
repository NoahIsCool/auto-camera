//! The sound offset and the mute through the engine runtime (spec M12,
//! "A/V-synced to program video with a manual offset ... mute"), on the
//! program audio exactly as the encoder is sent it.
//!
//! The board's file is the fake signal, in which every sample says which
//! frame of the file it is, so the capture shows to the sample where the
//! board's sound starts and that nothing of it was changed. A positive
//! offset is that many sample frames of silence ahead of the board's first
//! block; a negative one is the first picture given three times (two
//! frames held) and the rest of the offset as silence; a mute is silence
//! in the sound's place, faded in and out over one block, with the sound
//! back where it would have been. With an offset the mute is still heard
//! at once, and its end the offset later.
//!
//! These run in real time, on whatever else the machine does, so each
//! claim says what must hold however the ticks fell. Where the capture
//! is placed against the engine's own count (the pacer's sample frames,
//! read from snapshots around a command), the count is a bound: the
//! command took effect between the snapshot before it and the first
//! snapshot that shows it. A claim to the sample is made where nothing
//! but the code under test decides it, and otherwise only in a session
//! whose pacer inserted and dropped nothing ([`clean`]). What the engine
//! cannot be asked afterwards (which source picture a tick composed) is
//! not claimed to the frame here; the lines' own tests do that
//! (`output::delay`, `output::tests::sound`).

use ac_engine::{EngineReport, EngineSnapshot};

use super::*;

/// Sample frames of the board's file: sixty blocks, and under 32768, so
/// no frame of the signal is zero on both sides.
const FRAMES: u64 = 60 * BLOCK;

/// Bytes of one 320x180 RGBA program frame.
const FRAME_BYTES: usize = 320 * 180 * 4;

/// Program frames captured from the start of a session: half a second.
const CAPTURED: usize = 15;

/// Sample frames a sound delay of 500 ms holds at 48 kHz.
const HELD: usize = 24_000;

/// Sample frames of one ramp of the mute at 48 kHz: one block.
const RAMP: usize = BLOCK as usize;

/// A stereo board file in `dir` and the studio that plays it as program
/// audio through a capturing ffmpeg; returns the studio, the audio capture
/// and the capture of the first [`CAPTURED`] program frames.
fn stereo_board(dir: &Path) -> (StudioConfig, PathBuf, PathBuf) {
    let wav = dir.join("board.wav");
    write_fake_wav(&wav, 48_000, 2, FRAMES, WavEncoding::Pcm16, false).unwrap();
    let video = dir.join("program.rgba");
    let more = format!(
        "-map 0:v:0 -frames:v {CAPTURED} -c:v rawvideo -pix_fmt rgba -f rawvideo -y '{}'",
        video.display()
    );
    let (ffmpeg, capture) = capturing(dir, &more);
    (
        board_studio(board(&wav, None, None), ffmpeg),
        capture,
        video,
    )
}

/// True for a frame of silence.
fn silent(frame: &(f32, f32)) -> bool {
    *frame == (0.0, 0.0)
}

/// The frames of silence the capture starts with.
fn lead_in(capture: &[(f32, f32)]) -> usize {
    capture.iter().take_while(|f| silent(f)).count()
}

/// True for a session whose pacer neither inserted silence nor dropped
/// audio and whose encoder took every sample: every sample frame of the
/// capture is then the board's, by count, or the sound path's doing.
fn clean(last: &EngineSnapshot) -> bool {
    let pacer = last.output.audio.expect("the session had audio");
    let dropped = last
        .output
        .stats
        .as_ref()
        .map_or(0, |s| s.audio_samples_dropped);
    pacer.silence == 0 && pacer.dropped == 0 && dropped == 0
}

/// Checks that the capture starts with `frames` of silence: exactly, in a
/// session whose pacer inserted none of its own, and otherwise at least
/// that many and at most that many more than the pacer inserted in the
/// whole session (a pacer that found no audio at the very start fills
/// more than its slack ahead of the first block).
fn assert_lead_in(capture: &[(f32, f32)], frames: usize, last: &EngineSnapshot) {
    let lead = lead_in(capture);
    let pacer = last.output.audio.expect("the session had audio");
    let most = frames + pacer.silence as usize;
    assert!(
        (frames..=most).contains(&lead),
        "{lead} frames of lead-in, not {frames} to {most}: {pacer:?}"
    );
}

/// Sample frames the encoder was given by the time of `snapshot`: the
/// pacer's count, since the sound path gives out as many as it takes in.
fn sent(snapshot: &EngineSnapshot) -> usize {
    let pacer = snapshot.output.audio.expect("the session has audio");
    (pacer.pushed + pacer.silence) as usize
}

/// Checks the board's untouched sound in `capture` as far as the session
/// allows, and returns how many frames of it there are. In a [`clean`]
/// session it runs on frame by frame ([`check_program`]). In any other
/// the pacer filled a gap and repaid it with a cut to the frame, and
/// where that fell is the machine's doing: every frame that is not
/// silence is still a frame of the board's file, its two sides of the
/// same frame, bit for bit.
fn check_board(capture: &[(f32, f32)], last: &EngineSnapshot) -> u64 {
    if clean(last) {
        return check_program(capture, 0, 1, FRAMES);
    }
    eprintln!("the pacer inserted or dropped audio: what holds on any machine only");
    let mut audio = 0;
    for (i, &(l, r)) in capture.iter().enumerate().filter(|(_, f)| !silent(f)) {
        let n = frame_of(0, l, FRAMES)
            .unwrap_or_else(|| panic!("frame {i}: {l} is not a sample of the board"));
        let right = fake_sample(1, n);
        assert_eq!(r.to_bits(), right.to_bits(), "frame {i}: not one frame");
        audio += 1;
    }
    audio
}

/// The gain of frame `j` of a block that fades in over one block.
fn fade_in(j: usize) -> f32 {
    ((j + 1) as f32 / RAMP as f32).min(1.0)
}

/// Checks that the block at `at` is the board's, fading in: the frames
/// of the file that come before the frame after it, at rising gain.
/// Returns that frame's place in the file.
fn assert_fade_in(capture: &[(f32, f32)], at: usize) -> u64 {
    let next = frame_of(0, capture[at + RAMP].0, FRAMES).expect("the board, untouched");
    for j in 0..RAMP {
        let n = (next + FRAMES - RAMP as u64 + j as u64) % FRAMES;
        let want = (
            fake_sample(0, n) * fade_in(j),
            fake_sample(1, n) * fade_in(j),
        );
        assert_eq!(capture[at + j], want, "frame {j} of the fade in");
    }
    next
}

/// Checks that the block at `at` is the board's, fading out: the frames
/// of the file that follow the frame before it, at falling gain down to
/// a frame of silence. Returns that frame's place in the file.
fn assert_fade_out(capture: &[(f32, f32)], at: usize) -> u64 {
    let before = frame_of(0, capture[at - 1].0, FRAMES).expect("the board, untouched");
    for j in 0..RAMP {
        let n = (before + 1 + j as u64) % FRAMES;
        let gain = 1.0 - fade_in(j);
        let want = (fake_sample(0, n) * gain, fake_sample(1, n) * gain);
        assert_eq!(capture[at + j], want, "frame {j} of the fade out");
    }
    before
}

/// Records three seconds of `config`'s program to `dir` and stops the
/// engine; returns its report.
fn record(config: StudioConfig, dir: &Path) -> EngineReport {
    let engine = start_real_time(config);
    record_program(&engine.handle(), &dir.join("program.mp4"), 3);
    engine.shutdown().unwrap()
}

/// Acceptance: a positive offset puts the board's sound that much later:
/// exactly that many sample frames of silence, then the board's audio,
/// bit for bit and unbroken, though the delay line splits its blocks.
#[test]
fn a_sound_offset_puts_the_board_exactly_that_much_later() {
    if !have("ffmpeg") || !have("ffprobe") {
        eprintln!("skipped: ffmpeg is not installed");
        return;
    }
    let dir = folder("offset-later");
    let (mut config, capture, _) = stereo_board(&dir);
    // 255 ms is 12,240 sample frames: twenty-five and a half blocks.
    config.output.audio_delay_ms = 255;
    let report = record(config, &dir);
    let last = &report.final_snapshot;
    assert_eq!(last.output.audio_delay_ms, 255);
    let capture = read_capture(&capture);
    assert_lead_in(&capture, 12_240, last);
    let audio = check_board(&capture[lead_in(&capture)..], last);
    assert!(audio > 0, "none of the board's sound");
    if clean(last) {
        assert!(audio >= 2 * 48_000, "only {audio} frames of audio");
    }
    // What is held back is never sent: the capture is as long as the
    // session's sound, not longer by the delay.
    assert_eq!(capture.len(), sent(last));
    let _ = std::fs::remove_dir_all(&dir);
}

/// Acceptance: a negative offset holds the picture back by whole frames
/// and the sound for the rest: 40 ms at 30 fps is the first picture three
/// times over (two frames held) and 1,280 sample frames of silence.
#[test]
fn a_negative_offset_holds_the_picture_and_the_rest_as_sound() {
    if !have("ffmpeg") || !have("ffprobe") {
        eprintln!("skipped: ffmpeg is not installed");
        return;
    }
    let dir = folder("offset-earlier");
    let (mut config, capture, video) = stereo_board(&dir);
    config.output.audio_delay_ms = -40;
    // The stage on program, so that its pictures change frame by frame.
    let engine = start_real_time(config);
    let h = engine.handle();
    let wide = ShotId("stage/wide".into());
    h.wait_until(WAIT, |s| s.shot(&wide).is_some_and(|v| v.available))
        .expect("the source delivers");
    h.send(EngineCommand::CutTo { shot: wide.clone() }).unwrap();
    h.wait_until(WAIT, |s| s.switcher.program.as_ref() == Some(&wide))
        .expect("the stage is on program");
    record_program(&h, &dir.join("program.mp4"), 3);
    let report = engine.shutdown().unwrap();
    let last = &report.final_snapshot;
    let capture = read_capture(&capture);
    assert_lead_in(&capture, 1280, last);
    let audio = check_board(&capture[lead_in(&capture)..], last);
    assert!(audio > 0, "none of the board's sound");
    if clean(last) {
        assert!(audio >= 2 * 48_000, "only {audio} frames of audio");
    }
    // The first picture stands in for the two that are held: it comes
    // three times at least. More often when the engine composed one
    // source picture twice or the encoder repeated a frame, which a busy
    // machine brings about and no count of the engine's tells apart
    // afterwards; the lines' own tests count the held frames exactly.
    let video = std::fs::read(&video).expect("the first frames were captured");
    let frames: Vec<&[u8]> = video.chunks_exact(FRAME_BYTES).collect();
    assert_eq!(frames.len(), CAPTURED, "whole frames");
    let run = frames.iter().take_while(|f| **f == frames[0]).count();
    assert!(run >= 3, "the first picture came {run} times");
    // And then the pictures move on (this program changes with its
    // source), unless the encoder stood in for ticks the engine skipped
    // or frames its queue refused with repeats of its own.
    let stats = last.output.stats.as_ref().expect("encoder stats");
    if last.timing.skipped_ticks == 0 && stats.frames_dropped == 0 && stats.frames_repeated == 0 {
        assert!(run < CAPTURED, "the picture never moved on");
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// Waits until `frames` more program frames than `from` were pushed.
fn pushed(h: &EngineHandle, from: u64, frames: u64) -> u64 {
    h.wait_until(WAIT, |s| s.output.frames_pushed >= from + frames)
        .expect("the output keeps running")
        .output
        .frames_pushed
}

/// Starts `config` and waits until its source and its board deliver.
fn start_delivering(config: StudioConfig) -> Engine {
    let engine = start_real_time(config);
    let wide = ShotId("stage/wide".into());
    engine
        .handle()
        .wait_until(WAIT, |s| {
            s.shot(&wide).is_some_and(|v| v.available)
                && s.audio_inputs
                    .iter()
                    .all(|a| a.state == SourceState::Running)
        })
        .expect("the source and the board deliver");
    engine
}

/// Starts a recording to `dir` and waits until its encoder runs.
fn start_recording(h: &EngineHandle, dir: &Path) {
    h.send(EngineCommand::StartOutput {
        rtmp_url: None,
        record_path: Some(dir.join("program.mp4")),
    })
    .unwrap();
    h.wait_until(WAIT, |s| s.output.state == OutputState::Running)
        .expect("the encoder starts");
}

/// Mutes the program or takes the mute back. Returns the sample frames
/// sent by the newest snapshot before the command and the first snapshot
/// that shows it done: the change took effect between the two.
fn set_muted(h: &EngineHandle, muted: bool) -> (usize, Arc<EngineSnapshot>) {
    let before = sent(&h.snapshot());
    h.send(EngineCommand::MuteProgram { muted }).unwrap();
    let after = h
        .wait_until(WAIT, |s| s.output.muted == muted)
        .expect("the mute is in the snapshot");
    (before, after)
}

/// Stops the output and the engine; returns the engine's report.
fn finish(engine: Engine) -> EngineReport {
    let h = engine.handle();
    h.send(EngineCommand::StopOutput).unwrap();
    h.wait_until(WAIT, |s| s.output.state == OutputState::Finished)
        .expect("the encoder finishes");
    engine.shutdown().unwrap()
}

/// Acceptance: an output started muted is silent from its first sample;
/// taking the mute back fades the board in over one block, and its sound
/// is where it would have been; muting again fades it out to silence.
#[test]
fn a_muted_program_is_silent_and_comes_back_in_step() {
    if !have("ffmpeg") || !have("ffprobe") {
        eprintln!("skipped: ffmpeg is not installed");
        return;
    }
    let dir = folder("mute");
    let (config, capture, _) = stereo_board(&dir);
    let engine = start_delivering(config);
    let h = engine.handle();
    // Muted before the show: the mute is the operator's, not a session's.
    h.send(EngineCommand::MuteProgram { muted: true }).unwrap();
    h.wait_until(WAIT, |s| s.output.muted).expect("muted");
    start_recording(&h, &dir);
    pushed(&h, 0, 30);
    let (before_back, back) = set_muted(&h, false);
    pushed(&h, back.output.frames_pushed, 45);
    let (before_mute, muted) = set_muted(&h, true);
    pushed(&h, muted.output.frames_pushed, 30);
    let report = finish(engine);
    let last = &report.final_snapshot;
    assert!(last.output.muted, "the mute outlasts the session");

    let capture = read_capture(&capture);
    assert_eq!(capture.len(), sent(last));
    // Whatever the pacer did: silent from the first sample until the mute
    // was taken back, and from one ramp after the second mute to the end.
    let start = lead_in(&capture);
    assert!(
        start >= before_back,
        "sound at {start}, muted to {before_back}"
    );
    assert!(start < before_mute, "the board never came back");
    let quiet_from = sent(&muted) + RAMP - 1;
    assert!(capture.len() > quiet_from, "the session ran on");
    let sound = capture[quiet_from..].iter().position(|f| !silent(f));
    assert_eq!(sound, None, "sound after the mute, from {quiet_from}");
    if !clean(last) {
        // One ramp after its first frame the board is untouched.
        let between = check_board(&capture[start + RAMP..before_mute], last);
        assert!(between > 0, "none of the board's sound between the mutes");
        let _ = std::fs::remove_dir_all(&dir);
        return;
    }
    // To the sample. The first block that came in after the mute was
    // taken back fades in, and no later than the first snapshot shows.
    assert!(
        start <= sent(&back),
        "back at {start}, not by {}",
        sent(&back)
    );
    assert_fade_in(&capture, start);
    // The silence at the end begins with the last frame of a ramp that
    // began at the mute.
    let end = capture.len() - capture.iter().rev().take_while(|f| silent(f)).count();
    let fade_out = end + 1 - RAMP;
    assert!(
        (before_mute..=sent(&muted)).contains(&fade_out),
        "the fade out at {fade_out}, the mute in {before_mute}..={}",
        sent(&muted)
    );
    assert_fade_out(&capture, fade_out);
    // Between the two fades the board's sound is whole and unbroken.
    let audio = check_program(&capture[start + RAMP..fade_out], 0, 1, FRAMES);
    assert!(audio >= 48_000, "only {audio} frames between the fades");
    let _ = std::fs::remove_dir_all(&dir);
}

/// Acceptance: with a sound delay a mute is still heard at once, and its
/// end the delay later. From one ramp after the mute until the delay
/// after it was taken back the encoder gets silence, though the mute
/// itself was shorter than the delay: what the delay held back when the
/// mute came never goes out. Then the board is back, in its place to the
/// sample.
#[test]
fn a_mute_with_a_sound_delay_is_heard_at_once_and_ends_the_delay_later() {
    if !have("ffmpeg") || !have("ffprobe") {
        eprintln!("skipped: ffmpeg is not installed");
        return;
    }
    let dir = folder("mute-delayed");
    let (mut config, capture, _) = stereo_board(&dir);
    config.output.audio_delay_ms = 500;
    let engine = start_delivering(config);
    let h = engine.handle();
    start_recording(&h, &dir);
    // The delay's half second of lead-in and a second of the board.
    pushed(&h, 0, 45);
    let (before_mute, muted) = set_muted(&h, true);
    // Taken back after 400 ms: sooner than the delay is long.
    pushed(&h, muted.output.frames_pushed, 12);
    let (before_back, back) = set_muted(&h, false);
    // Half a second of silence still, and then a second of the board.
    pushed(&h, back.output.frames_pushed, 45);
    let report = finish(engine);
    let last = &report.final_snapshot;
    assert!(!last.output.muted);

    let capture = read_capture(&capture);
    assert_eq!(capture.len(), sent(last), "what is held is never sent");
    assert_lead_in(&capture, HELD, last);
    // Whatever the pacer did: one ramp after the first snapshot that
    // shows the mute the output is silent, and stays so until the delay
    // after the last snapshot before the mute was taken back. An output
    // muted only the delay later would sound here for half a second, and
    // one that let the held sound go would sound at the end of it.
    let (quiet_from, quiet_to) = (sent(&muted) + RAMP - 1, before_back + HELD);
    assert!(capture.len() > quiet_to, "the session ran on");
    let sound = capture[quiet_from..quiet_to]
        .iter()
        .position(|f| !silent(f));
    assert_eq!(sound, None, "sound in the muted {quiet_from}..{quiet_to}");
    if !clean(last) {
        eprintln!("the pacer inserted or dropped audio: what holds on any machine only");
        let _ = std::fs::remove_dir_all(&dir);
        return;
    }
    // To the sample, in a session whose every frame is the board's by
    // count. The silence begins with the last frame of a ramp that began
    // at the mute, on the frames the delay was about to give out:
    let quiet = capture[..quiet_from]
        .iter()
        .rev()
        .take_while(|f| silent(f))
        .count();
    let fade_out = quiet_from - quiet + 1 - RAMP;
    assert!(
        (before_mute..=sent(&muted)).contains(&fade_out),
        "the fade out at {fade_out}, the mute in {before_mute}..={}",
        sent(&muted)
    );
    let heard = check_program(&capture[HELD..fade_out], 0, 1, FRAMES);
    assert!(heard >= 24_000, "only {heard} frames before the mute");
    let before = assert_fade_out(&capture, fade_out);
    // It ends the delay after the mute was taken back, with one block
    // fading in: the first that came in after it.
    let to = quiet_to + capture[quiet_to..].iter().take_while(|f| silent(f)).count();
    assert!(
        (before_back + HELD..=sent(&back) + HELD).contains(&to),
        "the fade in at {to}, the mute taken back in {before_back}..={} and {HELD} held",
        sent(&back)
    );
    let first = assert_fade_in(&capture, to);
    let exact = to + RAMP;
    let again = check_program(&capture[exact..], 0, 1, FRAMES);
    assert!(again >= 24_000, "only {again} frames after the mute");
    // And in its place: the board ran on, by count, while it was not
    // heard, so the sound that is back is the sound of its pictures.
    let apart = (exact + 1 - fade_out) as u64;
    assert_eq!((before + apart) % FRAMES, first, "the board is in step");
    let _ = std::fs::remove_dir_all(&dir);
}
