//! Command stl prints time-synced lyrics from LRCLIB in the terminal.

mod lyrics;

use std::io::{self, Write};
use std::process::ExitCode;

use lyrics::{Client, Error};

const VERSION: &str = env!("CARGO_PKG_VERSION");

const USAGE: &str = "\
Usage:
  stl lyrics -a ARTIST -t TITLE   Print the lyrics of a track.
  stl version                     Print the version.
  stl help                        Show this help.

Run \"stl lyrics -h\" for the options of the lyrics command.
";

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
    let args: Vec<String> = std::env::args().skip(1).collect();
    match run(&args) {
        Ok(code) => code,
        Err(err) => {
            eprintln!("stl: {err}");
            ExitCode::from(1)
        }
    }
}

fn run(args: &[String]) -> Result<ExitCode, Error> {
    let (cmd, rest) = match args.split_first() {
        Some((cmd, rest)) => (cmd.as_str(), rest),
        None => return print(USAGE),
    };
    match cmd {
        "lyrics" | "print" => run_lyrics(rest),
        "version" | "--version" | "-v" => print(&format!("stl {VERSION}\n")),
        "help" | "--help" | "-h" => print(USAGE),
        other => {
            eprintln!("stl: unknown command {other:?}\n\n{USAGE}");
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
            "flag {} needs a value\n\n{LYRICS_USAGE}",
            args[*i]
        ))),
    }
}

fn render(res: &lyrics::Lyrics, timestamps: bool) -> String {
    let mut out = String::new();
    let lines = res.lines();
    if !lines.is_empty() {
        for line in lines {
            if line.text.is_empty() {
                out.push('\n');
            } else if timestamps {
                out.push_str(&format!(
                    "[{}] {}\n",
                    lyrics::format_clock(line.time),
                    line.text
                ));
            } else {
                out.push_str(&line.text);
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
                out.push_str(&wrapped);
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
        assert_eq!(res.lines(), vec![
            Line { time: 1_000, text: "a".into() },
            Line { time: 3_000, text: "b".into() },
        ]);
        assert_eq!(render(&res, false), "a\nb\n");
    }
}
