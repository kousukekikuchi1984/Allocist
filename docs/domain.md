# Domain model

These conceptual types map to the [wire contract](../contracts/v0.1/README.md). Names ending in Id are distinct opaque newtypes. Use ordered sets and maps with unique keys. Internal IDs are case-sensitive ASCII identifiers. External selector values are opaque, case-sensitive UTF-8. Preserve bytes without trimming, splitting on slashes or alias expansion.

| Type | Fields and meaning |
| --- | --- |
| Task | TaskId, optional WorkId, project, data class, required capabilities, optional requested ModelId, optional earliest start and optional exclusive latest start, required quota units if applicable. No prompt. |
| Agent | AgentId, launcher key, adapter version, supported controls and capabilities. An execution interface. |
| Model | ModelId, declared capabilities. A logical target that can have different selectors on different routes. |
| Provider | ProviderId, service identity. Region and terms can differ across deployments. |
| BillingAccount | AccountId, ProviderId, plan (subscription or metered), contract reference, authorized projects. One account can fund several resources. |
| Resource | ResourceId, AgentId, ModelId, exact selector, ProviderId, AccountId, host profile reference, region, supported data classes, approved terms, supported controls, optional PoolId, effective capabilities, model assurance. One explicitly configured binding. |
| Capability | Closed typed requirements such as WorkspaceWrite, ToolUse, ContextTokens(u64), ExactSelection. Boolean requirements need support, numeric requirements need at least the requested amount. |
| Policy | PolicyId, revision, scope, hard rules, ordered preference keys. Closed data types described in [policy](policy.md). |
| ResourceState | Snapshot keyed by scope and metric. Resource availability, optional binding-specific start window and discovery, pool quota, account budget remaining, resource cost estimate and enforceable charge ceiling are independent facts. |
| RoutingInput | Schema and algorithm versions, snapshot ID, evaluation instant, Task, catalog revision and five indexed collections (agents, models, providers, accounts, resources), trusted layer manifest, policy layers and ResourceState. |
| RoutingDecision | Common replay header, ordered candidate evaluations and exactly one outcome below. |

Resource capabilities describe the intersection actually supported through the binding. Validate advertised limits against applicable agent and model declarations. A model feature alone cannot enable a tool blocked by the launcher. Provider and account must agree. A trusted profile binds the workspace context and credentials by reference only. Shared pools use a single PoolId referenced by all consumers. Never duplicate a balance per candidate.

## Evidence

```text
Fact<T> = Observed(value, source, as_of, expires_at)
        | Estimated(value, method, as_of, expires_at)
        | Stale(previous_kind, source, as_of, expires_at)
        | Unknown(reason)
Availability = Ready | Busy(optional next_check) | Disabled
Discovery = { context_ref, adapter_version, selection_supported,
              complete, advertised_exact_ids }
Assurance = RequestOnly | Enforced(control_ref)
```

Observed means directly reported for that metric and scope. It does not upgrade an estimate or make an untrusted source authoritative. Use integer UTC Unix seconds. Require as_of ≤ evaluation time and expires_at > as_of. At or after expiry normalize to Stale, preserving provenance. Reject inconsistent explicit stale intervals. Absent metrics become Unknown. Future next_check is advisory. Missing, expired and estimated values never establish a mandatory observed fact.

Represent amounts as checked unsigned integers with explicit unit and scope. Money uses currency-tagged micros. Quota compares only matching pool, window and unit. Require a task demand in the same unit when enforcing a quota. A cost estimate is distinct from an enforceable upper bound. Avoid exchange rates, floating point, cross-window sums and assumed free subscriptions.

A Delegist binding needs an exact selector (1–256 UTF-8 bytes, no control characters) and selection support. Its acknowledged selection alone is RequestOnly. Enforced requires a separately trusted control covering every inference call including subagents and failover. No such control is assumed. Keep requested ID, selected configuration, effective observations and per-model counters separate in host evidence.

## Output and validation

```text
Header = { schema_version, algorithm_version, snapshot_id, evaluated_at,
           task_id, catalog_revision, sorted_policy_revisions }
Evaluation = { resource_id, disposition, reasons[], evidence_refs[], optional_rank }
Outcome = Selected(binding)
        | Deferred(blocked_resource_ids, optional_recheck_at)
        | Rejected(reasons[])
```

Selected includes resource, agent, model, selector, provider, account and profile reference. A reference resolves only within that snapshot. Include all candidate dispositions and sorted rule codes with policy and metric references. Include rank components only for eligible routes. Exclude secrets, raw reports, free-form labels and prompts. Treat even these explanations as access-controlled.

Reject malformed inputs at validation, including duplicate object keys or IDs, dangling references, mismatched contexts, incompatible units, arithmetic overflow, unsupported versions, unknown rules and missing mandatory policy layers. Report stable errors by field path and code. An empty catalog or conflicting valid constraints is a valid routing problem. Missing optional telemetry is valid too. The host must assign immutable snapshot IDs and retain the exact input for replay.
