//! System info, non-blocking readiness probes, autostart toggle, app config patcher,
//! and redacted config diagnostics export (`get_system_info`, `check_readiness`,
//! `get_app_config`/`set_app_config`, `get_autostart`/`set_autostart`, `export_config`).

use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use serde_json::{Value, json};
use vayu_core::config::{Config, WarmMode, env_file_path};
use vayu_core::{Result, VayuError};

/// Run an external probe with a strict timeout so `vayu.sock` never stalls.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
fn run_probe_timeout(bin: &str, args: &[&str], timeout_ms: u64) -> Option<String> {
    let mut child = Command::new(bin)
        .args(args)
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    let deadline = Instant::now() + Duration::from_millis(timeout_ms);
    loop {
        match child.try_wait() {
            Ok(Some(status)) => {
                let out = child.wait_with_output().ok()?;
                if status.success() {
                    return Some(String::from_utf8_lossy(&out.stdout).trim().to_string());
                }
                return None;
            }
            Ok(None) if Instant::now() < deadline => {
                std::thread::sleep(Duration::from_millis(12));
            }
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return None;
            }
        }
    }
}

#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
fn bin_exists(bin: &str) -> bool {
    let Some(path_var) = std::env::var_os("PATH") else {
        return false;
    };
    for dir in std::env::split_paths(&path_var) {
        let cand = dir.join(bin);
        if cand.is_file() {
            return true;
        }
        #[cfg(target_os = "windows")]
        if dir.join(format!("{bin}.exe")).is_file() {
            return true;
        }
    }
    false
}

fn check_row(id: &str, label: &str, ok: bool, detail: impl Into<String>, fix_hint: impl Into<String>) -> Value {
    json!({
        "id": id,
        "label": label,
        "ok": ok,
        "detail": detail.into(),
        "fix_hint": fix_hint.into(),
    })
}

/// Platform-gated readiness checks designed to run inside `spawn_blocking`.
pub fn probe_readiness(_cfg: &Config) -> Value {
    let mut checks = Vec::new();

    #[cfg(target_os = "linux")]
    {
        for (id, label, bin, hint) in [
            ("grim", "Screen capture (grim)", "grim", "sudo pacman -S grim"),
            ("ydotool", "Pointer control (ydotool)", "ydotool", "sudo pacman -S ydotool"),
            ("wtype", "Wayland typing (wtype)", "wtype", "sudo pacman -S wtype"),
            ("tesseract", "OCR engine (tesseract)", "tesseract", "sudo pacman -S tesseract"),
            ("pipewire", "Audio capture (pw-record)", "pw-record", "Install pipewire"),
        ] {
            let ok = bin_exists(bin);
            let detail = if ok { format!("{bin} found in PATH") } else { format!("{bin} not installed") };
            checks.push(check_row(id, label, ok, detail, if ok { "" } else { hint }));
        }
        let sherpa_ok = bin_exists("sherpa-onnx-offline")
            || bin_exists("sherpa-onnx-offline-tts")
            || vayu_core::env::venv_has_module("sherpa_onnx");
        checks.push(check_row(
            "sherpa",
            "Local voice (sherpa-onnx)",
            sherpa_ok,
            if sherpa_ok { "sherpa-onnx runtime ready" } else { "sherpa-onnx not installed" },
            if sherpa_ok { "" } else { "Install via Settings → Setup & Models" },
        ));
        let ollama_ok = bin_exists("ollama")
            && run_probe_timeout("ollama", &["--version"], 500).is_some();
        checks.push(check_row(
            "ollama",
            "Local Ollama CLI",
            ollama_ok,
            if ollama_ok { "ollama ready" } else { "ollama not found or timed out" },
            if ollama_ok { "" } else { "Install Ollama or skip local LLM voice" },
        ));
        let sock = std::env::var_os("XDG_RUNTIME_DIR")
            .map(std::path::PathBuf::from)
            .unwrap_or_else(std::env::temp_dir)
            .join("vayu.sock");
        checks.push(check_row(
            "socket",
            "Daemon Unix socket",
            sock.exists(),
            sock.display().to_string(),
            if sock.exists() { "" } else { "Restart vayu.service" },
        ));
    }

    #[cfg(not(target_os = "linux"))]
    {
        checks.push(check_row(
            "platform_capture",
            "Native screen capture",
            true,
            format!("{} backend active", std::env::consts::OS),
            "",
        ));
        checks.push(check_row(
            "ollama",
            "Local Ollama CLI",
            bin_exists("ollama"),
            if bin_exists("ollama") { "ollama found in PATH" } else { "ollama not found" },
            if bin_exists("ollama") { "" } else { "Install Ollama if using local models" },
        ));
    }

    let gem_set = vayu_core::config::api_key_status("GEMINI_API_KEY") != "missing"
        || vayu_core::config::api_key_status("VAYU_LIVE_API_KEY") != "missing";
    checks.push(check_row(
        "gemini_key",
        "Gemini Live API key",
        gem_set,
        if gem_set { "configured" } else { "not set" },
        if gem_set { "" } else { "Add in Settings → API keys" },
    ));

    let passed = checks.iter().filter(|c| c["ok"].as_bool().unwrap_or(false)).count();
    json!({
        "checks": checks,
        "passed": passed,
        "total": checks.len(),
        "platform": std::env::consts::OS,
    })
}

