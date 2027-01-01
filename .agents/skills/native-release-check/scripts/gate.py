#!/usr/bin/env python3
"""Validate a release evidence record against an independently declared plan."""
import argparse
import json
import re
import sys
from pathlib import Path

SURFACES = {"automated", "review", "packaged_app", "hardware"}
STATUSES = {"pass", "fail", "pending"}
SHA = re.compile(r"[0-9a-f]{40}")
HASH = re.compile(r"[0-9a-f]{64}")

def string(value):
    return isinstance(value, str) and bool(value.strip())

def indexed(items, name):
    if not isinstance(items, list):
        raise ValueError(f"{name} must be a list")
    result = {}
    for item in items:
        if not isinstance(item, dict) or not string(item.get("id")):
            raise ValueError(f"{name} requires nonempty IDs")
        id_ = item["id"]
        if id_ in result:
            raise ValueError(f"duplicate {name} ID: {id_}")
        result[id_] = item
    return result

def evaluate(plan, report):
    if not isinstance(plan, dict) or not isinstance(report, dict):
        raise ValueError("plan and report must be objects")
    candidate = plan.get("candidate_sha", "")
    if not isinstance(candidate, str) or not SHA.fullmatch(candidate):
        raise ValueError("plan requires a full 40-character candidate SHA")
    if not string(plan.get("issue")):
        raise ValueError("plan requires an issue or approved task")
    expected = indexed(plan.get("requirements"), "requirement")
    if not expected:
        raise ValueError("no required checks")
    observed = indexed(report.get("observations"), "observation")
    unexpected = set(observed) - set(expected)
    if unexpected:
        raise ValueError("unexpected observation IDs: " + ", ".join(sorted(unexpected)))
    problems = {}
    for id_, req in expected.items():
        surface = req.get("surface")
        if surface not in SURFACES or not string(req.get("criterion")):
            raise ValueError(f"{id_}: invalid surface or criterion")
        item = observed.get(id_)
        if item is None:
            problems[id_] = "missing observation"
            continue
        status = item.get("status")
        if status not in STATUSES:
            raise ValueError(f"{id_}: invalid status")
        if status != "pass":
            problems[id_] = status + ": " + str(item.get("note") or "not verified")
            continue
        if item.get("candidate_sha") != candidate:
            problems[id_] = "evidence belongs to a different revision"
        elif item.get("surface") != surface:
            problems[id_] = "evidence is from the wrong surface"
        elif not string(item.get("evidence")):
            problems[id_] = "missing evidence reference"
        elif surface in {"packaged_app", "hardware"}:
            artifact = report.get("artifact_sha256", "")
            if not isinstance(artifact, str) or not HASH.fullmatch(artifact):
                problems[id_] = "no identified packaged artifact"
            elif item.get("artifact_sha256") != artifact:
                problems[id_] = "evidence belongs to a different artifact"
        elif surface == "review":
            implementer = report.get("implementer")
            reviewer = item.get("reviewer")
            if not string(implementer) or not string(reviewer) or implementer.strip().casefold() == reviewer.strip().casefold():
                problems[id_] = "independent reviewer not established"
    return problems, len(expected)

def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--plan", required=True, type=Path)
    parser.add_argument("--report", required=True, type=Path)
    args = parser.parse_args()
    try:
        plan = json.loads(args.plan.read_text(encoding="utf-8"))
        report = json.loads(args.report.read_text(encoding="utf-8"))
        problems, total = evaluate(plan, report)
    except (OSError, ValueError, TypeError) as exc:
        print(f"INVALID: {exc}", file=sys.stderr)
        return 2
    print(f"{'BLOCKED' if problems else 'EVIDENCE COMPLETE'}: {total-len(problems)}/{total} required checks passed")
    for id_, reason in problems.items():
        print(f"- {id_}: {reason}")
    return 1 if problems else 0

if __name__ == "__main__":
    sys.exit(main())
