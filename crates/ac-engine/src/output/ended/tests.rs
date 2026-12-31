//! What is said of an ffmpeg that ended by itself ([`why`]), from
//! statistics made by hand: its four forms, and that the stream key's
//! filter touches what ffmpeg wrote and nothing else. The same words
//! through the controller, of an ffmpeg that exists, are in the restart
//! tests.

use ac_output::EncoderStats;

use super::why;
use crate::output::tests::stats;

/// The statistics of an ffmpeg that is gone: it exited with `exit_code`
/// (`None` when a signal ended it) after writing `lines` as it ended.
fn gone(exit_code: Option<i32>, lines: &[&str]) -> EncoderStats {
    EncoderStats {
        ffmpeg_alive: false,
        exit_code,
        errors_final: true,
        error_burst: lines.iter().map(|line| (*line).to_owned()).collect(),
        ..stats(7)
    }
}

#[test]
fn an_ffmpeg_that_ended_by_itself_is_reported_in_one_of_four_ways() {
    let lines = ["No space left on device", "Error writing trailer"];
    let said = "No space left on device / Error writing trailer";
    // It exited after writing why: its own lines, the cause first.
    assert_eq!(why(&gone(Some(1), &lines), None), said);
    // It exited without a word.
    assert_eq!(
        why(&gone(Some(234), &[]), None),
        "ffmpeg exited with status 234 without saying why"
    );
    // A signal ended it: that comes first, whatever it was busy with.
    assert_eq!(
        why(&gone(None, &lines), None),
        format!("ffmpeg was killed or crashed; its last errors: {said}")
    );
    assert_eq!(why(&gone(None, &[]), None), "ffmpeg was killed or crashed");
}

#[test]
fn the_stream_keys_filter_touches_what_ffmpeg_wrote_and_nothing_else() {
    // Every word of the engine's own sentences, as a stream key: the
    // sentences stay whole, and the key is struck from ffmpeg's lines.
    let words = [
        "ffmpeg", "was", "killed", "or", "crashed", "its", "last", "errors", "exited", "with",
        "status", "234", "without", "saying", "why",
    ];
    for key in words {
        let url = format!("rtmp://example.invalid/live/{key}");
        let url = Some(url.as_str());
        let said = format!("rtmp: Server refused {key} at rtmp://example.invalid/live/{key}");
        let shown = "rtmp: Server refused <redacted> at rtmp://example.invalid/live/<redacted>";
        assert_eq!(why(&gone(Some(1), &[&said]), url), shown, "{key}");
        assert_eq!(
            why(&gone(Some(234), &[]), url),
            "ffmpeg exited with status 234 without saying why",
            "{key}"
        );
        assert_eq!(
            why(&gone(None, &[&said]), url),
            format!("ffmpeg was killed or crashed; its last errors: {shown}"),
            "{key}"
        );
        assert_eq!(
            why(&gone(None, &[]), url),
            "ffmpeg was killed or crashed",
            "{key}"
        );
    }
}

#[test]
fn a_session_that_does_not_stream_has_nothing_to_hide() {
    let said = "show.mp4: No space left on device";
    assert_eq!(why(&gone(Some(1), &[said]), None), said);
}
