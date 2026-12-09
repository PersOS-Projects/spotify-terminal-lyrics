//! Spotify OAuth (PKCE) and the currently-playing API.

use std::io::{Read, Write};
use std::net::TcpListener;
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use base64::Engine as _;
use rand::RngCore;
use serde::Deserialize;
use sha2::{Digest, Sha256};

use crate::config::Token;
use crate::http;

pub const AUTH_URL: &str = "https://accounts.spotify.com/authorize";
pub const TOKEN_URL: &str = "https://accounts.spotify.com/api/token";
pub const API_BASE: &str = "https://api.spotify.com/v1";
pub const SCOPE: &str = "user-read-currently-playing user-read-playback-state";

/// How long the browser login may take before it is abandoned.
const LOGIN_TIMEOUT: Duration = Duration::from_secs(300);

/// A track now playing on Spotify.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Track {
    pub id: String,
    pub name: String,
    pub artists: Vec<String>,
    pub album: String,
}

impl Track {
    pub fn artist_line(&self) -> String {
        self.artists.join(", ")
    }

    pub fn primary_artist(&self) -> String {
        self.artists.first().cloned().unwrap_or_default()
    }
}

/// A snapshot of the user's playback.
#[derive(Clone, Debug, Default)]
pub struct NowPlaying {
    pub track: Track,
    pub progress_ms: i64,
    pub duration_ms: i64,
    pub playing: bool,
}

/// Spotify Web API client.
pub struct Client {
    pub client_id: String,
    pub redirect_uri: String,
    pub token: Option<Token>,
    api_base: String,
    http: ureq::Agent,
}

impl Client {
    pub fn new(client_id: impl Into<String>, redirect_uri: impl Into<String>) -> Self {
        Self {
            client_id: client_id.into(),
            redirect_uri: redirect_uri.into(),
            token: None,
            api_base: API_BASE.to_string(),
            http: http::agent(20),
        }
    }

    /// Points the client at another API base, for tests.
    #[cfg(test)]
    pub fn with_api_base(mut self, base: impl Into<String>) -> Self {
        self.api_base = base.into();
        if http::is_loopback(&self.api_base) {
            self.http = http::direct_agent(20);
        }
        self
    }

    /// Runs the Authorization Code + PKCE flow in the browser.
    pub fn login(&mut self, cancel: Arc<AtomicBool>) -> Result<Token, String> {
        let verifier = random_string(64);
        let state = random_string(16);
        let authorize = authorize_url(
            &self.client_id,
            &self.redirect_uri,
            &state,
            &code_challenge(&verifier),
        );

        let (authority, path) = split_redirect(&self.redirect_uri)?;
        let listener = TcpListener::bind(&authority)
            .map_err(|e| format!("could not listen on {authority} (is something using that port?): {e}"))?;
        listener.set_nonblocking(true).map_err(|e| e.to_string())?;

        println!("Opening your browser to authorize with Spotify…");
        println!("If nothing opens, visit this URL manually:");
        println!();
        println!("{authorize}");
        println!();
        open_browser(&authorize);

        let deadline = Instant::now() + LOGIN_TIMEOUT;
        let code = loop {
            if cancel.load(Ordering::SeqCst) {
                return Err("login cancelled".into());
            }
            if Instant::now() > deadline {
                return Err("login was cancelled or timed out".into());
            }
            let (mut stream, _) = match listener.accept() {
                Ok(pair) => pair,
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                    std::thread::sleep(Duration::from_millis(100));
                    continue;
                }
                Err(e) => return Err(format!("could not accept login callback: {e}")),
            };
            let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
            let mut buf = [0u8; 4096];
            let n = stream.read(&mut buf).unwrap_or(0);
            let request = String::from_utf8_lossy(&buf[..n]).to_string();
            let target = request
                .lines()
                .next()
                .and_then(|l| l.split_whitespace().nth(1))
                .unwrap_or("/");
            let (req_path, query) = target.split_once('?').unwrap_or((target, ""));
            if req_path != path {
                respond(&mut stream, 404, "Not found", "Wrong path.");
                continue;
            }
            let params = http::parse_query(query);
            let get = |key: &str| {
                params
                    .iter()
                    .find(|(k, _)| k == key)
                    .map(|(_, v)| v.clone())
            };
            if get("state").as_deref() != Some(state.as_str()) {
                respond(&mut stream, 400, "Login failed", "State mismatch, please retry.");
                return Err("login state mismatch, please retry".into());
            }
            if let Some(error) = get("error") {
                respond(&mut stream, 400, "Login failed", "Spotify rejected the request.");
                return Err(format!("authorization failed: {error}"));
            }
            let Some(code) = get("code") else {
                respond(&mut stream, 400, "Login failed", "Callback had no code.");
                return Err("authorization callback had no code".into());
            };
            respond(
                &mut stream,
                200,
                "Logged in",
                "You can close this tab and go back to the terminal.",
            );
            break code;
        };

