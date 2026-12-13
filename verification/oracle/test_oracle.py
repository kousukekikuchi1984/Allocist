"""Tests for the independent oracle.

Golden expectations below are written by hand from the frozen
specification (contracts/v0.1/README.md, docs/policy.md); they are not
produced by running the oracle.  Exhaustive and seeded cases then check
invariants over the whole supported dimension space.
"""

import copy
import itertools
import json
import random
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[1]
sys.path.insert(0, str(HERE))

from compare import canonical, compare_docs  # noqa: E402
from oracle import InvalidInput, UnsupportedCoverage, evaluate  # noqa: E402
from schema_check import check, load_schema  # noqa: E402

EXAMPLES = ROOT / "contracts" / "v0.1" / "examples"
INPUT_SCHEMA = load_schema(ROOT / "contracts" / "v0.1" / "input.schema.json")
DECISION_SCHEMA = load_schema(ROOT / "contracts" / "v0.1" / "decision.schema.json")
INVALID_SCHEMA = load_schema(ROOT / "contracts" / "v0.1" / "invalid.schema.json")
MAX = 9_007_199_254_740_991


def load_example(name):
    with open(EXAMPLES / name, encoding="utf-8") as fh:
        return json.load(fh)


def base():
    return load_example("selected.input.json")


def obs(value, as_of=90, expires=110):
    return {"kind": "observed", "source": "host", "as_of": as_of,
            "expires_at": expires, "value": value}


def est(value, as_of=90, expires=110):
    return {"kind": "estimated", "source": "host", "as_of": as_of,
            "expires_at": expires, "value": value}


def unknown():
    return {"kind": "unknown", "reason": "absent"}


def stale_fact():
    return {"kind": "stale", "previous_kind": "observed", "source": "host",
            "as_of": 90, "expires_at": 100}


def ready_state(rid="A", selector="demo/m"):
    return {
        "availability": obs("ready"),
        "discovery": obs({
            "profile": "isolated", "adapter_version": "2.13.0",
            "selection_supported": True, "complete": True,
            "advertised": [selector],
        }),
    }


def add_resource(snap, rid, selector=None, account="acct", pool=None,
                 state=True, plan=None):
    selector = selector or f"demo/{rid.lower()}"
    template = snap["resources"].get("A") or base()["resources"]["A"]
    res = copy.deepcopy(template)
    res["selector"] = selector
    res["account"] = account
    if pool is None:
        res.pop("pool", None)
    else:
        res["pool"] = pool
    snap["resources"][rid] = res
    if state:
        snap["state"]["resources"][rid] = ready_state(rid, selector)
    if plan == "metered":
        acct = copy.deepcopy(snap["accounts"]["acct"])
        acct["plan"] = "metered"
        acct["contract"] = f"terms-{account}"
        snap["accounts"][account] = acct
        snap["policies"][f"terms-{account}"] = {
            "revision": "t1", "scope": "contract", "target": account,
            "hard": {"terms": ["standard"]},
        }
        if f"terms-{account}" not in snap["manifest"]:
            snap["manifest"].append(f"terms-{account}")
    return snap


def decision(snap, evaluations, outcome):
    return {
        "schema_version": "0.1", "algorithm_version": "1",
        "snapshot_id": snap["snapshot_id"], "evaluated_at": snap["evaluated_at"],
        "catalog_revision": snap["catalog_revision"],
        "task_id": snap["task"]["id"],
        "policy_revisions": {k: v["revision"] for k, v in
                             sorted(snap["policies"].items())},
        "evaluations": evaluations, "outcome": outcome,
    }


def ev(rid, disposition, reasons, evidence=("availability", "discovery"),
       rank=None):
    out = {"resource": rid, "evidence": sorted(evidence),
           "disposition": disposition, "reasons": reasons}
    if rank is not None:
        out["rank"] = rank
    return out


def selected_outcome(rid, selector="demo/m"):
    return {"kind": "Selected", "binding": {
        "resource": rid, "agent": "agent1", "model": "m", "selector": selector,
        "provider": "vendor", "account": "acct", "profile": "isolated"}}


