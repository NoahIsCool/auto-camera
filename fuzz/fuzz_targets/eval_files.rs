//! The evaluation's files: label files (JSON), thresholds (TOML), both
//! kinds of report (JSON) and MOT ground truth (text, read for the clip of
//! a label file in front of the first NUL). Parsing any text never panics.
#![no_main]

use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    let Ok(text) = std::str::from_utf8(data) else {
        return;
    };
    let _ = ac_eval::LabelFile::from_json(text);
    let _ = ac_eval::Thresholds::from_toml(text);
    let _ = ac_eval::Report::from_json(text);
    let _ = ac_eval::consistency::Report::from_json(text);
    if let Some((labels, mot)) = text.split_once('\0')
        && let Ok(file) = ac_eval::LabelFile::from_json(labels)
    {
        let _ = ac_eval::import_mot(mot, file.clip);
    }
});
