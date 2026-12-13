//! Staged validation for schema 0.1 / algorithm 1.
//!
//! Stage precedence is frozen: size, parsing, version, structure,
//! semantics. Only the first failing stage is reported, with at most 64
//! errors sorted by path then code. Semantic derivative failures caused
//! by an unresolved reference are suppressed.

use crate::error::{
    ErrorCode, InputErrors, ValidationError, MAX_ADVERTISED, MAX_ENTRIES, MAX_INPUT_BYTES,
};
use crate::ids::{
    AccountId, AdapterVersionId, AgentId, Amount, CatalogRevision, ControlRefId, Currency,
    DataClassId, LauncherId, ModelId, OrganizationId, PolicyId, PolicyRevision, PolicyTargetId,
    PoolId, ProfileId, ProjectId, ProviderId, QuotaUnitId, ReasonId, RegionId, ResourceId,
    Selector, ServiceId, SnapshotId, SourceId, TaskId, TermsId, WindowId, WorkId,
};
use crate::json::{parse_utf8, Value, ALGORITHM_VERSION, SCHEMA_VERSION};
use crate::model::{
    Account, Agent, Assurance, Availability, BalanceFact, Capabilities, Discovery, Fact,
    FactSourceKind, HardRules, Model, Plan, Policy, PolicyScope, PreferenceKey, Provider, Resource,
    ResourceState, SnapshotState, Task, ValidatedInput,
};
use std::collections::{BTreeMap, BTreeSet};

type Errs = Vec<ValidationError>;

fn push(errors: &mut Errs, path: impl Into<String>, code: ErrorCode) {
    errors.push(ValidationError::new(path, code));
}

fn join(base: &str, seg: &str) -> String {
    format!("{base}/{seg}")
}

// ---------------------------------------------------------------------
// Small typed accessors over the parsed tree.
// ---------------------------------------------------------------------

fn as_object<'a>(v: &'a Value, path: &str, errors: &mut Errs) -> Option<&'a Vec<(String, Value)>> {
    match v.as_object() {
        Some(entries) => Some(entries),
        None => {
            push(errors, path, ErrorCode::Shape);
            None
        }
    }
}

fn closed(entries: &[(String, Value)], allowed: &[&str], path: &str, errors: &mut Errs) {
    if entries.iter().any(|(k, _)| !allowed.contains(&k.as_str())) {
        // Never echo the unknown key name: report the parent path.
        push(errors, path, ErrorCode::Shape);
    }
}

fn field<'a>(entries: &'a [(String, Value)], key: &str) -> Option<&'a Value> {
    entries.iter().find(|(k, _)| k == key).map(|(_, v)| v)
}

fn required<'a>(
    entries: &'a [(String, Value)],
    key: &str,
    path: &str,
    errors: &mut Errs,
) -> Option<&'a Value> {
    match field(entries, key) {
        Some(v) => Some(v),
        None => {
            push(errors, join(path, key), ErrorCode::Shape);
            None
        }
    }
}

fn as_string<'a>(v: &'a Value, path: &str, errors: &mut Errs) -> Option<&'a str> {
    match v {
        Value::String(s) => Some(s),
        _ => {
            push(errors, path, ErrorCode::Shape);
            None
        }
    }
}

fn id_string(v: &Value, path: &str, errors: &mut Errs) -> Option<String> {
    let s = as_string(v, path, errors)?;
    if crate::ids::is_valid_id(s) {
        Some(s.to_owned())
    } else {
        push(errors, path, ErrorCode::Shape);
        None
    }
}

fn amount(v: &Value, path: &str, errors: &mut Errs) -> Option<Amount> {
    match v {
        Value::Number(raw) => {
            if raw.starts_with('-') {
                push(errors, path, ErrorCode::Shape);
                return None;
            }
            match raw.parse::<u128>() {
                Ok(n) if n <= Amount::MAX as u128 => Some(Amount::from_validated(n as u64)),
                _ => {
                    push(errors, path, ErrorCode::Shape);
                    None
                }
            }
        }
        _ => {
            push(errors, path, ErrorCode::Shape);
            None
        }
    }
}

fn boolean(v: &Value, path: &str, errors: &mut Errs) -> Option<bool> {
    match v {
        Value::Bool(b) => Some(*b),
        _ => {
            push(errors, path, ErrorCode::Shape);
            None
        }
    }
}

fn selector(v: &Value, path: &str, errors: &mut Errs) -> Option<Selector> {
    let s = as_string(v, path, errors)?;
    if s.is_empty()
        || s.chars().any(|c| {
            let u = c as u32;
            u < 0x20 || (0x7f..=0x9f).contains(&u)
        })
    {
        push(errors, path, ErrorCode::Shape);
        return None;
    }
    if s.len() > crate::error::MAX_SELECTOR_BYTES {
        push(errors, path, ErrorCode::Selector);
        return None;
    }
    Some(Selector::from_validated(s.to_owned()))
}

/// Array of unique IDs, at most `max` entries; order preserved.
fn id_array(v: &Value, path: &str, max: usize, errors: &mut Errs) -> Option<Vec<String>> {
    let items = match v {
        Value::Array(items) => items,
        _ => {
            push(errors, path, ErrorCode::Shape);
            return None;
        }
    };
    if items.len() > max {
        push(errors, path, ErrorCode::Shape);
    }
    let mut out = Vec::new();
    for (i, item) in items.iter().enumerate() {
        if let Some(s) = id_string(item, &format!("{path}/{i}"), errors) {
            out.push(s);
        }
    }
    let mut seen = BTreeSet::new();
    if out.iter().any(|s| !seen.insert(s.clone())) {
        push(errors, path, ErrorCode::Shape);
    }
    Some(out)
}

fn map_entries<'a>(
    v: &'a Value,
    path: &str,
    errors: &mut Errs,
) -> Option<Vec<(String, &'a Value)>> {
    let entries = as_object(v, path, errors)?;
    if entries.len() > MAX_ENTRIES {
        push(errors, path, ErrorCode::Shape);
    }
    let mut out = Vec::new();
    for (k, val) in entries {
        if crate::ids::is_valid_id(k) {
            out.push((k.clone(), val));
        } else {
            // Invalid map keys are identities gone wrong: report the
            // parent map path, never the offending key.
            push(errors, path, ErrorCode::Shape);
        }
    }
    Some(out)
}

