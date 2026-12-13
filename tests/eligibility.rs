//! Candidate eligibility tests (issue #6).
//!
//! Snapshots are generated as JSON, validated through `validate_input`,
//! classified through the real #5 composition, and checked against
//! expectations derived from docs/policy.md. One test also feeds a
//! hand-built typed `ComposedAccountPolicy` fixture directly.

#![allow(clippy::field_reassign_with_default)]

use allocist::compose::ComposedAccountPolicy;
use allocist::ids::{PolicyId, ResourceId};
use allocist::model::{
    CandidateDisposition, CandidateEvaluation, ComposedPolicy, EvaluationReason, PreferenceKey,
};
use allocist::{classify_candidate, validate_input, ValidatedInput};
use std::collections::BTreeSet;

fn obs(v: &str) -> String {
    format!("{{\"kind\": \"observed\", \"source\": \"host\", \"as_of\": 90, \"expires_at\": 110, \"value\": {v}}}")
}
fn obs_exp(v: &str, exp: u64) -> String {
    format!("{{\"kind\": \"observed\", \"source\": \"host\", \"as_of\": 90, \"expires_at\": {exp}, \"value\": {v}}}")
}
fn est(v: &str) -> String {
    format!("{{\"kind\": \"estimated\", \"source\": \"host\", \"as_of\": 90, \"expires_at\": 110, \"value\": {v}}}")
}
fn stale(exp: u64) -> String {
    format!("{{\"kind\": \"stale\", \"previous_kind\": \"observed\", \"source\": \"host\", \"as_of\": 90, \"expires_at\": {exp}}}")
}
const UNKNOWN: &str = "{\"kind\": \"unknown\", \"reason\": \"absent\"}";

fn disc(advertised: &str, complete: bool, supported: bool) -> String {
    format!(
        "{{\"profile\": \"isolated\", \"adapter_version\": \"2.13.0\", \"selection_supported\": {supported}, \"complete\": {complete}, \"advertised\": [{advertised}]}}"
    )
}

#[derive(Clone)]
struct Res {
    id: String,
    account: String,
    pool: Option<String>,
    charge: bool,
    enforced: bool,
    caps_extra: String,
    data_classes: String,
    region: String,
    terms: String,
    earliest: Option<u64>,
    latest: Option<u64>,
    availability: Option<String>,
    discovery: Option<String>,
    cost: Option<String>,
    ceiling: Option<String>,
}

impl Res {
    fn new(id: &str, account: &str) -> Self {
        let selector = format!("demo/{}", id.to_lowercase());
        Self {
            id: id.into(),
            account: account.into(),
            pool: None,
            charge: false,
            enforced: false,
            caps_extra: String::new(),
            data_classes: "[\"public\"]".into(),
            region: "jp".into(),
            terms: "standard".into(),
            earliest: None,
            latest: None,
            availability: Some(obs("\"ready\"")),
            discovery: Some(obs(&disc(&format!("\"{selector}\""), true, true))),
            cost: None,
            ceiling: None,
        }
    }
    fn window(&mut self, e: Option<u64>, l: Option<u64>) -> &mut Self {
        self.earliest = e;
        self.latest = l;
        self
    }
}

#[derive(Clone)]
struct Spec {
    org_hard: Option<String>,
    org_prefs: String,
    project: Option<String>,
    taskp: Option<String>,
    terms_hard: String,
    terms2_hard: String,
    task_extra: String,
    task_demand: Option<u64>,
    acct2_projects: String,
    resources: Vec<Res>,
    budgets: String,
    quotas: String,
    evaluated_at: u64,
}

impl Default for Spec {
    fn default() -> Self {
        Self {
            org_hard: None,
            org_prefs: "\"subscription\"".into(),
            project: None,
            taskp: None,
            terms_hard: "\"terms\": [\"standard\"]".into(),
            terms2_hard: "\"terms\": [\"standard\"]".into(),
            task_extra: String::new(),
            task_demand: Some(5),
            acct2_projects: "\"p\"".into(),
            resources: vec![Res::new("A", "acct")],
            budgets: String::new(),
            quotas: String::new(),
            evaluated_at: 100,
        }
    }
}

