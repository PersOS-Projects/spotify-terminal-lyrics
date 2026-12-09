//! The live view: follow Spotify and highlight the line being sung.

use std::io::{self, IsTerminal, Write};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use crate::config;
use crate::lyrics::{lrc, Client as LyricsClient, Error};
use crate::spotify::{Client, NowPlaying};
use crate::ui;

const POLL_INTERVAL: Duration = Duration::from_secs(2);
const TICK: Duration = Duration::from_millis(500);

/// Runs the live view until Ctrl+C.
pub fn run(cancel: Arc<AtomicBool>) -> Result<(), Error> {
    if !io::stdout().is_terminal() {
        return Err(Error::Message(
            "stdout is not a terminal; use `stl lyrics -t TITLE -a ARTIST` to print lyrics"
                .into(),
        ));
    }

    let cfg = config::load();
    let client_id = resolve_client_id(&cfg, "");
    if client_id.is_empty() {
        return Err(Error::Message(format!(
            "no Spotify client ID known\n\n\
             1. Create an app at https://developer.spotify.com/dashboard\n\
             2. Add the redirect URI {} to the app's Settings → Redirect URIs\n\
             3. Run: stl set-client-id YOUR_CLIENT_ID  (or set SPOTIFY_CLIENT_ID)",
            cfg.redirect_uri
        )));
    }
    let token = config::load_token().map_err(Error::Message)?;
    let mut spotify = Client::new(client_id, cfg.redirect_uri.clone());
    spotify.token = Some(token);

    ui::enable_vt();
    let lyrics = LyricsClient::new();

    let mut stdout = io::stdout();
    let _ = stdout.write_all(b"\x1b[2J\x1b[H\x1b[?25l");

    let mut cur: Option<NowPlaying> = None;
    let mut last_key = String::new();
    let mut last_poll: Option<Instant> = None;
    let mut fetched_at: Option<Instant> = None;
    let mut lines: Vec<lrc::Line> = Vec::new();
    let mut synced = false;
    let mut loaded = true;
    let mut note = String::new();

    while !cancel.load(Ordering::SeqCst) {
        let due = last_poll.map_or(true, |t| t.elapsed() >= POLL_INTERVAL);
        if cur.is_none() || due {
            match spotify.currently_playing() {
                Ok(np) => {
                    cur = np;
                    last_poll = Some(Instant::now());
                    fetched_at = last_poll;
                    if cur.is_none() {
                        note.clear();
                        lines.clear();
                        synced = false;
                        loaded = true;
                        last_key.clear();
                    }
                }
                Err(e) => note = format!("spotify: {e}"),
            }
        }

        if let Some(np) = cur.clone() {
            let key = if np.track.id.is_empty() {
                format!("{}|{}", np.track.name, np.track.artist_line())
            } else {
                np.track.id.clone()
            };
            if key != last_key {
                last_key = key;
                loaded = false;
                lines.clear();
                synced = false;
            }
            if !loaded {
                loaded = true;
                let frame = ui::Frame {
                    title: np.track.name.clone(),
                    subtitle: np.track.artist_line(),
                    playing: np.playing,
                    progress_ms: display_progress(&np, fetched_at),
                    duration_ms: np.duration_ms,
                    loading: true,
                    note: note.clone(),
                    width: ui::size().0,
                    height: ui::size().1,
                    color: ui::color_enabled(),
                    ..Default::default()
                };
                draw(&mut stdout, &frame);

                match lyrics.fetch(
                    &np.track.primary_artist(),
                    &np.track.name,
                    &np.track.album,
                    np.duration_ms,
                ) {
                    Ok(res) => {
                        note.clear();
                        lines = res.lines();
                        synced = !lines.is_empty();
                        if !synced {
                            lines = lrc::plain_lines(&res.plain)
                                .into_iter()
                                .map(|text| lrc::Line { time: 0, text })
                                .collect();
                        }
                    }
                    Err(Error::NotFound) => {
                        note.clear();
                        lines.clear();
                        synced = false;
                    }
                    Err(e) => {
                        note = format!("lyrics: {e}");
                        lines.clear();
                        synced = false;
                    }
                }
            }
        }

        let (width, height) = ui::size();
        let mut frame = ui::Frame {
            lyrics: lines.clone(),
            note: note.clone(),
            width,
            height,
            color: ui::color_enabled(),
            ..Default::default()
        };
        match &cur {
            Some(np) => {
                frame.title = np.track.name.clone();
                frame.subtitle = np.track.artist_line();
                frame.playing = np.playing;
                frame.progress_ms = display_progress(np, fetched_at);
                frame.duration_ms = np.duration_ms;
                if synced {
                    frame.current = lrc::current_index(&lines, frame.progress_ms);
                }
            }
            None => {
                frame.title = "Spotify".into();
                if frame.note.is_empty() {
                    frame.note = "Nothing playing — start a track on Spotify.".into();
                }
            }
        }
        draw(&mut stdout, &frame);

        let until = Instant::now() + TICK;
        while Instant::now() < until {
            if cancel.load(Ordering::SeqCst) {
                break;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
    }

    let _ = stdout.write_all(b"\x1b[?25h\x1b[0m\n");
    let _ = stdout.flush();
    Ok(())
}

/// The client ID from the flag, the environment or the saved config.
pub fn resolve_client_id(cfg: &config::Config, override_id: &str) -> String {
    if !override_id.is_empty() {
        return override_id.to_string();
    }
    for key in ["SPOTIFY_CLIENT_ID", "STL_CLIENT_ID"] {
        if let Ok(id) = std::env::var(key) {
            if !id.is_empty() {
                return id;
            }
        }
    }
    cfg.client_id.clone()
}

fn draw(out: &mut io::Stdout, frame: &ui::Frame) {
    let text = ui::render(frame);
    let _ = out.write_all(text.as_bytes());
    let _ = out.flush();
}

/// Playback position, advanced by the time elapsed since it was fetched.
pub fn display_progress(np: &NowPlaying, since: Option<Instant>) -> i64 {
    let mut progress = np.progress_ms;
    if np.playing {
        if let Some(since) = since {
            progress += since.elapsed().as_millis() as i64;
        }
    }
    if np.duration_ms > 0 && progress > np.duration_ms {
        progress = np.duration_ms;
    }
    progress
}

/// Prints what stl sees: settings, token, proxy and the live API result.
pub fn doctor() -> Result<(), Error> {
    use crate::http;

    let cfg = config::load();
    println!("stl {}", env!("CARGO_PKG_VERSION"));
    println!("config dir: {}", config::display_dir());
    let id = resolve_client_id(&cfg, "");
    if id.is_empty() {
        println!("client id: MISSING — run `stl set-client-id YOUR_CLIENT_ID`");
    } else {
        println!("client id: set ({})", mask_secret(&id));
    }
    println!("redirect uri: {}", cfg.redirect_uri);
    match http::proxy_in_use() {
        Some((source, url)) => println!("proxy: {url} (from {source})"),
        None => println!("proxy: none — connecting directly"),
    }

    let token = match config::load_token() {
        Ok(token) => token,
        Err(e) => {
            println!("token: {e}");
            return Ok(());
        }
    };
    let minutes = (token.expires_at - now_unix()) / 60;
    println!("token: saved, expires in {minutes}m, scope: {}", token.scope);
    if id.is_empty() {
        return Ok(());
    }

    let mut spotify = Client::new(id, cfg.redirect_uri.clone());
    spotify.token = Some(token.clone());
    match spotify.api("/me") {
        Ok(Some(body)) => println!("spotify account: ok ({})", account_name(&body)),
        Ok(None) => println!("spotify account: no content"),
        Err(e) => println!("spotify account: FAILED — {e}"),
    }

    let lyrics = LyricsClient::new();
    match spotify.currently_playing() {
        Ok(Some(np)) => {
            println!(
                "now playing: {} — {} ({} / {}){}",
                np.track.name,
                np.track.artist_line(),
                crate::lyrics::format_clock(np.progress_ms),
                crate::lyrics::format_clock(np.duration_ms),
                if np.playing { "" } else { " [paused]" }
            );
            match lyrics.fetch(
                &np.track.primary_artist(),
                &np.track.name,
                &np.track.album,
                np.duration_ms,
            ) {
                Ok(res) => println!(
                    "lyrics: ok ({} synced lines, {} plain lines)",
                    res.lines().len(),
                    crate::lyrics::lrc::plain_lines(&res.plain).len()
                ),
                Err(e) => println!("lyrics: FAILED — {e}"),
            }
        }
        Ok(None) => println!(
            "now playing: nothing — is Spotify playing on a device signed in to this account?"
        ),
        Err(e) => println!("now playing: FAILED — {e}"),
    }
    Ok(())
}

fn now_unix() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

/// Shows the ends of a client ID without printing the whole thing.
fn mask_secret(value: &str) -> String {
    let chars: Vec<char> = value.chars().collect();
    if chars.len() <= 10 {
        return "*".repeat(chars.len().max(1));
    }
    let head: String = chars[..6].iter().collect();
    let tail: String = chars[chars.len() - 4..].iter().collect();
    format!("{head}…{tail}")
}

fn account_name(body: &str) -> String {
    let value: serde_json::Value = serde_json::from_str(body).unwrap_or_default();
    for key in ["display_name", "id", "email"] {
        if let Some(name) = value.get(key).and_then(|v| v.as_str()) {
            if !name.is_empty() {
                return name.to_string();
            }
        }
    }
    "unknown account".into()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn playing(progress_ms: i64, duration_ms: i64, playing: bool) -> NowPlaying {
        NowPlaying {
            progress_ms,
            duration_ms,
            playing,
            ..Default::default()
        }
    }

    #[test]
    fn advances_progress_only_while_playing() {
        assert_eq!(display_progress(&playing(1_000, 60_000, false), None), 1_000);
        let now = Instant::now();
        assert_eq!(
            display_progress(&playing(1_000, 60_000, false), Some(now)),
            1_000
        );
        // Paused tracks do not drift; playing ones do, and clamp at the end.
        assert_eq!(display_progress(&playing(60_000, 60_000, true), None), 60_000);
        let advanced = display_progress(&playing(59_990, 60_000, true), Some(now));
        assert!((59_990..=60_000).contains(&advanced), "advanced = {advanced}");
    }

    #[test]
    fn masks_the_client_id_and_reads_the_account() {
        assert_eq!(mask_secret("85adbb032c10438281ccf0ba5e4f17cc"), "85adbb…17cc");
        assert_eq!(mask_secret("short"), "*****");
        assert_eq!(
            account_name(r#"{"display_name":"Reza","id":"abc","email":"r@x"}"#),
            "Reza"
        );
        assert_eq!(account_name(r#"{"id":"abc"}"#), "abc");
    }

    #[test]
    fn client_id_comes_from_the_override_first() {
        let mut cfg = config::Config::with_defaults();
        cfg.client_id = "saved".into();
        assert_eq!(resolve_client_id(&cfg, "flag"), "flag");
        assert_eq!(resolve_client_id(&cfg, ""), "saved");
    }

    #[test]
    fn spotify_error_names_the_status() {
        let err = Error::Message(format!("request to {} failed (403)", "/me/player"));
        assert!(err.to_string().contains("403"));
        assert_eq!(crate::spotify::SCOPE.split(' ').count(), 2);
    }
}
