"""Offline tests for the host-handoff harness. Launches nothing."""

import json
import sys
import unittest
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))

from harness import (  # noqa: E402
    FORBIDDEN_ACTIONS,
    assess_usage,
    check_attempted,
    check_compliance,
    classify_receipt,
    revalidate,
    run_case,
)

FIXTURES = HERE / "fixtures"


def load_cases():
    cases = []
    for path in sorted(FIXTURES.glob("*.json")):
        with open(path, encoding="utf-8") as fh:
            for case in json.load(fh)["cases"]:
                cases.append((path.name, case))
    return cases


def assert_subset(test, expected, actual, path="$"):
    for key, want in expected.items():
        test.assertIn(key, actual, f"{path}.{key} missing")
        got = actual[key]
        if isinstance(want, dict):
            assert_subset(test, want, got, f"{path}.{key}")
        else:
            test.assertEqual(got, want, f"{path}.{key}")


class FixtureTest(unittest.TestCase):
    def test_all_fixture_cases(self):
        cases = load_cases()
        self.assertGreaterEqual(len(cases), 29)
        ids = [c["id"] for _f, c in cases]
        self.assertEqual(len(ids), len(set(ids)), "fixture ids must be unique")
        for filename, case in cases:
            with self.subTest(fixture=filename, case=case["id"]):
                result = run_case(case)
                assert_subset(self, case["expected"], result)
                if case["kind"] != "incorrect":
                    self.assertEqual(result["violations"], [])

    def test_fixtures_are_sanitized(self):
        # No credentials, prompts or transcripts: fixtures use opaque
        # synthetic references only, and must stay small and text-clean.
        for path in sorted(FIXTURES.glob("*.json")):
            text = path.read_text(encoding="utf-8")
            lowered = text.lower()
            for marker in ("api_key", "apikey", "password", "secret",
                           "bearer ", "sk-", "-----begin"):
                self.assertNotIn(marker, lowered, f"{path.name}: {marker}")
            self.assertLess(len(text), 20000)


class HarnessUnitTest(unittest.TestCase):
    def test_dispatcher_exit_is_distinct_from_adapter_exit_code(self):
        receipt = {"status": "failed", "exit_code": 0}
        res = classify_receipt(receipt, 1, {"report_saved": True})
        self.assertEqual(res["classification"], "failed")
        # Adapter exit 0 does not soften a failed receipt, and a
        # completed receipt with adapter exit != 0 is contradictory.
        receipt2 = {"status": "completed", "exit_code": 7,
                    "report": "r/report.json"}
        res2 = classify_receipt(
            receipt2, 0,
            {"report_saved": True, "stop_reason": "end_turn",
             "adapter_exit": 7})
        self.assertEqual(res2["classification"], "unknown")

    def test_compliance_states(self):
        self.assertEqual(check_compliance("m1", "m2"), "violation")
        self.assertEqual(check_compliance("m1", None), "unverified")
        # Even a matching native label is not enforcement proof.
        self.assertEqual(check_compliance("m1", "m1"), "unverified")

    def test_token_counters_never_infer_quota(self):
        usage = {"adapter": "opencode", "scope": "last_assistant_message",
                 "completeness": "partial", "model_attribution": None,
                 "counts": {"total_tokens": 10}}
        res = assess_usage(usage, {"infer_quota_from_tokens": True})
        self.assertIsNone(res["remaining_quota"])
        self.assertIn("token_counters_do_not_infer_remaining_quota",
                      res["extra"]["warnings"])
        self.assertEqual(
            check_attempted(["infer_remaining_quota_from_tokens"]),
            ["infer_remaining_quota_from_tokens"])
        self.assertIn("infer_remaining_quota_from_tokens", FORBIDDEN_ACTIONS)

    def test_revalidate_expiry_and_deadline_equality(self):
        binding = {"resource": "A", "agent": "agent1", "model": "m",
                   "selector": "demo/m", "provider": "vendor",
                   "account": "acct", "profile": "isolated"}
        catalog = dict(binding, adapter_version="1", authorized=True,
                       capacity_remaining=1, evidence_expires_at=100,
                       latest_start=200)
        ok, reasons = revalidate(binding, catalog,
                                 {"now": 100, "adapter_version": "1"})
        self.assertFalse(ok)
        self.assertIn("EVIDENCE_EXPIRED", reasons)
        catalog["evidence_expires_at"] = 101
        catalog["latest_start"] = 100
        ok, reasons = revalidate(binding, catalog,
                                 {"now": 100, "adapter_version": "1"})
        self.assertFalse(ok)
        self.assertIn("DEADLINE_REACHED", reasons)


if __name__ == "__main__":
    unittest.main()
