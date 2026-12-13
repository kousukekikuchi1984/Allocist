# Milestone — v0.1 Deterministic Compute Router

**Specification approved.** See the [frozen contract](../contracts/v0.1/README.md). The [implementation order](https://github.com/kousukekikuchi1984/Allocist/issues/2) groups the ten issues by phase. Create each working branch from updated `main` once its prerequisites merge. Target `main` for each PR. Review [architecture](architecture.md), [types](domain.md), [policy](policy.md) and [evidence](research.md) before implementation.

## Approved decisions

| Question | Decision | Affects |
| --- | --- | --- |
| Is a separate implementation justified? | Build the offline decision function and reuse external services as documented in A1. | A1 |
| Who may certify bindings, contract terms and effective model enforcement? | Require a host-controlled manifest. Treat current Delegist-only routes as request-only. Reject strict workloads without independent controls. | A2, A4 |
| Must every route specify an exact model? | Require an explicit selector and fresh positive discovery for Delegist. Leave agent-default routing out. | A2, A5 |
| Which uncertainty is acceptable for spending? | Permit estimates only for ranking. Require enforceable ceilings and host reservations for hard limits. Keep optional quota optional. | A4, A5 |
| Who sets freshness and how should deadlines work? | Trusted host supplies per-metric expiry under organization limits. Use exclusive latest start, no completion prediction. | A2, A5 |
| Which interface and audit scope should ship? | Rust library plus offline JSON command, full candidate reasons, host-owned restricted retention. Limit sanitized input to 1 MiB and 256 candidates. | A2, A7 |
| Who controls preference order? | Organization first, then project and task. Leave subscription priority opt-in. | A4, A6 |

## GitHub issues

Each row gives the scope and observable completion criteria. Dependencies use stable plan IDs.

| ID and issue title | Depends on | Acceptance criteria |
| --- | --- | --- |
| [#2](https://github.com/kousukekikuchi1984/Allocist/issues/2) A1 Compare reuse candidates and record build decision <br> `research/a1-router-reuse` | — | Check Claude Code Router and LiteLLM public APIs for offline evaluation of two agents sharing an account, strict model denial, unknown quota deferral and stable ties. Record versions, license fit, gaps and adopt, wrap or build decision. Stop redundant work if an existing engine passes. |
| [#3](https://github.com/kousukekikuchi1984/Allocist/issues/3) A2 Freeze the versioned snapshot and decision contract <br> `docs/a2-routing-contract` | A1, human review | Resolve the questions above, publish schemas, limits, reason registry, valid examples for all three outcomes and invalid input examples. Record the admission trust boundary. |
| [#4](https://github.com/kousukekikuchi1984/Allocist/issues/4) A3 Add typed inputs and validation <br> `feat/a3-typed-inputs` | A2 | Implement distinct IDs, references, evidence normalization, units and checked arithmetic. Reject duplicate keys, invalid times and incomplete mandatory policies deterministically. |
| [#5](https://github.com/kousukekikuchi1984/Allocist/issues/5) A4 Compose hard rules and preference lists <br> `feat/a4-policy-composition` | A3 | Implement scope resolution and intersections. Prove deny precedence, empty allowlists, monotonic eligibility and preference order with table and property tests. |
| [#6](https://github.com/kousukekikuchi1984/Allocist/issues/6) A5 Classify candidate constraints and blockers <br> `feat/a5-candidate-eligibility` | A3 | Against a typed composed policy fixture, classify each candidate and emit reasons. Cover exact identity, stale discovery, shared quotas, enforced caps and time boundaries. |
| [#7](https://github.com/kousukekikuchi1984/Allocist/issues/7) A6 Choose and explain a deterministic outcome <br> `feat/a6-deterministic-routing` | A4, A5 | Implement pure routing, ranking, tie-breaks and recheck hints. Pass every review fixture including mixed exclusions and blockers. |
| [#8](https://github.com/kousukekikuchi1984/Allocist/issues/8) A7 Provide offline JSON replay <br> `feat/a7-json-replay` | A6 | Read one bounded snapshot from stdin. Emit one canonical decision or separate validation error. Document exits, examples and replay across environments. No discovery or dispatch. |
| [#9](https://github.com/kousukekikuchi1984/Allocist/issues/9) A8 Build independent verification cases <br> `test/a8-routing-oracle` | A2 | Publish synthetic snapshots, expected decisions and an independent small-catalog oracle. Include permutations, conflicting policies, overflow and expiry cases. Avoid production evaluator reuse. |
| [#10](https://github.com/kousukekikuchi1984/Allocist/issues/10) A9 Document and test the host handoff <br> `test/a9-host-handoff` | A2 | Supply sanitized Delegist-shaped fixtures for truncated discovery, mismatch, partial usage, missing receipts and completion without acceptance. Walk through profile drift and competing admissions without invoking an agent. |
| [#11](https://github.com/kousukekikuchi1984/Allocist/issues/11) A10 Verify release readiness <br> `ci/a10-release-readiness` | A7, A8, A9 | Run oracle, golden, property and malformed-input suites in CI. Review dependency and side-effect boundaries, compare replay bytes and document limitations and compatibility. Obtain independent review. |

**Parallel work.** After A2, run A3, A8 and A9 independently. After A3, split A4 and A5 using agreed composed-policy types. Merge at A6, then A7 and A10.

**Exit criteria.** All valid fixtures produce exactly one explainable outcome offline. Invalid inputs never produce a binding. Security, evidence and ordering properties pass. A host can distinguish selection, admission, execution and acceptance using only documented examples. No Delegist or Contextist changes, live provider access or resolution of their open issues is required.
