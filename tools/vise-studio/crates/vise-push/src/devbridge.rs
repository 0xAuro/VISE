//! Pure-`std::net` HTTP/1.1 client for VISE DevBridge (`127.0.0.1:19660`).
//!
//! Routes match `core/src/dev_bridge.cpp`: `GET /v1/health`, `POST /v1/reload`,
//! `POST /v1/eval`, `GET /v1/perf`, `GET /v1/screenshot`. When `[dev_bridge]`
//! in `vise.ini` sets a token, requests send `Authorization: Bearer <token>`.

use std::io::{Read, Write};
use std::net::TcpStream;
use std::path::Path;
use std::time::{Duration, Instant};

use serde_json::Value;
use vise_studio_api::{DevBridgeHealthDto, StudioError, StudioResult};

const TIMEOUT: Duration = Duration::from_secs(3);

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DevBridgeSettings {
    pub host: String,
    pub port: u16,
    pub token: Option<String>,
    pub enabled: bool,
}

/// Read `[dev_bridge]` from a `vise.ini` file.
///
/// Missing section yields the stock defaults (`127.0.0.1:19660`, no token).
pub fn dev_bridge_settings_from_ini(path: &Path) -> StudioResult<DevBridgeSettings> {
    let text = std::fs::read_to_string(path).map_err(|err| {
        StudioError::io(err.to_string()).with_path(path.display().to_string())
    })?;
    let mut in_section = false;
    let mut port: u16 = 19660;
    let mut token: Option<String> = None;
    let mut enabled = false;
    for raw_line in text.lines() {
        let line = strip_ini_comment(raw_line).trim();
        if line.is_empty() {
            continue;
        }
        if line.starts_with('[') && line.ends_with(']') {
            in_section = line[1..line.len() - 1].trim().eq_ignore_ascii_case("dev_bridge");
            continue;
        }
        if !in_section {
            continue;
        }
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        let key = key.trim();
        let value = unquote(value.trim());
        if key.eq_ignore_ascii_case("port") {
            if let Ok(p) = value.parse::<u16>() {
                port = p;
            }
        } else if key.eq_ignore_ascii_case("token") {
            if !value.is_empty() {
                token = Some(value);
            }
        } else if key.eq_ignore_ascii_case("enabled") {
            enabled = matches!(value.to_ascii_lowercase().as_str(), "1" | "true" | "yes" | "on");
        }
    }
    Ok(DevBridgeSettings {
        host: "127.0.0.1".to_string(),
        port,
        token,
        enabled,
    })
}

/// `GET /v1/health`. Connection failures stay in the DTO (`reachable: false`).
pub fn health(host: &str, port: u16, token: Option<&str>) -> DevBridgeHealthDto {
    let started = Instant::now();
    match exchange(host, port, token, "GET", "/v1/health", None, None) {
        Ok((status, body)) if (200..300).contains(&status) => {
            let latency = elapsed_ms(started);
            let parsed: Option<Value> = serde_json::from_slice(&body).ok();
            let version = parsed.as_ref().and_then(|v| {
                v.get("vise_version")
                    .or_else(|| v.get("version"))
                    .and_then(|x| x.as_str())
                    .map(|s| s.to_string())
            });
            DevBridgeHealthDto {
                reachable: true,
                version,
                latency_ms: Some(latency),
                detail: None,
            }
        }
        Ok((status, body)) => DevBridgeHealthDto {
            reachable: false,
            version: None,
            latency_ms: Some(elapsed_ms(started)),
            detail: Some(format!("HTTP {status}: {}", lossy(&body))),
        },
        Err(err) => DevBridgeHealthDto {
            reachable: false,
            version: None,
            latency_ms: None,
            detail: Some(err.detail),
        },
    }
}

/// `POST /v1/reload`. Returns the response body.
pub fn reload(host: &str, port: u16, token: Option<&str>) -> StudioResult<String> {
    let (status, body) = exchange(host, port, token, "POST", "/v1/reload", Some(b""), Some("application/json"))?;
    expect_ok(status, &body)
}

