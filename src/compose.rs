//! Policy composition (issue #5): conjoin the applicable layers of a
//! validated snapshot into one typed [`ComposedPolicy`] per account.
//!
//! Applicable layers are exactly the organization policy, the project
//! policy targeting this task's project (if any), the task policy
//! targeting this task (if any), and the contract policy of the given
//! account. Another account's contract layer is never mixed in.
//!
//! Composition rules (frozen in docs/policy.md):
//!
//! - Allow lists, data classes, regions and terms **intersect**.
//!   An absent list adds no constraint; a present empty list allows
//!   nothing. Denials **union**.
//! - Required-capability booleans and the flags `strict_model`,
//!   `forbid_metered`, `require_budget` combine by logical OR; the
//!   context-token requirement takes the maximum. Task requirements
//!   are unioned into the required capabilities with no policy
//!   provenance.
//! - `spend_cap` takes the minimum, `quota_reserve` the maximum
//!   (absent stays absent; a present zero is preserved and still
//!   activates the later quota check), `earliest_start` the maximum,
//!   and the exclusive `latest_start` the minimum.
//! - Preferences concatenate organization, then project, then task,
//!   keeping the first occurrence of each key. Contract policies
//!   carry no preferences (the validator forbids them) and never
//!   contribute. Preferences never affect hard constraints.
//! - Contradictory composed constraints (for example an empty
//!   intersection, or earliest >= latest) are valid results: they are
//!   left for candidate classification (#6), not rejected here.
//!
//! # Provenance for reason attribution (#6)
//!
//! [`ComposedProvenance`] records, per constraint, which layer is
//! responsible. When several layers bind **equally** (they attain the
//! same tightest value, exclude the same value, or set the same flag),
//! the smallest policy ID among those attaining layers is recorded.
//! It is *not* simply the smallest policy ID overall: a layer that
//! does not bind the constraint is never named. Intrinsic checks
//! (task requirements, resource facts) have no policy provenance and
//! #6 omits the policy field for them, per the contract.

use crate::ids::{AccountId, Amount, DataClassId, PolicyId, RegionId, ResourceId, TermsId};
use crate::model::{Capabilities, ComposedPolicy, HardRules, Policy, PolicyScope, ValidatedInput};
use std::collections::{BTreeMap, BTreeSet};

/// Which policy layer each composed required capability came from.
/// `context_tokens` names a layer attaining the maximum requirement.
/// A requirement sourced only from the task has `None` here.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CapabilityProvenance {
    pub workspace_write: Option<PolicyId>,
    pub tool_use: Option<PolicyId>,
    pub exact_selection: Option<PolicyId>,
    pub context_tokens: Option<PolicyId>,
}

/// Responsible layer per constraint. For set-valued constraints the
/// map is keyed by an excluded/denied value and names the smallest
/// attaining policy ID; scalar fields name a layer attaining the
/// composed (tightest) value, choosing the smallest ID on ties.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ComposedProvenance {
    /// Resource excluded by the allow intersection -> responsible policy.
    pub allow: BTreeMap<ResourceId, PolicyId>,
    /// Denied resource -> smallest denying policy.
    pub deny: BTreeMap<ResourceId, PolicyId>,
    /// Data class excluded by intersection -> responsible policy.
    pub data_classes: BTreeMap<DataClassId, PolicyId>,
    /// Region excluded by intersection -> responsible policy.
    pub regions: BTreeMap<RegionId, PolicyId>,
    /// Terms excluded by intersection -> responsible policy.
    pub terms: BTreeMap<TermsId, PolicyId>,
    pub required: CapabilityProvenance,
    pub strict_model: Option<PolicyId>,
    pub forbid_metered: Option<PolicyId>,
    pub spend_cap: Option<PolicyId>,
    pub require_budget: Option<PolicyId>,
    pub quota_reserve: Option<PolicyId>,
    pub earliest_start: Option<PolicyId>,
    pub latest_start: Option<PolicyId>,
}

/// The composed policy for one account together with its provenance
/// and contributing layers in organization/project/task/contract
/// order. This is the value issue #6 consumes.
#[derive(Debug, Clone, PartialEq)]
pub struct ComposedAccountPolicy {
    pub policy: ComposedPolicy,
    pub provenance: ComposedProvenance,
    /// `(policy id, scope)` for every contributing layer, in
    /// organization, project, task, contract order.
    pub layers: Vec<(PolicyId, PolicyScope)>,
}

impl ComposedAccountPolicy {
    /// Smallest policy denying `resource`, if any.
    pub fn deny_policy(&self, resource: &ResourceId) -> Option<&PolicyId> {
        self.provenance.deny.get(resource)
    }
    /// Policy responsible for excluding `resource` via allow lists.
    pub fn allow_policy(&self, resource: &ResourceId) -> Option<&PolicyId> {
        self.provenance.allow.get(resource)
    }
}