class PublishedExamplesTest(unittest.TestCase):
    def test_valid_examples_match_published_decisions(self):
        for name in ("selected", "deferred", "rejected"):
            with self.subTest(name=name):
                snap = load_example(f"{name}.input.json")
                self.assertEqual(check(snap, INPUT_SCHEMA), [])
                got = evaluate(snap)
                expected = load_example(f"{name}.decision.json")
                self.assertEqual(check(got, DECISION_SCHEMA), [])
                self.assertEqual(canonical(got), canonical(expected))

    def test_wrong_type_fails_schema_and_is_not_a_decision(self):
        snap = load_example("wrong-type.input.json")
        self.assertNotEqual(check(snap, INPUT_SCHEMA), [])
        expected = load_example("wrong-type.invalid.json")
        self.assertEqual(check(expected, INVALID_SCHEMA), [])
        self.assertEqual(expected["errors"],
                         [{"path": "/evaluated_at", "code": "SHAPE"}])

    def test_missing_account_is_invalid_not_rejected(self):
        snap = load_example("missing-account.input.json")
        self.assertEqual(check(snap, INPUT_SCHEMA), [])  # shape is fine
        with self.assertRaises(InvalidInput) as ctx:
            evaluate(snap)
        self.assertEqual(ctx.exception.errors,
                         [("/resources/A/account", "REFERENCE")])
        expected = load_example("missing-account.invalid.json")
        self.assertEqual(check(expected, INVALID_SCHEMA), [])
        self.assertEqual(
            [{"path": p, "code": c} for p, c in ctx.exception.errors],
            expected["errors"])


