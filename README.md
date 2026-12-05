# BeatSaber-Rust-Replays

A Beat Saber replay viewer that draws replays the way the game does. It runs in the browser on WebGPU at
[replayx.beatleader.com](https://replayx.beatleader.com), and as a native app for Windows, macOS, Linux and iOS.

- BeatLeader replays and map previews, with the game's environments, lights, notes, sabers and walls
- Chroma, Noodle Extensions, Mapping Extensions and Vivify maps
- Cinema videos, HitScoreVisualizer configs and the game's hit sounds

## Building

You need Rust through [rustup](https://rustup.rs) (`rustup toolchain install` sets up the version and the wasm target
named in `rust-toolchain.toml`), [wasm-pack](https://rustwasm.github.io/wasm-pack/) 0.13 and Python 3.

The web page:

```sh
wasm-pack build crates/bsr-web --target web --out-dir ../../web/pkg --release
wasm-pack build crates/bsr-vivify-web --target web --out-dir ../../web/pkg-vivify --release
cargo run --release -p bsr-classic
python tools/serve.py
```

Then open `http://127.0.0.1:3020/?scoreId=<BeatLeader score id>`.

The native app:

```sh
cargo run --release -p bsr-app
```

Tests: `cargo test --release --workspace`, and `node tools/<name>-tests.mjs` for the page's scripts.

## Docker

Run `docker compose up --build -d`, then open `http://127.0.0.1:8080/`. See [Docker setup](docs/docker.md) for ports, configuration mounts and public HTTPS hosting.

## Browser integrations

Open TARF recordings with `?tarfPath=<URL>` or the file picker, and TA live streams with
`?liveSource=ta&playerId=<ID>`. Use `?config=<JSON URL>` or browser messages for a full setup.

- [Compositor: players, cameras, transparent embedding and shared audio](docs/compositor.md)
- [Browser messages and configuration](docs/postmessage_protocol.md)
- [Query parameters](docs/query_parameters.md)
- [TARF files](docs/tarf.md) and [TA live streams](docs/ta_live.md)
- [Real-data browser tests](docs/browser_testing.md)

## Layout

| Path                                      | What's there                                                             |
| ----------------------------------------- | ------------------------------------------------------------------------ |
| `crates/bsr-game`                         | Gameplay without a GPU: notes, walls, arcs, replay poses, the light show |
| `crates/bsr-engine`                       | The WebGPU renderer and the game's shaders                               |
| `crates/bsr-particles`                    | Unity particle systems                                                   |
| `crates/bsr-vivify`                       | Vivify bundles: reading them and converting their shaders                |
| `crates/bsr-player`                       | The player the page and the app share                                    |
| `crates/bsr-web`, `crates/bsr-vivify-web` | The page's wasm modules                                                  |
| `crates/bsr-app`                          | The native app                                                           |
| `crates/bsr-shell-*`                      | The page's logic in Rust (core, play, hud, library, reesabers)           |
| `crates/bsr-format`, `crates/bsr-pack`    | File formats: replays, maps, environment packs                           |
| `crates/bsr-classic`                      | The classic stage's pack                                                 |
| `crates/bsr-shot`, `crates/bsr-native`    | Headless rendering for comparisons with the game                         |
| `web/`                                    | The page                                                                 |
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

Custom sabers (SaberFactory `.saber`, CustomModels `.whacker`, legacy Quest `.qsaber`), notes (`.cyoob`, `.qbloq`) and walls (`.box`, `.qwall`) can be uploaded in Settings → Sabers, Notes and Walls, on the page and in the native apps. See [custom models](docs/custom_sabers.md) for conversion, Vivify map priority, configuration and real-bundle tests.
