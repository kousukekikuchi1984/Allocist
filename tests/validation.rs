//! Validation tests for Allocist schema 0.1 / algorithm 1.
//!
//! Expected error sets below are derived from the frozen contract
//! (contracts/v0.1/README.md), not from the implementation. The two
//! frozen invalid examples are asserted exactly.

use allocist::error::MAX_AMOUNT;
use allocist::ids::{
    AccountId, Amount, ArithmeticError, Currency, PoolId, QuotaUnitId, ResourceId, Selector,
    WindowId,
};
use allocist::model::{
    CandidateDisposition, CandidateEvaluation, ComposedPolicy, EvaluationReason, ExclusionCode,
    FactKind, Metric, Money, PreferenceKey, QuotaAmount, RankContribution, RankQuality, ReasonCode,
};
use allocist::{validate_input, ErrorCode, InputErrors};
use std::collections::BTreeSet;

const DIR: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/contracts/v0.1/examples");

fn example(name: &str) -> String {
    std::fs::read_to_string(format!("{DIR}/{name}")).expect("frozen example")
}

fn selected() -> String {
    example("selected.input.json")
}

fn errs(input: &str) -> InputErrors {
    validate_input(input.as_bytes()).expect_err("expected invalid input")
}

fn pairs(e: &InputErrors) -> Vec<(String, ErrorCode)> {
    e.errors()
        .iter()
        .map(|x| (x.path().to_owned(), x.code()))
        .collect()
}

fn replace_nth(s: &str, from: &str, to: &str, n: usize) -> String {
    let mut out = String::new();
    let mut rest = s;
    for _ in 0..n {
        let idx = rest.find(from).expect("pattern present");
        out.push_str(&rest[..idx + from.len()]);
        rest = &rest[idx + from.len()..];
    }
    let idx = rest.find(from).expect("pattern present");
    out.push_str(&rest[..idx]);
    out.push_str(to);
    out.push_str(&rest[idx + from.len()..]);
    out
}

#[test]
fn frozen_valid_examples_validate() {
    for name in ["selected", "deferred", "rejected"] {
        let input = validate_input(example(&format!("{name}.input.json")).as_bytes());
        assert!(input.is_ok(), "{name}: {input:?}");
        let v = input.unwrap();
        assert_eq!(v.evaluated_at().get(), 100);
        assert_eq!(v.task().id().as_str(), "T1");
        assert!(v.resource(&ResourceId::try_new("A").unwrap()).is_some());
    }
}

#[test]
fn frozen_wrong_type_exact() {
    let e = errs(&example("wrong-type.input.json"));
    assert_eq!(
        pairs(&e),
        vec![("/evaluated_at".to_owned(), ErrorCode::Shape)]
    );
}

#[test]
fn frozen_missing_account_exact() {
    let e = errs(&example("missing-account.input.json"));
    assert_eq!(
        pairs(&e),
        vec![("/resources/A/account".to_owned(), ErrorCode::Reference)]
    );
    let json = e.to_json();
    assert!(json.contains("\"/resources/A/account\""));
    assert!(json.ends_with('\n'));
}

// --- parsing stage -----------------------------------------------------

#[test]
fn nested_duplicate_keys() {
    // Duplicate inside task.requires.
    let s = selected().replacen("\"requires\": {}", "\"requires\": {}, \"requires\": {}", 1);
    assert_eq!(
        pairs(&errs(&s)),
        vec![("/task/requires".to_owned(), ErrorCode::Duplicate)]
    );
    // Duplicate inside agent capabilities (deeper nesting).
    let s2 = selected().replacen(
        "\"capabilities\": {\n        \"exact_selection\": true\n      }",
        "\"capabilities\": {\n        \"exact_selection\": true,\n        \"exact_selection\": false\n      }",
        1,
    );
    let p = pairs(&errs(&s2));
    assert!(
        p.iter().any(|(path, code)| {
            *code == ErrorCode::Duplicate && path == "/agents/agent1/capabilities/exact_selection"
        }),
        "{p:?}"
    );
}

#[test]
fn duplicate_unknown_key_is_not_echoed() {
    let s = selected().replacen(
        "{",
        "{\n  \"topsecretvalue\": 1,\n  \"topsecretvalue\": 2,",
        1,
    );
    let e = errs(&s);
    assert!(!e.to_json().contains("topsecretvalue"));
    assert!(pairs(&e)
        .iter()
        .all(|(p, c)| *c == ErrorCode::Duplicate && p.is_empty()));
}

