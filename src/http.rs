//! Small HTTP helpers shared by the lyrics and Spotify clients.

use std::io::Read;
use std::time::Duration;

/// An HTTP agent that honours `HTTPS_PROXY`/`ALL_PROXY`.
pub fn agent(timeout_secs: u64) -> ureq::Agent {
    let mut builder = ureq::AgentBuilder::new().timeout(Duration::from_secs(timeout_secs));
    if let Some(proxy) = proxy_from_env() {
        builder = builder.proxy(proxy);
    }
    builder.build()
}

/// An HTTP agent that never goes through a proxy; used for local servers.
pub fn direct_agent(timeout_secs: u64) -> ureq::Agent {
    ureq::AgentBuilder::new()
        .timeout(Duration::from_secs(timeout_secs))
        .build()
}

/// The proxy from `HTTPS_PROXY`/`ALL_PROXY` (and lowercase variants) or, on
/// Windows, from the system proxy settings that VPN and proxy apps fill in.
fn proxy_from_env() -> Option<ureq::Proxy> {
    proxy_url().and_then(|(_, url)| ureq::Proxy::new(&url).ok())
}

/// The proxy in use and where it came from, with credentials masked.
pub fn proxy_in_use() -> Option<(String, String)> {
    proxy_url().map(|(source, url)| (source.to_string(), mask_proxy(&url)))
}

fn proxy_url() -> Option<(&'static str, String)> {
    for key in ["HTTPS_PROXY", "https_proxy", "ALL_PROXY", "all_proxy"] {
        if let Ok(value) = std::env::var(key) {
            let value = value.trim();
            if value.is_empty() {
                continue;
            }
            return Some((key, value.to_string()));
        }
    }
    #[cfg(windows)]
    if let Some(server) = system_proxy() {
        return Some(("Windows system proxy", server));
    }
    None
}

/// Hides `user:password@` in a proxy URL before it is printed.
pub fn mask_proxy(url: &str) -> String {
    let Some((scheme, rest)) = url.split_once("://") else {
        return url.to_string();
    };
    match rest.split_once('@') {
        Some((_, host)) => format!("{scheme}://{host}"),
        None => url.to_string(),
    }
}

/// The proxy configured in Windows' Internet Settings.
#[cfg(windows)]
fn system_proxy() -> Option<String> {
    use std::process::Command;
    let key = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Internet Settings";
    let enable = Command::new("reg")
        .args(["query", key, "/v", "ProxyEnable"])
        .output()
        .ok()?;
    if !proxy_enabled(&String::from_utf8_lossy(&enable.stdout)) {
        return None;
    }
    let server = Command::new("reg")
        .args(["query", key, "/v", "ProxyServer"])
        .output()
        .ok()?;
    let text = String::from_utf8_lossy(&server.stdout).to_string();
    let value = text
        .lines()
        .find(|l| l.contains("ProxyServer"))?
        .split("REG_SZ")
        .nth(1)?
        .trim()
        .to_string();
    parse_proxy_server(&value)
}

#[cfg(any(windows, test))]
fn proxy_enabled(reg_output: &str) -> bool {
    reg_output
        .lines()
        .any(|l| l.contains("ProxyEnable") && l.contains("0x1"))
}

/// Turns a `ProxyServer` value into a proxy URL. Windows stores it either as
/// `host:port` or as `http=h:p;https=h:p`.
#[cfg(any(windows, test))]
fn parse_proxy_server(value: &str) -> Option<String> {
    let value = value.trim();
    if value.is_empty() {
        return None;
    }
    let server = if value.contains('=') {
        let mut http = None;
        let mut https = None;
        for part in value.split(';') {
            if let Some(rest) = part.trim().strip_prefix("https=") {
                https = Some(rest.to_string());
            } else if let Some(rest) = part.trim().strip_prefix("http=") {
                http = Some(rest.to_string());
            }
        }
        https.or(http)?
    } else {
        value.to_string()
    };
    let server = server.trim().trim_end_matches('/').to_string();
    if server.is_empty() {
        return None;
    }
    if server.contains("://") {
        Some(server)
    } else {
        Some(format!("http://{server}"))
    }
}