fn policy_json(id: &str, scope: &str, target: &str, hard: &str, prefs: Option<&str>) -> String {
    match prefs {
        Some(p) => format!(
            "\"{id}\": {{\"revision\": \"r1\", \"scope\": \"{scope}\", \"target\": \"{target}\", \"hard\": {{{hard}}}, \"preferences\": [{p}]}}"
        ),
        None => format!(
            "\"{id}\": {{\"revision\": \"r1\", \"scope\": \"{scope}\", \"target\": \"{target}\", \"hard\": {{{hard}}}}}"
        ),
    }
}

fn build(spec: &Spec) -> ValidatedInput {
    let allow = spec
        .resources
        .iter()
        .map(|r| format!("\"{}\"", r.id))
        .collect::<Vec<_>>()
        .join(", ");
    let org_hard = spec
        .org_hard
        .clone()
        .unwrap_or_else(|| format!("\"allow\": [{allow}], \"data_classes\": [\"public\"]"));
    let mut policies = vec![
        policy_json(
            "baseline",
            "organization",
            "org",
            &org_hard,
            Some(&spec.org_prefs),
        ),
        policy_json("terms", "contract", "acct", &spec.terms_hard, None),
        policy_json("terms2", "contract", "acct2", &spec.terms2_hard, None),
    ];
    let mut manifest: Vec<&str> = vec!["baseline", "terms", "terms2"];
    if let Some(h) = &spec.project {
        policies.push(policy_json("proj", "project", "p", h, Some("")));
        manifest.push("proj");
    }
    if let Some(h) = &spec.taskp {
        policies.push(policy_json("taskpol", "task", "T1", h, Some("")));
        manifest.push("taskpol");
    }
    let pools: BTreeSet<&str> = spec
        .resources
        .iter()
        .filter_map(|r| r.pool.as_deref())
        .collect();
    let pools_json = pools
        .iter()
        .map(|p| format!("\"{p}\""))
        .collect::<Vec<_>>()
        .join(", ");

    let mut res_json = Vec::new();
    let mut state_json = Vec::new();
    for r in &spec.resources {
        let caps_extra = if r.caps_extra.is_empty() {
            String::new()
        } else {
            format!(", {}", r.caps_extra)
        };
        let pool = r
            .pool
            .as_ref()
            .map(|p| format!(", \"pool\": \"{p}\""))
            .unwrap_or_default();
        let charge = if r.charge {
            ", \"charge_control\": \"billing\""
        } else {
            ""
        };
        let assurance = if r.enforced {
            "{\"enforced_by\": \"control1\"}"
        } else {
            "\"request_only\""
        };
        let win = format!(
            "{}{}",
            r.earliest
                .map(|v| format!(", \"earliest_start\": {v}"))
                .unwrap_or_default(),
            r.latest
                .map(|v| format!(", \"latest_start\": {v}"))
                .unwrap_or_default()
        );
        res_json.push(format!(
            "\"{}\": {{\"agent\": \"agent1\", \"model\": \"m\", \"selector\": \"demo/{}\", \"provider\": \"vendor\", \"account\": \"{}\", \"profile\": \"isolated\", \"region\": \"{}\", \"data_classes\": {}, \"terms\": \"{}\", \"capabilities\": {{\"exact_selection\": true{caps_extra}}}{pool}{charge}, \"assurance\": {assurance}{win}}}",
            r.id,
            r.id.to_lowercase(),
            r.account,
            r.region,
            r.data_classes,
            r.terms
        ));
        let mut fields = Vec::new();
        if let Some(f) = &r.availability {
            fields.push(format!("\"availability\": {f}"));
        }
        if let Some(f) = &r.discovery {
            fields.push(format!("\"discovery\": {f}"));
        }
        if let Some(f) = &r.cost {
            fields.push(format!("\"cost\": {f}"));
        }
        if let Some(f) = &r.ceiling {
            fields.push(format!("\"ceiling\": {f}"));
        }
        state_json.push(format!("\"{}\": {{{}}}", r.id, fields.join(", ")));
    }

    let demand = spec
        .task_demand
        .map(|d| format!(", \"demand\": {d}"))
        .unwrap_or_default();
    let task_extra = if spec.task_extra.is_empty() {
        String::new()
    } else {
        format!(", {}", spec.task_extra)
    };
    let manifest_json = manifest
        .iter()
        .map(|m| format!("\"{m}\""))
        .collect::<Vec<_>>()
        .join(", ");
    let template = r#"{"schema_version": "0.1", "algorithm_version": "1", "snapshot_id": "s", "evaluated_at": __EVAL__, "catalog_revision": "r1", "organization": "org", "task": {"id": "T1", "project": "p", "data_class": "public", "requires": __REQUIRES____DEMAND____TASK_EXTRA__}, "manifest": [__MANIFEST__], "policies": {__POLICIES__}, "currency": "USD", "quota_unit": "requests", "window": "w1", "pools": [__POOLS__], "agents": {"agent1": {"launcher": "codex", "adapter_version": "2.13.0", "capabilities": {"exact_selection": true, "tool_use": true, "workspace_write": true, "context_tokens": 1000}}}, "models": {"m": {"capabilities": {"tool_use": true, "context_tokens": 1000, "exact_selection": true}}, "m2": {"capabilities": {}}}, "providers": {"vendor": {"service": "inference"}}, "accounts": {"acct": {"provider": "vendor", "plan": "subscription", "contract": "terms", "projects": ["p"]}, "acct2": {"provider": "vendor", "plan": "metered", "contract": "terms2", "projects": [__ACCT2_PROJECTS__]}}, "resources": {__RESOURCES__}, "state": {"resources": {__STATE__}, "budgets": {__BUDGETS__}, "quotas": {__QUOTAS__}}}"#;
    let text = template
        .replace("__EVAL__", &spec.evaluated_at.to_string())
        .replace("__REQUIRES__", "{}")
        .replace("__DEMAND__", &demand)
        .replace("__TASK_EXTRA__", &task_extra)
        .replace("__MANIFEST__", &manifest_json)
        .replace("__POLICIES__", &policies.join(", "))
        .replace("__POOLS__", &pools_json)
        .replace("__ACCT2_PROJECTS__", &spec.acct2_projects)
        .replace("__RESOURCES__", &res_json.join(", "))
        .replace("__STATE__", &state_json.join(", "))
        .replace("__BUDGETS__", &spec.budgets)
        .replace("__QUOTAS__", &spec.quotas);
    validate_input(text.as_bytes()).expect("generated snapshot validates")
}

