# Replay fixtures

`ta-captured.tarf` comes from BeatKhana `backend-ts/test/fixtures/live-ac/assembled.tarf`. It contains captured motion and event records, not generated motion. The source fixture has a controlled anticheat test header, so it is not an unmodified production archive. Its motion/event/footer records are preserved byte for byte: SHA-256 `db578f2dfc45767aae4a2ae35c662e0149d1bce259223a8387d34622059bd0dc`. It contains 3,098 frames, 1,073 events, 1,073 notes (1,061 good cuts) and map hash `547697D4B7139C67E9823B7AF6C7F9BC8C31B0EC`.

Run `node tools/tarf-tests.mjs` for captured-data and corruption checks. Additional file paths or HTTP URLs can be passed as arguments. `--bsor-dir /tmp/replayx-bsor` also writes the adapted BSOR files for independent Rust validation with `cargo run -p bsr-format --example replay-check -- <file.bsor>`.

`ta-live-start.bin` is an unmodified ReplayStreamPacket start message captured on 2026-12-04 from the production TournamentAssistant socket for player `76561198373666538`. Its metadata reports platform `PC`, which exposed BSOR's platform-length-based name recovery. The regression check decodes the real packet, adapts the platform and verifies that the complete info struct is consumed without corrupting the player name or map hash.

`ta-live-captured.bin` is a length-framed capture of 55 original production TA packets (start plus 54 chunks), used by `tools/compositor-live-browser-tests.mjs` with a real local WebSocket and actual map/audio. Each packet has a four-byte little-endian byte-length prefix. See [capture details and SHA-256](../../docs/ta_live.md). No packet metadata, motion or event bytes have been generated or edited. The test only controls delivery timing.
