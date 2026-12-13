//! Shared synthetic snapshot generator for integration tests.
//!
//! Snapshots are generated as JSON and run through the real
//! `validate_input`; expectations live in the consuming test files.

#![allow(clippy::field_reassign_with_default, dead_code)]

use allocist::{validate_input, ValidatedInput};
use std::collections::BTreeSet;

pub fn obs(v: &str) -> String {
    format!("{{\"kind\": \"observed\", \"source\": \"host\", \"as_of\": 90, \"expires_at\": 110, \"value\": {v}}}")
}
pub fn obs_exp(v: &str, exp: u64) -> String {
    format!("{{\"kind\": \"observed\", \"source\": \"host\", \"as_of\": 90, \"expires_at\": {exp}, \"value\": {v}}}")
}
pub fn est(v: &str) -> String {
    format!("{{\"kind\": \"estimated\", \"source\": \"host\", \"as_of\": 90, \"expires_at\": 110, \"value\": {v}}}")
}
pub fn stale(exp: u64) -> String {
    format!("{{\"kind\": \"stale\", \"previous_kind\": \"observed\", \"source\": \"host\", \"as_of\": 90, \"expires_at\": {exp}}}")
}
pub const UNKNOWN: &str = "{\"kind\": \"unknown\", \"reason\": \"absent\"}";

pub fn disc(advertised: &str, complete: bool, supported: bool) -> String {
    format!(
        "{{\"profile\": \"isolated\", \"adapter_version\": \"2.13.0\", \"selection_supported\": {supported}, \"complete\": {complete}, \"advertised\": [{advertised}]}}"
    )
}

#[derive(Clone)]
pub struct Res {
    pub id: String,
    pub account: String,
    pub pool: Option<String>,
    pub charge: bool,
    pub enforced: bool,
    pub caps_extra: String,
    pub data_classes: String,
    pub region: String,
    pub terms: String,
    pub earliest: Option<u64>,
    pub latest: Option<u64>,
    pub availability: Option<String>,
    pub discovery: Option<String>,
    pub cost: Option<String>,
    pub ceiling: Option<String>,
}

impl Res {
    pub fn new(id: &str, account: &str) -> Self {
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
    pub fn window(&mut self, e: Option<u64>, l: Option<u64>) -> &mut Self {
        self.earliest = e;
        self.latest = l;
        self
    }
}

#[derive(Clone)]
pub struct Spec {
    pub org_hard: Option<String>,
    pub org_prefs: String,
    pub project: Option<String>,
    pub taskp: Option<String>,
    pub terms_hard: String,
    pub terms2_hard: String,
    pub task_extra: String,
    pub task_demand: Option<u64>,
    pub acct2_projects: String,
    pub resources: Vec<Res>,
    pub budgets: String,
    pub quotas: String,
    pub evaluated_at: u64,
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

pub fn build(spec: &Spec) -> ValidatedInput {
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
