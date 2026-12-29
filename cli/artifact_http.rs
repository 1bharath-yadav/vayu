//! Tokenized loopback HTTP + SSE server (`127.0.0.1:7881`) for HTML/JS Artifacts.
//! Lets Android System WebView and external browsers (Chrome) run the exact same
//! multi-asset artifact UI with SSE streaming, batch jobs, preset CRUD, storage cleanup,
//! and strict origin/token checks — zero new Cargo crates.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use serde_json::{Value, json};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::Mutex;

use crate::daemon::DaemonState;

pub const ARTIFACT_HTTP_PORT: u16 = 7881;
const MAX_HTTP_REQ_BYTES: usize = 64 * 1024;
const HTTP_READ_TIMEOUT: Duration = Duration::from_secs(5);

pub fn generate_session_token() -> String {
    let mut buf = [0u8; 16];
    crate::daemon_auth::try_csprng_bytes(&mut buf)
        .expect("OS CSPRNG required to start artifact loopback HTTP server");
    buf.iter().map(|b| format!("{b:02x}")).collect()
}

fn is_allowed_host(host: &str) -> bool {
    let h = host.trim().to_ascii_lowercase();
    h == format!("127.0.0.1:{ARTIFACT_HTTP_PORT}") || h == format!("localhost:{ARTIFACT_HTTP_PORT}")
}

fn is_allowed_origin(origin: &str) -> bool {
    let o = origin.trim().to_ascii_lowercase();
    o == format!("http://127.0.0.1:{ARTIFACT_HTTP_PORT}") || o == format!("http://localhost:{ARTIFACT_HTTP_PORT}")
}

fn is_cross_site_fetch(val: &str) -> bool {
    val.trim().eq_ignore_ascii_case("cross-site")
}

pub fn artifact_http_url(id: &str, token: &str) -> String {
    format!("http://127.0.0.1:{ARTIFACT_HTTP_PORT}/a/{id}?t={token}")
}

fn ct_eq(a: &str, b: &str) -> bool {
    if a.len() != b.len() || a.is_empty() {
        return false;
    }
    a.bytes().zip(b.bytes()).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}

pub fn spawn_artifact_http_server(state: Arc<Mutex<DaemonState>>) {
    let addr = format!("127.0.0.1:{ARTIFACT_HTTP_PORT}");
    tokio::spawn(async move {
        let listener = match TcpListener::bind(&addr).await {
            Ok(l) => l,
            Err(e) => {
                tracing::warn!(addr = %addr, error = %e, "artifact http server unavailable");
                return;
            }
        };
        tracing::info!(addr = %addr, "artifact loopback http+sse server started");
        loop {
            match listener.accept().await {
                Ok((stream, _)) => {
                    let st = state.clone();
                    tokio::spawn(async move {
                        let _ = handle_conn(stream, st).await;
                    });
                }
                Err(e) => tracing::warn!(error = %e, "artifact http accept error"),
            }
        }
    });
}

fn parse_query(q: &str) -> HashMap<String, String> {
    q.split('&')
        .filter_map(|pair| pair.split_once('='))
        .map(|(k, v)| (k.to_string(), v.to_string()))
        .collect()
}