        let token = self.token_request(&[
            ("grant_type", "authorization_code"),
            ("code", &code),
            ("redirect_uri", &self.redirect_uri),
            ("client_id", &self.client_id),
            ("code_verifier", &verifier),
        ])?;
        self.token = Some(token.clone());
        Ok(token)
    }

    /// Exchanges the refresh token for a new access token.
    pub fn refresh(&mut self) -> Result<(), String> {
        let refresh_token = self
            .token
            .as_ref()
            .map(|t| t.refresh_token.clone())
            .filter(|t| !t.is_empty())
            .ok_or("no refresh token saved; run `stl login` first")?;
        let mut token = self.token_request(&[
            ("grant_type", "refresh_token"),
            ("refresh_token", &refresh_token),
            ("client_id", &self.client_id),
        ])?;
        if token.refresh_token.is_empty() {
            token.refresh_token = refresh_token;
        }
        self.token = Some(token);
        Ok(())
    }

    fn access_token(&mut self) -> Result<String, String> {
        let token = self
            .token
            .as_ref()
            .ok_or("not logged in; run `stl login` first")?;
        if now_unix() >= token.expires_at {
            self.refresh()?;
        }
        Ok(self
            .token
            .as_ref()
            .map(|t| t.access_token.clone())
            .unwrap_or_default())
    }

    fn token_request(&self, form: &[(&str, &str)]) -> Result<Token, String> {
        let body = http::urlencode(form);
        let response = self
            .http
            .post(TOKEN_URL)
            .set("Content-Type", "application/x-www-form-urlencoded")
            .send_string(&body);
        match response {
            Ok(resp) => parse_token(&http::read_body(resp, 64 << 10)?),
            Err(ureq::Error::Status(code, resp)) => {
                let text = http::read_body(resp, 4096).unwrap_or_default();
                Err(format!("token request failed ({code}): {}", text.trim()))
            }
            Err(e) => Err(format!("token request failed: {e}")),
        }
    }

    /// Returns the current track, or `None` when nothing is playing.
    pub fn currently_playing(&mut self) -> Result<Option<NowPlaying>, String> {
        let body = self.api_get("/me/player/currently-playing")?;
        match body {
            None => Ok(None),
            Some(body) => parse_now_playing(&body),
        }
    }

    /// GETs one API path, for diagnostics; `None` on 204.
    pub fn api(&mut self, path: &str) -> Result<Option<String>, String> {
        self.api_get(path)
    }

    fn api_get(&mut self, path: &str) -> Result<Option<String>, String> {
        let token = self.access_token()?;
        let mut status = 0;
        let mut body = String::new();
        for attempt in 0..2 {
            let url = format!("{}{}", self.api_base, path);
            let response = self.http.get(&url).set("Authorization", &format!("Bearer {token}")).call();
            match response {
                Ok(resp) => {
                    status = resp.status();
                    body = http::read_body(resp, 1 << 20)?;
                    break;
                }
                Err(ureq::Error::Status(code, resp)) => {
                    status = code;
                    body = http::read_body(resp, 1 << 20).unwrap_or_default();
                    if code == 401 && attempt == 0 {
                        self.refresh()?;
                        let token = self.access_token()?;
                        let url = format!("{}{}", self.api_base, path);
                        if let Ok(resp) = self
                            .http
                            .get(&url)
                            .set("Authorization", &format!("Bearer {token}"))
                            .call()
                        {
                            status = resp.status();
                            body = http::read_body(resp, 1 << 20)?;
                            break;
                        }
                        continue;
                    }
                    break;
                }
                Err(e) => return Err(format!("request to {path} failed: {e}")),
            }
        }
        if status == 204 {
            return Ok(None);
        }
        if status != 200 {
            return Err(format!("request to {path} failed ({status})"));
        }
        Ok(Some(body))
    }
}

fn now_unix() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

fn random_string(bytes: usize) -> String {
    let mut buf = vec![0u8; bytes];
    rand::thread_rng().fill_bytes(&mut buf);
    base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(buf)
}

/// The S256 code challenge for a PKCE verifier.
pub fn code_challenge(verifier: &str) -> String {
    let digest = Sha256::digest(verifier.as_bytes());
    base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(digest)
}

