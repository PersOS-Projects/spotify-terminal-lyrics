package lyrics

import (
	"testing"
	"time"
)

func TestParseLRCTimestamps(t *testing.T) {
	got := ParseLRC("[ar: Artist]\n[ti: Song]\n[00:12.34] Hello\n[01:02.345] World\n")
	if len(got) != 2 {
		t.Fatalf("got %d lines, want 2: %+v", len(got), got)
	}
	if got[0].Text != "Hello" || got[0].Time != 12*time.Second+340*time.Millisecond {
		t.Errorf("line 0 = %+v", got[0])
	}
	if got[1].Text != "World" || got[1].Time != 62*time.Second+345*time.Millisecond {
		t.Errorf("line 1 = %+v", got[1])
	}
}

func TestParseLRCSplitsSharedTimestamps(t *testing.T) {
	got := ParseLRC("[00:01.00][00:05.00] Chorus")
	if len(got) != 2 {
		t.Fatalf("got %d lines, want 2", len(got))
	}
	if got[0].Text != "Chorus" || got[1].Text != "Chorus" {
		t.Errorf("texts = %q, %q", got[0].Text, got[1].Text)
	}
	if got[0].Time != time.Second || got[1].Time != 5*time.Second {
		t.Errorf("times = %v, %v", got[0].Time, got[1].Time)
	}
}

func TestParseLRCOffset(t *testing.T) {
	got := ParseLRC("[offset:1000]\n[00:01.00] A")
	if len(got) != 1 || got[0].Time != 0 {
		t.Fatalf("got %+v", got)
	}
}

func TestCurrentIndex(t *testing.T) {
	lines := ParseLRC("[00:10.00] a\n[00:20.00] b\n[00:30.00] c")
	cases := []struct {
		at   time.Duration
		want int
	}{
		{5 * time.Second, -1},
		{10 * time.Second, 0},
		{25 * time.Second, 1},
		{99 * time.Second, 2},
	}
	for _, c := range cases {
		if got := CurrentIndex(lines, c.at); got != c.want {
			t.Errorf("CurrentIndex(%v) = %d, want %d", c.at, got, c.want)
		}
	}
}

func TestFormatClock(t *testing.T) {
	cases := map[time.Duration]string{
		0:                           "0:00",
		59 * time.Second:            "0:59",
		125 * time.Second:           "2:05",
		2*time.Hour + 3*time.Minute: "123:00",
	}
	for d, want := range cases {
		if got := FormatClock(d); got != want {
			t.Errorf("FormatClock(%v) = %q, want %q", d, got, want)
		}
	}
}

func TestPlainLinesKeepsParagraphs(t *testing.T) {
	got := PlainLines("one\ntwo\n\nthree\n")
	want := []string{"one", "two", "", "three"}
	if len(got) != len(want) {
		t.Fatalf("got %d lines, want %d", len(got), len(want))
	}
	for i := range want {
		if got[i].Text != want[i] {
			t.Errorf("line %d = %q, want %q", i, got[i].Text, want[i])
		}
	}
}
