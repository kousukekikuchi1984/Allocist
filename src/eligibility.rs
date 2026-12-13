//! Candidate eligibility classification (issue #6).
//!
//! For each catalog resource this module emits exactly one
//! [`CandidateEvaluation`]: `Excluded` when any permanent exclusion
//! applies (exclusions dominate temporary blockers), else `Blocked`
//! when any temporary blocker applies, else `Eligible`. Only reasons
//! for the dominant disposition are emitted, one per code, sorted by
//! code, policy ID and metric. Ranking and winner selection are
//! issue #7 and deliberately do not happen here (`rank` stays empty).
//!
//! Rules follow docs/policy.md and contracts/v0.1/README.md:
//!
//! - Security/contract, capability, logical-model and strict-identity
//!   failures exclude. A request-only selection acknowledgement never
//!   proves the effective model; under `strict_model` only an enforced
//!   assurance passes.
//! - Fresh *observed* discovery in the bound profile/adapter context
//!   is required for every binding. A fresh unsupported report
//!   excludes; absence from a complete snapshot blocks as
//!   `MODEL_ABSENT`; absence from a truncated snapshot, estimated or
//!   stale discovery block as `DISCOVERY_UNKNOWN`.
//! - Only observed facts prove mandatory conditions: estimates never
//!   establish availability, discovery, a charge ceiling, a budget or
//!   a quota. Expiry equality is stale (validation normalized it).
//! - Monetary checks run only when a spend cap or `require_budget` is
//!   composed. No charge control is a permanent exclusion; a
//!   configured control with a temporarily missing/unobserved reading
//!   blocks (`CEILING_UNKNOWN`/`BUDGET_UNKNOWN`). An observed ceiling
//!   above the cap excludes (`CAP_EXCEEDED`); above an observed
//!   remaining budget blocks (`BUDGET_LOW`).
//! - Quota checks run only when a quota reserve is composed
//!   (including zero) and then require the task demand. No pool
//!   excludes (`QUOTA_UNSUPPORTED`); an unobserved quota blocks; an
//!   observed quota below demand + reserve blocks (`QUOTA_LOW`),
//!   with equality passing. Optional quota is never examined for
//!   eligibility, so unknown optional quota cannot drop a candidate.
//! - Shared pools and accounts are read, never consumed: evaluating
//!   one candidate does not spend another candidate's balance.
//! - Preferences never change eligibility: they only add examined
//!   metrics (`cost`/`quota`) to the evidence set for #7 ranking.

use crate::compose::ComposedAccountPolicy;
use crate::ids::{Amount, PolicyId, ResourceId};
use crate::model::{
    Availability, BlockerCode, CandidateDisposition, CandidateEvaluation, EvaluationReason,
    ExclusionCode, Fact, FactKind, Metric, Plan, ReasonCode, ValidatedInput,
};
use std::collections::{BTreeMap, BTreeSet};

/// Candidate reasons collected for one disposition, keeping a single
/// deterministic representative per code: prefer a policy-attributed
/// reason, then the smallest policy ID, then the smallest metric.
#[derive(Default)]
struct ReasonBag {
    by_code: BTreeMap<&'static str, EvaluationReason>,
}

impl ReasonBag {
    fn add(&mut self, reason: EvaluationReason) {
        let key = reason.code.as_str();
        match self.by_code.get(key) {
            None => {
                self.by_code.insert(key, reason);
            }
            Some(existing) => {
                let rank = |r: &EvaluationReason| {
                    (
                        r.policy.is_none(),
                        r.policy.as_ref().map(|p| p.as_str().to_owned()),
                        r.metric.map(|m| m.as_str().to_owned()),
                    )
                };
                if rank(&reason) < rank(existing) {
                    self.by_code.insert(key, reason);
                }
            }
        }
    }

    fn is_empty(&self) -> bool {
        self.by_code.is_empty()
    }

    fn into_sorted(self) -> Vec<EvaluationReason> {
        let mut reasons: Vec<EvaluationReason> = self.by_code.into_values().collect();
        reasons.sort_by(|a, b| {
            (a.code.as_str(), policy_str(a), metric_str(a)).cmp(&(
                b.code.as_str(),
                policy_str(b),
                metric_str(b),
            ))
        });
        reasons
    }
}

fn policy_str(r: &EvaluationReason) -> &str {
    r.policy.as_ref().map(|p| p.as_str()).unwrap_or("")
}
fn metric_str(r: &EvaluationReason) -> &str {
    r.metric.map(|m| m.as_str()).unwrap_or("")
}