macro_rules! wrap_id {
    ($fn_name:ident, $ty:ty) => {
        fn $fn_name(v: &Value, path: &str, errors: &mut Errs) -> Option<$ty> {
            id_string(v, path, errors).map(<$ty>::from_validated)
        }
    };
}

wrap_id!(snapshot_id, SnapshotId);
wrap_id!(catalog_revision, CatalogRevision);
wrap_id!(task_id, TaskId);
wrap_id!(work_id, WorkId);
wrap_id!(project_id, ProjectId);
wrap_id!(data_class_id, DataClassId);
wrap_id!(model_id, ModelId);
wrap_id!(agent_id, AgentId);
wrap_id!(provider_id, ProviderId);
wrap_id!(account_id, AccountId);
wrap_id!(policy_id, PolicyId);
wrap_id!(policy_revision, PolicyRevision);
wrap_id!(policy_target_id, PolicyTargetId);
wrap_id!(pool_id, PoolId);
wrap_id!(profile_id, ProfileId);
wrap_id!(region_id, RegionId);
wrap_id!(terms_id, TermsId);
wrap_id!(organization_id, OrganizationId);
wrap_id!(launcher_id, LauncherId);
wrap_id!(adapter_version_id, AdapterVersionId);
wrap_id!(service_id, ServiceId);
wrap_id!(source_id, SourceId);
wrap_id!(quota_unit_id, QuotaUnitId);
wrap_id!(window_id, WindowId);
wrap_id!(reason_id, ReasonId);

// ---------------------------------------------------------------------
// Structure-stage parsers building typed values.
// ---------------------------------------------------------------------

fn parse_capabilities(v: &Value, path: &str, errors: &mut Errs) -> Option<Capabilities> {
    let entries = as_object(v, path, errors)?;
    closed(
        entries,
        &[
            "workspace_write",
            "tool_use",
            "context_tokens",
            "exact_selection",
        ],
        path,
        errors,
    );
    let mut caps = Capabilities::default();
    if let Some(f) = field(entries, "workspace_write") {
        caps.workspace_write = boolean(f, &join(path, "workspace_write"), errors)?;
    }
    if let Some(f) = field(entries, "tool_use") {
        caps.tool_use = boolean(f, &join(path, "tool_use"), errors)?;
    }
    if let Some(f) = field(entries, "context_tokens") {
        caps.context_tokens = amount(f, &join(path, "context_tokens"), errors)?;
    }
    if let Some(f) = field(entries, "exact_selection") {
        caps.exact_selection = boolean(f, &join(path, "exact_selection"), errors)?;
    }
    Some(caps)
}

fn parse_availability(v: &Value, path: &str, errors: &mut Errs) -> Option<Availability> {
    match v {
        Value::String(s) if s == "ready" => Some(Availability::Ready),
        Value::String(s) if s == "disabled" => Some(Availability::Disabled),
        Value::Object(entries) => {
            closed(entries, &["busy", "next_check"], path, errors);
            let busy = required(entries, "busy", path, errors)?;
            if boolean(busy, &join(path, "busy"), errors) != Some(true) {
                if matches!(busy, Value::Bool(true)) {
                    return None;
                }
                push(errors, join(path, "busy"), ErrorCode::Shape);
                return None;
            }
            let next_check = match field(entries, "next_check") {
                Some(f) => Some(amount(f, &join(path, "next_check"), errors)?),
                None => None,
            };
            Some(Availability::Busy { next_check })
        }
        _ => {
            push(errors, path, ErrorCode::Shape);
            None
        }
    }
}

fn parse_discovery(v: &Value, path: &str, errors: &mut Errs) -> Option<Discovery> {
    let entries = as_object(v, path, errors)?;
    closed(
        entries,
        &[
            "profile",
            "adapter_version",
            "selection_supported",
            "complete",
            "advertised",
        ],
        path,
        errors,
    );
    let profile = profile_id(
        required(entries, "profile", path, errors)?,
        &join(path, "profile"),
        errors,
    )?;
    let adapter_version = adapter_version_id(
        required(entries, "adapter_version", path, errors)?,
        &join(path, "adapter_version"),
        errors,
    )?;
    let selection_supported = boolean(
        required(entries, "selection_supported", path, errors)?,
        &join(path, "selection_supported"),
        errors,
    )?;
    let complete = boolean(
        required(entries, "complete", path, errors)?,
        &join(path, "complete"),
        errors,
    )?;
    let adv_path = join(path, "advertised");
    let adv_value = required(entries, "advertised", path, errors)?;
    let items = match adv_value {
        Value::Array(items) => items,
        _ => {
            push(errors, &adv_path, ErrorCode::Shape);
            return None;
        }
    };
    if items.len() > MAX_ADVERTISED {
        push(errors, &adv_path, ErrorCode::Shape);
    }
    let mut advertised = Vec::new();
    for (i, item) in items.iter().enumerate() {
        if let Some(s) = selector(item, &format!("{adv_path}/{i}"), errors) {
            advertised.push(s);
        }
    }
    {
        let mut seen = BTreeSet::new();
        if advertised.iter().any(|s| !seen.insert(s.clone())) {
            push(errors, &adv_path, ErrorCode::Shape);
        }
    }
    Some(Discovery {
        profile,
        adapter_version,
        selection_supported,
        complete,
        advertised,
    })
}