#[test]
fn size_boundary_exactly_one_mib() {
    let base = selected();
    let pad = 1_048_576usize - base.len();
    let exact = format!("{base}{}", " ".repeat(pad));
    assert_eq!(exact.len(), 1_048_576);
    assert!(validate_input(exact.as_bytes()).is_ok());
    let over = format!("{exact} ");
    assert_eq!(pairs(&errs(&over)), vec![("".to_owned(), ErrorCode::Size)]);
}

#[test]
fn invalid_utf8_and_syntax() {
    assert_eq!(
        pairs(&validate_input(&[0xff, 0xfe]).unwrap_err()),
        vec![("".to_owned(), ErrorCode::Syntax)]
    );
    let s = selected().replacen("\"evaluated_at\": 100", "\"evaluated_at\": 10", 1);
    // Truncated document is a syntax error at the document path.
    let truncated = &s[..s.len() - 100];
    assert!(pairs(&errs(truncated))
        .iter()
        .all(|(_, c)| *c == ErrorCode::Syntax));
}

#[test]
fn deeply_nested_input_is_syntax_error_not_crash() {
    let deep = format!("{}{}", "[".repeat(500), "]".repeat(500));
    assert_eq!(
        pairs(&errs(&deep)),
        vec![("".to_owned(), ErrorCode::Syntax)]
    );
}

#[test]
fn integer_token_forms() {
    for bad in ["100.0", "1e2", "100.5"] {
        let s = selected().replacen(
            "\"evaluated_at\": 100",
            &format!("\"evaluated_at\": {bad}"),
            1,
        );
        assert_eq!(
            pairs(&errs(&s)),
            vec![("/evaluated_at".to_owned(), ErrorCode::Syntax)],
            "{bad}"
        );
    }
    // Negative and over-limit integers are structure (shape) failures.
    let neg = selected().replacen("\"evaluated_at\": 100", "\"evaluated_at\": -1", 1);
    assert_eq!(
        pairs(&errs(&neg)),
        vec![("/evaluated_at".to_owned(), ErrorCode::Shape)]
    );
    let big = selected().replacen(
        "\"evaluated_at\": 100",
        &format!("\"evaluated_at\": {}", MAX_AMOUNT + 1),
        1,
    );
    assert_eq!(
        pairs(&errs(&big)),
        vec![("/evaluated_at".to_owned(), ErrorCode::Shape)]
    );
    // Leading zeros are malformed JSON.
    let lz = selected().replacen("\"evaluated_at\": 100", "\"evaluated_at\": 0100", 1);
    assert!(pairs(&errs(&lz))
        .iter()
        .all(|(_, c)| *c == ErrorCode::Syntax));
}

#[test]
fn stage_precedence_version_beats_structure_but_not_parsing() {
    // Wrong version + wrong type: only VERSION.
    let s = selected()
        .replacen(
            "\"schema_version\": \"0.1\"",
            "\"schema_version\": \"0.2\"",
            1,
        )
        .replacen("\"evaluated_at\": 100", "\"evaluated_at\": \"100\"", 1);
    assert_eq!(
        pairs(&errs(&s)),
        vec![("/schema_version".to_owned(), ErrorCode::Version)]
    );
    // Wrong version + duplicate key: only DUPLICATE (parsing first).
    let s2 = selected()
        .replacen(
            "\"schema_version\": \"0.1\"",
            "\"schema_version\": \"0.2\"",
            1,
        )
        .replacen("\"requires\": {}", "\"requires\": {}, \"requires\": {}", 1);
    assert!(pairs(&errs(&s2))
        .iter()
        .all(|(_, c)| *c == ErrorCode::Duplicate));
    // Oversize malformed input: only SIZE.
    let mut bad = vec![b'{'; 1_048_577];
    bad[0] = b'x';
    assert_eq!(
        pairs(&validate_input(&bad).unwrap_err()),
        vec![("".to_owned(), ErrorCode::Size)]
    );
}

// --- structure stage ---------------------------------------------------

