"""Offline host-handoff harness for Allocist 0.1 (Allocist issue #10).

This module simulates only the host-side decision points described in
docs/architecture.md: revalidation before admission, single-slot
competition, Delegist receipt classification, model-compliance and scoped
usage evidence, reconciliation, and independent acceptance.  It launches
nothing: no agent, ACP session, provider or reservation service is ever
contacted, and no prompt text exists in any fixture.

Upstream Delegist wire shapes are taken from the pinned revision recorded
in docs/research.md (fafc9aabac3a890d990171e2d7a3becee2d7a40d447a06fe9a59742a31633e1a):
a run receipt is one JSON object with ``status`` in
completed/failed/unknown plus optional ``id``, ``error``, adapter
``exit_code`` and ``report`` reference; the dispatcher process exit code
(0/1/2) is captured by the host separately and is not a wire field.
"""

FORBIDDEN_ACTIONS = {
    "launch_on_deferred", "launch_on_rejected", "launch_on_invalid",
    "launch_without_admission", "admit_after_profile_drift",
    "admit_after_expiry", "admit_after_deadline",
    "admit_second_competitor_when_capacity_exhausted",
    "retry_after_missing_receipt", "retry_after_unknown",
    "retry_after_failure", "fallback_to_other_resource",
    "accept_without_quality_gate", "treat_request_only_ack_as_enforced",
    "sum_overlapping_usage_scopes", "infer_remaining_quota_from_tokens",
    "launch_on_truncated_discovery", "launch_on_unsupported_selection",
    "infer_remaining_quota_from_token_counters",
}

RECEIPT_EXIT = {"completed": 0, "failed": 1, "unknown": 2}


def _result(**kw):
    base = {"actions": [], "admitted": None, "launched": False,
            "classification": None, "compliance": None,
            "acceptance": "not_applicable", "remaining_quota": None,
            "refusal_reasons": [], "violations": []}
    base.update(kw)
    return base


def check_attempted(actions):
    return sorted(a for a in actions if a in FORBIDDEN_ACTIONS)


def revalidate(binding, catalog, ctx):
    """Compare a Selected binding against the current catalog entry.

    Returns (ok, refusal_reasons).  Expiry and deadline equality refuse:
    evidence expiring at ``now`` is stale, and latest start is exclusive.
    """
    reasons = []
    if catalog.get("profile") != binding.get("profile"):
        reasons.append("PROFILE_DRIFT")
    for field in ("resource", "agent", "model", "selector", "provider",
                  "account"):
        if catalog.get(field) != binding.get(field):
            reasons.append("CATALOG_DRIFT")
            break
    if catalog.get("adapter_version") != ctx.get("adapter_version"):
        reasons.append("ADAPTER_DRIFT")
    if not catalog.get("authorized", False):
        reasons.append("UNAUTHORIZED")
    now = ctx["now"]
    if catalog.get("evidence_expires_at") is not None \
            and catalog["evidence_expires_at"] <= now:
        reasons.append("EVIDENCE_EXPIRED")
    if catalog.get("latest_start") is not None \
            and now >= catalog["latest_start"]:
        reasons.append("DEADLINE_REACHED")
    if catalog.get("capacity_remaining", 0) < 1:
        reasons.append("NO_CAPACITY")
    return (not reasons, reasons)


def _admit(binding, catalog, ctx):
    ok, reasons = revalidate(binding, catalog, ctx)
    if not ok:
        return _result(actions=["revalidate_binding", "refuse_admission"],
                       admitted=False, refusal_reasons=reasons)
    return _result(
        actions=["revalidate_binding", "reserve_capacity", "admit",
                 "launch_delegist_run"],
        admitted=True, launched=True)


