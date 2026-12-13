//! Typed snapshot model produced by validation, plus the shared
//! composed-policy and candidate-evaluation types for issues #5 and #6.
//!
//! [`ValidatedInput`] fields are crate-private: the only way to obtain
//! one is [`crate::validate_input`], so a validated snapshot cannot be
//! forged with dangling references.  Composed-policy and candidate
//! types are plain data carriers that #5 (policy composition) and #6
//! (candidate classification) fill in; this crate deliberately does not
//! implement composition, eligibility, ranking or routing.

use crate::ids::{
    AccountId, AdapterVersionId, AgentId, Amount, ArithmeticError, CatalogRevision, ControlRefId,
    Currency, DataClassId, LauncherId, ModelId, OrganizationId, PolicyId, PolicyRevision,
    PolicyTargetId, PoolId, ProfileId, ProjectId, ProviderId, QuotaUnitId, ReasonId, RegionId,
    ResourceId, Selector, ServiceId, SnapshotId, SourceId, TaskId, TermsId, WindowId, WorkId,
};
use std::collections::{BTreeMap, BTreeSet};

/// Closed capability set. Omitted booleans mean `false`; an omitted
/// numeric capability means zero.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Capabilities {
    pub workspace_write: bool,
    pub tool_use: bool,
    pub context_tokens: Amount,
    pub exact_selection: bool,
}

impl Capabilities {
    pub fn new(
        workspace_write: bool,
        tool_use: bool,
        context_tokens: Amount,
        exact_selection: bool,
    ) -> Self {
        Self {
            workspace_write,
            tool_use,
            context_tokens,
            exact_selection,
        }
    }