#[test]
fn unknown_fields_and_values_are_not_echoed() {
    let s = selected().replacen("{", "{\n  \"api_key_secret\": \"hunter2secret\",", 1);
    let e = errs(&s);
    let json = e.to_json();
    assert!(!json.contains("hunter2secret"));
    assert!(!json.contains("api_key_secret"));
    assert_eq!(pairs(&e), vec![("".to_owned(), ErrorCode::Shape)]);

    let s2 = selected().replacen(
        "\"evaluated_at\": 100",
        "\"evaluated_at\": \"supersecretvalue\"",
        1,
    );
    let e2 = errs(&s2);
    assert!(!e2.to_json().contains("supersecretvalue"));
    assert!(!format!("{e2}").contains("supersecretvalue"));
}

#[test]
fn invalid_map_key_uses_parent_path() {
    let s = selected().replacen(
        "\"resources\": {\n    \"A\": {",
        "\"resources\": {\n    \"bad key secret\": {",
        1,
    );
    let e = errs(&s);
    assert!(!e.to_json().contains("secret"), "{}", e.to_json());
    assert!(pairs(&e)
        .iter()
        .any(|(p, c)| p == "/resources" && *c == ErrorCode::Shape));
}

#[test]
fn duplicate_set_elements_are_shape_errors() {
    let s = selected().replacen(
        "\"allow\": [\n          \"A\"\n        ]",
        "\"allow\": [\n          \"A\",\n          \"A\"\n        ]",
        1,
    );
    assert_eq!(
        pairs(&errs(&s)),
        vec![("/policies/baseline/hard/allow".to_owned(), ErrorCode::Shape)]
    );
}

#[test]
fn selector_byte_length_multibyte() {
    let ok_selector = "é".repeat(128); // 256 UTF-8 bytes
    let s = selected().replace("\"demo/m\"", &format!("\"{ok_selector}\""));
    assert!(validate_input(s.as_bytes()).is_ok());
    let v = validate_input(s.as_bytes()).unwrap();
    assert_eq!(
        v.resource(&ResourceId::try_new("A").unwrap())
            .unwrap()
            .selector()
            .byte_len(),
        256
    );

    let long_selector = "é".repeat(129); // 129 chars, 258 bytes
    let s2 = selected().replace("\"demo/m\"", &format!("\"{long_selector}\""));
    // Both the resource selector and the advertised copy are oversized.
    assert_eq!(
        pairs(&errs(&s2)),
        vec![
            ("/resources/A/selector".to_owned(), ErrorCode::Selector),
            (
                "/state/resources/A/discovery/value/advertised/0".to_owned(),
                ErrorCode::Selector
            ),
        ]
    );
}

#[test]
fn selector_control_characters() {
    let s = selected().replacen(
        "\"selector\": \"demo/m\"",
        "\"selector\": \"demo/\\u0001m\"",
        1,
    );
    assert_eq!(
        pairs(&errs(&s)),
        vec![("/resources/A/selector".to_owned(), ErrorCode::Shape)]
    );
}

#[test]
fn exact_selector_bytes_preserved() {
    let weird = " demo/mødél ";
    let s = selected().replace("\"demo/m\"", &format!("\"{weird}\""));
    let v = validate_input(s.as_bytes()).expect("valid selector");
    let r = v.resource(&ResourceId::try_new("A").unwrap()).unwrap();
    assert_eq!(r.selector().as_str(), weird);
    assert_eq!(r.selector().as_bytes(), weird.as_bytes());
}

// --- semantics: references, manifest, capability, discovery, quota ---

fn policy_allow_add(s: &str, extra_hard: &str) -> String {
    s.replacen(
        "\"allow\": [\n          \"A\"\n        ]",
        &format!("\"allow\": [\n          \"A\"\n        ],\n        {extra_hard}"),
        1,
    )
}

