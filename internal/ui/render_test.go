package ui

import (
	"bytes"
	"strings"
	"testing"
	"time"

	"github.com/PersOS-Projects/spotify-terminal-lyrics/internal/lyrics"
)

func TestRenderHighlightsCurrentLine(t *testing.T) {
	lines := []lyrics.Line{
		{Time: time.Second, Text: "first"},
		{Time: 2 * time.Second, Text: "second"},
		{Time: 3 * time.Second, Text: "third"},
	}
	var buf bytes.Buffer
	Render(&buf, Frame{
		Title:    "Song",
		Subtitle: "Artist",
		Playing:  true,
		Progress: 2 * time.Second,
		Duration: 4 * time.Second,
		Lyrics:   lines,
		Current:  1,
		Width:    80,
		Height:   12,
		Color:    true,
	})
	out := buf.String()
	if !strings.Contains(out, "Song — Artist") {
		t.Errorf("title line missing: %q", out)
	}
	if !strings.Contains(out, "\x1b[1;32m▶ second\x1b[0m") {
		t.Errorf("current line not highlighted: %q", out)
	}
	if !strings.Contains(out, "  third") {
		t.Errorf("next line missing: %q", out)
	}
	if strings.Count(out, "▶") != 1 {
		t.Errorf("want exactly one current-line marker, got %d", strings.Count(out, "▶"))
	}
	if !strings.Contains(out, "0:02 / 0:04") {
		t.Errorf("clock missing: %q", out)
	}
}

func TestRenderLoadingAndEmpty(t *testing.T) {
	var buf bytes.Buffer
	Render(&buf, Frame{Title: "Song", Loading: true, Width: 60, Height: 10})
	if !strings.Contains(buf.String(), "Loading lyrics") {
		t.Errorf("loading text missing: %q", buf.String())
	}
	buf.Reset()
	Render(&buf, Frame{Title: "Song", Width: 60, Height: 10})
	if !strings.Contains(buf.String(), "No lyrics found") {
		t.Errorf("empty text missing: %q", buf.String())
	}
}

func TestClip(t *testing.T) {
	cases := []struct {
		in    string
		width int
		want  string
	}{
		{"hello", 10, "hello"},
		{"hello", 5, "hello"},
		{"hello", 3, "he…"},
		{"hello", 1, "…"},
		{"hello", 0, ""},
	}
	for _, c := range cases {
		if got := clip(c.in, c.width); got != c.want {
			t.Errorf("clip(%q, %d) = %q, want %q", c.in, c.width, got, c.want)
		}
	}
}

func TestProgressBar(t *testing.T) {
	if got := progressBar(time.Minute, 2*time.Minute, 10); got != "█████░░░░░" {
		t.Errorf("half bar = %q", got)
	}
	if got := progressBar(3*time.Minute, 2*time.Minute, 10); got != "██████████" {
		t.Errorf("overflow bar = %q", got)
	}
	if got := progressBar(time.Minute, 0, 10); got != "░░░░░░░░░░" {
		t.Errorf("unknown duration bar = %q", got)
	}
}

func TestWrap(t *testing.T) {
	got := Wrap("aaa bbb ccc ddd", 8)
	want := "aaa bbb|ccc ddd"
	if strings.Join(got, "|") != want {
		t.Errorf("got %q, want %q", strings.Join(got, "|"), want)
	}
}