class GoldenCasesTest(unittest.TestCase):
    """Hand-written expectations for representative routing questions."""

    def check_case(self, snap, expected_evals, outcome):
        self.assertEqual(check(snap, INPUT_SCHEMA), [], snap.get("_name"))
        got = evaluate(copy.deepcopy(snap))
        self.assertEqual(check(got, DECISION_SCHEMA), [])
        self.assertEqual(got, decision(snap, expected_evals, outcome))

    def test_denied_preferred_subscription_falls_back(self):
        snap = add_resource(base(), "B", plan="metered", account="acctB")
        snap["policies"]["baseline"]["hard"]["allow"] = ["A", "B"]
        snap["policies"]["proj"] = {
            "revision": "r1", "scope": "project", "target": "p",
            "hard": {"deny": ["A"]}}
        snap["manifest"].append("proj")
        self.check_case(
            snap,
            [ev("A", "excluded", [{"code": "CONTRACT_DENIED", "policy": "proj"}]),
             ev("B", "eligible", [],
                rank=[{"key": "subscription", "quality": "static", "value": 1}])],
            {"kind": "Selected", "binding": {
                "resource": "B", "agent": "agent1", "model": "m",
                "selector": "demo/b", "provider": "vendor",
                "account": "acctB", "profile": "isolated"}})

    def test_strict_model_without_enforcement(self):
        snap = base()
        snap["policies"]["baseline"]["hard"]["strict_model"] = True
        self.check_case(
            snap,
            [ev("A", "excluded", [{"code": "ASSURANCE_INSUFFICIENT",
                                   "policy": "baseline"}])],
            {"kind": "Rejected", "reasons": ["ASSURANCE_INSUFFICIENT"]})

    def test_empty_catalog(self):
        snap = base()
        snap["resources"] = {}
        snap["accounts"] = {}
        snap["policies"] = {"baseline": snap["policies"]["baseline"]}
        snap["policies"]["baseline"]["hard"]["allow"] = []
        snap["manifest"] = ["baseline"]
        snap["state"] = {"resources": {}, "budgets": {}, "quotas": {}}
        self.check_case(snap, [], {"kind": "Rejected",
                                   "reasons": ["NO_RESOURCES"]})

    def test_tie_breaks_by_resource_id(self):
        snap = add_resource(base(), "B")
        snap["policies"]["baseline"]["hard"]["allow"] = ["A", "B"]
        # Put B first in the catalog mapping; winner must still be A.
        snap["resources"] = {"B": snap["resources"]["B"],
                             "A": snap["resources"]["A"]}
        rank = [{"key": "subscription", "quality": "static", "value": 0}]
        self.check_case(
            snap,
            [ev("A", "eligible", [], rank=rank),
             ev("B", "eligible", [], rank=rank)],
            selected_outcome("A"))

    def test_latest_start_equality_is_deadline(self):
        snap = base()
        snap["task"]["latest_start"] = 100
        self.check_case(
            snap, [ev("A", "excluded", [{"code": "DEADLINE_REACHED"}])],
            {"kind": "Rejected", "reasons": ["DEADLINE_REACHED"]})

    def test_empty_window(self):
        snap = base()
        snap["task"]["earliest_start"] = 120
        snap["task"]["latest_start"] = 120
        self.check_case(
            snap, [ev("A", "excluded", [{"code": "WINDOW_EMPTY"}])],
            {"kind": "Rejected", "reasons": ["WINDOW_EMPTY"]})

    def test_too_early_defers_with_hint(self):
        snap = base()
        snap["task"]["earliest_start"] = 120
        self.check_case(
            snap, [ev("A", "blocked", [{"code": "TOO_EARLY"}])],
            {"kind": "Deferred", "blocked": ["A"], "recheck_at": 120})

    def _quota_snap(self, quota_value, expires=110, evaluated=100):
        snap = base()
        snap["snapshot_id"] = "quota"
        snap["evaluated_at"] = evaluated
        snap["pools"] = ["pool1"]
        snap["resources"]["A"]["pool"] = "pool1"
        snap["policies"]["baseline"]["hard"]["quota_reserve"] = 0
        snap["task"]["demand"] = 5
        if quota_value is not None:
            snap["state"]["quotas"]["pool1"] = obs(quota_value, 90, expires)
        return snap

    def test_quota_expiry_equality_defers_then_selects(self):
        snap = self._quota_snap(5, expires=100)
        evid = ("availability", "discovery", "quota")
        self.check_case(
            snap, [ev("A", "blocked",
                      [{"code": "QUOTA_UNKNOWN", "metric": "quota"}], evid)],
            {"kind": "Deferred", "blocked": ["A"]})
        earlier = self._quota_snap(5, expires=100, evaluated=99)
        self.check_case(
            earlier,
            [ev("A", "eligible", [], evid,
                rank=[{"key": "subscription", "quality": "static",
                       "value": 0}])],
            selected_outcome("A"))

    def test_shared_pool_is_not_double_spent(self):
        snap = self._quota_snap(4)
        add_resource(snap, "B", pool="pool1")
        snap["policies"]["baseline"]["hard"]["allow"] = ["A", "B"]
        evid = ("availability", "discovery", "quota")
        low = [{"code": "QUOTA_LOW", "metric": "quota"}]
        self.check_case(
            snap,
            [ev("A", "blocked", low, evid), ev("B", "blocked", low, evid)],
            {"kind": "Deferred", "blocked": ["A", "B"]})

    def test_optional_unknown_quota_still_selects(self):
        snap = base()
        snap["pools"] = ["pool1"]
        snap["resources"]["A"]["pool"] = "pool1"
        rank = [{"key": "subscription", "quality": "static", "value": 0}]
        self.check_case(snap, [ev("A", "eligible", [], rank=rank)],
                        selected_outcome("A"))

    def test_stale_discovery_blocks(self):
        snap = base()
        snap["state"]["resources"]["A"]["discovery"] = obs(
            snap["state"]["resources"]["A"]["discovery"]["value"], 90, 100)
        self.check_case(
            snap,
            [ev("A", "blocked",
                [{"code": "DISCOVERY_UNKNOWN", "metric": "discovery"}])],
            {"kind": "Deferred", "blocked": ["A"]})

    def test_complete_discovery_absence_blocks_as_model_absent(self):
        snap = base()
        disc = snap["state"]["resources"]["A"]["discovery"]["value"]
        disc["advertised"] = []
        self.check_case(
            snap,
            [ev("A", "blocked",
                [{"code": "MODEL_ABSENT", "metric": "discovery"}])],
            {"kind": "Deferred", "blocked": ["A"]})

    def test_lower_cost_ranks_evidence_quality_first(self):
        snap = add_resource(base(), "B")
        snap["policies"]["baseline"]["hard"]["allow"] = ["A", "B"]
        snap["policies"]["baseline"]["preferences"] = ["lower_cost"]
        snap["state"]["resources"]["A"]["cost"] = est(5)
        snap["state"]["resources"]["B"]["cost"] = obs(9)
        evid = ("availability", "cost", "discovery")
        self.check_case(
            snap,
            [ev("A", "eligible", [], evid,
                rank=[{"key": "lower_cost", "quality": "estimated",
                       "value": 5}]),
             ev("B", "eligible", [], evid,
                rank=[{"key": "lower_cost", "quality": "observed",
                       "value": 9}])],
            {"kind": "Selected", "binding": {
                "resource": "B", "agent": "agent1", "model": "m",
                "selector": "demo/b", "provider": "vendor",
                "account": "acct", "profile": "isolated"}})

    def test_greater_headroom(self):
        snap = self._quota_snap(10)
        add_resource(snap, "B", pool="pool2")
        snap["pools"] = ["pool1", "pool2"]
        snap["state"]["quotas"]["pool2"] = obs(20)
        snap["policies"]["baseline"]["hard"]["allow"] = ["A", "B"]
        snap["policies"]["baseline"]["preferences"] = ["greater_headroom"]
        evid = ("availability", "discovery", "quota")
        self.check_case(
            snap,
            [ev("A", "eligible", [], evid,
                rank=[{"key": "greater_headroom", "quality": "observed",
                       "value": 5}]),
             ev("B", "eligible", [], evid,
                rank=[{"key": "greater_headroom", "quality": "observed",
                       "value": 15}])],
            {"kind": "Selected", "binding": {
                "resource": "B", "agent": "agent1", "model": "m",
                "selector": "demo/b", "provider": "vendor",
                "account": "acct", "profile": "isolated"}})

    def test_forbidden_metered_route_excluded(self):
        # A is metered, B is the (already allowed) subscription route.
        snap = add_resource(base(), "B", plan="metered", account="acctB")
        snap["resources"]["A"]["account"] = "acctB"
        snap["resources"]["B"]["account"] = "acct"
        snap["policies"]["baseline"]["hard"]["allow"] = ["A", "B"]
        snap["policies"]["baseline"]["hard"]["forbid_metered"] = True
        denied = [{"code": "METERED_DENIED", "policy": "baseline"}]
        rank = [{"key": "subscription", "quality": "static", "value": 0}]
        self.check_case(
            snap,
            [ev("A", "excluded", denied),
             ev("B", "eligible", [], rank=rank)],
            selected_outcome("B", selector="demo/b"))

    def test_budget_below_ceiling_defers(self):
        snap = base()
        hard = snap["policies"]["baseline"]["hard"]
        hard["spend_cap"] = 50
        hard["require_budget"] = True
        snap["resources"]["A"]["charge_control"] = "billing"
        snap["state"]["resources"]["A"]["ceiling"] = obs(45)
        snap["state"]["budgets"]["acct"] = obs(40)
        evid = ("availability", "budget", "ceiling", "discovery")
        self.check_case(
            snap,
            [ev("A", "blocked",
                [{"code": "BUDGET_LOW", "metric": "budget"}], evid)],
            {"kind": "Deferred", "blocked": ["A"]})

    def test_ceiling_above_cap_rejects(self):
        snap = base()
        snap["policies"]["baseline"]["hard"]["spend_cap"] = 50
        snap["resources"]["A"]["charge_control"] = "billing"
        snap["state"]["resources"]["A"]["ceiling"] = obs(60)
        evid = ("availability", "ceiling", "discovery")
        self.check_case(
            snap,
            [ev("A", "excluded",
                [{"code": "CAP_EXCEEDED", "policy": "baseline",
                  "metric": "ceiling"}], evid)],
            {"kind": "Rejected", "reasons": ["CAP_EXCEEDED"]})

    def test_mixed_excluded_and_blocked_defers_blocked_only(self):
        snap = add_resource(base(), "B")
        snap["policies"]["baseline"]["hard"]["allow"] = ["A", "B"]
        snap["policies"]["proj"] = {
            "revision": "r1", "scope": "project", "target": "p",
            "hard": {"deny": ["A"]}}
        snap["manifest"].append("proj")
        snap["state"]["resources"]["B"]["availability"] = obs(
            {"busy": True, "next_check": 120})
        self.check_case(
            snap,
            [ev("A", "excluded",
                [{"code": "CONTRACT_DENIED", "policy": "proj"}]),
             ev("B", "blocked",
                [{"code": "BUSY", "metric": "availability"}])],
            {"kind": "Deferred", "blocked": ["B"], "recheck_at": 120})

    def test_attribution_ties_choose_smallest_policy_id(self):
        # CONTRACT_DENIED: allow excludes B via baseline, deny via aaa.
        snap = add_resource(base(), "B")
        snap["policies"]["aaa"] = {
            "revision": "r1", "scope": "project", "target": "p",
            "hard": {"deny": ["B"]}}
        snap["manifest"].append("aaa")
        got = evaluate(snap)
        b = [e for e in got["evaluations"] if e["resource"] == "B"][0]
        self.assertEqual(b["disposition"], "excluded")
        self.assertEqual(b["reasons"],
                         [{"code": "CONTRACT_DENIED", "policy": "aaa"}])

        # CAPABILITY_MISSING: baseline and aaa both require tool_use.
        snap = base()
        snap["policies"]["baseline"]["hard"]["requires"] = {"tool_use": True}
        snap["policies"]["aaa"] = {
            "revision": "r1", "scope": "project", "target": "p",
            "hard": {"requires": {"tool_use": True}}}
        snap["manifest"].append("aaa")
        got = evaluate(snap)
        self.assertEqual(got["evaluations"][0]["reasons"],
                         [{"code": "CAPABILITY_MISSING", "policy": "aaa"}])

        # CAP_EXCEEDED: equal caps in baseline and aaa.
        snap = base()
        snap["policies"]["baseline"]["hard"]["spend_cap"] = 50
        snap["policies"]["aaa"] = {
            "revision": "r1", "scope": "project", "target": "p",
            "hard": {"spend_cap": 50}}
        snap["manifest"].append("aaa")
        snap["resources"]["A"]["charge_control"] = "billing"
        snap["state"]["resources"]["A"]["ceiling"] = obs(60)
        got = evaluate(snap)
        self.assertEqual(
            got["evaluations"][0]["reasons"],
            [{"code": "CAP_EXCEEDED", "metric": "ceiling", "policy": "aaa"}])

    def test_quota_arithmetic_overflow_is_invalid(self):
        snap = self._quota_snap(5)
        snap["task"]["demand"] = MAX
        snap["policies"]["baseline"]["hard"]["quota_reserve"] = 1
        with self.assertRaises(InvalidInput) as ctx:
            evaluate(snap)
        self.assertEqual(ctx.exception.errors,
                         [("/policies/baseline/hard/quota_reserve",
                           "OVERFLOW")])