#[test]
fn dangling_references_each_namespace() {
    // task.model
    let s = selected().replacen(
        "\"requires\": {}",
        "\"requires\": {},\n    \"model\": \"missing\"",
        1,
    );
    assert!(pairs(&errs(&s)).contains(&("/task/model".to_owned(), ErrorCode::Reference)));
    // resource.pool
    let s = selected().replacen(
        "\"assurance\": \"request_only\"",
        "\"pool\": \"missingpool\",\n      \"assurance\": \"request_only\"",
        1,
    );
    assert!(pairs(&errs(&s)).contains(&("/resources/A/pool".to_owned(), ErrorCode::Reference)));
    // policy allow list
    let s = selected().replacen(
        "\"allow\": [\n          \"A\"\n        ]",
        "\"allow\": [\n          \"A\",\n          \"ZZZ\"\n        ]",
        1,
    );
    assert!(pairs(&errs(&s)).contains(&(
        "/policies/baseline/hard/allow/1".to_owned(),
        ErrorCode::Reference
    )));
    // state budgets key (must be an account)
    let s = selected().replacen(
        "\"budgets\": {}",
        "\"budgets\": {\"nope\": {\"kind\": \"unknown\", \"reason\": \"absent\"}}",
        1,
    );
    assert!(pairs(&errs(&s)).contains(&("/state/budgets/nope".to_owned(), ErrorCode::Reference)));
    // account contract reference
    let s = selected().replacen(
        "\"contract\": \"terms\"",
        "\"contract\": \"missingterms\"",
        1,
    );
    assert!(
        pairs(&errs(&s)).contains(&("/accounts/acct/contract".to_owned(), ErrorCode::Reference))
    );
}

#[test]
fn manifest_and_layer_targeting() {
    // Manifest no longer equals policy keys.
    let s = selected().replacen(
        "\"manifest\": [\n    \"baseline\",\n    \"terms\"\n  ]",
        "\"manifest\": [\n    \"baseline\"\n  ]",
        1,
    );
    assert!(pairs(&errs(&s)).contains(&("/manifest".to_owned(), ErrorCode::Manifest)));
    // Organization policy mistargeted.
    let s = selected().replacen("\"target\": \"org\"", "\"target\": \"other\"", 1);
    assert!(
        pairs(&errs(&s)).contains(&("/policies/baseline/target".to_owned(), ErrorCode::Manifest))
    );
    // Contract policy mistargeted (account acct with target otheracct).
    let s = selected().replacen("\"target\": \"acct\"", "\"target\": \"otheracct\"", 1);
    assert!(pairs(&errs(&s)).contains(&("/policies/terms/target".to_owned(), ErrorCode::Manifest)));
}

#[test]
fn missing_organization_policy_is_manifest_error() {
    // No organization-scoped layer remains: MANIFEST at /policies.
    let s = selected().replacen("\"scope\": \"organization\"", "\"scope\": \"project\"", 1);
    let p = pairs(&errs(&s));
    assert!(
        p.contains(&("/policies".to_owned(), ErrorCode::Manifest)),
        "{p:?}"
    );
}

#[test]
fn provider_mismatch_is_context_error() {
    // Resource provider must equal its account's provider.
    let s = selected().replacen(
        "\"provider\": \"vendor\",\n      \"account\": \"acct\"",
        "\"provider\": \"other-vendor\",\n      \"account\": \"acct\"",
        1,
    );
    // "other-vendor" is not in providers, so add it as a provider entry
    // by renaming the account's provider instead: keep it simple and
    // check the CONTEXT pair via account-provider swap below.
    let _ = s;
    let s2 = selected().replacen(
        "\"accounts\": {\n    \"acct\": {\n      \"provider\": \"vendor\"",
        "\"accounts\": {\n    \"acct\": {\n      \"provider\": \"vendor2\"",
        1,
    )
    .replacen(
        "\"providers\": {\n    \"vendor\": {",
        "\"providers\": {\n    \"vendor2\": {\n      \"service\": \"inference\"\n    },\n    \"vendor\": {",
        1,
    );
    assert!(pairs(&errs(&s2)).contains(&("/resources/A/provider".to_owned(), ErrorCode::Context)));
}

