# Custom sabers

Choose **Settings → Sabers → Upload saber** and pick a SaberFactory `.saber`, a CustomModels `.whacker` or a legacy Quest `.qsaber`. The hands switch when the converted saber is ready. The enable switch returns to the saved selection or the default sabers. The original file stays in this browser across replay changes and reloads and is converted again on each load, so converter updates apply to it. If storage is unavailable, it works until the page closes.

Conversion runs locally in a worker; the file is never uploaded. The replay and audio keep running while a replacement loads. If it fails, the previous selection stays visible and the UI shows the error. Files are limited to 64 MiB. A bundle, or the bundle inside a `.whacker`, is limited to 256 MiB after decompression.

## What takes priority

Vivify assignments take priority for each hand at the current song time. This includes additive models and hidden models. The uploaded model returns when the map returns to the default saber. Trails follow the same rule separately. Saber models do not affect scoring, collisions or recorded poses.

Uploaded sabers replace ReeSabers hand models while one is drawn; if loading fails, the ReeSabers hand models stay. Other ReeSabers objects keep their settings. Disabling uploads restores the selected hand setup. Width, offset, smoothing and visibility still apply. Materials that opt into custom colors follow the current saber colors; neutral hilt and detail materials keep their authored colors.

## Formats

The importer uses Vivify's Unity bundle reader and DXBC/GLES-to-WGSL converter. The file contents decide the format; the extensions are only a picker filter. Shaders are never chosen by saber name.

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

## Limitations

Scripts, MonoBehaviour methods and UnityEvents never run. Video players, force fields and colliders are disabled. Serialized cameras, reflection probes and visual animations use the existing runtime, including cameras that generate trail textures outside the hands. Effects driven by scripts can look different or be absent.

Uploaded prefabs draw in the main view, the side views and the compositor; like map Vivify prefabs, they are not drawn in the floor mirror. Music-reactive AudioLink inputs are not independently fed to uploaded saber shaders.

Some Unity shaders cannot translate or exceed a browser GPU's limits. Those passes are reported and skipped. If a hand the saber replaces has no drawable model, loading fails and keeps the previous selection. WebGPU browsers are the main target. The converter and player APIs can also be used natively, but there is no native saber file picker.

## Configuration and compositor

These are ordinary ReplayX settings, so they also work in JSON configuration files and `replayx:settings` / `replayx:configure` packets:

```js
viewer.contentWindow.postMessage({
  type: 'replayx:settings',
  version: 1,
  requestId: 'sabers',
  settings: {
    customSaberEnabled: true,
    customSaberUrl: 'https://assets.example.com/tournament.saber'
  }
}, '*');
```

`customSaberEnabled` defaults to `false`. `customSaberUrl` defaults to `""`, which uses this origin's locally uploaded selection. A nonempty URL loads that bundle instead. Relative URLs resolve against the viewer page, and remote hosts must permit browser CORS. HTTP, HTTPS and blob URLs are accepted. To return to the uploaded file, clear `customSaberUrl`. To use defaults, set `customSaberEnabled: false`.

Set a saber URL in global settings for a shared default, or in a player's settings for an individual choice. The same resolved URL is fetched and converted once per page. All cameras for that player use the selected model. Local uploads are scoped to browser origin and storage policy; hosted files work across separate viewer pages when CORS permits.

A settings reply confirms acceptance, not completion of the saber load. Read `state.sabers` in the single viewer or `state.players[].sabers` in the compositor for `{status, name, author, url, error}`. Status is `default`, `converting`, `loading`, `active` or `error`; a failed replacement can keep status `active` with an error because the previous model is still in use. For GPU details, call `player.saber_report()` in the developer console.

For a compositor player, send the same `replayx:settings` packet with `playerId: 'red'`. It merges those keys into that player's settings without changing membership, reloading the replay or restarting audio. Omit `playerId` for a shared default. The parent overlay can expose its own file picker later and supply a hosted or same-origin blob URL.

## Testing original files

The native example converts the original files and validates every resulting pack section:

```sh
cargo run --release -p bsr-vivify --example saber -- /tmp/saber-packs \
  ../chroviewer/public/sabers/source/*.saber \
  ../chroviewer/public/sabers/source/CubeCommunityV1
```

The browser test uploads the original files, loads the captured TA replay and its map, and checks draws and changed pixels. It also checks failed replacements, default switching, saved selections, live settings, separate player sabers and map-defined Vivify assignments.

```sh
python3 tools/serve.py --port 3020
PUPPETEER_MODULE=/path/to/puppeteer-core \
CHROME_PATH=/path/to/chrome \
node tools/custom-saber-browser-tests.mjs http://127.0.0.1:3020/ \
  ../chroviewer/public/sabers/source
```

Screenshots and JSON reports go to `/tmp/replayx-saber-browser` (override with `SABER_TEST_OUTPUT`). The original bundles are not copied into this repository.

The tested files are `BeatKhana.saber`, `CG5 Saber-Trail.saber`, `CubeCommunityNew.saber`, `CubeCommunityV1`, `EUC.saber`, `SC Saber CC.saber`, `SC Saber.saber` and `SpiderSliderSticks.saber`. All eight produce visible WebGPU draws with no failed shader conversions. `CubeCommunityV1` is an older extensionless bundle; its render texture uses an RGBA8 fallback. Sweet Memories (`512ea`) is used to check that map-defined sabers and trails keep priority.

The `.whacker` and `.qsaber` support follows CustomModels' source. No original Quest file has been tested yet. Only a synthetic legacy `.whacker` wrapping a PC bundle has been tested.