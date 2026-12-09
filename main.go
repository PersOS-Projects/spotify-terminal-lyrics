// Command stl shows the lyrics of the track playing on Spotify, live in
// the terminal (Linux, macOS and Windows).
package main

import (
	"bufio"
	"context"
	"errors"
	"flag"
	"fmt"
	"net/http"
	"os"
	"os/signal"
	"strconv"
	"strings"
	"time"

	"github.com/PersOS-Projects/spotify-terminal-lyrics/internal/config"
	"github.com/PersOS-Projects/spotify-terminal-lyrics/internal/lyrics"
	"github.com/PersOS-Projects/spotify-terminal-lyrics/internal/spotify"
	"github.com/PersOS-Projects/spotify-terminal-lyrics/internal/ui"
)

const version = "0.1.0"

const usage = `stl ` + version + ` — Spotify lyrics in your terminal

Usage:
  stl                     Live lyrics for the track playing on Spotify.
  stl lyrics -t TITLE -a ARTIST
                          Print lyrics for a track (no Spotify login needed).
  stl login               Authorize stl with Spotify (opens your browser).
  stl logout              Forget the saved Spotify token.
  stl set-client-id ID    Save your Spotify app client ID.
  stl version             Print the version.

Run "stl <command> -h" for the options of each command.
`

func main() {
	ignoreSIGPIPE()

	args := os.Args[1:]
	cmd := "watch"
	if len(args) > 0 {
		cmd, args = args[0], args[1:]
	}

	var err error
	switch cmd {
	case "watch", "run":
		err = runWatch(args)
	case "lyrics", "print":
		err = runLyrics(args)
	case "login":
		err = runLogin(args)
	case "logout":
		err = config.ClearToken()
		if err == nil {
			fmt.Println("Saved token removed.")
		}
	case "set-client-id":
		err = runSetClientID(args)
	case "version", "--version", "-v":
		fmt.Printf("stl %s\n", version)
	case "help", "--help", "-h":
		fmt.Print(usage)
	default:
		fmt.Fprintf(os.Stderr, "stl: unknown command %q\n\n%s", cmd, usage)
		os.Exit(2)
	}
	if err != nil {
		fmt.Fprintln(os.Stderr, "stl: "+err.Error())
		os.Exit(1)
	}
}

func resolveClientID(cfg *config.Config, override string) string {
	if override != "" {
		return override
	}
	for _, key := range []string{"SPOTIFY_CLIENT_ID", "STL_CLIENT_ID"} {
		if id := os.Getenv(key); id != "" {
			return id
		}
	}
	return cfg.ClientID
}

func configDir() string {
	d, err := config.Dir()
	if err != nil {
		return "<config directory>"
	}
	return d
}

func runSetClientID(args []string) error {
	if len(args) != 1 || strings.TrimSpace(args[0]) == "" {
		return errors.New("usage: stl set-client-id ID")
	}
	cfg, _ := config.Load()
	cfg.ClientID = strings.TrimSpace(args[0])
	if err := config.Save(cfg); err != nil {
		return err
	}
	fmt.Println("Client ID saved in", configDir())
	return nil
}

func runLogin(args []string) error {
	fs := flag.NewFlagSet("login", flag.ExitOnError)
	clientID := fs.String("client-id", "", "Spotify app client ID (overrides the saved value)")
	redirect := fs.String("redirect-uri", "", "Redirect URI registered in your Spotify app")
	_ = fs.Parse(args)

	cfg, _ := config.Load()
	id := resolveClientID(cfg, *clientID)
	if id == "" {
		return fmt.Errorf("no Spotify client ID known\n\n"+
			"  1. Create an app at https://developer.spotify.com/dashboard\n"+
			"  2. Add the redirect URI %s to the app's Settings → Redirect URIs\n"+
			"  3. Run: stl set-client-id YOUR_CLIENT_ID  (or set SPOTIFY_CLIENT_ID)", cfg.RedirectURI)
	}
	if *clientID != "" {
		cfg.ClientID = strings.TrimSpace(*clientID)
	}
	if *redirect != "" {
		cfg.RedirectURI = strings.TrimSpace(*redirect)
	}
	if *clientID != "" || *redirect != "" {
		if err := config.Save(cfg); err != nil {
			return err
		}
	}

	c := spotify.New(id, cfg.RedirectURI)
	ctx, stop := signal.NotifyContext(context.Background(), os.Interrupt)
	defer stop()

	tok, err := c.Login(ctx)
	if err != nil {
		return err
	}
	if err := config.SaveToken(tok); err != nil {
		return err
	}
	fmt.Println("Logged in. Token saved in", configDir())
	return nil
}