fn parse_fact<T, F>(v: &Value, path: &str, errors: &mut Errs, parse_value: &F) -> Option<Fact<T>>
where
    F: Fn(&Value, &str, &mut Errs) -> Option<T>,
{
    let entries = as_object(v, path, errors)?;
    let kind_path = join(path, "kind");
    let kind = match required(entries, "kind", path, errors) {
        Some(kv) => as_string(kv, &kind_path, errors)?.to_owned(),
        None => return None,
    };
    match kind.as_str() {
        "observed" | "estimated" => {
            closed(
                entries,
                &["kind", "source", "as_of", "expires_at", "value"],
                path,
                errors,
            );
            let source = source_id(
                required(entries, "source", path, errors)?,
                &join(path, "source"),
                errors,
            )?;
            let as_of = amount(
                required(entries, "as_of", path, errors)?,
                &join(path, "as_of"),
                errors,
            )?;
            let expires_at = amount(
                required(entries, "expires_at", path, errors)?,
                &join(path, "expires_at"),
                errors,
            )?;
            let value = parse_value(
                required(entries, "value", path, errors)?,
                &join(path, "value"),
                errors,
            )?;
            Some(if kind == "observed" {
                Fact::Observed {
                    value,
                    source,
                    as_of,
                    expires_at,
                }
            } else {
                Fact::Estimated {
                    value,
                    source,
                    as_of,
                    expires_at,
                }
            })
        }
        "stale" => {
            closed(
                entries,
                &["kind", "previous_kind", "source", "as_of", "expires_at"],
                path,
                errors,
            );
            let prev_path = join(path, "previous_kind");
            let prev_raw = required(entries, "previous_kind", path, errors)?;
            let prev_str = as_string(prev_raw, &prev_path, errors)?;
            let previous_kind = match prev_str {
                "observed" => FactSourceKind::Observed,
                "estimated" => FactSourceKind::Estimated,
                _ => {
                    push(errors, &prev_path, ErrorCode::Shape);
                    return None;
                }
            };
            let source = source_id(
                required(entries, "source", path, errors)?,
                &join(path, "source"),
                errors,
            )?;
            let as_of = amount(
                required(entries, "as_of", path, errors)?,
                &join(path, "as_of"),
                errors,
            )?;
            let expires_at = amount(
                required(entries, "expires_at", path, errors)?,
                &join(path, "expires_at"),
                errors,
            )?;
            Some(Fact::Stale {
                previous_kind,
                source,
                as_of,
                expires_at,
            })
        }
        "unknown" => {
            closed(entries, &["kind", "reason"], path, errors);
            let reason = reason_id(
                required(entries, "reason", path, errors)?,
                &join(path, "reason"),
                errors,
            )?;
            Some(Fact::Unknown { reason })
        }
        _ => {
            push(errors, &kind_path, ErrorCode::Shape);
            None
        }
    }
}

fn parse_task(v: &Value, path: &str, errors: &mut Errs) -> Option<Task> {
    let entries = as_object(v, path, errors)?;
    closed(
        entries,
        &[
            "id",
            "work_id",
            "project",
            "data_class",
            "requires",
            "model",
            "demand",
            "earliest_start",
            "latest_start",
        ],
        path,
        errors,
    );
    Some(Task {
        id: task_id(
            required(entries, "id", path, errors)?,
            &join(path, "id"),
            errors,
        )?,
        work_id: match field(entries, "work_id") {
            Some(f) => Some(work_id(f, &join(path, "work_id"), errors)?),
            None => None,
        },
        project: project_id(
            required(entries, "project", path, errors)?,
            &join(path, "project"),
            errors,
        )?,
        data_class: data_class_id(
            required(entries, "data_class", path, errors)?,
            &join(path, "data_class"),
            errors,
        )?,
        requires: parse_capabilities(
            required(entries, "requires", path, errors)?,
            &join(path, "requires"),
            errors,
        )?,
        model: match field(entries, "model") {
            Some(f) => Some(model_id(f, &join(path, "model"), errors)?),
            None => None,
        },
        demand: match field(entries, "demand") {
            Some(f) => Some(amount(f, &join(path, "demand"), errors)?),
            None => None,
        },
        earliest_start: match field(entries, "earliest_start") {
            Some(f) => Some(amount(f, &join(path, "earliest_start"), errors)?),
            None => None,
        },
        latest_start: match field(entries, "latest_start") {
            Some(f) => Some(amount(f, &join(path, "latest_start"), errors)?),
            None => None,
        },
    })
}

fn opt_amount(
    entries: &[(String, Value)],
    key: &str,
    path: &str,
    errors: &mut Errs,
) -> Option<Option<Amount>> {
    match field(entries, key) {
        Some(f) => amount(f, &join(path, key), errors).map(Some),
        None => Some(None),
    }
}

fn opt_bool(entries: &[(String, Value)], key: &str, path: &str, errors: &mut Errs) -> Option<bool> {
    match field(entries, key) {
        Some(f) => boolean(f, &join(path, key), errors),
        None => Some(false),
    }
}

fn parse_hard(v: &Value, path: &str, errors: &mut Errs) -> Option<HardRules> {
    let entries = as_object(v, path, errors)?;
    closed(
        entries,
        &[
            "allow",
            "deny",
            "data_classes",
            "regions",
            "terms",
            "requires",
            "strict_model",
            "forbid_metered",
            "spend_cap",
            "require_budget",
            "quota_reserve",
            "earliest_start",
            "latest_start",
        ],
        path,
        errors,
    );
    let mut list = |key: &str| -> Option<Option<Vec<String>>> {
        match field(entries, key) {
            Some(f) => id_array(f, &join(path, key), MAX_ENTRIES, errors).map(Some),
            None => Some(None),
        }
    };
    Some(HardRules {
        allow: list("allow")?.map(|v| v.into_iter().map(ResourceId::from_validated).collect()),
        deny: list("deny")?.map(|v| v.into_iter().map(ResourceId::from_validated).collect()),
        data_classes: list("data_classes")?
            .map(|v| v.into_iter().map(DataClassId::from_validated).collect()),
        regions: list("regions")?.map(|v| v.into_iter().map(RegionId::from_validated).collect()),
        terms: list("terms")?.map(|v| v.into_iter().map(TermsId::from_validated).collect()),
        requires: match field(entries, "requires") {
            Some(f) => parse_capabilities(f, &join(path, "requires"), errors)?,
            None => Capabilities::default(),
        },
        strict_model: opt_bool(entries, "strict_model", path, errors)?,
        forbid_metered: opt_bool(entries, "forbid_metered", path, errors)?,
        spend_cap: opt_amount(entries, "spend_cap", path, errors)?,
        require_budget: opt_bool(entries, "require_budget", path, errors)?,
        quota_reserve: opt_amount(entries, "quota_reserve", path, errors)?,
        earliest_start: opt_amount(entries, "earliest_start", path, errors)?,
        latest_start: opt_amount(entries, "latest_start", path, errors)?,
    })
}

