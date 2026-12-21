// A moment compilation on the page: the whole file read before the first clip plays, then one clip at a time.
import {
  MAX_BYTES,
  parseCompilation,
  type Clip,
  type Compilation,
} from "../compilation/bkmc.ts";
import { Sequence } from "../compilation/sequence.ts";
import { validateSettings } from "../embed/embed.ts";
import type { Tarf } from "../live/tarf-shell.ts";
import { fetchOk } from "../net/net.ts";
import { defaults, type Values } from "../settings/settings.ts";
import { fail } from "./errors.ts";
import { newLoad } from "./loads.ts";
import { bsr, currentTime, page, settings } from "./state.ts";

export interface CompilationSource {
  path?: string;
  bytes?: Uint8Array;
  clip?: number;
  loop?: boolean;
}

const recordings = new WeakMap<Clip, Tarf>();
// the page settings a clip replaced, put back when it is over
let replaced: [string, unknown][] | null = null;
let opens = 0;

function restoreSettings() {
  if (!replaced) return;
  const values = settings.page;
  for (const [key, value] of replaced) {
    if (value === undefined) delete values[key];
    else values[key] = value;
  }
  replaced = null;
  settings.replacePage(values);
}

function applySettings(values: Values | null) {
  restoreSettings();
  if (!values || !Object.keys(values).length) return;
  const before = settings.page;
  replaced = Object.keys(values).map((key) => [
    key,
    Object.prototype.hasOwnProperty.call(before, key) ? before[key] : undefined,
  ]);
  settings.setPage(values);
}

// Settings this build doesn't know are left out, so a compilation made for a newer viewer still plays.
function knownSettings(values: Values | null, at: string): Values | null {
  if (!values) return null;
  const known = defaults();
  try {
    return validateSettings(
      Object.fromEntries(
        Object.entries(values).filter(([key]) =>
          Object.prototype.hasOwnProperty.call(known, key),
        ),
      ),
    );
  } catch (e) {
    throw new Error(`${at}: ${(e as Error).message}`);
  }
}

async function download(url: string): Promise<Uint8Array> {
  const response = await fetchOk(url);
  if (Number(response.headers.get("content-length")) > MAX_BYTES)
    throw new Error("the compilation is too large");
  const bytes = new Uint8Array(await response.arrayBuffer());
  if (bytes.length > MAX_BYTES) throw new Error("the compilation is too large");
  return bytes;
}

// Every clip's recording is read here, so a broken clip fails the compilation instead of a later clip.
async function read(bytes: Uint8Array): Promise<Compilation> {
  const compilation = parseCompilation(bytes);
  const { parseTarf } = await import("../live/tarf-shell.ts");
  compilation.clips.forEach((clip, i) => {
    const at = `clip ${i} (${clip.info.id})`;
    let tarf: Tarf;
    try {
      tarf = parseTarf(clip.tarf);
    } catch (e) {
      throw new Error(`${at}: ${(e as Error).message || e}`);
    }
    if (!tarf.frames) throw new Error(`${at}: the recording has no motion`);
    recordings.set(clip, tarf);
    clip.settings = knownSettings(clip.settings, at);
  });
  return compilation;
}

export async function openCompilation(source: CompilationSource): Promise<void> {
  const open = ++opens;
  page.showcase.stop();
  page.compilation.stop();
  restoreSettings();
  page.compilationLoading = true;
  page.view.loading = "compilation…";
  bsr.error = undefined;
  try {
    const compilation = await read(
      source.bytes || (await download(source.path!)),
    );
    if (open !== opens) return;
    page.compilationLoading = false;
    page.compilation.play(compilation, {
      clip: source.clip,
      loop: source.loop,
    });
  } catch (e) {
    if (open !== opens) return;
    page.compilationLoading = false;
    page.view.loading = "";
    fail(`Moment compilation: ${(e as Error).message || e}`);
  }
}

export function stopCompilation() {
  opens++;
  page.compilationLoading = false;
  page.compilation.stop();
  restoreSettings();
}

export function startCompilations() {
  page.compilation = new Sequence({
    open: (clip, _index, time) => {
      const playing =
        page.embeddedTransport.playing !== false &&
        (page.compilation.index === 0 || !page.load || page.load.gesture);
      // The compilation decides what plays next: no loop, no random replay at a clip's end.
      settings.setPage({ loopReplays: false, autoplayRandomScore: false });
      applySettings(clip.settings);
      const tarf = recordings.get(clip)!;
      const load = newLoad((loader) => loader.loadTarfClip(tarf), {
        startTime: time,
      });
      load.gesture = playing || load.gesture;
      return load;
    },
    current: () => page.load,
    time: currentTime,
    pause: () => {
      page.song.pause();
      restoreSettings();
    },
    changed: (index, clip) =>
      page.embedControl?.emit({
        type: "replayx:clip",
        index,
        count: page.compilation.compilation!.clips.length,
        clip: clip.info,
      }),
    ended: () =>
      page.embedControl?.emit({
        type: "replayx:compilation-end",
        count: page.compilation.compilation?.clips.length ?? 0,
      }),
  });
  // a clip ends on its own time, not the state events' quarter seconds
  setInterval(() => {
    const before = page.compilation.active;
    page.compilation.tick();
    if (before && !page.compilation.active) restoreSettings();
  }, 40);
}

export function compilationState() {
  const state = page.compilation.state();
  if (!state) return null;
  return { ...state, clip: page.compilation.compilation!.clips[state.index].info };
}
