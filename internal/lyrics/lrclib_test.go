package lyrics

import (
	"context"
	"errors"
	"net/http"
	"net/http/httptest"
	"testing"
	"time"
)

func withBase(t *testing.T, url string) {
	t.Helper()
	old := lrclibBase
	lrclibBase = url
	t.Cleanup(func() { lrclibBase = old })
}

func TestFetchUsesGetEndpoint(t *testing.T) {
	srv := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		if r.URL.Path != "/get" {
			t.Errorf("path = %q, want /get", r.URL.Path)
		}
		if got := r.URL.Query().Get("track_name"); got != "Song" {
			t.Errorf("track_name = %q", got)
		}
		if got := r.URL.Query().Get("duration"); got != "201" {
			t.Errorf("duration = %q, want 201", got)
		}
		_, _ = w.Write([]byte(`{"id":1,"trackName":"Song","artistName":"Artist","albumName":"Album",
			"duration":200.5,"instrumental":false,"plainLyrics":"plain",
			"syncedLyrics":"[00:01.00] hi"}`))
	}))
	defer srv.Close()
	withBase(t, srv.URL)

	got, err := Fetch(context.Background(), srv.Client(), "Artist", "Song", "Album",
		200*time.Second+500*time.Millisecond)
	if err != nil {
		t.Fatal(err)
	}
	if got.Synced == "" || got.Plain != "plain" {
		t.Errorf("got %+v", got)
	}
	if got.Duration != 200*time.Second+500*time.Millisecond {
		t.Errorf("duration = %v", got.Duration)
	}
	if lines := got.Lines(); len(lines) != 1 || lines[0].Text != "hi" {
		t.Errorf("lines = %+v", lines)
	}
}

func TestFetchFallsBackToSearch(t *testing.T) {
	mux := http.NewServeMux()
	mux.HandleFunc("/get", func(w http.ResponseWriter, r *http.Request) {
		w.WriteHeader(http.StatusNotFound)
		_, _ = w.Write([]byte(`{"code":404,"name":"NotFoundException"}`))
	})
	mux.HandleFunc("/search", func(w http.ResponseWriter, r *http.Request) {
		_, _ = w.Write([]byte(`[
			{"id":1,"trackName":"Other","artistName":"Someone","duration":10,"plainLyrics":"no"},
			{"id":2,"trackName":"Song","artistName":"Artist","duration":180,"syncedLyrics":"[00:01.00] yes"}
		]`))
	})
	srv := httptest.NewServer(mux)
	defer srv.Close()
	withBase(t, srv.URL)

	got, err := Fetch(context.Background(), srv.Client(), "Artist", "Song", "", 180*time.Second)
	if err != nil {
		t.Fatal(err)
	}
	if got.Synced == "" || got.TrackName != "Song" {
		t.Errorf("got %+v", got)
	}
}

func TestFetchNotFound(t *testing.T) {
	srv := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		w.WriteHeader(http.StatusNotFound)
		_, _ = w.Write([]byte(`{}`))
	}))
	defer srv.Close()
	withBase(t, srv.URL)

	_, err := Fetch(context.Background(), srv.Client(), "Nobody", "Nothing", "", 0)
	if !errors.Is(err, ErrNotFound) {
		t.Fatalf("err = %v, want ErrNotFound", err)
	}
}

func TestBestOfPrefersDurationAndSynced(t *testing.T) {
	res := []lrclibResult{
		{TrackName: "Song", ArtistName: "Artist", Duration: 100, PlainLyrics: "p"},
		{TrackName: "Song", ArtistName: "Artist", Duration: 180, SyncedLyrics: "[00:01.00] s"},
	}
	got := bestOf(res, "Song", "Artist", 181*time.Second)
	if got == nil || got.SyncedLyrics == "" {
		t.Fatalf("got %+v", got)
	}
}
