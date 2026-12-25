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
//! back where it would have been.

use ac_engine::{EngineReport, EngineSnapshot};

use super::*;

/// Sample frames of the board's file: sixty blocks, and under 32768, so
/// no frame of the signal is zero on both sides.
const FRAMES: u64 = 60 * BLOCK;

/// Bytes of one 320x180 RGBA program frame.
const FRAME_BYTES: usize = 320 * 180 * 4;

/// A stereo board file in `dir` and the studio that plays it as program
/// audio through a capturing ffmpeg; returns the studio, the audio capture
/// and the capture of the first eight program frames.
fn stereo_board(dir: &Path) -> (StudioConfig, PathBuf, PathBuf) {
    let wav = dir.join("board.wav");
    write_fake_wav(&wav, 48_000, 2, FRAMES, WavEncoding::Pcm16, false).unwrap();
    let video = dir.join("program.rgba");
    let more = format!(
        "-map 0:v:0 -frames:v 8 -c:v rawvideo -pix_fmt rgba -f rawvideo -y '{}'",
        video.display()
    );
    let (ffmpeg, capture) = capturing(dir, &more);
    (
        board_studio(board(&wav, None, None), ffmpeg),
        capture,
        video,
    )
}

/// The frames of silence the capture starts with.
fn lead_in(capture: &[(f32, f32)]) -> usize {
    capture.iter().take_while(|f| **f == (0.0, 0.0)).count()
}

/// Checks that the capture starts with `frames` of silence: exactly, in a
/// session whose pacer inserted none of its own, and at least that many
/// otherwise (a pacer that found no audio at the very start fills more
/// than its slack ahead of the first block).
fn assert_lead_in(capture: &[(f32, f32)], frames: usize, last: &EngineSnapshot) {
    let lead = lead_in(capture);
    let pacer = last.output.audio.expect("the session had audio");
    if pacer.silence == 0 {
        assert_eq!(lead, frames, "the lead-in, to the sample");
    } else {
        assert!(lead >= frames, "{lead} frames of lead-in, {pacer:?}");
    }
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
    let audio = check_program(&capture[lead_in(&capture)..], 0, 1, FRAMES);
    assert!(audio >= 2 * 48_000, "only {audio} frames of audio");
    // What is held back is never sent: the capture is as long as the
    // session's sound, not longer by the delay.
    let pacer = last.output.audio.unwrap();
    assert_eq!(capture.len() as u64, pacer.pushed + pacer.silence);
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
    let audio = check_program(&capture[lead_in(&capture)..], 0, 1, FRAMES);
    assert!(audio >= 2 * 48_000, "only {audio} frames of audio");
    // The first picture stands in for the two that are held. (A frame the
    // encoder's queue dropped is repeated too, which can only make the run
    // longer.)
    let video = std::fs::read(&video).expect("the first frames were captured");
    let frames: Vec<&[u8]> = video.chunks_exact(FRAME_BYTES).collect();
    assert_eq!(frames.len(), 8, "eight whole frames");
    let run = frames.iter().take_while(|f| **f == frames[0]).count();
    assert!(run >= 3, "the first picture came {run} times");
    // And then the pictures move on: this program changes every frame.
    let stats = last.output.stats.as_ref().expect("encoder stats");
    if stats.frames_dropped == 0 {
        assert_eq!(run, 3, "exactly the two held frames");
        assert!(
            frames[3..].windows(2).all(|w| w[0] != w[1]),
            "the pictures after the lead-in differ frame by frame"
        );
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// The gain of frame `j` of a block that fades in over one block.
fn fade_in(j: usize) -> f32 {
    ((j + 1) as f32 / BLOCK as f32).min(1.0)
}

/// Waits until `frames` more program frames than `from` were pushed.
fn pushed(h: &EngineHandle, from: u64, frames: u64) -> u64 {
    h.wait_until(WAIT, |s| s.output.frames_pushed >= from + frames)
        .expect("the output keeps running")
        .output
        .frames_pushed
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
    let engine = start_real_time(config);
    let h = engine.handle();
    let wide = ShotId("stage/wide".into());
    h.wait_until(WAIT, |s| {
        s.shot(&wide).is_some_and(|v| v.available)
            && s.audio_inputs
                .iter()
                .all(|a| a.state == SourceState::Running)
    })
    .expect("the source and the board deliver");
    let mute = |muted| h.send(EngineCommand::MuteProgram { muted }).unwrap();
    // Muted before the show: the mute is the operator's, not a session's.
    mute(true);
    h.wait_until(WAIT, |s| s.output.muted).expect("muted");
    h.send(EngineCommand::StartOutput {
        rtmp_url: None,
        record_path: Some(dir.join("program.mp4")),
    })
    .unwrap();
    h.wait_until(WAIT, |s| s.output.state == OutputState::Running)
        .expect("the encoder starts");
    let at = pushed(&h, 0, 30);
    mute(false);
    let live = h.wait_until(WAIT, |s| !s.output.muted).expect("unmuted");
    let at = pushed(&h, at.max(live.output.frames_pushed), 45);
    mute(true);
    let again = h.wait_until(WAIT, |s| s.output.muted).expect("muted again");
    pushed(&h, at.max(again.output.frames_pushed), 30);
    h.send(EngineCommand::StopOutput).unwrap();
    h.wait_until(WAIT, |s| s.output.state == OutputState::Finished)
        .expect("the encoder finishes");
    let report = engine.shutdown().unwrap();
    assert!(
        report.final_snapshot.output.muted,
        "the mute outlasts the session"
    );

    let capture = read_capture(&capture);
    // Silent from the first sample, for most of a second.
    let start = lead_in(&capture);
    assert!(start >= 40_000, "only {start} frames of silence first");
    // Then one block fading in. The block after it says which frames of
    // the board's file the faded ones are.
    let exact = start + BLOCK as usize;
    let first = frame_of(0, capture[exact].0, FRAMES).expect("the board's sound, untouched");
    for j in 0..BLOCK as usize {
        let n = (first + FRAMES - BLOCK + j as u64) % FRAMES;
        let want = (
            fake_sample(0, n) * fade_in(j),
            fake_sample(1, n) * fade_in(j),
        );
        assert_eq!(capture[start + j], want, "frame {j} of the fade in");
    }
    // The last frame that is not silence is the last but one of the block
    // that fades out (its last frame has no gain left).
    let end = capture.len()
        - capture
            .iter()
            .rev()
            .take_while(|f| **f == (0.0, 0.0))
            .count();
    assert!(capture.len() - end >= 40_000, "silent again to the end");
    let fade_out = end + 1 - BLOCK as usize;
    // Between the two fades the board's sound is whole and unbroken.
    let audio = check_program(&capture[exact..fade_out], 0, 1, FRAMES);
    assert!(audio >= 48_000, "only {audio} frames between the fades");
    let before = frame_of(0, capture[fade_out - 1].0, FRAMES).expect("the frame before the fade");
    for j in 0..BLOCK as usize {
        let n = (before + 1 + j as u64) % FRAMES;
        let gain = 1.0 - fade_in(j);
        let want = (fake_sample(0, n) * gain, fake_sample(1, n) * gain);
        assert_eq!(capture[fade_out + j], want, "frame {j} of the fade out");
    }
    let _ = std::fs::remove_dir_all(&dir);
}