fn evals(spec: &Spec) -> Vec<CandidateEvaluation> {
    build(spec).classify_all()
}
fn one(spec: &Spec, rid: &str) -> CandidateEvaluation {
    evals(spec)
        .into_iter()
        .find(|e| e.resource.as_str() == rid)
        .expect("candidate present")
}
fn codes(ev: &CandidateEvaluation) -> Vec<&str> {
    ev.reasons.iter().map(|r| r.code.as_str()).collect()
}
fn reason<'a>(ev: &'a CandidateEvaluation, code: &str) -> &'a EvaluationReason {
    ev.reasons
        .iter()
        .find(|r| r.code.as_str() == code)
        .unwrap_or_else(|| panic!("reason {code} missing in {ev:?}"))
}

#[test]
fn published_examples_classify_as_decided() {
    let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/contracts/v0.1/examples");
    let cases = [
        ("selected", CandidateDisposition::Eligible),
        ("deferred", CandidateDisposition::Blocked),
        ("rejected", CandidateDisposition::Excluded),
    ];
    for (name, want) in cases {
        let text = std::fs::read_to_string(format!("{dir}/{name}.input.json")).unwrap();
        let v = validate_input(text.as_bytes()).unwrap();
        let evs = v.classify_all();
        assert_eq!(evs.len(), 1, "{name}");
        assert_eq!(evs[0].disposition, want, "{name}");
        assert!(evs[0].rank.is_empty(), "ranking is #7");
    }
    let deferred = validate_input(
        std::fs::read_to_string(format!("{dir}/deferred.input.json"))
            .unwrap()
            .as_bytes(),
    )
    .unwrap()
    .classify_all();
    assert_eq!(codes(&deferred[0]), vec!["BUSY"]);
    assert_eq!(deferred[0].recheck_hint.unwrap().get(), 105);
}

