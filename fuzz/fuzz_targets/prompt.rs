//! An operator's prompt, read with the built-in lexicon: never panics,
//! whatever was typed.
#![no_main]

use std::sync::LazyLock;

use ac_core::Lexicon;
use libfuzzer_sys::fuzz_target;

/// The built-in lexicon, built once: no input changes it.
static LEXICON: LazyLock<Lexicon> = LazyLock::new(Lexicon::builtin);

fuzz_target!(|data: &[u8]| {
    let Ok(text) = std::str::from_utf8(data) else {
        return;
    };
    let _ = ac_core::parse_prompt(text, &LEXICON);
    let _ = ac_core::literal_prompt(text, &LEXICON);
});
