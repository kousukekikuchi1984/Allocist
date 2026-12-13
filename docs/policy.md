# Routing policy semantics and verification

## Composition

Require an explicit organization baseline. The host declares applicable project, task and binding-specific contract layers in a trusted manifest. Validate required layers before evaluation. A requester may narrow access. Only trusted configuration can establish permissions, capability or enforcement.

- Conjoin hard rules from every applicable layer. Intersect allowlists, union denials and required capabilities, take the highest minimum assurance and quota reserve, lowest spend ceiling, latest earliest-start and earliest exclusive cutoff. A denial wins. An omitted optional restriction adds no constraint. An empty allowlist allows nothing. Require explicit baseline authorization for bindings and data classes. Missing authorization fails closed.
- Use one ordered preference list per scope, concatenated organization, project, task. Keep the first occurrence of each key. Contracts only restrict. Reject duplicate layers at one scope for the same target. Defaults are an empty list and the final resource ID tie-break. No numerical weights, executable rules or dependence on input map order.
- Tightening a hard rule may remove candidates or change the winner. It cannot introduce a newly eligible resource. Preferences cannot change eligibility.

## Evaluation order

Evaluate each resource against the same frozen snapshot. A permanent failure dominates a temporary blocker on that resource. Permanent here means that time or refreshed telemetry alone cannot fix it.

| Hard test | Exclude | Temporarily block |
| --- | --- | --- |
| Security and contract | Unauthorized project, agent, provider, account, region, data class, retention terms or profile, explicit deny, missing required isolation or contractual proof | Never wait for an implicit grant |
| Capability and identity | Insufficient effective capability, wrong requested model, unsupported exact control, strict effective-model requirement without trusted enforcement | Required discovery missing, expired or incomplete without the requested ID |
| Start window | Empty intersection or now ≥ cutoff | Now before earliest start |
| Availability | Trusted administrative disablement | Busy or no fresh observed Ready |
| Metering and limits | Metered use forbidden, no mechanism to enforce a hard spend cap, bound above fixed cap, no mechanism for a required quota control | Fresh remaining budget below bound, insufficient quota or required balance evidence unavailable |

For every binding, require fresh observed discovery in the correct context. An advertised match suffices even in a prefix. In a complete snapshot absence blocks pending new discovery. In an incomplete snapshot absence is unknown. A fresh report of unsupported selection excludes this binding. Missing discovery alone never establishes lack of support. Discovery never proves effective identity. If a security restriction depends on actual model identity, require Enforced even when a requested-model allowlist matches.

Apply budget and quota checks only when required. Require observed authoritative bounds for monetary caps and enforce them at admission. Compare charge ceiling ≤ fixed cap and, when required, ≤ remaining budget. Compare remaining quota ≥ demand + reserve using checked arithmetic. An estimate below a cap is insufficient. A configured control with temporarily missing readings blocks, including when the ceiling reading is absent. Only lack of the control itself is a permanent failure. A binding incapable of that control is excluded. No quota feed is necessary when quota is optional.

Rank eligible resources lexicographically, lowest first. Supported keys are subscription first (subscription 0, metered 1), lower cost and greater quota headroom. For a numeric key sort by evidence class first (observed 0, estimated 1, stale or unknown 2), then numeric value in the requested direction. Compare only the key's specified currency or quota unit and window. Treat incomparable optional readings as unknown and ignore stale values. Headroom uses remaining minus demand with signed checked arithmetic. Missing demand gives unknown. Finish with ascending ResourceId bytes.

- **Selected** if any eligible candidate exists. Return the minimum rank and its binding.
- **Deferred** if none is eligible and at least one otherwise permissible route is blocked. Return all such IDs. For each, take the maximum of known future blocker times if all blockers have times. Omit that candidate's hint otherwise. Return the earliest resulting hint strictly before cutoff, if any. A hint promises no admission. Never infer a reset from a missing observation.
- **Rejected** otherwise, including an empty catalog (NO_RESOURCES). Return the sorted union of exclusion reasons. A predicted release after cutoff is only advisory. A proven mandatory wait extending to cutoff makes the window empty.

Use stable codes such as CONTRACT_DENIED, ASSURANCE_INSUFFICIENT, DISCOVERY_UNKNOWN, QUOTA_LOW and DEADLINE_REACHED. Sort evaluations and blocked IDs by resource ID, reasons by code, policy ID and metric, and references by ID. Deduplicate exact duplicates. Emit ASCII-sorted object keys, UTF-8, decimal integers and no incidental timestamps. Preserve order only in semantically ordered lists.

## Verification contract

| Invariant | Verification method |
| --- | --- |
| Pure replay and total ordering | Golden decisions across repeated runs and shuffled unordered inputs. Vary host clock, timezone and environment. Compare canonical bytes including reasons. |
| Selection safety | Generate small catalogs and compare with an independent exhaustive eligibility and rank oracle. Every winner resolves to exactly one input resource and satisfies every hard rule. |
| Composition safety | Generate stricter constraints and check eligible-set inclusion. Permute preferences and assert identical eligibility. Test explicit deny against a preferred subscription. |
| Outcome partition | Enumerate empty, excluded, blocked and eligible combinations. Exactly one outcome for every valid input. No executable binding on Deferred or Rejected. |
| Evidence integrity | At expiry, stale and unknown cannot satisfy observed requirements. Verify scoped units, equal limits, zero, maximum integer, overflow and future timestamps. Never derive policy compliance from acknowledgement or receipt. |
| No side effects or authority escalation | Review dependencies and core imports. Run offline with synthetic snapshots. Assert unchanged input, no subprocess or provider access, and no admission, retry or acceptance field. |
| Safe failure and explanation | Fuzz malformed JSON, duplicate keys, unknown rules, dangling references and invalid evidence. Check stable errors and absence of secrets in decisions. |

### Minimum review fixtures

Assume baseline authorization, matching discovery and Ready unless varied. At time 100, A is a preferred subscription and B is metered. Both meet capabilities.

| Change | Expected result |
| --- | --- |
| A violates residency, B permitted | Selected B regardless of cost |
| A denied, B busy until 120 | Deferred B with hint 120 |
| Same, cutoff 120 and B has a binding earliest start of 120 | Rejected |
| Both require strict identity, both only acknowledge configuration | Rejected even with a prior completed receipt |
| Only A, required quota 5, observed 5 expires at 100, reserve 0 | Deferred at 100, Selected at 99 if already observed |
| Only A, quota unknown and optional | Selected A |
| Equal preferences, opposite catalog orders | Selected A with identical explanation |
| Two calls see one remaining slot | Both may select A. Host admission grants at most one. |
| Operator observes a different model after completion | Host records violation independently, no implicit reroute or acceptance |