def assert_invariants(test, snap, got):
    test.assertEqual(check(got, DECISION_SCHEMA), [])
    evals = {e["resource"]: e for e in got["evaluations"]}
    test.assertEqual(sorted(evals), sorted(snap["resources"]))
    outcome = got["outcome"]
    for e in got["evaluations"]:
        test.assertEqual(e["evidence"], sorted(set(e["evidence"])))
        codes = [r["code"] for r in e["reasons"]]
        test.assertEqual(codes, sorted(set(codes)))
        if e["disposition"] == "eligible":
            test.assertEqual(e["reasons"], [])
            test.assertIn("rank", e)
        else:
            test.assertNotIn("rank", e)
            test.assertTrue(e["reasons"])
    if outcome["kind"] == "Selected":
        winner = outcome["binding"]["resource"]
        test.assertEqual(evals[winner]["disposition"], "eligible")
        r = snap["resources"][winner]
        for field in ("agent", "model", "selector", "provider",
                      "account", "profile"):
            test.assertEqual(outcome["binding"][field], r[field])
    elif outcome["kind"] == "Deferred":
        blocked = sorted(r for r, e in evals.items()
                         if e["disposition"] == "blocked")
        test.assertEqual(outcome["blocked"], blocked)
        test.assertTrue(blocked)
        test.assertFalse(any(e["disposition"] == "eligible"
                             for e in evals.values()))
        if "recheck_at" in outcome:
            test.assertGreater(outcome["recheck_at"], snap["evaluated_at"])
    else:
        test.assertFalse(any(e["disposition"] != "excluded"
                             for e in evals.values()))
        if snap["resources"]:
            union = sorted({r["code"] for e in evals.values()
                            for r in e["reasons"]})
            test.assertEqual(outcome["reasons"], union)
        else:
            test.assertEqual(outcome["reasons"], ["NO_RESOURCES"])