fn inject_bridge(raw_html: &str, artifact_id: &str, token: &str, network_any: bool) -> String {
    let connect_src = if network_any { "'self' *" } else { "'self'" };
    let csp = format!(
        "<meta http-equiv=\"Content-Security-Policy\" content=\"default-src 'self' data: blob:; script-src 'self' 'unsafe-inline' 'wasm-unsafe-eval'; style-src 'self' 'unsafe-inline'; img-src 'self' data: blob:; media-src 'self' data: blob:; connect-src {connect_src}\">"
    );
    let aid_json = serde_json::to_string(artifact_id).unwrap_or_else(|_| "\"\"".into());
    let tok_json = serde_json::to_string(token).unwrap_or_else(|_| "\"\"".into());
    let shim = format!(
        "<script>window.vayu=(function(){{const AID={aid_json},T={tok_json},Q='?t='+encodeURIComponent(T),H={{'Content-Type':'application/json','X-Vayu-Token':T}};const post=(p,b)=>fetch(p+Q,{{method:'POST',headers:H,body:JSON.stringify(b||{{}})}}).then(r=>r.json());const get=(p)=>fetch(p+Q).then(r=>r.json());const pendingPick={{}};window.__vayuPickDone=function(reqId,paths){{const fn=pendingPick[reqId];if(fn){{delete pendingPick[reqId];fn(paths||[]);}}}};return{{artifactId:AID,invoke:(a,p,o)=>post('/api/invoke',Object.assign({{artifact_id:AID,action_id:String(a),params:p||{{}}}},o||{{}})),preview:(a,p,o)=>post('/api/invoke',Object.assign({{artifact_id:AID,action_id:String(a),preview:true,params:p||{{}}}},o||{{}})),job:(id)=>get('/api/job/'+encodeURIComponent(id)),streamJob:(id,onEvt)=>{{if(!window.EventSource)return null;const es=new EventSource('/api/job/'+encodeURIComponent(id)+'/events'+Q);es.onmessage=(e)=>{{try{{const d=JSON.parse(e.data);onEvt(d);if(d.job&&d.job.status!=='running')es.close();}}catch{{}}}};es.onerror=()=>es.close();return es;}},cancel:(id)=>post('/api/cancel/'+encodeURIComponent(id)),artifact:()=>get('/api/artifact/'+encodeURIComponent(AID)),installDep:(bin)=>post('/api/install-dep',{{artifact_id:AID,bin:bin||null}}),savePreset:(cid,label,action,values,desc)=>post('/api/presets/save',{{artifact_id:AID,concept_id:cid,label:label,action:action,values:values||{{}},description:desc||''}}),deletePreset:(cid,pid)=>post('/api/presets/delete',{{artifact_id:AID,concept_id:cid,preset_id:pid}}),storage:()=>get('/api/storage'),cleanStorage:(shared)=>post('/api/storage/clean',{{include_shared:!!shared}}),openFile:(p)=>window.VayuHost&&window.VayuHost.openFile?window.VayuHost.openFile(String(p)):false,shareFile:(ps)=>window.VayuHost&&window.VayuHost.shareFile?window.VayuHost.shareFile(JSON.stringify(Array.isArray(ps)?ps:[ps])):false,pickFile:(accept,multi)=>new Promise((res)=>{{if(window.VayuHost&&window.VayuHost.pickFile){{const id='pk_'+Date.now()+'_'+Math.random().toString(36).slice(2);pendingPick[id]=res;window.VayuHost.pickFile(id,String(accept||'*/*'),!!multi);}}else res([]);}})}};}})();</script>"
    );
    let md_js = format!("<script>{}</script>", include_str!("assets/vayu_markdown.js"));
    if let Some(pos) = raw_html.find("<head>") {
        let mut out = String::with_capacity(raw_html.len() + csp.len() + shim.len() + md_js.len() + 4);
        let at = pos + "<head>".len();
        out.push_str(&raw_html[..at]);
        out.push_str(&csp);
        out.push_str(&shim);
        out.push_str(&md_js);
        out.push_str(&raw_html[at..]);
        out
    } else {
        format!("<!doctype html><html><head><meta charset=\"utf-8\">{csp}{shim}{md_js}</head><body>{raw_html}</body></html>")
    }
}

async fn write_resp(stream: &mut TcpStream, status: &str, ctype: &str, body: &[u8]) -> std::io::Result<()> {
    let head = format!(
        "HTTP/1.1 {status}\r\nContent-Type: {ctype}\r\nContent-Length: {}\r\nCache-Control: no-store\r\nX-Content-Type-Options: nosniff\r\nConnection: close\r\n\r\n",
        body.len()
    );
    stream.write_all(head.as_bytes()).await?;
    stream.write_all(body).await?;
    stream.flush().await
}

async fn write_json(stream: &mut TcpStream, status: &str, val: Value) -> std::io::Result<()> {
    let b = serde_json::to_vec(&val).unwrap_or_default();
    write_resp(stream, status, "application/json", &b).await
}