fn exclusion(
    bag: &mut ReasonBag,
    code: ExclusionCode,
    policy: Option<PolicyId>,
    metric: Option<Metric>,
) {
    bag.add(EvaluationReason {
        code: ReasonCode::Exclusion(code),
        policy,
        metric,
    });
}

fn blocker(
    bag: &mut ReasonBag,
    code: BlockerCode,
    metric: Option<Metric>,
    time: Option<Amount>,
    times: &mut BTreeMap<&'static str, Option<Amount>>,
) {
    // The blocker code determines the metric in every case emitted
    // here; `metric` is recorded on the reason itself.
    times.insert(code.as_str(), time);
    bag.add(EvaluationReason {
        code: ReasonCode::Blocker(code),
        policy: None,
        metric,
    });
}

fn policy_clone(p: Option<&PolicyId>) -> Option<PolicyId> {
    p.cloned()
}

/// Classify one resource against a composed policy for its account.
///
/// `composed` normally comes from
/// [`ValidatedInput::compose_for_account`]; a hand-built typed fixture
/// of the same type is also accepted (composition is not redone here).
/// Returns `None` when the resource is not in the catalog.
pub fn classify_candidate(
    input: &ValidatedInput,
    composed: &ComposedAccountPolicy,
    resource_id: &ResourceId,
) -> Option<CandidateEvaluation> {
    let facts = input.candidate_facts(resource_id)?;
    let resource = facts.resource;
    let account = facts.account;
    let task = input.task();
    let evaluated_at = input.evaluated_at();
    let policy = &composed.policy;
    let prov = &composed.provenance;

    let mut exclusions = ReasonBag::default();
    let mut blockers = ReasonBag::default();
    let mut blocker_times: BTreeMap<&'static str, Option<Amount>> = BTreeMap::new();

    // Evidence actually examined (including missing readings).
    let mut evidence: BTreeSet<Metric> = BTreeSet::from([Metric::Availability, Metric::Discovery]);
    let monetary_active = policy.spend_cap.is_some() || policy.require_budget;
    if monetary_active {
        evidence.insert(Metric::Ceiling);
        if policy.require_budget {
            evidence.insert(Metric::Budget);
        }
    }
    if policy.quota_reserve.is_some() {
        evidence.insert(Metric::Quota);
    }
    if policy
        .preferences
        .contains(&crate::model::PreferenceKey::LowerCost)
    {
        evidence.insert(Metric::Cost);
    }
    if policy
        .preferences
        .contains(&crate::model::PreferenceKey::GreaterHeadroom)
    {
        evidence.insert(Metric::Quota);
    }

    // --- security and contract -------------------------------------
    if let Some(allow) = &policy.allow {
        if !allow.contains(resource_id) {
            exclusion(
                &mut exclusions,
                ExclusionCode::ContractDenied,
                policy_clone(prov.allow.get(resource_id)),
                None,
            );
        }
    }
    if policy.deny.contains(resource_id) {
        exclusion(
            &mut exclusions,
            ExclusionCode::ContractDenied,
            policy_clone(prov.deny.get(resource_id)),
            None,
        );
    }
    if let Some(classes) = &policy.data_classes {
        if !classes.contains(task.data_class()) {
            exclusion(
                &mut exclusions,
                ExclusionCode::ContractDenied,
                policy_clone(prov.data_classes.get(task.data_class())),
                None,
            );
        }
    }
    if !resource.data_classes().contains(task.data_class()) {
        exclusion(&mut exclusions, ExclusionCode::ContractDenied, None, None);
    }
    if let Some(regions) = &policy.regions {
        if !regions.contains(resource.region()) {
            exclusion(
                &mut exclusions,
                ExclusionCode::ContractDenied,
                policy_clone(prov.regions.get(resource.region())),
                None,
            );
        }
    }
    if let Some(terms) = &policy.terms {
        if !terms.contains(resource.terms()) {
            exclusion(
                &mut exclusions,
                ExclusionCode::ContractDenied,
                policy_clone(prov.terms.get(resource.terms())),
                None,
            );
        }
    }
    if !account.projects().contains(task.project()) {
        exclusion(&mut exclusions, ExclusionCode::ContractDenied, None, None);
    }

    // --- capability and identity -------------------------------------
    let required = &policy.required_capabilities;
    if !resource.capabilities().satisfies(required) {
        let caps = resource.capabilities();
        let mut attributed: Vec<PolicyId> = Vec::new();
        let mut consider = |cond: bool, policy_id: &Option<PolicyId>| {
            if cond {
                if let Some(p) = policy_id {
                    attributed.push(p.clone());
                }
            }
        };
        consider(
            required.workspace_write && !caps.workspace_write,
            &prov.required.workspace_write,
        );
        consider(required.tool_use && !caps.tool_use, &prov.required.tool_use);
        consider(
            required.exact_selection && !caps.exact_selection,
            &prov.required.exact_selection,
        );
        consider(
            caps.context_tokens < required.context_tokens,
            &prov.required.context_tokens,
        );
        attributed.sort();
        exclusion(
            &mut exclusions,
            ExclusionCode::CapabilityMissing,
            attributed.into_iter().next(),
            None,
        );
    }
    if let Some(wanted) = task.model() {
        if resource.model() != wanted {
            exclusion(&mut exclusions, ExclusionCode::ModelMismatch, None, None);
        }
    }
    if policy.strict_model && !resource.assurance().is_enforced() {
        exclusion(
            &mut exclusions,
            ExclusionCode::AssuranceInsufficient,
            prov.strict_model.clone(),
            None,
        );
    }

    // --- start window --------------------------------------------------
    let earliest = [
        task.earliest_start(),
        resource.earliest_start(),
        policy.earliest_start,
    ]
    .into_iter()
    .flatten()
    .max();
    let latest = [
        task.latest_start(),
        resource.latest_start(),
        policy.latest_start,
    ]
    .into_iter()
    .flatten()
    .min();
    let window_policy =
        |bound: Option<Amount>, composed_bound: Option<Amount>, pid: &Option<PolicyId>| {
            if bound.is_some() && bound == composed_bound {
                pid.clone()
            } else {
                None
            }
        };
    if let (Some(e), Some(l)) = (earliest, latest) {
        if e >= l {
            let pid = window_policy(earliest, policy.earliest_start, &prov.earliest_start)
                .or_else(|| window_policy(latest, policy.latest_start, &prov.latest_start));
            exclusion(&mut exclusions, ExclusionCode::WindowEmpty, pid, None);
        }
    }
    if !exclusions
        .by_code
        .contains_key(ExclusionCode::WindowEmpty.as_str())
    {
        if latest.is_some_and(|l| evaluated_at >= l) {
            let pid = window_policy(latest, policy.latest_start, &prov.latest_start);
            exclusion(&mut exclusions, ExclusionCode::DeadlineReached, pid, None);
        } else if let Some(e) = earliest {
            if evaluated_at < e {
                blocker(
                    &mut blockers,
                    BlockerCode::TooEarly,
                    None,
                    Some(e),
                    &mut blocker_times,
                );
            }
        }
    }

    // --- availability ----------------------------------------------------
    match &facts.availability {
        Fact::Observed { value, .. } => match value {
            Availability::Ready => {}
            Availability::Disabled => exclusion(
                &mut exclusions,
                ExclusionCode::Disabled,
                None,
                Some(Metric::Availability),
            ),
            Availability::Busy { next_check } => {
                let time = next_check.filter(|t| *t > evaluated_at);
                blocker(
                    &mut blockers,
                    BlockerCode::Busy,
                    Some(Metric::Availability),
                    time,
                    &mut blocker_times,
                );
            }
        },
        _ => blocker(
            &mut blockers,
            BlockerCode::AvailabilityUnknown,
            Some(Metric::Availability),
            None,
            &mut blocker_times,
        ),
    }

    // --- discovery ---------------------------------------------------------
    match &facts.discovery {
        Fact::Observed { value: d, .. } => {
            if !d.selection_supported() {
                exclusion(
                    &mut exclusions,
                    ExclusionCode::SelectionUnsupported,
                    None,
                    Some(Metric::Discovery),
                );
            } else if d.advertises(resource.selector()) {
                // Fresh positive discovery in the bound context.
            } else if d.complete() {
                blocker(
                    &mut blockers,
                    BlockerCode::ModelAbsent,
                    Some(Metric::Discovery),
                    None,
                    &mut blocker_times,
                );
            } else {
                blocker(
                    &mut blockers,
                    BlockerCode::DiscoveryUnknown,
                    Some(Metric::Discovery),
                    None,
                    &mut blocker_times,
                );
            }
        }
        _ => blocker(
            &mut blockers,
            BlockerCode::DiscoveryUnknown,
            Some(Metric::Discovery),
            None,
            &mut blocker_times,
        ),
    }

    // --- metering and money ------------------------------------------------
    if policy.forbid_metered && account.plan() == Plan::Metered {
        exclusion(
            &mut exclusions,
            ExclusionCode::MeteredDenied,
            prov.forbid_metered.clone(),
            None,
        );
    }
    if monetary_active {
        if resource.charge_control().is_none() {
            let pid = prov
                .spend_cap
                .clone()
                .or_else(|| prov.require_budget.clone());
            exclusion(
                &mut exclusions,
                ExclusionCode::ChargeUnsupported,
                pid,
                Some(Metric::Ceiling),
            );
        } else {
            match facts.ceiling.kind() {
                FactKind::Observed => {
                    let ceiling = facts.ceiling.value().expect("observed money");
                    if let Some(cap) = policy.spend_cap {
                        if ceiling.micros() > cap {
                            exclusion(
                                &mut exclusions,
                                ExclusionCode::CapExceeded,
                                prov.spend_cap.clone(),
                                Some(Metric::Ceiling),
                            );
                        } else if policy.require_budget {
                            check_budget(
                                &facts,
                                ceiling.micros(),
                                &mut blockers,
                                &mut blocker_times,
                            );
                        }
                    } else if policy.require_budget {
                        check_budget(&facts, ceiling.micros(), &mut blockers, &mut blocker_times);
                    }
                }
                _ => blocker(
                    &mut blockers,
                    BlockerCode::CeilingUnknown,
                    Some(Metric::Ceiling),
                    None,
                    &mut blocker_times,
                ),
            }
        }
    }

    // --- quota ---------------------------------------------------------------
    if let Some(reserve) = policy.quota_reserve {
        match resource.pool() {
            None => exclusion(
                &mut exclusions,
                ExclusionCode::QuotaUnsupported,
                prov.quota_reserve.clone(),
                Some(Metric::Quota),
            ),
            Some(pool) => {
                let quota_fact = input.quota_fact(pool);
                match quota_fact.kind() {
                    FactKind::Observed => {
                        let available = quota_fact.value().expect("observed quota").value();
                        let total = task.demand().and_then(|d| d.checked_add(reserve).ok());
                        match total {
                            Some(total) if available >= total => {}
                            Some(_) => blocker(
                                &mut blockers,
                                BlockerCode::QuotaLow,
                                Some(Metric::Quota),
                                None,
                                &mut blocker_times,
                            ),
                            None => blocker(
                                &mut blockers,
                                BlockerCode::QuotaUnknown,
                                Some(Metric::Quota),
                                None,
                                &mut blocker_times,
                            ),
                        }
                    }
                    _ => blocker(
                        &mut blockers,
                        BlockerCode::QuotaUnknown,
                        Some(Metric::Quota),
                        None,
                        &mut blocker_times,
                    ),
                }
            }
        }
    }

    // --- disposition ---------------------------------------------------------
    let (disposition, reasons, recheck_hint) = if !exclusions.is_empty() {
        (
            CandidateDisposition::Excluded,
            exclusions.into_sorted(),
            None,
        )
    } else if !blockers.is_empty() {
        let all_timed = blocker_times.values().all(|t| t.is_some());
        let hint = if all_timed {
            blocker_times.values().flatten().max().copied()
        } else {
            None
        };
        (CandidateDisposition::Blocked, blockers.into_sorted(), hint)
    } else {
        (CandidateDisposition::Eligible, Vec::new(), None)
    };

    Some(CandidateEvaluation {
        resource: resource_id.clone(),
        evidence,
        disposition,
        reasons,
        recheck_hint,
        rank: Vec::new(),
    })
}