fn parse_policy(v: &Value, path: &str, errors: &mut Errs) -> Option<Policy> {
    let entries = as_object(v, path, errors)?;
    closed(
        entries,
        &["revision", "scope", "target", "hard", "preferences"],
        path,
        errors,
    );
    let revision = policy_revision(
        required(entries, "revision", path, errors)?,
        &join(path, "revision"),
        errors,
    )?;
    let scope_path = join(path, "scope");
    let scope_raw = required(entries, "scope", path, errors)?;
    let scope_str = as_string(scope_raw, &scope_path, errors)?;
    let scope = match scope_str {
        "organization" => PolicyScope::Organization,
        "project" => PolicyScope::Project,
        "task" => PolicyScope::Task,
        "contract" => PolicyScope::Contract,
        _ => {
            push(errors, &scope_path, ErrorCode::Shape);
            return None;
        }
    };
    let target = policy_target_id(
        required(entries, "target", path, errors)?,
        &join(path, "target"),
        errors,
    )?;
    let hard = parse_hard(
        required(entries, "hard", path, errors)?,
        &join(path, "hard"),
        errors,
    )?;
    if scope == PolicyScope::Organization {
        if hard.allow.is_none() {
            push(errors, join(&join(path, "hard"), "allow"), ErrorCode::Shape);
        }
        if hard.data_classes.is_none() {
            push(
                errors,
                join(&join(path, "hard"), "data_classes"),
                ErrorCode::Shape,
            );
        }
    }
    let pref_path = join(path, "preferences");
    let mut preferences = Vec::new();
    if let Some(pv) = field(entries, "preferences") {
        if scope == PolicyScope::Contract {
            push(errors, &pref_path, ErrorCode::Shape);
        }
        match pv {
            Value::Array(items) => {
                if items.len() > 3 {
                    push(errors, &pref_path, ErrorCode::Shape);
                }
                let mut seen = BTreeSet::new();
                for (i, item) in items.iter().enumerate() {
                    let ipath = format!("{pref_path}/{i}");
                    match as_string(item, &ipath, errors) {
                        Some("subscription") => {
                            if seen.insert(PreferenceKey::Subscription) {
                                preferences.push(PreferenceKey::Subscription);
                            } else {
                                push(errors, &pref_path, ErrorCode::Shape);
                            }
                        }
                        Some("lower_cost") => {
                            if seen.insert(PreferenceKey::LowerCost) {
                                preferences.push(PreferenceKey::LowerCost);
                            } else {
                                push(errors, &pref_path, ErrorCode::Shape);
                            }
                        }
                        Some("greater_headroom") => {
                            if seen.insert(PreferenceKey::GreaterHeadroom) {
                                preferences.push(PreferenceKey::GreaterHeadroom);
                            } else {
                                push(errors, &pref_path, ErrorCode::Shape);
                            }
                        }
                        Some(_) => push(errors, &ipath, ErrorCode::Shape),
                        None => {}
                    }
                }
            }
            _ => push(errors, &pref_path, ErrorCode::Shape),
        }
    }
    Some(Policy {
        revision,
        scope,
        target,
        hard,
        preferences,
    })
}

fn parse_assurance(v: &Value, path: &str, errors: &mut Errs) -> Option<Assurance> {
    match v {
        Value::String(s) if s == "request_only" => Some(Assurance::RequestOnly),
        Value::Object(entries) => {
            closed(entries, &["enforced_by"], path, errors);
            let control_raw = required(entries, "enforced_by", path, errors)?;
            let control = id_string(control_raw, &join(path, "enforced_by"), errors)?;
            Some(Assurance::Enforced {
                control: ControlRefId::from_validated(control),
            })
        }
        _ => {
            push(errors, path, ErrorCode::Shape);
            None
        }
    }
}

fn parse_resource(v: &Value, path: &str, errors: &mut Errs) -> Option<Resource> {
    let entries = as_object(v, path, errors)?;
    closed(
        entries,
        &[
            "agent",
            "model",
            "selector",
            "provider",
            "account",
            "profile",
            "region",
            "data_classes",
            "terms",
            "capabilities",
            "pool",
            "charge_control",
            "assurance",
            "earliest_start",
            "latest_start",
        ],
        path,
        errors,
    );
    Some(Resource {
        agent: agent_id(
            required(entries, "agent", path, errors)?,
            &join(path, "agent"),
            errors,
        )?,
        model: model_id(
            required(entries, "model", path, errors)?,
            &join(path, "model"),
            errors,
        )?,
        selector: selector(
            required(entries, "selector", path, errors)?,
            &join(path, "selector"),
            errors,
        )?,
        provider: provider_id(
            required(entries, "provider", path, errors)?,
            &join(path, "provider"),
            errors,
        )?,
        account: account_id(
            required(entries, "account", path, errors)?,
            &join(path, "account"),
            errors,
        )?,
        profile: profile_id(
            required(entries, "profile", path, errors)?,
            &join(path, "profile"),
            errors,
        )?,
        region: region_id(
            required(entries, "region", path, errors)?,
            &join(path, "region"),
            errors,
        )?,
        data_classes: id_array(
            required(entries, "data_classes", path, errors)?,
            &join(path, "data_classes"),
            MAX_ENTRIES,
            errors,
        )?
        .into_iter()
        .map(DataClassId::from_validated)
        .collect(),
        terms: terms_id(
            required(entries, "terms", path, errors)?,
            &join(path, "terms"),
            errors,
        )?,
        capabilities: parse_capabilities(
            required(entries, "capabilities", path, errors)?,
            &join(path, "capabilities"),
            errors,
        )?,
        pool: match field(entries, "pool") {
            Some(f) => Some(pool_id(f, &join(path, "pool"), errors)?),
            None => None,
        },
        charge_control: match field(entries, "charge_control") {
            Some(f) => {
                let s = id_string(f, &join(path, "charge_control"), errors)?;
                Some(ControlRefId::from_validated(s))
            }
            None => None,
        },
        assurance: parse_assurance(
            required(entries, "assurance", path, errors)?,
            &join(path, "assurance"),
            errors,
        )?,
        earliest_start: opt_amount(entries, "earliest_start", path, errors)?,
        latest_start: opt_amount(entries, "latest_start", path, errors)?,
    })
}