async fn handle_sse_job(mut stream: TcpStream, state: Arc<Mutex<DaemonState>>, jid: &str) -> std::io::Result<()> {
    let head = "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nCache-Control: no-cache\r\nConnection: keep-alive\r\nX-Content-Type-Options: nosniff\r\n\r\n";
    stream.write_all(head.as_bytes()).await?;
    stream.flush().await?;
    let mut last_payload = String::new();
    let mut ticks: u32 = 0;
    loop {
        let job = {
            let st = state.lock().await;
            st.jobs.get(jid)
        };
        let Some(j) = job else {
            let _ = stream.write_all(b"event: error\ndata: {\"error\":\"not_found\"}\n\n").await;
            let _ = stream.flush().await;
            return Ok(());
        };
        let done = j.status != "running";
        let payload = serde_json::to_string(&json!({ "job": j })).unwrap_or_default();
        if payload != last_payload {
            let frame = format!("data: {payload}\n\n");
            if stream.write_all(frame.as_bytes()).await.is_err() || stream.flush().await.is_err() {
                return Ok(());
            }
            last_payload = payload;
            ticks = 0;
        } else if ticks >= 100 {
            if stream.write_all(b": keepalive\n\n").await.is_err() || stream.flush().await.is_err() {
                return Ok(());
            }
            ticks = 0;
        } else {
            ticks += 1;
        }
        if done {
            let st = state.lock().await;
            st.jobs.persist();
            return Ok(());
        }
        tokio::time::sleep(Duration::from_millis(150)).await;
    }
}

