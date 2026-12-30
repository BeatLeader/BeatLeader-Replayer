// Anticheat files on the page (docs/anticheat.md): one recording plays, its findings and the others go to the Inspect
// tool.
import {
  anticheatKind,
  MAX_BYTES,
  readAnticheatFile,
} from "../anticheat/container.ts";
import { inspectedOf, type Inspected } from "../anticheat/inspected.ts";
import type { InspectActions } from "../../islands/inspect/inspect.svelte.ts";
import type { Tarf } from "../live/tarf-shell.ts";
import { fetchOk } from "../net/net.ts";
import { renderable } from "../render/frames.ts";
import { stopCompilation } from "./compilation.ts";
import { fail } from "./errors.ts";
import { newLoad, seek } from "./loads.ts";
import { replaceSettings } from "./replaced-settings.ts";
import { bsr, currentTime, duration, page } from "./state.ts";

export interface InspectionSource {
  path?: string;
  bytes?: Uint8Array;
  // the song seconds a link points at
  mark?: number | null;
}

let opened: { inspected: Inspected; recordings: Tarf[] } | null = null;
let opens = 0;
let putBack: (() => void) | null = null;

async function download(url: string): Promise<Uint8Array> {
  const response = await fetchOk(url);
  if (Number(response.headers.get("content-length")) > MAX_BYTES)
    throw new Error("the file is too large");
  return new Uint8Array(await response.arrayBuffer());
}

function play(index: number, startTime: number, mark: number | null) {
  const { inspected, recordings } = opened!;
  const load = newLoad((loader) => loader.loadTarfClip(recordings[index]), {
    startTime,
  });
  // a link to a place shows it, standing still
  if (mark !== null) load.gesture = false;
  page.inspect.attach({
    owner: load,
    inspected,
    motions: recordings.map((recording) => recording.bsor),
    playing: index,
    mark,
  });
  return load;
}

export async function openInspection(source: InspectionSource): Promise<void> {
  const open = ++opens;
  page.showcase.stop();
  stopCompilation();
  page.view.loading = "anticheat report…";
  bsr.error = undefined;
  try {
    const file = await readAnticheatFile(
      source.bytes || (await download(source.path!)),
    );
    const { parseTarf } = await import("../live/tarf-shell.ts");
    const recordings = file.recordings.map((tarf, i) => {
      const recording = parseTarf(tarf);
      if (!recording.frames)
        throw new Error(`recording ${i + 1} has no motion`);
      return recording;
    });
    if (open !== opens) return;
    const inspected = inspectedOf(file);
    opened = { inspected, recordings };
    // what is looked at stays: no random replay at its end, a single cut over and over
    putBack?.();
    putBack = replaceSettings({
      autoplayRandomScore: false,
      ...(file.kind === "cut" ? { loopReplays: true } : {}),
    });
    page.currentSource = null;
    page.playlist.onReplayUnload({});
    const mark = source.mark ?? null;
    play(inspected.main, mark ?? 0, mark);
  } catch (e) {
    if (open !== opens) return;
    page.view.loading = "";
    fail(`Anticheat file: ${(e as Error).message || e}`);
  }
}

export const isInspection = (bytes: Uint8Array): boolean => {
  const kind = anticheatKind(bytes);
  return kind === "report" || kind === "comparison";
};

export const inspectActions: InspectActions = {
  load: () => page.load,
  replay: renderable,
  currentTime,
  duration,
  pause: () => {
    if (page.song.playing) page.song.pause();
  },
  // the scene runs beside the song by the sound's delays
  show: (time) =>
    seek(
      page.load?.started
        ? time - (currentTime() - page.song.currentTime())
        : time,
    ),
  playRecording: (index) => {
    if (!opened) return;
    const playing = page.song.playing;
    const load = play(index, currentTime(), null);
    load.gesture = playing || load.gesture;
  },
  released: () => {
    putBack?.();
    putBack = null;
  },
  changed: () => page.ui.updateShowControls(),
};

export function inspectionState() {
  const { inspect } = page;
  if (!inspect.open && !inspect.inspected) return null;
  return {
    open: inspect.open,
    kind: inspect.inspected?.kind ?? null,
    recording: inspect.inspected ? inspect.playing : null,
    checked: inspect.report !== null,
    counts: inspect.report?.counts ?? null,
  };
}
