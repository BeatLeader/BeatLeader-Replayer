# TournamentAssistant live replays

Open a TA player with either URL form:

```text
/?taLive=76561198000000000
/?liveSource=ta&playerId=76561198000000000
```

The second form is compatible with ChroViewer. `liveSource=cocu` selects CompCube's compatible server. `taSocket` can supply another server base, for example `ws://localhost:8676`. The viewer appends `/live/u/<encoded player ID>` to that base. A player must actually be streaming; these sample IDs do not identify an active stream. BeatLeader's existing `?live=<player ID>` is unchanged.

The socket receives binary protobuf `ReplayStreamPacket` messages from `protocols/replay_stream.proto`. It sends no login or subscription envelope. Start packets choose the map hash, difficulty, characteristic, player settings and saber colors. Chunks append poses, cuts and height events through the Rust player's existing live inputs. Duplicate nonzero cursor sequences are ignored. A repeated start for the same stream keeps the received cursor; a new stream resets playback. The client reconnects with jittered backoff and accepts the server's replayed history.

Playback buffers 1.5 song seconds before starting, holds at the received edge, and follows it until the viewer seeks. A `Go live` command returns to that delay. Pause packets hold the transport at their song time. End packets finalize the replay and its clear/fail/quit state. Browser audio permission can still require a click; accepting a message cannot grant Web Audio permission.

The adapter does not apply every TA extension or authoritative score/combo/energy event. BeatLeader streams use their own socket protocol. Separate iframe viewers have independent clocks.

`tools/fixtures/ta-live-start.bin` is a captured production start packet. It covers TA's `PC` platform label, which must be translated to a canonical BSOR platform name before decoding the info section. Use `tools/ta-live-check.mjs` with a streaming player to check current server playback.
