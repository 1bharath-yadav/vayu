#!/usr/bin/env python3
"""Cross-platform disciplined benchmark runner for `vayu` (pure Python stdlib).

Tiers:
  - micro   : CLI startup (`--version`, `status`, `config show`, `voice filter`, `safety check`)
  - observe : `observe` latency by mode (Fast AX, `--raw --dhash`, `--no-ax` OCR)
  - voice   : `voice status`, `sherpa-onnx` TTS + STT round-trip (when installed)
  - daemon  : `daemon` TCP RPC latency (`ping`, `state`, `get_history`)
  - all     : Run every tier supported on the current host

Outputs compact JSON with git metadata, host platform, and p50/p95/min/max quantiles.
"""

from __future__ import annotations

import argparse
import json
import os
import platform
import re
import shutil
import socket
import statistics
import subprocess
import tempfile
import time
from collections.abc import Callable
from datetime import UTC, datetime
from pathlib import Path
from typing import Any


def _run(cmd: list[str], timeout: float = 60.0) -> tuple[int, str, str, float]:
    t0 = time.perf_counter()
    proc = subprocess.run(cmd, capture_output=True, text=True, timeout=timeout, check=False)
    ms = (time.perf_counter() - t0) * 1000.0
    return proc.returncode, proc.stdout, proc.stderr, ms


def _quantiles(samples_ms: list[float]) -> dict[str, float]:
    s = sorted(samples_ms)
    n = len(s)
    if n == 0:
        return {"sample_count": 0, "p50_ms": 0.0, "p95_ms": 0.0, "min_ms": 0.0, "max_ms": 0.0}
    p95_idx = min(n - 1, max(0, round(0.95 * (n - 1))))
    return {
        "sample_count": n,
        "p50_ms": round(statistics.median(s), 2),
        "p95_ms": round(s[p95_idx], 2),
        "min_ms": round(s[0], 2),
        "max_ms": round(s[-1], 2),
    }


_SECRET_KEY = re.compile(r"(?:token|secret|password|credential|api[_-]?key)", re.IGNORECASE)


def _safe_meta(value: Any, *, key: str = "", depth: int = 0) -> Any:
    """Bound benchmark metadata and redact common credential fields."""
    if _SECRET_KEY.search(key):
        return "<redacted>"
    if depth >= 5:
        return "<depth-limit>"
    if isinstance(value, dict):
        out: dict[str, Any] = {}
        for idx, (child_key, child_value) in enumerate(value.items()):
            if idx >= 32:
                out["_truncated_keys"] = len(value) - 32
                break
            out[str(child_key)] = _safe_meta(child_value, key=str(child_key), depth=depth + 1)
        return out
    if isinstance(value, (list, tuple)):
        out = [_safe_meta(v, depth=depth + 1) for v in value[:16]]
        if len(value) > 16:
            out.append(f"<truncated {len(value) - 16} items>")
        return out
    if isinstance(value, str):
        return value[:512] + ("…" if len(value) > 512 else "")
    if value is None or isinstance(value, (bool, int, float)):
        return value
    return str(value)[:512]


def _stable_meta(run_meta: list[dict[str, Any]]) -> dict[str, Any]:
    if not run_meta:
        return {}
    common = set(run_meta[0])
    for item in run_meta[1:]:
        common.intersection_update(item)
    stable: dict[str, Any] = {}
    for key in sorted(common):
        first = run_meta[0][key]
        if all(item[key] == first for item in run_meta[1:]):
            stable[key] = first
    return stable


