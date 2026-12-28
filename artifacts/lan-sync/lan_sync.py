#!/usr/bin/env python3
"""LAN Sync: stdlib-only cross-platform Wi-Fi / hotspot device sync for Vayu."""
import argparse
import hashlib
import hmac
import http.client
import ipaddress
import json
import os
import pathlib
import platform
import re
import secrets
import shutil
import signal
import socket
import subprocess
import sys
import threading
import time
import urllib.parse
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

DEFAULT_PORT = 47777
STATE_DIR = pathlib.Path(os.environ.get("VAYU_LAN_SYNC_DIR") or (pathlib.Path.home() / ".local/state/vayu/lan-sync"))
CFG_PATH = STATE_DIR / "config.json"
PEERS_PATH = STATE_DIR / "peers.json"
PID_PATH = STATE_DIR / "daemon.pid"
LOG_PATH = STATE_DIR / "daemon.log"

RING_STOP = threading.Event()
NONCE_LOCK = threading.Lock()
PEERS_LOCK = threading.Lock()
SEEN_NONCES: dict[str, float] = {}
LAST_CLIP_HASH = ""
LAST_NOTIF_IDS: set[str] = set()
SHUTDOWN = threading.Event()


def detect_os() -> str:
    if os.environ.get("TERMUX_VERSION") or "ANDROID_ROOT" in os.environ:
        return "android"
    sys_name = platform.system().lower()
    if "windows" in sys_name:
        return "windows"
    return "linux"


def default_save_dir() -> str:
    os_k = detect_os()
    if os_k == "android":
        st = pathlib.Path.home() / "storage/downloads/lan-sync"
        return str(st if (pathlib.Path.home() / "storage/downloads").exists() else pathlib.Path.home() / "Downloads/lan-sync")
    return str(pathlib.Path.home() / "Downloads/lan-sync")


def default_config() -> dict:
    return {
        "device_id": secrets.token_hex(8),
        "device_name": socket.gethostname() or "vayu-device",
        "port": DEFAULT_PORT,
        "daemon_mode": True,
        "wake_lock": True,
        "auto_reconnect": True,
        "heartbeat_sec": 5,
        "discovery_mode": "auto",  # auto | broadcast | gateway | manual
        "manual_peers": [],
        "security": {
            "require_pairing": True,
            "pin_ttl_sec": 180,
            "current_pin": "",
            "pin_expires_at": 0,
        },
        "clipboard": {
            "auto_send": False,  # opt-in (Android 10+ restricts background reads)
            "auto_receive": True,
            "poll_ms": 1500,
            "max_chars": 65536,
            "filter": "all",  # all | text | urls
        },
        "files": {
            "save_dir": default_save_dir(),
            "auto_accept": True,
            "overwrite": "rename",  # rename | overwrite | skip
            "max_mb": 2048,
            "verify_sha256": True,
        },
        "ring": {
            "duration_sec": 10,
            "volume_pct": 100,
            "vibrate": True,
            "sound_path": "",
        },
        "media": {
            "vol_step": 10,
        },
        "notify": {
            "mirror_out": False,  # opt-in
            "show_incoming": True,
            "poll_sec": 4,
            "max_len": 240,
            "exclude_apps": [],
        },
    }


def deep_merge(base: dict, patch: dict) -> dict:
    out = dict(base)
    for k, v in patch.items():
        if isinstance(v, dict) and isinstance(out.get(k), dict):
            out[k] = deep_merge(out[k], v)
        else:
            out[k] = v
    return out


def ensure_state() -> None:
    STATE_DIR.mkdir(parents=True, exist_ok=True)


def load_config() -> dict:
    ensure_state()
    base = default_config()
    if CFG_PATH.is_file():
        try:
            saved = json.loads(CFG_PATH.read_text("utf-8"))
            if isinstance(saved, dict):
                return deep_merge(base, saved)
        except Exception:
            pass
    save_config(base)
    return base


def save_config(cfg: dict) -> dict:
    ensure_state()
    tmp = CFG_PATH.with_suffix(".tmp")
    tmp.write_text(json.dumps(cfg, indent=2), "utf-8")
    os.chmod(tmp, 0o600) if detect_os() != "windows" else None
    tmp.replace(CFG_PATH)
    return cfg


def load_peers() -> dict:
    ensure_state()
    if PEERS_PATH.is_file():
        try:
            data = json.loads(PEERS_PATH.read_text("utf-8"))
            if isinstance(data, dict):
                return data
        except Exception:
            pass
    return {}


def save_peers(peers: dict) -> None:
    with PEERS_LOCK:
        ensure_state()
        tmp = PEERS_PATH.with_suffix(".tmp")
        tmp.write_text(json.dumps(peers, indent=2), "utf-8")
        os.chmod(tmp, 0o600) if detect_os() != "windows" else None
        tmp.replace(PEERS_PATH)


def update_peer_state(pid: str, status: str, online: bool, latency_ms: int | None = None, new_ip: str | None = None) -> None:
    peers = load_peers()
    p = peers.get(pid)
    if not p:
        return
    p["status"] = status
    p["online"] = online
    if online:
        p["last_seen"] = int(time.time())
    if latency_ms is not None:
        p["latency_ms"] = latency_ms
    if new_ip:
        p["ip"] = new_ip
    save_peers(peers)


def sha256_bytes(data: bytes) -> str:
    return hashlib.sha256(data).hexdigest()


def sign_req(secret: str, method: str, path: str, ts: str, nonce: str, body_hash: str) -> str:
    msg = f"{method}\n{path}\n{ts}\n{nonce}\n{body_hash}".encode("utf-8")
    return hmac.new(secret.encode("utf-8"), msg, hashlib.sha256).hexdigest()


