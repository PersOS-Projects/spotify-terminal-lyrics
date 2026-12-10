//! Command stl shows the lyrics of the track playing on Spotify, live in the
//! terminal, and can print lyrics for any track without logging in.

mod config;
mod http;
mod live;
mod lyrics;
mod rtl;
mod spotify;
mod ui;

#[cfg(test)]
mod testserver;

use std::io::{self, Write};
use std::process::ExitCode;
use std::sync::atomic::AtomicBool;
use std::sync::Arc;

use lyrics::{Client, Error};

const VERSION: &str = env!("CARGO_PKG_VERSION");

fn usage() -> String {
    format!(
        "stl {VERSION} — Spotify lyrics in your terminal

Usage:
  stl                     Live lyrics for the track playing on Spotify.
  stl lyrics -t TITLE -a ARTIST
                          Print lyrics for a track (no Spotify login needed).
  stl login               Authorize stl with Spotify (opens your browser).
  stl logout              Forget the saved Spotify token.
  stl set-client-id ID    Save your Spotify app client ID.
  stl doctor              Show settings, token, proxy and what the API returns.
  stl version             Print the version.
  stl help                Show this help.

Run \"stl lyrics -h\" for the options of the lyrics command.
"
    )
}

const LYRICS_USAGE: &str = "\
Usage: stl lyrics -a ARTIST -t TITLE [-album ALBUM] [-duration 3:45] [-timestamps]

Flags:
  -a, -artist     Artist name.
  -t, -title      Track title.
  -album          Album name (optional, improves matching).
  -duration       Track length, e.g. 3:45 or 225 (optional).
  -timestamps     Show [m:ss] timestamps for time-synced lyrics.
  -h, -help       Show this help.
";

fn main() -> ExitCode {
    let cancel = Arc::new(AtomicBool::new(false));
    let flag = cancel.clone();
    let _ = ctrlc::set_handler(move || flag.store(true, std::sync::atomic::Ordering::SeqCst));

    let args: Vec<String> = std::env::args().skip(1).collect();
    let (cmd, rest) = match args.split_first() {
        Some((cmd, rest)) => (cmd.as_str(), rest),
        None => ("watch", &args[..]),
    };
    match run(cmd, rest, cancel) {
        Ok(code) => code,
        Err(err) => {
            eprintln!("stl: {err}");
            ExitCode::from(1)
        }
    }
}

fn run(cmd: &str, args: &[String], cancel: Arc<AtomicBool>) -> Result<ExitCode, Error> {
    match cmd {
        "watch" | "run" => live::run(cancel).map(|()| ExitCode::SUCCESS),
        "lyrics" | "print" => run_lyrics(args),
        "login" => run_login(args, cancel),
        "logout" => {
            config::clear_token().map_err(Error::Message)?;
            println!("Saved token removed.");
            Ok(ExitCode::SUCCESS)
        }
        "set-client-id" => run_set_client_id(args),
        "doctor" => live::doctor().map(|()| ExitCode::SUCCESS),
        "version" | "--version" | "-v" => print(&format!("stl {VERSION}\n")),
        "help" | "--help" | "-h" => print(&usage()),
        other => {
            eprintln!("stl: unknown command {other:?}\n\n{}", usage());
            Ok(ExitCode::from(2))
        }
    }
}

fn print(text: &str) -> Result<ExitCode, Error> {
    write_out(text.as_bytes())
}

/// Writes to stdout, treating a closed pipe (for example `stl lyrics | head`)
/// as a normal exit.
fn write_out(bytes: &[u8]) -> Result<ExitCode, Error> {
    let stdout = io::stdout();
    let mut out = stdout.lock();
    match out.write_all(bytes).and_then(|_| out.flush()) {
        Ok(()) => Ok(ExitCode::SUCCESS),
        Err(e) if e.kind() == io::ErrorKind::BrokenPipe => Ok(ExitCode::SUCCESS),
        Err(e) => Err(Error::Message(e.to_string())),
    }
}

