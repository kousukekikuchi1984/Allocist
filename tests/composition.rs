//! Policy composition tests (issue #5).
//!
//! Snapshots are generated as JSON and run through the real
//! `validate_input`, so composition is tested against validated
//! inputs only. Expectations follow docs/policy.md.

// Test tables mutate a default Layers value field by field for readability.
#![allow(clippy::field_reassign_with_default)]

use allocist::ids::{AccountId, PolicyId, ResourceId};
use allocist::model::PreferenceKey;
use allocist::{validate_input, ValidatedInput};
use std::collections::BTreeSet;

fn policy(id: &str, scope: &str, target: &str, hard: &str, prefs: Option<&str>) -> String {
    match prefs {
        Some(p) => format!(
            "\"{id}\": {{\"revision\": \"r1\", \"scope\": \"{scope}\", \"target\": \"{target}\", \"hard\": {{{hard}}}, \"preferences\": [{p}]}}"
        ),
        None => format!(
            "\"{id}\": {{\"revision\": \"r1\", \"scope\": \"{scope}\", \"target\": \"{target}\", \"hard\": {{{hard}}}}}"
        ),
    }
}

struct Layers {
    org_hard: String,
    org_prefs: String,
    project: Option<(String, String)>,
    task: Option<(String, String)>,
    terms_hard: String,
    terms2_hard: String,
    task_requires: String,
    reverse_order: bool,
}

impl Default for Layers {
    fn default() -> Self {
        Self {
            org_hard: "\"allow\": [\"A\", \"B\"], \"data_classes\": [\"public\"]".into(),
            org_prefs: "\"subscription\"".into(),
            project: None,
            task: None,
            terms_hard: "\"terms\": [\"standard\"]".into(),
            terms2_hard: "\"terms\": [\"standard\"]".into(),
            task_requires: String::new(),
            reverse_order: false,
        }
    }
}

fn snap(l: &Layers) -> ValidatedInput {
    let mut policies: Vec<String> = vec![
        policy(
            "baseline",
            "organization",
            "org",
            &l.org_hard,
            Some(&l.org_prefs),
        ),
        policy("terms", "contract", "acct", &l.terms_hard, None),
        policy("terms2", "contract", "acct2", &l.terms2_hard, None),
    ];
    let mut manifest: Vec<&str> = vec!["baseline", "terms", "terms2"];
    if let Some((hard, prefs)) = &l.project {
        policies.push(policy("proj", "project", "p", hard, Some(prefs)));
        manifest.push("proj");
    }
    if let Some((hard, prefs)) = &l.task {
        policies.push(policy("taskpol", "task", "T1", hard, Some(prefs)));
        manifest.push("taskpol");
    }
    if l.reverse_order {
        policies.reverse();
        manifest.reverse();
    }
    let manifest_json = manifest
        .iter()
        .map(|m| format!("\"{m}\""))
        .collect::<Vec<_>>()
        .join(", ");
    let requires = if l.task_requires.is_empty() {
        "{}".to_owned()
    } else {
        format!("{{{}}}", l.task_requires)
    };
    let template = r#"{"schema_version": "0.1", "algorithm_version": "1", "snapshot_id": "s", "evaluated_at": 100, "catalog_revision": "r1", "organization": "org", "task": {"id": "T1", "project": "p", "data_class": "public", "requires": __REQUIRES__, "demand": 5}, "manifest": [__MANIFEST__], "policies": {__POLICIES__}, "currency": "USD", "quota_unit": "requests", "window": "w1", "pools": [], "agents": {"agent1": {"launcher": "codex", "adapter_version": "2.13.0", "capabilities": {"exact_selection": true}}}, "models": {"m": {"capabilities": {}}}, "providers": {"vendor": {"service": "inference"}}, "accounts": {"acct": {"provider": "vendor", "plan": "subscription", "contract": "terms", "projects": ["p"]}, "acct2": {"provider": "vendor", "plan": "metered", "contract": "terms2", "projects": ["p"]}}, "resources": {"A": {"agent": "agent1", "model": "m", "selector": "demo/a", "provider": "vendor", "account": "acct", "profile": "isolated", "region": "jp", "data_classes": ["public"], "terms": "standard", "capabilities": {"exact_selection": true}, "assurance": "request_only"}, "B": {"agent": "agent1", "model": "m", "selector": "demo/b", "provider": "vendor", "account": "acct2", "profile": "isolated", "region": "jp", "data_classes": ["public"], "terms": "standard", "capabilities": {"exact_selection": true}, "assurance": "request_only"}}, "state": {"resources": {}, "budgets": {}, "quotas": {}}}"#;
    let text = template
        .replace("__REQUIRES__", &requires)
        .replace("__MANIFEST__", &manifest_json)
        .replace("__POLICIES__", &policies.join(", "));
    validate_input(text.as_bytes()).expect("generated snapshot must validate")
}