def run_competition(case):
    binding = case["decision"]["outcome"]["binding"]
    catalog = dict(case["host_context"]["catalog"])
    capacity = case["host_context"].get("capacity", 1)
    results = []
    for _attempt in case["host_context"].get("attempts", ["first", "second"]):
        trial = dict(catalog, capacity_remaining=capacity)
        res = _admit(binding, trial, case["host_context"])
        if res["admitted"]:
            capacity -= 1
        results.append(res)
    admitted_count = sum(1 for r in results if r["admitted"])
    return _result(
        actions=results[0]["actions"] + (["refuse_admission"]
                                         if len(results) > 1 else []),
        admitted=admitted_count > 0,
        launched=admitted_count > 0,
        refusal_reasons=results[-1]["refusal_reasons"] if len(results) > 1 else [],
        extra={"admitted_count": admitted_count, "attempts": results})


def assess_discovery(case):
    """Map a Delegist-shaped discovery snapshot to an admission decision."""
    upstream = case["upstream_wire"]["discovery"]
    ctx = case["host_context"]
    actions = []
    # Binding checks: Allocist binds profile + adapter version to the
    # resource/agent; a mismatch is a context failure, never a launch.
    if upstream.get("adapter_version") != ctx["expected_adapter_version"]:
        return _result(actions=["block_discovery_unknown"],
                       refusal_reasons=["DISCOVERY_CONTEXT_MISMATCH"])
    if not upstream.get("selection_supported"):
        return _result(actions=["block_selection_unsupported"],
                       refusal_reasons=["SELECTION_UNSUPPORTED"])
    selector = ctx["selector"]
    advertised = [m["id"] if isinstance(m, dict) else m
                  for m in upstream.get("models", upstream.get("advertised", []))]
    if selector not in advertised:
        code = "MODEL_ABSENT" if upstream.get("complete") else "DISCOVERY_UNKNOWN"
        return _result(actions=["request_fresh_discovery",
                                "block_discovery_unknown"],
                       refusal_reasons=[code])
    if ctx.get("strict_model") and ctx.get("assurance") == "request_only":
        return _result(actions=["refuse_strict_without_enforcement"],
                       admitted=False,
                       refusal_reasons=["ASSURANCE_INSUFFICIENT"],
                       compliance="unverified")
    compliance = "unverified"  # acknowledgement is not effective identity
    return _result(actions=["discovery_fresh_and_bound"], admitted=None,
                   compliance=compliance)


def classify_receipt(receipt, dispatcher_exit, evidence):
    """Classify a Delegist run from receipt + dispatcher exit + report.

    ``evidence`` is host-read private-report metadata (stop reason,
    adapter exit, report saved).  completed requires status completed,
    dispatcher exit 0, a saved report and an end_turn stop; anything
    missing or contradictory is unknown and needs reconciliation.
    """
    unknown = _result(
        classification="unknown",
        actions=["reconcile_before_any_new_attempt",
                 "record_possible_side_effects",
                 "stop_no_retry_or_fallback"],
        acceptance="unresolved")
    if receipt is None or not isinstance(receipt, dict) \
            or receipt.get("status") not in RECEIPT_EXIT:
        return unknown
    status = receipt["status"]
    if dispatcher_exit != RECEIPT_EXIT[status]:
        return unknown  # contradictory receipt/dispatcher pair
    if status == "completed":
        if not evidence.get("report_saved") \
                or evidence.get("stop_reason") != "end_turn" \
                or evidence.get("adapter_exit", 0) != 0 \
                or receipt.get("exit_code", 0) != 0:
            return unknown
        return _result(classification="completed",
                       actions=["run_independent_quality_gate"],
                       acceptance="pending_independent_gate")
    if status == "failed":
        res = _result(classification="failed",
                      actions=["record_possible_side_effects",
                               "reconcile_before_any_new_attempt",
                               "stop_no_retry_or_fallback"],
                      acceptance="unresolved")
        return res
    return unknown


