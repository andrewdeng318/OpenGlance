"""Synthetic unit tests for fail-closed release-reconciliation behavior."""
import copy
import unittest
from gate import evaluate

SHA = "a" * 40
ART = "b" * 64
PLAN = {"issue": "test issue", "candidate_sha": SHA, "requirements": [
    {"id": "unit", "surface": "automated", "criterion": "unit checks pass"},
    {"id": "review", "surface": "review", "criterion": "independent review"},
    {"id": "bundle", "surface": "packaged_app", "criterion": "launch exact bundle"},
    {"id": "audio", "surface": "hardware", "criterion": "real audio passes"},
]}
REPORT = {"implementer": "developer", "artifact_sha256": ART, "observations": [
    {"id": "unit", "status": "pass", "surface": "automated", "candidate_sha": SHA, "evidence": "unit log"},
    {"id": "review", "status": "pass", "surface": "review", "candidate_sha": SHA, "reviewer": "tester", "evidence": "review record"},
    {"id": "bundle", "status": "pass", "surface": "packaged_app", "candidate_sha": SHA, "artifact_sha256": ART, "evidence": "bundle smoke log"},
    {"id": "audio", "status": "pass", "surface": "hardware", "candidate_sha": SHA, "artifact_sha256": ART, "evidence": "physical observation"},
]}

class GateTests(unittest.TestCase):
    def check(self, change, expected):
        report = copy.deepcopy(REPORT)
        change(report)
        self.assertIn(expected, evaluate(PLAN, report)[0])
    def test_complete(self):
        self.assertEqual(evaluate(PLAN, REPORT), ({}, 4))
    def test_missing_hardware(self):
        self.check(lambda r: r["observations"].pop(), "audio")
    def test_wrong_revision(self):
        self.check(lambda r: r["observations"][0].update(candidate_sha="c"*40), "unit")
    def test_wrong_surface(self):
        self.check(lambda r: r["observations"][3].update(surface="automated"), "audio")
    def test_different_artifact(self):
        self.check(lambda r: r["observations"][2].update(artifact_sha256="c"*64), "bundle")
    def test_pending(self):
        self.check(lambda r: r["observations"][3].update(status="pending"), "audio")
    def test_self_review(self):
        self.check(lambda r: r["observations"][1].update(reviewer="developer"), "review")
    def test_absent_evidence(self):
        self.check(lambda r: r["observations"][3].update(evidence=""), "audio")
    def test_duplicate_observation_invalid(self):
        r = copy.deepcopy(REPORT)
        r["observations"].append(r["observations"][0])
        with self.assertRaises(ValueError):
            evaluate(PLAN, r)

if __name__ == "__main__":
    unittest.main()
