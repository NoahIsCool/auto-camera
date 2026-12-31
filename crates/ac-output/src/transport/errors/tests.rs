//! Tests of the error log: the newest line, the bursts, what ffmpeg
//! ended on, and when that is all there.

use super::*;

/// What ffmpeg 9.1 ends on when it is given a queue length before an
/// input, as the stderr reader records the lines.
const REFUSAL: [&str; 3] = [
    "Option thread_queue_size (set the maximum number of queued packets per stream on the \
     muxer) cannot be applied to input url pipe:0 -- you are trying to apply an input option \
     to an output file or vice versa. Move this option before the file it belongs to.",
    "Error parsing options for input file pipe:0.",
    "Error opening input files: Invalid argument",
];

/// `ms` milliseconds after `start`.
fn after(start: Instant, ms: u64) -> Instant {
    start + Duration::from_millis(ms)
}

/// A log with `lines` recorded as ffmpeg's own, `step` milliseconds apart
/// from `start` on.
fn logged(lines: &[&str], start: Instant, step: u64) -> ErrorLog {
    let mut log = ErrorLog::default();
    for (line, i) in lines.iter().zip(0..) {
        log.record(line, Kind::Other, after(start, i * step));
    }
    log
}

#[test]
fn nothing_recorded_is_no_line_and_no_burst() {
    let log = ErrorLog::default();
    assert_eq!(log.newest(), None);
    assert!(log.burst().is_empty());
}

#[test]
fn what_ffmpeg_ended_on_is_given_whole_and_in_order() {
    let log = logged(&REFUSAL, Instant::now(), 1);
    assert_eq!(log.burst(), REFUSAL);
    assert_eq!(log.newest().as_deref(), Some(REFUSAL[2]));
    // One line is a burst too, and so are two.
    assert_eq!(
        logged(&REFUSAL[..1], Instant::now(), 1).burst(),
        [REFUSAL[0]]
    );
    assert_eq!(
        logged(&REFUSAL[..2], Instant::now(), 1).burst(),
        REFUSAL[..2]
    );
}

#[test]
fn an_error_from_earlier_in_the_show_is_not_part_of_the_burst() {
    let start = Instant::now();
    let mut log = logged(&["aac: a hiccup"], start, 0);
    // Ten minutes on ffmpeg ends.
    let end = start + Duration::from_secs(600);
    for (line, i) in REFUSAL.iter().zip(0..) {
        log.record(line, Kind::Other, after(end, i));
    }
    assert_eq!(log.burst(), REFUSAL);
}

#[test]
fn a_burst_takes_lines_for_a_set_time_from_its_first() {
    let start = Instant::now();
    let mut log = logged(&["first"], start, 0);
    log.record("at the limit", Kind::Other, start + BURST);
    assert_eq!(log.burst(), ["first", "at the limit"]);
    // Counted from the burst's first line, not from the line before.
    let past = start + BURST + Duration::from_nanos(1);
    log.record("past it", Kind::Other, past);
    assert_eq!(log.burst(), ["past it"]);
    assert_eq!(log.newest().as_deref(), Some("past it"));
    // The new burst has its own time.
    log.record("with it", Kind::Other, past + BURST);
    assert_eq!(log.burst(), ["past it", "with it"]);
}

#[test]
fn a_reading_earlier_than_the_bursts_first_is_the_same_moment() {
    let start = Instant::now() + Duration::from_secs(5);
    let mut log = logged(&["first"], start, 0);
    log.record("second", Kind::Other, start - Duration::from_secs(4));
    assert_eq!(log.burst(), ["first", "second"]);
}

#[test]
fn a_long_burst_is_its_first_two_lines_a_mark_and_its_last() {
    let lines = ["the cause", "what came of it", "and of that", "the end"];
    let log = logged(&lines, Instant::now(), 1);
    assert_eq!(
        log.burst(),
        ["the cause", "what came of it", LEFT_OUT, "the end"]
    );
    assert_eq!(log.newest().as_deref(), Some("the end"));
}

#[test]
fn a_burst_longer_than_it_holds_keeps_its_first_lines_and_its_newest() {
    let start = Instant::now();
    let mut log = ErrorLog::default();
    for i in 0..3 * BURST_LINES as u64 {
        log.record(&format!("line {i}"), Kind::Other, after(start, i));
    }
    let last = format!("line {}", 3 * BURST_LINES - 1);
    assert_eq!(log.burst(), ["line 0", "line 1", LEFT_OUT, last.as_str()]);
    assert_eq!(log.own.lines.len(), BURST_LINES);
    // The stream's burst holds as many, and loses lines the same way.
    let mut log = ErrorLog::default();
    for i in 0..3 * BURST_LINES as u64 {
        log.record(&format!("line {i}"), Kind::Stream, after(start, i));
    }
    assert_eq!(log.burst(), ["line 0", "line 1", LEFT_OUT, last.as_str()]);
    assert_eq!(log.stream.lines.len(), BURST_LINES);
}

