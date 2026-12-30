# Query parameters

Use query parameters to open a replay or map. For a full broadcast setup, use [messages or a JSON configuration](postmessage_protocol.md). URL-encode paths containing spaces, `&` or `?`.

Examples below are relative to the viewer root. `/fixtures/ta-captured.tarf` is a real captured recording served by the development server, not a production URL.

## Sources

| Parameter | Description | Example |
| --- | --- | --- |
| `compositor` | `1` opens the compositor shell with a transparent background; configure players/views by messages or configuration file. | `?compositor=1` |
| `multiview` | `1` is the legacy alias for `compositor=1`. New integrations should use compositor. | `?multiview=1` |
| `config` | JSON configuration URL/path. Replaces initial source selection from other parameters; relative references inside it use the file's URL. | `?config=/examples/tarf.json` |
| `bkmc` | [Moment compilation](bkmc.md) URL/path: its clips one after another. `clip` picks the first clip, `loop=false` stops after the last. `link` also accepts URLs ending in `.bkmc`. | `?bkmc=/moments/match-12.bkmc&clip=2` |
| `clip` | First clip of a `bkmc` compilation, from 0. | `?bkmc=/moments/match-12.bkmc&clip=2` |
| `acFile` | [Anticheat file](anticheat.md) URL/path (`.bkacr`, `.bkaccmp` or `.bkacf`), opened in the Inspect tool. `link` also accepts URLs ending in these. | `?acFile=/reports/play.bkacr` |
| `acMark` | With `acFile`: the song second to open at, in the finding it belongs to. | `?acFile=/reports/play.bkacr&acMark=61.25` |
| `tarfPath` | TARF replay URL/path. Uses its embedded map or downloads the map by hash. Optional `map` supplies a ZIP override. | `?tarfPath=/fixtures/ta-captured.tarf` |
| `tarfpath` | Lowercase alias of `tarfPath`. | `?tarfpath=/recordings/play.tarf` |
| `taLive` | Watch a TournamentAssistant player. | `?taLive=76561198000000000` |
| `taSocket` | TA server base; appends `/live/u/<player ID>`. Defaults to `wss://server.tournamentassistant.net:8676`. | `?taLive=76561198000000000&taSocket=ws%3A%2F%2Flocalhost%3A8676` |
| `liveSource` | `ta` selects TournamentAssistant; `cocu` selects the compatible CompCube server. Use with `playerId` or `live`. | `?liveSource=ta&playerId=76561198000000000` |
| `livesource` | Alias of `liveSource`. | `?livesource=ta&playerid=76561198000000000` |
| `playerId` | TA/CompCube player ID with `liveSource`. Distinct from BeatLeader's `playerID`. | `?liveSource=ta&playerId=76561198000000000` |
| `playerid` | Alias of `playerId`. | `?liveSource=ta&playerid=76561198000000000` |
| `live` | BeatLeader live channel. With `liveSource=ta` or `cocu`, selects that service instead. | `?live=76561198000000000` |
| `scoreId` | BeatLeader score ID. Beside `id`/`hash`, opens that score inside the map viewer. | `?scoreId=35645648` |
| `scoreIdBL` | Alias of `scoreId`, for ChroViewer BeatLeader links. | `?scoreIdBL=35645648` |
| `link` | BSOR replay URL; URLs ending in `.tarf` use the TARF reader. Downloads the map by hash. | `?link=https%3A%2F%2Fexample.com%2Fplay.bsor` |
| `replayUrl` | Alias of `link` for BSOR/TARF URLs. ScoreSaber `.dat` is not supported. | `?replayUrl=https%3A%2F%2Fexample.com%2Fplay.tarf` |
| `map` | ZIP URL beside `bsor` or `tarfPath`. Alone: map preview from a SHA-1 hash, BeatSaver code or ZIP URL. | `?map=547697D4B7139C67E9823B7AF6C7F9BC8C31B0EC` |
| `bsor` | Replay URL with an explicit `map` ZIP. | `?map=/maps/song.zip&bsor=/recordings/play.bsor` |
| `id` | BeatSaver code for a map preview. With `playerID`, finds that player's BeatLeader score. | `?id=3f2a1` |
| `hash` | Map hash for a preview, or with `playerID` a player's score. | `?hash=547697D4B7139C67E9823B7AF6C7F9BC8C31B0EC` |
| `mapLink` | Map ZIP URL for a preview. | `?mapLink=https%3A%2F%2Fexample.com%2Fmap.zip` |
| `difficulty` | Map difficulty: Easy, Normal, Hard, Expert or ExpertPlus. Case/Expert+ aliases are accepted. If unavailable, previews fall back to the hardest Standard difficulty, then the first characteristic. | `?id=3f2a1&difficulty=ExpertPlus` |
| `mode` | Map characteristic, such as Standard, OneSaber or Lawless. | `?id=3f2a1&mode=Standard` |
| `characteristic` | Alias of `mode`. | `?map=3f2a1&characteristic=Standard` |
| `playerID` | BeatLeader player score lookup with `id` or `hash`. Defaults to Standard ExpertPlus. | `?id=3f2a1&playerID=76561198000000000` |
| `context` | BeatLeader score context for a `playerID` lookup; default `general`. | `?id=3f2a1&playerID=76561198000000000&context=general` |
| `playlist` | BeatLeader playlist numeric ID or GUID. Can also accompany a score/link. | `?playlist=96124` |