/// `POST /v1/eval` with `{"code":...,"timeout_ms":2000}`.
pub fn eval_luau(host: &str, port: u16, token: Option<&str>, code: &str) -> StudioResult<String> {
    let payload = serde_json::json!({
        "code": code,
        "timeout_ms": 2000
    });
    let bytes = serde_json::to_vec(&payload).map_err(|err| StudioError::invalid_argument(err.to_string()))?;
    let (status, body) = exchange(
        host,
        port,
        token,
        "POST",
        "/v1/eval",
        Some(&bytes),
        Some("application/json"),
    )?;
    expect_ok(status, &body)
}

/// `GET /v1/perf`.
pub fn perf(host: &str, port: u16, token: Option<&str>) -> StudioResult<Value> {
    let (status, body) = exchange(host, port, token, "GET", "/v1/perf", None, None)?;
    if !(200..300).contains(&status) {
        return Err(StudioError::live_bridge(format!("HTTP {status}: {}", lossy(&body))));
    }
    serde_json::from_slice(&body).map_err(|err| StudioError::invalid_format(err.to_string()))
}

/// `GET /v1/screenshot`. Raw `image/png` bytes, or a JSON body with a `base64` field.
pub fn screenshot_png(host: &str, port: u16, token: Option<&str>) -> StudioResult<Vec<u8>> {
    let (status, body) = exchange(host, port, token, "GET", "/v1/screenshot", None, None)?;
    if !(200..300).contains(&status) {
        return Err(StudioError::live_bridge(format!("HTTP {status}: {}", lossy(&body))));
    }
    if body.starts_with(b"\x89PNG") {
        return Ok(body);
    }
    if let Ok(value) = serde_json::from_slice::<Value>(&body) {
        if let Some(b64) = value.get("base64").and_then(|v| v.as_str()) {
            return decode_b64(b64);
        }
    }
    Err(StudioError::invalid_format(
        "screenshot response was neither a PNG nor a JSON base64 payload",
    ))
}

fn expect_ok(status: u16, body: &[u8]) -> StudioResult<String> {
    if (200..300).contains(&status) {
        Ok(String::from_utf8_lossy(body).into_owned())
    } else {
        Err(StudioError::live_bridge(format!("HTTP {status}: {}", lossy(body))))
    }
}

fn exchange(
    host: &str,
    port: u16,
    token: Option<&str>,
    method: &str,
    path: &str,
    body: Option<&[u8]>,
    content_type: Option<&str>,
) -> StudioResult<(u16, Vec<u8>)> {
    if host.is_empty() || path.is_empty() || !path.starts_with('/') {
        return Err(StudioError::invalid_argument("dev bridge host or path is invalid"));
    }
    let mut stream = TcpStream::connect((host, port)).map_err(|err| {
        StudioError::live_bridge(format!("dev bridge {host}:{port} unreachable: {err}"))
    })?;
    stream.set_read_timeout(Some(TIMEOUT)).ok();
    stream.set_write_timeout(Some(TIMEOUT)).ok();

    let body = body.unwrap_or(b"");
    let mut req = format!(
        "{method} {path} HTTP/1.1\r\nHost: {host}:{port}\r\nConnection: close\r\nUser-Agent: vise-push\r\nAccept: */*\r\n"
    );
    if let Some(token) = token.map(str::trim).filter(|t| !t.is_empty()) {
        req.push_str("Authorization: Bearer ");
        req.push_str(token);
        req.push_str("\r\n");
    }
    if !body.is_empty() || method == "POST" {
        req.push_str(&format!("Content-Length: {}\r\n", body.len()));
        if let Some(ct) = content_type {
            req.push_str("Content-Type: ");
            req.push_str(ct);
            req.push_str("\r\n");
        }
    }
    req.push_str("\r\n");
    stream
        .write_all(req.as_bytes())
        .and_then(|_| stream.write_all(body))
        .and_then(|_| stream.flush())
        .map_err(|err| StudioError::live_bridge(format!("dev bridge write failed: {err}")))?;

    let mut raw = Vec::new();
    stream
        .read_to_end(&mut raw)
        .map_err(|err| StudioError::live_bridge(format!("dev bridge read failed: {err}")))?;
    parse_response(&raw)
}

