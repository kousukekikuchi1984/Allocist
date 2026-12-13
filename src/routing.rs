//! Deterministic routing (issue #7): connect validation (#4),
//! composition (#5) and classification (#6) into one pure decision.
//!
//! [`route`] reads no clock, environment, files or external state.
//! Eligible candidates are ranked lexicographically by the composed
//! preference list (subscription, then lower cost, then greater
//! headroom, in that list's order): numeric keys compare evidence
//! quality first (observed, then estimated, then stale/unknown as
//! unknown with no value), then the value in the key's direction —
//! ascending for cost, descending for signed quota headroom
//! (remaining minus demand). The final tie-break is ascending
//! resource ID bytes. Enum declaration order is never used as wire
//! order; all sorting below is by the contract strings.
//!
//! Outcomes: `Selected` when any candidate is eligible (with the
//! exact binding of the winner and rank components on every eligible
//! evaluation), else `Deferred` when any candidate is blocked, else
//! `Rejected` (empty catalog yields only `NO_RESOURCES`). Deferred
//! carries the sorted blocked IDs and, when at least one blocked
//! candidate has every blocker timed and its hint strictly before
//! its cutoff, the minimum such hint as `recheck_at`; unknown times
//! are never invented. Non-selected outcomes never carry a binding.
//!
//! [`RoutingDecision::to_canonical_json`] emits the decision schema's
//! canonical form (ASCII-sorted keys, minimal decimal integers, no
//! spaces outside strings, one trailing LF) for the #8 CLI adapter.
//! Validation failures are not decisions: `route` takes a
//! [`ValidatedInput`], so invalid input cannot reach it.

use crate::compose::ComposedAccountPolicy;
use crate::ids::{AccountId, Amount, ResourceId};
use crate::model::{
    CandidateDisposition, ComposedPolicy, ExclusionCode, FactKind, Money, PreferenceKey,
    QuotaAmount, RankContribution, RankQuality, RejectedReason, ResourceBinding, RoutingDecision,
    RoutingHeader, RoutingOutcome, ValidatedInput,
};
use std::collections::{BTreeMap, BTreeSet};

fn quality_rank(q: RankQuality) -> i64 {
    match q {
        RankQuality::Static | RankQuality::Observed => 0,
        RankQuality::Estimated => 1,
        RankQuality::Unknown => 2,
    }
}

/// Rank components and ordering key for one eligible candidate.
fn rank_for(
    input: &ValidatedInput,
    composed: &ComposedPolicy,
    resource_id: &ResourceId,
) -> (Vec<RankContribution>, Vec<(i64, i64)>) {
    let resource = input.resource(resource_id).expect("eligible exists");
    let account = input.account(resource.account()).expect("validated");
    let mut components = Vec::new();
    let mut key: Vec<(i64, i64)> = Vec::new();
    for pref in &composed.preferences {
        match pref {
            PreferenceKey::Subscription => {
                let value = if account.plan() == crate::model::Plan::Subscription {
                    0
                } else {
                    1
                };
                components.push(RankContribution {
                    key: *pref,
                    quality: RankQuality::Static,
                    value: Some(value),
                });
                key.push((0, value));
            }
            PreferenceKey::LowerCost => {
                let cost: &crate::model::Fact<Money> = &input.cost_fact(resource_id);
                let (quality, value) = match cost.kind() {
                    FactKind::Observed => (
                        RankQuality::Observed,
                        Some(cost.value().unwrap().micros().get() as i64),
                    ),
                    FactKind::Estimated => (
                        RankQuality::Estimated,
                        Some(cost.value().unwrap().micros().get() as i64),
                    ),
                    _ => (RankQuality::Unknown, None),
                };
                components.push(RankContribution {
                    key: *pref,
                    quality,
                    value,
                });
                key.push((quality_rank(quality), value.unwrap_or(0)));
            }
            PreferenceKey::GreaterHeadroom => {
                let (quality, value) = headroom(input, resource_id);
                components.push(RankContribution {
                    key: *pref,
                    quality,
                    value,
                });
                // Descending headroom via negation (both operands are
                // bounded by 2^53-1, so negation cannot overflow).
                key.push((quality_rank(quality), -value.unwrap_or(0)));
            }
        }
    }
    (components, key)
}

fn headroom(input: &ValidatedInput, resource_id: &ResourceId) -> (RankQuality, Option<i64>) {
    let resource = input.resource(resource_id).expect("eligible exists");
    let Some(pool) = resource.pool() else {
        return (RankQuality::Unknown, None);
    };
    let Some(demand) = input.task().demand() else {
        return (RankQuality::Unknown, None);
    };
    let fact = input.quota_fact(pool);
    let demand_q = QuotaAmount::new(
        pool.clone(),
        input.quota_unit().clone(),
        input.window().clone(),
        demand,
    );
    match fact.kind() {
        FactKind::Observed => (
            RankQuality::Observed,
            fact.value().and_then(|q| q.headroom(&demand_q).ok()),
        ),
        FactKind::Estimated => (
            RankQuality::Estimated,
            fact.value().and_then(|q| q.headroom(&demand_q).ok()),
        ),
        _ => (RankQuality::Unknown, None),
    }
}

