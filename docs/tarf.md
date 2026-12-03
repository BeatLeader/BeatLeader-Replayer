# TARF replays

Open a `.tarf` file from the Replays picker or drop it on the viewer. An optional map ZIP can be dropped with it. For a link, use:

```text
/?tarfPath=https%3A%2F%2Fexample.com%2Freplay.tarf
/?tarfPath=/recordings/play.tarf&map=/maps/song.zip
```

`tarfpath` is an alias. `link` also accepts URLs ending in `.tarf`. Relative paths are relative to the viewer page. Remote hosts must serve their files with browser CORS access. A map ZIP supplied with the replay wins over its embedded map; embedded map files win over downloading the map by hash.

The reader supports TARF major version 1. Records may be stored or raw-deflated; decoded lengths and CRC32 are checked. Motion uses predictive blocks and normalized quaternions. Cuts, misses, bombs, walls, height changes and pauses are supported.

Embedded maps may be stored, deflated or packed JSON. Complete records from interrupted files can still play. Corrupt complete records report their file offset. Unknown record types are validated, then skipped.

Explicit viewer colors override recorded colors. With **Apply player's settings**, the recorded HitScoreVisualizer profile applies unless a shared URL or BeatLeader profile config takes priority.

Structured note identities match by time, lane, color and cut direction; scoring types come from the map because source enums differ between game versions. Original BSOR IDs, custom-data extensions and quaternion controller offsets are retained.

The decoder keeps TA score/combo/energy events and mid-play modifiers in metadata. The Rust game derives scoring from cuts and does not apply those modifier events. Euler/shared controller offsets are not translated.

Decoding runs in the browser in `web/tarf.js`, using the checked-in TA protobuf schemas. It adapts the result to the Rust player's existing BSOR input; native file opening has not gained TARF support. `python3 tools/ta-schema.py` regenerates field tables after a schema update. The packed JSON reader is adapted from ChroViewer.

`node tools/tarf-tests.mjs` verifies a captured TA recording, checks corruption/interruption handling and walks the adapted BSOR records independently. See [fixture provenance](../tools/fixtures/README.md) for counts and the source. Additional real replay URLs or file paths can be passed as arguments. To validate the bytes in Rust too:

```sh
node tools/tarf-tests.mjs --bsor-dir /tmp/replayx-bsor
cargo run -p bsr-format --example replay-check -- /tmp/replayx-bsor/replay-0.bsor
```