class ExhaustiveOneResourceTest(unittest.TestCase):
    def test_all_dimension_combinations(self):
        disc_value = lambda adv, complete=True, supported=True: {  # noqa: E731
            "profile": "isolated", "adapter_version": "2.13.0",
            "selection_supported": supported, "complete": complete,
            "advertised": adv}
        availabilities = {
            "ready": obs("ready"),
            "busy": obs({"busy": True, "next_check": 120}),
            "disabled": obs("disabled"),
            "absent": None,
            "expired-ready": obs("ready", 90, 100),
        }
        discoveries = {
            "match": obs(disc_value(["demo/m"])),
            "absent-complete": obs(disc_value([])),
            "absent-truncated": obs(disc_value([], complete=False)),
            "unsupported": obs(disc_value([], complete=False,
                                           supported=False)),
            "estimated-match": est(disc_value(["demo/m"])),
            "absent": None,
            "expired-match": obs(disc_value(["demo/m"]), 90, 100),
        }
        quotas = {"optional": None, "sufficient": obs(5),
                  "low": obs(4), "expiry-equal": obs(5, 90, 100),
                  "absent": "absent"}
        windows = {
            "none": {},
            "too-early": {"earliest_start": 120},
            "deadline-equal": {"latest_start": 100},
            "empty": {"earliest_start": 120, "latest_start": 120},
        }
        plans = {(False, False), (False, True), (True, False), (True, True)}
        seen_outcomes = set()
        count = 0
        for (avail_name, disc_name, quota_name, window_name,
             (metered, forbid), strict, deny) in itertools.product(
                availabilities, discoveries, quotas, windows, plans,
                (False, True), (False, True)):
            snap = base()
            if availabilities[avail_name] is None:
                snap["state"]["resources"]["A"].pop("availability")
            else:
                snap["state"]["resources"]["A"]["availability"] = \
                    copy.deepcopy(availabilities[avail_name])
            if discoveries[disc_name] is None:
                snap["state"]["resources"]["A"].pop("discovery")
            else:
                snap["state"]["resources"]["A"]["discovery"] = \
                    copy.deepcopy(discoveries[disc_name])
            snap["task"].pop("demand", None)
            if quota_name != "optional":
                snap["task"]["demand"] = 5
                snap["pools"] = ["pool1"]
                snap["resources"]["A"]["pool"] = "pool1"
                snap["policies"]["baseline"]["hard"]["quota_reserve"] = 0
                if quotas[quota_name] == "absent":
                    snap["state"]["quotas"] = {}
                else:
                    snap["state"]["quotas"]["pool1"] = \
                        copy.deepcopy(quotas[quota_name])
            snap["task"].pop("earliest_start", None)
            snap["task"].pop("latest_start", None)
            snap["task"].update(windows[window_name])
            if metered:
                snap["accounts"]["acct"]["plan"] = "metered"
            if forbid:
                snap["policies"]["baseline"]["hard"]["forbid_metered"] = True
            if strict:
                snap["policies"]["baseline"]["hard"]["strict_model"] = True
            if deny:
                snap["policies"]["proj"] = {
                    "revision": "r1", "scope": "project", "target": "p",
                    "hard": {"deny": ["A"]}}
                snap["manifest"].append("proj")
            with self.subTest(case=count):
                got = evaluate(snap)
                assert_invariants(self, snap, got)
                seen_outcomes.add(got["outcome"]["kind"])
            count += 1
        self.assertEqual(count, 5 * 7 * 5 * 4 * 4 * 2 * 2)
        self.assertEqual(seen_outcomes, {"Selected", "Deferred", "Rejected"})


