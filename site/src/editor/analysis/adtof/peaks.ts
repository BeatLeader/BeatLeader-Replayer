// madmom's NotePeakPickingProcessor as ADTOF's peakPicking.py configures it (scipy filters: zeros outside)

export interface Hit {
  frame: number;
  time: number;
  activation: number;
}

export function pickPeaks(
  act: ArrayLike<number>,
  threshold: number,
  fps = 100,
): Hit[] {
  const n = act.length;
  const frames = (s: number) => Math.round(s * fps);
  const [preAvg, postAvg, preMax, postMax] = [0.1, 0.01, 0.02, 0.01].map(
    frames,
  );
  const avgSize = preAvg + postAvg + 1;
  const avgLeft = (avgSize >> 1) + Math.floor((preAvg - postAvg) / 2);
  const prefix = new Float64Array(n + 1);
  for (let i = 0; i < n; i++) prefix[i + 1] = prefix[i] + act[i];
  const det = new Float32Array(n);
  const t32 = Math.fround(threshold);
  for (let i = 0; i < n; i++) {
    const lo = Math.min(Math.max(i - avgLeft, 0), n);
    const hi = Math.min(Math.max(i - avgLeft + avgSize, 0), n);
    const avg = Math.fround((prefix[hi] - prefix[lo]) / avgSize);
    const a = act[i];
    det[i] = a >= Math.fround(avg + t32) ? a : 0;
  }
  const maxSize = preMax + postMax + 1;
  const maxLeft = (maxSize >> 1) + Math.floor((preMax - postMax) / 2);
  const hits: Hit[] = [];
  let last = -Infinity;
  for (let i = 0; i < n; i++) {
    const d = det[i];
    if (d === 0) continue;
    let max = 0;
    for (let k = i - maxLeft; k < i - maxLeft + maxSize; k++)
      if (k >= 0 && k < n && det[k] > max) max = det[k];
    if (d !== max) continue;
    const time = i / fps;
    if (time - last <= 0.02 + 1e-12) continue;
    last = time;
    hits.push({ frame: i, time, activation: act[i] });
  }
  return hits;
}