func newAuthedClient() (*spotify.Client, error) {
	cfg, _ := config.Load()
	id := resolveClientID(cfg, "")
	if id == "" {
		return nil, errors.New("no Spotify client ID saved; run `stl set-client-id ID` (see `stl help`)")
	}
	tok, err := config.LoadToken()
	if err != nil {
		return nil, errors.New("not logged in; run `stl login` first")
	}
	c := spotify.New(id, cfg.RedirectURI)
	c.Token = tok
	return c, nil
}

func runWatch(args []string) error {
	fs := flag.NewFlagSet("watch", flag.ExitOnError)
	_ = fs.Parse(args)

	if fi, err := os.Stdout.Stat(); err == nil && fi.Mode()&os.ModeCharDevice == 0 {
		return errors.New("stdout is not a terminal; use `stl lyrics -t TITLE -a ARTIST` to print lyrics")
	}

	c, err := newAuthedClient()
	if err != nil {
		return err
	}
	ui.EnableVT()

	ctx, stop := signal.NotifyContext(context.Background(), os.Interrupt)
	defer stop()

	out := bufio.NewWriter(os.Stdout)
	defer out.Flush()
	fmt.Print("\x1b[2J\x1b[H\x1b[?25l")
	defer fmt.Print("\x1b[?25h\x1b[0m\n")

	var (
		cur       *spotify.NowPlaying
		lastKey   string
		lastPoll  time.Time
		fetchedAt time.Time
		lines     []lyrics.Line
		synced    bool
		loaded    bool
		note      string
	)

	tick := time.NewTicker(500 * time.Millisecond)
	defer tick.Stop()

	for {
		select {
		case <-ctx.Done():
			return nil
		case <-tick.C:
		}

		if cur == nil || time.Since(lastPoll) >= 2*time.Second {
			np, err := c.CurrentlyPlaying(ctx)
			if err != nil {
				if ctx.Err() != nil {
					return nil
				}
				note = "spotify: " + err.Error()
			} else {
				cur = np
				lastPoll = time.Now()
				fetchedAt = lastPoll
				if np == nil {
					note = ""
					lines = nil
					synced = false
					loaded = true
					lastKey = ""
				}
			}
		}

		if cur != nil {
			key := cur.Track.ID
			if key == "" {
				key = cur.Track.Name + "|" + cur.Track.ArtistLine()
			}
			if key != lastKey {
				lastKey = key
				loaded = false
				lines = nil
				synced = false
			}
			if !loaded {
				draw(out, ui.Frame{
					Title:    cur.Track.Name,
					Subtitle: cur.Track.ArtistLine(),
					Playing:  cur.Playing,
					Progress: displayProgress(cur, fetchedAt),
					Duration: cur.Duration,
					Loading:  true,
					Note:     note,
					Width:    width(),
					Height:   height(),
					Color:    ui.ColorEnabled(),
				})
				res, err := lyrics.Fetch(ctx, http.DefaultClient,
					cur.Track.PrimaryArtist(), cur.Track.Name, cur.Track.Album, cur.Duration)
				loaded = true
				if err != nil {
					if ctx.Err() != nil {
						return nil
					}
					lines, synced = nil, false
					if errors.Is(err, lyrics.ErrNotFound) {
						note = ""
					} else {
						note = "lyrics: " + err.Error()
					}
				} else {
					note = ""
					lines = res.Lines()
					synced = len(lines) > 0
					if !synced {
						lines = lyrics.PlainLines(res.Plain)
					}
				}
			}
		}

		f := ui.Frame{
			Lyrics:  lines,
			Note:    note,
			Width:   width(),
			Height:  height(),
			Color:   ui.ColorEnabled(),
			Current: -1,
		}
		if cur != nil {
			f.Title = cur.Track.Name
			f.Subtitle = cur.Track.ArtistLine()
			f.Playing = cur.Playing
			f.Progress = displayProgress(cur, fetchedAt)
			f.Duration = cur.Duration
			if synced {
				f.Current = lyrics.CurrentIndex(lines, f.Progress)
			}
		} else {
			f.Title = "Spotify"
			f.Note = note
			if note == "" {
				f.Note = "Nothing playing — start a track on Spotify."
			}
		}
		draw(out, f)
	}
}

