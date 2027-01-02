# Compositor

Embed `/compositor.html` or `/?compositor=1`. The page is transparent between POV rectangles, including unused grid cells and hidden views. Each POV renders its own scene background. ReplayX accepts embedding from any origin and commands only from its parent window.

A player owns a replay and its game state. A view is a camera looking at that player. Several views can share one player, so the replay loads once and advances once per output frame. The compositor uses one WebGPU device, one canvas, one music player and one cut-sound scheduler. It places the camera textures on the GPU.

## Start from a parent page

```html
<iframe id="replays" src="https://your-viewer.example/?compositor=1"
        allow="autoplay; fullscreen" style="border:0;width:100%;height:100%;background:transparent"></iframe>
<script>
const viewer = document.getElementById('replays');
window.addEventListener('message', event => {
  if (event.source !== viewer.contentWindow || event.data.type !== 'replayx:ready') return;
  viewer.contentWindow.postMessage({
    type: 'replayx:configure', version: 1, requestId: 'match',
    config: {
      compositor: {
        players: [
          {id: 'red', name: 'Red player', source: {kind: 'tarf', path: 'https://your-api.example/red.tarf'}},
          {id: 'blue', name: 'Blue player', source: {kind: 'tarf', path: 'https://your-api.example/blue.tarf'}}
        ],
        views: [
          {id: 'red-pov', player: 'red', rect: [0, 0, 0.49, 1]},
          {id: 'blue-pov', player: 'blue', rect: [0.51, 0, 0.49, 1]}
        ],
        audio: 'red',
        settings: {fpsLimit: 60, pixelRatio: 0.75, mirrorQuality: 'off'},
        transport: {playing: true, time: 0, rate: 1, volume: 0.5, hitsoundVolume: 0.3}
      }
    }
  }, '*');
});
</script>
```

The example filters replies to its own iframe. ReplayX accepts commands (including the ChroViewer packets below) only from the window that embeds it, from any origin. Remote assets still need CORS headers. Audio autoplay may need a click; check `audioBlocked` and the viewer's audio-enable button.

Wait for `replayx:ready`, then send configuration. A `replayx:result` reply confirms acceptance; `state.ready` tells you when loading is done. Invalid settings, rectangles or player references return `ok: false` with an error before the configuration changes.

## Configuration

All fields in `config.compositor` are optional on an update. Omitted fields keep their current values. Shared settings merge by key. In `configure`, a player's `settings` object replaces that player's overrides; use the scoped `settings` command below to patch individual keys.

| Field | Meaning |
| --- | --- |
| `players` | Complete replacement list, at most eight player definitions. Retained IDs keep their source unless supplied again. A changed source reloads that player. Resending an explicit source for a failed player retries it. |
| `views` | Complete replacement list, at most sixteen camera views. Omit initially for one view per player. Use an empty list to render no POVs. |
| `layout` | `auto` (default), `grid`, `row`, `column`, `rows` or `columns`; applies to views without explicit rectangles. |
| `focus` | View ID to fill the canvas, or `null` to restore the layout. |
| `audio` | Player ID owning music and cut sounds. Omit to use the first nonfailed player; with live players, one that is streaming (see live playback below). `null` keeps a synchronized silent clock. |
| `settings` | Shared ReplayX settings. Individual player settings override these. |
| `transport` | Shared playback fields, described below. |
| `showNames` | Whether to show player names; default `true`. Loading/error text remains inside its POV rectangle. |
| `scores` | `{rateHz:10}` by default; `0` disables score events, maximum `60`. |
| `enabled` | `false` skips all POV rendering while keeping ingestion and transport alive. |
| `liveStart` | `{waitForAll, waitSeconds}`. With `waitForAll` (default `false`) a live map's song starts once every live player is ready on that map, waiting at most `waitSeconds` (1–60, default 30). See live playback below. |

A player has `id`, `source`, optional `name`, `avatarUrl`, `color`, `side`, `platformIds`, `offsetSeconds`, `settings` and `scoreBase`. IDs are unique strings up to 128 characters. Avatar/color metadata is accepted for integration; the current labels display names and status. `side` groups teams for automatic layouts (`rows`/`columns` choose the team split; 3v3 defaults to rows). `platformIds` is returned unchanged in score/state packets. A positive offset samples that player's replay **ahead**: `playerTime = compositorTime + offsetSeconds`. Negative player times clamp to zero. If the audio owner has a negative offset, the shared clock advances silently until that song reaches zero; pause, seek and rate still apply during this interval. Hidden players keep their source loaded but do not simulate or draw until visible again.