#[test]
fn a_line_equal_to_the_one_before_it_is_no_new_line() {
    let log = logged(&["a", "a", "b", "b", "b"], Instant::now(), 1);
    assert_eq!(log.burst(), ["a", "b"]);
    // Only the line before counts: said again later, it is a line.
    let log = logged(&["a", "b", "a"], Instant::now(), 1);
    assert_eq!(log.burst(), ["a", "b", "a"]);
}

#[test]
fn a_pipes_failure_is_recorded_only_while_no_error_is_known() {
    let start = Instant::now();
    let mut log = ErrorLog::default();
    log.record("video pipe: broken", Kind::Pipe, start);
    assert_eq!(log.newest().as_deref(), Some("video pipe: broken"));
    assert_eq!(log.burst(), ["video pipe: broken"]);
    // The other pipe breaks too: one symptom is enough.
    log.record("audio pipe: broken", Kind::Pipe, after(start, 1));
    assert_eq!(log.burst(), ["video pipe: broken"]);
    // ffmpeg's own line takes the symptom's place, and no symptom joins it.
    log.record("ffmpeg: the cause", Kind::Other, after(start, 2));
    log.record("audio pipe: broken", Kind::Pipe, after(start, 3));
    assert_eq!(log.newest().as_deref(), Some("ffmpeg: the cause"));
    assert_eq!(log.burst(), ["ffmpeg: the cause"]);
    // The burst then begins with that line.
    log.record("what came of it", Kind::Other, after(start, 2) + BURST);
    assert_eq!(log.burst(), ["ffmpeg: the cause", "what came of it"]);
}

#[test]
fn a_cause_in_the_operators_words_stands_alone() {
    let start = Instant::now();
    let mut log = logged(&["mp4: Error writing", "Error muxing a packet"], start, 1);
    log.record("the drive is full", Kind::Cause, after(start, 2));
    assert_eq!(log.burst(), ["the drive is full"]);
    assert_eq!(log.newest().as_deref(), Some("the drive is full"));
    // Recorded again for every error line after it, it stays one line.
    log.record("the drive is full", Kind::Cause, after(start, 3));
    log.record("the drive is full", Kind::Cause, after(start, 4));
    assert_eq!(log.burst(), ["the drive is full"]);
}

#[test]
fn a_cause_once_recorded_is_remembered_whatever_follows() {
    let start = Instant::now();
    let mut log = ErrorLog::default();
    assert!(!log.has_cause());
    // Lines of ffmpeg's and of the stream are no cause, nor is a pipe's
    // failure.
    log.record("mp4: Error writing", Kind::Other, start);
    log.record("tcp: Connection refused", Kind::Stream, start);
    assert!(!log.has_cause());
    let mut piped = ErrorLog::default();
    piped.record("the video pipe failed", Kind::Pipe, start);
    assert!(!piped.has_cause());

    log.record("the drive is full", Kind::Cause, after(start, 1));
    assert!(log.has_cause());
    // A line that begins a new burst long after it takes its place in
    // what is read, and undoes nothing of what was said.
    let later = after(start, 1) + BURST + BURST;
    log.record("an ac-output thread panicked", Kind::Other, later);
    assert_eq!(log.burst(), ["an ac-output thread panicked"]);
    assert!(log.has_cause());
    log.clear_stream();
    log.close(later);
    assert!(log.has_cause());
}

