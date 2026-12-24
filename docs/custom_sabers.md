# Custom models: sabers, notes and walls

Each kind has its own upload under **Settings**:

- **Sabers → Custom model → Upload saber**: a SaberFactory `.saber`, a CustomModels `.whacker` or a legacy Quest `.qsaber`.
- **Notes → Custom model → Upload note**: a CustomModels `.cyoob` or a legacy Quest `.qbloq`.
- **Walls → Upload wall**: a CustomModels `.box` or a legacy Quest `.qwall`.

The objects switch when the converted model is ready. Each kind's enable switch returns to its saved selection or the defaults. The original file stays in this browser across replay changes and reloads and is converted again on each load, so converter updates apply to it. If storage is unavailable, it works until the page closes.

Conversion runs locally in a worker; the file is never sent anywhere. The replay and audio keep running while a replacement loads. If it fails, the previous selection stays visible and the UI shows the error. Files are limited to 64 MiB. A bundle, or the bundle inside a CustomModels zip, is limited to 256 MiB after decompression.

## What takes priority

Vivify assignments take priority for each hand, note and debris piece at the current song time. This includes additive models and hidden models. The uploaded model returns when the map returns to the default object. Trails follow the same rule separately. Models do not affect scoring, collisions or recorded poses.

Uploaded sabers replace ReeSabers hand models while one is drawn, and uploaded notes replace ReeSabers notes; a note model with its own bomb replaces ReeSabers bombs too. If loading fails, the ReeSabers models stay. Other ReeSabers objects keep their settings. Disabling uploads restores the selected setup. Saber width, offset, smoothing, note size and visibility still apply.

Like CustomModels, custom notes are not used in replays with Ghost Notes or Disappearing Arrows.

## The player's own saber

TournamentAssistant 1.6.0 lets a player share their saber. A TARF file names it in its header and a live stream in its start packet. The viewer draws it when it has no custom saber of its own (an upload or a URL), **Apply player's settings** is on and **Player's saber** (`playerSaber`, on by default) is on. A saber the viewer chose always wins, so an integration that knows which saber to show sets `customSaberEnabled` and `customSaberUrl` and the stream's saber no longer matters. Turning **Player's saber** off draws the default sabers while the player's colors still apply.

The saber is downloaded from the reference's URL, or from its endpoint followed by its guid. TA's server serves uploaded sabers at `https://<server>/api/sabers/<guid>` with CORS access. The URL must be HTTP or HTTPS. A guid without a URL or an endpoint is ignored, since there is nowhere to fetch it from. Any `.saber`, `.whacker` or `.qsaber` file works, converted like an upload.

If the download or conversion fails (a dead host, a 404, a file that does not convert), the viewer draws the default sabers. The error is logged in the console and reported in the saber state as `player: {url, active, error}`. With a player's saber in use, `url` is that saber's URL and `player.active` is `true`. Each compositor player has its own.

The same goes for a saber URL the viewer chose: when it answers 404 or its file does not convert, the default sabers are drawn instead of the previous model, and the state reports the error. A URL is downloaded and converted once per page, so a server that changes what one URL serves (a redirect to another file) should add a query, such as a version, to have a running page load the new saber. A failed URL is tried again the next time it is set.

## Formats

The importer uses Vivify's Unity bundle reader and DXBC/GLES-to-WGSL converter. Quest bundles' ETC, EAC, ASTC and Crunch textures are decoded during conversion. The file contents decide the format; the extensions are only a picker filter. Shaders are never chosen by model name.

### Sabers

- **SaberFactory `.saber`** (PC). The `_CustomSaber` prefab must have a `LeftSaber`. A missing `RightSaber` mirrors the left one. Each hand draws at the saber's origin with its own scale. The name and author come from `SaberDescriptor`. If the prefab has an active camera that renders to a texture, SaberFactory's second instance is also drawn: the whole prefab with the hands switched off. This lets cameras outside the hands feed trail textures.
- **CustomModels `.whacker`** (Quest). This is a zip whose `package.json` names the Android bundle and holds the descriptor. The `_Whacker` prefab supplies `LeftSaber` and `RightSaber` at unit scale; legacy files use `_CustomSaber`. A missing hand keeps the game's saber, without a trail.
- **Legacy `.qsaber`** (Qosmetics, Quest). This is an Android bundle with `descriptor` and `config` text assets. It is converted the way CustomModels converts it.