fn parse_response(raw: &[u8]) -> StudioResult<(u16, Vec<u8>)> {
    let sep = raw
        .windows(4)
        .position(|w| w == b"\r\n\r\n")
        .ok_or_else(|| StudioError::invalid_format("dev bridge response had no header terminator"))?;
    let head = String::from_utf8_lossy(&raw[..sep]);
    let mut lines = head.split("\r\n");
    let status_line = lines
        .next()
        .ok_or_else(|| StudioError::invalid_format("empty dev bridge status line"))?;
    let status: u16 = status_line
        .split_whitespace()
        .nth(1)
        .and_then(|s| s.parse().ok())
        .ok_or_else(|| StudioError::invalid_format(format!("bad status line: {status_line}")))?;
    let mut content_length: Option<usize> = None;
    for line in lines {
        if let Some((k, v)) = line.split_once(':') {
            if k.trim().eq_ignore_ascii_case("content-length") {
                content_length = v.trim().parse().ok();
            }
        }
    }
    let mut body = raw[sep + 4..].to_vec();
    if let Some(len) = content_length {
        if body.len() > len {
            body.truncate(len);
        }
    }
    Ok((status, body))
}

fn elapsed_ms(started: Instant) -> u32 {
    u32::try_from(started.elapsed().as_millis()).unwrap_or(u32::MAX)
}

fn lossy(bytes: &[u8]) -> String {
    let text = String::from_utf8_lossy(bytes);
    let trimmed = text.trim();
    if trimmed.len() > 240 {
        format!("{}…", &trimmed[..240])
    } else {
        trimmed.to_string()
    }
}

fn strip_ini_comment(line: &str) -> &str {
    let mut in_quote = false;
    let bytes = line.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        let c = bytes[i] as char;
        if c == '"' {
            in_quote = !in_quote;
        } else if (c == '#' || c == ';') && !in_quote {
            return &line[..i];
        }
        i += 1;
    }
    line
}

fn unquote(value: &str) -> String {
    let value = value.trim();
    if value.len() >= 2 && value.starts_with('"') && value.ends_with('"') {
        value[1..value.len() - 1].to_string()
    } else {
        value.to_string()
    }
}

