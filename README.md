# spotify-terminal-lyrics

`stl` shows the lyrics of the track you are playing on Spotify, live in your
terminal: the current line is highlighted and follows the song, with a progress
bar and an automatic reload when the track changes. It also prints lyrics for
any track without a Spotify login.

Lyrics come from [LRCLIB](https://lrclib.net), a free, community-run lyrics
database.

## Install

### Prebuilt binaries

Download from the [releases page](https://github.com/PersOS-Projects/spotify-terminal-lyrics/releases):

| Platform | Archive |
| --- | --- |
| Linux x86-64 | `stl-linux-amd64.tar.gz` (extract, run `./stl`) |
| Windows x86-64 | `stl-windows-amd64.zip` (extract, run `stl.exe`) |

On Linux, `tar -xzf stl-linux-amd64.tar.gz && sudo mv stl /usr/local/bin/`
puts it on your PATH.

### From source

Needs Rust 1.74 or newer:

```sh
cargo build --release
# binary at target/release/stl
```

## Setup (for the live view)

The live view needs your own Spotify app, because Spotify requires each client
to identify itself:

1. Open the [Spotify developer dashboard](https://developer.spotify.com/dashboard)
   and create an app (any name; "Web API" is the right kind).
2. In the app's **Settings → Redirect URIs** add exactly
   `http://127.0.0.1:8888/callback`.
3. Save your client ID:
   ```sh
   stl set-client-id YOUR_CLIENT_ID
   ```
   (or set `SPOTIFY_CLIENT_ID` in the environment).
4. Log in once; your browser opens, and the token is stored in your user config
   directory:
   ```sh
   stl login
   ```

The token refreshes itself, so this is a one-time step. If you pick a different
port, add that redirect URI too and pass `stl login -redirect-uri URI`.

## Usage

### Live view

```sh
stl
```

Start a track on any Spotify device and `stl` follows it: the line being sung
is highlighted, the rest fades to grey, and the header shows the track, artist
and progress. Press Ctrl+C to stop.

### Lyrics for a track

```sh
stl lyrics -a ARTIST -t TITLE
```

Example:

```sh
$ stl lyrics -a Nirvana -t "Come as You Are" -duration 3:39
Come as you are, as you were
As I want you to be
As a friend, as a friend
As an old enemy
...
```

Show the timestamps of synced lyrics:

```sh
$ stl lyrics -a Nirvana -t "Come as You Are" -timestamps
[0:17] Come as you are, as you were
[0:22] As I want you to be
...
```

### Flags for `stl lyrics`

| Flag | Meaning |
| --- | --- |
| `-a`, `-artist` | Artist name (required) |
| `-t`, `-title` | Track title (required) |
| `-album` | Album name; improves matching and avoids wrong versions |
| `-duration` | Track length as `3:45` or `225` seconds; picks the right version |
| `-timestamps` | Show `[m:ss]` before each synced line |
| `-h`, `-help` | Help for the lyrics command |

A title and artist may also be given positionally:
`stl lyrics "Come as You Are" Nirvana`.

### Other commands

| Command | Meaning |
| --- | --- |
| `stl login` | Authorize with Spotify (opens your browser) |
| `stl logout` | Forget the saved token |
| `stl set-client-id ID` | Save your Spotify app client ID |
| `stl version` | Print the version |
| `stl help` | Top-level help |

### How it looks up lyrics

1. `GET /api/get` with the exact title, artist, album and duration; the result
   that matches your title and artist and is closest in length wins.
2. If that misses, `GET /api/search` runs the same match against the search
   results.
3. Time-synced lyrics are preferred; plain lyrics are used when the track has
   no timings, and instrumental tracks print `♪ instrumental ♪`.

Behind a corporate proxy, `HTTPS_PROXY` / `ALL_PROXY` are honoured (local
Spotify login callbacks never go through it).

Piping into another program is safe: `stl lyrics ... | head` exits quietly when
the reader closes the pipe.

## Where settings live

| OS | Directory |
| --- | --- |
| Linux | `~/.config/spotify-terminal-lyrics/` |
| macOS | `~/Library/Application Support/spotify-terminal-lyrics/` |
| Windows | `%APPDATA%\spotify-terminal-lyrics\` |

`config.json` holds the client ID and redirect URI, `token.json` the Spotify
token. Set `STL_CONFIG_DIR` to use another directory.

## Troubleshooting

- **"no Spotify client ID known"** — run `stl set-client-id YOUR_CLIENT_ID`
  after creating the app, and make sure the redirect URI matches exactly.
- **"could not listen on 127.0.0.1:8888"** — something else is using the port;
  log in with another one, e.g. `stl login -redirect-uri http://127.0.0.1:8899/callback`,
  after adding it to your Spotify app.
- **Something else** — run `stl doctor`: it prints your settings, the proxy in
  use, the token state and exactly what Spotify answers.
- **"spotify: request to … failed: Connection Failed"** — Spotify is blocked or
  unreachable on your network. `stl` uses `HTTPS_PROXY`/`ALL_PROXY` and, on
  Windows, the system proxy from Settings → Network & Internet → Proxy, so a
  proxy or VPN app that sets one of those is enough; with a VPN in TUN mode it
  needs nothing.
- **"request to … failed (403/401)"** — the token or account cannot read
  playback; run `stl logout && stl login`. Free accounts work, but the track
  must be playing on an active device.
- **Nothing plays** — make sure Spotify is playing somewhere (phone, desktop or
  web player) and not paused for long; `stl` polls every two seconds.
- **Persian/Arabic text looks broken on Windows** — no: `stl` shapes and
  reorders Arabic-script lyrics itself, so Persian lines read right-to-left even
  in the classic console.
- **Colours look wrong on Windows** — use Windows Terminal, or set `NO_COLOR=1`.

## Development

```sh
cargo test        # unit tests: LRC parsing, matching, auth, rendering
cargo build       # debug binary
```

The tests run against a local HTTP stub, so they need no network and no Spotify
account.

### Cross-compiling a Windows build from Linux

```sh
rustup target add x86_64-pc-windows-gnu
cargo build --release --target x86_64-pc-windows-gnu
```

This needs a mingw-w64 toolchain (`apt install gcc-mingw-w64-x86-64` on
Debian/Ubuntu, or a Linux build of [llvm-mingw](https://github.com/mstorsjo/llvm-mingw)
with `libgcc.a`/`libgcc_eh.a` aliased to compiler-rt and libunwind).

The previous Go implementation (`main.go`, `internal/`) is still in the tree for
reference; it is not part of the Rust build.

## License

GPL-3.0. See [LICENSE](LICENSE).
