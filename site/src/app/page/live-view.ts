// The live view (?live=, ?taLive=): its loads are newLoad's, marked `load.live`.
import { envOverride, packOf } from "../early.ts";
import type { LivePage } from "../live/live.ts";
import { startPack } from "../load/pack.ts";
import { map_environment } from "../pkg/bsr_web.js";
import { dropPending, newLoad, seek } from "./loads.ts";
import {
  bsr,
  currentTime,
  duration,
  mark,
  page,
  params,
  settings,
  type PageLiveView,
} from "./state.ts";

export async function startLive(
  playerId: string,
  options: { socket?: string; delay?: number } | null = null,
) {
  leaveLive();
  const start = ++page.liveStarts;
  page.currentSource = null;
  page.startPage.hide();
  const views = options
    ? { ta: await import("../live/ta-live.ts") }
    : { beatLeader: await import("../live/live.ts") };
  if (start !== page.liveStarts) return;
  const envOfInfo = (
    bytes: Uint8Array | ArrayBuffer,
    mode: string,
    difficulty: string,
  ) => {
    const scene = map_environment(
      new Uint8Array(bytes),
      mode || "",
      difficulty || "",
    );
    if (scene === undefined) return null;
    const pack = envOverride(settings) || packOf(scene);
    startPack(pack);
    return { scene, pack };
  };
  const livePage = {
    params,
    settings,
    song: page.song,
    player: () => page.player,
    load: () => page.load,
    pending: () => page.pending,
    dropPending,
    newLoad,
    seek,
    currentTime,
    duration,
    notify: page.ui.notify,
    hitSoundsRefresh: () => page.hitSounds.refreshTimes(true),
    rate: () => page.song.speed || 1,
    mark,
    loadedEnv: () => page.loadedEnv,
    envOfInfo,
    packOf: (scene: string) => envOverride(settings) || packOf(scene),
  };
  const view = views.ta
    ? new views.ta.TaLiveView(livePage, options!)
    : new views.beatLeader!.LiveView(livePage as unknown as LivePage);
  const liveView = view as unknown as PageLiveView;
  page.liveView = liveView;
  bsr.live = liveView;
  liveView.start(playerId);
}

export function leaveLive() {
  page.liveStarts++;
  if (!page.liveView) return;
  page.liveView.stop();
  page.liveView = null;
  bsr.live = null;
}
