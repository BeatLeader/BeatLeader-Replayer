import { lightOf } from "../lights/basic.ts";
import { toMetres, unitOf } from "../lights/groups.ts";
import { RANGE_INDEX, refKey, type Key, type Prop } from "../lights/keys.ts";
import { laneKey, type Lane } from "../lights/lanes.ts";
import { trackSamples } from "../lights/samples.ts";
import { propsOf, trackKeys } from "../lights/track-read.ts";
import { trackUi } from "../lights/track-ui.svelte.ts";
import { selKey, type Obj } from "../state/model.ts";
import { withAlpha, type Colors } from "./colors.ts";
import {
  LABEL_W,
  LANE_H,
  outline,
  visible,
  type Frame,
  type ShownRow,
} from "./layout.ts";

export interface LightRows {
  rows: ShownRow[];
  lanes: Lane[];
  scrollRow: number;
  maxScroll: number;
  body: number;
  rangeTexts: Map<string, string>;
  keyBeat: (k: Key) => number;
}

export function drawLights(f: Frame, v: LightRows) {
  const { ctx, s, C, from, to, w } = f;
  const HEADER = f.grid.header;
  const BODY = v.body;
  const selectedLane = s.lightLane ? laneKey(s.lightLane) : "";
  v.rows.forEach(({ lane, y }, row) => {
    const picked =
      lane.key === selectedLane ||
      (lane.kind === "prop" && `track:${lane.group!.id}` === selectedLane);
    ctx.fillStyle = picked
      ? lane.kind === "prop"
        ? withAlpha(C.pick, 0.08)
        : C.pick
      : row % 2
        ? C.row
        : C.rowAlt;
    ctx.fillRect(0, y, w, lane.h);
    if (lane.kind === "track" || lane.kind === "prop") drawTrack(f, v, lane, y);
    else {
      const objs = visible(lane.objects, from, to, 0);
      if (lane.kind === "event") drawBasic(f, lane, objs, y);
      else drawBoost(f, lane, y);
    }
    if (lane.kind === "track") {
      ctx.fillStyle = C.border;
      ctx.fillRect(0, y, w, 1);
    }
  });
  ctx.font = `11px ${f.font}`;
  for (const r of v.rows) {
    const { lane, y } = r;
    let text = lane.label;
    if (lane.kind === "track") text = `${lane.open ? "▾" : "▸"} ${text}`;
    else if (lane.kind === "prop") {
      text = `      ${text}${v.rangeTexts.get(lane.key) ?? ""}`;
    }
    if (text.length > 40) text = text.slice(0, 39) + "…";
    ctx.fillStyle = C.label;
    r.labelW = Math.min(LABEL_W, ctx.measureText(text).width + 10);
    ctx.fillRect(0, y + 1, r.labelW, lane.h - 2);
    ctx.fillStyle =
      lane.kind === "prop" ? C.dim : lane.objects.length ? C.text : C.faint;
    ctx.fillText(text, 4, y + lane.h / 2);
  }
  if (v.maxScroll > 0) {
    const total = v.lanes.reduce((sum, l) => sum + l.h, 0);
    const before = v.lanes
      .slice(0, v.scrollRow)
      .reduce((sum, l) => sum + l.h, 0);
    ctx.fillStyle = C.faint;
    ctx.fillRect(
      w - 5,
      HEADER + (before * BODY) / total,
      4,
      (BODY * BODY) / total,
    );
  }
}

function propColor(C: Colors, prop: Prop): string {
  const kind = prop.replace(/[XYZ]$/, "");
  return prop === "color"
    ? C.key
    : kind === "rotation" || kind === "translation" || kind === "fx"
      ? C[kind]
      : C.dim;
}

