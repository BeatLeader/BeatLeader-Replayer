// The regions the collapsed overlay draws in (an iframe cannot pass clicks through: the host clips it to them).
import type { OverlayMode } from "../view.svelte.ts";
import type { Glass, Region } from "./protocol.ts";

// ui.css transforms move an entering or leaving element up to ~20 px
const MOVE_PAD = 24;

// the elements whose transitions move a region
export const MOVING =
  "#controls, #settingsContainer, .popover, .card, #ctxMenu, .hotkey-notification, .hotkey-help-overlay, #timelineGraph, #timelineHover";

export interface GlassPatch {
  id: string;
  x: number;
  y: number;
  w: number;
  h: number;
  radius: string;
  opacity: number | null;
  filter: string;
}

// The computed backdrop-filter ('blur(18px) saturate(1.5)'); null without a blur.
function glassOf(style: CSSStyleDeclaration): Glass | null {
  const filter =
    style.backdropFilter ||
    (style as CSSStyleDeclaration & { webkitBackdropFilter?: string })
      .webkitBackdropFilter ||
    "none";
  const blur = /blur\(([\d.]+)px\)/.exec(filter);
  if (!blur) return null;
  const saturate = /saturate\(([\d.]+)(%?)\)/.exec(filter);
  return {
    blur: +blur[1],
    saturate: saturate ? (saturate[2] ? +saturate[1] / 100 : +saturate[1]) : 1,
  };
}

function entering(el: Element | null): boolean {
  return (
    !!el &&
    el.getAnimations().some((animation) => animation.playState === "running")
  );
}

const tenth = (value: number) => Math.round(value * 10) / 10;
const thousandth = (value: number) => Math.round(value * 1000) / 1000;

export class Regions {
  hostGlass = false;
  // a region was entering or leaving in the last read: the next frame reads again
  moving = false;
  readonly #glassCache = new WeakMap<Element, Glass | null>();

  // Read once while its own blur is still on (before .hostGlassed): its backdrop-filter, else its ::before's (the bar's).
  #glassFor(el: Element): Glass | null {
    if (!this.#glassCache.has(el))
      this.#glassCache.set(
        el,
        el.classList.contains("hostGlassed")
          ? null
          : glassOf(getComputedStyle(el)) ||
              glassOf(getComputedStyle(el, "::before")),
      );
    return this.#glassCache.get(el)!;
  }

  // While a region's element enters or leaves, the region covers its whole path.
  read(mode: OverlayMode, shownPanels: () => HTMLElement[]): Region[] {
    const viewWidth = window.innerWidth;
    const viewHeight = window.innerHeight;
    this.moving = false;
    if (mode === "closed") return [];
    if (mode === "expanded")
      return [{ id: "player", x: 0, y: 0, w: viewWidth, h: viewHeight, r: 0 }];
    const regions: Region[] = [];
    // `pad`: px around the box (a pseudo-element backdrop outside it); `look`: the element that draws it (a card's
    // inner box), whose corner radius (radius null) and glass the region takes; `movePad`: px more while it moves
    const add = (
      id: string,
      el: Element | null,
      radius: number | null = 0,
      pad = 0,
      look: Element | null = el,
      movePad = MOVE_PAD,
    ) => {
      if (!el) return;
      const bounds = el.getBoundingClientRect();
      if (bounds.width < 1 || bounds.height < 1) return;
      const moving =
        movePad > 0 && (entering(el) || (look !== el && entering(look)));
      const padding = pad + (moving ? movePad : 0);
      const x = Math.max(0, Math.floor(bounds.left - padding));
      const y = Math.max(0, Math.floor(bounds.top - padding));
      const w = Math.min(viewWidth, Math.ceil(bounds.right + padding)) - x;
      const h = Math.min(viewHeight, Math.ceil(bounds.bottom + padding)) - y;
      if (radius === null)
        radius = look
          ? Math.min(
              parseFloat(getComputedStyle(look).borderTopLeftRadius) || 0,
              w / 2,
              h / 2,
            )
          : 0;
      const region: Region = { id, x, y, w, h, r: radius };
      const glass = this.hostGlass && look ? this.#glassFor(look) : null;
      if (glass && look) {
        region.glass = glass;
        if (moving) {
          const lookBounds = look.getBoundingClientRect();
          region.glass = {
            ...glass,
            opacity: thousandth(parseFloat(getComputedStyle(look).opacity)),
            box: {
              x: tenth(lookBounds.left),
              y: tenth(lookBounds.top),
              w: tenth(lookBounds.width),
              h: tenth(lookBounds.height),
            },
          };
        }
        // the host's glass becomes the only blur of the host's page
        look.classList.add("hostGlassed");
      }
      if (moving) this.moving = true;
      regions.push(region);
    };
    add("bar", document.getElementById("controls"));
    // the timeline's raised graph (part of its hover zone) until it has faded, with its ::before backdrop and the 6 px
    // it rises into place
    const timeline = document.getElementById("timeline")!;
    const graph = document.getElementById("timelineGraph")!;
    if (
      timeline.matches(":hover") ||
      timeline.classList.contains("active") ||
      getComputedStyle(graph).visibility === "visible"
    ) {
      add("graph", graph, 0, 24, null, 0);
      if (entering(graph)) this.moving = true;
      const label = document.getElementById("timelineHover")!;
      if (label.getClientRects().length) add("label", label, 9, 0, null, 8);
    }
    add("mini", document.getElementById("stage"), 14, 0, null, 0);
    for (const el of shownPanels())
      add(
        el.id || "panel",
        el,
        null,
        0,
        el.classList.contains("card") ? el.querySelector(".cardInner") : el,
      );
    const skip = document.getElementById("skipIntro")!;
    if (skip.style.display !== "none") add("skipIntro", skip, null);
    // also while it sinks out (visibility hidden once it has faded)
    const note = document.querySelector(".hotkey-notification");
    if (note && getComputedStyle(note).visibility === "visible")
      add("notification", note, null);
    const help = document.querySelector(".hotkey-help-overlay");
    const helpStyle = help && getComputedStyle(help);
    if (help && helpStyle && helpStyle.visibility === "visible") {
      // the F2 help covers the viewport and keeps its own blur (a same-site iframe then blurs the host's page twice,
      // under its 60 % black)
      const whole: Region = {
        id: "help",
        x: 0,
        y: 0,
        w: viewWidth,
        h: viewHeight,
        r: 0,
      };
      const glass = this.hostGlass ? glassOf(helpStyle) : null;
      if (glass) whole.glass = glass;
      if (entering(help)) {
        this.moving = true;
        if (glass)
          whole.glass = {
            ...glass,
            opacity: thousandth(parseFloat(helpStyle.opacity)),
          };
      }
      return [whole];
    }
    return regions;
  }
}

