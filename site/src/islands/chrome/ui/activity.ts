const IDLE_MS = 3000;
const CHECK_MS = 250;

interface ActivityWatch {
  // the bar and the panels: the pointer over one keeps the user active
  areas: HTMLElement[];
  panelOpen(): boolean;
  noteShown(): boolean;
  setActive(active: boolean): void;
}

// The user is active while the pointer moved in the last IDLE_MS, is over an area, a panel is open or a note shows (its
// end counts as activity).
export function watchActivity({
  areas,
  panelOpen,
  noteShown,
  setActive,
}: ActivityWatch): void {
  let moved = true;
  let over = false;
  let idleTimer: ReturnType<typeof setTimeout> | undefined;
  for (const type of ["mousemove", "touchstart", "touchmove", "pointerdown"])
    document.addEventListener(type, () => (moved = true), { passive: true });
  // a mouse only: a tap's compatibility mouseenter on a touch screen has no mouseleave until the next tap elsewhere
  for (const area of areas) {
    area.addEventListener(
      "pointerenter",
      (event) => event.pointerType === "mouse" && (over = true),
    );
    area.addEventListener(
      "pointerleave",
      (event) => event.pointerType === "mouse" && (over = false),
    );
  }
  setInterval(() => {
    if (over || panelOpen() || noteShown()) {
      if (noteShown()) moved = true;
      setActive(true);
      return;
    }
    if (!moved) return;
    moved = false;
    setActive(true);
    clearTimeout(idleTimer);
    idleTimer = setTimeout(
      () => !moved && !over && !noteShown() && setActive(false),
      IDLE_MS,
    );
  }, CHECK_MS);
}