#[test]
fn denied_preferred_subscription_cannot_override_deny_or_terms() {
    let mut spec = Spec::default();
    spec.resources = vec![Res::new("A", "acct"), Res::new("B", "acct2")];
    spec.project = Some("\"deny\": [\"A\"]".into());
    let a = one(&spec, "A");
    let b = one(&spec, "B");
    assert_eq!(a.disposition, CandidateDisposition::Excluded);
    assert_eq!(codes(&a), vec!["CONTRACT_DENIED"]);
    assert_eq!(
        reason(&a, "CONTRACT_DENIED")
            .policy
            .as_ref()
            .unwrap()
            .as_str(),
        "proj"
    );
    assert_eq!(b.disposition, CandidateDisposition::Eligible);
}

#[test]
fn strict_identity_requires_enforcement_not_acknowledgement() {
    let mut spec = Spec::default();
    spec.org_hard =
        Some("\"allow\": [\"A\"], \"data_classes\": [\"public\"], \"strict_model\": true".into());
    let ev = one(&spec, "A");
    assert_eq!(ev.disposition, CandidateDisposition::Excluded);
    assert_eq!(codes(&ev), vec!["ASSURANCE_INSUFFICIENT"]);
    assert_eq!(
        reason(&ev, "ASSURANCE_INSUFFICIENT")
            .policy
            .as_ref()
            .unwrap()
            .as_str(),
        "baseline"
    );

    spec.resources[0].enforced = true;
    assert_eq!(one(&spec, "A").disposition, CandidateDisposition::Eligible);
}

#[test]
fn capability_model_and_membership_exclusions() {
    // Task requires a capability the resource lacks.
    let mut spec = Spec::default();
    spec.resources[0].caps_extra = "\"context_tokens\": 3".into();
    // Requires are in the task object via task_extra replacement hack:
    // use a project policy requirement instead (same composed union).
    spec.project = Some("\"requires\": {\"tool_use\": true, \"context_tokens\": 10}".into());
    let ev = one(&spec, "A");
    assert_eq!(codes(&ev), vec!["CAPABILITY_MISSING"]);
    assert_eq!(
        reason(&ev, "CAPABILITY_MISSING")
            .policy
            .as_ref()
            .unwrap()
            .as_str(),
        "proj"
    );

    // Logical model mismatch.
    let mut spec = Spec::default();
    spec.task_extra = "\"model\": \"m2\"".into();
    assert_eq!(codes(&one(&spec, "A")), vec!["MODEL_MISMATCH"]);

    // Account not authorized for the task project.
    let mut spec = Spec::default();
    spec.resources = vec![Res::new("A", "acct"), Res::new("B", "acct2")];
    spec.acct2_projects = String::new();
    let b = one(&spec, "B");
    assert_eq!(codes(&b), vec!["CONTRACT_DENIED"]);
    assert_eq!(reason(&b, "CONTRACT_DENIED").policy, None);
}

#[test]
fn region_and_resource_data_class_exclusions() {
    let mut spec = Spec::default();
    spec.org_hard =
        Some("\"allow\": [\"A\"], \"data_classes\": [\"public\"], \"regions\": [\"eu\"]".into());
    let ev = one(&spec, "A");
    assert_eq!(codes(&ev), vec!["CONTRACT_DENIED"]);
    assert_eq!(
        reason(&ev, "CONTRACT_DENIED")
            .policy
            .as_ref()
            .unwrap()
            .as_str(),
        "baseline"
    );

    let mut spec = Spec::default();
    spec.resources[0].data_classes = "[]".into();
    let ev = one(&spec, "A");
    assert_eq!(codes(&ev), vec!["CONTRACT_DENIED"]);
    assert_eq!(reason(&ev, "CONTRACT_DENIED").policy, None);
}