class SeededMultiResourceTest(unittest.TestCase):
    SEED = 20261214

    def _random_snap(self, rng, index):
        snap = base()
        snap["snapshot_id"] = f"rand{index}"
        n = rng.randrange(0, 4)
        ids = ["A", "B", "C"][:n]
        snap["resources"] = {}
        snap["state"]["resources"] = {}
        snap["policies"]["baseline"]["hard"]["allow"] = list(ids)
        snap["state"]["quotas"] = {}
        snap["pools"] = []
        if n:
            snap["pools"] = ["pool1"]
            snap["resources"] = {}
            for rid in rng.sample(ids, len(ids)):
                selector = f"demo/{rid.lower()}"
                add_resource(snap, rid, selector=selector, pool="pool1")
                st = snap["state"]["resources"][rid]
                choice = rng.randrange(6)
                if choice == 0:
                    st.pop("availability")
                elif choice == 1:
                    st["availability"] = obs({"busy": True,
                                               "next_check": 120})
                elif choice == 2:
                    st["availability"] = obs("disabled")
                elif choice == 3:
                    st["availability"] = obs("ready", 90, 100)
                dchoice = rng.randrange(5)
                if dchoice == 0:
                    st.pop("discovery")
                elif dchoice == 1:
                    st["discovery"]["value"]["advertised"] = []
                elif dchoice == 2:
                    st["discovery"] = est(st["discovery"]["value"])
                if rng.randrange(4) == 0:
                    snap["resources"][rid].pop("pool")
            snap["task"]["demand"] = 5
            snap["policies"]["baseline"]["hard"]["quota_reserve"] = 0
            qchoice = rng.randrange(4)
            if qchoice == 0:
                snap["state"]["quotas"] = {}
            elif qchoice == 1:
                snap["state"]["quotas"]["pool1"] = obs(4)
            elif qchoice == 2:
                snap["state"]["quotas"]["pool1"] = obs(5, 90, 100)
            else:
                snap["state"]["quotas"]["pool1"] = obs(9)
            if rng.randrange(5) == 0:
                snap["task"]["earliest_start"] = 120
            if rng.randrange(5) == 0:
                snap["task"]["latest_start"] = 100
            if rng.randrange(4) == 0:
                snap["policies"]["proj"] = {
                    "revision": "r1", "scope": "project", "target": "p",
                    "hard": {"deny": [rng.choice(ids)]}}
                snap["manifest"].append("proj")
            if rng.randrange(4) == 0:
                snap["policies"]["baseline"]["preferences"] = \
                    rng.choice([["lower_cost"], ["greater_headroom"],
                                ["subscription", "lower_cost"]])
                for rid in ids:
                    snap["state"]["resources"][rid]["cost"] = \
                        obs(rng.randrange(0, 20))
        return snap

    def test_seeded_catalogs_replay_and_invariants(self):
        rng = random.Random(self.SEED)
        for index in range(600):
            snap = self._random_snap(rng, index)
            with self.subTest(seed=self.SEED, index=index):
                got = evaluate(copy.deepcopy(snap))
                again = evaluate(copy.deepcopy(snap))
                self.assertEqual(canonical(got), canonical(again))
                assert_invariants(self, snap, got)

    def test_permutations_of_unordered_maps_preserve_decision(self):
        snap = add_resource(base(), "B")
        snap["policies"]["baseline"]["hard"]["allow"] = ["A", "B"]
        snap["policies"]["baseline"]["preferences"] = ["lower_cost"]
        snap["state"]["resources"]["A"]["cost"] = obs(3)
        snap["state"]["resources"]["B"]["cost"] = obs(9)
        expected = canonical(evaluate(copy.deepcopy(snap)))
        shuffled = copy.deepcopy(snap)
        for key in ("resources", "policies", "agents", "models",
                    "accounts"):
            shuffled[key] = dict(reversed(list(shuffled[key].items())))
        shuffled["state"]["resources"] = dict(
            reversed(list(shuffled["state"]["resources"].items())))
        shuffled["manifest"] = list(reversed(shuffled["manifest"]))
        self.assertEqual(canonical(evaluate(shuffled)), expected)

    def test_tightening_never_expands_eligibility(self):
        snap = add_resource(base(), "B")
        snap["policies"]["baseline"]["hard"]["allow"] = ["A", "B"]
        before = {e["resource"] for e in evaluate(snap)["evaluations"]
                  if e["disposition"] == "eligible"}
        self.assertEqual(before, {"A", "B"})
        for mutate in (
                lambda s: s["policies"].__setitem__("proj", {
                    "revision": "r1", "scope": "project", "target": "p",
                    "hard": {"deny": ["A"]}}),
                lambda s: s["policies"]["baseline"]["hard"]
                .__setitem__("strict_model", True),
        ):
            tightened = copy.deepcopy(snap)
            if "proj" in str(mutate):
                tightened["manifest"].append("proj")
            mutate(tightened)
            after = {e["resource"] for e in evaluate(tightened)["evaluations"]
                     if e["disposition"] == "eligible"}
            self.assertTrue(after <= before)

    def test_preferences_do_not_change_eligibility(self):
        snap = add_resource(base(), "B")
        snap["policies"]["baseline"]["hard"]["allow"] = ["A", "B"]
        snap["policies"]["baseline"]["preferences"] = ["subscription"]
        snap["state"]["resources"]["A"]["cost"] = obs(1)
        snap["state"]["resources"]["B"]["cost"] = obs(2)
        def dispositions(s):
            return {e["resource"]: e["disposition"]
                    for e in evaluate(s)["evaluations"]}
        base_disp = dispositions(copy.deepcopy(snap))
        for prefs in ([], ["lower_cost"], ["greater_headroom"],
                      ["lower_cost", "subscription"]):
            variant = copy.deepcopy(snap)
            variant["policies"]["baseline"]["preferences"] = prefs
            # greater_headroom without demand stays eligibility-neutral.
            self.assertEqual(dispositions(variant), base_disp)


