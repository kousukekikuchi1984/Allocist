//! Allocist v0.1 typed inputs, validation and policy composition
//! (schema 0.1, algorithm 1).
//!
//! This crate implements issues A3 and A4: a documented byte-oriented
//! validation entry point, [`validate_input`], returning either a
//! normalized [`ValidatedInput`] snapshot or deterministic contract
//! [`InputErrors`], plus pure per-account policy composition
//! ([`ValidatedInput::compose_for_account`], module [`compose`]) and
//! candidate eligibility classification (module [`eligibility`],
//! [`ValidatedInput::classify_all`]).
//! It does **not** rank, choose outcomes, or provide a CLI; those
//! are issues #7-#8.
//!
//! # Frozen rules enforced
//!
//! - At most 1 MiB of UTF-8 JSON; duplicate keys (including nested)
//!   rejected before map materialization; integer tokens without
//!   fractions or exponents; amounts bounded by 2^53-1 with checked
//!   arithmetic everywhere.
//! - Stages run in the frozen precedence (size, parsing, version,
//!   structure, semantics) and only the first failing stage is
//!   reported: at most 64 errors sorted by path then code, using safe
//!   JSON Pointer paths. Invalid values and unknown key names are
//!   never echoed.
//! - Closed shapes per the frozen schemas, at most 256 entries per
//!   map/manifest/ID set, selectors limited to 256 UTF-8 *bytes*.
//! - References resolve within their namespace; the policy manifest
//!   equals the policy keys with exactly one organization layer, at
//!   most one project/task layer targeted at this task, and one
//!   contract layer per account targeted and referenced by it.
//! - Resource capabilities cannot exceed agent/model sources and
//!   every route requires exact selection; account and resource
//!   providers must agree; discovery is bound to profile and adapter.
//! - Every timed fact needs `as_of <= evaluated_at` and
//!   `as_of < expires_at`; explicit stale needs `expires_at <=
//!   evaluated_at`. Observed/estimated facts expired at the caller's
//!   evaluation instant (equality included) normalize to stale, and
//!   absent telemetry normalizes to unknown.
//!
//! Valid routing problems are **not** validation errors: an empty
//! catalog, an empty allow list, a missing project membership, or an
//! impossible start window all validate successfully and are for the
//! router (#6/#7) to classify.
//!
//! # Using the validated snapshot (#5/#6 consumers)
//!
//! ```rust
//! use allocist::{validate_input, ComposedPolicy, PreferenceKey, ResourceId};
//! use allocist::ids::AccountId;
//! use std::collections::BTreeSet;
//!
//! let bytes = std::fs::read(concat!(
//!     env!("CARGO_MANIFEST_DIR"),
//!     "/contracts/v0.1/examples/selected.input.json"
//! )).expect("frozen example");
//! let input = validate_input(&bytes).expect("valid example");
//! assert_eq!(input.evaluated_at().get(), 100);
//! let acct = AccountId::try_new("acct").unwrap();
//! // Layers resolved by scope/target; #5 composes them from here.
//! let layers = input.policy_layers_for_account(&acct).unwrap();
//! assert_eq!(layers.organization_id.as_str(), "baseline");
//! // Scoped facts and bindings are joined without re-parsing JSON.
//! let rid = ResourceId::try_new("A").unwrap();
//! let facts = input.candidate_facts(&rid).unwrap();
//! assert!(facts.availability.is_observed());
//! let composed = ComposedPolicy {
//!     allow: Some(BTreeSet::from([rid.clone()])),
//!     preferences: vec![PreferenceKey::Subscription],
//!     ..Default::default()
//! };
//! assert!(composed.allow.unwrap().contains(&rid));
//! ```
//!
//! # Limitations / untested cases
//!
//! - Shape validation is implemented directly against the frozen
//!   schemas rather than by a general JSON Schema engine; equivalence
//!   is covered by the frozen examples and boundary tests in
//!   `tests/validation.rs`, not by a meta-schema proof.
//! - No fuzzing corpus beyond the adversarial cases in the test suite
//!   (nested duplicates, size limits, deep nesting is capped at parse
//!   depth 64 with a syntax error).
//! - The JSON parser accepts any well-formed JSON value at the root;
//!   non-object roots report a single `SHAPE` error at the document
//!   path rather than per-field errors.

pub mod compose;
pub mod eligibility;
pub mod error;
pub mod ids;
pub mod model;
pub mod routing;

mod json;
mod validate;

pub use compose::{
    compose_policy_for_account, CapabilityProvenance, ComposedAccountPolicy, ComposedProvenance,
};
pub use eligibility::{classify_all, classify_candidate};
pub use error::{ErrorCode, InputErrors, ValidationError};
pub use ids::{
    AccountId, AdapterVersionId, AgentId, Amount, ArithmeticError, CatalogRevision, ControlRefId,
    Currency, DataClassId, InvalidId, LauncherId, ModelId, OrganizationId, PolicyId,
    PolicyRevision, PolicyTargetId, PoolId, ProfileId, ProjectId, ProviderId, QuotaUnitId,
    ReasonId, RegionId, ResourceId, Selector, SelectorError, ServiceId, SnapshotId, SourceId,
    TaskId, TermsId, WindowId, WorkId,
};
pub use model::{
    Account, Agent, Assurance, Availability, AvailabilityFact, BalanceFact, BlockerCode,
    CandidateDisposition, CandidateEvaluation, CandidateFacts, Capabilities, ComposedPolicy,
    Discovery, DiscoveryFact, EvaluationReason, ExclusionCode, Fact, FactKind, FactSourceKind,
    HardRules, Metric, Model, Money, Plan, Policy, PolicyLayers, PolicyScope, PreferenceKey,
    Provider, QuotaAmount, RankContribution, RankQuality, ReasonCode, RejectedReason, Resource,
    ResourceBinding, ResourceState, RoutingDecision, RoutingHeader, RoutingOutcome, SnapshotState,
    Task, ValidatedInput,
};
pub use routing::route;

/// Validate one Allocist 0.1 snapshot from raw bytes.
///
/// On success the snapshot is normalized at the caller's
/// `evaluated_at` (expired facts become stale, absent telemetry
/// becomes unknown). On failure the returned [`InputErrors`] contain
/// only the first failing stage, sorted and capped, with safe paths
/// and no echoed input values.
pub fn validate_input(bytes: &[u8]) -> Result<ValidatedInput, InputErrors> {
    validate::validate(bytes)
}
