//! The live lyrics view drawn in the terminal.

use crate::lyrics::lrc::{format_clock, wrap, Line};

const RESET: &str = "\x1b[0m";
const BOLD: &str = "\x1b[1m";
const GRAY: &str = "\x1b[90m";
const GREEN: &str = "\x1b[1;32m";
const CURSOR_HOME: &str = "\x1b[H";
const CLEAR_TO_BOTTOM: &str = "\x1b[0J";

/// One screen of the lyrics view.
#[derive(Clone, Debug, Default)]
pub struct Frame {
    pub title: String,
    pub subtitle: String,
    pub playing: bool,
    pub progress_ms: i64,
    pub duration_ms: i64,
    pub lyrics: Vec<Line>,
    pub current: Option<usize>,
    pub loading: bool,
    pub note: String,
    pub width: usize,
    pub height: usize,
    pub color: bool,
}

/// Renders one frame at the top of the screen; the caller keeps the cursor
/// hidden and redraws on an interval.
pub fn render(f: &Frame) -> String {
    let width = if f.width == 0 { 80 } else { f.width };
    let height = if f.height == 0 { 24 } else { f.height };

    let mut out = String::new();
    out.push_str(CURSOR_HOME);
    out.push_str(CLEAR_TO_BOTTOM);

    let mut title = f.title.clone();
    if !f.subtitle.is_empty() {
        title.push_str(" — ");
        title.push_str(&f.subtitle);
    }
    styled(&mut out, f.color, BOLD, &clip(&crate::rtl::visual_line(&title), width));
    out.push_str("\r\n");

    let state = if f.playing { "►" } else { "⏸" };
    let bar = progress_bar(f.progress_ms, f.duration_ms, bar_width(width));
    let status = format!(
        "{bar} {state} {} / {}",
        format_clock(f.progress_ms),
        format_clock(f.duration_ms)
    );
    out.push_str(&clip(&status, width));
    out.push_str("\r\n");

    let mut body_height = height.saturating_sub(3);
    if !f.note.is_empty() {
        // Errors can be long; show up to two wrapped lines of them.
        for line in wrap(&f.note, width).into_iter().take(2) {
            styled(&mut out, f.color, GRAY, &line);
            out.push_str("\r\n");
            body_height = body_height.saturating_sub(1);
        }
    }
    out.push_str("\r\n");
    body_height = body_height.saturating_sub(1);

    if f.loading {
        out.push_str(&clip("Loading lyrics…", width));
        out.push_str("\r\n");
    } else if f.lyrics.is_empty() {
        // A note explains the failure; do not claim the track has no lyrics.
        if f.note.is_empty() {
            out.push_str(&clip("No lyrics found for this track.", width));
            out.push_str("\r\n");
        }
    } else {
        write_lyrics(&mut out, f, body_height);
    }
    out
}

fn write_lyrics(out: &mut String, f: &Frame, body_height: usize) {
    let body_height = body_height.max(1);
    let n = f.lyrics.len();
    let mut start = 0;
    if let Some(cur) = f.current {
        start = cur.saturating_sub(body_height / 3);
    }
    if start + body_height > n {
        start = n.saturating_sub(body_height);
    }
    for i in start..n.min(start + body_height) {
        let text = clip(&crate::rtl::visual_line(&f.lyrics[i].text), f.width.saturating_sub(3));
        match f.current {
            Some(cur) if i == cur => styled(out, f.color, GREEN, &format!("▶ {text}")),
            Some(cur) if i < cur => styled(out, f.color, GRAY, &format!("  {text}")),
            _ => out.push_str(&format!("  {text}")),
        }
        out.push_str("\r\n");
    }
}

fn styled(out: &mut String, color: bool, style: &str, text: &str) {
    if color {
        out.push_str(style);
    }
    out.push_str(text);
    if color {
        out.push_str(RESET);
    }
}

/// A filled/empty progress bar `width` cells wide.
pub fn progress_bar(done_ms: i64, total_ms: i64, width: usize) -> String {
    let mut frac = 0.0;
    if total_ms > 0 {
        frac = done_ms as f64 / total_ms as f64;
    }
    let frac = frac.clamp(0.0, 1.0);
    let fill = (frac * width as f64) as usize;
    let mut out = String::with_capacity(width * 3);
    for i in 0..width {
        out.push(if i < fill { '█' } else { '░' });
    }
    out
}

