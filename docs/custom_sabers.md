# Custom models: sabers, notes and walls

Each kind has its own upload under **Settings**:

- **Sabers → Custom model → Upload saber**: a CustomSabersLite `.saber`, a CustomModels `.whacker` or a legacy Quest `.qsaber`.
- **Notes → Custom model → Upload note**: a CustomNotes `.bloq`, a CustomModels `.cyoob` or a legacy Quest `.qbloq`.
- **Walls → Upload wall**: a CustomModels `.box` or a legacy Quest `.qwall`.

The objects switch when the converted model is ready. Each kind's enable switch returns to its saved selection or the defaults. The original file stays in this browser across replay changes and reloads and is converted again on each load, so converter updates apply to it. If storage is unavailable, it works until the page closes.

Conversion runs locally in a worker; the file is never sent anywhere. The replay and audio keep running while a replacement loads. If it fails, the previous selection stays visible and the UI shows the error. Files are limited to 64 MiB. A bundle, or the bundle inside a CustomModels zip, is limited to 256 MiB after decompression.

## What takes priority

Vivify assignments take priority for each hand, note and debris piece at the current song time. This includes additive models and hidden models. The uploaded model returns when the map returns to the default object. Trails follow the same rule separately. Models do not affect scoring, collisions or recorded poses.

Uploaded sabers replace ReeSabers hand models while one is drawn, and uploaded notes replace ReeSabers notes; a note model with its own bomb replaces ReeSabers bombs too. If loading fails, the ReeSabers models stay. Other ReeSabers objects keep their settings. Disabling uploads restores the selected setup. Saber width, offset, smoothing, note size and visibility still apply.

Custom notes are not used in replays with Ghost Notes or Disappearing Arrows. CustomModels turns itself off for them, and CustomNotes does not submit those scores.

## Formats

The importer uses Vivify's Unity bundle reader and DXBC/GLES-to-WGSL converter. Quest bundles' ETC, EAC, ASTC and Crunch textures are decoded during conversion. The file contents decide the format; the extensions are only a picker filter. Shaders are never chosen by model name.

### Sabers

- **CustomSabersLite `.saber`** (PC). The `_CustomSaber` prefab must have a `LeftSaber` and a `RightSaber`; CustomSabersLite cannot load a saber without both. Each hand draws at the saber's origin with its own scale. The name and author come from `SaberDescriptor`. The rest of the prefab stays where the prefab places it, as CustomSabersLite leaves it in the scene, so objects and cameras outside the hands still draw. The `SetActive` calls in each hand's `EventManager.OnLevelStart` are applied when the saber loads.
- **CustomModels `.whacker`** (Quest). This is a zip whose `package.json` names the Android bundle and holds the descriptor. The `_Whacker` prefab supplies `LeftSaber` and `RightSaber` at unit scale; legacy files use `_CustomSaber`. A missing hand keeps the game's saber, without a trail.
- **Legacy `.qsaber`** (Qosmetics, Quest). This is an Android bundle with `descriptor` and `config` text assets. It is converted the way CustomModels converts it.

Colors follow each mod's rule. A material needs `_Color`.

- CustomSabersLite colors the hands' materials when `_CustomColors` is above 0. Without that property, it colors the material when `_Glow` or `_Bloom` is above 0.
- CustomModels checks the first of `_CustomColors`, `_Glow` and `_Bloom` that the shader has, and colors the material when it is above 0. It also sets `_OtherColor` to the other hand's color.

Trails replace the game's trail on both hands. A hand without trails draws none. Trail intensity still applies, but the viewer's trail style, length and width do not.

- **CustomSabersLite** uses every active `CustomTrail` with both points. Each lasts `Length / 30 × 0.4` seconds, with no white section and 45 rows.
  - The color is the hand's saber color, or the trail's own color with the custom color type, times its multiplier.
  - A trail without a material uses the game's trail material. A saber without a `CustomTrail` draws no trail, as with CustomSabersLite's default trail setting.
- **CustomModels** reads the trail descriptions in the hands' `Text` components. Legacy files instead use the config's `leftTrails` and `rightTrails`. Each trail lasts `length / 45` seconds, with no white section, 45 rows and the texture cropped at 0.98.
  - The color comes from the trail's color type (left saber, right saber or its own color), times its multiplier.
  - A trail whose renderer has no material uses the game's trail material.

The Sabers tab's **Trail color** setting (`customSaberTrailColor`) can override that: `saber` gives trails set to their own color the hand's saber color, as if their color type were the hand's. The default, `model`, keeps each trail's own color as the mods draw it.

The mods' own user settings (trail length, width and white step, saber size) stay at their defaults.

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
cargo run --release -p bsr-vivify --features convert --example custom -- note /tmp/note-packs path/to/*.bloq path/to/*.cyoob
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

The tested saber files are `BeatKhana.saber`, `CG5 Saber-Trail.saber`, `CubeCommunityNew.saber`, `CubeCommunityV1`, `EUC.saber`, `SC Saber CC.saber`, `SC Saber.saber` and `SpiderSliderSticks.saber`. All eight produce visible WebGPU draws with no failed shader conversions. `CubeCommunityV1` is an older extensionless bundle; its render texture uses an RGBA8 fallback. Sweet Memories (`512ea`) is used to check that map-defined sabers and trails keep priority.

The Quest formats follow CustomModels' source. Two `.whacker`, two `.cyoob` and two `.box` files from the community convert and draw in Chrome's WebGPU with no failed shader translations. One `.cyoob`'s debris uses a Poiyomi shader with 21 samplers, more than WebGPU's 16, so that mesh is skipped while the debris' particles still draw. No `.qsaber`, `.qbloq` or `.qwall` file has been tested.
