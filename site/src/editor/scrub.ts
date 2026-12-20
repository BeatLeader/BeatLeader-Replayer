// a cancelled `scrubend` whose default is prevented: its listener restored the document itself

// px
export const START_PX = 3;
export const PX_PER_STEP = 4;

export interface Modifiers {
  shift: boolean;
  ctrl: boolean;
}

export interface Field {
  start: number;
  step: number;
  min: number;
  max: number;
}

export interface Drag {
  field: Field;
  steps: number;
  value: number;
}

const finite = (n: number, fallback: number) =>
  Number.isFinite(n) ? n : fallback;

export function fieldOf(input: {
  value: string;
  step: string;
  min: string;
  max: string;
  dataset: DOMStringMap;
}): Field {
  const step = +(input.dataset.scrubStep || input.step);
  return {
    start: finite(+input.value, 0),
    step: step > 0 ? step : 1,
    min: input.min === "" ? -Infinity : finite(+input.min, -Infinity),
    max: input.max === "" ? Infinity : finite(+input.max, Infinity),
  };
}

export function decimals(n: number): number {
  for (let d = 0; d < 8; d++)
    if (Math.abs(Math.round(n * 10 ** d) - n * 10 ** d) < 1e-6) return d;
  return 8;
}

export const quantum = (field: Field, m: Modifiers) =>
  m.ctrl ? field.step / 10 : field.step;

export function begin(field: Field): Drag {
  return { field, steps: 0, value: field.start };
}

export function move(drag: Drag, dx: number, m: Modifiers): number {
  const { field } = drag;
  drag.steps += (dx / PX_PER_STEP) * (m.shift ? 10 : 1) * (m.ctrl ? 0.1 : 1);
  const q = quantum(field, m);
  const raw = field.start + drag.steps * field.step;
  const snapped = +(Math.round(raw / q) * q).toFixed(decimals(q));
  drag.value = Math.max(field.min, Math.min(field.max, snapped));
  return drag.value;
}

export const text = (value: number) => String(value);

interface Active {
  input: HTMLInputElement;
  pointer: number;
  x: number;
  moved: number;
  drag: Drag | null;
  live: boolean;
  shown: number;
  changed: boolean;
  locked: boolean;
  // the pointer lock goes with an element its list re-inserts
  reinserted: boolean;
  ending: boolean;
}

const scrubbable = (
  t: EventTarget | null,
  within: Node,
): HTMLInputElement | null =>
  t instanceof HTMLInputElement &&
  within.contains(t) &&
  t.type === "number" &&
  !t.disabled &&
  !t.readOnly &&
  t.dataset.scrub !== "off"
    ? t
    : null;

const fire = (input: HTMLInputElement, type: string) =>
  input.dispatchEvent(new Event(type, { bubbles: true }));

// installed before other key listeners: its Esc goes first
export function installScrub(within: HTMLElement) {
  const doc = within.ownerDocument;
  let a: Active | null = null;
  const root = doc.documentElement;
  const win = doc.defaultView!;
  const moves = new MutationObserver((records) => {
    if (!a) return;
    for (const r of records)
      for (const n of r.removedNodes)
        if (n.contains(a.input)) a.reinserted = true;
  });

  function show(value: number) {
    if (!a) return;
    a.shown = value;
    a.input.value = text(value);
    fire(a.input, "input");
    if (a.live) fire(a.input, "change");
    a.changed = true;
  }

  function finish(cancel: boolean) {
    const s = a;
    if (!s || s.ending) return;
    s.ending = true;
    root.classList.remove("scrubbing");
    if (doc.pointerLockElement === s.input) doc.exitPointerLock();
    try {
      s.input.releasePointerCapture(s.pointer);
    } catch {}
    a = null;
    moves.disconnect();
    if (!s.drag) return;
    const start = s.drag.field.start;
    if (cancel) {
      const end = new CustomEvent("scrubend", {
        bubbles: true,
        cancelable: true,
        detail: { cancel: true },
      });
      s.input.dispatchEvent(end);
      s.input.value = text(start);
      fire(s.input, "input");
      if (s.changed && !end.defaultPrevented) fire(s.input, "change");
      return;
    }
    if (s.changed && !s.live) fire(s.input, "change");
    s.input.dispatchEvent(
      new CustomEvent("scrubend", {
        bubbles: true,
        detail: { cancel: false },
      }),
    );
  }

  doc.addEventListener(
    "pointerdown",
    (e) => {
      const input = scrubbable(e.target, within);
      if (
        !input ||
        e.button !== 0 ||
        e.pointerType === "touch" ||
        doc.activeElement === input
      )
        return;
      a = {
        input,
        pointer: e.pointerId,
        x: e.clientX,
        moved: 0,
        drag: null,
        live: input.dataset.scrub !== "commit",
        shown: NaN,
        changed: false,
        locked: false,
        reinserted: false,
        ending: false,
      };
      try {
        input.setPointerCapture(e.pointerId);
      } catch {}
    },
    true,
  );
  doc.addEventListener(
    "mousedown",
    (e) => {
      if (a && e.target === a.input) e.preventDefault();
    },
    true,
  );
  doc.addEventListener(
    "pointermove",
    (e) => {
      if (!a || e.pointerId !== a.pointer) return;
      // locked: the pointer stays put and only movementX tells (an injected event may carry none)
      const dx =
        doc.pointerLockElement === a.input
          ? e.movementX || e.clientX - a.x
          : e.clientX - a.x;
      a.x = e.clientX;
      if (!a.drag) {
        a.moved += dx;
        if (Math.abs(a.moved) < START_PX) return;
        a.drag = begin(fieldOf(a.input));
        a.shown = a.drag.field.start;
        root.classList.add("scrubbing");
        moves.observe(doc.body, { childList: true, subtree: true });
        a.input.dispatchEvent(new CustomEvent("scrubstart", { bubbles: true }));
        const lock = a.input.requestPointerLock?.();
        if (lock && typeof (lock as Promise<void>).catch === "function")
          (lock as Promise<void>).catch(() => {});
      }
      const value = move(a.drag, dx, { shift: e.shiftKey, ctrl: e.ctrlKey });
      if (value !== a.shown) show(value);
      e.preventDefault();
    },
    true,
  );
  doc.addEventListener(
    "pointerup",
    (e) => {
      if (!a || e.pointerId !== a.pointer) return;
      const input = a.input;
      const dragged = !!a.drag;
      finish(false);
      if (!dragged) {
        input.focus();
        input.select();
      }
    },
    true,
  );
  doc.addEventListener(
    "pointercancel",
    (e) => a && e.pointerId === a.pointer && finish(true),
    true,
  );
  win.addEventListener(
    "keydown",
    (e) => {
      if (!a?.drag || e.key !== "Escape") return;
      e.preventDefault();
      e.stopImmediatePropagation();
      finish(true);
    },
    true,
  );
  // the browser's own Esc leaves the pointer lock and the page never hears the key
  doc.addEventListener("pointerlockchange", () => {
    if (!a?.drag) return;
    if (doc.pointerLockElement === a.input) a.locked = true;
    else if (!a.locked) return;
    else if (!a.input.isConnected) finish(false);
    else if (a.reinserted) {
      a.locked = false;
      a.reinserted = false;
    } else finish(true);
  });
  doc.addEventListener(
    "lostpointercapture",
    (e) => {
      if (a && e.target === a.input && !a.input.isConnected) finish(false);
    },
    true,
  );
}
