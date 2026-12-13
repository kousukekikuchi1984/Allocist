//! Minimal JSON parser used only for snapshot validation.
//!
//! A hand-written parser (no dependencies) is required because the frozen
//! contract demands checks generic JSON libraries do not expose:
//! duplicate object keys *before* map materialization (including nested
//! objects) and integer-token form (no fractions or exponents).  Numbers
//! are kept as raw tokens so range checks happen in the structure stage.

use crate::ids::is_valid_id;
use std::collections::BTreeSet;

pub(crate) const SCHEMA_VERSION: &str = "0.1";
pub(crate) const ALGORITHM_VERSION: &str = "1";
const MAX_DEPTH: usize = 64;

#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Value {
    Null,
    Bool(bool),
    /// Raw number token exactly as written.
    Number(String),
    String(String),
    Array(Vec<Value>),
    Object(Vec<(String, Value)>),
}

impl Value {
    pub(crate) fn get<'a>(&'a self, key: &str) -> Option<&'a Value> {
        match self {
            Value::Object(entries) => entries.iter().find(|(k, _)| k == key).map(|(_, v)| v),
            _ => None,
        }
    }

    pub(crate) fn as_object(&self) -> Option<&Vec<(String, Value)>> {
        match self {
            Value::Object(entries) => Some(entries),
            _ => None,
        }
    }
}

#[derive(Debug)]
pub(crate) struct Parsed {
    pub(crate) value: Value,
    /// Safe JSON Pointer paths of duplicate object keys.
    pub(crate) duplicates: Vec<String>,
    /// Safe JSON Pointer paths of non-integer number tokens.
    pub(crate) non_integers: Vec<String>,
}

#[derive(Clone)]
enum Seg {
    Key(String),
    Index(usize),
}

const KNOWN_FIELDS: &[&str] = &[
    "schema_version",
    "algorithm_version",
    "snapshot_id",
    "evaluated_at",
    "catalog_revision",
    "task",
    "organization",
    "manifest",
    "policies",
    "currency",
    "quota_unit",
    "window",
    "pools",
    "state",
    "agents",
    "models",
    "providers",
    "accounts",
    "resources",
    "id",
    "work_id",
    "project",
    "data_class",
    "requires",
    "model",
    "demand",
    "earliest_start",
    "latest_start",
    "workspace_write",
    "tool_use",
    "context_tokens",
    "exact_selection",
    "launcher",
    "adapter_version",
    "capabilities",
    "service",
    "provider",
    "plan",
    "contract",
    "projects",
    "selector",
    "account",
    "profile",
    "region",
    "data_classes",
    "terms",
    "pool",
    "charge_control",
    "assurance",
    "enforced_by",
    "revision",
    "scope",
    "target",
    "hard",
    "preferences",
    "allow",
    "deny",
    "regions",
    "strict_model",
    "forbid_metered",
    "spend_cap",
    "require_budget",
    "quota_reserve",
    "busy",
    "next_check",
    "selection_supported",
    "complete",
    "advertised",
    "kind",
    "source",
    "as_of",
    "expires_at",
    "value",
    "previous_kind",
    "reason",
    "budgets",
    "quotas",
    "availability",
    "discovery",
    "cost",
    "ceiling",
];

const MAP_PARENTS: &[&str] = &[
    "/agents",
    "/models",
    "/providers",
    "/accounts",
    "/resources",
    "/policies",
    "/state/resources",
    "/state/budgets",
    "/state/quotas",
];

fn escape_pointer(seg: &str) -> String {
    seg.replace('~', "~0").replace('/', "~1")
}

