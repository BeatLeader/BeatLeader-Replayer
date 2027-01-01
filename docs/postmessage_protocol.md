# Browser control

Use the [compositor](compositor.md) when you need several replays or several cameras on one replay. Open `/compositor.html` or `/?compositor=1`. Space outside the POV rectangles is transparent.

ReplayX can be embedded on any site. A framed viewer accepts commands from its parent window, whatever its origin. Messages from other windows (siblings, openers) are ignored, so a top-level viewer accepts only what its own page posts to itself. Send JavaScript objects, not JSON strings. Files fetched from another host still need CORS headers.

In a frame on another site the browser gives the viewer partitioned storage: the visitor's own ReplayX preferences and kept custom models stay with replayer.beatleader.com, and anything changed inside the frame is kept for that embedding site only. Give the iframe `allow="autoplay; fullscreen"` for sound without a click and the fullscreen button.

A framed viewer leaves the choice of what plays to its parent: it shows no start page while it waits for a source (if no command arrives within three seconds it shows the start page after all), never once the parent has sent a command (a `replayx:ping` counts), and never after `replayx:stop` or `source: null`. It also starts no random replay when a replay ends, unless the iframe URL has `random=1`.

Wait for `replayx:ready`, then send:

```js
viewer.contentWindow.postMessage({
  type: 'replayx:configure',
  version: 1,
  requestId: 'player-one',
  config: {
    source: {kind: 'tarf', path: 'https://example.com/replay.tarf'},
    settings: {fpsLimit: 60, pixelRatio: 0.75, mirrorQuality: 'off'},
    view: {hideUI: true, camera: {mode: 'pov'}},
    transport: {playing: true, time: 10, volume: 0.5}
  }
}, '*');
```

Include `version: 1` in every command. An optional `requestId` ties the reply to your request. Commands run in order, and replies go to the parent.

## Commands

