# Allocist host handoff and Delegist evidence fixtures (A9, issue #10)

An offline integration guide plus executable fixtures for the boundary
between Allocist, the host, and Delegist. Everything here is synthetic:
no credentials, prompts, transcripts or private reports appear in any
fixture, and the harness launches nothing — no Delegist process, agent,
ACP session, provider call or reservation service.

Run the suite from the repository root:

```sh
python3 verification/host-handoff/run_tests.py
```

## Revisions used

| Source | Revision / pin |
| --- | --- |
| Allocist design (`docs/research.md`, `docs/architecture.md`, `docs/policy.md`, `docs/domain.md`) | this repository at the A2 freeze (`2e62fbe`, PR #13) |
| Delegist code and contracts reviewed read-only | `fafc9aabac3a890d990171e2d7a3becee2d7a40d447a06fe9a59742a31633e1a` (the pin recorded in Allocist `docs/research.md`): `src/main.rs` receipt/classification, `src/usage.rs`, `docs/architecture.md`, `docs/models.md`, `docs/worker-usage.md` |
| Delegist issue #28 (worker token evidence) and its capability matrix | issue #28, pinned at Delegist PR #29 draft `f469fff5bcd4e83ca2c01437024362cb1691b41d047e234dc91e08706f3c01af`; adapters Codex ACP 2.13.0, Claude Agent ACP 0.116.0, OpenCode 1.19.6 |
| Delegist issue #30 (OpenCode model substitution) | issue #30 body and its 2026-12-13 direct-ACP reproduction comment (OpenCode 1.19.6 and 2.5.1) |

No sibling repository was modified.

## Wire fields vs host-owned metadata

Fixtures keep the two apart deliberately:

- **Upstream wire fields** (under `upstream_wire`): the Delegist run
  receipt `{"status", "id"?, "error"?, "exit_code"?, "report"?}` — where
  `exit_code` is the *adapter* process exit, never the dispatcher exit —
  the `delegist models` discovery object (`agent`,
  `adapter_version`, `source`, `selection_supported`, `current_model`,
  `models[]` prefix, `complete`), and the private-report
  `worker_usage` object (adapter, version, scope, completeness, counts).
- **Host-owned scenario metadata** (under `host_context`): the captured
  dispatcher exit code (0/1/2 from the Delegist process), report
  evidence read by the host (stop reason, saved-or-not, adapter exit),
  the trusted catalog/profile/account state at admission time, the
  native observed model from independent host evidence, quality-gate
  verdicts, and Allocist decisions themselves. The host maps
  `models[].id` values to exact advertised selectors and binds the
  discovery profile from its own trusted context; profile is not a
  Delegist wire field.

## The handoff, step by step

1. **Selection is only a recommendation.** Allocist returns Selected
   with an exact binding (resource, agent, model selector, provider,
   account, profile), Deferred with blockers, Rejected with reasons, or
   an invalid-input result. None of these launches work, reserves
   capacity, or starts a timer.
2. **The host revalidates before admission** against the *current*
   catalog revision: binding tuple unchanged, profile and adapter
   version un-drifted, account still authorized for the project,
   evidence not expired (expiry equality is stale), latest start not
   reached (equality is too late), and capacity/quota still present for
   the shared account or pool. Any drift refuses admission; the host
   does not silently repair the binding or substitute a model.
3. **Admission is the host's atomic act.** Two Allocist calls can both
   select the last slot; the host's reservation awards it to at most
   one (fixture `two-selections-one-slot`). The loser gets a fresh
   decision request, never an automatic fallback.
4. **Execution.** Only after admission the host invokes Delegist once
   with the workspace, task label, prompt file and exact model argument
   from the binding. Delegist has no provider/account run flags, so the
   host must enforce those identities through the runtime profile and
   refuse admission if the mapping cannot be honoured. No discovery is
   generated from a Cartesian product of advertised options × accounts.
5. **Execution evidence is classified, not believed.** The host
   combines receipt status and the *dispatcher* exit (completed/0,
   failed/1, unknown/2), then reads the private report only as needed:
   completed additionally requires a saved report and an `end_turn`
   stop with a clean adapter exit. Missing, malformed or contradictory
   evidence (including a completed receipt paired with dispatcher exit
   1, or a nonzero adapter `exit_code`) is unknown.
6. **Model compliance is separate from the receipt.** Requested model,
   any selection acknowledgement, the native effective-model evidence
   and per-model counters are recorded independently. An acknowledged
   selection (`request_only`) never proves the effective model, and a
   matching label still leaves compliance *unverified* because
   Delegist advertises no strict enforcement. A differing native model
   is a violation requiring compliance review even when execution
   completed cleanly — as in Delegist #30, where the run approved
   `opencode/glm-5.3-flash-free`, completed on
   `opencode/big-pickle` per the native assistant message, and the
   scoped ACP counts matched that message. That incident does **not**
   establish that an explicit setter succeeded in the live run (the
   setter outcome was not captured); the fixture records it as
   `not_captured_in_live_run` and keeps selection, effective model and
   usage attribution as three separate facts.
7. **Usage evidence is scoped and never becomes quota.** Codex reports
   root-thread turn totals with the current model as a *hint* only.
   Claude reports a main-loop aggregate plus separate model deltas
   (including subagents/internal calls) that overlap it — the two must
   never be summed. OpenCode 1.19.6 reports only the last assistant
   message (`partial`, no model attribution, reasoning separate); a
   later OpenCode release aggregates the root turn instead, so an
   upgrade must change the declared scope explicitly. Token counters
   are never converted into remaining quota.
8. **Failure means reconcile, then stop.** Failed/unknown/missing/
   malformed/contradictory outcomes may have left side effects
   (processes, workspace and Git changes, external effects). The host
   reconciles those surfaces before any new attempt, records possible
   side effects, and performs no automatic retry or fallback. Unknown
   or missing results stay unresolved until reconciliation finishes.
9. **Acceptance is independent.** A completed receipt is not task
   acceptance (`task_verified` is always false upstream). Only the
   separate quality gate records acceptance, and it can reject a
   cleanly completed run. Contextist, if used, stores only the work
   reference and evidence references for continuity — it does not
   decide admission, execution or acceptance.

## Forbidden transitions

The harness rejects, and the incorrect fixtures assert detection of:
launching on Deferred/Rejected/invalid input, admitting after profile,
expiry or deadline drift, admitting a second competitor for one slot,
retrying or falling back after unknown/failed runs, treating a
request-only acknowledgement as enforced identity, summing overlapping
Claude scopes, inferring remaining quota from token counters, and
accepting a task without the independent gate.

## Fixture map

| File | Covers |
| --- | --- |
| `fixtures/admission.json` | Admission after revalidation, profile drift, expiry/deadline equality, Deferred/Rejected/invalid never launching, two selections for one slot |
| `fixtures/discovery.json` | Truncated discovery with missing ID, complete absence, unsupported selection, acknowledged-but-not-enforced (strict and non-strict), adapter mismatch |
| `fixtures/receipts.json` | completed/0, failed/1, unknown/2, missing, malformed, contradictory, missing-report and non-`end_turn` completions |
| `fixtures/usage.json` | OpenCode last-message scope, Claude overlapping scopes, Codex hint-only attribution, the #30 substitution-after-completion case |
| `fixtures/acceptance.json` | Gate pass/fail after completion, completion without a gate, failed run with no retry |
| `fixtures/incorrect.json` | Deliberately wrong host actions the harness must detect |

## Limitations

- The harness models host decision points only; it implements no
  production admission, execution, billing or routing, and it does not
  parse real Delegist reports (fixtures carry the minimal host-read
  evidence fields).
- Adapter behaviour beyond the pinned revisions above (including the
  OpenCode 2.5.1 scope change noted in #28) is represented as declared
  scope metadata, not re-measured.
- Capacity is modelled as a single integer slot; real hosts reserve
  shared quota/budget atomically under their own locks.