def _bench(name: str, runs: int, fn: Callable[[], tuple[bool, dict[str, Any]]], warmup: int = 1) -> dict[str, Any]:
    for _ in range(warmup):
        ok, _ = fn()
        if not ok:
            break
    samples: list[float] = []
    successful_meta: list[dict[str, Any]] = []
    run_metadata: list[dict[str, Any]] = []
    ok_count = 0
    for index in range(max(0, runs)):
        t0 = time.perf_counter()
        ok, info = fn()
        dt = (time.perf_counter() - t0) * 1000.0
        safe_info = _safe_meta(info)
        run_metadata.append({"index": index + 1, "ok": bool(ok), "duration_ms": round(dt, 2), "meta": safe_info})
        if ok:
            ok_count += 1
            samples.append(dt)
            successful_meta.append(safe_info if isinstance(safe_info, dict) else {"value": safe_info})
    attempted = max(0, runs)
    snapshot = successful_meta[-1] if successful_meta else {}
    return {
        "name": name,
        "ok": ok_count == attempted and attempted > 0,
        "attempted_count": attempted,
        "successful_count": ok_count,
        "success_rate": round(ok_count / attempted, 4) if attempted else 0.0,
        # `runs` now means attempts; `sample_count` is the successful timing count.
        "runs": attempted,
        "ok_count": ok_count,
        **_quantiles(samples),
        "meta": snapshot,
        "meta_stable": _stable_meta(successful_meta),
        "run_metadata": run_metadata,
    }


def _git_meta(repo: Path) -> dict[str, Any]:
    def g(*args: str) -> str:
        rc, out, _, _ = _run(["git", "-C", str(repo), *args], timeout=5)
        return out.strip() if rc == 0 else ""

    return {
        "commit": g("rev-parse", "--short", "HEAD") or "unknown",
        "branch": g("rev-parse", "--abbrev-ref", "HEAD") or "unknown",
        "dirty": bool(g("status", "--porcelain")),
    }


def _cli_json(vayu: str, *args: str, timeout: float = 45.0) -> tuple[bool, dict[str, Any]]:
    rc, out, err, _ = _run([vayu, "--json", *args], timeout=timeout)
    if rc != 0:
        return False, {"error": (err or out).strip()[:200]}
    try:
        data = json.loads(out)
        return True, data if isinstance(data, dict) else {"value": data}
    except json.JSONDecodeError:
        return True, {"raw": out.strip()[:120]}