type Layer<'a> = (&'a PolicyId, &'a Policy);

fn intersect_set<T: Clone + Ord>(current: &mut Option<BTreeSet<T>>, present: &[T]) {
    let set: BTreeSet<T> = present.iter().cloned().collect();
    match current {
        None => *current = Some(set),
        Some(cur) => *cur = cur.intersection(&set).cloned().collect(),
    }
}

/// Smallest policy ID among layers satisfying `pred`.
fn smallest_layer<'a>(layers: &[Layer<'a>], pred: impl Fn(&HardRules) -> bool) -> Option<PolicyId> {
    layers
        .iter()
        .filter(|(_, p)| pred(&p.hard))
        .map(|(id, _)| (*id).clone())
        .min()
}

fn smallest_attaining_amount<'a>(
    layers: &[Layer<'a>],
    value: impl Fn(&HardRules) -> Option<Amount>,
    target: Amount,
) -> Option<PolicyId> {
    smallest_layer(layers, |h| value(h) == Some(target))
}

/// Compose the applicable layers for `account` from a validated input.
///
/// Returns `None` only when the account (or a layer the validator
/// guaranteed) cannot be resolved; validated snapshots always resolve.
pub fn compose_policy_for_account(
    input: &ValidatedInput,
    account: &AccountId,
) -> Option<ComposedAccountPolicy> {
    let layers_ref = input.policy_layers_for_account(account)?;
    let mut layers: Vec<Layer<'_>> = vec![(layers_ref.organization_id, layers_ref.organization)];
    if let Some((id, p)) = layers_ref.project {
        layers.push((id, p));
    }
    if let Some((id, p)) = layers_ref.task {
        layers.push((id, p));
    }
    layers.push((layers_ref.contract_id, layers_ref.contract));

    let mut composed = ComposedPolicy::default();
    let mut provenance = ComposedProvenance::default();

    for (id, policy) in &layers {
        composed
            .contributing
            .insert((*id).clone(), policy.revision.clone());
        let hard = &policy.hard;
        if let Some(allow) = &hard.allow {
            intersect_set(&mut composed.allow, allow);
        }
        if let Some(deny) = &hard.deny {
            composed.deny.extend(deny.iter().cloned());
        }
        if let Some(values) = &hard.data_classes {
            intersect_set(&mut composed.data_classes, values);
        }
        if let Some(values) = &hard.regions {
            intersect_set(&mut composed.regions, values);
        }
        if let Some(values) = &hard.terms {
            intersect_set(&mut composed.terms, values);
        }
        // Preferences: organization, project, task only; first wins.
        if policy.scope != PolicyScope::Contract {
            for pref in &policy.preferences {
                if !composed.preferences.contains(pref) {
                    composed.preferences.push(*pref);
                }
            }
        }
    }

    // Required capabilities: policy layers plus the task itself.
    let mut required = Capabilities::default();
    for (_, policy) in &layers {
        let req = &policy.hard.requires;
        required.workspace_write |= req.workspace_write;
        required.tool_use |= req.tool_use;
        required.exact_selection |= req.exact_selection;
        required.context_tokens = required.context_tokens.max(req.context_tokens);
    }
    let task_req = input.task().requires();
    required.workspace_write |= task_req.workspace_write;
    required.tool_use |= task_req.tool_use;
    required.exact_selection |= task_req.exact_selection;
    required.context_tokens = required.context_tokens.max(task_req.context_tokens);
    composed.required_capabilities = required;

    composed.strict_model = layers.iter().any(|(_, p)| p.hard.strict_model);
    composed.forbid_metered = layers.iter().any(|(_, p)| p.hard.forbid_metered);
    composed.require_budget = layers.iter().any(|(_, p)| p.hard.require_budget);
    composed.spend_cap = layers.iter().filter_map(|(_, p)| p.hard.spend_cap).min();
    composed.quota_reserve = layers
        .iter()
        .filter_map(|(_, p)| p.hard.quota_reserve)
        .max();
    composed.earliest_start = layers
        .iter()
        .filter_map(|(_, p)| p.hard.earliest_start)
        .max();
    composed.latest_start = layers.iter().filter_map(|(_, p)| p.hard.latest_start).min();

    // --- provenance ---------------------------------------------------
    // Allow/deny attribution over the catalog's resource universe.
    for rid in input.resources().keys() {
        if let Some(allow) = &composed.allow {
            if !allow.contains(rid) {
                if let Some(pid) = smallest_layer(&layers, |h| {
                    h.allow.as_ref().is_some_and(|a| !a.contains(rid))
                }) {
                    provenance.allow.insert(rid.clone(), pid);
                }
            }
        }
        if composed.deny.contains(rid) {
            if let Some(pid) = smallest_layer(&layers, |h| {
                h.deny.as_ref().is_some_and(|d| d.contains(rid))
            }) {
                provenance.deny.insert(rid.clone(), pid);
            }
        }
    }
    // Set-valued provenance over the universe of mentioned values.
    {
        let mut universe: BTreeSet<DataClassId> = BTreeSet::new();
        universe.insert(input.task().data_class().clone());
        for (_, p) in &layers {
            if let Some(values) = &p.hard.data_classes {
                universe.extend(values.iter().cloned());
            }
        }
        for r in input.resources().values() {
            universe.extend(r.data_classes().iter().cloned());
        }
        if let Some(allowed) = &composed.data_classes {
            for value in &universe {
                if !allowed.contains(value) {
                    if let Some(pid) = smallest_layer(&layers, |h| {
                        h.data_classes.as_ref().is_some_and(|a| !a.contains(value))
                    }) {
                        provenance.data_classes.insert(value.clone(), pid);
                    }
                }
            }
        }
    }
    {
        let mut universe: BTreeSet<RegionId> = BTreeSet::new();
        for (_, p) in &layers {
            if let Some(values) = &p.hard.regions {
                universe.extend(values.iter().cloned());
            }
        }
        for r in input.resources().values() {
            universe.insert(r.region().clone());
        }
        if let Some(allowed) = &composed.regions {
            for value in &universe {
                if !allowed.contains(value) {
                    if let Some(pid) = smallest_layer(&layers, |h| {
                        h.regions.as_ref().is_some_and(|a| !a.contains(value))
                    }) {
                        provenance.regions.insert(value.clone(), pid);
                    }
                }
            }
        }
    }
    {
        let mut universe: BTreeSet<TermsId> = BTreeSet::new();
        for (_, p) in &layers {
            if let Some(values) = &p.hard.terms {
                universe.extend(values.iter().cloned());
            }
        }
        for r in input.resources().values() {
            universe.insert(r.terms().clone());
        }
        if let Some(allowed) = &composed.terms {
            for value in &universe {
                if !allowed.contains(value) {
                    if let Some(pid) = smallest_layer(&layers, |h| {
                        h.terms.as_ref().is_some_and(|a| !a.contains(value))
                    }) {
                        provenance.terms.insert(value.clone(), pid);
                    }
                }
            }
        }
    }

    provenance.required.workspace_write = smallest_layer(&layers, |h| {
        h.requires.workspace_write && composed.required_capabilities.workspace_write
    });
    provenance.required.tool_use = smallest_layer(&layers, |h| {
        h.requires.tool_use && composed.required_capabilities.tool_use
    });
    provenance.required.exact_selection = smallest_layer(&layers, |h| {
        h.requires.exact_selection && composed.required_capabilities.exact_selection
    });
    if composed.required_capabilities.context_tokens > Amount::ZERO {
        let target = composed.required_capabilities.context_tokens;
        provenance.required.context_tokens =
            smallest_attaining_amount(&layers, |h| Some(h.requires.context_tokens), target);
    }

    provenance.strict_model = smallest_layer(&layers, |h| h.strict_model && composed.strict_model);
    provenance.forbid_metered =
        smallest_layer(&layers, |h| h.forbid_metered && composed.forbid_metered);
    provenance.require_budget =
        smallest_layer(&layers, |h| h.require_budget && composed.require_budget);
    if let Some(cap) = composed.spend_cap {
        provenance.spend_cap = smallest_attaining_amount(&layers, |h| h.spend_cap, cap);
    }
    if let Some(reserve) = composed.quota_reserve {
        provenance.quota_reserve = smallest_attaining_amount(&layers, |h| h.quota_reserve, reserve);
    }
    if let Some(earliest) = composed.earliest_start {
        provenance.earliest_start =
            smallest_attaining_amount(&layers, |h| h.earliest_start, earliest);
    }
    if let Some(latest) = composed.latest_start {
        provenance.latest_start = smallest_attaining_amount(&layers, |h| h.latest_start, latest);
    }

    Some(ComposedAccountPolicy {
        policy: composed,
        provenance,
        layers: layers
            .iter()
            .map(|(id, p)| ((*id).clone(), p.scope))
            .collect(),
    })
}

impl ValidatedInput {
    /// Compose the applicable policy layers for `account` (issue #5).
    /// See the [`crate::compose`] module documentation for the rules.
    pub fn compose_for_account(&self, account: &AccountId) -> Option<ComposedAccountPolicy> {
        compose_policy_for_account(self, account)
    }
}