/// Build a safe JSON Pointer from parser path segments, truncating at the
/// first segment that is neither a known field nor a valid ID under a
/// known map parent.  Unknown key names are therefore never echoed.
fn pointer(segs: &[Seg]) -> String {
    let mut out = String::new();
    for seg in segs {
        match seg {
            Seg::Index(i) => {
                out.push('/');
                out.push_str(&i.to_string());
            }
            Seg::Key(key) => {
                let safe = KNOWN_FIELDS.contains(&key.as_str())
                    || (is_valid_id(key) && MAP_PARENTS.contains(&out.as_str()));
                if !safe {
                    break;
                }
                out.push('/');
                out.push_str(&escape_pointer(key));
            }
        }
    }
    out
}

struct Parser {
    chars: Vec<char>,
    pos: usize,
    duplicates: Vec<String>,
    non_integers: Vec<String>,
}

impl Parser {
    fn peek(&self) -> Option<char> {
        self.chars.get(self.pos).copied()
    }

    fn bump(&mut self) -> Option<char> {
        let c = self.peek()?;
        self.pos += 1;
        Some(c)
    }

    fn skip_ws(&mut self) {
        while matches!(self.peek(), Some(' ' | '\t' | '\n' | '\r')) {
            self.pos += 1;
        }
    }

    fn expect(&mut self, want: char) -> Result<(), ()> {
        if self.bump() == Some(want) {
            Ok(())
        } else {
            Err(())
        }
    }

    fn parse_value(&mut self, depth: usize, segs: &[Seg]) -> Result<Value, ()> {
        if depth > MAX_DEPTH {
            return Err(());
        }
        self.skip_ws();
        match self.peek().ok_or(())? {
            '{' => self.parse_object(depth, segs),
            '[' => self.parse_array(depth, segs),
            '"' => Ok(Value::String(self.parse_string()?)),
            't' => self.parse_lit("true", Value::Bool(true)),
            'f' => self.parse_lit("false", Value::Bool(false)),
            'n' => self.parse_lit("null", Value::Null),
            '-' | '0'..='9' => self.parse_number(segs),
            _ => Err(()),
        }
    }

    fn parse_lit(&mut self, lit: &str, value: Value) -> Result<Value, ()> {
        for want in lit.chars() {
            if self.bump() != Some(want) {
                return Err(());
            }
        }
        Ok(value)
    }

    fn parse_object(&mut self, depth: usize, segs: &[Seg]) -> Result<Value, ()> {
        self.expect('{')?;
        let mut entries: Vec<(String, Value)> = Vec::new();
        let mut seen: BTreeSet<String> = BTreeSet::new();
        self.skip_ws();
        if self.peek() == Some('}') {
            self.bump();
            return Ok(Value::Object(entries));
        }
        loop {
            self.skip_ws();
            if self.peek() != Some('"') {
                return Err(());
            }
            let key = self.parse_string()?;
            self.skip_ws();
            self.expect(':')?;
            let mut child = segs.to_vec();
            child.push(Seg::Key(key.clone()));
            let value = self.parse_value(depth + 1, &child)?;
            if !seen.insert(key.clone()) {
                self.duplicates.push(pointer(&child));
            }
            entries.push((key, value));
            self.skip_ws();
            match self.bump() {
                Some(',') => {}
                Some('}') => break,
                _ => return Err(()),
            }
        }
        Ok(Value::Object(entries))
    }

    fn parse_array(&mut self, depth: usize, segs: &[Seg]) -> Result<Value, ()> {
        self.expect('[')?;
        let mut items = Vec::new();
        self.skip_ws();
        if self.peek() == Some(']') {
            self.bump();
            return Ok(Value::Array(items));
        }
        let mut index = 0usize;
        loop {
            let mut child = segs.to_vec();
            child.push(Seg::Index(index));
            items.push(self.parse_value(depth + 1, &child)?);
            index += 1;
            self.skip_ws();
            match self.bump() {
                Some(',') => {}
                Some(']') => break,
                _ => return Err(()),
            }
        }
        Ok(Value::Array(items))
    }