#[test]
fn capability_bounds_and_exact_selection_requirement() {
    // Resource without exact_selection.
    let s = selected().replacen(
        "\"capabilities\": {\n        \"exact_selection\": true\n      },\n      \"assurance\"",
        "\"capabilities\": {},\n      \"assurance\"",
        1,
    );
    assert!(pairs(&errs(&s)).contains(&(
        "/resources/A/capabilities/exact_selection".to_owned(),
        ErrorCode::Capability
    )));
    // Resource tool_use above the model's declaration.
    let s = selected().replacen(
        "\"capabilities\": {\n        \"exact_selection\": true\n      },\n      \"assurance\"",
        "\"capabilities\": {\n        \"exact_selection\": true,\n        \"tool_use\": true\n      },\n      \"assurance\"",
        1,
    );
    assert!(pairs(&errs(&s)).contains(&(
        "/resources/A/capabilities/tool_use".to_owned(),
        ErrorCode::Capability
    )));
    // Resource context_tokens above the model's declaration.
    let s = selected().replacen(
        "\"capabilities\": {\n        \"exact_selection\": true\n      },\n      \"assurance\"",
        "\"capabilities\": {\n        \"exact_selection\": true,\n        \"context_tokens\": 5\n      },\n      \"assurance\"",
        1,
    );
    assert!(pairs(&errs(&s)).contains(&(
        "/resources/A/capabilities/context_tokens".to_owned(),
        ErrorCode::Capability
    )));
}

#[test]
fn discovery_context_binding_and_unsupported_shape() {
    // Profile mismatch inside the discovery value.
    let s = replace_nth(
        &selected(),
        "\"profile\": \"isolated\"",
        "\"profile\": \"other\"",
        1,
    );
    assert!(pairs(&errs(&s)).contains(&(
        "/state/resources/A/discovery/value/profile".to_owned(),
        ErrorCode::Context
    )));
    // selection_supported=false with complete=true violates the
    // incomplete-empty requirement for unsupported selection.
    let s = replace_nth(
        &selected(),
        "\"selection_supported\": true",
        "\"selection_supported\": false",
        0,
    );
    assert!(pairs(&errs(&s)).contains(&(
        "/state/resources/A/discovery/value".to_owned(),
        ErrorCode::Context
    )));
}

#[test]
fn quota_reserve_requires_demand_even_when_zero() {
    let s = policy_allow_add(&selected(), "\"quota_reserve\": 0");
    assert!(pairs(&errs(&s)).contains(&("/task/demand".to_owned(), ErrorCode::Unit)));
}

#[test]
fn quota_demand_plus_reserve_overflow() {
    let s = selected().replacen(
        "\"requires\": {}",
        &format!("\"requires\": {{}},\n    \"demand\": {MAX_AMOUNT}"),
        1,
    );
    let s = policy_allow_add(&s, "\"quota_reserve\": 1");
    assert!(pairs(&errs(&s)).contains(&(
        "/policies/baseline/hard/quota_reserve".to_owned(),
        ErrorCode::Overflow
    )));
}

// --- evidence normalization and time -----------------------------------

#[test]
fn expiry_equality_normalizes_to_stale() {
    // All facts expire at 110 in the example; move availability to 100.
    let s = replace_nth(&selected(), "\"expires_at\": 110", "\"expires_at\": 100", 0);
    let v = validate_input(s.as_bytes()).expect("valid");
    let st = v.resource_state(&ResourceId::try_new("A").unwrap());
    assert_eq!(st.availability().kind(), FactKind::Stale);
    assert!(st.availability().value().is_none());
    assert_eq!(st.discovery().kind(), FactKind::Observed);
}

#[test]
fn observed_and_estimated_stay_fresh_until_expiry() {
    let v = validate_input(selected().as_bytes()).unwrap();
    let st = v.resource_state(&ResourceId::try_new("A").unwrap());
    assert_eq!(st.availability().kind(), FactKind::Observed);
    let s = replace_nth(
        &selected(),
        "\"availability\": {\n          \"kind\": \"observed\"",
        "\"availability\": {\n          \"kind\": \"estimated\"",
        0,
    );
    let v2 = validate_input(s.as_bytes()).unwrap();
    assert_eq!(
        v2.resource_state(&ResourceId::try_new("A").unwrap())
            .availability()
            .kind(),
        FactKind::Estimated
    );
}

