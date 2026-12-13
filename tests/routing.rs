//! Deterministic routing tests (issue #7).
//!
//! Published examples are compared against the independent Python
//! oracle through `verification/oracle/compare.py` (both directions:
//! published decision vs Rust output, oracle output vs Rust output),
//! so a Rust-only success is never reported as oracle agreement.

#![allow(clippy::field_reassign_with_default)]

use allocist::model::{RejectedReason, RoutingOutcome};
use allocist::{route, validate_input};
use std::process::Command;

mod common;
use common::*;

const EXAMPLES: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/contracts/v0.1/examples");
const COMPARE: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/verification/oracle/compare.py"
);

fn run_compare(args: &[&str]) -> std::process::Output {
    Command::new("python3")
        .arg(COMPARE)
        .args(args)
        .output()
        .expect("python3 available")
}

#[test]
fn published_examples_match_oracle_and_published_decisions() {
    for name in ["selected", "deferred", "rejected"] {
        let input_path = format!("{EXAMPLES}/{name}.input.json");
        let expected_path = format!("{EXAMPLES}/{name}.decision.json");
        let text = std::fs::read_to_string(&input_path).unwrap();
        let decision = route(&validate_input(text.as_bytes()).unwrap());
        let rust_json = decision.to_canonical_json();

        let dir = std::env::temp_dir().join(format!("allocist-routing-{name}"));
        std::fs::create_dir_all(&dir).unwrap();
        let rust_path = dir.join("rust.decision.json");
        std::fs::write(&rust_path, &rust_json).unwrap();

        // Rust output vs the published frozen decision.
        let out = run_compare(&[&expected_path, rust_path.to_str().unwrap()]);
        assert_eq!(
            out.status.code(),
            Some(0),
            "{name} published: {}",
            String::from_utf8_lossy(&out.stdout)
        );
        // Independent oracle output vs Rust output.
        let out = run_compare(&[
            "--input",
            &input_path,
            "--expected",
            rust_path.to_str().unwrap(),
        ]);
        assert_eq!(
            out.status.code(),
            Some(0),
            "{name} oracle: {}",
            String::from_utf8_lossy(&out.stdout)
        );
    }
}

fn winner(spec: &Spec) -> String {
    match route(&build(spec)).outcome {
        RoutingOutcome::Selected { binding } => binding.resource.as_str().to_owned(),
        other => panic!("expected Selected, got {other:?}"),
    }
}

#[test]
fn subscription_preference_and_denied_preferred_route() {
    let mut spec = Spec::default();
    spec.resources = vec![Res::new("A", "acct"), Res::new("B", "acct2")];
    spec.project = Some("\"deny\": [\"A\"]".into());
    assert_eq!(winner(&spec), "B");
    let d = route(&build(&spec));
    let b = d
        .evaluations
        .iter()
        .find(|e| e.resource.as_str() == "B")
        .unwrap();
    assert_eq!(b.rank[0].value, Some(1)); // metered
    assert_eq!(b.rank[0].quality.as_str(), "static");
}

#[test]
fn lower_cost_orders_by_quality_then_value() {
    let mut spec = Spec::default();
    spec.resources = vec![Res::new("A", "acct"), Res::new("B", "acct2")];
    spec.org_prefs = "\"lower_cost\"".into();
    spec.resources[0].cost = Some(est("5"));
    spec.resources[1].cost = Some(obs("9"));
    // Observed (quality 0) beats estimated (quality 1), despite value.
    assert_eq!(winner(&spec), "B");

    spec.resources[0].cost = Some(obs("5"));
    assert_eq!(winner(&spec), "A");
    let d = route(&build(&spec));
    let a = d
        .evaluations
        .iter()
        .find(|e| e.resource.as_str() == "A")
        .unwrap();
    assert_eq!(a.rank[0].value, Some(5));
    assert_eq!(a.rank[0].quality.as_str(), "observed");
}

#[test]
fn greater_headroom_signed_and_unknown_demand() {
    let mut spec = Spec::default();
    spec.resources = vec![Res::new("A", "acct"), Res::new("B", "acct2")];
    spec.org_prefs = "\"greater_headroom\"".into();
    spec.resources[0].pool = Some("pool1".into());
    spec.resources[1].pool = Some("pool2".into());
    spec.quotas = "\"pool1\": {\"kind\": \"observed\", \"source\": \"host\", \"as_of\": 90, \"expires_at\": 110, \"value\": 3}, \"pool2\": {\"kind\": \"observed\", \"source\": \"host\", \"as_of\": 90, \"expires_at\": 110, \"value\": 4}".into();
    // Demand 5: headrooms -2 vs -1; greater (less negative) wins.
    assert_eq!(winner(&spec), "B");
    let d = route(&build(&spec));
    let a = d
        .evaluations
        .iter()
        .find(|e| e.resource.as_str() == "A")
        .unwrap();
    assert_eq!(a.rank[0].value, Some(-2));

    // No demand: headroom unknown for everyone, ID tie-break.
    spec.task_demand = None;
    assert_eq!(winner(&spec), "A");
    let d = route(&build(&spec));
    let a = d
        .evaluations
        .iter()
        .find(|e| e.resource.as_str() == "A")
        .unwrap();
    assert_eq!(a.rank[0].value, None);
    assert_eq!(a.rank[0].quality.as_str(), "unknown");
}

#[test]
fn all_tied_breaks_by_resource_id_regardless_of_catalog_order() {
    let mut spec = Spec::default();
    spec.resources = vec![Res::new("B", "acct"), Res::new("A", "acct")];
    let d = route(&build(&spec));
    // Evaluations are sorted by resource ID.
    assert_eq!(d.evaluations[0].resource.as_str(), "A");
    assert_eq!(d.evaluations[1].resource.as_str(), "B");
    assert_eq!(winner(&spec), "A");
}