function drawTrack(f: Frame, v: LightRows, lane: Lane, y: number) {
  const { ctx, s, C, from, to, X } = f;
  const group = lane.group!;
  const h = lane.h;
  const prop = lane.prop;
  const sw = trackSamples(s, group, from, to, s.pxPerBeat);
  const colored =
    prop === "color" || (!prop && propsOf(s, group).includes("color"));
  if (sw && colored && sw.image) {
    ctx.imageSmoothingEnabled = false;
    ctx.globalAlpha = prop ? 1 : 0.75;
    const pad = prop ? 2 : 3;
    ctx.drawImage(
      sw.image,
      X(sw.from),
      y + pad,
      sw.n * sw.step * s.pxPerBeat,
      h - pad * 2,
    );
    ctx.globalAlpha = 1;
    ctx.imageSmoothingEnabled = true;
  } else if (sw && prop && RANGE_INDEX[prop] !== undefined) {
    const k = RANGE_INDEX[prop]!;
    let [lo, hi] = sw.scale[k];
    const unit = unitOf(group, prop);
    const m = (value: number) => +toMetres(group, prop, value).toFixed(2);
    v.rangeTexts.set(
      lane.key,
      hi - lo > 1e-6 ? `  ${m(lo)}…${m(hi)}${unit}` : `  ${m(lo)}${unit}`,
    );
    if (!(hi - lo > 1e-6)) {
      lo -= 1;
      hi += 1;
    }
    const span = hi - lo;
    const Y = (value: number) => y + h - 3 - ((value - lo) / span) * (h - 6);
    ctx.fillStyle = propColor(C, prop);
    const i0 = Math.max(0, Math.floor((from - sw.from) / sw.step));
    const i1 = Math.min(sw.n, Math.ceil((to - sw.from) / sw.step) + 1);
    for (let i = i0; i < i1; i++) {
      const a = sw.ranges[i * 14 + k * 2];
      const b = sw.ranges[i * 14 + k * 2 + 1];
      const top = Y(b);
      ctx.fillRect(
        X(sw.from + i * sw.step),
        top,
        sw.step * s.pxPerBeat,
        Math.max(1.5, Y(a) - top),
      );
    }
  }
  const keys = trackKeys(s, group).filter((k) => !prop || k.prop === prop);
  const marks = new Map<number, Key[]>();
  for (const k of keys) {
    const b = Math.round(v.keyBeat(k) * 1e4) / 1e4;
    if (b < from - 1 || b > to + 1) continue;
    const list = marks.get(b);
    if (list) list.push(k);
    else marks.set(b, [k]);
  }
  const r = prop ? 5 : 4.5;
  const cy = y + h / 2;
  for (const [b, list] of marks) {
    const x = X(b);
    const transitions = new Set(list.map((k) => k.transition));
    const shape =
      transitions.size === 1 && transitions.has("hold")
        ? "square"
        : transitions.size === 1 && transitions.has("extend")
          ? "circle"
          : "diamond";
    const lit = new Set(list.flatMap((k) => k.elements));
    const partial = lit.size < group.count;
    const selected = list.every((k) => trackUi.keys.has(refKey(k)));
    ctx.beginPath();
    if (shape === "square")
      ctx.rect(x - r + 1, cy - r + 1, 2 * r - 2, 2 * r - 2);
    else if (shape === "circle") ctx.arc(x, cy, r - 0.5, 0, Math.PI * 2);
    else {
      ctx.moveTo(x, cy - r);
      ctx.lineTo(x + r, cy);
      ctx.lineTo(x, cy + r);
      ctx.lineTo(x - r, cy);
      ctx.closePath();
    }
    const color = selected ? C.text : prop ? propColor(C, prop) : C.key;
    ctx.lineWidth = 1.5;
    if (partial) {
      ctx.fillStyle = C.bg;
      ctx.fill();
      ctx.strokeStyle = color;
      ctx.stroke();
    } else {
      ctx.fillStyle = color;
      ctx.fill();
      ctx.strokeStyle = C.bg;
      ctx.stroke();
    }
    if (selected) {
      ctx.strokeStyle = C.select;
      ctx.lineWidth = 2;
      ctx.strokeRect(x - r - 2, cy - r - 2, 2 * r + 4, 2 * r + 4);
    }
    ctx.lineWidth = 1;
    f.keyHits.push({
      refs: list.map((k) => ({
        kind: k.kind,
        id: k.id,
        box: k.box,
        event: k.event,
      })),
      keys: list,
      lane,
      x0: x - r - 1,
      y0: y,
      x1: x + r + 1,
      y1: y + h,
    });
  }
}

