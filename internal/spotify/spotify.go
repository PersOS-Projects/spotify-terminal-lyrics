// Package spotify implements Spotify OAuth (PKCE) and the currently-playing API.
package spotify

import (
	"context"
	"crypto/rand"
	"crypto/sha256"
	"encoding/base64"
	"encoding/json"
	"errors"
	"fmt"
	"io"
	"net"
	"net/http"
	"net/url"
	"os/exec"
	"runtime"
	"strings"
	"time"

	"github.com/PersOS-Projects/spotify-terminal-lyrics/internal/config"
)

const (
	authURL  = "https://accounts.spotify.com/authorize"
	tokenURL = "https://accounts.spotify.com/api/token"
	apiBase  = "https://api.spotify.com/v1"
	scope    = "user-read-currently-playing user-read-playback-state"
)

// ErrLoginCancelled is returned when the browser flow never completes.
var ErrLoginCancelled = errors.New("login was cancelled or timed out")

// Client talks to the Spotify Web API.
type Client struct {
	HTTP        *http.Client
	ClientID    string
	RedirectURI string
	Token       *config.Token
}

// New builds a client for a Spotify app.
func New(clientID, redirectURI string) *Client {
	return &Client{HTTP: http.DefaultClient, ClientID: clientID, RedirectURI: redirectURI}
}

func randomString(n int) (string, error) {
	b := make([]byte, n)
	if _, err := rand.Read(b); err != nil {
		return "", err
	}
	return base64.RawURLEncoding.EncodeToString(b), nil
}

func codeChallenge(verifier string) string {
	sum := sha256.Sum256([]byte(verifier))
	return base64.RawURLEncoding.EncodeToString(sum[:])
}

// Login runs the Authorization Code + PKCE flow in the user's browser and
// returns a fresh token.
func (c *Client) Login(ctx context.Context) (*config.Token, error) {
	verifier, err := randomString(64)
	if err != nil {
		return nil, err
	}
	state, err := randomString(16)
	if err != nil {
		return nil, err
	}
	q := url.Values{}
	q.Set("response_type", "code")
	q.Set("client_id", c.ClientID)
	q.Set("scope", scope)
	q.Set("redirect_uri", c.RedirectURI)
	q.Set("state", state)
	q.Set("code_challenge_method", "S256")
	q.Set("code_challenge", codeChallenge(verifier))
	authorize := authURL + "?" + q.Encode()

	u, err := url.Parse(c.RedirectURI)
	if err != nil || u.Host == "" || u.Path == "" {
		return nil, fmt.Errorf("invalid redirect URI %q", c.RedirectURI)
	}
	codeCh := make(chan string, 1)
	errCh := make(chan error, 1)
	mux := http.NewServeMux()
	mux.HandleFunc(u.Path, func(w http.ResponseWriter, r *http.Request) {
		if r.URL.Query().Get("state") != state {
			errCh <- errors.New("login state mismatch, please retry")
			return
		}
		if e := r.URL.Query().Get("error"); e != "" {
			errCh <- fmt.Errorf("authorization failed: %s", e)
			return
		}
		code := r.URL.Query().Get("code")
		if code == "" {
			errCh <- errors.New("authorization callback had no code")
			return
		}
		w.Header().Set("Content-Type", "text/html; charset=utf-8")
		fmt.Fprintln(w, "<html><body><h2>Logged in</h2>You can close this tab and go back to the terminal.</body></html>")
		codeCh <- code
	})
	srv := &http.Server{Handler: mux}
	ln, err := net.Listen("tcp", u.Host)
	if err != nil {
		return nil, fmt.Errorf("could not listen on %s (is something already using that port?): %w", u.Host, err)
	}
	go srv.Serve(ln)
	defer srv.Close()

	fmt.Println("Opening your browser to authorize with Spotify…")
	fmt.Println("If nothing opens, visit this URL manually:")
	fmt.Println()
	fmt.Println(authorize)
	fmt.Println()
	openBrowser(authorize)

	var code string
	select {
	case code = <-codeCh:
	case err := <-errCh:
		return nil, err
	case <-ctx.Done():
		return nil, ErrLoginCancelled
	case <-time.After(5 * time.Minute):
		return nil, ErrLoginCancelled
	}
	return c.exchangeCode(ctx, code, verifier)
}

func (c *Client) exchangeCode(ctx context.Context, code, verifier string) (*config.Token, error) {
	form := url.Values{
		"grant_type":    {"authorization_code"},
		"code":          {code},
		"redirect_uri":  {c.RedirectURI},
		"client_id":     {c.ClientID},
		"code_verifier": {verifier},
	}
	return c.tokenRequest(ctx, form)
}

func (c *Client) tokenRequest(ctx context.Context, form url.Values) (*config.Token, error) {
	req, err := http.NewRequestWithContext(ctx, http.MethodPost, tokenURL, strings.NewReader(form.Encode()))
	if err != nil {
		return nil, err
	}
	req.Header.Set("Content-Type", "application/x-www-form-urlencoded")
	resp, err := c.HTTP.Do(req)
	if err != nil {
		return nil, err
	}
	defer resp.Body.Close()
	if resp.StatusCode != http.StatusOK {
		body, _ := io.ReadAll(io.LimitReader(resp.Body, 4096))
		return nil, fmt.Errorf("token request failed (%d): %s", resp.StatusCode, strings.TrimSpace(string(body)))
	}
	var tr struct {
		AccessToken  string `json:"access_token"`
		RefreshToken string `json:"refresh_token"`
		ExpiresIn    int    `json:"expires_in"`
		Scope        string `json:"scope"`
	}
	if err := json.NewDecoder(resp.Body).Decode(&tr); err != nil {
		return nil, err
	}
	if tr.AccessToken == "" {
		return nil, errors.New("token response had no access token")
	}
	return &config.Token{
		AccessToken:  tr.AccessToken,
		RefreshToken: tr.RefreshToken,
		ExpiresAt:    time.Now().Add(time.Duration(tr.ExpiresIn)*time.Second - 30*time.Second).Unix(),
		Scope:        tr.Scope,
	}, nil
}