With any of these sources, `config` or the compositor in the URL, the page never shows its start page: only the loading text until the source plays. Player IDs in examples do not identify an active stream. When several sources are supplied, a configuration file wins. Otherwise precedence is a compilation, an anticheat file, TARF, TA/CompCube, BeatLeader live, score, replay link, map+BSOR, player score lookup, preview, then playlist. A playlist may accompany a selected score or link.

## Playback and appearance

| Parameter | Description | Example |
| --- | --- | --- |
| `time` | Initial song position **in milliseconds**. | `?tarfPath=/fixtures/ta-captured.tarf&time=10000` |
| `speed` | Initial playback speed as a percentage, 0–200. Without it, uses the recording's speed/modifiers. | `?scoreId=35645648&speed=150` |
| `autoplay` | In an iframe, `true`/`false` overrides autoplay unless configuration explicitly sets it. Browser audio permission still applies. | `?id=3f2a1&autoplay=true` |
| `loop` | In an iframe, `true`/`false` overrides replay looping unless configuration explicitly sets it. | `?id=3f2a1&loop=true` |
| `random` | `1`/`0` turns the random replay after a replay's end on or off. Without it there is none inside a frame or for `tarfPath`, TA live, `bkmc`, `config` and compositor links. | `?scoreId=35645648&random=0` |
| `stream` | `1`: unattended browser source; autoplay/loop defaults, hidden controls/cursor, no automatic side views. | `?id=3f2a1&stream=1` |
| `hideUI` | `1` or `true` hides page controls independently of autoplay/loop. | `?tarfPath=/fixtures/ta-captured.tarf&hideUI=true` |
| `hud` | `0` hides the game HUD; `1` shows it. | `?scoreId=35645648&hud=0` |
| `disableGameUI` | Truthy value hides the game HUD; ChroViewer compatibility spelling. | `?scoreId=35645648&disableGameUI=true` |
| `hide` | Comma-separated `notes,bombs,chains,arcs,walls,decor,sabers,headset`; `all` hides every kind. `walls` are gameplay walls; `decor` includes fake/uninteractable/off-grid walls. Unknown names are ignored. | `?scoreId=35645648&hide=walls,headset` |
| `zen` | Truthy value selects a Zen map preview: no notes, bombs, arcs or chains; wall mode below. | `?id=3f2a1&zen=1&zenWalls=nonInteractable` |
| `zenWalls` | `none`, `decor`, `all` or `nonInteractable`. Strict `nonInteractable` keeps only fake/permanently uninteractable walls. `decor` also keeps off-grid walls. | `?id=3f2a1&zen=1&zenWalls=nonInteractable` |
| `lightshow` | `full-lightshow`: hide gameplay visuals, HUD and hit sounds while keeping strictly non-interactable walls. Works with a replay too. | `?scoreId=35645648&lightshow=full-lightshow` |
| `lights` | `full`: mapped lights; `static`: the game's default/static lightshow; `none`: mapped lights off; `full-lightshow`: mapped lights plus lightshow-only visibility. | `?id=3f2a1&lights=static` |
| `fpsLimit` | Render cap 0–240; 0 follows the display. Audio retains its own clock. | `?id=3f2a1&fpsLimit=30` |
| `maxFps` | Alias of `fpsLimit`. | `?id=3f2a1&maxFps=30` |
| `pixelRatio` | Resolution scale, 0.1–4, multiplied by device pixel ratio. | `?id=3f2a1&pixelRatio=0.5` |
| `renderScale` | Alias of `pixelRatio`. | `?id=3f2a1&renderScale=0.5` |
| `env` | Environment pack alone, or an override beside a replay/preview. Configuration's explicit `environment` setting wins. | `?env=thefirst` |
| `forceFpv` | Any nonempty value starts in first person. | `?scoreId=35645648&forceFpv=1` |
| `rawHead` | `1`: use the recorded head pose without camera offsets/smoothing. | `?scoreId=35645648&rawHead=1` |
| `cpx` | Free-camera X position in metres. Any camera component selects the supplied free pose; missing components become zero. | `?id=3f2a1&cpx=0&cpy=1.75&cpz=2` |
| `cpy` | Free-camera Y position in metres. | `?id=3f2a1&cpy=1.75&cpz=2` |
| `cpz` | Free-camera Z position in viewer/Three.js space, in metres. | `?id=3f2a1&cpz=2&cpy=1.75` |
| `crx` | Free-camera pitch in radians. | `?id=3f2a1&cpy=1.75&cpz=2&crx=0.1` |
| `cry` | Free-camera yaw in radians. | `?id=3f2a1&cpy=1.75&cpz=2&cry=0.2` |
| `cfov` | Free-camera vertical field of view in degrees, 10–150. Without it, the viewer's own setting (80 by default). | `?id=3f2a1&cpy=1.75&cpz=2&cfov=60` |
| `jd` | First replay's jump distance, 5–50 metres. | `?scoreId=35645648&jd=18` |
| `hsvConfig` | Shared BeatLeader HitScoreVisualizer config ID. | `?scoreId=35645648&hsvConfig=12` |
| `reesaber` | ReeSabers preset IDs, optionally `.fileId`, comma-separated. | `?scoreId=35645648&reesaber=12.34` |
| `reesetup` | ReeSabers source `player`, `mine`, `none`, or an encoded existing setup. Prefer settings/configuration for large setups. | `?scoreId=35645648&reesetup=none` |