def verify_hmac(cfg: dict, peers: dict, headers, method: str, path: str, body_hash: str) -> tuple[bool, str]:
    if not cfg["security"].get("require_pairing", True):
        return True, "open"
    pid = headers.get("X-Peer-Id", "").strip()
    ts = headers.get("X-Ts", "").strip()
    nonce = headers.get("X-Nonce", "").strip()
    sig = headers.get("X-Sig", "").strip()
    if not (pid and ts and nonce and sig):
        return False, "missing auth headers"
    peer = peers.get(pid)
    if not peer or not peer.get("secret"):
        return False, "unpaired peer"
    try:
        ts_f = float(ts)
    except ValueError:
        return False, "bad timestamp"
    now = time.time()
    if abs(now - ts_f) > 60:
        return False, "expired timestamp"
    with NONCE_LOCK:
        cutoff = now - 90
        stale = [k for k, t in SEEN_NONCES.items() if t < cutoff]
        for k in stale:
            SEEN_NONCES.pop(k, None)
        if nonce in SEEN_NONCES:
            return False, "replayed nonce"
        SEEN_NONCES[nonce] = now
    expected = sign_req(peer["secret"], method, path, ts, nonce, body_hash)
    if not hmac.compare_digest(expected, sig):
        return False, "bad signature"
    return True, pid


def safe_filename(name: str) -> str:
    base = pathlib.PurePosixPath(name.replace("\\", "/")).name
    clean = re.sub(r'[\x00-\x1f<>:"/\\|?*]', "_", base).strip(" .")
    return clean[:180] or f"file-{int(time.time())}"


def resolve_dest(save_dir: pathlib.Path, fname: str, mode: str) -> pathlib.Path | None:
    save_dir.mkdir(parents=True, exist_ok=True)
    dest = save_dir / safe_filename(fname)
    if not dest.exists() or mode == "overwrite":
        return dest
    if mode == "skip":
        return None
    stem, suffix = dest.stem, dest.suffix
    for i in range(1, 1000):
        cand = save_dir / f"{stem}_{i}{suffix}"
        if not cand.exists():
            return cand
    return save_dir / f"{stem}_{int(time.time())}{suffix}"


def _run(cmd: list[str], timeout: float = 5.0, input_text: str | None = None) -> tuple[int, str]:
    try:
        p = subprocess.run(
            cmd,
            input=input_text,
            text=True,
            capture_output=True,
            timeout=timeout,
            check=False,
        )
        return p.returncode, (p.stdout or "").strip()
    except Exception:
        return 1, ""


def _has(bin_name: str) -> bool:
    return shutil.which(bin_name) is not None


# ---------- Cross-platform OS adapters ----------

def get_clipboard() -> str:
    os_k = detect_os()
    if os_k == "android":
        rc, out = _run(["termux-clipboard-get"], 4.0)
        return out if rc == 0 else ""
    if os_k == "windows":
        _, out = _run(["powershell", "-NoProfile", "-Command", "Get-Clipboard -Raw"], 5.0)
        return out
    if os.environ.get("WAYLAND_DISPLAY") and _has("wl-paste"):
        rc, out = _run(["wl-paste", "-n"], 3.0)
        return out if rc == 0 else ""
    if _has("xclip"):
        rc, out = _run(["xclip", "-o", "-selection", "clipboard"], 3.0)
        return out if rc == 0 else ""
    return ""


def set_clipboard(text: str) -> bool:
    global LAST_CLIP_HASH
    LAST_CLIP_HASH = sha256_bytes(text.encode("utf-8"))
    os_k = detect_os()
    if os_k == "android":
        rc, _ = _run(["termux-clipboard-set"], 4.0, input_text=text)
        return rc == 0
    if os_k == "windows":
        rc, _ = _run(
            ["powershell", "-NoProfile", "-Command", "[Console]::In.ReadToEnd() | Set-Clipboard"],
            5.0,
            input_text=text,
        )
        return rc == 0
    if os.environ.get("WAYLAND_DISPLAY") and _has("wl-copy"):
        rc, _ = _run(["wl-copy"], 3.0, input_text=text)
        return rc == 0
    if _has("xclip"):
        rc, _ = _run(["xclip", "-selection", "clipboard"], 3.0, input_text=text)
        return rc == 0
    return False


def show_notification(title: str, body: str, max_len: int = 240) -> bool:
    t = (title or "LAN Sync")[:80]
    b = (body or "")[:max_len]
    os_k = detect_os()
    if os_k == "android":
        rc, _ = _run(["termux-notification", "--title", t, "--content", b, "--priority", "high"], 4.0)
        return rc == 0
    if os_k == "windows":
        ps = (
            "[Windows.UI.Notifications.ToastNotificationManager,Windows.UI.Notifications,ContentType=WindowsRuntime]|Out-Null;"
            f"$x=[Windows.UI.Notifications.ToastNotificationManager]::GetTemplateContent('ToastText02');"
            f"$n=$x.GetElementsByTagName('text');$n.Item(0).AppendChild($x.CreateTextNode({json.dumps(t)}))|Out-Null;"
            f"$n.Item(1).AppendChild($x.CreateTextNode({json.dumps(b)}))|Out-Null;"
            "[Windows.UI.Notifications.ToastNotificationManager]::CreateToastNotifier('Vayu').Show([Windows.UI.Notifications.ToastNotification]::new($x))"
        )
        rc, _ = _run(["powershell", "-NoProfile", "-Command", ps], 6.0)
        return rc == 0
    if _has("notify-send"):
        rc, _ = _run(["notify-send", "-a", "LAN Sync", t, b], 4.0)
        return rc == 0
    return False


def list_notifications() -> list[dict]:
    if detect_os() == "android" and _has("termux-notification-list"):
        rc, out = _run(["termux-notification-list"], 4.0)
        if rc == 0 and out:
            try:
                rows = json.loads(out)
                return [
                    {
                        "id": str(r.get("id", "")) + ":" + str(r.get("packageName", "")),
                        "app": str(r.get("packageName", "")),
                        "title": str(r.get("title", "")),
                        "body": str(r.get("content", "")),
                    }
                    for r in rows[:25]
                ]
            except Exception:
                pass
    return []


