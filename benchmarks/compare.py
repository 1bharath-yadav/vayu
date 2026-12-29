#!/usr/bin/env python3
"""Compare vayu benchmark reports and reject incomplete/incomparable runs."""

from __future__ import annotations

import argparse
import json
from pathlib import Path
from typing import Any


def _attempted(item: dict[str, Any]) -> int:
    return int(item.get("attempted_count", item.get("runs", 0)))


def _successful(item: dict[str, Any]) -> int:
    return int(item.get("successful_count", item.get("ok_count", item.get("sample_count", 0))))


def _success_rate(item: dict[str, Any]) -> float:
    if "success_rate" in item:
        return float(item["success_rate"])
    attempted = _attempted(item)
    return _successful(item) / attempted if attempted else 0.0


def _stable(item: dict[str, Any]) -> dict[str, Any]:
    value = item.get("meta_stable")
    if isinstance(value, dict):
        return value
    # Schema 1 only retained the last successful metadata sample.
    value = item.get("meta")
    return value if isinstance(value, dict) else {}


def _payload_counts(item: dict[str, Any]) -> set[Any]:
    values: set[Any] = set()
    for run in item.get("run_metadata", []):
        meta = run.get("meta", {}) if isinstance(run, dict) else {}
        if isinstance(meta, dict) and isinstance(meta.get("count"), (str, int, float)):
            values.add(meta["count"])
    if not values:
        stable = _stable(item)
        if isinstance(stable.get("count"), (str, int, float)):
            values.add(stable["count"])
    return values


def main() -> int:
    parser = argparse.ArgumentParser(description="Compare candidate vayu benchmark JSON against baseline.")
    parser.add_argument("baseline", type=Path)
    parser.add_argument("candidate", type=Path)
    parser.add_argument("--threshold", type=float, default=0.15, help="Allowed p50 slowdown ratio (default: 0.15 = 15%%)")
    parser.add_argument("--min-success-rate", type=float, default=0.8, help="Minimum successful attempt ratio (default: 0.80)")
    args = parser.parse_args()
    if args.threshold < 0:
        parser.error("--threshold must be non-negative")
    if not 0.0 <= args.min_success_rate <= 1.0:
        parser.error("--min-success-rate must be between 0 and 1")

    base = json.loads(args.baseline.read_text(encoding="utf-8"))
    cand = json.loads(args.candidate.read_text(encoding="utf-8"))
    base_map = {b["name"]: b for b in base.get("benchmarks", []) if not b.get("skipped")}
    cand_map = {b["name"]: b for b in cand.get("benchmarks", []) if not b.get("skipped")}

    print(f"baseline:  {args.baseline.name} ({base.get('git', {}).get('commit', '?')})")
    print(f"candidate: {args.candidate.name} ({cand.get('git', {}).get('commit', '?')})")
    print(f"{'benchmark':<24} {'base_n':>7} {'cand_n':>7} {'base_ok':>8} {'cand_ok':>8} {'delta':>9}  status")
    print("-" * 82)

    regressions = 0
    incomparable = 0
    all_names = sorted(set(base_map) | set(cand_map))
    global_mismatch = []
    for key in ("tier",):
        if base.get(key) != cand.get(key):
            global_mismatch.append(f"{key}: {base.get(key)} vs {cand.get(key)}")
    for key in ("os", "machine", "android"):
        bv = base.get("env", {}).get(key)
        cv = cand.get("env", {}).get(key)
        if bv is not None and cv is not None and bv != cv:
            global_mismatch.append(f"env.{key}: {bv} vs {cv}")
    if global_mismatch:
        print("INCOMPARABLE REPORTS:", "; ".join(global_mismatch))
        incomparable += 1

    for name in all_names:
        if name not in base_map or name not in cand_map:
            print(f"{name:<24} {'-':>7} {'-':>7} {'-':>8} {'-':>8} {'-':>9}  MISSING")
            incomparable += 1
            continue
        b = base_map[name]
        c = cand_map[name]
        bn, cn = _attempted(b), _attempted(c)
        bok, cok = _successful(b), _successful(c)
        brate, crate = _success_rate(b), _success_rate(c)
        if bn != cn:
            print(f"{name:<24} {bn:>7} {cn:>7} {bok:>4}/{bn:<3} {cok:>4}/{cn:<3} {'-':>9}  INCOMPARABLE attempts")
            incomparable += 1
            continue
        if brate < args.min_success_rate or crate < args.min_success_rate:
            print(f"{name:<24} {bn:>7} {cn:>7} {bok:>4}/{bn:<3} {cok:>4}/{cn:<3} {'-':>9}  LOW_SUCCESS")
            regressions += 1
            continue
        if bok != cok:
            print(f"{name:<24} {bn:>7} {cn:>7} {bok:>4}/{bn:<3} {cok:>4}/{cn:<3} {'-':>9}  INCOMPARABLE samples")
            incomparable += 1
            continue

        bs, cs = _stable(b), _stable(c)
        changed_identity = [key for key in ("provider", "capture_method") if key in bs and key in cs and bs[key] != cs[key]]
        base_counts, cand_counts = _payload_counts(b), _payload_counts(c)
        if changed_identity or (base_counts and cand_counts and base_counts != cand_counts):
            details = []
            if changed_identity:
                details.append(",".join(f"{key}={bs[key]}->{cs[key]}" for key in changed_identity))
            if base_counts and cand_counts and base_counts != cand_counts:
                details.append(f"payload_count={sorted(base_counts, key=str)}->{sorted(cand_counts, key=str)}")
            print(f"{name:<24} {bn:>7} {cn:>7} {bok:>4}/{bn:<3} {cok:>4}/{cn:<3} {'-':>9}  INCOMPARABLE {'; '.join(details)}")
            incomparable += 1
            continue

        if bok == 0 or cok == 0:
            print(f"{name:<24} {bn:>7} {cn:>7} {bok:>4}/{bn:<3} {cok:>4}/{cn:<3} {'-':>9}  LOW_SUCCESS")
            regressions += 1
            continue
        bp = float(b["p50_ms"])
        cp = float(c["p50_ms"])
        if bp <= 0:
            continue
        ratio = (cp - bp) / bp
        if ratio > args.threshold:
            status = "REGRESS"
            regressions += 1
        elif ratio < -args.threshold:
            status = "FASTER"
        else:
            status = "ok"
        print(f"{name:<24} {bn:>7} {cn:>7} {bok:>4}/{bn:<3} {cok:>4}/{cn:<3} {ratio * 100:>+8.1f}%  {status}")

    if incomparable:
        print(f"incomparable benchmark entries: {incomparable}")
        return 2
    return 1 if regressions > 0 else 0


if __name__ == "__main__":
    raise SystemExit(main())
