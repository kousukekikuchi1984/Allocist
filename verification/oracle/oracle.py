"""Independent small-catalog reference evaluator for Allocist 0.1.

This module is deliberately independent of any production router: it is
written directly from contracts/v0.1/README.md, docs/policy.md and
docs/domain.md.  It supports catalogs of at most three resources and a
finite set of dimensions (see README.md).  Anything outside that coverage
raises UnsupportedCoverage instead of guessing.

Invalid input (dangling references, version errors, quota arithmetic
overflow, capability claims above their sources) is raised as InvalidInput,
which is a different outcome from a Rejected decision.
"""

from __future__ import annotations

import copy

MAX_AMOUNT = 9_007_199_254_740_991
MAX_RESOURCES = 3


class UnsupportedCoverage(Exception):
    """The snapshot uses a dimension this oracle does not support."""


class InvalidInput(Exception):
    def __init__(self, errors):
        super().__init__(str(errors))
        self.errors = sorted({(p, c) for p, c in errors})


def _fact_kind(fact):
    if fact is None:
        return ("unknown", None)
    kind = fact.get("kind")
    if kind not in ("observed", "estimated", "stale", "unknown"):
        raise UnsupportedCoverage(f"unsupported fact kind {kind!r}")
    return (kind, fact)


def _normalize(fact, evaluated_at):
    """Return (kind, value_or_None, fact) with expired facts marked stale."""
    kind, f = _fact_kind(fact)
    if kind in ("observed", "estimated"):
        if f["expires_at"] <= evaluated_at:  # expiry equality is stale
            return ("stale", None, f)
        return (kind, f.get("value"), f)
    return (kind, None, f)


def _fresh_observed(fact, evaluated_at):
    kind, value, _f = _normalize(fact, evaluated_at)
    if kind == "observed":
        return value
    return None


def _cap_get(caps, key):
    if key == "context_tokens":
        return (caps or {}).get(key, 0)
    return bool((caps or {}).get(key, False))


def _cap_satisfied(resource_caps, required_caps):
    missing = []
    for key in ("workspace_write", "tool_use", "exact_selection"):
        if _cap_get(required_caps, key) and not _cap_get(resource_caps, key):
            missing.append(key)
    if _cap_get(required_caps, "context_tokens") > _cap_get(resource_caps, "context_tokens"):
        missing.append("context_tokens")
    return missing