def media_control(cmd: str, vol_step: int = 10) -> bool:
    os_k = detect_os()
    step = max(1, min(30, int(vol_step)))
    if os_k == "android":
        if cmd in ("vol_up", "vol_down", "mute") and _has("termux-volume"):
            if cmd == "mute":
                return _run(["termux-volume", "music", "0"], 3.0)[0] == 0
            _, out = _run(["termux-volume"], 3.0)
            try:
                cur = next((int(x["volume"]) for x in json.loads(out) if x.get("stream") == "music"), 7)
                mx = next((int(x["max_volume"]) for x in json.loads(out) if x.get("stream") == "music"), 15)
                delta = max(1, round(mx * step / 100))
                nv = max(0, min(mx, cur + (delta if cmd == "vol_up" else -delta)))
                return _run(["termux-volume", "music", str(nv)], 3.0)[0] == 0
            except Exception:
                pass
        key_map = {"play_pause": "85", "next": "87", "prev": "88", "vol_up": "24", "vol_down": "25", "mute": "164"}
        if cmd in key_map:
            if _has("adb"):
                if _run(["adb", "-s", "127.0.0.1:5555", "shell", "input", "keyevent", key_map[cmd]], 3.0)[0] == 0:
                    return True
            if cmd == "play_pause" and _has("termux-media-player"):
                return _run(["termux-media-player", "play"], 3.0)[0] == 0
        return False
    if os_k == "windows":
        vk = {"play_pause": 0xB3, "next": 0xB0, "prev": 0xB1, "vol_up": 0xAF, "vol_down": 0xAE, "mute": 0xAD}.get(cmd)
        if vk is None:
            return False
        ps = f"$w=New-Object -ComObject WScript.Shell;$w.SendKeys([char]{vk})"
        return _run(["powershell", "-NoProfile", "-Command", ps], 4.0)[0] == 0
    if cmd in ("play_pause", "next", "prev") and _has("playerctl"):
        arg = {"play_pause": "play-pause", "next": "next", "prev": "previous"}[cmd]
        return _run(["playerctl", arg], 3.0)[0] == 0
    if _has("wpctl"):
        if cmd == "vol_up":
            return _run(["wpctl", "set-volume", "@DEFAULT_AUDIO_SINK@", f"{step}%+"], 3.0)[0] == 0
        if cmd == "vol_down":
            return _run(["wpctl", "set-volume", "@DEFAULT_AUDIO_SINK@", f"{step}%-"], 3.0)[0] == 0
        if cmd == "mute":
            return _run(["wpctl", "set-mute", "@DEFAULT_AUDIO_SINK@", "toggle"], 3.0)[0] == 0
    return False


def _ring_worker(duration_sec: int, volume_pct: int, vibrate: bool, sound_path: str) -> None:
    RING_STOP.clear()
    deadline = time.time() + max(1, min(60, int(duration_sec)))
    os_k = detect_os()
    if os_k == "android" and _has("termux-volume"):
        lvl = max(1, min(15, round(15 * max(0, min(100, int(volume_pct))) / 100)))
        _run(["termux-volume", "alarm", str(lvl)], 3.0)
    sound = sound_path if (sound_path and pathlib.Path(sound_path).is_file()) else ""
    while time.time() < deadline and not RING_STOP.is_set():
        if os_k == "android":
            if vibrate and _has("termux-vibrate"):
                _run(["termux-vibrate", "-d", "700", "-f"], 2.0)
            if sound and _has("termux-media-player"):
                _run(["termux-media-player", "play", sound], 2.0)
            elif _has("termux-tts-speak"):
                _run(["termux-tts-speak", "Ring!"], 3.0)
        elif os_k == "windows":
            _run(["powershell", "-NoProfile", "-Command", "[console]::beep(1200,500)"], 2.0)
        else:
            if sound and _has("pw-play"):
                _run(["pw-play", sound], 3.0)
            elif _has("pw-play") and pathlib.Path("/usr/share/sounds/freedesktop/stereo/alarm-clock-elapsed.oga").is_file():
                _run(["pw-play", "/usr/share/sounds/freedesktop/stereo/alarm-clock-elapsed.oga"], 3.0)
            elif _has("paplay") and pathlib.Path("/usr/share/sounds/freedesktop/stereo/alarm-clock-elapsed.oga").is_file():
                _run(["paplay", "/usr/share/sounds/freedesktop/stereo/alarm-clock-elapsed.oga"], 3.0)
            else:
                sys.stdout.write("\a")
                sys.stdout.flush()
        time.sleep(0.7)
    if os_k == "android" and _has("termux-media-player"):
        _run(["termux-media-player", "stop"], 2.0)


def start_ring(cfg: dict, duration_sec: int | None = None) -> None:
    rcfg = cfg["ring"]
    dur = int(duration_sec if duration_sec is not None else rcfg.get("duration_sec", 10))
    t = threading.Thread(
        target=_ring_worker,
        args=(dur, rcfg.get("volume_pct", 100), rcfg.get("vibrate", True), rcfg.get("sound_path", "")),
        daemon=True,
    )
    t.start()


# ---------- Discovery (Wi-Fi + Android/Windows hotspot) ----------

def local_ips_and_broadcasts() -> tuple[set[str], set[str]]:
    ips, bcasts = set(), {"255.255.255.255"}
    try:
        s = socket.socket(socket.AF_INET, socket.SOCK_DGRAM)
        s.connect(("8.8.8.8", 80))
        ips.add(s.getsockname()[0])
        s.close()
    except Exception:
        pass
    try:
        for info in socket.getaddrinfo(socket.gethostname(), None, socket.AF_INET):
            ip = info[4][0]
            if not ip.startswith("127."):
                ips.add(ip)
    except Exception:
        pass
    for ip in list(ips):
        try:
            net = ipaddress.IPv4Network(f"{ip}/24", strict=False)
            bcasts.add(str(net.broadcast_address))
        except Exception:
            pass
    return ips, bcasts


def candidate_gateway_and_neighbor_ips(cfg: dict) -> set[str]:
    found: set[str] = set()
    mode = cfg.get("discovery_mode", "auto")
    if mode in ("auto", "gateway"):
        if detect_os() == "windows":
            _, out = _run(["powershell", "-NoProfile", "-Command", "(Get-NetRoute -DestinationPrefix 0.0.0.0/0).NextHop"], 3.0)
            for ln in out.splitlines():
                if re.match(r"^\d+\.\d+\.\d+\.\d+$", ln.strip()):
                    found.add(ln.strip())
        else:
            for cmd in (["ip", "route", "show", "default"], ["ip", "neigh", "show"]):
                _, out = _run(cmd, 2.0)
                for m in re.findall(r"\b(\d{1,3}(?:\.\d{1,3}){3})\b", out):
                    if not m.startswith("127.") and m != "0.0.0.0":
                        found.add(m)
            arp = pathlib.Path("/proc/net/arp")
            if arp.is_file():
                for ln in arp.read_text("utf-8", errors="ignore").splitlines()[1:]:
                    parts = ln.split()
                    if parts and re.match(r"^\d+\.\d+\.\d+\.\d+$", parts[0]):
                        found.add(parts[0])
    for ip in cfg.get("manual_peers", []):
        if isinstance(ip, str) and ip.strip():
            found.add(ip.strip())
    for p in load_peers().values():
        if p.get("ip"):
            found.add(p["ip"])
    return found


