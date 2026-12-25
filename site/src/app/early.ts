// The load's first requests, started from the page's head while main.ts's module graph still loads.
import * as boot from "./boot-pkg.ts";
import DATA from "../../../shared/data.json" with { type: "json" };
// the loader's and the song's module graphs load with the first requests, before main.ts's
import "./load/loader.ts";
import "./audio/song.ts";
import { prefetchPreview, prefetchScore } from "./load/prefetch.ts";
import { loadOf } from "./load/query.ts";
import { dataUrl } from "./net/net.ts";
import type { InfoHandler } from "./load/loader-types.ts";
import { inflateAll, startPack } from "./load/pack.ts";
import init, { map_environment } from "./pkg/bsr_web.js";
import { GAME_SETTINGS, Settings } from "./settings/settings.ts";

const params = new URLSearchParams(location.search);
const scenes = new boot.SceneIndex(JSON.stringify(DATA.scenes));
export const gameView =
  params.get("bench") !== null ||
  params.get("t") !== null ||
  params.get("gameSettings") === "1";

export function envOverride(settings: Settings): string | null {
  return (
    scenes.env_override(
      JSON.stringify(settings.get("environment") ?? null),
      settings.configured("environment"),
      params.get("env") ?? undefined,
    ) ?? null
  );
}

// The scene of the environment a replay recorded, when the index has its pack.
export const recordedScene = (recorded: unknown): string | null =>
  typeof recorded === "string"
    ? (scenes.recorded_scene(recorded) ?? null)
    : null;

// The Environment setting's "player": the recorded scene, else (null) the map's.
export const playerScene = (settings: Settings, recorded: unknown) =>
  settings.get("environment") === "player" ? recordedScene(recorded) : null;

export const wasm = init({
  module_or_path: (window as unknown as { __bsrWasm: Promise<Response> })
    .__bsrWasm,
});
export const objects: Promise<Uint8Array | null> = inflateAll(
  dataUrl(DATA.objects),
).catch((e: unknown) => (console.warn("objects", e), null));

export const packOf = (scene: string | null | undefined): string =>
  scenes.pack_of(scene ?? undefined);

export const sceneOfPack = (pack: string): string | null =>
  scenes.scene_of(pack) ?? null;

let resolveEarlyPack: (pack: string) => void;
export const earlyPack = new Promise<string>(
  (resolve) => (resolveEarlyPack = resolve),
);

function startEarlyPack(settings: Settings): InfoHandler | null {
  const override = envOverride(settings);
  if (override) {
    startPack(override);
    resolveEarlyPack!(override);
    return null;
  }
  return (bytes, mode, difficulty) =>
    wasm
      .then(() => {
        const scene = map_environment(
          new Uint8Array(bytes),
          mode || "",
          difficulty || "",
        );
        if (scene === undefined) return;
        const pack = packOf(scene);
        startPack(pack);
        resolveEarlyPack(pack);
      })
      .catch((e) => console.warn("early environment", e));
}

const scoreId = params.get("scoreId");
if (scoreId && navigator.gpu && !params.has("config")) {
  const settings = new Settings(gameView ? GAME_SETTINGS : {});
  const whole =
    params.get("whole") === "1" || !!settings.get("downloadFilesFirst");
  const onFolderInfo = startEarlyPack(settings);
  const song = params.get("t") === null && params.get("bench") === null;
  prefetchScore(scoreId, {
    whole,
    first: true,
    song,
    mirror: params.get("mirror") !== "0",
    onFolderInfo,
  });
}

if (/\/editor$/.test(location.pathname) && navigator.gpu) {
  void import("../editor/wasm.ts").then((m) => m.editorWasm());
  void import("../editor/stylesheet.ts").then((m) => m.linkStylesheet());
  const target = loadOf(params);
  if (target?.kind === "preview" && params.get("mirror") !== "0") {
    const settings = new Settings(gameView ? GAME_SETTINGS : {});
    const whole =
      params.get("whole") === "1" || !!settings.get("downloadFilesFirst");
    prefetchPreview(target.source, target.mode, target.difficulty, {
      song: !whole,
      onInfo: startEarlyPack(settings),
    });
  }
}

// Made once the requests are out: the constructor blocks while the audio device opens (85-310 ms in Chrome on Windows).
export const audioContext = new (
  window.AudioContext ||
  (window as unknown as { webkitAudioContext: typeof AudioContext })
    .webkitAudioContext
)({ latencyHint: "interactive", sinkId: "default" } as AudioContextOptions);