class CoverageAndOracleTest(unittest.TestCase):
    def test_more_than_three_resources_is_unsupported(self):
        snap = base()
        for rid in ("B", "C", "D"):
            add_resource(snap, rid)
        snap["policies"]["baseline"]["hard"]["allow"] = list("ABCD")
        with self.assertRaises(UnsupportedCoverage):
            evaluate(snap)

    def test_wrong_expected_result_is_detected(self):
        snap = base()
        got = evaluate(snap)
        wrong = copy.deepcopy(got)
        wrong["outcome"]["binding"]["resource"] = "Z"
        self.assertIsNotNone(compare_docs(got, wrong))
        with tempfile.TemporaryDirectory() as tmp:
            exp = Path(tmp) / "expected.json"
            act = Path(tmp) / "actual.json"
            exp.write_text(json.dumps(got), encoding="utf-8")
            act.write_text(json.dumps(wrong), encoding="utf-8")
            proc = subprocess.run(
                [sys.executable, str(HERE / "compare.py"),
                 str(exp), str(act)],
                capture_output=True, text=True)
            self.assertEqual(proc.returncode, 1)
            self.assertIn("FAIL", proc.stdout)

    def test_compare_cli_input_mode_matches_published(self):
        proc = subprocess.run(
            [sys.executable, str(HERE / "compare.py"),
             "--input", str(EXAMPLES / "selected.input.json"),
             "--expected", str(EXAMPLES / "selected.decision.json")],
            capture_output=True, text=True)
        self.assertEqual(proc.returncode, 0, proc.stderr)
        self.assertIn("PASS", proc.stdout)


if __name__ == "__main__":
    unittest.main()