fn check_budget(
    facts: &crate::model::CandidateFacts<'_>,
    ceiling: Amount,
    blockers: &mut ReasonBag,
    times: &mut BTreeMap<&'static str, Option<Amount>>,
) {
    match facts.budget.kind() {
        FactKind::Observed => {
            let budget = facts.budget.value().expect("observed budget");
            if ceiling > budget.micros() {
                blocker(
                    blockers,
                    BlockerCode::BudgetLow,
                    Some(Metric::Budget),
                    None,
                    times,
                );
            }
        }
        _ => blocker(
            blockers,
            BlockerCode::BudgetUnknown,
            Some(Metric::Budget),
            None,
            times,
        ),
    }
}

/// Classify every resource in the catalog, sorted by resource ID.
/// Composition is performed once per account (shared accounts reuse
/// one composed policy and one stored budget/quota fact).
pub fn classify_all(input: &ValidatedInput) -> Vec<CandidateEvaluation> {
    let mut by_account: BTreeMap<crate::ids::AccountId, ComposedAccountPolicy> = BTreeMap::new();
    let mut out = Vec::new();
    for (rid, resource) in input.resources() {
        let composed = by_account
            .entry(resource.account().clone())
            .or_insert_with(|| {
                input
                    .compose_for_account(resource.account())
                    .expect("validated layers resolve")
            });
        if let Some(ev) = classify_candidate(input, composed, rid) {
            out.push(ev);
        }
    }
    out
}

impl ValidatedInput {
    /// Classify every candidate in this snapshot (issue #6).
    pub fn classify_all(&self) -> Vec<CandidateEvaluation> {
        classify_all(self)
    }
}
