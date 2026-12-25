//! The detector sidecar's wire protocol, as read from its stdout: reading
//! any byte stream message by message never panics or allocates beyond the
//! protocol's limits, and every header that decodes encodes back to bytes
//! that decode to the same message.
#![no_main]

use ac_sidecar::protocol::{decode_header, encode_header, read_message};
use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    if let Ok(message) = decode_header(data) {
        let bytes = encode_header(&message).expect("a decoded message encodes");
        assert_eq!(decode_header(&bytes).expect("and decodes again"), message);
    }
    let mut stream = std::io::Cursor::new(data);
    for _ in 0..64 {
        match read_message(&mut stream) {
            Ok(Some(_)) => {}
            Ok(None) | Err(_) => break,
        }
    }
});
