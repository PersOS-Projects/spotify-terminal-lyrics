//! LRCLIB client: look a track up by name and fall back to search.

use std::fmt;

use serde::Deserialize;

use super::lrc::{self, Line};
use crate::http;

pub const DEFAULT_BASE: &str = "https://lrclib.net/api";

/// User agent sent to LRCLIB.
pub fn user_agent() -> String {
    format!(
        "stl/{} (https://github.com/PersOS-Projects/spotify-terminal-lyrics)",
        env!("CARGO_PKG_VERSION")
    )
}

/// Error returned by [`Client::fetch`].
#[derive(Debug)]
pub enum Error {
    /// LRCLIB has no lyrics for the track.
    NotFound,
    /// Anything else: bad input, network failure, unexpected response.
    Message(String),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::NotFound => write!(f, "no lyrics found"),
            Error::Message(m) => write!(f, "{m}"),
        }
    }
}

impl std::error::Error for Error {}

fn message(e: impl fmt::Display) -> Error {
    Error::Message(e.to_string())
}

/// One track entry as returned by LRCLIB.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Track {
    pub id: i64,
    pub track_name: String,
    pub artist_name: String,
    pub album_name: String,
    pub duration: f64,
    pub instrumental: bool,
    pub plain_lyrics: String,
    pub synced_lyrics: String,
}

/// A lyrics result for one track.
#[derive(Clone, Debug, Default)]
#[allow(dead_code)] // descriptive fields of the lookup, not all shown yet
pub struct Lyrics {
    pub track_name: String,
    pub artist_name: String,
    pub album_name: String,
    /// Track length in milliseconds.
    pub duration_ms: i64,
    pub instrumental: bool,
    pub plain: String,
    pub synced: String,
    pub source: String,
}

impl Lyrics {
    /// Parsed synced lyrics; empty when the track has no timings.
    pub fn lines(&self) -> Vec<Line> {
        if self.synced.is_empty() {
            Vec::new()
        } else {
            lrc::parse_lrc(&self.synced)
        }
    }
}

/// LRCLIB API client.
pub struct Client {
    base: String,
    agent: ureq::Agent,
}

impl Default for Client {
    fn default() -> Self {
        Self::new()
    }
}

impl Client {
    pub fn new() -> Self {
        Self::with_base(DEFAULT_BASE)
    }

    /// A client pointed at another API base, for tests and mirrors.
    pub fn with_base(base: impl Into<String>) -> Self {
        let base = base.into();
        let agent = if http::is_loopback(&base) {
            http::direct_agent(20)
        } else {
            http::agent(20)
        };
        Self { base, agent }
    }

    /// Looks up lyrics for a track, preferring time-synced ones. `album` may be
    /// empty; `duration_ms` is 0 when unknown.
    pub fn fetch(
        &self,
        artist: &str,
        title: &str,
        album: &str,
        duration_ms: i64,
    ) -> Result<Lyrics, Error> {
        let title = title.trim();
        if title.is_empty() {
            return Err(Error::Message("track title is required".into()));
        }
        let artist = artist.trim();
        let album = album.trim();

        let mut q: Vec<(&str, String)> = vec![("track_name", title.to_string())];
        if !artist.is_empty() {
            q.push(("artist_name", artist.to_string()));
        }
        if !album.is_empty() {
            q.push(("album_name", album.to_string()));
        }
        if duration_ms > 0 {
            q.push(("duration", (duration_ms as f64 / 1000.0).round().to_string()));
        }

        let mut get_err = None;
        match self.get(&format!("{}/get?{}", self.base, pairs(&q))) {
            Err(e) => get_err = Some(e),
            Ok(res) => {
                if let Some(r) = best_of(&res, title, artist, duration_ms) {
                    return Ok(to_lyrics(r));
                }
            }
        }

        let mut sq: Vec<(&str, String)> = Vec::new();
        if !artist.is_empty() {
            sq.push(("q", format!("{artist} {title}")));
            sq.push(("artist_name", artist.to_string()));
        } else {
            sq.push(("q", title.to_string()));
        }
        sq.push(("track_name", title.to_string()));

        let res = match self.get(&format!("{}/search?{}", self.base, pairs(&sq))) {
            Ok(res) => res,
            Err(e) => {
                return Err(match get_err {
                    Some(first) => message(format!("lookup failed: {first}; search failed: {e}")),
                    None => e,
                })
            }
        };
        match best_of(&res, title, artist, duration_ms) {
            Some(r) => Ok(to_lyrics(r)),
            None => Err(get_err.unwrap_or(Error::NotFound)),
        }
    }