fn latest_bound(
    input: &ValidatedInput,
    resource_id: &ResourceId,
    composed: &ComposedPolicy,
) -> Option<Amount> {
    let resource = input.resource(resource_id).expect("catalogued");
    [
        input.task().latest_start(),
        resource.latest_start(),
        composed.latest_start,
    ]
    .into_iter()
    .flatten()
    .min()
}

/// Route one validated snapshot to a deterministic decision.
pub fn route(input: &ValidatedInput) -> RoutingDecision {
    let mut evaluations = input.classify_all();

    // Compose once per account for preferences and cutoffs.
    let mut by_account: BTreeMap<AccountId, ComposedAccountPolicy> = BTreeMap::new();
    let mut composed_for = |account: &AccountId| {
        by_account
            .entry(account.clone())
            .or_insert_with(|| {
                input
                    .compose_for_account(account)
                    .expect("validated layers resolve")
            })
            .clone()
    };

    // Fill rank components on eligible evaluations and find the winner.
    let mut eligible_keys: Vec<(Vec<(i64, i64)>, ResourceId)> = Vec::new();
    for ev in evaluations.iter_mut() {
        if ev.disposition == CandidateDisposition::Eligible {
            let resource = input.resource(&ev.resource).expect("catalogued");
            let composed = composed_for(resource.account());
            let (components, key) = rank_for(input, &composed.policy, &ev.resource);
            ev.rank = components;
            eligible_keys.push((key, ev.resource.clone()));
        }
    }
    eligible_keys.sort();
    let winner = eligible_keys.first().map(|(_, rid)| rid.clone());

    let outcome = if let Some(winner_id) = winner {
        RoutingOutcome::Selected {
            binding: input.binding_for(&winner_id).expect("winner is catalogued"),
        }
    } else if evaluations
        .iter()
        .any(|e| e.disposition == CandidateDisposition::Blocked)
    {
        let mut blocked: Vec<ResourceId> = evaluations
            .iter()
            .filter(|e| e.disposition == CandidateDisposition::Blocked)
            .map(|e| e.resource.clone())
            .collect();
        blocked.sort();
        // Per-candidate hint: present iff every blocker is timed
        // (computed in #6). Keep hints strictly before the
        // candidate's own cutoff and take the minimum.
        let mut hints: Vec<Amount> = Vec::new();
        for ev in evaluations
            .iter()
            .filter(|e| e.disposition == CandidateDisposition::Blocked)
        {
            if let Some(hint) = ev.recheck_hint {
                let resource = input.resource(&ev.resource).expect("catalogued");
                let composed = composed_for(resource.account());
                let cutoff = latest_bound(input, &ev.resource, &composed.policy);
                if cutoff.map_or(true, |cut| hint < cut) {
                    hints.push(hint);
                }
            }
        }
        RoutingOutcome::Deferred {
            blocked,
            recheck_at: hints.into_iter().min(),
        }
    } else if input.resources().is_empty() {
        RoutingOutcome::Rejected {
            reasons: vec![RejectedReason::NoResources],
        }
    } else {
        let mut codes: BTreeSet<&'static str> = BTreeSet::new();
        for ev in &evaluations {
            for r in &ev.reasons {
                codes.insert(r.code.as_str());
            }
        }
        let reasons: Vec<RejectedReason> = codes
            .into_iter()
            .map(|s| {
                RejectedReason::Exclusion(
                    ALL_EXCLUSIONS
                        .iter()
                        .find(|c| c.as_str() == s)
                        .copied()
                        .expect("known exclusion code"),
                )
            })
            .collect();
        RoutingOutcome::Rejected { reasons }
    };

    RoutingDecision {
        header: RoutingHeader {
            snapshot_id: input.snapshot_id().clone(),
            evaluated_at: input.evaluated_at(),
            catalog_revision: input.catalog_revision().clone(),
            task_id: input.task().id().clone(),
            policy_revisions: input
                .policy_revisions()
                .into_iter()
                .map(|(id, rev)| (id.clone(), rev.clone()))
                .collect(),
        },
        evaluations,
        outcome,
    }
}

const ALL_EXCLUSIONS: &[ExclusionCode] = &[
    ExclusionCode::ContractDenied,
    ExclusionCode::CapabilityMissing,
    ExclusionCode::ModelMismatch,
    ExclusionCode::SelectionUnsupported,
    ExclusionCode::AssuranceInsufficient,
    ExclusionCode::WindowEmpty,
    ExclusionCode::DeadlineReached,
    ExclusionCode::Disabled,
    ExclusionCode::MeteredDenied,
    ExclusionCode::ChargeUnsupported,
    ExclusionCode::CapExceeded,
    ExclusionCode::QuotaUnsupported,
];

impl ValidatedInput {
    /// Route this snapshot (issue #7). Pure: reads no clock or I/O.
    pub fn route(&self) -> RoutingDecision {
        route(self)
    }
}

// ---------------------------------------------------------------------
// Canonical decision JSON (decision schema): ASCII-sorted keys,
// minimal decimal integers, no spaces outside strings, one trailing LF.
// ---------------------------------------------------------------------

