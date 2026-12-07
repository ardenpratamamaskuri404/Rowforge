#![no_main]
#![forbid(unsafe_code)]

use libfuzzer_sys::fuzz_target;
use rf_core::{parse_command, CommandLang};

fuzz_target!(|data: &[u8]| {
    if let Ok(input) = std::str::from_utf8(data) {
        let _ = parse_command(input, CommandLang::En);
        let _ = parse_command(input, CommandLang::Id);
    }
});