Colors follow each mod's rule. A material needs `_Color`.

- SaberFactory colors the material when `_CustomColors` is above 0. Without that property, it colors the material when `_Glow` or `_Bloom` is above 0.
- CustomModels checks the first of `_CustomColors`, `_Glow` and `_Bloom` that the shader has, and colors the material when it is above 0. It also sets `_OtherColor` to the other hand's color.

Trails replace the game's trail on both hands. A hand without trails draws none. Trail intensity still applies, but the viewer's trail style, length and width do not.

- **SaberFactory** uses the active `CustomTrail` components, sorted by end-point z. The first is the main trail. Each trail spans its `Length` in frames. The main trail has 70 rows and the others 60. Its vertex color is the saber color.
  - If the main trail has no material, SaberFactory draws its fallback instead: the game's trail material over 15 frames.
- **CustomModels** reads the trail descriptions in the hands' `Text` components. Legacy files instead use the config's `leftTrails` and `rightTrails`. Each trail lasts `length / 45` seconds, with no white section, 45 rows and the texture cropped at 0.98.
  - The color comes from the trail's color type (left saber, right saber or its own color), times its multiplier.
  - A trail whose renderer has no material uses the game's trail material.

The mods' own user settings (trail length, width and white step, saber size) stay at their defaults.

### Notes

A `.cyoob` is a CustomModels zip; a `.qbloq` is a Qosmetics Android bundle with `descriptor` and `config` text assets. The `_Cyoob` prefab (legacy `_CustomBloq`) holds the groups CustomModels instantiates, each at the object's origin at 0.4 scale:

- `Notes` under the note cube: `LeftArrow`, `RightArrow`, `LeftDot` and `RightDot`, one shown by the note's color and direction.
- `Chains` under chain heads and links: `LeftHead`, `RightHead`, `LeftLink` and `RightLink`. Without `hasSlider` they are made from the notes, as the mod does: heads 0.125 up at 0.75 height, links at 0.2 height.
- `Bomb` under the bomb's mesh, uncolored.
- `Debris`, `ChainHeadDebris` and `ChainLinkDebris` under each cut half: `LeftDebris` or `RightDebris` by the note's color. Materials with `_SlicePos`, `_CutPlane` and `_TransformOffset` get the cut point (pulled in past 4 cm), each half's cut normal and their renderer's offset, as CustomModels sets them.

A missing group keeps the game's object. The game's cube mesh is removed under a custom note; its arrow, dot and their glows stay only with `showArrows`. Colored materials use the color scheme's saber colors with `_OtherColor` the other side's, so Chroma note colors do not reach them. The viewer's note outlines and tints need the game's cube, so custom notes show neither.

### Walls

A `.box` is a CustomModels zip; a `.qwall` is a Qosmetics Android bundle. The `_Box` prefab (legacy `_CustomWall`) gives the `Core` and `Frame` children whose mesh or materials replace the game's:

- `replaceCoreMaterial` / `replaceFrameMaterial` draw the child's materials on the game's core box or frame mesh, at the game's part transforms. They read the game's per-wall values: the core's `_Color`, `_TintColor`, `_AddColor`, `_UVScale` and `_UVManualOffset`, the frame's `_Color` and `_SizeParams`, and both parts' `_Cutout` and `_CutoutTexOffset`.
- `replaceCoreMesh` / `replaceFrameMesh` with the material use the child's mesh too. A replacement without a mesh hides the part.
- `disableCore` and `disableFrame` hide those parts. `disableFakeGlow` hides the fake glow drawn without the main effect; with `disableFrame` the fake glow stays, as in the mod.