#[test]
fn a_reconnection_forgets_the_streams_burst_and_no_other_line() {
    let start = Instant::now();
    let mut log = ErrorLog::default();
    log.clear_stream();
    assert!(log.newest().is_none() && log.burst().is_empty());

    // The stream alone: recovered, nothing is left.
    log.record("tcp: Connection refused", Kind::Stream, start);
    log.record("fifo: Error opening", Kind::Stream, after(start, 1));
    assert_eq!(
        log.burst(),
        ["tcp: Connection refused", "fifo: Error opening"]
    );
    log.clear_stream();
    assert!(log.newest().is_none() && log.burst().is_empty());

    // An older error of something else shows again, as the newest line
    // and with its burst.
    let later = start + Duration::from_secs(60);
    log.record("aac: something else", Kind::Other, later);
    let outage = later + Duration::from_secs(60);
    log.record("tcp: Connection refused", Kind::Stream, outage);
    assert_eq!(log.burst(), ["tcp: Connection refused"]);
    log.clear_stream();
    assert_eq!(log.newest().as_deref(), Some("aac: something else"));
    assert_eq!(log.burst(), ["aac: something else"]);

    // Lines of both kinds at once: the stream's are the burst while
    // the newest line is the stream's, and the others once it is not.
    let mixed = outage + Duration::from_secs(60);
    log.record("tcp: Connection refused", Kind::Stream, mixed);
    log.record("ffmpeg: a newer cause", Kind::Other, after(mixed, 1));
    assert_eq!(log.burst(), ["ffmpeg: a newer cause"]);
    log.record("fifo: Error opening", Kind::Stream, after(mixed, 2));
    assert_eq!(
        log.burst(),
        ["tcp: Connection refused", "fifo: Error opening"]
    );
    log.clear_stream();
    assert_eq!(log.newest().as_deref(), Some("ffmpeg: a newer cause"));
    assert_eq!(log.burst(), ["ffmpeg: a newer cause"]);
    // The stream's next outage begins a burst of its own.
    log.record("tcp: Connection timed out", Kind::Stream, after(mixed, 3));
    assert_eq!(log.burst(), ["tcp: Connection timed out"]);
}

#[test]
fn the_streams_lines_do_not_stand_in_front_of_the_cause_of_an_end() {
    let start = Instant::now();
    let mut log = ErrorLog::default();
    // The ingest refuses the stream, and an attempt has just failed.
    for (line, i) in [
        "tcp: Connection refused",
        "rtmp: Cannot open",
        "fifo: Error",
    ]
    .iter()
    .zip(0..)
    {
        log.record(line, Kind::Stream, after(start, i));
    }
    // A second later the encoder gives up, and ffmpeg with it.
    let end = start + Duration::from_secs(1);
    let ended_on = [
        "h264: the cause",
        "Task finished with error",
        "Conversion failed!",
    ];
    for (line, i) in ended_on.iter().zip(0..) {
        log.record(line, Kind::Other, after(end, i));
    }
    assert_eq!(log.burst(), ended_on);
    // The stream cannot be closed either, and says so last of all.
    log.record("flv: Failed to update header", Kind::Stream, after(end, 9));
    assert_eq!(
        log.newest().as_deref(),
        Some("flv: Failed to update header")
    );
    log.end(after(end, 10));
    assert_eq!(log.burst(), ended_on);
}

#[test]
fn the_streams_lines_are_what_ffmpeg_ended_on_when_there_are_no_others() {
    let start = Instant::now();
    let outage = ["tcp: Connection refused", "rtmp: Cannot open"];
    // Nothing else was ever written.
    let mut log = ErrorLog::default();
    for line in outage {
        log.record(line, Kind::Stream, start);
    }
    log.end(after(start, 500));
    assert_eq!(log.burst(), outage);
    // What else was written is from earlier in the show.
    let mut log = logged(&["aac: a hiccup"], start, 0);
    let later = start + EXIT_LAG + Duration::from_secs(1);
    for line in outage {
        log.record(line, Kind::Stream, later);
    }
    log.end(after(later, 500));
    assert_eq!(log.burst(), outage);
    // Or it is a pipe that broke before the stream said anything.
    let mut log = ErrorLog::default();
    log.record("video pipe: broken", Kind::Pipe, start);
    for line in outage {
        log.record(line, Kind::Stream, after(start, 1));
    }
    log.end(after(start, 500));
    assert_eq!(log.burst(), outage);
    // The stream's lines age like any others.
    let mut log = ErrorLog::default();
    for line in outage {
        log.record(line, Kind::Stream, start);
    }
    log.end(start + EXIT_LAG + Duration::from_nanos(1));
    assert!(log.burst().is_empty());
    // And a stream that recovered has none.
    let mut log = ErrorLog::default();
    for line in outage {
        log.record(line, Kind::Stream, start);
    }
    log.clear_stream();
    log.end(after(start, 500));
    assert!(log.burst().is_empty());
}

