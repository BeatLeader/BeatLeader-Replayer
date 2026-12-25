<script lang="ts">
  import { onMount } from "svelte";
  import type { EditorState } from "../state/state.svelte.ts";
  import type { Kind, Obj } from "../state/model.ts";
  import { bookmarkHex, selKey } from "../state/model.ts";
  import { view3dOf } from "../view3d/view3d.svelte.ts";
  import GridPreview from "../../lib/grid-preview/GridPreview.svelte";
  import { ACCURATE_LANE } from "../../lib/grid-preview/viewport.ts";
  import { lightLanes, laneOf, type Lane } from "../lights/lanes.ts";
  import { addLightMirrored } from "../lights/lights.ts";
  import {
    deleteSelectedKeys,
    insertKeys,
    moveSelectedKeys,
    selectKeys,
  } from "../lights/key-edits.ts";
  import { refKey, type Key } from "../lights/keys.ts";
  import { toggleOpen, trackUi } from "../lights/track-ui.svelte.ts";
  import type { SoundLink } from "../sound/sounds.ts";
  import type { Panes } from "../panes.svelte.ts";
  import { readColors, readFont, type Colors } from "./colors.ts";
  import {
    ARROW_W,
    bodyFor,
    cursorFor,
    headerFor,
    heightFor,
    maxScrollFor,
    ROW_LEAST,
    ROW_NATURAL,
    rowsFor,
    SOUND_ROW,
    visible,
    type Frame,
    type Hit,
    type KeyHit,
  } from "./layout.ts";
  import { shownTimelines } from "./targets.ts";
  import { hitAt, keyHitAt, soundAt } from "./hit-test.ts";
  import {
    earliestShift,
    moveLabel,
    shifted,
    type Drag,
    type Moving,
  } from "./drag.ts";
  import { WheelSteps } from "../wheel.ts";
  import { drawMarks, drawSong, drawSounds } from "./draw-header.ts";
  import { drawLights } from "./draw-lights.ts";
  import { clock, describe, describeKeys } from "./describe.ts";

  let { state: s, panes }: { state: EditorState; panes: Panes } = $props();

  const soundRows = $derived(
    panes.stemMarksOpen ? s.song.soundChannels.length : 0,
  );
  const soundsH = $derived(soundRows * SOUND_ROW);
  const header = $derived(headerFor(soundRows));
  $effect(() => {
    if (s.mode === "lights") {
      panes.natural = heightFor(header, ROW_NATURAL);
      panes.least = heightFor(header, ROW_LEAST);
    } else {
      panes.natural = header;
      panes.least = header;
    }
  });
  const height = $derived(s.mode === "lights" ? panes.timelineHeight : header);
  const body = $derived(bodyFor(height, header));
  let C = $state.raw<Colors | null>(null);
  let font = "system-ui, sans-serif";

  let canvas: HTMLCanvasElement;
  let host: HTMLDivElement;
  let width = $state(1000);
  let hits: Hit[] = [];
  let keyHits: KeyHit[] = [];
  let noteLinks = new Map<number, SoundLink>();
  const rangeTexts = new Map<string, string>();
  let hover = $state("");
  let hoverBookmark = $state<number | null>(null);
  let hoverPreview = $state<{
    clientX: number;
    time: number;
    beat: number;
  } | null>(null);
  let lastBookmarkClick: { index: number; at: number } | null = null;
  let tick = $state(0);
  let drag: Drag | null = null;
  const wheelSteps = new WheelSteps();
  // a click on a light lane seeks there, which moves the view under the pointer: a double-click's
  // second click and the double-click itself keep the first one's beat
  let laneClick: { beat: number; x: number; y: number; at: number } | null =
    null;
  const sameClick = (x: number, y: number): number | null =>
    laneClick && Math.abs(x - laneClick.x) < 6 && Math.abs(y - laneClick.y) < 6
      ? laneClick.beat
      : null;

  const lanes = $derived(s.mode === "lights" ? lightLanes(s) : []);
  const maxScroll = $derived(maxScrollFor(lanes, body));
  const scrollRow = $derived(Math.min(maxScroll, Math.max(0, s.laneScroll)));
  const shownRows = $derived(rowsFor(lanes, scrollRow, header, body));
  const rowAt = (y: number) =>
    shownRows.find((r) => y >= r.y && y < r.y + r.lane.h);

  const cursorX = () => cursorFor(width);
  const beatAt = (x: number) => s.beat + (x - cursorX()) / s.pxPerBeat;

  const totalDuration = $derived.by(() => {
    const d = s.duration || s.song.wave?.duration || 0;
    if (d > 0) return d;
    const last = s.lists.note[s.lists.note.length - 1];
    return last ? Math.max(1, s.beatToTime(last.b + 4)) : 0;
  });
  const overviewRange = $derived.by(() => {
    const dur = totalDuration;
    if (dur <= 0) return null;
    const cx = cursorX();
    const bFrom = s.beat - cx / s.pxPerBeat;
    const bTo = s.beat + (width - cx) / s.pxPerBeat;
    const tFrom = Math.max(0, Math.min(dur, s.beatToTime(Math.max(0, bFrom))));
    const tTo = Math.max(tFrom, Math.min(dur, s.beatToTime(Math.max(0, bTo))));
    return {
      left: (tFrom / dur) * 100,
      width: Math.max(0.5, ((tTo - tFrom) / dur) * 100),
      cursor: Math.max(0, Math.min(100, (s.time / dur) * 100)),
    };
  });

  const overviewBookmarks = $derived.by(() => {
    const dur = totalDuration;
    if (dur <= 0 || !s.bookmarks.length) return [];
    return s.bookmarks.map((bm, index) => ({
      index,
      left: Math.max(0, Math.min(100, (s.beatToTime(bm.b) / dur) * 100)),
      color: bookmarkHex(bm.c),
      name: bm.n || `Beat ${+bm.b.toFixed(2)}`,
      beat: bm.b,
    }));
  });

  function bookmarkAt(x: number): number | null {
    const cx = cursorX();
    const px = s.pxPerBeat;
    let best: number | null = null;
    let bestD = 7;
    s.bookmarks.forEach((bm, i) => {
      const bx = cx + (bm.b - s.beat) * px;
      const d = Math.abs(x - bx);
      if (d < bestD) {
        bestD = d;
        best = i;
      }
    });
    return best;
  }

  const PREVIEW_W = 224;
  const PREVIEW_H = 140;
  const v3d = $derived(view3dOf(s));
  const previewEnabled = $derived.by(() => {
    if (!s.editor) return false;
    const chrome = s.preview.api.chromeUi();
    const mode = chrome?.timeline.previewMode ?? "auto";
    if (mode === "off") return false;
    if (mode === "on") return true;
    if (s.previewNotes === "zen" || s.previewNotes === "walls") return false;
    if (
      chrome &&
      (chrome.hiddenZen ||
        chrome.hiddenAll ||
        chrome.hiddenNames.includes("notes"))
    )
      return false;
    return true;
  });

  function previewBeatLength(beat: number): number {
    if (v3d.trackRealistic) return 0;
    if (v3d.trackUnit === "second") {
      const spb = Math.max(1e-3, s.beatToTime(beat + 1) - s.beatToTime(beat));
      return Math.max(0.1, Math.min(40, v3d.trackScale * spb));
    }
    return Math.max(0.1, Math.min(40, v3d.trackScale));
  }

  function previewPlacement(clientX: number, withCanvas: boolean) {
    const view = document.getElementById("view");
    if (!view) return null;
    const r = view.getBoundingClientRect();
    const halfW = withCanvas ? PREVIEW_W / 2 + 8 : 72;
    const minH = withCanvas ? PREVIEW_H + 36 : 32;
    if (r.width < halfW * 2 || r.height < minH) return null;
    const left = Math.max(r.left + halfW, Math.min(r.right - halfW, clientX));
    const bottom = window.innerHeight - r.bottom + 8;
    return { left, bottom };
  }

  function updateOverviewHover(e: PointerEvent) {
    const dur = totalDuration;
    if (dur <= 0 || !host) return;
    const el = e.currentTarget as HTMLElement;
    const r = el.getBoundingClientRect();
    const frac = Math.max(
      0,
      Math.min(1, (e.clientX - r.left) / Math.max(1, r.width)),
    );
    const time = frac * dur;
    hoverPreview = {
      clientX: e.clientX,
      time,
      beat: s.timeToBeat(time),
    };
  }

  let overviewDragging = false;
  function overviewSeek(e: PointerEvent) {
    const dur = totalDuration;
    if (dur <= 0) return;
    const el = e.currentTarget as HTMLElement;
    const r = el.getBoundingClientRect();
    const frac = Math.max(
      0,
      Math.min(1, (e.clientX - r.left) / Math.max(1, r.width)),
    );
    s.seek(frac * dur);
  }

  function at(kind: Kind, o: Obj): Obj {
    if (drag?.type !== "move" || !drag.started) return o;
    const m = drag.moving.get(selKey(kind, o.id));
    return m ? shifted(m, drag.db) : o;
  }

  function keyBeatShown(k: Key): number {
    if (drag?.type !== "keys" || !drag.started) return k.beat;
    return drag.moving.has(refKey(k)) ? k.beat + drag.db : k.beat;
  }

  function draw() {
    if (!canvas || !C) return;
    void tick;
    const ctx = canvas.getContext("2d")!;
    const dpr = devicePixelRatio || 1;
    const w = width;
    const h = height;
    if (
      canvas.width !== Math.round(w * dpr) ||
      canvas.height !== Math.round(h * dpr)
    ) {
      canvas.width = Math.round(w * dpr);
      canvas.height = Math.round(h * dpr);
      canvas.style.height = `${h}px`;
    }
    ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
    ctx.clearRect(0, 0, w, h);
    const beat = s.beat;
    const px = s.pxPerBeat;
    const cx = cursorX();
    const from = beat - cx / px;
    const to = beat + (w - cx) / px;
    const X = (b: number) => cx + (b - beat) * px;
    hits = [];
    keyHits = [];
    const f: Frame = {
      ctx,
      s,
      C,
      font,
      header,
      from,
      to,
      w,
      X,
      at,
      hits,
      keyHits,
    };

    drawSong(f, h);
    noteLinks = new Map();
    if (
      panes.stemMarksOpen &&
      s.mode !== "lights" &&
      s.song.soundChannels.length
    )
      for (const raw of visible(s.lists.note, from, to, 1)) {
        const link = s.song.noteSound(at("note", raw).b);
        if (link) noteLinks.set(raw.id, link);
      }
    if (panes.stemMarksOpen) drawSounds(f, noteLinks);
    drawMarks(f, soundsH);
    drawBookmarks(ctx, X, w, h);

    if (s.mode === "lights")
      drawLights(f, {
        rows: shownRows,
        lanes,
        scrollRow,
        maxScroll,
        body,
        rangeTexts,
        keyBeat: keyBeatShown,
      });

    ctx.fillStyle = C.accent;
    ctx.fillRect(cx - 1, 0, 2, h);

    if (drag?.type === "rect") {
      ctx.strokeStyle = C.select;
      ctx.setLineDash([4, 3]);
      ctx.strokeRect(drag.x0, drag.y0, drag.x1 - drag.x0, drag.y1 - drag.y0);
      ctx.setLineDash([]);
    }
  }

  function drawBookmarks(
    ctx: CanvasRenderingContext2D,
    X: (b: number) => number,
    w: number,
    h: number,
  ) {
    if (!s.bookmarks.length) return;
    let tip: { x: number; text: string; color: string } | null = null;
    s.bookmarks.forEach((bm, i) => {
      const bx = X(bm.b);
      if (bx < -12 || bx > w + 12) return;
      const color = bookmarkHex(bm.c);
      const hovered = hoverBookmark === i;
      ctx.save();
      ctx.fillStyle = color;
      ctx.globalAlpha = hovered ? 1 : 0.85;
      const lw = hovered ? 4 : 3;
      ctx.fillRect(Math.round(bx) - lw / 2, 0, lw, h);
      // Small top flag marker
      ctx.beginPath();
      ctx.moveTo(bx - 4, 0);
      ctx.lineTo(bx + 4, 0);
      ctx.lineTo(bx, 6);
      ctx.closePath();
      ctx.fill();
      ctx.restore();
      if (hovered) {
        tip = { x: bx, text: bm.n || `Beat ${+bm.b.toFixed(2)}`, color };
      }
    });
    if (tip) {
      const { x, text, color } = tip;
      ctx.save();
      ctx.font = `600 11px ${font}`;
      const padX = 6;
      const tw = ctx.measureText(text).width;
      const bw = tw + padX * 2;
      const bh = 18;
      const rx = Math.max(4, Math.min(w - bw - 4, x + 6));
      const ry = 4;
      ctx.fillStyle = "rgba(14, 16, 22, 0.92)";
      ctx.strokeStyle = color;
      ctx.lineWidth = 1.25;
      ctx.beginPath();
      ctx.roundRect(rx, ry, bw, bh, 4);
      ctx.fill();
      ctx.stroke();
      ctx.fillStyle = "#ffffff";
      ctx.textBaseline = "middle";
      ctx.fillText(text, rx + padX, ry + bh / 2);
      ctx.restore();
    }
  }

  function point(e: MouseEvent): [number, number] {
    const r = canvas.getBoundingClientRect();
    return [e.clientX - r.left, e.clientY - r.top];
  }

  function select(hit: Hit, add: boolean) {
    const key = selKey(hit.kind, hit.id);
    if (add) {
      const next = new Set(s.selection);
      if (next.has(key)) next.delete(key);
      else next.add(key);
      s.selection = next;
    } else s.selection = new Set([key]);
  }

  function remove(hit: Hit) {
    const kind = hit.kind;
    s.edit("Delete", (e) => e.remove(kind, hit.id), [kind]);
    const next = new Set(s.selection);
    next.delete(selKey(kind, hit.id));
    s.selection = next;
  }

  function onDown(e: PointerEvent) {
    const [x, y] = point(e);
    // pointerdown's detail is 0 in Chrome: a second press within 500 ms
    const again =
      e.timeStamp - (laneClick?.at ?? -Infinity) < 500 ? sameClick(x, y) : null;
    laneClick = null;
    const snapped = s.snapBeat(beatAt(x));
    const hit = hitAt(hits, x, y);
    if (hit) hover = describe(s, hit, noteLinks);
    const sound =
      e.button === 0 && panes.stemMarksOpen
        ? soundAt(s, cursorX(), x, y)
        : null;
    if (sound) {
      s.song.soundFocus = sound.channel.id;
      if (sound.index >= 0) {
        s.seek(sound.channel.times[sound.index]);
        return;
      }
    }
    if (y < header || s.mode !== "lights") {
      if (e.button !== 0) return;
      const bmIdx = bookmarkAt(x);
      if (bmIdx !== null) {
        const dbl =
          lastBookmarkClick !== null &&
          lastBookmarkClick.index === bmIdx &&
          e.timeStamp - lastBookmarkClick.at < 450;
        if (dbl) {
          lastBookmarkClick = null;
          s.openEditBookmark(bmIdx);
        } else {
          lastBookmarkClick = { index: bmIdx, at: e.timeStamp };
          s.seekBeat(s.bookmarks[bmIdx].b);
        }
        return;
      }
      lastBookmarkClick = null;
      drag = { type: "seek", x0: x, b0: s.beat, started: false };
      canvas.setPointerCapture(e.pointerId);
      canvas.style.cursor = "grabbing";
      return;
    }
    if (e.button === 2) {
      const key = keyHitAt(keyHits, x, y);
      if (key) {
        trackUi.keys = new Set(key.refs.map(refKey));
        deleteSelectedKeys(s);
      } else if (hit) remove(hit);
      return;
    }
    if (e.button !== 0) return;
    return lightsDown(e, x, y, snapped, hit, again);
  }

  function startMove(e: PointerEvent, x: number, y: number, hit: Hit) {
    const key = selKey(hit.kind, hit.id);
    const had = s.selection.has(key);
    if (!had) s.selection = new Set([key]);
    const items = s.selected();
    const moving = new Map<string, Moving>();
    for (const { kind, obj } of items)
      moving.set(selKey(kind, obj.id), { kind, obj, head: true, tail: true });
    drag = {
      type: "move",
      x0: x,
      y0: y,
      moving,
      selected: items.length,
      db: 0,
      dbMin: earliestShift(moving.values()),
      started: false,
      click: had && s.selection.size > 1 ? key : null,
    };
    canvas.setPointerCapture(e.pointerId);
  }

  function lightsDown(
    e: PointerEvent,
    x: number,
    y: number,
    snapped: number,
    hit: Hit | null,
    again: number | null,
  ) {
    const shown = rowAt(y);
    if (!shown) return;
    const lane = shown.lane;
    s.lightLane = laneOf(lane);
    const track = lane.kind === "track" || lane.kind === "prop";
    if (x < shown.labelW && !e.shiftKey) {
      if (lane.kind === "track" && x < ARROW_W) toggleOpen(lane.group!.id);
      s.status = `Lane: ${track ? lane.group!.name : lane.label}`;
      return;
    }
    if (track) {
      const key = again === null ? keyHitAt(keyHits, x, y) : null;
      if (key) {
        startKeyDrag(e, x, y, key);
        return;
      }
      const click = again ?? snapped;
      laneClick = { beat: click, x, y, at: e.timeStamp };
      drag = {
        type: "rect",
        x0: x,
        y0: y,
        x1: x,
        y1: y,
        add: e.shiftKey || e.ctrlKey || e.metaKey,
        click,
      };
      canvas.setPointerCapture(e.pointerId);
      return;
    }
    if (hit && !e.shiftKey) {
      startMove(e, x, y, hit);
      return;
    }
    if (hit) {
      select(hit, true);
      return;
    }
    if (e.shiftKey) {
      drag = {
        type: "rect",
        x0: x,
        y0: y,
        x1: x,
        y1: y,
        add: e.ctrlKey || e.metaKey,
      };
      canvas.setPointerCapture(e.pointerId);
      return;
    }
    const keys = addLightMirrored(s, lane, snapped);
    if (keys.length) s.selection = new Set(keys);
  }

  function startKeyDrag(e: PointerEvent, x: number, y: number, key: KeyHit) {
    const refs = key.refs.map(refKey);
    const had = refs.every((r) => trackUi.keys.has(r));
    if (e.shiftKey) {
      selectKeys(s, key.refs, true);
      return;
    }
    if (!had) selectKeys(s, key.refs, false);
    const moving = new Set(trackUi.keys);
    let dbMin = -Infinity;
    for (const h of keyHits)
      for (const k of h.keys)
        if (moving.has(refKey(k))) dbMin = Math.max(dbMin, -k.beat);
    drag = {
      type: "keys",
      x0: x,
      y0: y,
      db: 0,
      dbMin,
      started: false,
      moving,
      click: had && trackUi.keys.size > refs.length ? key.refs : null,
    };
    canvas.setPointerCapture(e.pointerId);
  }

  function laneHover(lane: Lane): string {
    return lane.kind === "track"
      ? `${lane.label}: click to pick · the arrow ${lane.open ? "hides" : "shows"} its rows`
      : lane.kind === "prop"
        ? `${lane.group!.name} · ${lane.label}: click to pick`
        : `${lane.label}: click to pick`;
  }

  function onMove(e: PointerEvent) {
    const [x, y] = point(e);
    if (!drag) {
      const bHover = Math.max(0, beatAt(x));
      hoverPreview = {
        clientX: e.clientX,
        time: s.beatToTime(bHover),
        beat: bHover,
      };
      const bmIdx = y < header || s.mode !== "lights" ? bookmarkAt(x) : null;
      if (bmIdx !== hoverBookmark) hoverBookmark = bmIdx;
      if (bmIdx !== null) {
        const bm = s.bookmarks[bmIdx];
        hover = `Bookmark: ${bm.n || "(unnamed)"} · beat ${+bm.b.toFixed(3)} · click to jump · double-click to edit`;
        canvas.style.cursor = "pointer";
        return;
      }
      const shown = s.mode === "lights" && y >= header ? rowAt(y) : undefined;
      const over = shown?.lane.group?.id ?? null;
      if (trackUi.hover !== over) trackUi.hover = over;
      if (shown && x < shown.labelW) {
        hover = laneHover(shown.lane);
        return;
      }
      const key = shown ? keyHitAt(keyHits, x, y) : null;
      if (key) {
        hover = describeKeys(key);
        canvas.style.cursor = "grab";
        return;
      }
      const sound = panes.stemMarksOpen ? soundAt(s, cursorX(), x, y) : null;
      if (sound) {
        const { channel } = sound;
        if (sound.index >= 0) {
          const t = channel.times[sound.index];
          const on = [...noteLinks.values()].some(
            (l) => l.channel === channel.id && l.index === sound.index,
          );
          hover = `${channel.label} hit · ${clock(t)} · beat ${+s.timeToBeat(t).toFixed(3)} · ${on ? "a note sits on it" : "no note on it"} · click to go there`;
        } else
          hover = `${channel.label}: click a hit to go there · , and . step through its hits`;
        canvas.style.cursor = sound.index >= 0 ? "pointer" : "";
        return;
      }
      const hit = hitAt(hits, x, y);
      hover = hit ? describe(s, hit, noteLinks) : "";
      canvas.style.cursor =
        hit || y < header || s.mode !== "lights" ? "grab" : "";
      return;
    }
    if (drag.type === "seek") {
      if (!drag.started && Math.abs(x - drag.x0) >= 3) drag.started = true;
      if (drag.started)
        s.seekBeat(Math.max(0, drag.b0 - (x - drag.x0) / s.pxPerBeat));
      const bHover = Math.max(0, beatAt(x));
      hoverPreview = {
        clientX: e.clientX,
        time: s.beatToTime(bHover),
        beat: bHover,
      };
    } else if (drag.type === "rect") {
      hoverPreview = null;
      drag.x1 = x;
      drag.y1 = y;
      tick++;
    } else if (drag.type === "keys") {
      const d = drag;
      if (!d.started && Math.abs(x - d.x0) < 4 && Math.abs(y - d.y0) < 4)
        return;
      d.started = true;
      canvas.style.cursor = "grabbing";
      const db = Math.round(((x - d.x0) / s.pxPerBeat) * s.snap) / s.snap;
      d.db = Math.max(d.dbMin, db);
      hover = `Move ${d.moving.size} key${d.moving.size === 1 ? "" : "s"}: ${d.db > 0 ? "+" : ""}${+d.db.toFixed(3)} beats · Esc cancels`;
      tick++;
    } else if (drag.type === "move") {
      const d = drag;
      if (!d.started && Math.abs(x - d.x0) < 4 && Math.abs(y - d.y0) < 4)
        return;
      d.started = true;
      canvas.style.cursor = "grabbing";
      const db = Math.round(((x - d.x0) / s.pxPerBeat) * s.snap) / s.snap;
      d.db = Math.max(d.dbMin, db);
      hover = `${moveLabel(d)} · Esc cancels`;
      tick++;
    }
  }

  function onUp(e: PointerEvent) {
    const d = drag;
    drag = null;
    if (!d) return;
    if (d.type === "seek") {
      canvas.style.cursor = "";
      if (!d.started) {
        const [x] = point(e);
        s.seekBeat(s.snapBeat(beatAt(x)));
      }
      return;
    }
    if (d.type === "keys") {
      canvas.style.cursor = "";
      hover = "";
      if (!d.started) {
        if (d.click) selectKeys(s, d.click, false);
      } else if (d.db) {
        const partners = moveSelectedKeys(s, d.db);
        s.status = `Moved ${d.moving.size} key${d.moving.size === 1 ? "" : "s"}${partners ? ` and ${partners} on the other side` : ""} by ${+d.db.toFixed(3)} beats.`;
      }
    }
    if (d.type === "move") {
      canvas.style.cursor = "";
      hover = "";
      if (!d.started) {
        if (d.click) s.selection = new Set([d.click]);
      } else if (d.db) {
        const list = [...d.moving.values()];
        const label = moveLabel(d);
        s.edit(
          label,
          (e) =>
            list.forEach((m) => {
              const { id, ...rest } = shifted(m, d.db);
              e.set(m.kind, id, JSON.stringify(rest));
            }),
          [...new Set(list.map((m) => m.kind))],
        );
        s.status = `${label}.`;
      }
    }
    if (d.type === "rect") {
      const [x0, x1] = [Math.min(d.x0, d.x1), Math.max(d.x0, d.x1)];
      const [y0, y1] = [Math.min(d.y0, d.y1), Math.max(d.y0, d.y1)];
      if (d.click !== undefined && x1 - x0 < 4 && y1 - y0 < 4) {
        if (!d.add && trackUi.keys.size) trackUi.keys = new Set();
        s.seekBeat(d.click);
        tick++;
        return;
      }
      const inside = keyHits.filter(
        (h) => h.x1 >= x0 && h.x0 <= x1 && h.y1 >= y0 && h.y0 <= y1,
      );
      if (inside.length || d.click !== undefined) {
        selectKeys(
          s,
          inside.flatMap((h) => h.refs),
          d.add,
        );
        s.status = `${trackUi.keys.size} key${trackUi.keys.size === 1 ? "" : "s"} selected.`;
        tick++;
        return;
      }
      const next = d.add ? new Set(s.selection) : new Set<string>();
      for (const h of hits)
        if (h.x1 >= x0 && h.x0 <= x1 && h.y1 >= y0 && h.y0 <= y1)
          next.add(selKey(h.kind, h.id));
      s.selection = next;
      s.status = `${next.size} selected.`;
    }
    tick++;
  }

  function onDoubleClick(e: MouseEvent) {
    if (s.mode !== "lights") return;
    const [x, y] = point(e);
    const again = sameClick(x, y);
    const key = again === null ? keyHitAt(keyHits, x, y) : null;
    if (key) {
      s.seekBeat(key.keys[0].beat);
      return;
    }
    const shown = rowAt(y);
    if (
      shown &&
      x >= shown.labelW &&
      (shown.lane.kind === "track" || shown.lane.kind === "prop")
    ) {
      const lane = shown.lane;
      insertKeys(
        s,
        lane.group!,
        again ?? s.snapBeat(beatAt(x)),
        lane.prop ? [lane.prop] : undefined,
      );
      return;
    }
    const hit = hitAt(hits, x, y);
    if (hit?.obj) s.seekBeat(hit.obj.b);
  }

  function onWheelEvent(e: WheelEvent) {
    e.preventDefault();
    const zoom = e.ctrlKey || e.metaKey;
    const scrollLanes = !zoom && e.shiftKey && s.mode === "lights";
    const steps = wheelSteps.steps(
      e,
      zoom ? "zoom" : scrollLanes ? "lanes" : "seek",
    );
    if (!steps) return;
    if (zoom)
      s.pxPerBeat = Math.max(10, Math.min(600, s.pxPerBeat * 1.15 ** -steps));
    else if (scrollLanes)
      s.laneScroll = Math.max(0, Math.min(maxScroll, scrollRow + steps));
    else s.stepBeat(-steps);
  }

  $effect(() => {
    draw();
  });

  onMount(() => {
    font = readFont(host, font);
    C = readColors(host);
    const observer = new ResizeObserver(() => (width = host.clientWidth));
    observer.observe(host);
    width = host.clientWidth;
    canvas.addEventListener("wheel", onWheelEvent, { passive: false });
    const cancel = (e: KeyboardEvent) => {
      if (
        e.key !== "Escape" ||
        (drag?.type !== "move" && drag?.type !== "keys")
      )
        return;
      e.stopImmediatePropagation();
      drag = null;
      hover = "";
      canvas.style.cursor = "";
      tick++;
    };
    addEventListener("keydown", cancel, true);
    shownTimelines.set(s, () => ({
      canvas,
      width,
      header,
      body,
      lanes,
      rows: shownRows,
      scrollRow,
      maxScroll,
    }));
    return () => {
      observer.disconnect();
      canvas.removeEventListener("wheel", onWheelEvent);
      removeEventListener("keydown", cancel, true);
      shownTimelines.delete(s);
    };
  });