#[test]
fn empty_catalog_rejected_no_resources() {
    let mut spec = Spec::default();
    spec.resources = Vec::new();
    let d = route(&build(&spec));
    assert!(d.evaluations.is_empty());
    assert_eq!(
        d.outcome,
        RoutingOutcome::Rejected {
            reasons: vec![RejectedReason::NoResources]
        }
    );
    assert!(d.to_canonical_json().contains("\"NO_RESOURCES\""));
}

#[test]
fn mixed_excluded_and_blocked_defers_with_binding_absent() {
    let mut spec = Spec::default();
    spec.resources = vec![Res::new("A", "acct"), Res::new("B", "acct2")];
    spec.project = Some("\"deny\": [\"A\"]".into());
    spec.resources[1].availability = Some(obs("{\"busy\": true, \"next_check\": 120}"));
    let d = route(&build(&spec));
    assert_eq!(
        d.outcome,
        RoutingOutcome::Deferred {
            blocked: vec![allocist::ResourceId::try_new("B").unwrap()],
            recheck_at: Some(allocist::Amount::new(120).unwrap()),
        }
    );
    assert!(!d.to_canonical_json().contains("binding"));
}

#[test]
fn recheck_hint_boundaries() {
    // Hint equal to the candidate cutoff is not strictly before it.
    let mut spec = Spec::default();
    spec.resources[0].availability = Some(obs("{\"busy\": true, \"next_check\": 120}"));
    spec.resources[0].window(None, Some(120));
    let d = route(&build(&spec));
    match d.outcome {
        RoutingOutcome::Deferred { recheck_at, .. } => assert_eq!(recheck_at, None),
        other => panic!("expected Deferred, got {other:?}"),
    }
    // One second later cutoff admits the hint.
    spec.resources[0].window(None, Some(121));
    let d = route(&build(&spec));
    match d.outcome {
        RoutingOutcome::Deferred { recheck_at, .. } => {
            assert_eq!(recheck_at.unwrap().get(), 120)
        }
        other => panic!("expected Deferred, got {other:?}"),
    }

    // Minimum across per-candidate hints.
    let mut spec = Spec::default();
    spec.resources = vec![Res::new("A", "acct"), Res::new("B", "acct2")];
    spec.resources[0].availability = Some(obs("{\"busy\": true, \"next_check\": 105}"));
    spec.resources[1].window(Some(120), None);
    let d = route(&build(&spec));
    match d.outcome {
        RoutingOutcome::Deferred {
            blocked,
            recheck_at,
        } => {
            assert_eq!(blocked.len(), 2);
            assert_eq!(recheck_at.unwrap().get(), 105);
        }
        other => panic!("expected Deferred, got {other:?}"),
    }

    // Untimed blocker: no hint invented.
    let mut spec = Spec::default();
    spec.resources[0].availability = None;
    let d = route(&build(&spec));
    match d.outcome {
        RoutingOutcome::Deferred { recheck_at, .. } => assert_eq!(recheck_at, None),
        other => panic!("expected Deferred, got {other:?}"),
    }
}

#[test]
fn rejected_reasons_are_sorted_unique_union() {
    let mut spec = Spec::default();
    spec.resources = vec![Res::new("A", "acct"), Res::new("B", "acct2")];
    spec.org_hard = Some(
        "\"allow\": [\"A\", \"B\"], \"data_classes\": [\"public\"], \"strict_model\": true, \"forbid_metered\": true".into(),
    );
    let d = route(&build(&spec));
    match d.outcome {
        RoutingOutcome::Rejected { reasons } => {
            let strs: Vec<&str> = reasons.iter().map(|r| r.as_str()).collect();
            assert_eq!(strs, vec!["ASSURANCE_INSUFFICIENT", "METERED_DENIED"]);
        }
        other => panic!("expected Rejected, got {other:?}"),
    }
}

#[test]
fn permutations_and_reruns_are_byte_identical() {
    let mut spec = Spec::default();
    spec.resources = vec![Res::new("A", "acct"), Res::new("B", "acct2")];
    spec.org_prefs = "\"lower_cost\", \"subscription\"".into();
    spec.resources[0].cost = Some(obs("3"));
    spec.resources[1].cost = Some(obs("9"));
    let first = route(&build(&spec)).to_canonical_json();
    let second = route(&build(&spec)).to_canonical_json();
    assert_eq!(first, second);

    spec.resources.reverse();
    let permuted = route(&build(&spec)).to_canonical_json();
    assert_eq!(first, permuted);
}

#[test]
fn canonical_json_shape() {
    let text = std::fs::read_to_string(format!("{EXAMPLES}/selected.input.json")).unwrap();
    let d = route(&validate_input(text.as_bytes()).unwrap());
    let json = d.to_canonical_json();
    assert!(json.ends_with('\n') && !json.ends_with("\n\n"));
    assert!(json.starts_with("{\"algorithm_version\":\"1\""));
    assert!(!json.contains("\": "), "no incidental spaces");
    assert!(!json.contains(", \""), "no incidental spaces");
    // Header echoes the snapshot.
    assert_eq!(d.header.snapshot_id.as_str(), "selected");
    assert_eq!(d.header.task_id.as_str(), "T1");
    assert_eq!(d.header.evaluated_at.get(), 100);
    assert_eq!(d.header.policy_revisions.len(), 2);
}

#[test]
fn invalid_input_never_becomes_a_decision() {
    let text = std::fs::read_to_string(format!("{EXAMPLES}/missing-account.input.json")).unwrap();
    assert!(validate_input(text.as_bytes()).is_err());
}