`scoreBase` (`{songPosition, notesMissed, badCuts, bombHits, wallHits, maxCombo}`, all optional) carries a live stream's counts from before it was joined. The latest base for a song time up to the first drawn frame is added to the counts ReplayX sees; bases sent more than three seconds before a new recording starts are dropped.

Sources use the same format as the single viewer:

```js
{kind: 'tarf', path: 'https://example.com/replay.tarf', map: 'https://example.com/optional-map.zip'}
{kind: 'link', link: 'https://example.com/replay.bsor'}
{kind: 'files', bsor: 'https://example.com/replay.bsor', map: 'https://example.com/map.zip'}
{kind: 'score', scoreId: '35645648'}
{kind: 'preview', source: {hash: '547697D4B7139C67E9823B7AF6C7F9BC8C31B0EC'}, difficulty: 'ExpertPlus', mode: 'Standard'}
{kind: 'taLive', playerId: '76561198373666538'} // optional delay: fixed seconds behind the stream
{kind: 'live', playerId: '76561198373666538'} // BeatLeader live recording protocol
```

For TA, `socket` can override the server base URL. Each live player uses one socket, even with several cameras. Downloads and TARF parsing are shared. Players keep separate replay state, cuts, colors, animated materials and draw buffers. Each player also keeps its own settings: handedness (a left-handed player is mirrored on its own), colors, HitScoreVisualizer profile and saber, including what its recording or stream shares when **Apply player's settings** is on.

A view has `id`, `player`, optional `rect`, `visible`, `renderScale`, `camera`, `waitingText`, `background` and `textColor`. `rect` is `[x,y,width,height]` in **normalized canvas coordinates**, with `(0,0)` at the top left. Values must fit inside `[0,1]`, with positive width/height. Later views draw over earlier views when rectangles overlap. `renderScale` (0.1–2) overrides that player's `pixelRatio` for this perspective. `waitingText` (at most 200 characters), `background` and `textColor` (CSS colours) stand in while the view's player has nothing on screen or has ended.

Cameras are independent of replay ownership:

```js
{mode: 'pov'} // replay POV using the player's camera smoothing/offset settings
{mode: 'raw'} // recorded head pose, including the Noodle player track
{mode: 'free', px: 1, py: 2, pz: -3, ry: -15, rx: 10, fov: 80}
```

Positions use Unity metres. `ry` is yaw, `rx` is pitch, in degrees; positive pitch looks down. Vertical `fov` is 10–150 degrees. The default free camera is `(0,1.7,-2)` with yaw/pitch zero and FOV 80. `fov` also overrides POV/raw FOV for that view. POV camera settings are per player, so two processed POVs of the same player use the same smoothing state. Free and raw cameras do not resimulate the replay.

## Playback and updates

All transport times are **seconds**. Recorded players start together after the initial players are ready or have failed. A player that joins an existing configuration samples the current clock. There is one selected song; players with different songs are still sampled at the common time, so choose an audio owner deliberately.

```js
viewer.contentWindow.postMessage({
  type: 'replayx:transport', version: 1, requestId: 'seek',
  transport: {time: 45, playing: true, rate: 1.25, volume: 0.5, hitsoundVolume: 0.2}
}, '*');
```

`rate` is 0.01–2; volumes are 0–1. Until explicitly set, playback uses the audio owner’s recorded song speed, as the single viewer does: its recorded speed (BeatLeader practice speed, TA/TARF song speed) when nonzero, else its `SS` / `FS` / `SF` modifier's 0.85 / 1.2 / 1.5, else 1. An explicit rate persists across source changes. Pause, seek and speed affect every POV through the shared song clock. Changing the audio owner replaces the song at the same compositor time, accounting for player offsets. The previous voice is stopped before the new one starts. Cut sounds follow only the audio owner. With `audio:null`, both music and cut sounds are muted.

```js
// Change layout/audio without fetching or recreating the replays.
{type: 'replayx:configure', version: 1, config: {compositor: {focus: 'red-pov', audio: 'blue'}}}
// Change one player's settings while retaining its source; players is a complete membership list.
{type: 'replayx:configure', version: 1, config: {compositor: {players: [
  {id: 'red', settings: {colorOverride: true, saberAColor: '#ff0000'}},
  {id: 'blue'}
]}}}
// Restore every view.
{type: 'replayx:configure', version: 1, config: {compositor: {focus: null}}}
// Stop all players, abort their loads, close sockets and release targets/audio.
{type: 'replayx:stop', version: 1}
```

