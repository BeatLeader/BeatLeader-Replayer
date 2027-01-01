# Testing browser integrations

Build the wasm modules and start the server as described in the README. The server serves the captured TA fixture at `/fixtures/ta-captured.tarf` and fetches missing environment packs from BeatLeader's CDN.

These open real recorded data:

```text
http://127.0.0.1:3020/?tarfPath=/fixtures/ta-captured.tarf&time=10000
http://127.0.0.1:3020/?config=/examples/tarf.json
http://127.0.0.1:3020/?config=/examples/map-pool.json
```

The fixture's map is downloaded by its recorded hash. Its provenance and controlled test header are described in [tools/fixtures/README.md](../tools/fixtures/README.md). Additional TARF paths or public URLs can be passed to the decoder check:

```sh
node tools/tarf-tests.mjs /path/to/another.tarf
node tools/tarf-tests.mjs --bsor-dir /tmp/replayx-bsor
cargo run -p bsr-format --example replay-check -- /tmp/replayx-bsor/replay-0.bsor
node tools/ta-live-tests.mjs
node tools/embed-tests.mjs
node tools/query-tests.mjs
cargo test -p bsr-format -p bsr-game
```

The TARF and TA ingest checks use captured motion/cuts. The Rust check independently decodes the adapted BSOR bytes. The configuration test starts a real local HTTP server, including a redirect, and checks URL resolution and page-only settings. It needs permission to listen on localhost.

## Browser checks

Install `puppeteer-core` locally or in a temporary directory, and choose a Chromium browser installed on the machine. For example, on macOS with Brave:

```sh
npm install --prefix /tmp/replayx-browser puppeteer-core
export PUPPETEER_MODULE=/tmp/replayx-browser/node_modules/puppeteer-core
export CHROME_PATH='/Applications/Brave Browser.app/Contents/MacOS/Brave Browser'
node tools/embed-browser-tests.mjs
```

`PUPPETEER_MODULE` can be omitted when `puppeteer-core` is available through normal Node resolution. `CHROME_PATH` defaults to Google Chrome on macOS/Windows and `/usr/bin/chromium` on Linux. An optional first argument selects a different viewer root URL.

The browser suite loads the captured replay and its map through the Rust WebGPU renderer. It checks:

- Messages from a different-origin parent, and an opaque-origin sibling window being ignored.
- TARF startup paused at ten seconds, with zero unmatched replay events.
- Playback, pause, clock holding and settings that do not become saved user preferences.
- Actual rendered frame count at a 30 FPS cap.
- Advancing through two real-map segments in a Zen lightshow sequence.

For screenshots and timing diagnostics, the existing probe accepts the same environment variables:

```sh
node tools/probe.js --url 'http://127.0.0.1:3020/?config=/examples/tarf.json' \
  --seek 10 --pause --secs 3 --shot /tmp/replayx-tarf.png
```

`node tools/map-stall-browser-tests.mjs` previews a real map while one request is never answered: the mirror's `info.dat` (the map must play from the zip) and the AAC probe (it must play the folder's `song`). Each must be ready within the stall limit plus the fallback's download.

The browser tools enable Chromium's autoplay test policy. A normal browser may still need a user click to start audio. Unauthenticated BeatLeader profile requests can return 401/404 without failing replay playback.

## Live streams

Use an actively streaming TA player for a real network check:

```sh
node tools/ta-live-check.mjs <player-id>
node tools/ta-live-check.mjs <player-id> wss://server.tournamentassistant.net:8676 /tmp/ta-packets
```

The optional directory stores received binary packets. Exit 0 requires a real start packet and motion frames; exit 2 means no replay arrived during the 15-second window. An idle-channel connection is not a playback pass. Active production playback was verified on 2026-12-04 for player `76561198373666538` through Chromium/WebGPU: the rendered clock, packet sequences and received frame counts advanced without replay errors. The captured start-packet regression test covers the `PC` platform-label issue that prevented info decoding.

The Windows replay-catalog tests need their external catalog and environment assets and are ignored by default. Windows OBS/Spout output is not covered by the browser suites.


## Compositor

Open `/examples/compositor.html` for a checkerboard parent with real recorded/live examples, or `/?config=/examples/compositor-recorded.json` directly. Gaps between POVs must show the checkerboard. Live examples depend on the named player actually streaming.

```sh
node tools/compositor-tests.mjs
PUPPETEER_MODULE=/path/to/puppeteer-core CHROME_PATH=/path/to/chrome node tools/compositor-browser-tests.mjs http://127.0.0.1:3020/
```

The compositor suite checks transparent pixels outside POVs, two cameras sharing one simulation, playback and offsets, 2/6/8 players, audio handover, focus, resize and cleanup. It logs resolution, frame times and cache counters so results can be compared on the same machine and settings.


```sh
PUPPETEER_MODULE=/path/to/puppeteer-core CHROME_PATH=/path/to/chrome node tools/compositor-embed-tests.mjs http://127.0.0.1:3020/
PUPPETEER_MODULE=/path/to/puppeteer-core CHROME_PATH=/path/to/chrome node tools/compositor-live-browser-tests.mjs http://127.0.0.1:3020/
```

The embed suite uses different parent/viewer origins and checks that an opaque-origin sibling is ignored, then tests existing ChroViewer config/transport packets and root configuration-file startup. The live suite needs `ws` (included by puppeteer-core); it delivers unchanged captured production TA packets over a real local WebSocket and loads their actual map/audio. It checks advancing motion, two cameras using one socket/audio owner, starvation holding the song clock and source cleanup. Controlled delivery timing makes this reproducible even when the real production player is offline. `/examples/compositor-live.json` connects to the actual production TA server instead.

`tools/compositor-source-browser-tests.mjs` also runs against the same viewer URL. It checks real missing-file HTTP failures and retry isolation, recovery to the captured TARF, a player joining the running common clock without restarting audio, and a real map lightshow preview with strict non-interactable walls.

The [saber suite](custom_sabers.md#testing-original-files) needs the sibling ChroViewer source bundles, or a supplied directory of `.saber`, `.saber2`, `.whacker` or `.qsaber` files. It checks rendering, live settings, per-player choices, URL sharing, failed replacements and persistence. `tools/ta-saber-browser-tests.mjs` checks the sabers TA players share, in TARF files and live streams, and live buffering in the compositor.