For `zen`, `stream` and `disableGameUI`, truthy means `1`, `true`, `yes` or `on`, ignoring case. Prefer `1`/`0` in links. Source and setting aliases use their documented spelling; arbitrary case conversion is not applied globally.

## Overlay and development switches

These are also recognized by the page. Most integrations only need `config` or browser messages.

| Parameter | Description | Example |
| --- | --- | --- |
| `overlay` | `1` enables the existing BeatLeader clipping/mini-player overlay in an iframe. | `?overlay=1` |
| `overlayMode` | Start the overlay `expanded` or `collapsed`. | `?overlay=1&overlayMode=expanded` |
| `overlayHost` | Legacy value retained in overlay reload URLs; no longer used to restrict senders. | `?overlay=1&overlayHost=https%3A%2F%2Fexample.com` |
| `whole` | `1` downloads replay/audio before playback rather than progressively. | `?scoreId=35645648&whole=1` |
| `mirror` | `0` skips BeatLeader's map-folder mirror and uses ZIP downloads. Does not mirror the camera or handedness. | `?scoreId=35645648&mirror=0` |
| `swap` | `0` disables keeping/staging a map across replay switches. | `?scoreId=35645648&swap=0` |
| `watch` | `poll` uses polling for local-folder hot reload. | `?watch=poll` |
| `vivify` | `0` skips Vivify conversion/content. | `?id=3f2a1&vivify=0` |
| `wasm` | Override the initial main wasm module URL. | `?wasm=/pkg/bsr_web_bg.wasm` |
| `gameSettings` | `1` uses the game-capture comparison settings layer. | `?scoreId=35645648&gameSettings=1` |
| `t` | Held frame time **in seconds**, with game-comparison settings and no audio playback. | `?scoreId=35645648&t=30` |
| `bench` | Frame-cost sweep FPS; advances by 1/FPS each frame instead of the audio clock. | `?scoreId=35645648&bench=60` |
| `benchEnd` | End of a benchmark sweep, in song seconds. | `?scoreId=35645648&bench=60&benchEnd=30` |
| `diag` | Any nonempty value shows diagnostics. | `?scoreId=35645648&diag=1` |
| `gpuLimits` | `default` requests WebGPU default limits for testing. | `?scoreId=35645648&gpuLimits=default` |
| `bundles` | `0` disables GPU render bundles; `1` enables them. | `?scoreId=35645648&bundles=0` |
| `setupSlice` | Main-thread setup slice target in milliseconds; default 10. | `?scoreId=35645648&setupSlice=5` |
| `liveSocket` | BeatLeader development socket override, accepted only for localhost/loopback socket hosts. | `?live=test&liveSocket=ws%3A%2F%2Flocalhost%3A8676` |
| `as` | Test-user identifier, only with an accepted local BeatLeader `liveSocket`. | `?live=test&liveSocket=ws%3A%2F%2Flocalhost%3A8676&as=test` |
| `cinemaVideo` | Override Cinema with a test video URL. | `?id=3f2a1&cinemaVideo=https%3A%2F%2Fexample.com%2Fvideo.mp4` |
| `cinemaYt` | Replace a map's existing Cinema YouTube ID. | `?id=3f2a1&cinemaYt=dQw4w9WgXcQ` |
| `cinemaProxy` | Cinema YouTube proxy URL prefix. | `?id=3f2a1&cinemaProxy=https%3A%2F%2Fexample.com%2Fvideo%3Fid%3D` |

Diagnostic and benchmark options are read at page startup. Send settings, map pools and compositor layouts through messages or a configuration file rather than putting JSON in the URL.