func displayProgress(np *spotify.NowPlaying, since time.Time) time.Duration {
	if np == nil {
		return 0
	}
	p := np.Progress
	if np.Playing && !since.IsZero() {
		if e := time.Since(since); e > 0 {
			p += e
		}
	}
	if np.Duration > 0 && p > np.Duration {
		p = np.Duration
	}
	return p
}

func width() int {
	w, _ := ui.Size()
	return w
}

func height() int {
	_, h := ui.Size()
	return h
}

func draw(w *bufio.Writer, f ui.Frame) {
	ui.Render(w, f)
	_ = w.Flush()
}

func runLyrics(args []string) error {
	fs := flag.NewFlagSet("lyrics", flag.ExitOnError)
	artist := fs.String("artist", "", "artist name")
	title := fs.String("title", "", "track title")
	fs.StringVar(artist, "a", "", "artist name (shorthand)")
	fs.StringVar(title, "t", "", "track title (shorthand)")
	album := fs.String("album", "", "album name (optional)")
	duration := fs.String("duration", "", "track duration, e.g. 3:45 (optional)")
	timestamps := fs.Bool("timestamps", false, "show [m:ss] timestamps for synced lyrics")
	_ = fs.Parse(args)

	if *title == "" && fs.NArg() > 0 {
		*title = fs.Arg(0)
	}
	if *artist == "" && fs.NArg() > 1 {
		*artist = fs.Arg(1)
	}
	if strings.TrimSpace(*title) == "" || strings.TrimSpace(*artist) == "" {
		return errors.New("usage: stl lyrics -t TITLE -a ARTIST [-album ALBUM] [-duration 3:45]")
	}
	d, err := parseDuration(*duration)
	if err != nil {
		return err
	}

	res, err := lyrics.Fetch(context.Background(), http.DefaultClient, *artist, *title, *album, d)
	if err != nil {
		return err
	}
	if lines := res.Lines(); len(lines) > 0 {
		for _, l := range lines {
			if l.Text == "" {
				fmt.Println()
				continue
			}
			if *timestamps {
				fmt.Printf("[%s] %s\n", lyrics.FormatClock(l.Time), l.Text)
			} else {
				fmt.Println(l.Text)
			}
		}
		return nil
	}
	if res.Instrumental {
		fmt.Println("♪ instrumental ♪")
		return nil
	}
	if strings.TrimSpace(res.Plain) != "" {
		for _, line := range ui.Wrap(res.Plain, 100) {
			fmt.Println(line)
		}
		return nil
	}
	return lyrics.ErrNotFound
}

func parseDuration(s string) (time.Duration, error) {
	s = strings.TrimSpace(s)
	if s == "" {
		return 0, nil
	}
	if strings.Contains(s, ":") {
		parts := strings.SplitN(s, ":", 2)
		mins, err := strconv.Atoi(parts[0])
		if err != nil {
			return 0, fmt.Errorf("invalid duration %q", s)
		}
		secs, err := strconv.ParseFloat(parts[1], 64)
		if err != nil {
			return 0, fmt.Errorf("invalid duration %q", s)
		}
		return time.Duration(mins)*time.Minute + time.Duration(secs*float64(time.Second)), nil
	}
	secs, err := strconv.Atoi(s)
	if err != nil {
		return 0, fmt.Errorf("invalid duration %q", s)
	}
	return time.Duration(secs) * time.Second, nil
}
