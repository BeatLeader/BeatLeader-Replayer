import type { EnvGroup } from "../state/environments.ts";
import type { EditorState } from "../state/state.svelte.ts";
import { palette } from "./groups.ts";

export interface SampleWindow {
  from: number;
  step: number;
  n: number;
  count: number;
  // x = sample, y = light
  image: HTMLCanvasElement | null;
  ranges: Float32Array;
  // per sample: min and max of rotation x/y/z, translation x/y/z, fx
  scale: [number, number][];
  lists: object;
  palette: string;
}

const sampleCache = new Map<number, SampleWindow>();
const MAX_SAMPLES = 4096;

export function trackSamples(
  s: EditorState,
  group: EnvGroup,
  from: number,
  to: number,
  pxPerBeat: number,
): SampleWindow | null {
  const editor = s.editor;
  if (!editor || to <= from) return null;
  const step = 2 / pxPerBeat;
  const pal = palette(s);
  const palKey = pal.join(",");
  const cached = sampleCache.get(group.id);
  if (
    cached &&
    cached.lists === s.lists &&
    cached.palette === palKey &&
    cached.step === step &&
    cached.count === group.count &&
    cached.from <= from &&
    cached.from + cached.n * step >= to
  )
    return cached;
  const span = to - from;
  const i0 = Math.floor((from - span) / step);
  const n = Math.min(MAX_SAMPLES, Math.ceil((3 * span) / step) + 2);
  const start = i0 * step;
  const r = editor.trackSamples(
    group.id,
    group.count,
    start,
    start + n * step,
    n,
    pal,
  );
  const colors = r.colors;
  const ranges = r.ranges;
  r.free();
  const count = group.count;
  let image: HTMLCanvasElement | null = null;
  if (count > 0) {
    image = document.createElement("canvas");
    image.width = n;
    image.height = count;
    const data = new ImageData(n, count);
    for (let i = 0; i < n; i++)
      for (let e = 0; e < count; e++) {
        const src = (i * count + e) * 4;
        const dst = (e * n + i) * 4;
        data.data[dst] = colors[src];
        data.data[dst + 1] = colors[src + 1];
        data.data[dst + 2] = colors[src + 2];
        data.data[dst + 3] = 255;
      }
    image.getContext("2d")!.putImageData(data, 0, 0);
  }
  const scale: [number, number][] = [];
  for (let k = 0; k < 7; k++) {
    let lo = Infinity;
    let hi = -Infinity;
    for (let i = 0; i < n; i++) {
      lo = Math.min(lo, ranges[i * 14 + k * 2]);
      hi = Math.max(hi, ranges[i * 14 + k * 2 + 1]);
    }
    scale.push([lo, hi]);
  }
  const out: SampleWindow = {
    from: start,
    step,
    n,
    count,
    image,
    ranges,
    scale,
    lists: s.lists,
    palette: palKey,
  };
  sampleCache.set(group.id, out);
  return out;
}