The game's depth-only core box (`DepthWrite`) is off for every custom wall, as in the mod. Colored materials get the scheme's wall color and a black `_OtherColor`; the game's per-wall `_Color` above wins on the parts' renderers, Chroma included.

## Limitations

Scripts, MonoBehaviour methods and UnityEvents never run. Video players, force fields and colliders are disabled. Serialized cameras, reflection probes and visual animations use the existing runtime, including cameras that generate trail textures outside the hands. Effects driven by scripts can look different or be absent.

Uploaded prefabs draw in the main view, the side views and the compositor; like map Vivify prefabs, they are not drawn in the floor mirror. CustomModels' mirror copies of notes and walls are not used. Music-reactive AudioLink inputs are not independently fed to uploaded shaders.

Materials named `_replace`, which CustomModels swaps for the game's material of that name, draw with their own bundle material. A wall part whose mesh is replaced without its material keeps the game's part.

Some Unity shaders cannot translate or exceed a browser GPU's limits. Those passes are reported and skipped; an object whose model has nothing drawable keeps the game's look. If nothing of a model draws (for sabers: a replaced hand), loading fails and keeps the previous selection.

## In the native apps

The Windows, macOS, Linux and iOS / iPadOS apps have the same tabs, switches, texts and priority rules. The upload opens the system's file dialog (the document picker on iOS / iPadOS), filtered to the kind's extensions; on Windows and Linux it also offers all files. Conversion runs on its own thread while the replay plays.

The app keeps a copy of the uploaded file beside its settings, as `custom-saber.bin`, `custom-note.bin` and `custom-wall.bin`, and converts it again at each start. With `--no-save`, nothing is kept and the upload lasts until the app closes.

`custom<Kind>Url` accepts absolute HTTP and HTTPS URLs; CORS does not apply. Each URL is downloaded and converted once per run. Like any other setting, `--set customWallUrl=<url>` sets them for one run.

## Configuration and compositor

These are ordinary ReplayX settings, so they also work in JSON configuration files and `replayx:settings` / `replayx:configure` packets:

```js
viewer.contentWindow.postMessage({
  type: 'replayx:settings',
  version: 1,
  requestId: 'models',
  settings: {
    customSaberEnabled: true,
    customSaberUrl: 'https://assets.example.com/tournament.saber',
    customNoteEnabled: true,
    customNoteUrl: 'https://assets.example.com/tournament.cyoob',
    customWallEnabled: true,
    customWallUrl: 'https://assets.example.com/tournament.box'
  }
}, '*');
```

Each `custom<Kind>Enabled` defaults to `false`. Each `custom<Kind>Url` defaults to `""`, which uses this origin's locally uploaded selection of that kind. A nonempty URL loads that file instead. Relative URLs resolve against the viewer page, and remote hosts must permit browser CORS. HTTP, HTTPS and blob URLs are accepted. To return to the uploaded file, clear the URL. To use defaults, set the enable key to `false`.

Set a URL in global settings for a shared default, or in a player's settings for an individual choice. The same resolved URL is fetched and converted once per page. All cameras for that player use the selected model. Local uploads are scoped to browser origin and storage policy; hosted files work across separate viewer pages when CORS permits.

A settings reply confirms acceptance, not completion of the load. Read `state.sabers`, `state.notes` and `state.walls` in the single viewer or `state.players[].sabers` / `.notes` / `.walls` in the compositor for `{status, name, author, url, error}`. Status is `default`, `converting`, `loading`, `active` or `error`; a failed replacement can keep status `active` with an error because the previous model is still in use. For GPU details, call `player.custom_report('saber')` (or `'note'`, `'wall'`) in the developer console.

For a compositor player, send the same `replayx:settings` packet with `playerId: 'red'`. It merges those keys into that player's settings without changing membership, reloading the replay or restarting audio. Omit `playerId` for a shared default. The parent overlay can expose its own file picker later and supply a hosted or same-origin blob URL.

## Testing original files

The native example converts the original files of one kind and validates every resulting pack section; `--materials` lists each material's shader, queue, passes and values:

```sh
cargo run --release -p bsr-vivify --features convert --example custom -- saber /tmp/saber-packs \
  ../chroviewer/public/sabers/source/*.saber \
  ../chroviewer/public/sabers/source/CubeCommunityV1
cargo run --release -p bsr-vivify --features convert --example custom -- note /tmp/note-packs path/to/*.cyoob
cargo run --release -p bsr-vivify --features convert --example custom -- wall /tmp/wall-packs path/to/*.box
```

The browser test uploads the original saber files, loads the captured TA replay and its map, and checks draws and changed pixels. It also checks failed replacements, default switching, saved selections, live settings, separate player sabers and map-defined Vivify assignments.

```sh
python3 tools/serve.py --port 3020
PUPPETEER_MODULE=/path/to/puppeteer-core \
CHROME_PATH=/path/to/chrome \
node tools/custom-saber-browser-tests.mjs http://127.0.0.1:3020/ \
  ../chroviewer/public/sabers/source
```

Screenshots and JSON reports go to `/tmp/replayx-saber-browser` (override with `SABER_TEST_OUTPUT`). The original bundles are not copied into this repository.

`tools/ta-saber-browser-tests.mjs` takes the same arguments and checks players' own sabers. It adds TA 1.6.0 saber fields to the captured TARF, serves sabers from an intercepted host and streams the captured live packets with the `ta:saber` extension. It covers the URL and endpoint forms, a 404 and an unreachable host, overriding an upload, **Apply player's settings**, a saber per compositor player and live sabers in both views. Its screenshots go to `/tmp/replayx-ta-saber-browser`.

The tested saber files are `BeatKhana.saber`, `CG5 Saber-Trail.saber`, `CubeCommunityNew.saber`, `CubeCommunityV1`, `EUC.saber`, `SC Saber CC.saber`, `SC Saber.saber` and `SpiderSliderSticks.saber`. All eight produce visible WebGPU draws with no failed shader conversions. `CubeCommunityV1` is an older extensionless bundle; its render texture uses an RGBA8 fallback. Sweet Memories (`512ea`) is used to check that map-defined sabers and trails keep priority.

The Quest formats follow CustomModels' source. Two `.whacker`, two `.cyoob` and two `.box` files from the community convert and draw in Chrome's WebGPU with no failed shader translations. One `.cyoob`'s debris uses a Poiyomi shader with 21 samplers, more than WebGPU's 16, so that mesh is skipped while the debris' particles still draw. No `.qsaber`, `.qbloq` or `.qwall` file has been tested.

## Preview GIFs

`bsr-saber-gif` renders a custom saber as a looping GIF or animated WebP for a saber list or a profile. It converts the file as the page does, so a `.saber`, `.qsaber` or `.whacker` that draws in the viewer draws here. Both sabers stand upright in the player's colours in front of a fixed camera, each turning once about its own length, so the hilt and every side of the blade show. The background is a flat colour that replaces the environment's sky; the environment is loaded only for its lighting and all of its parts are hidden. Trails stay off because they follow the replay's hands.

```sh
cargo run --release -p bsr-saber-gif -- --saber ../chroviewer/public/sabers/source/BeatKhana.saber \
  --objects path/to/objects.<hash>.bsobj.gz --out /tmp/beatkhana.gif
```

`--objects` is the object file the page loads (its name is `objects` in `shared/data.json`, served by the data CDN). Options: `--size` (square side, 360), `--fps` (25), `--seconds` (one turn and the loop, 4), `--background` (`RRGGBB`, `101218`) and `--environment` (a `.bsenv.gz` pack whose reflections light metallic parts; the Classic stage otherwise). An `--out` ending in `.webp` writes an animated WebP instead of a GIF. On an Apple M2 the 100 frames take about a second per saber (three with WebP). At the defaults the GIFs are 2.5 to 4.4 MB and a WebP is about 0.5 MB, so prefer WebP for a page.

The showcase itself is `Player::set_saber_showcase` in `bsr-player`, so the page or the app can use the same poses and backdrop.