fn esc(s: &str, out: &mut String) {
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            '\u{8}' => out.push_str("\\b"),
            '\u{c}' => out.push_str("\\f"),
            c if (c as u32) < 0x20 => {
                out.push_str(&format!("\\u{:04x}", c as u32));
            }
            c => out.push(c),
        }
    }
    out.push('"');
}

fn quoted(s: &str) -> String {
    let mut out = String::new();
    esc(s, &mut out);
    out
}

impl RoutingDecision {
    /// Canonical decision JSON bytes as text, exactly one document
    /// with one trailing LF. Never truncates a decision.
    pub fn to_canonical_json(&self) -> String {
        let mut out = String::from("{\"algorithm_version\":\"1\"");
        out.push_str(&format!(
            ",\"catalog_revision\":{}",
            quoted(self.header.catalog_revision.as_str())
        ));
        out.push_str(&format!(",\"evaluated_at\":{}", self.header.evaluated_at));
        out.push_str(",\"evaluations\":[");
        for (i, ev) in self.evaluations.iter().enumerate() {
            if i > 0 {
                out.push(',');
            }
            write_evaluation(ev, &mut out);
        }
        out.push_str("],\"outcome\":");
        write_outcome(&self.outcome, &mut out);
        out.push_str(",\"policy_revisions\":{");
        for (i, (pid, rev)) in self.header.policy_revisions.iter().enumerate() {
            if i > 0 {
                out.push(',');
            }
            out.push_str(&quoted(pid.as_str()));
            out.push(':');
            out.push_str(&quoted(rev.as_str()));
        }
        out.push_str("},\"schema_version\":\"0.1\",\"snapshot_id\":");
        out.push_str(&quoted(self.header.snapshot_id.as_str()));
        out.push_str(",\"task_id\":");
        out.push_str(&quoted(self.header.task_id.as_str()));
        out.push_str("}\n");
        out
    }
}

fn write_evaluation(ev: &crate::model::CandidateEvaluation, out: &mut String) {
    out.push('{');
    out.push_str(&format!(
        "\"disposition\":{}",
        quoted(ev.disposition.as_str())
    ));
    let mut metrics: Vec<&str> = ev.evidence.iter().map(|m| m.as_str()).collect();
    metrics.sort_unstable();
    out.push_str(",\"evidence\":[");
    for (i, m) in metrics.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        out.push_str(&quoted(m));
    }
    out.push(']');
    if ev.disposition == CandidateDisposition::Eligible {
        out.push_str(",\"rank\":[");
        for (i, r) in ev.rank.iter().enumerate() {
            if i > 0 {
                out.push(',');
            }
            out.push_str(&format!(
                "{{\"key\":{},\"quality\":{}",
                quoted(r.key.as_str()),
                quoted(r.quality.as_str())
            ));
            if let Some(v) = r.value {
                out.push_str(&format!(",\"value\":{v}"));
            }
            out.push('}');
        }
        out.push(']');
    }
    out.push_str(",\"reasons\":[");
    for (i, reason) in ev.reasons.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        out.push_str(&format!("{{\"code\":{}", quoted(reason.code.as_str())));
        if let Some(m) = reason.metric {
            out.push_str(&format!(",\"metric\":{}", quoted(m.as_str())));
        }
        if let Some(p) = &reason.policy {
            out.push_str(&format!(",\"policy\":{}", quoted(p.as_str())));
        }
        out.push('}');
    }
    out.push_str(&format!(
        "],\"resource\":{}}}",
        quoted(ev.resource.as_str())
    ));
}

fn write_binding(b: &ResourceBinding, out: &mut String) {
    out.push_str(&format!(
        "{{\"account\":{},\"agent\":{},\"model\":{},\"profile\":{},\"provider\":{},\"resource\":{},\"selector\":{}}}",
        quoted(b.account.as_str()),
        quoted(b.agent.as_str()),
        quoted(b.model.as_str()),
        quoted(b.profile.as_str()),
        quoted(b.provider.as_str()),
        quoted(b.resource.as_str()),
        quoted(b.selector.as_str())
    ));
}

fn write_outcome(outcome: &RoutingOutcome, out: &mut String) {
    match outcome {
        RoutingOutcome::Selected { binding } => {
            out.push_str("{\"binding\":");
            write_binding(binding, out);
            out.push_str(",\"kind\":\"Selected\"}");
        }
        RoutingOutcome::Deferred {
            blocked,
            recheck_at,
        } => {
            out.push_str("{\"blocked\":[");
            for (i, rid) in blocked.iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                out.push_str(&quoted(rid.as_str()));
            }
            out.push_str("],\"kind\":\"Deferred\"");
            if let Some(t) = recheck_at {
                out.push_str(&format!(",\"recheck_at\":{t}"));
            }
            out.push('}');
        }
        RoutingOutcome::Rejected { reasons } => {
            out.push_str("{\"kind\":\"Rejected\",\"reasons\":[");
            for (i, r) in reasons.iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                out.push_str(&quoted(r.as_str()));
            }
            out.push_str("]}");
        }
    }
}