def http_ping(ip: str, port: int, timeout: float = 0.6) -> dict | None:
    try:
        conn = http.client.HTTPConnection(ip, port, timeout=timeout)
        conn.request("GET", "/v1/ping")
        resp = conn.getresponse()
        body = resp.read(8192)
        conn.close()
        if resp.status == 200:
            data = json.loads(body.decode("utf-8"))
            data["ip"] = ip
            return data
    except Exception:
        pass
    return None


def scan_peers(cfg: dict) -> list[dict]:
    port = int(cfg.get("port", DEFAULT_PORT))
    my_id = cfg["device_id"]
    my_ips, bcasts = local_ips_and_broadcasts()
    found: dict[str, dict] = {}
    mode = cfg.get("discovery_mode", "auto")

    if mode in ("auto", "broadcast"):
        try:
            sock = socket.socket(socket.AF_INET, socket.SOCK_DGRAM)
            sock.setsockopt(socket.SOL_SOCKET, socket.SO_BROADCAST, 1)
            sock.settimeout(0.25)
            probe = json.dumps({"v": 1, "t": "probe", "id": my_id, "name": cfg["device_name"], "port": port, "os": detect_os()}).encode()
            for b in bcasts:
                try:
                    sock.sendto(probe, (b, port))
                except Exception:
                    pass
            end = time.time() + 0.6
            while time.time() < end:
                try:
                    data, addr = sock.recvfrom(2048)
                    msg = json.loads(data.decode("utf-8"))
                    if msg.get("id") and msg.get("id") != my_id:
                        msg["ip"] = addr[0]
                        found[msg["id"]] = msg
                except TimeoutError:
                    continue
                except Exception:
                    continue
            sock.close()
        except Exception:
            pass

    cands = [ip for ip in candidate_gateway_and_neighbor_ips(cfg) if ip not in my_ips]
    lock = threading.Lock()

    def probe_ip(ip: str) -> None:
        res = http_ping(ip, port, 0.55)
        if res and res.get("id") and res["id"] != my_id:
            with lock:
                found[res["id"]] = res

    threads = [threading.Thread(target=probe_ip, args=(ip,), daemon=True) for ip in cands[:32]]
    for t in threads:
        t.start()
    for t in threads:
        t.join(timeout=0.9)

    paired = load_peers()
    out = []
    for pid, info in found.items():
        is_paired = pid in paired
        if is_paired and paired[pid].get("ip") != info["ip"]:
            paired[pid]["ip"] = info["ip"]
            paired[pid]["name"] = info.get("name", paired[pid].get("name", pid))
            save_peers(paired)
        out.append({
            "id": pid,
            "name": info.get("name", pid),
            "ip": info["ip"],
            "port": info.get("port", port),
            "os": info.get("os", "unknown"),
            "paired": is_paired,
            "online": True,
        })
    for pid, p in paired.items():
        if pid not in found:
            out.append({
                "id": pid,
                "name": p.get("name", pid),
                "ip": p.get("ip", ""),
                "port": p.get("port", port),
                "os": p.get("os", "unknown"),
                "paired": True,
                "online": False,
            })
    return out


# ---------- Signed HTTP client ----------

def resolve_peer(target: str, cfg: dict) -> tuple[str, int, str | None]:
    peers = load_peers()
    t = (target or "").strip()
    if t in peers:
        p = peers[t]
        return p["ip"], int(p.get("port", cfg["port"])), p.get("secret")
    for p in peers.values():
        p_port = int(p.get("port", cfg["port"]))
        if t in (p.get("ip"), f"{p.get('ip')}:{p_port}") or p.get("name", "").lower() == t.lower():
            return p["ip"], p_port, p.get("secret")
    if ":" in t:
        host, p_str = t.rsplit(":", 1)
        return host, int(p_str), None
    return t, int(cfg["port"]), None


def send_signed(ip: str, port: int, method: str, path: str, body: bytes, cfg: dict, secret: str | None, extra_headers: dict | None = None, timeout: float = 10.0) -> tuple[int, dict]:
    bhash = sha256_bytes(body)
    ts = f"{time.time():.3f}"
    nonce = secrets.token_hex(12)
    hdrs = {"Content-Length": str(len(body)), "X-Peer-Id": cfg["device_id"], "X-Ts": ts, "X-Nonce": nonce}
    if secret:
        hdrs["X-Sig"] = sign_req(secret, method, path, ts, nonce, bhash)
    if extra_headers:
        hdrs.update(extra_headers)
    conn = http.client.HTTPConnection(ip, port, timeout=timeout)
    conn.request(method, path, body=body, headers=hdrs)
    resp = conn.getresponse()
    raw = resp.read()
    conn.close()
    try:
        return resp.status, json.loads(raw.decode("utf-8"))
    except Exception:
        return resp.status, {"raw": raw.decode("utf-8", errors="ignore")[:300]}


# ---------- Daemon HTTP + UDP server ----------