#[test]
fn a_line_written_once_the_outputs_are_closed_joins_the_cause() {
    let start = Instant::now();
    // ffmpeg says why it gives up, then waits for a stream whose ingest
    // does not answer, and says the rest when that is closed.
    let mut log = logged(&["h264: the cause"], start, 0);
    let closed = start
        + Duration::from_secs(u64::from(
            RTMP_IO_TIMEOUT_SECONDS + RTMP_RECOVERY_WAIT_SECONDS,
        ));
    log.record("Conversion failed!", Kind::Other, closed);
    log.end(after(closed, 1));
    assert_eq!(log.burst(), ["h264: the cause", "Conversion failed!"]);
}

#[test]
fn the_line_after_a_burst_that_a_reconnection_emptied_begins_a_new_one() {
    let start = Instant::now();
    let mut log = ErrorLog::default();
    log.record("tcp: Connection refused", Kind::Stream, start);
    log.clear_stream();
    // Its time counts from this line, not from the outage's.
    log.record("the cause", Kind::Other, after(start, 1));
    log.record("what came of it", Kind::Other, after(start, 1) + BURST);
    assert_eq!(log.burst(), ["the cause", "what came of it"]);
}

#[test]
fn a_line_is_cut_to_its_longest_by_characters() {
    let mut log = ErrorLog::default();
    log.record(
        &"é".repeat(10 * MAX_ERROR_CHARS),
        Kind::Other,
        Instant::now(),
    );
    assert_eq!(log.newest().unwrap().chars().count(), MAX_ERROR_CHARS);
    assert_eq!(log.burst()[0].chars().count(), MAX_ERROR_CHARS);
    // Two lines alike in what is kept of them are one.
    let long = format!("{}tail", "x".repeat(MAX_ERROR_CHARS));
    log.record(&long, Kind::Other, Instant::now() + 2 * BURST);
    log.record(
        &"x".repeat(MAX_ERROR_CHARS),
        Kind::Other,
        Instant::now() + 2 * BURST,
    );
    assert_eq!(log.burst().len(), 1);
}

#[test]
fn an_ffmpeg_that_ends_without_a_word_is_not_told_with_an_old_burst() {
    let start = Instant::now();
    // An hour into the show something goes wrong, and ffmpeg goes on.
    let mut log = logged(&REFUSAL, start, 1);
    let newest = after(start, 2);
    // While ffmpeg runs the burst is given, whatever its age.
    assert_eq!(log.burst(), REFUSAL);
    // It is killed: gone at the limit, the lines are still its last.
    let mut at_the_limit = logged(&REFUSAL, start, 1);
    at_the_limit.end(newest + EXIT_LAG);
    assert_eq!(at_the_limit.burst(), REFUSAL);
    // Gone any later than that, they are no reason for the end.
    log.end(newest + EXIT_LAG + Duration::from_nanos(1));
    assert!(log.burst().is_empty());
    // The newest line stays what it was.
    assert_eq!(log.newest().as_deref(), Some(REFUSAL[2]));
    // A pipe then breaks: no error line of ffmpeg's is hidden by it, and
    // none is told as the reason.
    log.record("video pipe: broken", Kind::Pipe, newest + 2 * EXIT_LAG);
    assert!(log.burst().is_empty());
    assert_eq!(log.newest().as_deref(), Some(REFUSAL[2]));
}

#[test]
fn a_line_read_after_the_exit_was_seen_is_what_ffmpeg_ended_on() {
    let start = Instant::now();
    let mut log = logged(&["aac: a hiccup"], start, 0);
    // The exit is seen before the last lines are read.
    let exit = start + Duration::from_secs(600);
    log.end(exit);
    assert!(log.burst().is_empty());
    for (line, i) in REFUSAL.iter().zip(1..) {
        log.record(line, Kind::Other, after(exit, i));
    }
    assert_eq!(log.burst(), REFUSAL);
    // A time for the exit that is earlier than the lines changes nothing.
    log.end(start);
    assert_eq!(log.burst(), REFUSAL);
}

#[test]
fn of_several_times_for_the_exit_the_earliest_counts() {
    let start = Instant::now();
    let soon = start + Duration::from_secs(10);
    let late = start + EXIT_LAG + Duration::from_secs(10);
    // Whichever is given first.
    let mut log = logged(&REFUSAL, start, 0);
    log.end(late);
    assert!(log.burst().is_empty());
    log.end(soon);
    assert_eq!(log.burst(), REFUSAL);
    let mut log = logged(&REFUSAL, start, 0);
    log.end(soon);
    log.end(late);
    assert_eq!(log.burst(), REFUSAL);
}