fn acct() -> AccountId {
    AccountId::try_new("acct").unwrap()
}
fn acct2() -> AccountId {
    AccountId::try_new("acct2").unwrap()
}
fn rid(s: &str) -> ResourceId {
    ResourceId::try_new(s).unwrap()
}
fn pid(s: &str) -> PolicyId {
    PolicyId::try_new(s).unwrap()
}
fn set(items: &[&str]) -> BTreeSet<ResourceId> {
    items.iter().map(|s| rid(s)).collect()
}

#[test]
fn deny_is_unioned_and_never_cleared_by_allow() {
    let mut l = Layers::default();
    l.project = Some(("\"deny\": [\"A\"]".into(), "\"subscription\"".into()));
    let v = snap(&l);
    let c = v.compose_for_account(&acct()).unwrap();
    // Allow still names A (intersection), deny separately forbids it:
    // deny precedence is a classification rule over both sets.
    assert_eq!(c.policy.allow, Some(set(&["A", "B"])));
    assert_eq!(c.policy.deny, set(&["A"]));
    assert_eq!(c.deny_policy(&rid("A")), Some(&pid("proj")));
    assert!(c.policy.allow.as_ref().unwrap().contains(&rid("A")));
}

#[test]
fn empty_allow_allows_nothing_and_absent_allow_constrains_nothing() {
    let mut l = Layers::default();
    l.org_hard = "\"allow\": [], \"data_classes\": [\"public\"]".into();
    l.project = Some(("\"allow\": [\"A\"]".into(), String::new()));
    let v = snap(&l);
    let c = v.compose_for_account(&acct()).unwrap();
    assert_eq!(c.policy.allow, Some(BTreeSet::new()));

    // Project layer without an allow field leaves the org set intact.
    let mut l2 = Layers::default();
    l2.project = Some(("\"regions\": [\"jp\"]".into(), String::new()));
    let v2 = snap(&l2);
    let c2 = v2.compose_for_account(&acct()).unwrap();
    assert_eq!(c2.policy.allow, Some(set(&["A", "B"])));
    assert_eq!(
        c2.policy.regions,
        Some(BTreeSet::from([allocist::RegionId::try_new("jp").unwrap()]))
    );

    // Regions absent everywhere stay absent (unconstrained).
    let v3 = snap(&Layers::default());
    assert!(v3
        .compose_for_account(&acct())
        .unwrap()
        .policy
        .regions
        .is_none());
}

#[test]
fn scalar_extrema_and_flag_or() {
    let mut l = Layers::default();
    l.org_hard = "\"allow\": [\"A\", \"B\"], \"data_classes\": [\"public\"], \"spend_cap\": 25, \"quota_reserve\": 2, \"earliest_start\": 10, \"latest_start\": 500, \"strict_model\": true".into();
    l.project = Some((
        "\"spend_cap\": 50, \"quota_reserve\": 5, \"earliest_start\": 20, \"latest_start\": 400, \"forbid_metered\": true".into(),
        String::new(),
    ));
    l.task = Some((
        "\"spend_cap\": 25, \"quota_reserve\": 3, \"earliest_start\": 15, \"latest_start\": 450, \"require_budget\": true".into(),
        String::new(),
    ));
    l.terms_hard = "\"terms\": [\"standard\"], \"spend_cap\": 25, \"quota_reserve\": 9, \"earliest_start\": 30, \"latest_start\": 300".into();
    let v = snap(&l);
    let c = v.compose_for_account(&acct()).unwrap();
    let p = &c.policy;
    assert_eq!(p.spend_cap.unwrap().get(), 25);
    assert_eq!(p.quota_reserve.unwrap().get(), 9);
    assert_eq!(p.earliest_start.unwrap().get(), 30);
    assert_eq!(p.latest_start.unwrap().get(), 300);
    assert!(p.strict_model && p.forbid_metered && p.require_budget);
    // Provenance: tightest value attainers, smallest ID on ties.
    // spend_cap 25 is attained by baseline, taskpol and terms.
    assert_eq!(c.provenance.spend_cap, Some(pid("baseline")));
    assert_eq!(c.provenance.quota_reserve, Some(pid("terms")));
    assert_eq!(c.provenance.earliest_start, Some(pid("terms")));
    assert_eq!(c.provenance.latest_start, Some(pid("terms")));
    assert_eq!(c.provenance.strict_model, Some(pid("baseline")));
    assert_eq!(c.provenance.forbid_metered, Some(pid("proj")));
    assert_eq!(c.provenance.require_budget, Some(pid("taskpol")));
}