class SyncHandler(BaseHTTPRequestHandler):
    def log_message(self, fmt: str, *args) -> None:
        return

    def _json(self, code: int, data: dict) -> None:
        raw = json.dumps(data).encode("utf-8")
        self.send_response(code)
        self.send_header("Content-Type", "application/json")
        self.send_header("Content-Length", str(len(raw)))
        self.end_headers()
        self.wfile.write(raw)

    def do_GET(self) -> None:
        cfg = load_config()
        if self.path == "/v1/ping":
            return self._json(200, {
                "ok": True,
                "id": cfg["device_id"],
                "name": cfg["device_name"],
                "os": detect_os(),
                "port": cfg["port"],
                "pairing": bool(cfg["security"].get("current_pin") and time.time() < cfg["security"].get("pin_expires_at", 0)),
            })
        if self.path == "/v1/heartbeat":
            ok, who = verify_hmac(cfg, load_peers(), self.headers, "GET", self.path, sha256_bytes(b""))
            if not ok:
                return self._json(401, {"ok": False, "error": who, "code": "key_mismatch"})
            if who != "open":
                update_peer_state(who, "connected", True, new_ip=self.client_address[0])
            return self._json(200, {
                "ok": True,
                "id": cfg["device_id"],
                "name": cfg["device_name"],
                "os": detect_os(),
                "port": cfg["port"],
                "ts": int(time.time()),
            })
        if self.path == "/v1/clipboard":
            ok, err = verify_hmac(cfg, load_peers(), self.headers, "GET", self.path, sha256_bytes(b""))
            if not ok:
                return self._json(401, {"ok": False, "error": err})
            return self._json(200, {"ok": True, "text": get_clipboard()[: cfg["clipboard"]["max_chars"]]})
        return self._json(404, {"ok": False, "error": "not found"})

    def do_POST(self) -> None:
        cfg = load_config()
        length = int(self.headers.get("Content-Length", "0") or 0)
        if self.path == "/v1/pair":
            body = self.rfile.read(min(length, 8192))
            data = json.loads(body.decode("utf-8") or "{}")
            sec = cfg["security"]
            if not sec.get("current_pin") or time.time() > sec.get("pin_expires_at", 0):
                return self._json(403, {"ok": False, "error": "no active PIN"})
            if not hmac.compare_digest(str(data.get("pin", "")).strip(), str(sec["current_pin"])):
                return self._json(403, {"ok": False, "error": "invalid PIN"})
            pid = str(data.get("id", "")).strip()
            if not pid:
                return self._json(400, {"ok": False, "error": "missing peer id"})
            shared = secrets.token_hex(32)
            peers = load_peers()
            peers[pid] = {
                "id": pid,
                "name": str(data.get("name", pid))[:64],
                "ip": self.client_address[0],
                "port": int(data.get("port", DEFAULT_PORT)),
                "os": str(data.get("os", "unknown"))[:16],
                "secret": shared,
                "status": "connected",
                "online": True,
                "last_seen": int(time.time()),
            }
            save_peers(peers)
            cfg["security"]["current_pin"] = ""
            cfg["security"]["pin_expires_at"] = 0
            save_config(cfg)
            return self._json(200, {"ok": True, "id": cfg["device_id"], "name": cfg["device_name"], "os": detect_os(), "secret": shared})

        if self.path == "/v1/files":
            max_bytes = int(cfg["files"].get("max_mb", 2048)) * 1024 * 1024
            if length > max_bytes:
                return self._json(413, {"ok": False, "error": "file exceeds max_mb"})
            fhash = self.headers.get("X-Sha256", "").strip().lower()
            ok, err = verify_hmac(cfg, load_peers(), self.headers, "POST", self.path, fhash)
            if not ok:
                return self._json(401, {"ok": False, "error": err})
            if not cfg["files"].get("auto_accept", True):
                return self._json(403, {"ok": False, "error": "file receiving disabled"})
            fname = urllib.parse.unquote(self.headers.get("X-Filename", "upload.bin"))
            dest = resolve_dest(pathlib.Path(cfg["files"]["save_dir"]), fname, cfg["files"].get("overwrite", "rename"))
            if dest is None:
                return self._json(200, {"ok": True, "skipped": True})
            h = hashlib.sha256()
            rem = length
            tmp = dest.with_suffix(dest.suffix + ".part")
            with open(tmp, "wb") as fp:
                while rem > 0:
                    chunk = self.rfile.read(min(rem, 65536))
                    if not chunk:
                        break
                    h.update(chunk)
                    fp.write(chunk)
                    rem -= len(chunk)
            digest = h.hexdigest()
            if cfg["files"].get("verify_sha256", True) and fhash and digest != fhash:
                tmp.unlink(missing_ok=True)
                return self._json(400, {"ok": False, "error": "sha256 mismatch"})
            tmp.replace(dest)
            show_notification("File received", dest.name)
            return self._json(200, {"ok": True, "path": str(dest), "sha256": digest})

        body = self.rfile.read(min(length, 2 * 1024 * 1024))
        ok, err = verify_hmac(cfg, load_peers(), self.headers, "POST", self.path, sha256_bytes(body))
        if not ok:
            return self._json(401, {"ok": False, "error": err})
        data = json.loads(body.decode("utf-8") or "{}")

        if self.path == "/v1/revoke":
            sender = self.headers.get("X-Peer-Id", "").strip()
            peers = load_peers()
            removed = peers.pop(sender, None) is not None
            if removed:
                save_peers(peers)
            return self._json(200, {"ok": True, "revoked": removed})

        if self.path == "/v1/clipboard":
            if not cfg["clipboard"].get("auto_receive", True):
                return self._json(403, {"ok": False, "error": "clipboard receive disabled"})
            text = str(data.get("text", ""))[: int(cfg["clipboard"].get("max_chars", 65536))]
            if data.get("origin") == cfg["device_id"]:
                return self._json(200, {"ok": True, "ignored": True})
            set_clipboard(text)
            return self._json(200, {"ok": True, "chars": len(text)})

        if self.path == "/v1/action":
            act = data.get("action")
            if act == "ring":
                start_ring(cfg, data.get("duration_sec"))
                return self._json(200, {"ok": True, "action": "ring"})
            if act == "ring_stop":
                RING_STOP.set()
                return self._json(200, {"ok": True, "action": "ring_stop"})
            if act == "media":
                done = media_control(str(data.get("cmd", "play_pause")), int(cfg["media"].get("vol_step", 10)))
                return self._json(200, {"ok": done, "action": "media"})
            if act == "notify":
                if not cfg["notify"].get("show_incoming", True):
                    return self._json(200, {"ok": True, "ignored": True})
                done = show_notification(str(data.get("title", "LAN Sync")), str(data.get("body", "")), int(cfg["notify"].get("max_len", 240)))
                return self._json(200, {"ok": done, "action": "notify"})
            return self._json(400, {"ok": False, "error": "unknown action"})
        return self._json(404, {"ok": False, "error": "not found"})


