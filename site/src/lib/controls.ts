// The page's controls: keys isolated from the player's shortcuts, select stepping and picking. No DOM at import: the
// islands' server render imports it.

const NAV = new Set([
  "ArrowUp",
  "ArrowDown",
  "ArrowLeft",
  "ArrowRight",
  "Home",
  "End",
  "PageUp",
  "PageDown",
]);
const TEXT_TYPES = new Set([
  "text",
  "search",
  "url",
  "email",
  "number",
  "password",
  "tel",
  "date",
  "time",
]);
const PANELS =
  "#settingsContainer, .popover, #playlistPanel, #playlistPicker, #selectMenu";

// Whether the key belongs to the focused control, so no player shortcut may take it: inside the settings panel every
// key but Esc and the F keys; elsewhere the keys the focused control uses.
export function controlOwnsKey(event: KeyboardEvent): boolean {
  const target = event.target as Element | null;
  if (!target || target.nodeType !== 1) return false;
  if (
    event.key === "Escape" ||
    /^F\d+$/.test(event.key) ||
    event.ctrlKey ||
    event.metaKey
  )
    return false;
  if (target.closest("#settingsContainer")) return true;
  const tag = target.tagName;
  const space = event.key === " " || event.key === "Enter";
  if ((target as HTMLElement).isContentEditable || tag === "TEXTAREA")
    return true;
  if (tag === "INPUT") {
    const type = ((target as HTMLInputElement).type || "text").toLowerCase();
    if (TEXT_TYPES.has(type)) return true;
    if (type === "range") return NAV.has(event.key);
    if (type === "checkbox") return event.key === " ";
    if (type === "radio") return event.key === " " || NAV.has(event.key);
    return space;
  }
  // arrows, Space / Enter and type-ahead letters
  if (tag === "SELECT")
    return NAV.has(event.key) || space || event.key.length === 1;
  if (!target.closest(PANELS)) return false;
  if (tag === "BUTTON" || tag === "SUMMARY" || tag === "A") return space;
  // the panels' own widgets (the HSV editor's handles and chips, list items)
  if (target.hasAttribute("tabindex") || target.hasAttribute("role"))
    return (
      space ||
      NAV.has(event.key) ||
      event.key === "Delete" ||
      event.key === "Backspace"
    );
  return false;
}

// On <html>: after the control's own handlers, before the document's, where every shortcut listens.
export function isolateControlKeys() {
  document.documentElement.addEventListener(
    "keydown",
    (e) => controlOwnsKey(e) && e.stopPropagation(),
  );
}

// The select a page's list opens for: a select.settingSelect, enabled, single.
export function menuSelect(
  target: EventTarget | null,
): HTMLSelectElement | null {
  const select =
    target && (target as Element).closest
      ? (target as Element).closest("select")
      : null;
  return select &&
    select.classList.contains("settingSelect") &&
    !select.disabled &&
    !select.multiple
    ? select
    : null;
}

// iOS / iPadOS (iPadOS Safari names itself a Mac with touch points): a select focused while a tap or click is handled
// shows the system picker too, so the page's list must open without moving the focus there.
export function focusOpensPicker(
  nav: Pick<
    Navigator,
    "platform" | "maxTouchPoints"
  > | null = typeof navigator !== "undefined" ? navigator : null,
): boolean {
  if (!nav) return false;
  return (
    /^(iPhone|iPad|iPod)/.test(nav.platform || "") ||
    (nav.platform === "MacIntel" && nav.maxTouchPoints > 1)
  );
}

function fire(el: EventTarget, ...types: string[]) {
  types.forEach((type) => el.dispatchEvent(new Event(type, { bubbles: true })));
}

// As a pick in the native list would: input + change.
export function pickOption(select: HTMLSelectElement, value: string) {
  if (select.value === value) return;
  select.value = value;
  fire(select, "input", "change");
}

// Skips disabled options and the select's data-step-skip value. A select whose options load on first use gets them
// first.
export async function stepSelect(
  select: HTMLSelectElement,
  direction: number,
  wrap = true,
) {
  if (select.dataset.stepSkip && select.options.length <= 2) {
    select.dispatchEvent(new Event("pointerdown"));
    await new Promise<void>((resolve) => {
      const done = () => (
        observer.disconnect(),
        clearTimeout(timer),
        resolve()
      );
      const observer = new MutationObserver(
        () => select.options.length > 2 && done(),
      );
      observer.observe(select, { childList: true });
      const timer = setTimeout(done, 1500);
    });
  }
  const options = [...select.options].filter(
    (option) =>
      !option.disabled &&
      !option.hidden &&
      option.value !== select.dataset.stepSkip,
  );
  if (!options.length) return;
  const index = options.findIndex((option) => option.value === select.value);
  let next =
    index < 0 ? (direction > 0 ? 0 : options.length - 1) : index + direction;
  if (next < 0 || next >= options.length) {
    if (!wrap) return;
    next = (next + options.length) % options.length;
  }
  pickOption(select, options[next].value);
}
