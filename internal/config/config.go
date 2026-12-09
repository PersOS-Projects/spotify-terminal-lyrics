// Package config stores the app settings and the Spotify token on disk.
package config

import (
	"encoding/json"
	"errors"
	"fmt"
	"os"
	"path/filepath"
)

// DefaultRedirectURI is the redirect URI the app registers in Spotify.
const DefaultRedirectURI = "http://127.0.0.1:8888/callback"

// Token is a stored Spotify OAuth token.
type Token struct {
	AccessToken  string `json:"access_token"`
	RefreshToken string `json:"refresh_token"`
	ExpiresAt    int64  `json:"expires_at"` // unix seconds
	Scope        string `json:"scope,omitempty"`
}

// Config holds settings that survive across runs.
type Config struct {
	ClientID    string `json:"client_id,omitempty"`
	RedirectURI string `json:"redirect_uri,omitempty"`
}

// Dir returns the directory that holds config.json and token.json.
func Dir() (string, error) {
	if d := os.Getenv("STL_CONFIG_DIR"); d != "" {
		return d, nil
	}
	base, err := os.UserConfigDir()
	if err != nil {
		return "", fmt.Errorf("could not locate config directory: %w", err)
	}
	return filepath.Join(base, "spotify-terminal-lyrics"), nil
}

// Load reads config.json, returning defaults when it does not exist.
func Load() (*Config, error) {
	c := &Config{RedirectURI: DefaultRedirectURI}
	dir, err := Dir()
	if err != nil {
		return c, nil
	}
	data, err := os.ReadFile(filepath.Join(dir, "config.json"))
	if err != nil {
		if !errors.Is(err, os.ErrNotExist) {
			return c, fmt.Errorf("could not read config: %w", err)
		}
		return c, nil
	}
	if err := json.Unmarshal(data, c); err != nil {
		return &Config{RedirectURI: DefaultRedirectURI}, nil
	}
	if c.RedirectURI == "" {
		c.RedirectURI = DefaultRedirectURI
	}
	return c, nil
}

// Save writes config.json.
func Save(c *Config) error {
	dir, err := Dir()
	if err != nil {
		return err
	}
	if err := os.MkdirAll(dir, 0o700); err != nil {
		return err
	}
	data, err := json.MarshalIndent(c, "", "  ")
	if err != nil {
		return err
	}
	return os.WriteFile(filepath.Join(dir, "config.json"), append(data, '\n'), 0o600)
}

// LoadToken reads token.json.
func LoadToken() (*Token, error) {
	dir, err := Dir()
	if err != nil {
		return nil, err
	}
	data, err := os.ReadFile(filepath.Join(dir, "token.json"))
	if err != nil {
		return nil, err
	}
	t := &Token{}
	if err := json.Unmarshal(data, t); err != nil {
		return nil, fmt.Errorf("corrupt token file: %w", err)
	}
	if t.AccessToken == "" {
		return nil, errors.New("token file has no access token")
	}
	return t, nil
}

// SaveToken writes token.json.
func SaveToken(t *Token) error {
	dir, err := Dir()
	if err != nil {
		return err
	}
	if err := os.MkdirAll(dir, 0o700); err != nil {
		return err
	}
	data, err := json.MarshalIndent(t, "", "  ")
	if err != nil {
		return err
	}
	return os.WriteFile(filepath.Join(dir, "token.json"), append(data, '\n'), 0o600)
}

// ClearToken removes token.json when present.
func ClearToken() error {
	dir, err := Dir()
	if err != nil {
		return err
	}
	err = os.Remove(filepath.Join(dir, "token.json"))
	if errors.Is(err, os.ErrNotExist) {
		return nil
	}
	return err
}