def udp_responder(cfg: dict) -> None:
    port = int(cfg.get("port", DEFAULT_PORT))
    try:
        sock = socket.socket(socket.AF_INET, socket.SOCK_DGRAM)
        sock.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEADDR, 1)
        sock.bind(("0.0.0.0", port))
        sock.settimeout(1.0)
    except Exception:
        return
    while not SHUTDOWN.is_set():
        try:
            data, addr = sock.recvfrom(2048)
            msg = json.loads(data.decode("utf-8"))
            if msg.get("t") == "probe" and msg.get("id") != cfg["device_id"]:
                reply = json.dumps({"v": 1, "t": "here", "id": cfg["device_id"], "name": cfg["device_name"], "port": port, "os": detect_os()}).encode()
                sock.sendto(reply, addr)
        except socket.timeout:
            continue
        except Exception:
            continue
    sock.close()


def background_watcher() -> None:
    global LAST_CLIP_HASH, LAST_NOTIF_IDS
    while not SHUTDOWN.is_set():
        cfg = load_config()
        peers = load_peers()
        if peers and cfg["clipboard"].get("auto_send", False):
            txt = get_clipboard()
            if txt:
                filt = cfg["clipboard"].get("filter", "all")
                ok_f = filt != "urls" or bool(re.match(r"^https?://\S+$", txt.strip()))
                h = sha256_bytes(txt.encode("utf-8"))
                if ok_f and h != LAST_CLIP_HASH and len(txt) <= int(cfg["clipboard"].get("max_chars", 65536)):
                    LAST_CLIP_HASH = h
                    body = json.dumps({"origin": cfg["device_id"], "text": txt, "sha256": h}).encode()
                    for p in list(peers.values()):
                        try:
                            send_signed(p["ip"], int(p["port"]), "POST", "/v1/clipboard", body, cfg, p.get("secret"), timeout=2.5)
                        except Exception:
                            pass
        if peers and cfg["notify"].get("mirror_out", False):
            excl = {x.lower() for x in cfg["notify"].get("exclude_apps", [])}
            for n in list_notifications():
                if n["id"] in LAST_NOTIF_IDS or n["app"].lower() in excl:
                    continue
                LAST_NOTIF_IDS.add(n["id"])
                body = json.dumps({"action": "notify", "title": n["title"] or n["app"], "body": n["body"]}).encode()
                for p in list(peers.values()):
                    try:
                        send_signed(p["ip"], int(p["port"]), "POST", "/v1/action", body, cfg, p.get("secret"), timeout=2.0)
                    except Exception:
                        pass
            if len(LAST_NOTIF_IDS) > 200:
                LAST_NOTIF_IDS = set(list(LAST_NOTIF_IDS)[-100:])
        time.sleep(max(0.5, float(cfg["clipboard"].get("poll_ms", 1500)) / 1000.0))


def is_daemon_running() -> tuple[bool, int | None]:
    if not PID_PATH.is_file():
        return False, None
    try:
        pid = int(PID_PATH.read_text("utf-8").strip())
        if pid <= 0:
            return False, None
        os.kill(pid, 0)
        return True, pid
    except Exception:
        PID_PATH.unlink(missing_ok=True)
        return False, None


class FastHTTPServer(ThreadingHTTPServer):
    allow_reuse_address = True

    def server_bind(self) -> None:
        # Skip HTTPServer's socket.getfqdn("0.0.0.0") reverse-DNS lookup (5s stall).
        import socketserver
        socketserver.TCPServer.server_bind(self)
        self.server_name = "0.0.0.0"
        self.server_port = self.server_address[1]


def peer_keepalive_loop() -> None:
    """Keep all paired peers connected persistently until manual revoke or key mismatch."""
    cycle = 0
    while not SHUTDOWN.is_set():
        cfg = load_config()
        peers = load_peers()
        cycle += 1
        any_offline = False

        def check_peer(pid: str, p: dict) -> None:
            nonlocal any_offline
            if p.get("status") == "key_mismatch":
                return
            t0 = time.monotonic()
            try:
                code, res = send_signed(
                    p["ip"], int(p.get("port", cfg["port"])), "GET", "/v1/heartbeat", b"", cfg, p.get("secret"), timeout=2.5
                )
                ms = int((time.monotonic() - t0) * 1000)
                if code == 200 and res.get("ok"):
                    update_peer_state(pid, "connected", True, latency_ms=ms)
                elif code == 401:
                    update_peer_state(pid, "key_mismatch", False)
                else:
                    any_offline = True
                    update_peer_state(pid, "offline", False)
            except Exception:
                any_offline = True
                update_peer_state(pid, "offline", False)

        threads = [threading.Thread(target=check_peer, args=(pid, p), daemon=True) for pid, p in list(peers.items())]
        for t in threads:
            t.start()
        for t in threads:
            t.join(timeout=3.0)

        # Auto-rediscover DHCP/hotspot IP changes for offline paired peers.
        if any_offline and cfg.get("auto_reconnect", True) and cycle % 3 == 0:
            try:
                scan_peers(cfg)
            except Exception:
                pass
        SHUTDOWN.wait(max(2.0, float(cfg.get("heartbeat_sec", 5))))


def resolve_targets(target: str, cfg: dict) -> list[dict]:
    peers = load_peers()
    raw = (target or "").strip()
    if raw.lower() == "all":
        return [p for p in peers.values() if p.get("status") != "key_mismatch"]
    out_list = []
    for part in [x.strip() for x in raw.split(",") if x.strip()]:
        if part in peers:
            out_list.append(peers[part])
            continue
        matched = False
        for p in peers.values():
            p_port = int(p.get("port", cfg["port"]))
            if part in (p.get("ip"), f"{p.get('ip')}:{p_port}") or p.get("name", "").lower() == part.lower():
                out_list.append(p)
                matched = True
                break
        if not matched:
            ip, port, secret = resolve_peer(part, cfg)
            out_list.append({"id": part, "name": part, "ip": ip, "port": port, "secret": secret})
    return out_list


