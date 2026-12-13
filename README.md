# Allocist

Allocist is a vendor-neutral control plane for deciding **where and when** an AI task should run. The project is at the specification stage. No router has been implemented.

The v0.1 **Deterministic Compute Router** evaluates one task against an explicit resource catalog, policy, state snapshot and evaluation time. It enforces security and contractual limits before ranking eligible routes by preferences such as subscription use and cost. It uses no LLM calls.

- **Selected** recommends one agent, model, provider and billing account.
- **Deferred** identifies temporary blockers or evidence to refresh.
- **Rejected** explains why no route is permissible.

The orchestrator defines the work and controls admission. [Delegist](https://github.com/kousukekikuchi1984/Delegist) handles execution, [Contextist](https://github.com/kousukekikuchi1984/Contextist) preserves continuity, and an independent quality gate decides acceptance.

## Implementation

A zero-dependency Rust library (validation, policy composition, candidate classification and deterministic routing) plus a thin offline CLI:

```sh
cargo build --release
./target/release/allocist < contracts/v0.1/examples/selected.input.json
```

See [CLI replay](docs/cli.md) for input/output, exit codes and determinism. Independent verification lives under `verification/` (routing oracle and host-handoff fixtures).

## Design and specification

- [Architecture and boundaries](docs/architecture.md)
- [Domain model](docs/domain.md)
- [Versioned JSON schemas and examples](contracts/v0.1/README.md)
- [Policy and verification](docs/policy.md)
- [Integration evidence and existing projects](docs/research.md)
- [Milestone, issues and approved decisions](docs/plan.md)
