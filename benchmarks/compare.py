#!/usr/bin/env python3
"""Compare two vayu benchmark JSON reports and flag p50 latency regressions."""

from __future__ import annotations

import argparse
import json
from pathlib import Path


def main() -> int:
    parser = argparse.ArgumentParser(description="Compare candidate vayu benchmark JSON against baseline.")
    parser.add_argument("baseline", type=Path)
    parser.add_argument("candidate", type=Path)
    parser.add_argument("--threshold", type=float, default=0.15, help="Allowed p50 slowdown ratio (default: 0.15 = 15%%)")
    args = parser.parse_args()

    base = json.loads(args.baseline.read_text(encoding="utf-8"))
    cand = json.loads(args.candidate.read_text(encoding="utf-8"))
    base_map = {b["name"]: b for b in base.get("benchmarks", []) if not b.get("skipped") and b.get("ok")}
    cand_map = {b["name"]: b for b in cand.get("benchmarks", []) if not b.get("skipped") and b.get("ok")}

    print(f"baseline:  {args.baseline.name} ({base.get('git', {}).get('commit', '?')})")
    print(f"candidate: {args.candidate.name} ({cand.get('git', {}).get('commit', '?')})")
    print(f"{'benchmark':<24} {'base_p50':>9} {'cand_p50':>9} {'delta':>9}  status")
    print("-" * 68)

    regressions = 0
    for name in sorted(set(base_map) & set(cand_map)):
        bp = float(base_map[name]["p50_ms"])
        cp = float(cand_map[name]["p50_ms"])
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
        print(f"{name:<24} {bp:>9.2f} {cp:>9.2f} {ratio * 100:>+8.1f}%  {status}")

    return 1 if regressions > 0 else 0


if __name__ == "__main__":
    raise SystemExit(main())
