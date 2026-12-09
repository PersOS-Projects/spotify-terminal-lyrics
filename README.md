# spotify-terminal-lyrics

`stl` prints the lyrics of any track in your terminal, time-synced when LRCLIB
has timings for it. It is a small Rust rewrite of the earlier Spotify live-view
tool, kept to lyrics only: no login, no Spotify account, no client ID.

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

## Usage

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

### Flags

| Flag | Meaning |
| --- | --- |
| `-a`, `-artist` | Artist name (required) |
| `-t`, `-title` | Track title (required) |
| `-album` | Album name; improves matching and avoids wrong versions |
| `-duration` | Track length as `3:45` or `225` seconds; picks the right version |
| `-timestamps` | Show `[m:ss]` before each synced line |
| `-h`, `-help` | Help for the lyrics command |

`stl version` prints the version, `stl help` the top-level help. A title and
artist may also be given positionally: `stl lyrics "Come as You Are" Nirvana`.

### How it looks up lyrics

1. `GET /api/get` with the exact title, artist, album and duration; the result
   that matches your title and artist and is closest in length wins.
2. If that misses, `GET /api/search` runs the same match against the search
   results.
3. Time-synced lyrics are preferred; plain lyrics are used when the track has
   no timings, and instrumental tracks print `♪ instrumental ♪`.

Behind a corporate proxy, `HTTPS_PROXY` / `ALL_PROXY` are honoured.

Piping into another program is safe: `stl lyrics ... | head` exits quietly when
the reader closes the pipe.

## Development

```sh
cargo test        # unit tests: LRC parsing, matching, CLI rendering
cargo build       # debug binary
```

The tests run against a local HTTP stub, so they need no network.

### Cross-compiling a Windows build from Linux

```sh
rustup target add x86_64-pc-windows-gnu
cargo build --release --target x86_64-pc-windows-gnu
```

This needs a mingw-w64 toolchain (`apt install gcc-mingw-w64-x86-64` on
Debian/Ubuntu, or a Linux build of [llvm-mingw](https://github.com/mstorsjo/llvm-mingw)
with `libgcc.a`/`libgcc_eh.a` aliased to compiler-rt and libunwind).

The previous Go implementation of the Spotify live view (`main.go`,
`internal/`) is still in the tree for reference; it is not part of the Rust
build.

## License

GPL-3.0. See [LICENSE](LICENSE).