fn run_set_client_id(args: &[String]) -> Result<ExitCode, Error> {
    let id = args.first().map(|a| a.trim()).unwrap_or("");
    if args.len() != 1 || id.is_empty() {
        return Err(Error::Message("usage: stl set-client-id ID".into()));
    }
    let mut cfg = config::load();
    cfg.client_id = id.to_string();
    config::save(&cfg).map_err(Error::Message)?;
    println!("Client ID saved in {}", config::display_dir());
    Ok(ExitCode::SUCCESS)
}

fn run_login(args: &[String], cancel: Arc<AtomicBool>) -> Result<ExitCode, Error> {
    let mut client_id = String::new();
    let mut redirect = String::new();
    let mut i = 0;
    while i < args.len() {
        let (flag, inline) = match args[i].split_once('=') {
            Some((f, v)) if f.starts_with('-') => (f, Some(v.to_string())),
            _ => (args[i].as_str(), None),
        };
        match flag {
            "-client-id" | "--client-id" => client_id = value(args, &mut i, inline)?,
            "-redirect-uri" | "--redirect-uri" => redirect = value(args, &mut i, inline)?,
            "-h" | "-help" | "--help" => {
                return print(&format!(
                    "Usage: stl login [-client-id ID] [-redirect-uri URI]\n\n\
                     Redirect URI for the Spotify app: {}\n",
                    config::DEFAULT_REDIRECT_URI
                ))
            }
            other => return Err(Error::Message(format!("unknown flag {other:?}"))),
        }
        i += 1;
    }

    let mut cfg = config::load();
    let id = live::resolve_client_id(&cfg, &client_id);
    if id.is_empty() {
        return Err(Error::Message(format!(
            "no Spotify client ID known\n\n\
             1. Create an app at https://developer.spotify.com/dashboard\n\
             2. Add the redirect URI {} to the app's Settings → Redirect URIs\n\
             3. Run: stl set-client-id YOUR_CLIENT_ID  (or set SPOTIFY_CLIENT_ID)",
            cfg.redirect_uri
        )));
    }
    let mut dirty = false;
    if !client_id.is_empty() {
        cfg.client_id = client_id;
        dirty = true;
    }
    if !redirect.is_empty() {
        cfg.redirect_uri = redirect;
        dirty = true;
    }
    if dirty {
        config::save(&cfg).map_err(Error::Message)?;
    }

    let mut client = spotify::Client::new(id, cfg.redirect_uri.clone());
    let token = client.login(cancel).map_err(Error::Message)?;
    config::save_token(&token).map_err(Error::Message)?;
    println!("Logged in. Token saved in {}", config::display_dir());
    Ok(ExitCode::SUCCESS)
}

fn value(args: &[String], i: &mut usize, inline: Option<String>) -> Result<String, Error> {
    if let Some(v) = inline {
        return Ok(v);
    }
    match args.get(*i + 1) {
        Some(v) => {
            *i += 1;
            Ok(v.clone())
        }
        None => Err(Error::Message(format!(
            "flag {} needs a value",
            args[*i]
        ))),
    }
}

fn run_lyrics(args: &[String]) -> Result<ExitCode, Error> {
    let mut artist = String::new();
    let mut title = String::new();
    let mut album = String::new();
    let mut duration = String::new();
    let mut timestamps = false;
    let mut positional: Vec<String> = Vec::new();

    let mut i = 0;
    while i < args.len() {
        let arg = args[i].as_str();
        let (flag, inline) = match arg.split_once('=') {
            Some((f, v)) if f.starts_with('-') => (f, Some(v.to_string())),
            _ => (arg, None),
        };
        match flag {
            "-a" | "-artist" | "--artist" => artist = value(args, &mut i, inline)?,
            "-t" | "-title" | "--title" => title = value(args, &mut i, inline)?,
            "-album" | "--album" => album = value(args, &mut i, inline)?,
            "-duration" | "--duration" => duration = value(args, &mut i, inline)?,
            "-timestamps" | "--timestamps" => timestamps = true,
            "-h" | "-help" | "--help" => return print(LYRICS_USAGE),
            other if other.starts_with('-') && other.len() > 1 => {
                return Err(Error::Message(format!(
                    "unknown flag {other:?}\n\n{LYRICS_USAGE}"
                )))
            }
            _ => positional.push(arg.to_string()),
        }
        i += 1;
    }

    if title.trim().is_empty() {
        if let Some(pos) = positional.first() {
            title = pos.clone();
        }
    }
    if artist.trim().is_empty() {
        if let Some(pos) = positional.get(1) {
            artist = pos.clone();
        }
    }
    if title.trim().is_empty() || artist.trim().is_empty() {
        return Err(Error::Message(
            "usage: stl lyrics -t TITLE -a ARTIST [-album ALBUM] [-duration 3:45]".into(),
        ));
    }
    let duration_ms = parse_duration(&duration)?;

    let res = Client::new().fetch(&artist, &title, &album, duration_ms)?;
    write_out(render(&res, timestamps).as_bytes())
}

