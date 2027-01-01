//! The questions asked of ffmpeg, without ffmpeg: one that is missing,
//! help listings as ffmpeg 6 and 7 print them, and (on unix) stand-ins
//! that take a queue length before an input as ffmpeg does up to 9.0,
//! refuse it as 9.1 does, or hang. The real ffmpeg's answers are held
//! against what it then does in `tests/versions.rs`.

use std::thread;
use std::time::Instant;

use super::*;

/// An ffmpeg that cannot exist.
fn missing() -> &'static Path {
    Path::new("/nonexistent/ffmpeg-for-ac-output-tests")
}

#[test]
fn a_missing_ffmpeg_can_do_nothing() {
    assert!(!encoder_works(missing(), EncoderChoice::Libx264));
    assert!(!encoder_works(missing(), EncoderChoice::VideoToolbox));
    assert!(!mux_stats_supported(missing()));
    assert!(!input_queues_supported(missing()));
}

#[test]
fn help_listings_are_searched_for_whole_options() {
    let help = "Advanced per-stream options:\n\
                -stats_enc_post     write encoding stats after encoding\n\
                -stats_mux_pre      write packets stats before muxing\n\
                -stats_mux_pre_fmt  format of the stats written with -stats_mux_pre\n";
    assert!(lists_option(help, "-stats_mux_pre"));
    assert!(lists_option(help, "-stats_mux_pre_fmt"));
    // Named only in another option's description, or only as a prefix.
    assert!(!lists_option(
        "-other  see -stats_mux_pre\n",
        "-stats_mux_pre"
    ));
    assert!(!lists_option("-stats_mux_pre_fmt  x\n", "-stats_mux_pre"));
    assert!(!lists_option("", "-stats_mux_pre"));
}

#[test]
fn help_listings_with_stream_specifiers_name_the_option() {
    // ffmpeg 7.0 and newer print what an option can be specified for.
    let help = "Advanced per-stream options:\n\
                -c[:<stream_spec>] <codec>  select encoder/decoder\n\
                -stats_mux_pre[:<stream_spec>]  write packets stats before muxing\n\
                -stats_mux_pre_fmt[:<stream_spec>]  format of the stats written with -stats_mux_pre\n\
                -metadata[:<spec>] <key=value>  add metadata\n";
    assert!(lists_option(help, "-stats_mux_pre"));
    assert!(lists_option(help, "-stats_mux_pre_fmt"));
    assert!(lists_option(help, "-c"));
    assert!(lists_option(help, "-metadata"));
    assert!(!lists_option(
        "-stats_mux_pre_fmt[:<stream_spec>]  x\n",
        "-stats_mux_pre"
    ));
    assert!(!lists_option(
        "-other[:<stream_spec>]  see -stats_mux_pre\n",
        "-stats_mux_pre"
    ));
}

/// Stand-ins for ffmpeg, which are `/bin/sh` scripts.
#[cfg(unix)]
mod stand_in {
    use std::os::unix::fs::PermissionsExt;
    use std::path::PathBuf;

    use ac_proc::Guarded;

    use super::*;