    /// GETs one URL and decodes the object or array response. A 404 yields an
    /// empty list.
    fn get(&self, url: &str) -> Result<Vec<Track>, Error> {
        let resp = match self
            .agent
            .get(url)
            .set("User-Agent", &user_agent())
            .set("Accept", "application/json")
            .call()
        {
            Ok(r) => r,
            Err(ureq::Error::Status(404, _)) => return Ok(Vec::new()),
            Err(ureq::Error::Status(code, _)) => {
                return Err(message(format!("lrclib returned status {code}")))
            }
            Err(e) => return Err(message(e)),
        };

        let body = http::read_body(resp, 8 << 20).map_err(message)?;
        if body.trim().is_empty() {
            return Ok(Vec::new());
        }
        let value: serde_json::Value = serde_json::from_str(&body).map_err(message)?;
        if value.is_array() {
            serde_json::from_value(value).map_err(message)
        } else {
            serde_json::from_value::<Track>(value)
                .map(|r| vec![r])
                .map_err(message)
        }
    }
}

fn pairs(q: &[(&str, String)]) -> String {
    let params: Vec<(&str, &str)> = q.iter().map(|(k, v)| (*k, v.as_str())).collect();
    http::urlencode(&params)
}

/// Picks the result closest in duration that matches title and artist,
/// preferring entries with synced lyrics.
fn best_of<'a>(
    res: &'a [Track],
    title: &str,
    artist: &str,
    duration_ms: i64,
) -> Option<&'a Track> {
    let mut best: Option<&Track> = None;
    let mut best_score = f64::NEG_INFINITY;
    for r in res {
        if r.synced_lyrics.is_empty() && r.plain_lyrics.is_empty() {
            continue;
        }
        let mut score = 0.0;
        if duration_ms > 0 && r.duration > 0.0 {
            score -= (r.duration - duration_ms as f64 / 1000.0).abs();
        }
        if fuzzy_equal(&r.track_name, title) {
            score += 5.0;
        }
        if fuzzy_equal(&r.artist_name, artist) {
            score += 3.0;
        }
        if !r.synced_lyrics.is_empty() {
            score += 1.0;
        }
        if score > best_score {
            best_score = score;
            best = Some(r);
        }
    }
    best
}

fn fuzzy_equal(a: &str, b: &str) -> bool {
    let (a, b) = (a.trim(), b.trim());
    !a.is_empty() && !b.is_empty() && a.eq_ignore_ascii_case(b)
}

fn to_lyrics(r: &Track) -> Lyrics {
    Lyrics {
        track_name: r.track_name.clone(),
        artist_name: r.artist_name.clone(),
        album_name: r.album_name.clone(),
        duration_ms: (r.duration * 1000.0).round() as i64,
        instrumental: r.instrumental,
        plain: r.plain_lyrics.clone(),
        synced: r.synced_lyrics.clone(),
        source: "lrclib.net".into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fetch_uses_get_endpoint() {
        let base = crate::testserver::serve(|target| {
            assert!(target.starts_with("/get?"), "path = {target:?}");
            assert!(target.contains("track_name=Song"), "query = {target:?}");
            assert!(target.contains("duration=201"), "query = {target:?}");
            (
                200,
                r#"{"id":1,"trackName":"Song","artistName":"Artist","albumName":"Album",
                    "duration":200.5,"instrumental":false,"plainLyrics":"plain",
                    "syncedLyrics":"[00:01.00] hi"}"#
                    .to_string(),
            )
        });

        let got = Client::with_base(base)
            .fetch("Artist", "Song", "Album", 200_500)
            .unwrap();
        assert!(!got.synced.is_empty() && got.plain == "plain");
        assert_eq!(got.duration_ms, 200_500);
        let lines = got.lines();
        assert_eq!(lines.len(), 1);
        assert_eq!(lines[0].text, "hi");
    }

    #[test]
    fn fetch_falls_back_to_search() {
        let base = crate::testserver::serve(|target| {
            if target.starts_with("/get") {
                (404, r#"{"code":404,"name":"NotFoundException"}"#.to_string())
            } else {
                (
                    200,
                    r#"[
                        {"id":1,"trackName":"Other","artistName":"Someone","duration":10,"plainLyrics":"no"},
                        {"id":2,"trackName":"Song","artistName":"Artist","duration":180,"syncedLyrics":"[00:01.00] yes"}
                    ]"#
                        .to_string(),
                )
            }
        });

        let got = Client::with_base(base)
            .fetch("Artist", "Song", "", 180_000)
            .unwrap();
        assert!(!got.synced.is_empty());
        assert_eq!(got.track_name, "Song");
    }

    #[test]
    fn fetch_reports_not_found() {
        let base = crate::testserver::serve(|_| (404, "{}".to_string()));
        let err = Client::with_base(base)
            .fetch("Nobody", "Nothing", "", 0)
            .unwrap_err();
        assert!(matches!(err, Error::NotFound), "err = {err:?}");
    }

    #[test]
    fn best_of_prefers_duration_and_synced() {
        let res = vec![
            Track {
                track_name: "Song".into(),
                artist_name: "Artist".into(),
                duration: 100.0,
                plain_lyrics: "p".into(),
                ..Default::default()
            },
            Track {
                track_name: "Song".into(),
                artist_name: "Artist".into(),
                duration: 180.0,
                synced_lyrics: "[00:01.00] s".into(),
                ..Default::default()
            },
        ];
        let got = best_of(&res, "Song", "Artist", 181_000).expect("a match");
        assert!(!got.synced_lyrics.is_empty());
    }
}