def _run_micro(vayu: str, runs: int) -> list[dict[str, Any]]:
    def version_fn() -> tuple[bool, dict[str, Any]]:
        rc, out, _, _ = _run([vayu, "--version"], timeout=10)
        return rc == 0, {"version": out.strip()}

    return [
        _bench("cli.version", runs, version_fn),
        _bench("cli.status", max(3, runs // 2), lambda: _cli_json(vayu, "status")),
        _bench("cli.config_show", runs, lambda: _cli_json(vayu, "config", "show")),
        _bench("cli.voice_filter", runs, lambda: _cli_json(vayu, "voice", "filter", "Check **bold** `code` https://example.com నమస్కారం")),
        _bench("cli.safety_check", runs, lambda: _cli_json(vayu, "safety", "check", "--app", "foot", "--cmd", "ls -la")),
    ]


def _run_observe(vayu: str, runs: int) -> list[dict[str, Any]]:
    def summarize(args: tuple[str, ...]) -> Callable[[], tuple[bool, dict[str, Any]]]:
        def inner() -> tuple[bool, dict[str, Any]]:
            ok, d = _cli_json(vayu, "observe", *args, timeout=45)
            if not ok:
                return False, d
            return True, {
                "provider": d.get("provider"),
                "capture_method": d.get("capture_method"),
                "count": d.get("count"),
                "bytes": d.get("bytes"),
                "reported_ms": d.get("latency_ms"),
            }
        return inner

    obs_runs = max(2, min(runs, 5))
    return [
        _bench("observe.default", obs_runs, summarize(("--limit", "16")), warmup=1),
        _bench("observe.raw_dhash", obs_runs, summarize(("--raw", "--dhash")), warmup=1),
        _bench("observe.no_ax_ocr", max(2, min(runs, 3)), summarize(("--no-ax", "--limit", "16")), warmup=0),
    ]


def _run_voice(vayu: str) -> list[dict[str, Any]]:
    results = [_bench("voice.status", 3, lambda: _cli_json(vayu, "voice", "status"))]
    tmp = Path(os.environ.get("TMPDIR") or tempfile.gettempdir()) / f"vayu-bench-{os.getpid()}.wav"
    if shutil.which("sherpa-onnx-offline-tts"):
        def tts_fn() -> tuple[bool, dict[str, Any]]:
            ok, d = _cli_json(vayu, "voice", "tts", "Hello from Vayu benchmark.", "--out", str(tmp), timeout=45)
            return ok, {"provider": d.get("provider"), "bytes": d.get("bytes")}

        results.append(_bench("voice.sherpa_tts", 2, tts_fn, warmup=0))
        if tmp.is_file() and shutil.which("sherpa-onnx-offline"):
            def stt_fn() -> tuple[bool, dict[str, Any]]:
                ok, d = _cli_json(vayu, "voice", "stt", str(tmp), "--provider", "sherpa-onnx", timeout=45)
                return ok, {"provider": d.get("provider"), "transcript": str(d.get("transcript", ""))[:120]}

            results.append(_bench("voice.sherpa_stt", 2, stt_fn, warmup=0))
    tmp.unlink(missing_ok=True)
    return results


def _load_daemon_token() -> str:
    env_tok = os.environ.get("VAYU_AUTH_TOKEN", "").strip()
    if env_tok:
        return env_tok
    cfg_path = Path.home() / ".config/vayu/config.toml"
    if not cfg_path.is_file():
        return ""
    try:
        import tomllib
        cfg = tomllib.loads(cfg_path.read_text(encoding="utf-8"))
        return str(cfg.get("daemon", {}).get("auth_token") or cfg.get("auth_token") or "").strip()
    except (OSError, ValueError):
        return ""


def _rpc(host: str, port: int, method: str) -> tuple[bool, dict[str, Any]]:
    try:
        with socket.create_connection((host, port), timeout=1.5) as sock:
            sock.settimeout(2.0)
            req: dict[str, Any] = {"id": "b1", "method": method, "params": {}}
            tok = _load_daemon_token()
            if tok:
                req["token"] = tok
            sock.sendall((json.dumps(req) + "\n").encode("utf-8"))
            data = sock.recv(65536).decode("utf-8").strip()
            if not data:
                return False, {"error": "empty reply"}
            parsed = json.loads(data)
            if not parsed.get("ok"):
                err = parsed.get("error") or {}
                return False, {"error": err.get("code") or err.get("message") or "rpc_error"}
            return True, {"turns": (parsed.get("result") or {}).get("turns")}
    except (OSError, json.JSONDecodeError) as exc:
        return False, {"error": str(exc)}


def _run_daemon(host: str, port: int, runs: int) -> list[dict[str, Any]]:
    ok, meta = _rpc(host, port, "ping")
    if not ok:
        reason = meta.get("error") or f"daemon offline at {host}:{port}"
        return [{
            "name": "daemon.tcp", "ok": False, "skipped": True,
            "attempted_count": 0, "successful_count": 0, "success_rate": 0.0,
            "runs": 0, "ok_count": 0, "sample_count": 0,
            "p50_ms": 0.0, "p95_ms": 0.0, "min_ms": 0.0, "max_ms": 0.0,
            "meta": {"reason": str(reason)},
            "meta_stable": {}, "run_metadata": [],
        }]
    return [
        _bench("daemon.ping", runs, lambda: _rpc(host, port, "ping")),
        _bench("daemon.state", runs, lambda: _rpc(host, port, "state")),
        _bench("daemon.get_history", runs, lambda: _rpc(host, port, "get_history")),
    ]


def _box_iou(a: list[float], b: list[float]) -> float:
    ax1, ay1, ax2, ay2 = a
    bx1, by1, bx2, by2 = b
    iw = max(0.0, min(ax2, bx2) - max(ax1, bx1))
    ih = max(0.0, min(ay2, by2) - max(ay1, by1))
    intersection = iw * ih
    area_a = max(0.0, ax2 - ax1) * max(0.0, ay2 - ay1)
    area_b = max(0.0, bx2 - bx1) * max(0.0, by2 - by1)
    union = area_a + area_b - intersection
    return intersection / union if union > 0 else 0.0


def grounding_metrics(cases: list[dict[str, Any]], iou_threshold: float = 0.5) -> dict[str, Any]:
    """Compute one-to-one box precision/recall and matched mean IoU.

    Each case has `ground_truth_boxes` and `predicted_boxes`, with boxes as
    `[x1, y1, x2, y2]`. Coordinates may use any common scale per case.
    """
    if not 0.0 <= iou_threshold <= 1.0:
        raise ValueError("IoU threshold must be between 0 and 1")
    true_count = pred_count = matches = 0
    matched_ious: list[float] = []
    for case_index, case in enumerate(cases):
        truth = case.get("ground_truth_boxes")
        predicted = case.get("predicted_boxes")
        if not isinstance(truth, list) or not isinstance(predicted, list):
            raise ValueError(f"case {case_index + 1} must contain ground_truth_boxes and predicted_boxes arrays")

        def normalize_boxes(boxes: list[Any], label: str) -> list[list[float]]:
            result: list[list[float]] = []
            for box_index, box in enumerate(boxes):
                if not isinstance(box, list) or len(box) != 4:
                    raise ValueError(f"case {case_index + 1} {label}[{box_index}] must be [x1,y1,x2,y2]")
                try:
                    coords = [float(coord) for coord in box]
                except (TypeError, ValueError) as exc:
                    raise ValueError(f"case {case_index + 1} {label}[{box_index}] has non-numeric coordinates") from exc
                if not all(map(lambda v: v == v and abs(v) != float("inf"), coords)):
                    raise ValueError(f"case {case_index + 1} {label}[{box_index}] has non-finite coordinates")
                if coords[2] <= coords[0] or coords[3] <= coords[1]:
                    raise ValueError(f"case {case_index + 1} {label}[{box_index}] has non-positive area")
                result.append(coords)
            return result

        truth_boxes = normalize_boxes(truth, "ground_truth_boxes")
        pred_boxes = normalize_boxes(predicted, "predicted_boxes")
        true_count += len(truth_boxes)
        pred_count += len(pred_boxes)
        overlaps = [[_box_iou(pred, target) for target in truth_boxes] for pred in pred_boxes]
        # Augmenting paths maximize the number of valid one-to-one matches; a
        # greedy best-IoU pass can lose a match when boxes overlap ambiguously.
        truth_to_prediction: dict[int, int] = {}

        def assign(prediction_index: int, seen_truth: set[int]) -> bool:
            candidates = sorted(
                range(len(truth_boxes)),
                key=lambda truth_index: overlaps[prediction_index][truth_index],
                reverse=True,
            )
            for truth_index in candidates:
                if overlaps[prediction_index][truth_index] < iou_threshold or truth_index in seen_truth:
                    continue
                seen_truth.add(truth_index)
                previous = truth_to_prediction.get(truth_index)
                if previous is None or assign(previous, seen_truth):
                    truth_to_prediction[truth_index] = prediction_index
                    return True
            return False

        for prediction_index in range(len(pred_boxes)):
            assign(prediction_index, set())
        for truth_index, prediction_index in truth_to_prediction.items():
            matched_ious.append(overlaps[prediction_index][truth_index])
        matches += len(truth_to_prediction)

    return {
        "case_count": len(cases),
        "ground_truth_count": true_count,
        "prediction_count": pred_count,
        "matches": matches,
        "iou_threshold": iou_threshold,
        "precision": round(matches / pred_count, 4) if pred_count else (1.0 if true_count == 0 else 0.0),
        "recall": round(matches / true_count, 4) if true_count else (1.0 if pred_count == 0 else 0.0),
        "mean_matched_iou": round(statistics.mean(matched_ious), 4) if matched_ious else 0.0,
    }


def _load_grounding_eval(path: Path, iou_threshold: float) -> dict[str, Any]:
    data = json.loads(path.read_text(encoding="utf-8"))
    cases = data.get("cases") if isinstance(data, dict) else None
    if not isinstance(cases, list) or not cases:
        raise ValueError("grounding evaluation JSON must have a non-empty `cases` array")
    metrics = grounding_metrics(cases, iou_threshold)
    return {
        "dataset": data.get("dataset", path.stem),
        "license": data.get("license", "unspecified; provide source/license metadata"),
        "source": "precomputed predictions supplied by caller; not collected by bench.py",
        "metrics": metrics,
    }


def main() -> int:
    parser = argparse.ArgumentParser(description="Run disciplined cross-platform benchmarks for vayu.")
    parser.add_argument("--tier", choices=["micro", "observe", "voice", "daemon", "all"], default="all")
    parser.add_argument("--runs", type=int, default=10)
    parser.add_argument("--vayu", default=shutil.which("vayu") or "vayu")
    parser.add_argument("--daemon-host", default="127.0.0.1")
    parser.add_argument("--daemon-port", type=int, default=7878)
    parser.add_argument("--grounding-eval", type=Path, help="JSON containing precomputed predicted/ground-truth boxes; emits precision, recall, and IoU")
    parser.add_argument("--iou-threshold", type=float, default=0.5, help="IoU match threshold for --grounding-eval (default: 0.5)")
    parser.add_argument("--out", type=Path, help="Write JSON report to this path")
    args = parser.parse_args()
    if not 0.0 <= args.iou_threshold <= 1.0:
        parser.error("--iou-threshold must be between 0 and 1")

    repo = Path(__file__).resolve().parents[1]
    rc, ver_out, _, _ = _run([args.vayu, "--version"], timeout=10)
    vayu_ver = ver_out.strip() if rc == 0 else "unknown"

    benchmarks: list[dict[str, Any]] = []
    if args.tier in ("micro", "all"):
        benchmarks.extend(_run_micro(args.vayu, max(1, args.runs)))
    if args.tier in ("observe", "all"):
        benchmarks.extend(_run_observe(args.vayu, max(1, args.runs)))
    if args.tier in ("voice", "all"):
        benchmarks.extend(_run_voice(args.vayu))
    if args.tier in ("daemon", "all"):
        benchmarks.extend(_run_daemon(args.daemon_host, args.daemon_port, max(1, args.runs)))

    report = {
        "schema_version": 2,
        "timestamp": datetime.now(UTC).isoformat(),
        "tier": args.tier,
        "vayu_version": vayu_ver,
        "vayu_bin": args.vayu,
        "git": _git_meta(repo),
        "env": {
            "os": platform.system(),
            "release": platform.release(),
            "machine": platform.machine(),
            "python": platform.python_version(),
            "android": bool(os.environ.get("TERMUX_VERSION")),
        },
        "benchmarks": benchmarks,
    }
    if args.grounding_eval:
        try:
            report["grounding_accuracy"] = _load_grounding_eval(args.grounding_eval, args.iou_threshold)
        except (OSError, json.JSONDecodeError, ValueError) as exc:
            parser.error(f"invalid --grounding-eval: {exc}")

    text = json.dumps(report, indent=2)
    if args.out:
        args.out.parent.mkdir(parents=True, exist_ok=True)
        args.out.write_text(text + "\n", encoding="utf-8")

    print(f"vayu {vayu_ver} | {report['env']['os']} {report['env']['machine']} (termux={report['env']['android']}) | {report['git']['commit']}")
    print(f"{'benchmark':<24} {'ok':>4} {'runs':>4} {'rate':>6} {'p50_ms':>9} {'p95_ms':>9}  notes")
    print("-" * 86)
    for b in benchmarks:
        if b.get("skipped"):
            print(f"{b['name']:<24} {'skip':>4} {'0':>4} {'-':>6} {'-':>9} {'-':>9}  {b['meta'].get('reason', '')}")
            continue
        m = b.get("meta") or {}
        note = " ".join(f"{k}={v}" for k, v in m.items() if k in ("provider", "capture_method", "count", "bytes", "turns") and v is not None)
        print(f"{b['name']:<24} {'yes' if b['ok'] else 'no':>4} {b['runs']:>4} {b.get('success_rate', 0.0):>5.0%} {b['p50_ms']:>9.2f} {b['p95_ms']:>9.2f}  {note}")
    if "grounding_accuracy" in report:
        print("grounding accuracy:", json.dumps(report["grounding_accuracy"], sort_keys=True))
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
