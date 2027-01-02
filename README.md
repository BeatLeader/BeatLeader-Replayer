# BeatSaber-Rust-Replays

A Beat Saber replay viewer that draws replays the way the game does. It runs in the browser on WebGPU at
[replayer.beatleader.com](https://replayer.beatleader.com), and as a native app for Windows, macOS, Linux and iOS.

- BeatLeader replays and map previews, with the game's environments, lights, notes, sabers and walls
- Chroma, Noodle Extensions, Mapping Extensions and Vivify maps
- Cinema videos, HitScoreVisualizer configs and the game's hit sounds

## AI Disclosure
This project was started in May 2026 largely as an experiment of implementing accurate visuals via agentic loops  with validation to our outdated javascript replay viewer. As such the entire project is an agentic project, and most changes are made through LLMs. We simply would not have been capable of implementing the degree of game accuracy without that workflow, and we put a lot of manual effort into reviewing and testing every change.

Generative AI (images, video, audio) are not and will not be used in this project.

Changes are guided by our own choices and decisions, we don't simply ask an AI to "implement this" with a screenshot. We've refined everything based on feedback and will continue to do so! If you'd like to use another viewer, there are many others available for Beat Saber.

## Building

You need Rust through [rustup](https://rustup.rs) (`rustup toolchain install` sets up the version and the wasm target
named in `rust-toolchain.toml`), [wasm-pack](https://rustwasm.github.io/wasm-pack/) 0.13, Node.js 24 and Python 3.

The web page:

```sh
wasm-pack build crates/bsr-web --target web --out-dir ../../site/src/app/pkg --release
wasm-pack build crates/bsr-boot-web --target web --out-dir ../../site/src/app/pkg-boot --release
wasm-pack build crates/bsr-vivify-web --target web --out-dir ../../site/src/app/pkg-vivify --release
wasm-pack build crates/bsr-reesabers-web --target web --out-dir ../../site/src/app/pkg-reesabers --release
wasm-pack build crates/bsr-library-web --target web --out-dir ../../site/src/app/pkg-library --release
wasm-pack build crates/bsr-live-web --target web --out-dir ../../site/src/app/pkg-live --release
wasm-pack build crates/bsr-hsvedit-web --target web --out-dir ../../site/src/app/pkg-hsvedit --release
wasm-pack build crates/bsr-vorbis-web --target web --out-dir ../../site/src/app/pkg-vorbis --release
wasm-pack build crates/bsr-tarf-web --target web --out-dir ../../site/src/app/pkg-tarf --release
wasm-pack build crates/bsr-mp4-web --target web --out-dir ../../site/src/app/pkg-mp4 --release
wasm-pack build crates/bsr-gif-web --target web --out-dir ../../site/src/app/pkg-gif --release
wasm-pack build crates/bsr-webp-web --target web --out-dir ../../site/src/app/pkg-webp --release
# the Worker's link preview card (/preview.png); the page runs without it
RUSTFLAGS="-C target-feature=+simd128" CARGO_TARGET_DIR="$PWD/target/card" wasm-pack build crates/bsr-card-web --target web --out-dir ../../site/src/lib/server/pkg-card --release
cargo run --release -p bsr-classic
cd site && npm ci && cd ..
python tools/serve.py
```

Then open `http://127.0.0.1:3020/?scoreId=<BeatLeader score id>`. `tools/serve.py` serves `web/` and runs the page's
SvelteKit dev server (`site/`, which serves the page's modules as sources) behind it. In `site/`: `npm run check` (types
and Svelte), `npm test`, and `npm run build` for the Cloudflare Worker, which also answers link-preview crawlers with
BeatLeader's preview of the replay. The build bundles the page's scripts (`site/vite.client.ts`).

The native app:

```sh
cargo run --release -p bsr-app
```

Tests: `cargo test --release --workspace`, and `node tools/<name>-tests.mjs` for the page's scripts (with the wasm
packages above built).

## Docker

Run `docker compose up --build -d`, then open `http://127.0.0.1:8080/`. See [Docker setup](docs/docker.md) for ports, configuration mounts and public HTTPS hosting.

## Browser integrations

Open TARF recordings with `?tarfPath=<URL>` or the file picker, and TA live streams with
`?liveSource=ta&playerId=<ID>`. Use `?config=<JSON URL>` or browser messages for a full setup.

- [Compositor: players, cameras, transparent embedding and shared audio](docs/compositor.md)
- [Browser messages and configuration](docs/postmessage_protocol.md)
- [Query parameters](docs/query_parameters.md)
- [TARF files](docs/tarf.md) and [TA live streams](docs/ta_live.md)
- [Moment compilations (.bkmc)](docs/bkmc.md): highlight clips played one after another
- [Anticheat files and the Inspect tool](docs/anticheat.md): every cut against its hitbox, recordings compared, flat views
- [Real-data browser tests](docs/browser_testing.md)

## Layout

| Path                                      | What's there                                                             |
| ----------------------------------------- | ------------------------------------------------------------------------ |
| `crates/bsr-game`                         | Gameplay without a GPU: notes, walls, arcs, replay poses, the light show |
| `crates/bsr-engine`                       | The WebGPU renderer and the game's shaders                               |
| `crates/bsr-particles`                    | Unity particle systems                                                   |
| `crates/bsr-vivify`                       | Vivify bundles: reading them and converting their shaders                |
| `crates/bsr-player`                       | The player the page and the app share                                    |
| `crates/bsr-web`, `crates/bsr-*-web`      | The page's wasm modules (Vivify and ReeSabers: loaded on first use)      |
| `crates/bsr-app`                          | The native app                                                           |
| `crates/bsr-shell-*`                      | The page's logic in Rust (core, play, hud, library, reesabers)           |
| `crates/bsr-format`, `crates/bsr-pack`    | File formats: replays, maps, environment packs                           |
| `crates/bsr-classic`                      | The classic stage's pack                                                 |
| `crates/bsr-shot`, `crates/bsr-native`    | Headless rendering for comparisons with the game                         |
| `crates/bsr-saber-gif`                    | A custom saber turning on a dark background, as a looping GIF or WebP    |
| `site/`                                   | The page: SvelteKit (TypeScript) and its Cloudflare Worker               |
| `site/src/app/`                           | The page's scripts and their wasm packages (`pkg*`, built)               |
| `web/`                                    | The page's static files: assets, the overlay host script, test pages     |
| `shared/`                                 | Files the page and the app both read: data manifest, icons               |
| `tools/`                                  | The dev server, tests and data scripts                                   |
| `docs/`                                   | Design notes and the progress log                                        |

## License

GPL-3.0-or-later, see [LICENSE](LICENSE). The extension module protocol, [crates/bsr-ext](crates/bsr-ext), is MIT
([its LICENSE](crates/bsr-ext/LICENSE)), so separately built modules under any licence can speak it.

Some parts come from other projects; their notices are kept in the source files:

- [BeatSaberTheater](https://github.com/BeatSaberTheater/BeatSaberTheater) (Cinema) and the
  [BeatLeader website](https://github.com/BeatLeader/beatleader-website)'s characteristic icons: GPL-3.0
- [HitScoreVisualizer](https://github.com/ErisApps/HitScoreVisualizer), [BSAudioLink](https://github.com/Aeroluna/BSAudioLink)
  and [AudioLink](https://github.com/llealloo/vrc-udon-audio-link): MIT
- Unity's [crunch](https://github.com/Unity-Technologies/crunch) decoder: zlib
- The Teko font: SIL Open Font License 1.1
- The project began as a rewrite of [BeatSaber-Web-Replays](https://github.com/BeatLeader/BeatSaber-Web-Replays)
  (MIT, © 2018 Supermedium), which the classic stage's models and textures come from.

Custom sabers (CustomSabersLite `.saber`, CustomModels `.whacker`, SabersCore `.saber2`, legacy Quest `.qsaber`), notes (`.bloq`, `.cyoob`, `.qbloq`) and walls (`.box`, `.qwall`) can be uploaded in Settings → Sabers, Notes and Walls, on the page and in the native apps. See [custom models](docs/custom_sabers.md) for conversion, Vivify map priority, configuration and real-bundle tests.
