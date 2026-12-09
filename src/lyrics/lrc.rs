//! LRC parsing: timed lyrics, offsets and plain-text helpers.

/// A single lyric line. `time` is milliseconds from the start of the track
/// (0 for untimed lines).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Line {
    pub time: i64,
    pub text: String,
}

/// Parses LRC text into time-sorted lines. Lines carrying several timestamps
/// are split into one entry per timestamp; metadata tags such as `[ar:]`,
/// `[ti:]` and a global `[offset:]` are honoured and dropped.
pub fn parse_lrc(raw: &str) -> Vec<Line> {
    let mut offset: i64 = 0;
    let mut out: Vec<Line> = Vec::new();

    for raw_line in raw.split('\n') {
        let mut line = raw_line.trim().to_string();
        if line.is_empty() {
            continue;
        }
        let mut stamps: Vec<i64> = Vec::new();
        while line.starts_with('[') {
            let end = match line.find(']') {
                Some(i) => i,
                None => break,
            };
            let inner = &line[1..end];
            if let Some(ms) = offset_tag(inner) {
                offset = ms;
                line = line[end + 1..].trim().to_string();
                continue;
            }
            match parse_stamp(inner) {
                Some(t) => stamps.push(t),
                None => break,
            }
            line = line[end + 1..].trim().to_string();
        }
        if stamps.is_empty() || line.is_empty() {
            continue;
        }
        for t in stamps {
            out.push(Line {
                time: t - offset,
                text: line.clone(),
            });
        }
    }

    out.sort_by_key(|l| l.time);
    out
}

fn offset_tag(inner: &str) -> Option<i64> {
    let lc = inner.to_lowercase();
    let rest = lc.strip_prefix("offset:")?;
    rest.trim().parse::<i64>().ok()
}

fn parse_stamp(s: &str) -> Option<i64> {
    if s.is_empty() {
        return None;
    }
    let colon = s.find(':')?;
    let mins: i64 = s[..colon].trim().parse().ok()?;
    if mins < 0 {
        return None;
    }
    let sec: f64 = s[colon + 1..].trim().parse().ok()?;
    if !sec.is_finite() || sec < 0.0 {
        return None;
    }
    let nanos = (sec * 1e9).round() as i64;
    Some(mins * 60_000 + nanos / 1_000_000)
}

/// Returns the index of the line active at `t` milliseconds, or `None` when
/// `t` is before the first line.
pub fn current_index(lines: &[Line], t: i64) -> Option<usize> {
    let mut idx = None;
    for (i, l) in lines.iter().enumerate() {
        if l.time <= t {
            idx = Some(i);
        } else {
            break;
        }
    }
    idx
}

/// Turns plain (untimed) lyrics into lines, keeping single blank lines that
/// separate paragraphs.
pub fn plain_lines(plain: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for raw in plain.split('\n') {
        let l = raw.trim_end_matches([' ', '\t', '\r']).to_string();
        if l.trim().is_empty() {
            if out.last().map_or(false, |last| !last.is_empty()) {
                out.push(String::new());
            }
            continue;
        }
        out.push(l);
    }
    while out.last().map_or(false, |l| l.is_empty()) {
        out.pop();
    }
    out
}

/// Renders milliseconds as `m:ss`, rounding to the nearest second.
pub fn format_clock(ms: i64) -> String {
    let ms = ms.max(0);
    let secs = (ms + 500) / 1000;
    format!("{}:{:02}", secs / 60, secs % 60)
}

/// Word-wraps text to `width` characters, keeping paragraph breaks.
pub fn wrap(s: &str, width: usize) -> Vec<String> {
    let width = width.max(10);
    let mut out = Vec::new();
    for para in s.split('\n') {
        let words: Vec<&str> = para.split_whitespace().collect();
        if words.is_empty() {
            out.push(String::new());
            continue;
        }
        let mut line = words[0].to_string();
        for word in &words[1..] {
            if line.chars().count() + 1 + word.chars().count() <= width {
                line.push(' ');
                line.push_str(word);
            } else {
                out.push(line);
                line = (*word).to_string();
            }
        }
        out.push(line);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_timestamps() {
        let got = parse_lrc("[ar: Artist]\n[ti: Song]\n[00:12.34] Hello\n[01:02.345] World\n");
        assert_eq!(got.len(), 2, "got {got:?}");
        assert_eq!(got[0].text, "Hello");
        assert_eq!(got[0].time, 12_340);
        assert_eq!(got[1].text, "World");
        assert_eq!(got[1].time, 62_345);
    }

    #[test]
    fn splits_shared_timestamps() {
        let got = parse_lrc("[00:01.00][00:05.00] Chorus");
        assert_eq!(got.len(), 2);
        assert_eq!(got[0].text, "Chorus");
        assert_eq!(got[1].text, "Chorus");
        assert_eq!(got[0].time, 1_000);
        assert_eq!(got[1].time, 5_000);
    }

    #[test]
    fn honours_offset() {
        let got = parse_lrc("[offset:1000]\n[00:01.00] A");
        assert_eq!(got.len(), 1);
        assert_eq!(got[0].time, 0);
    }

    #[test]
    fn formats_clock() {
        assert_eq!(format_clock(0), "0:00");
        assert_eq!(format_clock(59_000), "0:59");
        assert_eq!(format_clock(125_000), "2:05");
        assert_eq!(format_clock(123 * 60_000), "123:00");
    }

    #[test]
    fn current_index_tracks_time() {
        let lines = parse_lrc("[00:10.00] a\n[00:20.00] b\n[00:30.00] c");
        assert_eq!(current_index(&lines, 5_000), None);
        assert_eq!(current_index(&lines, 10_000), Some(0));
        assert_eq!(current_index(&lines, 25_000), Some(1));
        assert_eq!(current_index(&lines, 99_000), Some(2));
    }

    #[test]
    fn plain_lines_keep_paragraphs() {
        let got = plain_lines("one\ntwo\n\nthree\n");
        assert_eq!(got, vec!["one", "two", "", "three"]);
    }

    #[test]
    fn wraps_long_lines() {
        let got = wrap("aaa bbb ccc ddd", 11);
        assert_eq!(got, vec!["aaa bbb ccc", "ddd"]);
    }
}
