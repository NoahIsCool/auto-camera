//! Detection logs (`--record-detections`, read back by the replay
//! detector) and tick traces (`--trace`, read by the scorers): parsing any
//! text never panics.
#![no_main]

use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    let Ok(text) = std::str::from_utf8(data) else {
        return;
    };
    let _ = ac_vision::parse_pass_log(text);
    let _ = ac_eval::parse_trace(text);
});