    /// True when every requirement in `required` is met by `self`.
    pub fn satisfies(&self, required: &Capabilities) -> bool {
        (!required.workspace_write || self.workspace_write)
            && (!required.tool_use || self.tool_use)
            && (!required.exact_selection || self.exact_selection)
            && self.context_tokens >= required.context_tokens
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FactSourceKind {
    Observed,
    Estimated,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FactKind {
    Observed,
    Estimated,
    Stale,
    Unknown,
}

/// A normalized evidence fact. Expired observed/estimated facts are
/// converted to [`Fact::Stale`] at the snapshot's `evaluated_at`
/// (expiry equality is stale); absent telemetry is [`Fact::Unknown`].
#[derive(Debug, Clone, PartialEq)]
pub enum Fact<T> {
    Observed {
        value: T,
        source: SourceId,
        as_of: Amount,
        expires_at: Amount,
    },
    Estimated {
        value: T,
        source: SourceId,
        as_of: Amount,
        expires_at: Amount,
    },
    Stale {
        previous_kind: FactSourceKind,
        source: SourceId,
        as_of: Amount,
        expires_at: Amount,
    },
    Unknown {
        reason: ReasonId,
    },
}

impl<T> Fact<T> {
    pub fn kind(&self) -> FactKind {
        match self {
            Fact::Observed { .. } => FactKind::Observed,
            Fact::Estimated { .. } => FactKind::Estimated,
            Fact::Stale { .. } => FactKind::Stale,
            Fact::Unknown { .. } => FactKind::Unknown,
        }
    }

    /// The fresh value, if this fact is a live observed/estimated fact.
    pub fn value(&self) -> Option<&T> {
        match self {
            Fact::Observed { value, .. } | Fact::Estimated { value, .. } => Some(value),
            Fact::Stale { .. } | Fact::Unknown { .. } => None,
        }
    }

    pub fn is_observed(&self) -> bool {
        matches!(self, Fact::Observed { .. })
    }

    pub fn source(&self) -> Option<&SourceId> {
        match self {
            Fact::Observed { source, .. }
            | Fact::Estimated { source, .. }
            | Fact::Stale { source, .. } => Some(source),
            Fact::Unknown { .. } => None,
        }
    }

    pub fn as_of(&self) -> Option<Amount> {
        match self {
            Fact::Observed { as_of, .. }
            | Fact::Estimated { as_of, .. }
            | Fact::Stale { as_of, .. } => Some(*as_of),
            Fact::Unknown { .. } => None,
        }
    }

    pub fn expires_at(&self) -> Option<Amount> {
        match self {
            Fact::Observed { expires_at, .. }
            | Fact::Estimated { expires_at, .. }
            | Fact::Stale { expires_at, .. } => Some(*expires_at),
            Fact::Unknown { .. } => None,
        }
    }

    /// Normalize at `evaluated_at`: a fact expiring at or before the
    /// evaluation instant becomes stale, preserving provenance.
    pub fn normalized(self, evaluated_at: Amount) -> Self
    where
        T: Clone,
    {
        match self {
            Fact::Observed {
                value: _,
                source,
                as_of,
                expires_at,
            } if expires_at <= evaluated_at => Fact::Stale {
                previous_kind: FactSourceKind::Observed,
                source,
                as_of,
                expires_at,
            },
            Fact::Estimated {
                value: _,
                source,
                as_of,
                expires_at,
            } if expires_at <= evaluated_at => Fact::Stale {
                previous_kind: FactSourceKind::Estimated,
                source,
                as_of,
                expires_at,
            },
            other => other,
        }
    }

    pub fn map<U>(&self, f: impl FnOnce(&T) -> U) -> Option<U> {
        self.value().map(f)
    }

    pub(crate) fn map_fact<U, F: FnOnce(T) -> U>(self, f: F) -> Fact<U> {
        match self {
            Fact::Observed {
                value,
                source,
                as_of,
                expires_at,
            } => Fact::Observed {
                value: f(value),
                source,
                as_of,
                expires_at,
            },
            Fact::Estimated {
                value,
                source,
                as_of,
                expires_at,
            } => Fact::Estimated {
                value: f(value),
                source,
                as_of,
                expires_at,
            },
            Fact::Stale {
                previous_kind,
                source,
                as_of,
                expires_at,
            } => Fact::Stale {
                previous_kind,
                source,
                as_of,
                expires_at,
            },
            Fact::Unknown { reason } => Fact::Unknown { reason },
        }
    }

    pub(crate) fn unknown_absent() -> Self {
        Fact::Unknown {
            reason: ReasonId::try_new("absent").expect("valid reason id"),
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum Availability {
    Ready,
    Disabled,
    Busy { next_check: Option<Amount> },
}

#[derive(Debug, Clone, PartialEq)]
pub struct Discovery {
    pub(crate) profile: ProfileId,
    pub(crate) adapter_version: AdapterVersionId,
    pub(crate) selection_supported: bool,
    pub(crate) complete: bool,
    pub(crate) advertised: Vec<Selector>,
}

impl Discovery {
    pub fn profile(&self) -> &ProfileId {
        &self.profile
    }
    pub fn adapter_version(&self) -> &AdapterVersionId {
        &self.adapter_version
    }
    pub fn selection_supported(&self) -> bool {
        self.selection_supported
    }
    pub fn complete(&self) -> bool {
        self.complete
    }
    pub fn advertised(&self) -> &[Selector] {
        &self.advertised
    }
    /// Exact-byte membership test; no trimming or alias expansion.
    pub fn advertises(&self, selector: &Selector) -> bool {
        self.advertised.iter().any(|s| s == selector)
    }
}

pub type BalanceFact = Fact<Amount>;
pub type AvailabilityFact = Fact<Availability>;
pub type DiscoveryFact = Fact<Discovery>;

#[derive(Debug, Clone, PartialEq)]
pub struct ResourceState {
    pub(crate) availability: AvailabilityFact,
    pub(crate) discovery: DiscoveryFact,
    pub(crate) cost: BalanceFact,
    pub(crate) ceiling: BalanceFact,
}

impl ResourceState {
    pub fn availability(&self) -> &AvailabilityFact {
        &self.availability
    }
    pub fn discovery(&self) -> &DiscoveryFact {
        &self.discovery
    }
    pub fn cost(&self) -> &BalanceFact {
        &self.cost
    }
    pub fn ceiling(&self) -> &BalanceFact {
        &self.ceiling
    }
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct SnapshotState {
    pub(crate) resources: BTreeMap<ResourceId, ResourceState>,
    pub(crate) budgets: BTreeMap<AccountId, BalanceFact>,
    pub(crate) quotas: BTreeMap<PoolId, BalanceFact>,
}

impl SnapshotState {
    pub fn resources(&self) -> &BTreeMap<ResourceId, ResourceState> {
        &self.resources
    }
    pub fn budgets(&self) -> &BTreeMap<AccountId, BalanceFact> {
        &self.budgets
    }
    pub fn quotas(&self) -> &BTreeMap<PoolId, BalanceFact> {
        &self.quotas
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Plan {
    Subscription,
    Metered,
}

impl Plan {
    pub fn as_str(&self) -> &'static str {
        match self {
            Plan::Subscription => "subscription",
            Plan::Metered => "metered",
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Task {
    pub(crate) id: TaskId,
    pub(crate) work_id: Option<WorkId>,
    pub(crate) project: ProjectId,
    pub(crate) data_class: DataClassId,
    pub(crate) requires: Capabilities,
    pub(crate) model: Option<ModelId>,
    pub(crate) demand: Option<Amount>,
    pub(crate) earliest_start: Option<Amount>,
    pub(crate) latest_start: Option<Amount>,
}

impl Task {
    pub fn id(&self) -> &TaskId {
        &self.id
    }
    pub fn work_id(&self) -> Option<&WorkId> {
        self.work_id.as_ref()
    }
    pub fn project(&self) -> &ProjectId {
        &self.project
    }
    pub fn data_class(&self) -> &DataClassId {
        &self.data_class
    }
    pub fn requires(&self) -> &Capabilities {
        &self.requires
    }
    pub fn model(&self) -> Option<&ModelId> {
        self.model.as_ref()
    }
    pub fn demand(&self) -> Option<Amount> {
        self.demand
    }
    pub fn earliest_start(&self) -> Option<Amount> {
        self.earliest_start
    }
    pub fn latest_start(&self) -> Option<Amount> {
        self.latest_start
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Agent {
    pub(crate) launcher: LauncherId,
    pub(crate) adapter_version: AdapterVersionId,
    pub(crate) capabilities: Capabilities,
}

impl Agent {
    pub fn launcher(&self) -> &LauncherId {
        &self.launcher
    }
    pub fn adapter_version(&self) -> &AdapterVersionId {
        &self.adapter_version
    }
    pub fn capabilities(&self) -> &Capabilities {
        &self.capabilities
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Model {
    pub(crate) capabilities: Capabilities,
}

impl Model {
    pub fn capabilities(&self) -> &Capabilities {
        &self.capabilities
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Provider {
    pub(crate) service: ServiceId,
}

impl Provider {
    pub fn service(&self) -> &ServiceId {
        &self.service
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Account {
    pub(crate) provider: ProviderId,
    pub(crate) plan: Plan,
    pub(crate) contract: PolicyId,
    pub(crate) projects: Vec<ProjectId>,
}

impl Account {
    pub fn provider(&self) -> &ProviderId {
        &self.provider
    }
    pub fn plan(&self) -> Plan {
        self.plan
    }
    pub fn contract(&self) -> &PolicyId {
        &self.contract
    }
    pub fn projects(&self) -> &[ProjectId] {
        &self.projects
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum Assurance {
    RequestOnly,
    Enforced { control: ControlRefId },
}

impl Assurance {
    pub fn control(&self) -> Option<&ControlRefId> {
        match self {
            Assurance::RequestOnly => None,
            Assurance::Enforced { control } => Some(control),
        }
    }
    pub fn is_enforced(&self) -> bool {
        matches!(self, Assurance::Enforced { .. })
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Resource {
    pub(crate) agent: AgentId,
    pub(crate) model: ModelId,
    pub(crate) selector: Selector,
    pub(crate) provider: ProviderId,
    pub(crate) account: AccountId,
    pub(crate) profile: ProfileId,
    pub(crate) region: RegionId,
    pub(crate) data_classes: Vec<DataClassId>,
    pub(crate) terms: TermsId,
    pub(crate) capabilities: Capabilities,
    pub(crate) pool: Option<PoolId>,
    pub(crate) charge_control: Option<ControlRefId>,
    pub(crate) assurance: Assurance,
    pub(crate) earliest_start: Option<Amount>,
    pub(crate) latest_start: Option<Amount>,
}

impl Resource {
    pub fn agent(&self) -> &AgentId {
        &self.agent
    }
    pub fn model(&self) -> &ModelId {
        &self.model
    }
    pub fn selector(&self) -> &Selector {
        &self.selector
    }
    pub fn provider(&self) -> &ProviderId {
        &self.provider
    }
    pub fn account(&self) -> &AccountId {
        &self.account
    }
    pub fn profile(&self) -> &ProfileId {
        &self.profile
    }
    pub fn region(&self) -> &RegionId {
        &self.region
    }
    pub fn data_classes(&self) -> &[DataClassId] {
        &self.data_classes
    }
    pub fn terms(&self) -> &TermsId {
        &self.terms
    }
    pub fn capabilities(&self) -> &Capabilities {
        &self.capabilities
    }
    pub fn pool(&self) -> Option<&PoolId> {
        self.pool.as_ref()
    }
    pub fn charge_control(&self) -> Option<&ControlRefId> {
        self.charge_control.as_ref()
    }
    pub fn assurance(&self) -> &Assurance {
        &self.assurance
    }
    pub fn earliest_start(&self) -> Option<Amount> {
        self.earliest_start
    }
    pub fn latest_start(&self) -> Option<Amount> {
        self.latest_start
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PolicyScope {
    Organization,
    Project,
    Task,
    Contract,
}

impl PolicyScope {
    pub fn as_str(&self) -> &'static str {
        match self {
            PolicyScope::Organization => "organization",
            PolicyScope::Project => "project",
            PolicyScope::Task => "task",
            PolicyScope::Contract => "contract",
        }
    }
}

/// One ordered preference key (subscription / lower cost / headroom).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum PreferenceKey {
    Subscription,
    LowerCost,
    GreaterHeadroom,
}

impl PreferenceKey {
    pub fn as_str(&self) -> &'static str {
        match self {
            PreferenceKey::Subscription => "subscription",
            PreferenceKey::LowerCost => "lower_cost",
            PreferenceKey::GreaterHeadroom => "greater_headroom",
        }
    }
}

/// Hard rules of one policy layer. Absent list fields are `None` and add
/// no constraint; a present-but-empty allow list allows nothing.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct HardRules {
    pub(crate) allow: Option<Vec<ResourceId>>,
    pub(crate) deny: Option<Vec<ResourceId>>,
    pub(crate) data_classes: Option<Vec<DataClassId>>,
    pub(crate) regions: Option<Vec<RegionId>>,
    pub(crate) terms: Option<Vec<TermsId>>,
    pub(crate) requires: Capabilities,
    pub(crate) strict_model: bool,
    pub(crate) forbid_metered: bool,
    pub(crate) spend_cap: Option<Amount>,
    pub(crate) require_budget: bool,
    pub(crate) quota_reserve: Option<Amount>,
    pub(crate) earliest_start: Option<Amount>,
    pub(crate) latest_start: Option<Amount>,
}

impl HardRules {
    pub fn allow(&self) -> Option<&[ResourceId]> {
        self.allow.as_deref()
    }
    pub fn deny(&self) -> Option<&[ResourceId]> {
        self.deny.as_deref()
    }
    pub fn data_classes(&self) -> Option<&[DataClassId]> {
        self.data_classes.as_deref()
    }
    pub fn regions(&self) -> Option<&[RegionId]> {
        self.regions.as_deref()
    }
    pub fn terms(&self) -> Option<&[TermsId]> {
        self.terms.as_deref()
    }
    pub fn requires(&self) -> &Capabilities {
        &self.requires
    }
    pub fn strict_model(&self) -> bool {
        self.strict_model
    }
    pub fn forbid_metered(&self) -> bool {
        self.forbid_metered
    }
    pub fn spend_cap(&self) -> Option<Amount> {
        self.spend_cap
    }
    pub fn require_budget(&self) -> bool {
        self.require_budget
    }
    /// Present (including zero) activates the quota check.
    pub fn quota_reserve(&self) -> Option<Amount> {
        self.quota_reserve
    }
    pub fn earliest_start(&self) -> Option<Amount> {
        self.earliest_start
    }
    pub fn latest_start(&self) -> Option<Amount> {
        self.latest_start
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Policy {
    pub(crate) revision: PolicyRevision,
    pub(crate) scope: PolicyScope,
    pub(crate) target: PolicyTargetId,
    pub(crate) hard: HardRules,
    pub(crate) preferences: Vec<PreferenceKey>,
}

impl Policy {
    pub fn revision(&self) -> &PolicyRevision {
        &self.revision
    }
    pub fn scope(&self) -> PolicyScope {
        self.scope
    }
    pub fn target(&self) -> &PolicyTargetId {
        &self.target
    }
    pub fn hard(&self) -> &HardRules {
        &self.hard
    }
    pub fn preferences(&self) -> &[PreferenceKey] {
        &self.preferences
    }
}

/// Money scoped to one currency. Arithmetic across currencies is a
/// unit mismatch, never an implicit conversion.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Money {
    currency: Currency,
    micros: Amount,
}

impl Money {
    pub fn new(currency: Currency, micros: Amount) -> Self {
        Self { currency, micros }
    }
    pub fn currency(&self) -> &Currency {
        &self.currency
    }
    pub fn micros(&self) -> Amount {
        self.micros
    }
    pub fn checked_add(&self, other: &Money) -> Result<Money, ArithmeticError> {
        if self.currency != other.currency {
            return Err(ArithmeticError::UnitMismatch);
        }
        Ok(Money {
            currency: self.currency.clone(),
            micros: self.micros.checked_add(other.micros)?,
        })
    }
    pub fn checked_sub(&self, other: &Money) -> Result<Money, ArithmeticError> {
        if self.currency != other.currency {
            return Err(ArithmeticError::UnitMismatch);
        }
        Ok(Money {
            currency: self.currency.clone(),
            micros: self.micros.checked_sub(other.micros)?,
        })
    }
}

/// A quota amount scoped to one pool, unit and window. Arithmetic
/// across scopes is a unit mismatch.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QuotaAmount {
    pool: PoolId,
    unit: QuotaUnitId,
    window: WindowId,
    value: Amount,
}

impl QuotaAmount {
    pub fn new(pool: PoolId, unit: QuotaUnitId, window: WindowId, value: Amount) -> Self {
        Self {
            pool,
            unit,
            window,
            value,
        }
    }
    pub fn pool(&self) -> &PoolId {
        &self.pool
    }
    pub fn unit(&self) -> &QuotaUnitId {
        &self.unit
    }
    pub fn window(&self) -> &WindowId {
        &self.window
    }
    pub fn value(&self) -> Amount {
        self.value
    }

    fn same_scope(&self, other: &QuotaAmount) -> Result<(), ArithmeticError> {
        if self.pool == other.pool && self.unit == other.unit && self.window == other.window {
            Ok(())
        } else {
            Err(ArithmeticError::UnitMismatch)
        }
    }

    pub fn checked_add(&self, other: &QuotaAmount) -> Result<QuotaAmount, ArithmeticError> {
        self.same_scope(other)?;
        Ok(QuotaAmount {
            pool: self.pool.clone(),
            unit: self.unit.clone(),
            window: self.window.clone(),
            value: self.value.checked_add(other.value)?,
        })
    }

    /// Signed headroom `self - demand` for ranking (checked, i64 range
    /// is safe because both operands are bounded by 2^53-1).
    pub fn headroom(&self, demand: &QuotaAmount) -> Result<i64, ArithmeticError> {
        self.same_scope(demand)?;
        Ok(self.value.get() as i64 - demand.value.get() as i64)
    }
}

/// The exact binding a Selected decision would name, derived from one
/// catalog resource without re-parsing.
#[derive(Debug, Clone, PartialEq)]
pub struct ResourceBinding {
    pub resource: ResourceId,
    pub agent: AgentId,
    pub model: ModelId,
    pub selector: Selector,
    pub provider: ProviderId,
    pub account: AccountId,
    pub profile: ProfileId,
}

/// Policy layers applicable to one account, resolved by scope and
/// target. This is resolution only; composition is issue #5's work.
#[derive(Debug, Clone, Copy)]
pub struct PolicyLayers<'a> {
    pub organization_id: &'a PolicyId,
    pub organization: &'a Policy,
    pub project: Option<(&'a PolicyId, &'a Policy)>,
    pub task: Option<(&'a PolicyId, &'a Policy)>,
    pub contract_id: &'a PolicyId,
    pub contract: &'a Policy,
}

/// Per-resource joined view for issue #6: the resource plus its agent,
/// model, account and provider records and its scoped facts (budget by
/// account, quota by pool, everything else by resource).
pub struct CandidateFacts<'a> {
    pub resource_id: &'a ResourceId,
    pub resource: &'a Resource,
    pub agent: &'a Agent,
    pub model: &'a Model,
    pub provider: &'a Provider,
    pub account: &'a Account,
    pub availability: AvailabilityFact,
    pub discovery: DiscoveryFact,
    pub cost: Fact<Money>,
    pub ceiling: Fact<Money>,
    pub budget: Fact<Money>,
    pub quota: Option<Fact<QuotaAmount>>,
}

/// A validated, normalized Allocist 0.1 snapshot. Obtainable only from
/// [`crate::validate_input`]; the caller's `evaluated_at` is preserved
/// and no clock is ever read.
#[derive(Debug, Clone, PartialEq)]
pub struct ValidatedInput {
    pub(crate) snapshot_id: SnapshotId,
    pub(crate) evaluated_at: Amount,
    pub(crate) catalog_revision: CatalogRevision,
    pub(crate) organization: OrganizationId,
    pub(crate) task: Task,
    pub(crate) manifest: Vec<PolicyId>,
    pub(crate) policies: BTreeMap<PolicyId, Policy>,
    pub(crate) currency: Currency,
    pub(crate) quota_unit: QuotaUnitId,
    pub(crate) window: WindowId,
    pub(crate) pools: Vec<PoolId>,
    pub(crate) state: SnapshotState,
    pub(crate) agents: BTreeMap<AgentId, Agent>,
    pub(crate) models: BTreeMap<ModelId, Model>,
    pub(crate) providers: BTreeMap<ProviderId, Provider>,
    pub(crate) accounts: BTreeMap<AccountId, Account>,
    pub(crate) resources: BTreeMap<ResourceId, Resource>,
}

impl ValidatedInput {
    pub fn snapshot_id(&self) -> &SnapshotId {
        &self.snapshot_id
    }
    /// The caller's evaluation instant; validation never reads a clock.
    pub fn evaluated_at(&self) -> Amount {
        self.evaluated_at
    }
    pub fn catalog_revision(&self) -> &CatalogRevision {
        &self.catalog_revision
    }
    pub fn organization(&self) -> &OrganizationId {
        &self.organization
    }
    pub fn task(&self) -> &Task {
        &self.task
    }
    pub fn manifest(&self) -> &[PolicyId] {
        &self.manifest
    }
    pub fn policies(&self) -> &BTreeMap<PolicyId, Policy> {
        &self.policies
    }
    pub fn currency(&self) -> &Currency {
        &self.currency
    }
    pub fn quota_unit(&self) -> &QuotaUnitId {
        &self.quota_unit
    }
    pub fn window(&self) -> &WindowId {
        &self.window
    }
    pub fn pools(&self) -> &[PoolId] {
        &self.pools
    }
    pub fn has_pool(&self, pool: &PoolId) -> bool {
        self.pools.iter().any(|p| p == pool)
    }
    pub fn state(&self) -> &SnapshotState {
        &self.state
    }
    pub fn agents(&self) -> &BTreeMap<AgentId, Agent> {
        &self.agents
    }
    pub fn models(&self) -> &BTreeMap<ModelId, Model> {
        &self.models
    }
    pub fn providers(&self) -> &BTreeMap<ProviderId, Provider> {
        &self.providers
    }
    pub fn accounts(&self) -> &BTreeMap<AccountId, Account> {
        &self.accounts
    }
    pub fn resources(&self) -> &BTreeMap<ResourceId, Resource> {
        &self.resources
    }

    pub fn agent(&self, id: &AgentId) -> Option<&Agent> {
        self.agents.get(id)
    }
    pub fn model(&self, id: &ModelId) -> Option<&Model> {
        self.models.get(id)
    }
    pub fn provider(&self, id: &ProviderId) -> Option<&Provider> {
        self.providers.get(id)
    }
    pub fn account(&self, id: &AccountId) -> Option<&Account> {
        self.accounts.get(id)
    }
    pub fn resource(&self, id: &ResourceId) -> Option<&Resource> {
        self.resources.get(id)
    }
    pub fn policy(&self, id: &PolicyId) -> Option<&Policy> {
        self.policies.get(id)
    }

    /// `(policy id, revision)` pairs sorted by policy ID, for decision
    /// headers in issue #7.
    pub fn policy_revisions(&self) -> Vec<(&PolicyId, &PolicyRevision)> {
        self.policies
            .iter()
            .map(|(id, p)| (id, &p.revision))
            .collect()
    }

    /// Resource state with absent layers normalized to unknown facts.
    pub fn resource_state(&self, resource: &ResourceId) -> ResourceState {
        match self.state.resources.get(resource) {
            Some(s) => s.clone(),
            None => ResourceState {
                availability: Fact::unknown_absent(),
                discovery: Fact::unknown_absent(),
                cost: Fact::unknown_absent(),
                ceiling: Fact::unknown_absent(),
            },
        }
    }

    /// Budget fact for an account, scoped to the snapshot currency.
    /// A missing entry is an unknown fact.
    pub fn budget_fact(&self, account: &AccountId) -> Fact<Money> {
        let currency = self.currency.clone();
        match self.state.budgets.get(account) {
            Some(f) => f.clone().map_fact(|a| Money::new(currency.clone(), a)),
            None => Fact::unknown_absent(),
        }
    }

    pub fn cost_fact(&self, resource: &ResourceId) -> Fact<Money> {
        let currency = self.currency.clone();
        self.resource_state(resource)
            .cost
            .map_fact(|a| Money::new(currency.clone(), a))
    }

    pub fn ceiling_fact(&self, resource: &ResourceId) -> Fact<Money> {
        let currency = self.currency.clone();
        self.resource_state(resource)
            .ceiling
            .map_fact(|a| Money::new(currency.clone(), a))
    }

    /// Quota fact for a pool, scoped to pool + snapshot unit + window.
    pub fn quota_fact(&self, pool: &PoolId) -> Fact<QuotaAmount> {
        let make = |a: Amount| {
            QuotaAmount::new(
                pool.clone(),
                self.quota_unit.clone(),
                self.window.clone(),
                a,
            )
        };
        match self.state.quotas.get(pool) {
            Some(f) => f.clone().map_fact(make),
            None => Fact::unknown_absent(),
        }
    }

    /// Resolve the validated layers applicable to `account` (issue #5
    /// composes them; no composition happens here).
    pub fn policy_layers_for_account(&self, account: &AccountId) -> Option<PolicyLayers<'_>> {
        let acct = self.accounts.get(account)?;
        let find = |scope: PolicyScope, target: &str| {
            self.policies
                .iter()
                .find(|(_, p)| p.scope == scope && p.target.as_str() == target)
        };
        let (organization_id, organization) =
            find(PolicyScope::Organization, self.organization.as_str())?;
        let project = find(PolicyScope::Project, self.task.project.as_str());
        let task = find(PolicyScope::Task, self.task.id.as_str());
        let contract_id = &acct.contract;
        let contract = self.policies.get(contract_id)?;
        Some(PolicyLayers {
            organization_id,
            organization,
            project,
            task,
            contract_id,
            contract,
        })
    }

    pub fn binding_for(&self, resource: &ResourceId) -> Option<ResourceBinding> {
        let r = self.resources.get(resource)?;
        Some(ResourceBinding {
            resource: resource.clone(),
            agent: r.agent.clone(),
            model: r.model.clone(),
            selector: r.selector.clone(),
            provider: r.provider.clone(),
            account: r.account.clone(),
            profile: r.profile.clone(),
        })
    }

    /// Join one resource to its catalog records and scoped facts for
    /// issue #6, without re-parsing JSON. Shared accounts and pools
    /// resolve to the single stored budget/quota fact.
    pub fn candidate_facts<'a>(
        &'a self,
        resource_id: &'a ResourceId,
    ) -> Option<CandidateFacts<'a>> {
        let resource = self.resources.get(resource_id)?;
        let state = self.resource_state(resource_id);
        Some(CandidateFacts {
            resource_id,
            resource,
            agent: self.agents.get(&resource.agent)?,
            model: self.models.get(&resource.model)?,
            provider: self.providers.get(&resource.provider)?,
            account: self.accounts.get(&resource.account)?,
            availability: state.availability,
            discovery: state.discovery,
            cost: self.cost_fact(resource_id),
            ceiling: self.ceiling_fact(resource_id),
            budget: self.budget_fact(&resource.account),
            quota: resource.pool.as_ref().map(|p| self.quota_fact(p)),
        })
    }
}

// ---------------------------------------------------------------------
// Shared composed-policy and candidate-evaluation types for #5 and #6.
// These are data carriers only: composition (conjoining layers) is #5,
// classification and ranking are #6/#7.  They are published here so both
// consumers build on one agreed shape instead of re-parsing JSON.
// ---------------------------------------------------------------------

/// The conjoined hard constraints for one account context, as #5 will
/// produce them: intersected allow/data-class/region/terms sets, unioned
/// denials and required capabilities, lowest spend cap, highest quota
/// reserve, tightest window, and the concatenated preference order.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ComposedPolicy {
    pub allow: Option<BTreeSet<ResourceId>>,
    pub deny: BTreeSet<ResourceId>,
    pub data_classes: Option<BTreeSet<DataClassId>>,
    pub regions: Option<BTreeSet<RegionId>>,
    pub terms: Option<BTreeSet<TermsId>>,
    pub required_capabilities: Capabilities,
    pub strict_model: bool,
    pub forbid_metered: bool,
    pub spend_cap: Option<Amount>,
    pub require_budget: bool,
    pub quota_reserve: Option<Amount>,
    pub earliest_start: Option<Amount>,
    pub latest_start: Option<Amount>,
    pub preferences: Vec<PreferenceKey>,
    /// Contributing layer revisions, keyed by policy ID.
    pub contributing: BTreeMap<PolicyId, PolicyRevision>,
}

/// Evidence metric names examined for a candidate (decision schema).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Metric {
    Availability,
    Discovery,
    Ceiling,
    Cost,
    Budget,
    Quota,
}

impl Metric {
    pub fn as_str(&self) -> &'static str {
        match self {
            Metric::Availability => "availability",
            Metric::Discovery => "discovery",
            Metric::Ceiling => "ceiling",
            Metric::Cost => "cost",
            Metric::Budget => "budget",
            Metric::Quota => "quota",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ExclusionCode {
    ContractDenied,
    CapabilityMissing,
    ModelMismatch,
    SelectionUnsupported,
    AssuranceInsufficient,
    WindowEmpty,
    DeadlineReached,
    Disabled,
    MeteredDenied,
    ChargeUnsupported,
    CapExceeded,
    QuotaUnsupported,
}

impl ExclusionCode {
    pub fn as_str(&self) -> &'static str {
        match self {
            ExclusionCode::ContractDenied => "CONTRACT_DENIED",
            ExclusionCode::CapabilityMissing => "CAPABILITY_MISSING",
            ExclusionCode::ModelMismatch => "MODEL_MISMATCH",
            ExclusionCode::SelectionUnsupported => "SELECTION_UNSUPPORTED",
            ExclusionCode::AssuranceInsufficient => "ASSURANCE_INSUFFICIENT",
            ExclusionCode::WindowEmpty => "WINDOW_EMPTY",
            ExclusionCode::DeadlineReached => "DEADLINE_REACHED",
            ExclusionCode::Disabled => "DISABLED",
            ExclusionCode::MeteredDenied => "METERED_DENIED",
            ExclusionCode::ChargeUnsupported => "CHARGE_UNSUPPORTED",
            ExclusionCode::CapExceeded => "CAP_EXCEEDED",
            ExclusionCode::QuotaUnsupported => "QUOTA_UNSUPPORTED",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum BlockerCode {
    DiscoveryUnknown,
    ModelAbsent,
    TooEarly,
    Busy,
    AvailabilityUnknown,
    CeilingUnknown,
    BudgetUnknown,
    BudgetLow,
    QuotaUnknown,
    QuotaLow,
}

impl BlockerCode {
    pub fn as_str(&self) -> &'static str {
        match self {
            BlockerCode::DiscoveryUnknown => "DISCOVERY_UNKNOWN",
            BlockerCode::ModelAbsent => "MODEL_ABSENT",
            BlockerCode::TooEarly => "TOO_EARLY",
            BlockerCode::Busy => "BUSY",
            BlockerCode::AvailabilityUnknown => "AVAILABILITY_UNKNOWN",
            BlockerCode::CeilingUnknown => "CEILING_UNKNOWN",
            BlockerCode::BudgetUnknown => "BUDGET_UNKNOWN",
            BlockerCode::BudgetLow => "BUDGET_LOW",
            BlockerCode::QuotaUnknown => "QUOTA_UNKNOWN",
            BlockerCode::QuotaLow => "QUOTA_LOW",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ReasonCode {
    Exclusion(ExclusionCode),
    Blocker(BlockerCode),
}

impl ReasonCode {
    pub fn as_str(&self) -> &'static str {
        match self {
            ReasonCode::Exclusion(c) => c.as_str(),
            ReasonCode::Blocker(c) => c.as_str(),
        }
    }
}

/// One reason for a candidate's dominant disposition: the responsible
/// policy for a policy rule, the metric for a fact-based reason, both
/// omitted for intrinsic checks.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EvaluationReason {
    pub code: ReasonCode,
    pub policy: Option<PolicyId>,
    pub metric: Option<Metric>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RankQuality {
    Static,
    Observed,
    Estimated,
    Unknown,
}

impl RankQuality {
    pub fn as_str(&self) -> &'static str {
        match self {
            RankQuality::Static => "static",
            RankQuality::Observed => "observed",
            RankQuality::Estimated => "estimated",
            RankQuality::Unknown => "unknown",
        }
    }
}

/// One rank component for an eligible candidate. `value` is omitted
/// for unknown quality and present otherwise (enforced by #6/#7).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RankContribution {
    pub key: PreferenceKey,
    pub quality: RankQuality,
    pub value: Option<i64>,
}

/// Per-candidate evaluation record for #6/#7: disposition, dominant
/// reasons, examined evidence metrics and (eligible only) rank parts.
#[derive(Debug, Clone, PartialEq)]
pub struct CandidateEvaluation {
    pub resource: ResourceId,
    pub evidence: BTreeSet<Metric>,
    pub disposition: CandidateDisposition,
    pub reasons: Vec<EvaluationReason>,
    /// For blocked candidates: the maximum of all known future
    /// blocker times, present only when *every* blocker has a time.
    /// Issue #7 filters this hint against the candidate's cutoff and
    /// takes the minimum across blocked candidates. `None` for
    /// eligible/excluded candidates and when any blocker is untimed —
    /// a hint is never invented from missing evidence.
    pub recheck_hint: Option<Amount>,
    pub rank: Vec<RankContribution>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CandidateDisposition {
    Eligible,
    Blocked,
    Excluded,
}

impl CandidateDisposition {
    pub fn as_str(&self) -> &'static str {
        match self {
            CandidateDisposition::Eligible => "eligible",
            CandidateDisposition::Blocked => "blocked",
            CandidateDisposition::Excluded => "excluded",
        }
    }
}

/// Replay header echoed into every decision (issue #7).
#[derive(Debug, Clone, PartialEq)]
pub struct RoutingHeader {
    pub snapshot_id: SnapshotId,
    pub evaluated_at: Amount,
    pub catalog_revision: CatalogRevision,
    pub task_id: TaskId,
    pub policy_revisions: BTreeMap<PolicyId, PolicyRevision>,
}

/// One code of a Rejected outcome's reason union. `NoResources` is
/// the outcome-only code for an empty catalog and never appears as a
/// per-candidate reason.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum RejectedReason {
    NoResources,
    Exclusion(ExclusionCode),
}

impl RejectedReason {
    pub fn as_str(&self) -> &'static str {
        match self {
            RejectedReason::NoResources => "NO_RESOURCES",
            RejectedReason::Exclusion(c) => c.as_str(),
        }
    }
}

/// The single routing outcome. Only `Selected` carries a binding.
#[derive(Debug, Clone, PartialEq)]
pub enum RoutingOutcome {
    Selected {
        binding: ResourceBinding,
    },
    Deferred {
        blocked: Vec<ResourceId>,
        recheck_at: Option<Amount>,
    },
    Rejected {
        reasons: Vec<RejectedReason>,
    },
}

/// A complete, deterministic routing decision for one validated
/// snapshot: replay header, every candidate's evaluation sorted by
/// resource ID, and exactly one outcome. Produced by
/// [`crate::routing::route`] (issue #7) and serializable to the
/// canonical decision JSON consumed by issue #8.
#[derive(Debug, Clone, PartialEq)]
pub struct RoutingDecision {
    pub header: RoutingHeader,
    pub evaluations: Vec<CandidateEvaluation>,
    pub outcome: RoutingOutcome,
}