#[test]
fn window_boundaries() {
    // Too early: blocked with hint.
    let mut spec = Spec::default();
    spec.resources[0].window(Some(120), None);
    let ev = one(&spec, "A");
    assert_eq!(ev.disposition, CandidateDisposition::Blocked);
    assert_eq!(codes(&ev), vec!["TOO_EARLY"]);
    assert_eq!(ev.recheck_hint.unwrap().get(), 120);

    // Earliest exactly now is not too early.
    let mut spec = Spec::default();
    spec.resources[0].window(Some(100), None);
    assert_eq!(one(&spec, "A").disposition, CandidateDisposition::Eligible);

    // Latest-start equality at evaluation time is reached.
    let mut spec = Spec::default();
    spec.resources[0].window(None, Some(100));
    let ev = one(&spec, "A");
    assert_eq!(ev.disposition, CandidateDisposition::Excluded);
    assert_eq!(codes(&ev), vec!["DEADLINE_REACHED"]);

    // Empty intersection.
    let mut spec = Spec::default();
    spec.resources[0].window(Some(120), Some(120));
    assert_eq!(codes(&one(&spec, "A")), vec!["WINDOW_EMPTY"]);
}

#[test]
fn availability_variants() {
    let mut spec = Spec::default();
    spec.resources[0].availability = Some(obs("\"disabled\""));
    let ev = one(&spec, "A");
    assert_eq!(codes(&ev), vec!["DISABLED"]);
    assert_eq!(
        reason(&ev, "DISABLED").metric,
        Some(allocist::Metric::Availability)
    );

    let mut spec = Spec::default();
    spec.resources[0].availability = Some(obs("{\"busy\": true, \"next_check\": 120}"));
    let ev = one(&spec, "A");
    assert_eq!(codes(&ev), vec!["BUSY"]);
    assert_eq!(ev.recheck_hint.unwrap().get(), 120);

    // Non-future busy hint is ignored: blocked without a hint.
    let mut spec = Spec::default();
    spec.resources[0].availability = Some(obs("{\"busy\": true, \"next_check\": 90}"));
    let ev = one(&spec, "A");
    assert_eq!(codes(&ev), vec!["BUSY"]);
    assert_eq!(ev.recheck_hint, None);

    for fact in [est("\"ready\""), stale(100), UNKNOWN.to_owned()] {
        let mut spec = Spec::default();
        spec.resources[0].availability = Some(fact);
        assert_eq!(codes(&one(&spec, "A")), vec!["AVAILABILITY_UNKNOWN"]);
    }
    let mut spec = Spec::default();
    spec.resources[0].availability = None;
    assert_eq!(codes(&one(&spec, "A")), vec!["AVAILABILITY_UNKNOWN"]);
}

#[test]
fn discovery_variants() {
    let cases: Vec<(Option<String>, &str)> = vec![
        (Some(obs(&disc("", true, true))), "MODEL_ABSENT"),
        (Some(obs(&disc("", false, true))), "DISCOVERY_UNKNOWN"),
        (Some(obs(&disc("", false, false))), "SELECTION_UNSUPPORTED"),
        (
            Some(obs_exp(&disc("\"demo/a\"", true, true), 100)),
            "DISCOVERY_UNKNOWN",
        ),
        (
            Some(est(&disc("\"demo/a\"", true, true))),
            "DISCOVERY_UNKNOWN",
        ),
        (Some(stale(100)), "DISCOVERY_UNKNOWN"),
        (Some(UNKNOWN.into()), "DISCOVERY_UNKNOWN"),
        (None, "DISCOVERY_UNKNOWN"),
    ];
    for (fact, want) in cases {
        let mut spec = Spec::default();
        spec.resources[0].discovery = fact;
        let ev = one(&spec, "A");
        assert_eq!(codes(&ev), vec![want]);
        assert_eq!(reason(&ev, want).metric, Some(allocist::Metric::Discovery));
    }
}