#[test]
fn a_repeated_line_keeps_the_burst_what_ffmpeg_ended_on() {
    let start = Instant::now();
    // A line said again within its burst is no new line, but it is
    // news of ffmpeg: the burst is as young as that.
    let mut log = logged(&["a", "a"], start, 1500);
    log.end(start + EXIT_LAG + Duration::from_millis(1500));
    assert_eq!(log.burst(), ["a"]);
    let mut log = logged(&["a", "a"], start, 1500);
    log.end(start + EXIT_LAG + Duration::from_millis(1501));
    assert!(log.burst().is_empty());
}

#[test]
fn a_pipes_failure_is_no_part_of_what_an_ffmpeg_that_is_gone_ended_on() {
    let start = Instant::now();
    // While ffmpeg runs it is an error like another.
    let mut log = ErrorLog::default();
    log.record("video pipe: broken", Kind::Pipe, start);
    assert_eq!(log.burst(), ["video pipe: broken"]);
    // ffmpeg is gone: the pipe says no more than that, and the exit says
    // it better. The newest line stays.
    log.end(after(start, 3));
    assert!(log.burst().is_empty());
    assert_eq!(log.newest().as_deref(), Some("video pipe: broken"));
    // Whichever is seen first, the exit or the pipe.
    let mut log = ErrorLog::default();
    log.end(start);
    assert!(log.burst().is_empty());
    log.record("video pipe: broken", Kind::Pipe, after(start, 3));
    assert!(log.burst().is_empty());
    assert_eq!(log.newest().as_deref(), Some("video pipe: broken"));
    // What ffmpeg itself wrote, read after both, is what it ended on.
    log.record("ffmpeg: the cause", Kind::Other, after(start, 5));
    assert_eq!(log.burst(), ["ffmpeg: the cause"]);
    // A reconnection before the exit leaves nothing to tell.
    let mut log = ErrorLog::default();
    log.record("tcp: Connection refused", Kind::Stream, start);
    log.clear_stream();
    log.end(start + 2 * EXIT_LAG);
    assert!(log.burst().is_empty() && log.newest().is_none());
}

#[test]
fn a_cause_in_the_operators_words_does_not_age() {
    let start = Instant::now();
    // The drive stops taking the recording, and ffmpeg takes minutes to
    // give the file up and end.
    let mut log = ErrorLog::default();
    log.record("the drive is full", Kind::Cause, start);
    log.end(start + 10 * EXIT_LAG);
    assert_eq!(log.burst(), ["the drive is full"]);
    // A line of ffmpeg's of that age is no reason for the end.
    let mut log = logged(&["mp4: Error writing"], start, 0);
    log.end(start + 10 * EXIT_LAG);
    assert!(log.burst().is_empty());
    // Neither are the stream's lines beside the cause, whatever their age.
    let mut log = ErrorLog::default();
    log.record("the drive is full", Kind::Cause, start);
    log.record(
        "tcp: Connection refused",
        Kind::Stream,
        start + 9 * EXIT_LAG,
    );
    log.end(start + 10 * EXIT_LAG);
    assert_eq!(log.burst(), ["the drive is full"]);
}

#[test]
fn the_log_is_whole_once_the_error_output_was_read_to_its_end() {
    let start = Instant::now();
    let mut log = logged(&["aac: a hiccup"], start, 0);
    assert!(!log.is_whole() && !log.has_ended());
    // The exit is seen first: what ffmpeg ended on may still be on its way.
    let exit = start + 2 * EXIT_LAG;
    log.end(exit);
    assert!(!log.is_whole() && log.has_ended());
    assert!(log.burst().is_empty());
    for (line, i) in REFUSAL.iter().zip(1..) {
        log.record(line, Kind::Other, after(exit, i));
    }
    assert!(!log.is_whole());
    // The end of the error output: now it is all there.
    log.close(after(exit, 5));
    assert!(log.is_whole());
    assert_eq!(log.burst(), REFUSAL);
    // The end of the error output is also the news of the exit, for a
    // reader that gets there before anyone saw ffmpeg gone.
    let mut log = logged(&REFUSAL, start, 1);
    log.close(start + EXIT_LAG + Duration::from_secs(1));
    assert!(log.is_whole() && log.has_ended());
    assert!(log.burst().is_empty());
    // And it is one more time for the exit, of which the earliest counts.
    let mut log = logged(&REFUSAL, start, 1);
    log.end(after(start, 10));
    log.close(start + 2 * EXIT_LAG);
    assert_eq!(log.burst(), REFUSAL);
}
