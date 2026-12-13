# v0.1 architecture

**Approved design.** [Evidence](research.md) records upstream behavior. The [wire contract](../contracts/v0.1/README.md) defines the interfaces.

## One decision per call

The [reuse review](research.md) supports a small Rust library. A thin offline JSON adapter can serve non-Rust hosts and replay tests. Keep three internal modules in one crate for types and validation, policy composition, and evaluation with explanations. Use established serialization libraries. No plugin runtime or service is needed.

```text
validate(versioned snapshot) -> Result<ValidatedInput, InputErrors>
route(&ValidatedInput) -> RoutingDecision
```

The orchestrator freezes one [input](domain.md) containing task metadata, allowed bindings, all applicable policies, resource facts and evaluation time. Validate references, units and evidence, compose constraints, evaluate every candidate, then rank eligible candidates and explain the [result](policy.md). Invalid input produces no decision. The core reads no clock, environment, files, network, random source or prior decisions. No model call, prompt inspection or mutable global state. The host retains the immutable input and decision together for replay.

## Handoff and authority

| Owner | Responsibility |
| --- | --- |
| Orchestrator | Define what and why, select the next task, supply trusted inputs, decide whether to act and own reconciliation. |
| Allocist | Recommend where and when for this snapshot. No reservation or launch authority. |
| Host admission and runtime | Revalidate policy, identity, availability and binding, enforce limits, reserve shared capacity atomically where required, isolate processes and provision credentials. |
| Delegist | Handle how to dispatch one turn, including ACP negotiation and bounded execution evidence. |
| External quality gate | Independently verify artifacts and acceptance criteria. Record a separate verdict. |
| Contextist | Optionally retain work objectives, decisions, evidence references and continuity through the host. |

**Assumptions.** The host authenticates policy sources, includes every mandatory layer and supplies a trusted inventory of permitted bindings. The router cannot detect omitted rules or prove a runtime's guarantees. The host can refuse admission. If either trust or enforcement is unavailable, do not dispatch.

1. Outside routing, the host supplies a Delegist discovery snapshot for Delegist candidates. Bind it to the launcher version, workspace and credential profile. Treat labels as untrusted. Never generate candidates from the Cartesian product of advertised options and accounts.
2. On Deferred, return blockers to the host. On Rejected, return reasons for policy, task or inventory review. Neither starts a timer or launches work.
3. On Selected, resolve the exact binding from the same catalog revision. Check for drift, including evidence expiry, deadline and shared account consumption. Two calls can select the last slot. Only admission can award it. If a check or reservation fails, stop. A host may explicitly request a fresh decision.
4. For Delegist the host supplies the workspace, compatible task label, prompt file and exact agent and model arguments from the binding. Provider and billing account have no corresponding run flags. Require an independently controlled runtime profile for those identities and prevent disallowed downstream failover. If the mapping cannot be honored, refuse admission. No silent model omission or substitution.
5. Track decision, admission, execution receipt, model compliance, usage and acceptance separately. On completion invoke the independent gate. A mismatch needs compliance review even if tests pass. After failure inspect possible effects. Treat unknown or missing results as unresolved until the host reconciles processes, workspace, Git and external effects. No automatic retry or fallback. Only scoped, sanitized evidence may inform a later snapshot.

## Scope

No persistent queue, daemon, distributed scheduling, database, provider quota collector, agent execution, automatic retries or post-run fallback. No LLM routing or executable policy DSL. A deadline bounds the latest start in v0.1. Fairness, priority across tasks and predicted completion are outside this single-task decision.
