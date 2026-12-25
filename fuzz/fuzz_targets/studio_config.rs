//! A studio file, TOML or JSON (the first byte picks): parsing, and for a
//! file that parses, validating it and listing its problems, never panic.
#![no_main]

use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    let Some((&pick, rest)) = data.split_first() else {
        return;
    };
    let Ok(text) = std::str::from_utf8(rest) else {
        return;
    };
    if let Ok((config, _warnings)) =
        ac_engine::StudioConfig::parse_with_warnings(text, pick & 1 == 1)
    {
        let _ = config.validate();
        let _ = config.problems();
    }
});