    /// A fresh folder for the stand-ins of the test `name`.
    fn folder(name: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("ac-output-abilities-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    /// Writes a stand-in that runs `body` to `dir/name` and returns its
    /// path once it can be run.
    ///
    /// A file this test has just written can still be open for writing in
    /// a process that another test's thread forked while it was being
    /// written, and running it meanwhile fails with "Text file busy". The
    /// questions would read that as a no, so the stand-in is run once
    /// first, with an argument of its own that it answers at once; nobody
    /// can open the file for writing again, so from then on it runs.
    fn stand_in(dir: &Path, name: &str, body: &str) -> PathBuf {
        let script = dir.join(name);
        let text = format!("#!/bin/sh\n[ \"$1\" = --ready ] && exit 0\n{body}\n");
        std::fs::write(&script, text).unwrap();
        std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            match Command::new(&script).arg("--ready").answer() {
                Ok(out) if out.status.success() => return script,
                Err(e) if e.kind() == std::io::ErrorKind::ExecutableFileBusy => {}
                other => panic!("the stand-in does not run: {other:?}"),
            }
            assert!(Instant::now() < deadline, "the stand-in stays busy");
            thread::sleep(Duration::from_millis(5));
        }
    }

    /// What ffmpeg 9.1 does with a queue length before an input: its own
    /// words and its exit code. Everything else succeeds.
    const REFUSES: &str = r#"case " $* " in *" -thread_queue_size "*)
  echo 'Option thread_queue_size (set the maximum number of queued packets per stream on the muxer) cannot be applied to input url color=c=gray:s=16x16:r=1 -- you are trying to apply an input option to an output file or vice versa. Move this option before the file it belongs to.' >&2
  echo 'Error parsing options for input file color=c=gray:s=16x16:r=1.' >&2
  echo 'Error opening input files: Invalid argument' >&2
  exit 234;;
esac
exit 0"#;

    #[test]
    fn a_run_that_succeeds_is_a_yes_and_one_that_is_refused_a_no() {
        let dir = folder("answers");
        // As ffmpeg up to 9.0, which takes the option before an input.
        let takes = stand_in(&dir, "takes", "exit 0");
        assert!(input_queues_supported(&takes));
        assert!(encoder_works(&takes, EncoderChoice::Libx264));
        // As ffmpeg 9.1: the one question is a no, the other is not
        // touched by it.
        let refuses = stand_in(&dir, "refuses", REFUSES);
        assert!(!input_queues_supported(&refuses));
        assert!(encoder_works(&refuses, EncoderChoice::Libx264));
        // An ffmpeg that fails at everything takes nothing.
        let fails = stand_in(&dir, "fails", "exit 1");
        assert!(!input_queues_supported(&fails));
        assert!(!encoder_works(&fails, EncoderChoice::Libx264));
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn the_queue_length_is_asked_for_where_the_encode_puts_it() {
        let dir = folder("words");
        // The stand-in writes its arguments down, one a line.
        let listens = stand_in(&dir, "listens", "printf '%s\\n' \"$@\" > \"$0.args\"");
        assert!(input_queues_supported(&listens));
        let said = std::fs::read_to_string(dir.join("listens.args")).unwrap();
        let words: Vec<&str> = said.lines().collect();
        let at = |word: &str| words.iter().position(|w| *w == word).unwrap();
        // Before the input, as in the encode's command line, with a value.
        assert!(at("-thread_queue_size") < at("-i"), "{words:?}");
        assert_eq!(words[at("-thread_queue_size") + 1], "4");
        // A picture made inside ffmpeg, one frame of it, written nowhere,
        // and nothing read from this process's input.
        assert_eq!(words[at("-i") - 1], "lavfi", "{words:?}");
        assert_eq!(words[at("-frames:v") + 1], "1");
        assert_eq!(words[words.len() - 3..], ["-f", "null", "-"]);
        assert!(words.contains(&"-nostdin"));
        std::fs::remove_dir_all(dir).unwrap();
    }

    /// The seconds of the `sleep` that stand-in `n` of this run of the
    /// tests starts: thirty, and after the point this process's id and
    /// `n`, so that no other test and no other run of these tests on the
    /// machine starts the same.
    fn nap(n: &str) -> String {
        format!("30.{:07}{n}", std::process::id())
    }

    /// True while stand-in `n`'s `sleep` runs ([`nap`]): a line of the
    /// system's list of processes that is that `sleep` and nothing else,
    /// so a shell or a search that merely mentions the number is not
    /// taken for it.
    fn sleeps(n: &str) -> bool {
        let seconds = nap(n);
        let listed = Command::new("ps")
            .args(["-ax", "-o", "args="])
            .answer()
            .expect("ps runs");
        let stand_in = format!("sleep {seconds}");
        listed.stdout_text().lines().any(|l| l.trim() == stand_in)
    }

    #[test]
    fn a_listing_is_read_though_its_output_stays_open_after_ffmpeg_has_gone() {
        let dir = folder("held");
        // The stand-in answers and exits, and leaves a process behind
        // that keeps its output open for half a minute: what a program
        // does that inherited ffmpeg's pipe when it was started in the
        // same instant, and what `Command::output` waits out in full.
        let lingers = stand_in(
            &dir,
            "lingers",
            &format!(
                "sleep {} &\necho ' V....D libx264              libx264 H.264'",
                nap("1")
            ),
        );
        let asked = Instant::now();
        let listing = listing_within(&lingers, &["-encoders"], Duration::from_secs(20)).unwrap();
        assert!(listing.contains("libx264"), "{listing:?}");
        let took = asked.elapsed();
        assert!(took < Duration::from_secs(15), "waited {took:?}");
        // What the stand-in left behind was its own, and is ended.
        let deadline = Instant::now() + Duration::from_secs(5);
        while sleeps("1") {
            assert!(Instant::now() < deadline, "the stand-in's child runs on");
            thread::sleep(Duration::from_millis(20));
        }
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_listing_that_never_comes_is_given_up_at_its_limit() {
        let dir = folder("silent");
        let silent = stand_in(&dir, "silent", &format!("exec sleep {}", nap("2")));
        let limit = Duration::from_millis(300);
        let asked = Instant::now();
        let e = listing_within(&silent, &["-encoders"], limit).unwrap_err();
        assert!(
            matches!(e, RunError::Unfinished { limit: l } if l == limit),
            "{e:?}"
        );
        let took = asked.elapsed();
        assert!(took >= limit && took < Duration::from_secs(15), "{took:?}");
        assert!(!sleeps("2"), "the stand-in was stopped");
        std::fs::remove_dir_all(dir).unwrap();
    }

    /// True while a process with this id exists.
    fn exists(pid: &str) -> bool {
        Command::new("kill")
            .args(["-0", pid])
            .stderr(Stdio::null())
            .finish()
            .is_ok_and(|s| s.success())
    }

    #[test]
    fn a_run_that_hangs_is_a_no_and_does_not_outlive_the_question() {
        let dir = folder("hangs");
        // The stand-in leaves its process id and then never ends.
        let hangs = stand_in(&dir, "hangs", "echo $$ > \"$0.pid\"\nexec sleep 300");
        let note = dir.join("hangs.pid");
        // On a machine too busy to start the stand-in within the limit
        // there is nothing to look for: ask again with more time.
        for seconds in [1, 5, 25] {
            let limit = Duration::from_secs(seconds);
            let asked = Instant::now();
            assert!(!succeeds_within(Command::new(&hangs), limit));
            let took = asked.elapsed();
            assert!(took >= limit, "gave up after {took:?}");
            assert!(took < limit + Duration::from_secs(10), "{took:?}");
            if let Ok(pid) = std::fs::read_to_string(&note) {
                assert!(!exists(pid.trim()), "the run is still there");
                std::fs::remove_dir_all(dir).unwrap();
                return;
            }
        }
        panic!("the stand-in never started");
    }
}