fn money_spec() -> Spec {
    let mut spec = Spec::default();
    spec.org_hard =
        Some("\"allow\": [\"A\"], \"data_classes\": [\"public\"], \"spend_cap\": 50".into());
    spec.resources[0].charge = true;
    spec
}

#[test]
fn monetary_checks() {
    // No charge control: permanent exclusion.
    let mut spec = money_spec();
    spec.resources[0].charge = false;
    let ev = one(&spec, "A");
    assert_eq!(codes(&ev), vec!["CHARGE_UNSUPPORTED"]);
    assert!(ev.evidence.contains(&allocist::Metric::Ceiling));

    // Control configured but ceiling reading missing/estimated: blocked.
    let spec = money_spec();
    assert_eq!(codes(&one(&spec, "A")), vec!["CEILING_UNKNOWN"]);
    let mut spec = money_spec();
    spec.resources[0].ceiling = Some(est("10"));
    assert_eq!(codes(&one(&spec, "A")), vec!["CEILING_UNKNOWN"]);

    // Observed ceiling above cap excludes; at cap passes.
    let mut spec = money_spec();
    spec.resources[0].ceiling = Some(obs("51"));
    let ev = one(&spec, "A");
    assert_eq!(codes(&ev), vec!["CAP_EXCEEDED"]);
    assert_eq!(
        reason(&ev, "CAP_EXCEEDED")
            .policy
            .as_ref()
            .unwrap()
            .as_str(),
        "baseline"
    );
    let mut spec = money_spec();
    spec.resources[0].ceiling = Some(obs("50"));
    assert_eq!(one(&spec, "A").disposition, CandidateDisposition::Eligible);

    // Estimates never prove a cap even when numerically below it.
    let mut spec = money_spec();
    spec.resources[0].ceiling = Some(est("1"));
    assert_eq!(one(&spec, "A").disposition, CandidateDisposition::Blocked);
}

#[test]
fn budget_checks_with_and_without_cap() {
    let mut spec = Spec::default();
    spec.org_hard =
        Some("\"allow\": [\"A\"], \"data_classes\": [\"public\"], \"require_budget\": true".into());
    spec.resources[0].charge = true;
    spec.resources[0].ceiling = Some(obs("45"));
    // Budget missing -> blocked unknown.
    assert_eq!(codes(&one(&spec, "A")), vec!["BUDGET_UNKNOWN"]);
    // Budget observed below ceiling -> blocked low (equality passes).
    spec.budgets = "\"acct\": {\"kind\": \"observed\", \"source\": \"host\", \"as_of\": 90, \"expires_at\": 110, \"value\": 40}".into();
    let ev = one(&spec, "A");
    assert_eq!(codes(&ev), vec!["BUDGET_LOW"]);
    assert!(ev.evidence.contains(&allocist::Metric::Budget));
    spec.budgets = "\"acct\": {\"kind\": \"observed\", \"source\": \"host\", \"as_of\": 90, \"expires_at\": 110, \"value\": 45}".into();
    assert_eq!(one(&spec, "A").disposition, CandidateDisposition::Eligible);
}

fn quota_spec() -> Spec {
    let mut spec = Spec::default();
    spec.org_hard =
        Some("\"allow\": [\"A\"], \"data_classes\": [\"public\"], \"quota_reserve\": 0".into());
    spec.resources[0].pool = Some("pool1".into());
    spec
}