fn decode_b64(text: &str) -> StudioResult<Vec<u8>> {
    fn val(c: u8) -> Option<u8> {
        match c {
            b'A'..=b'Z' => Some(c - b'A'),
            b'a'..=b'z' => Some(c - b'a' + 26),
            b'0'..=b'9' => Some(c - b'0' + 52),
            b'+' => Some(62),
            b'/' => Some(63),
            _ => None,
        }
    }
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len() / 4 * 3);
    let mut buf = [0u8; 4];
    let mut n = 0;
    for &b in bytes.iter().filter(|b| !b.is_ascii_whitespace()) {
        if b == b'=' {
            break;
        }
        let v = val(b).ok_or_else(|| StudioError::invalid_format("screenshot base64 is invalid"))?;
        buf[n] = v;
        n += 1;
        if n == 4 {
            out.push((buf[0] << 2) | (buf[1] >> 4));
            out.push((buf[1] << 4) | (buf[2] >> 2));
            out.push((buf[2] << 6) | buf[3]);
            n = 0;
        }
    }
    if n >= 2 {
        out.push((buf[0] << 2) | (buf[1] >> 4));
    }
    if n >= 3 {
        out.push((buf[1] << 4) | (buf[2] >> 2));
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};
    use std::net::TcpListener;
    use std::thread;

    fn serve<F>(handler: F) -> (u16, thread::JoinHandle<()>)
    where
        F: Fn(&str, &str) -> Vec<u8> + Send + 'static,
    {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let handle = thread::spawn(move || {
            for _ in 0..4 {
                let Ok((mut sock, _)) = listener.accept() else {
                    break;
                };
                sock.set_read_timeout(Some(Duration::from_secs(2))).ok();
                let mut buf = Vec::new();
                let mut tmp = [0u8; 1024];
                loop {
                    match sock.read(&mut tmp) {
                        Ok(0) => break,
                        Ok(n) => {
                            buf.extend_from_slice(&tmp[..n]);
                            if let Some(rel) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
                                let header_end = rel + 4;
                                let headers = String::from_utf8_lossy(&buf[..header_end]).to_ascii_lowercase();
                                let mut need = header_end;
                                for line in headers.lines() {
                                    if let Some(value) = line.strip_prefix("content-length:") {
                                        if let Ok(n) = value.trim().parse::<usize>() {
                                            need = header_end + n;
                                        }
                                    }
                                }
                                if buf.len() >= need {
                                    break;
                                }
                            }
                        }
                        Err(_) => break,
                    }
                }
                let req = String::from_utf8_lossy(&buf).into_owned();
                let resp = handler(&req, req.lines().next().unwrap_or(""));
                let _ = sock.write_all(&resp);
            }
        });
        (port, handle)
    }

    fn http(status: u16, content_type: &str, body: &[u8]) -> Vec<u8> {
        let mut out = format!(
            "HTTP/1.1 {status} OK\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
            body.len()
        )
        .into_bytes();
        out.extend_from_slice(body);
        out
    }

    #[test]
    fn client_talks_to_a_local_mock_bridge() {
        let (port, handle) = serve(|req, line| {
            assert!(
                req.to_ascii_lowercase().contains("authorization: bearer secret"),
                "{req}"
            );
            if line.starts_with("GET /v1/health") {
                http(200, "application/json", br#"{"ok":true,"vise_version":"9.9.9","fps":60.00}"#)
            } else if line.starts_with("POST /v1/reload") {
                http(200, "application/json", br#"{"ok":true,"reloaded":1}"#)
            } else if line.starts_with("POST /v1/eval") {
                assert!(req.contains("print(1)"));
                http(200, "application/json", br#"{"ok":true,"result":"1"}"#)
            } else if line.starts_with("GET /v1/screenshot") {
                http(200, "image/png", b"\x89PNG\r\n\x1a\nfake")
            } else {
                http(404, "application/json", br#"{"ok":false,"error":"not found"}"#)
            }
        });

        let h = health("127.0.0.1", port, Some("secret"));
        assert!(h.reachable);
        assert_eq!(h.version.as_deref(), Some("9.9.9"));
        assert!(h.latency_ms.is_some());

        let reloaded = reload("127.0.0.1", port, Some("secret")).unwrap();
        assert!(reloaded.contains("reloaded"));

        let evaluated = eval_luau("127.0.0.1", port, Some("secret"), "print(1)").unwrap();
        assert!(evaluated.contains("result"));

        let png = screenshot_png("127.0.0.1", port, Some("secret")).unwrap();
        assert!(png.starts_with(b"\x89PNG"));

        let dead = health("127.0.0.1", 1, None);
        assert!(!dead.reachable);

        handle.join().unwrap();
    }

    #[test]
    fn reads_dev_bridge_token_from_ini() {
        let path = std::env::temp_dir().join(format!("vise-push-ini-{}.ini", std::process::id()));
        std::fs::write(
            &path,
            "[vise]\nenabled = true\n\n[dev_bridge]\nenabled = true\nport = 19777\ntoken = \"super secret\" # keep\n",
        )
        .unwrap();
        let cfg = dev_bridge_settings_from_ini(&path).unwrap();
        assert!(cfg.enabled);
        assert_eq!(cfg.port, 19777);
        assert_eq!(cfg.token.as_deref(), Some("super secret"));
        assert_eq!(cfg.host, "127.0.0.1");
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn perf_parses_json() {
        let (port, handle) = serve(|_req, line| {
            if line.starts_with("GET /v1/perf") {
                http(200, "application/json", br#"{"ok":true,"frames":3,"scopes":[]}"#)
            } else {
                http(404, "application/json", b"{}")
            }
        });
        let value = perf("127.0.0.1", port, None).unwrap();
        assert_eq!(value["frames"], 3);
        // drain the extra accepts
        let _ = health("127.0.0.1", port, None);
        let _ = health("127.0.0.1", port, None);
        let _ = health("127.0.0.1", port, None);
        handle.join().unwrap();
    }
}