The compositor accepts `ping`, `configure`, `config-url`, `settings`, `transport`, `get-state`, `go-live` and `stop`. Use `compositor.players` to choose sources; the single-view `load`, `source`, `view` and `showcase` fields are rejected.

For live playback the audio owner's recording supplies the map and clock. Without an explicit `audio`, the owner is the first player streaming; it stays the owner while a player on its map streams (or while nobody streams), so a reconnect or an ended stream does not reload the song, and the first streaming player takes over when nobody streams the owner's map. Healthy players on that map share the slowest buffered edge, including offsets. Each TA player measures how far behind its stream it must play ([ta_live.md](ta_live.md)), and the shared clock follows the player that needs the most. Players started together (TA's "wait for all players") start together: when the owner is ready, playback waits up to three seconds for the others already loading its map before it starts. With `liveStart.waitForAll` it waits for every live player instead, including ones whose stream has not started yet, up to `waitSeconds`; a player streaming another map is not waited for. A stream joined partway through its song (a reload) waits at most three seconds. While it waits, `waitingForPlayers` is `true` in the state. A player that is ready later joins at the shared clock. Temporary starvation or a recorded TA pause holds the shared clock, preserving alignment and the single audio voice. Refill resumes it. A stream whose end has arrived no longer holds the clock: it plays to its last frame and reports `ended`. Once every stream on the map has ended, playback runs to the last one's end and stops there. Ordinary drift adjusts playback by at most 5%; it does not repeatedly replace the song. `replayx:go-live` explicitly seeks back to the live delay. A manual transport seek stops automatic following until go-live. A player on another live map waits without drawing until the owner's map matches; it cannot play a second song. A new recording resets that player's live state; the audio owner's new recording loads one new song. Offline players do not prevent active live players from starting.

### Updating one player

Use a scoped settings packet to change one person without rebuilding the player list:

```js
{type: 'replayx:settings', version: 1, requestId: 'red-quality', playerId: 'red',
 settings: {pixelRatio: 0.5, customSaberEnabled: true, customSaberLeft: '/sabers/red.saber', customSaberRight: '/sabers/red.saber'}}
{type: 'replayx:get-state', version: 1, requestId: 'red-settings', playerId: 'red'}
```

These patch existing overrides. Players, sources, camera targets and the song stay in place. A global `settings` packet has no `playerId`; per-player overrides continue to win. To replace or clear all of a player's overrides, use `configure` with the full membership list and `settings: {}` for that player.

Two players using the same file (the same URL, kept file or BeatMods asset) share the download and conversion. Different refs can choose different sabers. Each player's `sabers` state reports `{status, name, author, error, parts}` with each part's `{status, choice, name, author, error}`; a URL that fails to load draws the game's sabers and reports the error, a failed replacement of another kind keeps the old model. A saber shared by the player's recording or stream adds `player: {url, active, error}`; it is drawn only while that player's settings use no custom sabers ([custom_sabers.md](custom_sabers.md#the-players-own-saber)). A successful command reply arrives before asset loading finishes.

## Configuration file

Use `/?config=https%3A%2F%2Fexample.com%2Fmatch.json` or `/compositor.html?config=./match.json`. The root viewer detects a `compositor` configuration and opens the compositor entry point. The file is the same `config` object used in a message, with optional `version:1`; all source URLs resolve relative to the final configuration-file URL after redirects. A file that fails to load or validate shows its error on the page and sends `replayx:error` `{error}` to the parent after `replayx:ready`; the page still accepts commands.

See [recorded example](../web/examples/compositor-recorded.json), [TA live example](../web/examples/compositor-live.json) and [parent example](../web/examples/compositor.html). The recorded example uses the genuine captured fixture served by `tools/serve.py`. Supply production TARF URLs to use it elsewhere.

```js
{type: 'replayx:config-url', version: 1, requestId: 'match-file', url: './matches/final.json'}
```

## Events and diagnostics

`replayx:state` sends `{version:1,state}` at most four times per second. `replayx:get-state` returns an immediate result with `state` and the effective global settings. `state` contains:

- `compositor:true`, `ready`, `audioReady`, `playing`, `time`, `duration`, `rate`, `audio`, `muted`, `audioBlocked`, `buffering`, `waitingForPlayers`, `mapHash`, `map`, `beat`. `map` contains `{title,subtitle,author,mapper}`; `beat` uses the selected player’s actual beat-time conversion.
- `players`: `{id,playerId,platformIds,status,error,time,duration,mapHash,environment,score,sabers}`. Failed players remain in the list. Status is `loading`, live connection status, `ready`, `playing`, `ended` (played to its last frame) or `error`.
- `views`: visible `{id,player,rect}` definitions.
- `diagnostics`: device/audio/target counts, prepared/rendered frame counters and JS/GPU asset-cache hits/misses.

`replayx:scores` sends `{version:1,players:[{id,playerId,platformIds,score,time}]}` at `scores.rateHz`. Scores are sampled from the last rendered replay frame, so the numbers follow the visible pose. A hidden or not-yet-drawn player has `score:null`. Fields are `score`, `maxScore` (both with modifiers applied), `multiplier`, `multiplierProgress`, `combo`, `maxCombo`, `mistakes`, `accuracy`, `energy`, `fullComboAccuracy`, and TournamentAssistant's counters `notesMissed`, `badCuts`, `bombHits`, `wallHits`, `goodCuts` and `songPosition`; accuracies/energy are 0–1. This is replay-derived scoring, not a separate authoritative tournament score feed.

## ChroViewer packets

The compositor entry point also emits `beatkhana:replay-compositor-ready` and `beatkhana:multiview-ready`, version 1. It accepts:

```js
{type: 'beatkhana:replay-compositor-config', version: 1,
 players: [{id: 'red', tarfPath: 'https://example.com/red.tarf', side: 0, name: 'Red', offsetSeconds: 0}],
 layout: 'auto', focus: null, audio: 'red', volume: 0.5, hitsoundVolume: 0.2, showNames: true}
{type: 'beatkhana:replay-compositor-transport', version: 1, playing: true, time: 20, rate: 1}
{type: 'beatkhana:multiview-config', version: 1,
 players: [{id: 'red', playerId: '76561198373666538', platformIds: [],
 x: 0, y: 0, width: 0.49, height: 1, visible: true, lights: 'full', settings: {}}],
 scores: {rateHz: 10}}
```

The old `multiview` spelling remains a wire-compatibility alias for live TA feeds; the product/API term is compositor. ReplayX emits corresponding compositor/multiview state and multiview score events. Legacy settings with existing ReplayX names are applied. ChroViewer-only controls have no automatic equivalent; use the complete ReplayX settings names returned by `replayx:ready`. This adapter does not migrate any BeatKhana code.

## Rendering costs and native reuse

Each visible player needs game and lighting state; each camera needs a scene render and output texture. Geometry, object/environment textures and compatible environment pipelines are shared on the device. Downloads and TARF parsing use a bounded page cache. Output textures and scene attachments are reused. Hidden players skip simulation and rendering. The lowest nonzero `fpsLimit` among visible players sets the shared frame rate.

Default compositor quality disables MSAA, reflections and screen displacement, reduces debris and uses shorter trails. Resolution scale is 0.85 for one/two views, 0.75 for three/four and 0.65 for five or more. Explicit global/player/view settings override these defaults. All ReplayX settings keys can be supplied; browser UI preferences are not additional scene effects, and settings that inherently require a reload retain that requirement. HUD and hit-score rendering default to off for overlays; enable `showHud` / `hitScores` explicitly. Map settings, recorded colors and recorded/local HSV configurations apply per player. Existing Vivify conversion is reused; video updates run on the compositor scheduler and their audio remains muted. Cinema and separately installed extension modules are not bootstrapped by this shell.

`bsr_engine::compositor::Compositor` is platform-independent: a native host can render player cameras into retained targets, place them and draw the final pass into its own surface. `bsr_player::Player::new_with_samples` accepts a clone of the shared `Gpu`; `prepare` runs once before several renders. The native frontend has no compositor controls yet. Audio and input remain the native host's responsibility.

See [browser_testing.md](browser_testing.md) for replay, live-stream and compositor tests, including transparency, camera sharing, transport and eight players.

Sabers, notes and walls can be selected globally or per player with the switches `customSaberEnabled`, `customNoteEnabled` and `customWallEnabled` and the part refs `customSaberLeft` / `customSaberRight`, `customTrailLeft` / `customTrailRight`, `customNote`, `customBomb`, `customDebris` and `customWall`. Players using the same file share its download and converted bundle. Their immutable mesh buffers are shared; poses and mutable effects remain separate. Map-defined Vivify models and trails take priority. See [custom_sabers.md](custom_sabers.md).