#[test]
fn future_fact_and_bad_intervals_are_time_errors() {
    // as_of in the future (first fact is availability).
    let s = replace_nth(&selected(), "\"as_of\": 90", "\"as_of\": 101", 0);
    assert!(pairs(&errs(&s)).contains(&(
        "/state/resources/A/availability/as_of".to_owned(),
        ErrorCode::Time
    )));
    // as_of == expires_at.
    let s = replace_nth(&selected(), "\"as_of\": 90", "\"as_of\": 110", 0);
    assert!(pairs(&errs(&s)).iter().any(|(p, c)| {
        *c == ErrorCode::Time && p.starts_with("/state/resources/A/availability")
    }));
    // Explicit stale whose expiry is still in the future.
    let s = selected().replacen(
        "\"availability\": {\n          \"kind\": \"observed\",\n          \"source\": \"host\",\n          \"as_of\": 90,\n          \"expires_at\": 110,\n          \"value\": \"ready\"\n        }",
        "\"availability\": {\n          \"kind\": \"stale\",\n          \"previous_kind\": \"observed\",\n          \"source\": \"host\",\n          \"as_of\": 90,\n          \"expires_at\": 110\n        }",
        1,
    );
    assert!(pairs(&errs(&s)).contains(&(
        "/state/resources/A/availability/expires_at".to_owned(),
        ErrorCode::Time
    )));
    // Explicit stale expiring exactly at evaluation time is valid.
    let s_ok = s.replacen("\"expires_at\": 110", "\"expires_at\": 100", 1);
    let v = validate_input(s_ok.as_bytes()).expect("valid stale");
    assert_eq!(
        v.resource_state(&ResourceId::try_new("A").unwrap())
            .availability()
            .kind(),
        FactKind::Stale
    );
}

#[test]
fn absent_telemetry_stays_unknown() {
    // Empty per-resource state object.
    let s = selected().replacen(
        "\"A\": {\n        \"availability\": {",
        "\"A\": {},\n        \"unused\": {\n        \"availability\": {",
        1,
    );
    // The simpler robust variant: drop the whole state entry for A by
    // using the generated snapshot below instead.
    let _ = s;
    let gen = generated(&["A"], "agent1", false, &["policy"]);
    let v = validate_input(gen.as_bytes()).expect("valid without telemetry");
    let st = v.resource_state(&ResourceId::try_new("A").unwrap());
    assert_eq!(st.availability().kind(), FactKind::Unknown);
    assert_eq!(st.discovery().kind(), FactKind::Unknown);
    assert_eq!(st.cost().kind(), FactKind::Unknown);
    assert_eq!(
        v.budget_fact(&AccountId::try_new("acct").unwrap()).kind(),
        FactKind::Unknown
    );
}

// --- valid routing problems are not validation errors -------------------

#[test]
fn empty_catalog_and_impossible_window_validate() {
    let gen = generated(&[], "agent1", false, &["policy"]);
    let v = validate_input(gen.as_bytes()).expect("empty catalog is valid");
    assert!(v.resources().is_empty());

    // Impossible window (earliest == latest) is a routing outcome.
    let s = selected().replacen(
        "\"requires\": {}",
        "\"requires\": {},\n    \"earliest_start\": 120,\n    \"latest_start\": 120",
        1,
    );
    assert!(validate_input(s.as_bytes()).is_ok());

    // Missing project membership in the account is a denial for the
    // router, not an invalid snapshot.
    let s = selected().replacen(
        "\"projects\": [\n        \"p\"\n      ]",
        "\"projects\": []",
        1,
    );
    assert!(validate_input(s.as_bytes()).is_ok());
}

// --- generated catalogs: limits, ordering, shared scopes ---------------

