//! A finish goes to the recording's drive once.
//!
//! How the recording ended is read from its file, and an empty file's
//! name is given back, in one call that is waited for only so long
//! (`settle_within` of the `recording_end` module). The drop that ends
//! every finish used to give the name back as well. After a finish it
//! must not: that would be a second call to a drive which may be the
//! very reason ffmpeg had to be killed, and nothing bounds it.
//!
//! The finish consumes the encoder, drop included, so nothing can be put
//! between its two steps from outside. The test therefore takes them
//! apart: it settles the recording by the finish's own method, puts an
//! empty file back at the name, and drops the encoder. The stand-in for
//! ffmpeg is a `/bin/sh` script, so this is Unix only.

use super::exit::stand_in;
use super::*;
use crate::RecordingEnd;

#[test]
fn a_drop_after_the_recording_was_settled_does_not_go_back_to_its_drive() {
    let (dir, config) = stand_in("settled", "exec sleep 30");
    let path = config.record_path.clone().unwrap();
    let mut enc = ProgramEncoder::start(config).unwrap();
    // The empty file that took the name: read as empty, and removed.
    assert_eq!(std::fs::metadata(&path).unwrap().len(), 0);
    assert_eq!(enc.settle_recording(), Some(RecordingEnd::Empty));
    assert!(!path.exists(), "the empty file stayed");
    // Whatever stands at the name from now on is not looked at again.
    std::fs::write(&path, b"").unwrap();
    drop(enc);
    assert!(path.exists(), "the drop went back to the drive");
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn a_drop_without_a_finish_gives_the_name_of_an_empty_recording_back() {
    let (dir, config) = stand_in("unsettled", "exec sleep 30");
    let path = config.record_path.clone().unwrap();
    let enc = ProgramEncoder::start(config).unwrap();
    assert_eq!(std::fs::metadata(&path).unwrap().len(), 0);
    drop(enc);
    assert!(!path.exists(), "an empty file is left");
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn an_encode_that_does_not_record_settles_nothing() {
    let (dir, config) = stand_in("settled-stream-only", "exec sleep 30");
    let config = OutputConfig {
        record_path: None,
        rtmp_url: Some("rtmp://127.0.0.1:9/app/key".into()),
        ..config
    };
    let mut enc = ProgramEncoder::start(config).unwrap();
    assert_eq!(enc.settle_recording(), None);
    drop(enc);
    std::fs::remove_dir_all(dir).unwrap();
}
