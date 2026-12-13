# Allocist 0.1 wire contract

Frozen for [A2](https://github.com/kousukekikuchi1984/Allocist/issues/3), algorithm `1`. This directory specifies the future implementation. JSON Schema draft 2020-12 defines shape. The semantic checks below and [policy rules](../../docs/policy.md) are also mandatory. Change the schema version for incompatible shapes and the algorithm version for changes to evaluation or explanation.

## Examples

Each pair represents one independent invocation. Values are synthetic and convey no claim about a real agent, provider or account.

| Snapshot | Expected response | Why |
| --- | --- | --- |
| [Ready](examples/selected.input.json) | [Selected](examples/selected.decision.json) | An explicitly authorized subscription advertises the requested selector. Quota is optional. |
| [Busy](examples/deferred.input.json) | [Deferred](examples/deferred.decision.json) | The host may check again at 105. No slot is reserved. |
| [Strict](examples/rejected.input.json) | [Rejected](examples/rejected.decision.json) | Request-only selection cannot guarantee inference identity. |
| [String timestamp](examples/wrong-type.input.json) | [Shape error](examples/wrong-type.invalid.json) | Fails input schema validation. |
| [Unknown account](examples/missing-account.input.json) | [Reference error](examples/missing-account.invalid.json) | Matches the input schema but fails semantic validation. |

## Transport and limits

- Read one [input](input.schema.json) as UTF-8 JSON, at most 1,048,576 bytes including whitespace. Reject duplicate keys before materializing maps. Require integer tokens without fractions or exponents, nonnegative inputs through 9,007,199,254,740,991. Use checked arithmetic with this magnitude limit. Reject invalid Unicode and control characters in identifiers and selectors.
- Each catalog map, manifest and ID set has at most 256 entries. This includes at most 256 resource candidates. IDs use 1–64 ASCII characters per schema. Exact selectors use 1–256 UTF-8 **bytes**. The schema checks characters, so also check encoded length. At most 64 advertised IDs per discovery fact. Hosts with a larger list retain a prefix and set complete to false.
- Emit either one [decision](decision.schema.json) or one [invalid input result](invalid.schema.json). Canonical output uses UTF-8 JSON, keys sorted by ASCII bytes, minimal decimal integers, no spaces outside strings, no optional escapes, and one trailing LF. Examples are indented for review. Output cardinality is bounded by the schemas. Never truncate a decision.
- No user text, credentials, paths, raw reports, prompts or provider labels. Only host-approved opaque references and exact selector values may cross the boundary. Refuse sensitive values before constructing a snapshot. Do not echo invalid values or unknown key names. The host controls access and retention of snapshots and explanations.

## Semantic validation

1. Validate the envelope, versions and closed shapes. Map keys are typed identities. Resolve every reference within its namespace. Task model, binding IDs, policy resource lists, state keys, account contract and pool references must exist. Project names, service identities, region, data class, terms, source, window and host control references are externally managed labels. A profile identifies one trusted workspace and credential context. The host verifies external references and policy completeness before routing.
2. Manifest IDs equal policy keys. Require exactly one organization policy targeting organization, at most one project and task policy targeting this task's project and ID respectively, and one contract policy per account, targeted by account ID and referenced by that account. No other layers. Policy allow and deny sets contain resource IDs. An allowlisted resource binds its entire catalog tuple including profile and region. The host must reauthorize changed bindings. Contract rules apply only to the target account. Require account provider equality and task project membership for permission, with mismatched providers invalid and missing membership denied.
3. Resource capabilities cannot exceed their sources. Agent bounds workspace_write, tool_use and exact_selection. Model bounds tool_use and context_tokens. Omitted booleans mean false and omitted numeric capabilities mean zero. Require exact_selection on every route. Task model, when present, restricts the logical target. Always use the resource's exact selector. Security policies relying on effective identity must set strict_model. Only the trusted host may certify enforced_by or charge_control.
4. All amounts share the snapshot currency (micros) or quota_unit and window. The host normalizes these before submission and rejects incompatible data. A pool denotes configured quota control. quota_reserve including zero activates the check and requires task demand. Resolve quotas by pool, budgets by account and other facts by resource. An omitted fact is unknown. Only the charge ceiling can prove an upper bound. require_budget activates a remaining-budget check even without a fixed spend_cap.
5. Bind discovery profile and adapter version to the resource and agent. Unsupported selection requires an incomplete empty list. Treat absent IDs in a truncated result as unknown. For every timed fact require as_of ≤ evaluated_at and as_of < expires_at. Explicit stale requires expires_at ≤ evaluated_at. Normalize expired observations and estimates to stale. Source identifies the method for estimates. Ignore nonfuture busy hints. An impossible start window is a valid exclusion.
6. Produce at most 64 distinct validation errors sorted by path then code. Report the first failing stage only (size, parsing, version, structure, semantics). Use JSON Pointer paths to known fields, empty for document errors and the nearest safe ancestor for sensitive or oversized paths. Suppress derivative failures from unresolved references.

| Error codes | Meaning |
| --- | --- |
| SIZE, SYNTAX, DUPLICATE | Input byte limit, malformed encoding or JSON, repeated object key |
| VERSION, SHAPE | Unsupported declared version, schema violation including duplicate set elements |
| REFERENCE, MANIFEST, CONTEXT | Bad internal reference, missing or mistargeted layer, inconsistent provider or discovery context |
| TIME, UNIT, OVERFLOW | Invalid evidence interval, missing required quota demand, arithmetic range exceeded |
| CAPABILITY, SELECTOR | Inconsistent capability claims, excessive UTF-8 selector length |

## Decision registry

Echo the input header, task ID and policy revisions. Evaluate all resources. Each evaluation records the sorted, distinct metric names examined, including missing readings. Resolve them against that resource, account or pool in the retained snapshot. Emit reasons only for the dominant disposition, one per applicable code. Include the metric for a fact-based reason and the responsible policy ID for a policy rule. When several policies bind equally, choose the smallest ID. Omit policy for intrinsic checks. Rejected aggregates unique exclusion codes in ASCII order.

| Exclusion code | Meaning |
| --- | --- |
| CONTRACT_DENIED | Any authorization, project, data class, region or contractual term fails |
| CAPABILITY_MISSING | Effective capability below the required level |
| MODEL_MISMATCH | Logical model differs from task requirement |
| SELECTION_UNSUPPORTED | No exact control or fresh discovery explicitly denies support |
| ASSURANCE_INSUFFICIENT | Effective identity enforcement required but unavailable |
| WINDOW_EMPTY, DEADLINE_REACHED | Incompatible bounds or exclusive latest start reached |
| DISABLED, METERED_DENIED | Observed administrative disablement or prohibited metered plan |
| CHARGE_UNSUPPORTED, CAP_EXCEEDED | Required charge control unavailable or observed ceiling exceeds cap |
| QUOTA_UNSUPPORTED | Required quota control has no configured pool |
| NO_RESOURCES | Empty catalog, outcome only |

| Blocker code | Meaning |
| --- | --- |
| DISCOVERY_UNKNOWN, MODEL_ABSENT | No reliable positive discovery, or confirmed absence in a complete snapshot |
| TOO_EARLY, BUSY | Earliest start in the future or observed busy |
| AVAILABILITY_UNKNOWN | No current observed availability |
| CEILING_UNKNOWN | Missing trustworthy upper bound for an active monetary check |
| BUDGET_UNKNOWN, BUDGET_LOW | Required balance unavailable or below the observed ceiling |
| QUOTA_UNKNOWN, QUOTA_LOW | Required quota unavailable or below demand plus reserve |

For every eligible candidate emit one rank component per composed preference, in priority order. Subscription uses static quality and 0 or 1. Lower cost uses cost, greater headroom uses quota minus demand. Unknown quality omits value and includes stale readings. Other qualities require value. Resource ID is the implicit last key. See [ordering and time rules](../../docs/policy.md).

Cross-check the selected binding against the winning resource exactly. Deferred lists every blocked ID and no winner. Rejected requires no eligible or blocked resource. A decision cannot grant execution authority or imply acceptance. See [host handoff](../../docs/architecture.md).
