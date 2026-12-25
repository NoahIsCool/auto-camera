//! A saved show, TOML or JSON (the first byte picks): parsing never
//! panics; a show that parses can be laid over a studio and the result
//! checked; and what saving leaves out of the show, because the studio
//! says the same, the studio gives back (the same config either way).
#![no_main]

use std::sync::LazyLock;

use ac_engine::{Show, StudioConfig};
use libfuzzer_sys::fuzz_target;

/// The demo studio, the base every show is laid over here.
static STUDIO: LazyLock<StudioConfig> = LazyLock::new(|| {
    StudioConfig::parse(include_str!("../../config/demo.toml"), false).expect("the demo studio")
});

fuzz_target!(|data: &[u8]| {
    let Some((&pick, rest)) = data.split_first() else {
        return;
    };
    let Ok(text) = std::str::from_utf8(rest) else {
        return;
    };
    let Ok((show, _warnings)) = Show::parse_with_warnings(text, pick & 1 == 1) else {
        return;
    };
    let mut laid = STUDIO.clone();
    show.apply_to(&mut laid);
    let _ = laid.problems();

    let mut saved = show.clone();
    saved.leave_out_repeats(&STUDIO);
    let mut again = STUDIO.clone();
    saved.apply_to(&mut again);
    assert_eq!(again, laid, "{saved:?}");
});
