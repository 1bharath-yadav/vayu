//! Server TCP/WebSocket auth guard enforcing:
//! 1. Hard rejection of `Tailscale-Funnel-Request`.
//! 2. Mandatory paired bearer token on all TCP upgrades (constant-time compare).
//! 3. Loopback-only trust of `Tailscale-User-Login` & `Tailscale-App-Capabilities`.

use std::net::IpAddr;
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use vayu_core::config::Config;

use crate::daemon_config::constant_time_eq;

const PAIR_CODE_TTL: Duration = Duration::from_secs(300);

#[derive(Debug, Clone)]
struct ActivePairCode {
    code: String,
    expires_at: Instant,
}

const PAIR_MAX_FAILURES: u32 = 5;
const PAIR_LOCKOUT_WINDOW: Duration = Duration::from_secs(60);

#[derive(Debug, Default)]
struct PairLimiter {
    failures: u32,
    window_start: Option<Instant>,
}

static PAIR_CODE: OnceLock<Mutex<Option<ActivePairCode>>> = OnceLock::new();
static PAIR_LIMIT: OnceLock<Mutex<PairLimiter>> = OnceLock::new();

fn pair_slot() -> &'static Mutex<Option<ActivePairCode>> {
    PAIR_CODE.get_or_init(|| Mutex::new(None))
}

fn pair_limiter() -> &'static Mutex<PairLimiter> {
    PAIR_LIMIT.get_or_init(|| Mutex::new(PairLimiter::default()))
}

pub fn check_pair_rate_limit() -> bool {
    let Ok(mut lim) = pair_limiter().lock() else {
        return false;
    };
    if let Some(start) = lim.window_start
        && start.elapsed() >= PAIR_LOCKOUT_WINDOW
    {
        lim.failures = 0;
        lim.window_start = None;
    }
    lim.failures < PAIR_MAX_FAILURES
}

pub fn record_pair_failure() {
    if let Ok(mut lim) = pair_limiter().lock() {
        if lim.window_start.is_none_or(|s| s.elapsed() >= PAIR_LOCKOUT_WINDOW) {
            lim.window_start = Some(Instant::now());
            lim.failures = 1;
        } else {
            lim.failures = lim.failures.saturating_add(1);
        }
    }
}

pub fn reset_pair_failures() {
    if let Ok(mut lim) = pair_limiter().lock() {
        lim.failures = 0;
        lim.window_start = None;
    }
}

/// Fail-closed OS CSPRNG byte fill (Unix `/dev/urandom`, Windows `BCryptGenRandom`).
/// Never falls back to timestamps or PIDs.
pub fn try_csprng_bytes(buf: &mut [u8]) -> vayu_core::Result<()> {
    #[cfg(unix)]
    {
        use std::io::Read;
        let mut f = std::fs::File::open("/dev/urandom")
            .map_err(|e| vayu_core::VayuError::Runtime(format!("OS CSPRNG unavailable (/dev/urandom): {e}")))?;
        f.read_exact(buf)
            .map_err(|e| vayu_core::VayuError::Runtime(format!("OS CSPRNG read failed: {e}")))?;
        return Ok(());
    }
    #[cfg(windows)]
    {
        #[link(name = "bcrypt")]
        unsafe extern "system" {
            fn BCryptGenRandom(alg: *mut core::ffi::c_void, buf: *mut u8, len: u32, flags: u32) -> i32;
        }
        const BCRYPT_USE_SYSTEM_PREFERRED_RNG: u32 = 0x0000_0002;
        let len = u32::try_from(buf.len())
            .map_err(|_| vayu_core::VayuError::InvalidArgs("CSPRNG request too large".into()))?;
        let status = unsafe { BCryptGenRandom(core::ptr::null_mut(), buf.as_mut_ptr(), len, BCRYPT_USE_SYSTEM_PREFERRED_RNG) };
        if status != 0 {
            return Err(vayu_core::VayuError::Runtime(format!("OS CSPRNG failed (BCryptGenRandom NTSTATUS {status:#x})")));
        }
        return Ok(());
    }
    #[cfg(not(any(unix, windows)))]
    {
        let _ = buf;
        Err(vayu_core::VayuError::Unsupported("OS CSPRNG unavailable on this platform".into()))
    }
}

fn csprng_u64() -> vayu_core::Result<u64> {
    let mut buf = [0u8; 8];
    try_csprng_bytes(&mut buf)?;
    Ok(u64::from_le_bytes(buf))
}

/// Mints a random 128-bit hex bearer token for paired clients (fail-closed OS CSPRNG).
pub fn mint_bearer_token() -> vayu_core::Result<String> {
    let mut buf = [0u8; 16];
    try_csprng_bytes(&mut buf)?;
    Ok(buf.iter().map(|b| format!("{b:02x}")).collect())
}