pub fn system_info_json(cfg: &Config, platform_name: &str) -> Value {
    let sessions_count = crate::sessions::list_sessions(None).len();
    let storage = crate::artifacts::artifact_storage_stats();
    let artifacts_bytes = storage.get("total_bytes").and_then(Value::as_u64).unwrap_or(0);
    let features: Vec<&str> = vec![
        #[cfg(feature = "live-ws")]
        "live-ws",
    ];
    let cpu_cores = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(1);
    let cpu = probe_cpu_name();
    let gpu = probe_gpu_name();
    json!({
        "version": env!("CARGO_PKG_VERSION"),
        "os": std::env::consts::OS,
        "arch": std::env::consts::ARCH,
        "platform": platform_name,
        "cpu": cpu,
        "cpu_cores": cpu_cores,
        "gpu": gpu,
        "features": features,
        "config_path": Config::default_path().display().to_string(),
        "env_path": env_file_path().display().to_string(),
        "sessions_count": sessions_count,
        "artifacts_bytes": artifacts_bytes,
        "autostart": get_autostart_json(),
        "gate_mode": cfg.gate.mode,
        "action_speed": cfg.execution.action_speed,
        "full_screen_observe": cfg.observe.full_screen,
    })
}

fn probe_cpu_name() -> String {
    #[cfg(target_os = "linux")]
    if let Ok(raw) = std::fs::read_to_string("/proc/cpuinfo") {
        for line in raw.lines() {
            if let Some(rest) = line.strip_prefix("model name")
                && let Some((_, val)) = rest.split_once(':')
            {
                let v = val.trim();
                if !v.is_empty() {
                    return v.to_string();
                }
            }
        }
    }
    format!("{} CPU", std::env::consts::ARCH)
}

fn probe_gpu_name() -> String {
    #[cfg(target_os = "linux")]
    if let Some(out) = run_probe_timeout("sh", &["-c", "lspci 2>/dev/null | grep -iE 'vga|3d|display' | head -n 1"], 600) {
        let trimmed = out.split_once(": ").map(|(_, r)| r).unwrap_or(&out).trim();
        if !trimmed.is_empty() {
            return trimmed.to_string();
        }
    }
    "Unknown GPU".to_string()
}

#[cfg(target_os = "linux")]
pub fn get_autostart_json() -> Value {
    let out = run_probe_timeout("systemctl", &["--user", "is-enabled", "vayu.service"], 500);
    let enabled = out.as_deref().is_some_and(|s| s == "enabled" || s == "enabled-runtime");
    let state = out.unwrap_or_else(|| "disabled".into());
    json!({ "supported": true, "enabled": enabled, "state": state, "unit": "vayu.service" })
}

#[cfg(not(target_os = "linux"))]
pub fn get_autostart_json() -> Value {
    json!({ "supported": false, "enabled": false, "state": "unsupported", "hint": "Use OS startup settings on this platform" })
}

#[cfg(target_os = "linux")]
pub fn set_autostart(enabled: bool) -> Result<Value> {
    let verb = if enabled { "enable" } else { "disable" };
    let out = Command::new("systemctl")
        .args(["--user", verb, "vayu.service"])
        .output()
        .map_err(|e| VayuError::Runtime(format!("systemctl failed: {e}")))?;
    if !out.status.success() {
        let err = String::from_utf8_lossy(&out.stderr).trim().to_string();
        return Err(VayuError::Runtime(format!("systemctl --user {verb} vayu.service failed: {err}")));
    }
    Ok(get_autostart_json())
}

#[cfg(not(target_os = "linux"))]
pub fn set_autostart(_enabled: bool) -> Result<Value> {
    Ok(get_autostart_json())
}

pub fn app_config_json(cfg: &Config) -> Value {
    json!({
        "gate": {
            "mode": cfg.gate.mode,
            "strict_exit": cfg.gate.strict_exit,
            "prompt_timeout_sec": cfg.gate.prompt_timeout_sec,
            "patterns": cfg.gate.patterns,
            "deny_apps": cfg.gate.deny_apps,
        },
        "execution": {
            "action_speed": cfg.execution.action_speed,
        },
        "observe": {
            "full_screen": cfg.observe.full_screen,
        },
        "warm": {
            "omp": cfg.warm.omp,
            "codex": cfg.warm.codex,
            "opencode": cfg.warm.opencode,
            "claude": cfg.warm.claude,
            "ptts": cfg.warm.ptts,
            "perception": cfg.warm.perception,
        },
    })
}

fn parse_warm(v: &Value) -> Option<WarmMode> {
    match v.as_str()?.trim().to_ascii_lowercase().as_str() {
        "warm" => Some(WarmMode::Warm),
        "lazy" => Some(WarmMode::Lazy),
        "off" => Some(WarmMode::Off),
        _ => None,
    }
}

