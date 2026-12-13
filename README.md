# Allocist

```mermaid
flowchart LR
  T["Task + available compute"] --> E["Filter · required capabilities and security"]
  E --> P["Rank · quotas, budget and policy"]
  P --> D["Proposed output · routing decision"]
```

**Design-stage project for policy-based compute allocation.**

The design covers how to choose among coding agents, models, providers, and billing accounts. The diagram shows the proposed routing flow. This repository currently documents the design.

## Motivation

As AI-driven software development scales, compute availability, subscription quotas, inference costs, and security constraints become increasingly important.

Allocist aims to treat AI compute resources as interchangeable resources, allowing users to benefit from competition between AI providers without becoming dependent on a specific vendor.

## Objectives

- Allocate tasks across multiple coding agents and providers.
- Maximize the utilization of existing subscription quotas.
- Control metered API usage and inference costs.
- Schedule tasks according to resource availability, priority, and deadlines.
- Enforce security, data governance, and contractual constraints.
- Prevent unsafe retries and implicit fallbacks.
- Make allocation decisions deterministic, explainable, and auditable.
- Eliminate unnecessary LLM inference from resource management.

## Design Principles

- **Deterministic management:** No LLM inference for routing or scheduling.
- **Security first:** Security constraints must never be relaxed for cost or performance.
- **Correctness over availability:** Uncertainty must not be treated as success.
- **Vendor neutrality:** No dependency on a specific agent, provider, or orchestrator.
- **Composition over reinvention:** Integrate with existing dispatchers and execution runtimes.

## Software Factory projects

Allocist would choose **where and when** a task should run. [Delegist](https://github.com/kousukekikuchi1984/Delegist) hands work to the selected coding agent. [Contextist](https://github.com/kousukekikuchi1984/Contextist) preserves the objectives, decisions, and evidence associated with the work.

The three projects have independent responsibilities and can be composed by an orchestrator.

## Status

**Concept / Pre-development**

Allocist is currently in the conceptual stage. Development has not started.

Its design will be informed by practical experience with Delegist and real-world coding agent workloads.

Architecture, implementation details, and release schedules remain undecided.