fn generated(ids: &[&str], agent: &str, with_pool: bool, _unused: &[&str]) -> String {
    let allow: Vec<String> = ids.iter().map(|i| format!("\"{i}\"")).collect();
    let resources: Vec<String> = ids
        .iter()
        .map(|id| {
            format!(
                "\"{id}\": {{\"agent\": \"{agent}\", \"model\": \"m\", \"selector\": \"demo/{}\", \"provider\": \"vendor\", \"account\": \"acct\", \"profile\": \"isolated\", \"region\": \"jp\", \"data_classes\": [\"public\"], \"terms\": \"standard\", \"capabilities\": {{\"exact_selection\": true}}{}, \"assurance\": \"request_only\"}}",
                id.to_lowercase(),
                if with_pool { ", \"pool\": \"pool1\"" } else { "" }
            )
        })
        .collect();
    let template = r#"{"schema_version": "0.1", "algorithm_version": "1", "snapshot_id": "gen", "evaluated_at": 100, "catalog_revision": "r1", "organization": "org", "task": {"id": "T1", "project": "p", "data_class": "public", "requires": {}, "demand": 5}, "manifest": ["baseline", "terms"], "policies": {"baseline": {"revision": "r1", "scope": "organization", "target": "org", "hard": {"allow": [__ALLOW__], "data_classes": ["public"], "quota_reserve": 0}, "preferences": ["subscription"]}, "terms": {"revision": "t1", "scope": "contract", "target": "acct", "hard": {"terms": ["standard"]}}}, "currency": "USD", "quota_unit": "requests", "window": "w1", "pools": [__POOLS__], "agents": {"agent1": {"launcher": "codex", "adapter_version": "2.13.0", "capabilities": {"exact_selection": true}}}, "models": {"m": {"capabilities": {}}}, "providers": {"vendor": {"service": "inference"}}, "accounts": {"acct": {"provider": "vendor", "plan": "subscription", "contract": "terms", "projects": ["p"]}}, "resources": {__RESOURCES__}, "state": {"resources": {}, "budgets": {}, "quotas": {}}}"#;
    template
        .replace("__ALLOW__", &allow.join(", "))
        .replace("__POOLS__", if with_pool { "\"pool1\"" } else { "" })
        .replace("__RESOURCES__", &resources.join(", "))
}

#[test]
fn candidate_limit_256_ok_257_shape() {
    let ids: Vec<String> = (0..256).map(|i| format!("R{i:03}")).collect();
    let refs: Vec<&str> = ids.iter().map(String::as_str).collect();
    let v = validate_input(generated(&refs, "agent1", false, &[]).as_bytes())
        .expect("256 candidates valid");
    assert_eq!(v.resources().len(), 256);

    let ids257: Vec<String> = (0..257).map(|i| format!("R{i:03}")).collect();
    let refs257: Vec<&str> = ids257.iter().map(String::as_str).collect();
    let p = pairs(&errs(&generated(&refs257, "agent1", false, &[])));
    assert!(
        p.contains(&("/resources".to_owned(), ErrorCode::Shape)),
        "{p:?}"
    );
}

#[test]
fn error_limit_and_stable_ordering() {
    let ids: Vec<String> = (0..100).map(|i| format!("R{i:03}")).collect();
    let refs: Vec<&str> = ids.iter().map(String::as_str).collect();
    let e = errs(&generated(&refs, "missing-agent", false, &[]));
    assert_eq!(e.len(), 64);
    let mut sorted = e.errors().to_vec();
    sorted.sort();
    assert_eq!(e.errors(), sorted.as_slice());

    // Reversed catalog order yields the identical error list.
    let mut reversed = refs.clone();
    reversed.reverse();
    let e2 = errs(&generated(&reversed, "missing-agent", false, &[]));
    assert_eq!(pairs(&e), pairs(&e2));
}

#[test]
fn shared_account_and_pool_resolve_to_single_facts() {
    let mut gen = generated(&["A", "B"], "agent1", true, &[]);
    gen = gen.replacen(
        "\"quotas\": {}",
        "\"quotas\": {\"pool1\": {\"kind\": \"observed\", \"source\": \"host\", \"as_of\": 90, \"expires_at\": 110, \"value\": 7}}",
        1,
    );
    let v = validate_input(gen.as_bytes()).expect("valid shared pool");
    let a = v.resource(&ResourceId::try_new("A").unwrap()).unwrap();
    let b = v.resource(&ResourceId::try_new("B").unwrap()).unwrap();
    assert_eq!(a.account(), b.account());
    assert_eq!(a.pool(), b.pool());
    let pool = PoolId::try_new("pool1").unwrap();
    let q = v.quota_fact(&pool);
    assert_eq!(q.kind(), FactKind::Observed);
    assert_eq!(q.value().unwrap().value().get(), 7);
    assert_eq!(q.value().unwrap().pool(), &pool);
}

// --- typed arithmetic and units -----------------------------------------

#[test]
fn checked_amount_arithmetic_and_overflow() {
    let max = Amount::new(MAX_AMOUNT).unwrap();
    let one = Amount::new(1).unwrap();
    assert_eq!(max.checked_add(one), Err(ArithmeticError::Overflow));
    assert_eq!(Amount::new(MAX_AMOUNT + 1), Err(ArithmeticError::Overflow));
    assert_eq!(one.checked_sub(max), Err(ArithmeticError::Underflow));
    assert_eq!(max.checked_add(Amount::ZERO), Ok(max));
}