#[test]
fn quota_reserve_absent_vs_zero_distinguished() {
    let v = snap(&Layers::default());
    assert!(v
        .compose_for_account(&acct())
        .unwrap()
        .policy
        .quota_reserve
        .is_none());

    let mut l = Layers::default();
    l.project = Some(("\"quota_reserve\": 0".into(), String::new()));
    let v = snap(&l);
    let c = v.compose_for_account(&acct()).unwrap();
    assert_eq!(c.policy.quota_reserve.unwrap().get(), 0);
    assert_eq!(c.provenance.quota_reserve, Some(pid("proj")));
}

#[test]
fn preference_order_org_project_task_first_occurrence_wins() {
    let mut l = Layers::default();
    l.org_prefs = "\"subscription\", \"lower_cost\"".into();
    l.project = Some((
        "\"deny\": []".into(),
        "\"lower_cost\", \"greater_headroom\"".into(),
    ));
    l.task = Some((
        "\"deny\": []".into(),
        "\"subscription\", \"greater_headroom\"".into(),
    ));
    let v = snap(&l);
    let c = v.compose_for_account(&acct()).unwrap();
    assert_eq!(
        c.policy.preferences,
        vec![
            PreferenceKey::Subscription,
            PreferenceKey::LowerCost,
            PreferenceKey::GreaterHeadroom
        ]
    );
    // Contract layer contributes no preferences and appears last.
    assert_eq!(
        c.layers.last().unwrap(),
        &(pid("terms"), allocist::PolicyScope::Contract)
    );
}

#[test]
fn contract_layers_are_isolated_per_account() {
    let mut l = Layers::default();
    l.terms_hard = "\"terms\": [\"standard\"], \"spend_cap\": 10, \"deny\": [\"A\"]".into();
    l.terms2_hard = "\"terms\": [\"standard\"], \"spend_cap\": 1, \"deny\": [\"B\"]".into();
    let v = snap(&l);
    let c1 = v.compose_for_account(&acct()).unwrap();
    let c2 = v.compose_for_account(&acct2()).unwrap();
    assert_eq!(c1.policy.spend_cap.unwrap().get(), 10);
    assert_eq!(c2.policy.spend_cap.unwrap().get(), 1);
    assert_eq!(c1.policy.deny, set(&["A"]));
    assert_eq!(c2.policy.deny, set(&["B"]));
    assert_eq!(c1.provenance.spend_cap, Some(pid("terms")));
    assert_eq!(c2.provenance.spend_cap, Some(pid("terms2")));
}

#[test]
fn required_capabilities_union_task_and_layers_with_provenance() {
    let mut l = Layers::default();
    l.project = Some((
        "\"requires\": {\"workspace_write\": true, \"context_tokens\": 50}".into(),
        String::new(),
    ));
    l.task_requires = "\"tool_use\": true, \"context_tokens\": 10".into();
    let v = snap(&l);
    let c = v.compose_for_account(&acct()).unwrap();
    let req = c.policy.required_capabilities;
    assert!(req.workspace_write && req.tool_use);
    assert_eq!(req.context_tokens.get(), 50);
    assert_eq!(c.provenance.required.workspace_write, Some(pid("proj")));
    assert_eq!(c.provenance.required.context_tokens, Some(pid("proj")));
    // tool_use comes only from the task: no policy provenance.
    assert_eq!(c.provenance.required.tool_use, None);
}

#[test]
fn provenance_names_smallest_attaining_policy_not_smallest_overall() {
    let mut l = Layers::default();
    // baseline (smallest id) allows both; proj excludes B from allow.
    l.project = Some(("\"allow\": [\"A\"]".into(), String::new()));
    l.task = Some((
        "\"deny\": [\"B\"], \"data_classes\": [\"internal\"]".into(),
        String::new(),
    ));
    let v = snap(&l);
    let c = v.compose_for_account(&acct()).unwrap();
    assert_eq!(c.policy.allow, Some(set(&["A"])));
    assert_eq!(c.allow_policy(&rid("B")), Some(&pid("proj")));
    assert_eq!(c.deny_policy(&rid("B")), Some(&pid("taskpol")));
    // Task data class "public" is excluded by the task layer only.
    assert_eq!(
        c.provenance
            .data_classes
            .get(&allocist::DataClassId::try_new("public").unwrap()),
        Some(&pid("taskpol"))
    );
    // Deny B attained by taskpol only (baseline has no deny).
    assert_eq!(c.provenance.deny.get(&rid("B")), Some(&pid("taskpol")));
}

