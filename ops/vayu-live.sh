#!/usr/bin/env bash
# Start/stop/status both the Vayu daemon (Unix + optional allowlisted TCP) and Rune HUD overlay.
set -euo pipefail
CMD="${1:-status}"
TCP="${VAYU_TCP:-127.0.0.1:7878}"
UI_PID_FILE="${XDG_STATE_HOME:-$HOME/.local/state}/vayu/ui.pid"

case "$CMD" in
  start)
    if ! vayu daemon status 2>/dev/null | grep -q "running: true"; then
      nohup vayu daemon start --tcp "$TCP" >/tmp/vayu-daemon.log 2>&1 &
      sleep 0.5
    fi
    if [[ ! -f "$UI_PID_FILE" ]] || ! kill -0 "$(cat "$UI_PID_FILE")" 2>/dev/null; then
      mkdir -p "$(dirname "$UI_PID_FILE")"
      nohup vayu-ui >/tmp/vayu-ui.log 2>&1 &
      echo "$!" > "$UI_PID_FILE"
    fi
    vayu status
    ;;
  stop)
    if [[ -f "$UI_PID_FILE" ]]; then
      kill "$(cat "$UI_PID_FILE")" 2>/dev/null || true
      rm -f "$UI_PID_FILE"
    fi
    vayu daemon stop
    ;;
  restart)
    "$0" stop
    "$0" start
    ;;
  status)
    vayu status
    if [[ -f "$UI_PID_FILE" ]] && kill -0 "$(cat "$UI_PID_FILE")" 2>/dev/null; then
      echo "hud_ui: running (pid $(cat "$UI_PID_FILE"))"
    else
      echo "hud_ui: stopped"
    fi
    ;;
  *)
    echo "usage: $0 {start|stop|restart|status}" >&2
    exit 2
    ;;
esac
