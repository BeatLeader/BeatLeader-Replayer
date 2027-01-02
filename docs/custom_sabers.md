# Custom models: sabers, notes and walls

Each kind has its pane under **Settings**: **Sabers → Custom model**, **Notes → Custom model** and **Walls**. A pane has the kind's switch (**Use custom sabers**, **Use custom notes**, **Use custom walls**), then:

- **Profile**: named sets of the custom model choices (trail types included), the three switches and the saber and trail settings below (**Custom trail color**, **Flip trail**, **Clamp trail texture**, **Saber length**, **Saber rotation**, **Trail length**, **Trail width**). **Save** stores the current values into the chosen profile, **Save as…** under a new name, **Rename…** and **Delete** change the chosen one. Picking a profile applies it; "(changed)" marks one whose values were changed since.
- **In use**: one row per part with its choice. Sabers have **Left saber**, **Right saber**, **Left trail** and **Right trail**; notes have **Notes** (notes and chains), **Bombs** and **Debris**; walls have **Walls**. A row picks the game's object or any kept model of the kind. A trail picks the saber's own trail (default), a trail type (**Bright**, **Dim**, **Time dependence**, **Slim**, **None**), or another saber file's trail. Bombs and debris pick the note model's own (default), the game's, or another note file's. The line under a row says what draws, what loads, or why it failed.
- **My models**: the kept files of the kind, newest first. **Add file** takes one from this device, the URL field downloads one. An added file is put to use at once (both sabers, the notes, the walls). Adds started close together all land in My models; the one started last is put to use, and the status line follows it. Each entry's buttons put it to use for parts (**Left**, **Right**, **Both**, **Trail**; **Notes**, **Bombs**, **Debris**; **Use**), the bin removes it, and parts that used it go back to the game's. Entries from BeatMods, and In use rows drawing one, have an **Open on BeatMods** button.
- **Browse BeatMods**: the verified models BeatMods lists for the kind, searched by name, author or tag, filtered by platform (PC `.saber` / `.bloq`, Quest `.whacker` / `.cyoob`; walls are Quest `.box` only) and tags, sorted by newest, updated, name or author. A card's buttons download the file into My models (its MD5 checked against BeatMods' hash) and put it to use. Cards whose file is over 64 MiB or has no download can't be used. A `beatmods:<id>` choice whose asset is of another kind fails before its download. Each card's **Open on BeatMods** button opens the asset's page, `https://beatmods.com/assets/<id>`, in a new tab (the apps: in the system browser).

The objects switch when the converted model is ready. A switch off draws the game's objects; on, the choices come back. Kept files stay across replay changes and reloads and are converted again on each load, so converter updates apply to them. The page keeps them in this browser's IndexedDB (`replayx-custom-models`, asking the browser to keep the storage on the first add); if storage is unavailable, a file lasts until the page closes.

Conversion runs locally in a worker; added files are never sent anywhere. The replay and audio keep running while a replacement loads. If it fails, the previous model of that part stays visible and the row shows the error. Files are limited to 64 MiB; a download stops as soon as it passes that. A bundle, or the bundle inside a CustomModels zip, is limited to 256 MiB after decompression.

Up to eight files draw at once. Each part draws from one file; parts from the same file share one converted copy.

### BeatMods

The list comes from BeatMods' API (`https://beatmods.com/api/trpc/v3.assets.getAssets`, the whole list of a type; search, sort and pages are the viewer's). On the page it goes through the dev server's and the Docker image's `/proxy/` route (`tools/serve.py`, `docker/nginx.conf`). The deployed page asks beatmods.com directly, which browsers refuse until BeatMods allows the site: Browse then says the list can't load, and files can still be added. The apps ask BeatMods directly.

## What takes priority

Vivify assignments take priority for each hand, note and debris piece at the current song time. This includes hidden models, and additive note and debris models. An additive saber model is drawn together with the uploaded saber. The uploaded model returns when the map returns to the default object. The map's trails, additive ones included, take priority over the uploaded trails. Models do not affect scoring, collisions or recorded poses.

