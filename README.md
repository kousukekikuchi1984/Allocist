# Allocist

**Policy-driven compute allocation for coding agents.**

Allocist is a planned vendor-neutral AI compute scheduler designed to allocate tasks across coding agents, models, providers, and billing accounts according to user-defined policies.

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

## Relationship with Delegist

Allocist determines **where and when** a task should be executed.

Delegist determines **how** a task is delegated to a coding agent.

The two projects are intended to remain independent and composable.

## Status

**Concept / Pre-development**

Allocist is currently in the conceptual stage. Development has not started.

Its design will be informed by practical experience with Delegist and real-world coding agent workloads.

Architecture, implementation details, and release schedules remain undecided.

---

*Allocate intelligence, deterministically.*

*Use LLMs for reasoning. Use deterministic software for resource management.*