#[test]
fn quota_checks_shared_and_optional() {
    // Equality passes.
    let mut spec = quota_spec();
    spec.quotas = "\"pool1\": {\"kind\": \"observed\", \"source\": \"host\", \"as_of\": 90, \"expires_at\": 110, \"value\": 5}".into();
    assert_eq!(one(&spec, "A").disposition, CandidateDisposition::Eligible);

    // Below demand blocks.
    let mut spec = quota_spec();
    spec.quotas = "\"pool1\": {\"kind\": \"observed\", \"source\": \"host\", \"as_of\": 90, \"expires_at\": 110, \"value\": 4}".into();
    assert_eq!(codes(&one(&spec, "A")), vec!["QUOTA_LOW"]);

    // Expiry equality at evaluated_at: unknown, not observed.
    let mut spec = quota_spec();
    spec.quotas = "\"pool1\": {\"kind\": \"observed\", \"source\": \"host\", \"as_of\": 90, \"expires_at\": 100, \"value\": 5}".into();
    assert_eq!(codes(&one(&spec, "A")), vec!["QUOTA_UNKNOWN"]);

    // No pool configured while quota is required: excluded.
    let mut spec = quota_spec();
    spec.resources[0].pool = None;
    assert_eq!(codes(&one(&spec, "A")), vec!["QUOTA_UNSUPPORTED"]);

    // Shared pool: one stored balance, evaluated per candidate,
    // never consumed across candidates in one snapshot.
    let mut spec = quota_spec();
    spec.org_hard = Some(
        "\"allow\": [\"A\", \"B\"], \"data_classes\": [\"public\"], \"quota_reserve\": 0".into(),
    );
    spec.resources.push(Res::new("B", "acct"));
    spec.resources[1].pool = Some("pool1".into());
    spec.quotas = "\"pool1\": {\"kind\": \"observed\", \"source\": \"host\", \"as_of\": 90, \"expires_at\": 110, \"value\": 4}".into();
    let evs = evals(&spec);
    assert_eq!(evs.len(), 2);
    assert!(evs.iter().all(|e| codes(e) == ["QUOTA_LOW"]));
    spec.quotas = "\"pool1\": {\"kind\": \"observed\", \"source\": \"host\", \"as_of\": 90, \"expires_at\": 110, \"value\": 5}".into();
    assert!(evals(&spec)
        .iter()
        .all(|e| e.disposition == CandidateDisposition::Eligible));

    // Optional quota: no reserve composed, unknown quota is fine.
    let mut spec = Spec::default();
    spec.resources[0].pool = Some("pool1".into());
    let ev = one(&spec, "A");
    assert_eq!(ev.disposition, CandidateDisposition::Eligible);
    assert!(!ev.evidence.contains(&allocist::Metric::Quota));
}

#[test]
fn metered_forbidden_and_contract_isolation() {
    let mut spec = Spec::default();
    spec.resources = vec![Res::new("A", "acct"), Res::new("B", "acct2")];
    spec.org_hard = Some(
        "\"allow\": [\"A\", \"B\"], \"data_classes\": [\"public\"], \"forbid_metered\": true"
            .into(),
    );
    let b = one(&spec, "B");
    assert_eq!(codes(&b), vec!["METERED_DENIED"]);
    assert_eq!(
        reason(&b, "METERED_DENIED")
            .policy
            .as_ref()
            .unwrap()
            .as_str(),
        "baseline"
    );
    assert_eq!(one(&spec, "A").disposition, CandidateDisposition::Eligible);

    // Contract spend caps are per-account: A capped out, B passes.
    let mut spec = money_spec();
    spec.resources = vec![Res::new("A", "acct"), Res::new("B", "acct2")];
    spec.org_hard = Some("\"allow\": [\"A\", \"B\"], \"data_classes\": [\"public\"]".into());
    spec.resources[0].charge = true;
    spec.resources[1].charge = true;
    spec.resources[0].ceiling = Some(obs("50"));
    spec.resources[1].ceiling = Some(obs("50"));
    spec.terms_hard = "\"terms\": [\"standard\"], \"spend_cap\": 10".into();
    spec.terms2_hard = "\"terms\": [\"standard\"], \"spend_cap\": 100".into();
    let a = one(&spec, "A");
    assert_eq!(codes(&a), vec!["CAP_EXCEEDED"]);
    assert_eq!(
        reason(&a, "CAP_EXCEEDED").policy.as_ref().unwrap().as_str(),
        "terms"
    );
    assert_eq!(one(&spec, "B").disposition, CandidateDisposition::Eligible);
}