Custom models replace the ReeSabers lists of the parts they draw: a left or right saber that draws replaces that hand's ReeSabers sabers, custom notes replace the left and right notes, and a bomb from a note file replaces ReeSabers bombs. If loading fails, the ReeSabers models stay. Other ReeSabers objects keep their settings. Switching custom models off restores the selected setup. Saber width, offset, smoothing, note size and visibility still apply.

Custom notes are not used in replays with Ghost Notes or Disappearing Arrows. CustomModels turns itself off for them, and CustomNotes does not submit those scores.

## The player's own saber

TournamentAssistant 1.6.0 lets a player share their saber. A TARF file names it in its header and a live stream in its start packet. The viewer draws it when it has no custom saber of its own (an upload or a URL), **Apply player's settings** is on and **Player's saber** (`playerSaber`, on by default) is on. A saber the viewer chose always wins, so an integration that knows which saber to show sets `customSaberEnabled`, `customSaberLeft` and `customSaberRight`, and the stream's saber no longer matters. Turning **Player's saber** off draws the default sabers while the player's colors still apply.

The saber is downloaded from the reference's URL, or from its endpoint followed by its guid. TA's server serves uploaded sabers at `https://<server>/api/sabers/<guid>` with CORS access. The URL must be HTTP or HTTPS. A guid without a URL or an endpoint is ignored, since there is nowhere to fetch it from. Any `.saber`, `.saber2`, `.whacker` or `.qsaber` file works, converted like an upload. A site that serves recordings with [sealed sabers](#sealed-sabers) says so next to the URL: `sabers_format` `sealed` in the TARF header, `"format": "sealed"` in the live extension. Any other value of it draws the default sabers.

If the download or conversion fails (a dead host, a 404, a file that does not convert), the viewer draws the default sabers. The error is logged in the console and reported in the saber state as `player: {url, active, error}`. With a player's saber in use, `url` is that saber's ref (its URL, with `sealed:` in front for a sealed one) and `player.active` is `true`. Each compositor player has its own.

The same goes for a saber URL the viewer chose: when it answers 404 or its file does not convert, the default sabers are drawn instead of the previous model, and the state reports the error. A URL in use is downloaded and converted once, so a server that changes what one URL serves (a redirect to another file) should add a query, such as a version, to have a running page load the new saber. A failed URL is tried again the next time it is set.

## Sealed sabers

A `.saber` behind a plain URL can be downloaded by anyone who reads the page's requests and dropped into the game. A site that promises players their sabers stay theirs can serve a sealed one instead. The site converts the file once with `bsr-saber-gif --pack` (see [Previews](#previews)), encrypts the result in whatever way it likes, and ships the code that opens it. The viewer knows nothing about the encryption; it runs the site's module and draws what comes out. Plain URLs work as before, and nothing here is needed for them.

The ref is `sealed:` followed by an HTTP or HTTPS URL, in `customSaberLeft` and `customSaberRight` or in a recording as above. The viewer makes these requests, all without credentials or custom headers, so none needs a CORS preflight:

1. `GET <url>?pack=<version>`, where the version is the pack version this viewer draws (`bsr-saber-gif --pack-version`). Redirects are followed. The answer is JSON:

   ```json
   {"sealed": 1, "name": "EUC", "author": "Someone", "opener": "https://…/opener.wasm", "data": "https://…/1.bin", "key": "https://…/keys", "ticket": "…"}
   ```

   The three URLs may be relative to the answer's own. `name` and `author` are what the settings panel shows when the converted saber has no names in it. `ticket` is an opaque string for the site's own use. Anything but a 2xx answer draws the default sabers, which is how a site stops serving a saber.
2. `GET opener` and `GET data`. Both can be cached for as long as the site likes: keep `data` the same for everyone and put a hash in the opener's address.
3. `POST key`, with the bytes the opener made from the ticket as the body.

The opener is a WebAssembly module of at most 8 MiB. It runs in its own worker, which is thrown away afterwards. A module with any import is refused, so it has no way to reach the page, the network or a clock. It exports:

| Export | |
| --- | --- |
| `memory` | Its memory. |
| `alloc(length: i32) -> i32` | Room for that many bytes. |
| `request(ticket, ticketLength, random, randomLength: i32) -> i64` | The body of the key request, from the UTF-8 ticket and 64 random bytes. |
| `open(answer, answerLength, data, dataLength: i32) -> i64` | The converted saber, from the key request's answer and the data. |

`request` and `open` return the address of their result in the upper 32 bits and its length in the lower 32; 0 means they failed. The result of `open` has to be a pack of the version the viewer asked for, or the saber is reported as failed.

What this protects: the original file never leaves the site, the names inside it are gone, and a copy of the data is worthless without the site's answer, which it can refuse, limit and log. What it can't do is hide what ends up on the screen: the viewer has to hold the meshes, textures and shaders to draw them, and the person at the computer controls the viewer. Serve only what you can live with someone redrawing by hand.

`tools/ta-saber-browser-tests.mjs` has a working site in miniature. The native apps don't run openers, so a sealed saber draws as the default one there.

## Formats

The importer uses Vivify's Unity bundle reader and DXBC/GLES-to-WGSL converter. Quest bundles' ETC, EAC, ASTC and Crunch textures are decoded during conversion. The file contents decide the format; the extensions are only a picker filter. Shaders are never chosen by model name.

### Sabers

- **CustomSabersLite `.saber`** (PC). The `_CustomSaber` prefab must have a `LeftSaber` and a `RightSaber`; CustomSabersLite cannot load a saber without both. Each hand draws at the saber's origin with its own scale. The name and author come from `SaberDescriptor`. The rest of the prefab stays where the prefab places it, as CustomSabersLite leaves it in the scene, so objects and cameras outside the hands still draw. The `SetActive` calls in each hand's `EventManager.OnLevelStart` are applied when the saber loads.
- **CustomModels `.whacker`** (Quest). This is a zip whose `package.json` names the Android bundle and holds the descriptor. The `_Whacker` prefab supplies `LeftSaber` and `RightSaber` at unit scale; legacy files use `_CustomSaber`. A missing hand keeps the game's saber, without a trail.
- **Legacy `.qsaber`** (Qosmetics, Quest). This is an Android bundle with `descriptor` and `config` text assets. It is converted the way CustomModels converts it.
- **SabersCore `.saber2`** (PC, CustomSabersLite on the newest game versions). This is a zip whose `metadata.json` names a bundle per platform; the `PC` one is read. The `CustomSaber` prefab's `SaberDescriptor` names the left and the right saber. Without a right one the left is drawn again, its left and right colors swapped. Its shaders are written for the universal render pipeline, so the passes that pipeline draws are used (`UniversalForward`, `UniversalForwardOnly`, `SRPDefaultUnlit` and untagged ones). `EventManager.levelStarted` is applied like `OnLevelStart`.

Colors follow each mod's rule. A material needs `_Color`.

- CustomSabersLite colors the hands' materials when `_CustomColors` is above 0. Without that property, it colors the material when `_Glow` or `_Bloom` is above 0.
- CustomModels checks the first of `_CustomColors`, `_Glow` and `_Bloom` that the shader has, and colors the material when it is above 0. It also sets `_OtherColor` to the other hand's color.
- A `.saber2` is colored by its components only. Each `MaterialColorer` gives one property of one material slot a color of the scheme (either saber, the three light colors, their boost colors or the walls) times its multiplier, and follows the map's color boosts when it is set to.

A hand's trail is its saber file's own by default; a hand whose file has no trail for it draws none, as in CustomSabersLite, and a hand with the game's saber draws Bright. The In use rows can instead give a hand one of the viewer's trail types, no trail, or the trail of another saber file (that file's trail for the same hand). Each hand draws one trail; the two hands may differ (left Time dependence, right the model's own). Trail intensity and the tip trail apply to custom trails too.

- **CustomSabersLite** uses every active `CustomTrail` with both points. Each lasts `Length / 30 × 0.4` seconds, with no white section and 45 rows.
  - The color is the left or the right saber's, as the trail's color type says, or the trail's own color with the custom color type, times its multiplier.
  - A trail without a material uses the game's trail material. A saber without a `CustomTrail` draws no trail, as with CustomSabersLite's default trail setting.
- **CustomModels** reads the trail descriptions in the hands' `Text` components. Legacy files instead use the config's `leftTrails` and `rightTrails`. Each trail lasts `length / 45` seconds, with no white section, 45 rows and the texture cropped at 0.98.
  - The color comes from the trail's color type (left saber, right saber or its own color), times its multiplier.
  - A trail whose renderer has no material uses the game's trail material.
- A **`.saber2`** trail lasts `length` seconds and is drawn once per material in its list. Its `TrailColorer`s set the materials' properties and, where they say so, the vertex color, which is white otherwise. SabersCore reads neither the trail's own color nor the multipliers, so they have no effect here either.

The Saber settings tab's **Custom trail color** row (`customSaberTrailColor`) can override that: `saber` gives trails set to their own color the hand's saber color, as if their color type were the hand's. The default, `model`, keeps each trail's own color as the mods draw it.

The mods' own user settings (trail length, width and white step, saber size) stay at their defaults. Instead, the **Saber settings** tab's rows apply to every format, and the defaults draw the files unchanged:

- **Saber length** (`saberLength`, 25–200 %) scales every saber, the game's and custom models, along the blade (local z). The trail points scale with it.
- **Saber rotation** (`saberRotation`, −180–180°) turns every saber about the blade, the left hand by the angle and the right hand by its negative, as SaberFactory does.
- **Trail length** (`gameTrailLength`, 1–100 frames, default 24) sets Bright trails and multiplies each custom trail's duration by the value / 24: 24 is the game's 0.4 s and keeps each model's own length.
- **Trail width** (`trailWidth`, 5–100 %) keeps that part of every trail from its top, custom trails included: `bottom = top − (top − bottom) × width`.
- Shown while custom sabers are on: **Custom trail color** (above), **Flip trail** (`customTrailFlip`) swaps the top and the bottom of every custom trail, and **Clamp trail texture** (`customTrailClamp`) samples the trail materials' `_MainTex` clamped instead of repeated. As with SaberFactory's ClampTexture, it is the texture's setting, so the file's other materials that use it are clamped too.

The trail points take the width and the flip first, then the hand's scale. Saber width and z offset apply to custom sabers and their trails as to the game's.

While custom sabers are on, the **Trail type** row stands for the two hands' trails. It offers **Custom selection** first, then the five types. It shows the hands' type when both In use trail rows hold the same one, else Custom selection. Picking a type gives it to both hands and to the row's own setting (`trailType`), so turning custom sabers off keeps the look; Custom selection gives both hands their models' own trails. The rows for trail intensity, lengths, width and Time dependence colors show for the trails in use, a model's trail counting as Bright. With custom sabers off, `trailType` sets both hands. A stored type is read trimmed; with custom sabers off, a value that names no type draws no trail and the rows show as for None.

### Notes

A `.bloq` is a CustomNotes bundle. Its `_CustomNote` prefab gives the objects CustomNotes places at each object's origin, at 0.4 times the note size, in their prefab rotation:

- `NoteLeft` and `NoteRight` (both required) under the note cube; `NoteDotLeft` and `NoteDotRight` for dot notes, else the arrows.
- `BurstSliderHeadLeft` / `Right` for chain heads, else the notes; `BurstSliderHeadDotLeft` / `Right` for dot heads, else the head, then the dot.
- `BurstSliderLeft` / `Right` for chain links, else the dot at a quarter of its height.
- `NoteBomb` under the bomb's mesh, uncolored.

The game's cube mesh is hidden; its arrows and dots go only with `DisableBaseNoteArrows`. With `UsesNoteColor`, the first material of each active renderer gets `_Color` as the color scheme's note color times `NoteColorStrength`, alpha included; objects with `DisableNoteColorOnGameobject` keep theirs. The game's debris is used.

Materials named `notehd_replace`, `notearrowhd_replace` and `bombnotehd_replace` draw as the game's note, arrow and bomb materials on the custom meshes, with the fog, reflections and depth of the game's own. They keep the placeholder's `_Color`, or the note color above. CustomNotes writes that color into the game's shared material instead, so in the game the base arrows can take it too; that is not copied. The name must match exactly: `bombnote_replace` matches no material in the game and keeps its own material.

`trackmirror_replace` draws as the floor's TrackMirror mirror material: the environment's own, else the game's core one without its normal map. In the main view it shows this frame's floor reflection; with the mirror off or no mirror in the environment it shows Unity's default white texture at the material's strength. CustomNotes gives the notes a copy of the first TrackMirror Unity finds, so in the game the copy may keep the white default instead; the viewer assumes it shows the live reflection.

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

Scripts, MonoBehaviour methods and UnityEvents never run, apart from the `OnLevelStart` calls above. CustomSabersLite's other saber events (slices, combo breaks, multiplier and accuracy changes, level end) do not fire. Video players, force fields and colliders are disabled. Serialized cameras, reflection probes and visual animations use the existing runtime, including cameras that generate trail textures outside the hands. Effects driven by scripts can look different or be absent.

Uploaded prefabs draw in the main view, the side views and the compositor. Custom notes and sabers are also drawn in the floor mirror, because the mods put them on the Note and Saber layers that Medium and High mirrors reflect. Custom walls and map Vivify prefabs are not. The reflection skips passes that read the depth or a grab texture, geometry shaders and ForwardAdd lights; particles keep the main view's billboards. CustomModels' mirror copies of notes and walls are not used. Music-reactive AudioLink inputs are not independently fed to uploaded shaders.

Other `_replace` materials draw with their own bundle material, including every one in CustomModels' notes, which match the Quest game's materials by name. A wall part whose mesh is replaced without its material keeps the game's part.

Some Unity shaders cannot translate or exceed a browser GPU's limits. Those passes are reported and skipped; an object whose model has nothing drawable keeps the game's look. If nothing of a model draws (for sabers: a replaced hand), loading fails and keeps the previous selection.

## In the native apps

The Windows, macOS, Linux and iOS / iPadOS apps have the same panes, rows, texts and priority rules. **Add file** opens the system's file dialog (the document picker on iOS / iPadOS), filtered to the kind's extensions; on Windows and Linux it also offers all files. Conversion runs on its own thread while the replay plays. BeatMods icons show their first frame (GIF) or a placeholder (video icons).

My models live in a `custom-models` folder beside the settings: each file as `<md5>.bin`, and `index.json` with their names, kinds, sizes and BeatMods records. They are converted again at each start. With `--no-save`, nothing is kept and added files last until the app closes. Files the app kept before (`custom-saber.bin`, `custom-note.bin`, `custom-wall.bin`) are no longer read.

Model refs accept absolute HTTP and HTTPS URLs; CORS does not apply. Each URL is downloaded and converted once per run. Like any other setting, `--set customWall=<url>` sets one for one run. The ui-script's `custom:browse:<kind>`, `custom:mine:<kind>` and `custom:search:<kind>:<text>` steps show a pane's views; `custom:use:<kind>:<button>:<ref>` presses a use button (0 = the first), `custom:choose:<part>:<choice>` picks an In use row (`trailLeft:none`), `trailtype:<value>` picks in the Trail type row (`custom` for Custom selection), and `custom:save:<name>` and `custom:profile:<name>` save and apply a profile; `dialog:CustomSaber` (and `CustomNote`, `CustomWall`) with `--dialog-proof` adds a file. **Open on BeatMods** opens the page in the system browser; with `--url-proof` the app only logs it as an `openUrl` event. On desktop, `click:<x>,<y>` (in points) moves the app's pointer there and, once the UI has seen it there, sends a left click to the app's own event loop without moving the system cursor, so windows above the app never receive it.

## Configuration and compositor

These are ordinary ReplayX settings, so they also work in JSON configuration files and `replayx:settings` / `replayx:configure` packets:

```js
viewer.contentWindow.postMessage({
  type: 'replayx:settings',
  version: 1,
  requestId: 'models',
  settings: {
    customSaberEnabled: true,
    customSaberLeft: 'https://assets.example.com/red.saber',
    customSaberRight: 'https://assets.example.com/blue.saber',
    customTrailRight: 'timeDependence',
    customNoteEnabled: true,
    customNote: 'https://assets.example.com/tournament.cyoob',
    customBomb: 'beatmods:1234',
    customWallEnabled: true,
    customWall: 'https://assets.example.com/tournament.box'
  }
}, '*');
```

The keys:

| Key | Default | Value |
| --- | --- | --- |
| `customSaberEnabled`, `customNoteEnabled`, `customWallEnabled` | `false` | The kind's switch. |
| `customSaberLeft`, `customSaberRight` | `""` | A ref; `""` draws the game's saber. |
| `customTrailLeft`, `customTrailRight` | `""` | `""` the saber's own trail (Bright with the game's saber), a trail type (`bright`, `dim`, `timeDependence`, `slim`), `none` no trail, or a ref (that file's trail for the hand). |
| `customNote` | `""` | A ref; `""` draws the game's notes. |
| `customBomb`, `customDebris` | `""` | `""` the note model's own, `"game"` the game's, or a ref. |
| `customWall` | `""` | A ref; `""` draws the game's walls. |
| `customSaberTrailColor` | `"model"` | Trails' own colors (`model`) or the saber colors (`saber`). |
| `customTrailFlip`, `customTrailClamp` | `false` | Flip custom trails; clamp their textures. |
| `saberLength`, `saberRotation` | `100`, `0` | Every saber's length (%) and turn about the blade (degrees). |
| `customProfiles`, `customProfile` | `{}`, `""` | The saved profiles (name → their values) and the applied one. |

A ref is one of: the MD5 (32 hex digits) of a kept file; `beatmods:<id>`, a BeatMods asset (downloaded into the kept files when none is kept yet); an HTTP, HTTPS or blob URL; or `sealed:<url>`, a [sealed saber](#sealed-sabers). Relative URLs resolve against the viewer page, and remote hosts must permit browser CORS. The earlier `customSaberUrl`, `customNoteUrl` and `customWallUrl` keys are gone.

Set a ref in global settings for a shared default, or in a player's settings for an individual choice. The same file is fetched and converted once per page while a player uses it. All cameras for that player use the selected models. Kept files are scoped to browser origin and storage policy; hosted files work across separate viewer pages when CORS permits.

A settings reply confirms acceptance, not completion of the load. Read `state.sabers`, `state.notes` and `state.walls` in the single viewer or `state.players[].sabers` / `.notes` / `.walls` in the compositor:

```js
{status, name, author, error, parts: {saberLeft: {status, choice, name, author, error}, saberRight, trailLeft, trailRight}}
```

Notes have `notes`, `bombs` and `debris` parts, walls a `wall` part. `choice` is the part's setting. Status is `default`, `converting`, `loading`, `active` or `error`; a failed replacement can keep status `active` with an error because the previous model is still in use. The kind's `status` is the busiest of its parts, its `name` and `author` the first drawing part's. For GPU details, `__bsr.customModels.slots()` lists the player slots in use with their files; `player.custom_report(slot)` reports one. Its `trails` counts the file's trails per hand and `supplies` lists the parts the file can draw as bits: left saber 1, right saber 2, left trail 4, right trail 8, notes and chains 16, bomb 32, debris 64, walls 128.

For a compositor player, send the same `replayx:settings` packet with `playerId: 'red'`. It merges those keys into that player's settings without changing membership, reloading the replay or restarting audio. Omit `playerId` for a shared default. The parent overlay can expose its own file picker later and supply a hosted or same-origin blob URL.

## Testing original files

The native example converts the original files of one kind and validates every resulting pack section; `--materials` lists each material's shader, queue, passes and values:

```sh
cargo run --release -p bsr-vivify --features convert --example custom -- saber /tmp/saber-packs \
  ../chroviewer/public/sabers/source/*.saber \
  ../chroviewer/public/sabers/source/CubeCommunityV1
cargo run --release -p bsr-vivify --features convert --example custom -- note /tmp/note-packs path/to/*.bloq path/to/*.cyoob
cargo run --release -p bsr-vivify --features convert --example custom -- wall /tmp/wall-packs path/to/*.box
```

The browser test adds the original saber files, loads the captured TA replay and its map, and checks draws and changed pixels. It also checks failed replacements, default switching, kept selections, URL refs, live settings, separate player sabers and map-defined Vivify assignments.

```sh
python3 tools/serve.py --port 3020
PUPPETEER_MODULE=/path/to/puppeteer-core \
CHROME_PATH=/path/to/chrome \
node tools/custom-saber-browser-tests.mjs http://127.0.0.1:3020/ \
  ../chroviewer/public/sabers/source
```

Screenshots and JSON reports go to `/tmp/replayx-saber-browser` (override with `SABER_TEST_OUTPUT`). The original bundles are not copied into this repository.

`tools/ta-saber-browser-tests.mjs` takes the same arguments and checks players' own sabers. It adds TA 1.6.0 saber fields to the captured TARF, serves sabers from an intercepted host and streams the captured live packets with the `ta:saber` extension. It covers the URL and endpoint forms, sealed sabers, a 404 and an unreachable host, overriding an upload, **Apply player's settings**, a saber per compositor player and live sabers in both views. Its screenshots go to `/tmp/replayx-ta-saber-browser`.

The tested saber files are `BeatKhana.saber`, `CG5 Saber-Trail.saber`, `CubeCommunityNew.saber`, `CubeCommunityV1`, `EUC.saber`, `SC Saber CC.saber`, `SC Saber.saber` and `SpiderSliderSticks.saber`. All eight produce visible WebGPU draws with no failed shader conversions. `CubeCommunityV1` is an older extensionless bundle; its render texture uses an RGBA8 fallback. Sweet Memories (`512ea`) is used to check that map-defined sabers and trails keep priority.

The Quest formats follow CustomModels' source. Two `.whacker`, two `.cyoob` and two `.box` files from the community convert and draw in Chrome's WebGPU with no failed shader translations. One `.cyoob`'s debris uses a Poiyomi shader with 21 samplers, more than WebGPU's 16, so that mesh is skipped while the debris' particles still draw. No `.qsaber`, `.qbloq` or `.qwall` file has been tested.

`.saber2` follows SabersCore's source. No published `.saber2` was available, so it was tested with `.saber` files rewritten into its prefab layout: meshes, trails, colors and the mirrored right saber draw like the originals. A file built by Unity 6 with its own shaders is still to be tried.

## Previews

`bsr-saber-gif` renders a custom saber as a still PNG, a looping GIF or an animated WebP for a saber list or a profile. It converts the file as the page does, so a saber that draws in the viewer draws here. Both sabers stand upright in the player's colours in front of a fixed camera, each turning once about its own length, so the hilt and every side of the blade show. The background is a flat colour that replaces the environment's sky; the environment is loaded only for its lighting and all of its parts are hidden. Trails stay off because they follow the replay's hands.

```sh
cargo run --release -p bsr-saber-gif -- --saber ../chroviewer/public/sabers/source/BeatKhana.saber \
  --objects path/to/objects.<hash>.bsobj.gz --out /tmp/beatkhana.gif
```

`--objects` is the object file the page loads (its name is `objects` in `shared/data.json`, served by the data CDN). Options: `--size` (square side, 360), `--fps` (25), `--seconds` (one turn and the loop, 4), `--background` (`RRGGBB`, `101218`) and `--environment` (a `.bsenv.gz` pack whose reflections light metallic parts; the Classic stage otherwise). An `--out` ending in `.webp` writes an animated WebP instead of a GIF, one ending in `.png` a still of the first frame. The camera moves back until the whole saber fits; `--camera <height>,<distance>` (metres) places it by hand. On an Apple M2 the 100 frames take about a second per saber (three with WebP). At the defaults the GIFs are 2.5 to 4.4 MB and a WebP is about 0.5 MB, so prefer WebP for a page.

`--out` can be given several times, so one run writes a still and a loop of the same saber. `--info <file>` writes a JSON file with the name and author stored in the saber (rich text tags removed), its trail count and any material that can't be drawn. `--pack <file>` writes the converted saber the viewer draws from, with its object, material, shader and author names left out, for a site that serves converted sabers instead of the original file (see [Sealed sabers](#sealed-sabers)); `--saber` also accepts such a pack. `--pack-version` prints the pack version this build writes and reads: a pack of another version has to be converted again.

The showcase itself is `Player::set_saber_showcase` in `bsr-player`, so the page or the app can use the same poses and backdrop.
