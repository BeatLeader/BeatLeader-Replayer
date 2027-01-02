# TournamentAssistant live replays

Open a TA player with either URL form:

```text
/?taLive=76561198000000000
/?liveSource=ta&playerId=76561198000000000
```

The second form is compatible with ChroViewer. `liveSource=cocu` selects CompCube's compatible server. `taSocket` can supply another server base, for example `ws://localhost:8676`. The viewer appends `/live/u/<encoded player ID>` to that base. A player must actually be streaming; these sample IDs do not identify an active stream. BeatLeader's existing `?live=<player ID>` is unchanged.

The socket receives binary protobuf `ReplayStreamPacket` messages from `protocols/replay_stream.proto`. It sends no login or subscription envelope. Start packets choose the map hash, difficulty, characteristic, player settings and saber colors. TA's modifier names become BeatLeader's codes (`NoFail` is `NF`); with no practice settings in the stream, the SS / FS / SF modifier sets the speed. NaN and infinite floats decode, and 64-bit integers beyond 2^53 stay exact as BigInts, so such values don't drop a packet; poses and pauses without a finite time are skipped. Chunks append poses, cuts and height events through the Rust player's existing live inputs. Duplicate nonzero cursor sequences are ignored. A repeated start for the same stream keeps the received cursor; a new stream resets playback. The client reconnects with jittered backoff and accepts the server's replayed history.

Playback stays only as far behind the newest frame as the stream needs. The viewer measures when chunks arrive and how far each one moves the edge. The longest wait for the next chunk in the last 20 seconds, or the latest a cut arrived after its frame, plus 0.3 s of headroom, sets the delay. It is kept between 0.35 and 4 seconds. Until six chunks have arrived it starts at 0.8 s. A pause or a silence longer than three seconds starts the measurement again. With the plugin's quarter-second chunks this settles near 0.65 s. A `delay` given to a compositor `taLive` source fixes the delay instead.

Playback holds at the received edge and follows it until the viewer seeks. A `Go live` command returns to the delay. Pause packets hold the transport at their song time. End packets finalize the replay and its clear/fail/quit state. Browser audio permission can still require a click; accepting a message cannot grant Web Audio permission.

## Player settings in the start packet

TA 1.6.0 sends the player's settings as start packet extensions:

| Extension | Content | Used for |
| --- | --- | --- |
| `ta.play-settings` | Little-endian play settings: version 1, jump distance, nine optional colors, then environment and effect settings | The player's color scheme, preferred over the metadata's saber colors, and their environment effects for the played difficulty (`environmentEffects: 'player'`) |
| `ta.hsv-profile` | The player's HitScoreVisualizer profile, as JSON | The recorded hit score config, at most 256 KiB |
| `ta:saber` | `{guid, fileName, url, endpoint}`, and `format: "sealed"` for a [sealed saber](custom_sabers.md#sealed-sabers) | The player's custom saber |

Released TA plugins before 1.6.0 send the same play settings as `scoresaber.play-settings`, and the HSV profile as `scoresaber.hsv-config` in ScoreSaber's binary codec, which the adapter turns back into the profile's JSON. The `ta.*` extensions win when a packet has both. A TARF recording without its own HSV profile uses a `scoresaber.hsv-config` source extension the same way. The captured start packet below is from such a plugin.

The saber is downloaded from `url`, or from `endpoint` followed by the guid. Without either, it is ignored. The colors, HSV profile and saber apply with **Apply player's settings**, like a TARF file's; the saber also needs **Player's saber** and no custom saber chosen by the viewer. The saber is described in [custom_sabers.md](custom_sabers.md#the-players-own-saber).

The adapter does not apply authoritative score/combo/energy events. BeatLeader streams use their own socket protocol. For several synchronized replay cameras, use the [compositor](compositor.md), which owns the shared clock and audio.

`tools/fixtures/ta-live-start.bin` is a captured production start packet. It covers TA's `PC` platform label, which must be translated to a canonical BSOR platform name before decoding the info section. Use `tools/ta-live-check.mjs` with a streaming player to check current server playback.

`tools/fixtures/ta-live-captured.bin` holds 55 captured production packets for player `76561198373666538`, stream `ta-pc-5c31d260d5b741aeb3c95619a2c40834`. Each has a four-byte little-endian length prefix. The start packet is followed by chunks 553–606, covering about 146.865–161.254 seconds on map `48464C8EAB7624752B51E9782D0BE4F3D5650C06`. SHA-256: `9cac5e21e440533491b5aa0b8074415eb698674627befc9866ce6011d0af8af7`. The live browser test sends these packets over a local WebSocket and loads their map/audio. It delays delivery to check buffering and resumption, so the test also works when the production player is offline.

`tools/ta-saber-browser-tests.mjs` builds streams from these packets with the TA 1.6.0 extensions added. It checks each player's saber, HSV profile and handedness, and that the delay settles under a second.

To stream TARF recordings from a local server that behaves like TA, use `tarf_live.py` in TournamentAssistant's `TARF` folder:

```sh
python3 TARF/tarf_live.py red.tarf blue.tarf
# ws://localhost:1520/live/u/<player id>, then open ?taLive=<player id>&taSocket=ws://localhost:1520
```