fn parse_state(v: &Value, path: &str, errors: &mut Errs) -> Option<SnapshotState> {
    let entries = as_object(v, path, errors)?;
    closed(entries, &["resources", "budgets", "quotas"], path, errors);
    let balance_parser = |val: &Value, p: &str, e: &mut Errs| amount(val, p, e);
    let availability_parser = |val: &Value, p: &str, e: &mut Errs| parse_availability(val, p, e);
    let discovery_parser = |val: &Value, p: &str, e: &mut Errs| parse_discovery(val, p, e);

    let mut resources: BTreeMap<ResourceId, ResourceState> = BTreeMap::new();
    let res_path = join(path, "resources");
    if let Some(rv) = required(entries, "resources", path, errors) {
        if let Some(items) = map_entries(rv, &res_path, errors) {
            for (key, val) in items {
                let epath = join(&res_path, &key);
                if let Some(inner) = as_object(val, &epath, errors) {
                    closed(
                        inner,
                        &["availability", "discovery", "cost", "ceiling"],
                        &epath,
                        errors,
                    );
                    // Each metric is independently optional on the wire;
                    // absence becomes an unknown fact.
                    let availability = match field(inner, "availability") {
                        Some(f) => parse_fact(
                            f,
                            &join(&epath, "availability"),
                            errors,
                            &availability_parser,
                        ),
                        None => Some(Fact::unknown_absent()),
                    };
                    let discovery = match field(inner, "discovery") {
                        Some(f) => {
                            parse_fact(f, &join(&epath, "discovery"), errors, &discovery_parser)
                        }
                        None => Some(Fact::unknown_absent()),
                    };
                    let cost = match field(inner, "cost") {
                        Some(f) => parse_fact(f, &join(&epath, "cost"), errors, &balance_parser),
                        None => Some(Fact::unknown_absent()),
                    };
                    let ceiling = match field(inner, "ceiling") {
                        Some(f) => parse_fact(f, &join(&epath, "ceiling"), errors, &balance_parser),
                        None => Some(Fact::unknown_absent()),
                    };
                    if let (Some(a), Some(d), Some(c), Some(ce)) =
                        (availability, discovery, cost, ceiling)
                    {
                        resources.insert(
                            ResourceId::from_validated(key),
                            ResourceState {
                                availability: a,
                                discovery: d,
                                cost: c,
                                ceiling: ce,
                            },
                        );
                    }
                }
            }
        }
    }

    let mut budgets: BTreeMap<AccountId, BalanceFact> = BTreeMap::new();
    let bud_path = join(path, "budgets");
    if let Some(bv) = required(entries, "budgets", path, errors) {
        if let Some(items) = map_entries(bv, &bud_path, errors) {
            for (key, val) in items {
                if let Some(f) = parse_fact(val, &join(&bud_path, &key), errors, &balance_parser) {
                    budgets.insert(AccountId::from_validated(key), f);
                }
            }
        }
    }

    let mut quotas: BTreeMap<PoolId, BalanceFact> = BTreeMap::new();
    let quo_path = join(path, "quotas");
    if let Some(qv) = required(entries, "quotas", path, errors) {
        if let Some(items) = map_entries(qv, &quo_path, errors) {
            for (key, val) in items {
                if let Some(f) = parse_fact(val, &join(&quo_path, &key), errors, &balance_parser) {
                    quotas.insert(PoolId::from_validated(key), f);
                }
            }
        }
    }

    Some(SnapshotState {
        resources,
        budgets,
        quotas,
    })
}