pub fn bar_width(term_width: usize) -> usize {
    (term_width.saturating_sub(24)).clamp(8, 40)
}

/// Shortens `s` to `width` characters, adding an ellipsis when it cuts.
pub fn clip(s: &str, width: usize) -> String {
    if width == 0 {
        return String::new();
    }
    let chars: Vec<char> = s.chars().collect();
    if chars.len() <= width {
        return s.to_string();
    }
    if width == 1 {
        return "…".into();
    }
    let mut out: String = chars[..width - 1].iter().collect();
    out.push('…');
    out
}

/// Whether coloured output is safe to write.
pub fn color_enabled() -> bool {
    std::env::var_os("NO_COLOR").is_none() && std::env::var("TERM").as_deref() != Ok("dumb")
}

/// Terminal columns and rows, with an 80x24 fallback.
pub fn size() -> (usize, usize) {
    match terminal_size::terminal_size() {
        Some((terminal_size::Width(w), terminal_size::Height(h))) => (w as usize, h as usize),
        None => (80, 24),
    }
}

/// Turns on ANSI escape handling in the Windows console.
pub fn enable_vt() {
    #[cfg(windows)]
    {
        let _ = enable_ansi_support::enable_ansi_support();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(time: i64, text: &str) -> Line {
        Line {
            time,
            text: text.into(),
        }
    }

    #[test]
    fn draws_progress_bar() {
        assert_eq!(progress_bar(0, 1000, 4), "░░░░");
        assert_eq!(progress_bar(500, 1000, 4), "██░░");
        assert_eq!(progress_bar(2000, 1000, 4), "████");
        assert_eq!(progress_bar(10, 0, 4), "░░░░");
    }

    #[test]
    fn clips_long_text() {
        assert_eq!(clip("abcdef", 10), "abcdef");
        assert_eq!(clip("abcdef", 4), "abc…");
        assert_eq!(clip("abcdef", 1), "…");
    }

    #[test]
    fn sizes_progress_bar_with_terminal() {
        assert_eq!(bar_width(120), 40);
        assert_eq!(bar_width(80), 40);
        assert_eq!(bar_width(40), 16);
        assert_eq!(bar_width(10), 8);
    }

    #[test]
    fn highlights_the_current_line() {
        let frame = Frame {
            title: "Song".into(),
            subtitle: "Artist".into(),
            playing: true,
            progress_ms: 12_000,
            duration_ms: 60_000,
            lyrics: vec![line(1_000, "first"), line(10_000, "second"), line(20_000, "third")],
            current: Some(1),
            width: 60,
            height: 10,
            color: true,
            ..Default::default()
        };
        let out = render(&frame);
        assert!(out.contains("Song — Artist"));
        assert!(out.contains(&format!("{GREEN}▶ second{RESET}")));
        assert!(out.contains(&format!("{GRAY}  first{RESET}")));
        assert!(out.contains("  third"));
        assert!(out.contains("0:12 / 1:00"));
        assert!(out.contains("►"));
    }

    #[test]
    fn renders_loading_and_empty_states() {
        let loading = Frame {
            loading: true,
            ..Default::default()
        };
        assert!(render(&loading).contains("Loading lyrics…"));

        let empty = Frame::default();
        assert!(render(&empty).contains("No lyrics found for this track."));

        let noted = Frame {
            note: "spotify: boom".into(),
            ..Default::default()
        };
        assert!(render(&noted).contains("spotify: boom"));
        // The note already explains the failure; no "no lyrics" claim.
        assert!(!render(&noted).contains("No lyrics found"));

        // A long error wraps onto a second line instead of being cut off.
        let long = Frame {
            note: "spotify: request to /me/player/currently-playing failed: Connection Failed: tcp connect error: connection refused very far away".into(),
            width: 60,
            ..Default::default()
        };
        let out = render(&long);
        assert!(out.contains("failed:"), "first line missing: {out}");
        assert!(out.contains("Connection Failed"), "second line missing: {out}");
    }
}