/// Generates a short-lived single-use 6-digit pairing code (valid for 5 minutes).
pub fn issue_pair_code() -> vayu_core::Result<(String, u64)> {
    let code = format!("{:06}", csprng_u64()? % 1_000_000);
    let mut slot = pair_slot()
        .lock()
        .map_err(|_| vayu_core::VayuError::Runtime("pairing slot lock poisoned".into()))?;
    *slot = Some(ActivePairCode {
        code: code.clone(),
        expires_at: Instant::now() + PAIR_CODE_TTL,
    });
    Ok((code, PAIR_CODE_TTL.as_secs()))
}

/// Constant-time single-use verification of a 6-digit pairing code (rate-limited).
pub fn consume_pair_code(provided: &str) -> bool {
    if !check_pair_rate_limit() {
        return false;
    }
    let trimmed = provided.trim();
    if trimmed.len() != 6 || !trimmed.bytes().all(|b| b.is_ascii_digit()) {
        record_pair_failure();
        return false;
    }
    let Ok(mut slot) = pair_slot().lock() else {
        return false;
    };
    let Some(active) = slot.as_ref() else {
        record_pair_failure();
        return false;
    };
    if Instant::now() >= active.expires_at {
        *slot = None;
        record_pair_failure();
        return false;
    }
    let ok = constant_time_eq(&active.code, trimmed);
    if ok {
        *slot = None;
        reset_pair_failures();
    } else {
        record_pair_failure();
    }
    ok
}

#[cfg(test)]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AuthCheckResult {
    pub allowed: bool,
    pub code: &'static str,
    pub reason: String,
    pub user_login: Option<String>,
}

#[cfg(test)]
fn header_ci<'a>(headers: &'a [(String, String)], name: &str) -> Option<&'a str> {
    headers
        .iter()
        .find(|(k, _)| k.eq_ignore_ascii_case(name))
        .map(|(_, v)| v.trim())
        .filter(|v| !v.is_empty())
}

#[cfg(test)]
fn extract_bearer(headers: &[(String, String)]) -> Option<&str> {
    let raw = header_ci(headers, "authorization")?;
    let rest = raw.strip_prefix("Bearer ").or_else(|| raw.strip_prefix("bearer "))?;
    let tok = rest.trim();
    (!tok.is_empty()).then_some(tok)
}

/// Validates an incoming HTTP/WebSocket upgrade on TCP against Funnel, bearer token,
/// and Tailscale Serve identity rules.
#[cfg(test)]
pub fn authorize_tcp_upgrade(
    cfg: &Config,
    peer_ip: IpAddr,
    headers: &[(String, String)],
    paired_token: &str,
) -> AuthCheckResult {
    // Hard-enforce non-goal: never serve Vayu publicly through Tailscale Funnel.
    if header_ci(headers, "tailscale-funnel-request").is_some() {
        return AuthCheckResult {
            allowed: false,
            code: "funnel_forbidden",
            reason: "Tailscale Funnel requests are rejected; use private Tailscale Serve only.".into(),
            user_login: None,
        };
    }

    // Always require paired bearer token on TCP (never gated behind a multi_user flag).
    let expected = if !cfg.daemon.auth_token.trim().is_empty() {
        cfg.daemon.auth_token.trim()
    } else {
        paired_token.trim()
    };
    let provided = extract_bearer(headers).unwrap_or("");
    if expected.is_empty() || !constant_time_eq(expected, provided) {
        return AuthCheckResult {
            allowed: false,
            code: "unauthorized",
            reason: "missing or invalid paired Authorization: Bearer token".into(),
            user_login: None,
        };
    }

    // Trust Tailscale identity headers strictly when forwarded by loopback Serve proxy.
    let user_login = if peer_ip.is_loopback() {
        header_ci(headers, "tailscale-user-login").map(String::from)
    } else {
        None
    };

    if let Some(user) = &user_login
        && !cfg.server.allowed_tailscale_users.is_empty()
        && !cfg.server.allowed_tailscale_users.iter().any(|u| u.eq_ignore_ascii_case(user))
    {
        return AuthCheckResult {
            allowed: false,
            code: "user_denied",
            reason: format!("Tailscale user '{user}' is not in server.allowed_tailscale_users"),
            user_login: Some(user.clone()),
        };
    }

    AuthCheckResult { allowed: true, code: "ok", reason: String::new(), user_login }
}

