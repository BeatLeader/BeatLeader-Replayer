// The map view's song spectrogram in the timeline, computed once per song in a worker from the song's channel 0.
import type { SpectrumAnswer, SpectrumRequest } from "./spectrum-worker.ts";

export function gapless(parts: [number, Float32Array][]): boolean {
  let end = 0;
  for (const [from, p] of parts.slice().sort((a, b) => a[0] - b[0])) {
    if (from > end) return false;
    end = Math.max(end, from + p.length);
  }
  return end > 0;
}

const COLUMNS = 2048;
const ROWS = 128;
const FFT_SIZE = 1024;
const FLOOR_DB = 60;
const SLICE = 1 << 18;

export interface SpectrumStats {
  mainMs: number;
  sliceMaxMs: number;
  workerMs: number;
  totalMs: number;
  columns: number;
  rows: number;
  pcmBytes: number;
  imageBytes: number;
}

export class SongSpectrum {
  onReady: (canvas: HTMLCanvasElement) => void;
  stats: ((stats: SpectrumStats) => void) | null;
  worker: Worker | null = null;
  serial = 0;
  key: string | null = null;
  done = false;
  chunks: {
    rate: number;
    parts: [number, Float32Array][];
    end: number;
  } | null = null;
  canvas: HTMLCanvasElement | null = null;
  pending?: {
    serial: number;
    started: number;
    mainMs: number;
    sliceMax: number;
    pcmBytes: number;
  };

  constructor(
    onReady: (canvas: HTMLCanvasElement) => void,
    stats: ((stats: SpectrumStats) => void) | null = null,
  ) {
    this.onReady = onReady;
    this.stats = stats;
    this.reset();
  }

  reset(key: string | null = null): boolean {
    this.serial++;
    if (key && key === this.key && this.canvas) return true;
    this.key = key;
    this.done = false;
    this.chunks = null;
    this.canvas = null;
    return false;
  }

  setKey(key: string | null | undefined) {
    this.key = key || null;
  }

  worker_(): Worker {
    if (!this.worker) {
      this.worker = new Worker(
        new URL("./spectrum-worker.ts", import.meta.url),
        { type: "module" },
      );
      this.worker.onmessage = (e: MessageEvent<SpectrumAnswer>) =>
        this.result(e.data);
      this.worker.onerror = (e) =>
        console.warn("spectrum worker", e.message || e);
    }
    return this.worker;
  }

  // The halved copy is made in slices: a structured clone of a 6-minute song took up to 139 ms in one go.
  async song(pcm: Float32Array | null | undefined, rate: number) {
    if (this.done || !pcm || !pcm.length || !(rate > 0)) return;
    this.done = true;
    this.chunks = null;
    const serial = this.serial;
    const time = performance.now();
    const half = rate > 32000;
    const out = new Float32Array(half ? pcm.length >> 1 : pcm.length);
    let mainMs = 0;
    let sliceMax = 0;
    for (let i = 0; i < out.length; i += SLICE) {
      const a = performance.now();
      const end = Math.min(out.length, i + SLICE);
      if (half)
        for (let k = i; k < end; k++)
          out[k] = 0.5 * (pcm[2 * k] + pcm[2 * k + 1]);
      else out.set(pcm.subarray(i, end), i);
      const ms = performance.now() - a;
      mainMs += ms;
      sliceMax = Math.max(sliceMax, ms);
      await new Promise((r) => setTimeout(r, 0));
      if (serial !== this.serial) return;
    }
    this.pending = {
      serial,
      started: time,
      mainMs,
      sliceMax,
      pcmBytes: out.byteLength,
    };
    const request: SpectrumRequest = {
      serial,
      pcm: out,
      rate: half ? rate / 2 : rate,
      columns: COLUMNS,
      rows: ROWS,
      size: FFT_SIZE,
      floorDb: FLOOR_DB,
    };
    this.worker_().postMessage(request, [out.buffer]);
  }

  append(pcm: Float32Array, rate: number, from: number, complete = false) {
    if (this.done || !(rate > 0)) return;
    if (from === 0 && pcm.length && this.chunks) this.chunks = null;
    const c = this.chunks || (this.chunks = { rate, parts: [], end: 0 });
    if (c.rate !== rate) return;
    if (pcm.length) {
      c.parts.push([from, pcm.slice()]);
      c.end = Math.max(c.end, from + pcm.length);
    }
    if (!complete || !gapless(c.parts)) return;
    const all = new Float32Array(c.end);
    for (const [at, p] of c.parts) all.set(p, at);
    this.song(all, rate);
  }

  result(data: SpectrumAnswer) {
    const pending = this.pending;
    if (
      !pending ||
      data.serial !== pending.serial ||
      pending.serial !== this.serial
    )
      return;
    const canvas = document.createElement("canvas");
    canvas.width = data.columns;
    canvas.height = data.rows;
    canvas
      .getContext("2d")!
      .putImageData(new ImageData(data.rgba, data.columns, data.rows), 0, 0);
    const totalMs = performance.now() - pending.started;
    if (this.stats)
      this.stats({
        mainMs: +pending.mainMs.toFixed(1),
        sliceMaxMs: +pending.sliceMax.toFixed(1),
        workerMs: +data.ms.toFixed(1),
        totalMs: +totalMs.toFixed(1),
        columns: data.columns,
        rows: data.rows,
        pcmBytes: pending.pcmBytes,
        imageBytes: data.rgba.byteLength,
      });
    this.canvas = canvas;
    this.onReady(canvas);
  }
}
