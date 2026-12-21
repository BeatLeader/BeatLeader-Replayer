import assert from "node:assert/strict";
import test from "node:test";
import type { Lane } from "../lights/lanes.ts";
import type { EnvGroup } from "../state/environments.ts";
import {
  ARROW_W,
  bodyFor,
  cursorFor,
  headerFor,
  LABEL_W,
  maxScrollFor,
  rowsFor,
  RULER,
  SOUND_ROW,
  type ShownRow,
} from "./layout.ts";
import {
  beatOf,
  headerRect,
  labelRect,
  laneRect,
  namesLane,
  rulerRect,
  scrollToShow,
  type Rect,
  type Span,
} from "./targets.ts";

const mid = (r: Rect) => [r.x + r.w / 2, r.y + r.h / 2];
const snappedAt = (v: Span, x: number) =>
  Math.round((v.beat + (x - cursorFor(v.width)) / v.pxPerBeat) * v.snap) /
  v.snap;

test("beats relative to the cursor", () => {
  assert.equal(beatOf("+2", 7.5), 9.5);
  assert.equal(beatOf("-0.5", 7.5), 7);
  assert.equal(beatOf(3, 7.5), 3);
});

test("the ruler: above the header, on its beat", () => {
  for (const pxPerBeat of [12, 80, 600]) {
    const v: Span = { width: 1200, beat: 32, pxPerBeat, snap: 2 };
    const r = rulerRect(v, 32.5)!;
    const [x, y] = mid(r);
    assert.equal(snappedAt(v, x), 32.5);
    assert.ok(y > 0 && y < RULER);
  }
});

const group = (id: number, name: string): EnvGroup => ({
  id,
  count: 4,
  name,
  kinds: ["color", "rotation"],
  rotation: ["y"],
  translation: [],
  fx: [],
});
const track = (g: EnvGroup, open = false): Lane => ({
  key: `track:${g.id}`,
  label: g.name,
  kind: "track",
  h: 18,
  group: g,
  open,
  objects: [],
});
const prop = (g: EnvGroup, label: string): Lane => ({
  key: `prop:${g.id}:${label}`,
  label,
  kind: "prop",
  h: 26,
  group: g,
  objects: [],
});
const event = (type: number, label: string): Lane => ({
  key: `event:${type}`,
  label,
  kind: "event",
  h: 18,
  type,
  objects: [],
});

function lights(open: boolean): Lane[] {
  const out: Lane[] = [];
  for (let i = 0; i < 20; i++) {
    const g = group(i, i === 7 ? "Long laser (top)" : `Group ${i}`);
    out.push(track(g, open && i === 7));
    if (open && i === 7) out.push(prop(g, "Color"), prop(g, "Rotation Y"));
  }
  out.push(event(0, "Back lasers"), event(2, "Left lasers"));
  return out;
}

const drawn = (rows: ShownRow[], textW: number) =>
  rows.forEach((r) => (r.labelW = Math.min(LABEL_W, textW + 10)));

const rowAt = (rows: ShownRow[], y: number) =>
  rows.find((r) => y >= r.y && y < r.y + r.lane.h);

test("a light lane's rect is in its row, right of the label", () => {
  for (const open of [false, true])
    for (const sounds of [0, 2]) {
      const lanes = lights(open);
      const header = headerFor(sounds);
      const body = bodyFor(326, header);
      const max = maxScrollFor(lanes, body);
      assert.ok(max > 0);
      for (const scroll of [0, 3, max]) {
        const rows = rowsFor(lanes, scroll, header, body);
        drawn(rows, 90);
        const v: Span = { width: 1600, beat: 4, pxPerBeat: 80, snap: 4 };
        for (const row of rows) {
          const r = laneRect(v, row, 6.5)!;
          const [x, y] = mid(r);
          assert.equal(rowAt(rows, y), row);
          assert.ok(r.x >= row.labelW);
          assert.equal(snappedAt(v, x), 6.5);
        }
        assert.ok(rows.at(-1)!.y + rows.at(-1)!.lane.h <= header + body);
      }
    }
});

test("labels: the name, not the arrow; nothing until drawn", () => {
  const lanes = lights(true);
  const header = headerFor(0);
  const rows = rowsFor(lanes, 6, header, bodyFor(326, header));
  const v: Span = { width: 1600, beat: 0, pxPerBeat: 80, snap: 4 };
  assert.equal(labelRect(rows[0]), null);
  assert.equal(laneRect(v, rows[0], 2), null);
  drawn(rows, 400);
  for (const row of rows) {
    assert.equal(row.labelW, LABEL_W);
    const r = labelRect(row)!;
    const [x, y] = mid(r);
    assert.equal(rowAt(rows, y), row);
    assert.ok(x >= (row.lane.kind === "track" ? ARROW_W : 0) && x < LABEL_W);
    const arrow = labelRect(row, true);
    if (row.lane.kind === "track") assert.ok(mid(arrow!)[0] < ARROW_W);
    else assert.equal(arrow, null);
  }
  assert.equal(laneRect(v, rows[0], -2.5), null);
  assert.ok(laneRect(v, rows[0], -2));
  assert.equal(laneRect(v, rows[0], 20), null);
});

test("lanes by name, and the scroll that shows one", () => {
  const lanes = lights(true);
  const at = (name: string, p?: string) =>
    lanes.findIndex((l) => namesLane(l, name, p));
  assert.equal(lanes[at("Long laser (top)")].kind, "track");
  assert.equal(lanes[at("Long laser (top)", "Rotation Y")].kind, "prop");
  assert.equal(at("Rotation Y"), -1);
  assert.equal(at("Left lasers"), lanes.length - 1);
  const header = headerFor(0);
  const body = bodyFor(326, header);
  const max = maxScrollFor(lanes, body);
  for (const index of [0, 5, at("Long laser (top)", "Color"), lanes.length - 1])
    for (const from of [0, 4, max]) {
      const scroll = scrollToShow(lanes, index, from, header, body, max);
      assert.ok(scroll >= 0 && scroll <= max);
      const rows = rowsFor(lanes, scroll, header, body);
      assert.ok(rows.some((r) => r.lane === lanes[index]));
      if (
        rowsFor(lanes, from, header, body).some((r) => r.lane === lanes[index])
      )
        assert.equal(scroll, from);
    }
});

test("header parts tile the header under the ruler", () => {
  for (const sounds of [0, 1, 5]) {
    const header = headerFor(sounds);
    const [song, rows, marks] = (["song", "sounds", "marks"] as const).map(
      (p) => headerRect(900, header, p),
    );
    assert.equal(song!.y, RULER);
    assert.equal(marks!.y + marks!.h, header);
    if (!sounds) {
      assert.equal(rows, null);
      assert.equal(song!.y + song!.h, marks!.y);
      continue;
    }
    assert.equal(rows!.h, sounds * SOUND_ROW);
    assert.equal(song!.y + song!.h, rows!.y);
    assert.equal(rows!.y + rows!.h, marks!.y);
  }
});