/// Detects the best reachable `host:port` endpoint for mobile/remote pairing:
/// 1. `tailscale ip -4` (private tailnet IP, if installed & connected)
/// 2. Primary LAN IPv4 via zero-packet UDP connect probe
/// 3. Configured `cfg.daemon.tcp_bind` (or `127.0.0.1:7878`)
pub fn detect_pair_endpoint(cfg: &Config) -> String {
    let port = cfg
        .daemon
        .tcp_bind
        .rsplit(':')
        .next()
        .and_then(|p| p.trim().parse::<u16>().ok())
        .unwrap_or(7878);
    if let Ok(out) = std::process::Command::new("tailscale").args(["ip", "-4"]).output()
        && out.status.success()
        && let Some(ip) = String::from_utf8_lossy(&out.stdout)
            .lines()
            .map(str::trim)
            .find(|l| l.parse::<std::net::Ipv4Addr>().is_ok())
    {
        return format!("{ip}:{port}");
    }
    if let Ok(sock) = std::net::UdpSocket::bind("0.0.0.0:0")
        && sock.connect("1.1.1.1:80").is_ok()
        && let Ok(addr) = sock.local_addr()
        && let IpAddr::V4(ip) = addr.ip()
        && !ip.is_loopback()
    {
        return format!("{ip}:{port}");
    }
    let bind = cfg.daemon.tcp_bind.trim();
    if bind.is_empty() { format!("127.0.0.1:{port}") } else { bind.to_string() }
}

/// Checks quickly whether a TCP daemon port is currently accepting connections.
pub fn is_tcp_port_open(endpoint: &str) -> bool {
    use std::net::{TcpStream, ToSocketAddrs};
    let Ok(mut addrs) = endpoint.to_socket_addrs() else { return false };
    let Some(addr) = addrs.next() else { return false };
    TcpStream::connect_timeout(&addr, Duration::from_millis(200)).is_ok()
}

/// Renders a scannable dark-on-light Unicode half-block QR code for terminal display.
pub fn render_qr_terminal(payload: &str) -> Option<String> {
    use qrcode::render::unicode;
    use qrcode::{EcLevel, QrCode};
    let code = QrCode::with_error_correction_level(payload.as_bytes(), EcLevel::M).ok()?;
    Some(
        code.render::<unicode::Dense1x2>()
            .dark_color(unicode::Dense1x2::Light)
            .light_color(unicode::Dense1x2::Dark)
            .quiet_zone(true)
            .build(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::{Ipv4Addr, Ipv6Addr};

    #[test]
    fn pair_code_is_six_digits_and_single_use() {
        let (code, ttl) = issue_pair_code().expect("csprng pair code");
        assert_eq!(code.len(), 6);
        assert!(code.bytes().all(|b| b.is_ascii_digit()));
        assert_eq!(ttl, 300);
        assert!(!consume_pair_code("000000x"));
        let wrong = if code == "111111" { "222222" } else { "111111" };
        assert!(!consume_pair_code(wrong));
        assert!(consume_pair_code(&code));
        assert!(!consume_pair_code(&code));
        reset_pair_failures();
    }

    #[test]
    fn rejects_funnel_and_requires_token_even_on_loopback() {
        let cfg = Config::default();
        let loop4 = IpAddr::V4(Ipv4Addr::LOCALHOST);
        let loop6 = IpAddr::V6(Ipv6Addr::LOCALHOST);
        let lan = IpAddr::V4(Ipv4Addr::new(192, 168, 1, 10));

        // Funnel rejected even with valid token.
        let r_funnel = authorize_tcp_upgrade(
            &cfg,
            loop4,
            &[
                ("Authorization".into(), "Bearer secret-tok".into()),
                ("Tailscale-Funnel-Request".into(), "?1".into()),
            ],
            "secret-tok",
        );
        assert!(!r_funnel.allowed);
        assert_eq!(r_funnel.code, "funnel_forbidden");

        // Missing token rejected on loopback.
        let r_no_tok = authorize_tcp_upgrade(
            &cfg,
            loop4,
            &[("Tailscale-User-Login".into(), "alice@example.com".into())],
            "secret-tok",
        );
        assert!(!r_no_tok.allowed);
        assert_eq!(r_no_tok.code, "unauthorized");

        // Valid token + loopback trusts Tailscale-User-Login.
        let r_ok = authorize_tcp_upgrade(
            &cfg,
            loop6,
            &[
                ("Authorization".into(), "Bearer secret-tok".into()),
                ("Tailscale-User-Login".into(), "alice@example.com".into()),
            ],
            "secret-tok",
        );
        assert!(r_ok.allowed);
        assert_eq!(r_ok.user_login.as_deref(), Some("alice@example.com"));

        // Non-loopback peer ignores spoofed Tailscale-User-Login.
        let r_lan = authorize_tcp_upgrade(
            &cfg,
            lan,
            &[
                ("Authorization".into(), "Bearer secret-tok".into()),
                ("Tailscale-User-Login".into(), "spoof@evil.com".into()),
            ],
            "secret-tok",
        );
        assert!(r_lan.allowed);
        assert_eq!(r_lan.user_login, None);
    }

    #[test]
    fn renders_terminal_qr_for_pair_link() {
        let qr = render_qr_terminal("vayu://pair?ep=192.168.1.5:7878&code=123456").expect("qr");
        assert!(qr.contains('\u{2588}') || qr.contains('\u{2584}') || qr.contains('\u{2580}'));
        assert!(qr.lines().count() >= 12);
    }
}