def _compose(snapshot, account_id):
    """Conjoin applicable layers. Returns (composed dict, layers list).

    layers: list of (policy_id, policy) in org/project/task/contract order.
    """
    policies = snapshot["policies"]
    layers = []
    org = [pid for pid, p in policies.items() if p["scope"] == "organization"]
    if len(org) != 1:
        raise InvalidInput([("/policies", "MANIFEST")])
    layers.append((org[0], policies[org[0]]))
    for scope, target in (("project", snapshot["task"]["project"]),
                          ("task", snapshot["task"]["id"])):
        found = [pid for pid, p in policies.items()
                 if p["scope"] == scope]
        if len(found) > 1:
            raise InvalidInput([("/policies", "MANIFEST")])
        if found:
            if policies[found[0]]["target"] != target:
                raise InvalidInput([(f"/policies/{found[0]}/target", "MANIFEST")])
            layers.append((found[0], policies[found[0]]))
    for pid, p in policies.items():
        if p["scope"] == "contract" and p["target"] == account_id:
            layers.append((pid, p))
    out = {
        "allow": None, "deny": set(), "data_classes": None, "regions": None,
        "terms": None, "strict_model": False, "forbid_metered": False,
        "spend_cap": None, "require_budget": False, "quota_reserve": None,
        "earliest_start": None, "latest_start": None,
        "required": {}, "preferences": [], "layer_hard": [],
    }
    for pid, pol in layers:
        hard = pol.get("hard", {})
        out["layer_hard"].append((pid, hard))
        for key in ("allow", "data_classes", "regions", "terms"):
            if key in hard:
                s = set(hard[key])
                out[key] = s if out[key] is None else (out[key] & s)
        out["deny"] |= set(hard.get("deny", []))
        if "quota_reserve" in hard:
            # Smallest policy ID among layers attaining the maximum.
            if out["quota_reserve"] is None or hard["quota_reserve"] > out["quota_reserve"] \
                    or (hard["quota_reserve"] == out["quota_reserve"]
                        and pid < out.get("_quota_from", pid)):
                out["quota_reserve"] = hard["quota_reserve"]
                out["_quota_from"] = pid
        if "spend_cap" in hard:
            # Smallest policy ID among layers attaining the minimum.
            if out["spend_cap"] is None or hard["spend_cap"] < out["spend_cap"] \
                    or (hard["spend_cap"] == out["spend_cap"]
                        and pid < out.get("_cap_from", pid)):
                out["spend_cap"] = hard["spend_cap"]
                out["_cap_from"] = pid
        if hard.get("strict_model"):
            if not out["strict_model"] or pid < out.get("_strict_from", pid):
                out["_strict_from"] = pid
            out["strict_model"] = True
        if hard.get("forbid_metered"):
            if not out["forbid_metered"] or pid < out.get("_forbid_from", pid):
                out["_forbid_from"] = pid
            out["forbid_metered"] = True
        if hard.get("require_budget"):
            if not out["require_budget"] or pid < out.get("_require_budget_from", pid):
                out["_require_budget_from"] = pid
            out["require_budget"] = True
        for key in ("earliest_start", "latest_start"):
            if key in hard:
                cur = out[key]
                nxt = hard[key]
                from_key = "_earliest_from" if key == "earliest_start" else "_latest_from"
                attains = cur is None or (key == "earliest_start" and nxt > cur) \
                    or (key == "latest_start" and nxt < cur) \
                    or (nxt == cur and pid < out.get(from_key, pid))
                if attains:
                    out[from_key] = pid
                out[key] = (max(cur, nxt) if key == "earliest_start"
                            else min(cur, nxt)) if cur is not None else nxt
        req = hard.get("requires", {})
        for k in ("workspace_write", "tool_use", "exact_selection"):
            if req.get(k):
                out["required"][k] = True
        if req.get("context_tokens"):
            out["required"]["context_tokens"] = max(
                out["required"].get("context_tokens", 0), req["context_tokens"])
        for pref in pol.get("preferences", []):
            if pref not in out["preferences"]:
                out["preferences"].append(pref)
    # Task requirements union into required capabilities.
    task_req = snapshot["task"].get("requires", {})
    for k in ("workspace_write", "tool_use", "exact_selection"):
        if task_req.get(k):
            out["required"][k] = True
    if task_req.get("context_tokens"):
        out["required"]["context_tokens"] = max(
            out["required"].get("context_tokens", 0),
            task_req["context_tokens"])
    return out


def _smallest(pairs):
    ids = sorted(pid for pid, _ in pairs)
    return ids[0] if ids else None


