# streampro

> Download MPEG-DASH streams to local files. Fast, concurrent, Rust-powered.

## Features

- 📥 Download DASH streams from any MPD manifest URL
- ⚡ Parallel segment downloads (configurable concurrency)
- 📊 Progress bar with ETA
- 🎵 Works with audio, video, or any DASH stream **without DRM**
- 🏗️ Handles Unified Streaming Platform quirks (BaseURL resolution)

## Installation

```bash
git clone https://github.com/reuniware/streampro.git
cd streampro
cargo build --release
```

Binary will be at `target/release/streampro`.

## Usage

```bash
streampro --mpd <MPD_URL> [-o output.m4a] [-j 10]
```

### Options

| Flag | Default | Description |
|---|---|---|
| `--mpd` | *(required)* | URL of the DASH MPD manifest |
| `-o` | `output.m4a` | Output file path |
| `-j` | `10` | Number of concurrent downloads |

### Example

```bash
# Download audio from a replay
streampro \
  --mpd "https://cdn.example.com/stream.ism/dash/manifest.mpd" \
  -o replay.m4a \
  -j 20
```

## How it works

1. Fetches and parses the DASH MPD manifest (XML)
2. Extracts the `SegmentTimeline` to compute all segment URLs
3. Downloads the init segment
4. Downloads all media segments in parallel with `buffer_unordered`
5. Concatenates everything in order into the output file

## Limitations

- **No DRM support**: Encrypted streams (Widevine, PlayReady) cannot be decrypted
- **First Representation only**: If the MPD contains multiple bitrates, only the first one is downloaded
- **Static streams only**: `type="dynamic"` (live) streams are not yet supported
- **In-memory buffering**: All segments are held in RAM before writing to disk

## Supported platforms

- Windows, macOS, Linux
- Rust 1.80+ (edition 2021)

## License

MIT
