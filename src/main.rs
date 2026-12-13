//! Allocist offline JSON replay (issue #8).
//!
//! A thin adapter over the library: read one bounded snapshot from
//! standard input, emit exactly one canonical JSON document on
//! standard output, and exit. No routing logic lives here; raw bytes
//! go straight to [`allocist::validate_input`] so duplicate keys and
//! integer-token errors are never hidden by a pre-parse, and valid
//! snapshots go straight to [`allocist::route`].
//!
//! Exit codes:
//! - `0`: a decision (Selected, Deferred or Rejected) was emitted.
//! - `2`: the input was invalid; the emitted document is the
//!   invalid-input result (also used for unexpected CLI arguments).
//! - `1`: an I/O failure prevented reading stdin or writing stdout.
//!
//! Standard output carries the single JSON document and nothing
//! else. Nothing is logged, and invalid input values are never
//! echoed (error paths are safe pointers only).

use allocist::error::MAX_INPUT_BYTES;
use std::io::{self, Read, Write};
use std::process::ExitCode;

fn main() -> ExitCode {
    // The documented invocation takes no arguments.
    if std::env::args_os().len() > 1 {
        // Reuse the validator's own syntax-error document.
        let errors = allocist::validate_input(&[0xff]).expect_err("invalid utf8");
        return emit(errors.to_json().as_bytes(), 2);
    }

    // Read at most MAX_INPUT_BYTES + 1 bytes: as soon as the limit is
    // exceeded the validator reports SIZE and we stop reading.
    let mut bytes = Vec::new();
    let stdin = io::stdin();
    let mut limited = stdin.lock().take((MAX_INPUT_BYTES + 1) as u64);
    if limited.read_to_end(&mut bytes).is_err() {
        return ExitCode::from(1);
    }

    match allocist::validate_input(&bytes) {
        Ok(validated) => {
            let decision = allocist::route(&validated);
            emit(decision.to_canonical_json().as_bytes(), 0)
        }
        Err(errors) => emit(errors.to_json().as_bytes(), 2),
    }
}

fn emit(payload: &[u8], code: u8) -> ExitCode {
    let stdout = io::stdout();
    let mut lock = stdout.lock();
    if lock.write_all(payload).is_err() || lock.flush().is_err() {
        return ExitCode::from(1);
    }
    ExitCode::from(code)
}
