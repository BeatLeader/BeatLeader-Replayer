// Vivify: a map's own prefabs, materials, Animators and post effects, only for a difficulty that requires it.
import * as vivifyVideos from "./vivify-videos.ts";
import {
  fetchOk,
  net,
  vivifyMirrorBundle,
  vivifyRepoBundle,
} from "../net/net.ts";
import { readMapFile } from "../library/custom-levels.ts";
import type { Loader } from "../load/loader.ts";
import { yieldTask } from "../load/yield-task.ts";
import { zipEntry } from "../load/zip-entry.ts";
import {
  vivify_content_fits,
  vivify_text_drawn,
  type Player,
} from "../pkg/bsr_web.js";
import type { VivifyAnswer, VivifyRequest } from "./vivify-worker.ts";

const WINDOWS = "bundleWindows2021.vivify";
const ANDROID = "bundleAndroid2021.vivify";
const STEP_MS = 8;

interface ConversionRequest {
  prefabs: unknown[];
  materials: unknown[];
  windows_crc: number | null;
  android_crc: number | null;
  game_version?: string | null;
  [key: string]: unknown;
}

type Converted = Extract<VivifyAnswer, { pack: ArrayBuffer }>;

export interface VivifyContent {
  textDrawn: boolean;
  hasText: boolean;
}

export interface VivifyLoad {
  loader: Loader;
  replayInfo?: { gameVersion?: string } | null;
  message?: string;
  vivifyZip?: Promise<ArrayBuffer | null>;
}

export interface VideoStats {
  path: "video" | "external" | "bitmap";
  frames: number;
  copies: number;
  copyMs: number;
  maxCopyMs: number;
  bitmaps: number;
  bitmapCallMs: number;
  maxBitmapCallMs: number;
  bitmapWaitMs: number;
  error: string | null;
  perTick?: boolean;
}

export interface VivifyInfo {
  at: number;
  steps: Record<string, number>;
  request?: {
    prefabs: number;
    materials: number;
    windowsCrc: number | null;
    androidCrc: number | null;
    inMap: unknown;
    gameVersion: string | null;
  };
  from?: Record<string, string>;
  bytes?: { windows: number; android: number };
  androidWanted?: number;
  worker?: {
    initMs: number;
    convertMs: number;
    finishMs: number;
    packBytes: number;
  };
  beginMs?: number;
  slices?: number;
  maxSliceMs?: number;
  report?: unknown;
  totalMs?: number;
  content?: VivifyContent;
  error?: string;
  keptAt?: number;
  copyMs?: Record<string, number>;
  video?: VideoStats;
}

export interface Clip {
  el: HTMLVideoElement;
  url: string;
  last: { now: number; time: number } | null;
  frame: number;
  copied: Map<number, number>;
  bitmap: ImageBitmap | null;
  bitmapFrame: number;
  pending: boolean;
  closed: boolean;
  perTick: boolean;
  cbAt: number | null;
}

// One worker per conversion: wasm memory never shrinks (the decoded bundles are ~100 MB for larger maps).
function convertInWorker(
  windows: Uint8Array,
  request: ConversionRequest,
  android: (wanted: number) => Promise<Uint8Array | null>,
): Promise<Converted> {
  return new Promise((resolve, reject) => {
    const worker = new Worker(new URL("./vivify-worker.ts", import.meta.url), {
      type: "module",
    });
    const post = (message: VivifyRequest, transfer: Transferable[]) =>
      worker.postMessage(message, transfer);
    worker.onmessage = async (e: MessageEvent<VivifyAnswer>) => {
      const d = e.data;
      if ("androidWanted" in d) {
        let bytes: Uint8Array | null = null;
        try {
          bytes = await android(d.androidWanted);
        } catch {}
        post(
          { id: 1, android: bytes ? (bytes.buffer as ArrayBuffer) : null },
          bytes ? [bytes.buffer] : [],
        );
        return;
      }
      worker.terminate();
      if ("error" in d) reject(new Error(d.error));
      else resolve(d);
    };
    worker.onerror = (event) => {
      worker.terminate();
      reject(new Error(event.message || "Vivify worker failed"));
    };
    post(
      {
        id: 1,
        windows: windows.buffer as ArrayBuffer,
        request: JSON.stringify(request),
      },
      [windows.buffer],
    );
  });
}

export class Vivify {
  scheduleFrame: (tick: () => void) => unknown;
  player: Player;
  mark: (name: string, at?: number) => void;
  info: VivifyInfo | null = null;
  content: VivifyContent | null = null;

  constructor(
    player: Player,
    {
      mark,
      scheduleFrame = (tick) => requestAnimationFrame(tick),
    }: {
      mark: (name: string, at?: number) => void;
      scheduleFrame?: (tick: () => void) => unknown;
    },
  ) {
    this.scheduleFrame = scheduleFrame;
    this.player = player;
    this.mark = mark;
  }

  fits(l: Pick<VivifyLoad, "replayInfo">): boolean {
    const content = this.content;
    return (
      !!content &&
      vivify_content_fits(
        content.textDrawn,
        content.hasText,
        (l.replayInfo && l.replayInfo.gameVersion) || null,
      )
    );
  }

  kept(load: VivifyLoad, isCurrent: () => boolean) {
    if (this.info) this.info.keptAt = Math.round(performance.now());
    vivifyVideos.playVideos(this, isCurrent);
  }

