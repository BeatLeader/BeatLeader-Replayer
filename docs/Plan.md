# BeatSaber-Rust-Replays — plan

A Beat Saber replay viewer written in Rust, compiled to WebAssembly, rendering with WebGPU. It is a rewrite of
BeatSaber-Web-Replays (A-Frame + a three.js r95 fork) aimed at the load that breaks the JS player: modded maps
(Chroma, Noodle Extensions) with thousands of animated objects.

## Why (measured 2026-11-07, docs/EnvPortOpenItems.md PERF-CPU-SURVEY-2 in the converter repo)

The JS player is main-thread bound on every map measured: median 15.9 ms per frame on a Ryzen 7 5800H, the worst
Noodle maps 95-220 ms (gaga noodle, billie noodle under 5 fps). The time goes to per-frame recomputation in app
code (30-50 % on the worst maps) and three.js per-draw bookkeeping (about 40 %); the WebGL calls themselves are
3-7 %. Billie noodle also needs 79 ms per frame of GPU-process CPU for 10 525 draws, of which 9 600 are 4 800
identical Noodle geometry cubes drawn twice.

**Budget:** under 4 ms of main-thread CPU per frame on the worst catalog maps on that machine, and a draw count
that scales with the number of distinct pipelines and materials, not with the number of objects.

## Sources (clean room)

- The game: decompiled code (converter repo docs/decompiled, the bench50 decompiles), shader dumps
  (docs/shaderdump), the exporter's asset dumps.
- The mods: Heck, Chroma, NoodleExtensions (converter repo Heck/ submodule), CustomJSONData.
- The JS player's environment-port tree (converter repo BeatSaber-Web-Replays, branch environments-export, with
  its uncommitted work): our own clean-room port, verified frame by frame against the PC game. Its comments carry
  the game facts; its docs (converter repo docs/EnvPort*.md) and the memory notes record why.
- BeatSaber-Web-Replays origin/master: replay, map and song streaming (commit 30b2ed0 and later).
- Never the other web viewer in the converter repo (the folder named in the converter repo's
  docs/EnvPortProgress.md rules): not as code, not named in code or comments.

## Architecture

```
web/            page shell: UI, audio (Web Audio + the streamed-song worklet), streaming fetches, frame loop
crates/
  bsr-format    data formats: streaming zip, BSOR (streaming), info.dat + difficulty v2/v3/v4 (+ customData),
                environment pack (.bsenv) reader
  bsr-game      Beat Saber logic, no GPU: song clock, spawning and movement, replay playback, lights (v2/v3),
                Chroma, Noodle/Heck tracks, particles, effects. Writes frame state into flat arrays.
  bsr-engine    wgpu renderer: passes, pipelines per shader family, storage buffers, instancing, render bundles
  bsr-web       wasm-bindgen entry (Player): canvas surface, byte feeds for streaming, one call per frame
  bsr-native    headless native renderer (D3D12): PNG shots for tests and comparisons with game captures
  bsr-envpack   offline CLI: the exporter's environment outputs (GLB + JSON sidecars + textures) -> .bsenv
```

### Frame

1. The page reads the audio clock and calls `player.frame(songTime)` once.
2. bsr-game advances to that time and writes what changed into persistent arrays (object transforms, light
   colors, instance data) with dirty ranges. Seek-pure where the game is (state = f(time)); incremental with
   checkpoints where the game is stateful (particles, physics-like effects).
3. bsr-engine uploads the dirty ranges (one `writeBuffer` per buffer per frame) and encodes the passes. Static
   draws replay recorded render bundles; dynamic objects are instanced draws.

### GPU data model

- **Transforms:** one storage buffer of world matrices for every environment node and every dynamic object.
  Animated environment objects (Chroma environment enhancement, Noodle parenting) only change their slot, so
  their draws can stay in a recorded bundle.
- **Light colors:** one storage buffer indexed by light slot (LightWithId slots, Chroma per-id). Light events
  write colors there; materials read their slot. No per-material uniform writes for lights.
- **Materials:** one WGSL module per game shader, keyword variants as pipeline constants; parameters in one
  storage buffer per shader family (array of structs), textures in per-material bind groups.
- **Instances:** draws carry `first_instance` into an instance buffer {transform, material, light slot, ...}.
  Identical objects (notes, walls, Noodle geometry, repeated environment props) become one instanced draw.
- **Bind groups:** 0 = frame/pass (camera, time, fog/bloom globals, light table, global textures),
  1 = material textures, 2 = per-family storage (materials, instances, transforms).

### Passes (from the game, as ported in the JS player)

Bloom pre-pass (wide 130x130 fov camera into a 512x512 linear R11G11B10 buffer, fog + light lines), mirror
pre-pass and mirror render, soft-depth pass, main opaque, transparent and late (grab-queue) passes, MainEffect
screen bloom pyramid and composite, encode to the 8-bit sRGB frame. Depth = reversed-Z depth32float like the
game's D3D11 target. MSAA 4x on desktop.

### Loading

- **Environments:** `.bsenv` packs built offline from the exporter outputs: vertex and index buffers in the
  engine's layout, textures with their mips ready to upload, node table, material table, light-id tables and the
  component data the game logic needs. One fetch, no parsing beyond section headers.
- **Maps and replays stream:** the page feeds fetched chunks into wasm as they arrive (`push_map_bytes`,
  `push_replay_bytes`). The zip reader inflates entries as each completes; the BSOR decoder exposes frames as
  they arrive. Playback starts once the info, the played difficulty and the first replay frames are in.
- **Song audio streams** through the streamed-song AudioWorklet (ported from origin/master); audio decoding stays
  in the browser.

## Milestones

| # | Content | Done when |
|---|---------|-----------|
| M0 | Workspace, wgpu device on web (WebGPU) and native (D3D12), frame loop, dev server, probe | triangle on both paths (2026-11-07) |
| M1 | bsr-format: streaming zip, streaming BSOR, info + difficulty v2/v3/v4 with customData | all 129 catalog maps and replays parse; streaming = whole-file results |
| M2 | bsr-envpack + static environment render (geometry, textures, unlit/SimpleLit) | all 47 envs load and render at the normal-viewing camera |
| M3 | Song clock + audio, notes/bombs/walls/arcs/chains spawn and motion, sabers from the replay, minimal UI | a vanilla replay plays end to end, streaming |
| M4 | Lighting: v2/v3 events, light materials (neon tubes, pre-pass lines, lasers, rings), light-id tables | vanilla lightshows |
| M5 | Post: bloom pre-pass and fog, screen bloom, mirrors, soft depth, MSAA, reversed-Z | vanilla pcref comparisons near the JS player |
| M6 | Chroma | catalog Chroma replays |
| M7 | Noodle Extensions / Heck | catalog Noodle replays, worst maps under budget |
| M8 | Particles, effects, remaining shaders, BTS timeline | all catalog replays |
| M9 | Parity tables against game captures; UI parity with the JS player | table at or below the JS player's |

Every milestone records frame CPU on the catalog's worst maps.

## Rules

- Clean-room port (Sources above). Comments carry the game fact a line implements, like the JS port.
- Native tests with `cargo test`; web builds with `wasm-pack build crates/bsr-web --target web --out-dir
  ../../site/src/app/pkg --release`; dev server `python tools/serve.py` (port 3020); browser probe `node tools/probe.js`.
- Nothing in this project touches the JS player's tree, the harness's game install, or the dev servers on
  3003-3005 / 3013.
