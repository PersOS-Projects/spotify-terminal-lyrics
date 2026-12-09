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

/// The proxy from `HTTPS_PROXY`/`ALL_PROXY` (and lowercase variants), if set.
fn proxy_from_env() -> Option<ureq::Proxy> {
    for key in ["HTTPS_PROXY", "https_proxy", "ALL_PROXY", "all_proxy"] {
        if let Ok(value) = std::env::var(key) {
            let value = value.trim();
            if value.is_empty() {
                continue;
            }
            if let Ok(proxy) = ureq::Proxy::new(value) {
                return Some(proxy);
            }
        }
    }
    None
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
}