// Refresh exchanges the refresh token for a new access token.
func (c *Client) Refresh(ctx context.Context) error {
	if c.Token == nil || c.Token.RefreshToken == "" {
		return errors.New("no refresh token saved; run `stl login` first")
	}
	form := url.Values{
		"grant_type":    {"refresh_token"},
		"refresh_token": {c.Token.RefreshToken},
		"client_id":     {c.ClientID},
	}
	t, err := c.tokenRequest(ctx, form)
	if err != nil {
		return err
	}
	if t.RefreshToken == "" {
		t.RefreshToken = c.Token.RefreshToken
	}
	c.Token = t
	return nil
}

func (c *Client) validToken(ctx context.Context) (string, error) {
	if c.Token == nil {
		return "", errors.New("not logged in; run `stl login` first")
	}
	if time.Now().Unix() >= c.Token.ExpiresAt {
		if err := c.Refresh(ctx); err != nil {
			return "", err
		}
	}
	return c.Token.AccessToken, nil
}

// Track is a track now playing on Spotify.
type Track struct {
	ID      string
	Name    string
	Artists []string
	Album   string
}

// ArtistLine renders the artists as a single line.
func (t Track) ArtistLine() string {
	return strings.Join(t.Artists, ", ")
}

// PrimaryArtist returns the first artist, when one is known.
func (t Track) PrimaryArtist() string {
	if len(t.Artists) > 0 {
		return t.Artists[0]
	}
	return ""
}

// NowPlaying is a snapshot of the user's playback.
type NowPlaying struct {
	Track    Track
	Progress time.Duration
	Duration time.Duration
	Playing  bool
}

// CurrentlyPlaying returns the current track, or nil when nothing is playing.
func (c *Client) CurrentlyPlaying(ctx context.Context) (*NowPlaying, error) {
	body, err := c.apiGet(ctx, "/me/player/currently-playing")
	if err != nil {
		return nil, err
	}
	if body == nil {
		return nil, nil
	}
	var p struct {
		IsPlaying  bool  `json:"is_playing"`
		ProgressMs int64 `json:"progress_ms"`
		Item       *struct {
			ID         string `json:"id"`
			Type       string `json:"type"`
			Name       string `json:"name"`
			DurationMs int64  `json:"duration_ms"`
			Artists    []struct {
				Name string `json:"name"`
			} `json:"artists"`
			Album struct {
				Name string `json:"name"`
			} `json:"album"`
		} `json:"item"`
	}
	if err := json.Unmarshal(body, &p); err != nil {
		return nil, err
	}
	if p.Item == nil || p.Item.Type == "episode" {
		return nil, nil
	}
	np := &NowPlaying{
		Track:    Track{ID: p.Item.ID, Name: p.Item.Name, Album: p.Item.Album.Name},
		Progress: time.Duration(p.ProgressMs) * time.Millisecond,
		Duration: time.Duration(p.Item.DurationMs) * time.Millisecond,
		Playing:  p.IsPlaying,
	}
	for _, a := range p.Item.Artists {
		np.Track.Artists = append(np.Track.Artists, a.Name)
	}
	return np, nil
}

func (c *Client) apiGet(ctx context.Context, path string) ([]byte, error) {
	tok, err := c.validToken(ctx)
	if err != nil {
		return nil, err
	}
	body, status, err := c.get(ctx, tok, path)
	if err != nil {
		return nil, err
	}
	if status == http.StatusUnauthorized {
		if err := c.Refresh(ctx); err != nil {
			return nil, err
		}
		tok, err = c.validToken(ctx)
		if err != nil {
			return nil, err
		}
		body, status, err = c.get(ctx, tok, path)
		if err != nil {
			return nil, err
		}
	}
	if status == http.StatusNoContent {
		return nil, nil
	}
	if status != http.StatusOK {
		return nil, fmt.Errorf("request to %s failed (%d)", path, status)
	}
	return body, nil
}

func (c *Client) get(ctx context.Context, token, path string) ([]byte, int, error) {
	req, err := http.NewRequestWithContext(ctx, http.MethodGet, apiBase+path, nil)
	if err != nil {
		return nil, 0, err
	}
	req.Header.Set("Authorization", "Bearer "+token)
	resp, err := c.HTTP.Do(req)
	if err != nil {
		return nil, 0, err
	}
	defer resp.Body.Close()
	body, err := io.ReadAll(io.LimitReader(resp.Body, 1<<20))
	if err != nil {
		return nil, 0, err
	}
	return body, resp.StatusCode, nil
}

func openBrowser(u string) {
	var cmd string
	var args []string
	switch runtime.GOOS {
	case "windows":
		cmd, args = "rundll32", []string{"url.dll,FileProtocolHandler", u}
	case "darwin":
		cmd, args = "open", []string{u}
	default:
		cmd, args = "xdg-open", []string{u}
	}
	_ = exec.Command(cmd, args...).Start()
}
