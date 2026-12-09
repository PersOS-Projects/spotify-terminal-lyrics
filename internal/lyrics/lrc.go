// Package lyrics fetches lyrics from LRCLIB and parses LRC content.
package lyrics

import (
	"bufio"
	"fmt"
	"sort"
	"strconv"
	"strings"
	"time"
)

// Line is a single lyric line, optionally timed.
type Line struct {
	Time time.Duration
	Text string
}

// ParseLRC parses LRC text into time-sorted lines. Lines carrying several
// timestamps are split into one entry per timestamp; metadata tags such as
// [ar:], [ti:] and a global [offset:] are honoured and dropped.
func ParseLRC(raw string) []Line {
	offset := time.Duration(0)
	var out []Line
	sc := bufio.NewScanner(strings.NewReader(raw))
	sc.Buffer(make([]byte, 0, 64*1024), 1024*1024)
	for sc.Scan() {
		line := strings.TrimSpace(sc.Text())
		if line == "" {
			continue
		}
		var stamps []time.Duration
		for strings.HasPrefix(line, "[") {
			end := strings.Index(line, "]")
			if end < 0 {
				break
			}
			inner := line[1:end]
			if ms, ok := offsetTag(inner); ok {
				offset = time.Duration(ms) * time.Millisecond
				line = strings.TrimSpace(line[end+1:])
				continue
			}
			t, ok := parseStamp(inner)
			if !ok {
				break
			}
			stamps = append(stamps, t)
			line = strings.TrimSpace(line[end+1:])
		}
		if len(stamps) == 0 || line == "" {
			continue
		}
		for _, t := range stamps {
			out = append(out, Line{Time: t - offset, Text: line})
		}
	}
	sort.SliceStable(out, func(i, j int) bool { return out[i].Time < out[j].Time })
	return out
}

func offsetTag(inner string) (int, bool) {
	lc := strings.ToLower(inner)
	if !strings.HasPrefix(lc, "offset:") {
		return 0, false
	}
	ms, err := strconv.Atoi(strings.TrimSpace(strings.TrimPrefix(lc, "offset:")))
	if err != nil {
		return 0, false
	}
	return ms, true
}

func parseStamp(s string) (time.Duration, bool) {
	if s == "" {
		return 0, false
	}
	colon := strings.Index(s, ":")
	if colon < 0 {
		return 0, false
	}
	mins, err := strconv.Atoi(strings.TrimSpace(s[:colon]))
	if err != nil || mins < 0 {
		return 0, false
	}
	sec, err := strconv.ParseFloat(strings.TrimSpace(s[colon+1:]), 64)
	if err != nil || sec < 0 {
		return 0, false
	}
	return time.Duration(mins)*time.Minute + time.Duration(sec*float64(time.Second)), true
}

// CurrentIndex returns the index of the line active at t,
// or -1 when t is before the first line.
func CurrentIndex(lines []Line, t time.Duration) int {
	idx := -1
	for i, l := range lines {
		if l.Time <= t {
			idx = i
			continue
		}
		break
	}
	return idx
}

// PlainLines turns plain (untimed) lyrics into lines, keeping blank lines
// that separate paragraphs.
func PlainLines(plain string) []Line {
	var out []Line
	for _, l := range strings.Split(plain, "\n") {
		l = strings.TrimRight(l, " \t\r")
		if strings.TrimSpace(l) == "" {
			if len(out) > 0 && out[len(out)-1].Text != "" {
				out = append(out, Line{Text: ""})
			}
			continue
		}
		out = append(out, Line{Text: l})
	}
	for len(out) > 0 && out[len(out)-1].Text == "" {
		out = out[:len(out)-1]
	}
	return out
}

// FormatClock renders a duration as m:ss.
func FormatClock(d time.Duration) string {
	if d < 0 {
		d = 0
	}
	d = d.Round(time.Second)
	m := int(d / time.Minute)
	s := int(d/time.Second) % 60
	return fmt.Sprintf("%d:%02d", m, s)
}