async fn handle_conn(mut stream: TcpStream, state: Arc<Mutex<DaemonState>>) -> std::io::Result<()> {
    let mut raw = Vec::with_capacity(4096);
    let mut chunk = [0u8; 4096];
    let header_end = loop {
        let n = match tokio::time::timeout(HTTP_READ_TIMEOUT, stream.read(&mut chunk)).await {
            Ok(Ok(n)) => n,
            Ok(Err(e)) => return Err(e),
            Err(_) => return write_resp(&mut stream, "408 Request Timeout", "text/plain", b"timeout").await,
        };
        if n == 0 {
            return Ok(());
        }
        raw.extend_from_slice(&chunk[..n]);
        if let Some(p) = raw.windows(4).position(|w| w == b"\r\n\r\n") {
            break p + 4;
        }
        if raw.len() > MAX_HTTP_REQ_BYTES {
            return write_resp(&mut stream, "413 Payload Too Large", "text/plain", b"too large").await;
        }
    };
    let head_str = String::from_utf8_lossy(&raw[..header_end]).to_string();
    let mut lines = head_str.split("\r\n");
    let req_line = lines.next().unwrap_or("");
    let mut parts = req_line.split_whitespace();
    let method = parts.next().unwrap_or("");
    let full_target = parts.next().unwrap_or("/");
    let (path, query_str) = full_target.split_once('?').unwrap_or((full_target, ""));
    let query = parse_query(query_str);

    let mut headers: HashMap<String, String> = HashMap::new();
    for line in lines {
        if let Some((k, v)) = line.split_once(':') {
            headers.insert(k.trim().to_ascii_lowercase(), v.trim().to_string());
        }
    }
    let content_len: usize = headers.get("content-length").and_then(|s| s.parse().ok()).unwrap_or(0);
    if content_len > MAX_HTTP_REQ_BYTES {
        return write_resp(&mut stream, "413 Payload Too Large", "text/plain", b"too large").await;
    }
    while raw.len() < header_end + content_len {
        let n = match tokio::time::timeout(HTTP_READ_TIMEOUT, stream.read(&mut chunk)).await {
            Ok(Ok(n)) => n,
            Ok(Err(e)) => return Err(e),
            Err(_) => return write_resp(&mut stream, "408 Request Timeout", "text/plain", b"timeout").await,
        };
        if n == 0 {
            break;
        }
        raw.extend_from_slice(&chunk[..n]);
    }
    let body_bytes = &raw[header_end..(header_end + content_len).min(raw.len())];

    // DNS rebinding & CSRF guards (matching OpenCode loopback server invariants).
    if let Some(host) = headers.get("host")
        && !is_allowed_host(host)
    {
        return write_resp(&mut stream, "403 Forbidden", "text/plain", b"forbidden host").await;
    }
    if let Some(sfs) = headers.get("sec-fetch-site")
        && is_cross_site_fetch(sfs)
    {
        return write_resp(&mut stream, "403 Forbidden", "text/plain", b"forbidden cross-site request").await;
    }
    if let Some(origin) = headers.get("origin")
        && !is_allowed_origin(origin)
    {
        return write_resp(&mut stream, "403 Forbidden", "text/plain", b"forbidden origin").await;
    }

    let expected_tok = {
        let st = state.lock().await;
        st.artifact_http_token.clone()
    };
    let supplied_tok = headers
        .get("x-vayu-token")
        .map(String::as_str)
        .or_else(|| query.get("t").map(String::as_str))
        .unwrap_or("");
    if !ct_eq(&expected_tok, supplied_tok) {
        return write_resp(&mut stream, "403 Forbidden", "text/plain", b"invalid token").await;
    }

    // Serve HTML entrypoint or safe multi-asset static files under /a/<id>/<asset>
    if method == "GET" && let Some(rest) = path.strip_prefix("/a/") {
        if let Some((id, rel)) = rest.split_once('/') {
            let Some((bytes, mime)) = crate::artifacts::get_artifact_asset(id, rel) else {
                return write_resp(&mut stream, "404 Not Found", "text/plain", b"asset not found").await;
            };
            return write_resp(&mut stream, "200 OK", mime, &bytes).await;
        }
        let Ok((manifest, Some(html))) = crate::artifacts::get_artifact_for_platform(rest, crate::catalog::current_platform_key()) else {
            return write_resp(&mut stream, "404 Not Found", "text/plain", b"artifact html not found").await;
        };
        let page = inject_bridge(&html, &manifest.id, &expected_tok, manifest.scopes.network == "any");
        return write_resp(&mut stream, "200 OK", "text/html; charset=utf-8", page.as_bytes()).await;
    }

    if method == "GET" && path == "/api/list" {
        return write_json(&mut stream, "200 OK", crate::artifacts::list_artifacts_payload()).await;
    }

    if method == "GET" && path == "/api/storage" {
        return write_json(&mut stream, "200 OK", crate::artifacts::artifact_storage_stats()).await;
    }

    if method == "POST" && path == "/api/storage/clean" {
        let req: Value = serde_json::from_slice(body_bytes).unwrap_or(Value::Null);
        let inc = req.get("include_shared").and_then(Value::as_bool).unwrap_or(false);
        return write_json(&mut stream, "200 OK", crate::artifacts::clean_artifact_temp(inc)).await;
    }

    if path.starts_with("/api/live-ctx/") {
        let req: Value = serde_json::from_slice(body_bytes).unwrap_or(Value::Null);
        let plat = crate::catalog::current_platform_key();
        let (status, body) = match (method, path) {
            ("GET", "/api/live-ctx/list") => {
                let mut v = crate::live_context_store::list_payload(plat);
                let live_on = state.lock().await.live_running;
                v["live_running"] = json!(live_on);
                ("200 OK", v)
            }
            ("GET", "/api/live-ctx/get") => {
                let id = query.get("id").map(String::as_str).unwrap_or("");
                match crate::live_context_store::get_entry(id) {
                    Ok(v) => ("200 OK", v),
                    Err(e) => ("404 Not Found", json!({ "error": e.to_string() })),
                }
            }
            ("POST", "/api/live-ctx/save") => {
                let id = req.get("id").and_then(Value::as_str).unwrap_or("");
                let content = req.get("content").and_then(Value::as_str).unwrap_or("");
                match crate::live_context_store::save_entry(id, content) {
                    Ok(v) => ("200 OK", v),
                    Err(e) => ("400 Bad Request", json!({ "error": e.to_string() })),
                }
            }
            ("POST", "/api/live-ctx/toggle") => {
                let id = req.get("id").and_then(Value::as_str).unwrap_or("");
                let en = req.get("enabled").and_then(Value::as_bool).unwrap_or(false);
                match crate::live_context_store::toggle_pack(id, en) {
                    Ok(v) => ("200 OK", v),
                    Err(e) => ("400 Bad Request", json!({ "error": e.to_string() })),
                }
            }
            ("POST", "/api/live-ctx/create") => {
                let id = req.get("id").and_then(Value::as_str).unwrap_or("");
                let name = req.get("name").and_then(Value::as_str).unwrap_or("");
                let desc = req.get("description").and_then(Value::as_str).unwrap_or("");
                let plats: Vec<String> = req
                    .get("platforms")
                    .and_then(Value::as_array)
                    .map(|arr| arr.iter().filter_map(Value::as_str).map(String::from).collect())
                    .unwrap_or_default();
                let content = req.get("content").and_then(Value::as_str).unwrap_or("");
                match crate::live_context_store::create_pack(id, name, desc, &plats, content) {
                    Ok(v) => ("200 OK", v),
                    Err(e) => ("400 Bad Request", json!({ "error": e.to_string() })),
                }
            }
            ("POST", "/api/live-ctx/delete") => {
                let id = req.get("id").and_then(Value::as_str).unwrap_or("");
                match crate::live_context_store::delete_pack(id) {
                    Ok(deleted) => ("200 OK", json!({ "deleted": deleted })),
                    Err(e) => ("400 Bad Request", json!({ "error": e.to_string() })),
                }
            }
            ("POST", "/api/live-ctx/reset") => {
                let id = req.get("id").and_then(Value::as_str).unwrap_or("");
                match crate::live_context_store::reset_entry(id) {
                    Ok(v) => ("200 OK", v),
                    Err(e) => ("400 Bad Request", json!({ "error": e.to_string() })),
                }
            }
            ("GET", "/api/live-ctx/preview") => {
                let (pname, wins, size) = tokio::task::spawn_blocking(|| {
                    let be = vayu_platform::default_backend();
                    (
                        be.name().to_string(),
                        be.list_windows().unwrap_or_default(),
                        be.display_size().unwrap_or((1280, 720)),
                    )
                })
                .await
                .unwrap_or_else(|_| (plat.to_string(), vec![], (1280, 720)));
                ("200 OK", crate::live_context_store::preview_payload(&pname, &wins, size))
            }
            ("POST", "/api/live-ctx/push") => {
                let (pname, wins, size) = tokio::task::spawn_blocking(|| {
                    let be = vayu_platform::default_backend();
                    (
                        be.name().to_string(),
                        be.list_windows().unwrap_or_default(),
                        be.display_size().unwrap_or((1280, 720)),
                    )
                })
                .await
                .unwrap_or_else(|_| (plat.to_string(), vec![], (1280, 720)));
                let pv = crate::live_context_store::preview_payload(&pname, &wins, size);
                let prompt = pv["prompt"].as_str().unwrap_or("").to_string();
                let pushed = {
                    let st = state.lock().await;
                    if let Some(tx) = &st.live_ctx_tx {
                        tx.send(format!("[UPDATED LIVE CONTEXT]\n{prompt}")).is_ok()
                    } else {
                        false
                    }
                };
                ("200 OK", json!({ "pushed": pushed, "tokens": pv["tokens"], "chars": pv["chars"] }))
            }
            _ => ("404 Not Found", json!({ "error": "unknown live-ctx endpoint" })),
        };
        return write_json(&mut stream, status, body).await;
    }

    if method == "GET" && path == "/api/context/snapshot" {
        let dot = query.get("dot").map(String::as_str);
        let session = query.get("session").map(String::as_str);
        let agent = query.get("agent").map(String::as_str);
        let snap = {
            let st = state.lock().await;
            crate::context_snapshot::build_context_snapshot(&st, dot, session, agent)
        };
        return write_json(&mut stream, "200 OK", snap).await;
    }

    if path.starts_with("/api/memory/") {
        let req: Value = serde_json::from_slice(body_bytes).unwrap_or(Value::Null);
        let base = vayu_core::config::dots_dir();
        let (status, body) = match (method, path) {
            ("GET", "/api/memory/dots") => {
                let dots = crate::dots::list_dots_at(&base);
                ("200 OK", json!({ "dots": dots }))
            }
            ("GET", "/api/memory/list") => {
                let dot = query.get("dot").map(String::as_str).unwrap_or(crate::dots::FIRSTMATE_ID);
                let q = query.get("q").map(String::as_str).unwrap_or("");
                let entries = crate::dot_memory::search_memory_at(&base, dot, q, false, 120);
                let summary = crate::dots::dot_dir_at(&base, dot)
                    .and_then(|d| std::fs::read_to_string(d.join("summary.md")).ok())
                    .unwrap_or_default();
                ("200 OK", json!({ "dot": dot, "entries": entries, "summary": summary }))
            }
            ("POST", "/api/memory/add") => {
                let dot = req.get("dot").and_then(Value::as_str).unwrap_or(crate::dots::FIRSTMATE_ID);
                let text = req.get("text").and_then(Value::as_str).unwrap_or("");
                let kind = req.get("kind").and_then(Value::as_str).unwrap_or("fact");
                let pinned = req.get("pinned").and_then(Value::as_bool).unwrap_or(false);
                match crate::dot_memory::append_memory_at(&base, dot, text, kind, "memory-studio", pinned, None) {
                    Ok(res) => ("200 OK", json!({ "ok": true, "record": res.record, "redacted": res.redacted })),
                    Err(e) => ("400 Bad Request", json!({ "error": e.to_string() })),
                }
            }
            ("POST", "/api/memory/forget") => {
                let dot = req.get("dot").and_then(Value::as_str).unwrap_or(crate::dots::FIRSTMATE_ID);
                let id = req.get("id").and_then(Value::as_str).unwrap_or("");
                match crate::dot_memory::forget_memory_at(&base, dot, id) {
                    Ok(ok) => ("200 OK", json!({ "ok": ok })),
                    Err(e) => ("400 Bad Request", json!({ "error": e.to_string() })),
                }
            }
            ("POST", "/api/memory/rebuild") => {
                let dot = req.get("dot").and_then(Value::as_str).unwrap_or(crate::dots::FIRSTMATE_ID);
                match crate::dot_memory::rebuild_summary_at(&base, dot) {
                    Ok(p) => ("200 OK", json!({ "ok": true, "path": p.to_string_lossy() })),
                    Err(e) => ("400 Bad Request", json!({ "error": e.to_string() })),
                }
            }
            _ => ("404 Not Found", json!({ "error": "unknown memory endpoint" })),
        };
        return write_json(&mut stream, status, body).await;
    }

    if method == "GET" && let Some(id) = path.strip_prefix("/api/artifact/") {
        let (m, _) = match crate::artifacts::get_artifact_for_platform(id, crate::catalog::current_platform_key()) {
            Ok(pair) => pair,
            Err(e) => return write_json(&mut stream, if e.code() == "not_found" { "404 Not Found" } else { "403 Forbidden" }, json!({ "error": e.to_string() })).await,
        };
        return write_json(&mut stream, "200 OK", json!({
            "manifest": m,
            "bin_status": crate::artifacts::bin_status_map(&m),
            "bin_versions": crate::artifacts::bin_version_map(&m),
            "saved_presets": crate::artifacts::load_saved_presets(&m.id),
            "http_url": artifact_http_url(&m.id, &expected_tok),
        })).await;
    }

    if method == "GET" && let Some(rest) = path.strip_prefix("/api/job/") {
        if let Some(jid) = rest.strip_suffix("/events") {
            return handle_sse_job(stream, state, jid).await;
        }
        let job = {
            let st = state.lock().await;
            st.jobs.get(rest)
        };
        return match job {
            Some(j) => write_json(&mut stream, "200 OK", json!({ "job": j })).await,
            None => write_json(&mut stream, "404 Not Found", json!({ "error": "job not found" })).await,
        };
    }

    if method == "POST" && let Some(jid) = path.strip_prefix("/api/cancel/") {
        let res = {
            let st = state.lock().await;
            let r = st.jobs.cancel(jid);
            st.jobs.persist();
            r
        };
        return match res {
            Ok(j) => write_json(&mut stream, "200 OK", json!({ "job": j })).await,
            Err(e) => write_json(&mut stream, "404 Not Found", json!({ "error": e.to_string() })).await,
        };
    }

    if method == "POST" && path == "/api/presets/save" {
        let req: Value = serde_json::from_slice(body_bytes).unwrap_or(Value::Null);
        let aid = req.get("artifact_id").and_then(Value::as_str).unwrap_or("");
        let mut values = std::collections::BTreeMap::new();
        if let Some(obj) = req.get("values").and_then(Value::as_object) {
            for (k, v) in obj {
                let s = v.as_str().map(str::to_string).unwrap_or_else(|| v.to_string());
                if !s.trim().is_empty() {
                    values.insert(k.clone(), s.trim().to_string());
                }
            }
        }
        let sp = crate::artifacts::SavedPreset {
            id: req.get("id").and_then(Value::as_str).unwrap_or("").into(),
            concept_id: req.get("concept_id").and_then(Value::as_str).unwrap_or("").into(),
            label: req.get("label").and_then(Value::as_str).unwrap_or("").into(),
            description: req.get("description").and_then(Value::as_str).unwrap_or("").into(),
            action: req.get("action").and_then(Value::as_str).unwrap_or("").into(),
            values,
        };
        return match crate::artifacts::save_preset(aid, sp) {
            Ok(list) => write_json(&mut stream, "200 OK", json!({ "saved_presets": list })).await,
            Err(e) => write_json(&mut stream, "400 Bad Request", json!({ "error": e.to_string() })).await,
        };
    }

    if method == "POST" && path == "/api/presets/delete" {
        let req: Value = serde_json::from_slice(body_bytes).unwrap_or(Value::Null);
        let aid = req.get("artifact_id").and_then(Value::as_str).unwrap_or("");
        let cid = req.get("concept_id").and_then(Value::as_str).unwrap_or("");
        let pid = req.get("preset_id").and_then(Value::as_str).unwrap_or("");
        return match crate::artifacts::delete_preset(aid, cid, pid) {
            Ok(deleted) => write_json(&mut stream, "200 OK", json!({ "deleted": deleted })).await,
            Err(e) => write_json(&mut stream, "400 Bad Request", json!({ "error": e.to_string() })).await,
        };
    }

    if method == "POST" && path == "/api/install-dep" {
        let req: Value = serde_json::from_slice(body_bytes).unwrap_or(Value::Null);
        let aid = req.get("artifact_id").and_then(Value::as_str).unwrap_or("");
        let bin = req.get("bin").and_then(Value::as_str);
        let (manifest, _) = match crate::artifacts::get_artifact_for_platform(aid, crate::catalog::current_platform_key()) {
            Ok(pair) => pair,
            Err(e) => return write_json(&mut stream, if e.code() == "not_found" { "404 Not Found" } else { "403 Forbidden" }, json!({ "error": e.to_string() })).await,
        };
        let (label, script) = match crate::artifacts::resolve_install_script(&manifest, bin) {
            Ok(p) => p,
            Err(e) => return write_json(&mut stream, "400 Bad Request", json!({ "error": e.to_string() })).await,
        };
        let mut st = state.lock().await;
        let jid = st.jobs.next_id();
        let res = st.jobs.start(jid, manifest.id, "install-dep".into(), label, "sh".into(), vec!["-c".into(), script], "lines".into(), String::new(), None);
        drop(st);
        return match res {
            Ok(j) => write_json(&mut stream, "200 OK", json!({ "job": j })).await,
            Err(e) => write_json(&mut stream, "500 Internal Server Error", json!({ "error": e.to_string() })).await,
        };
    }

    if method == "POST" && path == "/api/invoke" {
        let req: Value = serde_json::from_slice(body_bytes).unwrap_or(Value::Null);
        let aid = req.get("artifact_id").and_then(Value::as_str).unwrap_or("");
        let preview_only = req.get("preview").and_then(Value::as_bool).unwrap_or(false);
        let (manifest, _) = match crate::artifacts::get_artifact_for_platform(aid, crate::catalog::current_platform_key()) {
            Ok(pair) => pair,
            Err(e) => return write_json(&mut stream, if e.code() == "not_found" { "404 Not Found" } else { "403 Forbidden" }, json!({ "error": e.to_string() })).await,
        };
        let mut st = state.lock().await;
        let jid = if preview_only { "preview".into() } else { st.jobs.next_id() };
        let resolved = match crate::artifacts::resolve_invocation(&manifest, &req, &jid) {
            Ok(r) => r,
            Err(e) => {
                drop(st);
                return write_json(&mut stream, "400 Bad Request", json!({ "error": e.to_string() })).await;
            }
        };
        match resolved {
            crate::artifacts::ResolvedInvocation::Batch { action, first_argv, steps } => {
                if preview_only {
                    drop(st);
                    return write_json(&mut stream, "200 OK", json!({ "preview": format!("{} {}", action.bin, first_argv.join(" ")), "argv": first_argv, "count": steps.len() })).await;
                }
                if !vayu_core::env::has_binary(&action.bin) {
                    drop(st);
                    return write_json(&mut stream, "404 Not Found", json!({ "error": format!("binary '{}' not installed", action.bin) })).await;
                }
                let label = if steps.len() > 1 { format!("{} ({} files)", action.label, steps.len()) } else { action.label.clone() };
                let res = st.jobs.start_batch(jid, manifest.id, action.id, label, steps, action.progress, None);
                drop(st);
                return match res {
                    Ok(j) => write_json(&mut stream, "200 OK", json!({ "job": j })).await,
                    Err(e) => write_json(&mut stream, "500 Internal Server Error", json!({ "error": e.to_string() })).await,
                };
            }
            crate::artifacts::ResolvedInvocation::Single { action, argv, out_path, cwd } => {
                if preview_only {
                    drop(st);
                    return write_json(&mut stream, "200 OK", json!({ "preview": format!("{} {}", action.bin, argv.join(" ")), "argv": argv, "bin": action.bin })).await;
                }
                if !vayu_core::env::has_binary(&action.bin) {
                    drop(st);
                    return write_json(&mut stream, "404 Not Found", json!({ "error": format!("binary '{}' not installed", action.bin) })).await;
                }
                let res = st.jobs.start(jid, manifest.id, action.id, action.label, action.bin, argv, action.progress, out_path, cwd);
                drop(st);
                return match res {
                    Ok(j) => write_json(&mut stream, "200 OK", json!({ "job": j })).await,
                    Err(e) => write_json(&mut stream, "500 Internal Server Error", json!({ "error": e.to_string() })).await,
                };
            }
        }
    }

    write_resp(&mut stream, "404 Not Found", "text/plain", b"not found").await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn token_is_hex_and_bridge_injection_includes_csp_and_sse() {
        let tok = generate_session_token();
        assert_eq!(tok.len(), 32);
        assert!(ct_eq(&tok, &tok));
        assert!(!ct_eq(&tok, "bad"));
        let out = inject_bridge("<html><head><title>X</title></head><body>Hi</body></html>", "termux-home", &tok, false);
        assert!(out.contains("Content-Security-Policy"));
        assert!(out.contains("streamJob"));
        assert!(out.contains("savePreset"));
        assert!(out.contains("pickFile"));
        assert!(out.contains("renderMarkdown"));
        assert!(out.contains(&tok));
    }

    #[test]
    fn loopback_host_origin_and_fetch_site_guards() {
        assert!(is_allowed_host("127.0.0.1:7881"));
        assert!(is_allowed_host("localhost:7881"));
        assert!(!is_allowed_host("evil.example:7881"));
        assert!(!is_allowed_host("127.0.0.1:9999"));
        assert!(is_allowed_origin("http://127.0.0.1:7881"));
        assert!(is_allowed_origin("http://localhost:7881"));
        assert!(!is_allowed_origin("null"));
        assert!(!is_allowed_origin("https://evil.example"));
        assert!(is_cross_site_fetch("cross-site"));
        assert!(!is_cross_site_fetch("same-origin"));
    }
}
