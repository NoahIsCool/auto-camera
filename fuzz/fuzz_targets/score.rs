//! `eval-score` on any two texts, a trace and a detection log (the input
//! is cut at its first NUL): scoring never panics, and a report that comes
//! of it reads back from its own JSON as itself and, compared with itself,
//! passes. A nightly check acts on that comparison alone.
#![no_main]

use ac_eval::consistency::{Report, Tolerances};
use eval_runner::score::{Named, PASSES, against, exit_status, score};
use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    let Ok(text) = std::str::from_utf8(data) else {
        return;
    };
    let (trace, passes) = text.split_once('\0').unwrap_or((text, ""));
    let named = |name, text| Named { name, text };
    let Ok(report) = score(named("trace", trace), named("passes", passes)) else {
        return;
    };
    let json = report.to_json();
    assert_eq!(Report::from_json(&json).as_ref(), Ok(&report), "{json}");
    let same = against(named("baseline", &json), &report, &Tolerances::default())
        .expect("a report compares with itself");
    assert_eq!(exit_status(Some(&same)), PASSES, "{json}");
});