function eventColor(C: Colors, i: number): string | null {
  const l = lightOf(i);
  if (!l || l.effect === "off") return null;
  return [C.red, C.blue, C.text][l.color];
}

function drawBasic(f: Frame, lane: Lane, objs: Obj[], y: number) {
  const { ctx, s, C, from, to, X, w, at } = f;
  const light = lane.use === "light";
  const all = lane.objects;
  if (light) {
    let start = 0;
    let lo = 0;
    let hi = all.length;
    while (lo < hi) {
      const m = (lo + hi) >> 1;
      if (all[m].b < from) lo = m + 1;
      else hi = m;
    }
    start = Math.max(0, lo - 1);
    for (let k = start; k < all.length && all[k].b <= to; k++) {
      const o = all[k];
      const color = eventColor(C, o.i);
      if (!color) continue;
      const next = k + 1 < all.length ? all[k + 1].b : to + 1;
      const x0 = X(o.b);
      const x1 = Math.min(X(next), w + 10);
      const effect = lightOf(o.i)?.effect;
      const g = ctx.createLinearGradient(x0, 0, x1, 0);
      const alpha = Math.max(0.1, Math.min(1, o.f ?? 1));
      if (effect === "flash") {
        g.addColorStop(0, withAlpha(color, 0.9 * alpha));
        g.addColorStop(
          Math.min(1, (s.pxPerBeat * 0.6) / Math.max(1, x1 - x0)),
          withAlpha(color, 0.4 * alpha),
        );
        g.addColorStop(1, withAlpha(color, 0.4 * alpha));
      } else if (effect === "fade") {
        g.addColorStop(0, withAlpha(color, 0.9 * alpha));
        g.addColorStop(
          Math.min(1, (s.pxPerBeat * 1.2) / Math.max(1, x1 - x0)),
          withAlpha(color, 0),
        );
        g.addColorStop(1, withAlpha(color, 0));
      } else {
        g.addColorStop(0, withAlpha(color, 0.45 * alpha));
        g.addColorStop(1, withAlpha(color, 0.45 * alpha));
      }
      ctx.fillStyle = g;
      ctx.fillRect(x0, y + 3, x1 - x0, LANE_H - 6);
    }
  }
  for (const raw of objs) {
    const o = at("event", raw);
    const x = X(o.b);
    const color = light ? eventColor(C, o.i) || C.off : C.event;
    ctx.fillStyle = color;
    ctx.fillRect(x - 2, y + 2, 4, LANE_H - 4);
    if (!light) {
      ctx.font = `10px ${f.font}`;
      ctx.fillText(String(o.i), x + 4, y + LANE_H / 2);
    }
    outline(f, selKey("event", o.id), x - 2, y + 2, 4, LANE_H - 4);
    f.hits.push({
      kind: "event",
      id: o.id,
      obj: o,
      x0: x - 4,
      y0: y,
      x1: x + 4,
      y1: y + LANE_H,
    });
  }
}

function drawBoost(f: Frame, lane: Lane, y: number) {
  const { ctx, C, from, to, X, at } = f;
  const all = lane.objects;
  for (let k = 0; k < all.length; k++) {
    const o = all[k];
    const next = k + 1 < all.length ? all[k + 1].b : to + 1;
    if (next < from || o.b > to) continue;
    if (o.o) {
      ctx.fillStyle = withAlpha(C.boost, 0.25);
      ctx.fillRect(X(o.b), y + 4, X(next) - X(o.b), LANE_H - 8);
    }
    const x = X(at("boost", o).b);
    ctx.fillStyle = o.o ? C.boost : C.off;
    ctx.fillRect(x - 2, y + 2, 4, LANE_H - 4);
    outline(f, selKey("boost", o.id), x - 2, y + 2, 4, LANE_H - 4);
    f.hits.push({
      kind: "boost",
      id: o.id,
      obj: o,
      x0: x - 4,
      y0: y,
      x1: x + 4,
      y1: y + LANE_H,
    });
  }
}