fn render(res: &lyrics::Lyrics, timestamps: bool) -> String {
    let mut out = String::new();
    let lines = res.lines();
    if !lines.is_empty() {
        for line in lines {
            let text = rtl::visual_line(&line.text);
            if line.text.is_empty() {
                out.push('\n');
            } else if timestamps {
                out.push_str(&format!(
                    "[{}] {}\n",
                    lyrics::format_clock(line.time),
                    text
                ));
            } else {
                out.push_str(&text);
                out.push('\n');
            }
        }
        return out;
    }
    if res.instrumental {
        return "♪ instrumental ♪\n".into();
    }
    if !res.plain.trim().is_empty() {
        for line in lyrics::lrc::plain_lines(&res.plain) {
            for wrapped in lyrics::wrap(&line, 100) {
                out.push_str(&rtl::visual_line(&wrapped));
                out.push('\n');
            }
        }
        return out;
    }
    String::new()
}

fn parse_duration(s: &str) -> Result<i64, Error> {
    let s = s.trim();
    if s.is_empty() {
        return Ok(0);
    }
    let invalid = || Error::Message(format!("invalid duration {s:?}"));
    if let Some((mins, secs)) = s.split_once(':') {
        let mins: i64 = mins.parse().map_err(|_| invalid())?;
        let secs: f64 = secs.parse().map_err(|_| invalid())?;
        if mins < 0 || !secs.is_finite() || secs < 0.0 {
            return Err(invalid());
        }
        return Ok(mins * 60_000 + (secs * 1000.0).round() as i64);
    }
    let secs: i64 = s.parse().map_err(|_| invalid())?;
    if secs < 0 {
        return Err(invalid());
    }
    Ok(secs * 1000)
}

#[cfg(test)]
mod tests {
    use super::*;
    use lyrics::lrc::Line;
    use lyrics::Lyrics;

    #[test]
    fn parses_durations() {
        assert_eq!(parse_duration("").unwrap(), 0);
        assert_eq!(parse_duration("225").unwrap(), 225_000);
        assert_eq!(parse_duration("3:45").unwrap(), 225_000);
        assert_eq!(parse_duration("3:39.5").unwrap(), 219_500);
        assert!(parse_duration("soon").is_err());
    }

    #[test]
    fn renders_synced_lines_with_timestamps() {
        let res = Lyrics {
            synced: "[00:01.00] hi\n[00:05.00] there".into(),
            ..Default::default()
        };
        assert_eq!(render(&res, false), "hi\nthere\n");
        assert_eq!(render(&res, true), "[0:01] hi\n[0:05] there\n");
    }

    #[test]
    fn renders_plain_and_instrumental() {
        let plain = Lyrics {
            plain: "one\ntwo".into(),
            ..Default::default()
        };
        assert_eq!(render(&plain, false), "one\ntwo\n");

        let harp = Lyrics {
            instrumental: true,
            ..Default::default()
        };
        assert_eq!(render(&harp, false), "♪ instrumental ♪\n");
    }

    #[test]
    fn renders_blank_synced_lines_as_gaps() {
        let res = Lyrics {
            synced: "[00:01.00] a\n[00:02.00]\n[00:03.00] b".into(),
            ..Default::default()
        };
        // A timestamped line without text is a gap, not an entry.
        assert_eq!(
            res.lines(),
            vec![
                Line {
                    time: 1_000,
                    text: "a".into()
                },
                Line {
                    time: 3_000,
                    text: "b".into()
                },
            ]
        );
        assert_eq!(render(&res, false), "a\nb\n");
    }
}
