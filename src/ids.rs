//! Distinct typed identifiers, checked amounts and exact selectors.
//!
//! Every wire ID is a distinct newtype with the schema pattern
//! `^[A-Za-z0-9][A-Za-z0-9_.-]{0,63}$`; construction outside validation
//! goes through `try_new`, so an invalid identifier cannot be built.
//! Amounts are bounded by [`MAX_AMOUNT`] and all arithmetic is checked.

use crate::error::MAX_AMOUNT;
use std::fmt;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InvalidId;
impl fmt::Display for InvalidId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("invalid identifier")
    }
}
impl std::error::Error for InvalidId {}

/// Whether `s` matches the schema 0.1 ID pattern (1-64 ASCII characters).
pub fn is_valid_id(s: &str) -> bool {
    let bytes = s.as_bytes();
    if bytes.is_empty() || bytes.len() > 64 {
        return false;
    }
    if !bytes[0].is_ascii_alphanumeric() {
        return false;
    }
    bytes
        .iter()
        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'.' | b'-'))
}

macro_rules! id_newtype {
    ($(#[doc = $doc:literal] $name:ident),+ $(,)?) => {
        $(
            #[doc = $doc]
            #[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
            pub struct $name(String);

            impl $name {
                /// Validate `value` against the schema ID pattern.
                pub fn try_new(value: &str) -> Result<Self, InvalidId> {
                    if is_valid_id(value) {
                        Ok(Self(value.to_owned()))
                    } else {
                        Err(InvalidId)
                    }
                }
                pub(crate) fn from_validated(value: String) -> Self {
                    Self(value)
                }
                pub fn as_str(&self) -> &str {
                    &self.0
                }
            }

            impl fmt::Display for $name {
                fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                    f.write_str(&self.0)
                }
            }
        )+
    };
}

id_newtype! {
    #[doc = "Snapshot identity."] SnapshotId,
    #[doc = "Catalog revision identity."] CatalogRevision,
    #[doc = "Task identity."] TaskId,
    #[doc = "Optional work identity on a task."] WorkId,
    #[doc = "Project identity (externally managed label)."] ProjectId,
    #[doc = "Data-class identity (externally managed label)."] DataClassId,
    #[doc = "Logical model identity."] ModelId,
    #[doc = "Agent (launcher binding) identity."] AgentId,
    #[doc = "Provider identity."] ProviderId,
    #[doc = "Billing account identity."] AccountId,
    #[doc = "Resource (explicit binding) identity."] ResourceId,
    #[doc = "Policy layer identity."] PolicyId,
    #[doc = "Policy revision identity."] PolicyRevision,
    #[doc = "Policy target identity (organization, project, task or account)."] PolicyTargetId,
    #[doc = "Shared quota pool identity."] PoolId,
    #[doc = "Trusted host profile reference."] ProfileId,
    #[doc = "Region identity (externally managed label)."] RegionId,
    #[doc = "Contract terms identity (externally managed label)."] TermsId,
    #[doc = "Organization identity."] OrganizationId,
    #[doc = "Launcher key identity."] LauncherId,
    #[doc = "Adapter version identity."] AdapterVersionId,
    #[doc = "Provider service identity (externally managed label)."] ServiceId,
    #[doc = "Evidence source or method identity."] SourceId,
    #[doc = "Quota unit identity."] QuotaUnitId,
    #[doc = "Quota/budget window identity."] WindowId,
    #[doc = "Host control reference (charge control or enforcement)."] ControlRefId,
    #[doc = "Reason identity for an unknown fact."] ReasonId
}

/// Three-letter uppercase currency code (snapshot scope for all money).
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Currency(String);

impl Currency {
    pub fn try_new(value: &str) -> Result<Self, InvalidId> {
        let ok = value.len() == 3 && value.bytes().all(|b| b.is_ascii_uppercase());
        if ok {
            Ok(Self(value.to_owned()))
        } else {
            Err(InvalidId)
        }
    }
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for Currency {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// Arithmetic failures for checked operations on typed amounts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ArithmeticError {
    /// Result would exceed the 2^53-1 magnitude limit (or u64 range).
    Overflow,
    /// Subtraction would go below zero.
    Underflow,
    /// Operands carry different currencies, pools, units or windows.
    UnitMismatch,
}

impl fmt::Display for ArithmeticError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            ArithmeticError::Overflow => "arithmetic overflow",
            ArithmeticError::Underflow => "arithmetic underflow",
            ArithmeticError::UnitMismatch => "incompatible units or scopes",
        })
    }
}
impl std::error::Error for ArithmeticError {}

/// A bounded unsigned amount: `0..=9_007_199_254_740_991`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
pub struct Amount(u64);

impl Amount {
    pub const MAX: u64 = MAX_AMOUNT;
    pub const ZERO: Amount = Amount(0);

    pub fn new(value: u64) -> Result<Self, ArithmeticError> {
        if value <= MAX_AMOUNT {
            Ok(Self(value))
        } else {
            Err(ArithmeticError::Overflow)
        }
    }

    pub(crate) fn from_validated(value: u64) -> Self {
        Self(value)
    }

    pub fn get(&self) -> u64 {
        self.0
    }

    pub fn checked_add(&self, other: Amount) -> Result<Amount, ArithmeticError> {
        match self.0.checked_add(other.0) {
            Some(v) if v <= MAX_AMOUNT => Ok(Amount(v)),
            _ => Err(ArithmeticError::Overflow),
        }
    }

    pub fn checked_sub(&self, other: Amount) -> Result<Amount, ArithmeticError> {
        match self.0.checked_sub(other.0) {
            Some(v) => Ok(Amount(v)),
            None => Err(ArithmeticError::Underflow),
        }
    }
}

impl fmt::Display for Amount {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.0)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SelectorError {
    Empty,
    TooLong,
    ControlCharacter,
}

impl fmt::Display for SelectorError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            SelectorError::Empty => "selector is empty",
            SelectorError::TooLong => "selector exceeds 256 UTF-8 bytes",
            SelectorError::ControlCharacter => "selector contains control characters",
        })
    }
}
impl std::error::Error for SelectorError {}

/// An exact selector value, preserved byte-for-byte (never trimmed or
/// normalized). Length is measured in UTF-8 bytes, not characters.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Selector(String);

impl Selector {
    pub fn try_new(value: &str) -> Result<Self, SelectorError> {
        if value.is_empty() {
            return Err(SelectorError::Empty);
        }
        if value.len() > crate::error::MAX_SELECTOR_BYTES {
            return Err(SelectorError::TooLong);
        }
        if value.chars().any(|c| {
            let u = c as u32;
            u < 0x20 || (0x7f..=0x9f).contains(&u)
        }) {
            return Err(SelectorError::ControlCharacter);
        }
        Ok(Self(value.to_owned()))
    }

    pub(crate) fn from_validated(value: String) -> Self {
        Self(value)
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }

    pub fn as_bytes(&self) -> &[u8] {
        self.0.as_bytes()
    }

    pub fn byte_len(&self) -> usize {
        self.0.len()
    }
}

impl fmt::Display for Selector {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl AsRef<str> for Selector {
    fn as_ref(&self) -> &str {
        &self.0
    }
}