  async open(load: VivifyLoad, isCurrent: () => boolean): Promise<void> {
    const text = this.player.vivify_request();
    if (text === "null") return;
    this.content = null;
    const t0 = performance.now();
    const info: VivifyInfo = (this.info = { at: Math.round(t0), steps: {} });
    const lap = (name: string, since: number) =>
      (info.steps[name] = Math.round(performance.now() - since));
    const {
      request,
      bundles,
    }: { request: ConversionRequest; bundles: unknown } = JSON.parse(text);
    // the game's version-dependent behaviours (no TextMeshPro text from 1.42.1)
    request.game_version =
      (load.replayInfo && load.replayInfo.gameVersion) || null;
    info.request = {
      prefabs: request.prefabs.length,
      materials: request.materials.length,
      windowsCrc: request.windows_crc,
      androidCrc: request.android_crc,
      inMap: bundles,
      gameVersion: request.game_version,
    };
    load.message = "Vivify…";
    try {
      await load.loader.mapComplete;
      if (!isCurrent()) return;
      const t1 = performance.now();
      const from: Record<string, string> = (info.from = {});
      const windows = await this.bundle(
        load,
        WINDOWS,
        request.windows_crc,
        from,
        null,
      );
      lap("bundles", t1);
      if (!isCurrent()) return;
      if (!windows)
        throw new Error(
          `no ${WINDOWS} (map files, mirror, repository by CRC ${request.windows_crc})`,
        );
      const sizes = (info.bytes = { windows: windows.length, android: 0 });
      this.mark("vivifyBundles");
      const t2 = performance.now();
      const android = async (wanted: number) => {
        const ta = performance.now();
        info.androidWanted = wanted;
        const bytes = isCurrent()
          ? await this.bundle(
              load,
              ANDROID,
              request.android_crc,
              from,
              from[WINDOWS],
            )
          : null;
        lap("android", ta);
        sizes.android = bytes ? bytes.length : 0;
        if (!bytes)
          console.info(
            `Vivify: no ${ANDROID}: ${wanted} pass(es) whose DXBC translation fails draw nothing`,
          );
        return bytes;
      };
      const out = await convertInWorker(windows, request, android);
      lap("worker", t2);
      info.worker = {
        initMs: Math.round(out.initMs),
        convertMs: Math.round(out.convertMs),
        finishMs: Math.round(out.finishMs),
        packBytes: out.pack.byteLength,
      };
      if (!isCurrent()) return;
      this.mark("vivifyConverted");
      const t3 = performance.now();
      const tb = performance.now();
      this.player.vivify_begin(new Uint8Array(out.pack));
      info.beginMs = +(performance.now() - tb).toFixed(1);
      let slices = 0;
      let maxSlice = 0;
      for (;;) {
        const ts = performance.now();
        const state = this.player.vivify_step(STEP_MS);
        maxSlice = Math.max(maxSlice, performance.now() - ts);
        slices++;
        if (state === 2) break;
        if (state === 1)
          await new Promise((resolve) => setTimeout(resolve, 16));
        else await yieldTask();
        if (!isCurrent()) return;
      }
      lap("upload", t3);
      info.slices = slices;
      info.maxSliceMs = +maxSlice.toFixed(1);
      info.report = JSON.parse(this.player.vivify_report());
      info.totalMs = Math.round(performance.now() - t0);
      this.content = {
        textDrawn: vivify_text_drawn(request.game_version),
        hasText: out.hasText,
      };
      info.content = this.content;
      this.mark("vivifyReady");
      vivifyVideos.playVideos(this, isCurrent);
    } catch (error) {
      console.warn("Vivify", error);
      info.error = String((error as Error)?.message || error);
    } finally {
      if (isCurrent() && load.message === "Vivify…") load.message = "";
    }
  }

  async bundle(
    load: VivifyLoad,
    name: string,
    crc: number | null | undefined,
    where: Record<string, string>,
    other: string | null | undefined,
  ): Promise<Uint8Array | null> {
    const loader = load.loader;
    const tc = performance.now();
    const own = this.player.map_extra_file(name);
    const info: Partial<VivifyInfo> = this.info || {};
    (info.copyMs || (info.copyMs = {}))[name] = +(
      performance.now() - tc
    ).toFixed(1);
    if (own) return ((where[name] = "map"), own);
    if (loader.localFiles) {
      const bytes = await readMapFile(loader.localFiles, name).catch(
        () => null,
      );
      if (bytes) return ((where[name] = "folder"), bytes);
    }
    if (loader.folderUrl) {
      try {
        const response = await fetch(net(loader.folderUrl + name), {
          signal: loader.signal,
        });
        if (response.ok)
          return (
            (where[name] = "mirror"),
            new Uint8Array(await response.arrayBuffer())
          );
      } catch {}
    }
    if (crc !== null && crc !== undefined) {
      try {
        const bytes = await vivifyMirrorBundle(crc, loader.signal);
        if (bytes) return ((where[name] = "mirror by CRC"), bytes);
      } catch {}
    }
    if (other && other.startsWith("mirror")) return null;
    if (crc !== null && crc !== undefined) {
      try {
        const bytes = await vivifyRepoBundle(crc, loader.signal);
        if (bytes) return ((where[name] = "repository"), bytes);
      } catch (error) {
        console.warn(
          `Vivify: the bundle repository has no ${name} (CRC ${crc})`,
          error,
        );
      }
    }
    // BeatSaver's CDNs ignore ranges: the zip whole, once for both bundles
    if (!loader.folderUrl) return null;
    if (!load.vivifyZip) {
      load.vivifyZip = (async () => {
        for (const url of loader.coverZips || []) {
          try {
            return await (
              await fetchOk(url, { signal: loader.signal })
            ).arrayBuffer();
          } catch {}
        }
        return null;
      })();
    }
    const buffer = await load.vivifyZip;
    const bytes = buffer && (await zipEntry(buffer, name));
    if (bytes) return ((where[name] = "beatsaver zip"), bytes);
    return null;
  }
}
