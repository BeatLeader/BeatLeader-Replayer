import { drawSongImage } from "../sound/spectrogram.ts";
import {
  lowerBound,
  SOUND_COLORS,
  STRONG,
  type SoundLink,
} from "../sound/sounds.ts";
import {
  MARKS,
  RULER,
  SOUND_ROW,
  SOUNDS_Y,
  visible,
  WAVE,
  type Frame,
} from "./layout.ts";

export function drawSong(f: Frame, h: number) {
  const { ctx, s, C, from, to, X, w } = f;
  const px = s.pxPerBeat;
  const sub = px / s.snap >= 6 ? s.snap : px >= 12 ? 1 : 0;
  ctx.lineWidth = 1;
  if (sub) {
    for (let i = Math.floor(from * sub); i <= to * sub; i++) {
      const b = i / sub;
      const bar = Number.isInteger(b) && b % 4 === 0;
      const whole = Number.isInteger(b);
      ctx.strokeStyle = bar ? C.gridBar : whole ? C.gridBeat : C.gridSub;
      const x = Math.round(X(b)) + 0.5;
      ctx.beginPath();
      ctx.moveTo(x, RULER);
      ctx.lineTo(x, h);
      ctx.stroke();
    }
  }
  ctx.fillStyle = C.dim;
  ctx.font = `11px ${f.font}`;
  ctx.textBaseline = "middle";
  const every = px >= 40 ? 1 : px >= 12 ? 4 : 16;
  for (let b = Math.ceil(from / every) * every; b <= to; b += every)
    ctx.fillText(String(b), X(b) + 3, RULER / 2);

  const wave = s.song.wave;
  const mid = RULER + WAVE / 2;
  const image = s.songView === "spectrogram" ? s.song.shownImage : null;
  // the spectrogram's own black
  ctx.fillStyle = image ? "#000004" : C.song;
  ctx.fillRect(0, RULER, w, WAVE);
  if (image) {
    ctx.imageSmoothingEnabled = true;
    const regions = s.tempo;
    regions.forEach((r, i) => {
      const b0 = i === 0 ? from : Math.max(from, r.beat);
      const b1 =
        i + 1 < regions.length ? Math.min(to, regions[i + 1].beat) : to;
      if (b1 > b0)
        drawSongImage(
          ctx,
          image,
          X(b0),
          X(b1),
          s.beatToTime(b0),
          s.beatToTime(b1),
          RULER,
          WAVE,
        );
    });
  } else if (wave) {
    ctx.strokeStyle = C.accent2;
    ctx.beginPath();
    let t0 = s.beatToTime(from);
    for (let x = 0; x < w; x++) {
      const t1 = s.beatToTime(from + (x + 1) / px);
      const i0 = Math.max(0, Math.floor(t0 * wave.rate));
      const i1 = Math.min(
        wave.peaks.length,
        Math.max(i0 + 1, Math.floor(t1 * wave.rate)),
      );
      let peak = 0;
      for (let i = i0; i < i1; i++) peak = Math.max(peak, wave.peaks[i]);
      if (peak > 0.002) {
        ctx.moveTo(x + 0.5, mid - (peak * WAVE) / 2);
        ctx.lineTo(x + 0.5, mid + (peak * WAVE) / 2);
      }
      t0 = t1;
    }
    ctx.stroke();
  } else {
    ctx.fillStyle = C.faint;
    ctx.fillText(
      s.songView === "spectrogram" && wave
        ? `making the ${s.songSource === "mix" ? "" : `${s.songSource} `}spectrogram…`
        : "no song view (song not decoded)",
      8,
      mid,
    );
  }
  const guess = s.timing.guess;
  if (guess && !s.song.soundChannels.length) {
    const t0 = s.beatToTime(from);
    const t1 = s.beatToTime(to);
    const colors = [C.onsetLow, C.onsetMid, C.onsetHigh];
    for (const [t, strength, band] of guess.onsets) {
      if (t < t0 || t > t1) continue;
      const x = X(s.timeToBeat(t));
      const len = image
        ? 3 + Math.min(1, strength) * 5
        : 4 + Math.min(1, strength) * (WAVE / 2 - 4);
      ctx.fillStyle = colors[band] ?? C.text;
      ctx.fillRect(x, RULER + WAVE - len, 1.5, len);
    }
  }
}

export function drawSounds(f: Frame, noteLinks: Map<number, SoundLink>) {
  const { ctx, s, C, from, to, X, w } = f;
  const linked = new Set<string>();
  for (const l of noteLinks.values()) linked.add(`${l.channel}:${l.index}`);
  const t0 = s.beatToTime(from) - 0.05;
  const t1 = s.beatToTime(to) + 0.05;
  ctx.font = `10px ${f.font}`;
  ctx.textBaseline = "middle";
  s.song.soundChannels.forEach((channel, row) => {
    const y = SOUNDS_Y + row * SOUND_ROW;
    ctx.fillStyle = row % 2 ? C.rowAlt : C.row;
    ctx.fillRect(0, y, w, SOUND_ROW);
    const color = SOUND_COLORS[channel.id];
    const { times, strengths } = channel;
    ctx.fillStyle = color;
    for (
      let i = lowerBound(times, t0);
      i < times.length && times[i] <= t1;
      i++
    ) {
      const x = X(s.timeToBeat(times[i]));
      if (linked.has(`${channel.id}:${i}`)) {
        ctx.globalAlpha = 1;
        ctx.fillRect(x - 1, y + 1, 2, SOUND_ROW - 2);
      } else {
        const len = 2 + Math.min(1, strengths[i]) * (SOUND_ROW - 4);
        ctx.globalAlpha = strengths[i] >= STRONG ? 0.8 : 0.35;
        ctx.fillRect(x - 0.75, y + SOUND_ROW - 1 - len, 1.5, len);
      }
    }
    ctx.globalAlpha = 1;
    const label = channel.label;
    const lw = ctx.measureText(label).width + 6;
    ctx.fillStyle = C.label;
    ctx.fillRect(0, y, lw, SOUND_ROW);
    ctx.fillStyle = s.song.soundFocus === channel.id ? C.text : color;
    ctx.fillText(label, 3, y + SOUND_ROW / 2 + 0.5);
  });
}

export function drawMarks(f: Frame, soundsH: number) {
  const { ctx, s, C, from, to, X, w } = f;
  const marksY = SOUNDS_Y + soundsH;
  ctx.fillStyle = C.strip;
  ctx.fillRect(0, marksY, w, MARKS);
  const downbeats = s.song.analysis?.downbeats;
  if (downbeats) {
    ctx.fillStyle = C.faint;
    const t1 = s.beatToTime(to);
    for (
      let i = lowerBound(downbeats, s.beatToTime(from));
      i < downbeats.length && downbeats[i] <= t1;
      i++
    )
      ctx.fillRect(X(s.timeToBeat(downbeats[i])) - 0.5, marksY + 9, 1, 5);
  }
  ctx.font = `10px ${f.font}`;
  for (const o of visible(s.lists.bpm, from, to, 0)) {
    ctx.fillStyle = C.bpm;
    ctx.fillText(`♩${+o.m.toFixed(2)}`, X(o.b) + 2, marksY + MARKS / 2);
    ctx.fillRect(X(o.b), marksY, 1, MARKS);
  }
}