fn build_structure(root: &Value) -> Result<ValidatedInput, Errs> {
    let mut errors: Errs = Vec::new();
    let entries = match root.as_object() {
        Some(e) => e.clone(),
        None => {
            push(&mut errors, "", ErrorCode::Shape);
            return Err(errors);
        }
    };
    let root_fields: &[&str] = &[
        "schema_version",
        "algorithm_version",
        "snapshot_id",
        "evaluated_at",
        "catalog_revision",
        "task",
        "organization",
        "manifest",
        "policies",
        "currency",
        "quota_unit",
        "window",
        "pools",
        "state",
        "agents",
        "models",
        "providers",
        "accounts",
        "resources",
    ];
    closed(&entries, root_fields, "", &mut errors);
    for key in root_fields {
        if field(&entries, key).is_none() {
            push(&mut errors, join("", key), ErrorCode::Shape);
        }
    }

    // Version *values* were handled in the version stage; here only the
    // string types are structure-checked (missing already reported).
    for (key, _expected) in [
        ("schema_version", SCHEMA_VERSION),
        ("algorithm_version", ALGORITHM_VERSION),
    ] {
        if let Some(v) = field(&entries, key) {
            let _ = as_string(v, &join("", key), &mut errors);
        }
    }

    let snapshot_id =
        field(&entries, "snapshot_id").and_then(|v| snapshot_id(v, "/snapshot_id", &mut errors));
    let evaluated_at =
        field(&entries, "evaluated_at").and_then(|v| amount(v, "/evaluated_at", &mut errors));
    let catalog_revision = field(&entries, "catalog_revision")
        .and_then(|v| catalog_revision(v, "/catalog_revision", &mut errors));
    let organization = field(&entries, "organization")
        .and_then(|v| organization_id(v, "/organization", &mut errors));
    let task = field(&entries, "task").and_then(|v| parse_task(v, "/task", &mut errors));
    let manifest = field(&entries, "manifest").and_then(|v| {
        id_array(v, "/manifest", MAX_ENTRIES, &mut errors)
            .map(|items| items.into_iter().map(PolicyId::from_validated).collect())
    });
    let currency = field(&entries, "currency").and_then(|v| {
        let s = as_string(v, "/currency", &mut errors)?;
        match Currency::try_new(s) {
            Ok(c) => Some(c),
            Err(_) => {
                push(&mut errors, "/currency", ErrorCode::Shape);
                None
            }
        }
    });
    let quota_unit =
        field(&entries, "quota_unit").and_then(|v| quota_unit_id(v, "/quota_unit", &mut errors));
    let window = field(&entries, "window").and_then(|v| window_id(v, "/window", &mut errors));
    let pools = field(&entries, "pools").and_then(|v| {
        id_array(v, "/pools", MAX_ENTRIES, &mut errors)
            .map(|items| items.into_iter().map(PoolId::from_validated).collect())
    });
    let state = field(&entries, "state").and_then(|v| parse_state(v, "/state", &mut errors));

    let mut policies: BTreeMap<PolicyId, Policy> = BTreeMap::new();
    if let Some(pv) = field(&entries, "policies") {
        if let Some(items) = map_entries(pv, "/policies", &mut errors) {
            for (key, val) in items {
                if let Some(p) = parse_policy(val, &join("/policies", &key), &mut errors) {
                    policies.insert(PolicyId::from_validated(key), p);
                }
            }
        }
    }

    let mut agents: BTreeMap<AgentId, Agent> = BTreeMap::new();
    if let Some(av) = field(&entries, "agents") {
        if let Some(items) = map_entries(av, "/agents", &mut errors) {
            for (key, val) in items {
                let path = join("/agents", &key);
                if let Some(e) = as_object(val, &path, &mut errors) {
                    closed(
                        e,
                        &["launcher", "adapter_version", "capabilities"],
                        &path,
                        &mut errors,
                    );
                    let parsed = (|| {
                        Some(Agent {
                            launcher: launcher_id(
                                required(e, "launcher", &path, &mut errors)?,
                                &join(&path, "launcher"),
                                &mut errors,
                            )?,
                            adapter_version: adapter_version_id(
                                required(e, "adapter_version", &path, &mut errors)?,
                                &join(&path, "adapter_version"),
                                &mut errors,
                            )?,
                            capabilities: parse_capabilities(
                                required(e, "capabilities", &path, &mut errors)?,
                                &join(&path, "capabilities"),
                                &mut errors,
                            )?,
                        })
                    })();
                    if let Some(a) = parsed {
                        agents.insert(AgentId::from_validated(key), a);
                    }
                }
            }
        }
    }

    let mut models: BTreeMap<ModelId, Model> = BTreeMap::new();
    if let Some(mv) = field(&entries, "models") {
        if let Some(items) = map_entries(mv, "/models", &mut errors) {
            for (key, val) in items {
                let path = join("/models", &key);
                if let Some(e) = as_object(val, &path, &mut errors) {
                    closed(e, &["capabilities"], &path, &mut errors);
                    if let Some(cv) = required(e, "capabilities", &path, &mut errors) {
                        if let Some(caps) =
                            parse_capabilities(cv, &join(&path, "capabilities"), &mut errors)
                        {
                            models
                                .insert(ModelId::from_validated(key), Model { capabilities: caps });
                        }
                    }
                }
            }
        }
    }

    let mut providers: BTreeMap<ProviderId, Provider> = BTreeMap::new();
    if let Some(pv) = field(&entries, "providers") {
        if let Some(items) = map_entries(pv, "/providers", &mut errors) {
            for (key, val) in items {
                let path = join("/providers", &key);
                if let Some(e) = as_object(val, &path, &mut errors) {
                    closed(e, &["service"], &path, &mut errors);
                    if let Some(sv) = required(e, "service", &path, &mut errors) {
                        if let Some(service) = service_id(sv, &join(&path, "service"), &mut errors)
                        {
                            providers.insert(ProviderId::from_validated(key), Provider { service });
                        }
                    }
                }
            }
        }
    }

    let mut accounts: BTreeMap<AccountId, Account> = BTreeMap::new();
    if let Some(av) = field(&entries, "accounts") {
        if let Some(items) = map_entries(av, "/accounts", &mut errors) {
            for (key, val) in items {
                let path = join("/accounts", &key);
                if let Some(e) = as_object(val, &path, &mut errors) {
                    closed(
                        e,
                        &["provider", "plan", "contract", "projects"],
                        &path,
                        &mut errors,
                    );
                    let parsed = (|| {
                        let plan_path = join(&path, "plan");
                        let plan_raw = as_string(
                            required(e, "plan", &path, &mut errors)?,
                            &plan_path,
                            &mut errors,
                        )?;
                        let plan = match plan_raw {
                            "subscription" => Plan::Subscription,
                            "metered" => Plan::Metered,
                            _ => {
                                push(&mut errors, &plan_path, ErrorCode::Shape);
                                return None;
                            }
                        };
                        Some(Account {
                            provider: provider_id(
                                required(e, "provider", &path, &mut errors)?,
                                &join(&path, "provider"),
                                &mut errors,
                            )?,
                            plan,
                            contract: policy_id(
                                required(e, "contract", &path, &mut errors)?,
                                &join(&path, "contract"),
                                &mut errors,
                            )?,
                            projects: id_array(
                                required(e, "projects", &path, &mut errors)?,
                                &join(&path, "projects"),
                                MAX_ENTRIES,
                                &mut errors,
                            )?
                            .into_iter()
                            .map(ProjectId::from_validated)
                            .collect(),
                        })
                    })();
                    if let Some(a) = parsed {
                        accounts.insert(AccountId::from_validated(key), a);
                    }
                }
            }
        }
    }

    let mut resources: BTreeMap<ResourceId, Resource> = BTreeMap::new();
    if let Some(rv) = field(&entries, "resources") {
        if let Some(items) = map_entries(rv, "/resources", &mut errors) {
            for (key, val) in items {
                if let Some(r) = parse_resource(val, &join("/resources", &key), &mut errors) {
                    resources.insert(ResourceId::from_validated(key), r);
                }
            }
        }
    }

    if !errors.is_empty() {
        return Err(errors);
    }

    // Every required piece parsed above; absence would have recorded a
    // structure error and returned already.
    Ok(ValidatedInput {
        snapshot_id: snapshot_id.expect("structure-checked"),
        evaluated_at: evaluated_at.expect("structure-checked"),
        catalog_revision: catalog_revision.expect("structure-checked"),
        organization: organization.expect("structure-checked"),
        task: task.expect("structure-checked"),
        manifest: manifest.expect("structure-checked"),
        policies,
        currency: currency.expect("structure-checked"),
        quota_unit: quota_unit.expect("structure-checked"),
        window: window.expect("structure-checked"),
        pools: pools.expect("structure-checked"),
        state: state.expect("structure-checked"),
        agents,
        models,
        providers,
        accounts,
        resources,
    })
}

// ---------------------------------------------------------------------
// Semantics stage.
// ---------------------------------------------------------------------

fn check_fact_time<T>(fact: &Fact<T>, path: &str, evaluated_at: Amount, errors: &mut Errs) {
    let (as_of, expires_at, is_stale) = match fact {
        Fact::Observed {
            as_of, expires_at, ..
        }
        | Fact::Estimated {
            as_of, expires_at, ..
        } => (*as_of, *expires_at, false),
        Fact::Stale {
            as_of, expires_at, ..
        } => (*as_of, *expires_at, true),
        Fact::Unknown { .. } => return,
    };
    if as_of > evaluated_at {
        push(errors, join(path, "as_of"), ErrorCode::Time);
    }
    if as_of >= expires_at {
        push(errors, join(path, "expires_at"), ErrorCode::Time);
    }
    if is_stale && expires_at > evaluated_at {
        push(errors, join(path, "expires_at"), ErrorCode::Time);
    }
}

