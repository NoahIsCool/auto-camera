//! The controller's per-tick calls on the engine thread: pushing the
//! program and reading the output's view.
//!
//! [`OutputController::push`] hands the encoder exactly one frame per tick,
//! plus a repeat owed for each tick the engine skipped, so the encoded
//! frame count is the master clock; the [`AudioPacer`] then plans the
//! program audio against that count, filling a lag with silence and
//! dropping audio that runs too far ahead. On a tick the engine ran late
//! it allows for the audio a source on time made meanwhile: the runtime
//! says how far behind its due time it took the tick's audio (see
//! [`crate::audio`]). Neither call blocks: the encoder's queues drop
//! instead (see `ac_output`).
//!
//! Between the pacer and the encoder sit the operator's two controls over
//! the program's sound (spec M12), as one path ([`super::sound`]). The
//! mute replaces what the pacer planned with silence of the same length,
//! so pacing goes on behind it. The sound offset ([`super::delay`]) holds
//! the planned sound, or the program's pictures, back by a fixed amount,
//! giving out as much as it takes in, so the counts the pacer works with
//! are the encoder's. A mute also silences what the offset still holds,
//! so it is heard at once; the path's docs say why both are needed.
//!
//! Ticks the engine skipped are repaid with repeats of the encoder's last
//! frame, with or without an offset, and the picture's delay line is not
//! turned for them: it holds as many frames as before. So after a stall
//! the pictures it held come out that many frames later than their sound,
//! for as many frames as the line is long, and the first picture taken
//! after the stall is in step again. A stall is seen in any case; this
//! keeps its repair to one cheap debt instead of a burst of old frames
//! pushed into the encoder's queue just when the engine is behind.
//!
//! Each item that is left is measured by the session's program meter
//! ([`LoudnessMeter`], spec M12) just before it goes to the encoder:
//! source blocks are read in place and inserted silence is measured
//! without a buffer, so the meter adds no copy to the hot path (the one
//! copy of a block is into the encoder's queue) and reads the program
//! audio as the encoder is given it. Should the encoder's queue be full,
//! it drops the block and later writes silence of the same length instead
//! (see `ac_output`): the meter has then measured audio the recording
//! lacks, but the two timelines stay the same length.

use std::time::Duration;

use ac_audio::LoudnessMeter;
use ac_media::{AudioBlock, VideoFrame};
use ac_output::ProgramEncoder;

use super::OutputController;
use crate::audio::{AudioPacer, PacedAudio};
use crate::snapshot::OutputView;

impl OutputController {
    /// Pushes one program frame and the program audio drained this tick,
    /// `behind` after the tick was due on the engine's clock (for the
    /// pacer; see [`AudioPacer::plan`]). `skipped` ticks were skipped just
    /// before this one; the encoder is owed a repeated frame for each, and
    /// they count as pushed, so the encoded timeline and the audio target
    /// stay on the master clock. They also count as engine time for a
    /// restart that waits (see `restart`), encoder or not. With a sound
    /// offset the frame or the sound that goes to the encoder is an older
    /// one, count for count (see the module docs).
    pub fn push(
        &mut self,
        frame: &VideoFrame,
        audio: Vec<AudioBlock>,
        behind: Duration,
        skipped: u64,
    ) {
        self.ticks += skipped;
        // A session that begins on the next tick has none of the audio
        // this tick took, which runs to this long after it was due.
        self.taken_late = behind;
        let Some(encoder) = &self.encoder else {
            // Between sessions a held picture is only memory, and the
            // audio is thrown away.
            self.picture.clear();
            return;
        };
        self.frames_pushed += encoder.repeat_frames(skipped);
        if encoder.push_frame(&self.picture.pass(frame)).is_ok() {
            self.frames_pushed += 1;
        }
        let Some(pacer) = &mut self.pacer else {
            return;
        };
        let planned = pacer.plan(self.frames_pushed, audio, behind);
        for item in self.sound.pass(planned) {
            measure(self.meter.as_mut(), &item);
            let _ = match item {
                PacedAudio::Block(block) => encoder.push_audio_block(&block),
                PacedAudio::Silence(frames) => {
                    let channels = encoder.config().audio.map_or(2, |a| a.channels);
                    let n = usize::try_from(frames).unwrap_or(0) * usize::from(channels);
                    encoder.push_audio(&vec![0.0; n])
                }
            };
        }
    }

    /// The output as published in snapshots.
    pub fn view(&self) -> OutputView {
        OutputView {
            state: self.state.clone(),
            rtmp_url: self.rtmp_url.as_deref().map(ac_output::config::redact_url),
            record_path: self.record_path.clone(),
            recording_failed: self.recording_failed.clone(),
            finish_note: self.finish_note.clone(),
            recordings: self.parts.listed(),
            restart: self.restart_view(),
            stats: self
                .encoder
                .as_ref()
                .map(ProgramEncoder::stats)
                .or_else(|| self.last_stats.clone()),
            audio: self.pacer.as_ref().map(AudioPacer::stats),
            audio_format: self.audio.filter(|_| self.live()),
            loudness: self.meter.as_ref().map(LoudnessMeter::reading),
            frames_pushed: self.frames_pushed,
            muted: self.sound.is_muted(),
            audio_delay_ms: self.settings.audio_delay_ms,
            has_sound: self.settings.audio_source.is_some(),
            keep_awake: self.awake.state(),
        }
    }
}

/// Measures one planned item on the program meter, if there is one. The
/// pacer only plans blocks in the meter's format, so the meter refuses
/// nothing here.
fn measure(meter: Option<&mut LoudnessMeter>, item: &PacedAudio) {
    let Some(meter) = meter else {
        return;
    };
    match item {
        PacedAudio::Block(block) => {
            let _ = meter.push(block.sample_rate, block.channels, &block.samples);
        }
        PacedAudio::Silence(frames) => meter.push_silence(*frames),
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use ac_core::SourceId;

    use super::*;

    /// `seconds` of a stereo 48 kHz 1 kHz sine whose crest is at `dbfs`.
    fn tone(dbfs: f64, seconds: u32) -> AudioBlock {
        let amplitude = 10f64.powf(dbfs / 20.0);
        let samples: Vec<f32> = (0..48_000 * seconds)
            .flat_map(|n| {
                let x = amplitude * (2.0 * std::f64::consts::PI * f64::from(n) / 48.0).sin();
                [x as f32; 2]
            })
            .collect();
        AudioBlock {
            source: SourceId("stage".into()),
            seq: 0,
            pts: Duration::ZERO,
            sample_rate: 48_000,
            channels: 2,
            samples: Arc::from(samples),
        }
    }

    #[test]
    fn the_meter_measures_blocks_and_inserted_silence() {
        let mut meter = LoudnessMeter::new(48_000, 2).unwrap();
        measure(Some(&mut meter), &PacedAudio::Silence(48_000));
        measure(Some(&mut meter), &PacedAudio::Block(tone(-23.0, 20)));
        let r = meter.reading();
        assert_eq!(r.measured, Duration::from_secs(21));
        // The silence is below the absolute gate: the tone's loudness.
        let integrated = r.integrated.unwrap();
        assert!((integrated + 23.0).abs() < 0.1, "{integrated}");
        // Without a meter (no audio in the session) nothing happens.
        measure(None, &PacedAudio::Silence(10));
    }

    #[test]
    fn a_block_in_another_format_is_not_measured() {
        let mut meter = LoudnessMeter::new(44_100, 2).unwrap();
        measure(Some(&mut meter), &PacedAudio::Block(tone(-23.0, 1)));
        assert_eq!(meter.reading(), Default::default());
    }
}
