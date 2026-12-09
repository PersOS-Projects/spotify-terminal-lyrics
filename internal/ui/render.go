// Package ui renders the live lyrics view in the terminal.
package ui

import (
	"fmt"
	"io"
	"os"
	"strings"
	"time"

	"github.com/PersOS-Projects/spotify-terminal-lyrics/internal/lyrics"
)

const (
	ansiReset     = "\x1b[0m"
	ansiBold      = "\x1b[1m"
	ansiGray      = "\x1b[90m"
	ansiGreen     = "\x1b[1;32m"
	cursorHome    = "\x1b[H"
	clearToBottom = "\x1b[0J"
)

// Frame describes one screen of the lyrics view.
type Frame struct {
	Title    string
	Subtitle string
	Playing  bool
	Progress time.Duration
	Duration time.Duration
	Lyrics   []lyrics.Line
	Current  int
	Loading  bool
	Note     string
	Width    int
	Height   int
	Color    bool
}

// Render writes one frame at the top of the screen. The caller keeps the
// cursor hidden and redraws on an interval.
func Render(w io.Writer, f Frame) {
	if f.Width <= 0 {
		f.Width = 80
	}
	if f.Height <= 0 {
		f.Height = 24
	}

	var b strings.Builder
	b.WriteString(cursorHome)
	b.WriteString(clearToBottom)

	title := f.Title
	if f.Subtitle != "" {
		title += " — " + f.Subtitle
	}
	writeStyled(&b, f.Color, ansiBold, clip(title, f.Width))
	b.WriteString("\r\n")

	state := "⏸"
	if f.Playing {
		state = "►"
	}
	bar := progressBar(f.Progress, f.Duration, barWidth(f.Width))
	status := fmt.Sprintf("%s %s %s / %s", bar, state,
		lyrics.FormatClock(f.Progress), lyrics.FormatClock(f.Duration))
	b.WriteString(clip(status, f.Width))
	b.WriteString("\r\n")

	bodyHeight := f.Height - 3
	if f.Note != "" {
		writeStyled(&b, f.Color, ansiGray, clip(" "+f.Note, f.Width))
		b.WriteString("\r\n")
		bodyHeight--
	}
	b.WriteString("\r\n")
	bodyHeight--

	switch {
	case f.Loading:
		b.WriteString(clip("Loading lyrics…", f.Width))
		b.WriteString("\r\n")
	case len(f.Lyrics) == 0:
		b.WriteString(clip("No lyrics found for this track.", f.Width))
		b.WriteString("\r\n")
	default:
		writeLyrics(&b, f, bodyHeight)
	}

	_, _ = io.WriteString(w, b.String())
}

func writeLyrics(b *strings.Builder, f Frame, bodyHeight int) {
	if bodyHeight < 1 {
		bodyHeight = 1
	}
	n := len(f.Lyrics)
	cur := f.Current
	start := 0
	if cur >= 0 {
		start = cur - bodyHeight/3
	}
	if start > n-bodyHeight {
		start = n - bodyHeight
	}
	if start < 0 {
		start = 0
	}
	for i := start; i < n && i < start+bodyHeight; i++ {
		text := clip(f.Lyrics[i].Text, f.Width-3)
		switch {
		case i == cur:
			writeStyled(b, f.Color, ansiGreen, "▶ "+text)
		case i < cur:
			writeStyled(b, f.Color, ansiGray, "  "+text)
		default:
			b.WriteString("  " + text)
		}
		b.WriteString("\r\n")
	}
}

func writeStyled(b *strings.Builder, color bool, style, text string) {
	if color {
		b.WriteString(style)
	}
	b.WriteString(text)
	if color {
		b.WriteString(ansiReset)
	}
}

func progressBar(done, total time.Duration, width int) string {
	frac := 0.0
	if total > 0 {
		frac = float64(done) / float64(total)
	}
	if frac < 0 {
		frac = 0
	}
	if frac > 1 {
		frac = 1
	}
	fill := int(frac * float64(width))
	var b strings.Builder
	for i := 0; i < width; i++ {
		if i < fill {
			b.WriteString("█")
		} else {
			b.WriteString("░")
		}
	}
	return b.String()
}

func barWidth(termWidth int) int {
	w := termWidth - 24
	if w > 40 {
		w = 40
	}
	if w < 8 {
		w = 8
	}
	return w
}

// clip shortens s to width runes, adding an ellipsis when it cuts.
func clip(s string, width int) string {
	if width <= 0 {
		return ""
	}
	r := []rune(s)
	if len(r) <= width {
		return s
	}
	if width == 1 {
		return "…"
	}
	return string(r[:width-1]) + "…"
}

// Wrap breaks plain text into lines of at most width runes.
func Wrap(s string, width int) []string {
	if width < 10 {
		width = 10
	}
	var out []string
	for _, para := range strings.Split(s, "\n") {
		words := strings.Fields(para)
		if len(words) == 0 {
			out = append(out, "")
			continue
		}
		line := words[0]
		for _, word := range words[1:] {
			if len([]rune(line))+1+len([]rune(word)) <= width {
				line += " " + word
			} else {
				out = append(out, line)
				line = word
			}
		}
		out = append(out, line)
	}
	return out
}

// ColorEnabled reports whether colored output is safe to write.
func ColorEnabled() bool {
	if os.Getenv("NO_COLOR") != "" {
		return false
	}
	if os.Getenv("TERM") == "dumb" {
		return false
	}
	return true
}