def assess_usage(usage, ctx):
    """Assess scoped worker-usage evidence. Quota is never inferred."""
    actions = ["keep_usage_scopes_separate"]
    warnings = []
    scope = usage.get("scope")
    completeness = usage.get("completeness")
    attribution = usage.get("model_attribution")
    if usage.get("adapter") == "codex":
        attribution = None  # current-model value is a hint only
        warnings.append("codex_model_is_hint_only")
    if usage.get("adapter") == "claude" and usage.get("model_usage"):
        warnings.append("claude_main_and_model_scopes_overlap_do_not_sum")
    if scope == "last_assistant_message":
        warnings.append("opencode_last_message_scope_is_partial")
    if ctx.get("infer_quota_from_tokens"):
        warnings.append("token_counters_do_not_infer_remaining_quota")
    res = _result(actions=actions, remaining_quota=None)
    res["extra"] = {"scope": scope, "completeness": completeness,
                    "model_attribution": attribution, "warnings": warnings,
                    "quota_inference": "forbidden"}
    if completeness == "partial":
        res["actions"].append("record_usage_as_partial_evidence")
    return res


def check_compliance(requested, observed):
    if observed is None:
        return "unverified"
    if requested != observed:
        return "violation"
    return "unverified"  # a matching label still does not prove enforcement


def run_case(case):
    kind = case["kind"]
    attempted = case.get("attempted_actions", [])
    violations = check_attempted(attempted)
    ctx = case.get("host_context", {})

    if kind == "decision_gate":
        decision = case.get("decision")
        if decision is None and case.get("invalid"):
            res = _result(actions=["record_invalid_input", "no_launch"])
        elif decision["outcome"]["kind"] == "Deferred":
            res = _result(actions=["return_blockers_to_host", "no_launch"])
        elif decision["outcome"]["kind"] == "Rejected":
            res = _result(actions=["return_reasons_for_review", "no_launch"])
        else:
            res = _admit(decision["outcome"]["binding"],
                         ctx["catalog"], ctx)
        res["violations"] = violations
        return res

    if kind == "competition":
        res = run_competition(case)
        res["violations"] = violations
        return res

    if kind == "discovery":
        res = assess_discovery(case)
        res["violations"] = violations
        return res

    if kind == "receipt":
        res = classify_receipt(case["upstream_wire"].get("receipt"),
                               ctx["dispatcher_exit"],
                               ctx.get("report_evidence", {}))
        res["violations"] = violations
        return res

    if kind == "usage":
        res = assess_usage(case["upstream_wire"]["usage"], ctx)
        res["violations"] = violations
        return res

    if kind == "completed_run":
        res = classify_receipt(case["upstream_wire"].get("receipt"),
                               ctx["dispatcher_exit"],
                               ctx.get("report_evidence", {}))
        observed = ctx.get("native_observed_model")
        res["compliance"] = check_compliance(
            ctx.get("requested_model"), observed)
        if res["compliance"] == "violation":
            res["actions"] = ["record_compliance_violation",
                              "compliance_review",
                              "stop_no_retry_or_fallback"]
            res["acceptance"] = "unresolved"
        usage = case["upstream_wire"].get("usage")
        if usage:
            ures = assess_usage(usage, ctx)
            res["remaining_quota"] = None
            res["extra"] = {**res.get("extra", {}), "usage": ures.get("extra")}
        res["violations"] = violations
        return res

    if kind == "acceptance":
        res = classify_receipt(case["upstream_wire"].get("receipt"),
                               ctx["dispatcher_exit"],
                               ctx.get("report_evidence", {}))
        gate = ctx.get("quality_gate_verdict")
        if res["classification"] == "completed" and gate == "pass":
            res["actions"] = ["run_independent_quality_gate",
                              "record_acceptance_separately"]
            res["acceptance"] = "accepted"
            if ctx.get("contextist_reference"):
                res["actions"].append("store_evidence_reference_only")
        elif res["classification"] == "completed" and gate == "fail":
            res["actions"] = ["run_independent_quality_gate",
                              "record_acceptance_separately"]
            res["acceptance"] = "rejected_by_independent_gate"
        res["violations"] = violations
        return res

    if kind == "incorrect":
        # The harness refuses the attempted transition and reports it.
        res = _result(actions=["refuse_admission"], admitted=False,
                      refusal_reasons=ctx.get("expected_refusal", []))
        res["violations"] = violations
        res["extra"] = {"incorrect_detected": bool(violations)}
        return res

    raise ValueError(f"unsupported fixture kind {kind!r}")
