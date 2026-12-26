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
        return {"runs": 0, "p50_ms": 0.0, "p95_ms": 0.0, "min_ms": 0.0, "max_ms": 0.0}
    p95_idx = min(n - 1, max(0, round(0.95 * (n - 1))))
    return {
        "runs": n,
        "p50_ms": round(statistics.median(s), 2),
        "p95_ms": round(s[p95_idx], 2),
        "min_ms": round(s[0], 2),
        "max_ms": round(s[-1], 2),
    }


def _bench(name: str, runs: int, fn: Callable[[], tuple[bool, dict[str, Any]]], warmup: int = 1) -> dict[str, Any]:
    for _ in range(warmup):
        ok, _ = fn()
        if not ok:
            break
    samples: list[float] = []
    meta: dict[str, Any] = {}
    ok_count = 0
    for _ in range(runs):
        t0 = time.perf_counter()
        ok, info = fn()
        dt = (time.perf_counter() - t0) * 1000.0
        if ok:
            ok_count += 1
            samples.append(dt)
            meta = info
    return {
        "name": name,
        "ok": ok_count == runs and runs > 0,
        "ok_count": ok_count,
        **_quantiles(samples),
        "meta": meta,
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


def _rpc(host: str, port: int, method: str) -> tuple[bool, dict[str, Any]]:
    try:
        with socket.create_connection((host, port), timeout=1.5) as sock:
            sock.settimeout(2.0)
            payload = json.dumps({"id": "b1", "method": method, "params": {}}) + "\n"
            sock.sendall(payload.encode("utf-8"))
            data = sock.recv(65536).decode("utf-8").strip()
            if not data:
                return False, {"error": "empty reply"}
            parsed = json.loads(data)
            return bool(parsed.get("ok")), {"turns": (parsed.get("result") or {}).get("turns")}
    except (OSError, json.JSONDecodeError) as exc:
        return False, {"error": str(exc)}


def _run_daemon(host: str, port: int, runs: int) -> list[dict[str, Any]]:
    ok, _ = _rpc(host, port, "ping")
    if not ok:
        return [{"name": "daemon.tcp", "ok": False, "skipped": True, "runs": 0, "p50_ms": 0.0, "p95_ms": 0.0, "min_ms": 0.0, "max_ms": 0.0, "meta": {"reason": f"daemon offline at {host}:{port}"}}]
    return [
        _bench("daemon.ping", runs, lambda: _rpc(host, port, "ping")),
        _bench("daemon.state", runs, lambda: _rpc(host, port, "state")),
        _bench("daemon.get_history", runs, lambda: _rpc(host, port, "get_history")),
    ]


def main() -> int:
    parser = argparse.ArgumentParser(description="Run disciplined cross-platform benchmarks for vayu.")
    parser.add_argument("--tier", choices=["micro", "observe", "voice", "daemon", "all"], default="all")
    parser.add_argument("--runs", type=int, default=10)
    parser.add_argument("--vayu", default=shutil.which("vayu") or "vayu")
    parser.add_argument("--daemon-host", default="127.0.0.1")
    parser.add_argument("--daemon-port", type=int, default=7878)
    parser.add_argument("--out", type=Path, help="Write JSON report to this path")
    args = parser.parse_args()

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
        "schema_version": 1,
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

    text = json.dumps(report, indent=2)
    if args.out:
        args.out.parent.mkdir(parents=True, exist_ok=True)
        args.out.write_text(text + "\n", encoding="utf-8")

    print(f"vayu {vayu_ver} | {report['env']['os']} {report['env']['machine']} (termux={report['env']['android']}) | {report['git']['commit']}")
    print(f"{'benchmark':<24} {'ok':>4} {'runs':>4} {'p50_ms':>9} {'p95_ms':>9}  notes")
    print("-" * 78)
    for b in benchmarks:
        if b.get("skipped"):
            print(f"{b['name']:<24} {'skip':>4} {'0':>4} {'-':>9} {'-':>9}  {b['meta'].get('reason', '')}")
            continue
        m = b.get("meta") or {}
        note = " ".join(f"{k}={v}" for k, v in m.items() if k in ("provider", "capture_method", "count", "bytes", "turns") and v is not None)
        print(f"{b['name']:<24} {'yes' if b['ok'] else 'no':>4} {b['runs']:>4} {b['p50_ms']:>9.2f} {b['p95_ms']:>9.2f}  {note}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