</script>

<div class="timeline" bind:this={host}>
  {#if hoverPreview && s.editor}
    {@const pos = previewPlacement(hoverPreview.clientX, previewEnabled)}
    {#if pos}
      <div
        class="timeline-grid-preview"
        style:left={`${pos.left}px`}
        style:bottom={`${pos.bottom}px`}
      >
        {#if previewEnabled}
          <div class="timeline-grid-preview-frame">
            <GridPreview
              target={s.preview.api}
              time={hoverPreview.time}
              anchor={pos.left}
              lane={{
                ...ACCURATE_LANE,
                speed: previewBeatLength(hoverPreview.beat),
              }}
              width={PREVIEW_W}
              height={PREVIEW_H}
            />
          </div>
        {/if}
        <div class="timeline-grid-preview-meta">
          <b>{clock(hoverPreview.time)}</b>
          <span>beat {+hoverPreview.beat.toFixed(2)}</span>
        </div>
      </div>
    {/if}
  {/if}
  {#if overviewRange}
    <div
      class="timeline-overview"
      role="slider"
      tabindex="-1"
      aria-label="Full song timeline"
      aria-valuemin={0}
      aria-valuemax={Math.round(totalDuration)}
      aria-valuenow={Math.round(s.time)}
      onpointerdown={(e) => {
        if (e.button !== 0) return;
        overviewDragging = true;
        (e.currentTarget as HTMLElement).setPointerCapture(e.pointerId);
        overviewSeek(e);
        updateOverviewHover(e);
      }}
      onpointermove={(e) => {
        if (overviewDragging) overviewSeek(e);
        updateOverviewHover(e);
      }}
      onpointerup={() => (overviewDragging = false)}
      onpointercancel={() => {
        overviewDragging = false;
        hoverPreview = null;
      }}
      onpointerleave={() => {
        if (!overviewDragging) hoverPreview = null;
      }}
    >
      <div
        class="timeline-overview-window"
        style:left={`${overviewRange.left}%`}
        style:width={`${overviewRange.width}%`}
      ></div>
      {#each overviewBookmarks as bm (bm.index)}
        <button
          type="button"
          class="timeline-overview-bookmark"
          style:left={`${bm.left}%`}
          style:--bm-color={bm.color}
          data-label={bm.name}
          aria-label={`Edit bookmark ${bm.name}`}
          onpointerdown={(e) => e.stopPropagation()}
          onclick={(e) => {
            e.stopPropagation();
            s.seekBeat(bm.beat);
          }}
          ondblclick={(e) => {
            e.stopPropagation();
            s.openEditBookmark(bm.index);
          }}
        ></button>
      {/each}
      <div
        class="timeline-overview-cursor"
        style:left={`${overviewRange.cursor}%`}
      ></div>
    </div>
  {/if}
  <canvas
    bind:this={canvas}
    style:height={`${height}px`}
    onpointerdown={onDown}
    onpointermove={onMove}
    onpointerup={onUp}
    onpointerleave={() => {
      hover = "";
      hoverBookmark = null;
      hoverPreview = null;
      trackUi.hover = null;
    }}
    oncontextmenu={(e) => e.preventDefault()}
    ondblclick={onDoubleClick}
    aria-label="Timeline"
  ></canvas>
  <div class="timeline-hover">
    {hover ||
      (s.mode === "lights"
        ? "Click a name to pick its lane · double-click keys · drag keys to move · right-click deletes · Shift+wheel scrolls"
        : "")}
  </div>
</div>