fn semantic_errors(input: &ValidatedInput) -> Errs {
    let mut errors: Errs = Vec::new();
    let evaluated_at = input.evaluated_at;

    // Manifest coverage and layer targeting.
    let manifest_set: BTreeSet<&PolicyId> = input.manifest.iter().collect();
    let policy_set: BTreeSet<&PolicyId> = input.policies.keys().collect();
    if manifest_set != policy_set {
        push(&mut errors, "/manifest", ErrorCode::Manifest);
    }
    let by_scope = |scope: PolicyScope| -> Vec<(&PolicyId, &Policy)> {
        input
            .policies
            .iter()
            .filter(|(_, p)| p.scope == scope)
            .collect()
    };
    let orgs = by_scope(PolicyScope::Organization);
    if orgs.len() != 1 {
        push(&mut errors, "/policies", ErrorCode::Manifest);
    } else if orgs[0].1.target.as_str() != input.organization.as_str() {
        push(
            &mut errors,
            format!("/policies/{}/target", orgs[0].0),
            ErrorCode::Manifest,
        );
    }
    for (scope, target) in [
        (PolicyScope::Project, input.task.project.as_str()),
        (PolicyScope::Task, input.task.id.as_str()),
    ] {
        let found = by_scope(scope);
        if found.len() > 1 {
            push(&mut errors, "/policies", ErrorCode::Manifest);
        } else if let Some((id, p)) = found.first() {
            if p.target.as_str() != target {
                push(
                    &mut errors,
                    format!("/policies/{id}/target"),
                    ErrorCode::Manifest,
                );
            }
        }
    }
    // One contract policy per account, referenced by that account.
    let referenced: BTreeSet<&PolicyId> = input.accounts.values().map(|a| &a.contract).collect();
    for (acct_id, acct) in &input.accounts {
        match input.policies.get(&acct.contract) {
            None => push(
                &mut errors,
                format!("/accounts/{acct_id}/contract"),
                ErrorCode::Reference,
            ),
            Some(p) if p.scope != PolicyScope::Contract => push(
                &mut errors,
                format!("/policies/{}/scope", acct.contract),
                ErrorCode::Manifest,
            ),
            Some(p) if p.target.as_str() != acct_id.as_str() => push(
                &mut errors,
                format!("/policies/{}/target", acct.contract),
                ErrorCode::Manifest,
            ),
            _ => {}
        }
    }
    for (pid, p) in &input.policies {
        if p.scope == PolicyScope::Contract && !referenced.contains(pid) {
            push(&mut errors, format!("/policies/{pid}"), ErrorCode::Manifest);
        }
    }

    // References within their namespaces.
    if let Some(m) = &input.task.model {
        if !input.models.contains_key(m) {
            push(&mut errors, "/task/model", ErrorCode::Reference);
        }
    }
    for (acct_id, acct) in &input.accounts {
        if !input.providers.contains_key(&acct.provider) {
            push(
                &mut errors,
                format!("/accounts/{acct_id}/provider"),
                ErrorCode::Reference,
            );
        }
    }
    for (pid, p) in &input.policies {
        for (field_name, list) in [
            ("allow", p.hard.allow.as_ref()),
            ("deny", p.hard.deny.as_ref()),
        ] {
            if let Some(items) = list {
                for (i, rid) in items.iter().enumerate() {
                    if !input.resources.contains_key(rid) {
                        push(
                            &mut errors,
                            format!("/policies/{pid}/hard/{field_name}/{i}"),
                            ErrorCode::Reference,
                        );
                    }
                }
            }
        }
    }
    for (rid, state) in &input.state.resources {
        let _ = state;
        if !input.resources.contains_key(rid) {
            push(
                &mut errors,
                format!("/state/resources/{rid}"),
                ErrorCode::Reference,
            );
        }
    }
    for acct_id in input.state.budgets.keys() {
        if !input.accounts.contains_key(acct_id) {
            push(
                &mut errors,
                format!("/state/budgets/{acct_id}"),
                ErrorCode::Reference,
            );
        }
    }
    for pool in input.state.quotas.keys() {
        if !input.has_pool(pool) {
            push(
                &mut errors,
                format!("/state/quotas/{pool}"),
                ErrorCode::Reference,
            );
        }
    }

    // Per-resource intrinsic and context checks. Derivatives of an
    // unresolved reference are suppressed.
    for (rid, r) in &input.resources {
        let base = format!("/resources/{rid}");
        let agent = input.agents.get(&r.agent);
        if agent.is_none() {
            push(&mut errors, format!("{base}/agent"), ErrorCode::Reference);
        }
        let model = input.models.get(&r.model);
        if model.is_none() {
            push(&mut errors, format!("{base}/model"), ErrorCode::Reference);
        }
        let provider_ok = input.providers.contains_key(&r.provider);
        if !provider_ok {
            push(
                &mut errors,
                format!("{base}/provider"),
                ErrorCode::Reference,
            );
        }
        let account = input.accounts.get(&r.account);
        if account.is_none() {
            push(&mut errors, format!("{base}/account"), ErrorCode::Reference);
        }
        if let Some(pool) = &r.pool {
            if !input.has_pool(pool) {
                push(&mut errors, format!("{base}/pool"), ErrorCode::Reference);
            }
        }
        // Account/provider agreement (only when both sides resolve).
        if provider_ok {
            if let Some(acct) = account {
                if input.providers.contains_key(&acct.provider) && acct.provider != r.provider {
                    push(&mut errors, format!("{base}/provider"), ErrorCode::Context);
                }
            }
        }
        // Capability bounds against agent and model sources.
        let caps = &r.capabilities;
        if !caps.exact_selection {
            push(
                &mut errors,
                format!("{base}/capabilities/exact_selection"),
                ErrorCode::Capability,
            );
        }
        if let Some(agent) = agent {
            let acaps = &agent.capabilities;
            if caps.workspace_write && !acaps.workspace_write {
                push(
                    &mut errors,
                    format!("{base}/capabilities/workspace_write"),
                    ErrorCode::Capability,
                );
            }
            if caps.tool_use && !acaps.tool_use {
                push(
                    &mut errors,
                    format!("{base}/capabilities/tool_use"),
                    ErrorCode::Capability,
                );
            }
            if caps.exact_selection && !acaps.exact_selection {
                push(
                    &mut errors,
                    format!("{base}/capabilities/exact_selection"),
                    ErrorCode::Capability,
                );
            }
        }
        if let Some(model) = model {
            let mcaps = &model.capabilities;
            if caps.tool_use && !mcaps.tool_use {
                push(
                    &mut errors,
                    format!("{base}/capabilities/tool_use"),
                    ErrorCode::Capability,
                );
            }
            if caps.context_tokens > mcaps.context_tokens {
                push(
                    &mut errors,
                    format!("{base}/capabilities/context_tokens"),
                    ErrorCode::Capability,
                );
            }
        }
    }

    // Evidence intervals for every timed fact.
    for (rid, st) in &input.state.resources {
        let base = format!("/state/resources/{rid}");
        check_fact_time(
            &st.availability,
            &join(&base, "availability"),
            evaluated_at,
            &mut errors,
        );
        check_fact_time(
            &st.discovery,
            &join(&base, "discovery"),
            evaluated_at,
            &mut errors,
        );
        check_fact_time(&st.cost, &join(&base, "cost"), evaluated_at, &mut errors);
        check_fact_time(
            &st.ceiling,
            &join(&base, "ceiling"),
            evaluated_at,
            &mut errors,
        );
        // Discovery context binding (only for resolvable resources).
        if let Some(r) = input.resources.get(rid) {
            if let Some(d) = st.discovery.value() {
                let dbase = format!("{base}/discovery/value");
                if d.profile != r.profile {
                    push(&mut errors, join(&dbase, "profile"), ErrorCode::Context);
                }
                if let Some(agent) = input.agents.get(&r.agent) {
                    if d.adapter_version != agent.adapter_version {
                        push(
                            &mut errors,
                            join(&dbase, "adapter_version"),
                            ErrorCode::Context,
                        );
                    }
                }
                if !d.selection_supported && (d.complete || !d.advertised.is_empty()) {
                    push(&mut errors, &dbase, ErrorCode::Context);
                }
            }
        }
    }
    for (acct_id, f) in &input.state.budgets {
        check_fact_time(
            f,
            &format!("/state/budgets/{acct_id}"),
            evaluated_at,
            &mut errors,
        );
    }
    for (pool, f) in &input.state.quotas {
        check_fact_time(
            f,
            &format!("/state/quotas/{pool}"),
            evaluated_at,
            &mut errors,
        );
    }

    // Quota demand presence and checked demand+reserve arithmetic.
    for (pid, p) in &input.policies {
        if let Some(reserve) = p.hard.quota_reserve {
            match input.task.demand {
                None => push(&mut errors, "/task/demand", ErrorCode::Unit),
                Some(demand) => {
                    if demand.checked_add(reserve).is_err() {
                        push(
                            &mut errors,
                            format!("/policies/{pid}/hard/quota_reserve"),
                            ErrorCode::Overflow,
                        );
                    }
                }
            }
        }
    }

    errors
}