#[test]
fn preferences_do_not_change_hard_constraints() {
    let base = Layers::default();
    let mut variant = Layers::default();
    variant.org_prefs = "\"lower_cost\"".into();
    variant.project = Some((
        "\"spend_cap\": 42, \"regions\": [\"eu\"]".into(),
        "\"greater_headroom\", \"subscription\"".into(),
    ));
    let mut expected = snap(&variant).compose_for_account(&acct()).unwrap();
    let mut baseline_layers = Layers::default();
    baseline_layers.project = variant.project.clone();
    let mut actual = snap(&baseline_layers).compose_for_account(&acct()).unwrap();
    expected.policy.preferences.clear();
    actual.policy.preferences.clear();
    assert_eq!(expected.policy, actual.policy);
    assert_eq!(expected.provenance, actual.provenance);
    let _ = base;
}

#[test]
fn permutation_of_unordered_maps_and_manifest_preserves_composition() {
    let mut l = Layers::default();
    l.project = Some((
        "\"deny\": [\"A\"], \"spend_cap\": 7".into(),
        "\"lower_cost\"".into(),
    ));
    let a = snap(&l).compose_for_account(&acct()).unwrap();
    l.reverse_order = true;
    let b = snap(&l).compose_for_account(&acct()).unwrap();
    assert_eq!(a, b);

    let v = snap(&l);
    assert!(v
        .compose_for_account(&AccountId::try_new("nope").unwrap())
        .is_none());
}

#[test]
fn tightening_never_expands_the_hard_allowed_set() {
    // Effective hard-passing set from composed fields only:
    // (allow or universe) minus deny.
    let universe = set(&["A", "B"]);
    let effective = |l: &Layers| -> BTreeSet<ResourceId> {
        let v = snap(l);
        let c = v.compose_for_account(&acct()).unwrap();
        let allowed = c.policy.allow.unwrap_or_else(|| universe.clone());
        allowed.difference(&c.policy.deny).cloned().collect()
    };
    let base = effective(&Layers::default());
    assert_eq!(base, universe);

    // Deterministic pseudo-random tightening sweep (LCG, no crates).
    let mut state: u64 = 0x1234_5678;
    let mut next = move || {
        state = state.wrapping_mul(6364136223846793005).wrapping_add(1);
        (state >> 33) as u32
    };
    for _ in 0..200 {
        let bits = next();
        let mut l = Layers::default();
        let mut deny: Vec<&str> = Vec::new();
        if bits & 1 != 0 {
            deny.push("A");
        }
        if bits & 2 != 0 {
            deny.push("B");
        }
        if bits & 4 != 0 {
            l.org_prefs = "\"lower_cost\", \"greater_headroom\"".into();
        }
        if deny.is_empty() {
            continue;
        }
        let deny_json = deny
            .iter()
            .map(|d| format!("\"{d}\""))
            .collect::<Vec<_>>()
            .join(", ");
        l.project = Some((format!("\"deny\": [{deny_json}]"), String::new()));
        let tightened = effective(&l);
        assert!(
            tightened.is_subset(&base),
            "tightened {tightened:?} not subset of base {base:?}"
        );
        // Deny union: every denied resource is recorded with provenance.
        let v = snap(&l);
        let c = v.compose_for_account(&acct()).unwrap();
        for d in &deny {
            assert!(c.policy.deny.contains(&rid(d)));
            assert_eq!(c.deny_policy(&rid(d)), Some(&pid("proj")));
        }
    }
}

#[test]
fn contradictory_constraints_are_composed_not_rejected() {
    let mut l = Layers::default();
    l.org_hard = "\"allow\": [\"A\"], \"data_classes\": [\"public\"], \"earliest_start\": 200, \"latest_start\": 100".into();
    let v = snap(&l);
    let c = v.compose_for_account(&acct()).unwrap();
    assert_eq!(c.policy.allow, Some(set(&["A"])));
    assert_eq!(c.policy.earliest_start.unwrap().get(), 200);
    assert_eq!(c.policy.latest_start.unwrap().get(), 100);
}