    fn parse_string(&mut self) -> Result<String, ()> {
        self.expect('"')?;
        let mut out = String::new();
        loop {
            let c = self.bump().ok_or(())?;
            match c {
                '"' => break,
                '\\' => {
                    let esc = self.bump().ok_or(())?;
                    match esc {
                        '"' => out.push('"'),
                        '\\' => out.push('\\'),
                        '/' => out.push('/'),
                        'b' => out.push('\u{8}'),
                        'f' => out.push('\u{c}'),
                        'n' => out.push('\n'),
                        'r' => out.push('\r'),
                        't' => out.push('\t'),
                        'u' => {
                            let hi = self.parse_hex4()?;
                            if (0xd800..=0xdbff).contains(&hi) {
                                // High surrogate: a low surrogate must follow.
                                if self.bump() != Some('\\') || self.bump() != Some('u') {
                                    return Err(());
                                }
                                let lo = self.parse_hex4()?;
                                if !(0xdc00..=0xdfff).contains(&lo) {
                                    return Err(());
                                }
                                let cp = 0x10000 + ((hi - 0xd800) << 10) + (lo - 0xdc00);
                                out.push(char::from_u32(cp).ok_or(())?);
                            } else if (0xdc00..=0xdfff).contains(&hi) {
                                return Err(());
                            } else {
                                out.push(char::from_u32(hi).ok_or(())?);
                            }
                        }
                        _ => return Err(()),
                    }
                }
                c if (c as u32) < 0x20 => return Err(()),
                c => out.push(c),
            }
        }
        Ok(out)
    }

    fn parse_hex4(&mut self) -> Result<u32, ()> {
        let mut value: u32 = 0;
        for _ in 0..4 {
            let c = self.bump().ok_or(())?;
            let digit = c.to_digit(16).ok_or(())?;
            value = value * 16 + digit;
        }
        Ok(value)
    }

    fn parse_number(&mut self, segs: &[Seg]) -> Result<Value, ()> {
        let mut raw = String::new();
        if self.peek() == Some('-') {
            raw.push(self.bump().ok_or(())?);
        }
        // Integer part: 0 | [1-9][0-9]*
        match self.peek().ok_or(())? {
            '0' => {
                raw.push(self.bump().ok_or(())?);
            }
            '1'..='9' => {
                while matches!(self.peek(), Some('0'..='9')) {
                    raw.push(self.bump().ok_or(())?);
                }
            }
            _ => return Err(()),
        }
        let mut non_integer = false;
        if self.peek() == Some('.') {
            non_integer = true;
            raw.push(self.bump().ok_or(())?);
            if !matches!(self.peek(), Some('0'..='9')) {
                return Err(());
            }
            while matches!(self.peek(), Some('0'..='9')) {
                raw.push(self.bump().ok_or(())?);
            }
        }
        if matches!(self.peek(), Some('e' | 'E')) {
            non_integer = true;
            raw.push(self.bump().ok_or(())?);
            if matches!(self.peek(), Some('+' | '-')) {
                raw.push(self.bump().ok_or(())?);
            }
            if !matches!(self.peek(), Some('0'..='9')) {
                return Err(());
            }
            while matches!(self.peek(), Some('0'..='9')) {
                raw.push(self.bump().ok_or(())?);
            }
        }
        if non_integer {
            self.non_integers.push(pointer(segs));
        }
        Ok(Value::Number(raw))
    }
}

/// Parse UTF-8 JSON text (already size-checked). `Err(())` is a syntax
/// error; duplicate keys and non-integer tokens are reported in `Parsed`
/// so the caller can apply stage precedence.
pub(crate) fn parse_utf8(text: &str) -> Result<Parsed, ()> {
    let mut parser = Parser {
        chars: text.chars().collect(),
        pos: 0,
        duplicates: Vec::new(),
        non_integers: Vec::new(),
    };
    let value = parser.parse_value(0, &[])?;
    parser.skip_ws();
    if parser.pos != parser.chars.len() {
        return Err(());
    }
    Ok(Parsed {
        value,
        duplicates: parser.duplicates,
        non_integers: parser.non_integers,
    })
}