pub fn apply_app_config_patch(cfg: &mut Config, params: &Value) -> Result<()> {
    if let Some(g) = params.get("gate").and_then(Value::as_object) {
        if let Some(mode) = g.get("mode").and_then(Value::as_str) {
            let m = mode.trim().to_ascii_lowercase();
            if !matches!(m.as_str(), "smart" | "strict" | "off") {
                return Err(VayuError::InvalidArgs(format!("unsupported gate.mode '{m}' (use smart, strict, or off)")));
            }
            cfg.gate.mode = m;
        }
        if let Some(v) = g.get("strict_exit").and_then(Value::as_bool) {
            cfg.gate.strict_exit = v;
        }
        if let Some(v) = g.get("prompt_timeout_sec").and_then(Value::as_u64) {
            cfg.gate.prompt_timeout_sec = v.clamp(5, 300);
        }
    }
    if let Some(ex) = params.get("execution").and_then(Value::as_object)
        && let Some(speed) = ex.get("action_speed").and_then(Value::as_str)
    {
        let s = speed.trim().to_ascii_lowercase();
        if !matches!(s.as_str(), "fast" | "normal" | "safe") {
            return Err(VayuError::InvalidArgs(format!("unsupported execution.action_speed '{s}'")));
        }
        cfg.execution.action_speed = s;
    }
    if let Some(obs) = params.get("observe").and_then(Value::as_object)
        && let Some(fs) = obs.get("full_screen").and_then(Value::as_bool)
    {
        cfg.observe.full_screen = fs;
    }
    if let Some(w) = params.get("warm").and_then(Value::as_object) {
        if let Some(v) = w.get("omp").and_then(parse_warm) { cfg.warm.omp = v; }
        if let Some(v) = w.get("codex").and_then(parse_warm) { cfg.warm.codex = v; }
        if let Some(v) = w.get("opencode").and_then(parse_warm) { cfg.warm.opencode = v; }
        if let Some(v) = w.get("claude").and_then(parse_warm) { cfg.warm.claude = v; }
        if let Some(v) = w.get("ptts").and_then(parse_warm) { cfg.warm.ptts = v; }
        if let Some(v) = w.get("perception").and_then(parse_warm) { cfg.warm.perception = v; }
    }
    Ok(())
}

/// Export a redacted diagnostics/config snapshot with all secrets stripped.
pub fn export_redacted_config_json(cfg: &Config) -> Value {
    let mut val = serde_json::to_value(cfg).unwrap_or_else(|_| json!({}));
    redact_secrets(&mut val);
    let keys = json!({
        "GEMINI_API_KEY": vayu_core::config::api_key_status("GEMINI_API_KEY"),
        "VAYU_LIVE_API_KEY": vayu_core::config::api_key_status("VAYU_LIVE_API_KEY"),
        "OPENAI_API_KEY": vayu_core::config::api_key_status("OPENAI_API_KEY"),
        "SARVAM_API_KEY": vayu_core::config::api_key_status("SARVAM_API_KEY"),
    });
    json!({
        "version": env!("CARGO_PKG_VERSION"),
        "os": std::env::consts::OS,
        "arch": std::env::consts::ARCH,
        "config": val,
        "api_keys": keys,
    })
}

fn redact_secrets(v: &mut Value) {
    match v {
        Value::Object(map) => {
            for (k, val) in map.iter_mut() {
                let lk = k.to_ascii_lowercase();
                if lk.contains("token") || lk.contains("secret") || lk.contains("api_key") || lk.contains("password") {
                    if matches!(val, Value::String(s) if !s.is_empty()) {
                        *val = Value::String("[REDACTED]".into());
                    }
                } else {
                    redact_secrets(val);
                }
            }
        }
        Value::Array(arr) => {
            for item in arr.iter_mut() {
                redact_secrets(item);
            }
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn export_redacts_tokens_and_secrets() {
        let mut cfg = Config::default();
        cfg.daemon.auth_token = "super-secret-token-123".into();
        let out = export_redacted_config_json(&cfg);
        let serialized = serde_json::to_string(&out).unwrap();
        assert!(!serialized.contains("super-secret-token-123"));
        assert!(serialized.contains("[REDACTED]"));
    }

    #[test]
    fn app_config_patch_validates_modes() {
        let mut cfg = Config::default();
        apply_app_config_patch(
            &mut cfg,
            &json!({
                "gate": { "mode": "strict", "strict_exit": true, "prompt_timeout_sec": 45 },
                "execution": { "action_speed": "safe" },
                "observe": { "full_screen": true },
                "warm": { "codex": "warm" }
            }),
        )
        .unwrap();
        assert_eq!(cfg.gate.mode, "strict");
        assert!(cfg.gate.strict_exit);
        assert_eq!(cfg.gate.prompt_timeout_sec, 45);
        assert_eq!(cfg.execution.action_speed, "safe");
        assert!(cfg.observe.full_screen);
        assert_eq!(cfg.warm.codex, WarmMode::Warm);

        let err = apply_app_config_patch(&mut cfg, &json!({ "gate": { "mode": "yolo" } }));
        assert!(err.is_err());
    }
}