#[test]
fn incompatible_units_are_rejected_without_wire_fields() {
    let usd = Currency::try_new("USD").unwrap();
    let eur = Currency::try_new("EUR").unwrap();
    let five = Amount::new(5).unwrap();
    let a = Money::new(usd.clone(), five);
    let b = Money::new(eur, five);
    assert_eq!(a.checked_add(&b), Err(ArithmeticError::UnitMismatch));
    assert_eq!(
        a.checked_add(&Money::new(usd.clone(), five))
            .unwrap()
            .micros()
            .get(),
        10
    );

    let pool1 = PoolId::try_new("pool1").unwrap();
    let pool2 = PoolId::try_new("pool2").unwrap();
    let unit = QuotaUnitId::try_new("requests").unwrap();
    let window = WindowId::try_new("w1").unwrap();
    let other_window = WindowId::try_new("w2").unwrap();
    let q1 = QuotaAmount::new(
        pool1.clone(),
        unit.clone(),
        window.clone(),
        Amount::new(9).unwrap(),
    );
    let demand = QuotaAmount::new(
        pool1.clone(),
        unit.clone(),
        window.clone(),
        Amount::new(5).unwrap(),
    );
    assert_eq!(q1.headroom(&demand), Ok(4));
    let wrong_pool = QuotaAmount::new(pool2, unit.clone(), window.clone(), Amount::new(5).unwrap());
    assert_eq!(q1.headroom(&wrong_pool), Err(ArithmeticError::UnitMismatch));
    let wrong_window = QuotaAmount::new(pool1, unit, other_window, Amount::new(5).unwrap());
    assert_eq!(
        q1.checked_add(&wrong_window),
        Err(ArithmeticError::UnitMismatch)
    );
}

#[test]
fn selector_type_validation() {
    assert!(Selector::try_new("demo/m").is_ok());
    assert_eq!(Selector::try_new(""), Err(allocist::SelectorError::Empty));
    assert_eq!(
        Selector::try_new(&"x".repeat(257)),
        Err(allocist::SelectorError::TooLong)
    );
    assert_eq!(
        Selector::try_new("a\u{7f}b"),
        Err(allocist::SelectorError::ControlCharacter)
    );
}

// --- shared types for #5/#6 ---------------------------------------------

#[test]
fn composed_and_candidate_types_consumable_without_reparsing() {
    let v = validate_input(selected().as_bytes()).unwrap();
    let acct = AccountId::try_new("acct").unwrap();
    let layers = v.policy_layers_for_account(&acct).unwrap();
    assert_eq!(layers.organization_id.as_str(), "baseline");
    assert_eq!(layers.contract_id.as_str(), "terms");
    assert!(layers.project.is_none() && layers.task.is_none());

    let rid = ResourceId::try_new("A").unwrap();
    let composed = ComposedPolicy {
        allow: Some(BTreeSet::from([rid.clone()])),
        preferences: vec![PreferenceKey::Subscription],
        ..Default::default()
    };
    assert!(composed.allow.as_ref().unwrap().contains(&rid));

    let eval = CandidateEvaluation {
        resource: rid.clone(),
        evidence: BTreeSet::from([Metric::Availability, Metric::Discovery]),
        disposition: CandidateDisposition::Eligible,
        reasons: vec![EvaluationReason {
            code: ReasonCode::Exclusion(ExclusionCode::ContractDenied),
            policy: Some(allocist::PolicyId::try_new("baseline").unwrap()),
            metric: None,
        }],
        recheck_hint: None,
        rank: vec![RankContribution {
            key: PreferenceKey::Subscription,
            quality: RankQuality::Static,
            value: Some(0),
        }],
    };
    assert_eq!(eval.disposition.as_str(), "eligible");
    assert_eq!(eval.reasons[0].code.as_str(), "CONTRACT_DENIED");
    assert_eq!(eval.rank[0].value, Some(0));

    let facts = v.candidate_facts(&rid).unwrap();
    assert_eq!(facts.resource.selector().as_str(), "demo/m");
    assert_eq!(v.binding_for(&rid).unwrap().selector.as_str(), "demo/m");
    assert_eq!(facts.budget.kind(), FactKind::Unknown);
}