fn normalize(input: &mut ValidatedInput) {
    let evaluated_at = input.evaluated_at;
    for st in input.state.resources.values_mut() {
        st.availability = st.availability.clone().normalized(evaluated_at);
        st.discovery = st.discovery.clone().normalized(evaluated_at);
        st.cost = st.cost.clone().normalized(evaluated_at);
        st.ceiling = st.ceiling.clone().normalized(evaluated_at);
    }
    for f in input.state.budgets.values_mut() {
        *f = f.clone().normalized(evaluated_at);
    }
    for f in input.state.quotas.values_mut() {
        *f = f.clone().normalized(evaluated_at);
    }
    // Absent resource layers become all-unknown state.
    let resource_ids: Vec<ResourceId> = input.resources.keys().cloned().collect();
    for rid in resource_ids {
        input
            .state
            .resources
            .entry(rid)
            .or_insert_with(|| ResourceState {
                availability: Fact::unknown_absent(),
                discovery: Fact::unknown_absent(),
                cost: Fact::unknown_absent(),
                ceiling: Fact::unknown_absent(),
            });
    }
}

/// Validate one snapshot from raw bytes. Returns a normalized
/// [`ValidatedInput`] or the errors of the first failing stage.
pub fn validate(bytes: &[u8]) -> Result<ValidatedInput, InputErrors> {
    // Stage: size.
    if bytes.len() > MAX_INPUT_BYTES {
        return Err(InputErrors::from_raw(vec![ValidationError::new(
            "",
            ErrorCode::Size,
        )]));
    }
    // Stage: parsing (UTF-8, JSON syntax, duplicate keys, integer tokens).
    let text = match std::str::from_utf8(bytes) {
        Ok(t) => t,
        Err(_) => {
            return Err(InputErrors::from_raw(vec![ValidationError::new(
                "",
                ErrorCode::Syntax,
            )]))
        }
    };
    let parsed = match parse_utf8(text) {
        Ok(p) => p,
        Err(_) => {
            return Err(InputErrors::from_raw(vec![ValidationError::new(
                "",
                ErrorCode::Syntax,
            )]))
        }
    };
    if !parsed.duplicates.is_empty() || !parsed.non_integers.is_empty() {
        let mut raw: Errs = parsed
            .duplicates
            .iter()
            .map(|p| ValidationError::new(p.clone(), ErrorCode::Duplicate))
            .collect();
        raw.extend(
            parsed
                .non_integers
                .iter()
                .map(|p| ValidationError::new(p.clone(), ErrorCode::Syntax)),
        );
        return Err(InputErrors::from_raw(raw));
    }
    // Stage: version (only decidable when the field is a string).
    {
        let mut raw: Errs = Vec::new();
        for (key, expected) in [
            ("schema_version", SCHEMA_VERSION),
            ("algorithm_version", ALGORITHM_VERSION),
        ] {
            if let Some(Value::String(s)) = parsed.value.get(key) {
                if s != expected {
                    push(&mut raw, join("", key), ErrorCode::Version);
                }
            }
        }
        if !raw.is_empty() {
            return Err(InputErrors::from_raw(raw));
        }
    }
    // Stage: structure.
    let mut input = match build_structure(&parsed.value) {
        Ok(i) => i,
        Err(errors) => return Err(InputErrors::from_raw(errors)),
    };
    // Stage: semantics.
    let errors = semantic_errors(&input);
    if !errors.is_empty() {
        return Err(InputErrors::from_raw(errors));
    }
    normalize(&mut input);
    Ok(input)
}
