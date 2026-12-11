# Native apps: Windows first, then macOS / iOS / iPadOS

Design of 2026-11-20 (worker Native 1, item 1; nothing in it is built yet). The user's request of 11-20: native apps for
all platforms, Windows first, then macOS / iOS / iPadOS universal apps. The user's decision: the UI is **egui**, chosen
over Bevy and over a WebView on top of the native engine. We keep our own window, frame loop and renderer, and egui
draws its panels on top. **The web UI stays the spec**: every screen the app gets behaves as the page's does, unless a
section below names a deviation. Windows comes first; the Apple apps follow later on the user's MacBook (section 4).

**The name** (12-10, the user's decision): the app is **Beat Saber Replayer** (it was BeatLeader Replays). The ids
that something else stores or matches keep the old spelling: the link scheme beatleader-replays (the website, the
OAuth redirect), the OAuth client id beatleader-replays, com.beatleader.replay, the data folders (BeatLeader\Replays,
beatleader-replays), the Windows ProgIDs and their BeatLeaderReplays marker, the Linux entry's
X-BeatLeader-Replays-Registered marker (so a test build's registration is still taken as ours), the instance mutex and
pipe, the MPRIS bus name, and the iOS Xcode project, target and PRODUCT_NAME (the TestFlight upload script names them).
The Windows login moved to the credential "Beat Saber Replayer/login": a test build's login stays behind.

Sources read for this design: bsr-web lib.rs / viewer.rs, bsr-native and bsr-shot main.rs, bsr-engine gpu.rs /
renderer.rs, the web shell (main.js, loader.js, song.js, hitsounds.js, net.js, vivify.js, vivify-worker.js, settings.js,
query.js, maps-folder.js, preview-ui.js and the headers of the other modules), docs/Progress.md (Audio 1, Hitsound 1-3,
Load 1-2, Vivify 2, Limits 1, Start 1, Small 3, Preview 2), crates.io's metadata of the planned crates, docs.rs
(egui-wgpu 0.37.0's renderer source, winit 0.30.13's WindowAttributes).

## 0. Decisions (asked 11-20; taken the same day)

Taken by the coordinator / the user on 11-20, after the checkpoint:
- **Toolchain:** option a. The workspace moves to a current stable (>= 1.95), done by the coordinator after Vivify 27.
  Until then everything builds on 1.93.1, and egui waits for the switch. The app's services that build on 1.93.1
  (winit, cpal, lewton, ureq, notify: each crate's declared rust-version checked first) come before it; the window is
  driven by command-line arguments and keys until egui arrives.
- **The bsr-player move:** go, first, with bsr-web a thin wrapper with exactly the same JS API (1.4).
- **Comparisons (6.2):** the app vs the page in held mode, and the app windowed vs offscreen. No bsr-shot comparison,
  no bsr-shot changes.
- **Vivify's repository natively:** the page's order (2.4): the repository only when the mirror holds none of the
  map's bundles, never first.
- **Fonts:** Segoe UI at run time on Windows; the Apple side in 3.3.

The questions as they were asked:

1. **The Rust toolchain (blocking).** The first egui releases on wgpu ^30 are egui / egui-wgpu / egui-winit 0.36.0
   (0.36.2 and 0.37.0 too), and crates.io lists all of them with rust-version **1.95**. egui-wgpu 0.35.0 (rust 1.92) is
   on wgpu ^29. The workspace pins **1.93.1** (rust-toolchain.toml), and cargo refuses to build a package whose
   rust-version is newer than the compiler. Only 1.93.1 and the machine default (1.84.1) are installed. The options:
   - a. **(recommended)** Move the workspace pin to a current stable release (at least 1.95) for every crate. One
     toolchain stays the rule, and the Apple targets come from the same toolchain later. Cost: a cold rebuild of every
     target dir; an identity run (M9 + Vivify pairs, Chrome held frames, wasm sizes); a rustup download from
     static.rust-lang.org, a host not on my list. Rust has no fast-math, so renders should come out bit-identical, but
     that needs checking, not assuming.
   - b. bsr-app in its own Cargo workspace, with its own rust-toolchain.toml, Cargo.lock and target dir, path-depending
     on the shared crates. The main workspace and its lock stay untouched. Cost: two locks to keep on the same wgpu /
     naga / serde, and the shared crates compiled by two compilers.
   - c. Stay on 1.93.1: egui 0.35 + egui-winit 0.35 (winit ^0.30.13) with our own egui painter on wgpu 30 (egui-wgpu's
     renderer is ~1k lines; ours would be ~400: buffers, textures from egui's TexturesDelta, one pipeline, scissors),
     until the pin moves, then switch to egui-wgpu. We would stay on an old egui until then.
2. **The bsr-web move** (section 1.4): bsr-web's platform-neutral code moves into a new crate, scheduled by the
   coordinator at a clean point as the first part of item 2.
3. **The proof's bsr-shot comparison** (section 6.2): the app and bsr-shot share the engine but not the per-frame
   inputs. Identical images need the app to take bsr-shot's capture inputs; how to do that is the coordinator's choice.
4. (Not blocking.) Fonts: the system's Segoe UI loaded at run time, never shipped (my default), or a bundled OFL font
   for both platforms (section 3.3).

## 1. Crate layout

### 1.1 What exists

- **bsr-web** is the page's player. Its dependencies are wasm32-only and lib.rs starts with
  `#![cfg(target_arch = "wasm32")]`, so natively the crate compiles to nothing. lib.rs has 3,244 lines: `Player` with 130
  methods, plus 2 free functions (`msdf_alpha`, `map_environment`). viewer.rs has 486 lines (the viewer's colors, trail
  styles, debug views, headset mesh) and no wasm code.
- **bsr-native and bsr-shot** are native and headless. Each sets up its own Level / Game / Renderer from files, not the
  page's Player: the device from `Gpu::with_limits(gpu::instance(), None, ..)`, the Renderer at Rgba8UnormSrgb, a render
  into an offscreen texture, a readback. bsr-shot decodes the song with lewton (spectrogram, AudioLink). None of the
  page's session logic runs there: streaming, setup slices, the preview, settings, relighting, the Vivify load, Cinema.
- So the app needs **the page's Player**, not bsr-native's code.

### 1.2 What in bsr-web is platform-neutral

Almost everything is neutral (the groups below). Only a few lines are web-only.

| Group | bsr-web `Player` methods (all neutral) |
|---|---|
| Loading | replay_head / tail / custom_data / last_frame / frames / frames_done / whole; map_info / map_file / map_files_done / map_zip_push / map_zip_end / map_reset / map_ready / environment; song_bytes / song_done / song_restart / take_song; env_stream_begin / env_push / env_stream_end / step_env / load_env; load_objects |
| Sessions | start, setup_step (stages Map, Preview, Level, Objects, Debris, Lights), load_replay, reset, status, replay_status; flush_frames, the light show in slices (advance_lights / step_lights / attach_lights, relight), set_start_jump / set_jump / jump_info, apply_effects_filter, apply_chroma |
| The preview | start_preview, set_preview_pass_through, preview_mode, map_difficulties, set_played, map_bookmarks, bpm_regions, set_environment_only |
| Settings applied | set_view, set_colors (viewer.rs), set_switches, set_note_style, set_game_trail, set_game_options, set_anti_aliasing, set_effects_filter, set_chroma, set_env_parts, set_side_view(_fullscreen), set_trail_style, set_debug_views, set_headset_model, set_comparison, set_capture_freeze, set_draw_bundles, set_camera_mode / set_fpv / set_free_camera / snap_camera, set_hud_atlas / set_hud, set_hit_score_quads |
| The player API the page reads | frame (minus the surface), frame_time, replay_fps, camera_state / camera_pose, object_span, time_to_beat / beat_to_time, timeline, score_hud, hit_scores, cut_sounds / cut_sound_envelopes / hit_times, spectrum, floor_type, has_eye_tracking / has_tricks, map_cover(_name) / map_extra_file / map_settings / map_chroma_capability / map_cinema_capability, video_screen / set_video_cover, set_song_length, set_song_pcm / append_song_pcm / audio_link_*, vivify_request / begin / step / controlled / report / video_frames / video_clip(_type), set_cinema_screen / env / brightness / video_ready / still_shown, cinema_still_ready / env_status, load_profile, set_profile / frame_profile, adapter_info, device_limits, max_texture_size, gpu_status, resize (its size part) |

The **web-only parts** stay in bsr-web:
- `create`: the canvas surface, the uncaptured-error listener on the GPUDevice (`bsr_device_errors`), the format choice
  incl. `firefox_windows`;
- the surface part of `frame` (get_current_texture / present) and of `resize` (surface.configure);
- the handovers of JS objects:
  - `gpu_device` and `cinema_gpu_device` (the GPUDevice);
  - `cinema_video_texture` and `vivify_video_texture` (a GPUTexture);
  - `set_cinema_still` and `vivify_video_frame` (copyExternalImageToTexture: `copy_external_image`);
- `heap::GrowingAlloc` (wasm memory.grow), `install_panic_hook` (`__bsrPanic`).

The **platform calls inside the neutral code** get injected:
- `Clock` (performance.now): the setup slices, the Vivify / AudioLink budgets, the first-person smoothing's `now`;
- `particle_seed` (Math.random);
- `web_sys::console` (Vivify's limit warnings, device messages);
- `JsValue` as the error type (22 methods return `Result<_, JsValue>`).

### 1.3 The layout

```
bsr-format  bsr-game  bsr-pack  bsr-engine (+ its `vivify` converter feature natively)
        \       |        |       /
              bsr-player  (new, platform-neutral: the page's Player, moved from bsr-web)
             /          \
   bsr-web (wasm wrapper)   bsr-app (new, the native app)  <-  bsr-shell (new, pure ports of web JS logic)
```

- **crates/bsr-player** (new, neutral): the `Player` core, i.e. everything in 1.2 but the web-only parts, moved from
  bsr-web with these changes:
  - errors: `Result<T, bsr_player::Error>` (a String newtype; each wrapper maps it);
  - `Hooks { now_ms, random, warn }` given at creation: the page passes performance.now / Math.random / console.warn,
    the app an Instant, a seeded xorshift and its log;
  - the frame split into `prepare(time) -> bool` (false = hold: keep the last frame while an environment loads or
    Vivify holds) and `render(&TextureView, width, height, time)`. The wrapper acquires and presents between them, so
    the order stays bsr-web's: no surface texture is taken in a held frame;
  - `gpu()` / `renderer_mut()` for the wrappers' platform parts (the GPU texture handovers, native video later).
  - The JSON strings and `Vec<f32>` stay the API. The page's calls don't change, and the app makes the same calls;
    typed accessors come later where they pay.
  - viewer.rs moves with it.
  - Dependencies: bsr-web's minus wasm-bindgen / js-sys / web-sys / console_error_panic_hook; wgpu per target as
    bsr-engine declares it.
- **crates/bsr-web** (the wasm wrapper): `#[wasm_bindgen] struct Player { core, surface, config }`.
  - It keeps `create`, the surface part of `frame` and `resize`, the 7 web-only methods, the heap and the panic hook.
  - Every other method is a one-line delegation with the same name, arguments and JSON, emitted by one macro that
    writes the `#[wasm_bindgen] impl` block (an attribute macro can't see methods generated inside its block).
  - The page's JS doesn't change.
- **crates/bsr-shell** (new, neutral, no GPU): Rust ports of the web shell's logic the app needs. They are written so the
  page could call them later through bsr-web exports, but the web shell stays JS where JS is fine (the user, 11-10):
  - query.rs (query.js: loadOf, parseReplayQuery, parseMapQuery, previewQuery, pickDifficulty, normalizeDifficulty,
    parsePlaylistId);
  - settings.rs (settings.js: the defaults, GAME_SETTINGS, UNITS, REMOVED, the layers) and settings_apply.rs (which
    setter each key calls: viewer.js, gameplay.js, colors.js, notes.js, camera.js);
  - sources.rs (loader.js / net.js: the URL forms and the fallback order, as data plus a state machine over an abstract
    fetch);
  - hitplan.rs (hitsounds.js: `draw`, `Picker`, the pitch, the sets, the plan's rules, `missCurve`);
  - songclock.rs (song.js's clock rules over an abstract voice);
  - camera.rs (camera.js's free camera and keys);
  - later: hud.rs, hit_scores.rs, tmp_text.rs, hsv.rs (hud.js, hit-scores.js, tmp-text.js, hsv-config.js), cinema.rs
    (cinema.js's config and sync).
  - **One spec, two languages.** The JS stays the reference, and each Rust port runs the JS suite's own cases. Two
    small tools changes, the coordinator's: tools/query-tests.mjs's cases into a JSON fixture that both suites read;
    the settings defaults compared by a node script against the app's `--dump-settings`.
  - **Built (Native 1, 11-20):** query.rs (tests/query.rs = query-tests.mjs's cases, ported), sources.rs and
    hitplan.rs (tests/fixtures.rs against tests/fixtures/js.json, which tools/shell-fixtures.mjs computes from
    site/src/app/net.js and site/src/app/hitsounds.js's own code; `--check` tells when the JS changed). Next: settings.rs /
    settings_apply.rs, songclock.rs, camera.rs (Native 2).
  - **Built (Native 2, 11-20):** json.rs (JSON as JavaScript holds it: ordered keys with array indices first, exact
    number parsing, JSON.stringify's text, parseFloat / parseInt / toFixed / ToUint32), settings.rs, settings_apply.rs,
    songclock.rs, camera.rs. tests/shell.rs runs them against tests/fixtures/js-shell.json, which
    tools/shell-fixtures.mjs now also writes by running the page's own modules in node against stand-ins (an inert DOM
    whose elements record their listeners, a recording Player, a localStorage, an AudioContext and performance.now the
    scripts set): settings.js's defaults / GAME_SETTINGS / 15 stored configs / the layers / imports / num; every
    setting key's change (and back) through Cameras, GameView, Colors, ViewerSwitches and NoteStyle as main.js builds
    them, the player calls compared exactly; camera.js's keys, drags, touches and updates; song.js's clock in three
    scripts (no song, the copy alone, the element and the copy).
    - settings_apply.rs: each change yields `Call`s in the page's listener order; the player's are bsr-player's
      methods with the page's arguments (numbers as JavaScript numbers, converted at the call as wasm-bindgen
      converts them), the shell's are actions (pitch compensation, the hit sounds' volume / plan / sound, the song
      volume, the map request's Apply, the Environment setting, the hot reload). A jump setting applies last (the
      page's 120 ms timer).
    - songclock.rs: song.js's clock fields and arithmetic in its order, over an abstract context clock (natively the
      mixer's rendered frames while running, at the instants the device plays them). The element's role is the
      stretched voice (WSOLA at max(speed, threshold), started at once), the copy's the resampled voice (started
      BUFFER_START_AHEAD ahead); the mixer starts both at their context time to the sample and a late start skips ahead
      by its lateness, so the clock's line holds. Not ported (not needed: the voice is ours): the element's sync
      (syncToMedia, the learned lead, the capture measurements), its seek / start lags, the Ogg seek reload,
      renewBufferVoice, the Safari / Firefox paths, MAX_COPY_DURATION.
- **crates/bsr-app** (new, the native app): the platform services (section 2), the egui layer (section 3), and the
  loader and frame loop. They drive bsr-player the way main.js / loader.js drive the page's Player. Windows-only code
  lives only in `src/platform/windows/` (section 4.1).
- bsr-native and bsr-shot are unchanged. They stay the headless references.

### 1.4 The move (the first part of item 2, at the coordinator's clean point)

1. Snapshot bsr-web, the workspace Cargo.toml and Cargo.lock (scratch `ws-start`).
2. Create crates/bsr-player:
   - lib.rs = bsr-web lib.rs minus the web-only parts, with mechanical edits: `JsValue::from_str` / `js_err` →
     `Error`; `Clock` → `hooks.now_ms`; `js_sys::Math::random` → `hooks.random`; `web_sys::console::warn_1` →
     `hooks.warn`;
   - viewer.rs moved unchanged;
   - CRLF kept for lib.rs (bsr-web lib.rs is CRLF); new files LF.
3. Rewrite bsr-web lib.rs as the wrapper (CRLF kept) and add bsr-player to its Cargo.toml. Add bsr-player, bsr-shell
   and bsr-app to the workspace members (one line in the shared Cargo.toml).
4. Check, on the tree with only the move:
   - `cargo check --release --target wasm32-unknown-unknown -p bsr-web`, and a wasm-pack build: site\src\app\pkg's size moves a
     few KB at most, and the JS bindings are the same (a `diff` of bsr_web.d.ts);
   - the five-crate tests (bsr-player replaces bsr-web in that list), bsr-engine with and without `--features vivify`,
     and a new native test: `load_replay` of a catalog pair through bsr-player into an offscreen texture;
   - Chrome held frames, start vs moved, 0 px expected: bigmirror, bts, gaga, daftpunk Chroma, one Vivify map, one
     preview (?id=);
   - the node suites (no JS changes; `node --check` anyway).
- **Not taken:** making bsr-web dual-target with `cfg_attr(target_arch = "wasm32", wasm_bindgen)`. The diff would be
  smaller, but JsValue's functions panic natively, so the error type changes anyway. The web-only code would then sit
  in the neutral file under cfgs, and the app would depend on a crate named "web".
- **Size:** ~3.0k lines move and ~0.6k wrapper lines are new. Other workers hold their bsr-web lib.rs edits during the
  move (Vivify 27 today), and their later hunks land in bsr-player lib.rs.

## 2. Platform services (bsr-app `src/platform/`)

### 2.1 Window, surface, frame loop, present mode, DPI

- **Window**: winit 0.30.13 (`ApplicationHandler`), one window. Automated runs get switches:
  - `--no-activate`: `WindowAttributes::with_active(false)`. On Windows the window shows without activation; winit
    documents the switch as unsupported on iOS, where it doesn't matter.
  - `--hidden`: `with_visible(false)`.
  - `--offscreen`: no window at all. The same frame code renders into a texture; the proofs use this mode.
- **Surface and device**: a wgpu instance with DX12 first, and if no DX12 adapter is compatible, a second instance with
  Vulkan. The app builds the instance itself; bsr-engine's `gpu::instance()` stays DX12-only for bsr-shot. Then
  `Gpu::with_limits(instance, Some(&surface), Adapter)` as the page (the adapter's limits; `--default-limits` as
  bsr-shot). Metal on Apple: section 4.1. FXC compiles the shaders (wgpu's default: no DLL to ship). DXC compiles faster
  but means shipping dxcompiler.dll, so it's an option for later.
- **Formats**: the swapchain is Bgra8Unorm with view_formats [Bgra8UnormSrgb]. That's what Chrome gives the page on
  Windows (caps.formats[0] = bgra8unorm, which bsr-web renders through as its sRGB view), so the engine runs as
  `Renderer::new(.., Bgra8UnormSrgb)`. bsr-shot's Rgba8UnormSrgb gives the same bytes in another channel order. The
  alpha mode is Opaque, because the frame's alpha is the bloom mask.
- **The app's scene texture**: the engine renders into an app-owned texture (Bgra8UnormSrgb with a Bgra8Unorm view
  format; RENDER_ATTACHMENT | TEXTURE_BINDING | COPY_SRC) at the render size, and a blit pass draws it into the
  swapchain image. Why:
  - a swapchain image holds nothing from the last frame, but the page's canvas keeps its last frame while the engine
    holds (an environment loading, Vivify's pipeline hold), so the app draws the kept scene texture again;
  - the resolution scale (setting `pixelRatio`) renders at another size, and the blit scales it (bilinear on the
    encoded bytes, as a browser scales a canvas);
  - the glass blur (later) and the proofs' readback read it.
  - Cost: one full-screen pass (at 4K, ~33 MB read and written). At scale 1 it's a 1:1 copy of the bytes.
- **Frame loop**:
  - `ControlFlow::Poll` with a `request_redraw` after each frame while a session plays, loads or animates (the page
    draws every animation frame).
  - `ControlFlow::Wait` when nothing changes: paused, no input, nothing loading, no UI animation. An idle app draws
    nothing. That's a deviation from the page, for power only: the scene is seek-pure, so the frame drawn after the next
    event is the same one.
  - Each frame:
    1. drain the channels (network, decode, Vivify, watcher) and feed the player as loader.js does;
    2. run the page's budgets: setup_step(10 ms), step_env(3), vivify_step(8 ms);
    3. read the song time (2.2) and add soundDelay;
    4. `prepare`, then `render` into the scene texture;
    5. blit, egui, present.
- **Present mode**: Fifo (vsync, the page's rAF pacing), `desired_maximum_frame_latency` 2 (the page's config).
  Mailbox / Immediate can come later as a setting.
- **DPI**: the render size is the window's physical size × pixelRatio. That's fitCanvas's CSS px × devicePixelRatio ×
  pixelRatio, since winit gives physical pixels. It's clamped to max_texture_dimension_2d. egui's pixels_per_point is
  the window's scale factor (1.5 on the user's display) × a UI scale setting, which takes the browser zoom's place.
  ScaleFactorChanged / Resized reconfigure the swapchain and the scene texture.
- **Fullscreen**: borderless (the F key and the bar's button). The side views' fullscreen stays the engine's. The
  window's size, position and maximized state go in the state file (2.6).

### 2.2 Audio: output, decoding, the song clock

- **Output**: cpal 0.18: WASAPI shared mode on Windows, CoreAudio on Apple, PulseAudio on Linux (ALSA without a
  server). The default device, f32 samples (asked for when the device's default is another format but f32 is offered),
  the device's own rate and channels (usually 48 kHz). With `--audio null`, a timer-paced thread stands in for the
  device (no device is opened) and the mix goes to a WAV (`--mix-out`). Every automated run and every proof uses it, so
  nothing reaches the speakers.
- **Decoding**: lewton (already in the lock, via bsr-shot) for Ogg Vorbis: every .egg / .ogg song, including the map
  mirror's `song` file. The AAC copy (song-aac) exists for Safari, so the app never asks for it. The decode runs on its
  own thread, start to end, and publishes prefixes. A start or seek past the decoded part waits for it, as the page
  gates its start on the song "decoded past the start". The decode time per song length gets measured in item 3. Other
  formats only if a map needs them (symphonia, MPL-2.0).
- **Mixer**: one mixer on the audio thread: the song voice, the hit sounds, a master gain.
  - The song voice reads the decoded PCM (usually 44.1 kHz) at a position in song frames. A windowed-sinc resampler (our
    own code) converts it to the device rate.
  - Speed follows the page's two voices:
    - pitch compensation on and speed ≥ `pitchCompensationTreshold` (0.1): time-stretched at the speed, pitch kept.
      That's the <audio> element at playbackRate max(speed, threshold) with preservesPitch. Chrome stretches with WSOLA,
      so ours is a WSOLA too (our own code);
    - below the threshold, or with pitch compensation off: resampled at the speed, so the pitch moves (the decoded
      copy's voice);
    - speed 0: silence, and the clock stops.
  - Gains: song = `volume` (default 0.3); hits = `hitSoundVolume` × 0.3 × the sound's multiplier × its level
    (hitsounds.js).
- **The clock**: song.js's rules, natively:

  | song.js / main.js | the app |
  |---|---|
  | start(t): the voice plays from t, and the clock's line starts there | the mixer starts the voice at t at its next buffer. The line is the song position at a buffer's first frame, that frame's playback instant (cpal's OutputCallbackInfo timestamp, so the output latency is included) and the speed |
  | currentTime(): the context clock, carried by the frame time between render quanta (MAX_CLOCK_LEAD 0.1) | song_time(now) = position + (now − playback instant) × speed, from the newest buffer record (a lock-free record the callback publishes), at most one buffer past what is rendered, monotonic within a play segment |
  | pause: the context suspends and the time stops exactly; resume goes on | the mixer stops reading (silence) and the time holds exactly; resume goes on from the held position |
  | seek(t): playing restarts at t; paused, it applies at the resume (pendingSeek); main.js clamps to [0, duration] | the same |
  | setSpeed: the voice switches at the threshold, and the line is re-anchored at the switch | the same, at a buffer boundary |
  | a stalled copy (past its decoded data) holds the clock at the stall position | the same (silence until the decode is there) |
  | no song: a performance.now clock | an Instant clock with the same rules |
  | the scene at song time + soundDelay (main.js currentTime) | the same |
  | the element's sync (±5 ms AAC / ±16 ms Ogg), the learned lead, the Ogg seek reload, the Safari / Firefox constants | not needed: the voice is ours and exact by construction |

  - **Sync to the frame time**: each frame reads song_time at its start, as the page reads it at the animation frame.
    A later option is song_time(now + the presentation latency: the swapchain's frames in flight × the refresh period),
    so picture and sound coincide. The page doesn't do this, so milestone 1 doesn't either (the same rules). The proof
    measures what it would change.
  - A device change (headphones unplugged): on cpal's stream error the app opens the default device again and keeps
    the position.

### 2.3 Hit sounds; the spectrogram and AudioLink feed

- **The plan**: bsr-player's `cut_sounds()` / `cut_sound_envelopes()` / `hit_times(real)`, read as hitsounds.js reads
  them.
  - bsr-shell hitplan.rs ports hitsounds.js: `draw`, `Picker`, the pitch draw, the multipliers, the game clips' long /
    short sets, the bad-cut swap, the miss curve, realHitsounds' REAL_LEAD.
  - The main thread builds the plan into an immutable list and hands it to the mixer (an Arc swap). It's built again
    when the replay's deliveries grow (the page's 2 s refresh while frames stream) or a setting changes.
- **Scheduling**: the mixer starts each sound at the output frame where the song position crosses its start time:
  static mode t − hit / pitch × speed, realHitsounds the delivery − soundDelay with the hit REAL_LEAD after it. So every
  hit lands on its time to the sample. The page's own scheduling is exact on its context clock too (its kept deviation
  from master). Further rules:
  - envelope steps and the bad-cut swap happen at their song times + SWAP_LATENCY (real time);
  - a seek or a resume applies the page's reset rule: passed notes stay silent, within STATIC_WINDOW × speed they
    sound, and in the static mode the first late one per reset sounds;
  - a pause, a speed change or a voice switch re-plans, as the page's `under` / voice key does.
- **Clips**:
  - Click and the six community sounds (web/assets/sounds, 60 KB of Ogg) are embedded in the exe and decoded with
    lewton.
  - The game clips (`gameclips.<hash>.bssfx.gz`, data.js `sfx`, PCM16) are fetched and cached when Game is chosen, for
    the hits or the bad cuts.
  - A custom sound is picked as a file and stored as the page stores it (base64 in the settings' `hitSound` +
    `hitsoundName`), so the settings files stay interchangeable. Ogg only at first.
- **Levels**: hitsounds.js's SOUNDS `db` values, which give every sound the Click's loudness as Chrome and Firefox play
  them. Our resampler differs from the browsers' (Chrome's loses the hi-hat's top octave, 0.57 dB), so item 3 measures
  the app's own mix. The page's values stay unless that measurement says otherwise.
- **Spectrogram and AudioLink**: the decode's channel 0 at its own rate goes to `set_song_pcm(pcm, rate, true, right)`
  once the decode is whole. That's bsr-shot's input: bsr-game's Spectrogram resamples a rate other than 44.1 kHz
  itself. Before that, `append_song_pcm` gets the decoded prefixes (the page's streamed-copy path). The right channel is
  kept only when `audio_link_wanted()`. Held modes (?t=, ?bench) decode the song before the first frame (Small 3).

### 2.4 HTTP and the disk cache

- **Client**: ureq 3 (blocking) with native-tls: SChannel on Windows, Security.framework on Apple. No C build, and the
  OS's own certificates.
  - A pool of 4 network threads streams the responses in chunks over channels to the main thread (the page's
    `readChunks`).
  - Replay ranges go into `replay_frames`, zips into `map_zip_push`. Gzip packs are inflated on the network thread
    (flate2, as pack-worker.js) and go into `env_push`.
- **No dev proxy**: native requests have no CORS, so every request goes straight to its host. The User-Agent is generic
  (`BeatSaberReplayer/<version> (<os>)`).
- **The hosts and URL forms** are the page's (net.js, loader.js, vivify.js):
  - the API (`getApiUrl`: api.beatleader.com; .xyz / .net as a setting):
    - `/score/<id>?fallbackToRedirect=true`, `/map/hash/<hash>`, `/score/<context>/<playerID>/<hash>/<diff>/<mode>`;
    - `/leaderboard/<hash>/<diff>/<mode>`, `/leaderboard/<id>?page=&count=10`;
    - `/scores/all?sortBy=replaysWatched&order=desc&date_from=..&leaderboardContext=general&count=12`, the random
      score;
    - `/v2/playlist/<id>`, `/playlist/guid/<guid>`;
    - the login-only calls come with login (2.9).
  - replays (cdn.replays.beatleader.com, any .bsor link; Discord links through discord.beatleader.pro, `normalizeLink`):
    range requests as streamBSOR makes them (the head, 8192 bytes or the score's offsets; the tail from one frame early;
    the frames; the custom data), and the whole file when a range fails;
  - the map folder mirror (the score's mapFolderUrl): info.dat, `<Characteristic>/<Difficulty>.dat` (the mirror's
    names), `.lightshow.dat`, audiodata.dat, `song`;
  - zips:
    - r2cdn.beatsaver.com/`<hash>`.zip, then cdn.beatsaver.com/`<hash>`.zip, with api.beatsaver.com/maps/hash/`<hash>`'s
      downloadURL first for the current version;
    - cdn.songs.beatleader.xyz/`<hash>`.zip for non-40 hashes;
    - api.beatsaver.com/maps/id/`<key>` for keys;
  - the data CDN, cdn.envs.beatleader.com/`<content-hashed name>` (packs, objects, sfx):
    - the names are web/data.js's, read at build time (`include_str!` of its JSON), so the exe asks for exactly the
      files it was built with (the page's rule);
    - `--data-dir web` reads web\envs and web\objects.bsobj.gz locally instead (development);
  - Vivify:
    1. `<mapFolderUrl>bundle(Windows|Android)2021.vivify`;
    2. cdn.maps.beatleader.com/vivify/`<crc>`.vivify;
    3. repo.totalbs.dev/api/v1/bundles/`<crc>` → its downloadUrl, only when the mirror holds none of the map's bundles
       (the page's rule; the coordinator, 11-20: never first). Natively there's no CORS, so the step runs on any build
       (the page takes it on localhost only);
    4. the BeatSaver zip whole.
    That's vivify.js's order, including its rule that a map the mirror holds any bundle of skips steps 3-4;
  - images for the UI: covers, avatars, flags, the environment shots;
  - Cinema's ytproxy comes with the video round (2.8): single ids only, never a loop.
- **Disk cache**: %LOCALAPPDATA%\BeatLeader\Replays\cache on Windows, Library/Caches/`<bundle id>` on Apple.
  - Immutable entries stay until evicted: data CDN names (a content hash), maps by hash (folder files or the zip),
    Vivify bundles by CRC, replays by URL (the file put together from its ranges once every byte is in), images by URL.
  - Mutable API answers stay in memory for 5 minutes (the page's sessionStorage / leaderboard rule), never on disk.
  - Files are written to a temp name and renamed, so a crash leaves no half file. An index (size, last use) evicts the
    least recently used past a cap (a setting, 2 GB by default).
  - A cached item loads at disk speed: `replay_whole`, one `map_zip_push`, one `env_push` of the whole pack. Cached
    items play offline.

### 2.5 Local files: maps folders, watching, the game install

- **The game install** is found through, in order:
  - Steam: HKCU\Software\Valve\Steam `SteamPath` → steamapps\libraryfolders.vdf → app 620980 →
    steamapps\common\Beat Saber;
  - BSManager: %USERPROFILE%\BSManager\BSInstances\`<version>` (the user's installs are there);
  - the Oculus library;
  - else a folder pick.
  - The levels folders are `Beat Saber_Data\CustomLevels` and `CustomWIPLevels` under it. The picks maps-folder.js
    accepts carry over: the game folder, Beat Saber_Data, a levels folder, any folder of maps, one map's folder.
- **Listing**: as maps-folder.js (Info.dat v2 / v4, newest first, covers read lazily, the filter, the WIP switch). The
  replays' local lookup by hash is customlevels.js's: SongCore's hash = SHA-1 of Info.dat and the difficulty files in
  Info order, with a folder → hash cache in the state file.
- **Opening**: the files go from disk into map_info / map_file / map_files_done, and the song is decoded whole (the
  page's `loadLocal`). A local Vivify map's bundles are read from its folder, which the page can't do yet.
- **Hot reload**: notify 8 on the map's folder (ReadDirectoryChangesW on Windows, FSEvents on macOS, kqueue on iOS),
  with maps-folder.js's rules:
  - it watches the Info.dat and the played difficulty's files;
  - it waits for 400 ms of quiet;
  - the files must parse: a half-written save waits for the next event;
  - then the map loads again in place, keeping the song (playing or paused, not decoded again), the camera, the
    spectrogram and the environment (main.js newLoad `keepSong`).
  - When the watcher fails (a network drive), it polls every 1 s (each file's modified time and size), the page's
    fallback.
- **Drag and drop**: winit's DroppedFile (.bsor, .zip, a map folder) is the page's drop. The command line and file
  associations: section 6.1.

### 2.6 Settings storage

- **One JSON object**, the page's localStorage `settings` format: the same keys, defaults, UNITS, the REMOVED migration,
  and settings.js's import / export. It lives in %APPDATA%\BeatLeader\Replays\settings.json (Apple: Library/Application
  Support/`<bundle id>`/settings.json). A settings file exported from the page imports into the app, and the other way
  round. It's written atomically, at most every 0.5 s.
- **The other per-viewer state** goes in state.json beside it: the page's `bsr.*` keys (startTab, seekPrecision,
  mapsKind, startMapSource), the maps folders' paths (the page's IndexedDB handles), the window's placement.
- **Layers**: as settings.js composes them: the user's < the map's request (map-settings.js) < the page's parameters
  (`--game-settings` / the held modes apply GAME_SETTINGS, never saved).
- **Applying**: settings.js's listeners call the player's setters (viewer.js, gameplay.js, colors.js, notes.js,
  camera.js, hitsounds.js, song.js). bsr-shell settings_apply.rs ports that mapping. Milestone 1 ports the keys its
  panel shows plus the default of every key that reaches a setter, so the app draws what the page draws by default.

### 2.7 The Vivify conversion on a thread

- The flow:
  1. `vivify_request()`, as main.js reads it;
  2. the bundles on the network threads, in 2.4's order, a local folder's files first;
  3. a converter thread runs bsr-vivify's two steps, as the page's worker does: `convert::begin(windows, request, now)`,
     then `android_wanted()`; it fetches the Android bundle only when a program wants it, then `finish(android)` → the
     pack. It's in-process, through bsr-engine's `vivify` feature, as in bsr-shot / bsr-native; no second module;
  4. on the main thread, `vivify_begin(pack)`, then `vivify_step(8 ms)` per frame until it returns 2 (drawn). The replay
     waits for it, as main.js waits for `l.vivifyDone`.
- One conversion at a time; the thread's memory goes when it ends (the page's one worker per conversion).
- **The pipeline stall**: natively the pipelines compile synchronously. async_pipelines.rs is the browser's
  createRenderPipelineAsync, so vivify_step's and step_env's pipelines block the main thread (FXC). For a later engine
  round: a native async_pipelines (wgpu's Device is Send + Sync natively, so pipelines can be created on worker
  threads), and DXC as an option.

### 2.8 Cinema video natively (design only)

- **The page today**: cinema.js reads the map's config and plays the video in a `<video>`, from ytproxy (fMP4, H.264,
  no audio) or a local file. It draws the frames with importExternalTexture into the engine's video texture
  (`cinema_video_texture`: rgba8unorm-srgb with an rgba8unorm view), keeps the sync (offset, speed, seeks on drift), and
  shows the still (the thumbnail) until the first frame.
- **Windows**: Media Foundation.
  - An IMFSourceReader over an IMFByteStream that our HTTP client and cache feed (range requests), with a D3D11 device
    manager for hardware decoding (DXVA) and BGRA output from MF's video processor.
  - Step 1: a CPU copy into the engine's video texture with `queue.write_texture` (720p: 3.7 MB per frame, ~110 MB/s at
    30 fps).
  - Step 2, no copy: a D3D11 texture shared by NT handle, opened on the D3D12 device (ID3D12Device::OpenSharedHandle),
    wrapped by wgpu's `create_texture_from_hal::<Dx12>` and sampled by Cinema's draws. That needs an engine API taking
    an external texture (cinema.rs), a later engine change.
- **macOS / iOS**: AVPlayer + AVPlayerItemVideoOutput (32BGRA, IOSurface-backed CVPixelBuffers) → CVMetalTextureCache →
  MTLTexture → `create_texture_from_hal::<Metal>`. AVPlayer does the HTTP range streaming itself.
- **The logic** (the config, the sync rules) is a Rust port of cinema.js in bsr-shell. The platform part only delivers
  frames and does seek / rate / play / pause.
- **Vivify's bundle videos** (vivify_video_frames: WebM / MP4 clips in the pack) take the same texture path: MF for
  MP4; WebM (VP8 / VP9) where the OS has the decoder (Windows' VP9 extension), else a software decoder later.
- Windows-only code: src/platform/windows/video.rs; Apple's: src/platform/apple/video.rs.

### 2.9 Login: later

The page uses BeatLeader's login cookie (`fetchWithLogin`: credentials include). Natively it would be BeatLeader's OAuth
(authorization code + PKCE in the system browser, a loopback or custom-scheme redirect), with the token in the OS store
(Windows Credential Manager, the Keychain). To be designed with the server side when that round comes. Until then the
app is logged out, as the page is on localhost: no votes, no playlist editing, no `/watched` reports.

### 2.10 Threads

| Thread | Runs |
|---|---|
| main | winit, egui, bsr-player (the device, the queue), the frame loop |
| network ×4 | ureq requests, gzip inflate, cache writes |
| decode | lewton (the song, the sound files) |
| audio | cpal's callback: no locks, no allocation; commands through a lock-free queue, data by Arc swaps, old data dropped on the main thread |
| Vivify | one per conversion |
| watcher | notify's |

## 3. The egui layer

### 3.1 Pass order and formats

Per frame, after the engine's own submissions:

1. **The engine**: `Renderer::render` into the scene texture (its Bgra8UnormSrgb view): all its passes, and the
   MainEffect composite writing the 8-bit sRGB frame. That's the game's LDR rule (memory game-ldr-frame-format): every
   write clamps at the target, and alpha is the bloom mask.
2. **The blit** into the swapchain image (its Bgra8Unorm view): the bytes as they are. A 1:1 copy at scale 1, bilinear
   on the encoded values when scaled.
3. **egui** (egui-wgpu's Renderer made for Bgra8Unorm, its gamma-framebuffer shader, which egui-wgpu prefers: it warns
   on sRGB targets): it loads the image and draws the panels.
   - egui's colors are sRGB-encoded and blend on the encoded bytes. That's how a browser composites the page's DOM over
     the canvas, so a translucent panel over the scene looks as it does on the page.
   - The scene's pixels outside the panels stay the engine's bytes.
4. **Present.**

- The proofs read the scene texture only (egui is off or hidden for frame comparisons).
- **The glass, later**: the page's `backdrop-filter: blur(18px) saturate(150%)` becomes a blur of the scene texture at
  half size (a few Kawase passes). egui-wgpu's paint callbacks draw it behind the panels, only while a glass panel
  shows. Milestone 1 uses the panels' solid translucent fill (`--glass-strong`).

### 3.2 Input routing

- **egui first**: every winit event goes to egui first (`egui_winit::State::on_window_event`); if egui consumed it,
  that's the end.
- **Pointer**: over an egui area, or while egui is dragging, it's the UI's. Otherwise it's the scene's:
  - camera.js's free camera (drag to orbit, the wheel, WASD / QE with the frame's dt);
  - the map view's wheel steps (box 1; with Ctrl, box 2);
  - "Mouse wheel seeks" for replays (deltaY / 356 s × speed, Shift / 4000).
- **Keys**: while an egui text field has focus (egui wants keyboard input), the UI gets them. Otherwise the page's
  hotkeys go to the player (ui.js's help list: Space, ← / →, ↑ / ↓ for the volume, F fullscreen, Shift+F first person,
  [ / ], F2 help, ...).
- **Idle**: the controls hide after the page's idle time while playing, and the cursor over the scene hides with them
  (`Window::set_cursor_visible`).
- **Text input**: `set_ime_allowed(true)` while a text field has focus (on iOS, this is what brings up the on-screen
  keyboard).
- **Touch** (iOS / iPadOS): egui-winit turns touches into pointer events for the UI; the scene's gestures are
  camera.js's.
- **Drop**: HoveredFile shows the drop overlay, DroppedFile opens the file.

### 3.3 Palette and fonts

- **Visuals** from ui.css's `:root` tokens:
  - text #f3f3f7, dim rgba(255,255,255,0.64), faint 0.38;
  - panel fill rgba(16,16,24,0.8) (`--glass-strong`), glass 0.58, border rgba(255,255,255,0.09), highlight 0.06;
  - accent #e8317d, hover #f0478e, press #cc2a6c, soft rgba(232,49,125,0.16), white on the accent;
  - the toggle switches' gradient #8e54e9 → #e8317d (the only gradient: Preview 2's rule);
  - radii 16 / 10; the panels' shadow 0 12px 40px rgba(0,0,0,0.45);
  - base font 13 px, bar row 52, timeline 18, gutter 16;
  - fades of 150-180 ms with the page's easing.
- egui points are CSS px (pixels_per_point = the scale factor), so the page's px values carry over.
- **Fonts**: the page asks for `system-ui`, which is Segoe UI on Windows (Chrome's system-ui) and SF on Apple.
  - The app loads the system's Segoe UI files at run time: C:\Windows\Fonts\segoeui.ttf, seguisb.ttf (600) and
    segoeuib.ttf (700), one egui family per weight. They are never shipped. On Apple, the system font file.
  - egui's bundled default fonts are off: one of them, Ubuntu-Light, carries the Ubuntu Font Licence, and the project
    goes GPL.
  - The fallback, if the system font is missing: a bundled OFL font such as Inter.
  - **Apple (decided 11-20: Segoe UI for Windows; the Apple side noted here):** the page's system-ui is SF Pro there.
    The system's font files are read at run time as on Windows (macOS: /System/Library/Fonts/SFNS.ttf, the San
    Francisco variable font; iOS / iPadOS: the font file UIFont.systemFont resolves to, through CoreText), never
    shipped. A variable font gives egui its default instance (the regular weight); the page's 600 / 700 weights need
    the font's named instances. If egui's font loader can't select them, the Apple builds bundle Inter (OFL-1.1) for
    the three weights instead. To decide on the Mac, by a side-by-side shot with the page in Safari.
- **Icons**: icons.js's 24-unit stroke paths, drawn as egui shapes by a small SVG path reader (M L H V C Q A Z) at
  startup. No new dependency.
- The in-world texts (the Teko MSDF HUD, the hit scores' Teko-Medium SDF) are the engine's overlay, not egui.

### 3.4 The order to port the web UI's screens

Sizes are Rust lines (S < 500, M 500-1,500, L 1,500-3,000, XL > 3,000); the web lines are each module's whole file.

| # | Screen / panel | Web source (lines) | Native | Size |
|---|---|---|---|---|
| M1 | Player bar, minimal: play / pause, timeline seek, speed, time | ui.js / timeline.js (parts) | egui | ~400, S |
| M1 | Open box: one field (replays and maps) + Open file | start.js (part), query.js 189 | egui + bsr-shell query.rs (~250) | ~550, M |
| M1 | Settings, minimal: volume, hit sound choice / volume, pitch compensation, sound delay, Auto-cut / Pass-through, Reload on save, AA, resolution scale | settings.js, index.html (rows) | egui + settings.rs | ~500, S |
| M1 | Loading and error boxes | main.js (parts) | egui | ~150, S |
| 1 | In-world HUD + hit scores: the scene's own texts (score, combo, energy, multiplier, FPS; the flying scores, bad-cut / miss effects) | hud.js 506, hit-scores.js 366, tmp-text.js 935, text-atlas.js 62, arrow-glyphs.js 93, hsv-config.js 732 (its run-time part) | bsr-shell → the engine's overlay (no egui) | ~2,500, L |
| 2 | The full bottom bar: map / player chips and their cards, the speed popover (presets, modifier speed), the volume popover (simple / mixer), previous / next, first person, fullscreen, auto-hide | ui.js 1,064, info.js 463 | egui | ~1,500, M |
| 3 | The full timeline: accuracy graph, markers and tooltips, hover label, buffered part; the map view's bookmark strip and precision boxes; the song spectrum (a thread) | timeline.js 467, map-view.js 463, spectrum.js 98 + spectrum-worker.js 140 | egui | ~1,300, M |
| 4 | The settings panel and its 15 tabs: Playback, Player, Notes, Sabers, Colors, Environment, Graphics, Camera, Audio, Timeline, Chroma, Cinema, Map view, Files (Hit scores: row 11) | panel.js 716, settings.js 638, index.html ~450 of 753, notes.js 225, colors.js 388, camera.js 248, gameplay.js 194, viewer.js 230 | egui + settings_apply.rs | ~3,000, L (tab by tab) |
| 5 | The start page: Replays / Maps tabs, trending cards, random replay, the environment-shot background; My maps | start.js 321, env-shots.js 115, maps-folder.js 547, customlevels.js 413 | egui + platform files | ~1,500, M |
| 6 | Map preview tools: the preview chip and difficulty picker, the leaderboard, the back chip | preview-ui.js 156, leaderboard.js 147, main.js (parts) | egui | ~600, M |
| 7 | Extras: intro skip, the end (loop / random replay countdown), the context menu (copy URL / time / camera), F2 hotkey help, notifications, the drop overlay, the crash box | extras.js 269, ui.js / main.js (parts) | egui | ~800, M |
| 8 | Map settings banner (Heck's SettingsSetter request) | map-settings.js 416 | egui | ~400, S |
| 9 | The side views' fullscreen toggles | viewer.js (part) | egui | ~150, S |
| 10 | Playlists: panel, navigation, items, picker (the login parts after login) | playlist.js 1,638 | egui | ~1,800, L |
| 11 | The Hit scores tab and the HitScoreVisualizer visual editor | hit-scores-ui.js 819, hsv-editor.js 1,185, hsv-builder.js 396, hsv-render2d.js 145 | egui | ~3,000, XL |
| 12 | Cinema | cinema.js 965 | bsr-shell + native video (2.8) | its own round, XL |
| - | Not ported: the overlay mode (the website's iframe) | overlay.js 680, overlay-host.js 408 | - | - |
| - | Replaced by the platform services | song.js, streamed-song.js, media-capture.js, vorbis.ts, pack.js, pack-worker.js, early.js, net.js | section 2 | - |

Row 1 comes first after milestone 1 because frames vs the page in the normal view need the HUD and the hit scores.
Full parity is roughly 18-20k Rust lines, against the web UI's ~23k lines of JS and CSS.

## 4. Apple readiness (the Mac isn't available yet)

### 4.1 What stays portable

- **Platform code only behind cfg, in bsr-app's `src/platform/{windows,apple}/`**: the registry (Steam), MF video and
  known folders on Windows; AVFoundation, UIKit shims and security-scoped bookmarks on Apple. Everything else runs on
  portable crates: winit, wgpu, cpal, ureq + native-tls, notify, egui.
- **A check from Windows**: `cargo check --target aarch64-apple-darwin -p bsr-app` (and aarch64-apple-ios) catches
  Windows-only code before the Mac. It needs `rustup target add`, i.e. static.rust-lang.org.
- **wgpu on Metal**: wgpu's `metal` feature for Apple targets, as a
  `[target.'cfg(target_vendor = "apple")'.dependencies]` entry in bsr-engine / bsr-app, and `gpu::instance()` picking
  Metal there. These are shared-file edits for when the Mac work starts. The lock already lists objc2-metal and
  raw-window-metal (wgpu-hal's Apple dependencies).
- **Device features on Apple**:
  - Depth32FloatStencil8 and RG11B10 renderable: yes;
  - BC textures: Apple silicon Macs yes; iOS / iPadOS no, so bsr-engine's CPU BC decode runs (bcn.rs, the path Safari
    takes on the iPad) at 4× the texture memory;
  - FLOAT32_FILTERABLE: the 16-bit fallback;
  - the limits: the spec defaults fit (Limits 1).

### 4.2 macOS universal (arm64 + x86_64)

- `cargo build --release --target aarch64-apple-darwin` and `--target x86_64-apple-darwin`, then `lipo -create` into
  one binary.
- An .app bundle: Info.plist (bundle id, LSMinimumSystemVersion 11, document types .bsor / .zip, the URL scheme) and the
  icon (.icns).
- Signed with a Developer ID Application certificate and the hardened runtime, notarized (`xcrun notarytool submit
  --wait`) and stapled.

### 4.3 iOS / iPadOS

- **winit on UIKit**: the Rust crate built as a static library (crate-type staticlib; aarch64-apple-ios,
  aarch64-apple-ios-sim for the simulator), linked by a small Xcode project: an app target with the Info.plist, the icon
  set and the launch screen. winit's EventLoop runs UIApplicationMain itself, with the same ApplicationHandler.
- **One app for iPhone and iPad** (a universal iOS target; on Apple silicon Macs it can also run as "Designed for iPad").
  With the macOS app as a second target, App Store Connect's universal purchase can make them one product, if the store
  is chosen.
- **The on-screen keyboard**: winit's `set_ime_allowed` on iOS needs checking on the device. The fallback is a UIKit
  shim in src/platform/apple/: a hidden UITextField made first responder, its text fed to egui.
- **Safe areas** (the notch, the home indicator; the page's `env(safe-area-inset-bottom)`): UIView.safeAreaInsets
  become egui's margins.
- **Files**: the app's Documents folder is shared in the Files app (UIFileSharingEnabled,
  LSSupportsOpeningDocumentsInPlace). A maps folder elsewhere comes through UIDocumentPickerViewController, with a
  security-scoped bookmark in the state file. notify watches inside the sandbox.
- **Memory**: iPadOS ends an app over its budget, and the A12X iPad Pro has 4 GB. The CPU-decoded BC textures and the
  Vivify maps are the risk; iPad 1's Safari numbers are today's reference.
- **Audio session**: the playback category (cpal 0.18 sets up AVAudioSession on iOS).

### 4.4 Signing, and what the Mac needs

- Xcode (current, with the iOS SDK) and its command line tools.
- rustup with the targets aarch64-apple-darwin, x86_64-apple-darwin, aarch64-apple-ios, aarch64-apple-ios-sim.
- An Apple ID in Xcode. A free Personal Team signs development builds for the user's own devices, valid 7 days.
- The Apple Developer Program (99 USD / year) for Developer ID + notarization (macOS outside the store), TestFlight and
  the App Store.
- The iPad / iPhone in Developer Mode, paired with the Mac.
- Remote Login with a dedicated SSH key for the agent (the coordinator's setup steps).

## 5. Windows distribution and updates (options only; the user decides later)

- **a. A portable zip** with the unsigned exe: no install. SmartScreen warns on the first run of a downloaded file
  ("Windows protected your PC" → More info → Run anyway).
- **b. An installer**: MSI (WiX, e.g. through cargo-wix) or Inno Setup, per user into %LOCALAPPDATA%\Programs, with a
  Start menu entry, the .bsor file association and a URL scheme (`beatleader-replays://`, for an "Open in the app" link
  on the website). Or MSIX: it needs a signature, sideloaded or through the Microsoft Store.
- **c. Code signing**:
  - an OV certificate, its key on a hardware token or a cloud HSM, a few hundred USD a year; SmartScreen's reputation
    builds up with downloads (EV certificates no longer skip that);
  - Microsoft's cloud signing service (Trusted / Artifact Signing): a monthly fee, identity validation, eligibility
    limited by region and account type;
  - the Microsoft Store signs the package itself and updates it.
- **d. Updates**:
  - an update check: one GET at start, opt-out, of a JSON at a stable URL (GitHub Releases' latest, or a file next to
    replayx.beatleader.com), showing a notice with the download link;
  - or a self-updater (Velopack: MIT, Windows and macOS, delta updates);
  - or the Store's own updates.
- **The data** comes from the data CDN by data.js's names (2.4), so the exe stays ~20-25 MB (an estimate: bsr-shot's
  exe is 15 MB and already holds the Vivify converter; egui, winit, cpal and ureq add the rest). An offline bundle with
  the packs in the installer (~200 MB) is another option.

## 6. Milestone 1 (item 2) and its proof (item 3)

### 6.1 Milestone 1

- **Command line = the page's query forms**, parsed by query.rs (loadOf, and parseReplayQuery / parseMapQuery for a
  pasted link):
  - a page query: `bsr-app "?scoreId=35116810&time=60000"` or `bsr-app scoreId=35116810`;
  - `--id 43a5d`, `--hash <hash>`, `--mapLink <zip url>` (+ `--difficulty`, `--mode`);
  - `--map <zip> --bsor <file>`, `--folder <map folder>`;
  - any link or path;
  - the open box takes the same text.
- **Test switches**: `--offscreen` / `--hidden` / `--no-activate`, `--audio null --mix-out <wav>`, `--t <held time>`,
  `--shots <times> --pose .. --size .. --out <dir>`, `--aa 0`, `--game-settings`, `--data-dir web`, `--default-limits`,
  `--dump-settings`.
- **The parts**:
  - the window, surface, scene texture and blit, egui;
  - the loader: score, map folder / zips, replay ranges, packs / objects / sfx, the cache;
  - audio: the song voice (resample / WSOLA), hit sounds (Click, community, Game), the clock;
  - Vivify on a thread;
  - the preview with Auto-cut / Pass-through, the local maps folder and hot reload;
  - the player bar, the open box, the minimal settings, the settings file.
- **Builds**: crates/bsr-app, CARGO_TARGET_DIR target\chromaset1 (absolute), the toolchain per decision 1.

### 6.2 The proof's comparisons

- **The catch with bsr-shot**: the app and bsr-shot share the engine, but not the per-frame inputs. bsr-shot replays a
  pcref capture: the capture's game-clock frames and FrameDetail dts, the harness freezes, the per-shot shader clock from
  the probe dumps, the particle anchors. The app runs the page's Player logic: normal play, or the ?t= held mode with
  set_comparison and set_capture_freeze(61). Earlier rounds show the page and bsr-shot differ for that reason (Vivify 2:
  "the page's normal light show and clock, without the harness's freeze timing and shader clock"). So "identical at
  --aa 0" holds only with the same inputs. Proposal:
  - a. **app vs the page**, the same bsr-player logic in the held mode, at the pairs' times / poses / sizes. A difference
    there is platform: Dawn vs wgpu-DX12, the format, the readback;
  - b. **app windowed (scene-texture readback) vs app offscreen**: the swapchain / blit / egui path adds nothing;
  - c. **app vs bsr-shot**, with bsr-shot's pcref-only inputs switched off (its --no-freeze / --no-fixed-steps /
    --shader-clock style switches) or the app fed the pair's frames. Which way is the coordinator's call, since bsr-shot
    is Vivify 27's file.
  - **Decided (11-20):** a and b only; no bsr-shot comparison and no bsr-shot changes.
- **The rest** as the brief says:
  - costs: interleaved runs, the app's frame CPU vs Chrome's Player.frame, startup to the first frame, memory, exe size;
  - audio sync from the app's own mix (`--audio null --mix-out`): 2 minutes with seeks and speed changes, song time vs
    the mix's sample position, hit attacks vs the note times by hitsounds.js's rules;
  - hot reload: an automated rewrite of a difficulty file (reload time, note count).

## 7. New dependencies (planned; versions checked on crates.io 11-20, the lock impact checked when each is added)

Every licence below is compatible with the project going GPL-3.0 (MIT / Apache-2.0 / CC0 / BSD).

| Crate | Version | Licence | Why | Lock notes (expected) |
|---|---|---|---|---|
| egui, egui-winit, egui-wgpu | 0.37.0 (rust 1.95) or 0.35 + own painter (decision 1) | MIT OR Apache-2.0 | the UI | egui-wgpu 0.36+ on wgpu ^30 (our 30.0.1); egui-winit 0.37 needs windows-sys ^0.61.2 (the lock has 0.61.2) |
| winit | 0.30.13 | Apache-2.0 | window, input, the iOS / macOS shells | adds its own windows-sys 0.52 / windows-targets (new entries, no existing version moves) |
| cpal | 0.18.2 | Apache-2.0 | audio output | windows ^0.62 + windows-core ^0.62 (the lock has 0.62.2: reused, more features unified); dasp_sample |
| ureq (+ native-tls) | 3.5.2 | MIT OR Apache-2.0 | HTTP | native-tls → schannel on Windows, security-framework on Apple |
| notify | 8.2.2 | CC0-1.0 | file watching | windows-sys ^0.61 (reused) |
| sha1 (RustCrypto) | current | MIT OR Apache-2.0 | SongCore hashes (local lookup by hash) | small |
| rfd (optional) | current | MIT | file / folder dialogs on Windows / macOS (iOS: our document picker shim) | its windows-sys version to check; else our own IFileOpenDialog |

Already in the lock: lewton (Ogg), flate2 (gzip), serde_json, image (PNG / readbacks). Resampler, WSOLA, the SVG path
reader and the cache are our own code (no crate).

## 8. Open questions and risks

- The toolchain (decision 1) gates item 2's first build.
- The native pipeline stall: FXC compiles on the main thread during environment / Vivify loads, so a loading screen
  covers it in milestone 1. A native async_pipelines and DXC are a later engine round.
- The startup's first frame: no wasm compile or module waves natively, but the ~41 startup pipelines compile with FXC
  cold. Measured in item 3.
- winit 0.30's iOS keyboard, egui on a touch-only iPad: verify on the Mac.
- WSOLA's quality vs Chrome's at speeds 0.5-2: listen-free checks only (the mix's spectra vs the page's recording),
  since no sound may play on the speakers.

## 9. Milestone 1 as built, without egui (Native 2, 11-20)

crates/bsr-app (the proofs and numbers: docs/Progress.md "Native 2"). What differs from sections 2 and 6.1 for now:
- **Command line and keys only** (egui waits for its round): the page's query forms (a page query, any score / replay
  / BeatSaver / leaderboard link, a key or hash, a local .bsor / .zip / map folder, `--map --bsor`, `--folder`, the
  page's parameters as `--name value`); keys Space, Left / Right (skipSeconds x speed, Shift: skipSecondsShift),
  - / = (speed), the camera's (camera.rs), Esc; a dropped file opens.
- **Windows open without activation** unless `--activate` (the automated runs' rule); `--offscreen` renders without a
  window; `--read-swapchain` reads the presented image back for the proofs.
- **The audio output defaults to the null device** (no sound reaches a device) until the UI round; `--audio device`
  opens the default device through cpal (WASAPI shared, f32), `--master 0` keeps it silent. The mix (before the master
  gain) can be recorded to WAV (`--mix-out`).
- **Whole files**: the replay (replay_whole), the map folder's files and `song`, a zip pushed whole (the page's
  downloadFilesFirst path). The page's range streaming of the replay and the zip's streamed song are later work.
- **D3D12's shader compiler is FXC** (wgpu's, no DLL to ship); `--dxc <dxcompiler.dll>` switches to DXC (Chrome ships
  one) for the comparisons with the page, whose Dawn compiles through DXC.
- **Settings file**: %APPDATA%\BeatLeader\Replays\settings.json (the page's localStorage text), saved at most every
  0.5 s; `--settings` names another, `--no-save` keeps it read-only; `--set key=<json>` adds page-layer values.
- **Disk cache** %LOCALAPPDATA%\BeatLeader\Replays\cache (`--cache-dir`); no eviction yet (the 2 GB cap is to come).
- **Not yet**: the classic stage (the Environment setting 'classic'), playlists, Cinema, login, the HUD / hit scores
  overlays (UI rows 1-11), the settings panel; non-Ogg songs (lewton only: an MP3 / WAV / FLAC song plays silent).
- The proofs' switches: `--t` (held, as ?t=), `--poses` / `--fov` / `--settle` / `--out` (held shots), `?bench` /
  `--bench` / `benchEnd` (the page's sweep, with the process's CPU time), `--clock-log`, `--song-dump`, `--script`
  (actions at wall times), `--exit-after`, `--report` (marks, startup phases, requests, frame CPU, hit log).

## 10. Milestone 2: the egui UI (Native 3, 11-20)

crates/bsr-app/src/ui (the proofs and numbers: docs/Progress.md "Native 3"). The web UI is the spec; this milestone is
the M1 rows of 3.4, small and solid rather than wide.
- **Dependencies**: egui / egui-winit / egui-wgpu 0.37.0, all three with their default features off: no bundled fonts
  (3.3), no arboard / webbrowser / accesskit. 33 new lock entries, none moved (egui 0.37 brings its own text stack:
  skrifa / read-fonts, harfrust, vello_cpu's glyph rasterizer). The `windows` crate 0.62 (already in the lock through
  cpal) as a direct Windows-only dependency for the folder dialog (IFileOpenDialog).
- **Pass order (3.1) as built**: the engine renders into the scene texture; the scene is copied 1:1 into the swapchain
  image; egui-wgpu's renderer (made for Bgra8Unorm, dithering off: the page composites its DOM without it) draws into
  the swapchain image's non-sRGB view with a Load pass, so egui's gamma-space colours blend on the encoded bytes. The
  scene texture never sees the UI: the proofs' readbacks are unchanged. `--no-ui` skips the UI pass.
- **The UI reads a snapshot** (`ui::View`: the load, the time, the song, the preview's sets and pick, the status) and
  the settings, and answers with `ui::Action`s that the app applies after the UI pass (`App::apply`): the same calls
  the keys and the page's controls make (settings through `App::set` = settings_apply's listeners; the volume as
  ui.js's `apply`: both values as strings, then the `volume` listeners).
- **Input (3.2)**: every window event goes to egui-winit first. Pointer presses reach the scene's camera only when the
  pointer isn't over an egui area and egui isn't dragging (`Ui::wants_pointer`); releases always reach it. Keys go to
  the page's hotkeys unless a text field has the focus: the controls are built with non-focusable senses
  (`Sense::CLICK`), so only the open box's field takes keyboard focus. The scene's wheel seeks (wheelSeekTime). The
  clipboard: egui-winit without its clipboard feature keeps its own in-process string, so Ctrl+V first copies the
  system clipboard into it and the UI's copies go to the system clipboard (raw user32 calls in platform.rs).
- **The look (3.3)**: ui.css's tokens (style.rs); Segoe UI regular / semibold / bold from C:\Windows\Fonts at run time;
  the page's icons read from site/src/app/icons.js at build time (icons.rs: its PATHS markup parsed, the path data flattened,
  each icon rasterized at its pixel size with 4 x 4 samples per pixel: nonzero fills, round-capped strokes), so the
  JS stays the one source. The controls are drawn with egui's painter after ui.css (widgets.rs): the bar buttons, the
  play / pause morph of three capsules (320 ms, the --ease curve), the range sliders, the gradient switches, the
  segmented groups, the selects. No backdrop blur yet (3.1 "the glass, later"): the panels use --glass-strong.
- **Built**:
  - the bar: play / pause, the time, the map / player chips (cover from the map's files; the player's initial), or the
    map preview's chip with its difficulty (the picker: the map's characteristics and difficulties, opened by itself
    when the source named none or one the map lacks), speed (popover: slider 0-2, the presets), volume (popover:
    Simple / Mixer: master with the music / hit sounds ratio kept, or music, hit sounds, sound delay), settings, first
    person, fullscreen; the timeline on its top edge (the track, the played part, the knob and a time label while
    hovered; click / drag seeks); the controls hide 3 s after the last pointer activity while playing, the cursor with
    them; "Open" top left (the page's Home);
  - the open box (the page's start page island, site/src/islands/start): Replays / Maps, the field with the live hint
    (what the text names, queries.ts describeReplay / describeMap; a local path is accepted in both tabs), Open, the
    folder button (the system's folder dialog on its own thread); shown by itself while nothing is loaded, over the
    dimmed scene otherwise (Ctrl+O, Esc / a click outside closes it);
  - the settings panel (minimal): Map view (in a preview: Auto-cut / Pass-through, Reload on save), Camera (Free camera
    / First person, Left / Center / Right, Save / Restore, Saved camera as default, the first-person FOV and
    smoothing), Audio (music, hit sounds, sound delay, the hit sound and the bad cut sound, pitch compensation and its
    threshold), Graphics (anti-aliasing, mirror, smoke, screen distortion, light effects), Playback (autoplay on load,
    the arrow keys' steps, wheel seeks);
  - the load's status (top right) and a failed load's message.
- **Audio**: an interactive run (no automation switch) plays on the default device; any automation switch keeps the
  null device, and windows of automated runs open without activation (`--activate` / `--no-activate` override).
- **Start-up (item 2)**: on the test machine (offscreen held shot, local data) the first frame took 2.73 s with FXC:
  the device 0.27 s, the engine's startup pipelines 0.90 s, the environment's pipelines during the load ~0.8 s. A
  second Renderer on the same device costs 46 ms (wgpu's D3D12 backend keeps compiled shaders per device by their
  HLSL), so ~95 % of it is the shader compiler. DXC: 2.50 s. Vulkan: 1.03 s from the second run (NVIDIA's own disk
  cache) but 23,977 px off the D3D12 image on the same shot, so not the default. wgpu has no D3D12 pipeline cache. The
  answer: the pipelines compile on worker threads natively (an engine edit, approved for rebuild 39: post.rs
  `par_map`, the objects' pipeline list, Renderer::new's post / objects / stencil sets at once, the environment's first
  step compiling all of its keys at once): startup pipelines 0.24 s, first frame 1.52 s (FXC) / 1.39 s (DXC), the
  images identical (0 px); the browser keeps its asynchronous path.
- **The app vs the page (item 3)**: the residual (the platform floor near the player, saber / note edges, 43a4b's
  grass) is Chrome's backend, not the app: the same page in Firefox (whose WebGPU is wgpu + naga on D3D12, like the
  app) matches the app within 66-1,146 px (max 3-49) on bigmirror / bts / 43a4b while both differ from Chrome (Dawn +
  Tint) by 8,541-254,501 px. Ruled out with data: the MSAA resolve (anti-aliasing off keeps it), the C runtime's
  float functions (the app linked with libm's, as wasm's std: 0 px change), the driver's per-application profile (the
  exe renamed chrome.exe: 0 px change), the mirror (off: bts halves, the rest stays), and in Native 2's round the
  shader compiler, the frame history, glam's SIMD, the session and the machine. Accepted as a backend difference.
- **The shader compiler**: FXC by default; DXC when a dxcompiler.dll sits beside the exe (or `--dxc <dll>`; `--fxc`
  forces FXC). Opt-in only: shipping a dxcompiler.dll is the user's distribution decision, and if it is ever proposed it
  is the official DXC release with its licence (University of Illinois / NCSA), never Chrome's copy (the measurements
  used Chrome's only because it was on the test machine). DXC vs FXC: 70 px, max 3 levels, on a held shot; the first
  frame 0.2 s sooner.
- **Proof switches**: `--ui-script "<s>=<action>;..."` (seconds since the window opened: open / close / tab / text /
  submit / settings:<tab> / popover:<speed|volume|none> / picker / move:<x,y> / play / seek / pass / pov / set /
  uishot:<png> / exit), `uishot` reads the swapchain image back after the UI pass.

## 11. The HUD, the hit scores and the next UI rows (Native 4, 11-20)

The proofs and numbers: docs/Progress.md "Native 4".
- **The settings' drift guard**: bsr-shell tests/drift.rs reads site/src/app/settings.js as source text (defaults(), its
  spreads, GAME_SETTINGS, UNITS, REMOVED, UNSUPPORTED) and fails `cargo test -p bsr-shell` by name when a page setting
  has no counterpart in settings.rs (or a default or the order differs, or a literal it can't read appears), without
  waiting for the fixtures; `node tools/shell-fixtures.mjs --check` stays the other half (the JS behaviour). Gone since
  the page runs bsr-shell-core's settings through the boot package (site/src/app/pkg-boot): one implementation, its
  contract the frozen js-shell.json and js-boot.json (bsr-shell-core tests/boot.rs).
- **UI row 1, the in-world HUD and the hit scores** (bsr-shell, platform-neutral; the JS the reference through
  tests/fixtures/js-hud.json, bit for bit):
  - hud.rs = hud.js's world part (the Teko-Bold MSDF layout as A-Frame's, the items, the fade-in, the ring's animation,
    the energy bar, PAUSED / THE END and the RESTART SONG panel, the quads only when their key changed) + text-atlas.js;
  - hit_scores.rs = hit-scores.js (the game's, the JS player's and a HitScoreVisualizer config's looks, the curves,
    the sprites, the golf context) + arrow-glyphs.js + hit-scores-ui.js resolve's choice; tmp_text.rs = tmp-text.js
    (TextMesh Pro's layout with its rich text); hsv.rs = hsv-config.js (loading, migration, validation, judging, picks).
    Since 12-06 the page runs hsv.rs itself: crates/bsr-web hsv.rs in the engine package, site/src/app/hsv-config.js its thin
    module; js-hud.json's and js-hsv.json's hsv-config sections are frozen.
  - V8's Math.cos / sin are fdlibm's: the ports call `libm` (musl's, the same kernels; already in the lock) and V8's
    own Math.hypot algorithm, so the layouts match the page's doubles to the last bit.
  - The app (bsr-app overlay.rs): the page's assets embedded at build time (web/assets/fonts, web/assets/hitscores),
    the atlas built as the page's canvas gives it back (a transparent pixel black), the hit scores' quads before the
    player's frame, the HUD after it (main.js's order), the look on settings_apply's new shell call `HitScoreLook`
    (hitScoreConfig / hitScoreConfigs / applyPlayerSettings / hitScores / hitScoreItalics). The replay player's
    BeatLeader profile is read as info.js does (the score's player, else GET /player/<id>): its profile colours
    (colors.js, Applier::replay_player) and its hit score config (GET /hsvconfig/<id>, without a login: public ones);
    `?hsvConfig=<id>` plays a shared config. extras.js's Pauser natively: at the end the replay loops or finishes
    (THE END, the song paused; a play restarts; the RESTART SONG panel is hit-tested through the frame's camera).
    `--shot-hud` keeps the HUD in held shots (held.js hides it); `--shot-trails` keeps the trail settings (held
    shots show no trails otherwise).
- **UI rows 3-5, first parts**:
  - the timeline (ui/timeline.rs, timeline.js): the accuracy graph raised over the bar while hovered (grid lines and
    labels, the curve over its tint, the played part in the accent through a clip at the playhead, the cursor, the
    next note's point), the markers (the page's icons, each type behind its setting) small on the track at rest and at
    their accuracy on the graph, the hover label (time, the next note's accuracy, the markers under it); the map view's
    editor bookmarks (ticks in their colours, names in one row, a click seeks). Not yet: the map view's spectrogram.
  - the settings panel's tabs from shared/settings-panel.json, the file the page renders its panel from
    (ui/settings/panes, serde; as icons.rs reads shared/icons.json): every tab's rows (switches, ranges, selects,
    colours; the Player tab's jump rows by the jump type) beside the hand-built Map view / Camera / Audio tabs, the
    file's specials as the app's own widgets; settings without a native feature yet are left out (panes NATIVE_LATER,
    with what each waits for); Cinema and Files have no native rows yet; the Hit scores tab adds the look (the four
    built-ins).
  - the start page's trending lists (ui/start.rs, site/src/islands/start): under the open box, the tab's list from the
    BeatLeader API (fetched once per five minutes), covers from the BeatLeader / BeatSaver CDNs only; a click opens the
    score or the map's preview.

## 12. The map view's tools, the CJK fallback, My maps, extras (Native 5, 11-21)

The proofs and numbers: docs/Progress.md "Native 5".
- **The pure parts in bsr-shell** (platform-neutral; the JS the reference through tests/fixtures/js-mapview.json, made by
  tools/shell-fixtures.mjs from the page's own modules): mapview.rs = map-view.js's precision values (clampValue,
  scaleValue, nudgeValue, parsePrecision), stepBeat, WheelSteps, bookmarkAfter / Before, placeLabels, bookmarkCss;
  mapsfolder.rs = maps-folder.js's classifyFolder, parseInfo (v2 / v4), badges, matchesFilter, ago.
- **The map view** (bsr-app app/mapview.rs, ui/mapview.rs): every map preview is in the map view (main.js `mapView`),
  and so is a replay opened from its leaderboard.
  - The two precision boxes after the chips (n / d, 1..64; the wheel over a value x2 / ÷2, Shift ±1; a click edits:
    digits, ↑ / ↓, PageUp / PageDown, Home / End, Enter / Esc; kept per viewer as the page's `bsr.seekPrecision` in
    state.json). The wheel over the scene steps by box 1, Ctrl + wheel by box 2, along Player.bpm_regions
    (time_to_beat / beat_to_time); a replay keeps the seek wheel (Ctrl: nothing, the page's zoom).
  - Bookmarks on two rows (placeLabels), every tick under the names (the page's stacking), the strip 2 px into the
    timeline at rest and 80 px above it hovered (ui.css .bookmarks); [ / ] previous / next (0.4 s back tolerance while
    playing) with the hotkey notification.
  - The hover label: the time with its milliseconds and the next note's beat under "Time in beats", the cursor's beat
    over the spectrogram, the bookmarks within 6 px; the bar's "· beat N / M". The UI's beats come from a
    bsr_format BpmTimeline rebuilt from Player.bpm_regions (Player.time_to_beat's arithmetic).
  - The leaderboard (a trophy button): GET /leaderboard/{hash}/{difficulty}/{mode} then /leaderboard/{id}?page=&count=10,
    5 minutes in memory; rank, avatar (BeatLeader / BeatSaver hosts only), flag (web/assets/flags embedded by build.rs),
    name, accuracy + FC, pp, modifiers; pages; "BeatLeader ↗" in the system's browser (ShellExecuteW, beatleader.com
    only). A row opens its replay inside the map view by swapping the replay only (Loader::swap + Player::swap_replay:
    the map's files, environment, song, spectrogram and Vivify content stay; the song holds at the switch and plays on
    from there; the scene keeps its last frame until the new session; a map or difficulty the player cannot keep loads
    fresh: `unswapped`). Vivify content is kept when vivify-keep.js's text gate fits the next replay (pack_has_text /
    content_fits ported), else Player::vivify_reload. "← Map preview" (chip) and the list's "Map preview" row swap back.
    A row the pointer rests on 150 ms fetches the score (memory) and the replay's file (the disk cache) ahead.
  - The bar's pictures as info.js finds them: a score's song.cover, else BeatSaver's coverURL by the map's hash, else
    the map's own cover file; the replay player's avatar in its chip. In a preview the song chip (with its difficulty
    badge) comes before the preview chip, as the page's.
- **Fonts**: the fallback chain after Segoe UI, read at run time from C:\Windows\Fonts, each one that exists: Microsoft
  YaHei UI (msyh.ttc face 1), Yu Gothic UI (YuGothM.ttc), Malgun Gothic (malgun.ttf), Segoe UI Symbol (seguisym.ttf);
  never shipped; with none of the CJK three a console line says so and such text shows boxes as before. They cost
  ~49 MB of memory (the files are held whole by egui).
- **My maps** (local_maps/, app/my_maps.rs, ui/start/): the start page's Maps tab switches Trending / My maps
  (`bsr.startMapSource`), the WIP switch CustomLevels / CustomWIPLevels (`bsr.mapsKind`). The folders: a pick kept in
  state.json (`mapsFolders`), else the game found through Steam (HKCU SteamPath -> libraryfolders.vdf -> app 620980) or
  BSManager (the newest BSInstances\<version>); "Choose folder" takes what maps-folder.js takes (the game's folder,
  Beat Saber_Data, a levels folder, any folder of maps; one map's folder opens at once). The listing on a thread (each
  folder's Info.dat, newest first), covers read by the file pool when their card shows, the filter, 120 cards then
  "Show more"; a card opens the folder in the preview (the hot reload watches it). The Map view tab's "My maps…".
  `--maps-folder <dir>` for the proofs.
- **Extras** (app/extras.rs, ui/extras.rs): the hotkey notification; the random replay at the end (random-replay.js:
  GET /score/random?scoreSource=general, the 10 s countdown, cancel / reroll / play now; not in the map view); the
  context menu on a right click over the scene (Copy URL; with the time and speed; with the time, speed and camera:
  the page's URL forms on replayx.beatleader.com, the map view's mapScore form; a local file has none); F2 help (the keys
  the app has); the page's other keys (K, J / L, , / ., ↑ / ↓ volume, M mute, O loop, H hide the controls); the drop
  overlay and a .bsor dropped with its map's zip as a pair; the crash box (a panic in the frame or the UI pass: its
  message, crash.log beside the cache with the backtrace, Reload = the app again with its arguments at the replay's time).
  `--panic-at <s>` for the proofs.

## 13. Test release 1 (Release 1, 11-21 / 11-22)

The proofs and numbers: docs/Progress.md "Release 1". The tester downloads are in D:\bsr-releases\test-1 (nothing
uploaded: where they go is the user's call).
- **The version label** (applog::version): the package version + the build's release name, `BSR_APP_RELEASE` at build
  time ("0.1.0 test 1"; "0.1.0 dev" without it): the window title, the open box after its title, the log's start event,
  crash.log.
- **The log** (applog.rs): `println!` / `eprintln!` are shadowed crate-wide (macro_rules in main.rs, before the modules)
  by applog::line: stdout / stderr as before, and each line with its UTC time ("!" for stderr) appended to bsr-app.log
  in the logs folder. A "start" event opens each session (version, OS, arch, PID, exe, arguments); a log over 4 MB at the
  start becomes bsr-app.old.log. Every network reply is a "request" event (URL, from, the HTTP status, ms, bytes or the
  error; net.rs Reply.status), so a tester's log shows what failed.
- **The per-user folders** (platform::user_dirs; nothing beside the program):

  | | Windows | macOS |
  |---|---|---|
  | settings.json, state.json | %APPDATA%\BeatLeader\Replays | ~/Library/Application Support/com.beatleader.replay |
  | the cache | %LOCALAPPDATA%\BeatLeader\Replays\cache | ~/Library/Caches/com.beatleader.replay |
  | bsr-app.log, crash.log | %LOCALAPPDATA%\BeatLeader\Replays | ~/Library/Logs/com.beatleader.replay |

  The crash box names the logs folder. settings.json's folder is made on the first save (a fresh install never saved
  before), and a change within 0.5 s of the last save stays dirty for the next frame (it was dropped).
- **egui's texture updates** (ui/mod.rs): a frame whose paint is skipped (no swapchain image: a hidden, occluded or
  minimized window, an outdated surface) hands its texture deltas on to the next paint (TexturesDelta::append). Before,
  they were overwritten: a skipped first paint made the next font-atlas update panic in egui-wgpu ("Tried to update a
  texture that has not been allocated yet": every hidden launch on macOS), a later one lost glyphs.
- **Windows**:
  - the release build is a GUI program (`windows_subsystem = "windows"` without debug_assertions): no console window;
    with no standard handles it attaches to the parent's console (AttachConsole + CONOUT$), redirected handles are kept
    (the proofs' Start-Process);
  - the exe icon: build.rs writes web/favicon.ico as a .res file (an empty first entry, RT_ICON 1..n, RT_GROUP_ICON 1)
    and hands it to link.exe (`cargo:rustc-link-arg-bins`, MSVC only): no rc.exe, no build dependency; the window's and
    the taskbar's icons from resource 1 (winit IconExtWindows::from_resource);
  - the static C runtime for the release build only: `RUSTFLAGS=-C target-feature=+crt-static` in the build's
    environment with `--target x86_64-pc-windows-msvc` (build scripts and proc macros keep the default); no config file.
- **macOS** (platform code behind cfg, 4.1):
  - wgpu's Metal backend in Apple-target dependency sections (bsr-app, bsr-engine); bsr-app gpu.rs's backend order and
    bsr-engine gpu::instance() pick Metal there;
  - fonts: SF (/System/Library/Fonts/SFNS.ttf, variable: wght 400 / 600 / 700 through egui's FontTweak coords, opsz
    17) and the fallbacks Hiragino Sans GB W3, Hiragino Sans W3 (ヒラギノ角ゴシック W3.ttc), Apple SD Gothic Neo
    Regular, Apple Symbols, each mapped into memory (libc mmap: the 55 MB AppleSDGothicNeo.ttc costs the pages its glyphs
    touch); PingFang is not in /System/Library/Fonts or its Supplemental folder on macOS 27; mathematical alphanumerics
    (𝙍𝙀𝘽𝙊𝙍𝙉) have no fallback yet (boxes);
  - My maps: no game install lookup (the game is Windows-only): "Choose folder";
  - the folder dialog: NSOpenPanel, modeless (beginWithCompletionHandler) on the main thread; the clipboard:
    NSPasteboard; links: /usr/bin/open (https only, as on Windows); Cmd where Windows has Ctrl (Cmd+O);
  - the crash box's Reload: `open -n <bundle> --args ...` inside an app bundle;
  - activation: winit's `with_activate_ignoring_other_apps(activate)`; an automated run without activation is an
    accessory app (no Dock icon, no menu bar). A window that is hidden or covered presents no frames (so the proofs'
    captures need a visible window) and the loop then spins without vsync: a later fix (pace the loop when the surface
    gives no image).
- **The macOS bundle** "Beat Saber Replayer.app": Contents/MacOS/Beat Saber Replayer (lipo of the two slices, built with
  MACOSX_DEPLOYMENT_TARGET=11.0), Info.plist (com.beatleader.replay, 0.1.0 / 1, LSMinimumSystemVersion 11.0,
  NSHighResolutionCapable, document types .bsor (the exported UTI com.beatleader.replay.bsor, Owner) and .zip
  (Alternate, Viewer), no URL scheme), AppIcon.icns from web/assets/img/favicon-196x196.png (sips + iconutil: 16 to
  256). Signed inside-out with the hardened runtime and no entitlements. Finder's "Open With" doesn't reach the app
  yet: winit 0.30 has no open-file event on macOS (an application:openURLs: hook is a later item).
- **Signing and notarization**: ~/bsrr/release1/sign-and-notarize.sh, run by the user in Terminal on the Mac (the
  keychain is locked over SSH): defaults "Developer ID Application: Viktor Radulov (KMC5NA9YG7)" and the notarytool
  keychain profile "bsrr-notary"; a fresh copy of the tested build in ~/bsrr/release1/out/signed-<time>: sign the
  executable then the bundle (--options runtime --timestamp, no --deep), verify, ditto, `notarytool submit --wait` (the
  log on a rejection), `stapler staple` + validate, spctl, the release zip; the last line "OK: <zip>" or "FAIL: <step>".
  Its first run (11-22) signed the app; Apple refused the submission for the account ("Team is not yet configured for
  notarization", statusCode 7000), so test 1 ships the Developer ID-signed, not notarized app (Gatekeeper: "Unnotarized
  Developer ID"; the testers' Open Anyway steps). **Once Apple enables the team, the same command, re-run as it is,
  completes the notarized release**: nothing else changes.

## 14. Toggles, the bar's cards, map settings, the page's own widgets (Native 6, 11-22)

The proofs and numbers: docs/Progress.md "Native 6". Every proof clicked the real controls with real input (user32
SetCursorPos + mouse_event, SendKeys for the file dialogs and Ctrl + =) in the box's console session.
- **Clicks** (ui/widgets.rs, ui/mod.rs, ui/start.rs): an inner `ui.interact` registered over an outer clickable area is
  on top (egui's hit test takes the last click-sensing widget under the pointer); its Response must be used. The
  settings switches and the WIP switch now take both Responses (the knob's and the row's / label's); the WIP control is
  the page's one-label pill ("WIP" + switch). No other dropped inner Response is left (the chips' are now the cards').
- **--ui-rects <file>** (a proof switch, automation): each frame's named controls (`widgets::probe`: switches, labels,
  tabs, buttons, chips, cards, presets, the banner, the Files buttons, the JD slider...) with their rects in points, their
  state, the window's client origin and size (physical px) and the points-per-pixel, written when they change; a script
  clicks them with real input.
- **The held shots' values** (showHud, trailType; reducedDebris) go into the settings' page layer (never saved), not
  through App::set: settings.json is untouched by a held run.
- **URLs**: query.rs Load::MapScore (query.js loadOf: scoreId + id / hash without playerID / playlist) and
  map_score_query; the app opens such a link cold as the score's replay inside the map view of its map
  (Source::MapScore -> a Score load with its MapView).
- **The exe's version resource**: build.rs adds VS_VERSIONINFO to the same .res as the icon (FileVersion = the package
  version x.y.z.0, ProductVersion = the app's label "0.1.0 test N" / "0.1.0 dev", ProductName / FileDescription
  "Beat Saber Replayer", CompanyName "BeatLeader", InternalName bsr-app, OriginalFilename "Beat Saber Replayer.exe", the
  prerelease flag unless BSR_APP_RELEASE=release).
- **Minimized** (main.rs about_to_wait): a minimized window draws nothing and runs no UI pass; the app's logic ticks every
  10 ms (the page's timers in a hidden tab: the hit sounds' plan, the loads, the end, the settings' save) with
  ControlFlow::WaitUntil; restored, the frame loop starts again. Automated runs print a "loop" event every 2 s (frames,
  hidden ticks, CPU).
- **The bar's cards** (ui/cards.rs, app/cards.rs; info.js songCard / playerCard / mapStats / fetchLeaderboard): over
  their chip while the chip or the card is hovered (the 18 px bridge) or after a click on the chip until a press outside
  or Esc; the map card (cover, the title linked to the leaderboard / BeatSaver, difficulty, mode, label, stars, status,
  "Different map version", map types, the statistics with the default JD, "Mapped by", Leaderboard / BeatSaver) and the
  player card (avatar, flag and ranks, modifiers / FC / Left-handed, the stat grid, played date, headset, game version,
  Profile). Links open in the system's browser: beatleader.com and beatsaver.com/maps only. Not native yet: the
  website's map-type and statistics icons (SVG masks; a box with the type's initial, the stat lines unindented icons).
- **Speed** (app/speed.rs; ui.js speedHandler / setReplaySpeed / effectiveSpeed): a base speed (the bar, the presets, the
  keys, the wheel over the button, ?speed= in percent) and the song's effective one; at a session the replay's practice
  speed or its SS / FS / SF modifier (the bar shows its name, its preset is in the popover); - / + step 0.1 (Shift 0.01)
  with the notice.
- **Slow motion on mistakes** (U; the Playback rows): windows [mistake + offsetSlowBeginning, + offsetSlowEnding] around
  the chosen mistakes, merged; the song at speedSlow inside, ramped in; "→ 0.24x" in the speed button.
- **The intro / outro skip** (I; extras.js IntroSkip): "Skip intro (i)" / "Skip outro (i)" over the bar's left end, or
  the skip itself with autoSkipIntro / autoSkipOutro; a second's cooldown after a skip.
- **Map settings** (bsr-shell mapsettings.rs = map-settings.js mapRequest / skippedLines / vivifyMarks, fixtures from
  the page's module; app/map_settings.rs, ui/settings/banner.rs): the played difficulty's SettingsSetter request read at the map's
  info, the session and the Vivify content, laid over the user's settings (never saved) as "Map settings overrides"
  says; the panel's banner (applied / available, how many differ, Revert / Apply for this load, Details) and the held
  rows' MAP / VIVIFY tags with their controls locked.
- **The page's own widgets**: the Player tab's jump distance slider (app/jump.rs, gameplay.js: the JD in use, the map's
  default mark (a click uses it), the NJS events' mark, the label; moving it sets Fixed distance; the copied link's jd)
  and the jump settings applying mid-session (the applier's session flag was never set before); the Files tab
  (platform.rs file_dialog: IFileOpenDialog / IFileSaveDialog on a thread): Open replay files (a .bsor with its zip),
  Select / Clear the CustomLevels folder, Export / Import settings (settings.js exportFile / importText).
- **The UI's motion** (uiAnimations): Always, Never (every state at once), Follow system (short 150 ms fades when
  Windows' "Animation effects" is off: SPI_GETCLIENTAREAANIMATION). **The UI scale** (the browser's zoom): egui's Ctrl +
  = / - / 0, kept per viewer (state.json bsr.uiZoom), a notice. **The resolution scale** (pixelRatio 0.1..3): the scene
  rendered at the window's size times it, drawn scaled into the window (gpu.rs Scene::copy_to's blit: linear on the
  encoded bytes, as a browser scales its canvas). The settings tabs close up to fit short windows.

## 15. HSV configs, the cards' icons, playlists, local leaderboards, the cache (Native 7, 11-22)

The proofs and numbers: docs/Progress.md "Native 7".
- **The pure parts in bsr-shell** (the JS the reference through tests/fixtures/js-hsv.json and js-playlist.json, made by
  tools/shell-fixtures.mjs from the page's own modules and the private functions' source text): hsvedit.rs =
  hsv-builder.js (the text model: parse / serialize / labels / tags / partners / styles; the regions; the samples;
  explain and its fixes; canonicalKeys; startPoints; coverage) + hsv-editor.js's numbers (LISTS, MODES, fmt, colorAt,
  viewOf, cellValue, the region editor's split point / upper end, the opacity tag, tdPreview, ctxFor) + hit-scores-ui.js
  (configIdOf, toHex / fromHex, the built-ins' JSON as writeConfig of the page's models, importText); hsv.rs gained
  stateDescription and loadConfig's `from`; settings_apply.rs notes.js's GRADIENT_PRESETS / presetOf / cssGradient's
  stops; playlist.rs = playlist.js readBplist / pickScore + the app's own .bplist writer; songcore.rs = customlevels.js's
  SongCore hash (SHA-1 written here: the lock has none; FIPS vectors in its test).
- **The Hit scores tab** (ui/hsv/, app/hsv/; hit-scores-ui.js + hsv-editor.js): the list (the four built-ins, the
  viewer's own in hitScoreConfigs with Edit / Delete + Undo, the page's shared ?hsvConfig= with Import), New (a name and a
  start point), File / Paste / URL imports (a BeatLeader id or link: GET /hsvconfig/{id}; any other URL: its text),
  Export (the save dialog, 2-space JSON); the editor of the selected config (read-only for a built-in, "Copy to edit"):
  the problems with their fixes, the preview strip, the tabs Scores / Chains / Score parts / Misses / Position /
  Advanced, the region bars (the replay's cuts as a histogram, drag a boundary, double-click splits, click edits), the
  text builder (chips; click / shift-click, drag, Delete, Alt + arrows; the selection's text; tokens; size / B I U S /
  colour). Every edit saves the config into settings.json (the look plays at once). The previews (ui/hsvpreview.rs =
  hsv-render2d.js): bsr-shell tmp_text's layout drawn from the Teko-Medium SDF (the overlay's embedded copy) as egui
  meshes, the SDF turned into coverage as the page does (two weights, HSV's arrows in their band). Not native: the
  BeatLeader account's configs (the login), Advanced's field-by-field form (the visual tabs and the JSON cover its
  fields), the boundaries' arrow keys.
- **The highlight gradients** (mod.rs hl_paint; notes.js): a highlight row is one control (panes.rs Control::HlPaint:
  the mode select, then the colour or the gradient's swatch); the swatch opens the editor under the row (presets,
  − / + / ✓, the stops' colours, the preview).
- **The cards' icons**: build.rs rasterizes web/assets/maptypes/*.svg with resvg 0.50 (a build dependency only: no text,
  no raster images) at 48 x 48, premultiplied RGBA in OUT_DIR, embedded (147,456 B); the map types' badges draw them as
  they are (the page's <img>), the statistics' lines as masks tinted --faint (the page's .statIcon).
- **Local / zip maps' leaderboards** (app/mapview.rs): in the map view a local folder's or a zip's SongCore hash is
  computed on a thread, then its leaderboard asked for; the trophy shows only when BeatLeader knows that hash.
- **Playlists** (app/playlist.rs, ui/playlist.rs; playlist.js): ?playlist=<id | guid> (with a score: that item), an id
  or link in the open box or the Files tab, a .bplist (BeatLeader's by its syncURL, else each map's top score without
  modifiers / the top one: playlistPick); BeatLeader's public playlists read without the login (/v2/playlist/<id>,
  /replays, a map playlist's /scores). The app's own playlists: .bplist files in the settings' folder `playlists`
  (`customData.scoreId` keeps a replay added with its map), made by "Add to playlist" (the scene's context menu, a right
  click on a leaderboard row or a My maps card), listed in the Files tab, items removable. The panel (right side): the
  header, previous / next (Shift+P / Shift+N), the items with their difficulty chips, the countdown at a replay's end
  (playlistAutoplay: the next after 5 s; the random replay stays off while a playlist plays, extras.js). A load the
  playlist did not open leaves the panel; the panel shows before its first load (its status), and that load closes the
  open box.
- **The disk cache's cap** (net.rs): LRU by the files' last use (a read touches the file's time), at most the cap
  (state.json bsr.cacheCapMb, 2 GB by default; the Files tab: 512 MB .. 8 GB; `--cache-cap-mb`), evicted down to 90 %
  at the start and after every 64 MB written, never a file this process read or wrote; `--cache-evict-dry` plans and
  logs only (a "cacheEvict" event).
- **Streaming loads: not built.** Measured first (box, empty caches, score 4863480): the score's API answer at 200 ms,
  the whole .bsor (1.57 MB) in 139 ms beside the map's files (done at 323-351 ms), the session at 358-364 ms, the first
  frame at 850-921 ms behind the environment's setup (envLoaded 819-877 ms). On that link a streamed replay would start
  the session ≤ 40 ms sooner and the first frame not at all; it pays on slow links (1.57 MB at 10 Mbit/s ≈ 1.3 s). The
  page's streamBSOR (range requests, the header first) and the zip's streamed song stay the next step when wanted.
- **Non-Ogg songs** (not built; options): BeatSaver ships Ogg Vorbis only (60 of 60 sampled zips, latest and top rated,
  `.egg` with Ogg bytes; its upload checks it); other formats come only from local / WIP maps. The page sniffs WAV, MP3,
  FLAC and MP4 and lets the browser decode them. A WAV reader (PCM 16 / 24 / 32-bit, float) is ~100 lines without a
  crate (or hound 3.5.1, Apache-2.0); FLAC: claxon 0.4.3 (Apache-2.0); MP3: minimp3 0.6.1 (MIT) or rmp3 0.3.1 (CC0-1.0);
  all of them: symphonia 0.6.1 (MPL-2.0: needs the user's OK).

## 16. Layout fixes, WAV, the glass, the classic stage, Cinema step 1 (Native 8, 11-22)

The proofs and numbers: docs/Progress.md "Native 8".
- **The Hit scores editor's layout** (ui/hsv.rs): the cards (the display modes, New's start points, Position) are the
  page's .hsvModes grid: columns at least 118 pt wide, 5 pt apart, a row as tall as its tallest card, each card its
  preview, then its name and description wrapped to the card (they were laid up from a fixed height's bottom: "Your
  format" under its preview). The rows flow as the page's flex-wrap rows (`Flow`): the colour row (colour, opacity,
  fade), the region row (start, upper end, Split, Remove), the style row, the misses' row, the chain link's opacity,
  Decimals; the editor's tab strip wraps (widgets::segmented_wrap); the Preview caption wraps; Advanced's long sample
  texts end in an ellipsis. **The layout check** (--ui-rects, widgets::layout_faults): the rects file also names every
  text its clip cuts at a side ("clipped:<n>:<text>") and every text a later opaque fill covers ("covered:<n>:<text>").
- **Songs by their bytes** (audio/wav.rs; song.js audioMimeType): Ogg Vorbis (lewton), WAV (no crate: PCM u8 / i16 / i24 /
  i32, f32 / f64, WAVE_FORMAT_EXTENSIBLE, any channels: 0 and 1 play, any rate: the mixer resamples it, padded chunks, a
  data size past the end); MP3 / FLAC / MP4 have no decoder: the log says so once, a "songUnplayable" event, and the
  load's status for 12 s ("No sound: the song is MP3, which the app does not play yet (Ogg Vorbis and WAV only)").
  examples/ogg2wav.rs writes a map's Ogg as WAV for the proofs.
- **The glass** (ui/glass.rs; ui.css --blur / --panel-blur: blur(18px) saturate(150%)): each glass rect (widgets::glass:
  the panels, popovers, cards, the context menu, Open; the bar's #controls::before) adds an egui-wgpu paint callback
  before its fill. A frame with any: its rects' regions of the scene (its encoded bytes) blurred at half size in
  Rgba16Float (a 2 x 2 downsample, then Kawase passes d = 0.5, 1.5, ... and one fractional step whose variances add up
  to the Gaussian's (18 pt x the points' scale)^2 less the sampling's own; one render pass per step, each region under
  its scissor, its taps mirrored at its own edges as Chrome mirrors a backdrop at the element's box), drawn in egui's
  pass rounded to the box, saturated 150 % on the encoded values, faded with the element's opacity. A frame without
  glass runs none of it; a minimized window runs no UI pass; the textures go after 5 s without glass. The backdrop is
  the scene only (not egui's own panels below). `--no-glass` (comparisons), `--glass-bench` / ui-script `glassbench`.
- **The classic stage** (settings environment 'classic', ?env= next to a replay: early.js envOverride): the pack
  embedded in the exe (334 KB; bsr-app's build.rs builds it with the bsr-classic library, the page gets its own copy
  from the bsr-classic binary: pack.js, it ships with the page, not on the data CDN); loaded through the player's
  existing environment stream; the Environment setting switches the replay playing to the chosen pack (main.js's
  listener); the game's view keeps the map's.
- **The settings panel's resets and hints** (panel.js Resets, index.html's hints): a changed row's ↺ after its label
  (its keys back to their defaults; not on rows a map's request holds), a section's Reset while one of its rows differs
  (the changed ones back, a toast "\"Visuals\" back to its defaults (2 settings)." with Undo for 8 s), the panes' static
  hints with their tab links (the Environment tab's map mods links while their tab shows). The player chip's flag
  (info.js renderPlayer #playerCountry).
- **Cinema, step 1** (bsr-shell cinema.rs = cinema.js's pure parts, fixtures tests/fixtures/js-cinema.json; app/cinema/;
  video.rs): the config (the map's files, the folder, else with the capability the mirror's file, then the BeatSaver
  zip's entry), the source (the viewer's local copy, the YouTube id through ytproxy at the Video quality, a direct
  file), one GET streamed through the app's HTTP client (Net::stream: 256 KB pieces as they arrive, the disk cache's
  copy in one piece, the cache written at its end). The proxy's files are fragmented MP4s, which Media Foundation's MP4
  source opens but reads nothing from (end of stream at once, byte stream or file, its content type set or not), so
  mp4.rs indexes the fragments as the bytes arrive and hands each fragment to Media Foundation's source reader as a
  small progressive MP4 of its own (no crate; one D3D11 device shared by the fragments' readers for hardware decoding,
  software without one; RGB32 out, swizzled to RGBA); a seek opens the fragment holding its target once its bytes are in.
  The first frame waits for the moov and the first needed fragment only. The decoder plays the page's <video> (a media
  clock; seeks land on the frame covering their target),
  the sync rules of cinema.js driving it, each new frame copied with queue.write_texture into the engine's video texture
  (bsr-player's existing pub API: Player::parts_mut -> Renderer.cinema.video_texture, set_cinema_video_ready / screen /
  env / brightness: no player or engine change), the scene override (Big Mirror outside the whitelist) unless the
  viewer chose a pack, the Cinema tab (its settings rows, the status, the offset steps). Not yet: the thumbnail still
  (i.ytimg.com is not among the app's hosts), the retry after a failure, the copy-free texture (step 2), range requests
  for a seek past the downloaded part (it waits for the download to reach it), Vivify's bundle videos, the other
  platforms' decoders (video.rs says so: no frames).

## 17. Sheet fixes, the hand-built tabs, Cinema's leftovers, streamed replays (Native 9, 11-22)

The proofs and numbers: docs/Progress.md "Native 9".
- **The first load's gesture** (main.js newLoad): a first load named with ?time= plays at once, and so does every load
  after the viewer's own gesture (hadGesture: a play / pause, a UI open, a leaderboard switch); the HUD's PAUSED follows.
- **Images**: GIF too (BeatLeader's animated avatars): the player chip / card play its frames by their delays, as the
  page's <img> (at most 200 frames, 128 px).
- **The hand-built tabs** (ui/panes.rs hand_built, ui/mod.rs special): Map view, Camera and Audio are the page's panes
  read from shared/settings-panel.json like the other tabs, with their own widgets (Item::Special, the file's specials)
  at their places: the notes' Auto-cut / Pass-through, the folder line and My maps…, the camera mode and presets, the
  volume mixer. Every row of the page's panes shows (the upright rows by Force look upright: Item::Row `when`), and
  panel.js's section Reset (selects last; the mixer's keys as KEY_ALIAS). The hit sound's Custom choice stays out (no
  file picker yet).
- **The Chroma tab** only on a Chroma map (viewer.js session: required / suggested / legacy lighting); the Chroma and
  Cinema tabs leave for Graphics on other maps and come back on the next such map (ui.js setChromaMap / setCinemaMap).
- **Colour presets** (colors.js): the Preset row (‹ select ›) over web/assets/color-schemes.json (embedded); a choice
  sets the scheme and the bright event colours (bsr-shell settings_apply brighten / hexToHSL / hslToHex), a scheme
  colour's input makes it 'custom'; selects with long lists scroll.
- **Cinema** (app/cinema/, video/, video/container/mp4/, net/):
  - the retry (cinema.js sourceFailed): an HTTP error answer is the host's refusal (its body's text, proxyReason's
    cleaning) and ends the video at once; any other failure tries again once per run and video after 1.5 s, then the
    video ends as the mod's without its file;
  - far seeks: the file's sidx places every fragment in the file; a seek whose bytes are more than 2 MB past the download
    opens a range request (`Range: bytes=<fragment>-`) on the same URL, its fragments indexed and decoded as they come
    (mp4.rs Fragmented::range / segment_of), dropped once the download itself reaches them; `--no-range-seek` waits as
    before;
  - Vivify's VideoPlayers (app/vivify_video.rs; vivify.js playVideos): each clip in a decoder of its own (MP4 / WebM by
    the clip's container, Media Foundation's content type), synced as VideoPlayerSyncController (the song's rate, a seek
    past 0.2 s, exact while paused), each new frame copied into the RenderTextures that show it (flipped, 8-bit or half
    float; a frame waits until its texture exists). **Blocked by the engine**: bsr-engine vivify_video.rs create_target
    makes no RenderTexture for a VideoPlayer's clip outside wasm (`Some(_) if cfg!(not(target_arch = "wasm32")) =>
    return None`: the material's default white stands in), so the app's decoded frames have nowhere to go. Proposed (not
    made): `pub fn set_video_targets(on: bool)` in vivify_video.rs (a static flag, false by default natively so bsr-shot /
    bsr-native stay as they are), create_target returning None natively only while it is off; bsr-app sets it at start;
  - measurements: video::STATS (ReadSample, the frame's lock, the swizzle, the fragments' files), the main thread's
    cinema_tick, the process's threads by name (platform::thread_cpu) in a "threads" event at exit.
- **Step 2, the copy-free texture (a proposal, not built)**. Where Cinema's 2.1 ms of process CPU per frame go (box,
  score 28823845 playing 50 s, 720p hardware decoding, 3,020 frames, 1,257 video frames): the decode thread 0.78 ms
  (ReadSample 0.55 ms and the swizzle 1.19 ms per video frame; the frame's lock to system memory 6.4 ms of mostly waiting
  per video frame), Media Foundation's and the driver's unnamed threads +0.58 ms, the main thread +0.51 ms (cinema_tick
  with the upload 0.23 ms, the rest drawing the screen). The copy-free path drops the readback, the swizzle and the
  upload: an expected ~1.0-1.3 ms of the 2.1 (the decode itself stays). The API it needs:
  - bsr-engine cinema.rs (the only engine change): `pub fn set_video_external(&mut self, device: &wgpu::Device,
    texture: &wgpu::Texture, view_format: wgpu::TextureFormat)`: the screens' bind group made from a texture created
    elsewhere (its size from the texture), `video_ready` as now; `video_texture()` stays for the copy path and the web.
    The app reaches it as today through Player::parts_mut (no player change), or a forwarding
    `Player::set_cinema_video_external` if wanted.
  - the app (no engine code): two or three BGRA textures shared by NT handle (D3D11_RESOURCE_MISC_SHARED_NTHANDLE),
    opened on wgpu's D3D12 device (`Device::as_hal::<Dx12>` -> ID3D12Device::OpenSharedHandle ->
    `hal::dx12::Device::texture_from_raw` -> `Device::create_texture_from_hal::<Dx12>`, view format Bgra8UnormSrgb);
    Media Foundation's D3D11 output (IMFDXGIBuffer's texture) into them with ID3D11VideoContext::VideoProcessorBlt; a
    shared ID3D12Fence (opened by ID3D11Device5::OpenSharedFence) signalled after each blit and waited on by the queue
    before the frame that samples it (`Queue::as_hal::<Dx12>` -> ID3D12CommandQueue::Wait); the windows crate's
    Direct3D12 features (MIT OR Apache-2.0). The Apple side later: CVMetalTextureCache -> `texture_from_raw` on Metal.
- **The replay streamed** (load.rs ReplayStream; loader.js streamReplay) unless downloadFilesFirst: with the score's
  offsets, range requests for the head, the tail (one frame early) and the frames at once; replay_head / replay_last_frame
  / replay_tail / replay_frames as their bytes come; ready READY_AHEAD (5 s) of frames past the start; then the custom
  data; a failure before ready downloads it whole; the whole file put together into the disk cache at the end (a cached
  replay is never streamed). The zip's song while it downloads is not native yet: on a slow link it now holds the start
  (score 4863480 at 10 Mbit/s: the first frame at 1.5 s streamed vs 3.0 s whole, the playback at 8.1 s both, waiting
  for the 7.6 MB song).
- **Proof switches**: `--fail-once <url part>` (a request fails once), `--net-throttle-mbps <n>` (every body through one
  paced link), `--no-range-seek`.

## 18. Vivify videos, Cinema's copy, streamed songs, the custom hit sound, the gap audit (Native 10, 11-22)

The proofs and numbers: docs/Progress.md "Native 10".
- **Vivify's video RenderTextures** (the coordinator's approved engine edit, bsr-engine vivify_video.rs only): a static
  `set_video_targets(on)` (AtomicBool, off by default); create_target makes a VideoPlayer's RenderTexture natively only
  while it is on. bsr-app main() turns it on (app/vivify_video.rs then copies each decoded frame into it); bsr-shot and
  bsr-native never do (their renders unchanged). The copy's flipped rows go through one reused buffer. The held shots
  also wait (at most 900 frames past --settle) until every clip shows the frame for the held time.
- **The decoder's frames** (video.rs): each Frame's buffer returns to its decoder thread's pool when dropped (a fresh 3.7
  MB buffer per 720p frame was fresh pages from the OS: most of Native 9's 1.19 ms "swizzle"); the output is RGBA where
  the video processor gives it (MFVideoFormat_ABGR32, defined in video.rs: the windows crate's metadata lacks it; the
  hardware path), with MF_MT_VIDEO_NOMINAL_RANGE 0-255 on the output type (without it the D3D11 video processor gives
  16-235), copied as it is (one memcpy when the pitch is the row); else RGB32 swapped a word at a time (the software
  path has no ABGR32). Both orders give the same bytes (the ignored test video.rs orders_agree on the box). `--video-bgra`
  forces RGB32 (proofs). A `videoOut` event names the order, the pitch and the first row's alpha once per process;
  video::STATS counts the copy, the RGBA frames and the reused buffers.
- **Keys**: a synthetic key press (winit's for a key held while the window got the focus back: the Esc that closed a
  file dialog) is ignored; it closed the settings panel too.
- **Streamed songs** (audio/mod.rs SongInput / SongPiece / SongReader; load.rs; loader.js fetchFolder / pushZipStream,
  streamed-song.js): unless downloadFilesFirst (or ?whole=1), the map folder's song streams from its URL as it downloads
  (song.url), and a zip downloads through Net::stream, pushed into the player piece by piece (map_zip_push; the preview's
  difficulty, the environment and map_ready per piece, as pushZipStream), its song entry streaming into the decode as it
  inflates (Player::song_bytes / song_done / song_restart: a wrong first guess starts a new stream). The decode thread
  reads the bytes as a file (Read + Seek over what has arrived, a read waits for its bytes): lewton decodes the Ogg pages
  as they come, the mixer plays the decoded part and stalls at its end (the song clock holds there), as the page's
  StreamedSong voice; a WAV waits for all of it; a download cut short plays as far as it came. The song's rate reaches the
  mixer by the decode (Decoded::Rate), so load_song never blocks the main thread. A zip's song not streamed comes whole
  once both the session and the whole zip are in (it was lost when the session came first). The map folder is complete
  once its files are in and its song streams (fetchFolder's rule). ?mirror=0: the zips only (loader.js `mirror`).
- **The custom hit sound** (hitsounds.js setupPicker): the Audio tab's Hit sound select has Custom again; its row (the
  page's #customHitSoundRow) shows for Custom: a button with the stored file's name (else "Choose file") opens the
  system's dialog (platform.rs FileDialog::HitSound: .mp3, .wav, .ogg); choosing Custom without a stored sound opens it
  at once, a cancel goes back to the choice before; the file's bytes are stored as the page stores them (hitSound in
  base64, hitsoundName written without listeners). Ogg and WAV decode (audio::decode_clip by the bytes); an undecodable
  file (MP3 natively) is dropped as the page drops one, with a notice.
- **The gap audit's small items built** (each the page's rule): the timeline's loaded part (#timelineBuffered: the
  streamed replay's frames and the decoded song's reach, white 0.28 under the played part, its title "Loaded: ..."); the
  Replay data rows only for a replay with their data (viewer.js session: eye tracking, ReeSabers' tricks); the Chroma
  tab's status line (viewer.js chromaStatus); the Camera tab in a map preview ("Player" and #cameraPreviewHint); the
  bar's playlist previous / next (#barPrevious / #barNext); the start page's Random replay (#startRandom: extras.js
  fetch(true)); the side views' fullscreen buttons (.orthoFullscreen, the Applier's toggle_fullscreen); ?whole=1 and
  ?mirror=0. The rest of the audit: docs/Progress.md "Native 10", "What remains"; the list as it stands after Native 11:
  section 19's end.

## 19. The audit's gaps (Native 11, 11-22)

The proofs and numbers: docs/Progress.md "Native 11". Every item is the page's rule; real input in the box's console
session (clicks at --ui-rects' places, keybd_event keys, the system's media keys, typing into the file dialog once it is
in front).
- **Colors tab** (panes.rs: the tab read with its own widgets at their places; bsr-shell settings_apply profile_unset_shows
  / colors_changed / colors_reset_values / profile_note): "Player's colors" after its hint (#profileColors: the replay
  player's nine profile keys as the page's .schemeGrid cells, labels and titles from settings-panel.json; an unset key
  shows colors.js UNSET_SHOWS dimmed with "(not set)", a set one its × clear; the grid at 0.55 while Apply player's
  settings is off; the note #profileColorsNote as a viewer who is not logged in sees it). A change or a × applies to this
  replay only (Applier.profile, the colours' call again): the save to the profile (PATCH /user) waits on the login.
  "Reset colors" (#resetColors) at the pane's end while a colour differs from its default or a profile key is set: the JS
  colours, the default scheme and the preset 'thefirst' written, the profile unset, every key applied (a null sync).
- **The start page's file button** (#startFile): the system's dialog with the island's ACCEPT types (Replays: .bsor,
  .bsortemp, .zip, .bplist, several; Maps: .zip), plus "A map's folder (its Info.dat)": a desktop's folder picked by its
  Info.dat. What is chosen opens as main.js openFiles (App::open_files, the drop's rule too): a .bsor with its zip or alone,
  else a .bplist, else a zip's preview, else a map's folder; else the page's "Drop a .bsor replay, a map .zip or a .bplist
  playlist". The open box closes on that load. (The folder-only button is gone.)
- **My maps' "Read the folder again"** (.localRefresh, maps-folder.js refresh): the shown kind's folder read again.
- **The playlist panel's tab** (#playlistToggle; ui.css #playlistPanel's transforms, 0.45 s): collapsed (settings
  playlistCollapsed) the panel slides out but its 28 × 56 tab on the window's edge, the chevron turned; with the controls
  hidden the panel and its tab go entirely (not before the first load, not under the open box).
- **The crash box's "Play on without Vivify"** on a load whose difficulty asks for Vivify content: the app again with the
  same arguments, --time and `--vivify 0` (the page's ?vivify=0: none of the map's Vivify content loads; a "vivifyOff"
  event); that load's crash box has Reload only.
- **The debug / test forms**: ?vivify=0; ?swap=0 (a map-view switch loads anew); ?watch=poll (watch.rs polls the files);
  ?diag=1 (main.js #hud: right 8, above the bar, "<env> · <song> · <player> · frame cpu <ms>" every 30 frames, the mean of
  the last 120 frames' CPU; "mainGap" events for frames more than 50 ms apart, at most 50); ?gpuLimits=default (as
  --default-limits; the "window" event names the limits); ?bundles=0|1 (Player::set_draw_bundles); ?cinemaVideo= (the
  only source: a URL, natively also a local file's path), ?cinemaYt= (another YouTube id through the same path),
  ?cinemaProxy= (another proxy base) in bsr-shell cinema::sources_with (unit test; no GET to another id or proxy made).
  Left out: ?bundles' WebKit default (natively the bundles, as the page off WebKit).
- **The settings panel's keyboard** (ui/focus.rs; panel.js and the browser's focus rules): the panel's controls in their
  order (the tabs, then the pane top to bottom), Tab / Shift+Tab (wrapping, the control scrolled into view), a switch's
  Space, a range's arrows / Home / End / Page keys (a tenth of the range, at least a step: Chromium's), a select's Space /
  Enter / F4 / Alt+arrow (its list: arrows, Page keys 8, Home / End, Enter / Space, Esc, Tab, typed letters within 700
  ms), Enter / Space on buttons (the tabs, Reset, ↺, the segments, the pills, the steppers, the hint links); every key is
  the panel's while one of its controls has the focus but Esc, the F keys and Ctrl combinations (main.rs wants_key); the
  focus ring (2 px accent, 1 px out) only when the keyboard moved the focus. Not by keyboard: the colour inputs (egui's
  picker button) and the Hit scores editor's chips, handles and bars.
- **A replay's map from CustomLevels first** (bsr-shell customlevels.rs: normalizeReplayHash, the named folders first,
  the hash cache with its pruning; bsr-app customlevels.rs: the search on a thread; load.rs load_map): the folder is My
  maps' CustomLevels (the chosen one, else the game the app finds); found, the map loads from there (load_local: its files,
  the song whole) and nothing of it is downloaded; not found, the network as before. The SongCore hashes are kept in
  local-hashes.json beside the settings ({<root>: {folderHashes, hashFolders}}; none with --no-save).
- **The OS's media controls** (integration/media_session.rs; extras.js MediaSession, info.js updateTitle): the window's
  SystemMediaTransportControls (ISystemMediaTransportControlsInterop::GetForWindow): Play / Pause toggle, Next / Previous
  (the playlist, else a random replay / the replay's start), Fast forward / Rewind (the arrow keys' step times the speed), a
  timeline seek; the display (title, artist, album as the page's MediaMetadata; the cover from the bar's bytes through a
  COM memory stream: no request of the system's own), the status, the rate and the timeline (on changes, every second
  while playing); minimized too. The windows crate's features Foundation, Media, Storage_Streams, Win32_System_WinRT (MIT
  OR Apache-2.0; the lock unchanged). The Mac: later (nothing sent).
- **The Hit scores editor's Advanced form** (ui/hsv.rs advanced_form; bsr-shell hsvedit.rs ADV_LISTS, DISPLAY_MODES,
  adv_*): hit-scores-ui.js renderAdvanced's fields between HSV's state and the preview: Display mode, Intermediate updates,
  Assume max post swing, Fixed position / Target offset (a switch and x / y / z), the time dependence's decimals and ×10^,
  the lists (judgments, chain heads, the chain link display, the four score parts with "in the config", the bad cut
  displays with their type, the misses, the two "Random ... texts" switches): each row's from, text, colour and its 4th
  value, fade, Up / Remove, Add; read-only on a built-in. A number commits on Enter / leaving its field (the page's on each
  input).

### The page vs the app after Native 11 (Native 10's audit, updated; Native 12's: section 20's end)
- **Built** (Native 10, 11): the timeline's loaded part, the Replay data rows' gate, the Chroma tab's status, the Camera
  tab in a map preview, the bar's playlist previous / next, the start page's Random replay, the side views' fullscreen
  buttons, ?whole=1 / ?mirror=0 (Native 10); Reset colors, the start page's file button, My maps' refresh, the playlist
  panel's tab, the crash box's "Play on without Vivify", the debug forms, the Player's colors section (view and apply), the
  settings panel's keyboard, the map from CustomLevels first, the OS's media controls (Windows), Advanced's
  field-by-field form (Native 11).
- **Left, waiting on nothing** (small): the colour inputs and the Hit scores editor's chips / handles / bars by keyboard,
  and the region boundaries' arrow keys (hsv-editor.js); the page's "Map was not found in saved CustomLevels folder. Drop
  the replay with its map zip" after a vain search when the downloads fail too (natively the download's own message).
- **Waiting on the user**: the start page's environment screenshots (web\assets\env-shots: 7.5 MB in the exe or a host,
  and a WebP decoder); the Cinema thumbnail (i.ytimg.com); MP3 / FLAC songs and hit sounds (a decoder's licence); the
  installer / updates / signing; cache eviction's real-removal proof; Cinema step 2 (shelved: 0.3-0.5 ms at 720p).
- **Waiting on the login**: the Player's colors saved to the viewer's own profile (PATCH /user); the BeatLeader account's
  hit score configs (#hsvServer); randomScoreSource friends / own; the playlists' BeatLeader parts (title / description,
  visibility, role, votes, map options, BeatLeader playlists in "Add to playlist", "New replay playlist"); the login itself.
- **Waiting on the page**: the heart rate (HeartBeatQuest: the page draws none either).
- **Waiting on the Mac**: AVFoundation for Cinema and Vivify's videos; the file dialogs (the start page's file button, the
  custom hit sound, the Files tab); the media controls (MPNowPlayingInfoCenter / MPRemoteCommandCenter).
- **Not ported by design**: the overlay / iframe mode (#miniChrome, overlayCollapse / overlayClose, ?overlay) and its
  autoplay warning (the website's embed); ?bundles' WebKit default (natively bundles, as the page off WebKit).

## 20. Environment screenshots, the Cinema thumbnail, cache eviction, the small leftovers (Native 12, 11-22)

The proofs and numbers: docs/Progress.md "Native 12". Real input in the box's console session (clicks at --ui-rects'
places only where the window under the point is the app's own, keybd_event keys only while the app is in front).
- **The environment screenshots** (app/env_shots/, ui/envbg.rs; env-shots.js, islands/start background, main.js
  LoadingBackground, ui.css .startBg / #loadBg): the deployed page's own https://replayx.beatleader.com/assets/env-shots/
  (manifest.json, WebP `large` 1920 x 1080 / `small` ~960) through the app's HTTP client on threads of their own outside
  the request pool (Net::get_aside: a load's requests never wait behind a picture); the manifest asked for only once a
  picture is wanted, once per run (kept in memory: the host answers it max-age=0), the pictures in the disk cache (by URL:
  a picture re-shot under the same name stays the cached copy until evicted); one picture at a time; `large` when the
  window's larger side in points times min(2, its pixels per point) is over 1100. Decoded by the image crate's webp
  feature (image-webp 0.2.4, MIT OR Apache-2.0; quick-error 2.0.1, MIT/Apache-2.0) with the CSS filters baked in on a
  worker thread (Chrome filters the encoded values): the start page's blur(6px) brightness(0.55) saturate(1.1) for a
  cover of the window 24 px past each edge (three box blurs per axis, as Skia), the loading screen's brightness(0.7).
  - The start page: while nothing is loaded a random picture behind the open box (#startPage's #0c0b14 under it, faded in
    over 900 ms, the overlay rgba(5, 5, 10, 0.5) over it); the open box's glass shows the page behind the card instead of
    the scene (glass::BACKDROP: that composite through blur(18px) saturate(150%), made at half size with the picture).
    Chrome blurs a backdrop inside the card's box only (mirrored at its edges); the app's precomputed blur reaches past
    it, a difference within ~2 sigma of the card's edges. The open box over a load keeps the dimmed scene (the app keeps
    the load where the page's Home stops it).
  - The loading screen: from a load's start (not in the held / benchmark views, nor for a switch that keeps the song;
    again at an unswap) until its first frame: a random picture 300 ms after the start, then the map's own environment's
    once the load names it, the two layers crossfading over 900 ms (drawn additively, which is the page's group
    opacity exactly), in over 250 ms, out over 600 ms; on the root layer, under the status and every panel.
- **The loading screen's other parts** (the coordinator's addition after checkpoint 1):
  - main.js loadingText / hud.js's DOM texts (ui/loadtext.rs; bsr-shell hud.rs MsdfFont::dom_text): "Downloading
    replay..." / "Downloading map..." / "Downloading song..." while a load has no session ((0, 1.7, 0.999), wrapCount 16,
    width 0.65), and "CLICK ANYWHERE TO PLAY" while a ready load waits for a click: the Teko-Bold MSDF atlas as the page's
    alpha canvas (bsr_player::msdf_alpha), the text drawn into a canvas of k px per font unit (quarter octaves; each glyph
    area-averaged), placed through the camera by its corners (hud.js place), #FAFAFA;
  - main.js status() (#loading, top right): the loader's message until playback, then the replay's frames still coming
    and the song's decoded part, before the session "replay…" / "replay frames…", "map…", "environment <pack>…"; beside
    the playlist's panel (.playlistOpen: right 372 px; at most 640 px wide: top 72 px);
  - ui.js loaded(): the bar (#controls.challengeLoaded) shows from the first session on (never taken off; Home and the
    side views' buttons follow the controls as before).
  - (After checkpoint 2) "environment <pack>…" shows while the pack loads: with --data-dir it is a local file read in
    ~0.2 s, so the sheets' throttled page kept it and the app did not (timing; a held pack shows it). The intro / outro
    skip reads song.js's duration: a streamed song's is the map's songDuration known ahead, else its decoded part so far
    (StreamedSong.duration); the app read 0 until the whole song was in, so "Skip intro (i)" was missing while it streamed.
- **The Colors tab's scheme** (panes.rs scheme_cells, ui/mod.rs "colors-scheme"; colors.js, ui.css .schemeGrid,
  #colorOverrideDetails.off, .notesOnly .lightsColor): the seven scheme colours as the page's grid of cells (the colour
  input over its label, 96 px at least), not rows; the Override and Preset rows and the grid at 0.4 without the pointer
  while Override default colors is off (a disabled egui Ui: x0.5, then x0.8; the app's dimmed controls ignore the
  keyboard too, where the page's pointer-events: none leaves its keyboard); the lights' cells at 0.35 for Notes only.
- **The Cinema still** (app/cinema/still.rs; cinema.js thumbnailImage / coverCrop / stillReady): a YouTube video's thumbnail
  from i.ytimg.com (oar2.jpg, else maxresdefault.jpg, else mqdefault.jpg: the page's order, one image per video; the disk
  cache), decoded on a thread, cropped to the screen's aspect into the engine's still texture (Player::parts_mut ->
  Renderer.cinema.still_texture / still_ready, set_cinema_still_shown: no engine change), shown before the video's first
  frame and while a failed video waits for its retry (cinema.js's `broken` frame rules), dropped at close.
- **Cache eviction** (net.rs): the guard (eviction_root, evictable): the root must be a real folder (not a link, a
  junction or another reparse point: else the pass is refused, a "cacheEvictRefused" event), each planned name a bare
  file name whose canonical path's parent is the canonical root and which is no link or reparse point (else kept, a
  "cacheEvictKept" event); each removal a "cacheEvicted" event (name, bytes, last use). A streamed read from the cache
  (a song, a video) now touches its last use as run()'s reads do. --cache-evict-at <s> delays the start's pass (proofs).
- **The keyboard** (ui/focus.rs, widgets::colour_input, ui/hsv.rs; hsv-editor.js): the colour inputs in the panel's order
  (Enter / Space open egui's picker, as <input type=color> opens the browser's), the Hit scores editor's region
  boundaries (role=slider: ← / ↓ a step down, → / ↑ up, Shift five, the focus kept on the redrawn bar; a pointer press
  takes no focus, as the page's preventDefault), its chips' box (Delete / Backspace removes the selection) and each chip
  (Enter / Space its click, Shift extending; Alt + ← / → from a chip or the box moves the selection, the focus then on its
  first chip). The region bars take no focus on the page either. After Enter on a chip the page's re-render drops the
  focus (to the document); the app keeps it on the chip. The panel's Tab is kept from egui (ui/mod.rs run): egui's own
  focus navigation moved its keyboard focus into the editor's number fields, which then took the arrows and Delete.
- **The CustomLevels message** (load.rs map_net_failed; loader.js loadMap's catch): when the map's downloads fail, the
  CustomLevels folder is searched once more (the page asks for its read permission then): found, the map loads from
  there; a folder searched in vain: "Map was not found in saved CustomLevels folder. Drop the replay with its map zip";
  no folder: the download's own message.
- **Proof switches**: --env-shot-first (every random environment picture is the first one: the page's Math.random() =
  0), --hold-request <url or path part> (such requests and data files never answer: the page's held requests),
  --cache-evict-at <s>, --window-pos X,Y; with --ui-rects the open panel's keys are logged ("panelKeys", "hsvKeys").

### The page vs the app after Native 12 (the list, updated; Native 13's: section 21's end)
- **Built** (Native 10-12): the timeline's loaded part, the Replay data rows' gate, the Chroma tab's status, the Camera
  tab in a map preview, the bar's playlist previous / next, the start page's Random replay, the side views' fullscreen
  buttons, ?whole=1 / ?mirror=0 (Native 10); Reset colors, the start page's file button, My maps' refresh, the playlist
  panel's tab, the crash box's "Play on without Vivify", the debug forms, the Player's colors section, the settings
  panel's keyboard, the map from CustomLevels first, the OS's media controls (Windows), Advanced's field-by-field form
  (Native 11); the environment screenshots (the start page, the loading screen), the Cinema thumbnail, cache eviction's
  real removal (proven on a throwaway root), the colour inputs and the HSV editor's boundaries / chips by keyboard, the
  CustomLevels "not found" message, the loading screen's texts, status lines and the bar's first-session rule, the
  intro skip while the song streams, the Colors tab's scheme grid and its Override details' dimming (Native 12).
- **Left, waiting on nothing**: the start card's backdrop blur at its edges (Chrome mirrors inside the card's box; a
  per-card GPU blur of the start page's composite would match it).
- **Waiting on the user**: the installer / updates / signing; Cinema step 2 (shelved: 0.3-0.5 ms at 720p).
- **Decided**: MP3 / FLAC songs and hit sounds stay silent (no decoder; the user, 11-22): the load's status and the log
  say so once.
- **Waiting on the login**: the Player's colors saved to the viewer's own profile (PATCH /user); the BeatLeader account's
  hit score configs (#hsvServer); randomScoreSource friends / own; the playlists' BeatLeader parts (title / description,
  visibility, role, votes, map options, BeatLeader playlists in "Add to playlist", "New replay playlist"); the login itself.
- **Waiting on the page**: the heart rate (HeartBeatQuest: the page draws none either).
- **Waiting on the Mac**: AVFoundation for Cinema and Vivify's videos; the file dialogs (the start page's file button, the
  custom hit sound, the Files tab); the media controls (MPNowPlayingInfoCenter / MPRemoteCommandCenter).
- **Not ported by design**: the overlay / iframe mode (#miniChrome, overlayCollapse / overlayClose, ?overlay) and its
  autoplay warning (the website's embed); ?bundles' WebKit default (natively bundles, as the page off WebKit).

## 21. The Mac app: video, file panels, media controls, Open With, the hidden window, test 2 (Native 13, 11-23)

The proofs and numbers: docs/Progress.md "Native 13". Every Mac run was silent (`--audio null`: no output device opened)
and took no focus (offscreen from SSH, or `open -g` + --no-activate: an accessory app; the frontmost app sampled
through the runs stayed the user's); no OS-level input; no panel or alert shown on the Mac's screen.
- **Video on macOS** (platform/apple/video/; video/container/mp4/, video/container/webm/; video/): VideoToolbox's VTDecompressionSession fed with the
  coded samples (no AVPlayer), behind video.rs's VideoElement as Media Foundation is on Windows:
  - the fragment loop (Native 8/9: the fragments indexed as the download arrives, far seeks by range requests) is one
    generic `stream<F: Fragments>` now; Windows' segments are Media Foundation's progressive files as before, macOS's
    are a fragment's samples into one session for the whole file (mp4.rs Fragmented::entry / samples: the avcC, the
    edit list's start, each sample's place and times);
  - H.264 (avc1 / avc3): the format description from the avcC's parameter sets; a progressive MP4 (a Vivify clip, a
    local video) from its sample table (mp4.rs progressive_track: stts, ctts, stss, stsz, stsc, stco / co64);
  - VP9 in WebM (webm.rs: an EBML / Matroska demuxer, no crate; the VP9 keyframe header's colour config): Apple's
    supplemental VP9 decoder (VTRegisterSupplementalVideoDecoderIfAvailable), its vpcC from the header and the track's
    Colour. Wired, not proven (no map at hand has a VP9 clip);
  - **not on the Mac: VP8** (43a4a's clip): macOS has no VP8 decoder; the clip's screens stay blank and the log says why
    ("vivifyVideoFailed": "the clip is VP8 (WebM), which macOS has no decoder for"). A VP8-only libvpx build (BSD) is
    the coordinator's later question to the user. AV1 / HEVC: not wired (no map at hand uses them);
  - synchronous decoding (no asynchronous / temporal flags); frames out in presentation order (a reorder by the samples'
    own times: a frame leaves once no sample still to decode shows before it); a seek decodes from the sync sample
    before its target without output (DoNotOutputFrame); frames at the presentation size (the pixel aspect applied:
    4d482's 720 x 480 clip comes out 853 x 480, Media Foundation's 854);
  - the output: 32BGRA (the M1 refuses 32RGBA: kCVReturnInvalidPixelFormat at the first frame, remembered for the
    process) read out of the locked CVPixelBuffer with the BGRA -> RGBA swap into the decode thread's buffer pool; then
    the same Renderer.cinema.video_texture / Vivify RenderTexture copies as on Windows (no engine or player change);
  - the held shots wait for Cinema's frame too (App::cinema_settled, as Vivify's); held Cinema shots need
    `--set cinemaVideos=true` (the held view's game settings turn Cinema off).
- **The file panels** (platform.rs file_panel, PanelSpec): NSOpenPanel / NSSavePanel, modeless
  (beginWithCompletionHandler) on the main thread, for every FileDialog: the same titles and types as Windows' dialogs
  (UTType by extension; .bsor is the bundle's exported com.beatleader.replay.bsor), a map's folder chosen as a folder
  (public.folder among the types, set before the panel's choices: canChooseDirectories read back false otherwise), the
  save panels' file names. `--dialog-proof "a|b|..."` (proofs): each panel made, configured and read back
  ("dialogProof"), never begun; its completion's handling runs with the next answer (`cancel`: none). ui-script
  `dialog:<Kind>` sends a dialog's action (its button's).
- **The media controls** (platform/apple/now_playing.rs): MPRemoteCommandCenter (toggle / play / pause, next / previous, skip forward /
  back, the playback position) and MPNowPlayingInfoCenter (title, artist, album, the artwork from the bar's cover bytes
  through NSImage, duration, elapsed time, rate; playbackState), by Windows' rules (the shared update logic; the
  handlers run on the main run loop). Automated Mac runs register nothing unless `--media-controls` (registering takes
  the media keys from the user's own player); `--media-readback <s,...>` logs what the system holds ("mediaReadback").
- **Finder's Open With / a double-clicked .bsor** (platform.rs open_docs): an NSAppleEventManager handler for 'aevt' /
  'odoc' (a define_class! object), installed from NSApplicationWillFinishLaunchingNotification, so it replaces
  NSApplication's own (which answers "cannot open files in this format" for winit's delegate) before the launch's own
  open-documents event; winit's delegate is untouched. The files go the drop's way (App::open_files: a .bsor alone or
  with its zip, a zip, a folder, a playlist), at the launch and while the app runs.
- **The hidden / covered window's loop** (main.rs): winit's Occluded, or NO_IMAGE_PARK (3) frames in a row without a
  surface image (a hidden macOS window's layer gives no drawable, at once), parks the loop as Windows' minimized one:
  no frame drawn, the app's logic every 10 ms (hidden_tick: the loads, the hit sounds' plan, the media controls; now
  also the ui-script and the opened files), another draw tried every PARK_RETRY (250 ms). `--no-park` (proofs) keeps
  the loop as it was. Windows: unchanged in effect (minimized as before; Outdated / Lost still reconfigure).
- **CPU by thread on macOS** (platform.rs): process_cpu_seconds (getrusage) and thread_cpu (task_threads +
  THREAD_EXTENDED_INFO: the pthread names), so the "threads" and "loop" events have numbers on the Mac too.
- **Test 2 for the Mac**: the universal bundle as Release 1 built it (both slices with MACOSX_DEPLOYMENT_TARGET=11.0,
  lipo, Info.plist com.beatleader.replay 0.1.0 / 2, AppIcon.icns, ad-hoc signed with the hardened runtime), the version
  label "0.1.0 test 2", the zip with README.txt and THIRD-PARTY-NOTICES.txt (Release 1's generator, macOS targets);
  ~/bsrr/native13/sign-and-notarize-test2.sh does Release 1's signing steps on it (the user runs it in Terminal).
- **New dependencies** (macOS only; Zlib OR Apache-2.0 OR MIT): objc2-core-media, objc2-core-video,
  objc2-video-toolbox, objc2-media-player, objc2-uniform-type-identifiers 0.3.2; objc2-core-foundation 0.3.2 (already
  in the lock) as a direct dependency; new features on objc2-foundation / objc2-app-kit 0.3.2.

### The page vs the app after Native 13 (the list, updated; Native 14's: section 22's end)
- **Built** (Native 10-12): as section 20's list. (Native 13) the Mac: Cinema's and Vivify's videos (H.264; VP9
  wired), the file panels, the media controls, Finder's Open With, the hidden window's pacing.
- **Left, waiting on nothing**: the start card's backdrop blur at its edges.
- **Waiting on the user**: the Windows installer / updates / signing; the Mac's test 2 signing and notarization
  (sign-and-notarize-test2.sh in Terminal; Apple enabling notarization for the team); the Mac checklist (the real file
  panels, the media keys and Now Playing, Finder's Open With, Gatekeeper after signing); Cinema step 2 (shelved); a VP8
  decoder for the Mac (libvpx, BSD: the coordinator's question).
- **Decided**: MP3 / FLAC songs and hit sounds stay silent (no decoder; the user, 11-22).
- **Waiting on the login**: the Player's colors saved to the viewer's own profile (PATCH /user); the BeatLeader
  account's hit score configs (#hsvServer); randomScoreSource friends / own; the playlists' BeatLeader parts (title /
  description, visibility, role, votes, map options, BeatLeader playlists in "Add to playlist", "New replay
  playlist"); the login itself.
- **Waiting on the page**: the heart rate (HeartBeatQuest: the page draws none either).
- **Not on the Mac**: VP8 video clips (no system decoder: blank, said in the log); mathematical alphanumerics in titles
  (no fallback font: boxes); the game install's lookup for My maps (Beat Saber is Windows-only: "Choose folder").
- **Not ported by design**: the overlay / iframe mode (#miniChrome, overlayCollapse / overlayClose, ?overlay) and its
  autoplay warning (the website's embed); ?bundles' WebKit default (natively bundles, as the page off WebKit).

## 22. Linux and the AppImage (Native 14, 11-23)

The proofs and numbers: docs/Progress.md "Native 14". Built and proven on the user's Linux box "trainer" (Ubuntu
22.04.5, kernel 6.8, GNOME on Xorg, RTX 3090 with NVIDIA 580.178.04, Vulkan 1.3.204), every run muted (`--audio null`)
and inside its own folder (HOME and the XDG folders pointed there). The platform code sits behind the same interfaces as
Windows' and the Mac's (platform/, integration/media_session.rs, video/, ui/style.rs, local_maps/, net/, main.rs),
cfg(target_os = "linux"); platform/linux/ and its mpris.rs are new.
- **The window and the GPU**: winit 0.30 with its X11 and Wayland backends (both in the binary; their libraries are
  dlopened from the system: libX11 / libxkbcommon / libwayland-client), wgpu on Vulkan (the loader dlopened). The
  window's class / app id is com.beatleader.replay (WindowAttributesExt{X11,Wayland}::with_name), so the dock matches
  the .desktop file; the X11 icon from web/assets/img/favicon-128.png. Proven on Xorg; **Wayland is unproven** (no
  Wayland session on the box): the testers' part.
- **The hidden / minimized window**: a minimized window parks as on Windows (winit's is_minimized works on X11); a
  hidden (unmapped) one parks too (is_visible() false: X11 sends no Occluded), unless --no-park. A Wayland surface that
  gives no image parks by Native 13's no-image rule. ui-script `window:min|restore|hide|show` (proofs: the app acts on
  its own window, no input to the desktop).
- **Audio**: cpal 0.18's PulseAudio host (its `pulseaudio` feature: the pulseaudio crate, a pure-Rust client of the
  protocol, no libpulse) wherever a PulseAudio or pipewire-pulse server answers ($PULSE_SERVER / $XDG_RUNTIME_DIR's
  pulse/native socket), so the sound follows the desktop's default output like a browser's; ALSA otherwise (alsa-sys
  links libasound.so.2, the system's). Why not ALSA first: its `default` reaches the sound server only through
  PipeWire's / PulseAudio's ALSA plugin, which a system may lack (a PipeWire box without
  /etc/alsa/conf.d/99-pipewire-default.conf played to card 0, a USB device, while every PulseAudio-API app was heard).
  The sink reports its hardware format (s32le), the stream asks for f32 and the server converts. The buffer is fixed
  at 20 ms periods (a 40 ms target): the server's default kept ~2 s of mix ahead of the speakers (the clock log's
  playback lead 1979 ms, now 29 ms; ALSA's 5 ms), so pauses and seeks were heard 2 s late. Building needs
  libasound2-dev's alsa.pc (on trainer: the .deb extracted into a sysroot, no root). New lock entries: pulseaudio 0.3.2
  (MIT), enum-primitive-derive 0.3.0 (MIT), futures / -channel / -executor / -macro / -sink 0.3.34 (MIT OR
  Apache-2.0).
- **TLS**: ureq 3 over rustls 0.23 with ring 0.17 and the system's root certificates (rustls-native-certs 0.8:
  SSL_CERT_FILE / SSL_CERT_DIR, else the distribution's bundle), never the distribution's OpenSSL, whose versions differ
  across distributions. Windows and macOS keep native-tls (the ureq dependency split by target in Cargo.toml).
- **The per-user folders**: XDG, under the name "beatleader-replays": $XDG_CONFIG_HOME (~/.config) settings.json /
  state.json, $XDG_CACHE_HOME (~/.cache) the cache, $XDG_STATE_HOME (~/.local/state) bsr-app.log / crash.log. A plain
  lower-case folder name is what Linux programs use there; the reverse-DNS com.beatleader.replay names what wants an id
  (the .desktop file, the icon, the MIME package, MPRIS' DesktopEntry, a Flatpak app id later, whose sandbox would hold
  these folders under its own id anyway).
- **Fonts**: the system's, through fontconfig's fc-match (a child process: "sans-serif:weight=80 / 180 / 200"; one
  variable file for all three gets its wght axis at 400 / 600 / 700), files mapped into memory (libc mmap, as on the
  Mac); CJK fallbacks fc-match "sans-serif:lang=zh-cn / ja / ko", kept only when the font covers the language (Noto Sans
  CJK's faces on Ubuntu); DejaVu Sans for symbols when it is not the UI's own font. Without fontconfig: DejaVu Sans,
  Noto Sans or Liberation Sans from their usual folders; none of them: the app runs without its UI and says why (a
  distribution without any font has no desktop to show the window on either). On trainer: DejaVu Sans (no semibold:
  its Bold) + Noto Sans CJK SC / JP; mathematical alphanumerics show boxes (as on the Mac).
- **File dialogs**: the XDG desktop portal's FileChooser over the session bus (zbus 5, pure Rust: no libdbus):
  OpenFile / SaveFile with Windows' titles and filters (PortalSpec; a map's folder picked by its Info.dat as on Windows;
  the folder dialog with directory=true), the request's path (from the handle_token) subscribed to before the call, the
  Response's file:// URIs percent-decoded into paths; the parent window "x11:<XID>" (Wayland: none, xdg-foreign not
  wired). `--dialog-proof` as on the Mac (the request logged, never sent, its completion run with the given paths),
  plus `portal:<s>`: the real dialog shown, closed by the app after s seconds (Request.Close).
- **Media controls**: MPRIS on the session bus (org.mpris.MediaPlayer2.beatleader_replays, or .instance<pid>;
  /org/mpris/MediaPlayer2): the root interface (Identity, DesktopEntry) and the Player (PlayPause / Play / Pause / Stop,
  Next / Previous, Seek / SetPosition; Metadata: title, artist, album, length, artUrl (the cover's bytes as a file:// in
  the cache folder); PlaybackStatus, Rate, Position; the app sends PropertiesChanged and Seeked). Automated Linux runs
  register it only with --media-controls (as on the Mac: it takes the desktop's media keys).
- **Links**: xdg-open (https only). **The clipboard**: arboard 3 (X11's CLIPBOARD; under Wayland through XWayland).
- **My maps**: Beat Saber under Proton in a Steam library: Steam's roots (~/.steam/steam, $XDG_DATA_HOME/Steam,
  ~/.local/share/Steam, ~/.steam/debian-installation, the Flatpak's ~/.var/app/com.valvesoftware.Steam/.local/share/Steam,
  the Snap's ~/snap/steam/common/.local/share/Steam) -> steamapps/libraryfolders.vdf (the library holding app 620980
  first) -> steamapps/common/Beat Saber/Beat Saber_Data; then BSManager's ~/BSManager/BSInstances; else "Choose folder".
- **Video (Cinema, Vivify)**: no system decoder is guaranteed on Linux, so this round decodes none: video.rs NO_DECODER
  says why. Cinema then fetches nothing from ytproxy, keeps the thumbnail on its screen (the frame rules run as for a
  failed video waiting for its retry) and its tab's status reads "The YouTube video <id> cannot play: no video on Linux
  yet: this build has no video decoder (the thumbnail shows)"; Vivify's clips fail with the same reason in the log
  (vivifyVideoFailed), their screens blank. The options are below; none is added.
- **The crash box's Reload** inside an AppImage relaunches $APPIMAGE (the .AppImage file), not the binary in the
  mount, which goes away with this process.
- **The AppImage** (crates/bsr-app/linux: AppRun, com.beatleader.replay.desktop, com.beatleader.replay.xml (the
  application/x-bsor type: *.bsor, *.bsortemp), build-appimage.sh): an AppDir with AppRun (exec
  usr/bin/beat-saber-replayer), the stripped program, the .desktop file (root + usr/share/applications), the icon
  (favicon-196: root + .DirIcon; favicon-128 in hicolor), the MIME package, THIRD-PARTY-NOTICES.txt in usr/share/doc;
  packed by appimagetool 1.9.1 with the static type2-runtime 20251108 (pinned files, SHA-256s in Progress.md). Nothing
  but the program is bundled: libc, libasound, Vulkan, X11 / Wayland are the system's. The binary needs glibc 2.35 (its
  newest symbol version; built on Ubuntu 22.04): Ubuntu 22.04+, Debian 12+, Fedora 36+, openSUSE Tumbleweed, current
  Arch and its derivatives; not RHEL 9 (2.34), Debian 11, Ubuntu 20.04. The runtime needs no libfuse2 (libfuse 3 is
  linked into it), only fusermount3 / fusermount; --appimage-extract-and-run works without FUSE. The runtime's parts
  (libfuse: LGPL-2.1) have their own section in the notices (the coordinator's OK, 11-23).
- **New dependencies** (Linux target only): rustls 0.23.46 (Apache-2.0 OR ISC OR MIT), ring 0.17.14 (Apache-2.0 AND
  ISC), rustls-native-certs 0.8.5 (Apache-2.0 OR ISC OR MIT), zbus 5.19.0 (MIT), arboard 3.7.0 (MIT OR Apache-2.0),
  libc 0.2.191 (already in the lock); ureq's rustls-no-provider feature. 44 new lock entries, none moved.

### Linux video: the options (the user's choice; none added)
| option | what | licence | shipped size | covers | the catch |
|---|---|---|---|---|---|
| a. the system's FFmpeg, dlopened | libavformat / libavcodec / libswscale (.so.58 to .so.62) loaded at run time through our own small FFI | LGPL-2.1+ (GPL-2+ where the distribution builds it so: Debian / Ubuntu do); nothing shipped | 0 | H.264, VP8, VP9, AV1 (software; VA-API through FFmpeg optional) | not installed everywhere; Fedora's ffmpeg-free has no H.264 (RPM Fusion's has); the structs' ABI differs per major version |
| b. the system's GStreamer, dlopened | playbin + appsink | LGPL-2.1+ (gstreamer-rs bindings MIT / Apache) | 0 | what plugins are installed (gst-libav, openh264, va) | H.264 plugins missing on many installs; linked normally the app would need GStreamer to start |
| c. an `ffmpeg` process | the CLI decoding to raw RGBA over a pipe | the user's own binary (GPL / LGPL); nothing shipped | 0 | as a. | ffmpeg must be installed; a process per video |
| d. bundled software decoders | openh264 (H.264), libvpx (VP8 / VP9, decoder only), dav1d (AV1) | BSD-2 / BSD-3 / BSD-2 | ~1 / ~1.5 / ~1.5 MB | every codec maps use | H.264 patents: Cisco's patent cover applies only to its own downloaded binary, not one we build |
| e. VA-API directly | libva (dlopened) with our own H.264 / VP9 parsing and reference frames | MIT | ~0 | hardware on Intel / AMD (Mesa); NVIDIA only through the community nvidia-vaapi-driver | large; no software fallback |
| f. Vulkan Video | VK_KHR_video_decode_h264 / _vp9 / _av1 on the device wgpu already has | none (patents aside) | 0 | recent NVIDIA, RADV, ANV drivers | large; driver coverage uneven; needs raw wgpu-hal / ash access |

My suggestion: a. (with c. as its fallback) for coverage at no shipped size, or d.'s libvpx alone if Vivify's VP8 / VP9
matters more than Cinema's H.264 (it would also be the Mac's VP8 answer).

### The page vs the app after Native 14 (the list, updated; Native 15's: section 23's end)
- **Built** (Native 14): Linux: the window (X11; Wayland compiled in), Vulkan, ALSA, rustls, the XDG folders, the
  system's fonts, the portal's file dialogs, MPRIS, xdg-open, the clipboard, the Proton lookup, the parked hidden
  window, the x86_64 AppImage (test 2).
- **Left, waiting on nothing**: the start card's backdrop blur at its edges.
- **Waiting on the user**: Linux video (the options above); the Windows installer / updates / signing; the Mac's test 2
  signing and notarization and its checklist; Cinema step 2 (shelved); a VP8 decoder for the Mac.
- **Waiting on testers**: Wayland (GNOME, KDE, wlroots), AMD / Intel GPUs, other distributions, the real portal
  dialogs' choices, the media keys through the desktop, the .bsor type through an AppImage integration tool.
- **Decided**: MP3 / FLAC songs and hit sounds stay silent (no decoder; the user, 11-22).
- **Waiting on the login**: as section 21's list.
- **Waiting on the page**: the heart rate.
- **Not on the Mac / Linux**: VP8 clips on the Mac; any video on Linux (this round); mathematical alphanumerics in titles
  (no fallback font on either); on the Mac the game install's lookup.
- **Not ported by design**: the overlay / iframe mode and its autoplay warning; ?bundles' WebKit default.

## 23. Testers' feedback on test 2 (Native 15, 11-23)

The proofs and numbers: docs/Progress.md "Native 15". Windows proofs: the box, real input. Linux: trainer's X11, the
app's own automation. Mac: the M1, `open -g` / offscreen.
- **Home** (index.html #homeButton, ui.css #homeButton, main.js goHome -> showStartPage):
  - The button now reads "Home" with icons.js's house and the hint "Home: the start page". It sits top left with the
    bar, fades and slides with it, and is never on the start page. At 520 px wide or less it shows the icon alone.
  - Before, it read "Open" and opened the open box over a load that kept playing.
  - A click runs App::go_home:
    - the load is dropped (its loader, requests, watcher and Vivify conversion);
    - the song is paused and released, and the player is reset to no session;
    - the per-load parts start over: hit sounds, replay player, intro skip, random replay, map settings and JD;
    - the preview's game view and cameras are reset, and the serial is bumped, so Cinema and Vivify's videos close at
      their next tick;
    - the playlist panel leaves (onReplayUnload({}));
    - the UI's panels close. With nothing loaded, the start page shows: the open box and a new environment picture.
  - The page's middle / modified click (a new tab) has no counterpart in a one-window app. Ctrl+O still opens the open
    box over a load (the app's own shortcut).
- **Popups close as the page's** (ui/mod.rs Ui::outside, Places). Each frame records where the open popups, and what
  keeps them open, are drawn. The next frame's press or click is judged against those rects, by each popup's rule:
  - selects (the settings panel's, the playlist panel's, the Hit scores editor's dropdowns: hsv::OPEN_PLACES): a press
    outside the box and its list, a wheel outside the list, or the window's blur (panel.js Dropdown);
  - the settings panel, the speed / volume popovers and a pinned card: a click (press and release) outside the panel,
    the gear, the popovers with their buttons, and the chips with their cards (ui.js's document click: closePanels);
  - the leaderboard (with its button) and the difficulty picker (with the preview chip): a press outside them
    (leaderboard.js, preview-ui.js);
  - the context menu: a click outside it.
  The press still acts on what it lands on (the page's listeners neither stop nor prevent it). Before, only a press
  outside every egui area closed anything, so a click on another control left the popup open.
  Fixed along the way: the settings panel's egui Area had the bar's gear button's Id (Id::unique("settings")). One id in
  two layers is egui's debug assert, so every dev build panicked when the panel opened over the bar. The Area is now
  "settings-panel".
- **The clipboard on Linux** (platform/linux/clipboard.rs):
  - A Wayland window uses smithay-clipboard on winit's own wl_display: the compositor offers the selection to the
    focused client's wl_data_device, which works on GNOME too (it has no data-control protocol).
  - An X11 window (and the offscreen runs) keeps arboard on X11's CLIPBOARD.
  - Before, arboard alone talked to XWayland under Wayland. The compositor fills XWayland's CLIPBOARD from the Wayland
    selection only for an X11 window with the focus (KWin; Mutter as it bridges), so a link copied in a Wayland browser
    never reached the app.
  - The Wayland worker ends before winit's display (drop_clipboard after run_app).
  - The UI's paste hook reads the system clipboard only for egui-winit's own paste commands: Ctrl / Cmd + V by logical
    or physical key, the Paste key, and Shift+Insert on Windows. It used to read the clipboard for every "v" typed.
- **Proof keys** (ui-script `xkey:focus|ctrl+v|Return|...`, X11 only; platform/linux/x11_keys.rs send_x11_input):
  - The app gives its own window the input focus (XSetInputFocus on itself), then sends it core KeyPress / KeyRelease
    events from its own connection (XSendEvent).
  - winit's X11 processor turns them into ModifiersChanged and KeyboardInput like a real key's, so they take the whole
    path a key takes.
  - examples/clipset.rs (Linux) owns CLIPBOARD with a text for the paste proof.
- **The switch's edge** (widgets::switch): the gradient pill was a raw mesh with no anti-aliasing. It now has egui's
  one-pixel feather: an inner outline half a pixel in, and a transparent ring half a pixel out. The off fill fades out
  as the gradient fades in, so no light rim shows. At 1x the hard stair-stepped edge, with the off fill's
  anti-aliased rim peeking at its corners, looked dithered. The gradient itself was clean on every system, the same
  pixels on Linux and Windows.
- **VSync** (Graphics tab, "Display (this app)" after the page's rows; Action::Vsync):
  - On is Fifo (the default). Off is Mailbox where the surface offers it, else Immediate (gpu::present_mode). It is
    applied at once: redraw reconfigures the surface when the mode changes.
  - What the surfaces offer: D3D12 [Mailbox, Fifo, Immediate]; NVIDIA Vulkan on X11 [Fifo, FifoRelaxed, Immediate];
    Metal [Fifo, Immediate].
  - Off with Immediate is limited to twice the display's refresh (frame_due, about_to_wait's WaitUntil). D3D12's
    Mailbox already stops there through its frame latency.
  - It is kept in state.json as bsr.vsync (absent: on). settings.json stays the page's format, so the settings' export /
    import never see it.
  - The line under the switch says what Off gives on this display. `--vsync on|off` and `--present-mode ...` exist for
    measurements.
- **The Mac's GPU** (gpu.rs, macOS):
  - MTLCreateSystemDefaultDevice is held for the process's lifetime, before wgpu's instance. That is Apple's GPU switch:
    the system keeps the discrete GPU while the app holds its default device. Core Graphics is linked for it.
  - The "gpuDevice" event compares that device with wgpu's Metal device: names and registry ids from the hal device.
    On the M1 they are the same device.
  - Metal's removal notifications (MTLCopyAllDevicesWithObserver) for that registry id count as a lost device.
- **A lost device on every system**:
  - wgpu's device-lost callback (or Metal's removal) sets a flag. At the next frame, device_lost drops the old surface
    and opens a new device and surface for the window, with a new UI.
  - The crash box then reads "The graphics device was lost (<reason>). Reload starts the app again", instead of a black
    window. The reason is main.rs lost_reason: "Destroyed", or "Unknown: <wgpu's message>" when there is one. The new UI is given the pointer's place, because egui-winit takes a button only after a move.
  - Reload relaunches as before. `--lose-device-at <s>` (Device::destroy, polled until wgpu reports it) is the proof.
- **Fixed in a test**: audio's streamed-WAV test overflowed an i16 in dev builds (wrapping now, as release did).
- **New dependencies**: smithay-clipboard 0.7.2 (MIT; pinned so it reuses the lock's smithay-client-toolkit 0.19.2;
  one new lock entry), Linux only. Already in the lock, now direct: x11-dl 2.21 (Linux; MIT / Apache-2.0) and
  objc2-metal 0.3.2 (macOS; features std, block2, MTLDevice).

### The page vs the app after Native 15 (the list, updated)
- **Built** (Native 15):
  - Home as the page's;
  - the popups' outside rules;
  - Wayland's clipboard;
  - the switch's anti-aliased edge;
  - VSync with its limit;
  - the Mac's system default device;
  - the lost-device crash box.
- **Waiting on testers**:
  - Wayland's paste and copy (GNOME, KDE, wlroots: unproven, no compositor on trainer);
  - a dual-GPU MacBook Pro: the app stays on the discrete GPU after another app quits;
  - VSync Off on Linux (trainer's screen is off, so its frame rates are void);
  - Mailbox on Mesa's Vulkan (not limited by the app: it may run as fast as the GPU draws).
- **Left, waiting on nothing**: the start card's backdrop blur at its edges.
- **Waiting on the user**:
  - Linux video;
  - the Windows installer / updates / signing;
  - the Mac's signing and notarization;
  - Cinema step 2;
  - a VP8 decoder for the Mac.
- **Decided, waiting on the login, waiting on the page, not ported by design**: as section 22's list.

## 24. App links, file types, one running app (Links 1, 11-23)

The proofs and numbers: docs/Progress.md "Links 1". The design: Design 1's section 1 (scratch native-design1/design.md),
with the user's decisions of 11-23: the scheme `beatleader-replays`; .bsor (+ .bsortemp) and .bsorlist claimed as the
default where nothing else holds them, .bplist only in "Open with"; on Windows and Linux a one-time card at the first
start and Set up / Remove in the Files tab; one running app; the design's hosts only; files never through the scheme.
- **The links** (bsr-shell deeplink.rs, pure): `beatleader-replays://open?<query>`, the query being what follows `?` in a
  replay page link, so the website's and the page's links map 1:1 (`app_link`, `app_link_of_page`). parse() takes the
  scheme in any case, the host `open` and an empty path (a lone `/` too: Windows' shell and old Edge add one; seen on
  the box: `open/?scoreId=`), at most 8 KB, printable ASCII without spaces, quotes, backslashes, angle brackets or
  control characters (raw and decoded), then the query by URLSearchParams' rules:
  - load parameters (scoreId, playerID: digits; id: 1-8 hex; hash: 40 hex, custom_level_ dropped; playlist:
    parse_playlist_id, https only when a URL; difficulty: normalize_difficulty; mode / context: letters; link / bsor:
    https on cdn.replays / cdn.otherreplays.beatleader.{com,xyz,net}, discord.beatleader.pro, cdn.discordapp.com with
    a .bsor / .bsortemp path; map / mapLink: https on r2cdn / cdn.beatsaver.com, cdn.songs.beatleader.{xyz,com} with a
    .zip path): a value off its shape refuses the link. URLs: no local path (drive letter, UNC, POSIX, `~`), no file:
    / http: / smb:, no user info, no IP address, no port but https's own, no percent-encoded host;
  - viewer values (time, speed 0-200, jd 5-50, cpx..cry, forceFpv 1|true, env a data.js pack or classic, hsvConfig
    digits, whole=1, mirror=0): a value off its shape is dropped, named;
  - refused: Cinema's overrides (cinemaVideo / cinemaYt / cinemaProxy), any `-` name (`--set`), `set`, the settings'
    own keys; dropped (named, the rest plays): the page's test switches (DROPPED_PARAMS, vivify, swap, watch, rawHead),
    a second copy (the first wins), any other name. Where this differs from the design: the design listed the test
    switches under "never accepted"; they are dropped, as the page's paste rule drops them, and refused only where they
    would fetch from another host or change settings.
  Every refusal is a reason string: the "deepLinkRefused" event and the notice "Link not opened: <reason>".
  Fixtures: tools/shell-fixtures.mjs -> tests/fixtures/js-deeplink.json (query.js loadOf and the viewer values of 19
  queries the website and the page make: all taken unchanged).
- **The app's ways in** (main.rs, instance.rs): `--url <link>` (Windows: the link read from the raw command line,
  GetCommandLineW, everything after the `--url` token, one pair of quotes stripped, the rest ignored: quotes or a
  trailing backslash can't split it into switches), `--open <files or links...>` (the file types' command; Linux's %U
  gives both), a bare link or playlist file; a link at the start becomes the command line's query, a link in the
  running app App::open_link (app/links.rs: the per-link values as a new page would take them, the load replaced, the
  open box closed, ?playlist= its panel). Files from the system go to App::open_files after FILE_BATCH (400 ms without
  another: Explorer starts one process per selected file). macOS: the get-URL Apple event ('GURL' / 'GURL') beside the
  open-documents handler (platform.rs), its queue drained by the frame loop.
- **The context menu's "Copy app link"** (the page's "Open in the app" mirrored): copyUrl with the time, speed, JD and
  camera as beatleader-replays://open?...; ui-script `copyapp`, `link:<url>`.
- **Registration** (platform/associations.rs, platform/registration/; `--register`, `--unregister`, `--assoc-state` print an "assoc" event):
  - Windows (HKCU, no admin): ProgIDs BeatLeaderReplays.{bsor,bsorlist,bplist,url}.1 (name, icon, `"<exe>" --open
    "%1"`; the url one `--url "%1"`), the extensions' OpenWithProgids and their default only where empty or ours
    (.bsor, .bsorlist; never .bplist), Content Type on a .bsor key it made, the scheme's key (unless another program's),
    Applications\<exe name> (FriendlyAppName, SupportedTypes), Software\BeatLeader\Replays\Capabilities (FileAssociations,
    UrlAssociations) with RegisteredApplications "Beat Saber Replayer"; every key it creates carries `BeatLeaderReplays =
    <exe>`; SHChangeNotify(SHCNE_ASSOCCHANGED). Remove deletes marked keys, its OpenWithProgids values (an emptied
    OpenWithProgids key too), a default that still names its ProgID, the parents it made once empty, its
    RegisteredApplications value. The state per type: AssocQueryStringW (UserChoice included). "Default apps..." opens
    `ms-settings:defaultapps?registeredAppUser=Beat%20Saber%20Replayer` (build >= 22000; else the Default apps page and the
    steps in the section's note). A registration whose exe is gone moves to this copy at the start (a notice); one for
    another existing copy shows "Set up for another copy" and "Use this copy". Raw advapi32 / shell32 / shlwapi
    declarations as platform.rs's (no new windows features).
  - Linux (the user's yes): $XDG_DATA_HOME/applications/com.beatleader.replay.desktop (Exec: the AppImage's own path,
    $APPIMAGE, else the program; quoted only where the spec's reserved characters need it: xdg-utils' generic xdg-open
    takes Exec's first word as it is), the MIME package (application/x-bsor with the replay's magic, x-bsorlist and
    x-bplist as JSON), the icon, update-mime-database / update-desktop-database when present, `xdg-mime default` for
    x-bsor, x-bsorlist and the scheme (.bplist with the tab's tick; mimeapps.list edited directly without xdg-mime); a
    manifest in $XDG_CONFIG_HOME/beatleader-replays/assoc-manifest.json. Remove: the manifest's files (the desktop
    entry only with its X-BeatLeader-Replays-Registered marker), our mimeapps.list lines (others kept), the databases
    updated, and the folders Set up made once nothing else is in them (their database files with them). An AppImage
    integration tool's own entry (StartupWMClass=com.beatleader.replay) is used instead of writing ours. A moved
    AppImage: the entry follows at the start. The AppImage's embedded entry: `--open %U` and the four MIME types.
  - macOS: crates/bsr-app/apple/macos/Info.plist (in the repo now): CFBundleURLTypes (beatleader-replays), the exported
    com.beatleader.replay.bsor (.bsor, .bsortemp) and .bsorlist (Owner), the imported .bplist (Alternate), .zip
    (Alternate), CFBundleVersion 3. The state: NSWorkspace URLForApplicationToOpenURL / ...ToOpenContentType (macOS
    12+); "Make default": setDefaultApplicationAtURL for the types and the scheme (macOS 12+, the system may ask: only
    the user's click). No Set up / Remove (LaunchServices registers the bundle).
  - The start page's card (ui/links.rs; Windows / Linux; an interactive run without a registration and without an
    answer in state.json bsr.assoc): Yes (Set up; "set"), Not now (this run), Don't ask again ("never").
    `--assoc-card` shows it in a proof run.
  - The Files tab's "Files and links" (after Replays): each type's state, Set up / Set up again / Use this copy,
    Remove, Default apps... (Windows) or Make default, Linux's .bplist tick, the copy set up, the last result; the
    state read on a thread when the tab shows.
- **One running app** (instance.rs): automated runs never take part unless `--instance-name <n>` names their own
  instance (`default`: the real one; the proofs' commands then carry `--instance-name <n>`); `--new-instance` never.
  A launch with a link, files or nothing at all forwards; other forms (a query, `--map`...) run alone when another app
  runs. The message: `{"v":1,"kind":"url"|"files"|"activate","url","files","cwd"}`, at most 64 KB; the receiver
  checks size, JSON, version, kind and absolute paths, then a link with the whitelist again. The running app comes to
  the front (restored, focus_window; Wayland: request_user_attention).
  - Windows: the mutex `Local\BeatLeaderReplays[-<n>]-<SID>` decides; the pipe `\\.\pipe\BeatLeaderReplays[-<n>]-<SID>`
    (FILE_FLAG_FIRST_PIPE_INSTANCE, message mode, PIPE_REJECT_REMOTE_CLIENTS, DACL `D:P(A;;GA;;;<SID>)`) on its own
    thread; a later launch retries for up to 5 s (the app may be starting), writes one message,
    AllowSetForegroundWindow(the server's PID) and exits.
  - Linux: the session bus, com.beatleader.replay[.<n>] at /com/beatleader/replay[/<n>], org.freedesktop.Application
    (Activate, Open with file:// URIs or links, ActivateAction: refused); zbus reports a taken name as NameTaken (the
    first trainer run took that for "no single instance": fixed). No session bus: alone.
  - macOS: LaunchServices' one instance per bundle (the Apple events); nothing more.
- **.bsorlist** (bsr-shell playlist.rs, Web 1's playlist.js readBplist as the spec): a file whose `replays` is an array
  is a replay playlist; a BeatLeader syncURL opens it from the API as before (no fallback to the file's own items when
  the API refuses: the page's rule; the design had suggested one); else Bplist::Replays with bsorlistItem's rules (the
  ids and types the server's ParsePlaylist skips, a score by its id, an attempt by its https replayUrl, type + id only
  hidden, the difficulty capitalised back). The app: the panel's entries play scores by id and attempts by their link
  (Entry.link); open_files, the start page's file button and the playlist dialogs take .bsorlist. Fixtures: the page's
  module on 5 .bsorlist files (tests/fixtures/js-playlist.json "bsorlists").
- **New dependencies**: none; objc2-app-kit's NSWorkspace and objc2-foundation's NSError features (macOS). Cargo.lock
  unchanged.

### The page vs the app after Links 1 (the list, updated)
- **Built** (Links 1): the app's links and their whitelist, "Copy app link", the file types and the scheme on Windows /
  Linux (Set up, Remove, the card, Default apps / Make default) and macOS (Info.plist, the get-URL event, Make default),
  one running app (pipe / D-Bus / LaunchServices), .bsorlist.
- **Waiting on the user**: the website's option (Web 1's patch); a tester build with the links (test 3); TESTERS.md's
  `reg delete` lines for a removed copy; as section 23's list otherwise.
- **Waiting on testers**: Wayland's attention request and portal-less desktops; KDE's / GNOME's own launchers (gio, kde-open)
  beside xdg-utils' generic one; Firefox's and Safari's prompts; "Make default" on macOS 12+ (the system's consent);
  an AppImage integration tool's entry.
- **Decided, waiting on the login, waiting on the page, not ported by design**: as section 22's list.

## 25. iOS / iPadOS on the simulators and the iPad (iOS 1, 11-23)

The proofs and numbers: docs/Progress.md "iOS 1". The design: Design 1's section 3 (scratch native-design1/design.md),
with the user's decisions of 11-23 taken as it recommends: cargo's executable packaged by a small checked-in Xcode
project, the scene-delegate shim, iOS 16 as the minimum, Vivify on devices under 6 GB "ask" (not built this round),
pause on headphones out, universal links later. Every run was on simulators of my own, headless from SSH (simctl
boot / install / launch / io / openurl / shutdown; never Simulator.app), muted (`--audio null`, or the launchd
environment's BSR_AUDIO=null for a launch by the system).
- **The build** (crates/bsr-app/apple/ios): `build-ios.sh sim|device <derived data> [team]` runs cargo for
  aarch64-apple-ios-sim / aarch64-apple-ios (IPHONEOS_DEPLOYMENT_TARGET=16.0; rustc links: the objc2 crates name their
  frameworks) and then xcodebuild on BeatLeaderReplays.xcodeproj, hand-written: one app target with no Sources phase,
  a Run Script that copies the cargo binary (BSR_APP_BINARY, its platform checked with vtool) into the bundle before
  Xcode's own signing (ad-hoc `-` for the simulator; automatic with the team for a device), Info.plist, Assets.xcassets
  (AppIcon: make-icon.swift's 1024 px from favicon-196 over black: iOS icons have no alpha; LaunchBackground black),
  BeatLeaderReplays.entitlements (the increased memory limit, iphoneos only), a shared scheme. Xcode never runs cargo.
  PRODUCT_NAME BeatLeaderReplays (the executable), CFBundleDisplayName "Beat Saber Replayer", com.beatleader.replay,
  0.1.0 (1), TARGETED_DEVICE_FAMILY 1,2, arm64 only.
- **Info.plist**: the scene manifest (one scene, BsrSceneDelegate), CFBundleURLTypes beatleader-replays, the document
  types and UTIs as the macOS bundle's (.bsor / .bsortemp and .bsorlist owned, .bplist and the map .zip alternate),
  LSSupportsOpeningDocumentsInPlace, UIFileSharingEnabled (Documents shows in Files), UILaunchScreen, the status bar
  hidden, every orientation on iPad (no upside down on iPhone), arm64 + metal required.
- **The scene shim** (platform/ios/scene.rs): TN3187: an app built with the iOS 27 SDK must adopt the scene life cycle, and
  winit 0.30 has none (UIApplicationMain without a delegate, the UIApplication notifications, initWithFrame:). The
  Info.plist names BsrSceneDelegate (define_class!, registered before run_app); scene:willConnectToSession:options:
  keeps the UIWindowScene and the launch's URL contexts (nil on a plain launch: objc2's URLContexts() binding takes it
  for non-null and panics, so it is read as optional), scene:openURLContexts: the running app's; winit's UIWindow goes
  into the scene (windowScene, makeKeyAndVisible) once both exist. UIKit still posts every UIApplication notification
  winit follows (didFinishLaunching, willEnterForeground, didBecomeActive, willResignActive, didEnterBackground) in a
  scene app, on 26.0 and 27.2: no fallback was needed. The shim's scene and app events are logged ("scene", "uiApp").
- **winit on iOS, what the app does around it** (main.rs):
  - frames: winit 0.30's request_redraw on iOS is the view's setNeedsDisplay (it looks for a CAMetalLayer on the UIView
    itself and never finds wgpu's sublayer), so RedrawRequested comes from drawRect: inside Core Animation's commit, and
    a setNeedsDisplay made there is dropped: one frame, then none. about_to_wait draws the next frame itself (one per pass
    of the run loop, paced by the Fifo surface), and never asks for drawRect: (which would also fill a 16 MB backing store
    per frame at an iPad's size);
  - the end: winit ignores exit on iOS (UIApplicationMain never returns): `quit!` remembers it and about_to_wait ends the
    process after the report;
  - the window: no inner size (the scene's whole screen), the surface the outer size (winit's inner size is the safe
    area), status bar hidden, the home indicator auto-hidden, every orientation;
  - the safe area: egui-winit 0.37 already reads the key window's safeAreaInsets on iOS (RawInput::safe_area_insets), so
    content_rect() keeps the controls inside it; the pictures (the start page's, the loading screen's), the open box's
    backdrop and the bar's layer reach the window's edges (viewport_rect: the page's viewport-fit=cover with
    env(safe-area-inset-*) padding);
  - `wide` (settings.js's 600 px default rule) from the window's points at the start.
- **Touch** (main.rs touch): egui-winit makes egui touches and a pointer of the first finger (taps, drags, scroll areas);
  a touch that begins where no UI layer is (Ui::over_ui: egui's layer at that point, not the root background; egui's
  own pointer state is a frame old at a touch's start) is the scene's: camera.rs's touch rules (one finger looks around,
  two pinch), and the end screen's RESTART SONG takes a tap. No long press (Safari fires no contextmenu on a canvas).
- **The on-screen keyboard**: winit's set_ime_allowed (egui-winit, a focused TextEdit) makes winit's view the first
  responder (UIKeyInput: insertText / deleteBackward as KeyboardInput). The open box's field is not focused by itself on
  iOS (the keyboard would cover half the page, and Safari opens none for autofocus either); the box rises above the
  keyboard when it would cover the field (UIKeyboardWillChangeFrameNotification's end frame in the window's points).
- **The app's activation** (ApplicationHandler suspended / resumed): willResignActive pauses a playing replay, writes the
  settings now (App::save_settings_now) and stops every frame and the logic (no GPU work in the background: the loop
  waits, about_to_wait returns at once); didBecomeActive configures the surface again and the frames go on (the replay
  stays paused). A memory warning drops the UI's decoded covers, avatars and flags (made again from their bytes) and logs
  the footprint ("memoryWarning"); the "loop" events carry phys_footprint (task_info TASK_VM_INFO) and
  os_proc_available_memory (0 on the simulators: no limit there).
- **The audio session** (platform/ios/audio_session.rs prepare_audio_output, before the device opens; never for --audio null): the
  playback category, active; AVAudioSessionRouteChangeNotification with OldDeviceUnavailable (headphones out) and an
  interruption's Began ask the frame loop to pause a playing replay ("Paused: headphones disconnected" / "Paused"); the
  end of an interruption resumes nothing.
- **Links and files from the system**: the scene's URL contexts: a beatleader-replays link into the macOS get-URL
  event's queue (Links 1's whitelist, App::open_link; "via": "scene"), a file into the open-documents queue (open_files:
  the drop's rules). A file opened in place is security-scoped: copied into tmp/Opened while its scope is open (a new
  name per file), so the loads' threads read a file of the app's own.
- **The document picker** (platform.rs file_dialog / pick_folder): UIDocumentPickerViewController over winit's view
  controller, the panel spec's types (UTType by extension; a map's folder as public.folder), several where the dialog
  takes several; files copied out of their scope as above, a folder's scope kept open for the session. A save dialog has
  no picker: the file goes into Documents (Files: On My iPad > Beat Saber Replayer). `--dialog-proof` as on the Mac.
- **The rest of the platform** (platform/, platform/ios/, ui/style.rs): the folders in the app's container
  (settings / state in Library/Application Support, the cache in Library/Caches, bsr-app.log / crash.log in
  Documents/Logs: testers send them from Files); the clipboard (UIPasteboard); https links (UIApplication openURL); the
  CPU time (the Mac's getrusage / task_threads code); fonts: the system font's file and face through CoreText
  (kCTFontUIFontSystem's URL, the face found by its PostScript name in the collection's name tables: SFUI.ttf, variable:
  wght 400 / 600 / 700 as on the Mac), then Hiragino Sans W3, Apple SD Gothic Neo and STIX Two Math by name as the
  fallbacks, each kept only when its face has outlines egui draws (below: PingFang has none); the media controls (the Mac's MPRemoteCommandCenter / MPNowPlayingInfoCenter code, the artwork a UIImage,
  the playback state where the center answers it: AppKit-side API); video (the Mac's VideoToolbox code: H.264; VP8 and
  VP9 have no decoder an iOS app may use: the clip's reason as for VP8 on the Mac). Automated runs register no media
  controls unless --media-controls (as the Mac).
- **Fonts: what the iPad's first run showed** (dev1, the start page, 11-23): score 35563035's player name "EVIL SIMON:
  𝑹𝑬𝑩𝑶𝑹𝑵" (ASCII, then U+1D479 U+1D46C U+1D469 U+1D476 U+1D479 U+1D475: Mathematical Bold Italic Capital R E B O R N)
  showed boxes; score 35716887's title "ＰＡＰＥＲＣＵＴＳ" (U+FF30 U+FF21 U+FF30 U+FF25 U+FF32 U+FF23 U+FF35 U+FF34
  U+FF33: fullwidth Latin) an empty line.
  - The boxes: no fallback has the Mathematical Alphanumeric Symbols (U+1D400-1D7FF), on the Mac either (Hiragino Sans GB
    / W3, Apple SD Gothic Neo, Apple Symbols: their character maps read); Windows draws them (Segoe UI Symbol). Now STIX
    Two Math is the last fallback on iOS (by name: /System/Library/Fonts/UnicodeSupport/STIXTwoMath.otf) and on macOS
    (by path: Supplemental/STIXTwoMath.otf; the coordinator's OK). Its glyphs sit 2-3 px above SF's baseline (egui places
    a fallback by its own metrics). Linux (trainer, fc-match with the app's patterns; no change): DejaVu Sans and Noto
    Sans CJK SC / JP (glyf / CFF): U+FF30 drawn, U+1D479 boxes (only FreeSerif has it there, outside the chain).
  - The empty line: iOS 26's PingFang (CoreText puts PingFangSC-Regular in /System/Library/PrivateFrameworks/
    FontServices.framework/CorePrivate/PingFangUI.ttc: 268 faces, every one with only `fvar` + `hvgl`, Apple's newer
    outline table, no `glyf` / `CFF `) was the first fallback. egui picks a fallback by its character map alone (epaint
    family.rs) and skrifa 0.44 reads no hvgl, so everything PingFang maps (hanzi, kana, the fullwidth forms) was laid out
    and drawn as nothing. platform/ios/fonts.rs has_outlines reads a face's table directory (glyf / CFF / CFF2); a fallback
    without is left out ("skipped" in the fontsIosFallbacks event). The iPad's log names the same files as the 26.0
    simulator's.
  - The cost (ui::style::tests::mac_fallback_chain, #[ignore], macOS, M1 release; it also checks both characters drawn):
    egui builds a face when text first needs it; the definitions (files mapped) 0.09-0.14 ms with or without STIX, the
    first line that falls through to the chain's end 0.17-0.20 ms without it and 0.21 ms with it: under 0.05 ms, paid on
    the first character no earlier face has.
  - **Chinese on iOS** (the user's decision; nothing built): on iOS 26 only Hiragino (Kaku Gothic, Mincho, Maru Gothic:
    CFF) and Apple SD Gothic Neo (CFF) draw CJK for egui. Hiragino Sans W3 has the kanji (中 日 国 门) but not
    simplified-only forms (们 这 说 时 爱 车); Apple SD Gothic Neo its Hanja (中 日) only. Such characters show boxes now
    (before: nothing). The options:
    1. CoreText's downloadable fonts (CTFontDescriptorMatchFontDescriptorsWithProgressHandler, at the user's request or
       the first such title). Apple's catalog (macOS: /System/Library/AssetsV2/com_apple_MobileAsset_Font8/
       com_apple_MobileAsset_Font8.xml, read only; nothing downloaded) lists as iOS downloads with Simplified Chinese
       faces: Heiti SC (STHeitiSC-Light / -Medium: about 30 MB download, 56 MB unpacked each), Songti SC (44 / 67 MB),
       PingFang SC (63 / 78 MB; the installed iOS copy is hvgl-only), and Kaiti, Lantinghei, Libian, Xingkai, Yuanti,
       Baoli, Hannotate, HanziPen SC (22-66 MB). Heiti SC and Songti SC ship installed with macOS ("iOS-download +
       macOS"): those copies (/System/Library/Fonts/STHeiti Light.ttc, STHeiti Medium.ttc, Supplemental/Songti.ttc) have
       `glyf` outlines.
    2. Drawing through CoreText: epaint 0.37's fallback GlyphRasterizer (Context::add_glyph_rasterizer with
       FontPriority::Lowest: asked only for clusters no installed face draws; it returns a bitmap and an advance), backed
       by CTFontCreateForString + CTFontDrawGlyphs into a bitmap context: CoreText draws hvgl (and colour emoji);
       nothing downloaded or shipped; the work is the FFI, the metrics against egui's line and the atlas.
    3. Shipping Noto Sans SC (OFL): trainer's NotoSansCJK-Regular.ttc (every region) is 19.5 MB per weight; an SC-only
       file is smaller (not measured here).
- **The phone layout** (ui.css's rules, in points): at most 760 the chips at most 200 wide, the player chip without its
  sub line; at most 640 no speed / volume buttons (the Playback tab's Speed row instead, index.html's .phoneOnly) and the
  settings panel between the gutters (min(560, the window - the bar - 32) high), its tabs a scrolling strip on top; at
  most 520 the bar's buttons 34, play 38, no first-person switch, the time 12 px, the song chip without its sub line, the
  player chip its avatar alone, the cards bottom sheets over the bar; at most 400 no song duration. (pointer: coarse) on
  iOS: rows 44, range thumbs 22. No fullscreen button on iOS.
  - Added after the iPhone 16 shots (S11b: the title over the Replays / Maps tabs, the version under "Maps", the list's
    title under Random replay, a three-line hint at the card's edge, "Arrow keys skip" under its slider), all by
    ui.css's own rules and for every platform:
    - the start card at most 640: margin-top 16, padding 14 12 10, the title 17 px, Open's padding 14;
    - .startHead's flex-wrap: the tabs on a row of their own when the title and the version leave them no room;
    - the card as tall as its hint's lines;
    - .startItems (the list and My maps) one column;
    - the list's title wraps beside its buttons (two lines in the old head, more make it taller);
    - the range rows (widgets::range_row) as .row's flex: the label and the range shrink in proportion to their
      widths, the range to at least 90, and the label wraps.
  - Wide windows draw as before: the box's console uishots, before / after, at 1280x720 pt show the start page and My
    maps byte-identical and the settings panel identical but for at most 1 level of the paused scene's noise through
    its glass. At 600 pt a desktop window now gets the one-column start page, as the page does there; the range rows
    still have their 190 there.
- **The simulator's GPU** (the app's "gpuDownlevel" event): the iOS simulator's Metal answers only its oldest feature
  sets, so wgpu reports it without INDIRECT_EXECUTION, BASE_VERTEX, CUBE_ARRAY_TEXTURES and COMPARISON_SAMPLERS, and with
  DEPTH32FLOAT_STENCIL8 as its only optional feature (no BC textures, no filterable float32, no RG11B10 render targets:
  renderer.rs picks Rgba16Float bloom targets there where the Mac uses R11G11B10). The real A12X (iOS_GPUFamily5) has
  them all. wgpu-core enforces only INDIRECT_EXECUTION (a buffer with INDIRECT usage, an indirect draw / dispatch): every
  load with an environment panicked at the particles' buffer. **The engine gate** (the coordinator's OK, 11-23):
  bsr-engine gpu::INDIRECT_DRAWS, set by Gpu::with_limits from the adapter's downlevel flags; false leaves out the
  environment's particle systems (env.rs: no EnvParticles, so no particle draws are listed) and Vivify's tessellated
  draws (vivify.rs tess_buffer). True on every real GPU: the box's identity runs (bsr-app held shots before / after on
  the RTX 3070) are byte-identical. bsr-app `--no-indirect-draws` (automated or dev runs only) stores false after
  with_limits, before any environment loads: another GPU's held frames like for like with the simulator's. Anything
  else that fails only on the simulator (comparison samplers, cube array views, base vertex) is not gated: it moves to
  the device round.
- **Orientation on the simulators**: simctl has no rotation. On iPadOS 26 (the simulator's default windowing) an app
  may not ask for an orientation ("The current windowing mode does not allow for programmatic changes to interface
  orientation"); a proof-only copy of the bundle with UIRequiresFullScreen (outside the repo; the shipped Info.plist
  keeps multitasking) gets its window reshaped to a landscape window on the portrait screen: the iPad's "landscape"
  shots are that resized-window path (Resized), not a rotation. The iPhone turns for real (requestGeometryUpdate).
  The landscape proof copy leaves its scene in landscape: the next windowed launch on the portrait screen drew the
  window rotated 90 degrees (S10). One portrait run of the full-screen copy (orient:portrait) put it back (S10b). That is
  the simulator's saved scene state, not the app.
- **The window controls' corner** (iPadOS 26 windowing, platform/ios/window.rs corner_safe_insets, ui/mod.rs): egui-winit
  reads the plain safe area only at a resize, and the plain one leaves the controls over the top-left corner. They
  covered the replay view's Home pill (S6). Every frame the UI now takes UIKit's
  edgeInsetsForLayoutRegion: with safeAreaLayoutRegionWithCornerAdaptation: vertical (the corner pushes the top edge
  down; horizontal would push every row right) as egui's safe area. It is None before iOS 26. Read back ("cornerInsets",
  top / left / bottom / right in points):
  - the 753x1079 simulator window: [53, 8, 18, 8] (plain [10, 0, 10, 0]);
  - full screen: [8, 8, 33, 8] (plain [0, 0, 25, 0]);
  - the iPhone 16: portrait [67, 8, 42, 8], landscape [8, 67, 28, 67];
  - the iPad, full screen landscape: [5.5, 0, 20, 0].
  Home now sits below the controls (S10c).
- **Links from the system on the simulator and the device**: simctl openurl of the beatleader-replays scheme raises
  iPadOS 26's "Open in “Beat Saber Replayer”?" alert, which no automation of ours may answer. So the simulator has no cold
  link: the running app's link was proven through our own openURL (ui-script openurl:). On the iPad, devicectl's
  process launch --payload-url gives a cold link with no alert: sceneUrl ("when": "launch"), then deepLink from the
  scene, then the replay (D2-cold, first frame 0.92 s).
- **The iPad** (the coordinator's scope change, 11-23; iPad Pro 11-inch 1st generation, iPad8,1, A12X, 4 GB, iPadOS
  26.7.3, on the MacBook's cable): signing needs the login keychain, which an SSH session does not have, so a signed
  build is the user's Terminal: `sh ~/bsrr/ios1/ios-device.sh [dev1 | dev2 ...]` packages a device binary cargo built
  over SSH (out/<dev>/bsr-app; the script never runs cargo) with the Xcode project (automatic signing, team
  KMC5NA9YG7, -allowProvisioningUpdates; the increased-memory-limit entitlement was granted, get-task-allow),
  installs it (devicectl), launches it muted with a start-page uishot and copies the app's Documents back (runs/
  dev-first). Everything after the install works over SSH with devicectl and no keychain: `process launch
  --terminate-existing` (the app's own arguments after `--`), `info processes`, `process terminate --pid`, `copy from
  --domain-type appDataContainer` (the log, the uishots): ~/bsrr/ios1/scripts/i1-dev.sh (our app only; --audio null
  added; bounded). The iPad must be unlocked and awake for a launch. Its GPU (the A12X: Metal's Apple5 family) misses
  no downlevel flag and renders RG11B10, so INDIRECT_DRAWS stays true (particles and tessellation drawn there); the
  start page runs at 120 frames/s (ProMotion), footprint 317-335 MB, os_proc_available_memory about 2530 MB.
  - dev2 (the user's `ios-device.sh dev2`, 18:37Z; the fonts, the corner insets and the layout fixes):
    - full screen landscape, 1194x834 pt (2388x1668 px);
    - both of dev1's broken strings drawn: the fullwidth title, and "𝑹𝑬𝑩𝑶𝑹𝑵" in STIX;
    - a replay or the BigMirror preview with particles at 52-55 frames/s;
    - footprint at most 795 MB, available memory never below 2072 MB, no memory warning (D1-shots).
  - The app's container survives an install: Documents still held dev1's proofs. So ios-device.sh's "OK" (the first
    start.png anywhere in the copy) can name an old shot. The run's own path must be checked: iOS 2 fixes the script.
- **Proof helpers** (iOS): ui-script `tap:x,y`, `drag:..`, `pinch:..`, `touch:<phase>,<id>,x,y` (winit Touch events into
  the window_event handler: the path a finger takes), `type:<text>` (insertText / deleteBackward on winit's view: the
  path the on-screen keyboard takes), `orient:portrait|landscape|any` (requestGeometryUpdate: the simulators have no
  device to turn), `picker:dismiss`, `memwarn` (UIKit's notification posted); `~/` paths for uishot / --out / --report
  (the container's HOME); BSR_AUDIO / BSR_UI_SCRIPT from the launchd environment for a launch by the system (a cold
  link). Not used by a normal launch.
- **Media controls on iOS** (M1, the iPhone simulator, `--media-controls --media-readback 15,25`): MPNowPlayingInfoCenter
  read back the title, album (the player), 256x256 artwork, duration 181.95 and the state "paused" (autoplay off). The
  artist was empty because the map has no sub name (as integration/media_session.rs: artist = the sub name).
- **Held frames against the Mac** (Native 13's held shots: replay 4863480 at 30 s, preview 559113d5 at 20 s, two
  poses, settle 90; the Mac app offscreen at the other side's surface size). The percentages are the pixels off by
  more than 8; the mean is per channel.

  | Pair | replay p0 | replay p1 | preview p0 | preview p1 |
  |---|---|---|---|---|
  | simulator vs Mac, both without particles (H8, 1506x2158) | 0.744%, mean 2.2 | 0 | 2.07%, mean 2.0 | 0.128% |
  | iPad vs Mac, with particles (D5 / H12, 2388x1668) | 3.61%, mean 2.26 | 0.010% | 8.50%, mean 2.12 | 1.49% |
  | iPad vs Mac, without particles (D6 / H13) | 0.375%, mean 2.06 | 0.010% | 2.64%, mean 1.94 | 0.57% |

  - Like for like: the Mac ran with the iPad's own settings.json (copied out of its container: the user's showFps,
    pixelRatio "1"), and both sides with --set showFps=false, because the FPS figure is live.
  - The iPad repeats itself byte for byte.
  - Notes and sabers match exactly on every pair.
  - Particles explain most of the pixels over 8 (their state after the settle frames differs).
  - What stays is a low wash, mean about 2, in fog and glow, with contour bands. Both GPUs render R11G11B10 bloom
    there, so the simulator-round guess (its Rgba16Float bloom) does not explain it. Small-float rounding differences
    between the A12X (Apple5) and the M1 are my lean, unproven (for iOS 2).
- **What iOS 2 (the device round) needs**:
  - From the user:
    - a signed build is their Terminal run each time (the login keychain), or a distribution certificate / App Store
      Connect API key and an app record for TestFlight;
    - the iPad unlocked and awake for every device run;
    - a person to unplug headphones and take a call or Siri for the route-change and interruption proofs;
    - decisions: Vivify on devices under 6 GB ("ask": not built), and simplified Chinese (CoreText as epaint's
      fallback GlyphRasterizer is my lean; the options are above).
  - In the work:
    - ios-device.sh's OK checks the run's own start.png (the container keeps earlier runs);
    - on the device: background / foreground with a replay, memory warnings under real pressure (heavy Vivify maps),
      thermal state and long sessions, the document picker and Files / AirDrop opens, Stage Manager windows (the
      corner insets on the device), real rotation;
    - the held-frame wash above;
    - frame time at 52-55 frames/s in a replay on the A12X (GPU time per pass);
    - universal links later.
- **What iOS 3 needs**: hardware keyboards (the desktop's key map through UIKeyCommand or winit's UIPress events) and
  pointer hover on the iPad (UIHoverGestureRecognizer: the bar's hover states, the cards). Liquid Glass is Glass 1's.

## 26. Random replay, the trail rows, shorter settings texts (Native 16, 11-23)

The proofs and numbers: docs/Progress.md "Native 16". Windows proofs on the box with real input; the Mac and Linux by
compile checks.
- **Every new load closes the open box** (ui/mod.rs build; main.js newLoad's `startPage.hide()`):
  - The page hides its start page in every newLoad, whatever started it.
  - The app closed its open box only from the box's own controls (Open, a list card, My maps' cards), a dropped file,
    a link from the system, and (Native 7) a playlist's first load.
  - So the start page's Random replay (Action::Random -> /score/random -> open_query) loaded its replay under the box,
    and the box stayed. Every build back to Native 14 and test 2 did this: it was never closed, not a regression of
    Native 15, Links 1 or iOS 1.
  - Now a new load serial with a load closes the box once (seen_serial; Native 7's playlist rule folded in). That covers
    Random, the end's random countdown, playlists, swaps and a reloaded local map.
  - Ctrl+O over a load keeps the box until the next load, as before.
- **Rows another setting shows** (panes.rs `When`; mod.rs settings_panel):
  - `When::Switch` is Native 9's upright rows, by forceForwardLookDirection.
  - `When::Value { key, values, among }` is a select's value. It covers viewer.js trailRows: .trailGame (Trail
    intensity, the game's Trail length) for Bright, .trailStyled (the styles' Trail length) for Dim / Time dependence /
    Slim, .trailAny (Trail width) unless None.
  - It also covers colors.js tdPickers: the Good / Bad TD colours (by their inputs' ids) for Time dependence.
  - Before, the app showed all five rows always, so "Trail length" showed twice.
  - The audit of the other tabs: every other row the page shows by a rule was already the app's (the jump rows, the
    Replay data rows, the custom hit sound, the Colors details' dimming, the Player's colors, Reset colors, the
    highlights' faint labels, the Map mods links, the Cinema / Chroma / Map view tabs, the phone's Speed row).
  - Page-only rows: Safari's pitch compensation, the autoplay warning, the app row, Firefox canvas, HeartBeat.
- **Shorter settings texts** (the user's request): index.html's settings hints and titles rewritten in plain words. 179
  texts in 186 places went from 3,218 words to 1,622 (text only: the markup unchanged line by line). The app reads them
  from index.html; its own copies and app-only texts got the same treatment: the Map view's Notes and Your maps lines,
  the Camera preview hint, the custom sound, Reset colors, VSync and its line, the Chroma status, the Hit scores login
  line, the Files tab's buttons, the disk cache and "Files and links". The before / after table: scratch
  native-agent16\texts\settings-texts-before-after.md. The JS-built texts (main.js, viewer.js, hit-scores-ui.js) are
  listed there for the coordinator.
- **Every row's tooltip** (the coordinator's OK): the slider rows (and the JD row) and the select rows (and Preset)
  now show the row's title on hover as the page's rows do; before, only the switch, colour and highlight rows did, so
  about half the titles never showed in the app. The highlight rows' way: a hover response over the whole row under its
  controls, egui's own tooltip (the same delay, place and look as the switches').
- **Hint links end at their link** (panes.rs hint_segs): `</b` was tested before `</button`, so a tab link's end tag
  only ended bold and every word after a link was drawn and clickable as that link ("turns the wheel off." went to
  Playback). The end tag is checked first now (a unit test).
- **zenWalls in bsr-shell** (Zen 1's page setting): defaults() and GAME_SETTINGS ('none') in the page's order;
  mapsettings.rs APPLIED `_chroma._forceZenModeWalls` -> zenWalls ('all' / 'none'), its NOT_APPLIED line gone; the
  fixtures regenerated. Stored only: the app has no Zen Mode yet, nothing plays it.
- **Probes** (--ui-rects): the start lists' cards `start:replays:N` / `start:maps:N`, a colour row's input
  `color:<key>`.
- **Open**: the Map view tab during a replay inside the map view (the page shows it, without the Notes row and with its
  replay hint; the app shows the tab in a preview only) waits for Zen's port (the hint points at Zen's object
  switches). The HSV editor's own help texts (hsv-editor.js and their copies in ui/hsv.rs) were left as they are.

### The page vs the app after Native 16 (the list, updated)
- **Built** (Native 16): the start page closing on every load, the Sabers tab's trail rows by type, the shorter texts,
  every row's tooltip, the hints' links ending at their link.
- **Waiting on the Zen port**: the Map view tab in a map-view replay; Zen Mode and the object switches (zenWalls is
  stored already).
- **Otherwise**: as section 24's and 25's lists.

## 27. TestFlight: the iOS / iPadOS app for App Store Connect (TestFlight 1, 11-24)

The proofs and numbers are in docs/Progress.md "TestFlight 1". The user signs and uploads in their own Terminal, with
the Apple ID signed in to Xcode. No App Store Connect API key, no password or keychain command in any script.

- **What App Store Connect requires, and the app** (Apple's pages on developer.apple.com):
  - **SDK** (news/upcoming-requirements): "Apps uploaded to App Store Connect must be built with Xcode 26 or later
    using an SDK for iOS 26" since 2026-04-28. tf3 is built with Xcode 27.2 and the iPhoneOS 27.2 SDK (LC_BUILD_VERSION
    sdk 27.2, minos 16.0).
  - **Info.plist** (as processed in the archive; bundleresources/information-property-list):
    - CFBundleShortVersionString 0.1.0 and CFBundleVersion 3 come from MARKETING_VERSION / CURRENT_PROJECT_VERSION.
      CFBundleVersion is "one to three period-separated integers", "required by the App Store".
    - MinimumOSVersion 16.0 (Xcode's, from IPHONEOS_DEPLOYMENT_TARGET); UIDeviceFamily [1, 2].
    - CFBundleIcons / CFBundleIcons~ipad > CFBundlePrimaryIcon > CFBundleIconName "AppIcon": actool writes it from
      ASSETCATALOG_COMPILER_APPICON_NAME. One 1024 px image makes every size ("Configuring your app icon").
    - UIRequiredDeviceCapabilities arm64 + metal: Apple's page says an app "must include" the key. For updates "you can
      only maintain or relax capability requirements", so any added requirement (e.g.
      iphone-ipad-minimum-performance-a12) must be decided before the first App Store release (the rule speaks of
      updates; Apple says nothing of it for TestFlight builds).
    - ITSAppUsesNonExemptEncryption NO: the app's only encryption is HTTPS through iOS (native-tls -> Security.framework;
      rustls is not in the iOS dependency tree). With the key, App Store Connect asks no export compliance questionnaire.
    - The document types with LSSupportsOpeningDocumentsInPlace, the scene manifest, all four iPad orientations
      (multitasking), UILaunchScreen: as iOS 1 made them, unchanged.
  - **The privacy manifest** (bundleresources/privacy-manifest-files; "approved reasons" have been needed for an upload
    since 2024-05-01): PrivacyInfo.xcprivacy, "the required file name", in the target's resources. The Resources phase
    copies it to the bundle root (checked in the archive).
    - NSPrivacyTracking false, NSPrivacyTrackingDomains empty.
    - NSPrivacyCollectedDataTypes empty. Apple's App privacy details: "collect" is "transmitting data off the device in
      a way that allows you and/or your third-party partners to access it for a period longer than what is necessary
      to service the transmitted request in real time", and "Data that is processed only on device is not collected".
      The app sends the BeatLeader / BeatSaver APIs and CDNs only what each request needs (ids, hashes, a generic
      User-Agent), with no account and no analytics. Its cache, settings and logs stay in the container; a tester
      shares Documents/Logs from Files by their own choice.
    - NSPrivacyAccessedAPITypes, from `nm -u` of the release device binary against Apple's list
      (NSPrivacyAccessedAPIType):
      - **File timestamp**: _stat, _fstat, _fstatat, _lstat (Rust std::fs). Three reasons:
        - C617.1, for the container's files: the cache's sizes and times for eviction (net.rs), the log's size
          (applog.rs);
        - 3B52.1, for the files and folders a person picked: My maps' info.dat times for the order, a watched map's
          time and size (watch.rs), the picker's copies;
        - DDA9.1, because My maps shows each map's age (start.rs: "3 days ago").
        There are no getattrlist* symbols, and Foundation's date keys don't appear.
      - **System boot time**: _mach_absolute_time, used by cpal (the CoreAudio stream's instants) and wgpu-hal (the
        Metal PresentationTimer). Reason 35F9.1: elapsed time between the app's own events, nothing sent.
        clock_gettime and sysctlbyname are not on Apple's list.
      - **Disk space** (statfs / statvfs / fstatfs / fstatvfs, the volume capacity keys), **active keyboards**
        (activeInputModes) and **UserDefaults** (NSUserDefaults): none in the binary's symbols or strings. objc2
        looks classes up by name, so the strings were searched too.
    - No third-party framework is embedded (otool -L: system frameworks, libSystem, libobjc, libiconv only), so no
      SDK manifest is needed.
  - **No API that needs a purpose string** was found (camera, microphone / record permission, Photos, location,
    Bluetooth, contacts, tracking, IDFA). UIPasteboard needs none. The iOS 26 corner-inset calls
    (edgeInsetsForLayoutRegion:, safeAreaLayoutRegionWithCornerAdaptation:) are in the iPhoneOS 27.2 SDK's public
    UIKit headers. No "PrivateFrameworks" string is in the binary. dlopen / dlsym come from wgpu-hal (CoreGraphics by
    its public path) and Rust std. App Store processing does Apple's own scan: the first upload's email is the real
    answer.
  - **The icon**: AppIcon.appiconset/icon-1024.png is RGB without alpha (make-icon.swift draws onto the black launch
    colour with noneSkipLast). The archive's AppIcon60x60@2x / AppIcon76x76@2x~ipad have no alpha, and Assets.car's
    1024 renditions are Opaque. No change was needed.
  - **The build number**: CURRENT_PROJECT_VERSION 3 for the first upload (the Mac test 3 bundle is CFBundleVersion 3),
    MARKETING_VERSION 0.1.0. Every later upload needs a higher number. To bump it, raise both CURRENT_PROJECT_VERSION
    lines in project.pbxproj (project level, Debug and Release), sync, and pin a new binary. ExportOptions'
    manageAppVersionAndBuildNumber false keeps Xcode from changing it.
  - **Entitlements**: the increased memory limit stays (CODE_SIGN_ENTITLEMENTS for iphoneos). A development signature
    carries get-task-allow true (ios1's dev app, read back). The App Store export re-signs it with the distribution
    profile, and testflight-upload.sh refuses to upload while the exported app has get-task-allow true.
- **The files** (crates/bsr-app/apple/ios, LF):
  - PrivacyInfo.xcprivacy (new);
  - ExportOptions.plist (new): method app-store-connect, destination upload, teamID KMC5NA9YG7, signingStyle automatic,
    uploadSymbols true, manageAppVersionAndBuildNumber false, testFlightInternalTestingOnly false. The key names are
    Xcode 27.2's `xcodebuild -help` ("Available keys for -exportOptionsPlist");
  - project.pbxproj: the manifest's file reference and its Resources entry; CURRENT_PROJECT_VERSION 1 -> 3.
  - Info.plist, the entitlements, the icon, build-ios.sh and make-icon.swift are unchanged.
- **The binary** (tf3): built over SSH from the live tree (rebuild 44, Native 16, Swap 2), streamed to
  ~/bsrr/testflight1/src at 08:51Z. `cargo build --release --locked --target aarch64-apple-ios -p bsr-app` with
  RUSTUP_TOOLCHAIN=stable (1.100.0), IPHONEOS_DEPLOYMENT_TARGET 16.0, BSR_APP_RELEASE "test 3", CARGO_TARGET_DIR
  ~/bsrr/ios1/target. Pinned at ~/bsrr/testflight1/out/tf3/bsr-app: 26,872,552 bytes, sha256
  0fc95dfc5542b58a3997a1ac981d5c7a54f198d5f8fcfba216216c90f5e90114, LC_UUID 17D98BA2-06E3-3D1B-94FD-8B67E948B419.
  The release profile has `debug = false`, so the archive has no dSYM and uploadSymbols has nothing to send. Crash
  reports symbolicate against the pinned binary's symbol table (`atos -o out/tf3/bsr-app`; it is not stripped). A
  dSYM would need a debug-info build (CARGO_PROFILE_RELEASE_DEBUG=line-tables-only, then dsymutil): a later choice.
- **The user's script** ~/bsrr/testflight1/testflight-upload.sh <pin> (scratch testflight-agent1\mac), run in
  Terminal. Its steps:
  0. the pinned binary against out/<pin>/bsr-app.sha256, its platform, the two plists, the icon's alpha; it refuses an
     archive or export folder that exists;
  1. `xcodebuild archive` (Release, generic/platform=iOS, -allowProvisioningUpdates, DEVELOPMENT_TEAM, automatic
     signing, BSR_APP_BINARY) into archives/<UTC>.xcarchive;
  2. the archive's checks: LC_UUID = the pin, the Info.plist values above, the manifest at the bundle root, codesign
     --verify;
  3. `xcodebuild -exportArchive` to a local IPA (destination export, signed for distribution);
  4. the IPA's entitlements: get-task-allow not true, the increased memory limit kept, application-identifier
     KMC5NA9YG7.com.beatleader.replay, LC_UUID again;
  5. `xcodebuild -exportArchive` with ExportOptions.plist (destination upload).
  The last line is "OK: uploaded build <n> ..." or "FAIL: <step>" with a hint: the Xcode account, the app record, the
  agreement, or a build number used before. `... tf3 check` is the SSH proof: an unsigned archive
  (CODE_SIGNING_ALLOWED=NO) and steps 0-2, with no signing, export or upload.
- **The first upload** (the user's `testflight-upload.sh tf3`, 09:15-09:18Z):
  - archives/20261124-091529Z.xcarchive, signed Apple Development (team KMC5NA9YG7);
  - the export was signed by a Cloud Managed Apple Distribution certificate that Xcode made, with the profile
    "iOS Team Store Provisioning Profile: com.beatleader.replay" (both expire 2027-11-24);
  - the exported app's entitlements: application-identifier KMC5NA9YG7.com.beatleader.replay, beta-reports-active
    true, the increased memory limit true, get-task-allow **false**;
  - the executable's LC_UUID is the pin's;
  - the IPA is 12,039,931 bytes; its Symbols folder is empty (no dSYM);
  - the archive's Distributions record: "Uploaded to Apple", uploadedBuildNumber 3, 09:17:33Z, no errors or warnings,
    App Store Connect app id (adamId) 6838652222.
  - Apple's processing and any ITMS email come after: the user's App Store Connect shows them.
  - With destination upload, xcodebuild wrote no exportPath folder: the record is the archive's Info.plist and the
    local export's DistributionSummary.plist.
- **What the user does once in App Store Connect** (scratch testflight-agent1\testflight-steps.md, written for the
  user, with drafts of the beta description, What to Test and the review notes):
  - accept the latest agreement;
  - New App: iOS, "BeatLeader Replays", English (U.S.), com.beatleader.replay, a SKU, Full Access;
  - after the upload: processing; export compliance answered by the key; an internal group (up to 100 App Store
    Connect users, no review, automatic distribution);
  - for external testers: Test Information (Beta App Description required, Feedback Email, the review contact,
    sign-in off), a group, the first build's TestFlight App Review, and the public link (Open to Anyone or criteria,
    a tester limit of 1-10,000);
  - builds expire after 90 days.
- **Open**:
  - before an App Store release: screenshots, the description, App Privacy (nothing collected, as the manifest),
    the age rating, pricing, and the required-capabilities decision above;
  - a dSYM (above);
  - CFBundleName "BeatLeaderReplays" is 17 characters. Apple: "This name can contain up to 15 characters. The system
    may display it to users if CFBundleDisplayName isn't set". CFBundleDisplayName is set, so it is only a fallback.
    Validation may warn about it;
  - TestFlight for macOS and the Mac App Store: not this round (notarization is still refused for the account, status
    7000).

## 28. Zen Mode, object visibility, stream links, seamless switches (Native 17, 11-24)

The proofs and numbers: docs/Progress.md "Native 17". The page is the spec: Zen 1 (Zen Mode, the object switches, the
link's view) and Swap 2 (the staged switches), in rebuilds 43-44. Windows proofs on the box with real input; the Mac and
Linux by compile checks; one iPhone 16 (26.0) simulator run.
- **Zen Mode in the map preview** (ui/mod.rs "mapview-notes", app/mapview.rs, load/):
  - The Map view tab's Notes row is preview-ui.js's: Auto-cut / Pass-through / Zen Mode, each button with its title and
    the row with index.html's (#mapViewNotesRow); the pressed one on the accent (ui.css .segmented.previewNotes). A pane
    too narrow for the label and the group (an iPhone's with SF) puts the group on a line of its own under the label,
    wrapping its buttons inside the pane when even that is too narrow (320 pt). The first iPhone 16 simulator shots had
    the group drawn over the label.
  - The rest of the Notes section is the page's markup (panes.rs `Only`, from the classes .mapViewPreviewOnly /
    .mapViewZenOnly / .mapViewReplayOnly): the preview's hint, "Walls in Zen Mode" (the zenWalls select) and its hint
    with Zen Mode, the replay's hint in a map-view replay. Before, the app drew its own copy of the first hint and dropped
    the rest (the Zen row was `hidden` in the markup).
  - App.zen is main.js previewZen: ?zen=1 at the start (or a link's), kept for the next previews as pass-through is.
    Auto-cut <-> Pass-through stays in the session (set_pass_through); into or out of Zen Mode the level is another one:
    zen_reload stages the preview again at the song's time (a map not loaded yet loads anew).
  - Loader.zen_walls is the walls' code the preview starts with (Player::start_preview_zen; None: Auto-cut /
    Pass-through). The app refreshes it from zenWalls every tick until the start (Zen 1's hooks.zenWalls). A fresh Zen
    preview (and an unswapped one) is held (Loader.zen_hold) until the app has read the map's settings request
    (map_settings_tick, then Loader::start_zen), as main.js reads it at the map's info before tryStart: a map whose
    request forces Zen Mode's walls starts with them. Without the hold the first session started with the user's walls
    and the request then loaded the preview a second time.
  - A zenWalls change (the row, a map request's Apply / Revert through the layers) is the shell call Call::ZenWalls
    (settings_apply: a key change only, as main.js's listener); zen_walls_changed stages the session again when the walls
    differ from Player::preview_zen, or when a staged Zen preview is under way.
  - Replays have no Zen Mode: the Notes row is the preview's only; the choice stays for the next preview.
- **The object switches** (Player tab, "Objects"; bsr-shell-core query::ObjectKind, bsr-shell-play settings_apply):
  - The 8 rows are index.html's. Their keys (showNotes .. showHeadset) are page values from query::view_page at the
    start (shown unless ?hide= names them), so a change lands in the page layer and settings.json never holds them.
  - settings::panel_defaults (panel.js Resets: the defaults and the 8 switches shown) is what the panes read as settings
    and what the row / section resets compare with and write.
  - Applier.hidden_objects is ViewerSwitches.hiddenObjects: Call::SetHiddenObjects(mask) (Player::set_hidden_objects)
    only when the mask changes, in init and changed(); nothing while it stays 0 (today's draws).
  - The bar's pill (#hiddenObjects, ui.js setHiddenObjects): before the speed button, amber (#ffcf66), the eye-slash and
    "Zen Mode" / "Notes, walls hidden" / "All objects hidden" (both joined by " · "), its title as the page's; at most
    640 px wide the icon alone (40 px). A click opens the panel on the Map view tab (Zen Mode alone) or the Player tab
    scrolled to Objects (Ui.scroll_section), and keeps the panels open (its click stops there on the page).
- **The link's view** (bsr-shell-core query/view.rs, bsr-app integration/deeplink; Zen 1's query.js viewOf / viewPage /
  hiddenMask / hiddenNames):
  - query::View, view_of, view_page, hidden_mask, hidden_names, ZenWalls; DROPPED_PARAMS + stream (a pasted link
    opens with the controls).
  - The app's links take zen (1 / true / yes / on), zenWalls (none / decor / all), hide (comma-separated letters: view_of
    leaves unknown names out), hud (0 / 1 / true / false), stream (1 / true) as viewer values (dropped, named, when off
    their shape).
  - At the start the view is main.js's: page layer = GAME_SETTINGS (held / game view) + view_page + --set. A link in the
    running app sets the view's page values (all 8 switches, the HUD and Zen walls it names, a stream's), Zen Mode and
    the stream view, as a new page takes them.
  - Fixtures (tools/shell-fixtures.mjs): 5 more link queries; "views" (28 queries: viewOf, viewPage, hiddenMask,
    hiddenNames); an apply run over a URL's view (applyObjects' set_hidden_objects calls).
- **?stream=1** (a window capture's source): its page values (autoplayOnLoad, loopReplays, the side views off) and
  ui.css's html.stream in the app: no bar, Home or side views' buttons, no status corner, notices, skip button, random
  replay card or context menu, the picker never opens by itself, the start page's first-start card never asks, and no
  cursor over the window. Cold: `bsr-app --url "beatleader-replays://open?...&stream=1"` with `--url` last (the rest of
  the command line is the link).
- **Seamless switches** (Swap 2's section 7; app/mapview.rs, load/):
  - App.pending is main.js `pending`: a map-view switch (a leaderboard row, "Map preview", the Notes choice, Zen Mode's
    walls, a map request's Apply / Revert in Zen) is staged beside the load that plays while that load has a session;
    without one (a first load still setting up) the swap holds the song as before. ?swap=0 swaps none.
  - Loader.staged: the loader's swap_replay is stage_replay followed by stage_focus(true) (Loader::keep_map; stage.js's
    stagedPlayer). The app brackets each of the staged loader's calls (its replies, poll_replay, poll_downloads,
    step_setup) with stage_focus(true / false), so they reach the staged switch; the score's reply stages it.
  - Loader.now is the song's time: the staged replay is ready with frames READY_AHEAD past it (loader.js readyAt).
  - try_commit runs in the frame before it draws (main.js tryCommit / stage.js commitWait): the staged setup's session
    JSON, the environment (the kept map's: in), the objects file, and the staged replay's frames to the song time + 2 s
    (SWAP_LEAD) or all of them (replay_status read focused). Then stage_commit, the load that played dropped, the per-load
    resets (swap_resets: what open_swap did at once before), a pass-through change made meanwhile, the session's hooks at
    once (session_hooks, factored out of pump), and playback on at the song's time: no pause, no resume, no loading text.
    A load before it that waited for a click: this one waits too (its song started from its time then).
  - promote: a staged switch the player cannot keep (another map or difficulty), or one that failed, becomes the load at
    once (the playing one's song paused; the unswap's song load, or the failure's message).
  - drop_pending (stage_cancel): a newer switch, any other load, Home. The map zip's bytes the staged loader took over go
    back to the load that plays.
  - **The map's settings request across a switch** (resetPage: `if (!l.swap) mapSettings.newLoad()`): a switch keeps the
    request with the user's Revert / Apply; only an unswap (another map) reads it anew. Before, every map-view switch
    (staged or not: open_swap's resets since Native 5/6) read the request again and so undid a Revert; in Zen Mode the
    Revert's own re-swap then put the forced walls back at once.
  - The pending mark: MapViewUi.pending ("preview" or the score's id): its leaderboard row pulses (.lbRow.pending: 1.1 s
    ease-in-out between white 0.05 and the accent's tint; still with UI animations off), and View.switching draws the
    timeline's moving stripe (html.switching #timelineTrack::after: 30% wide, white 0.45 at its middle; still white 0.2).
  - **What a swap downloads**: open_swap now sets the loader's start time to the switch's song time and streams the
    replay as a fresh load does (open_with's stream_replays / stream_songs / mirror). Before, a map-view switch fetched
    the score and then the whole replay file (stream_replays was false) and its start time was 0. Now the head, the tail
    and the frames come as range requests, and the switch is ready once the frames reach the song's time + 5 s
    (READY_AHEAD; staged: past the song's time when they arrive), then committed at + 2 s (SWAP_LEAD); the custom data
    and the remaining frames keep streaming. A replay already in the disk cache (a hovered row's prefetch) is read
    whole from it, as before. The map, the song and the environment are never fetched again by a switch.
- **The Map view tab during a replay inside the map view** (Native 16's open item): the tab shows for the whole map view
  (View.map_view), as the page's mapViewTab: the Notes section with the replay's hint (its Player link), Seeking,
  Bookmarks and Your maps. A map preview still opens the panel on it until another tab is chosen.
- **Texts**: the page's (Native 16's short texts) everywhere: the rows, titles and hints from index.html, the Notes
  buttons' titles from preview-ui.js, the pill's text and title from ui.js; none of the app's own.
- **Proof helpers**: ui-script `notes:cut|pass|zen`, `section:<tab>,<heading>`; probes `notes:<choice>`,
  `button:hiddenObjects:<text>`, `lb:pending:<row>` / `lb:pending:preview`, `lb:preview`, `timeline:switching`; events
  "notes", "open" (staged, promoted), "committed" (commitMs, the marks), "promoted", "stageCancelled", "previewMode" (a
  preview session's pass-through and Zen walls as the player has them).

### The page vs the app after Native 17 (the list, updated)
- **Built** (Native 17): Zen Mode and its walls in the map preview, the object switches and the pill, the link's view
  (zen, zenWalls, hide, hud, stream), the stream view, the staged map-view switches with their pending marks, the Map
  view tab in a map-view replay.
- **Waiting on the Zen port**: nothing left.
- **Otherwise**: as section 24's and 25's lists.

## 29. ReeSabers in the app (Native R1, 12-03)

The design: ReeSabers-Rust docs/Native-Design.md (the user's decisions of 12-03: the module is bundled on every
platform, loaded in-process, and updated with app releases only). The page is the spec: site/src/app/reesabers-ui.js,
reesabers-adapter.js and ext.js loadSetup. The model is bsr-shell reesabers.rs, tested against fixtures made from the
page's JS (tools/shell-fixtures.mjs, js-reesabers.json; the setups' sections frozen since 12-05, when the page
moved to the crate itself: crates/bsr-reesabers-web -> site/src/app/pkg-reesabers). Windows only for now: the Apple and Linux module paths are
placeholders.
- **The module** (app/reesabers/):
  - `reesabers.dll` beside the exe, or `--reesabers-module <path>`.
  - It is loaded through bsr-engine's LibraryBridge (the page's wasm ABI as a native library). The player's Hello
    refuses another protocol version.
  - Without the module, the Sabers tab says the build has none, and nothing is fetched.
  - Once opened, the library stays loaded (a second, pinned handle). Its state lives in the library's statics, and the
    module's Hello starts it over: ReeSabers-Rust crates/reesabers resets its Module on Hello.
  - ReeSabers-Rust tools/build.py --native builds it with the static C runtime, so it imports only system DLLs.
- **Which setup shows**: the link's, the replay player's, or mine, chosen by rs::source_of / rs::effective as the page
  chooses.
  - The link's: `?reesetup=` / `?reesaber=` from the command line and app links (deeplink.rs keeps them).
  - The replay player's: GET {api}/player/{id}/reesabers. A 404 or any failure means none.
  - Mine: settings.json `reesabersSetup` / `reesabersSource`.
- **Applying** (rs::plan, in two steps, as ext.js loadSetup does since M13's QA fixes): it runs 120 ms after the last
  change.
  - First the presets' viewer records. A 404 leaves that preset's groups out with "preset N: 404", as the adapter does.
  - Then `plan`: the files to fetch (https, or http from --reesabers-api's host). The library is opened when the
    module starts fresh. A load that fails changes nothing.
  - `Pending::finish` then carries out the calls.
  - A group whose file didn't download is left out with that text. So is a group whose file got an Error log line in
    the module's answer: the app's bridge wrapper reads the Error lines (ext.js `call.errors`). The other groups are
    still equipped.
  - An unreadable file isn't sent again to the same module instance. With no group left, the module stops.
  - The setup already on its way isn't applied again.
  - A module that fails in a call (a panic in the library, so the call returns null): the base sabers show, the status
    says so, and the next change starts it over (ext.js `onDead`).
  - Before it stops the module, the app unequips the slots and drops the presets, because the library keeps its state.
- **The Sabers tab** (ui/reesabers.rs) draws the page's section:
  - the status, the errors and the not-drawn note;
  - Show (Player's / Mine / None, locked by a link, with "Keep it as mine"), the player line with "Copy to mine";
  - My setup: 7 categories, 11 lists, at most 4 groups each. A group's settings have the mod's ranges and the editor's
    typed ranges, Simple / Advanced visibility, Reset, Copy to the other hand. Copy link, Clear;
  - Browse presets: search, sort, order, part and tag chips, 24 cards a page with covers, Left / Right / Both / Add;
  - "Save to my profile": the app has no login yet, so it opens the page with `?reesetup=<mine>` in the system
    browser.

  The texts are the page's, except that "the page's link" reads "the link".
- **Proof helpers**:
  - switches `--reesabers-module`, `--reesabers-api`;
  - ui-script `ree:setup`, `ree:browse`, `ree:group:<list>:<index>`;
  - events reesabersModule, reesabersStart, reesabers (slots, errors, status), reesabersFailed, reesabersSaveOnWeb;
  - held shots and the bench wait until the setup is on (ree_settled).
- **Tester build**: `D:\bsr-releases\test-5-reesabers`. The zip's folder holds "BeatLeader Replays.exe" and
  "reesabers.dll". The notices add the module's section.
- **Proofs** (bsrr-win, Ground Pound at 127 s, two free-camera poses, 1920x1080; the M14 mock's preset records):
  - Pixels off by more than 8, app vs page:

    | Setup | Pose 1 | Pose 2 |
    |---|---|---|
    | everything | 0.04% | 0.10% |
    | `?reesaber=7` | 0.01% | 0.01% |
    | a setup with a 404 file and an unreadable file | 0.01% | 0.00% |

    In the last setup the app and the page left out the same groups with the same two errors.
  - Frame CPU on the bench (120-135 s at 60 fps), p50 / p90: no ReeSabers 1.91 / 2.02 ms, `?reesaber=7` 2.08 /
    2.20 ms, everything 4.14 / 4.47 ms.
  - The Sabers tab: the status, the errors, the not-drawn note and the player line read as the page's.
- **Polish (12-03)**:
  - **The browser is the page's grid (.rsGrid).**
    - Two columns, or one when the window is at most 520 px wide. Each row of cards is as tall as its tallest card.
    - A card is a 16:9 cover (cropped as object-fit: cover, top corners rounded), the name, "by <owner> · <parts>",
      and a row per file.
    - The file row wraps as the page's flex row: the name at its own width, the kind's badge, then Left / Right / Both
      (or Add) as one item. An item that doesn't fit starts the next line; the name grows to push its line's other
      items right.
    - While the next page loads, the grid is at half opacity and inert. The pager is centred.
    - The order control is the page's arrow, turned down for descending.
  - **Small parts.**
    - The icon buttons are unfilled until hovered, as .iconButton is.
    - A link's Show is at 0.55 opacity, as the page's disabled buttons are.
    - Covers decode at up to 512 px (before: 96) and are cropped, not stretched; the group rows' covers too.
  - **The CPU per frame.** The `?reesaber=7` bench's 5.7 ms of process CPU per frame came from one frame. The preset
    arrived 0.26 s after playback, so the frame that built its groups (the pipelines, compiled with FXC on the main
    thread) fell inside the sweep: bench[0] was 2,735 ms.
    - Per thread, nearly all of the CPU is the main thread's.
    - The sweep and the held shots now wait for that build frame (ree_settled). The report gives
      `reesabersBuildMs` and the `reesabersBuilt` event.
    - The report also gives `benchThreadsMsPerFrame`, each thread name's CPU over the sweep.
    - Numbers on the box (four runs with `?reesaber=7`; three with no ReeSabers):

      | Case | Frame CPU p50 | Process CPU per frame |
      |---|---|---|
      | No ReeSabers | 1.89-1.91 ms | 2.15-2.23 ms |
      | `?reesaber=7` | 2.03-2.07 ms | 2.29-2.79 ms |

      The main thread holds 2.06-2.58 ms of the link's process CPU. The audio thread takes 0.05-0.23 ms; the rest is
      under 0.06 ms.
    - The build frame is 2.74-2.78 s with FXC and 0.98 s with DXC (Chrome's dxcompiler.dll). For the everything setup
      it is 3.22 s, but that frame is the session's first and holds the environment's pipelines too. Moving the
      pipelines off the main thread (async pipelines, or DXC) is the later engine round that section 8 names.
  - **The module's `shipping` feature** (ReeSabers-Rust): the app's bundled DLL compiles out the REESABERS_*
    switches. The held shots with it match the page's as before: 0.04% / 0.10% of pixels off by more than 8.
  - **Tester build**: `D:\bsr-releases\test-5-reesabers\BeatLeader-Replays-0.1.0-test5b-reesabers-windows-x64.zip`
    ("0.1.0 test 5b reesabers"), with the shipping module and its notices beside it.

## 30. ReeSabers in the AppImage and the Apple apps (Native R2, 12-03)

The module comes from ReeSabers-Rust `tools/build.py`, shipping, with one command per platform:
- trainer: `--native-only`, giving `libreesabers.so` (needs glibc 2.33);
- the Mac: `--native-only --ios`, giving a universal `libreesabers.dylib` (macOS 11.0) and `ReeSabers.framework` for
  devices and for the simulator (iOS 16.0).

The app opens it by its path (app/reesabers/, `platform::REESABERS_MODULE_FILE`):
- **Linux**: beside the program, `usr/bin/libreesabers.so` in the AppImage. build-appimage.sh takes the module as its
  7th argument.
- **macOS**: `Contents/Frameworks/libreesabers.dylib`. The bundle is signed inside out: the module, the executable,
  then the bundle.
  - The hardened runtime's library validation lets the app load only libraries signed by its own team. An ad-hoc
    bundle with the hardened runtime therefore can't open the module: the app says "The ReeSabers module did not
    start".
  - So the release is the Developer ID signing in the user's Terminal: `~/bsrr/rs2/sign-and-notarize-test6.sh`. It
    signs the module, the executable and the bundle, checks that the module and the app have the same team, and runs
    the signed app once to see it start the module. It then makes the signed tester zip and tries notarization.
  - The checks over SSH ran an ad-hoc copy without the hardened runtime.
- **iOS / iPadOS**: `Frameworks/ReeSabers.framework/ReeSabers`, since the App Store takes no loose dylibs.
  - The Xcode project's new phase "Embed the ReeSabers module" copies the framework named by the build setting
    `BSR_REESABERS_FRAMEWORK` into the app and signs it with the app's identity (`EXPANDED_CODE_SIGN_IDENTITY`). An
    export re-signs it for distribution. Without the setting, the app is built without ReeSabers.
  - build-ios.sh passes `BSR_REESABERS_FRAMEWORK` from the environment.
  - CURRENT_PROJECT_VERSION is 5.
  - testflight-upload.sh (tf5 on) pins the framework beside the binary (`out/<pin>/ReeSabers.framework` +
    `ReeSabers.sha256`). It checks that the archive's and the exported IPA's framework are the pinned build (LC_UUID),
    and that the exported one is signed by the team.

The checks used the replay 34387949 held at 127 s with `?reesaber=7`.

- **Where the module loaded from** (the `reesabersModule` event):
  - trainer: the running AppImage's mount, `.../.mount_BeatLe.../usr/bin/libreesabers.so`;
  - the Mac: the bundle's `Contents/MacOS/../Frameworks/libreesabers.dylib`;
  - the iPad Pro 11" (M4) simulator on iOS 27.2: the installed app's `Frameworks/ReeSabers.framework/ReeSabers`.
- **Held shots against Windows'** (pixels off by more than 8):

  | Platform | With `?reesaber=7` | Without ReeSabers |
  |---|---|---|
  | Linux (Vulkan) | 0.00% / 0.00% | 0.00% / 0.00% |
  | macOS (Metal) | 0.01% / 0.00%, mean 0.95 / 1.10 | 0.01% / 0.00%, mean 0.96 / 1.11 |

  On the Mac the small mean difference is there without ReeSabers too: it is the Metal path's, not the module's. No
  float-math difference shows on this preset.
- **Frame CPU p50, no ReeSabers against `?reesaber=7`** (two benches each, 120-135 s at 60 fps):

  | Machine | No ReeSabers | `?reesaber=7` | Build frame (the module's pipelines) |
  |---|---|---|---|
  | trainer | 0.78 ms | 0.78-0.88 ms | 370-379 ms |
  | M1 MacBook Air | 8.04-8.20 ms | 8.81-9.13 ms | 3.6 s at first, 29-52 ms once Metal has cached it |
  | iPad simulator | | | 3.9 s at first, 60 ms after |

  trainer's GPU was at 99% from the other session's training throughout. The Mac was indexing (Spotlight) and its
  load average was high.
- **The Sabers tab** in the iPad simulator: the status, the grid and the cards as on Windows. trainer's :0 session
  gave the window no frames (minimized), so no Linux UI shot.
- **Packages**:
  - `D:\bsr-releases\test-6-reesabers\BeatLeader-Replays-0.1.0-test6-reesabers-linux-x86_64.AppImage` and the Linux
    and macOS notices beside it;
  - the Mac's bundle at `~/bsrr/rs2/out/mac/BeatLeader Replays.app` (ad-hoc), which the user's signing script turns
    into the macOS tester zip;
  - TestFlight build 5 pinned at `~/bsrr/testflight1/out/tf5`. `testflight-upload.sh tf5 check` passed: an unsigned
    archive with the pinned binary and framework, build 5.
- **The start-failure event**: a module that doesn't load now logs `reesabersNotStarted` with the reason (on the Mac
  it was silent). The test 6 builds predate it.

## 31. Custom models, the inner tabs, the Walls tab (Native 18, 12-05)

The page's custom models (custom_sabers.md) and its settings changes of 12-05, in the app:
- **Custom models** (app/custom_models.rs): sabers, notes and walls, with the page's keys `custom<Kind>Enabled` and
  `custom<Kind>Url` (defaults.rs; the drift test compares them with the page's).
  - **Uploading**:
    - The upload opens the kind's file dialog (FileDialog::CustomSaber, CustomNote or CustomWall): its extensions,
      plus All files on Windows and Linux.
    - `bsr_vivify::custom::convert` runs on a "custom-model" thread, with a 90 s limit.
    - The player then loads the pack with `custom_begin` / `custom_step` (6 ms a frame, 120 s limit) until the model
      draws.
  - **Storage**:
    - The original file is kept as `custom-<kind>.bin` beside the settings (written to `.part`, then renamed). Its
      name is in state.json `bsr.custom<Kind>File`.
    - It is converted again at each start.
    - With --no-save nothing is kept, and the status says to upload it again after restarting.
  - **URLs**: HTTP or HTTPS only, fetched without the disk cache. Each URL's pack is kept for the run.
  - **Status**: the status lines and errors are the page's. A failed replacement keeps the active model, with the
    error shown.
  - **Proof support**: the `customModel` event (kind, status, then name or error). Held shots and the bench sweep wait
    until every kind has settled.
- **ReeSabers by tab** (app/reesabers/scope.rs):
  - The Sabers tab holds sabers, platform and headset; the Notes tab holds notes and bombs.
  - Each tab has its own status, not-drawn note, browser (parts, search, page) and auto-open.
  - An active upload empties its lists before the setup applies, as the page does: a saber empties sabers; a note
    empties notes, and bombs too when the note model has a bomb.
- **The inner tabs** (ui/settings/sub_tabs.rs): Sabers and Notes show "Saber settings" / "Note settings", "ReeSabers"
  and "Custom model".
  - A pick stays for the run.
  - Until then, ReeSabers opens by itself when the page would open it, but never while the tab is on screen.
- **The Walls tab**: the custom wall only.
- **Proof helpers**:
  - the ui-script steps `ree:inner:<settings|reesabers|custom>` and `dialog:CustomSaber|CustomNote|CustomWall`
    (answered by --dialog-proof);
  - the probes `subtabs:<id>`, `button:custom:<kind>` and `custom:<kind>:<status>:<text>`.
  - The Windows dialogs now take --dialog-proof too: each is configured, logged as `dialogProof` (title, file types,
    answer) and not shown. Before, only Linux and the Apple platforms had it.
- **Native pipelines of a custom model**: natively a Vivify load made no pipelines (each is made at its first frame),
  so `has_model_draws` refused every model: "the wall has no drawable model on this device: … 1 draws, 0 pipelines".
  `VivifyLoad::prime_first_frame` makes the first frame's pipelines during the load, one per step, as the browser's
  load waits for them. Custom models use it; map Vivify loads don't.
- **The page's other changes since section 30**:
  - **Scene** (`lightshowMode`, Environment tab): "Lightshow only" hides notes, bombs, walls, sabers and the
    interactable walls (mask 367, new bit 256). It also mutes hit sounds and hides the HUD's scores, PAUSED / THE END,
    the restart button, the loading and gesture texts and the hit scores. The FPS readout stays.
  - **Frame rate limit** (`fpsLimit`, Graphics tab; shell/frame.rs): main.js's grid of 1 / min(240, limit) s,
    restarted when the limit changes. A frame is drawn once its point is less than 0.5 ms away, and missed points are
    skipped. It is off with --bench. The egui UI is capped with the scene; the page's HTML UI is not.
  - **Walls in Zen mode**: "Non-interactable" (`zenWalls` code 3). Links take it in any case.
  - **Environment effects** `off` (3).
  - **Link names**: `scoreIdBL`, `characteristic` and `replayUrl` stand in for `scoreId`, `mode` and `link`. A lone
    `map` is a hash, a key or a zip link. A hash or key `map` with `bsor` is refused.
  - **hidePlatform** (no row on the page either; `--set` or a settings file): adds `obj:platform` for the loaded
    environment.
  - **The camera's settings listener** (Cameras::setting_changed): `fpvCameraIsOn` or `camera` set from anywhere moves
    the camera, the camera's own writes included, as on the page.
  - **Not ported**: query.js `integrationPage`'s link-only settings (fpsLimit/maxFps, pixelRatio/renderScale,
    disableGameUI, lights, lightshow; such a link is refused, not dropped) and the TA / TARF load forms.
- **Proofs** (bsrr-win, Venomous Firefly E+ score 35750170, 1600x900, the user's Quest samples; scratch
  box/cm-app.ps1):
  - **Uploads** through the dialogs (OrbSorcerer .whacker, Randomized Minecraft Blocks .cyoob, Wobbly Box .box): each
    is active 1.1 s, 4.4 s and 0.8 s after its dialog. The three files are kept as `custom-<kind>.bin`.
  - **Switches**: off gives the defaults; back on reconverts the kept file.
  - **Restart**: all three are active again 0.9-4.1 s after launch.
  - **The page's frame**: the same models at 1:45 as the page's probe.
  - **URLs**: Rainbow Acid Box from a local server is active. A missing note file reads "Note download: HTTP 404".
  - **Texts**: the inner tabs, the Walls tab and the status lines read as the page's.
  - **The parity items**: "Lightshow only" leaves only the environment. `fpsLimit=30` drew 825 frames against 1651
    without it, over the same 28 s. `?scoreIdBL=` loads the score.
  - **A seek artifact (open)**: after a seek from 14 s to 105 s, a Minecraft block stays in the air at the left. A run
    paused at the same time without the seek doesn't show it. The page's probe loaded at 105 s and didn't seek, and
    the engine code is shared, so it is likely not native-only (unverified).
  - **Not built this round**: Linux and the Apple targets; their dialog specs are covered by the tests.
