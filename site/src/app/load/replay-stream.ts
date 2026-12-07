// A replay's bytes into the player: range requests streamed, or the whole file.

import * as boot from "../boot-pkg.ts";
import {
  fetchOk,
  fetchRangeBytes,
  readChunks,
  fetchRange,
} from "../net/net.ts";
import {
  replay_failure,
  replay_head_size,
  replay_layout,
} from "../pkg/bsr_web.js";
import type { Loader } from "./loader.ts";
import type {
  ReplayHeadInfo,
  Layout,
  PrefetchedReplay,
  ReplayParts,
} from "./loader-types.ts";
import { takePrefetchedBSOR } from "./prefetch.ts";

export async function downloadReplay(
  loader: Loader,
  url: string,
): Promise<ReplayHeadInfo> {
  const response = await fetchOk(url, {
    signal: loader.signal,
    credentials: boot.is_other_replay(url) ? "include" : "same-origin",
  });
  const bytes = new Uint8Array(await response.arrayBuffer());
  const info: ReplayHeadInfo = JSON.parse(loader.player.replay_whole(bytes));
  loader.mark("replayHead");
  loader.replayDone();
  return info;
}

// Range requests streamed; anything that fails before the replay is ready downloads it whole.
export async function streamReplay(
  loader: Loader,
  url: string,
  known: Layout | null,
  onInfo?: (info: ReplayHeadInfo) => void,
) {
  let ready = false;
  const gotInfo = (info: ReplayHeadInfo) => {
    loader.hooks.info({
      player: info.playerName,
      song: info.songName,
      mapper: info.mapper,
      difficulty: info.difficulty,
      mode: info.mode,
      replay: info,
    });
    if (onInfo) onInfo(info);
    if (loader.mapRequested) loader.environmentFromZip();
  };
  if (loader.whole || boot.is_other_replay(url)) {
    try {
      gotInfo(await downloadReplay(loader, url));
    } catch (e) {
      loader.fail(replay_failure(String(e)));
    }
    return;
  }
  try {
    loader.hooks.status("replay");
    const prefetched = known ? await takePrefetchedBSOR(url) : null;
    if (prefetched) loader.mark("replayPrefetched");
    const head = prefetched
      ? Promise.resolve(prefetched.head)
      : fetchRangeBytes(
          url,
          0,
          known ? known.framesFrom : replay_head_size(),
          loader.signal,
        );
    const requested =
      known && requestTailAndFrames(loader, url, known, prefetched);
    const info: ReplayHeadInfo | null = JSON.parse(
      loader.player.replay_head(new Uint8Array(await head)) || "null",
    );
    if (!info) throw new Error("the replay info does not fit the head request");
    loader.mark("replayHead");
    if (
      known &&
      (info.framesAt != known.framesAt || info.framesEnd != known.framesEnd)
    ) {
      throw new Error("Replay offsets do not match the file");
    }
    const layout: Layout =
      known || JSON.parse(replay_layout(info.framesAt, info.framesEnd));
    gotInfo(info);
    const parts = requested || requestTailAndFrames(loader, url, layout);
    const tail = new Uint8Array(await parts.tail);
    if (parts.lead)
      loader.player.replay_last_frame(tail.subarray(0, parts.lead));
    loader.player.replay_tail(tail.subarray(parts.lead));
    loader.mark("replayTail");

    const start = () => {
      ready = true;
      loader.mark("replayReady");
      loader.replayDone();
      if (layout.customDataAt) {
        fetchRangeBytes(url, layout.customDataAt, null, loader.signal).then(
          (bytes) => {
            loader.player.replay_custom_data(new Uint8Array(bytes));
            if (loader.hooks.customData) loader.hooks.customData();
          },
          (e) =>
            !loader.signal.aborted &&
            console.warn("Could not load the replay custom data", e),
        );
      }
    };
    const progress = (loader.frames = {
      received: 0,
      total: layout.framesEnd - layout.framesFrom,
      since: performance.now(),
    });
    if (parts.prefix && parts.prefix.byteLength) {
      progress.received += parts.prefix.byteLength;
      const last = loader.player.replay_frames(new Uint8Array(parts.prefix));
      if (!ready && last >= loader.readyAt()) start();
    }
    const frames = await parts.frames;
    if (frames) {
      await readChunks(
        frames,
        (value) => {
          progress.received += value.length;
          const last = loader.player.replay_frames(value);
          if (!ready && last >= loader.readyAt()) start();
        },
        loader.signal,
      );
    }
    loader.player.replay_frames_done();
    loader.mark("framesDone");
    if (!ready) start();
  } catch (error) {
    if (loader.signal.aborted) return;
    if (ready) {
      console.warn("Replay frames stopped loading", error);
      loader.player.replay_frames_done();
      return;
    }
    console.warn("Could not stream the replay, downloading it whole", error);
    try {
      gotInfo(await downloadReplay(loader, url));
    } catch (e2) {
      loader.fail(replay_failure(String(e2)));
    }
  }
}

export function requestTailAndFrames(
  loader: Loader,
  url: string,
  layout: Layout,
  prefetched: PrefetchedReplay | null = null,
): ReplayParts {
  if (prefetched && prefetched.framesResponse !== undefined)
    return {
      tail: Promise.resolve(prefetched.tail),
      frames: Promise.resolve(prefetched.framesResponse),
      lead: prefetched.lead,
      prefix: null,
    };
  const prefix = prefetched ? prefetched.frames : null;
  const framesFrom = layout.framesFrom + (prefix ? prefix.byteLength : 0);
  const frames =
    framesFrom < layout.framesEnd
      ? fetchRange(url, framesFrom, layout.framesEnd, loader.signal)
      : Promise.resolve(null);
  frames.catch(() => {});
  if (prefetched)
    return {
      tail: Promise.resolve(prefetched.tail),
      frames,
      lead: prefetched.lead,
      prefix,
    };
  return {
    tail: fetchRangeBytes(
      url,
      layout.tailFrom,
      layout.customDataAt,
      loader.signal,
    ),
    frames,
    lead: layout.lead,
    prefix: null,
  };
}