/// The URL the user's browser is sent to.
pub fn authorize_url(client_id: &str, redirect_uri: &str, state: &str, challenge: &str) -> String {
    let query = http::urlencode(&[
        ("response_type", "code"),
        ("client_id", client_id),
        ("scope", SCOPE),
        ("redirect_uri", redirect_uri),
        ("state", state),
        ("code_challenge_method", "S256"),
        ("code_challenge", challenge),
    ]);
    format!("{AUTH_URL}?{query}")
}

/// Splits a redirect URI into the `host:port` to listen on and its path.
fn split_redirect(uri: &str) -> Result<(String, String), String> {
    let rest = uri
        .split_once("://")
        .map(|(_, rest)| rest)
        .ok_or_else(|| format!("invalid redirect URI {uri:?}"))?;
    let (authority, path) = match rest.find('/') {
        Some(i) => (&rest[..i], &rest[i..]),
        None => (rest, ""),
    };
    if authority.is_empty() || path.is_empty() {
        return Err(format!("invalid redirect URI {uri:?}"));
    }
    Ok((authority.to_string(), path.to_string()))
}

fn respond(stream: &mut std::net::TcpStream, status: u16, title: &str, message: &str) {
    let body = format!("<html><body><h2>{title}</h2>{message}</body></html>");
    let reason = match status {
        200 => "OK",
        400 => "Bad Request",
        _ => "Not Found",
    };
    let response = format!(
        "HTTP/1.1 {status} {reason}\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    let _ = stream.write_all(response.as_bytes());
}

/// The program and arguments that open `url` in the default browser.
///
/// The URL is always a single argument: passing it through a shell splits the
/// query string at `&`, which is what broke the Windows login.
fn browser_command(url: &str) -> (&'static str, Vec<String>) {
    #[cfg(target_os = "windows")]
    {
        (
            "rundll32",
            vec!["url.dll,FileProtocolHandler".to_string(), url.to_string()],
        )
    }
    #[cfg(target_os = "macos")]
    {
        ("open", vec![url.to_string()])
    }
    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    {
        ("xdg-open", vec![url.to_string()])
    }
}

fn open_browser(url: &str) {
    let (program, args) = browser_command(url);
    let _ = Command::new(program).args(args).spawn();
}

#[derive(Debug, Default, Deserialize)]
struct TokenResponse {
    #[serde(default)]
    access_token: String,
    #[serde(default)]
    refresh_token: String,
    #[serde(default)]
    expires_in: i64,
    #[serde(default)]
    scope: String,
}

fn parse_token(body: &str) -> Result<Token, String> {
    let tr: TokenResponse =
        serde_json::from_str(body).map_err(|e| format!("unreadable token response: {e}"))?;
    if tr.access_token.is_empty() {
        return Err("token response had no access token".into());
    }
    Ok(Token {
        access_token: tr.access_token,
        refresh_token: tr.refresh_token,
        expires_at: now_unix() + tr.expires_in - 30,
        scope: tr.scope,
    })
}

fn parse_now_playing(body: &str) -> Result<Option<NowPlaying>, String> {
    #[derive(Deserialize)]
    struct Item {
        #[serde(default)]
        id: String,
        #[serde(rename = "type", default)]
        kind: String,
        #[serde(default)]
        name: String,
        #[serde(default)]
        duration_ms: i64,
        #[serde(default)]
        artists: Vec<Artist>,
        #[serde(default)]
        album: Album,
    }
    #[derive(Deserialize, Default)]
    struct Artist {
        #[serde(default)]
        name: String,
    }
    #[derive(Deserialize, Default)]
    struct Album {
        #[serde(default)]
        name: String,
    }
    #[derive(Deserialize)]
    struct Playback {
        #[serde(default)]
        is_playing: bool,
        #[serde(default)]
        progress_ms: i64,
        #[serde(default)]
        item: Option<Item>,
    }

    if body.trim().is_empty() {
        return Ok(None);
    }
    let playback: Playback =
        serde_json::from_str(body).map_err(|e| format!("unreadable playback response: {e}"))?;
    let Some(item) = playback.item else {
        return Ok(None);
    };
    if item.kind == "episode" {
        return Ok(None);
    }
    Ok(Some(NowPlaying {
        track: Track {
            id: item.id,
            name: item.name,
            artists: item.artists.into_iter().map(|a| a.name).collect(),
            album: item.album.name,
        },
        progress_ms: playback.progress_ms,
        duration_ms: item.duration_ms,
        playing: playback.is_playing,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn computes_pkce_challenge() {
        // Verifier from RFC 7636, appendix B.
        let verifier = "dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk";
        assert_eq!(
            code_challenge(verifier),
            "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM"
        );
    }

    #[test]
    fn builds_authorize_url() {
        let url = authorize_url(
            "client-1",
            "http://127.0.0.1:8888/callback",
            "state-1",
            "challenge-1",
        );
        assert!(url.starts_with("https://accounts.spotify.com/authorize?"));
        for part in [
            "response_type=code",
            "client_id=client-1",
            "state=state-1",
            "code_challenge_method=S256",
            "code_challenge=challenge-1",
        ] {
            assert!(url.contains(part), "missing {part} in {url}");
        }
        assert!(url.contains("scope=user-read-currently-playing%20user-read-playback-state"));
    }

    #[test]
    fn splits_redirect_uri() {
        assert_eq!(
            split_redirect("http://127.0.0.1:8888/callback").unwrap(),
            ("127.0.0.1:8888".to_string(), "/callback".to_string())
        );
        assert!(split_redirect("not-a-url").is_err());
    }

    #[test]
    fn opens_the_browser_with_the_whole_url() {
        // A `&` in the query must reach the browser intact; going through a
        // shell (cmd /C start) used to split it and drop client_id.
        let url = authorize_url("abc", "http://127.0.0.1:8888/callback", "s", "c");
        assert!(url.contains('&'));
        let (program, args) = browser_command(&url);
        assert_eq!(args.last().map(String::as_str), Some(url.as_str()));
        assert!(!program.contains("cmd"), "no shell: {program}");
    }

    #[test]
    fn parses_token_responses() {
        let token = parse_token(r#"{"access_token":"at","refresh_token":"rt","expires_in":3600}"#)
            .unwrap();
        assert_eq!(token.access_token, "at");
        assert_eq!(token.refresh_token, "rt");
        assert!(token.expires_at > now_unix());
        assert!(parse_token(r#"{"refresh_token":"rt"}"#).is_err());
    }

    #[test]
    fn parses_now_playing() {
        let body = r#"{
            "is_playing": true,
            "progress_ms": 83000,
            "item": {
                "id": "track-1",
                "type": "track",
                "name": "Kiss Me Again - Nightcore Mix",
                "duration_ms": 137000,
                "artists": [{"name": "Roy Bee"}],
                "album": {"name": "Kiss Me Again (Nightcore Mix)"}
            }
        }"#;
        let np = parse_now_playing(body).unwrap().expect("a track");
        assert_eq!(np.track.name, "Kiss Me Again - Nightcore Mix");
        assert_eq!(np.track.primary_artist(), "Roy Bee");
        assert_eq!(np.track.artist_line(), "Roy Bee");
        assert_eq!(np.progress_ms, 83_000);
        assert_eq!(np.duration_ms, 137_000);
        assert!(np.playing);
    }

    #[test]
    fn skips_episodes_and_empty_playback() {
        let episode = r#"{"is_playing":true,"item":{"type":"episode","name":"Podcast","duration_ms":1000}}"#;
        assert!(parse_now_playing(episode).unwrap().is_none());
        assert!(parse_now_playing("").unwrap().is_none());
        assert!(parse_now_playing(r#"{"is_playing":false,"item":null}"#)
            .unwrap()
            .is_none());
    }

    #[test]
    fn reads_currently_playing_from_the_api() {
        let base = crate::testserver::serve(|target| {
            assert_eq!(target, "/me/player/currently-playing");
            (
                200,
                r#"{"is_playing":true,"progress_ms":1000,"item":{"id":"1","type":"track","name":"Song","duration_ms":2000,"artists":[{"name":"Artist"}],"album":{"name":"Album"}}}"#.to_string(),
            )
        });
        let mut client = Client::new("id", "http://127.0.0.1:8888/callback").with_api_base(base);
        client.token = Some(Token {
            access_token: "at".into(),
            refresh_token: "rt".into(),
            expires_at: now_unix() + 3600,
            scope: SCOPE.into(),
        });
        let np = client.currently_playing().unwrap().expect("a track");
        assert_eq!(np.track.name, "Song");
    }

    #[test]
    fn treats_no_content_as_nothing_playing() {
        let base = crate::testserver::serve(|_| (204, String::new()));
        let mut client = Client::new("id", "http://127.0.0.1:8888/callback").with_api_base(base);
        client.token = Some(Token {
            access_token: "at".into(),
            refresh_token: "rt".into(),
            expires_at: now_unix() + 3600,
            scope: SCOPE.into(),
        });
        assert!(client.currently_playing().unwrap().is_none());
    }
}
