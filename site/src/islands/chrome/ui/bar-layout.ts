// Where the bar's parts sit; widths are read when something resizes, never per frame.
import { centerLayout } from "../../../app/map-view/map-view.ts";
import type { BarElements } from "../view.svelte.ts";

const BUTTON_GAP = 4;
const CHIP_GAP = 6;
// a chip that shrinks keeps an icon's width
const SHRUNK_CHIP_WIDTH = 48;

// barCenterTime: whether #barMid fits in the row's centre beside the sides.
export function timeFitsCentered(
  els: BarElements,
  centerTime: boolean,
): boolean {
  const { barRow, barLeft, barMid, barRight, infoChips } = els;
  const shown = (el: Element) => el.getClientRects().length > 0;
  const buttons = [...barLeft.children].filter(
    (el): el is HTMLElement => el.classList.contains("barButton") && shown(el),
  );
  const chips = [...infoChips.children].filter((el): el is HTMLElement =>
    shown(el),
  );
  const left =
    buttons.reduce((width, el) => width + el.offsetWidth + BUTTON_GAP, 0) +
    chips.reduce(
      (width, el) =>
        width +
        (getComputedStyle(el).flexShrink === "0"
          ? el.offsetWidth
          : Math.min(el.offsetWidth, SHRUNK_CHIP_WIDTH)) +
        CHIP_GAP,
      0,
    );
  return centerLayout(centerTime, {
    row: barRow.clientWidth,
    mid: barMid.offsetWidth,
    right: barRight.offsetWidth,
    left,
  });
}

// The top left corner's bottom edge as --corner-bottom (the chips' cards there sit below it), kept by a ResizeObserver;
// its layout box: the hidden corner's 6 px lift is a transform. Returns the update.
export function cornerBottomKeeper(corner: HTMLElement): () => void {
  const keep = () =>
    document.documentElement.style.setProperty(
      "--corner-bottom",
      corner.offsetTop + corner.offsetHeight + "px",
    );
  if (typeof ResizeObserver === "function")
    new ResizeObserver(keep).observe(corner);
  window.addEventListener("resize", keep);
  return keep;
}