#[test]
fn exclusions_dominate_blockers_and_reasons_are_sorted() {
    let mut spec = Spec::default();
    spec.org_hard =
        Some("\"allow\": [\"A\"], \"data_classes\": [\"public\"], \"strict_model\": true".into());
    spec.project = Some("\"deny\": [\"A\"], \"requires\": {\"tool_use\": true}".into());
    // Temporarily blocked as well (busy) — must not appear.
    spec.resources[0].availability = Some(obs("{\"busy\": true, \"next_check\": 120}"));
    let ev = one(&spec, "A");
    assert_eq!(ev.disposition, CandidateDisposition::Excluded);
    assert_eq!(
        codes(&ev),
        vec![
            "ASSURANCE_INSUFFICIENT",
            "CAPABILITY_MISSING",
            "CONTRACT_DENIED"
        ]
    );
    assert_eq!(ev.recheck_hint, None);
}

#[test]
fn recheck_hint_requires_all_blocker_times() {
    let mut spec = Spec::default();
    spec.resources[0].window(Some(120), None);
    spec.resources[0].availability = Some(obs("{\"busy\": true, \"next_check\": 105}"));
    let ev = one(&spec, "A");
    assert_eq!(ev.disposition, CandidateDisposition::Blocked);
    assert_eq!(codes(&ev), vec!["BUSY", "TOO_EARLY"]);
    assert_eq!(ev.recheck_hint.unwrap().get(), 120);

    // One untimed blocker (unknown availability) removes the hint.
    let mut spec = Spec::default();
    spec.resources[0].window(Some(120), None);
    spec.resources[0].availability = None;
    let ev = one(&spec, "A");
    assert_eq!(ev.disposition, CandidateDisposition::Blocked);
    assert_eq!(ev.recheck_hint, None);
}

#[test]
fn preferences_never_change_eligibility() {
    let run = |prefs: &str| {
        let mut spec = Spec::default();
        spec.resources = vec![Res::new("A", "acct"), Res::new("B", "acct2")];
        spec.org_prefs = prefs.into();
        spec.resources[0].cost = Some(obs("3"));
        spec.resources[1].cost = Some(est("1"));
        evals(&spec)
            .iter()
            .map(|e| (e.resource.clone(), e.disposition, codes(e).join(",")))
            .collect::<Vec<_>>()
    };
    let base = run("\"subscription\"");
    for prefs in [
        "\"lower_cost\"",
        "\"greater_headroom\"",
        "\"lower_cost\", \"subscription\"",
        "",
    ] {
        assert_eq!(run(prefs), base, "prefs {prefs}");
    }
}

#[test]
fn hand_built_typed_composed_fixture_classifies_without_recomposing() {
    let v = build(&Spec::default());
    let rid = ResourceId::try_new("A").unwrap();
    let composed = ComposedAccountPolicy {
        policy: ComposedPolicy {
            allow: Some(BTreeSet::new()),
            preferences: vec![PreferenceKey::LowerCost],
            ..Default::default()
        },
        provenance: Default::default(),
        layers: Vec::new(),
    };
    let ev = classify_candidate(&v, &composed, &rid).unwrap();
    assert_eq!(ev.disposition, CandidateDisposition::Excluded);
    assert_eq!(codes(&ev), vec!["CONTRACT_DENIED"]);
    assert_eq!(reason(&ev, "CONTRACT_DENIED").policy, None::<PolicyId>);
    assert!(ev.evidence.contains(&allocist::Metric::Cost));

    // Unknown resource: no evaluation.
    assert!(classify_candidate(&v, &composed, &ResourceId::try_new("ZZZ").unwrap()).is_none());
}