def run_server() -> None:
    cfg = load_config()
    ensure_state()
    PID_PATH.write_text(str(os.getpid()), "utf-8")
    if detect_os() == "android" and cfg.get("wake_lock", True) and _has("termux-wake-lock"):
        _run(["termux-wake-lock"], 2.0)
    srv = FastHTTPServer(("0.0.0.0", int(cfg["port"])), SyncHandler)
    srv.timeout = 0.5
    threading.Thread(target=udp_responder, args=(cfg,), daemon=True).start()
    threading.Thread(target=background_watcher, daemon=True).start()
    threading.Thread(target=peer_keepalive_loop, daemon=True).start()

    def _stop(_sig, _frm):
        SHUTDOWN.set()
        RING_STOP.set()
        threading.Thread(target=srv.shutdown, daemon=True).start()

    signal.signal(signal.SIGTERM, _stop)
    signal.signal(signal.SIGINT, _stop)
    try:
        srv.serve_forever()
    finally:
        PID_PATH.unlink(missing_ok=True)
        if detect_os() == "android" and _has("termux-wake-unlock"):
            _run(["termux-wake-unlock"], 2.0)


def out(obj: dict) -> None:
    print(json.dumps(obj))


def main() -> None:
    ap = argparse.ArgumentParser()
    sub = ap.add_subparsers(dest="op", required=True)
    sub.add_parser("status")
    sub.add_parser("scan")
    sub.add_parser("peers")
    sub.add_parser("daemon-start")
    sub.add_parser("daemon-stop")
    sub.add_parser("serve")
    sub.add_parser("config-get")
    p_cs = sub.add_parser("config-set")
    p_cs.add_argument("--json", required=True)
    sub.add_parser("pin-new")
    p_pair = sub.add_parser("pair")
    p_pair.add_argument("--peer", required=True)
    p_pair.add_argument("--pin", required=True)
    p_unp = sub.add_parser("unpair")
    p_unp.add_argument("--peer", required=True)
    p_cl = sub.add_parser("clip-send")
    p_cl.add_argument("--peer", required=True)
    p_cl.add_argument("--text", default="")
    p_cp = sub.add_parser("clip-pull")
    p_cp.add_argument("--peer", required=True)
    p_fs = sub.add_parser("file-send")
    p_fs.add_argument("--peer", required=True)
    p_fs.add_argument("--file", required=True)
    p_rg = sub.add_parser("ring")
    p_rg.add_argument("--peer", required=True)
    p_rg.add_argument("--duration", default="10")
    p_rs = sub.add_parser("ring-stop")
    p_rs.add_argument("--peer", required=True)
    p_md = sub.add_parser("media")
    p_md.add_argument("--peer", required=True)
    p_md.add_argument("--cmd", default="play_pause")
    p_nt = sub.add_parser("notify")
    p_nt.add_argument("--peer", required=True)
    p_nt.add_argument("--title", default="Vayu")
    p_nt.add_argument("--body", default="")
    args = ap.parse_args()

    cfg = load_config()
    op = args.op
    if op == "serve":
        return run_server()
    if op == "status":
        running, pid = is_daemon_running()
        ips, _ = local_ips_and_broadcasts()
        sec = cfg["security"]
        pin_ok = bool(sec.get("current_pin") and time.time() < sec.get("pin_expires_at", 0))
        return out({
            "ok": True,
            "running": running,
            "pid": pid,
            "os": detect_os(),
            "device_id": cfg["device_id"],
            "device_name": cfg["device_name"],
            "port": cfg["port"],
            "ips": sorted(ips),
            "pin": sec["current_pin"] if pin_ok else "",
            "pin_expires_in": max(0, int(sec.get("pin_expires_at", 0) - time.time())) if pin_ok else 0,
            "paired_count": len(load_peers()),
            "config": cfg,
        })
    if op == "config-get":
        return out({"ok": True, "config": cfg})
    if op == "config-set":
        patch = json.loads(args.json)
        cfg = save_config(deep_merge(cfg, patch))
        if not cfg.get("daemon_mode", True):
            running, pid = is_daemon_running()
            if running and pid:
                try:
                    os.kill(pid, signal.SIGTERM)
                except Exception:
                    pass
        return out({"ok": True, "config": cfg})
    if op == "daemon-start":
        running, pid = is_daemon_running()
        if running:
            return out({"ok": True, "running": True, "pid": pid, "already": True})
        cfg["daemon_mode"] = True
        save_config(cfg)
        ensure_state()
        log_fp = open(LOG_PATH, "ab")
        kw = {"stdout": log_fp, "stderr": log_fp, "stdin": subprocess.DEVNULL}
        if detect_os() == "windows":
            kw["creationflags"] = 0x00000008 | 0x00000200
        else:
            kw["start_new_session"] = True
        proc = subprocess.Popen([sys.executable, __file__, "serve"], **kw)
        time.sleep(0.35)
        ok, npid = is_daemon_running()
        return out({"ok": ok, "running": ok, "pid": npid or proc.pid})
    if op == "daemon-stop":
        cfg["daemon_mode"] = False
        save_config(cfg)
        running, pid = is_daemon_running()
        if running and pid:
            try:
                os.kill(pid, signal.SIGTERM)
            except Exception:
                pass
            time.sleep(0.25)
        PID_PATH.unlink(missing_ok=True)
        return out({"ok": True, "running": False, "was_running": running})
    if op == "pin-new":
        pin = f"{secrets.randbelow(900000) + 100000}"
        cfg["security"]["current_pin"] = pin
        cfg["security"]["pin_expires_at"] = time.time() + int(cfg["security"].get("pin_ttl_sec", 180))
        save_config(cfg)
        return out({"ok": True, "pin": pin, "expires_in": int(cfg["security"].get("pin_ttl_sec", 180))})
    if op == "scan":
        return out({"ok": True, "peers": scan_peers(cfg)})
    if op == "peers":
        # Strip shared secrets before returning peer metadata to UI.
        rows = [{k: v for k, v in p.items() if k != "secret"} for p in load_peers().values()]
        return out({"ok": True, "peers": rows})
    if op == "pair":
        ip, port, _ = resolve_peer(args.peer, cfg)
        body = json.dumps({"pin": args.pin.strip(), "id": cfg["device_id"], "name": cfg["device_name"], "port": cfg["port"], "os": detect_os()}).encode()
        code, res = send_signed(ip, port, "POST", "/v1/pair", body, cfg, None, timeout=6.0)
        if code == 200 and res.get("ok") and res.get("secret"):
            peers = load_peers()
            peers[res["id"]] = {
                "id": res["id"],
                "name": res.get("name", ip),
                "ip": ip,
                "port": port,
                "os": res.get("os", "unknown"),
                "secret": res["secret"],
                "status": "connected",
                "online": True,
                "last_seen": int(time.time()),
            }
            save_peers(peers)
        return out({"ok": code == 200 and bool(res.get("ok")), "code": code, "result": res})
    if op == "unpair":
        peers = load_peers()
        targets_rm = [k for k, v in peers.items() if k == args.peer or v.get("ip") == args.peer or v.get("name") == args.peer]
        for k in targets_rm:
            p = peers.pop(k)
            if p.get("ip") and p.get("secret"):
                try:
                    send_signed(p["ip"], int(p.get("port", cfg["port"])), "POST", "/v1/revoke", b"{}", cfg, p["secret"], timeout=1.5)
                except Exception:
                    pass
        save_peers(peers)
        return out({"ok": True, "removed": len(targets_rm) > 0, "count": len(targets_rm)})

    if op == "clip-pull":
        ip, port, secret = resolve_peer(args.peer, cfg)
        code, res = send_signed(ip, port, "GET", "/v1/clipboard", b"", cfg, secret)
        if code == 401 and args.peer in load_peers():
            update_peer_state(args.peer, "key_mismatch", False)
        if code == 200 and res.get("ok") and "text" in res:
            set_clipboard(res["text"])
        return out({"ok": code == 200 and bool(res.get("ok")), "code": code, "result": res})

    targets = resolve_targets(args.peer, cfg)
    if not targets:
        return out({"ok": False, "error": "no connected peers", "results": []})

    def send_one_file(p: dict, fp: pathlib.Path, digest: str, size: int) -> dict:
        ip, port, secret = p["ip"], int(p.get("port", cfg["port"])), p.get("secret")
        try:
            ts = f"{time.time():.3f}"
            nonce = secrets.token_hex(12)
            conn = http.client.HTTPConnection(ip, port, timeout=120.0)
            conn.putrequest("POST", "/v1/files")
            conn.putheader("Content-Length", str(size))
            conn.putheader("Content-Type", "application/octet-stream")
            conn.putheader("X-Filename", urllib.parse.quote(fp.name))
            conn.putheader("X-Sha256", digest)
            conn.putheader("X-Peer-Id", cfg["device_id"])
            conn.putheader("X-Ts", ts)
            conn.putheader("X-Nonce", nonce)
            if secret:
                conn.putheader("X-Sig", sign_req(secret, "POST", "/v1/files", ts, nonce, digest))
            conn.endheaders()
            with fp.open("rb") as rf:
                while chunk := rf.read(65536):
                    conn.send(chunk)
            resp = conn.getresponse()
            raw = resp.read()
            conn.close()
            try:
                res = json.loads(raw.decode("utf-8"))
            except ValueError:
                res = {"raw": raw.decode("utf-8", errors="ignore")[:300]}
            if resp.status == 401 and p.get("id") in load_peers():
                update_peer_state(p["id"], "key_mismatch", False)
            return {"id": p.get("id"), "name": p.get("name"), "ok": resp.status == 200 and bool(res.get("ok")), "code": resp.status, "result": res}
        except Exception as e:
            if p.get("id") in load_peers():
                update_peer_state(p["id"], "offline", False)
            return {"id": p.get("id"), "name": p.get("name"), "ok": False, "error": str(e)}

    if op == "clip-send":
        text = args.text if args.text else get_clipboard()
        body = json.dumps({"origin": cfg["device_id"], "text": text, "sha256": sha256_bytes(text.encode())}).encode()
        results = []
        for p in targets:
            try:
                code, res = send_signed(p["ip"], int(p.get("port", cfg["port"])), "POST", "/v1/clipboard", body, cfg, p.get("secret"))
                if code == 401 and p.get("id") in load_peers():
                    update_peer_state(p["id"], "key_mismatch", False)
                results.append({"id": p.get("id"), "name": p.get("name"), "ok": code == 200 and bool(res.get("ok")), "code": code, "result": res})
            except Exception as e:
                results.append({"id": p.get("id"), "name": p.get("name"), "ok": False, "error": str(e)})
        ok_n = sum(1 for r in results if r["ok"])
        return out({"ok": ok_n > 0, "ok_count": ok_n, "count": len(results), "results": results, "result": results[0].get("result") if len(results) == 1 else None})

    if op == "file-send":
        fp = pathlib.Path(args.file)
        if not fp.is_file():
            return out({"ok": False, "error": f"file not found: {args.file}"})
        h = hashlib.sha256()
        with fp.open("rb") as rf:
            while chunk := rf.read(65536):
                h.update(chunk)
        digest = h.hexdigest()
        size = fp.stat().st_size
        results = [send_one_file(p, fp, digest, size) for p in targets]
        ok_n = sum(1 for r in results if r["ok"])
        return out({"ok": ok_n > 0, "ok_count": ok_n, "count": len(results), "results": results, "result": results[0].get("result") if len(results) == 1 else None})

    if op in ("ring", "ring-stop", "media", "notify"):
        payload = {"action": op.replace("-", "_")}
        if op == "ring":
            payload["duration_sec"] = int(args.duration)
        elif op == "media":
            payload["cmd"] = args.cmd
        elif op == "notify":
            payload["title"] = args.title
            payload["body"] = args.body
        body = json.dumps(payload).encode()
        results = []
        for p in targets:
            try:
                code, res = send_signed(p["ip"], int(p.get("port", cfg["port"])), "POST", "/v1/action", body, cfg, p.get("secret"))
                if code == 401 and p.get("id") in load_peers():
                    update_peer_state(p["id"], "key_mismatch", False)
                results.append({"id": p.get("id"), "name": p.get("name"), "ok": code == 200 and bool(res.get("ok")), "code": code, "result": res})
            except Exception as e:
                results.append({"id": p.get("id"), "name": p.get("name"), "ok": False, "error": str(e)})
        ok_n = sum(1 for r in results if r["ok"])
        return out({"ok": ok_n > 0, "ok_count": ok_n, "count": len(results), "results": results, "result": results[0].get("result") if len(results) == 1 else None})


if __name__ == "__main__":
    main()
