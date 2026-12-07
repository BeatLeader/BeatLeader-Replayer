// The load's first requests, started from the page's head while main.ts's module graph still loads.
import * as boot from "./boot-pkg.ts";
import DATA from "../../../shared/data.json" with { type: "json" };
// the loader's and the song's module graphs load with the first requests, before main.ts's
import "./load/loader.ts";
import "./audio/song.ts";
import { prefetchScore } from "./load/prefetch.ts";
import { dataUrl } from "./net/net.ts";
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

const scoreId = params.get("scoreId");
if (scoreId && navigator.gpu && !params.has("config")) {
  const settings = new Settings(gameView ? GAME_SETTINGS : {});
  const whole =
    params.get("whole") === "1" || !!settings.get("downloadFilesFirst");
  const override = envOverride(settings);
  if (override) {
    startPack(override);
    resolveEarlyPack!(override);
  }
  const onFolderInfo = override
    ? null
    : (bytes: ArrayBuffer | Uint8Array, mode: string, difficulty: string) =>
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
  const song = params.get("t") === null && params.get("bench") === null;
  prefetchScore(scoreId, {
    whole,
    first: true,
    song,
    mirror: params.get("mirror") !== "0",
    onFolderInfo,
  });
}

// Made once the requests are out: the constructor blocks while the audio device opens (85-310 ms in Chrome on Windows).
export const audioContext = new (
  window.AudioContext ||
  (window as unknown as { webkitAudioContext: typeof AudioContext })
    .webkitAudioContext
)({ latencyHint: "interactive", sinkId: "default" } as AudioContextOptions);
