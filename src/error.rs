//! Validation error types for the frozen 0.1 invalid-input result.
//!
//! Errors carry only a safe JSON Pointer path and a code.  Invalid values
//! and unknown key names are never echoed, which keeps secrets and other
//! sensitive input out of error output by construction.

use std::fmt;

/// Hard magnitude limit for every amount in schema 0.1 (`2^53 - 1`).
pub const MAX_AMOUNT: u64 = 9_007_199_254_740_991;
/// Maximum accepted input size in bytes, including whitespace.
pub const MAX_INPUT_BYTES: usize = 1_048_576;
/// Maximum number of validation errors reported (first failing stage only).
pub const MAX_ERRORS: usize = 64;
/// Maximum entries in any catalog map, manifest or ID set.
pub const MAX_ENTRIES: usize = 256;
/// Maximum advertised selectors in one discovery fact.
pub const MAX_ADVERTISED: usize = 64;
/// Maximum selector length in UTF-8 bytes.
pub const MAX_SELECTOR_BYTES: usize = 256;

/// Error codes from `contracts/v0.1/invalid.schema.json`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ErrorCode {
    Size,
    Syntax,
    Duplicate,
    Version,
    Shape,
    Reference,
    Manifest,
    Context,
    Time,
    Unit,
    Overflow,
    Capability,
    Selector,
}

impl ErrorCode {
    pub fn as_str(&self) -> &'static str {
        match self {
            ErrorCode::Size => "SIZE",
            ErrorCode::Syntax => "SYNTAX",
            ErrorCode::Duplicate => "DUPLICATE",
            ErrorCode::Version => "VERSION",
            ErrorCode::Shape => "SHAPE",
            ErrorCode::Reference => "REFERENCE",
            ErrorCode::Manifest => "MANIFEST",
            ErrorCode::Context => "CONTEXT",
            ErrorCode::Time => "TIME",
            ErrorCode::Unit => "UNIT",
            ErrorCode::Overflow => "OVERFLOW",
            ErrorCode::Capability => "CAPABILITY",
            ErrorCode::Selector => "SELECTOR",
        }
    }
}

impl fmt::Display for ErrorCode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// One deterministic validation error: a safe JSON Pointer path plus a code.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ValidationError {
    path: String,
    code: ErrorCode,
}

impl ValidationError {
    pub(crate) fn new(path: impl Into<String>, code: ErrorCode) -> Self {
        Self {
            path: path.into(),
            code,
        }
    }

    /// JSON Pointer path (empty for document-level errors).
    pub fn path(&self) -> &str {
        &self.path
    }

    pub fn code(&self) -> ErrorCode {
        self.code
    }
}

impl fmt::Display for ValidationError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} {}", self.code, self.path)
    }
}

/// The errors of the first failing validation stage, sorted by path then
/// code, deduplicated, and capped at [`MAX_ERRORS`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InputErrors {
    errors: Vec<ValidationError>,
}

impl InputErrors {
    pub(crate) fn from_raw(mut raw: Vec<ValidationError>) -> Self {
        raw.sort();
        raw.dedup();
        raw.truncate(MAX_ERRORS);
        Self { errors: raw }
    }

    pub fn errors(&self) -> &[ValidationError] {
        &self.errors
    }

    pub fn len(&self) -> usize {
        self.errors.len()
    }

    pub fn is_empty(&self) -> bool {
        self.errors.is_empty()
    }

    pub fn iter(&self) -> impl Iterator<Item = &ValidationError> {
        self.errors.iter()
    }

    /// Canonical invalid-input JSON (`contracts/v0.1/invalid.schema.json`):
    /// sorted keys, no spaces, one trailing LF. Errors contain only safe
    /// paths and codes, never input values.
    pub fn to_json(&self) -> String {
        let mut out = String::from("{\"errors\":[");
        for (i, e) in self.errors.iter().enumerate() {
            if i > 0 {
                out.push(',');
            }
            out.push_str("{\"code\":\"");
            out.push_str(e.code.as_str());
            out.push_str("\",\"path\":\"");
            escape_json_string(&e.path, &mut out);
            out.push_str("\"}");
        }
        out.push_str("],\"schema_version\":\"0.1\"}\n");
        out
    }
}

fn escape_json_string(s: &str, out: &mut String) {
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => {
                out.push_str(&format!("\\u{:04x}", c as u32));
            }
            c => out.push(c),
        }
    }
}

impl fmt::Display for InputErrors {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for e in &self.errors {
            writeln!(f, "{e}")?;
        }
        Ok(())
    }
}

impl std::error::Error for InputErrors {}

impl IntoIterator for InputErrors {
    type Item = ValidationError;
    type IntoIter = std::vec::IntoIter<ValidationError>;

    fn into_iter(self) -> Self::IntoIter {
        self.errors.into_iter()
    }
}