/// True for a base URL on the local machine, which must never go through a
/// proxy.
pub fn is_loopback(base: &str) -> bool {
    let rest = base.split_once("://").map_or(base, |(_, rest)| rest);
    let authority = rest.split(['/', '?']).next().unwrap_or("");
    let host = if let Some(stripped) = authority.strip_prefix('[') {
        stripped.split(']').next().unwrap_or("")
    } else {
        authority.split(':').next().unwrap_or("")
    };
    host == "localhost" || host == "::1" || host.starts_with("127.")
}

/// Reads a response body, capped at `limit` bytes.
pub fn read_body(resp: ureq::Response, limit: u64) -> Result<String, String> {
    let mut body = String::new();
    resp.into_reader()
        .take(limit)
        .read_to_string(&mut body)
        .map_err(|e| e.to_string())?;
    Ok(body)
}

/// Percent-encodes query/form parameters; spaces become `%20`.
pub fn urlencode(params: &[(&str, &str)]) -> String {
    let mut out = String::new();
    for (k, v) in params {
        if !out.is_empty() {
            out.push('&');
        }
        out.push_str(&escape(k));
        out.push('=');
        out.push_str(&escape(v));
    }
    out
}

fn escape(s: &str) -> String {
    const HEX: &[u8; 16] = b"0123456789ABCDEF";
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(b as char)
            }
            _ => {
                out.push('%');
                out.push(HEX[(b >> 4) as usize] as char);
                out.push(HEX[(b & 0xf) as usize] as char);
            }
        }
    }
    out
}

/// Decodes `%XX` escapes and `+` in a query string.
pub fn percent_decode(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'%' if i + 2 < bytes.len() => {
                let hex = std::str::from_utf8(&bytes[i + 1..i + 3]).unwrap_or("");
                match u8::from_str_radix(hex, 16) {
                    Ok(b) => {
                        out.push(b);
                        i += 3;
                    }
                    Err(_) => {
                        out.push(b'%');
                        i += 1;
                    }
                }
            }
            b'+' => {
                out.push(b' ');
                i += 1;
            }
            b => {
                out.push(b);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).to_string()
}

/// Parses a query string into decoded key/value pairs.
pub fn parse_query(query: &str) -> Vec<(String, String)> {
    query
        .split('&')
        .filter(|p| !p.is_empty())
        .map(|pair| {
            let (k, v) = pair.split_once('=').unwrap_or((pair, ""));
            (percent_decode(k), percent_decode(v))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encodes_and_decodes_query_values() {
        assert_eq!(urlencode(&[("q", "Roy Bee")]), "q=Roy%20Bee");
        assert_eq!(percent_decode("Roy%20Bee+caf%C3%A9"), "Roy Bee café");
        assert_eq!(
            parse_query("code=abc&state=x%20y"),
            vec![
                ("code".to_string(), "abc".to_string()),
                ("state".to_string(), "x y".to_string())
            ]
        );
    }

    #[test]
    fn detects_loopback_bases() {
        assert!(is_loopback("http://127.0.0.1:8888/callback"));
        assert!(is_loopback("http://localhost:3000"));
        assert!(is_loopback("http://[::1]:80"));
        assert!(!is_loopback("https://api.spotify.com/v1"));
    }

    #[test]
    fn masks_proxy_credentials() {
        assert_eq!(
            mask_proxy("http://user:secret@127.0.0.1:7890"),
            "http://127.0.0.1:7890"
        );
        assert_eq!(mask_proxy("http://127.0.0.1:7890"), "http://127.0.0.1:7890");
        assert_eq!(mask_proxy("127.0.0.1:7890"), "127.0.0.1:7890");
    }

    #[test]
    fn reads_the_windows_proxy_setting() {
        assert!(proxy_enabled("    ProxyEnable    REG_DWORD    0x1\n"));
        assert!(!proxy_enabled("    ProxyEnable    REG_DWORD    0x0\n"));
        assert!(!proxy_enabled("ERROR: not found"));

        assert_eq!(
            parse_proxy_server("http=127.0.0.1:7890;https=127.0.0.1:7890").as_deref(),
            Some("http://127.0.0.1:7890")
        );
        assert_eq!(
            parse_proxy_server("https=proxy.local:8443").as_deref(),
            Some("http://proxy.local:8443")
        );
        assert_eq!(
            parse_proxy_server("127.0.0.1:10809").as_deref(),
            Some("http://127.0.0.1:10809")
        );
        assert_eq!(
            parse_proxy_server("socks5://127.0.0.1:1080").as_deref(),
            Some("socks5://127.0.0.1:1080")
        );
        assert_eq!(parse_proxy_server("  "), None);
    }
}