def evaluate(snapshot):
    """Evaluate a validated-shaped snapshot dict -> decision dict.

    Raises InvalidInput / UnsupportedCoverage outside supported coverage.
    """
    if snapshot.get("schema_version") != "0.1" or snapshot.get("algorithm_version") != "1":
        raise InvalidInput([("/schema_version", "VERSION")])
    resources = snapshot.get("resources", {})
    if len(resources) > MAX_RESOURCES:
        raise UnsupportedCoverage(
            f"catalog has {len(resources)} resources; oracle supports <= {MAX_RESOURCES}")
    evaluated_at = snapshot["evaluated_at"]
    task = snapshot["task"]
    state = snapshot.get("state", {})
    res_state = state.get("resources", {})
    budgets = state.get("budgets", {})
    quotas = state.get("quotas", {})

    errors = []
    if task.get("model") is not None and task["model"] not in snapshot.get("models", {}):
        errors.append(("/task/model", "REFERENCE"))
    for rid, r in resources.items():
        if r["agent"] not in snapshot["agents"]:
            errors.append((f"/resources/{rid}/agent", "REFERENCE"))
        if r["model"] not in snapshot["models"]:
            errors.append((f"/resources/{rid}/model", "REFERENCE"))
        if r["provider"] not in snapshot["providers"]:
            errors.append((f"/resources/{rid}/provider", "REFERENCE"))
        if r["account"] not in snapshot["accounts"]:
            errors.append((f"/resources/{rid}/account", "REFERENCE"))
        if r.get("pool") is not None and r["pool"] not in snapshot.get("pools", []):
            errors.append((f"/resources/{rid}/pool", "REFERENCE"))
    for pid, pol in snapshot["policies"].items():
        for key in ("allow", "deny"):
            for i, rid in enumerate(pol.get("hard", {}).get(key, [])):
                if rid not in resources:
                    errors.append((f"/policies/{pid}/hard/{key}/{i}", "REFERENCE"))
    if errors:
        raise InvalidInput(errors)

    evaluations = []
    eligible = []  # (rank_key_tuple, rid, resource, rank_components)
    blocked_hints = {}

    for rid in sorted(resources):
        r = resources[rid]
        account = snapshot["accounts"][r["account"]]
        agent = snapshot["agents"][r["agent"]]
        model = snapshot["models"][r["model"]]
        # Capability claims above sources are invalid input, not routing.
        inv = []
        rcaps = r.get("capabilities", {})
        acaps = agent.get("capabilities", {})
        mcaps = model.get("capabilities", {})
        if not _cap_get(rcaps, "exact_selection"):
            inv.append((f"/resources/{rid}/capabilities/exact_selection", "CAPABILITY"))
        for key in ("workspace_write", "tool_use", "exact_selection"):
            if _cap_get(rcaps, key) and not _cap_get(acaps, key):
                inv.append((f"/resources/{rid}/capabilities/{key}", "CAPABILITY"))
        if _cap_get(rcaps, "tool_use") and not _cap_get(mcaps, "tool_use"):
            inv.append((f"/resources/{rid}/capabilities/tool_use", "CAPABILITY"))
        if _cap_get(rcaps, "context_tokens") > _cap_get(mcaps, "context_tokens"):
            inv.append((f"/resources/{rid}/capabilities/context_tokens", "CAPABILITY"))
        if account["provider"] != r["provider"]:
            inv.append((f"/resources/{rid}/provider", "CONTEXT"))
        if inv:
            raise InvalidInput(inv)

        composed = _compose(snapshot, r["account"])
        exclusions = {}   # code -> reason dict
        blockers = {}     # code -> reason dict
        blocker_times = {}

        def exclude(code, policy=None, metric=None):
            # One reason per code: prefer a policy-attributed reason,
            # then the smallest policy ID, then smallest metric
            # (frozen contracts README: smallest ID on equal binding).
            reason = {"code": code}
            if policy:
                reason["policy"] = policy
            if metric:
                reason["metric"] = metric
            existing = exclusions.get(code)
            if existing is None:
                exclusions[code] = reason
            else:
                rank = lambda x: (x.get("policy") is None, x.get("policy", ""),
                                  x.get("metric", ""))
                if rank(reason) < rank(existing):
                    exclusions[code] = reason

        def block(code, metric=None, time=None):
            if code not in blockers:
                reason = {"code": code}
                if metric:
                    reason["metric"] = metric
                blockers[code] = reason
                if time is not None:
                    blocker_times[code] = time

        # --- security / contract -------------------------------------
        if composed["allow"] is not None and rid not in composed["allow"]:
            bad = [(pid, h) for pid, h in composed["layer_hard"]
                   if "allow" in h and rid not in h["allow"]]
            exclude("CONTRACT_DENIED", _smallest(bad))
        if rid in composed["deny"]:
            bad = [(pid, h) for pid, h in composed["layer_hard"]
                   if rid in h.get("deny", [])]
            exclude("CONTRACT_DENIED", _smallest(bad))
        if (composed["data_classes"] is not None
                and task["data_class"] not in composed["data_classes"]):
            bad = [(pid, h) for pid, h in composed["layer_hard"]
                   if "data_classes" in h and task["data_class"] not in h["data_classes"]]
            exclude("CONTRACT_DENIED", _smallest(bad))
        if task["data_class"] not in r.get("data_classes", []):
            exclude("CONTRACT_DENIED")
        for key, value in (("regions", r["region"]), ("terms", r["terms"])):
            if composed[key] is not None and value not in composed[key]:
                bad = [(pid, h) for pid, h in composed["layer_hard"]
                       if key in h and value not in h[key]]
                exclude("CONTRACT_DENIED", _smallest(bad))
        if task["project"] not in account.get("projects", []):
            exclude("CONTRACT_DENIED")

        # --- capability / identity -----------------------------------
        missing = _cap_satisfied(rcaps, composed["required"])
        if missing:
            pol = _smallest([(pid, h) for pid, h in composed["layer_hard"]
                             if _cap_satisfied(rcaps, h.get("requires", {}))])
            exclude("CAPABILITY_MISSING", pol)
        if task.get("model") is not None and r["model"] != task["model"]:
            exclude("MODEL_MISMATCH")
        if composed["strict_model"] and r.get("assurance") == "request_only":
            bad = [(pid, h) for pid, h in composed["layer_hard"] if h.get("strict_model")]
            exclude("ASSURANCE_INSUFFICIENT", _smallest(bad))

        # --- window ----------------------------------------------------
        earliest_vals = [task.get("earliest_start"), r.get("earliest_start"),
                         composed["earliest_start"]]
        latest_vals = [task.get("latest_start"), r.get("latest_start"),
                       composed["latest_start"]]
        earliest = max([v for v in earliest_vals if v is not None], default=None)
        latest = min([v for v in latest_vals if v is not None], default=None)
        def window_policy(bound, composed_bound, from_key):
            if bound is not None and composed_bound is not None and bound == composed_bound:
                return composed.get(from_key)
            return None

        if earliest is not None and latest is not None and earliest >= latest:
            pol = window_policy(earliest, composed["earliest_start"], "_earliest_from") \
                or window_policy(latest, composed["latest_start"], "_latest_from")
            exclude("WINDOW_EMPTY", pol)
        elif latest is not None and evaluated_at >= latest:
            exclude("DEADLINE_REACHED",
                    window_policy(latest, composed["latest_start"], "_latest_from"))
        elif earliest is not None and evaluated_at < earliest:
            block("TOO_EARLY", time=earliest)

        # --- evidence metrics examined ---------------------------------
        evidence = {"availability", "discovery"}
        monetary = composed["spend_cap"] is not None or composed["require_budget"]
        if monetary:
            evidence.add("ceiling")
            if composed["require_budget"]:
                evidence.add("budget")
        if composed["quota_reserve"] is not None:
            evidence.add("quota")
        prefs = composed["preferences"]
        if "lower_cost" in prefs:
            evidence.add("cost")
        if "greater_headroom" in prefs:
            evidence.add("quota")

        rstate = res_state.get(rid, {})

        # --- availability ----------------------------------------------
        akind, aval, _ = _normalize(rstate.get("availability"), evaluated_at)
        if akind == "observed":
            if aval == "disabled":
                exclude("DISABLED", metric="availability")
            elif isinstance(aval, dict) and aval.get("busy"):
                nc = aval.get("next_check")
                block("BUSY", metric="availability",
                      time=nc if (nc is not None and nc > evaluated_at) else None)
            elif aval == "ready":
                pass
            else:
                raise UnsupportedCoverage(f"availability value {aval!r}")
        else:
            block("AVAILABILITY_UNKNOWN", metric="availability")

        # --- discovery ---------------------------------------------------
        dkind, dval, _ = _normalize(rstate.get("discovery"), evaluated_at)
        if dkind != "observed":
            block("DISCOVERY_UNKNOWN", metric="discovery")
        else:
            if dval["profile"] != r["profile"] or \
                    dval["adapter_version"] != agent["adapter_version"]:
                raise InvalidInput(
                    [(f"/state/resources/{rid}/discovery/value", "CONTEXT")])
            if not dval["selection_supported"]:
                exclude("SELECTION_UNSUPPORTED", metric="discovery")
            elif r["selector"] in dval.get("advertised", []):
                pass
            elif dval["complete"]:
                block("MODEL_ABSENT", metric="discovery")
            else:
                block("DISCOVERY_UNKNOWN", metric="discovery")

        # --- metering / monetary ---------------------------------------
        if composed["forbid_metered"] and account["plan"] == "metered":
            bad = [(pid, h) for pid, h in composed["layer_hard"] if h.get("forbid_metered")]
            exclude("METERED_DENIED", _smallest(bad))
        if monetary:
            ceiling_fact = rstate.get("ceiling")
            ckind, cval, _ = _normalize(ceiling_fact, evaluated_at)
            budget_fact = budgets.get(r["account"])
            bkind, bval, _ = _normalize(budget_fact, evaluated_at)
            if not r.get("charge_control"):
                pol = composed.get("_cap_from") or composed.get("_require_budget_from")
                exclude("CHARGE_UNSUPPORTED", pol, metric="ceiling")
            elif ckind != "observed":
                block("CEILING_UNKNOWN", metric="ceiling")
            elif composed["spend_cap"] is not None and cval > composed["spend_cap"]:
                exclude("CAP_EXCEEDED",
                        composed.get("_cap_from"), metric="ceiling")
            elif composed["require_budget"]:
                if bkind != "observed":
                    block("BUDGET_UNKNOWN", metric="budget")
                elif cval > bval:
                    block("BUDGET_LOW", metric="budget")

        # --- quota -------------------------------------------------------
        if composed["quota_reserve"] is not None:
            demand = task.get("demand")
            if demand is None:
                raise InvalidInput([("/task/demand", "UNIT")])
            total = demand + composed["quota_reserve"]
            if total > MAX_AMOUNT:
                raise InvalidInput(
                    [(f"/policies/{composed.get('_quota_from')}/hard/quota_reserve",
                      "OVERFLOW")])
            if not r.get("pool"):
                exclude("QUOTA_UNSUPPORTED", composed.get("_quota_from"),
                        metric="quota")
            else:
                qkind, qval, _ = _normalize(quotas.get(r["pool"]), evaluated_at)
                if qkind != "observed":
                    block("QUOTA_UNKNOWN", metric="quota")
                elif qval < total:
                    block("QUOTA_LOW", metric="quota")

        # --- disposition -------------------------------------------------
        ev = {"resource": rid, "evidence": sorted(evidence)}
        if exclusions:
            ev["disposition"] = "excluded"
            ev["reasons"] = sorted(exclusions.values(),
                                   key=lambda x: (x["code"], x.get("policy", ""),
                                                  x.get("metric", "")))
        elif blockers:
            ev["disposition"] = "blocked"
            ev["reasons"] = sorted(blockers.values(),
                                   key=lambda x: (x["code"], x.get("policy", ""),
                                                  x.get("metric", "")))
            if len(blocker_times) == len(blockers) and blocker_times:
                hint = max(blocker_times.values())
                if latest is None or hint < latest:
                    blocked_hints[rid] = hint
        else:
            ev["disposition"] = "eligible"
            ev["reasons"] = []
            rank = []
            key_parts = []
            for pref in prefs:
                if pref == "subscription":
                    value = 0 if account["plan"] == "subscription" else 1
                    rank.append({"key": pref, "quality": "static", "value": value})
                    key_parts.append((0, value, 0))
                elif pref == "lower_cost":
                    ckind2, cval2, _ = _normalize(rstate.get("cost"), evaluated_at)
                    if ckind2 == "observed":
                        rank.append({"key": pref, "quality": "observed", "value": cval2})
                        key_parts.append((0, cval2, 0))
                    elif ckind2 == "estimated":
                        rank.append({"key": pref, "quality": "estimated", "value": cval2})
                        key_parts.append((1, cval2, 0))
                    else:
                        rank.append({"key": pref, "quality": "unknown"})
                        key_parts.append((2, 0, 0))
                elif pref == "greater_headroom":
                    demand = task.get("demand")
                    qkind2, qval2, _ = _normalize(
                        quotas.get(r["pool"]) if r.get("pool") else None,
                        evaluated_at)
                    if demand is not None and qkind2 in ("observed", "estimated") \
                            and qval2 is not None:
                        headroom = qval2 - demand
                        q = 0 if qkind2 == "observed" else 1
                        rank.append({"key": pref, "quality": qkind2,
                                     "value": headroom})
                        key_parts.append((q, -headroom, 0))
                    else:
                        rank.append({"key": pref, "quality": "unknown"})
                        key_parts.append((2, 0, 0))
                else:
                    raise UnsupportedCoverage(f"preference {pref!r}")
            ev["rank"] = rank
            eligible.append((tuple(key_parts), rid, r))
        evaluations.append(ev)

    evaluations.sort(key=lambda e: e["resource"])
    decision = {
        "schema_version": snapshot["schema_version"],
        "algorithm_version": snapshot["algorithm_version"],
        "snapshot_id": snapshot["snapshot_id"],
        "evaluated_at": evaluated_at,
        "catalog_revision": snapshot["catalog_revision"],
        "task_id": task["id"],
        "policy_revisions": {pid: p["revision"]
                             for pid, p in sorted(snapshot["policies"].items())},
        "evaluations": evaluations,
    }
    if eligible:
        eligible.sort(key=lambda t: (t[0], t[1]))
        _key, rid, r = eligible[0]
        decision["outcome"] = {
            "kind": "Selected",
            "binding": {"resource": rid, "agent": r["agent"], "model": r["model"],
                        "selector": r["selector"], "provider": r["provider"],
                        "account": r["account"], "profile": r["profile"]},
        }
    elif any(e["disposition"] == "blocked" for e in evaluations):
        blocked = sorted(e["resource"] for e in evaluations
                         if e["disposition"] == "blocked")
        outcome = {"kind": "Deferred", "blocked": blocked}
        if blocked_hints:
            outcome["recheck_at"] = min(blocked_hints.values())
        decision["outcome"] = outcome
    else:
        if not resources:
            reasons = ["NO_RESOURCES"]
        else:
            reasons = sorted({reason["code"] for e in evaluations
                              for reason in e["reasons"]})
        decision["outcome"] = {"kind": "Rejected", "reasons": reasons}
    return decision


def evaluate_copy(snapshot):
    return evaluate(copy.deepcopy(snapshot))
