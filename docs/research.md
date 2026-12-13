# Evidence and reuse review

Reviewed December 14, 2026 (JST). Findings below are from source, documentation and issue reports. No live agents were run. Issue status and third-party project descriptions are snapshots.

## Verified repository findings

The [original Allocist README](https://github.com/kousukekikuchi1984/Allocist/blob/41c6dd07d3210c10d568bab14f3ae18e739ca97b/README.md) describes a concept spanning scheduling, subscription utilization, budgets and governance. Its diagram puts budgets in ranking. A binding cap needs an eligibility check. Multi-task priority and scheduling can wait.

[Contextist's overview](https://github.com/kousukekikuchi1984/Contextist/blob/9f16babe48b06df74608a25d75dcba05d53d1bf5/README.md) places durable objectives, constraints, decisions and evidence with the work. A work reference suffices here. No dependency on its storage, ontology or lifecycle is needed.

### Delegist at fafc9aabac3a

- [CLI and classification](https://github.com/kousukekikuchi1984/Delegist/blob/fafc9aabac3a890d990171e2d7a3becee2d7a40d447a06fe9a59742a31633e1a/src/main.rs) and [foreground contract](https://github.com/kousukekikuchi1984/Delegist/blob/fafc9aabac3a890d990171e2d7a3becee2d7a40d447a06fe9a59742a31633e1a/docs/architecture.md) cover doctor, models and run. The host supplies the workspace, isolation, authentication environment and overall deadline. One run starts a fresh session through a version-checked launcher (codex, claude or opencode) and sends at most one prompt over direct ACP v1. Reusing a task label starts new work.
- [Discovery contract](https://github.com/kousukekikuchi1984/Delegist/blob/fafc9aabac3a890d990171e2d7a3becee2d7a40d447a06fe9a59742a31633e1a/docs/models.md) covers `delegist models --agent A --cwd DIR`. This launches an adapter and creates a session without prompting. Authentication and native side effects are possible. Success is one JSON line up to 16 KiB. The prefix contains at most 64 entries and 14,000 serialized row bytes. Preserve agent, adapter version, source, selector support, current model, exact IDs and completeness. Missing selector means unsupported and incomplete. Even a complete result covers only that session.
- [Negotiation](https://github.com/kousukekikuchi1984/Delegist/blob/fafc9aabac3a890d990171e2d7a3becee2d7a40d447a06fe9a59742a31633e1a/src/acp.rs) and [model state](https://github.com/kousukekikuchi1984/Delegist/blob/fafc9aabac3a890d990171e2d7a3becee2d7a40d447a06fe9a59742a31633e1a/src/models.rs) implement `delegist run --agent A --task T --cwd DIR --prompt-file FILE [--model ID]`. Without the option there is no model gate. With it, a unique model select in session config must advertise the exact value. An existing match suffices, otherwise one set_config_option must confirm it. Conflicting pre-dispatch updates stop submission. Model stops after launch can yield unknown with MODEL_UNSUPPORTED, MODEL_UNAVAILABLE, MODEL_INVALID, MODEL_REJECTED, MODEL_MISMATCH or MODEL_STATE_UNAVAILABLE. There is no atomic model lock. Optional model_selection records requested, selected_before/after, changes, dispatch attempt and limited Claude last-assistant evidence. Compliance is violation or unverified, strict_enforcement is false.
- One run receipt is at most 384 bytes including newline. Use status and dispatcher exit together. The optional exit_code belongs to the adapter. Completed/0 requires end_turn, clean exit and saved report. Failed/1 can leave effects. Unknown/2 or absent, malformed or contradictory evidence requires reconciliation. ID and report reference can be absent. Version 2 private reports are capped at 8 KiB, may contain sensitive text and task_verified remains false. Evidence may be omitted for space.
- [Usage implementation](https://github.com/kousukekikuchi1984/Delegist/blob/fafc9aabac3a890d990171e2d7a3becee2d7a40d447a06fe9a59742a31633e1a/src/usage.rs) and [worker evidence](https://github.com/kousukekikuchi1984/Delegist/blob/fafc9aabac3a890d990171e2d7a3becee2d7a40d447a06fe9a59742a31633e1a/docs/worker-usage.md) describe optional report-only worker_usage from correlated prompt results. Preserve reported, partial or unavailable and the source scope. Codex 2.13.0 reports root-thread turn totals with a session model hint. Claude 0.116.0 main-agent totals overlap separate model deltas including subagents and internal calls. OpenCode 1.19.6 has partial last-assistant counts without attributable model, with reasoning separate from output. Never sum overlapping scopes, infer remaining quota, or substitute context occupancy, host usage or missing counters for measured model spend.

### Reported evidence and open Delegist issues

[GrokBot milestone #18](https://github.com/kousukekikuchi1984/Delegist/issues/18#issuecomment-7620862080) reports a 103-byte completed receipt followed by seven independent checks. Native session counters were separate evidence.

| Open issue | Implication for Allocist |
| --- | --- |
| [#25 Operational faults](https://github.com/kousukekikuchi1984/Delegist/issues/25) | Keep missing receipts and reconciliation in host tests. |
| [#26 Context efficiency](https://github.com/kousukekikuchi1984/Delegist/issues/26) | Receipt size alone cannot support a savings estimate. |
| [#28 Worker telemetry](https://github.com/kousukekikuchi1984/Delegist/issues/28) | Existing diagnostics leave gaps in attribution. Require no universal token feed. |
| [#30 OpenCode substitution](https://github.com/kousukekikuchi1984/Delegist/issues/30) | Approved opencode/glm-5.3-flash-free, native message reported opencode/big-pickle despite completion. A separate fixture reproduced alternate selection at session creation. The live trigger remains unresolved. This does not establish a successful explicit setter in that run. |

## Existing projects

The middle column summarizes linked upstream documentation. The last column gives proposed decisions.

| Project | Documented overlap | Reuse or gap |
| --- | --- | --- |
| [Claude Code Router](https://github.com/musistudio/claude-code-router) | Local gateway managing multiple coding agents, providers, accounts, model routing and failover | Closest match. Use directly for gateway needs. Check for a standalone decision API before building. Request forwarding and failover sit outside this contract. |
| [LiteLLM](https://github.com/BerriAI/litellm) | Gateway, virtual keys, spend tracking, load balancing and automatic model routing | Reuse existing host spend data when scoped. Keep credentials and traffic there. |
| [Portkey Gateway](https://github.com/Portkey-AI/gateway) | Multi-provider routing, retries and fallback | Leave transport to existing infrastructure. Hidden substitution or retries can invalidate a binding. |
| [RouteLLM](https://github.com/lm-sys/RouteLLM) | Trained strong/weak model routers and evaluation | Borrow comparative evaluation ideas. Exclude learned runtime decisions. |
| [Kueue](https://github.com/kubernetes-sigs/kueue) | Workload admission, quota sharing and reservation | Let existing schedulers own capacity and contention. |
| [Cedar](https://github.com/cedar-policy/cedar) | Typed authorization policies and validation | Reuse an organization's authorization results as scoped hard restrictions. Ranking and time-dependent deferral remain separate. |

## A1 decision — build the decision function, reuse the surrounding services

[Issue #2](https://github.com/kousukekikuchi1984/Allocist/issues/2) asks whether a small wrapper is sufficient. **Decision** — retain A3–A7 for the typed offline contract, validation, policy, selection and replay. Do not build an inference gateway, authorization language, quota collector, reservation manager or ACP client. No upstream code is vendored. Existing gateway and authorization outputs can enter through host-validated facts when their scope matches.

### Reviewed revisions and licensing

| Project | Manifest version or snapshot | Root license |
| --- | --- | --- |
| [musistudio/claude-code-router](https://github.com/musistudio/claude-code-router/blob/6b6ca0cbc47398fb95d55cf01cc5734d45da1130/README.md) | 3.1.6 `6b6ca0cbc473` | [MIT](https://github.com/musistudio/claude-code-router/blob/6b6ca0cbc47398fb95d55cf01cc5734d45da1130/LICENSE) |
| [BerriAI/litellm](https://github.com/BerriAI/litellm/blob/d143aad4a62cc616f050c98d46cc8c22f2dbdbb0/README.md) | 1.115.0 `d143aad4a62c` | [MIT outside enterprise exception](https://github.com/BerriAI/litellm/blob/d143aad4a62cc616f050c98d46cc8c22f2dbdbb0/LICENSE) |
| [Portkey-AI/gateway](https://github.com/Portkey-AI/gateway/blob/669825cbe89ee51569918b8f78a9db486fd69dd4/README.md) | snapshot `669825cbe89e` | [MIT](https://github.com/Portkey-AI/gateway/blob/669825cbe89ee51569918b8f78a9db486fd69dd4/LICENSE) |
| [lm-sys/RouteLLM](https://github.com/lm-sys/RouteLLM/blob/0b64fdafe049e596a3f5657c219329f24af24198/README.md) | snapshot `0b64fdafe049` | [Apache-2.0](https://github.com/lm-sys/RouteLLM/blob/0b64fdafe049e596a3f5657c219329f24af24198/LICENSE) |
| [kubernetes-sigs/kueue](https://github.com/kubernetes-sigs/kueue/blob/37b60a419bd5ea54910530dc4619ca02121f7b75/README.md) | snapshot `37b60a419bd5` | [Apache-2.0](https://github.com/kubernetes-sigs/kueue/blob/37b60a419bd5ea54910530dc4619ca02121f7b75/LICENSE) |
| [cedar-policy/cedar](https://github.com/cedar-policy/cedar/blob/9d6290a679674ec03a2aad420dd1b1c05f7b07f6/README.md) | snapshot `9d6290a67967` | [Apache-2.0](https://github.com/cedar-policy/cedar/blob/9d6290a679674ec03a2aad420dd1b1c05f7b07f6/LICENSE) |

Versions come from the [CCR manifest](https://github.com/musistudio/claude-code-router/blob/6b6ca0cbc47398fb95d55cf01cc5734d45da1130/package.json) and [LiteLLM manifest](https://github.com/BerriAI/litellm/blob/d143aad4a62cc616f050c98d46cc8c22f2dbdbb0/pyproject.toml). LiteLLM's [Rust workspace](https://github.com/BerriAI/litellm/blob/d143aad4a62cc616f050c98d46cc8c22f2dbdbb0/litellm/rust/Cargo.toml) declares MIT. Exclude its separately licensed enterprise directory from this assessment. Permissive licensing appears compatible with evaluating reuse. Before redistributing any component check its exact files and dependencies, retain applicable licenses and notices, and mark modified Apache files. This review grants no rights to hosted services.

### What the interfaces actually select

- **Claude Code Router (CCR)** exposes a local, protocol-compatible gateway to clients. Its internal [request and decision types](https://github.com/musistudio/claude-code-router/blob/6b6ca0cbc47398fb95d55cf01cc5734d45da1130/packages/core/src/routing/contracts.ts) carry request body, headers and session context, then optional model, reason, diagnostics, rewrites and fallback. The [policy helper](https://github.com/musistudio/claude-code-router/blob/6b6ca0cbc47398fb95d55cf01cc5734d45da1130/packages/core/src/routing/policy-engine.ts) returns the first truthy callback result. The [plan builder](https://github.com/musistudio/claude-code-router/blob/6b6ca0cbc47398fb95d55cf01cc5734d45da1130/packages/core/src/routing/execution-plan.ts) supports disabling fallback and constructing attempts without sending them. These internal helpers do not establish a supported standalone allocation API.
- **LiteLLM** separates [select from call](https://github.com/BerriAI/litellm/blob/d143aad4a62cc616f050c98d46cc8c22f2dbdbb0/litellm/router_core.py). The [Rust-backed interface](https://github.com/BerriAI/litellm/blob/d143aad4a62cc616f050c98d46cc8c22f2dbdbb0/litellm/router_rust/core.py) accepts a model and request information and can return a deployment or candidates. [Rust selection](https://github.com/BerriAI/litellm/blob/d143aad4a62cc616f050c98d46cc8c22f2dbdbb0/litellm/rust/crates/router-core/src/select.rs) filters a deployment group and supports randomized simple shuffle with injectable randomness. Other [strategies](https://github.com/BerriAI/litellm/blob/d143aad4a62cc616f050c98d46cc8c22f2dbdbb0/litellm/router_rust/steps/selection.py) use host traffic state. Selecting without forwarding is useful. The reviewed signature provides no explicit allocation clock or closed snapshot of that state.

### Offline contract comparison

Static API walkthrough at evaluation time 100. Each row starts with two authorized ready bindings A and B on different agents sharing account X. Change only the named inputs. Require a stable explanation per candidate, no prompt, provider access, randomness, retry, fallback or reservation. These are interface findings and design judgments, not runtime benchmark results.

| Probe and expected Allocist result | CCR | LiteLLM |
| --- | --- | --- |
| X has five units for demand five. A preferred. Select A and leave a single unchanged balance. | Client already chose its agent. A wrapper must enumerate agents and join accounts. | Can pick a deployment. Caller must represent the cross-agent binding and shared pool. |
| Both agents only acknowledge the requested model. Strict enforcement required. Reject both. | A selected model and a disabled fallback do not certify inference. | Deployment filtering needs an external enforcement predicate. |
| Replace X balance with unknown or expire it at 100. Mandatory quota means defer both. | An absent match cannot distinguish waiting for evidence from prohibition. | Unavailable deployments alone do not encode scope, freshness or a deferral reason. |
| Remove the preference. Reverse inventory and repeat at time 100. Select A by ID with identical reasons. | Ordered callback matching needs canonical ordering and a separate pass to evaluate every restriction. | Shuffle can change the pick. Injected draws alone do not canonicalize order or freeze host strategy state. |

A wrapper would still implement the inventory join, hard constraints, time semantics, ranking and explanation. Calling either selector afterwards could change the winner. Reconsider adoption if an upstream offline API passes all four probes without reimplementing those steps. This assessment is limited to the linked revisions.
