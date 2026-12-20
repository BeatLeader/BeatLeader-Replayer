<script lang="ts">
  import { onMount } from "svelte";
  import type { EditorState } from "../state/state.svelte.ts";
  import type { Kind, Obj } from "../state/model.ts";
  import { selKey } from "../state/model.ts";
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
    heightFor,
    MARKS,
    ROW_LEAST,
    ROW_NATURAL,
    RULER,
    SOUND_ROW,
    visible,
    WAVE,
    type Frame,
    type Grid,
    type Hit,
    type KeyHit,
    type ShownRow,
  } from "./layout.ts";
  import { cellAt, hitAt, keyHitAt, soundAt } from "./hit-test.ts";
  import {
    attach,
    moveLabel,
    moveLimits,
    shifted,
    type Drag,
    type Moving,
  } from "./drag.ts";
  import { drawMarks, drawSong, drawSounds } from "./draw-header.ts";
  import { drawLights } from "./draw-lights.ts";
  import { clock, describe, describeKeys } from "./describe.ts";

  let { state: s, panes }: { state: EditorState; panes: Panes } = $props();

  const soundsH = $derived(
    panes.stemMarksOpen ? s.song.soundChannels.length * SOUND_ROW : 0,
  );
  const header = $derived(RULER + WAVE + soundsH + MARKS);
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
  const body = $derived(Math.max(0, height - header - 2));
  const grid: Grid = $derived.by(() => {
    const row = Math.max(ROW_LEAST, Math.floor((body / 4 - 3) / 3));
    return { header, row, lane: row * 3 + 3 };
  });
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
  let tick = $state(0);
  let drag: Drag | null = null;

  const lanes = $derived(s.mode === "lights" ? lightLanes(s) : []);
  const maxScroll = $derived.by(() => {
    let sum = 0;
    for (let i = lanes.length - 1; i >= 0; i--) {
      sum += lanes[i].h;
      if (sum > body) return i + 1;
    }
    return 0;
  });
  const scrollRow = $derived(Math.min(maxScroll, Math.max(0, s.laneScroll)));
  const shownRows = $derived.by(() => {
    const out: ShownRow[] = [];
    let y = header;
    for (let i = scrollRow; i < lanes.length; i++) {
      if (y + lanes[i].h > header + body) break;
      out.push({ lane: lanes[i], y, labelW: 0 });
      y += lanes[i].h;
    }
    return out;
  });
  const rowAt = (y: number) =>
    shownRows.find((r) => y >= r.y && y < r.y + r.lane.h);

  const cursorX = () => Math.round(width * 0.25);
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
    const cx = Math.round(width * 0.25);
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

  let overviewDragging = false;
  function overviewSeek(e: PointerEvent) {
    const dur = totalDuration;
    if (dur <= 0) return;
    const el = e.currentTarget as HTMLElement;
    const r = el.getBoundingClientRect();
    const frac = Math.max(0, Math.min(1, (e.clientX - r.left) / Math.max(1, r.width)));
    s.seek(frac * dur);
  }

  function at(kind: Kind, o: Obj): Obj {
    if (drag?.type !== "move" || !drag.started) return o;
    const m = drag.moving.get(selKey(kind, o.id));
    return m ? shifted(m, drag.db, drag.dc, drag.dl) : o;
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
      grid,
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
    if (panes.stemMarksOpen && s.mode !== "lights" && s.song.soundChannels.length)
      for (const raw of visible(s.lists.note, from, to, 1)) {
        const link = s.song.noteSound(at("note", raw).b);
        if (link) noteLinks.set(raw.id, link);
      }
    if (panes.stemMarksOpen) drawSounds(f, noteLinks);
    drawMarks(f, soundsH);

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

    if (drag?.type === "wall") {
      const b0 = Math.min(drag.b0, drag.b1);
      const b1 = Math.max(drag.b0, drag.b1, b0 + 1 / s.snap);
      const c0 = Math.min(drag.c0, drag.c1);
      const c1 = Math.max(drag.c0, drag.c1);
      ctx.strokeStyle = C.wall;
      ctx.setLineDash([4, 3]);
      ctx.strokeRect(
        X(b0),
        grid.header + c0 * grid.lane,
        X(b1) - X(b0),
        (c1 - c0 + 1) * grid.lane,
      );
      ctx.setLineDash([]);
    } else if (drag?.type === "rect") {
      ctx.strokeStyle = C.select;
      ctx.setLineDash([4, 3]);
      ctx.strokeRect(drag.x0, drag.y0, drag.x1 - drag.x0, drag.y1 - drag.y0);
      ctx.setLineDash([]);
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

  function headOf(o: Obj) {
    return { c: o.c, b: o.b, x: o.x, y: o.y, d: o.d };
  }

  function onDown(e: PointerEvent) {
    const [x, y] = point(e);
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
    if (y < grid.header || s.mode !== "lights") {
      if (e.button !== 0) return;
      drag = { type: "seek", x0: x, b0: s.beat, started: false };
      canvas.setPointerCapture(e.pointerId);
      canvas.style.cursor = "grabbing";
      return;
    }
    if (e.button === 2) {
      const key = s.mode === "lights" ? keyHitAt(keyHits, x, y) : null;
      if (key) {
        trackUi.keys = new Set(key.refs.map(refKey));
        deleteSelectedKeys(s);
      } else if (hit) remove(hit);
      return;
    }
    if (e.button !== 0) return;
    return lightsDown(e, x, y, snapped, hit);
  }

  function startMove(e: PointerEvent, x: number, y: number, hit: Hit) {
    const key = selKey(hit.kind, hit.id);
    const had = s.selection.has(key);
    if (!had) s.selection = new Set([key]);
    const items = s.selected();
    const moving = new Map<string, Moving>();
    for (const { kind, obj } of items)
      moving.set(selKey(kind, obj.id), { kind, obj, head: true, tail: true });
    const lights = s.mode === "lights";
    if (!lights) attach(s.lists, moving);
    drag = {
      type: "move",
      x0: x,
      y0: y,
      cell0: lights ? null : cellAt(grid, y),
      moving,
      selected: items.length,
      db: 0,
      dc: 0,
      dl: 0,
      ...moveLimits(moving, !lights),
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
  ) {
    const shown = rowAt(y);
    if (!shown) return;
    const lane = shown.lane;
    s.lightLane = laneOf(lane);
    const track = lane.kind === "track" || lane.kind === "prop";
    if (x < shown.labelW && !e.shiftKey) {
      if (lane.kind === "track" && x < 16) toggleOpen(lane.group!.id);
      s.status = `Lane: ${track ? lane.group!.name : lane.label}`;
      return;
    }
    if (track) {
      const key = keyHitAt(keyHits, x, y);
      if (key) {
        startKeyDrag(e, x, y, key);
        return;
      }
      drag = {
        type: "rect",
        x0: x,
        y0: y,
        x1: x,
        y1: y,
        add: e.shiftKey || e.ctrlKey || e.metaKey,
        click: snapped,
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
      const shown =
        s.mode === "lights" && y >= grid.header ? rowAt(y) : undefined;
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
      canvas.style.cursor = hit || y < grid.header || s.mode !== "lights" ? "grab" : "";
      return;
    }
    const gridY = () =>
      Math.max(grid.header, Math.min(grid.header + 4 * grid.lane - 1, y));
    if (drag.type === "seek") {
      if (!drag.started && Math.abs(x - drag.x0) >= 3) drag.started = true;
      if (drag.started)
        s.seekBeat(Math.max(0, drag.b0 - (x - drag.x0) / s.pxPerBeat));
    } else if (drag.type === "wall") {
      drag.b1 = s.snapBeat(beatAt(x));
      const cell = cellAt(grid, gridY());
      if (cell) drag.c1 = cell[0];
      tick++;
    } else if (drag.type === "rect") {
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
      const cell = d.cell0 && cellAt(grid, gridY());
      if (d.cell0 && cell) {
        d.dc = Math.max(d.dc0, Math.min(d.dc1, cell[0] - d.cell0[0]));
        d.dl = Math.max(d.dl0, Math.min(d.dl1, cell[1] - d.cell0[1]));
      }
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
      } else if (d.db || d.dc || d.dl) {
        const list = [...d.moving.values()];
        const label = moveLabel(d);
        s.edit(
          label,
          (e) =>
            list.forEach((m) => {
              const { id, ...rest } = shifted(m, d.db, d.dc, d.dl);
              e.set(m.kind, id, JSON.stringify(rest));
            }),
          [...new Set(list.map((m) => m.kind))],
        );
        s.status = `${label}.`;
      }
    }
    if (d.type === "wall") {
      const b = Math.min(d.b0, d.b1);
      const dur = Math.max(1 / s.snap, Math.abs(d.b1 - d.b0));
      const x = Math.min(d.c0, d.c1);
      const w = Math.abs(d.c1 - d.c0) + 1;
      const [y, h] =
        s.wallShape === "full"
          ? [0, 5]
          : s.wallShape === "crouch"
            ? [2, 3]
            : [s.wallY, s.wallH];
      const id = s.add("wall", { b, x, y, d: dur, w, h }, "Add wall");
      if (id !== null) s.selection = new Set([selKey("wall", id)]);
    } else if (d.type === "rect") {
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
    const [x, y] = point(e);
    const key = s.mode === "lights" ? keyHitAt(keyHits, x, y) : null;
    if (key) {
      s.seekBeat(key.keys[0].beat);
      return;
    }
    const shown = s.mode === "lights" ? rowAt(y) : undefined;
    if (
      shown &&
      x >= shown.labelW &&
      (shown.lane.kind === "track" || shown.lane.kind === "prop")
    ) {
      const lane = shown.lane;
      insertKeys(
        s,
        lane.group!,
        s.snapBeat(beatAt(x)),
        lane.prop ? [lane.prop] : undefined,
      );
      return;
    }
    const hit = hitAt(hits, x, y);
    if (hit?.obj) s.seekBeat(hit.obj.b);
  }

  function onWheelEvent(e: WheelEvent) {
    e.preventDefault();
    if (e.ctrlKey || e.metaKey) {
      s.pxPerBeat = Math.max(
        10,
        Math.min(600, s.pxPerBeat * (e.deltaY < 0 ? 1.15 : 1 / 1.15)),
      );
      return;
    }
    if (e.shiftKey && s.mode === "lights") {
      s.laneScroll = Math.max(
        0,
        Math.min(maxScroll, scrollRow + Math.sign(e.deltaY || e.deltaX)),
      );
      return;
    }
    const rawDelta =
      Math.abs(e.deltaY) >= Math.abs(e.deltaX) ? e.deltaY : e.deltaX;
    if (!rawDelta) return;
    const steps =
      Math.sign(rawDelta) * Math.max(1, Math.round(Math.abs(rawDelta) / 100));
    s.seekBeat(Math.max(0, s.snapBeat(s.beat) - steps / s.snap));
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
    return () => {
      observer.disconnect();
      canvas.removeEventListener("wheel", onWheelEvent);
      removeEventListener("keydown", cancel, true);
    };
  });
</script>

<div class="timeline" bind:this={host}>
  {#if overviewRange}
    <div
      class="timeline-overview"
      role="slider"
      tabindex="-1"
      aria-label="Full song timeline"
      aria-valuemin={0}
      aria-valuemax={Math.round(totalDuration)}
      aria-valuenow={Math.round(s.time)}
      title="Full song timeline: gray shows the visible range; click or drag to jump"
      onpointerdown={(e) => {
        if (e.button !== 0) return;
        overviewDragging = true;
        (e.currentTarget as HTMLElement).setPointerCapture(e.pointerId);
        overviewSeek(e);
      }}
      onpointermove={(e) => {
        if (overviewDragging) overviewSeek(e);
      }}
      onpointerup={() => (overviewDragging = false)}
      onpointercancel={() => (overviewDragging = false)}
    >
      <div
        class="timeline-overview-window"
        style:left={`${overviewRange.left}%`}
        style:width={`${overviewRange.width}%`}
      ></div>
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