| Type | Payload | What it does |
| --- | --- | --- |
| `replayx:ping` | None | Sends `replayx:ready` again and acknowledges the ping. |
| `replayx:configure` | `config` | Applies the configuration described below. |
| `replayx:config-url` | `url` | Fetches and applies a JSON configuration. |
| `replayx:load` | `source` | Changes the source. `null` unloads it. |
| `replayx:settings` | `settings` | Changes page settings without saving them to user preferences. |
| `replayx:transport` | `transport` | Plays, pauses, seeks, changes speed or adjusts volume. |
| `replayx:get-state` | None | Returns state and all effective `settings`. |
| `replayx:go-live` | None | Returns an active live viewer to its buffered live edge. |
| `replayx:stop` | None | Stops the socket/showcase, unloads the replay and hides its canvas. Page settings remain. |
| `replayx:clip` | `index`, optional `time` | Jumps to a clip of the playing compilation, `time` seconds into it. |
| `replayx:inspect` | Optional `open` | Opens the [Inspect tool](anticheat.md#the-inspect-tool) on the loaded replay; `open: false` closes it. |

A successful acknowledgement looks like this:

```js
{
  type: 'replayx:result', version: 1,
  requestId: 'player-one', command: 'configure', ok: true,
  state: {/* current playback state */}
}
```

`ok: true` means the request was accepted. Loading continues in the background; wait for `ready` in the state events before treating a replay as loaded. Invalid requests return `ok: false` with an `error`. Loading failures appear in later state events. Unknown message types are ignored.

## Updating settings

Send `replayx:settings` for changes made in an overlay editor. This keeps the iframe, replay, clock and compositor in place. Do not change the iframe URL or resend a source just to change graphics or colors.

```js
{type: 'replayx:settings', version: 1, requestId: 'quality',
 settings: {fpsLimit: 45, pixelRatio: 0.6}}
// Compositor only: patch one player's overrides and keep the other players untouched.
{type: 'replayx:settings', version: 1, requestId: 'red-sabers', playerId: 'red',
 settings: {customSaberEnabled: true, customSaberLeft: 'https://assets.example.com/red.saber', customSaberRight: 'https://assets.example.com/red.saber'}}
{type: 'replayx:get-state', version: 1, requestId: 'red-settings', playerId: 'red'}
```

`playerId` here is the compositor player's `id`, not a Steam ID. Without it, settings apply globally. Unknown IDs and player-scoped requests to the single viewer return an error. Scoped settings merge by key; scoped `get-state` returns that player's effective settings and echoes `playerId`.

Most settings apply immediately. Changing environment or saber assets loads those assets in the background. `downloadFilesFirst` affects later source loads; `firefoxCanvas` is a startup option and still needs a reload. Setting a global value does not remove a player's explicit override.

## Configuration

A JSON file contains the same object as `config` in a message. Load one with `?config=/broadcast.json`. It takes the place of the URL's initial source and supplies settings before GPU creation. File references resolve against the final configuration URL after redirects; message references resolve against the viewer page.

A single-view configuration has `version`, `source`, `settings`, `view`, `transport` and `showcase`. The compositor uses `compositor` instead of `source`, `view` and `showcase`. A configuration object defaults to version 1. Omitted fields keep their values. Settings merge by key, but an array or nested object replaces the whole value for that key. To unload, send `source: null`; to stop map-pool advancement, send `showcase: null`. A new source starts at zero unless the same command supplies `transport.time`.

Configuration settings take priority over saved preferences, map settings and URL settings. They last for the current page and are not saved to the user's preferences. `replayx:ready.settings` lists the accepted keys and defaults; [site/src/app/settings/settings.ts](../site/src/app/settings/settings.ts) defines them. Use booleans for switches and finite numbers for numeric settings. String-backed sliders and selects also accept numbers. Unknown keys are rejected. Disabled upstream features, such as heart-rate display, remain unavailable.

Useful graphics settings include `fpsLimit` (0 follows the display, otherwise up to 240), `pixelRatio` (resolution scale), `antiAliasing`, `mirrorQuality`, `mainEffect`, `smokeGraphics`, `screenDisplacementEffects`, `maxShockwaveParticles`, `gameTrailLength` and the orthographic view settings. `environment` accepts `map`, `player` (the environment the replay recorded, else the map's), `classic`, an environment pack ID or a scene name. `hidePlatform` hides the player's platform in every environment. Color overrides use `colorOverride` and the existing color settings. Set `applyPlayerSettings: false` when viewer colors must also override BeatLeader profile colors. `firefoxCanvas` needs a page reload, so set it in the initial configuration file. Loading options such as `downloadFilesFirst` apply to subsequent loads.

`lightshowMode: 'full-lightshow'` hides notes, bombs, arcs, chains, sabers, headset, score HUD and hit sounds while keeping fake or permanently non-interactable walls. Potentially interactable off-grid walls are hidden too. It leaves the underlying replay clock and scoring running. Set `lightshowMode: 'full'` to restore gameplay. `environmentEffects` controls lighting separately: `all`, `strobeFilter`, `none` (the game's default/static lightshow) or `off` (no mapped lighting events).

### Sources

```js
{kind: 'tarf', path: '/recordings/play.tarf', map: '/maps/override.zip'} // map is optional
{kind: 'taLive', playerId: '76561198000000000', delay: 1.5} // socket base is optional
{kind: 'live', playerId: '76561198000000000'}              // BeatLeader
{kind: 'score', scoreId: '35645648'}
{kind: 'link', link: 'https://example.com/play.bsor'}
{kind: 'files', map: '/maps/song.zip', bsor: '/recordings/play.bsor'}
{kind: 'preview', source: {hash: '547697D4B7139C67E9823B7AF6C7F9BC8C31B0EC'},
 difficulty: 'ExpertPlus', mode: 'Standard'}
{kind: 'playlist', playlist: '96124'}
{kind: 'compilation', path: '/moments/match-12.bkmc', clip: 0, loop: true} // clip and loop are optional
{kind: 'anticheat', path: '/reports/play.bkacr', mark: 61.25}             // mark is optional
```

A preview source contains exactly one of `hash`, `key` (BeatSaver code), `zip` or `leaderboard` (BeatLeader leaderboard ID). Difficulty and characteristic are optional. `replay: 'beatleader'` plays the best BeatLeader score of that map and difficulty whose replay file exists (of the top five) instead of the auto-cut preview, from `transport.time`; without one, the preview plays. `taLive.socket` is a `ws:` or `wss:` server base; the viewer appends `/live/u/<player ID>`. Its `delay` is 0.1–30 song seconds, default 1.5. Example player IDs do not imply that a player is currently streaming. See [TARF](tarf.md) and [TA live](ta_live.md) for format support.

### Compilations

A `compilation` source plays a [moment compilation](bkmc.md) (`.bkmc`): its clips one after another, each from its `start` to its `end` with its own player settings. `clip` is the first clip (default 0); with `loop: false` playback pauses after the last clip, otherwise it starts over (the default). The whole file and every clip's recording are read before the first clip plays; a broken clip fails the whole compilation.

While one plays:

* `replayx:clip` is sent as each clip begins: `index`, `count` and `clip`, the clip's manifest fields other than its recording and settings (`id`, `kind`, `label`, `time`, `start`, `end`, `player`, `map` and any fields of the writer's own).
* `state.compilation` is `{index, count, id, kind, time, duration, progress, loop, ended, clip}`: `time` is seconds into the clip, `duration` its length, `progress` 0–1. The top-level `time` and `duration` are still the song's.
* `replayx:compilation-end` (`count`) is sent when the last clip has played with `loop: false`.
* `transport.time` seeks in song seconds within the current clip; past its end the next clip starts. Send `replayx:clip` to change clips.

`ready.features` contains `compilation` when the viewer can play them, and `playerEnvironment` when `environment` accepts `player`.

### Anticheat files

An `anticheat` source opens an [anticheat file](anticheat.md) (`.bkacr`, `.bkaccmp` or `.bkacf`) in the Inspect tool. `mark` is the song second to open at. `state.inspection` is null while the tool is closed and no such file is open, otherwise `{open, kind, recording, checked, counts}`: `kind` is `report`, `comparison`, `cut` or null for an ordinary replay, `recording` the index of the playing recording, and `counts` the cuts per flag (`outside`, `direction`, `slow`, `saber`, `unmatched`) once `checked` is true. `ready.features` contains `anticheat` when the viewer can open them.

### View and transport

```js
view: {
  hideUI: true,          // page controls; the game HUD has its own setting
  zen: true,            // previews only: remove gameplay objects before creating the level
  camera: {mode: 'free', px: 0, py: 1.75, pz: 2, rx: 0, ry: 0}
}
transport: {playing: true, time: 12.5, rate: 1, volume: 0.5, hitsoundVolume: 0.2}
```

Camera modes are `free`, `pov` and `raw`. Free-camera positions are metres in the existing viewer/Three.js coordinate space; `rx` and `ry` are radians. Camera settings such as FOV (`fov` in first person, `freeCameraFov` for the free camera) and smoothing remain ordinary settings. `zenWalls` selects `none`, `decor`, `all` or `nonInteractable`; `decor` also includes walls outside the four lanes, while `nonInteractable` does not.

All transport times are song seconds. `time` is a one-time seek, not an external clock that must be resent each frame. `rate` is 0.01–2; volumes are 0–1. `volume` is master volume and `hitsoundVolume` is the hit-sound mix, multiplied by the master. An explicit `playing: false` holds startup as well as running playback. Seeking a live replay leaves live following until `go-live`. A click on the viewer can resume playback. Browser audio permission may still require that click; `state.audioBlocked` reports a suspended AudioContext.

### Map pools and lightshows

Use `showcase` instead of `source` to advance through maps:

```js
showcase: {
  mode: 'lightshow', // or 'preview' for the normal auto-cut map preview
  loop: true,
  maps: [
    {source: {key: '3f2a1'}, difficulty: 'ExpertPlus', mode: 'Standard', start: 10, duration: 20},
    {source: {hash: '547697D4B7139C67E9823B7AF6C7F9BC8C31B0EC'}, start: 5, duration: 15, replay: 'beatleader'}
  ]
}
```

An entry's `replay` works as on a preview source; lightshows ignore it.

`start` and `duration` are seconds. Without a duration, the map plays to its end. `loop` defaults to true. Only the active map and its audio load; there is one audio track. Lightshow mode uses a Zen preview and defaults to `zenWalls: 'nonInteractable'`, unless a wall mode was already supplied. A failed map remains in the error state until another command; it is not silently skipped. This is a sequential preview, with no crossfade or preload of the next map.

Working development examples are [tarf.json](../web/examples/tarf.json) and [map-pool.json](../web/examples/map-pool.json). The TARF example uses a captured replay served by `tools/serve.py` at `/fixtures/ta-captured.tarf`.

## Events and state

All replies/events include `version: 1`.

* `replayx:ready`: emitted after browser-control startup, and on ping. Includes `commands`, the settings defaults in `settings` and the optional protocol additions in `features` (the single viewer's `compilation` and `anticheat`, the compositor's `scoreBase`, `viewLabels` and `liveStart`, and both viewers' `playerEnvironment` and `sealedSabers`, for `sealed:` links in the custom saber settings). It means the control API is ready, not that a replay is loaded.
* `replayx:state`: emitted every 250 ms to the parent. Fields are `status` (`idle`, `loading`, `ready` or `error`, or a live waiting state), `source`, `ready`, `playing`, `time`, `duration`, `rate`, `audioBlocked`, `error`, `live`, `showcase`, `preview`, `compilation` and `inspection`. `live` is null or `{playerId, status}`. `showcase` is null or `{index, count, mode}`; indexes start at zero, and `time`/`duration` are the current map's. `preview` is null or `{replay, replayAvailable}` for a preview source; `replayAvailable` is null while the replay is looked up. `compilation` is null or the [playing clip](#compilations), `inspection` null or what the [Inspect tool](#anticheat-files) shows.
* `replayx:showcase-map`: emitted when a map is selected, before its download finishes. Includes `index`, `count` and `map`. An entry with `replay` sends it again with `replayAvailable` once the lookup answers.
* `replayx:clip` and `replayx:compilation-end`: see [compilations](#compilations).
* `replayx:error`: an initial configuration-file failure, with `error`.
* `replayx:result`: the command acknowledgement described above. `get-state` also includes effective `settings`.

Wait for ready before sending commands. If the iframe loaded before your listener was attached, send a ping until it replies. State events omit the full settings object; use `get-state` to read it.

## Existing overlay messages

The BeatLeader website's overlay API is available with `?overlay=1` in an iframe. Its envelope is `{protocol: 'bsr-overlay', version: 1, type, ...}`. It accepts only BeatLeader origins (and localhost); other sites use the `replayx:*` messages above.

Host commands are `ping`, `open`, `collapse`, `expand`, `close` and `host`. `open` accepts `scoreId`, `link`, `playlist`, `live`, or `preview: {id | hash, difficulty?, mode?}`, plus optional `time` **in milliseconds** and `mode: 'expanded' | 'collapsed'`. Entering/leaving BeatLeader live mode can reload the page. `host.capabilities: ['glass']` enables the shared backdrop effect. Replies are `ready`, `layout`, `score`, `navigate`, `closeRequest` and `closed`. Layout regions contain CSS-pixel `{id, x, y, w, h, r}` boxes, viewport dimensions and optional glass data. The messages' full fields are typed in [site/src/islands/chrome/overlay/protocol.ts](../site/src/islands/chrome/overlay/protocol.ts).

The compositor accepts the ChroViewer compositor and multiview packets listed in [compositor.md](compositor.md#chroviewer-packets). Use `replayx:*` for new integrations. Anticheat files open in the single viewer, not in the compositor.

For custom sabers, notes and walls, use the switches `customSaberEnabled`, `customNoteEnabled` and `customWallEnabled` with the part refs `customSaberLeft` / `customSaberRight`, `customTrailLeft` / `customTrailRight`, `customNote`, `customBomb`, `customDebris` and `customWall` (a kept file's MD5, `beatmods:<id>` or a URL). The state's `sabers`, `notes` and `walls` report each part. [Custom models](custom_sabers.md) covers the keys, storage, conversion and map-assignment priority.