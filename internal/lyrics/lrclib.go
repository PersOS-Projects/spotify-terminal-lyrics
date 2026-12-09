package lyrics

import (
	"context"
	"encoding/json"
	"errors"
	"fmt"
	"io"
	"math"
	"net/http"
	"net/url"
	"strconv"
	"strings"
	"time"
)

// ErrNotFound is returned when LRCLIB has no lyrics for a track.
var ErrNotFound = errors.New("no lyrics found")

var lrclibBase = "https://lrclib.net/api"

// UserAgent identifies the app to LRCLIB.
var UserAgent = "spotify-terminal-lyrics/0.1 (https://github.com/PersOS-Projects/spotify-terminal-lyrics)"

// Lyrics is a lyrics result for one track.
type Lyrics struct {
	TrackName    string
	ArtistName   string
	AlbumName    string
	Duration     time.Duration
	Instrumental bool
	Plain        string
	Synced       string
	Source       string
}

// Lines parses the synced lyrics, or nil when none are synced.
func (l *Lyrics) Lines() []Line {
	if l == nil || l.Synced == "" {
		return nil
	}
	return ParseLRC(l.Synced)
}

type lrclibResult struct {
	ID           int     `json:"id"`
	TrackName    string  `json:"trackName"`
	ArtistName   string  `json:"artistName"`
	AlbumName    string  `json:"albumName"`
	Duration     float64 `json:"duration"`
	Instrumental bool    `json:"instrumental"`
	PlainLyrics  string  `json:"plainLyrics"`
	SyncedLyrics string  `json:"syncedLyrics"`
}

// Fetch looks up lyrics for a track on LRCLIB, preferring synced lyrics.
// artist, title and album may be empty except title.
func Fetch(ctx context.Context, httpClient *http.Client, artist, title, album string, duration time.Duration) (*Lyrics, error) {
	if httpClient == nil {
		httpClient = http.DefaultClient
	}
	title = strings.TrimSpace(title)
	if title == "" {
		return nil, errors.New("track title is required")
	}

	getErr := error(nil)
	q := url.Values{}
	q.Set("track_name", title)
	if artist != "" {
		q.Set("artist_name", artist)
	}
	if album != "" {
		q.Set("album_name", album)
	}
	if duration > 0 {
		q.Set("duration", strconv.Itoa(int(duration.Round(time.Second).Seconds())))
	}
	res, err := fetchLRCLIB(ctx, httpClient, lrclibBase+"/get?"+q.Encode())
	if err != nil {
		getErr = err
	} else if r := bestOf(res, title, artist, duration); r != nil {
		return toLyrics(r), nil
	}

	sq := url.Values{}
	if artist != "" {
		sq.Set("q", strings.TrimSpace(artist+" "+title))
		sq.Set("artist_name", artist)
	} else {
		sq.Set("q", title)
	}
	sq.Set("track_name", title)
	res2, err := fetchLRCLIB(ctx, httpClient, lrclibBase+"/search?"+sq.Encode())
	if err != nil {
		if getErr != nil {
			return nil, fmt.Errorf("lookup failed: %v; search failed: %w", getErr, err)
		}
		return nil, err
	}
	r := bestOf(res2, title, artist, duration)
	if r == nil {
		if getErr != nil {
			return nil, getErr
		}
		return nil, ErrNotFound
	}
	return toLyrics(r), nil
}

// fetchLRCLIB GETs one URL and decodes the object or array response.
// A 404 yields a nil slice and no error.
func fetchLRCLIB(ctx context.Context, hc *http.Client, u string) ([]lrclibResult, error) {
	req, err := http.NewRequestWithContext(ctx, http.MethodGet, u, nil)
	if err != nil {
		return nil, err
	}
	req.Header.Set("User-Agent", UserAgent)
	req.Header.Set("Accept", "application/json")
	resp, err := hc.Do(req)
	if err != nil {
		return nil, err
	}
	defer resp.Body.Close()
	switch resp.StatusCode {
	case http.StatusOK:
	case http.StatusNotFound:
		return nil, nil
	default:
		return nil, fmt.Errorf("lrclib returned status %d", resp.StatusCode)
	}
	body, err := io.ReadAll(io.LimitReader(resp.Body, 8<<20))
	if err != nil {
		return nil, err
	}
	if len(strings.TrimSpace(string(body))) == 0 {
		return nil, nil
	}
	if body[0] == '[' {
		var arr []lrclibResult
		if err := json.Unmarshal(body, &arr); err != nil {
			return nil, err
		}
		return arr, nil
	}
	var one lrclibResult
	if err := json.Unmarshal(body, &one); err != nil {
		return nil, err
	}
	return []lrclibResult{one}, nil
}

// bestOf picks the result closest in duration that matches title and artist,
// preferring entries with synced lyrics.
func bestOf(res []lrclibResult, title, artist string, duration time.Duration) *lrclibResult {
	best := -1
	bestScore := math.Inf(-1)
	for i := range res {
		r := &res[i]
		if r.SyncedLyrics == "" && r.PlainLyrics == "" {
			continue
		}
		score := 0.0
		if duration > 0 && r.Duration > 0 {
			score -= math.Abs(r.Duration - duration.Seconds())
		}
		if fuzzyEqual(r.TrackName, title) {
			score += 5
		}
		if fuzzyEqual(r.ArtistName, artist) {
			score += 3
		}
		if r.SyncedLyrics != "" {
			score += 1
		}
		if score > bestScore {
			bestScore, best = score, i
		}
	}
	if best < 0 {
		return nil
	}
	return &res[best]
}

func fuzzyEqual(a, b string) bool {
	a, b = strings.TrimSpace(a), strings.TrimSpace(b)
	if a == "" || b == "" {
		return false
	}
	return strings.EqualFold(a, b)
}

func toLyrics(r *lrclibResult) *Lyrics {
	return &Lyrics{
		TrackName:    r.TrackName,
		ArtistName:   r.ArtistName,
		AlbumName:    r.AlbumName,
		Duration:     time.Duration(r.Duration * float64(time.Second)),
		Instrumental: r.Instrumental,
		Plain:        r.PlainLyrics,
		Synced:       r.SyncedLyrics,
		Source:       "lrclib.net",
	}
}