// The host's glass is hidden under the opaque mini view, so there a patch per overlapping glass region blurs the scene
// in the iframe itself (not the bar, which never overlaps, nor the F2 help, which keeps its own blur). A corner takes
// the region's or the view's radius where their corners coincide.
export function glassPatches(regions: Region[]): GlassPatch[] {
  const mini = regions.find((region) => region.id === "mini");
  if (!mini) return [];
  const patches: GlassPatch[] = [];
  for (const region of regions) {
    if (!region.glass || region.id === "bar" || region.id === "help") continue;
    const box = region.glass.box
      ? { ...region.glass.box, r: region.r }
      : region;
    const x0 = Math.max(box.x, mini.x);
    const y0 = Math.max(box.y, mini.y);
    const x1 = Math.min(box.x + box.w, mini.x + mini.w);
    const y1 = Math.min(box.y + box.h, mini.y + mini.h);
    if (x1 - x0 < 1 || y1 - y0 < 1) continue;
    const corner = (
      x: number,
      y: number,
      regionX: number,
      regionY: number,
      miniX: number,
      miniY: number,
    ) =>
      x === regionX && y === regionY
        ? box.r
        : x === miniX && y === miniY
          ? mini.r
          : 0;
    const radius = [
      corner(x0, y0, box.x, box.y, mini.x, mini.y),
      corner(x1, y0, box.x + box.w, box.y, mini.x + mini.w, mini.y),
      corner(
        x1,
        y1,
        box.x + box.w,
        box.y + box.h,
        mini.x + mini.w,
        mini.y + mini.h,
      ),
      corner(x0, y1, box.x, box.y + box.h, mini.x, mini.y + mini.h),
    ];
    patches.push({
      id: region.id,
      x: x0,
      y: y0,
      w: x1 - x0,
      h: y1 - y0,
      radius: radius.map((value) => value + "px").join(" "),
      opacity:
        typeof region.glass.opacity === "number" ? region.glass.opacity : null,
      filter: `blur(${region.glass.blur}px) saturate(${region.glass.saturate})`,
    });
  }
  return patches;
}
