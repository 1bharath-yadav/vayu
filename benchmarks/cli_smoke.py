#!/usr/bin/env python3
"""Safe cross-platform CLI smoke test exercising every vayu command & option.

Pass `--include-input` to execute live harmless pointer/scroll/key actions
(off by default so running unattended never disturbs active desktop apps).
"""

from __future__ import annotations

import argparse
import json
import os
import platform
import shutil
import socket
import subprocess
import tempfile
from pathlib import Path


def run(vayu: str, *args: str, stdin_text: str | None = None, timeout: float = 30.0) -> tuple[int, str, str]:
    proc = subprocess.run(
        [vayu, *args],
        input=stdin_text,
        capture_output=True,
        text=True,
        timeout=timeout,
        check=False,
    )
    return proc.returncode, proc.stdout, proc.stderr


def main() -> int:
    parser = argparse.ArgumentParser(description="Smoke-test every vayu CLI command and option safely.")
    parser.add_argument("--vayu", default=shutil.which("vayu") or "vayu")
    parser.add_argument("--include-input", action="store_true", help="Also run harmless live click/drag/scroll/key checks")
    parser.add_argument("--daemon-port", type=int, default=7878)
    args = parser.parse_args()

    is_linux = platform.system() == "Linux" and not os.environ.get("TERMUX_VERSION")
    is_android = bool(os.environ.get("TERMUX_VERSION"))
    tmp_png = Path(os.environ.get("TMPDIR") or tempfile.gettempdir()) / f"vayu-smoke-{os.getpid()}.png"

    checks: list[tuple[str, tuple[str, ...], str | None]] = [
        ("version", ("--version",), None),
        ("home", ("--json",), None),
        ("status", ("--json", "status"), None),
        ("config.path", ("--json", "config", "path"), None),
        ("config.show", ("--json", "config", "show"), None),
        ("warm", ("--json", "warm"), None),
        ("stream.status", ("--json", "stream", "status"), None),
        ("safety.rules", ("--json", "safety", "rules"), None),
        ("safety.status", ("--json", "safety", "status"), None),
        ("safety.check", ("--json", "safety", "check", "--app", "foot", "--cmd", "ls"), None),
        ("audit.tail", ("--json", "audit", "tail", "--limit", "5"), None),
        ("voice.status", ("--json", "voice", "status"), None),
        ("voice.filter", ("--json", "voice", "filter", "Hello **world** https://example.com"), None),
        ("setup.models", ("--json", "setup", "--models"), None),
        ("observe.default", ("--json", "observe", "--limit", "10", "--fields", "id,label,cell"), None),
        ("observe.ascii", ("--json", "observe", "--ascii", "--limit", "8"), None),
        ("observe.raw_dhash_save", ("--json", "observe", "--raw", "--dhash", "--save", str(tmp_png)), None),
        ("observe.cell_region_find", ("--json", "observe", "--cell", "A1", "--region", "A1:C3", "--find", "a", "--limit", "5"), None),
        ("observe.no_ax", ("--json", "observe", "--no-ax", "--limit", "5"), None),
    ]
    if is_linux:
        checks.extend([
            ("windows", ("--json", "windows", "--limit", "10"), None),
            ("workspace.active", ("--json", "workspace", "active"), None),
            ("swarm.ls", ("--json", "swarm", "ls"), None),
        ])
    if is_android:
        checks.extend([
            ("act.press.unknown_err", ("act", "press", "nonexistent_key_xyz", "--yes"), None),
        ])

    if args.include_input:
        # Harmless center-ish noop drag/scroll/macro checks (never submits destructive keys).
        macro = json.dumps([
            {"op": "scroll", "x": 500, "y": 500, "dx": 0, "dy": 0},
            {"op": "drag", "x1": 500, "y1": 500, "x2": 500, "y2": 500, "yes": True},
            {"op": "sleep", "ms": 5},
        ])
        checks.extend([
            ("act.scroll.zero", ("--json", "act", "scroll", "500", "500", "--dx", "0", "--dy", "0"), None),
            ("act.run.stdin", ("--json", "act", "run", "--stdin"), macro),
        ])
        if is_android:
            checks.extend([
                ("act.click.noop_edge", ("--json", "act", "click", "10", "10", "--yes"), None),
                ("act.dblclick.noop_edge", ("--json", "act", "dblclick", "10", "10", "--yes"), None),
                ("act.press.shift", ("--json", "act", "press", "shift", "--yes"), None),
                ("act.combo.shift_shift", ("--json", "act", "combo", "shift+shift", "--yes"), None),
            ])

    passed = 0
    failed = 0
    for name, cli_args, stdin_text in checks:
        rc, out, err = run(args.vayu, *cli_args, stdin_text=stdin_text)
        expect_fail = name.endswith("_err")
        ok = (rc != 0) if expect_fail else (rc == 0)
        mark = "PASS" if ok else "FAIL"
        if ok:
            passed += 1
        else:
            failed += 1
        detail = "" if ok else f"  rc={rc} err={(err or out).strip()[:120]}"
        print(f"[{mark}] {name:<26}{detail}")

    # Optional live daemon RPC smoke check (ping, state, get_history)
    try:
        with socket.create_connection(("127.0.0.1", args.daemon_port), timeout=1.0) as s:
            s.settimeout(2.0)
            for method in ("ping", "state", "get_history"):
                s.sendall((json.dumps({"id": method, "method": method, "params": {}}) + "\n").encode())
                line = s.recv(65536).decode().strip()
                ok = bool(json.loads(line).get("ok"))
                print(f"[{'PASS' if ok else 'FAIL'}] daemon.{method:<19}")
                passed += int(ok)
                failed += int(not ok)
    except OSError:
        print("[SKIP] daemon.tcp (offline)")

    tmp_png.unlink(missing_ok=True)
    print(f"\nsummary: {passed} passed, {failed} failed")
    return 1 if failed else 0


if __name__ == "__main__":
    raise SystemExit(main())
