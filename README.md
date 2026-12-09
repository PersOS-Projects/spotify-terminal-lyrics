# spotify-terminal-lyrics

`stl` shows the lyrics of the track you are playing on Spotify, live in your
terminal. The current line is highlighted and follows the song as it plays;
change tracks and the lyrics follow. Works on Linux and Windows (and macOS),
and ships as a single static binary with no runtime dependencies.

```
Come as You Are — Nirvana
█████░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░ ► 0:41 / 3:39

  Come as you are, as you were
  As I want you to be
▶ As a friend, as a friend
  As an old enemy
  Take your time, hurry up
```

Lyrics come from [LRCLIB](https://lrclib.net), a free community lyrics
database with time-synced (LRC) lyrics.

## Setup

1. Build the binary (or grab one from `build/`):

   ```sh
   go build -trimpath -o stl .
   ```

2. Create a Spotify app at <https://developer.spotify.com/dashboard>:
   - Any name and description.
   - Under **Settings → Redirect URIs** add exactly
     `http://127.0.0.1:8888/callback`.
   - Copy the **Client ID** (no client secret is needed).

3. Save the client ID and log in:

   ```sh
   ./stl set-client-id YOUR_CLIENT_ID
   ./stl login
   ```

   `login` opens your browser; approve access and return to the terminal.
   The token is saved and refreshed automatically from then on.

4. Play something on Spotify and run:

   ```sh
   ./stl
   ```

   Press `Ctrl+C` to quit.

The client ID can also come from the `SPOTIFY_CLIENT_ID` environment variable
instead of the saved config.

## Commands

| Command | What it does |
| --- | --- |
| `stl` / `stl watch` | Live lyrics for the currently playing track |
| `stl lyrics -a ARTIST -t TITLE` | Print lyrics for any track (no Spotify login) |
| `stl login` | Authorize with Spotify |
| `stl logout` | Delete the saved token |
| `stl set-client-id ID` | Save your Spotify app client ID |
| `stl version` | Print the version |

Useful `lyrics` flags:

```sh
stl lyrics -a "Nirvana" -t "Come as You Are"                # plain
stl lyrics -a "Nirvana" -t "Come as You Are" -timestamps    # [m:ss] timed
stl lyrics -a "Daft Punk" -t "Get Lucky" -album "Random Access Memories" -duration 6:09
```

The album and duration hints improve matching when several versions of a
track exist.

## Building for Windows

Cross-compile from Linux/macOS:

```sh
GOOS=windows GOARCH=amd64 go build -trimpath -ldflags "-s -w" -o stl.exe .
```

Run `stl.exe` in Windows Terminal (or any console with virtual terminal
support, which `stl` enables itself on Windows 10+). On the same machine:

```sh
go build -o stl.exe .
```

## Settings and files

Everything lives in the user config directory:

- Linux: `~/.config/spotify-terminal-lyrics/`
- Windows: `%AppData%\spotify-terminal-lyrics\`
- macOS: `~/Library/Application Support/spotify-terminal-lyrics/`

`config.json` holds the client ID and redirect URI; `token.json` holds the
Spotify token. Override the directory with `STL_CONFIG_DIR`.

Terminal size is detected automatically; `COLUMNS` and `LINES` are used when
it cannot be. Set `NO_COLOR=1` to turn off colors.

## Troubleshooting

- **"stdout is not a terminal"** — the live view needs a real terminal; use
  `stl lyrics` when piping output.
- **"no Spotify client ID known"** — run `stl set-client-id YOUR_CLIENT_ID`.
- **Login page says INVALID_CLIENT: Invalid redirect URI** — the redirect URI
  in your Spotify app must match `http://127.0.0.1:8888/callback` exactly,
  or pass the one you registered with `stl login -redirect-uri ...`.
- **Nothing plays / no error** — make sure Spotify is playing on some device
  and that your account can use the Web API (apps created since November
  2024 need the listener to have Premium).
- **No lyrics found** — LRCLIB is community-maintained; obscure tracks,
  covers and brand-new releases may be missing. Run
  `stl lyrics -a "..." -t "..."` to check the match.

## Development

```sh
go test ./...
go vet ./...
```

Layout: `main.go` (CLI and live view loop), `internal/spotify` (OAuth PKCE and
currently-playing API), `internal/lyrics` (LRCLIB client and LRC parser),
`internal/ui` (ANSI rendering and terminal size), `internal/config` (settings
and token storage).

## License

GPL-3.0, see [LICENSE](LICENSE).
