//! ffprobe's JSON (video and audio) and the camera report: parsing any
//! text never panics.
#![no_main]

use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    let Ok(text) = std::str::from_utf8(data) else {
        return;
    };
    let _ = ac_sources::probe::parse_probe(text);
    let _ = ac_sources::probe::parse_audio_probe(text);
    let _ = ac_sources::capture::devices::parse_camera_report(text);
});
