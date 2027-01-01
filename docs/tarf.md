# TARF replays

Open a `.tarf` file from the Replays picker or drop it on the viewer. An optional map ZIP can be dropped with it. For a link, use:

```text
/?tarfPath=https%3A%2F%2Fexample.com%2Freplay.tarf
/?tarfPath=/recordings/play.tarf&map=/maps/song.zip
```

`tarfpath` is an alias. `link` also accepts URLs ending in `.tarf`. Relative paths are relative to the viewer page. Remote hosts must serve their files with browser CORS access. A map ZIP supplied with the replay wins over its embedded map; embedded map files win over downloading the map by hash.

The reader supports TARF major version 1. Records may be stored or raw-deflated; decoded lengths and CRC32 are checked. Motion uses predictive blocks and normalized quaternions. Cuts, misses, bombs, walls, height changes and pauses are supported.

A file may decode to at most 128 MiB, embedded map included. The header may decode to 65 MiB (a 64 MiB embedded map, as large as a map zip may be), every other record to 1 MiB. A file holds at most 131,072 records, 524,288 motion frames (73 minutes at 120 fps) and 131,072 events. The captured recording has records under 16 KB and per second 29 frames, 10 events and 0.3 records.

Modifier names (`NoFail`, `FasterSong`, ...) become BeatLeader's codes (`NF`, `FS`, ...). As in BSOR, the replay speed is the practice speed: a practice block other than the neutral start 0 / speed 1 sets it; otherwise the SS / FS / SF modifier decides.

Embedded maps may be stored, deflated or packed JSON. Complete records from interrupted files can still play. Corrupt complete records report their file offset. Unknown record types are validated, then skipped.

Explicit viewer colors override recorded colors. With **Apply player's settings**, the recorded HitScoreVisualizer profile applies unless a shared URL or BeatLeader profile config takes priority.

TA 1.6.0 writes the player's custom saber in the header's `custom_fields` map: `sabers` (the guid), `sabers_url` and `sabers_endpoint`. The URL wins; otherwise the endpoint and the guid make one. A site that serves the file with a sealed saber adds `sabers_format` set to `sealed`; TA itself writes none. With **Apply player's settings** and **Player's saber** it is drawn when the viewer has no custom saber of its own; a download that fails draws the defaults. See [custom_sabers.md](custom_sabers.md#the-players-own-saber).

A recording that starts partway through a play (a clip) may say where the score stood at its first frame with the header extension `bsor.custom-data/replayx:start-state`; see [moment compilations](bkmc.md#clip-recordings).

Structured note identities match by time, lane, color and cut direction; scoring types come from the map because source enums differ between game versions. Original BSOR IDs, custom-data extensions and quaternion controller offsets are retained.

The decoder keeps TA score/combo/energy events and mid-play modifiers in metadata. The Rust game derives scoring from cuts and does not apply those modifier events. Euler/shared controller offsets are not translated.

Decoding is `crates/bsr-format`'s `ta` module (the `ta` feature), using the checked-in TA protobuf schemas; the page runs it as the wasm package `site/src/app/pkg-tarf` (`crates/bsr-tarf-web`, loaded with the first recording or TA stream) and the native app opens `.tarf` files (the open box, the file dialog, dropped files, the command line and `tarfPath` / `.tarf` links) with it. It adapts the result to the player's existing BSOR input. `python3 tools/ta-schema.py` regenerates the Rust message types and decoders (`crates/bsr-format/src/ta/schema.rs`) after a schema update. The packed JSON reader is adapted from ChroViewer.

`cargo test -p bsr-format` checks the BSOR bytes, error texts, packed JSON and TA live records against the frozen outputs of the page's former TypeScript reader (`crates/bsr-format/tests/fixtures/js-tarf.json`). `node tools/tarf-tests.mjs` verifies a captured TA recording through the page's package, checks corruption/interruption handling and walks the adapted BSOR records independently. See [fixture provenance](../tools/fixtures/README.md) for counts and the source. Additional real replay URLs or file paths can be passed as arguments. To validate the bytes in Rust too:

```sh
node tools/tarf-tests.mjs --bsor-dir /tmp/replayx-bsor
cargo run -p bsr-format --example replay-check -- /tmp/replayx-bsor/replay-0.bsor
```
